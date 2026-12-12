import { create } from 'zustand'
import {
  voiceCallAccept,
  voiceCallDecline,
  voiceCallHangup,
  voiceCallStart,
  voiceCanCall,
  voicePrefsSet,
  voiceSetMic,
  type VoicePersonDto,
  type VoiceStatusDto,
} from '../lib/tauri'

/** Antes da primeira leitura a voz fica escondida: "disabled" não desenha nada. */
export const INITIAL_VOICE_STATUS: VoiceStatusDto = {
  phase: 'disabled',
  call: null,
  micOn: true,
  speaking: [],
  error: null,
  needsScope: false,
  endedReason: null,
}

const codeOf = (e: unknown): string =>
  typeof e === 'string' ? e : e instanceof Error ? e.message : 'failed'

export interface VoiceStore {
  status: VoiceStatusDto
  /** A preferência da conta (D387); a leitura vem do servidor. */
  autoNetplay: boolean
  setStatus: (s: VoiceStatusDto) => void
  /** A denúncia aberta: mora aqui para sobreviver ao fim da ligação. */
  report: { open: boolean; username: string }
  openReport: (username: string) => void
  closeReport: () => void
  /** Quem estava do outro lado na última ligação em curso. */
  lastOther: VoicePersonDto | null
  setLastOther: (p: VoicePersonDto | null) => void
  /** Aviso pós-ligação já dispensado (por tempo ou pelo botão Fechar). */
  endedDismissed: boolean
  dismissedCallId: string | null
  dismissEnded: () => void
  setAutoNetplayLocal: (on: boolean) => void
  /** Cada ação devolve `null` quando deu certo, ou o código curto da falha. */
  start: (alvaId: string) => Promise<string | null>
  accept: () => Promise<string | null>
  decline: () => Promise<string | null>
  hangup: () => Promise<string | null>
  setMic: (on: boolean) => Promise<string | null>
  canCall: (alvaId: string) => Promise<boolean>
  setAutoNetplay: (on: boolean) => Promise<string | null>
}

function nextStatusSlice(prev: VoiceStore, status: VoiceStatusDto): Partial<VoiceStore> {
  if (status.phase !== 'ended') {
    const clearLast = status.phase === 'idle' || status.phase === 'disabled'
    return {
      status,
      endedDismissed: false,
      dismissedCallId: null,
      ...(clearLast ? { lastOther: null } : {}),
    }
  }
  const nextId = status.call?.id ?? null
  const sameDismissed =
    prev.endedDismissed &&
    ((nextId !== null && nextId === prev.dismissedCallId) ||
      (prev.status.phase === 'ended' && nextId === prev.dismissedCallId))
  return {
    status,
    endedDismissed: sameDismissed,
  }
}

export const useVoiceStore = create<VoiceStore>((set) => {
  const run = async (fn: () => Promise<VoiceStatusDto>): Promise<string | null> => {
    try {
      const next = await fn()
      set((prev) => nextStatusSlice(prev, next))
      return null
    } catch (e) {
      return codeOf(e)
    }
  }
  return {
    status: INITIAL_VOICE_STATUS,
    autoNetplay: false,
    setStatus: (status) => set((prev) => nextStatusSlice(prev, status)),
    report: { open: false, username: '' },
    openReport: (username) => set({ report: { open: true, username } }),
    closeReport: () => set((s) => ({ report: { ...s.report, open: false } })),
    lastOther: null,
    setLastOther: (lastOther) => set({ lastOther }),
    endedDismissed: false,
    dismissedCallId: null,
    dismissEnded: () =>
      set((s) =>
        s.status.phase === 'ended'
          ? { endedDismissed: true, dismissedCallId: s.status.call?.id ?? null }
          : s,
      ),
    setAutoNetplayLocal: (autoNetplay) => set({ autoNetplay }),
    start: (alvaId) => run(() => voiceCallStart(alvaId)),
    accept: () => run(voiceCallAccept),
    decline: () => run(voiceCallDecline),
    hangup: () => run(voiceCallHangup),
    setMic: (on) => run(() => voiceSetMic(on)),
    canCall: (alvaId) => voiceCanCall(alvaId).catch(() => false),
    setAutoNetplay: async (on) => {
      try {
        set({ autoNetplay: await voicePrefsSet(on) })
        return null
      } catch (e) {
        return codeOf(e)
      }
    },
  }
})

/** Há ligação em curso (tocando, conectando ou ativa) com a outra pessoa. */
export const selectInCall = (s: VoiceStore) =>
  s.status.call !== null &&
  (s.status.phase === 'outgoing' ||
    s.status.phase === 'connecting' ||
    s.status.phase === 'active')

export const selectRingingIn = (s: VoiceStore) =>
  s.status.phase === 'incoming' && s.status.call !== null

/**
 * O outro lado da ligação. Quem liga e quem atende vêm no quadro; o nome de
 * quem está conectado diz qual dos dois sou eu (o quadro de toque só traz
 * quem liga).
 */
export function otherPerson(status: VoiceStatusDto, selfUsername: string | null) {
  const call = status.call
  if (!call) return null
  if (!call.callee) return call.caller
  const me = selfUsername?.toLowerCase() ?? null
  if (me && call.caller.username.toLowerCase() === me) return call.callee
  if (me && call.callee.username.toLowerCase() === me) return call.caller
  return status.phase === 'outgoing' ? call.callee : call.caller
}
