// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from '../i18n'
import type {
  DeepLinkAction,
  GuestLivePreviewDto,
  HostLiveSeatsStateDto,
} from '../lib/tauri'
import { useToastStore } from '../stores/useToastStore'
import { LiveSeatDeepLinkDialog } from './LiveSeatDeepLinkDialog'
import { LiveSeatsHostSection } from './LiveSeatsHostSection'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(Element.prototype as { animate?: unknown }).animate = undefined

const mocks = vi.hoisted(() => ({
  liveSeatsHostState: vi.fn(),
  liveSeatsAccept: vi.fn(),
  liveSeatsDecline: vi.fn(),
  liveSeatsBlock: vi.fn(),
  liveSeatsRemove: vi.fn(),
  liveSeatsRestoreControl: vi.fn(),
  liveSeatsSetRequestsOpen: vi.fn(),
  liveSeatsRestoreBackup: vi.fn(),
  liveSeatsShowRequestNotice: vi.fn().mockResolvedValue(undefined),
  onLiveSeatsHostChanged: vi.fn(),
  deepLinkTakePending: vi.fn(),
  onDeepLink: vi.fn(),
  onLiveSeatRequestChime: vi.fn(),
  alvanistaCachedStatus: vi.fn(),
  liveSeatGuestPreview: vi.fn(),
  liveSeatGuestStart: vi.fn(),
  connect: vi.fn(),
  useAlvanistaConnect: vi.fn(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    liveSeatsHostState: mocks.liveSeatsHostState,
    liveSeatsAccept: mocks.liveSeatsAccept,
    liveSeatsDecline: mocks.liveSeatsDecline,
    liveSeatsBlock: mocks.liveSeatsBlock,
    liveSeatsRemove: mocks.liveSeatsRemove,
    liveSeatsRestoreControl: mocks.liveSeatsRestoreControl,
    liveSeatsSetRequestsOpen: mocks.liveSeatsSetRequestsOpen,
    liveSeatsRestoreBackup: mocks.liveSeatsRestoreBackup,
    liveSeatsShowRequestNotice: mocks.liveSeatsShowRequestNotice,
    onLiveSeatsHostChanged: mocks.onLiveSeatsHostChanged,
    deepLinkTakePending: mocks.deepLinkTakePending,
    onDeepLink: mocks.onDeepLink,
    onLiveSeatRequestChime: mocks.onLiveSeatRequestChime,
    alvanistaCachedStatus: mocks.alvanistaCachedStatus,
    liveSeatGuestPreview: mocks.liveSeatGuestPreview,
    liveSeatGuestStart: mocks.liveSeatGuestStart,
  }
})

vi.mock('../hooks/useAlvanistaConnect', () => ({
  useAlvanistaConnect: mocks.useAlvanistaConnect,
}))

function makeHostState(over: Partial<HostLiveSeatsStateDto> = {}): HostLiveSeatsStateDto {
  return {
    available: true,
    liveId: 'live-1',
    supported: true,
    requestsOpen: true,
    ports: 4,
    canCoop: true,
    canTakeover: true,
    seats: [],
    requests: [],
    backups: [],
    ...over,
  }
}

async function mountHost(open = true) {
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () => {
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <LiveSeatsHostSection open={open} />
      </FluentProvider>,
    )
  })
  return {
    host,
    unmount: async () => {
      await act(async () => root.unmount())
      host.remove()
    },
  }
}

async function mountDeepLink() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () => {
    root.render(
      <QueryClientProvider client={qc}>
        <FluentProvider theme={webDarkTheme}>
          <MemoryRouter>
            <LiveSeatDeepLinkDialog />
          </MemoryRouter>
        </FluentProvider>
      </QueryClientProvider>,
    )
  })
  return {
    host,
    unmount: async () => {
      await act(async () => root.unmount())
      host.remove()
    },
  }
}

function button(root: ParentNode, label: string): HTMLButtonElement | undefined {
  return Array.from(root.querySelectorAll('button')).find((b) =>
    (b.textContent ?? '').trim().includes(label),
  )
}

beforeAll(async () => {
  await i18n.changeLanguage('pt-BR')
})

beforeEach(() => {
  vi.clearAllMocks()
  useToastStore.setState({ queue: [] })
  mocks.onLiveSeatsHostChanged.mockReturnValue(() => {})
  mocks.onDeepLink.mockReturnValue(() => {})
  mocks.onLiveSeatRequestChime.mockReturnValue(() => {})
  mocks.liveSeatsHostState.mockResolvedValue(makeHostState())
  mocks.deepLinkTakePending.mockResolvedValue(null)
  mocks.useAlvanistaConnect.mockReturnValue({
    connect: mocks.connect,
    cancel: vi.fn(),
    connecting: false,
    outcome: null,
  })
})

afterEach(() => {
  document.body.innerHTML = ''
})

describe('LiveSeatsHostSection', () => {
  it('renders nothing when unavailable and no backups exist', async () => {
    mocks.liveSeatsHostState.mockResolvedValue(makeHostState({ available: false }))
    const view = await mountHost()
    expect(view.host.querySelector('[data-testid="live-seats-host-section"]')).toBeNull()
    await view.unmount()
  })

  it('accepts a coop request on a chosen port and supports takeover confirmation', async () => {
    const initial = makeHostState({
      requests: [
        {
          id: 'req-coop',
          alvaId: 'alva_lu',
          username: 'lu',
          avatarUrl: null,
          mode: 'coop',
          client: 'browser',
          state: 'pending',
          port: 1,
          seatId: null,
        },
        {
          id: 'req-take',
          alvaId: 'alva_rom',
          username: 'romulo',
          avatarUrl: null,
          mode: 'takeover',
          client: 'reemu',
          state: 'pending',
          port: 0,
          seatId: null,
        },
      ],
    })
    mocks.liveSeatsHostState.mockResolvedValue(initial)
    mocks.liveSeatsAccept.mockResolvedValue(
      makeHostState({
        seats: [
          {
            seatId: 'seat-2',
            port: 2,
            mode: 'coop',
            alvaId: 'alva_lu',
            username: 'lu',
            avatarUrl: null,
          },
        ],
      }),
    )

    const view = await mountHost()
    const select = view.host.querySelector('select')!
    expect(select).toBeTruthy()
    await act(async () => {
      select.value = '2'
      select.dispatchEvent(new Event('change', { bubbles: true }))
    })
    const acceptCoop = button(view.host, 'Aceitar como P3')
    expect(acceptCoop).toBeTruthy()
    await act(async () => {
      acceptCoop!.click()
    })
    expect(mocks.liveSeatsAccept).toHaveBeenCalledWith('req-coop', 2)

    mocks.liveSeatsHostState.mockResolvedValue(initial)
    const view2 = await mountHost()
    const takeCard = view2.host.querySelector('[data-testid="live-seat-req-req-take"]')!
    const acceptTake = button(takeCard, 'Aceitar')!
    await act(async () => {
      acceptTake.click()
    })
    expect(takeCard.textContent).toContain('Retomar o controle')
    const confirmBtn = button(takeCard, 'Confirmar entrega')!
    mocks.liveSeatsAccept.mockResolvedValue(
      makeHostState({
        seats: [
          {
            seatId: 'seat-1',
            port: 0,
            mode: 'takeover',
            alvaId: 'alva_rom',
            username: 'romulo',
            avatarUrl: null,
          },
        ],
      }),
    )
    await act(async () => {
      confirmBtn.click()
    })
    expect(mocks.liveSeatsAccept).toHaveBeenCalledWith('req-take', 0)

    await view.unmount()
    await view2.unmount()
  })

  it('restores a pre-seat save backup and warns when Hardcore blocked state restore', async () => {
    mocks.liveSeatsHostState.mockResolvedValue(
      makeHostState({
        available: false,
        backups: [
          {
            backupId: 'bkp-1',
            romId: 'rom-1',
            seatId: 'seat-1',
            guestUsername: 'romulo',
            createdAtMs: 1700000000000,
            hasSram: true,
            hasState: true,
          },
        ],
      }),
    )
    mocks.liveSeatsRestoreBackup.mockResolvedValue({
      restoredSram: true,
      restoredState: false,
      hardcoreBlockedState: true,
    })

    const view = await mountHost()
    const restoreBtn = button(view.host, 'Restaurar o save de antes de @romulo')
    expect(restoreBtn).toBeTruthy()
    await act(async () => {
      restoreBtn!.click()
    })
    expect(mocks.liveSeatsRestoreBackup).toHaveBeenCalledWith('bkp-1')
    expect(useToastStore.getState().queue[0]?.message).toContain('SRAM restaurada')
    await view.unmount()
  })
})

describe('LiveSeatDeepLinkDialog', () => {
  it('requires explicit confirmation before sending a guest seat request', async () => {
    const pending: DeepLinkAction = {
      liveId: '11111111-2222-3333-4444-555555555555',
      mode: 'coop',
    }
    const preview: GuestLivePreviewDto = {
      liveId: pending.liveId,
      postId: 'post-1',
      state: 'live',
      hostAlvaId: 'alva_ed',
      hostUsername: 'edward',
      gameTitle: 'Streets of Rage 2',
      viewers: 4,
      supported: true,
      requestsOpen: true,
      canCoop: true,
      canTakeover: true,
    }
    mocks.deepLinkTakePending.mockResolvedValue(pending)
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: true,
      username: 'lu',
      scopes: ['live', 'gamelog'],
    })
    mocks.liveSeatGuestPreview.mockResolvedValue(preview)
    mocks.liveSeatGuestStart.mockResolvedValue({
      phase: 'pending',
      liveId: pending.liveId,
      hostUsername: 'edward',
      gameTitle: 'Streets of Rage 2',
      mode: 'coop',
      port: null,
      seatId: null,
      reason: null,
      whepReady: true,
    })

    const view = await mountDeepLink()
    // Wait for TanStack Query promises
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(mocks.liveSeatGuestStart).not.toHaveBeenCalled()
    expect(document.body.textContent).toContain('@edward')
    expect(document.body.textContent).toContain('Streets of Rage 2')

    const confirmBtn = button(document.body, 'Pedir para jogar')
    expect(confirmBtn).toBeTruthy()
    await act(async () => {
      confirmBtn!.click()
    })
    expect(mocks.liveSeatGuestStart).toHaveBeenCalledWith(
      pending.liveId,
      'coop',
      'edward',
      'Streets of Rage 2',
    )
    await view.unmount()
  })

  it('shows toast and system notification popup when a live seat request arrives', async () => {
    let fireChime: ((req?: { id: string; username: string; mode: string }) => void) | undefined
    mocks.onLiveSeatRequestChime.mockImplementation((cb) => {
      fireChime = cb
      return () => {}
    })
    mocks.deepLinkTakePending.mockResolvedValue(null)
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: true,
      username: 'Toy',
      scopes: ['live', 'gamelog'],
    })

    const view = await mountDeepLink()
    expect(fireChime).toBeDefined()
    await act(async () => {
      fireChime?.({ id: 'req-1', username: 'lola', mode: 'coop' })
    })

    expect(useToastStore.getState().queue[0]?.message).toContain('@lola')
    expect(mocks.liveSeatsShowRequestNotice).toHaveBeenCalledWith(
      'Pedido para jogar na live',
      expect.stringContaining('@lola'),
    )
    await view.unmount()
  })
})
