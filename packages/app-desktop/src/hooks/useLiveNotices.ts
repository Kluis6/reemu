import { useEffect } from 'react'
import { useTranslation } from 'react-i18next'
import i18n from '../i18n'
import { liveSetNoticeLabels, onLiveStateChanged, type LiveState } from '../lib/tauri'
import { sysToast } from '../lib/toast'
import { playUiSound, type UiSound } from '../lib/uiPrefs'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore } from '../stores/useToastStore'
import { realtimeToastsAllowed } from './useAlvanistaRealtime'

export type LiveNotice = 'started' | 'endingSoon' | 'ended'

const WARN_MS = 30_000

/** Reconectar ainda é a mesma transmissão: não conta como começo nem como fim. */
const onAir = (s: LiveState | null) => s?.phase === 'live' || s?.phase === 'reconnecting'

/** Que aviso a passagem de `prev` para `next` merece (função pura, sem relógio próprio). */
export function noticeFor(
  prev: LiveState | null,
  next: LiveState,
  nowMs: number,
  alreadyWarned: boolean,
): LiveNotice | null {
  if (prev) {
    if (next.phase === 'live' && !onAir(prev)) return 'started'
    if (onAir(prev) && !onAir(next)) return 'ended'
  }
  if (next.phase === 'live' && next.endsAt && !alreadyWarned) {
    const left = Date.parse(next.endsAt) - nowMs
    if (left > 0 && left <= WARN_MS) return 'endingSoon'
  }
  return null
}

const SOUNDS: Record<LiveNotice, UiSound> = {
  started: 'liveStart',
  endingSoon: 'liveEnding',
  ended: 'liveEnd',
}

function announce(notice: LiveNotice, state: LiveState) {
  playUiSound(SOUNDS[notice])
  if (!realtimeToastsAllowed(useRealtimeStore.getState().prefs)) return
  let message: string | null = null
  if (notice === 'started') message = i18n.t('live.notice.started')
  else if (notice === 'endingSoon') message = i18n.t('live.notice.endingSoon')
  else if (state.end) message = i18n.t(`live.end.${state.end}`)
  if (!message) return
  useToastStore.getState().push(sysToast(message, notice === 'endingSoon' ? 'Warning' : 'Info'))
}

/** Som e aviso de texto no começo, aos 30 segundos do fim e no fim da transmissão. */
export function useLiveNotices(): void {
  // O aviso do sistema (bandeja no ar e fim por prazo) é montado no Rust: aqui só se entregam
  // os textos no idioma atual, com `{minutes}` intacto.
  const { t, i18n: current } = useTranslation()
  useEffect(() => {
    void liveSetNoticeLabels(
      t('live.osNotice.stillLiveTitle'),
      t('live.osNotice.stillLiveBody'),
      t('live.osNotice.endedTitle'),
      t('live.osNotice.endedBody'),
    ).catch(() => {})
  }, [t, current.language])

  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | null = null
    let prev: LiveState | null = null
    let warned = false
    let timer: ReturnType<typeof setInterval> | null = null

    const stopTimer = () => {
      if (timer !== null) clearInterval(timer)
      timer = null
    }

    const handle = (cur: LiveState, last: LiveState | null) => {
      if (!onAir(cur)) warned = false
      const notice = noticeFor(last, cur, Date.now(), warned)
      if (notice === 'endingSoon') warned = true
      if (notice) announce(notice, cur)
    }

    const onState = (next: LiveState) => {
      const last = prev
      prev = next
      handle(next, last)
      // O relógio só roda enquanto há prazo para avisar.
      stopTimer()
      if (next.phase === 'live' && next.endsAt && !warned) {
        timer = setInterval(() => {
          if (prev) handle(prev, prev)
          if (warned) stopTimer()
        }, 1000)
      }
    }

    void onLiveStateChanged(onState).then((fn) => {
      if (cancelled) fn()
      else unlisten = fn
    })

    return () => {
      cancelled = true
      stopTimer()
      unlisten?.()
    }
  }, [])
}
