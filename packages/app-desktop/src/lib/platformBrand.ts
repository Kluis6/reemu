/**
 * Cor de marca das plataformas que aparecem em texto livre vindo do
 * Alvanista (ex.: "Steam Deck", "PlayStation 5"), para o selo da plataforma
 * no cartão do gamer em Minha rede.
 *
 * Fontes (2026-12-15):
 * - Simple Icons (`data/simple-icons.json`), que guarda a cor de cada marca
 *   com a página oficial de onde ela saiu: PlayStation #0070D1 e
 *   PS3/PS4/PS5/PSP/Vita #003791 (playstation.com), Steam #000000 e
 *   Steam Deck #1A9FFF (Steamworks › Branding), GOG.com #86328A (CD PROJEKT
 *   › logotypes), Epic Games #313131 (Epic brand guidelines), Android
 *   #3DDC84 (Android brand guidelines), RetroAchievements #1065DF (RAWeb),
 *   Sega #0089CF, Atari #E4202E, Battle.net #4381C3, Apple/iOS #000000.
 * - Xbox #107C10: Xbox Brand Guidelines (2019-04-15, PMS 362).
 * - Nintendo #E60012 e Windows #0078D4: a Nintendo e a Microsoft não
 *   publicam a cor em guia público acessível; valores de uso corrente,
 *   **não verificados** em documento oficial.
 */

export interface PlatformBrand {
  /** Fundo do selo (a cor da marca). */
  background: string
  /** Texto do selo, escolhido pelo maior contraste com o fundo. */
  foreground: string
  /** Fundo quase preto (Steam, Apple, Epic): pede contorno para não sumir
   *  nos temas escuros. */
  outlined: boolean
}

const RULES: ReadonlyArray<readonly [RegExp, string]> = [
  // Ordem importa: o mais específico primeiro ("Steam Deck" antes de "Steam").
  [/steam\s*deck/, '#1A9FFF'],
  [/\bsteam\b/, '#000000'],
  [/\b(ps\s?[2-5]|ps\s?vita|psp|playstation\s*([2-5]|vita|portable))\b/, '#003791'],
  [/\b(playstation|psn|ps1|psx)\b/, '#0070D1'],
  [/\bxbox\b/, '#107C10'],
  [/\b(nintendo|switch|wii|3ds|nds|gamecube|game\s*boy|gba|n64|snes|nes|famicom)\b/, '#E60012'],
  [/\bgog\b/, '#86328A'],
  [/\bepic\b/, '#313131'],
  [/retro\s*achievements/, '#1065DF'],
  [/\b(sega|mega\s*drive|genesis|dreamcast|saturn|master\s*system|game\s*gear)\b/, '#0089CF'],
  [/\batari\b/, '#E4202E'],
  [/battle\.?net/, '#4381C3'],
  [/\bandroid\b/, '#3DDC84'],
  [/\b(ios|iphone|ipad|mac\s?os|apple)\b/, '#000000'],
  [/\b(windows|pc)\b/, '#0078D4'],
]

/** Luminância relativa (WCAG 2.x) de uma cor `#RRGGBB`. */
function luminance(hex: string): number {
  const channel = (i: number) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
  }
  return 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
}

function contrast(a: number, b: number): number {
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
}

const WHITE = '#FFFFFF'
const DARK = '#111111'

/** Cor da marca de uma plataforma, ou `null` se não reconhecida. */
export function platformBrand(platform: string): PlatformBrand | null {
  const name = platform.trim().toLowerCase()
  if (!name) return null
  const hit = RULES.find(([re]) => re.test(name))
  if (!hit) return null
  const background = hit[1]
  const l = luminance(background)
  const foreground = contrast(l, luminance(WHITE)) >= contrast(l, luminance(DARK)) ? WHITE : DARK
  return { background, foreground, outlined: l < 0.035 }
}
