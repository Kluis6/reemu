import type { TFunction } from 'i18next'
import { useLayoutEffect, useState, type RefObject } from 'react'
import { useTranslation } from 'react-i18next'
import { useLocation } from 'react-router-dom'
import type { Hint } from '../components/ButtonHints'
import {
  NAV_STATE_EVENT,
  engagedControl,
  isAdjustable,
  navScope,
  switchableTabs,
} from '../lib/focusNav'

/** Dicas do que cada botão faz agora: dependem do item em foco e da camada aberta,
 *  não só da tela. Um botão sem efeito não aparece. */
export function useNavHints(
  scrollRef: RefObject<HTMLElement | null>,
  showSearch: boolean,
): Hint[] {
  const { t } = useTranslation()
  const { pathname } = useLocation()
  const [hints, setHints] = useState<Hint[]>([])

  // Só depois do commit a página nova substitui as abas da anterior no DOM.
  useLayoutEffect(() => {
    const refresh = () => {
      const next = readHints(t, pathname, scrollRef.current, showSearch)
      setHints((current) =>
        current.length === next.length &&
        current.every((hint, i) => hint.glyph === next[i].glyph && hint.label === next[i].label)
          ? current
          : next,
      )
    }
    refresh()

    // Abas carregadas junto com os dados e camadas abertas via portal podem
    // mudar as dicas mesmo sem uma troca de rota ou de foco.
    let frame: number | undefined
    const scheduleRefresh = () => {
      if (frame !== undefined) return
      frame = window.requestAnimationFrame(() => {
        frame = undefined
        refresh()
      })
    }
    const observer = new MutationObserver(scheduleRefresh)
    observer.observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ['class', 'style', 'hidden', 'inert', 'role', 'disabled', 'aria-disabled', 'aria-hidden'],
    })
    window.addEventListener('focusin', scheduleRefresh)
    window.addEventListener('focusout', scheduleRefresh)
    window.addEventListener('resize', scheduleRefresh)
    window.addEventListener(NAV_STATE_EVENT, scheduleRefresh)
    return () => {
      window.removeEventListener('focusin', scheduleRefresh)
      window.removeEventListener('focusout', scheduleRefresh)
      window.removeEventListener('resize', scheduleRefresh)
      window.removeEventListener(NAV_STATE_EVENT, scheduleRefresh)
      observer.disconnect()
      if (frame !== undefined) window.cancelAnimationFrame(frame)
    }
  }, [t, pathname, scrollRef, showSearch])

  return hints
}

function readHints(
  t: TFunction,
  pathname: string,
  scroll: HTMLElement | null,
  showSearch: boolean,
): Hint[] {
  if (engagedControl()) {
    return [
      { glyph: 'DPAD', label: t('hints.adjust') },
      { glyph: 'B', label: t('hints.done') },
    ]
  }

  const focused = document.activeElement
  const scope = navScope()
  const inOverlay = scope !== document
  const hints: Hint[] = []

  const typing =
    focused instanceof HTMLTextAreaElement ||
    (focused instanceof HTMLInputElement && focused.type !== 'range' && focused.type !== 'checkbox' && focused.type !== 'radio')
  hints.push({
    glyph: 'A',
    label: t(typing ? 'hints.type' : isAdjustable(focused) ? 'hints.adjust' : 'hints.select'),
  })
  if (inOverlay) hints.push({ glyph: 'B', label: t('hints.close') })
  else if (pathname !== '/') hints.push({ glyph: 'B', label: t('hints.back') })
  if (focused?.closest('[data-nav-action]')) {
    hints.push({ glyph: 'X', label: t('hints.lightDark') })
  }
  if (showSearch && !inOverlay) hints.push({ glyph: 'Y', label: t('hints.search') })
  if (focused?.closest('[data-nav-menu]')) hints.push({ glyph: 'MENU', label: t('hints.options') })
  if (switchableTabs(scope).length > 0) hints.push({ glyph: 'LB/RB', label: t('hints.tabs') })
  if (!inOverlay && scroll && scroll.scrollHeight > scroll.clientHeight) {
    hints.push({ glyph: 'LT/RT', label: t('hints.page') })
  }
  return hints
}
