/**
 * Sistemas em que o Alvanista aceita partida marcada pelo ReEmu: espelho de
 * `NetplaySystems` em `internal/service/coopparty/venue.go` do servidor. Fora
 * deles, `POST /parties` responde 422 `system_not_netplay`. São os sistemas
 * que os cores de `NETPLAY_VERIFIED` (`crates/core-catalog/src/netplay.rs`)
 * declaram, menos o Sega CD: o ClownMDEmu o abre, mas o harness só rodou Mega
 * Drive, e um disco precisa de BIOS (que a oferta de ROM não transfere), passa
 * do teto de 64 MiB e não tem um `rom_md5` único (D326). Os ids são os
 * `systemId` do ReEmu, os mesmos que o servidor recebe em `system`.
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
]

/** O servidor aceita marcar partida para uma ROM deste sistema. */
export function isPartySystem(systemId: string): boolean {
  return PARTY_SYSTEMS.includes(systemId)
}
