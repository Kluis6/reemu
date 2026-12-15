import { describe, expect, it } from 'vitest'
import { platformBrand } from './platformBrand'

describe('platformBrand', () => {
  it('reconhece as plataformas pelo nome livre', () => {
    expect(platformBrand('Steam Deck')?.background).toBe('#1A9FFF')
    expect(platformBrand('Steam')?.background).toBe('#000000')
    expect(platformBrand('PlayStation 5')?.background).toBe('#003791')
    expect(platformBrand('PS4')?.background).toBe('#003791')
    expect(platformBrand('PlayStation')?.background).toBe('#0070D1')
    expect(platformBrand('Xbox Series X|S')?.background).toBe('#107C10')
    expect(platformBrand('Nintendo Switch 2')?.background).toBe('#E60012')
    expect(platformBrand('GOG')?.background).toBe('#86328A')
    expect(platformBrand('RetroAchievements')?.background).toBe('#1065DF')
    expect(platformBrand('PC')?.background).toBe('#0078D4')
  })

  it('escolhe o texto de maior contraste', () => {
    expect(platformBrand('Xbox')?.foreground).toBe('#FFFFFF')
    expect(platformBrand('Android')?.foreground).toBe('#111111')
    expect(platformBrand('Steam')?.outlined).toBe(true)
    expect(platformBrand('Xbox')?.outlined).toBe(false)
  })

  it('devolve null para o que não conhece', () => {
    expect(platformBrand('')).toBeNull()
    expect(platformBrand('Plataforma X')).toBeNull()
  })
})
