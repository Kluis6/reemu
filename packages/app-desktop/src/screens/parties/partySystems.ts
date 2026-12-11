/**
 * Sistemas em que o Alvanista aceita partida marcada pelo ReEmu: espelho de
 * `NetplaySystems` em `internal/service/coopparty/venue.go` do servidor. Fora
 * deles, `POST /parties` responde 422 `system_not_netplay`. São os sistemas de
 * cartucho e arcade dos cores de `NETPLAY_VERIFIED`
 * (`crates/core-catalog/src/netplay.rs`) mapeados no catálogo do GameKave:
 * sistemas de disco óptico (Sega CD, PC Engine CD, Neo Geo CD, PlayStation)
 * ficam de fora de "Marcar partida" (D326), enquanto PlayStation continua
 * habilitado no "Jogar online" imediato. Os ids são os `systemId` do ReEmu, os
 * mesmos que o servidor recebe em `system`.
 */
export const PARTY_SYSTEMS: readonly string[] = [
  'nes',
  'snes',
  'gb',
  'gbc',
  'gba',
  'megadrive',
  'mastersystem',
  'gamegear',
  'sg1000',
  'atari2600',
  'pcengine',
  'supergrafx',
  'arcade',
  'lynx',
  'wonderswan',
  'ngp',
  'supervision',
]

/** O servidor aceita marcar partida para uma ROM deste sistema. */
export function isPartySystem(systemId: string): boolean {
  return PARTY_SYSTEMS.includes(systemId)
}
