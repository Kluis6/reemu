import { beforeEach, describe, expect, it } from 'vitest'
import {
  CHAT_MAX_CHARS,
  charCount,
  hasOlderMessages,
  isAlvaId,
  markDeleted,
  markNotificationsRead,
  markReadFrom,
  mergeThreadPage,
  preview,
  realtimeErrorCode,
  realtimeErrorKey,
  resetTypingThrottle,
  resolvePending,
  shouldSendTyping,
  upsertMessages,
  type ThreadMessage,
} from './realtimeChat'
import type { PartnerMessage, PartnerNotification } from './tauri'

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

const pending = (tempId: string, body: string, afterId: number): ThreadMessage => ({
  ...msg(-1, ME, body, 99),
  id: -1,
  tempId,
  afterId,
  failed: null,
})

describe('upsertMessages', () => {
  it('keeps one copy per id, oldest first, and lets the newer copy win', () => {
    const list = upsertMessages([], [msg(2, OTHER, 'b'), msg(1, OTHER, 'a')], OTHER)
    expect(list.map((m) => m.id)).toEqual([1, 2])
    const again = upsertMessages(list, [{ ...msg(2, OTHER, 'b'), isRead: true }, msg(1, OTHER, 'a')], OTHER)
    expect(again).toHaveLength(2)
    expect(again[1].isRead).toBe(true)
  })

  it('a stream echo replaces the pending message it confirms', () => {
    const start = upsertMessages([], [msg(10, OTHER, 'oi')], OTHER)
    const withPending = [...start, pending('t1', 'bora jogar?', 10)]
    const echoed = upsertMessages(withPending, [msg(11, ME, 'bora jogar?')], OTHER)
    expect(echoed.map((m) => m.tempId ?? m.id)).toEqual([10, 11])
    // depois chega a resposta do envio: nada duplica
    const resolved = resolvePending(echoed, 't1', msg(11, ME, 'bora jogar?'), OTHER)
    expect(resolved.map((m) => m.tempId ?? m.id)).toEqual([10, 11])
  })

  it('the send response replaces the pending message, and the late echo is a no-op', () => {
    const withPending = [...upsertMessages([], [msg(10, OTHER, 'oi')], OTHER), pending('t1', 'oi!', 10)]
    const resolved = resolvePending(withPending, 't1', msg(11, ME, 'oi!'), OTHER)
    expect(resolved.map((m) => m.tempId ?? m.id)).toEqual([10, 11])
    expect(upsertMessages(resolved, [msg(11, ME, 'oi!')], OTHER)).toHaveLength(2)
  })

  it('an older own message with the same text never claims a new pending one', () => {
    const list = [...upsertMessages([], [msg(5, ME, 'ok')], OTHER), pending('t1', 'ok', 5)]
    // um eco qualquer da outra pessoa não some com a pendente
    const next = upsertMessages(list, [msg(6, OTHER, 'beleza')], OTHER)
    expect(next.some((m) => m.tempId === 't1')).toBe(true)
  })

  it('read and deleted never go back when a stale copy arrives again', () => {
    const list = upsertMessages([], [{ ...msg(3, OTHER, 'x'), isRead: true }], OTHER)
    const again = upsertMessages(list, [msg(3, OTHER, 'x')], OTHER)
    expect(again[0].isRead).toBe(true)
    const gone = markDeleted(again, 3)
    expect(upsertMessages(gone, [msg(3, OTHER, 'x')], OTHER)[0]).toMatchObject({ deleted: true, body: '' })
  })

  it('failed messages stay until discarded', () => {
    const list = [{ ...pending('t1', 'x', 0), failed: 'offline' }]
    expect(upsertMessages(list, [msg(1, ME, 'x')], OTHER).some((m) => m.tempId === 't1')).toBe(true)
  })
})

describe('thread helpers', () => {
  it('marks deleted, marks read up to an id, and pages older messages', () => {
    const list = upsertMessages([], [msg(1, OTHER, 'a'), msg(2, OTHER, 'b')], OTHER)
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
