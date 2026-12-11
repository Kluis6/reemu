// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import type { AlvanistaStatus, NetplaySettings } from '../../lib/tauri'
import { SettingsNetplay } from './SettingsNetplay'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn<() => Promise<AlvanistaStatus>>(),
  alvanistaConnect:
    vi.fn<
      (
        lang: string,
        saves?: boolean,
        scopes?: string[],
      ) => Promise<AlvanistaStatus>
    >(),
  getNetplaySettings: vi.fn<() => Promise<NetplaySettings>>(),
  setNetplaySettings: vi.fn<(s: NetplaySettings) => Promise<NetplaySettings>>(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    alvanistaCachedStatus: mocks.alvanistaCachedStatus,
    alvanistaConnect: mocks.alvanistaConnect,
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

  it('loads the settings, shows the authorize button when scope is missing, and saves changes', async () => {
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: true,
      ended: false,
      offline: false,
      username: 'toymak3r',
      avatar_url: null,
      hero_url: null,
      bio: null,
      profile_url: null,
      card: null,
      fetched_at: 1,
      connected_at: 1,
      device_label: 'ReEmu',
      save_sync: true,
      scopes: ['profile:read'],
    })
    mocks.alvanistaConnect.mockResolvedValue({
      connected: true,
      ended: false,
      offline: false,
      username: 'toymak3r',
      avatar_url: null,
      hero_url: null,
      bio: null,
      profile_url: null,
      card: null,
      fetched_at: 2,
      connected_at: 1,
      device_label: 'ReEmu',
      save_sync: true,
      scopes: ['profile:read', 'netplay', 'friends:read'],
    })
    mocks.getNetplaySettings.mockResolvedValue({
      inputDelay: 0,
      relayOnly: false,
      showHud: true,
      romOfferDefault: false,
    })
    mocks.setNetplaySettings.mockImplementation(async (next) => next)

    await mountScreen()

    expect(host.textContent).toContain('Jogo online')
    const switches = host.querySelectorAll<HTMLInputElement>(
      'input[type="checkbox"]',
    )
    expect(switches.length).toBe(3)
    expect(switches[0].checked).toBe(false)
    expect(switches[1].checked).toBe(true)
    expect(switches[2].checked).toBe(false)

    await act(async () => {
      switches[0].click()
      await new Promise((r) => setTimeout(r, 15))
    })

    expect(mocks.setNetplaySettings).toHaveBeenCalledWith({
      inputDelay: 0,
      relayOnly: true,
      showHud: true,
      romOfferDefault: false,
    })

    await act(async () => {
      switches[2].click()
      await new Promise((r) => setTimeout(r, 15))
    })

    expect(mocks.setNetplaySettings).toHaveBeenCalledWith({
      inputDelay: 0,
      relayOnly: true,
      showHud: true,
      romOfferDefault: true,
    })

    const authBtn = Array.from(
      host.querySelectorAll<HTMLButtonElement>('button'),
    ).find((b) => b.textContent?.trim() === 'Autorizar jogar online')
    expect(authBtn).toBeTruthy()

    await act(async () => {
      authBtn!.click()
      await new Promise((r) => setTimeout(r, 15))
    })

    expect(mocks.alvanistaConnect).toHaveBeenCalledWith('pt-BR', false, [
      'netplay',
      'friends:read',
    ])
  })
})
