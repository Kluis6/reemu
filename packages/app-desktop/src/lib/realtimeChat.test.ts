import { beforeEach, describe, expect, it } from 'vitest'
import {
  CHAT_MAX_CHARS,
  appendPending,
  isMessageGone,
  charCount,
  deleteInCache,
  hasOlderMessages,
  isAlvaId,
  markDeleted,
  markNotificationsRead,
  markReadFrom,
  mergeThreadPage,
  preview,
  realtimeErrorCode,
  failPending,
  realtimeErrorKey,
  resetTypingThrottle,
  resolvePending,
  shouldSendTyping,
  upsertMessages,
  type ThreadMessage,
} from './realtimeChat'
import type { PartnerMessage, PartnerMessageQuote, PartnerNotification } from './tauri'

const OTHER = 'alva_kess'
const ME = 'alva_me'

const msg = (id: number, from: string, body: string, at = id): PartnerMessage => ({
  id,
  messageId: `m${id}`,
  senderId: from,
  senderUsername: from === OTHER ? 'kess' : 'me',
  senderAvatarUrl: null,
  recipientId: from === OTHER ? ME : OTHER,
  body,
  isRead: false,
  isSystem: false,
  deleted: false,
  createdAt: new Date(Date.UTC(2026, 10, 30, 12, 0, at)).toISOString(),
})

const quote = (id: number, over: Partial<PartnerMessageQuote> = {}): PartnerMessageQuote => ({
  id,
  senderId: OTHER,
  body: `texto ${id}`,
  hasImage: false,
  deleted: false,
  ...over,
})

const reply = (id: number, from: string, body: string, to: PartnerMessageQuote): PartnerMessage => ({
  ...msg(id, from, body),
  replyTo: to,
})

const pending = (tempId: string, body: string, afterId: number): ThreadMessage => ({
  ...msg(-1, ME, body, 99),
  id: -1,
  tempId,
  afterId,
  failed: null,
})

describe('upsertMessages', () => {
  it('keeps one copy per id, oldest first, and lets the newer copy win', () => {
    const list = upsertMessages([], [msg(2, OTHER, 'b'), msg(1, OTHER, 'a')], OTHER, [])
    expect(list.map((m) => m.id)).toEqual([1, 2])
    const again = upsertMessages(list, [{ ...msg(2, OTHER, 'b'), isRead: true }, msg(1, OTHER, 'a')], OTHER, [])
    expect(again).toHaveLength(2)
    expect(again[1].isRead).toBe(true)
  })

  it('a stream echo replaces the pending message it confirms', () => {
    const start = upsertMessages([], [msg(10, OTHER, 'oi')], OTHER, [])
    const withPending = [...start, pending('t1', 'bora jogar?', 10)]
    const echoed = upsertMessages(withPending, [msg(11, ME, 'bora jogar?')], OTHER, [])
    expect(echoed.map((m) => m.tempId ?? m.id)).toEqual([10, 11])
    // depois chega a resposta do envio: nada duplica
    const resolved = resolvePending(echoed, 't1', msg(11, ME, 'bora jogar?'), OTHER, [])
    expect(resolved.map((m) => m.tempId ?? m.id)).toEqual([10, 11])
  })

  it('the send response replaces the pending message, and the late echo is a no-op', () => {
    const withPending = [...upsertMessages([], [msg(10, OTHER, 'oi')], OTHER, []), pending('t1', 'oi!', 10)]
    const resolved = resolvePending(withPending, 't1', msg(11, ME, 'oi!'), OTHER, [])
    expect(resolved.map((m) => m.tempId ?? m.id)).toEqual([10, 11])
    expect(upsertMessages(resolved, [msg(11, ME, 'oi!')], OTHER, [])).toHaveLength(2)
  })

  it('an older own message with the same text never claims a new pending one', () => {
    const list = [...upsertMessages([], [msg(5, ME, 'ok')], OTHER, []), pending('t1', 'ok', 5)]
    // um eco qualquer da outra pessoa não some com a pendente
    const next = upsertMessages(list, [msg(6, OTHER, 'beleza')], OTHER, [])
    expect(next.some((m) => m.tempId === 't1')).toBe(true)
  })

  it('read and deleted never go back when a stale copy arrives again', () => {
    const list = upsertMessages([], [{ ...msg(3, OTHER, 'x'), isRead: true }], OTHER, [])
    const again = upsertMessages(list, [msg(3, OTHER, 'x')], OTHER, [])
    expect(again[0].isRead).toBe(true)
    const gone = markDeleted(again, 3)
    expect(upsertMessages(gone, [msg(3, OTHER, 'x')], OTHER, [])[0]).toMatchObject({ deleted: true, body: '' })
  })

  it('failed messages stay until discarded', () => {
    const list = [{ ...pending('t1', 'x', 0), failed: 'offline' }]
    expect(upsertMessages(list, [msg(1, ME, 'x')], OTHER, []).some((m) => m.tempId === 't1')).toBe(true)
  })
})

describe('thread helpers', () => {
  it('marks deleted, marks read up to an id, and pages older messages', () => {
    const list = upsertMessages([], [msg(1, OTHER, 'a'), msg(2, OTHER, 'b')], OTHER, [])
    expect(markDeleted(list, 1)[0]).toMatchObject({ deleted: true, body: '' })
    const read = markReadFrom(list, OTHER, 1)
    expect(read.map((m) => m.isRead)).toEqual([true, false])
    expect(markReadFrom(read, ME)).toBe(read)

    const page1 = {
      otherId: OTHER,
      otherUsername: 'kess',
      otherAvatarUrl: null,
      online: true,
      isFriend: true,
      items: [msg(4, OTHER, 'd'), msg(3, OTHER, 'c')],
      total: 4,
      page: 1,
      pageSize: 2,
    }
    const cache = mergeThreadPage(undefined, page1, 1)
    expect(cache.messages.map((m) => m.id)).toEqual([3, 4])
    expect(hasOlderMessages(cache)).toBe(true)
    const older = mergeThreadPage(cache, { ...page1, items: [msg(2, OTHER, 'b'), msg(1, OTHER, 'a')], page: 2 }, 2)
    expect(older.messages.map((m) => m.id)).toEqual([1, 2, 3, 4])
    expect(hasOlderMessages(older)).toBe(false)
    // relendo a página 1 depois, as anteriores continuam
    expect(mergeThreadPage(older, page1, 1).messages).toHaveLength(4)
  })

  it('marks one or all notifications read', () => {
    const n = (id: string): PartnerNotification => ({
      id,
      kind: 'social.comment',
      title: 't',
      body: '',
      actorId: null,
      actorUsername: null,
      actorAvatarUrl: null,
      imageUrl: null,
      webUrl: null,
      isRead: false,
      createdAt: '2026-11-30T00:00:00Z',
    })
    expect(markNotificationsRead([n('a'), n('b')], 'a').map((x) => x.isRead)).toEqual([true, false])
    expect(markNotificationsRead([n('a'), n('b')], null).every((x) => x.isRead)).toBe(true)
  })
})

describe('text, ids and errors', () => {
  beforeEach(() => resetTypingThrottle())

  it('counts characters like Rust and previews one line', () => {
    expect(charCount('🎮🎮')).toBe(2)
    expect(charCount('a'.repeat(CHAT_MAX_CHARS))).toBe(CHAT_MAX_CHARS)
    expect(preview('oi\n\n  tudo   bem?')).toBe('oi tudo bem?')
    expect(preview('abcdef', 4)).toBe('abc…')
  })

  it('throttles typing to once per 6 s per conversation', () => {
    expect(shouldSendTyping(OTHER, 1000)).toBe(true)
    expect(shouldSendTyping(OTHER, 6000)).toBe(false)
    expect(shouldSendTyping('alva_outro', 6000)).toBe(true)
    expect(shouldSendTyping(OTHER, 7000)).toBe(true)
  })

  it('validates AlvaIDs', () => {
    expect(isAlvaId('alva_abc-1_2')).toBe(true)
    expect(isAlvaId('gamer_x')).toBe(false)
    expect(isAlvaId('alva_')).toBe(false)
    expect(isAlvaId(null)).toBe(false)
  })

  it('maps command errors to localized keys, unknown codes to failed', () => {
    expect(realtimeErrorCode('not_friends')).toBe('not_friends')
    expect(realtimeErrorCode(new Error('needs_consent'))).toBe('needs_consent')
    expect(realtimeErrorCode('weird_server_code')).toBe('failed')
    expect(realtimeErrorKey('rate_limited')).toBe('realtime.errors.rateLimited')
  })
})

describe('replies', () => {
  it('markDeleted also blanks the quote of every message that cites the deleted one', () => {
    const list = upsertMessages(
      [],
      [msg(1, OTHER, 'a'), reply(2, ME, 'b', quote(1)), reply(3, ME, 'c', quote(2))],
      OTHER,
      [],
    )
    const next = markDeleted(list, 1)
    expect(next[0]).toMatchObject({ deleted: true, body: '' })
    expect(next[1].replyTo).toEqual({ ...quote(1), body: '', hasImage: false, deleted: true })
    // a citação de outra mensagem não muda
    expect(next[2].replyTo).toEqual(quote(2))
    // uma pendente que cita a apagada também perde o texto
    const withPending = [...list, { ...pending('t1', 'd', 3), replyTo: quote(1) }]
    expect(markDeleted(withPending, 1)[3].replyTo).toMatchObject({ deleted: true, body: '' })
  })

  it('a deleted message carries no quote of its own', () => {
    const list = upsertMessages([], [reply(2, ME, 'b', quote(1))], OTHER, [])
    expect(markDeleted(list, 2)[0].replyTo).toBeNull()
  })

  it('an already-deleted quote never gets its text back from an older page', () => {
    const gone: PartnerMessageQuote = { ...quote(1), body: '', deleted: true }
    const list = upsertMessages([], [reply(2, ME, 'b', gone)], OTHER, [])
    const again = upsertMessages(list, [reply(2, ME, 'b', quote(1))], OTHER, [])
    expect(again[0].replyTo).toMatchObject({ deleted: true, body: '', hasImage: false })
    // nem uma mensagem nova da mesma citação
    const other = upsertMessages(list, [reply(4, OTHER, 'e', quote(1, { hasImage: true }))], OTHER, [])
    expect(other.find((m) => m.id === 4)!.replyTo).toMatchObject({ deleted: true, body: '', hasImage: false })
  })

  it('a page that shows the original as deleted blanks the quotes already held', () => {
    const list = upsertMessages([], [reply(2, ME, 'b', quote(1))], OTHER, [])
    const next = upsertMessages(list, [{ ...msg(1, OTHER, ''), deleted: true }], OTHER, [])
    expect(next.find((m) => m.id === 2)!.replyTo).toMatchObject({ deleted: true, body: '' })
  })

  it('a deletion of a message that is not loaded still holds for every later path', () => {
    const base = upsertMessages([], [msg(10, OTHER, 'oi')], OTHER, [])
    const cache = {
      otherId: OTHER,
      otherUsername: 'kess',
      otherAvatarUrl: null,
      online: true,
      isFriend: true,
      total: 1,
      pageSize: 30,
      loadedPages: 1,
      deletedIds: [] as number[],
      messages: base,
    }
    const after = deleteInCache(cache, 3)
    expect(after.deletedIds).toEqual([3])
    // 1. um eco tardio do stream
    const echo = upsertMessages(after.messages, [reply(11, OTHER, 'x', quote(3))], OTHER, after.deletedIds)
    expect(echo.find((m) => m.id === 11)!.replyTo).toMatchObject({ deleted: true, body: '' })
    // 2. a resposta do envio
    const sent = resolvePending(
      [...after.messages, pending('t1', 'y', 10)],
      't1',
      reply(12, ME, 'y', quote(3)),
      OTHER,
      after.deletedIds,
    )
    expect(sent.find((m) => m.id === 12)!.replyTo).toMatchObject({ deleted: true, body: '' })
    // 3. uma página (relida ou mais velha)
    const page = mergeThreadPage(
      after,
      {
        otherId: OTHER,
        otherUsername: 'kess',
        otherAvatarUrl: null,
        online: true,
        isFriend: true,
        items: [reply(9, ME, 'z', quote(3))],
        total: 2,
        page: 2,
        pageSize: 30,
      },
      2,
    )
    expect(page.messages.find((m) => m.id === 9)!.replyTo).toMatchObject({ deleted: true, body: '' })
    expect(page.deletedIds).toEqual([3])
    // e a própria mensagem apagada que reaparece com texto continua apagada
    const ghost = upsertMessages(after.messages, [msg(3, OTHER, 'voltou')], OTHER, after.deletedIds)
    expect(ghost.find((m) => m.id === 3)).toMatchObject({ deleted: true, body: '' })
  })

  it('resolvePending: the pending reply becomes the confirmed one, without duplicating', () => {
    const start = upsertMessages([], [msg(10, OTHER, 'oi')], OTHER, [])
    const withPending = [...start, { ...pending('t1', 'bora', 10), replyTo: quote(10) }]
    const sent = reply(11, ME, 'bora', quote(10))
    const resolved = resolvePending(withPending, 't1', sent, OTHER, [])
    expect(resolved.map((m) => m.tempId ?? m.id)).toEqual([10, 11])
    expect(resolved[1].replyTo).toEqual(quote(10))
    // o eco do stream que chega depois não duplica
    expect(upsertMessages(resolved, [sent], OTHER, [])).toHaveLength(2)
  })

  it('a send that fails with reply_not_found no longer cites anything', () => {
    const list = [{ ...pending('t1', 'x', 0), replyTo: quote(1) }]
    expect(failPending(list, 't1', 'reply_not_found')[0]).toMatchObject({ failed: 'reply_not_found', replyTo: null })
    expect(failPending(list, 't1', 'offline')[0].replyTo).toEqual(quote(1))
  })

  it('a pending reply enters the list through the same deletion rule', () => {
    const list = upsertMessages([], [msg(10, OTHER, 'oi')], OTHER, [])
    const p = { ...pending('t1', 'bora', 10), replyTo: quote(3) }
    expect(appendPending(list, p, [])[1].replyTo).toEqual(quote(3))
    expect(appendPending(list, p, [3])[1].replyTo).toMatchObject({ deleted: true, body: '', hasImage: false })
    const gone = markDeleted(upsertMessages([], [msg(3, OTHER, 'x')], OTHER, []), 3)
    expect(appendPending(gone, p, [])[1].replyTo).toMatchObject({ deleted: true, body: '' })
  })

  it('isMessageGone reads the list and deletedIds', () => {
    const cache = {
      otherId: OTHER, otherUsername: 'kess', otherAvatarUrl: null, online: true, isFriend: true,
      total: 1, pageSize: 30, loadedPages: 1, deletedIds: [7],
      messages: markDeleted(upsertMessages([], [msg(3, OTHER, 'x'), msg(4, OTHER, 'y')], OTHER, []), 3),
    }
    expect(isMessageGone(cache, 3)).toBe(true)
    expect(isMessageGone(cache, 7)).toBe(true)
    expect(isMessageGone(cache, 4)).toBe(false)
    expect(isMessageGone(undefined, 4)).toBe(false)
  })

  it('maps reply_not_found to its own localized key', () => {
    expect(realtimeErrorCode('reply_not_found')).toBe('reply_not_found')
    expect(realtimeErrorKey('reply_not_found')).toBe('realtime.errors.replyNotFound')
  })
})
