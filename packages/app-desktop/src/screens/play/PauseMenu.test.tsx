// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import {
  INITIAL_NETPLAY_STATUS,
  useNetplayStore,
} from '../../stores/useNetplayStore'
import { PauseMenu } from './PauseMenu'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  netplayLeave: vi.fn(),
  netplayCoreVerified: vi.fn(),
  netplaySetInputDelay: vi.fn(),
  netplaySwapSides: vi.fn(),
  alvanistaCachedStatus: vi.fn(),
  listSaveStates: vi.fn(),
  isFullscreen: vi.fn(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    netplayLeave: mocks.netplayLeave,
    netplayCoreVerified: mocks.netplayCoreVerified,
    netplaySetInputDelay: mocks.netplaySetInputDelay,
    netplaySwapSides: mocks.netplaySwapSides,
    alvanistaCachedStatus: mocks.alvanistaCachedStatus,
    listSaveStates: mocks.listSaveStates,
    isFullscreen: mocks.isFullscreen,
  }
})

describe('PauseMenu netplay integration', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.clearAllMocks()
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
    host = document.createElement('div')
    document.body.appendChild(host)
    useNetplayStore.setState({
      status: INITIAL_NETPLAY_STATUS,
      invite: null,
    })
    mocks.netplayLeave.mockResolvedValue(undefined)
    mocks.netplaySetInputDelay.mockResolvedValue(undefined)
    mocks.netplaySwapSides.mockResolvedValue(undefined)
    mocks.netplayCoreVerified.mockResolvedValue({
      coreId: 'snes9x_libretro',
      libraryVersion: '1.63',
      testedOn: '2026-12-04',
      notes: '',
    })
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: true,
      ended: false,
      offline: false,
      scopes: ['profile:read', 'netplay'],
      username: 'toy',
      avatar_url: null,
      hero_url: null,
      bio: null,
      profile_url: null,
      card: null,
      fetched_at: null,
      connected_at: 1,
      device_label: 'PC',
      save_sync: null,
    })
    mocks.listSaveStates.mockResolvedValue([])
    mocks.isFullscreen.mockResolvedValue(false)
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
    vi.restoreAllMocks()
  })

  async function mountPause(onInviteGamer = vi.fn()) {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <PauseMenu
              open
              romId="rom-1"
              coreId="snes9x_libretro"
              onInviteGamer={onInviteGamer}
              onResume={() => {}}
              onQuit={() => {}}
            />
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    await act(async () => {
      await new Promise((r) => setTimeout(r, 30))
    })
    unmount = async () => {
      await act(async () => root.unmount())
    }
  }

  it('locks states and cheats tabs during a match and shows leave', async () => {
    useNetplayStore.setState({
      status: {
        ...INITIAL_NETPLAY_STATUS,
        phase: 'running',
        sessionId: 's1',
        path: 'direct6',
        rttMs: 38,
        rollbackAvg: 1.2,
        inputDelay: 2,
        localPort: 0,
        swapSidesSupported: true,
      },
    })

    await mountPause()

    const tabs = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('[role="tab"]'),
    )
    expect(tabs.length).toBe(4)
    expect(tabs[0].disabled).toBe(true)
    expect(tabs[0].getAttribute('title')).toBe(
      'Indisponível durante a partida online',
    )
    expect(tabs[1].disabled).toBe(true)
    expect(tabs[1].getAttribute('title')).toBe(
      'Indisponível durante a partida online',
    )
    expect(tabs[2].disabled).toBe(false)

    expect(document.body.textContent).toContain(
      'Conexão direta (IPv6), 38 ms, rollback médio 1.2',
    )

    const swapBtn = document.body.querySelector<HTMLButtonElement>(
      '[data-testid="netplay-swap-sides"]',
    )
    expect(swapBtn).toBeTruthy()
    expect(swapBtn!.textContent).toContain('Trocar controle (você: P1)')
    await act(async () => {
      swapBtn!.click()
    })
    expect(mocks.netplaySwapSides).toHaveBeenCalledTimes(1)

    const leaveBtn = document.body.querySelector<HTMLButtonElement>(
      'button[aria-label="Sair da partida"]',
    )
    expect(leaveBtn).toBeTruthy()
    await act(async () => {
      leaveBtn!.click()
    })
    expect(mocks.netplayLeave).toHaveBeenCalledTimes(1)
  })

  it('offers Invite Gamer in idle when core is verified and account has netplay scope', async () => {
    const onInvite = vi.fn()
    await mountPause(onInvite)

    const inviteBtn = document.body.querySelector<HTMLButtonElement>(
      'button[aria-label="Convidar Gamer"]',
    )
    expect(inviteBtn).toBeTruthy()
    await act(async () => {
      inviteBtn!.click()
    })
    expect(onInvite).toHaveBeenCalledTimes(1)
  })
})
