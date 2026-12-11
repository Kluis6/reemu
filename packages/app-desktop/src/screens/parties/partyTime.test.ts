import { describe, expect, it } from 'vitest'
import i18n from '../../i18n'
import { isUpcomingWithin, otherMember, partyStartsLabel } from './partyTime'
import { member, party } from './partyFixtures'

const NOW = Date.parse('2026-12-11T12:00:00Z')
const at = (ms: number) => new Date(NOW + ms).toISOString()
const t = i18n.t as unknown as (k: string, o?: Record<string, unknown>) => string
const H = 3_600_000

describe('partyStartsLabel', () => {
  it('live_wins_over_a_future_starts_at', () => {
    const p = party({ status: 'live', startsAt: at(5 * H) })
    expect(partyStartsLabel(p, NOW, t)).toBe(t('parties.status.live'))
  })
  it('open_in_two_hours_is_relative', () => {
    const p = party({ startsAt: at(2 * H) })
    const label = partyStartsLabel(p, NOW, t)
    expect(label).toBe(
      t('parties.startsIn', {
        when: new Intl.RelativeTimeFormat(i18n.language, { numeric: 'auto' }).format(2, 'hour'),
      }),
    )
  })
  it('open_next_week_is_absolute', () => {
    const p = party({ startsAt: at(7 * 24 * H) })
    const label = partyStartsLabel(p, NOW, t)
    expect(label).not.toBe(t('parties.status.open'))
    expect(label).toBe(
      t('parties.startsAt', {
        when: new Date(p.startsAt).toLocaleString(i18n.language, {
          dateStyle: 'short',
          timeStyle: 'short',
        }),
      }),
    )
  })
  it('open_in_the_past_says_starts_now', () => {
    expect(partyStartsLabel(party({ startsAt: at(-60_000) }), NOW, t)).toBe(t('parties.startsNow'))
  })
  it('closed_and_cancelled_use_their_status', () => {
    expect(partyStartsLabel(party({ status: 'closed' }), NOW, t)).toBe(t('parties.status.closed'))
    expect(partyStartsLabel(party({ status: 'cancelled' }), NOW, t)).toBe(
      t('parties.status.cancelled'),
    )
  })
})

describe('isUpcomingWithin', () => {
  it('isUpcomingWithin_excludes_closed_and_far', () => {
    expect(isUpcomingWithin(party({ startsAt: at(2 * H) }), NOW, 24)).toBe(true)
    expect(isUpcomingWithin(party({ status: 'live', startsAt: at(-H) }), NOW, 24)).toBe(true)
    expect(isUpcomingWithin(party({ status: 'closed', startsAt: at(2 * H) }), NOW, 24)).toBe(false)
    expect(isUpcomingWithin(party({ status: 'cancelled' }), NOW, 24)).toBe(false)
    expect(isUpcomingWithin(party({ startsAt: at(30 * H) }), NOW, 24)).toBe(false)
  })
  it('keeps_an_open_party_for_30_minutes_after_its_time', () => {
    expect(isUpcomingWithin(party({ startsAt: at(-10 * 60_000) }), NOW, 24)).toBe(true)
    expect(isUpcomingWithin(party({ startsAt: at(-31 * 60_000) }), NOW, 24)).toBe(false)
  })
})

describe('otherMember', () => {
  it('returns the guest for the host and the host for a guest', () => {
    const p = party({ members: [member('alva_me', 'host'), member('alva_you')] })
    expect(otherMember(p, 'alva_me')?.alvaId).toBe('alva_you')
    expect(otherMember(p, 'alva_you')?.alvaId).toBe('alva_me')
    expect(otherMember(party({ members: [member('alva_me', 'host')] }), 'alva_me')).toBeNull()
  })
  it('host_sees_the_seat_holder_not_a_requester', () => {
    const p = party({
      members: [member('alva_me', 'host'), member('alva_req', 'guest', 'requested'), member('alva_you', 'guest', 'invited')],
    })
    expect(otherMember(p, 'alva_me')?.alvaId).toBe('alva_you')
    const onlyRequests = party({ members: [member('alva_me', 'host'), member('alva_req', 'guest', 'requested')] })
    expect(otherMember(onlyRequests, 'alva_me')).toBeNull()
  })
  it('falls_back_to_the_viewer_role_without_an_id', () => {
    const p = party({ members: [member('alva_me', 'host'), member('alva_you')] })
    expect(otherMember(p, null)?.alvaId).toBe('alva_you')
    expect(otherMember({ ...p, viewerRole: 'member' }, null)?.alvaId).toBe('alva_me')
  })
})
