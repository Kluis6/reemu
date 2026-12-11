import { useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'
import { useNavigate } from 'react-router-dom'
import i18n from '../i18n'
import {
  onPartyInvite,
  onPartyRequest,
  onPartyUpdated,
  type PartyDto,
  type PartyListDto,
  type PartyMemberDto,
  type PartyUpdatedEventDto,
} from '../lib/tauri'
import { sysToast } from '../lib/toast'
import { usePartiesStore } from '../stores/usePartiesStore'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore } from '../stores/useToastStore'
import { realtimeToastsAllowed } from './useAlvanistaRealtime'
import { findParty, PARTIES_QUERY_KEY } from './useParties'

export const PARTIES_ROUTE = '/rede?aba=partidas'

type Translate = (k: string, o?: Record<string, unknown>) => string

const nameOf = (m: PartyMemberDto) => m.username ?? m.alvaId

/**
 * O texto do toast de um `party-updated`, ou nada. O quadro de cada membro
 * traz o elenco que ele veria na lista (só `requested`, `invited` e
 * `confirmed`) e chega também a quem agiu; quem recusou some do quadro, então
 * o nome vem de `before`, a partida na lista guardada de antes do evento.
 */
function updateToast(
  ev: PartyUpdatedEventDto,
  before: PartyDto | undefined,
  selfId: string | null,
  t: Translate,
): string | null {
  switch (ev.reason) {
    case 'started':
    case 'cancelled':
    case 'rescheduled':
      return t(`parties.toast.${ev.reason}`)
    case 'confirmed': {
      const guest = ev.members.find((m) => m.role !== 'host' && m.status === 'confirmed')
      if (!guest) return null
      // Quem aceitou também recebe o quadro: "{a própria pessoa} vai jogar" não
      // serve. Sem `selfId`, só o host ouve quem aceitou.
      const isSelf = selfId !== null ? guest.alvaId === selfId : before?.viewerRole !== 'host'
      return isSelf ? null : t('parties.toast.confirmed', { user: nameOf(guest) })
    }
    case 'declined':
      return declinedToast(ev, before, selfId, t)
  }
  return null
}

/**
 * Recusa: só o host ouve, e só a de um convidado. O convidado que recusou
 * recebe o próprio quadro; o host que recusou um pedido agiu ele mesmo; quem
 * pediu para entrar não tinha a partida na lista. Sem a partida na lista não
 * se sabe nem quem nem qual jogo, então não há toast.
 */
function declinedToast(
  ev: PartyUpdatedEventDto,
  before: PartyDto | undefined,
  selfId: string | null,
  t: Translate,
): string | null {
  if (!before) return null
  const viewerIsHost = before.viewerRole === 'host' || (selfId !== null && selfId === before.hostAlvaId)
  if (!viewerIsHost) return null
  const inFrame = new Set(ev.members.map((m) => m.alvaId))
  const gone = before.members.filter((m) => m.role !== 'host' && !inFrame.has(m.alvaId))
  const invitee = gone.find((m) => m.status === 'invited')
  if (invitee) return t('parties.toast.declined', { user: nameOf(invitee) })
  if (gone.some((m) => m.status === 'requested')) return null
  return t('parties.toast.declinedUnnamed', { game: before.game.title })
}

/**
 * Assinante único dos eventos de partida marcada e do estado do stream.
 * Montado uma vez em `RootLayout`, junto de `useNetplayEvents`.
 */
export function usePartyEvents() {
  const qc = useQueryClient()
  const navigate = useNavigate()
  const navigateRef = useRef(navigate)
  useEffect(() => {
    navigateRef.current = navigate
  }, [navigate])

  useEffect(() => {
    let cancelled = false
    const invalidate = () => void qc.invalidateQueries({ queryKey: PARTIES_QUERY_KEY })
    const t = i18n.t as unknown as (k: string, o?: Record<string, unknown>) => string
    const toast = (message: string, withAction = false) => {
      if (!realtimeToastsAllowed(useRealtimeStore.getState().prefs)) return
      const item = sysToast(message, 'Info')
      if (withAction) {
        item.action = {
          label: t('parties.toast.open'),
          onClick: () => navigateRef.current(PARTIES_ROUTE),
        }
      }
      useToastStore.getState().push(item)
    }

    const offInvite = onPartyInvite((ev) => {
      if (cancelled) return
      usePartiesStore.getState().setPendingInvite(ev)
      invalidate()
      toast(
        t('parties.toast.invite', {
          user: ev.host.username,
          game: ev.game.title,
        }),
        true,
      )
    })
    const offRequest = onPartyRequest((ev) => {
      if (cancelled) return
      invalidate()
      toast(t('parties.toast.request', { user: ev.requester.username }), true)
    })
    const offUpdated = onPartyUpdated((ev) => {
      if (cancelled) return
      // A lista de antes do evento: lida antes de invalidar.
      const before = findParty(qc.getQueryData<PartyListDto>(PARTIES_QUERY_KEY), ev.partyId)
      usePartiesStore.getState().applyUpdate(ev)
      invalidate()
      const message = updateToast(ev, before, useRealtimeStore.getState().selfId, t)
      if (message) toast(message)
    })

    return () => {
      cancelled = true
      offInvite()
      offRequest()
      offUpdated()
    }
  }, [qc])

  // Reconexão do stream: o que se perdeu no meio tempo vem da lista.
  useEffect(() => {
    let was = useRealtimeStore.getState().streamConnected
    return useRealtimeStore.subscribe((s) => {
      if (s.streamConnected && !was) {
        void qc.invalidateQueries({ queryKey: PARTIES_QUERY_KEY })
      }
      was = s.streamConnected
    })
  }, [qc])
}
