/**
 * Sistemas em que o Alvanista aceita partida marcada pelo ReEmu: espelho de
 * `NetplaySystems` em `internal/service/coopparty/venue.go` do servidor. Fora
 * deles, `POST /parties` responde 422 `system_not_netplay`. O netplay em si
 * verifica mais sistemas (Mega Drive, Master System, Atari 2600...): lá
 * "Jogar online" vale e "Marcar partida" ainda não. Os ids são os `systemId`
 * do ReEmu, os mesmos que o servidor recebe em `system`.
 */
export const PARTY_SYSTEMS: readonly string[] = ['nes', 'snes', 'gb', 'gbc', 'gba']

/** O servidor aceita marcar partida para uma ROM deste sistema. */
export function isPartySystem(systemId: string): boolean {
  return PARTY_SYSTEMS.includes(systemId)
}
