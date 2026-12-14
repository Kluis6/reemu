// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { AlvanistaStatus, PartyListDto } from '../lib/tauri'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const api = vi.hoisted(() => ({
  listRoms: vi.fn(),
  alvanistaCachedStatus: vi.fn(),
  alvanistaHomeHighlights: vi.fn(),
  partyList: vi.fn(),
  listInstalledCores: vi.fn(),
  listSystemCores: vi.fn(),
  externalGamesState: vi.fn(),
  onExternalGamesChanged: vi.fn(() => () => {}),
}))
vi.mock('../lib/tauri', async (orig) => ({ ...(await orig<typeof import('../lib/tauri')>()), ...api }))
// As faixas do Alvanista têm o próprio teste; aqui só atrapalham.
vi.mock('../components/HomeHighlights', () => ({ HomeHighlights: () => null }))

import i18n from '../i18n'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { Home } from './Home'
import { emptyList, member, party, romEntry } from './parties/partyFixtures'

const STATUS = {
  connected: true,
  username: 'me',
  ended: false,
  scopes: ['profile:read', 'friends:read', 'netplay'],
} as unknown as AlvanistaStatus
const ROMS = [romEntry('r1', { title: 'Outro Jogo' })]

let host: HTMLDivElement
let unmount: (() => Promise<void>) | null = null
let lastPath = ''

function Where() {
  const loc = useLocation()
  useEffect(() => {
    lastPath = `${loc.pathname}${loc.search}`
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
  lastPath = ''
  api.listRoms.mockResolvedValue(ROMS)
  api.alvanistaCachedStatus.mockResolvedValue(STATUS)
  api.alvanistaHomeHighlights.mockRejectedValue(new Error('offline'))
  api.listInstalledCores.mockResolvedValue([])
  api.listSystemCores.mockResolvedValue({})
  api.externalGamesState.mockResolvedValue({
    prefs: {
      enabled: true,
      sharePresence: false,
      autoLinkCatalog: false,
      autoCheckin: false,
      minStableSecs: 30,
      showInLibrary: true,
      watchScreenshots: true,
      autoUploadScreenshots: false,
      extraScreenshotDirs: [],
      extraGameDirs: [],
    },
    running: null,
    pendingTitle: null,
    games: [],
    recentScreenshots: [],
  })
  useRealtimeStore.setState({ selfId: 'alva_me' })
  host = document.createElement('div')
  document.body.appendChild(host)
})
afterEach(async () => {
  await unmount?.()
  unmount = null
  host.remove()
  vi.restoreAllMocks()
})

/** Nada no cache: a biblioteca de um jogo carrega primeiro e a partida chega
 *  depois, então o carrossel passa de 1 para 2 slides já montado (o caminho
 *  que derrubava a Início antes da `key` do `HeroCarousel`). */
async function mount(list: PartyListDto) {
  api.partyList.mockResolvedValue(list)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const root = createRoot(host)
  await act(async () =>
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <QueryClientProvider client={qc}>
          <MemoryRouter initialEntries={['/']}>
            <Where />
            <Routes>
              <Route path="/" element={<Home />} />
              <Route path="/rede" element={<div data-testid="network" />} />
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

const text = () => host.textContent ?? ''
const button = (label: string) =>
  [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === label)
const bruno = { ...member('alva_you'), username: 'bruno' }

describe('Home next party', () => {
  it('play_without_the_party_rom_goes_to_the_parties_tab', async () => {
    await mount(
      emptyList({
        hosting: [party({ id: 'p1', romId: null, members: [member('alva_me', 'host'), bruno] })],
      }),
    )
    await vi.waitFor(() => expect(text()).toContain(i18n.t('parties.home.kicker')))
    expect(text()).toContain(i18n.t('parties.home.with', { user: 'bruno' }))

    const play = button(i18n.t('parties.actions.play', { user: 'bruno' }))
    expect(play).toBeTruthy()
    await act(async () => play!.click())
    await vi.waitFor(() => expect(lastPath).toBe('/rede?aba=partidas'))
  })

  it('a_guest_sees_the_slide_without_play_and_it_opens_the_parties_tab', async () => {
    await mount(
      emptyList({
        member: [
          party({
            id: 'p2',
            hostAlvaId: 'alva_ana',
            viewerRole: 'guest',
            canPlay: false,
            members: [{ ...member('alva_ana', 'host'), username: 'ana' }, member('alva_me')],
          }),
        ],
      }),
    )
    await vi.waitFor(() => expect(text()).toContain(i18n.t('parties.home.kicker')))
    expect(text()).toContain(i18n.t('parties.home.with', { user: 'ana' }))
    expect(button(i18n.t('parties.actions.play', { user: 'ana' }))).toBeUndefined()

    const slide = host.querySelector<HTMLButtonElement>('button[data-slide-kind="party"]')!
    await act(async () => slide.click())
    await vi.waitFor(() => expect(lastPath).toBe('/rede?aba=partidas'))
  })

  it('shows_discovered_pc_games_shelf_even_when_rom_library_is_empty', async () => {
    api.listRoms.mockResolvedValueOnce([])
    api.externalGamesState.mockResolvedValueOnce({
      prefs: {
        enabled: true,
        autoCheckin: true,
        minStableSecs: 30,
        showInLibrary: true,
        watchScreenshots: true,
        autoUploadScreenshots: true,
        extraScreenshotDirs: [],
        extraGameDirs: [],
      },
      running: null,
      pendingTitle: null,
      games: [
        {
          key: 'xbox:9NC7NRD0CM11',
          store: 'xbox',
          storeId: '9NC7NRD0CM11',
          title: 'Heretic + Hexen',
          installDir: 'D:\\games\\Heretic + Hexen',
          isCustom: false,
          gameId: 'fcee163d-89e1-4c78-b122-3f806166159f',
          alvanistaTitle: 'Heretic + Hexen',
          cover: 'https://cdn.gamekave.net/igdb-assets/covers/coa91h.jpg',
          ignored: false,
          autoMatched: true,
          running: false,
          launchable: true,
        },
      ],
      recentScreenshots: [],
    })

    await mount(emptyList())
    await vi.waitFor(() => expect(text()).toContain(i18n.t('pcGames.homeShelfTitle')))
    expect(text()).toContain('Heretic + Hexen')
  })
})
