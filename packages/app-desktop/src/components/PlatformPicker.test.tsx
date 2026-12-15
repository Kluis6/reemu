// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import i18n from '../i18n'
import { PlatformPicker } from './PlatformPicker'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
// Sem `animate`, o Fluent pula a animação do popover (o happy-dom rejeita o
// cancelamento como erro não tratado; ver SettingBlock.test.tsx).
;(Element.prototype as { animate?: unknown }).animate = undefined

const OPTIONS = [
  { id: 'nes', label: 'NES', count: 3 },
  { id: 'snes', label: 'Super Nintendo', count: 5 },
]

let host: HTMLDivElement
let unmount: () => Promise<void>

async function mount(value = 'all') {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const onChange = vi.fn()
  await act(async () =>
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <PlatformPicker value={value} options={OPTIONS} total={8} onChange={onChange} />
      </FluentProvider>,
    ),
  )
  unmount = async () => {
    await act(async () => root.unmount())
    host.remove()
  }
  return onChange
}

const surface = () => document.querySelector('[data-testid="platform-picker"]')
const optionButtons = () => [...(surface()?.querySelectorAll<HTMLButtonElement>('button') ?? [])]

afterEach(async () => {
  await unmount?.()
})

describe('PlatformPicker', () => {
  it('opens a card with every platform and its game count, the current one pressed', async () => {
    await mount('snes')
    const trigger = host.querySelector('button')!
    expect(trigger.textContent).toBe('Super Nintendo')
    await act(async () => trigger.click())

    const texts = optionButtons().map((b) => b.textContent)
    expect(texts).toEqual([`${i18n.t('library.allPlatforms')}8`, 'NES3', 'Super Nintendo5'])
    const pressed = optionButtons().filter((b) => b.getAttribute('aria-pressed') === 'true')
    expect(pressed.map((b) => b.textContent)).toEqual(['Super Nintendo5'])
  })

  it('selects a platform and closes the card', async () => {
    const onChange = await mount()
    await act(async () => host.querySelector('button')!.click())
    await act(async () => optionButtons()[1].click())
    expect(onChange).toHaveBeenCalledWith('nes')
    expect(surface()).toBeNull()
  })
})
