import { describe, expect, it } from 'vitest'
import { platformLabel } from '../../lib/platform'
import { isPartySystem, PARTY_SYSTEMS } from './partySystems'

describe('PARTY_SYSTEMS', () => {
  it('espelha NetplaySystems do servidor, na mesma ordem', () => {
    // Fonte: internal/service/coopparty/venue.go do Alvanista (NetplaySystems).
    // Fora desta lista o POST /parties responde 422 system_not_netplay. Mudou
    // lá, muda aqui e neste teste.
    expect(PARTY_SYSTEMS).toEqual([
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
    ])
  })

  it('usa os mesmos ids de sistema do ReEmu (cada um tem rótulo próprio)', () => {
    for (const id of PARTY_SYSTEMS) expect(platformLabel(id)).not.toBe(id.toUpperCase())
  })

  it('aceita os sistemas dos cores verificados, e não o que um deles também abre', () => {
    expect(isPartySystem('snes')).toBe(true)
    expect(isPartySystem('megadrive')).toBe(true)
    expect(isPartySystem('atari2600')).toBe(true)
    // O ClownMDEmu abre Sega CD, mas o harness só verificou Mega Drive.
    expect(isPartySystem('segacd')).toBe(false)
    expect(isPartySystem('psx')).toBe(false)
  })
})
