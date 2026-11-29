// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type {
  AlvanistaStatus,
  PartnerAchievements,
  RaGameView,
  RaStatus,
  RomEntry,
} from '../lib/tauri'
import { useSearchStore } from '../stores/useSearchStore'
import { Achievements } from './Achievements'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(Element.prototype as { animate?: unknown }).animate = undefined

const mocks = vi.hoisted(() => ({
  raStatus: vi.fn<() => Promise<RaStatus>>(),
  alvanistaCachedStatus: vi.fn<() => Promise<AlvanistaStatus>>(),
  alvanistaAchievements: vi.fn<() => Promise<PartnerAchievements>>(),
  listRoms: vi.fn<() => Promise<RomEntry[]>>(),
  raGameAchievements: vi.fn<(romId: string) => Promise<RaGameView>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    raStatus: mocks.raStatus,
    alvanistaCachedStatus: mocks.alvanistaCachedStatus,
    alvanistaAchievements: mocks.alvanistaAchievements,
    listRoms: mocks.listRoms,
    raGameAchievements: mocks.raGameAchievements,
  }
})

function makeRom(overrides: Partial<RomEntry> & Pick<RomEntry, 'id' | 'title'>): RomEntry {
  return {
    systemId: 'snes',
    filePath: `/roms/${overrides.id}.sfc`,
    boxart: null,
    lastPlayedAt: null,
    addedAt: 1000,
    isFavorite: false,
    playTimeSecs: 0,
    ...overrides,
  }
}

async function renderAchievements() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () => {
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <QueryClientProvider client={qc}>
          <MemoryRouter initialEntries={['/conquistas']}>
            <Achievements />
          </MemoryRouter>
        </QueryClientProvider>
      </FluentProvider>,
    )
  })
  await act(async () => {
    await new Promise((r) => setTimeout(r, 25))
  })
  await act(async () => {
    await new Promise((r) => setTimeout(r, 25))
  })
  return {
    host,
    unmount: async () => {
      await act(async () => root.unmount())
      host.remove()
    },
  }
}

describe('Achievements screen', () => {
  beforeEach(() => {
    useSearchStore.getState().reset()
    mocks.raStatus.mockReset()
    mocks.alvanistaCachedStatus.mockReset()
    mocks.alvanistaAchievements.mockReset()
    mocks.listRoms.mockReset()
    mocks.raGameAchievements.mockReset()

    mocks.raStatus.mockResolvedValue({
      connected: true,
      enabled: true,
      hardcore: false,
      unofficial: false,
      encore: false,
      username: 'toymak3r',
      displayName: 'toymak3r',
      avatarUrl: null,
      score: 93,
      scoreSoftcore: 65,
      linkedAlvanistaUsername: null,
    })

    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: false,
      ended: false,
    } as AlvanistaStatus)
    mocks.listRoms.mockResolvedValue([])
  })

  it('hides ZZZ(notgame) entries, deduplicates ROMs, shows played progress, and opens game inspector dialog', async () => {
    mocks.listRoms.mockResolvedValue([
      makeRom({
        id: 'junk-demo',
        title: 'ZZZ(notgame):##demos##',
        systemId: 'atari2600',
        filePath: '/roms/ZZZ(notgame)_demos.a26',
      }),
      makeRom({
        id: 'surf-1',
        title: '2 Pak Special - Challenge - Surfing (USA)',
        cleanTitle: '2 Pak Special - Challenge - Surfing',
        systemId: 'atari2600',
        region: 'NA',
      }),
      makeRom({
        id: 'surf-2',
        title: '2 Pak Special - Challenge - Surfing (Europe)',
        cleanTitle: '2 Pak Special - Challenge - Surfing',
        systemId: 'atari2600',
        region: 'EU',
      }),
      makeRom({
        id: 'sm-played',
        title: 'Super Metroid',
        systemId: 'snes',
        lastPlayedAt: 1700000100,
        playTimeSecs: 3600,
      }),
    ])

    mocks.raGameAchievements.mockImplementation(async (romId: string) => ({
      status: 'loaded',
      gameId: romId === 'sm-played' ? 42 : 99,
      title: romId === 'sm-played' ? 'Super Metroid' : '2 Pak Special',
      badgeUrl: null,
      hardcore: false,
      hardcoreDowngraded: false,
      compatibleRomId: null,
      totalAchievements: 10,
      unlockedAchievements: romId === 'sm-played' ? 4 : 0,
      totalPoints: 100,
      unlockedPoints: romId === 'sm-played' ? 40 : 0,
      playingLive: false,
      richPresence: null,
      activeChallenges: [],
      activeTrackers: [],
      achievements: [
        {
          id: 1,
          title: 'Morph Ball',
          description: 'Acquire the Morphing Ball',
          points: 10,
          unlocked: true,
          unlockedHardcore: false,
          unlockTime: 1700000050,
          badgeUrl: null,
          badgeLockedUrl: null,
          measuredProgress: null,
          measuredPercent: 100,
          rarity: 90,
          rarityHardcore: 60,
          kind: 'progression',
          unofficial: false,
          unsupported: false,
        },
      ],
      leaderboards: [],
    }))

    const { host, unmount } = await renderAchievements()

    expect(host.textContent).not.toContain('ZZZ(notgame)')
    expect(host.querySelector('[data-testid="ra-hero-card"]')?.textContent).toContain('93')
    expect(host.querySelector('[data-testid="ra-continue-section"]')?.textContent).toContain(
      'Super Metroid',
    )
    expect(host.querySelector('[data-testid="ra-continue-section"]')?.textContent).toContain('4/10')

    // Filtra usando a busca global (atalho Y do controle).
    await act(async () => {
      useSearchStore.getState().setQuery('metroid')
    })
    const libSection = host.querySelector('[data-testid="ra-library-section"]')
    expect(libSection?.textContent).toContain('Super Metroid')
    expect(libSection?.textContent).not.toContain('2 Pak Special')

    // Abre as conquistas do jogo diretamente no dialogo de tela cheia.
    const cardBtn = libSection?.querySelector(
      '[data-testid="achievement-game-card-sm-played"]',
    ) as HTMLButtonElement | null
    expect(cardBtn).toBeTruthy()
    await act(async () => {
      cardBtn!.click()
      await new Promise((r) => setTimeout(r, 30))
    })

    expect(document.body.textContent).toContain('Morph Ball')
    await unmount()
  })

  it('paginates compatible library games beyond 24 entries instead of truncating', async () => {
    const manyRoms = Array.from({ length: 30 }, (_, idx) =>
      makeRom({
        id: `game-${idx + 1}`,
        title: `Mega Game ${String(idx + 1).padStart(2, '0')}`,
        systemId: 'nes',
      }),
    )
    mocks.listRoms.mockResolvedValue(manyRoms)

    const { host, unmount } = await renderAchievements()
    const pagination = host.querySelector('[data-testid="ra-pagination"]')
    expect(pagination).toBeTruthy()
    expect(host.textContent).toContain('Mega Game 01')
    expect(host.textContent).not.toContain('Mega Game 30')

    const buttons = Array.from(pagination!.querySelectorAll('button'))
    const nextBtn = buttons[buttons.length - 1]
    await act(async () => {
      nextBtn.click()
    })
    expect(host.textContent).toContain('Mega Game 30')
    await unmount()
  })

  it('renders Alvanista multiplatform achievements tab with stats and platform filtering', async () => {
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: true,
      ended: false,
      username: 'toymak3r',
      scopes: ['achievements:read'],
    } as AlvanistaStatus)

    mocks.alvanistaAchievements.mockResolvedValue({
      stats: {
        total: 20,
        unlocked: 10,
        totalPoints: 250,
        completionPercentage: 50,
        byPlatform: [
          { platform: 'steam', total: 12, unlocked: 6, completionPercentage: 50 },
          { platform: 'psn', total: 8, unlocked: 4, completionPercentage: 50 },
        ],
      },
      platforms: [],
      recent: [
        {
          source: 'steam',
          name: 'Hollow Knight Pure Vessel',
          description: 'Defeat Pure Vessel',
          iconUrl: null,
          gameOrApp: 'Hollow Knight',
          gameId: null,
          unlockedAt: '2026-10-01T12:00:00Z',
          points: 30,
          names: {},
          descriptions: {},
        },
        {
          source: 'psn',
          name: 'Platinum Astro',
          description: 'Collect all Astro bots',
          iconUrl: null,
          gameOrApp: 'Astro Bot',
          gameId: null,
          unlockedAt: '2026-10-02T12:00:00Z',
          points: 50,
          names: {},
          descriptions: {},
        },
      ],
    })

    const { host, unmount } = await renderAchievements()
    const tabs = Array.from(host.querySelectorAll('[role="tab"]'))
    const alvaTab = tabs.find((el) => el.textContent?.includes('Alvanista')) as HTMLElement | undefined
    expect(alvaTab).toBeTruthy()
    await act(async () => {
      alvaTab!.click()
      await new Promise((r) => setTimeout(r, 30))
    })

    expect(host.querySelector('[data-testid="alva-hero-card"]')?.textContent).toContain('10/20')
    expect(host.textContent).toContain('Hollow Knight Pure Vessel')
    expect(host.textContent).toContain('Platinum Astro')

    const psBtn = Array.from(host.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('PlayStation (4/8)'),
    )
    expect(psBtn).toBeTruthy()
    await act(async () => {
      psBtn!.click()
    })

    expect(host.textContent).toContain('Platinum Astro')
    expect(host.textContent).not.toContain('Hollow Knight Pure Vessel')
    await unmount()
  })
})
