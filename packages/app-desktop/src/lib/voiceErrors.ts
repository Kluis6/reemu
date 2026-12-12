/**
 * Do código curto que a voz devolve (rejeição de comando ou `status.error`)
 * para a chave de texto. Um bloqueio nunca aparece como tal: quem foi
 * bloqueado vê o mesmo "só entre Gamers" de quem não é Gamer.
 */
export type VoiceErrorKey =
  | 'voice.busy'
  | 'voice.callEndedMeanwhile'
  | 'voice.errors.paused'
  | 'voice.errors.notFriends'
  | 'voice.errors.micDenied'
  | 'netplay.errors.account_muted'
  | 'voice.errors.failed'

const MIC_OR_DEVICE = new Set(['no_microphone', 'no_output', 'audio_failed', 'mic_denied'])

export function voiceErrorKey(
  code: unknown,
  ctx: { answering?: boolean } = {},
): VoiceErrorKey {
  const c = typeof code === 'string' ? code : code instanceof Error ? code.message : ''
  if (c === 'busy') return 'voice.busy'
  if (c === 'voice_paused') return 'voice.errors.paused'
  if (c === 'blocked' || c === 'not_friends') return 'voice.errors.notFriends'
  if (MIC_OR_DEVICE.has(c)) return 'voice.errors.micDenied'
  if (c === 'not_ringing' && ctx.answering) return 'voice.callEndedMeanwhile'
  if (c === 'account_muted') return 'netplay.errors.account_muted'
  return 'voice.errors.failed'
}

/** `voice_disabled` não é erro para mostrar: a fase "disabled" esconde a voz. */
export const isSilentVoiceError = (code: unknown) => code === 'voice_disabled'

export type VoiceReportErrorKey =
  | 'voice.errors.reportDescriptionRequired'
  | 'voice.errors.reportLimit'
  | 'voice.errors.reportUnavailable'
  | 'voice.errors.reportFailed'

/** Falhas do envio da denúncia: texto próprio, não o da ligação. */
export function voiceReportErrorKey(code: unknown): VoiceReportErrorKey {
  const c = typeof code === 'string' ? code : code instanceof Error ? code.message : ''
  if (c === 'description_required') return 'voice.errors.reportDescriptionRequired'
  if (c === 'report_limit_reached') return 'voice.errors.reportLimit'
  if (c === 'reports_unavailable') return 'voice.errors.reportUnavailable'
  return 'voice.errors.reportFailed'
}
