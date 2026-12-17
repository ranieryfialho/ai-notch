import { invoke } from '@tauri-apps/api/core'
import type { Posicao } from './config'

export type Midia = {
  titulo: string
  artista: string
  album: string
  duracaoMs: number
  posicaoMs: number
  tocando: boolean
  capa: string | null
  fonte: string
}

export type Letra = { sincronizada: string | null; simples: string | null }

export type Bateria = { percentual: number; conectada: boolean; cheia: boolean }

/** Periférico sem fio com bateria (mouse, teclado, headset, controle...). */
export type Dispositivo = {
  id: string
  nome: string
  tipo: 'headset' | 'fones' | 'mouse' | 'teclado' | 'controle' | 'caneta' | 'outro'
  percentual: number
  estado: 'descarregando' | 'carregando' | 'cheia' | 'desconhecido'
  conexao: 'bluetooth' | 'receptor' | 'desconhecida'
}

/** Sistema e painel, para as telas mostrarem só o que funciona ali. */
export type Ambiente = { so: 'linux' | 'windows' | 'macos'; gnome: boolean; rotuloNaBandeja: boolean }

/** Fase do ditado por voz (evento `ditado-estado`). */
export type EstadoDitado =
  | { tipo: 'oculto' }
  | { tipo: 'gravando'; travado: boolean; inicio: number }
  | { tipo: 'processando' }
  | { tipo: 'baixando'; progresso: number }
  | { tipo: 'mensagem'; texto: string; erro: boolean }

export type EntradaDitado = {
  id: string
  criadoEm: number
  texto: string
  textoBruto?: string
  provedor: string
  modelo: string
  processamentoMs: number
  duracaoMs: number
  palavras: number
  colado: boolean
  erro?: string
}

export type StatusDitado = {
  teclado: { backend: string; erro: string | null }
  colagem: { backend: string; erro: string | null }
  /** Últimos 4 caracteres da chave salva de cada serviço, ou null. */
  chaves: Record<string, string | null>
  modelosBaixados: string[]
}

export type JanelaUso = { rotulo: string; utilizacao: number | null; resetaEm: number | null }

export type ProvedorIA = {
  id: string
  rotulo: string
  rotuloToken: string
  exemploToken: string
  ajuda: string
  passos: string[]
  usaToken: boolean
}

export type ContaIA = { id: string; provedor: string; rotulo: string; planoUsdMensal: number | null }

export type InfoArquivo = { caminho: string; nome: string; existe: boolean; pasta: boolean; tamanho: number }

export const api = {
  definirTamanhoNotch: (largura: number, altura: number, posicao: Posicao) => invoke<void>('definir_tamanho_notch', { largura, altura, posicao }),
  abrirConfiguracoes: (secao?: string) => invoke<void>('abrir_configuracoes', { secao: secao ?? null }),

  midiaAtual: () => invoke<Midia | null>('midia_atual'),
  midiaComando: (acao: 'tocar-pausar' | 'proxima' | 'anterior') => invoke<void>('midia_comando', { acao }),
  buscarLetra: (m: Midia) =>
    invoke<Letra | null>('buscar_letra', { artista: m.artista, titulo: m.titulo, album: m.album, duracaoSeg: m.duracaoMs / 1000 }),

  bateriaAtual: () => invoke<Bateria | null>('bateria_atual'),
  perifericosAtuais: () => invoke<Dispositivo[]>('perifericos_atuais'),

  publicarBarra: (resumo: string) => invoke<void>('publicar_barra', { resumo }),
  modoBarra: () => invoke<boolean>('modo_barra'),
  instalarExtensaoGnome: () => invoke<string>('instalar_extensao_gnome'),
  ambiente: () => invoke<Ambiente>('ambiente'),

  ditadoEstado: () => invoke<EstadoDitado>('ditado_estado'),
  ditadoStatus: () => invoke<StatusDitado>('ditado_status'),
  ditadoMicrofones: () => invoke<string[]>('ditado_microfones'),
  ditadoCapturarAtalho: (ativo: boolean) => invoke<void>('ditado_capturar_atalho', { ativo }),
  ditadoSalvarChave: (provedor: string, chave: string) => invoke<void>('ditado_salvar_chave', { provedor, chave }),
  ditadoVerificarChave: (provedor: string) => invoke<string>('ditado_verificar_chave', { provedor }),
  ditadoHistorico: () => invoke<EntradaDitado[]>('ditado_historico'),
  ditadoApagar: (id: string) => invoke<void>('ditado_apagar', { id }),
  ditadoCopiar: (texto: string) => invoke<void>('ditado_copiar', { texto }),

  prateleiraInfo: (caminhos: string[]) => invoke<InfoArquivo[]>('prateleira_info', { caminhos }),
  abrirArquivo: (caminho: string) => invoke<void>('abrir_arquivo', { caminho }),
  revelarArquivo: (caminho: string) => invoke<void>('revelar_arquivo', { caminho }),
  iconeArrasto: () => invoke<string>('icone_arrasto'),

  iaProvedores: () => invoke<ProvedorIA[]>('ia_provedores'),
  iaContas: () => invoke<ContaIA[]>('ia_contas'),
  iaSalvarConta: (provedor: string, rotulo: string, token: string, planoUsdMensal: number | null) =>
    invoke<ContaIA>('ia_salvar_conta', { provedor, rotulo, token, planoUsdMensal }),
  iaRemoverConta: (id: string) => invoke<void>('ia_remover_conta', { id }),
  iaUso: (id: string) => invoke<JanelaUso[]>('ia_uso', { id }),
  iaTestarToken: (provedor: string, token: string) => invoke<JanelaUso[]>('ia_testar_token', { provedor, token }),
  iaUsarComputador: (rotulo: string) => invoke<ContaIA>('ia_usar_computador', { rotulo }),
}

/** Erros dos comandos chegam como string; garante uma mensagem legível. */
export function mensagemDeErro(erro: unknown): string {
  if (typeof erro === 'string') return erro
  if (erro instanceof Error) return erro.message
  return 'Erro desconhecido'
}
