import { useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useLocation } from 'react-router-dom'
import i18n from '../i18n'
import { voiceErrorKey } from '../lib/voiceErrors'
import {
  alvanistaCancel,
  alvanistaConnect,
  onVoiceStatus,
  voicePrefsGet,
  voiceState,
} from '../lib/tauri'
import { sysToast } from '../lib/toast'
import { useToastStore } from '../stores/useToastStore'
import { otherPerson, useVoiceStore } from '../stores/useVoiceStore'
import { useAlvanistaCachedStatus } from './useCreatorRadar'
import { ALVANISTA_STATUS_KEY } from './useAlvanistaStatusSync'
import { ALVANISTA_CACHED_KEY } from './useEffectiveProfile'

/**
 * Assinante único do estado da voz. Montado uma vez em `RootLayout`: lê o
 * estado ao abrir e segue o evento `voice-status`. Só lê e guarda: o
 * consentimento nunca nasce daqui (D381), mesmo com `needsScope` ligado.
 */
export function useVoiceEvents() {
  useEffect(() => {
    let cancelled = false
    const off = onVoiceStatus((st) => {
      if (!cancelled) useVoiceStore.getState().setStatus(st)
    })
    void voiceState(true)
      .then((st) => {
        if (!cancelled) useVoiceStore.getState().setStatus(st)
      })
      .catch(() => {})
    void voicePrefsGet()
      .then((on) => {
        if (!cancelled) useVoiceStore.getState().setAutoNetplayLocal(on)
      })
      .catch(() => {})
    return () => {
      cancelled = true
      off()
    }
  }, [])
}

/** A conta tem o escopo `voice`? Sem conexão, não. */
export function useHasVoiceScope(): boolean {
  const alva = useAlvanistaCachedStatus().data
  const needsScope = useVoiceStore((s) => s.status.needsScope)
  return Boolean(
    alva?.connected && !alva.ended && (alva.scopes ?? []).includes('voice') && !needsScope,
  )
}

/**
 * Pede o escopo `voice`. Só roda quando a pessoa clica (D381): quem chama
 * é um `onClick`, nunca um efeito.
 */
export function useVoiceConsent() {
  const qc = useQueryClient()
  const [connecting, setConnecting] = useState(false)
  const busy = useRef(false)

  const ask = useCallback(async (): Promise<boolean> => {
    if (busy.current) return false
    busy.current = true
    setConnecting(true)
    try {
      const next = await alvanistaConnect(i18n.language, false, ['voice'])
      qc.setQueryData(ALVANISTA_STATUS_KEY, next)
      qc.setQueryData(ALVANISTA_CACHED_KEY, next)
      void qc.invalidateQueries({ queryKey: ALVANISTA_CACHED_KEY })
      void qc.invalidateQueries({ queryKey: ['alvanista-realtime'] })
      const st = await voiceState(true).catch(() => null)
      if (st) useVoiceStore.getState().setStatus(st)
      return true
    } catch {
      return false
    } finally {
      busy.current = false
      setConnecting(false)
    }
  }, [qc])

  const cancel = useCallback(() => {
    void alvanistaCancel().catch(() => {})
  }, [])

  return { ask, cancel, connecting }
}

/** Atender e recusar, com o pedido de escopo no meio quando falta. */
export function useAnswerCall() {
  const { t } = useTranslation()
  const push = useToastStore((s) => s.push)
  const hasScope = useHasVoiceScope()
  const consent = useVoiceConsent()
  const [ended, setEnded] = useState(false)

  const toast = (code: string) =>
    push(sysToast(t(voiceErrorKey(code, { answering: true })), 'Error'))

  const accept = useCallback(async () => {
    setEnded(false)
    if (!hasScope) {
      const ok = await consent.ask()
      if (!ok) return
      // O toque pode ter acabado enquanto a pessoa consentia.
      if (useVoiceStore.getState().status.phase !== 'incoming') {
        setEnded(true)
        return
      }
    }
    const err = await useVoiceStore.getState().accept()
    if (err === 'not_ringing') setEnded(true)
    else if (err) toast(err)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hasScope, consent.ask])

  const decline = useCallback(async () => {
    setEnded(false)
    const err = await useVoiceStore.getState().decline()
    if (err === 'not_ringing') setEnded(true)
    else if (err) toast(err)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  return {
    hasScope,
    accept,
    decline,
    /** O toque acabou antes da resposta: sem erro, só o aviso. */
    ended,
    dismissEnded: () => setEnded(false),
    connecting: consent.connecting,
    cancelConnect: consent.cancel,
  }
}

/** Dentro da partida (`/play/:romId`): nada de voz por cima do jogo. */
export function useInPlay(): boolean {
  return useLocation().pathname.startsWith('/play/')
}

/** A outra pessoa da ligação em curso (ou de quem está tocando). */
export function useOtherPerson() {
  const status = useVoiceStore((s) => s.status)
  const self = useAlvanistaCachedStatus().data?.username ?? null
  return otherPerson(status, self)
}
