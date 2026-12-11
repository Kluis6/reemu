import { useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import i18n from '../i18n'
import { sysToast } from '../lib/toast'
import { otherMember } from '../screens/parties/partyTime'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore } from '../stores/useToastStore'
import { PARTIES_ROUTE } from './usePartyEvents'
import { useParties, usePartiesEnabled } from './useParties'

const REMINDER_LEAD_MS = 10 * 60_000
/** Só se agenda o que cai nas próximas 24 h: `setTimeout` acima de 2^31-1 ms dispara na hora. */
const HORIZON_MS = 24 * 3_600_000
/** A janela de 24 h anda com o relógio, não só com a lista: reavalia neste passo. */
const REPLAN_MS = 15 * 60_000

/**
 * Lembretes das próprias partidas (10 min antes e na hora). Não passam pelo
 * modo discreto: são compromissos da pessoa. Um passo de 15 min
 * reavalia a janela de 24 h mesmo com a lista igual.
 */
export function usePartyReminders() {
  const enabled = usePartiesEnabled()
  const { data } = useParties(enabled)
  const navigate = useNavigate()
  const [tick, setTick] = useState(0)
  // lembretes já disparados (partida, horário, tipo): reavaliar não repete
  const fired = useRef(new Set<string>())

  useEffect(() => {
    const id = setInterval(() => setTick((n) => n + 1), REPLAN_MS)
    return () => clearInterval(id)
  }, [])

  useEffect(() => {
    if (!data) return
    const t = i18n.t as unknown as (k: string, o?: Record<string, unknown>) => string
    const now = Date.now()
    const selfId = useRealtimeStore.getState().selfId
    const timers: ReturnType<typeof setTimeout>[] = []

    for (const p of [...data.hosting, ...data.member]) {
      if (p.status !== 'open') continue
      const startsMs = Date.parse(p.startsAt)
      const other = otherMember(p, selfId)
      const params = { game: p.game.title, user: other?.username ?? other?.alvaId ?? '' }
      // Ninguém tem a vaga (aberta, ou só pedidos sem resposta): sem nome.
      const plan: [number, string][] = other
        ? [
            [startsMs - REMINDER_LEAD_MS, 'parties.toast.reminder10'],
            [startsMs, 'parties.toast.reminderNow'],
          ]
        : [
            [startsMs - REMINDER_LEAD_MS, 'parties.toast.reminder10Unnamed'],
            [startsMs, 'parties.toast.reminderNowUnnamed'],
          ]
      for (const [fireAt, key] of plan) {
        const delay = fireAt - now
        const mark = `${p.id}|${p.startsAt}|${key}`
        if (delay <= 0 || delay > HORIZON_MS || fired.current.has(mark)) continue
        timers.push(
          setTimeout(() => {
            fired.current.add(mark)
            const item = sysToast(t(key, params), 'Info')
            item.durationMs = 8000
            item.action = {
              label: t('parties.toast.openAction'),
              onClick: () => navigate(PARTIES_ROUTE),
            }
            useToastStore.getState().push(item)
          }, delay),
        )
      }
    }
    return () => timers.forEach(clearTimeout)
  }, [data, navigate, tick])
}
