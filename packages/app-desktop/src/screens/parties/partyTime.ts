import type { PartyDto, PartyMemberDto } from '../../lib/tauri'
import i18n from '../../i18n'

type Translate = (key: string, options?: Record<string, unknown>) => string

const HOUR_MS = 3_600_000
const MINUTE_MS = 60_000

/** Quanto uma partida `open` continua "próxima" depois da hora marcada. */
export const UPCOMING_GRACE_MS = 30 * MINUTE_MS

/** Texto do horário: `live` vence qualquer `starts_at`; até 24 h é relativo. */
export function partyStartsLabel(p: PartyDto, nowMs: number, t: Translate): string {
  if (p.status === 'live') return t('parties.status.live')
  if (p.status !== 'open') return t(`parties.status.${p.status}`)
  const startsMs = Date.parse(p.startsAt)
  if (startsMs <= nowMs) return t('parties.startsNow')
  const diff = startsMs - nowMs
  if (diff <= 24 * HOUR_MS) {
    const rtf = new Intl.RelativeTimeFormat(i18n.language, { numeric: 'auto' })
    const when =
      diff < HOUR_MS
        ? rtf.format(Math.max(1, Math.round(diff / MINUTE_MS)), 'minute')
        : rtf.format(Math.round(diff / HOUR_MS), 'hour')
    return t('parties.startsIn', { when })
  }
  const when = new Date(startsMs).toLocaleString(i18n.language, {
    dateStyle: 'short',
    timeStyle: 'short',
  })
  return t('parties.startsAt', { when })
}

/**
 * O outro participante da partida. Sem `myAlvaId`, vale o papel do
 * espectador: o host vê quem tem a vaga (convidado ou confirmado, nunca
 * quem só pediu para entrar), os demais veem o host.
 */
export function otherMember(p: PartyDto, myAlvaId: string | null): PartyMemberDto | null {
  const me = myAlvaId ?? (p.viewerRole === 'host' ? p.hostAlvaId : null)
  if (me === null || me !== p.hostAlvaId) {
    return p.members.find((m) => m.alvaId === p.hostAlvaId && m.alvaId !== me) ?? null
  }
  return p.members.find((m) => m.alvaId !== me && m.status !== 'requested') ?? null
}

/**
 * `live`, ou `open` com horário entre agora (menos a tolerância) e
 * `nowMs + hours`. A tolerância mantém a partida visível quando o horário
 * acaba de passar e o rótulo diz "Começa agora".
 */
export function isUpcomingWithin(p: PartyDto, nowMs: number, hours: number): boolean {
  if (p.status === 'live') return true
  if (p.status !== 'open') return false
  const startsMs = Date.parse(p.startsAt)
  return startsMs >= nowMs - UPCOMING_GRACE_MS && startsMs <= nowMs + hours * HOUR_MS
}

/** `YYYY-MM-DDTHH:mm` no fuso local, o formato do `datetime-local`. */
export function toLocalInput(ms: number): string {
  const d = new Date(ms)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`
}
