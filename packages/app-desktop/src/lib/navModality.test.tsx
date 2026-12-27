// @vitest-environment happy-dom
import { BreadcrumbButton, Button, FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it } from 'vitest'
import { BUTTON_STYLE_HOOKS } from '../styles/buttonHooks'
import { bindNavFocus, focusFromNav, inNavMode, markNavFocus, NAV_FOCUS_ATTR } from './focusNav'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

it('controle e teclado compartilham o indicador do Fluent e o mouse o desliga', async () => {
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const unbind = bindNavFocus()
  try {
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme} customStyleHooks_unstable={BUTTON_STYLE_HOOKS}>
          <Button>Voltar</Button>
          <BreadcrumbButton>Configurações</BreadcrumbButton>
        </FluentProvider>,
      )
    })
    const [back, settings] = host.querySelectorAll('button')
    const pointer = () => back.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, buttons: 1, clientX: 10 }))
    pointer()
    back.focus()
    expect(back.hasAttribute('data-fui-focus-visible')).toBe(false)
    markNavFocus('gamepad')
    focusFromNav(back)
    expect(back.hasAttribute('data-fui-focus-visible')).toBe(true)
    focusFromNav(settings)
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(document.documentElement.getAttribute(NAV_FOCUS_ATTR)).toBe('gamepad')
    expect(settings.hasAttribute('data-fui-focus-visible')).toBe(true)
    expect(back.hasAttribute('data-fui-focus-visible')).toBe(false)
    expect(inNavMode()).toBe(true)
    pointer()
    expect(inNavMode()).toBe(false)
    expect(document.documentElement.hasAttribute(NAV_FOCUS_ATTR)).toBe(false)
    expect(settings.hasAttribute('data-fui-focus-visible')).toBe(false)
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab' }))
    back.focus()
    expect(back.hasAttribute('data-fui-focus-visible')).toBe(true)
    expect(inNavMode()).toBe(false)
  } finally {
    unbind()
    await act(async () => root.unmount())
    host.remove()
  }
})
