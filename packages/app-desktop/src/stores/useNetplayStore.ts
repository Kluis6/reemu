import { create } from 'zustand'
import type { NetplayInviteDto, NetplayStatusDto } from '../lib/tauri'

export const INITIAL_NETPLAY_STATUS: NetplayStatusDto = {
  phase: 'idle',
  sessionId: null,
  role: null,
  peer: null,
  expiresAt: null,
  gameIdKnown: null,
  path: null,
  rttMs: null,
  rollbackAvg: null,
  rollbackMax: null,
  stalls: null,
  resyncs: null,
  inputDelay: null,
  stalled: false,
  transfer: null,
  transferKind: null,
  endReason: null,
  localPort: null,
  swapSidesSupported: false,
  partyId: null,
}

export interface NetplayStore {
  status: NetplayStatusDto
  invite: NetplayInviteDto | null
  setStatus: (s: NetplayStatusDto) => void
  setInvite: (i: NetplayInviteDto | null) => void
}

export const useNetplayStore = create<NetplayStore>((set) => ({
  status: INITIAL_NETPLAY_STATUS,
  invite: null,
  setStatus: (status) => set({ status }),
  setInvite: (invite) => set({ invite }),
}))

export const selectInMatch = (s: NetplayStore) =>
  s.status.phase === 'connecting' || s.status.phase === 'running'
