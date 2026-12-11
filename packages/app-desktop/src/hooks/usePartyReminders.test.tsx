// @vitest-environment happy-dom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { PartyListDto } from '../lib/tauri'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const api = vi.hoisted(() => ({ partyList: vi.fn(), alvanistaCachedStatus: vi.fn() }))
vi.mock('../lib/tauri', async (orig) => ({ ...(await orig<typeof import('../lib/tauri')>()), ...api }))

import '../i18n'
import { emptyList, member, party } from '../screens/parties/partyFixtures'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore } from '../stores/useToastStore'
import { usePartyReminders } from './usePartyReminders'

function Probe() {
  usePartyReminders()
  return null
}

const MIN = 60_000
let host: HTMLDivElement
let unmount: () => Promise<void>
const at = (ms: number) => new Date(Date.now() + ms).toISOString()
const messages = () => useToastStore.getState().queue.map((t) => t.message)

async function mount(list: PartyListDto) {
  api.partyList.mockResolvedValue(list)
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () =>
    root.render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <MemoryRouter>
          <Probe />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  )
  await act(async () => {
    await vi.advanceTimersByTimeAsync(10)
  })
  unmount = () => act(async () => root.unmount())
}

beforeEach(() => {
  vi.useFakeTimers()
  useToastStore.setState({ queue: [] })
  useRealtimeStore.setState({ selfId: 'alva_me' })
  api.alvanistaCachedStatus.mockResolvedValue({
    connected: true,
    ended: false,
    scopes: ['netplay', 'friends:read'],
  })
})
afterEach(async () => {
  await unmount()
  host.remove()
  vi.useRealTimers()
})

describe('usePartyReminders', () => {
  it('a party in 30 min toasts at 20 min and at 30', async () => {
    await mount(emptyList({ hosting: [party({ startsAt: at(30 * MIN) })] }))
    expect(messages()).toEqual([])
    await act(async () => {
      await vi.advanceTimersByTimeAsync(19 * MIN)
    })
    expect(messages()).toEqual([])
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2 * MIN)
    })
    expect(messages()).toHaveLength(1)
    expect(messages()[0]).toContain('10 min')
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10 * MIN)
    })
    expect(messages()).toHaveLength(2)
    expect(messages()[1]).toContain('agora')
  })

  it('a party in 5 min only toasts at the hour', async () => {
    await mount(emptyList({ member: [party({ startsAt: at(5 * MIN), viewerRole: 'member' })] }))
    await act(async () => {
      await vi.advanceTimersByTimeAsync(6 * MIN)
    })
    expect(messages()).toHaveLength(1)
    expect(messages()[0]).toContain('agora')
  })

  it('names the other member', async () => {
    const bruno = { ...member('alva_bruno'), username: 'bruno' }
    await mount(emptyList({ hosting: [party({ startsAt: at(5 * MIN), members: [member('alva_me', 'host'), bruno] })] }))
    await act(async () => {
      await vi.advanceTimersByTimeAsync(6 * MIN)
    })
    expect(messages()).toEqual(['Super Game com bruno começa agora'])
  })

  it('a party nobody joined uses the nameless text', async () => {
    // Só o host e um pedido sem resposta: ninguém tem a vaga.
    const members = [member('alva_me', 'host'), member('alva_rui', 'member', 'requested')]
    await mount(emptyList({ hosting: [party({ startsAt: at(30 * MIN), members })] }))
    await act(async () => {
      await vi.advanceTimersByTimeAsync(31 * MIN)
    })
    expect(messages()).toEqual([
      'Sua partida de Super Game começa em 10 min',
      'Sua partida de Super Game começa agora',
    ])
  })

  it('a party 28 days out schedules nothing', async () => {
    await mount(emptyList({ hosting: [party({ startsAt: at(28 * 24 * 60 * MIN) })] }))
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4 * 60 * MIN)
    })
    expect(messages()).toEqual([])
  })

  it('ignores parties that are not open', async () => {
    await mount(emptyList({ hosting: [party({ status: 'live', startsAt: at(5 * MIN) })] }))
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10 * MIN)
    })
    expect(messages()).toEqual([])
  })

  it('a party at 25 h is scheduled once it enters the 24 h window, with an unchanged list', async () => {
    await mount(emptyList({ hosting: [party({ startsAt: at(25 * 60 * MIN) })] }))
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2 * 60 * MIN)
    })
    expect(messages()).toEqual([])
    await act(async () => {
      await vi.advanceTimersByTimeAsync(23 * 60 * MIN)
    })
    expect(messages()).toHaveLength(2)
  })

  it('a reminder that already fired does not fire again on a re-plan tick', async () => {
    await mount(emptyList({ hosting: [party({ startsAt: at(5 * MIN) })] }))
    await act(async () => {
      await vi.advanceTimersByTimeAsync(6 * MIN)
    })
    expect(messages()).toHaveLength(1)
    await act(async () => {
      await vi.advanceTimersByTimeAsync(60 * MIN)
    })
    expect(messages()).toHaveLength(1)
  })
})
