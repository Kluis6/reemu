import { cleanSeedQuery } from '../components/catalog/cleanSeedQuery'
import { groupRoms, type GroupedRomEntry } from './romGrouping'
import type { RomEntry } from './tauri'

export type AchievementSortMode = 'activity' | 'title' | 'playtime' | 'recent'
export type AchievementScopeFilter = 'all' | 'played' | 'favorites'

/**
 * Sistemas que possuem catalogo no RetroAchievements, espelhando
 * `crates/achievements/src/console.rs::console_id_for_system`.
 */
const RA_SUPPORTED_SYSTEMS = new Set<string>([
  'megadrive',
  'genesis',
  'n64',
  'snes',
  'gb',
  'gba',
  'gbc',
  'nes',
  'fds',
  'pcengine',
  'supergrafx',
  'pcenginecd',
  'segacd',
  'sega32x',
  'mastersystem',
  'psx',
  'ps1',
  'lynx',
  'ngp',
  'ngpc',
  'gamegear',
  'gamecube',
  'gc',
  'jaguar',
  'nds',
  'dsi',
  'wii',
  'ps2',
  'odyssey2',
  'pokemini',
  'atari2600',
  'atari5200',
  'atari8bit',
  'atari7800',
  'dos',
  'arcade',
  'naomi',
  'atomiswave',
  'vb',
  'msx',
  'c64',
  'zx81',
  'sg1000',
  'amiga',
  'atarist',
  'amstradcpc',
  'saturn',
  'dreamcast',
  'psp',
  'cdi',
  '3do',
  'coleco',
  'intellivision',
  'vectrex',
  'pcfx',
  'x68000',
  'wonderswan',
  'wonderswancolor',
  'neogeocd',
  'zxspectrum',
  'handheld_electronic',
  '3ds',
  'supervision',
  'megaduck',
  'arduboy',
  'wasm4',
  'uzebox',
  'disc',
])

const DISC_LIKE_EXT_RE = /\.(?:chd|cue|iso|bin|ccd|mds|pbp|cso|rvz|gcz|wbfs)$/i

const NON_GAME_MARKER_RE =
  /(?:^|\b)zzz\s*[_(-]*\s*notgame|\(\s*notgame\s*\)|^\[bios\]|\(\s*bios\s*\)|\(\s*(?:test\s+program|diagnostic\s+cartridge|enhancement\s+chip)\s*\)/i

const GOODTOOLS_HASH_BANNER_RE = /^#+\s*.*\s*#+$/

function fileStem(filePath: string): string {
  const base = filePath.split(/[/\\]/).pop() ?? filePath
  const dot = base.lastIndexOf('.')
  return dot > 0 ? base.slice(0, dot) : base
}

/** Verifica se a ROM pertence a uma plataforma atendida pelo RetroAchievements. */
export function isRaCompatibleRom(rom: Pick<RomEntry, 'systemId' | 'filePath'>): boolean {
  const sys = rom.systemId.trim().toLowerCase()
  if (sys === 'laserdisc') return false
  if (RA_SUPPORTED_SYSTEMS.has(sys)) return true
  if (!sys && DISC_LIKE_EXT_RE.test(rom.filePath)) return true
  return false
}

/**
 * Detecta entradas utilitarias, pastas marcadoras de sets GoodTools/TOSEC
 * (`ZZZ(notgame):##demos##`) e imagens de BIOS que nao sao jogos.
 */
export function isNonGameUtilityRom(
  rom: Pick<RomEntry, 'title' | 'cleanTitle' | 'userTitle' | 'filePath'>,
): boolean {
  if (rom.userTitle?.trim()) return false
  const candidates = [rom.title, rom.cleanTitle ?? '', fileStem(rom.filePath)]
  for (const raw of candidates) {
    const trimmed = raw.trim()
    if (!trimmed) continue
    if (NON_GAME_MARKER_RE.test(trimmed)) return true
    const withoutPrefix = trimmed.replace(/^zzz[^:]*:\s*/i, '').trim()
    if (GOODTOOLS_HASH_BANNER_RE.test(withoutPrefix)) return true
  }
  return false
}

/** Limpa sufixos tecnicos de dump quando a ROM ainda exibe o nome cru do arquivo. */
export function cleanAchievementGameTitle(
  rom: Pick<RomEntry, 'title' | 'cleanTitle' | 'userTitle'>,
): string {
  if (rom.userTitle?.trim()) return rom.userTitle.trim()
  if (rom.cleanTitle?.trim()) return rom.cleanTitle.trim()
  const raw = rom.title.trim()
  if (!raw) return raw
  if (/[([]|^#\d+/.test(raw) || /[_]{2,}/.test(raw)) {
    const cleaned = cleanSeedQuery(raw)
    if (cleaned) return cleaned
  }
  return raw
}

/**
 * Filtra sistemas compativeis com RetroAchievements, remove entradas nao-jogo
 * (`ZZZ(notgame)`, `[BIOS]`) e agrupa dumps regionais/duplicadas em um unico item.
 */
export function curateAchievementLibrary(
  roms: readonly RomEntry[],
  uiLanguage?: string,
): GroupedRomEntry[] {
  const eligible = roms.filter((rom) => isRaCompatibleRom(rom) && !isNonGameUtilityRom(rom))
  return groupRoms(eligible, uiLanguage).map((group) => ({
    ...group,
    title: cleanAchievementGameTitle(group),
  }))
}

export interface CachedAchievementProgress {
  unlocked: number
  total: number
  unlockedPoints: number
  totalPoints: number
  badgeUrl: string | null
}

/** Ordena jogos curados priorizando atividade real quando `sort === 'activity'`. */
export function sortAchievementGames(
  games: readonly GroupedRomEntry[],
  sort: AchievementSortMode,
  locale: string,
  progressByRomId?: ReadonlyMap<string, CachedAchievementProgress>,
): GroupedRomEntry[] {
  const collator = new Intl.Collator(locale, { numeric: true, sensitivity: 'base' })
  return [...games].sort((a, b) => {
    if (sort === 'title') {
      return collator.compare(a.title, b.title)
    }
    if (sort === 'recent') {
      if (b.addedAt !== a.addedAt) return b.addedAt - a.addedAt
      return collator.compare(a.title, b.title)
    }
    if (sort === 'playtime') {
      if (b.playTimeSecs !== a.playTimeSecs) return b.playTimeSecs - a.playTimeSecs
      const lp = (b.lastPlayedAt ?? 0) - (a.lastPlayedAt ?? 0)
      if (lp !== 0) return lp
      return collator.compare(a.title, b.title)
    }

    // `activity`: progresso desbloqueado > jogados recentemente > tempo de jogo > favoritos > capa > A-Z
    const progA = progressByRomId?.get(a.id)
    const progB = progressByRomId?.get(b.id)
    const unlockedA = progA?.unlocked ?? 0
    const unlockedB = progB?.unlocked ?? 0
    if ((unlockedA > 0) !== (unlockedB > 0)) return unlockedB > 0 ? 1 : -1
    if (unlockedA !== unlockedB) return unlockedB - unlockedA

    const playedA = a.lastPlayedAt != null || a.playTimeSecs > 0
    const playedB = b.lastPlayedAt != null || b.playTimeSecs > 0
    if (playedA !== playedB) return playedB ? 1 : -1

    const lastDiff = (b.lastPlayedAt ?? 0) - (a.lastPlayedAt ?? 0)
    if (lastDiff !== 0) return lastDiff

    if (b.playTimeSecs !== a.playTimeSecs) return b.playTimeSecs - a.playTimeSecs
    if (a.isFavorite !== b.isFavorite) return a.isFavorite ? -1 : 1

    const hasArtA = a.boxart ? 1 : 0
    const hasArtB = b.boxart ? 1 : 0
    if (hasArtA !== hasArtB) return hasArtB - hasArtA

    return collator.compare(a.title, b.title)
  })
}
