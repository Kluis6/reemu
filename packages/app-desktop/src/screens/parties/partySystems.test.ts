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
      'pcengine',
      'supergrafx',
      'arcade',
      'lynx',
      'wonderswan',
      'ngp',
      'supervision',
    ])
  })

  it('usa os mesmos ids de sistema do ReEmu (cada um tem rótulo próprio)', () => {
    for (const id of PARTY_SYSTEMS) expect(platformLabel(id)).not.toBe(id.toUpperCase())
  })

  it('aceita os sistemas dos cores verificados, e não sistemas de disco óptico', () => {
    expect(isPartySystem('snes')).toBe(true)
    expect(isPartySystem('megadrive')).toBe(true)
    expect(isPartySystem('atari2600')).toBe(true)
    expect(isPartySystem('pcengine')).toBe(true)
    expect(isPartySystem('supergrafx')).toBe(true)
    expect(isPartySystem('arcade')).toBe(true)
    expect(isPartySystem('lynx')).toBe(true)
    expect(isPartySystem('wonderswan')).toBe(true)
    expect(isPartySystem('ngp')).toBe(true)
    expect(isPartySystem('supervision')).toBe(true)
    // Sistemas de disco óptico ficam fora de "Marcar partida" (D326).
    expect(isPartySystem('segacd')).toBe(false)
    expect(isPartySystem('pcenginecd')).toBe(false)
    expect(isPartySystem('neogeocd')).toBe(false)
    expect(isPartySystem('psx')).toBe(false)
  })
})
