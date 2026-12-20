import { useQueryClient, type QueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router-dom'
import i18n from '../i18n'
import {
  CONVERSATIONS_KEY,
  CONVERSATIONS_PAGE_SIZE,
  NOTIFICATIONS_KEY,
  REALTIME_ROOT_KEY,
  THREADS_KEY,
  conversationsKey,
  deleteInCache,
  markNotificationsRead,
  markReadFrom,
  messagePreview,
  threadKey,
  upsertMessages,
  type ThreadCache,
  type ThreadMessage,
} from '../lib/realtimeChat'
import {
  alvanistaChatConversations,
  alvanistaNotificationMarkRead,
  alvanistaNotificationsMarkAllRead,
  alvanistaOpenNotificationUrl,
  alvanistaRealtimeSetLanguage,
  alvanistaRealtimeState,
  onAlvanistaRealtimeEvent,
  onAlvanistaRealtimeState,
  type AlvanistaStatus,
  type PartnerMessage,
  type PartnerNotification,
  type PartnerNotificationsPage,
  type RealtimeEvent,
  type RealtimePrefs,
  type RealtimeStateSnapshot,
} from '../lib/tauri'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore, type ToastItem } from '../stores/useToastStore'
import { useAlvanistaConnect } from './useAlvanistaConnect'
import { useAlvanistaCachedStatus } from './useCreatorRadar'
import { ALVANISTA_CACHED_KEY } from './useEffectiveProfile'

/** Os dois escopos pedidos juntos no consentimento incremental. */
export const REALTIME_SCOPES = ['notifications', 'chat']

/** Rota da tela de Mensagens (com `?c=<AlvaID>`, a conversa aberta). */
export const MESSAGES_ROUTE = '/mensagens'
export const messagesRouteFor = (alvaId: string) =>
  `${MESSAGES_ROUTE}?c=${encodeURIComponent(alvaId)}`

const TOAST_MS = 7000

/** Partida em andamento: a mesma checagem do Radar de Criadores. */
export const isOnPlayRoute = () => window.location.hash.startsWith('#/play/')

export function realtimeToastsAllowed(prefs: RealtimePrefs, inGame = isOnPlayRoute()) {
  if (!prefs.toastsEnabled) return false
  return !inGame || prefs.toastsInGame
}

function realtimeAccount(status: AlvanistaStatus | undefined) {
  return status?.connected && !status.ended
    ? JSON.stringify([status.username, status.connected_at])
    : null
}

function activeRealtimeAccount(qc: QueryClient) {
  return realtimeAccount(qc.getQueryData<AlvanistaStatus>(ALVANISTA_CACHED_KEY))
}

/** Conexão e escopos da sessão do Alvanista guardada no aparelho. */
export function useRealtimeAccess() {
  const alva = useAlvanistaCachedStatus()
  const d = alva.data
  const connected = Boolean(d?.connected && !d?.ended)
  const scopes = d?.scopes ?? []
  return {
    account: realtimeAccount(d),
    connected,
    username: d?.username,
    connectedAt: d?.connected_at,
    friends: connected && scopes.includes('friends:read'),
    notifications: connected && scopes.includes('notifications'),
    chat: connected && scopes.includes('chat'),
    ready: !alva.isLoading,
  }
}

/** "Autorizar notificações e chat": consentimento incremental dos dois. */
export function useRealtimeConsent() {
  return useAlvanistaConnect({ scopes: REALTIME_SCOPES })
}

/** Lê o retrato do Rust para o store (sem Tauri ou sem banco, nada muda). */
export async function loadRealtimeSnapshot() {
  try {
    useRealtimeStore.getState().applySnapshot(await alvanistaRealtimeState())
  } catch {
    // fora do Tauri / sem estado: o store fica como está
  }
}

/**
 * Relê a 1ª página das conversas. É ela que acerta o contador de mensagens
 * não lidas no Rust (`unread_total`): marcar uma conversa como lida, aqui ou
 * em outro aparelho, não diz quantas eram.
 */
export function refreshUnreadMessages(qc: QueryClient, account = activeRealtimeAccount(qc)) {
  if (account !== activeRealtimeAccount(qc)) return
  void alvanistaChatConversations({ page: 1, pageSize: CONVERSATIONS_PAGE_SIZE })
    .then((page) => {
      if (account === activeRealtimeAccount(qc)) qc.setQueryData(conversationsKey(account, 1), page)
    })
    .catch(() => {})
  void qc.invalidateQueries({
    queryKey: [...CONVERSATIONS_KEY, account],
    predicate: (q) => q.queryKey[3] !== 1,
  })
}

function updateThread(
  qc: QueryClient,
  otherId: string,
  fn: (messages: ThreadMessage[], cache: ThreadCache) => ThreadMessage[],
) {
  qc.setQueryData<ThreadCache>(threadKey(activeRealtimeAccount(qc), otherId), (old) =>
    old ? { ...old, messages: fn(old.messages, old) } : old,
  )
}

/** As conversas em que a mensagem pode estar: a do remetente e a do
 *  destinatário (só uma delas é a outra pessoa; a outra nunca tem cache). */
function threadsOf(m: { senderId: string; recipientId: string }, selfId: string | null) {
  return [m.senderId, m.recipientId].filter((id) => id && id !== selfId)
}

function isOwnMessage(qc: QueryClient, m: PartnerMessage, selfId: string | null) {
  if (selfId) return m.senderId === selfId
  // Sem o `init` do stream ainda: é minha se já existe a conversa com quem recebeu.
  return qc.getQueryData(threadKey(activeRealtimeAccount(qc), m.recipientId)) !== undefined
}

function pushOnce(toast: ToastItem) {
  const st = useToastStore.getState()
  if (st.queue.some((t) => t.id === toast.id)) return
  st.push(toast)
}

/** Marca uma notificação como lida: na lista do sino e no contador na hora; o
 *  retrato seguinte do Rust confirma. Só para as que estão não lidas. */
export function markNotificationRead(qc: QueryClient, id: string) {
  qc.setQueriesData<PartnerNotificationsPage>({ queryKey: [...NOTIFICATIONS_KEY, activeRealtimeAccount(qc)] }, (old) =>
    old
      ? { ...old, items: markNotificationsRead(old.items, id), unread: Math.max(0, old.unread - 1) }
      : old,
  )
  const st = useRealtimeStore.getState()
  st.setUnreadNotifications(st.unreadNotifications - 1)
  return alvanistaNotificationMarkRead(id).catch((e: unknown) => {
    void qc.invalidateQueries({ queryKey: NOTIFICATIONS_KEY })
    void loadRealtimeSnapshot()
    throw e
  })
}

export async function markAllNotificationsRead(qc: QueryClient) {
  qc.setQueriesData<PartnerNotificationsPage>({ queryKey: [...NOTIFICATIONS_KEY, activeRealtimeAccount(qc)] }, (old) =>
    old ? { ...old, items: markNotificationsRead(old.items, null), unread: 0 } : old,
  )
  useRealtimeStore.getState().setUnreadNotifications(0)
  try {
    await alvanistaNotificationsMarkAllRead()
  } catch (e) {
    void qc.invalidateQueries({ queryKey: NOTIFICATIONS_KEY })
    void loadRealtimeSnapshot()
    throw e
  }
}

/** Abre a notificação no navegador e marca como lida. */
export function openNotification(qc: QueryClient, n: PartnerNotification) {
  if (n.webUrl) void alvanistaOpenNotificationUrl(n.webUrl).catch(() => {})
  if (!n.isRead) void markNotificationRead(qc, n.id).catch(() => {})
}

function notificationToast(qc: QueryClient, n: PartnerNotification): ToastItem {
  return {
    id: `alvanista-notif:${n.id}`,
    source: 'System',
    variant: 'Info',
    title: n.title,
    message: n.body ? messagePreview(n.body, i18n.t('chat.imagePreview')) : '',
    durationMs: TOAST_MS,
    action: n.webUrl
      ? { label: i18n.t('realtime.toastView'), onClick: () => openNotification(qc, n) }
      : undefined,
  }
}

function messageToast(m: PartnerMessage, go: (to: string) => void): ToastItem {
  const user = m.senderUsername ?? i18n.t('realtime.someone')
  return {
    id: `alvanista-msg:${m.id}`,
    source: 'System',
    variant: 'Info',
    title: i18n.t('realtime.toastMessageTitle', { user }),
    message: m.isSystem
      ? i18n.t('realtime.toastSystemMessage')
      : messagePreview(m.body, i18n.t('chat.imagePreview')),
    durationMs: TOAST_MS,
    // Durante o jogo, "Responder" sairia da partida: o aviso só informa.
    action: isOnPlayRoute()
      ? undefined
      : { label: i18n.t('realtime.toastReply'), onClick: () => go(messagesRouteFor(m.senderId)) },
  }
}

/** Retrato novo do Rust. Voltou a conectar: o que chegou no intervalo não
 *  veio pelo stream, então as listas abertas são relidas. */
export function applyRealtimeSnapshot(qc: QueryClient, snap: RealtimeStateSnapshot) {
  const st = useRealtimeStore.getState()
  const reconnected = st.loaded && !st.streamConnected && snap.streamConnected
  st.applySnapshot(snap)
  if (reconnected) void qc.invalidateQueries({ queryKey: REALTIME_ROOT_KEY })
}

export function handleRealtimeEvent(
  ev: RealtimeEvent,
  qc: QueryClient,
  go: (to: string) => void,
) {
  const st = useRealtimeStore.getState()
  switch (ev.eventType) {
    case 'notification': {
      const n = ev.notification
      if (!n) return
      void qc.invalidateQueries({ queryKey: NOTIFICATIONS_KEY })
      if (!n.isRead && realtimeToastsAllowed(st.prefs)) pushOnce(notificationToast(qc, n))
      return
    }
    case 'new_message': {
      const m = ev.message
      if (!m) return
      for (const id of threadsOf(m, st.selfId)) {
        updateThread(qc, id, (list, cache) => upsertMessages(list, [m], cache.otherId, cache.deletedIds))
      }
      void qc.invalidateQueries({ queryKey: CONVERSATIONS_KEY })
      if (isOwnMessage(qc, m, st.selfId)) return
      st.clearTyping(m.senderId)
      if (m.deleted || m.isRead) return
      // A conversa já está na tela: a própria tela marca como lida.
      if (st.openConversationId === m.senderId) return
      if (realtimeToastsAllowed(st.prefs)) pushOnce(messageToast(m, go))
      return
    }
    case 'delete_message': {
      const d = ev.deleteMessage
      if (!d) return
      for (const id of threadsOf(d, st.selfId)) {
        qc.setQueryData<ThreadCache>(threadKey(activeRealtimeAccount(qc), id), (old) =>
          old ? deleteInCache(old, d.messageId) : old,
        )
      }
      void qc.invalidateQueries({ queryKey: CONVERSATIONS_KEY })
      return
    }
    case 'message_read': {
      const r = ev.messageRead
      if (!r) return
      if (st.selfId && r.readerId === st.selfId) {
        // Lida pela própria conta (outra aba, outro aparelho).
        updateThread(qc, r.threadWith, (list) => markReadFrom(list, r.threadWith))
        refreshUnreadMessages(qc)
      } else if (st.selfId) {
        // A outra pessoa leu as minhas.
        updateThread(qc, r.readerId, (list) => markReadFrom(list, st.selfId!))
      }
      return
    }
    case 'typing': {
      const ty = ev.typing
      if (!ty || !ty.userId || ty.userId === st.selfId) return
      st.setTyping(ty.userId, ty.username)
      return
    }
    case 'friend_event': {
      void qc.invalidateQueries({ queryKey: ['alvanista-friends'] })
      void qc.invalidateQueries({ queryKey: CONVERSATIONS_KEY })
      void qc.invalidateQueries({ queryKey: THREADS_KEY })
      return
    }
    case 'resync': {
      // Eventos se perderam no caminho: tudo é relido, como na reconexão.
      void qc.invalidateQueries({ queryKey: REALTIME_ROOT_KEY })
      void loadRealtimeSnapshot()
      refreshUnreadMessages(qc)
      return
    }
    default:
      // presença: o retrato (`alvanista-realtime-state`) já traz quem está online
      return
  }
}

/**
 * Notificações e chat do Alvanista em tempo real: lê o retrato do Rust,
 * escuta `alvanista-realtime-state` e `alvanista-realtime-event`, avisa o
 * idioma da interface e mostra os toasts. Montado uma vez na raiz
 * (`RootLayout`), para seguir escutando durante `/play/`.
 */
export function useAlvanistaRealtimeEvents() {
  const qc = useQueryClient()
  const navigate = useNavigate()
  const { i18n: inst } = useTranslation()
  const navRef = useRef(navigate)
  useEffect(() => {
    navRef.current = navigate
  }, [navigate])

  useEffect(() => {
    void alvanistaRealtimeSetLanguage(inst.language).catch(() => {})
  }, [inst.language])

  useEffect(() => {
    let cancelled = false
    const offs: (() => void)[] = []
    const keep = (p: Promise<() => void>) =>
      void p
        .then((off) => {
          if (cancelled) off()
          else offs.push(off)
        })
        .catch(() => {})

    keep(
      onAlvanistaRealtimeState((snap) => {
        if (!cancelled) applyRealtimeSnapshot(qc, snap)
      }),
    )
    keep(
      onAlvanistaRealtimeEvent((ev) => {
        if (!cancelled) handleRealtimeEvent(ev, qc, (to) => void navRef.current(to))
      }),
    )
    void loadRealtimeSnapshot()

    return () => {
      cancelled = true
      offs.forEach((off) => off())
    }
  }, [qc])
}
