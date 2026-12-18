// A citação de uma resposta no chat (o "respondendo a…" do site): o recorte
// de uma mensagem e a linha que a mostra. As regras espelham o servidor
// (`NewMessageQuote`, no Alvanista), porque a citação da mensagem que ainda
// espera resposta é montada aqui e depois trocada pela do servidor.

import type { ThreadMessage } from './realtimeChat'
import type { PartnerMessageQuote } from './tauri'

/** Teto do trecho citado, em pontos de código (o servidor conta runas). */
export const QUOTE_MAX_CHARS = 160

// O markdown de imagem do chat, como o servidor o reconhece: qualquer endereço,
// não só o do CDN (o app só *mostra* a do CDN, mas o servidor tira todas).
const IMAGE_MD_SOURCE = String.raw`!\[[^\]]*\]\([^)]+\)`

/** A mensagem sem as imagens: o que "Copiar texto" leva para a área de transferência. */
export function copyableText(body: string): string {
  return body.replace(new RegExp(IMAGE_MD_SOURCE, 'g'), '').trim()
}

/** O recorte de `m` que uma resposta a ela cita. */
export function quoteOfMessage(m: ThreadMessage): PartnerMessageQuote {
  if (m.deleted) {
    return { id: m.id, senderId: m.senderId, body: '', hasImage: false, deleted: true }
  }
  const hasImage = new RegExp(IMAGE_MD_SOURCE).test(m.body)
  let text = m.body
    .replace(new RegExp(IMAGE_MD_SOURCE, 'g'), ' ')
    .split(/\s+/)
    .filter(Boolean)
    .join(' ')
  const points = [...text]
  if (points.length > QUOTE_MAX_CHARS) text = `${points.slice(0, QUOTE_MAX_CHARS - 1).join('')}…`
  return { id: m.id, senderId: m.senderId, body: text, hasImage, deleted: false }
}

/** A linha única da citação: a mesma na bolha e na faixa do campo de texto. */
export function quotePreview(
  q: PartnerMessageQuote,
  labels: { image: string; deleted: string },
): string {
  if (q.deleted) return labels.deleted
  if (q.hasImage) return `\u{1F4F7} ${q.body || labels.image}`
  return q.body
}
