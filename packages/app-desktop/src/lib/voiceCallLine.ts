export type VoiceCallOutcome = 'answered' | 'missed' | 'declined'

/** Minutos arredondados para cima, no mínimo 1. */
export const callMinutes = (seconds: number) => Math.max(1, Math.ceil(seconds / 60))

/** Lê o `metadata` de uma mensagem de sistema; nulo se não for uma ligação. */
export function voiceCallMeta(
  metadata: Record<string, unknown> | null | undefined,
): { outcome: VoiceCallOutcome; durationS: number } | null {
  if (!metadata || metadata.kind !== 'voice_call') return null
  const o = metadata.outcome
  const outcome: VoiceCallOutcome = o === 'missed' || o === 'declined' ? o : 'answered'
  const d = Number(metadata.duration_s)
  return { outcome, durationS: Number.isFinite(d) && d > 0 ? d : 0 }
}
