//! Cota do Antigravity, sem login.
//!
//! - Com ele aberto, o servidor local (porta e token em
//!   `~/.gemini/<app>/daemon/hub_*.json`) responde `RetrieveUserQuotaSummary`.
//! - Com tudo fechado, quem responde é `agy -p /usage` (não chama o modelo).
//!
//! São formatos internos do Antigravity (mapeados com base no projeto
//! antigravity-usage-monitor) e podem mudar numa atualização.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::Deserialize;
use tauri::{AppHandle, Manager};

use super::{Conta, JanelaUso, ProvedorInfo};

pub const ID: &str = "antigravity";
/// Há um Antigravity por computador, então a conta tem id fixo.
pub const ID_CONTA: &str = "antigravity-local";

const APPS: [&str; 4] = ["antigravity", "antigravity-cli", "antigravity-ide", "antigravity-idea"];
const SERVICO: &str = "exa.language_server_pb.LanguageServerService";

pub const INFO: ProvedorInfo = ProvedorInfo {
    id: ID,
    rotulo: "Google Antigravity",
    rotulo_token: "",
    exemplo_token: "",
    ajuda: "Lê o Antigravity deste computador, sem login.",
    passos: &[
        "Instale o Antigravity (ou o agy) e use-o com a sua conta normalmente",
        "Não precisa deixar aberto: com o agy instalado, o app consulta sozinho",
        "Se quiser, digite um nome para a conta",
        "Clique em \"Usar este computador\"",
    ],
    usa_token: false,
};

fn base_gemini(app: &AppHandle) -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("ANTIGRAVITY_GEMINI_DIR") {
        return Ok(dir.into());
    }
    Ok(app.path().home_dir().map_err(|e| e.to_string())?.join(".gemini"))
}

/// A conta sem login, disponível quando há um Antigravity neste computador.
pub fn conta(app: &AppHandle, rotulo: &str) -> Result<Conta, String> {
    let base = base_gemini(app)?;
    if !APPS.iter().any(|a| base.join(a).join("conversations").is_dir()) {
        return Err("Não encontrei o Antigravity neste computador (~/.gemini).".into());
    }
    let rotulo = match rotulo.trim() {
        "" => "Este computador",
        nome => nome,
    };
    Ok(Conta { id: ID_CONTA.into(), provedor: ID.into(), rotulo: rotulo.into(), plano_usd_mensal: None })
}

pub async fn uso(app: &AppHandle) -> Result<Vec<JanelaUso>, String> {
    let base = base_gemini(app)?;
    let casa = app.path().home_dir().map_err(|e| e.to_string())?;
    let resumo = match consultar_servidor(&base).await {
        Ok(resumo) => resumo,
        // O agy é um processo externo e demora alguns segundos: fora do runtime assíncrono.
        Err(servidor) => tauri::async_runtime::spawn_blocking(move || cota_pela_cli(&casa))
            .await
            .map_err(|e| e.to_string())?
            .unwrap_or(Err(servidor))?,
    };
    let janelas = montar_janelas(&resumo, chrono::Utc::now().timestamp_millis());
    if janelas.is_empty() {
        return Err("O Antigravity respondeu sem cotas (o formato pode ter mudado).".into());
    }
    Ok(janelas)
}

// ── Servidor local ──

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Daemon {
    #[serde(default)]
    http_port: u16,
    csrf_token: String,
}

/// Servidores anunciados em disco, o mais recente primeiro. Arquivos de
/// processos encerrados ficam para trás: a porta morta recusa na hora.
fn daemons(base: &Path) -> Vec<Daemon> {
    let mut lista: Vec<(u128, Daemon)> = APPS
        .iter()
        .filter_map(|app| std::fs::read_dir(base.join(app).join("daemon")).ok())
        .flatten()
        .flatten()
        .filter_map(|entrada| {
            let nome = entrada.file_name().into_string().ok()?;
            if !nome.starts_with("hub_") || !nome.ends_with(".json") {
                return None;
            }
            let daemon: Daemon = serde_json::from_str(&std::fs::read_to_string(entrada.path()).ok()?).ok()?;
            let quando = entrada.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            (daemon.http_port != 0).then(|| (quando.map_or(0, |d| d.as_millis()), daemon))
        })
        .collect();
    lista.sort_by_key(|(quando, _)| std::cmp::Reverse(*quando));
    lista.into_iter().map(|(_, d)| d).collect()
}

async fn consultar_servidor(base: &Path) -> Result<serde_json::Value, String> {
    let mut erro = "Abra o Antigravity (ou instale o agy) para consultar a cota.".to_string();
    // Sem proxy: o token só vai para o loopback.
    let cliente = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
    for daemon in daemons(base) {
        let url = format!("http://127.0.0.1:{}/{SERVICO}/RetrieveUserQuotaSummary", daemon.http_port);
        let resposta = cliente
            .post(&url)
            .header("x-codeium-csrf-token", &daemon.csrf_token)
            .json(&serde_json::json!({ "forceRefresh": true }))
            .send()
            .await
            .and_then(|r| r.error_for_status());
        let corpo = match resposta {
            Ok(r) => r.json::<serde_json::Value>().await,
            Err(e) => Err(e),
        };
        match corpo {
            Ok(mut corpo) => {
                return Ok(match corpo.get_mut("response") {
                    Some(dentro) => dentro.take(),
                    None => corpo,
                })
            }
            Err(e) => erro = format!("O servidor local do Antigravity não respondeu: {e}"),
        }
    }
    Err(erro)
}

// ── Cota sem nada aberto ──

fn localizar_agy(casa: &Path) -> Option<PathBuf> {
    let nome = format!("agy{}", std::env::consts::EXE_SUFFIX);
    // Aberto junto com o sistema, o app pode não ter essas pastas no PATH.
    let fixas = [casa.join(".gemini/bin"), casa.join(".local/bin")];
    let path = std::env::var_os("PATH").unwrap_or_default();
    fixas.into_iter().chain(std::env::split_paths(&path)).map(|pasta| pasta.join(&nome)).find(|p| p.is_file())
}

/// `None` quando não há `agy` instalado.
fn cota_pela_cli(casa: &Path) -> Option<Result<serde_json::Value, String>> {
    Some(rodar_agy(&localizar_agy(casa)?).and_then(|saida| resumo_da_cli(&saida)))
}

fn rodar_agy(agy: &Path) -> Result<Vec<u8>, String> {
    let mut comando = Command::new(agy);
    comando
        .args(["-p", "/usage", "--output-format", "json"])
        // Fora de qualquer projeto, para o agy não indexar nada.
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // As bibliotecas embutidas no AppImage não são para programas de fora.
    if std::env::var_os("APPIMAGE").is_some() {
        comando.env_remove("LD_LIBRARY_PATH");
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut comando, 0x0800_0000); // sem janela de console
    let mut processo = comando.spawn().map_err(|e| format!("Não consegui executar o agy: {e}"))?;

    // A resposta tem poucos KB: cabe no pipe enquanto esperamos o processo.
    let limite = Instant::now() + Duration::from_secs(45);
    while processo.try_wait().map_err(|e| e.to_string())?.is_none() {
        if Instant::now() > limite {
            let _ = processo.kill();
            let _ = processo.wait();
            return Err("O agy demorou demais para informar a cota.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut saida = Vec::new();
    if let Some(mut cano) = processo.stdout.take() {
        cano.read_to_end(&mut saida).map_err(|e| e.to_string())?;
    }
    Ok(saida)
}

/// Converte a saída do `agy` para o mesmo formato do servidor local.
fn resumo_da_cli(saida: &[u8]) -> Result<serde_json::Value, String> {
    const FALHA: &str = "O agy não informou a cota: abra-o no terminal e confira se está logado e atualizado.";
    let corpo: serde_json::Value = serde_json::from_slice(saida).map_err(|_| FALHA.to_string())?;
    let grupos = corpo["command"]["data"]["groups"].as_array().ok_or(FALHA)?;
    let grupos: Vec<_> = grupos
        .iter()
        .map(|grupo| {
            let baldes: Vec<_> = grupo["buckets"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|b| {
                    serde_json::json!({
                        "bucketId": b["id"], "window": b["window"], "disabled": b["disabled"],
                        "remainingFraction": b["remaining_fraction"], "resetTime": b["reset_time"],
                    })
                })
                .collect();
            serde_json::json!({ "displayName": grupo["name"], "buckets": baldes })
        })
        .collect();
    Ok(serde_json::json!({ "groups": grupos }))
}

// ── Janelas ──

fn montar_janelas(resumo: &serde_json::Value, agora: i64) -> Vec<JanelaUso> {
    let mut janelas = Vec::new();
    for grupo in resumo["groups"].as_array().into_iter().flatten() {
        let mut do_grupo = Vec::new();
        for balde in grupo["buckets"].as_array().into_iter().flatten() {
            let id = balde["bucketId"].as_str().unwrap_or_default();
            let nome = if id.starts_with("gemini") {
                "Gemini"
            } else if id.starts_with("3p") {
                "Claude/GPT"
            } else {
                grupo["displayName"].as_str().unwrap_or(id)
            };
            let semanal = balde["window"].as_str() != Some("5h");
            let periodo = if semanal { "7 dias" } else { "5 horas" };
            let reseta_em = balde["resetTime"]
                .as_str()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.timestamp_millis())
                .filter(|ms| *ms > 0);
            let restante = if balde["disabled"].as_bool() == Some(true) {
                Some(0.0)
            } else {
                // O protobuf omite o zero: sem fração mas com reset futuro = esgotado.
                balde["remainingFraction"].as_f64().or_else(|| reseta_em.filter(|ms| *ms > agora).map(|_| 0.0))
            };
            do_grupo.push((
                semanal,
                JanelaUso { rotulo: format!("{nome} · {periodo}"), utilizacao: restante.map(|r| 1.0 - r.clamp(0.0, 1.0)), reseta_em },
            ));
        }
        do_grupo.sort_by_key(|(semanal, _)| *semanal);
        janelas.push(do_grupo.into_iter().map(|(_, j)| j).collect::<Vec<_>>());
    }
    // Uma cota intocada (ex.: Claude/GPT sem uso) só ocupa espaço no notch: ela
    // volta assim que for usada. Sem uso nenhum, mostra a primeira.
    let parada = |j: &JanelaUso| j.utilizacao == Some(0.0);
    let tudo_parado = janelas.iter().flatten().all(parada);
    janelas
        .into_iter()
        .enumerate()
        .filter(|(i, grupo)| if tudo_parado { *i == 0 } else { !grupo.iter().all(parada) })
        .flat_map(|(_, grupo)| grupo)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn saida_da_cli_vira_as_mesmas_janelas() {
        let saida = br#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[
            {"id":"gemini-5h","window":"5h","remaining_fraction":0.75,"reset_time":"2026-12-17T04:00:00Z"}]}]}}}"#;
        let j = montar_janelas(&resumo_da_cli(saida).unwrap(), 0);
        assert_eq!((j[0].rotulo.as_str(), j[0].utilizacao), ("Gemini · 5 horas", Some(0.25)));
        assert!(j[0].reseta_em.is_some());
        assert!(resumo_da_cli(b"erro: nao logado").is_err());
    }

    #[test]
    fn cota_parada_so_aparece_quando_nao_ha_outra() {
        let grupo = |id: &str, restante: f64| json!({ "buckets": [{ "bucketId": id, "window": "5h", "remainingFraction": restante }] });
        let j = montar_janelas(&json!({ "groups": [grupo("gemini-5h", 0.9), grupo("3p-5h", 1.0)] }), 0);
        assert_eq!(j.len(), 1);
        assert_eq!(j[0].rotulo, "Gemini · 5 horas");
        assert_eq!(montar_janelas(&json!({ "groups": [grupo("gemini-5h", 1.0), grupo("3p-5h", 1.0)] }), 0).len(), 1);
    }

    #[test]
    fn cinco_horas_vem_antes_e_fracao_omitida_e_esgotado() {
        let reset = "2026-12-17T04:00:00Z";
        let fim = chrono::DateTime::parse_from_rfc3339(reset).unwrap().timestamp_millis();
        let resumo = json!({ "groups": [{ "buckets": [
            { "bucketId": "gemini-weekly", "window": "weekly", "remainingFraction": 0.9, "resetTime": reset },
            { "bucketId": "gemini-5h", "window": "5h", "resetTime": reset },
        ]}]});
        let j = montar_janelas(&resumo, fim - 1);
        assert_eq!((j[0].rotulo.as_str(), j[0].utilizacao), ("Gemini · 5 horas", Some(1.0)));
        assert!((j[1].utilizacao.unwrap() - 0.1).abs() < 1e-9);
    }

    /// Consulta real: `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn consulta_real_pelo_agy() {
        let casa = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
        let resumo = cota_pela_cli(&casa).expect("agy instalado").expect("cota");
        println!("{:#?}", montar_janelas(&resumo, chrono::Utc::now().timestamp_millis()));
    }
}
