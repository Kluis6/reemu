import { withImageLabels } from './chatImages'
import type {
  PartnerChatThread,
  PartnerMessage,
  PartnerMessageQuote,
  PartnerNotification,
} from './tauri'

/** Limite do corpo de uma mensagem, contado como o Rust conta (`chars()`). */
export const CHAT_MAX_CHARS = 4000
/** No máximo um aviso de "digitando" por conversa nesse intervalo. */
export const TYPING_THROTTLE_MS = 6000
export const THREAD_PAGE_SIZE = 30
export const CONVERSATIONS_PAGE_SIZE = 30
export const BELL_PAGE_SIZE = 20

// --- Chaves do React Query --------------------------------------------------

export const REALTIME_ROOT_KEY = ['alvanista-realtime'] as const
export const NOTIFICATIONS_KEY = ['alvanista-realtime', 'notifications'] as const
export const notificationsKey = (account: string | null, unreadOnly: boolean) =>
  [...NOTIFICATIONS_KEY, account, { unreadOnly }] as const
export const CONVERSATIONS_KEY = ['alvanista-realtime', 'conversations'] as const
export const conversationsKey = (account: string | null, page: number) => [...CONVERSATIONS_KEY, account, page] as const
export const THREADS_KEY = ['alvanista-realtime', 'thread'] as const
export const threadKey = (account: string | null, otherId: string) => [...THREADS_KEY, account, otherId] as const

// --- Erros dos comandos ------------------------------------------------------

/** Chave de `realtime.errors.*` para cada código que os comandos devolvem. */
const ERROR_KEYS = {
  no_account: 'noAccount',
  offline: 'offline',
  needs_consent: 'needsConsent',
  not_friends: 'notFriends',
  forbidden: 'forbidden',
  not_found: 'notFound',
  rate_limited: 'rateLimited',
  invalid_request: 'invalidRequest',
  image_too_large: 'imageTooLarge',
  image_unsupported: 'imageUnsupported',
  image_unreadable: 'imageUnreadable',
  email_not_verified: 'emailNotVerified',
  reply_not_found: 'replyNotFound',
  failed: 'failed',
} as const

export type RealtimeErrorCode = keyof typeof ERROR_KEYS
export type RealtimeErrorKey = (typeof ERROR_KEYS)[RealtimeErrorCode]

/** O código curto de um erro de comando; qualquer outro vira `failed`. */
export function realtimeErrorCode(err: unknown): RealtimeErrorCode {
  const raw = typeof err === 'string' ? err : err instanceof Error ? err.message : ''
  return raw in ERROR_KEYS ? (raw as RealtimeErrorCode) : 'failed'
}

export function realtimeErrorKey(err: unknown): `realtime.errors.${RealtimeErrorKey}` {
  return `realtime.errors.${ERROR_KEYS[realtimeErrorCode(err)]}`
}

// --- Texto -------------------------------------------------------------------

/** Caracteres como o Rust conta (pontos de código, não unidades UTF-16). */
export const charCount = (s: string) => [...s].length

/** Uma linha de prévia: espaços colapsados, cortada em `max` caracteres. */
export function preview(text: string, max = 140): string {
  const flat = text.replace(/\s+/g, ' ').trim()
  const chars = [...flat]
  return chars.length > max ? `${chars.slice(0, max - 1).join('')}…` : flat
}

/** Prévia de uma mensagem do chat: cada imagem vira "📷 Imagem". */
export function messagePreview(body: string, imageLabel: string, max = 140): string {
  return preview(withImageLabels(body, imageLabel), max)
}

const lastTyping = new Map<string, number>()

/** `true` se já pode mandar outro "digitando" para essa conversa (e marca). */
export function shouldSendTyping(otherId: string, now = Date.now()): boolean {
  const last = lastTyping.get(otherId)
  if (last !== undefined && now - last < TYPING_THROTTLE_MS) return false
  lastTyping.set(otherId, now)
  return true
}

/** Para os testes. */
export function resetTypingThrottle() {
  lastTyping.clear()
}

export function isAlvaId(raw: string | null | undefined): raw is string {
  return typeof raw === 'string' && /^alva_[A-Za-z0-9_-]{1,80}$/.test(raw)
}

// --- Mensagens de uma conversa --------------------------------------------------

/**
 * Mensagem como a tela guarda: a do servidor ou uma enviada que ainda espera
 * resposta (`tempId`). `afterId` = o maior id confirmado quando ela foi
 * enviada: só uma mensagem própria mais nova que isso pode ser o eco dela.
 */
export interface ThreadMessage extends PartnerMessage {
  tempId?: string
  afterId?: number
  /** Código do erro quando o envio falhou. */
  failed?: string | null
}

/** O que o cache do React Query guarda por conversa. */
export interface ThreadCache {
  otherId: string
  otherUsername: string
  otherAvatarUrl: string | null
  online: boolean
  isFriend: boolean
  total: number
  pageSize: number
  /** Páginas do servidor já lidas (a 1 é a mais nova). */
  loadedPages: number
  /**
   * Ids que foram apagados com a conversa aberta, mesmo os que a tela não
   * tem na lista: nada que chegue depois (página, eco, resposta do envio)
   * devolve o texto deles, nem o das citações deles.
   */
  deletedIds: number[]
  /** Mais antiga primeiro; as pendentes no fim. */
  messages: ThreadMessage[]
}

const time = (m: PartnerMessage) => {
  const t = Date.parse(m.createdAt)
  return Number.isFinite(t) ? t : 0
}

function byTimeThenId(a: PartnerMessage, b: PartnerMessage) {
  return time(a) - time(b) || a.id - b.id
}

export function maxConfirmedId(list: ThreadMessage[]): number {
  return list.reduce((max, m) => (m.tempId ? max : Math.max(max, m.id)), 0)
}

/** A citação sem texto: o que o servidor devolve quando a original foi apagada. */
function blankQuote(q: PartnerMessageQuote): PartnerMessageQuote {
  return { ...q, body: '', hasImage: false, deleted: true }
}

/**
 * Os ids que se sabe apagados: as mensagens apagadas da lista, as citações
 * já marcadas como apagadas (a original pode nem estar carregada) e os que o
 * chamador guardou (`ThreadCache.deletedIds`).
 */
function knownGone(
  lists: readonly (readonly PartnerMessage[])[],
  extra: readonly number[],
): Set<number> {
  const gone = new Set<number>(extra)
  for (const list of lists) {
    for (const m of list) {
      if (m.deleted) gone.add(m.id)
      if (m.replyTo?.deleted) gone.add(m.replyTo.id)
    }
  }
  return gone
}

/** `m` com o que se sabe apagado já aplicado: o texto dela e o das citações. */
function settle<T extends PartnerMessage>(m: T, gone: ReadonlySet<number>): T {
  if (m.deleted || gone.has(m.id)) {
    return m.deleted && m.body === '' && !m.replyTo ? m : { ...m, deleted: true, body: '', replyTo: null }
  }
  const q = m.replyTo
  if (q && (q.deleted || gone.has(q.id))) {
    return q.deleted && q.body === '' && !q.hasImage ? m : { ...m, replyTo: blankQuote(q) }
  }
  return m
}

/**
 * Junta mensagens do servidor (página, eco do stream, resposta do envio) às
 * que a tela já tem: uma por `id` (a que chegou agora vale, menos `isRead` e
 * `deleted`, que nunca voltam atrás), em ordem, e as
 * pendentes no fim. Uma pendente some quando aparece a mensagem própria que é
 * ela (mesmo texto, id maior que o `afterId`), seja a resposta do envio, seja
 * o eco do stream, o que chegar primeiro.
 *
 * Apagar também só anda para a frente nas citações: se a original é uma
 * mensagem apagada (da lista, de `incoming` ou de `deletedIds`), toda citação
 * dela fica sem texto, venha de onde vier.
 */
export function upsertMessages(
  list: ThreadMessage[],
  incoming: PartnerMessage[],
  otherId: string,
  deletedIds: readonly number[],
): ThreadMessage[] {
  const byId = new Map<number, ThreadMessage>()
  const pending: ThreadMessage[] = []
  for (const m of list) {
    if (m.tempId) pending.push(m)
    else byId.set(m.id, m)
  }
  const gone = knownGone([list, incoming], deletedIds)
  const fresh = new Set<number>()
  for (const m of incoming) {
    const known = byId.get(m.id)
    if (!known) {
      fresh.add(m.id)
      byId.set(m.id, m)
      continue
    }
    // Lida e apagada só andam para a frente: um eco repetido ou uma página
    // lida antes da marcação não desfazem o que a tela já sabe.
    const deleted = known.deleted || m.deleted
    byId.set(m.id, {
      ...m,
      isRead: known.isRead || m.isRead,
      deleted,
      body: deleted ? '' : m.body,
    })
  }
  const confirmed = [...byId.values()].map((m) => settle(m, gone)).sort(byTimeThenId)
  const claimed = new Set<number>()
  const stillPending = pending.filter((p) => {
    if (p.failed) return true
    const match = confirmed.find(
      (c) =>
        fresh.has(c.id) &&
        !claimed.has(c.id) &&
        c.senderId !== otherId &&
        c.id > (p.afterId ?? 0) &&
        c.body.trim() === p.body.trim(),
    )
    if (!match) return true
    claimed.add(match.id)
    return false
  })
  return [...confirmed, ...stillPending.map((p) => settle(p, gone))]
}

/**
 * A mensagem que acabou de ser enviada entra no fim da lista como pendente,
 * pela mesma regra de tudo que entra: a citação de uma original apagada
 * (da lista ou de `deletedIds`) já entra sem texto.
 */
export function appendPending(
  list: ThreadMessage[],
  pending: ThreadMessage,
  deletedIds: readonly number[],
): ThreadMessage[] {
  return [...list, settle(pending, knownGone([list], deletedIds))]
}

/** `true` se `messageId` se sabe apagada nesta conversa (lista ou `deletedIds`). */
export function isMessageGone(cache: ThreadCache | undefined, messageId: number): boolean {
  if (!cache) return false
  return knownGone([cache.messages], cache.deletedIds).has(messageId)
}

/** A resposta do envio chegou: a pendente `tempId` vira a mensagem `sent`. */
export function resolvePending(
  list: ThreadMessage[],
  tempId: string,
  sent: PartnerMessage,
  otherId: string,
  deletedIds: readonly number[],
): ThreadMessage[] {
  return upsertMessages(
    list.filter((m) => m.tempId !== tempId),
    [sent],
    otherId,
    deletedIds,
  )
}

export function failPending(list: ThreadMessage[], tempId: string, code: string): ThreadMessage[] {
  // A original não existe mais: a mensagem não cita ninguém, e o "tentar de
  // novo" sai sem citação.
  return list.map((m) =>
    m.tempId === tempId ? { ...m, failed: code, replyTo: code === 'reply_not_found' ? null : m.replyTo } : m,
  )
}

export function removePending(list: ThreadMessage[], tempId: string): ThreadMessage[] {
  return list.filter((m) => m.tempId !== tempId)
}

/**
 * `messageId` foi apagada: a mensagem perde o texto (e a citação que ela
 * mesma levava, como no servidor) e toda citação dela, inclusive a de uma
 * pendente, fica sem texto.
 */
export function markDeleted(list: ThreadMessage[], messageId: number): ThreadMessage[] {
  return list.map((m) => {
    if (!m.tempId && m.id === messageId) return { ...m, deleted: true, body: '', replyTo: null }
    if (m.replyTo?.id === messageId && !m.replyTo.deleted) return { ...m, replyTo: blankQuote(m.replyTo) }
    return m
  })
}

/** `markDeleted` na conversa inteira, guardando o id para tudo que chegar depois. */
export function deleteInCache(cache: ThreadCache, messageId: number): ThreadCache {
  return {
    ...cache,
    deletedIds: cache.deletedIds.includes(messageId)
      ? cache.deletedIds
      : [...cache.deletedIds, messageId],
    messages: markDeleted(cache.messages, messageId),
  }
}

/** Marca como lidas as mensagens que `senderId` mandou (até o id `upToId`:
 *  uma que chegou depois do pedido de leitura continua não lida). */
export function markReadFrom(
  list: ThreadMessage[],
  senderId: string,
  upToId = Number.POSITIVE_INFINITY,
): ThreadMessage[] {
  let changed = false
  const next = list.map((m) => {
    if (m.tempId || m.isRead || m.senderId !== senderId || m.id > upToId) return m
    changed = true
    return { ...m, isRead: true }
  })
  return changed ? next : list
}

/** Página do servidor (mais nova primeiro) somada ao que o cache já tinha. */
export function mergeThreadPage(
  prev: ThreadCache | undefined,
  page: PartnerChatThread,
  pageNo: number,
): ThreadCache {
  return {
    otherId: page.otherId,
    otherUsername: page.otherUsername,
    otherAvatarUrl: page.otherAvatarUrl,
    online: page.online,
    isFriend: page.isFriend,
    total: page.total,
    pageSize: page.pageSize > 0 ? page.pageSize : THREAD_PAGE_SIZE,
    loadedPages: Math.max(prev?.loadedPages ?? 0, pageNo),
    deletedIds: prev?.deletedIds ?? [],
    messages: upsertMessages(prev?.messages ?? [], page.items, page.otherId, prev?.deletedIds ?? []),
  }
}

export function hasOlderMessages(cache: ThreadCache): boolean {
  return cache.loadedPages * cache.pageSize < cache.total
}

/** Notificações do sino: marca uma (ou todas, `id` = null) como lida. */
export function markNotificationsRead(
  items: PartnerNotification[],
  id: string | null,
): PartnerNotification[] {
  return items.map((n) => (n.isRead || (id !== null && n.id !== id) ? n : { ...n, isRead: true }))
}
