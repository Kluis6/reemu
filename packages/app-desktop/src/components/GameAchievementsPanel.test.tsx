// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type { AlvanistaStatus, PartnerGameAchievements, RaGameView } from '../lib/tauri'
import { GameAchievementsPanel } from './GameAchievementsPanel'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  raGameAchievements: vi.fn<(romId: string) => Promise<RaGameView>>(),
  alvanistaCachedStatus: vi.fn<() => Promise<AlvanistaStatus>>(),
  alvanistaGameAchievements: vi.fn<
    (args: {
      gameId: string
      platform?: string | null
      preferPlatform?: string | null
    }) => Promise<PartnerGameAchievements>
  >(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    raGameAchievements: mocks.raGameAchievements,
    alvanistaCachedStatus: mocks.alvanistaCachedStatus,
    alvanistaGameAchievements: mocks.alvanistaGameAchievements,
  }
})

async function renderPanel(props: {
  romId?: string
  gameUuid?: string | null
  systemId?: string
  onPickCatalogGame?: () => void
} = {}) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () => {
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <QueryClientProvider client={qc}>
          <GameAchievementsPanel
            romId={props.romId ?? 'rom-1'}
            gameUuid={props.gameUuid}
            systemId={props.systemId}
            onPickCatalogGame={props.onPickCatalogGame}
          />
        </QueryClientProvider>
      </FluentProvider>,
    )
  })
  await act(async () => {
    await new Promise((r) => setTimeout(r, 30))
  })
  return {
    host,
    unmount: async () => {
      await act(async () => root.unmount())
      host.remove()
    },
  }
}

function connectedAlvanista(scopes: string[] = ['profile:read', 'achievements:read']): AlvanistaStatus {
  return {
    connected: true,
    ended: false,
    username: 'edward',
    avatar: null,
    profileUrl: 'https://www.alvanista.com/users/edward',
    connectedAt: 1700000000,
    scopes,
  } as unknown as AlvanistaStatus
}

describe('GameAchievementsPanel', () => {
  beforeEach(() => {
    mocks.raGameAchievements.mockReset()
    mocks.alvanistaCachedStatus.mockReset()
    mocks.alvanistaGameAchievements.mockReset()
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: false,
      ended: false,
      username: null,
      avatar: null,
      profileUrl: null,
      connectedAt: null,
      scopes: [],
    } as unknown as AlvanistaStatus)
  })

  it('renders live rich presence, active indicators, measured progress, and leaderboards toggle', async () => {
    mocks.raGameAchievements.mockResolvedValue({
      status: 'loaded',
      gameId: 42,
      title: 'Super Metroid',
      badgeUrl: 'http://rabadge.localhost/game_001234.png',
      hardcore: true,
      hardcoreDowngraded: false,
      compatibleRomId: null,
      totalAchievements: 2,
      unlockedAchievements: 1,
      totalPoints: 35,
      unlockedPoints: 10,
      playingLive: true,
      richPresence: 'Norfair | 4 Energy Tanks',
      activeChallenges: [
        {
          id: 11,
          title: 'Damageless Ridley',
          description: 'Defeat Ridley without taking damage',
          points: 25,
          badgeUrl: 'http://rabadge.localhost/66666.png',
        },
      ],
      activeTrackers: [{ id: 1, display: '00:42.50' }],
      achievements: [
        {
          id: 10,
          title: 'First Missile',
          description: 'Pick up a missile pack',
          points: 10,
          unlocked: true,
          unlockedHardcore: true,
          unlockTime: 1700000000,
          badgeUrl: 'http://rabadge.localhost/55555.png',
          badgeLockedUrl: 'http://rabadge.localhost/55555_lock.png',
          measuredProgress: null,
          measuredPercent: 100,
          rarity: 80,
          rarityHardcore: 50,
          kind: 'progression',
          unofficial: false,
          unsupported: false,
        },
        {
          id: 11,
          title: 'Missile Master',
          description: 'Collect 10 missile packs',
          points: 25,
          unlocked: false,
          unlockedHardcore: false,
          unlockTime: null,
          badgeUrl: 'http://rabadge.localhost/66666.png',
          badgeLockedUrl: 'http://rabadge.localhost/66666_lock.png',
          measuredProgress: '4/10',
          measuredPercent: 40,
          rarity: 20,
          rarityHardcore: 10,
          kind: 'missable',
          unofficial: false,
          unsupported: false,
        },
      ],
      leaderboards: [
        {
          id: 900,
          title: 'Ceres Escape',
          description: 'Escape Ceres Station fastest',
          trackerValue: '00:42.50',
          state: 'tracking',
          format: 'time',
          lowerIsBetter: true,
        },
      ],
    })

    const { host, unmount } = await renderPanel()
    expect(host.querySelector('[data-testid="ra-rich-presence"]')?.textContent).toContain(
      'Norfair | 4 Energy Tanks',
    )
    expect(host.querySelector('[data-testid="ra-live-indicators"]')?.textContent).toContain(
      'Damageless Ridley',
    )
    expect(host.querySelector('[data-testid="ra-live-indicators"]')?.textContent).toContain(
      '00:42.50',
    )
    expect(host.textContent).toContain('4/10')

    // Alterna para a secao de Placares.
    const buttons = Array.from(host.querySelectorAll('button'))
    const lbTab = buttons.find((b) => b.textContent?.includes('(1)') && b !== buttons[0])
    expect(lbTab).toBeTruthy()
    await act(async () => {
      lbTab!.click()
    })

    const lbList = host.querySelector('[data-testid="ra-leaderboards-list"]')
    expect(lbList?.textContent).toContain('Ceres Escape')
    expect(lbList?.textContent).toContain('Escape Ceres Station fastest')
    expect(lbList?.textContent).toContain('00:42.50')

    await unmount()
  })

  it('displays mastered badge and filters large achievement sets by search text', async () => {
    const sixAchievements = Array.from({ length: 6 }, (_, i) => ({
      id: 100 + i,
      title: i === 5 ? 'Secret Chozo Statue' : `Stage Clear ${i + 1}`,
      description: i === 5 ? 'Discover the hidden shrine' : `Finish area ${i + 1}`,
      points: 10,
      unlocked: true,
      unlockedHardcore: true,
      unlockTime: 1700000000 + i,
      badgeUrl: null,
      badgeLockedUrl: null,
      measuredProgress: null,
      measuredPercent: 100,
      rarity: 50,
      rarityHardcore: 40,
      kind: 'standard' as const,
      unofficial: false,
      unsupported: false,
    }))

    mocks.raGameAchievements.mockResolvedValue({
      status: 'loaded',
      gameId: 77,
      title: 'Zero Mission',
      badgeUrl: null,
      hardcore: true,
      hardcoreDowngraded: false,
      compatibleRomId: null,
      totalAchievements: 6,
      unlockedAchievements: 6,
      totalPoints: 60,
      unlockedPoints: 60,
      playingLive: false,
      richPresence: null,
      activeChallenges: [],
      activeTrackers: [],
      achievements: sixAchievements,
      leaderboards: [],
    })

    const { host, unmount } = await renderPanel({ romId: 'rom-mastered' })
    expect(host.textContent).toContain('100%')

    const searchInput = host.querySelector('input') as HTMLInputElement | null
    expect(searchInput).toBeTruthy()
    await act(async () => {
      const setter = Object.getOwnPropertyDescriptor(
        window.HTMLInputElement.prototype,
        'value',
      )?.set
      setter?.call(searchInput, 'Chozo')
      searchInput!.dispatchEvent(new Event('input', { bubbles: true }))
      searchInput!.dispatchEvent(new Event('change', { bubbles: true }))
    })

    expect(host.textContent).toContain('Secret Chozo Statue')
    expect(host.textContent).not.toContain('Stage Clear 1')
    await unmount()
  })

  it('loads Alvanista/GameKave PSN trophies directly for PlayStation 3 without calling RetroAchievements', async () => {
    mocks.alvanistaCachedStatus.mockResolvedValue(connectedAlvanista())
    mocks.alvanistaGameAchievements.mockResolvedValue({
      gameId: '11111111-2222-3333-4444-555555555555',
      gameTitle: 'God of War III',
      platform: 'psn',
      availablePlatforms: ['psn', 'steam'],
      hasUserProgress: true,
      total: 2,
      earned: 1,
      totalPoints: 315,
      earnedPoints: 300,
      completionPercentage: 50,
      achievements: [
        {
          id: 'def-1',
          platformAchievementId: '0',
          platform: 'psn',
          name: 'King of the Hill',
          description: 'Unlock all trophies',
          iconUrl: null,
          points: 300,
          rarity: 'platinum',
          rarityPercentage: null,
          unlocked: true,
          unlockedAt: '2026-11-20T15:30:00Z',
        },
        {
          id: 'def-2',
          platformAchievementId: '1',
          platform: 'psn',
          name: 'Mr. Hand',
          description: 'Discover the secret Hades room',
          iconUrl: null,
          points: 15,
          rarity: 'bronze',
          rarityPercentage: null,
          unlocked: false,
          unlockedAt: null,
        },
      ],
    })

    const { host, unmount } = await renderPanel({
      romId: 'ps3-gow3',
      gameUuid: '11111111-2222-3333-4444-555555555555',
      systemId: 'ps3',
    })

    expect(mocks.raGameAchievements).not.toHaveBeenCalled()
    expect(mocks.alvanistaGameAchievements).toHaveBeenCalledWith({
      gameId: '11111111-2222-3333-4444-555555555555',
      platform: null,
      preferPlatform: 'psn',
    })
    expect(host.querySelector('[data-testid="alvanista-game-achievements"]')).toBeTruthy()
    expect(host.textContent).toContain('God of War III')
    expect(host.textContent).toContain('King of the Hill')
    expect(host.textContent).toContain('Mr. Hand')
    expect(host.textContent).not.toContain('ROM')

    await unmount()
  })

  it('automatically surfaces Alvanista/GameKave achievements on RA-supported systems when RA does not recognize the game copy', async () => {
    mocks.alvanistaCachedStatus.mockResolvedValue(connectedAlvanista())
    mocks.raGameAchievements.mockResolvedValue({
      status: 'unidentified',
      gameId: null,
      title: null,
      badgeUrl: null,
      hardcore: true,
      hardcoreDowngraded: false,
      compatibleRomId: null,
      totalAchievements: 0,
      unlockedAchievements: 0,
      totalPoints: 0,
      unlockedPoints: 0,
      playingLive: false,
      richPresence: null,
      activeChallenges: [],
      activeTrackers: [],
      achievements: [],
      leaderboards: [],
    })
    mocks.alvanistaGameAchievements.mockResolvedValue({
      gameId: '22222222-3333-4444-5555-666666666666',
      gameTitle: 'Shadow of the Colossus',
      platform: 'psn',
      availablePlatforms: ['psn'],
      hasUserProgress: false,
      total: 1,
      earned: 0,
      totalPoints: 0,
      earnedPoints: 0,
      completionPercentage: 0,
      achievements: [
        {
          id: 'def-colossus',
          platformAchievementId: '1',
          platform: 'psn',
          name: 'Valley Wanderer',
          description: 'Defeat the first Colossus',
          iconUrl: null,
          points: 0,
          rarity: 'bronze',
          rarityPercentage: 78.5,
          unlocked: false,
          unlockedAt: null,
        },
      ],
    })

    const { host, unmount } = await renderPanel({
      romId: 'ps2-sotc',
      gameUuid: '22222222-3333-4444-5555-666666666666',
      systemId: 'ps2',
    })

    expect(host.querySelector('[data-testid="achievements-source-bar"]')).toBeTruthy()
    expect(host.querySelector('[data-testid="alvanista-game-achievements"]')).toBeTruthy()
    expect(host.textContent).toContain('Valley Wanderer')

    await unmount()
  })
})
