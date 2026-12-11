// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { AlvanistaStatus, PartyDto, PartyListDto } from '../../lib/tauri'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const api = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn(),
  partyList: vi.fn(),
  partyBoard: vi.fn(),
  listRoms: vi.fn(),
  listInstalledCores: vi.fn(),
  listSystemCores: vi.fn(),
  netplayCoreVerified: vi.fn(),
  partyArmLaunch: vi.fn(),
  partySetRom: vi.fn(),
  partyCancel: vi.fn(),
  partyAcceptInvite: vi.fn(),
  partyDeclineInvite: vi.fn(),
  partyJoin: vi.fn(),
  partyOpenPost: vi.fn(),
  partyReschedule: vi.fn(),
}))
vi.mock('../../lib/tauri', async (orig) => ({ ...(await orig<typeof import('../../lib/tauri')>()), ...api }))

import i18n from '../../i18n'
import { ALVANISTA_CACHED_KEY } from '../../hooks/useEffectiveProfile'
import { usePartiesStore } from '../../stores/usePartiesStore'
import { useRealtimeStore } from '../../stores/useRealtimeStore'
import { PartiesTab } from './PartiesTab'
import { emptyList, member, party, romEntry } from './partyFixtures'

const H = 3_600_000
const STATUS = {
  connected: true,
  username: 'me',
  ended: false,
  scopes: ['profile:read', 'friends:read', 'netplay'],
} as unknown as AlvanistaStatus

const bruno = { ...member('alva_you', 'guest', 'invited'), username: 'bruno' }
const hosting = (over: Partial<PartyDto> = {}) =>
  party({ id: 'p1', romId: 'r1', canPlay: true, members: [member('alva_me', 'host'), bruno], ...over })
const invite = party({
  id: 'p2',
  hostAlvaId: 'alva_ana',
  viewerRole: 'guest',
  viewerStatus: 'invited',
  canPlay: false,
  members: [{ ...member('alva_ana', 'host'), username: 'ana' }, member('alva_me', 'guest', 'invited')],
  game: { ...party().game, title: 'Chrono Trigger' },
})

const SNES_CORE = {
  coreId: 'snes9x_libretro',
  name: 'Snes9x',
  version: '',
  extensions: ['sfc'],
  renderBackend: null,
  systems: ['snes'],
}

let host: HTMLDivElement
let unmount: (() => Promise<void>) | null = null
let lastLocation: { pathname: string; search: string; state: unknown } | null = null

function Where() {
  const loc = useLocation()
  useEffect(() => {
    lastLocation = { pathname: loc.pathname, search: loc.search, state: loc.state }
  }, [loc])
  return null
}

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
  lastLocation = null
  api.alvanistaCachedStatus.mockResolvedValue(STATUS)
  api.partyList.mockResolvedValue(emptyList({ hosting: [hosting()], invites: [invite] }))
  api.partyBoard.mockResolvedValue([])
  api.listRoms.mockResolvedValue([
    romEntry('r1', { title: 'Super Game (USA)' }),
    romEntry('r2', { title: 'Super Game (Europe)' }),
    romEntry('r3', { title: 'Nes Game', systemId: 'nes', filePath: 'C:/jogos/r3.nes' }),
  ])
  api.listInstalledCores.mockResolvedValue([SNES_CORE])
  api.listSystemCores.mockResolvedValue({})
  // "Jogar com" só abre com um core verificado para netplay.
  api.netplayCoreVerified.mockImplementation(async (coreId: string) => ({
    coreId,
    libraryVersion: '1',
    testedOn: '2026-12-04',
    notes: '',
    singlePort: false,
    hasRtc: false,
  }))
  api.partyArmLaunch.mockResolvedValue(undefined)
  api.partySetRom.mockResolvedValue(undefined)
  api.partyCancel.mockResolvedValue(undefined)
  api.partyAcceptInvite.mockResolvedValue(undefined)
  api.partyDeclineInvite.mockResolvedValue(undefined)
  api.partyJoin.mockResolvedValue('requested')
  api.partyOpenPost.mockResolvedValue(undefined)
  api.partyReschedule.mockImplementation(async () => hosting())
  usePartiesStore.setState({ pendingInvite: null, statusById: {} })
  useRealtimeStore.setState({ selfId: 'alva_me' })
  host = document.createElement('div')
  document.body.appendChild(host)
})
afterEach(async () => {
  await unmount?.()
  unmount = null
  host.remove()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

async function mount(list?: PartyListDto) {
  if (list) api.partyList.mockResolvedValue(list)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  qc.setQueryData(ALVANISTA_CACHED_KEY, STATUS)
  const root = createRoot(host)
  await act(async () =>
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <QueryClientProvider client={qc}>
          <MemoryRouter initialEntries={['/rede?aba=partidas']}>
            <Where />
            <Routes>
              <Route path="/rede" element={<PartiesTab pane="" />} />
              <Route path="/play/:romId" element={<div data-testid="playing" />} />
            </Routes>
          </MemoryRouter>
        </QueryClientProvider>
      </FluentProvider>,
    ),
  )
  unmount = async () => {
    await act(async () => root.unmount())
  }
}

const text = () => document.body.textContent ?? ''
const buttons = () => [...document.body.querySelectorAll<HTMLButtonElement>('button')]
const button = (label: string) => buttons().find((b) => b.textContent === label)
const subTab = (label: string) =>
  [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find((b) =>
    b.textContent?.startsWith(label),
  )
const playLabel = i18n.t('parties.actions.play', { user: 'bruno' })

describe('PartiesTab', () => {
  it('upcoming shows the hosted party waiting for the invitee', async () => {
    await mount()
    await vi.waitFor(() => expect(text()).toContain(i18n.t('parties.chip.waiting', { user: 'bruno' })))
    expect(text()).toContain('Super Game')
    expect(text()).not.toContain('Chrono Trigger')
  })

  it('the invites sub-tab carries the count and lists the invite', async () => {
    await mount()
    await vi.waitFor(() => expect(subTab(i18n.t('parties.sub.invites'))).toBeTruthy())
    await vi.waitFor(() => expect(subTab(i18n.t('parties.sub.invites'))?.textContent).toContain('1'))
    await act(async () => subTab(i18n.t('parties.sub.invites'))!.click())
    await vi.waitFor(() => expect(text()).toContain('Chrono Trigger'))
    expect(button(i18n.t('parties.actions.accept'))).toBeTruthy()
    await act(async () => button(i18n.t('parties.actions.accept'))!.click())
    expect(api.partyAcceptInvite).toHaveBeenCalledWith('p2')
  })

  it('play navigates with the party intent and leaves the arming to the play screen', async () => {
    await mount()
    await vi.waitFor(() => expect(button(playLabel)?.disabled).toBe(false))
    await act(async () => button(playLabel)!.click())
    await vi.waitFor(() => expect(lastLocation?.pathname).toBe('/play/r1'))
    expect(lastLocation?.search).toBe('?core=snes9x_libretro')
    expect((lastLocation!.state as { netplay: unknown }).netplay).toEqual({
      kind: 'host',
      partyId: 'p1',
      inviteAlvaId: 'alva_you',
    })
    expect(api.partyArmLaunch).not.toHaveBeenCalled()
  })

  it('a saved ROM gone from the library opens Qual ROM? with only the party system', async () => {
    await mount(emptyList({ hosting: [hosting({ romId: 'r_gone' })] }))
    await vi.waitFor(() => expect(button(playLabel)?.disabled).toBe(false))
    await act(async () => button(playLabel)!.click())
    await vi.waitFor(() => expect(text()).toContain(i18n.t('parties.whichRom.title')))
    expect(lastLocation?.pathname).toBe('/rede')
    expect(text()).toContain('Super Game (USA)')
    expect(text()).toContain('Super Game (Europe)')
    expect(text()).not.toContain('Nes Game')
    const europe = buttons().find((b) => b.textContent?.startsWith('Super Game (Europe)'))!
    await act(async () => europe.click())
    expect(api.partySetRom).toHaveBeenCalledWith('p1', 'r2')
    await vi.waitFor(() => expect(lastLocation?.pathname).toBe('/play/r2'))
  })

  it('Qual ROM? without a ROM of the system says so', async () => {
    await mount(emptyList({ hosting: [hosting({ romId: null, game: { ...party().game, system: 'n64' } })] }))
    await vi.waitFor(() => expect(button(playLabel)?.disabled).toBe(false))
    await act(async () => button(playLabel)!.click())
    await vi.waitFor(() =>
      expect(text()).toContain(i18n.t('parties.whichRom.none', { system: 'Nintendo 64' })),
    )
  })

  it('a live party reads Ao vivo even when the local clock says it starts later', async () => {
    await mount(emptyList({ hosting: [hosting({ status: 'live', startsAt: new Date(Date.now() + 5 * H).toISOString() })] }))
    await vi.waitFor(() => expect(text()).toContain(i18n.t('parties.status.live')))
    expect(text()).not.toContain(i18n.t('parties.startsIn', { when: '' }).trim())
  })

  it('the card shows the store status: a closed party never goes back to live', async () => {
    usePartiesStore.setState({ statusById: { p1: 'closed' } })
    await mount(emptyList({ hosting: [hosting({ status: 'live' })] }))
    await vi.waitFor(() => expect(text()).toContain(i18n.t('parties.status.closed')))
    expect(text()).not.toContain(i18n.t('parties.chip.live'))
    expect(button(playLabel)).toBeUndefined()
  })

  it('an empty upcoming list points to the library', async () => {
    await mount(emptyList())
    await vi.waitFor(() => expect(text()).toContain(i18n.t('parties.empty')))
    expect(text()).toContain(i18n.t('parties.emptyHint'))
    await act(async () => button(i18n.t('parties.goToLibrary'))!.click())
    expect(lastLocation?.pathname).toBe('/')
  })

  it('the board lists network parties that are not mine and asks to join', async () => {
    api.partyBoard.mockResolvedValue([
      hosting(),
      party({
        id: 'p5',
        hostAlvaId: 'alva_carla',
        viewerRole: null,
        viewerStatus: null,
        canPlay: false,
        members: [{ ...member('alva_carla', 'host'), username: 'carla' }],
        game: { ...party().game, title: 'Street Fighter II' },
      }),
    ])
    await mount()
    await vi.waitFor(() => expect(text()).toContain(i18n.t('parties.sections.board')))
    expect(text()).toContain('Street Fighter II')
    await act(async () => button(i18n.t('parties.actions.join'))!.click())
    expect(api.partyJoin).toHaveBeenCalledWith('p5', null)
  })

  it('cancel asks first and then cancels', async () => {
    const confirm = vi.fn(() => true)
    vi.stubGlobal('confirm', confirm)
    await mount()
    await vi.waitFor(() => expect(button(playLabel)).toBeTruthy())
    const more = document.body.querySelector<HTMLButtonElement>(
      `button[aria-label="${i18n.t('parties.actions.more')}"]`,
    )!
    await act(async () => more.click())
    await vi.waitFor(() => expect(text()).toContain(i18n.t('parties.actions.cancel')))
    const item = [...document.body.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
      (el) => el.textContent === i18n.t('parties.actions.cancel'),
    )!
    await act(async () => item.click())
    expect(confirm).toHaveBeenCalledWith(i18n.t('parties.confirmCancel'))
    expect(api.partyCancel).toHaveBeenCalledWith('p1')
  })

  async function openMenuItem(label: string) {
    await vi.waitFor(() => expect(button(playLabel)).toBeTruthy())
    const more = document.body.querySelector<HTMLButtonElement>(
      `button[aria-label="${i18n.t('parties.actions.more')}"]`,
    )!
    await act(async () => more.click())
    await vi.waitFor(() => expect(text()).toContain(label))
    const item = [...document.body.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
      (el) => el.textContent === label,
    )!
    await act(async () => item.click())
  }

  it('open on Alvanista goes through the post command, never a fixed URL', async () => {
    await mount()
    await openMenuItem(i18n.t('parties.actions.openInAlvanista'))
    expect(api.partyOpenPost).toHaveBeenCalledWith('post1')
  })

  it('reschedule sends only what changed (here the note)', async () => {
    await mount()
    await openMenuItem(i18n.t('parties.actions.reschedule'))
    await vi.waitFor(() => expect(text()).toContain(i18n.t('parties.reschedule.title')))
    const note = document.body.querySelector<HTMLTextAreaElement>('textarea')!
    await act(async () => {
      const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!
      setter.call(note, 'traz o controle')
      note.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await act(async () => button(i18n.t('common.save'))!.click())
    expect(api.partyReschedule).toHaveBeenCalledWith('p1', null, 'traz o controle')
  })

  it('reschedule sends the new time the person picked', async () => {
    await mount()
    await openMenuItem(i18n.t('parties.actions.reschedule'))
    await vi.waitFor(() => expect(document.body.querySelector('input[type="datetime-local"]')).toBeTruthy())
    const input = document.body.querySelector<HTMLInputElement>('input[type="datetime-local"]')!
    const target = new Date(Date.now() + 2 * 24 * H)
    target.setSeconds(0, 0)
    const pad = (n: number) => String(n).padStart(2, '0')
    const local = `${target.getFullYear()}-${pad(target.getMonth() + 1)}-${pad(target.getDate())}T${pad(target.getHours())}:${pad(target.getMinutes())}`
    await act(async () => {
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!
      setter.call(input, local)
      input.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await act(async () => button(i18n.t('common.save'))!.click())
    expect(api.partyReschedule).toHaveBeenCalledWith('p1', target.toISOString(), null)
  })
})
