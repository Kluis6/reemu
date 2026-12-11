import { useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'
import { useNavigate } from 'react-router-dom'
import i18n from '../i18n'
import {
  onPartyInvite,
  onPartyRequest,
  onPartyUpdated,
  type NetplayPeerDto,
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
 * Se `alvaId` é quem está usando o app. Sem `selfId`, decide pela partida na
 * lista: o host nunca é o membro de uma mudança de membro, e quem não é host
 * só recebe o `member` de si mesmo. Isso vale porque a partida do ReEmu tem
 * dois lugares (host e um convidado), então o "outro confirmado" que o
 * servidor também nomeia não existe; com três lugares, esta função e
 * `partyFrameShowsMember` do servidor mudam juntas. Sem nenhum dos dois, não
 * se sabe (`null`).
 */
function isSelfMember(alvaId: string, before: PartyDto | undefined, selfId: string | null): boolean | null {
  if (selfId !== null) return alvaId === selfId
  if (!before) return null
  return before.viewerRole !== 'host'
}

/**
 * O toast de uma mudança de membro que traz `member` e `byHost` (servidor que
 * já manda os dois). O servidor só manda os dois a quem veria a linha da
 * pessoa: o host, a própria pessoa e, numa confirmação, outro confirmado (que
 * não existe enquanto a partida tiver dois lugares, ver `isSelfMember`).
 */
function memberToast(
  ev: PartyUpdatedEventDto & { member: NetplayPeerDto; byHost: boolean },
  before: PartyDto | undefined,
  selfId: string | null,
  t: Translate,
): string | null {
  const self = isSelfMember(ev.member.alvaId, before, selfId)
  if (self === null) return null
  // Todo quadro traz a linha do host; com `selfId`, ela diz se quem vê é o host.
  const viewerIsHost =
    selfId !== null ? ev.members.some((m) => m.role === 'host' && m.alvaId === selfId) : before?.viewerRole === 'host'
  // Sem nome no perfil, o quadro traz o alva_id no lugar; a lista guardada
  // pode ter o nome.
  const cached = before?.members.find((m) => m.alvaId === ev.member.alvaId)
  const user = ev.member.username === ev.member.alvaId && cached ? nameOf(cached) : ev.member.username
  switch (ev.reason) {
    case 'confirmed':
      // Quem entrou não ouve de si; o host que aceitou um pedido agiu ele mesmo.
      if (self || (ev.byHost && viewerIsHost)) return null
      return t('parties.toast.confirmed', { user })
    case 'declined': {
      // Fora a própria pessoa, só o host recebe o nome numa recusa.
      if (!self) return ev.byHost ? null : t('parties.toast.declined', { user })
      // A própria pessoa: recusar o convite foi ato dela; o host recusar o
      // pedido dela é a notícia.
      if (!ev.byHost) return null
      const host = before?.members.find((m) => m.role === 'host')
      return before && host
        ? t('parties.toast.requestDeclined', { user: nameOf(host), game: before.game.title })
        : t('parties.toast.requestDeclinedUnnamed')
    }
  }
  return null
}

/**
 * O texto do toast de um `party-updated`, ou nada. O quadro de cada membro
 * traz o elenco que ele veria na lista (só `requested`, `invited` e
 * `confirmed`) e chega também a quem agiu. Com `member` e `byHost`, a mudança
 * de membro diz de quem é e quem a fez. Sem eles (servidor antigo, ou quem
 * não vê a linha da pessoa e recebe só o motivo), quem recusou some do quadro
 * e o nome vem de `before`, a partida na lista guardada de antes do evento.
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
  }
  if (ev.member && ev.byHost !== null) {
    return memberToast({ ...ev, member: ev.member, byHost: ev.byHost }, before, selfId, t)
  }
  switch (ev.reason) {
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
 * Recusa sem `member` e `byHost`: só o host ouve, e só a de um convidado. O
 * convidado que recusou recebe o próprio quadro; o host que recusou um pedido
 * agiu ele mesmo; quem pediu para entrar não ouve por aqui, porque sem
 * `byHost` o quadro não diz se foi o host. Sem a partida na lista não se sabe
 * nem quem nem qual jogo, então não há toast.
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
