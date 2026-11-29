// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type {
  AlvanistaStatus,
  PartnerFriend,
  PartnerGameRankings,
  RaGameView,
  RaLeaderboardEntriesView,
} from '../lib/tauri'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(Element.prototype as { animate?: unknown }).animate = undefined

const api = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn<() => Promise<AlvanistaStatus>>(),
  alvanistaRankingsEnabled: vi.fn<() => Promise<boolean>>(),
  alvanistaSetRankingsEnabled: vi.fn<(enabled: boolean) => Promise<boolean>>(),
  alvanistaGameRankings: vi.fn<
    (args: {
      gameId: string
      scope: 'global' | 'friends'
      platform?: string | null
      limit?: number
    }) => Promise<PartnerGameRankings>
  >(),
  alvanistaFriends: vi.fn<() => Promise<PartnerFriend[]>>(),
  alvanistaOpenSite: vi.fn<(page: string) => Promise<void>>(),
  alvanistaOpenUser: vi.fn<(username: string) => Promise<void>>(),
  alvanistaConnect: vi.fn(),
  alvanistaCancel: vi.fn(),
  onAlvanistaRankingsPrefs: vi.fn<() => Promise<() => void>>(),
  raGameAchievements: vi.fn<(romId: string) => Promise<RaGameView>>(),
  raGameLeaderboardEntries: vi.fn<
    (
      leaderboardId: number,
      scope: 'global' | 'around_user',
      count?: number,
    ) => Promise<RaLeaderboardEntriesView>
  >(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    ...api,
  }
})

import { GameRankingsPanel } from './GameRankingsPanel'

const GAME_UUID = '11111111-2222-3333-4444-555555555555'

const CONNECTED_STATUS: AlvanistaStatus = {
  connected: true,
  username: 'toymak3r',
  avatar_url: null,
  hero_url: null,
  bio: null,
  profile_url: 'https://www.alvanista.com/users/toymak3r',
  offline: false,
  ended: false,
  card: {
    competitive: { participate_rankings: true, show_achievements: true },
  },
  fetched_at: 1_700_000_000,
  connected_at: 1_700_000_000,
  device_label: 'PC',
  save_sync: true,
  scopes: ['profile:read', 'friends:read'],
}

const RA_VIEW_WITH_LB: RaGameView = {
  status: 'loaded',
  gameId: 999,
  title: 'Chrono Trigger',
  badgeUrl: null,
  hardcore: true,
  hardcoreDowngraded: false,
  compatibleRomId: null,
  totalAchievements: 20,
  unlockedAchievements: 10,
  totalPoints: 200,
  unlockedPoints: 100,
  achievements: [],
  playingLive: false,
  richPresence: null,
  leaderboards: [
    {
      id: 9001,
      title: 'Any% Speedrun',
      description: 'Beat Lavos as fast as possible',
      trackerValue: null,
      state: 'active',
      format: 'time',
      lowerIsBetter: true,
    },
  ],
  activeTrackers: [],
  activeChallenges: [],
}

let host: HTMLDivElement
let unmount: () => Promise<void>

async function settle() {
  for (let i = 0; i < 6; i++) {
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0))
    })
  }
}

async function mount(gameUuid: string | null = GAME_UUID) {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  await act(async () => {
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <QueryClientProvider client={qc}>
          <MemoryRouter>
            <GameRankingsPanel romId="rom-1" gameUuid={gameUuid} />
          </MemoryRouter>
        </QueryClientProvider>
      </FluentProvider>,
    )
  })
  await settle()
  unmount = async () => {
    await act(async () => root.unmount())
    host.remove()
  }
}

const buttonByText = (label: string) =>
  [...host.querySelectorAll('button')].find((b) => b.textContent?.trim() === label)

describe('GameRankingsPanel', () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset())
    api.alvanistaCachedStatus.mockResolvedValue(CONNECTED_STATUS)
    api.alvanistaRankingsEnabled.mockResolvedValue(true)
    api.onAlvanistaRankingsPrefs.mockResolvedValue(() => {})
    api.alvanistaOpenUser.mockResolvedValue(undefined)
    api.alvanistaOpenSite.mockResolvedValue(undefined)
    api.raGameAchievements.mockResolvedValue(RA_VIEW_WITH_LB)
    api.alvanistaGameRankings.mockResolvedValue({
      gameId: GAME_UUID,
      scope: 'global',
      platform: null,
      availablePlatforms: ['retroachievements', 'steam'],
      totalPlayers: 8,
      yourPosition: {
        rank: 1,
        score: 420,
        earned: 18,
        total: 20,
        completionPercentage: 90,
      },
      entries: [
        {
          rank: 1,
          id: 'alva_toy',
          username: 'toymak3r',
          avatarUrl: null,
          profileUrl: 'https://www.alvanista.com/users/toymak3r',
          score: 420,
          earned: 18,
          total: 20,
          completionPercentage: 90,
        },
      ],
    })
    api.raGameLeaderboardEntries.mockResolvedValue({
      status: 'loaded',
      leaderboardId: 9001,
      scope: 'global',
      totalEntries: 3,
      userIndex: 1,
      entries: [
        {
          rank: 1,
          index: 1,
          user: 'speed_king',
          display: '01:12.40',
          submittedAt: 1_700_000_000,
          avatarUrl: null,
          isSelf: false,
        },
        {
          rank: 2,
          index: 2,
          user: 'kluis',
          display: '01:18.00',
          submittedAt: 1_700_000_100,
          avatarUrl: null,
          isSelf: false,
        },
        {
          rank: 3,
          index: 3,
          user: 'toymak3r',
          display: '01:22.15',
          submittedAt: 1_700_000_200,
          avatarUrl: null,
          isSelf: true,
        },
      ],
    })
    api.alvanistaFriends.mockResolvedValue([
      {
        id: 'alva_kluis',
        username: 'kluis',
        avatarUrl: null,
        profileUrl: 'https://www.alvanista.com/users/kluis',
        online: true,
        playingNow: null,
      },
    ])
  })

  afterEach(async () => {
    if (unmount) await unmount()
  })

  it('supports Global, Friends, and per-data-source filtering on Alvanista game rankings', async () => {
    await mount()
    expect(host.textContent).toContain('toymak3r')
    expect(host.textContent).toContain('18/20 (90%)')

    await act(async () => {
      buttonByText('RetroAchievements')!.click()
    })
    await settle()
    expect(api.alvanistaGameRankings).toHaveBeenLastCalledWith(
      expect.objectContaining({
        gameId: GAME_UUID,
        scope: 'global',
        platform: 'retroachievements',
      }),
    )

    await act(async () => {
      buttonByText('Amigos')!.click()
    })
    await settle()
    expect(api.alvanistaGameRankings).toHaveBeenLastCalledWith(
      expect.objectContaining({
        gameId: GAME_UUID,
        scope: 'friends',
        platform: 'retroachievements',
      }),
    )
  })

  it('switches to native RetroAchievements scoreboards with Global, Near me, and Friends filter', async () => {
    await mount()
    await act(async () => {
      buttonByText('Placares nativos (RetroAchievements)')!.click()
    })
    await settle()
    expect(host.textContent).toContain('Any% Speedrun')
    expect(host.textContent).toContain('01:12.40')
    expect(host.textContent).toContain('speed_king')

    await act(async () => {
      buttonByText('Perto de mim')!.click()
    })
    await settle()
    expect(api.raGameLeaderboardEntries).toHaveBeenLastCalledWith(
      9001,
      'around_user',
      50,
    )

    await act(async () => {
      buttonByText('Amigos na lista')!.click()
    })
    await settle()
    expect(host.textContent).toContain('kluis')
    expect(host.textContent).toContain('toymak3r')
    expect(host.textContent).not.toContain('speed_king')
  })
})
