// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import type { NetplaySettings } from '../../lib/tauri'
import { SettingsNetplay } from './SettingsNetplay'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  getNetplaySettings: vi.fn<() => Promise<NetplaySettings>>(),
  setNetplaySettings: vi.fn<(s: NetplaySettings) => Promise<NetplaySettings>>(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    getNetplaySettings: mocks.getNetplaySettings,
    setNetplaySettings: mocks.setNetplaySettings,
  }
})

describe('SettingsNetplay', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.clearAllMocks()
    host = document.createElement('div')
    document.body.appendChild(host)
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
  })

  async function mountScreen() {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <SettingsNetplay />
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    await act(async () => {
      await new Promise((r) => setTimeout(r, 25))
    })
    unmount = async () => {
      await act(async () => root.unmount())
    }
  }

  it('loads the settings and saves a change', async () => {
    mocks.getNetplaySettings.mockResolvedValue({
      inputDelay: 0,
      relayOnly: false,
      showHud: true,
    })
    mocks.setNetplaySettings.mockImplementation(async (next) => next)

    await mountScreen()

    expect(host.textContent).toContain('Jogo online')
    const switches = host.querySelectorAll<HTMLInputElement>(
      'input[type="checkbox"]',
    )
    expect(switches.length).toBe(2)
    expect(switches[0].checked).toBe(false)
    expect(switches[1].checked).toBe(true)

    await act(async () => {
      switches[0].click()
      await new Promise((r) => setTimeout(r, 15))
    })

    expect(mocks.setNetplaySettings).toHaveBeenCalledWith({
      inputDelay: 0,
      relayOnly: true,
      showHud: true,
    })
  })
})
