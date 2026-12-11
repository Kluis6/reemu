import { describe, expect, it } from 'vitest'
import { platformLabel } from '../../lib/platform'
import { isPartySystem, PARTY_SYSTEMS } from './partySystems'

describe('PARTY_SYSTEMS', () => {
  it('espelha NetplaySystems do servidor, na mesma ordem', () => {
    // Fonte: internal/service/coopparty/venue.go do Alvanista (NetplaySystems).
    // Fora desta lista o POST /parties responde 422 system_not_netplay. Mudou
    // lá, muda aqui e neste teste.
    expect(PARTY_SYSTEMS).toEqual(['nes', 'snes', 'gb', 'gbc', 'gba'])
  })

  it('usa os mesmos ids de sistema do ReEmu (cada um tem rótulo próprio)', () => {
    for (const id of PARTY_SYSTEMS) expect(platformLabel(id)).not.toBe(id.toUpperCase())
  })

  it('o netplay verifica mais sistemas do que a partida marcada aceita', () => {
    expect(isPartySystem('snes')).toBe(true)
    expect(isPartySystem('gba')).toBe(true)
    expect(isPartySystem('megadrive')).toBe(false)
    expect(isPartySystem('mastersystem')).toBe(false)
    expect(isPartySystem('atari2600')).toBe(false)
  })
})
