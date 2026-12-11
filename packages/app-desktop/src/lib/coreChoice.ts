import type { InstalledCore, RomEntry } from './tauri'
import { isLibretroScanPlatform } from './platform'

// Cores validados com um arquivo de jogo e a BIOS na pasta do sistema.
// Alguns anunciam .bs/.st só para subsistemas ou omitem a extensão no probe.
const snesExpansionCores = new Map([
  ['bs', ['snes9x_libretro', 'mesen-s_libretro', 'mesen2_libretro']],
  ['st', ['snes9x_libretro', 'mesen2_libretro']],
])

const arcadeBoardCores = new Map([
  ['cps1', 'fbalpha2012_cps1_libretro'],
  ['cps2', 'fbalpha2012_cps2_libretro'],
  ['cps3', 'fbalpha2012_cps3_libretro'],
  ['neogeo', 'fbalpha2012_neogeo_libretro'],
])
const dedicatedArcadeCores = new Set(arcadeBoardCores.values())
const midwayCore = 'mame2003_midway_libretro'
dedicatedArcadeCores.add(midwayCore)

export function requiresCompatibleCore(systemId: string | undefined, ext: string, arcadeBoard?: string): boolean {
  return systemId === 'laserdisc' || systemId === 'zx81' || systemId === 'arduboy'
    || (!!systemId && isLibretroScanPlatform(systemId))
    || systemId === 'uzebox' || systemId === 'vaporspec' || systemId === 'gametank'
    || systemId === 'megaduck' || systemId === 'handheld_electronic'
    || systemId === 'arcadia' || systemId === 'vc4000' || systemId === 'elektor'
    || systemId === 'c128' || systemId === 'enterprise' || systemId === 'doom' || systemId === 'tic80'
    || systemId === 'apple_ii' || systemId === 'bbcmicro'
    || systemId === 'neogeo'
    || (systemId === 'arcade' && !!arcadeBoard)
    || (systemId === 'zxspectrum' && ext === 'tzx')
}

/**
 * Ordem dos cores pra um jogo: primeiro os que atendem o SISTEMA do jogo,
 * depois os que aceitam a extensão do arquivo, e por nome. Só a extensão
 * não basta: `.bin` é aceito por dezenas de cores, e a ordem alfabética
 * mandava jogo de Mega Drive (ou de 2600) pro a5200.
 */
export function rankCores(
  cores: readonly InstalledCore[],
  systemId: string | undefined,
  ext: string,
  arcadeBoard?: string,
): InstalledCore[] {
  const boardCore = systemId === 'arcade' ? arcadeBoardCores.get(arcadeBoard ?? '') : undefined
  const compatibleDedicatedCore = arcadeBoard === 'midway' ? midwayCore : boardCore
  const available = systemId && requiresCompatibleCore(systemId, ext, arcadeBoard)
    ? cores.filter((core) => core.systems.includes(systemId) && core.extensions.includes(ext)
        && (!arcadeBoard || core.coreId === compatibleDedicatedCore || !dedicatedArcadeCores.has(core.coreId)))
    : cores
  const preferred = systemId === 'snes' ? snesExpansionCores.get(ext) : undefined
  const score = (c: InstalledCore) => {
    if (preferred) {
      const order = preferred.indexOf(c.coreId)
      if (order >= 0) return order - preferred.length
    }
    return (systemId && c.systems.includes(systemId) ? 0 : 2) + (c.extensions.includes(ext) ? 0 : 1)
  }
  // Para pastas de uma placa conhecida, o core dedicado vem primeiro. Os
  // conjuntos sem placa identificada preferem cores de Arcade de uso geral.
  const arcadePriority = (c: InstalledCore) =>
    c.coreId === boardCore ? -1 : Number(dedicatedArcadeCores.has(c.coreId))
  const cdPriority = (c: InstalledCore) => Number(systemId === 'neogeocd' && c.coreId === 'geolith_libretro')
  return [...available].sort((a, b) =>
    score(a) - score(b) || arcadePriority(a) - arcadePriority(b) || cdPriority(a) - cdPriority(b)
    || a.name.localeCompare(b.name),
  )
}

/** O que a escolha do core lê de uma ROM. */
export type CoreChoiceRom = Pick<RomEntry, 'systemId' | 'filePath'> &
  Partial<Pick<RomEntry, 'contentExtension' | 'arcadeBoard'>>

/** Extensão que decide o core: a interna (jogo compactado) ou a do arquivo. */
export function romExtension(rom: CoreChoiceRom | undefined): string {
  return rom?.contentExtension ?? rom?.filePath.split('.').pop()?.toLowerCase() ?? ''
}

/**
 * O core que abre uma ROM: a escolha da pessoa (`override`), o padrão do
 * sistema (`sysDefaults`) ou o 1º de `rankCores`. Quando o sistema exige um
 * core compatível, só vale um candidato que esteja na lista ranqueada.
 * Vazio quando nada serve.
 */
export function chooseCore(
  rom: CoreChoiceRom | undefined,
  cores: readonly InstalledCore[],
  sysDefaults: Readonly<Record<string, string>>,
  override = '',
): string {
  const ext = romExtension(rom)
  const ranked = rankCores(cores, rom?.systemId, ext, rom?.arcadeBoard)
  const systemDefault = rom ? (sysDefaults[rom.systemId] ?? '') : ''
  if (requiresCompatibleCore(rom?.systemId, ext, rom?.arcadeBoard)) {
    return (
      [override, systemDefault, ranked[0]?.coreId].find((id) =>
        ranked.some((core) => core.coreId === id),
      ) ?? ''
    )
  }
  return override || systemDefault || ranked[0]?.coreId || ''
}

/**
 * Os cores que podem abrir uma ROM numa partida online, na ordem em que
 * valem: o padrão do sistema e depois a lista de `rankCores`, só entre os
 * instalados que atendem o sistema da ROM (o último recurso de `chooseCore`,
 * um core de outro sistema, não serve ao netplay). Quem escolhe entre eles é
 * a verificação de netplay (`netplayCoreVerified`): o primeiro verificado.
 */
export function netplayCoreCandidates(
  rom: CoreChoiceRom,
  cores: readonly InstalledCore[],
  sysDefaults: Readonly<Record<string, string>>,
): string[] {
  const ranked = rankCores(cores, rom.systemId, romExtension(rom), rom.arcadeBoard).filter((c) =>
    c.systems.includes(rom.systemId),
  )
  const ids = [sysDefaults[rom.systemId] ?? '', ...ranked.map((c) => c.coreId)]
  return ids.filter(
    (id, i) => id !== '' && ids.indexOf(id) === i && ranked.some((c) => c.coreId === id),
  )
}
