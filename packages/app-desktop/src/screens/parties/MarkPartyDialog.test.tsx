// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from 'vitest'
import type { PartnerFriend } from '../../lib/tauri'
import type { NetplayLaunchIntent } from '../play/useLaunchInfo'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const api = vi.hoisted(() => ({
  alvanistaFriends: vi.fn(),
  partyCreate: vi.fn(),
  partyArmLaunch: vi.fn(),
}))
vi.mock('../../lib/tauri', async (orig) => ({ ...(await orig<typeof import('../../lib/tauri')>()), ...api }))

import i18n from '../../i18n'
import { useToastStore } from '../../stores/useToastStore'
import { MarkPartyDialog } from './MarkPartyDialog'
import { party } from './partyFixtures'

const ROM = {
  id: 'r1',
  title: 'Zelda',
  systemId: 'gba',
  coreId: 'mgba_libretro',
  filePath: 'C:/roms/Zelda.gba',
  boxart: null,
}
const VERIFIED = {
  coreId: 'mgba_libretro',
  libraryVersion: '0.10',
  testedOn: '2026-12-04',
  notes: '',
  singlePort: false,
  hasRtc: false,
}

function friend(id: string, username: string, online: boolean): PartnerFriend {
  return { id, username, avatarUrl: null, profileUrl: `https://x/${username}`, online, playingNow: null }
}

function Where() {
  const loc = useLocation()
  return <div data-testid="where">{loc.pathname + loc.search}</div>
}

let host: HTMLDivElement
let unmount: (() => Promise<void>) | null = null
let onPlay: Mock<(intent: NetplayLaunchIntent) => void>
let onClose: Mock<() => void>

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
  api.alvanistaFriends.mockResolvedValue([friend('alva_off', 'adrian', false), friend('alva_g', 'kess', true)])
  api.partyCreate.mockResolvedValue(party({ id: 'p1' }))
  api.partyArmLaunch.mockResolvedValue(undefined)
  useToastStore.setState({ queue: [] })
  onPlay = vi.fn<(intent: NetplayLaunchIntent) => void>()
  onClose = vi.fn<() => void>()
  host = document.createElement('div')
  document.body.appendChild(host)
})
afterEach(async () => {
  await unmount?.()
  unmount = null
  host.remove()
  vi.useRealTimers()
  vi.restoreAllMocks()
})

async function mount() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const root = createRoot(host)
  await act(async () =>
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <QueryClientProvider client={qc}>
          <MemoryRouter initialEntries={['/rom/r1']}>
            <Where />
            <MarkPartyDialog
              open
              onClose={onClose}
              rom={ROM}
              coreVerified={VERIFIED}
              coreVersion="0.10"
              onPlay={onPlay}
            />
          </MemoryRouter>
        </QueryClientProvider>
      </FluentProvider>,
    ),
  )
  await act(async () => {
    await new Promise((r) => setTimeout(r, 20))
  })
  unmount = async () => {
    await act(async () => root.unmount())
  }
}

const text = () => document.body.textContent ?? ''
const where = () => document.body.querySelector('[data-testid="where"]')!.textContent
const buttons = () => [...document.body.querySelectorAll<HTMLButtonElement>('button')]
const exact = (label: string) => buttons().find((b) => b.textContent?.trim() === label)
const containing = (label: string) => buttons().find((b) => b.textContent?.includes(label))

async function click(b: HTMLButtonElement | undefined) {
  expect(b).toBeTruthy()
  await act(async () => {
    b!.click()
    await new Promise((r) => setTimeout(r, 20))
  })
}

const L = {
  invite: () => i18n.t('parties.mark.who.invite'),
  open: () => i18n.t('parties.mark.who.open'),
  now: () => i18n.t('parties.mark.when.now'),
  today: () => i18n.t('parties.mark.when.today'),
  submit: () => i18n.t('parties.mark.submit'),
}

describe('MarkPartyDialog', () => {
  it('shows the game, the verified core and the fixed line, online Gamers first', async () => {
    await mount()
    expect(text()).toContain(i18n.t('parties.mark.title', { game: 'Zelda' }))
    expect(text()).toContain(i18n.t('netplay.card.verified', { version: '0.10', date: '2026-12-04' }))
    expect(text()).toContain(i18n.t('parties.mark.fixedLine'))
    expect(text()).toContain(i18n.t('parties.mark.who.label'))
    expect(text()).toContain(i18n.t('parties.mark.when.label'))
    expect(text().indexOf('kess')).toBeGreaterThan(-1)
    expect(text().indexOf('adrian')).toBeGreaterThan(text().indexOf('kess'))
  })

  it('now_creates_and_plays_through_the_page_with_the_party_intent', async () => {
    await mount()
    await click(containing('kess'))
    await click(exact(L.now()))
    await click(exact(L.submit()))
    expect(api.partyCreate).toHaveBeenCalledWith('r1', null, 'alva_g', null)
    expect(onPlay).toHaveBeenCalledWith({ kind: 'host', partyId: 'p1', inviteAlvaId: 'alva_g' })
    // Quem arma é a tela de jogo, antes do load.
    expect(api.partyArmLaunch).not.toHaveBeenCalled()
    expect(where()).toBe('/rom/r1')
  })

  it('later_creates_and_goes_to_the_parties_tab', async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date(2026, 11, 11, 10, 0, 0))
    const startsAt = new Date(2026, 11, 11, 21, 0, 0).toISOString()
    api.partyCreate.mockResolvedValue(party({ id: 'p2', startsAt }))
    await mount()
    await click(exact(L.open()))
    await click(exact(L.today()))
    await click(exact('21:00'))
    await click(exact(L.submit()))
    expect(api.partyCreate).toHaveBeenCalledWith('r1', startsAt, null, null)
    expect(onPlay).not.toHaveBeenCalled()
    expect(where()).toBe('/rede?aba=partidas')
    const when = new Date(startsAt).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' })
    expect(useToastStore.getState().queue.map((q) => q.message)).toContain(
      i18n.t('parties.mark.created', { when }),
    )
  })

  it('now_is_disabled_without_an_invitee', async () => {
    await mount()
    expect(exact(L.now())!.disabled).toBe(true)
    await click(containing('kess'))
    expect(exact(L.now())!.disabled).toBe(false)
    await click(exact(L.open()))
    expect(exact(L.now())!.disabled).toBe(true)
    expect(exact(L.submit())!.disabled).toBe(true)
  })

  it('today hides the hours that already passed', async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date(2026, 11, 11, 20, 30, 0))
    await mount()
    await click(exact(L.today()))
    expect(exact('19:00')!.disabled).toBe(true)
    expect(exact('20:00')!.disabled).toBe(true)
    expect(exact('21:00')!.disabled).toBe(false)
    await click(exact(i18n.t('parties.mark.when.tomorrow')))
    expect(exact('19:00')!.disabled).toBe(false)
  })

  it('sends the trimmed note and the chosen Gamer for a later party', async () => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date(2026, 11, 11, 10, 0, 0))
    await mount()
    await click(containing('kess'))
    await click(exact(i18n.t('parties.mark.when.tomorrow')))
    await click(exact('19:00'))
    const note = document.body.querySelector<HTMLTextAreaElement>('textarea')!
    expect(note.maxLength).toBe(280)
    await act(async () => {
      const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!
      setter.call(note, '  traz o controle  ')
      note.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await click(exact(L.submit()))
    expect(api.partyCreate).toHaveBeenCalledWith(
      'r1',
      new Date(2026, 11, 12, 19, 0, 0).toISOString(),
      'alva_g',
      'traz o controle',
    )
  })

  it('game_unresolved_shows_the_identity_text', async () => {
    api.partyCreate.mockRejectedValue('game_unresolved')
    await mount()
    await click(containing('kess'))
    await click(exact(L.now()))
    await click(exact(L.submit()))
    expect(text()).toContain(i18n.t('errors.rules.partyGameUnresolved.title'))
    expect(text()).toContain(i18n.t('errors.rules.partyGameUnresolved.hint'))
    expect(onPlay).not.toHaveBeenCalled()
    expect(where()).toBe('/rom/r1')
  })

  it('another error explains with the party rules', async () => {
    api.partyCreate.mockRejectedValue('host_limit')
    await mount()
    await click(containing('kess'))
    await click(exact(L.now()))
    await click(exact(L.submit()))
    expect(text()).toContain(i18n.t('errors.rules.partyHostLimit.title'))
  })
})
