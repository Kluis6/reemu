// Atalho de alto contraste da Acessibilidade (XAG 102: "A high contrast mode
// ... should be provided", com 7:1 em toda a interface). Liga o tema
// "alto-contraste" e, ao desligar, devolve o tema que estava antes.
import { useThemeStore } from '../stores/useThemeStore'
import { DEFAULT_THEME_ID, isThemeId, type ThemeSelection } from '../styles/themes'

const HC_ID = 'alto-contraste'
/** O tema de antes de ligar o alto contraste. */
const PREVIOUS_KEY = 'reemu.highContrastPrevious'

export function isHighContrast(selection: ThemeSelection): boolean {
  return selection.kind === 'preset' && selection.id === HC_ID
}

function readPrevious(): ThemeSelection | null {
  try {
    const raw = localStorage.getItem(PREVIOUS_KEY)
    if (!raw) return null
    const v = JSON.parse(raw) as Partial<ThemeSelection>
    if (v.kind === 'preset' && isThemeId(v.id) && v.id !== HC_ID) return v as ThemeSelection
    if (v.kind === 'custom') return v as ThemeSelection
  } catch {
    // valor estragado: volta ao tema padrão
  }
  return null
}

export function setHighContrast(on: boolean) {
  const store = useThemeStore.getState()
  if (on) {
    if (isHighContrast(store.selection)) return
    try {
      localStorage.setItem(PREVIOUS_KEY, JSON.stringify(store.selection))
    } catch {
      // sem armazenamento: ao desligar, volta ao tema padrão
    }
    store.setPreset(HC_ID)
    return
  }
  if (!isHighContrast(store.selection)) return
  const previous = readPrevious()
  // O "Personalizado" volta com o matiz e o modo lembrados no rascunho.
  if (previous?.kind === 'custom') store.activateCustom()
  else store.setPreset(previous?.kind === 'preset' ? previous.id : DEFAULT_THEME_ID)
  try {
    localStorage.removeItem(PREVIOUS_KEY)
  } catch {
    // nada a limpar
  }
}
