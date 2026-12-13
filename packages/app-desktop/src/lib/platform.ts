import i18n from "../i18n";
import type { RomEntry } from "./bindings/RomEntry";
import libretroPlatformData from "../../../../crates/library-scan/src/libretro-platforms.txt?raw";

const LIBRETRO_LABELS = new Map(
  libretroPlatformData.split(/\r?\n/)
    .filter((line) => line && !line.startsWith("#"))
    .map((line) => {
      const [id, name] = line.split("|");
      return [id, name] as const;
    }),
);

export function isLibretroScanPlatform(systemId: string): boolean {
  return LIBRETRO_LABELS.has(systemId);
}

const CATEGORY_LABELS: Record<string, string> = {
  "arcade-cps1": "Capcom CPS-1",
  "arcade-cps2": "Capcom CPS-2",
  "arcade-cps3": "Capcom CPS-3",
  "arcade-neogeo": "Neo Geo MVS / AES",
  "arcade-pgm": "IGS PGM",
  "arcade-midway": "Midway Arcade",
  naomi2: "NAOMI 2",
  fds: "Famicom Disk System",
  satellaview: "Satellaview",
  sufamiturbo: "Sufami Turbo",
  msx1: "MSX1",
  msx2: "MSX2",
  msx2plus: "MSX2+",
  msxturbor: "MSX turbo R",
  wonderswancolor: "WonderSwan Color",
};

export function libraryPlatform(rom: Pick<RomEntry, "systemId" | "arcadeBoard" | "systemVariant">): string {
  if (rom.systemId === "neogeo") return "arcade-neogeo";
  if (rom.systemId === "arcade" && rom.arcadeBoard) return `arcade-${rom.arcadeBoard}`;
  return rom.systemVariant ?? rom.systemId;
}
/**
 * `system_id` do backend → nome curto de plataforma pra UI (chips, abas,
 * filtro). O backend usa ids técnicos (`snes`, `n64`); aqui viram rótulos
 * legíveis. Ids desconhecidos caem no próprio id em maiúsculas.
 */
const LABELS: Record<string, string> = {
  nes: "Nintendo (NES)",
  snes: "Super Nintendo",
  n64: "Nintendo 64",
  gamecube: "GameCube",
  triforce: "Triforce",
  gb: "Game Boy",
  gbc: "Game Boy Color",
  gba: "Game Boy Advance",
  vb: "Virtual Boy",
  megadrive: "Mega Drive",
  mastersystem: "Master System",
  gamegear: "Game Gear",
  sega32x: "Sega 32X",
  segacd: "Sega CD",
  saturn: "Sega Saturn",
  dreamcast: "Dreamcast",
  naomi: "NAOMI",
  atomiswave: "Atomiswave",
  neogeocd: "Neo Geo CD",
  neogeo: "Neo Geo MVS / AES",
  cdi: "CD-i",
  psx: "PlayStation",
  ps2: "PlayStation 2",
  psp: "PlayStation Portable",
  pcengine: "PC Engine",
  pcenginecd: "PC Engine CD",
  pcfx: "PC-FX",
  atari2600: "Atari 2600",
  atari7800: "Atari 7800",
  lynx: "Atari Lynx",
  wonderswan: "WonderSwan",
  ngp: "Neo Geo Pocket",
  coleco: "ColecoVision",
  intellivision: "Intellivision",
  "3do": "3DO",
  nds: "Nintendo DS",
  sg1000: "SG-1000",
  supergrafx: "SuperGrafx",
  atari5200: "Atari 5200",
  atari8bit: "Atari 8-bit",
  atarist: "Atari ST",
  jaguar: "Atari Jaguar",
  pokemini: "Pokémon Mini",
  supervision: "Supervision",
  msx: "MSX",
  chip8: "CHIP-8",
  arduboy: "Arduboy",
  uzebox: "Uzebox",
  vaporspec: "VaporSpec",
  gametank: "GameTank",
  megaduck: "Mega Duck / Cougar Boy",
  handheld_electronic: "Handheld Electronic",
  arcadia: "Emerson Arcadia 2001",
  vc4000: "Interton VC 4000",
  elektor: "Elektor TV Games Computer",
  vectrex: "Vectrex",
  odyssey2: "Odyssey²",
  c64: "Commodore 64",
  c128: "Commodore 128",
  apple_ii: "Apple II",
  bbcmicro: "Acorn BBC Micro",
  enterprise: "Enterprise 64 / 128",
  doom: "Doom",
  tic80: "TIC-80",
  amiga: "Amiga",
  x68000: "Sharp X68000",
  laserdisc: "LaserDisc",
  zxspectrum: "ZX Spectrum",
  zx81: "Sinclair ZX81",
  amstradcpc: "Amstrad CPC",
  dos: "DOS",
  scummvm: "ScummVM",
  pc: "PC",
  arcade: "Arcade",
  disc: "Disco",
};

export function platformLabel(systemId: string): string {
  // "Disco" (ROM sem plataforma identificada) é o único rótulo traduzível;
  // o resto são nomes próprios de console.
  if (systemId === "disc") return i18n.t("platform.disc");
  return LABELS[systemId] ?? CATEGORY_LABELS[systemId] ?? LIBRETRO_LABELS.get(systemId) ?? systemId.toUpperCase();
}

/** `[systemId, rótulo]` de todas as plataformas conhecidas, ordenado pelo
 *  rótulo — pro seletor de plataforma na edição manual de uma ROM. */
export function knownPlatforms(): [string, string][] {
  return [...Object.entries(LABELS), ...LIBRETRO_LABELS].sort((a, b) => a[1].localeCompare(b[1]));
}
