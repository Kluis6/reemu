// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import type { NetplayInviteDto } from '../../lib/tauri'
import {
  INITIAL_NETPLAY_STATUS,
  useNetplayStore,
} from '../../stores/useNetplayStore'
import { NetplayInviteDialog } from './NetplayInviteDialog'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  netplayAccept: vi.fn(),
  netplayDecline: vi.fn(),
  listInstalledCores: vi.fn(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    netplayAccept: mocks.netplayAccept,
    netplayDecline: mocks.netplayDecline,
    listInstalledCores: mocks.listInstalledCores,
  }
})

function sampleInvite(patch: Partial<NetplayInviteDto> = {}): NetplayInviteDto {
  return {
    sessionId: 's-1',
    host: { alvaId: 'alva_h', username: 'toy', avatarUrl: null },
    gameTitle: 'Super Metroid',
    system: 'snes',
    coreId: 'snes9x_libretro',
    coreVersion: '1.63',
    hasContent: true,
    romId: 'rom-1',
    romOffer: false,
    expiresAt: new Date(Date.now() + 60_000).toISOString(),
    ...patch,
  }
}

function LocationProbe({ onPath }: { onPath: (p: string) => void }) {
  const loc = useLocation()
  onPath(`${loc.pathname}${loc.search}`)
  return null
}

describe('NetplayInviteDialog', () => {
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
    mocks.netplayAccept.mockResolvedValue({
      ...INITIAL_NETPLAY_STATUS,
      phase: 'connecting',
    })
    mocks.netplayDecline.mockResolvedValue(undefined)
    mocks.listInstalledCores.mockResolvedValue([
      { coreId: 'snes9x_libretro', version: '1.63', installedAt: 1 },
    ])
  })

  afterEach(async () => {
    vi.useRealTimers()
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
    vi.restoreAllMocks()
  })

  async function mountAt(initialEntry: string, onPath: (p: string) => void = () => {}) {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <MemoryRouter initialEntries={[initialEntry]}>
              <LocationProbe onPath={onPath} />
              <NetplayInviteDialog />
            </MemoryRouter>
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    unmount = async () => {
      await act(async () => root.unmount())
    }
  }

  it('disables accept when the guest does not have the game', async () => {
    useNetplayStore.setState({
      invite: sampleInvite({ hasContent: false, romId: null }),
    })
    await mountAt('/')
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(document.body.textContent).toContain(
      'Você não tem este jogo na biblioteca.',
    )
    const acceptBtn = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).find((b) => b.textContent?.trim() === 'Aceitar')
    expect(acceptBtn).toBeTruthy()
    expect(acceptBtn!.disabled).toBe(true)
  })

  it('allows accepting an offered temporary ROM with live progress and navigates to ephemeral play', async () => {
    let resolveAccept!: (value: unknown) => void
    mocks.netplayAccept.mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveAccept = resolve
        }),
    )
    useNetplayStore.setState({
      invite: sampleInvite({
        hasContent: false,
        romId: null,
        romOffer: true,
      }),
    })

    let currentRoute = '/'
    await mountAt('/', (p) => {
      currentRoute = p
    })
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(document.body.textContent).toContain(
      'Cópia temporária oferecida para esta partida.',
    )
    expect(document.body.textContent).toContain(
      'não entra na sua biblioteca, não grava save (.srm)',
    )

    const acceptBtn = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).find(
      (b) => b.textContent?.trim() === 'Aceitar e receber para esta partida',
    )
    expect(acceptBtn).toBeTruthy()
    expect(acceptBtn!.disabled).toBe(false)

    await act(async () => {
      acceptBtn!.click()
    })
    expect(mocks.netplayAccept).toHaveBeenCalledWith('s-1')

    // Simula `useNetplayEvents` limpando `invite` ao entrar em `connecting` e
    // enviando progresso de download da ROM.
    await act(async () => {
      useNetplayStore.setState({
        invite: null,
        status: {
          ...INITIAL_NETPLAY_STATUS,
          phase: 'connecting',
          transfer: { received: 2 * 1024 * 1024, total: 4 * 1024 * 1024 },
          transferKind: 'rom',
        },
      })
    })

    expect(document.body.textContent).toContain(
      'Recebendo jogo para esta partida: 2.0 MB / 4.0 MB (50%)',
    )

    await act(async () => {
      resolveAccept({
        ...INITIAL_NETPLAY_STATUS,
        phase: 'connecting',
      })
      await new Promise((r) => setTimeout(r, 15))
    })

    expect(currentRoute).toBe(
      '/play/__netplay_ephemeral__?core=snes9x_libretro',
    )
  })

  it('accepts directly when already on the same game and navigates otherwise', async () => {
    useNetplayStore.setState({ invite: sampleInvite() })
    let currentRoute = '/play/rom-1'
    await mountAt('/play/rom-1', (p) => {
      currentRoute = p
    })
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20))
    })

    const acceptBtn = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).find((b) => b.textContent?.trim() === 'Aceitar')
    expect(acceptBtn).toBeTruthy()
    await act(async () => {
      acceptBtn!.click()
    })
    expect(mocks.netplayAccept).toHaveBeenCalledWith('s-1')
    expect(currentRoute).toBe('/play/rom-1')

    await unmount!()
    unmount = null
    mocks.netplayAccept.mockClear()

    useNetplayStore.setState({ invite: sampleInvite() })
    await mountAt('/', (p) => {
      currentRoute = p
    })
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20))
    })

    const acceptFromHome = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).find((b) => b.textContent?.trim() === 'Aceitar')
    await act(async () => {
      acceptFromHome!.click()
    })
    expect(mocks.netplayAccept).not.toHaveBeenCalled()
    expect(currentRoute).toBe('/play/rom-1?core=snes9x_libretro')
  })

  it('declines and clears the invite', async () => {
    useNetplayStore.setState({ invite: sampleInvite() })
    await mountAt('/')
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20))
    })

    const declineBtn = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).find((b) => b.textContent?.trim() === 'Recusar')
    expect(declineBtn).toBeTruthy()

    await act(async () => {
      declineBtn!.click()
    })
    expect(mocks.netplayDecline).toHaveBeenCalledWith('s-1')
    expect(useNetplayStore.getState().invite).toBeNull()
  })

  it('closes by itself at expires_at', async () => {
    vi.useFakeTimers()
    const now = new Date('2026-12-09T22:00:00Z')
    vi.setSystemTime(now)
    useNetplayStore.setState({
      invite: sampleInvite({
        expiresAt: new Date(now.getTime() + 15_000).toISOString(),
      }),
    })

    await mountAt('/')
    expect(useNetplayStore.getState().invite).not.toBeNull()

    await act(async () => {
      vi.advanceTimersByTime(15_500)
    })
    expect(useNetplayStore.getState().invite).toBeNull()
  })
})
