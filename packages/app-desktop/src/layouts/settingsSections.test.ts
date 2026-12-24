import { describe, expect, it } from 'vitest'
import { groupOfSection, hubGroup, SETTINGS_GROUPS, SETTINGS_SECTIONS } from './settingsSections'

describe('grupos das Configurações', () => {
  it('são 6 e cada categoria mora em exatamente um grupo', () => {
    expect(SETTINGS_GROUPS).toHaveLength(6)
    for (const { key } of SETTINGS_SECTIONS) {
      const owners = SETTINGS_GROUPS.filter((g) => (g.sections as readonly string[]).includes(key))
      expect(owners.map((g) => g.key), key).toHaveLength(1)
    }
  })

  it('grupo de uma categoria só abre direto nela (sem grade)', () => {
    for (const g of SETTINGS_GROUPS.filter((x) => x.sections.length === 1)) {
      expect(g.key).toBe(g.sections[0])
      expect(hubGroup(g.key)).toBeUndefined()
    }
    expect(hubGroup('conta')?.id).toBe('account')
    expect(groupOfSection('emuladores')?.key).toBe('jogos')
    expect(groupOfSection('aparencia')).toBeUndefined()
  })
})
