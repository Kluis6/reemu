// @vitest-environment happy-dom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type {
  PartyInviteEventDto,
  PartyRequestEventDto,
  PartyUpdatedEventDto,
} from '../lib/tauri'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const api = vi.hoisted(() => ({
  onPartyInvite: vi.fn(),
  onPartyRequest: vi.fn(),
  onPartyUpdated: vi.fn(),
}))
vi.mock('../lib/tauri', async (orig) => ({ ...(await orig<typeof import('../lib/tauri')>()), ...api }))

import '../i18n'
import { emptyList, party, member } from '../screens/parties/partyFixtures'
import { usePartiesStore } from '../stores/usePartiesStore'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore } from '../stores/useToastStore'
import { usePartyEvents } from './usePartyEvents'

function Probe() {
  usePartyEvents()
  return null
}

let onInvite: (e: PartyInviteEventDto) => void
let onRequest: (e: PartyRequestEventDto) => void
let onUpdated: (e: PartyUpdatedEventDto) => void
let qc: QueryClient
let invalidate: { mock: { calls: unknown[][] }; mockClear: () => void }
let host: HTMLDivElement
let unmount: () => Promise<void>

beforeEach(async () => {
  useToastStore.setState({ queue: [] })
  usePartiesStore.setState({ pendingInvite: null, statusById: {} })
  const prefs = useRealtimeStore.getState().prefs
  useRealtimeStore.setState({
    streamConnected: false,
    selfId: 'alva_me',
    prefs: { ...prefs, toastsEnabled: true },
  })
  api.onPartyInvite.mockReset().mockImplementation((cb) => {
    onInvite = cb
    return () => {}
  })
  api.onPartyRequest.mockReset().mockImplementation((cb) => {
    onRequest = cb
    return () => {}
  })
  api.onPartyUpdated.mockReset().mockImplementation((cb) => {
    onUpdated = cb
    return () => {}
  })
  qc = new QueryClient()
  invalidate = vi.spyOn(qc, 'invalidateQueries') as unknown as typeof invalidate
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () =>
    root.render(
      <QueryClientProvider client={qc}>
        <MemoryRouter>
          <Probe />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  )
  unmount = () => act(async () => root.unmount())
})
afterEach(async () => {
  await unmount()
  host.remove()
})

const invalidatedParties = () =>
  invalidate.mock.calls.some(([f]: unknown[]) => JSON.stringify((f as { queryKey: unknown }).queryKey) === '["parties"]')

describe('usePartyEvents', () => {
  it('party-invite fills pendingInvite, invalidates and pushes a toast with an action', async () => {
    const ev: PartyInviteEventDto = {
      partyId: 'p1',
      host: { alvaId: 'alva_h', username: 'Hana', avatarUrl: null },
      game: party().game,
      startsAt: new Date().toISOString(),
      hasContent: true,
      romId: null,
    } as PartyInviteEventDto
    await act(async () => onInvite(ev))
    expect(usePartiesStore.getState().pendingInvite?.partyId).toBe('p1')
    expect(invalidatedParties()).toBe(true)
    const toast = useToastStore.getState().queue[0]
    expect(toast.message).toBe('Hana marcou Super Game com você')
    expect(toast.action?.label).toBeTruthy()
  })

  it('party-request pushes a toast and invalidates', async () => {
    await act(async () =>
      onRequest({
        partyId: 'p1',
        requester: { alvaId: 'alva_r', username: 'Rui', avatarUrl: null },
      } as PartyRequestEventDto),
    )
    expect(useToastStore.getState().queue[0].message).toContain('Rui')
    expect(invalidatedParties()).toBe(true)
  })

  it('party-updated started pushes a toast and applies the status', async () => {
    await act(async () =>
      onUpdated({
        partyId: 'p1',
        status: 'live',
        startsAt: new Date().toISOString(),
        members: [member('alva_h', 'host'), member('alva_you')],
        reason: 'started',
        member: null,
        byHost: null,
      }),
    )
    expect(useToastStore.getState().queue[0].message).toBe('A partida começou')
    expect(usePartiesStore.getState().statusById.p1).toBe('live')
    expect(invalidatedParties()).toBe(true)
  })

  it('party-updated with an unlisted reason has no toast', async () => {
    await act(async () =>
      onUpdated({
        partyId: 'p1',
        status: 'open',
        startsAt: new Date().toISOString(),
        members: [],
        reason: 'member_joined',
        member: null,
        byHost: null,
      }),
    )
    expect(useToastStore.getState().queue).toHaveLength(0)
  })

  it('discreet mode silences the toasts but still invalidates', async () => {
    const prefs = useRealtimeStore.getState().prefs
    useRealtimeStore.setState({ prefs: { ...prefs, toastsEnabled: false } })
    await act(async () =>
      onUpdated({
        partyId: 'p1',
        status: 'live',
        startsAt: new Date().toISOString(),
        members: [],
        reason: 'started',
        member: null,
        byHost: null,
      }),
    )
    expect(useToastStore.getState().queue).toHaveLength(0)
    expect(invalidatedParties()).toBe(true)
  })

  describe('names in party-updated, with production-shaped frames', () => {
    // O quadro de cada membro traz só `requested`, `invited` e `confirmed`, e
    // também chega a quem agiu. Quem recusou some do quadro.
    const bruno = { ...member('alva_bruno', 'member', 'invited'), username: 'bruno' }
    const rui = { ...member('alva_rui', 'member', 'requested'), username: 'rui' }
    const me = member('alva_me', 'host')
    const ana = { ...member('alva_ana', 'host'), username: 'ana' }
    const hosted = (members = [me, bruno]) => party({ id: 'p1', hostAlvaId: 'alva_me', viewerRole: 'host', members })
    const invited = party({
      id: 'p2',
      hostAlvaId: 'alva_ana',
      viewerRole: 'member',
      viewerStatus: 'invited',
      members: [ana, member('alva_me', 'member', 'invited')],
    })
    const frame = (partyId: string, reason: string, members: PartyUpdatedEventDto['members']) =>
      onUpdated({ partyId, status: 'open', startsAt: new Date().toISOString(), members, reason, member: null, byHost: null })
    const messages = () => useToastStore.getState().queue.map((q) => q.message)

    it('the host hears who declined: the invitee gone from the frame, from the cached list', async () => {
      qc.setQueryData(['parties'], emptyList({ hosting: [hosted()] }))
      await act(async () => frame('p1', 'declined', [me]))
      expect(messages()).toEqual(['bruno recusou a partida'])
    })

    it('the invitee who declined gets the frame too and no toast', async () => {
      qc.setQueryData(['parties'], emptyList({ invites: [invited] }))
      await act(async () => frame('p2', 'declined', [ana]))
      expect(messages()).toEqual([])
    })

    it('a request the host turned down is the host own act: no toast', async () => {
      qc.setQueryData(['parties'], emptyList({ hosting: [hosted([me, rui])] }))
      await act(async () => frame('p1', 'declined', [me]))
      expect(messages()).toEqual([])
    })

    it('a decline with nobody to name uses the nameless text with the game', async () => {
      qc.setQueryData(['parties'], emptyList({ hosting: [hosted([me])] }))
      await act(async () => frame('p1', 'declined', [me]))
      expect(messages()).toEqual(['Um convidado recusou a partida de Super Game'])
    })

    it('a decline for a party missing from the list has no toast and never names the wrong person', async () => {
      await act(async () => frame('p1', 'declined', [me, { ...member('alva_x', 'member', 'confirmed'), username: 'x' }]))
      expect(messages()).toEqual([])
    })

    it('the host hears who accepted', async () => {
      qc.setQueryData(['parties'], emptyList({ hosting: [hosted()] }))
      await act(async () => frame('p1', 'confirmed', [me, { ...bruno, status: 'confirmed' }]))
      expect(messages()).toEqual(['bruno vai jogar'])
    })

    it('the guest who accepted gets the frame too and no toast about themself', async () => {
      qc.setQueryData(['parties'], emptyList({ invites: [invited] }))
      await act(async () => frame('p2', 'confirmed', [ana, member('alva_me', 'member', 'confirmed')]))
      expect(messages()).toEqual([])
    })

    it('a confirmed frame with no confirmed guest names nobody', async () => {
      await act(async () => frame('p1', 'confirmed', [ana, rui]))
      expect(messages()).toEqual([])
    })
  })

  describe('party-updated with member and byHost (servidor que já manda os dois)', () => {
    // O servidor só manda `member` e `byHost`, sempre juntos, a quem veria a
    // linha: o host, a própria pessoa e, numa confirmação, outro confirmado.
    const me = member('alva_me', 'host')
    const ana = { ...member('alva_ana', 'host'), username: 'ana' }
    const bruno = { alvaId: 'alva_bruno', username: 'bruno', avatarUrl: null }
    const self = { alvaId: 'alva_me', username: 'eu', avatarUrl: null }
    const hosted = party({ id: 'p1', hostAlvaId: 'alva_me', viewerRole: 'host', members: [me] })
    const requested = party({
      id: 'p3',
      hostAlvaId: 'alva_ana',
      viewerRole: 'member',
      viewerStatus: 'requested',
      members: [ana, member('alva_me', 'member', 'requested')],
    })
    const frame = (
      partyId: string,
      reason: string,
      who: PartyUpdatedEventDto['member'],
      byHost: boolean,
      members: PartyUpdatedEventDto['members'] = [],
    ) => onUpdated({ partyId, status: 'open', startsAt: new Date().toISOString(), members, reason, member: who, byHost })
    const messages = () => useToastStore.getState().queue.map((q) => q.message)

    it('the host hears who declined from the frame, with no cached list', async () => {
      await act(async () => frame('p1', 'declined', bruno, false, [me]))
      expect(messages()).toEqual(['bruno recusou a partida'])
    })

    it('the host who turned a request down hears nothing', async () => {
      qc.setQueryData(['parties'], emptyList({ hosting: [hosted] }))
      await act(async () => frame('p1', 'declined', bruno, true, [me]))
      expect(messages()).toEqual([])
    })

    it('the requester hears that the host turned them down, with the host and the game', async () => {
      qc.setQueryData(['parties'], emptyList({ requests: [requested] }))
      await act(async () => frame('p3', 'declined', self, true, [ana]))
      expect(messages()).toEqual(['ana recusou seu pedido para entrar na partida de Super Game'])
    })

    it('without the party in the list the requester still hears it, without names', async () => {
      await act(async () => frame('p3', 'declined', self, true, [ana]))
      expect(messages()).toEqual(['Seu pedido para entrar numa partida foi recusado'])
    })

    it('the invitee who declined hears nothing about themself', async () => {
      await act(async () => frame('p2', 'declined', self, false, [ana]))
      expect(messages()).toEqual([])
    })

    it('the host hears who accepted an invitation', async () => {
      await act(async () => frame('p1', 'confirmed', bruno, false, [me]))
      expect(messages()).toEqual(['bruno vai jogar'])
    })

    it('the host who accepted a request hears nothing; the guest hears nothing about themself', async () => {
      await act(async () =>
        frame('p1', 'confirmed', bruno, true, [me, { ...member('alva_bruno', 'member', 'confirmed'), username: 'bruno' }]),
      )
      await act(async () => frame('p2', 'confirmed', self, false, [ana]))
      expect(messages()).toEqual([])
    })

    it('without selfId, the cached list decides; without it either, no toast', async () => {
      useRealtimeStore.setState({ selfId: null })
      qc.setQueryData(['parties'], emptyList({ requests: [requested], hosting: [hosted] }))
      await act(async () => frame('p3', 'declined', self, true, [ana]))
      // A host, by the cached list: the guest who accepted is news.
      await act(async () =>
        frame('p1', 'confirmed', bruno, false, [me, { ...member('alva_bruno', 'member', 'confirmed'), username: 'bruno' }]),
      )
      // Not in the list: not knowing who is who, nothing is said.
      await act(async () => frame('p9', 'declined', bruno, false, []))
      expect(messages()).toEqual(['ana recusou seu pedido para entrar na partida de Super Game', 'bruno vai jogar'])
    })

    it('a frame with byHost but no member never reaches memberToast', async () => {
      qc.setQueryData(['parties'], emptyList({ requests: [requested] }))
      await act(async () => frame('p3', 'declined', null, true, [ana, member('alva_me', 'member', 'requested')]))
      expect(messages()).toEqual([])
    })

    it('a member left or removed is not a toast', async () => {
      await act(async () => frame('p1', 'left', bruno, false, [me]))
      await act(async () => frame('p1', 'removed', bruno, true, [me]))
      expect(messages()).toEqual([])
    })

    it('a username that fell back to the alva_id takes the name from the cached list', async () => {
      const withBruno = party({
        id: 'p1',
        hostAlvaId: 'alva_me',
        viewerRole: 'host',
        members: [me, { ...member('alva_bruno', 'member', 'invited'), username: 'bruno' }],
      })
      qc.setQueryData(['parties'], emptyList({ hosting: [withBruno] }))
      await act(async () =>
        frame('p1', 'confirmed', { alvaId: 'alva_bruno', username: 'alva_bruno', avatarUrl: null }, false, [me]),
      )
      expect(messages()).toEqual(['bruno vai jogar'])
    })
  })

  it('streamConnected false to true invalidates the parties', async () => {
    invalidate.mockClear()
    await act(async () => useRealtimeStore.setState({ streamConnected: true }))
    expect(invalidatedParties()).toBe(true)
  })
})
