import { useEffect } from 'react'
import { useTranslation } from 'react-i18next'
import { create } from 'zustand'
import {
  getBackgroundStatus,
  onBackgroundState,
  setTrayLabels,
  type BackgroundStatus,
  type BackgroundWorkload,
} from '../lib/tauri'

interface BackgroundRuntimeStore {
  inTray: boolean
  webviewSuspended: boolean
  activeCapabilities: string[]
  workloads: BackgroundWorkload[]
  applyStatus: (status: BackgroundStatus) => void
  reset: () => void
}

const INITIAL_STATE = {
  inTray: false,
  webviewSuspended: false,
  activeCapabilities: [] as string[],
  workloads: [] as BackgroundWorkload[],
}

export const useBackgroundStore = create<BackgroundRuntimeStore>((set) => ({
  ...INITIAL_STATE,
  applyStatus: (status) =>
    set({
      inTray: status.inTray,
      webviewSuspended: status.webviewSuspended,
      activeCapabilities: status.activeCapabilities,
      workloads: status.workloads,
    }),
  reset: () => set(INITIAL_STATE),
}))

/**
 * Sincroniza rotulos localizados do System Tray com o backend Rust e observa
 * transicoes de entrada/saida do modo segundo plano para suspender timers e
 * animacoes da WebView enquanto a janela estiver recolhida na bandeja.
 */
export function useBackgroundRuntimeSync() {
  const { t, i18n } = useTranslation()
  const applyStatus = useBackgroundStore((s) => s.applyStatus)

  useEffect(() => {
    void setTrayLabels(t('system.trayOpen'), t('system.trayQuit'), {
      idleStatus: t('system.trayIdleStatus'),
      syncNow: t('system.traySyncNow'),
      syncingSaves: t('system.traySyncingSaves'),
      syncingCatalog: t('system.traySyncingCatalog'),
    }).catch(() => {})
  }, [i18n.language, t])

  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | null = null

    void getBackgroundStatus()
      .then((st) => {
        if (!cancelled) applyStatus(st)
      })
      .catch(() => {})

    void onBackgroundState((st) => {
      if (!cancelled) applyStatus(st)
    }).then((fn) => {
      if (cancelled) fn()
      else unlisten = fn
    })

    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [applyStatus])
}
