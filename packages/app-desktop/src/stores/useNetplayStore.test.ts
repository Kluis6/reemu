import { beforeEach, describe, expect, it } from 'vitest'
import type { NetplayInviteDto, NetplayStatusDto } from '../lib/tauri'
import { INITIAL_NETPLAY_STATUS, selectInMatch, useNetplayStore } from './useNetplayStore'

const sampleInvite: NetplayInviteDto = {
  sessionId: 's1',
  host: { alvaId: 'alva_host', username: 'toy', avatarUrl: null },
  gameTitle: 'Super Metroid',
  system: 'snes',
  coreId: 'snes9x_libretro',
  coreVersion: '1.63',
  hasContent: true,
  romId: 'rom-1',
  romOffer: false,
  expiresAt: '2026-12-09T23:00:00Z',
  partyId: null,
  partyMemberStatus: null,
}

describe('useNetplayStore', () => {
  beforeEach(() => {
    useNetplayStore.setState({
      status: INITIAL_NETPLAY_STATUS,
      invite: null,
    })
  })

  it('starts without a party', () => {
    expect(INITIAL_NETPLAY_STATUS.partyId).toBeNull()
  })

  it('starts in idle and updates selectInMatch for connecting and running', () => {
    expect(useNetplayStore.getState().status.phase).toBe('idle')
    expect(selectInMatch(useNetplayStore.getState())).toBe(false)

    const running: NetplayStatusDto = {
      ...INITIAL_NETPLAY_STATUS,
      phase: 'running',
      sessionId: 's1',
      role: 'host',
    }
    useNetplayStore.getState().setStatus(running)
    expect(selectInMatch(useNetplayStore.getState())).toBe(true)
  })

  it('keeps invite independent of setStatus until setInvite(null) clears it', () => {
    useNetplayStore.getState().setInvite(sampleInvite)
    useNetplayStore.getState().setStatus(INITIAL_NETPLAY_STATUS)
    expect(useNetplayStore.getState().invite).toEqual(sampleInvite)

    useNetplayStore.getState().setInvite(null)
    expect(useNetplayStore.getState().invite).toBeNull()
  })
})
