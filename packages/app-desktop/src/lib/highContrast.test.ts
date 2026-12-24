// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from 'vitest'
import { useThemeStore } from '../stores/useThemeStore'
import { getNavLoop, NAV_LOOP_KEY, setNavLoop } from './focusNav'
import { isHighContrast, setHighContrast } from './highContrast'

describe('alto contraste da Acessibilidade', () => {
  beforeEach(() => {
    localStorage.clear()
    useThemeStore.getState().setPreset('claro')
  })

  it('liga o tema de alto contraste e, ao desligar, devolve o tema de antes', () => {
    setHighContrast(true)
    expect(isHighContrast(useThemeStore.getState().selection)).toBe(true)
    setHighContrast(false)
    expect(useThemeStore.getState().selection).toEqual({ kind: 'preset', id: 'claro' })
  })

  it('devolve o Personalizado com o matiz e o modo de antes', () => {
    useThemeStore.getState().setCustomHue(120)
    const before = useThemeStore.getState().selection
    setHighContrast(true)
    setHighContrast(false)
    expect(useThemeStore.getState().selection).toEqual(before)
  })

  it('sem tema anterior guardado, desligar volta ao tema padrão', () => {
    useThemeStore.getState().setPreset('alto-contraste')
    setHighContrast(false)
    expect(useThemeStore.getState().selection).toEqual({ kind: 'preset', id: 'reemu' })
  })

  it('ligar duas vezes não perde o tema de antes', () => {
    setHighContrast(true)
    setHighContrast(true)
    setHighContrast(false)
    expect(useThemeStore.getState().selection).toEqual({ kind: 'preset', id: 'claro' })
  })
})

describe('volta ao início nas listas (preferência)', () => {
  beforeEach(() => localStorage.clear())

  it('ligada por padrão; desligar grava "off" e religar apaga a chave', () => {
    expect(getNavLoop()).toBe(true)
    setNavLoop(false)
    expect(localStorage.getItem(NAV_LOOP_KEY)).toBe('off')
    expect(getNavLoop()).toBe(false)
    setNavLoop(true)
    expect(localStorage.getItem(NAV_LOOP_KEY)).toBeNull()
    expect(getNavLoop()).toBe(true)
  })
})
