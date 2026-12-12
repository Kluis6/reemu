import { useEffect } from 'react'
import { inputKey } from '../lib/tauri'

// Códigos que a UI usa (foco no menu, campos de texto) e não devem ir pro core.
const UI_KEYS = new Set(['Tab', 'F5', 'F12'])

// F7 é o atalho do microfone da ligação; no WebView2 (Chromium) ele também
// abriria "Ativar a navegação com cursor?". Cancela só o padrão do navegador.
const BROWSER_DEFAULT_KEYS = new Set(['F7'])

// Máscara `enum retro_mod` (`libretro-common/include/libretro.h`).
function retroModifiers(e: KeyboardEvent): number {
  let mods = 0
  if (e.shiftKey) mods |= 0x01
  if (e.ctrlKey) mods |= 0x02
  if (e.altKey) mods |= 0x04
  if (e.metaKey) mods |= 0x08
  if (e.getModifierState('NumLock')) mods |= 0x10
  if (e.getModifierState('CapsLock')) mods |= 0x20
  if (e.getModifierState('ScrollLock')) mods |= 0x40
  return mods
}

/**
 * Encaminha teclado da webview → backend (`input_key`). O Rust decide o que
 * é hotkey, o que vai pro `SET_KEYBOARD_CALLBACK` do core (Frotz, MojoZork…)
 * e o que vira RetroPad (só em `GameFocused`).
 */
export function useKeyboardInput() {
  useEffect(() => {
    const onKey = (pressed: boolean) => (e: KeyboardEvent) => {
      if (BROWSER_DEFAULT_KEYS.has(e.code)) e.preventDefault()
      if (UI_KEYS.has(e.code)) return
      // Não rouba teclado de inputs/textareas do menu.
      const t = e.target as HTMLElement | null
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable)) return
      void inputKey(e.code, pressed, e.key, retroModifiers(e), e.repeat).catch(() => {})
    }
    const down = onKey(true)
    const up = onKey(false)
    window.addEventListener('keydown', down)
    window.addEventListener('keyup', up)
    return () => {
      window.removeEventListener('keydown', down)
      window.removeEventListener('keyup', up)
    }
  }, [])
}
