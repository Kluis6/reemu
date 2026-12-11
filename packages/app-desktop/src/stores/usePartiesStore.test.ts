import { beforeEach, describe, expect, it } from 'vitest'
import { emptyList, member, party } from '../screens/parties/partyFixtures'
import { effectiveStatus, selectNextParty, usePartiesStore } from './usePartiesStore'

const NOW = Date.parse('2026-12-11T12:00:00Z')
const at = (ms: number) => new Date(NOW + ms).toISOString()
const H = 3_600_000
const ev = (partyId: string, status: string) => ({
  partyId,
  status,
  startsAt: at(H),
  members: [member('alva_you')],
  reason: 'x',
  member: null,
  byHost: null,
})

beforeEach(() => usePartiesStore.setState({ pendingInvite: null, statusById: {} }))

describe('applyUpdate', () => {
  it('applyUpdate_never_regresses_a_closed_party', () => {
    const { applyUpdate } = usePartiesStore.getState()
    applyUpdate(ev('p1', 'closed'))
    applyUpdate(ev('p1', 'live'))
    applyUpdate(ev('p1', 'open'))
    const st = usePartiesStore.getState().statusById
    expect(st.p1).toBe('closed')
    // o que o card mostra: a lista recarregada ainda diz `live`
    expect(effectiveStatus(party({ id: 'p1', status: 'live' }), st)).toBe('closed')
  })
  it('moves_forward_open_to_live', () => {
    const { applyUpdate } = usePartiesStore.getState()
    applyUpdate(ev('p1', 'open'))
    applyUpdate(ev('p1', 'live'))
    expect(usePartiesStore.getState().statusById.p1).toBe('live')
  })
  it('effectiveStatus_falls_back_to_the_list', () => {
    expect(effectiveStatus(party({ id: 'zz', status: 'open' }), {})).toBe('open')
  })
})

describe('selectNextParty', () => {
  it('selectNextParty_picks_live_then_the_earliest_open_within_24h', () => {
    const a = party({ id: 'a', startsAt: at(5 * H) })
    const b = party({ id: 'b', startsAt: at(2 * H) })
    const c = party({ id: 'c', status: 'live', startsAt: at(-H) })
    expect(selectNextParty(emptyList({ hosting: [a], member: [b] }), NOW)?.id).toBe('b')
    expect(selectNextParty(emptyList({ hosting: [a, c], member: [b] }), NOW)?.id).toBe('c')
    expect(selectNextParty(emptyList({ hosting: [party({ startsAt: at(30 * H) })] }), NOW)).toBeNull()
    expect(selectNextParty(null, NOW)).toBeNull()
  })
  it('selectNextParty_ignores_invites_and_closed', () => {
    const l = emptyList({
      invites: [party({ id: 'i', startsAt: at(H) })],
      requests: [party({ id: 'r', startsAt: at(H) })],
      closed: [party({ id: 'x', status: 'closed', startsAt: at(H) })],
    })
    expect(selectNextParty(l, NOW)).toBeNull()
  })
  it('accepts_an_open_party_that_started_up_to_30_minutes_ago', () => {
    const l = emptyList({ hosting: [party({ id: 'late', startsAt: at(-10 * 60_000) })] })
    expect(selectNextParty(l, NOW)?.id).toBe('late')
    const old = emptyList({ hosting: [party({ id: 'old', startsAt: at(-45 * 60_000) })] })
    expect(selectNextParty(old, NOW)).toBeNull()
  })
})
