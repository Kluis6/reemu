import { useEffect, useRef } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'
import {
  adjustEngaged,
  bindNavFocus,
  closeTopmostOverlay,
  cycleTab,
  disengage,
  engage,
  engagedControl,
  isAdjustable,
  markNavFocus,
  moveFocus,
  navigateBack,
  pageFocus,
  toggleRailFocus,
  topmostModalSurface,
  topmostOverlay,
  type NavDir,
} from '../lib/focusNav'
import { onMenuNav, toggleFocus } from '../lib/tauri'
import { playUiSound } from '../lib/uiPrefs'
import { useFocusStore } from '../stores/useFocusStore'
import { useSearchStore } from '../stores/useSearchStore'
import { SCREENSAVER_CONTROLLER_ACTIVITY, useScreensaverStore } from '../stores/useScreensaverStore'

/**
 * Navegação da UI no estilo console (modo Xbox) — um único listener estável
 * (montado no `RootLayout`). Setas do teclado sempre; gamepad via evento
 * `menu-nav` do backend.
 *
 * `confirm` (A) = clica o foco · `back` (B) = volta / retoma o jogo ·
 * `search` (Y / `/`) = abre a busca · `context` (☰ / tecla ContextMenu) =
 * menu de contexto do item focado · `action` (X) = ação secundária do item
 * focado, entregue como o evento `reemu-action` (ver `REEMU_ACTION`) que
 * sobe a partir do foco. No `/play/:id` só age com o jogo pausado.
 */
/** Evento da ação secundária (X do controle), disparado no elemento focado
 *  e borbulhando — quem tem uma ação secundária escuta no próprio elemento. */
export const REEMU_ACTION = 'reemu-action'

/** B do controle no onboarding: volta um passo do fluxo (a tela escuta este
 *  evento na `window`) em vez de voltar no histórico. */
export const REEMU_ONBOARDING_BACK = 'reemu-onboarding-back'

/** LB/RB do controle no jogo: aba anterior (`detail: -1`) ou próxima (`detail: 1`),
 *  disparado na `window` — o menu de pausa escuta. Fora do jogo, `cycleTab` troca
 *  a aba direto. Sem atalho de teclado (pedido do usuário). */
export const REEMU_TAB = 'reemu-tab'
const switchTab = (step: -1 | 1) =>
  window.dispatchEvent(new CustomEvent(REEMU_TAB, { detail: step }))

/** Tipos de `<input>` em que se digita texto (o A abre o teclado na tela). */
const TEXT_INPUT = new Set(['text', 'search', 'email', 'url', 'tel', 'password', 'number', ''])

/** Passo de cada pulso de rolagem do stick direito, em px. */
const SCROLL_STEP = 80

/**
 * Rola a área que contém o item focado (o primeiro ancestral que rola na
 * vertical) — ou o conteúdo principal (`[data-nav-content]`) se não houver
 * —, sem mover o foco, como o stick direito no dashboard do Xbox
 * (pedido do usuário, 2026-11-14). `dir`: -1 = cima, 1 = baixo.
 */
function scrollFocusedArea(dir: -1 | 1) {
  const scrolls = (el: Element) => {
    const oy = getComputedStyle(el).overflowY
    return (oy === 'auto' || oy === 'scroll') && el.scrollHeight > el.clientHeight
  }
  let el: Element | null = document.activeElement
  while (el && el !== document.body && !scrolls(el)) el = el.parentElement
  const target =
    el && el !== document.body ? el : document.querySelector('[data-nav-content]')
  target?.scrollBy({ top: dir * SCROLL_STEP, behavior: 'auto' })
}

/** O foco é um campo de texto editável? */
function textField(el: Element | null): HTMLInputElement | HTMLTextAreaElement | null {
  if (el instanceof HTMLTextAreaElement) return el.readOnly || el.disabled ? null : el
  if (el instanceof HTMLInputElement && TEXT_INPUT.has(el.type))
    return el.readOnly || el.disabled ? null : el
  return null
}

export function useMenuNav() {
  useEffect(bindNavFocus, [])
  const navigate = useNavigate()
  const location = useLocation()
  const focus = useFocusStore((s) => s.focus)
  const setSearchOpen = useSearchStore((s) => s.setOpen)

  const locRef = useRef(location.pathname)
  const focusRef = useRef(focus)
  useEffect(() => {
    locRef.current = location.pathname
    focusRef.current = focus
  })

  useEffect(() => {
    // A tela de jogo pergunta algo antes de o jogo abrir (o conflito do save):
    // sem core rodando, o controle e as setas navegam no diálogo e o B o fecha.
    const launchAsk = () => document.querySelector('[data-launch-ask]') !== null
    const liveSeatPlaying = () => document.querySelector('[data-live-seat-playing]') !== null
    const onPlayIdle = () =>
      (locRef.current.startsWith('/play/') && focusRef.current !== 'MenuFocused' && !launchAsk()) ||
      liveSeatPlaying()
    const findLocalSearchInput = (): HTMLInputElement | null => {
      const root: ParentNode = topmostModalSurface() ?? document
      const el = root.querySelector<HTMLInputElement>(
        'input[data-local-search]:not([disabled]), [data-local-search] input:not([disabled])',
      )
      if (!el) return null
      const style = getComputedStyle(el)
      if (style.display === 'none' || style.visibility === 'hidden') return null
      return el
    }
    const openSearch = () => {
      const local = findLocalSearchInput()
      if (local) {
        local.focus()
        return
      }
      navigate('/library')
      setSearchOpen(true)
    }
    // Pelo controle (Y): além do campo, abre o teclado na tela.
    const openSearchPad = () => {
      const local = findLocalSearchInput()
      if (local) {
        local.focus()
        useSearchStore.getState().openKeyboardFor(local)
        return
      }
      navigate('/library')
      useSearchStore.getState().setKeyboard(true)
    }
    const secondaryAction = () => {
      document.activeElement?.dispatchEvent(new CustomEvent(REEMU_ACTION, { bubbles: true }))
    }
    const contextMenu = () => {
      const el = document.activeElement as HTMLElement | null
      if (!el) return
      // O Fluent abre o menu nas coordenadas do evento; sem elas, ele ia para o
      // canto da tela, longe do item em foco.
      const box = el.getBoundingClientRect()
      el.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          view: window,
          clientX: box.left + box.width / 2,
          clientY: box.top + box.height / 2,
        }),
      )
    }

    // --- teclado (sempre) ---
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null
      const typing =
        t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable)
      if (typing) return
      if ((e.key === '/' || e.key === 'F3') && !onPlayIdle()) {
        e.preventDefault()
        openSearch()
        return
      }
      if (e.key === 'ContextMenu' && !onPlayIdle()) {
        e.preventDefault()
        contextMenu()
        return
      }
      // Teclado fora de campos de texto: Alt+SetaEsquerda, BrowserBack ou Escape
      // (quando não há modal/menu aberto tratando o próprio Escape) voltam de tela.
      if (
        (e.key === 'BrowserBack' ||
          (e.altKey && e.key === 'ArrowLeft') ||
          (e.key === 'Escape' && !e.defaultPrevented && !topmostOverlay())) &&
        !locRef.current.startsWith('/play/') &&
        !liveSeatPlaying() &&
        locRef.current !== '/onboarding' &&
        locRef.current !== '/'
      ) {
        e.preventDefault()
        playUiSound('back')
        navigateBack(navigate)
        return
      }
      const map: Record<string, NavDir> = {
        ArrowUp: 'up',
        ArrowDown: 'down',
        ArrowLeft: 'left',
        ArrowRight: 'right',
      }
      if (map[e.key] && !onPlayIdle() && !e.altKey) {
        e.preventDefault()
        moveFocus(map[e.key])
      }
    }
    window.addEventListener('keydown', onKey)

    // --- gamepad ---
    let last = 0
    let lastKind = ''
    let wakeNav = ''
    let wakeTime = 0
    const handle = (nav: string) => {
      if (onPlayIdle()) return
      window.dispatchEvent(new Event(SCREENSAVER_CONTROLLER_ACTIVITY))
      const now = performance.now()
      const screensaver = useScreensaverStore.getState()
      if (screensaver.active) {
        screensaver.dismiss()
        wakeNav = nav
        wakeTime = now
        return
      }
      // Segurar o mesmo botão ou eixo que acordou a tela não dispara comandos.
      if (nav === wakeNav && now - wakeTime < 250) {
        wakeTime = now
        return
      }
      wakeNav = ''
      // Stick direito: rola, sem mexer no foco e sem som. Antes do filtro de
      // repetição abaixo — os pulsos vêm a cada 30–140 ms (backend).
      if (nav === 'scrollUp' || nav === 'scrollDown') {
        scrollFocusedArea(nav === 'scrollUp' ? -1 : 1)
        return
      }
      // A repetição acelerada do direcional vem a cada 75 ms. O filtro de
      // 90 ms dos botões descartaria um pulso sim, outro não.
      const direction = nav === 'up' || nav === 'down' || nav === 'left' || nav === 'right'
      if (nav === lastKind && now - last < (direction ? 50 : 90)) return
      last = now
      lastKind = nav
      // A confirmação pode abrir um menu que move o foco por conta própria.
      markNavFocus('gamepad')
      // Teclado na tela aberto: ele recebe os pulsos primeiro.
      const kbd = useSearchStore.getState().keyboardNav
      if (kbd && kbd(nav)) {
        if (nav === 'confirm') playUiSound('confirm')
        else if (direction) playUiSound('move')
        return
      }

      // Seletor ou slider em ajuste: as setas mudam o valor; A ou B saem.
      // Som só fora do jogo: no menu de pausa ele continua, com o jogo parado.
      if (nav === 'confirm') playUiSound('confirm')
      else if (nav === 'back') playUiSound('back')
      else if (direction) playUiSound('move')

      if (engagedControl()) {
        if (nav === 'left' || nav === 'down') adjustEngaged(-1)
        else if (nav === 'right' || nav === 'up') adjustEngaged(1)
        else if (nav === 'confirm' || nav === 'back') disengage()
        return
      }

      switch (nav) {
        case 'confirm': {
          // Campo de texto: o A abre o teclado na tela pra ele (com o
          // controle não há outro jeito de digitar); o resto, clica.
          const field = textField(document.activeElement)
          const el = document.activeElement
          if (field) useSearchStore.getState().openKeyboardFor(field)
          else if (isAdjustable(el)) engage(el)
          else (el as HTMLElement | null)?.click()
          break
        }
        case 'back': {
          // Camada modal/menu mais ao topo (inclusive diálogos ou menus abertos
          // por cima do PauseMenu durante `/play/`): fecha sempre a camada do topo
          // primeiro. No `/play/` sem subcamada acima do PauseMenu, alterna o foco.
          const onPlay = locRef.current.startsWith('/play/') && !launchAsk()
          if (locRef.current === '/onboarding') {
            window.dispatchEvent(new CustomEvent(REEMU_ONBOARDING_BACK))
          } else if (closeTopmostOverlay(onPlay)) {
            // fechou a camada aberta do topo
          } else if (onPlay) {
            void toggleFocus().catch(() => {})
          } else if (locRef.current !== '/') {
            navigateBack(navigate)
          }
          break
        }
        case 'search':
          openSearchPad()
          break
        case 'context':
          contextMenu()
          break
        case 'action':
          secondaryAction()
          break
        case 'tabPrev':
        case 'tabNext':
          if (locRef.current.startsWith('/play/')) switchTab(nav === 'tabPrev' ? -1 : 1)
          else cycleTab(nav === 'tabPrev' ? -1 : 1)
          break
        case 'pageUp':
        case 'pageDown':
          pageFocus(nav === 'pageUp' ? -1 : 1)
          break
        case 'view':
          toggleRailFocus()
          break
        default:
          moveFocus(nav as NavDir)
      }
    }

    let disposed = false
    let dispose: (() => void) | undefined
    void onMenuNav(handle).then((d) => {
      if (disposed) d()
      else dispose = d
    })

    return () => {
      window.removeEventListener('keydown', onKey)
      disposed = true
      dispose?.()
    }
  }, [navigate, setSearchOpen])
}
