import { describe, expect, it } from 'vitest'
import { copyableText, quoteOfMessage, quotePreview, QUOTE_MAX_CHARS } from './chatQuote'
import type { ThreadMessage } from './realtimeChat'

const IMG = 'https://cdn.alvanista.com/content-images/0c7e/1764460000-ab12cd34-rs.webp'

const m = (body: string, over: Partial<ThreadMessage> = {}): ThreadMessage => ({
  id: 7,
  messageId: 'm7',
  senderId: 'alva_kess',
  senderUsername: 'kess',
  senderAvatarUrl: null,
  recipientId: 'alva_me',
  body,
  isRead: true,
  isSystem: false,
  deleted: false,
  createdAt: '2026-12-17T12:00:00Z',
  ...over,
})

const labels = { image: 'Imagem', deleted: 'Mensagem apagada' }

describe('quoteOfMessage', () => {
  it('takes one line of text, with the whitespace collapsed', () => {
    expect(quoteOfMessage(m('  Bora\n\n jogar   hoje?  '))).toEqual({
      id: 7,
      senderId: 'alva_kess',
      body: 'Bora jogar hoje?',
      hasImage: false,
      deleted: false,
    })
  })

  it('removes the image markdown and says there was one', () => {
    expect(quoteOfMessage(m(`olha isso\n![Imagem](${IMG})`))).toMatchObject({
      body: 'olha isso',
      hasImage: true,
    })
    expect(quoteOfMessage(m(`![Imagem](${IMG})`))).toMatchObject({ body: '', hasImage: true })
  })

  it('cuts at 160 code points like the server, with an ellipsis', () => {
    const q = quoteOfMessage(m('🎮'.repeat(200)))
    expect([...q.body]).toHaveLength(QUOTE_MAX_CHARS)
    expect(q.body.endsWith('…')).toBe(true)
    expect(quoteOfMessage(m('a'.repeat(160))).body).toBe('a'.repeat(160))
  })

  it('a deleted message becomes a deleted quote without text', () => {
    expect(quoteOfMessage(m('segredo', { deleted: true }))).toEqual({
      id: 7,
      senderId: 'alva_kess',
      body: '',
      hasImage: false,
      deleted: true,
    })
  })
})

describe('quotePreview', () => {
  const q = (over = {}) => ({ id: 1, senderId: 'a', body: 'oi', hasImage: false, deleted: false, ...over })

  it('shows the text, the picture marker or the deleted line', () => {
    expect(quotePreview(q(), labels)).toBe('oi')
    expect(quotePreview(q({ body: '', hasImage: true }), labels)).toBe('\u{1F4F7} Imagem')
    expect(quotePreview(q({ body: 'veja', hasImage: true }), labels)).toBe('\u{1F4F7} veja')
    expect(quotePreview(q({ body: 'x', hasImage: true, deleted: true }), labels)).toBe('Mensagem apagada')
  })
})

describe('copyableText', () => {
  it('gives the text without the images', () => {
    expect(copyableText(`veja\n![Imagem](${IMG})`)).toBe('veja')
    expect(copyableText(`![Imagem](${IMG})`)).toBe('')
    expect(copyableText('linha 1\nlinha 2')).toBe('linha 1\nlinha 2')
  })
})
