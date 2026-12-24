// Idiomas da interface: pt-BR (origem), en, es — i18next + react-i18next.
//
// Uso nos componentes: `const { t } = useTranslation()` e `t('nav.home')`.
// Chaves tipadas pelo pt-BR (ver `i18next.d.ts`): chave errada não compila.
// Texto novo: some a chave no pt-BR e nos outros dois (o `Messages` e o
// teste `locales.test.ts` cobram que ninguém fique pra trás).
//
// Escolha: preferência salva (`reemu.language`: um idioma ou `auto`) →
// `auto` segue o idioma do sistema (`navigator.languages`) → sem
// correspondência, pt-BR.

import i18n, { type BackendModule } from 'i18next'
import { initReactI18next } from 'react-i18next'
import ptBR from './locales/pt-BR'
import { LANGUAGES, type Language } from './types'

export { LANGUAGES, type Language } from './types'

export type LanguagePreference = Language | 'auto'

const KEY = 'reemu.language'

/** `pt-PT`/`pt` → pt-BR, `es-MX` → es, `en-GB` → en; resto → `null`. */
export function matchLanguage(tag: string): Language | null {
  const base = tag.toLowerCase().split(/[-_]/)[0]
  if (base === 'pt') return 'pt-BR'
  if (base === 'es') return 'es'
  if (base === 'en') return 'en'
  return null
}

/** Idioma do sistema (o primeiro que suportamos da lista do navegador). */
export function systemLanguage(
  tags: readonly string[] = typeof navigator === 'undefined' ? [] : (navigator.languages ?? []),
): Language {
  for (const t of tags) {
    const m = matchLanguage(t)
    if (m) return m
  }
  return 'pt-BR'
}

export function getLanguagePreference(): LanguagePreference {
  try {
    const v = localStorage.getItem(KEY)
    if (v === 'auto' || (LANGUAGES as readonly string[]).includes(v ?? '')) {
      return v as LanguagePreference
    }
  } catch {
    // sem storage
  }
  return 'auto'
}

function resolve(pref: LanguagePreference): Language {
  return pref === 'auto' ? systemLanguage() : pref
}

/** Muda o idioma na hora e guarda a preferência. */
export async function setLanguagePreference(pref: LanguagePreference): Promise<void> {
  try {
    localStorage.setItem(KEY, pref)
  } catch {
    // sem storage: vale até fechar o app
  }
  await i18n.changeLanguage(resolve(pref))
}

/** `<html lang>` acompanha o idioma (leitor de tela, hifenização). */
function setDocumentLang(lng: string) {
  if (typeof document !== 'undefined') document.documentElement.lang = lng
}

i18n.on('languageChanged', setDocumentLang)

// Só o pt-BR (origem e fallback) vai no pacote inicial; en e es viram arquivos
// à parte e carregam quando o idioma é escolhido (i18next, "Add or load
// translations": `partialBundledLanguages` + um backend). O backend é o plugin
// mínimo do i18next (`BackendModule`, i18next 27): `read` faz o `import()`.
const LOADERS: Record<Language, () => Promise<{ default: unknown }>> = {
  'pt-BR': () => Promise.resolve({ default: ptBR }),
  en: () => import('./locales/en'),
  es: () => import('./locales/es'),
}

const lazyLocales: BackendModule = {
  type: 'backend',
  callbackApi: true,
  init() {},
  read(language, _namespace, callback) {
    const load = LOADERS[language as Language]
    if (!load) {
      callback(null, {})
      return
    }
    load().then(
      (m) => callback(null, m.default as Record<string, unknown>),
      (e: unknown) => callback(e instanceof Error ? e : String(e), null),
    )
  },
}

/** Resolve quando o idioma da preferência está carregado: o `main.tsx` espera
 *  por ele antes do 1º render, para a tela não abrir em pt-BR e trocar. */
export const i18nReady = i18n
  .use(lazyLocales)
  .use(initReactI18next)
  .init({
    resources: { 'pt-BR': { translation: ptBR } },
    partialBundledLanguages: true,
    lng: resolve(getLanguagePreference()),
    fallbackLng: 'pt-BR',
    supportedLngs: [...LANGUAGES],
    // o React já escapa o que renderiza
    interpolation: { escapeValue: false },
  })
  .then(() => setDocumentLang(i18n.language))
setDocumentLang(i18n.language)

export default i18n
