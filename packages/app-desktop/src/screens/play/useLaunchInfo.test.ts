// @vitest-environment happy-dom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it } from 'vitest'
import { useLaunchInfo, type LaunchInfo } from './useLaunchInfo'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let cleanup: (() => Promise<void>) | null = null
afterEach(async () => {
  await cleanup?.()
  cleanup = null
})

/** Monta o hook em `/play/r1` com o `state` dado; devolve as leituras. */
async function readLaunch(state: unknown): Promise<Array<LaunchInfo | null>> {
  const seen: Array<LaunchInfo | null> = []
  function Probe() {
    seen.push(useLaunchInfo('r1').launch)
    return null
  }
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  await act(async () =>
    root.render(
      createElement(
        QueryClientProvider,
        { client: qc },
        createElement(
          MemoryRouter,
          { initialEntries: [{ pathname: '/play/r1', search: '?core=snes9x_libretro', state }] },
          createElement(Probe),
        ),
      ),
    ),
  )
  cleanup = async () => {
    await act(async () => root.unmount())
    host.remove()
  }
  return seen
}

const BASE = { coreId: 'snes9x_libretro', romPath: 'C:/j/Mario.sfc', title: 'Mario', system: 'SNES' }

describe('useLaunchInfo', () => {
  it('host_intent_keeps_party_fields', async () => {
    const seen = await readLaunch({
      ...BASE,
      netplay: { kind: 'host', partyId: 'p1', inviteAlvaId: 'alva_you' },
    })
    expect(seen.at(-1)?.netplay).toEqual({ kind: 'host', partyId: 'p1', inviteAlvaId: 'alva_you' })
  })

  it('a plain host intent stays without party fields', async () => {
    const seen = await readLaunch({ ...BASE, netplay: { kind: 'host' } })
    expect(seen.at(-1)?.netplay).toStrictEqual({ kind: 'host' })
  })

  it('keeps the same object across renders (primitive memo)', async () => {
    const seen = await readLaunch({
      ...BASE,
      netplay: { kind: 'host', partyId: 'p1', inviteAlvaId: 'alva_you' },
    })
    const objects = seen.filter((l) => l !== null)
    expect(objects.length).toBeGreaterThan(0)
    expect(new Set(objects).size).toBe(1)
  })
})
