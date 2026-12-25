// @vitest-environment happy-dom
import { Button, FluentProvider, makeStyles, tokens, webDarkTheme } from '@fluentui/react-components'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, describe, expect, it } from 'vitest'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

/** A classe que o index.css usa para manter o raio do botão no foco de
 *  teclado: a do Griffel para `border-radius: var(--borderRadiusMedium)`. */
const REST_RADIUS_CLASS = 'ft85np5'

const useStyles = makeStyles({ big: { borderRadius: tokens.borderRadiusLarge } })

function Buttons() {
  const s = useStyles()
  return (
    <>
      <Button size="large" id="padrao">padrão</Button>
      <Button size="small" id="pequeno">pequeno</Button>
      <Button size="large" id="proprio" className={s.big}>próprio</Button>
      <Button size="large" shape="circular" id="redondo">redondo</Button>
    </>
  )
}

let host: HTMLDivElement | null = null
afterEach(() => {
  host?.remove()
  host = null
})

describe('raio do botão no foco (index.css)', () => {
  it('a classe do raio de repouso do Fluent continua com o mesmo nome', async () => {
    host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <Buttons />
        </FluentProvider>,
      )
    })
    const has = (id: string) => document.getElementById(id)!.classList.contains(REST_RADIUS_CLASS)
    // raio padrão: a regra do index.css vale
    expect(has('padrao')).toBe(true)
    expect(has('pequeno')).toBe(true)
    // raio escolhido pelo app ou forma redonda: o `mergeClasses` tira a classe
    expect(has('proprio')).toBe(false)
    expect(has('redondo')).toBe(false)
    await act(async () => root.unmount())
  })
})
