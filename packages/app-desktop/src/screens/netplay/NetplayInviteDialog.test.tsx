// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from '../../i18n'
import { PARTIES_QUERY_KEY } from '../../hooks/useParties'
import type { NetplayInviteDto } from '../../lib/tauri'
import {
  INITIAL_NETPLAY_STATUS,
  useNetplayStore,
} from '../../stores/useNetplayStore'
import { useToastStore } from '../../stores/useToastStore'
import { emptyList, member, party } from '../parties/partyFixtures'
import { partyStartsLabel } from '../parties/partyTime'
import { NetplayInviteDialog } from './NetplayInviteDialog'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  downloadCore: vi.fn(),
  listCoreCatalog: vi.fn(),
  netplayAccept: vi.fn(),
  netplayDecline: vi.fn(),
  listInstalledCores: vi.fn(),
  partyDeclineInvite: vi.fn(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    downloadCore: mocks.downloadCore,
    listCoreCatalog: mocks.listCoreCatalog,
    netplayAccept: mocks.netplayAccept,
    netplayDecline: mocks.netplayDecline,
    listInstalledCores: mocks.listInstalledCores,
    partyDeclineInvite: mocks.partyDeclineInvite,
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
    partyId: null,
    partyMemberStatus: null,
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
    mocks.partyDeclineInvite.mockResolvedValue(undefined)
    useToastStore.setState({ queue: [] })
    mocks.downloadCore.mockResolvedValue(undefined)
    mocks.listCoreCatalog.mockResolvedValue([
      {
        coreId: 'snes9x_libretro',
        name: 'Snes9x',
        systems: 'SNES',
        license: 'Non-commercial',
        installed: false,
        hw: 'software',
        renderers: [],
        hasPrevious: false,
      },
    ])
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

  async function mountAt(
    initialEntry: string,
    onPath: (p: string) => void = () => {},
    seed?: (qc: QueryClient) => void,
  ) {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    seed?.(qc)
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

  const actionButton = (label: string) =>
    Array.from(document.body.querySelectorAll<HTMLButtonElement>('button')).find(
      (b) => b.textContent?.trim() === label,
    )
  const settle = () =>
    act(async () => {
      await new Promise((r) => setTimeout(r, 20))
    })
  /** A partida `p1` de `toy` com quem vê convidado, como `['parties']` traz. */
  const invitedParty = (startsAt: string) =>
    party({
      id: 'p1',
      startsAt,
      hostAlvaId: 'alva_h',
      viewerRole: 'guest',
      viewerStatus: 'invited',
      canPlay: false,
      members: [{ ...member('alva_h', 'host'), username: 'toy' }, member('alva_me', 'guest', 'invited')],
    })

  it('party_invite_shows_the_line_and_declines_both', async () => {
    const p = invitedParty(new Date(Date.now() + 2 * 3_600_000).toISOString())
    useNetplayStore.setState({
      invite: sampleInvite({ partyId: 'p1', partyMemberStatus: 'invited' }),
    })
    await mountAt('/', undefined, (qc) =>
      qc.setQueryData(PARTIES_QUERY_KEY, emptyList({ invites: [p] })),
    )
    await settle()

    const translate = i18n.t as unknown as (k: string, o?: Record<string, unknown>) => string
    const when = partyStartsLabel(p, Date.now(), translate)
    expect(document.body.textContent).toContain(
      i18n.t('netplay.invite.partyLine', { user: 'toy', when }),
    )
    // Convidado: "Recusar" (só o convite de agora), "Recusar a partida" e aceitar.
    expect(actionButton('Recusar')).toBeTruthy()
    expect(actionButton('Recusar a partida')).toBeTruthy()
    expect(actionButton('Aceitar')).toBeTruthy()

    await act(async () => {
      actionButton('Recusar a partida')!.click()
    })
    await vi.waitFor(() => expect(mocks.netplayDecline).toHaveBeenCalledWith('s-1'))
    expect(mocks.partyDeclineInvite).toHaveBeenCalledWith('p1')
    expect(mocks.partyDeclineInvite.mock.invocationCallOrder[0]).toBeLessThan(
      mocks.netplayDecline.mock.invocationCallOrder[0],
    )
    expect(useNetplayStore.getState().invite).toBeNull()
  })

  it('invited_member_plain_decline_keeps_the_party', async () => {
    useNetplayStore.setState({
      invite: sampleInvite({ partyId: 'p1', partyMemberStatus: 'invited' }),
    })
    await mountAt('/')
    await settle()

    await act(async () => {
      actionButton('Recusar')!.click()
    })
    expect(mocks.netplayDecline).toHaveBeenCalledWith('s-1')
    expect(mocks.partyDeclineInvite).not.toHaveBeenCalled()
    expect(useNetplayStore.getState().invite).toBeNull()
  })

  it('party_decline_failure_toasts_and_still_declines_the_netplay', async () => {
    mocks.partyDeclineInvite.mockRejectedValue(new Error('party_not_found'))
    useNetplayStore.setState({
      invite: sampleInvite({ partyId: 'p1', partyMemberStatus: 'invited' }),
    })
    await mountAt('/')
    await settle()

    await act(async () => {
      actionButton('Recusar a partida')!.click()
    })
    await vi.waitFor(() => expect(mocks.netplayDecline).toHaveBeenCalledWith('s-1'))
    expect(mocks.partyDeclineInvite).toHaveBeenCalledWith('p1')
    expect(useToastStore.getState().queue.some((x) => x.variant === 'Error')).toBe(true)
  })

  it('confirmed_member_declines_only_the_netplay', async () => {
    useNetplayStore.setState({
      invite: sampleInvite({ partyId: 'p1', partyMemberStatus: 'confirmed' }),
    })
    // Sem `['parties']` carregada: a linha curta, sem horário.
    await mountAt('/')
    await settle()

    expect(document.body.textContent).toContain(
      i18n.t('netplay.invite.partyLineShort', { user: 'toy' }),
    )
    expect(actionButton('Recusar a partida')).toBeUndefined()
    await act(async () => {
      actionButton('Recusar')!.click()
    })
    expect(mocks.netplayDecline).toHaveBeenCalledWith('s-1')
    expect(mocks.partyDeclineInvite).not.toHaveBeenCalled()
  })

  it('ephemeral_accept_in_flight_hides_decline_party', async () => {
    mocks.netplayAccept.mockImplementation(() => new Promise(() => {}))
    useNetplayStore.setState({
      invite: sampleInvite({
        hasContent: false,
        romId: null,
        romOffer: true,
        partyId: 'p1',
        partyMemberStatus: 'invited',
      }),
    })
    await mountAt('/')
    await settle()
    expect(actionButton('Recusar a partida')).toBeTruthy()

    await act(async () => {
      actionButton('Aceitar e receber para esta partida')!.click()
    })
    expect(mocks.netplayAccept).toHaveBeenCalledWith('s-1')
    expect(actionButton('Cancelar')).toBeTruthy()
    expect(actionButton('Recusar a partida')).toBeUndefined()
  })

  it('auto-installs missing core before downloading offered temporary ROM', async () => {
    mocks.listInstalledCores.mockResolvedValue([])
    let resolveDownload!: () => void
    mocks.downloadCore.mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          resolveDownload = () => {
            mocks.listInstalledCores.mockResolvedValue([
              { coreId: 'snes9x_libretro', version: '1.63', installedAt: 2 },
            ])
            resolve()
          }
        }),
    )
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
    await settle()

    expect(document.body.textContent).toContain(
      'O core snes9x_libretro não está instalado e será baixado automaticamente ao aceitar.',
    )
    const acceptBtn = actionButton(
      'Instalar core e receber para esta partida',
    )
    expect(acceptBtn).toBeTruthy()
    expect(acceptBtn!.disabled).toBe(false)

    await act(async () => {
      acceptBtn!.click()
    })
    expect(mocks.downloadCore).toHaveBeenCalledWith('snes9x_libretro')
    expect(mocks.netplayAccept).not.toHaveBeenCalled()
    expect(document.body.textContent).toContain(
      'Instalando o core snes9x_libretro...',
    )

    await act(async () => {
      resolveDownload()
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(mocks.netplayAccept).toHaveBeenCalledWith('s-1')
    expect(mocks.downloadCore.mock.invocationCallOrder[0]).toBeLessThan(
      mocks.netplayAccept.mock.invocationCallOrder[0],
    )
    expect(document.body.textContent).toContain(
      'Conectando para receber o jogo para esta partida...',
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

  it('auto-installs missing core before opening local ROM', async () => {
    mocks.listInstalledCores.mockResolvedValue([])
    mocks.downloadCore.mockImplementation(async () => {
      mocks.listInstalledCores.mockResolvedValue([
        { coreId: 'snes9x_libretro', version: '1.63', installedAt: 2 },
      ])
    })

    useNetplayStore.setState({ invite: sampleInvite() })

    let currentRoute = '/'
    await mountAt('/', (p) => {
      currentRoute = p
    })
    await settle()

    const acceptBtn = actionButton('Instalar core e aceitar')
    expect(acceptBtn).toBeTruthy()
    expect(acceptBtn!.disabled).toBe(false)

    await act(async () => {
      acceptBtn!.click()
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(mocks.downloadCore).toHaveBeenCalledWith('snes9x_libretro')
    expect(mocks.netplayAccept).not.toHaveBeenCalled()
    expect(currentRoute).toBe('/play/rom-1?core=snes9x_libretro')
  })

  it('keeps invite open for retry when core installation fails', async () => {
    mocks.listInstalledCores.mockResolvedValue([])
    mocks.downloadCore.mockRejectedValueOnce(new Error('network timeout'))

    useNetplayStore.setState({
      invite: sampleInvite({
        hasContent: false,
        romId: null,
        romOffer: true,
      }),
    })

    await mountAt('/')
    await settle()

    const acceptBtn = actionButton(
      'Instalar core e receber para esta partida',
    )
    expect(acceptBtn).toBeTruthy()

    await act(async () => {
      acceptBtn!.click()
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(mocks.downloadCore).toHaveBeenCalledWith('snes9x_libretro')
    expect(mocks.netplayAccept).not.toHaveBeenCalled()
    expect(useNetplayStore.getState().invite).not.toBeNull()
    expect(
      useToastStore.getState().queue.some((x) => x.variant === 'Error'),
    ).toBe(true)
    expect(
      actionButton('Instalar core e receber para esta partida')!.disabled,
    ).toBe(false)
  })

  it('cancels invite cleanly if user declines while core is downloading', async () => {
    mocks.listInstalledCores.mockResolvedValue([])
    let resolveDownload!: () => void
    mocks.downloadCore.mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          resolveDownload = resolve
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
    await settle()

    await act(async () => {
      actionButton('Instalar core e receber para esta partida')!.click()
    })
    expect(mocks.downloadCore).toHaveBeenCalledWith('snes9x_libretro')

    await act(async () => {
      actionButton('Cancelar')!.click()
    })
    expect(mocks.netplayDecline).toHaveBeenCalledWith('s-1')
    expect(useNetplayStore.getState().invite).toBeNull()

    await act(async () => {
      resolveDownload()
      await new Promise((r) => setTimeout(r, 20))
    })
    expect(mocks.netplayAccept).not.toHaveBeenCalled()
    expect(currentRoute).toBe('/')
  })

  it('disables accept with manual warning when missing core is not in catalog', async () => {
    mocks.listInstalledCores.mockResolvedValue([])
    mocks.listCoreCatalog.mockResolvedValue([])

    useNetplayStore.setState({ invite: sampleInvite() })
    await mountAt('/')
    await settle()

    expect(document.body.textContent).toContain(
      'Instale o core snes9x_libretro para aceitar.',
    )
    const acceptBtn = actionButton('Aceitar')
    expect(acceptBtn).toBeTruthy()
    expect(acceptBtn!.disabled).toBe(true)
  })
})
