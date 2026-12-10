import { useEffect } from 'react'
import i18n from '../i18n'
import {
  netplayState,
  onNetplayInvite,
  onNetplayStatus,
  onNetplayToast,
  type NetplayStatusDto,
} from '../lib/tauri'
import { sysToast } from '../lib/toast'
import { useNetplayStore } from '../stores/useNetplayStore'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore, type ToastVariant } from '../stores/useToastStore'
import { realtimeToastsAllowed } from './useAlvanistaRealtime'

function toastVariantFor(kind: string): ToastVariant {
  if (kind === 'connected' || kind === 'hardcore_back') return 'Success'
  if (kind === 'desync') return 'Error'
  if (kind === 'invite_declined' || kind === 'invite_expired' || kind === 'softcore') {
    return 'Warning'
  }
  return 'Info'
}

function applyStatus(status: NetplayStatusDto) {
  const st = useNetplayStore.getState()
  st.setStatus(status)
  if (status.phase !== 'invited' && st.invite !== null) {
    st.setInvite(null)
  }
}

/**
 * Assinante único dos eventos de partida online vindos do processo pai.
 * Montado uma vez em `RootLayout` para funcionar tanto nas telas do launcher
 * quanto dentro de `/play/:romId`.
 */
export function useNetplayEvents() {
  useEffect(() => {
    let cancelled = false

    const offStatus = onNetplayStatus((status) => {
      if (!cancelled) applyStatus(status)
    })

    const offInvite = onNetplayInvite((invite) => {
      if (!cancelled) useNetplayStore.getState().setInvite(invite)
    })

    const offToast = onNetplayToast((kind) => {
      if (cancelled) return
      const prefs = useRealtimeStore.getState().prefs
      if (!realtimeToastsAllowed(prefs)) return
      const translate = i18n.t as unknown as (key: string) => string
      const key = `netplay.toast.${kind}`
      const msg = translate(key)
      if (msg && msg !== key) {
        useToastStore.getState().push(sysToast(msg, toastVariantFor(kind)))
      }
    })

    void netplayState()
      .then((initial) => {
        if (!cancelled) applyStatus(initial)
      })
      .catch(() => {})

    return () => {
      cancelled = true
      offStatus()
      offInvite()
      offToast()
    }
  }, [])
}
