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
import { NetplayLobby } from './NetplayLobby'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  alvanistaFriends: vi.fn(),
  netplayInvite: vi.fn(),
  netplayCancel: vi.fn(),
  netplayCoreVerified: vi.fn(),
  netplaySetInputDelay: vi.fn(),
  getNetplaySettings: vi.fn(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    alvanistaFriends: mocks.alvanistaFriends,
    netplayInvite: mocks.netplayInvite,
    netplayCancel: mocks.netplayCancel,
    netplayCoreVerified: mocks.netplayCoreVerified,
    netplaySetInputDelay: mocks.netplaySetInputDelay,
    getNetplaySettings: mocks.getNetplaySettings,
  }
})

describe('NetplayLobby', () => {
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
    mocks.getNetplaySettings.mockResolvedValue({
      inputDelay: 0,
      relayOnly: false,
      showHud: true,
    })
    mocks.netplayCoreVerified.mockResolvedValue({
      coreId: 'snes9x_libretro',
      libraryVersion: '1.63',
      testedOn: '2026-12-04',
      notes: '',
      singlePort: false,
      hasRtc: false,
    })
    mocks.netplayCancel.mockResolvedValue(undefined)
    mocks.netplaySetInputDelay.mockResolvedValue(undefined)
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
    vi.restoreAllMocks()
  })

  async function renderLobby(onClose = vi.fn()) {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <NetplayLobby
              open
              onClose={onClose}
              romId="rom-1"
              coreId="snes9x_libretro"
              coreVersion="1.63"
            />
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

  it('lists online friends first and invites the chosen one', async () => {
    mocks.alvanistaFriends.mockResolvedValue([
      {
        id: 'alva_off',
        username: 'adrian',
        avatarUrl: null,
        profileUrl: 'https://www.alvanista.com/adrian',
        online: false,
        playingNow: null,
      },
      {
        id: 'alva_g',
        username: 'kess',
        avatarUrl: null,
        profileUrl: 'https://www.alvanista.com/kess',
        online: true,
        playingNow: {
          gameId: null,
          title: 'Super Metroid',
          platform: 'snes',
          customMessage: null,
        },
      },
    ])
    mocks.netplayInvite.mockResolvedValue({
      ...INITIAL_NETPLAY_STATUS,
      phase: 'hosting',
      sessionId: 's1',
    })

    await renderLobby()

    const text = document.body.textContent ?? ''
    expect(text.indexOf('kess')).toBeGreaterThan(-1)
    expect(text.indexOf('adrian')).toBeGreaterThan(text.indexOf('kess'))

    const inviteButtons = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).filter((b) => b.textContent?.trim() === 'Convidar')
    expect(inviteButtons).toHaveLength(2)

    await act(async () => {
      inviteButtons[0].click()
    })
    expect(mocks.netplayInvite).toHaveBeenCalledWith('alva_g', 'rom-1')
  })

  it('shows the waiting state with a countdown and cancel while hosting', async () => {
    mocks.alvanistaFriends.mockResolvedValue([])
    const expiresAt = new Date(Date.now() + 90_000).toISOString()
    useNetplayStore.setState({
      status: {
        ...INITIAL_NETPLAY_STATUS,
        phase: 'hosting',
        sessionId: 's1',
        role: 'host',
        peer: { alvaId: 'alva_g', username: 'kess', avatarUrl: null },
        expiresAt,
      },
      invite: null,
    })

    await renderLobby()

    expect(document.body.textContent).toContain('Esperando kess aceitar')
    expect(document.body.textContent).toMatch(/(89|90) s/)

    const cancelBtn = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).find((b) => b.textContent?.trim() === 'Cancelar')
    expect(cancelBtn).toBeTruthy()

    await act(async () => {
      cancelBtn!.click()
    })
    expect(mocks.netplayCancel).toHaveBeenCalledTimes(1)
  })

  it('surfaces invitee_busy as the friendly message', async () => {
    mocks.alvanistaFriends.mockResolvedValue([
      {
        id: 'alva_g',
        username: 'kess',
        avatarUrl: null,
        profileUrl: 'https://www.alvanista.com/kess',
        online: true,
        playingNow: null,
      },
    ])
    mocks.netplayInvite.mockRejectedValue('invitee_busy')

    await renderLobby()

    const inviteBtn = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).find((b) => b.textContent?.trim() === 'Convidar')
    expect(inviteBtn).toBeTruthy()

    await act(async () => {
      inviteBtn!.click()
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(document.body.textContent).toContain(
      'Esse Gamer já está numa partida.',
    )
  })
})
