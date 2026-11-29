import { describe, expect, it } from 'vitest'
import {
  curateAchievementLibrary,
  isNonGameUtilityRom,
  isRaCompatibleRom,
  sortAchievementGames,
  type CachedAchievementProgress,
} from './achievementsCatalog'
import type { RomEntry } from './tauri'

function makeRom(overrides: Partial<RomEntry> & Pick<RomEntry, 'id' | 'title'>): RomEntry {
  return {
    systemId: 'atari2600',
    filePath: `/roms/${overrides.id}.a26`,
    boxart: null,
    lastPlayedAt: null,
    addedAt: 1000,
    isFavorite: false,
    playTimeSecs: 0,
    ...overrides,
  }
}

describe('achievementsCatalog', () => {
  it('filters out ZZZ(notgame), BIOS entries, and unsupported platforms while deduplicating variants', () => {
    const roms: RomEntry[] = [
      makeRom({
        id: 'junk-1',
        title: 'ZZZ(notgame):##demos##',
        filePath: '/roms/ZZZ(notgame)_demos.a26',
      }),
      makeRom({
        id: 'junk-2',
        title: 'ZZZ(notgame):## Unofficial Compilations ##',
        filePath: '/roms/ZZZ(notgame)_unofficial_1.a26',
      }),
      makeRom({
        id: 'bios-1',
        title: '[BIOS] PlayStation SCPH-1001',
        systemId: 'psx',
        filePath: '/roms/[BIOS] PlayStation (USA).bin',
      }),
      makeRom({
        id: 'unsupported-1',
        title: 'Dragon Lair',
        systemId: 'laserdisc',
        filePath: '/roms/dlair.iso',
      }),
      makeRom({
        id: 'surf-usa',
        title: '2 Pak Special - Challenge - Surfing (USA)',
        cleanTitle: '2 Pak Special - Challenge - Surfing',
        region: 'NA',
        playTimeSecs: 120,
      }),
      makeRom({
        id: 'surf-pal',
        title: '2 Pak Special - Challenge - Surfing (Europe)',
        cleanTitle: '2 Pak Special - Challenge - Surfing',
        region: 'EU',
        playTimeSecs: 180,
      }),
      makeRom({
        id: 'sm-1',
        title: 'Super Metroid (JU) [!]',
        systemId: 'snes',
        filePath: '/roms/Super Metroid (JU) [!].sfc',
      }),
    ]

    expect(isNonGameUtilityRom(roms[0])).toBe(true)
    expect(isNonGameUtilityRom(roms[2])).toBe(true)
    expect(isRaCompatibleRom(roms[3])).toBe(false)

    const curated = curateAchievementLibrary(roms, 'pt-BR')
    expect(curated.map((g) => g.title)).toEqual([
      '2 Pak Special - Challenge - Surfing',
      'Super Metroid',
    ])
    expect(curated[0].playTimeSecs).toBe(300)
    expect(curated[0].regionBadges).toEqual(['USA', 'PAL'])
  })

  it('sorts games by unlocked progress, recent play, playtime, favorite, and cover art', () => {
    const games = curateAchievementLibrary(
      [
        makeRom({ id: 'alpha', title: 'Adventure', systemId: 'atari2600' }),
        makeRom({
          id: 'cover',
          title: 'Zelda',
          systemId: 'nes',
          boxart: 'http://cover.localhost/cover',
        }),
        makeRom({ id: 'fav', title: 'Metroid', systemId: 'nes', isFavorite: true }),
        makeRom({
          id: 'played',
          title: 'Castlevania',
          systemId: 'nes',
          lastPlayedAt: 2000,
          playTimeSecs: 600,
        }),
        makeRom({
          id: 'unlocked',
          title: 'Chrono Trigger',
          systemId: 'snes',
          lastPlayedAt: 1500,
          playTimeSecs: 300,
        }),
      ],
      'pt-BR',
    )

    const progress = new Map<string, CachedAchievementProgress>([
      [
        'unlocked',
        {
          unlocked: 5,
          total: 20,
          unlockedPoints: 50,
          totalPoints: 200,
          badgeUrl: null,
        },
      ],
    ])

    const ordered = sortAchievementGames(games, 'activity', 'pt-BR', progress)
    expect(ordered.map((g) => g.id)).toEqual(['unlocked', 'played', 'fav', 'cover', 'alpha'])
  })
})
