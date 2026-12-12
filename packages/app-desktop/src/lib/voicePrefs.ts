/** Avisos que aparecem uma vez por instalação (D384, D387). */
const SCOPE_PROMPT_KEY = 'reemu.voice.scopePromptShown'
const AUTO_NETPLAY_ASKED_KEY = 'reemu.voice.autoNetplayAsked'

function flag(key: string): boolean {
  try {
    return localStorage.getItem(key) === '1'
  } catch {
    return false
  }
}

function mark(key: string) {
  try {
    localStorage.setItem(key, '1')
  } catch {
    /* sem armazenamento: o aviso pode voltar, nada mais */
  }
}

export const scopePromptShown = () => flag(SCOPE_PROMPT_KEY)
export const markScopePromptShown = () => mark(SCOPE_PROMPT_KEY)
export const autoNetplayAsked = () => flag(AUTO_NETPLAY_ASKED_KEY)
export const markAutoNetplayAsked = () => mark(AUTO_NETPLAY_ASKED_KEY)
