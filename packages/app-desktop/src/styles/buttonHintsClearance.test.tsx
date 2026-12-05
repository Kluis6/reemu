// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { FullscreenDialog } from '../components/FullscreenDialog'
import indexCss from '../index.css?inline'
import messagesSource from '../screens/Messages.tsx?raw'
import appearanceSource from '../screens/settings/SettingsAppearance.tsx?raw'
import { PAGE_PAD_B } from './metrics'
import { useDetailStyles } from './xbox'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

function collectGriffelCss(): string {
  return [...document.head.querySelectorAll('style')]
    .flatMap((s) => {
      const rules = s.sheet ? [...s.sheet.cssRules].map((r) => r.cssText) : []
      return rules.length > 0 ? rules : [s.textContent ?? '']
    })
    .join('\n')
}

function DetailProbe() {
  const s = useDetailStyles()
  return <div data-testid="detail-root" className={s.root} />
}

describe('folga inferior para ButtonHints (canto inferior direito)', () => {
  let host: HTMLDivElement | null = null
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.spyOn(Element.prototype, 'animate').mockImplementation(
      () =>
        ({
          cancel: () => {},
          finish: () => {},
          play: () => {},
          pause: () => {},
          addEventListener: () => {},
          removeEventListener: () => {},
          finished: Promise.resolve(),
          onfinish: null,
          oncancel: null,
        }) as unknown as Animation,
    )
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host?.remove()
    host = null
    vi.restoreAllMocks()
  })

  it('useDetailStyles.root devolve a folga de PAGE_PAD_B quando .reemu-hints está visível', async () => {
    host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <DetailProbe />
        </FluentProvider>,
      )
    })
    unmount = () => act(async () => root.unmount())

    const el = host.querySelector('[data-testid="detail-root"]')!
    const classes = [...el.classList]
    const css = collectGriffelCss()

    // Nenhuma regra de fallback quebrada com "pxpx".
    expect(css).not.toContain('pxpx')

    // Regra válida de ancestral (`.reemu-app:has(.reemu-hints) .<classe>`),
    // sem duplicar a classe como descendente (`.<classe> .<classe>`).
    const matchingMarginZero = classes.some((cls) =>
      new RegExp(`\\.reemu-app:has\\(\\.reemu-hints\\)\\s+\\.${cls}\\s*\\{\\s*margin-bottom:\\s*0`).test(css),
    )
    const matchingMinHeight = classes.some((cls) =>
      new RegExp(`\\.reemu-app:has\\(\\.reemu-hints\\)\\s+\\.${cls}\\s*\\{\\s*min-height:[^}]*--reemuScrollPadB,\\s*${PAGE_PAD_B}px`).test(css),
    )
    expect(matchingMarginZero).toBe(true)
    expect(matchingMinHeight).toBe(true)
  })

  it('FullscreenDialog reserva folga inferior para .reemu-hints', async () => {
    host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <FullscreenDialog open onClose={() => {}} title="Editar" actions={<button type="button">Salvar</button>}>
            <div>conteudo</div>
          </FullscreenDialog>
        </FluentProvider>,
      )
    })
    unmount = () => act(async () => root.unmount())

    const surface = document.body.querySelector('.fui-DialogSurface')!
    expect(surface).toBeTruthy()
    const classes = [...surface.classList]
    const css = collectGriffelCss()
    const matchingPadBottom = classes.some((cls) =>
      new RegExp(`html:has\\(\\.reemu-hints\\)\\s+\\.${cls}\\s*\\{\\s*padding-bottom:[^}]*${PAGE_PAD_B}px`).test(css),
    )
    expect(matchingPadBottom).toBe(true)
  })

  it('area bleed de RomDetail aplica padding-bottom e scroll-padding-bottom com --reemuScrollPadB', () => {
    const match = indexCss.match(/html \[data-nav-content="bleed"\]\s*\{([^}]*)\}/)
    expect(match).toBeTruthy()
    const body = match![1]
    expect(body).toContain('padding-bottom: calc(var(--reemuScrollPadB) + var(--reemuInsetY))')
    expect(body).toContain('scroll-padding-bottom: calc(var(--reemuScrollPadB) + var(--reemuInsetY))')
  })

  it('seletores :global(.reemu-app:has(.reemu-hints)) não usam "&" final (que o Griffel duplica)', () => {
    expect(messagesSource).not.toContain("':global(.reemu-app:has(.reemu-hints)) &'")
    expect(messagesSource).toContain("':global(.reemu-app:has(.reemu-hints))'")
    expect(appearanceSource).toContain('":global(.reemu-app:has(.reemu-hints))"')
  })
})
