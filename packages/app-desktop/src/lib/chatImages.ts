// Imagens no chat seguem o formato do site do Alvanista (e do Companion): a
// imagem sobe para o CDN e a mensagem leva `![alt](url)` no texto. Aqui ficam
// o parse desse texto para a conversa e para as prévias, e a montagem do
// texto na hora de enviar.

/** Teto de uma imagem: o mesmo do compositor do site e do servidor. */
export const CHAT_IMAGE_MAX_BYTES = 10 * 1024 * 1024
/** O que o seletor oferece; quem decide o tipo de verdade são os bytes (Rust). */
export const CHAT_IMAGE_EXTENSIONS = ['png', 'jpg', 'jpeg', 'gif', 'webp']

const IMAGE_MD = /!\[([^\]]*)\]\(([^)\s]+)\)/g

/**
 * Só imagens enviadas pelo chat do Alvanista são exibidas: `https` no CDN, na
 * pasta de imagens de conteúdo. Outro endereço fica como texto, para o app não
 * buscar nada fora do Alvanista só porque alguém escreveu o markdown.
 */
export function isChatImageUrl(url: string): boolean {
  let u: URL
  try {
    u = new URL(url)
  } catch {
    return false
  }
  return (
    u.protocol === 'https:' &&
    u.hostname === 'cdn.alvanista.com' &&
    u.port === '' &&
    u.username === '' &&
    u.password === '' &&
    u.pathname.startsWith('/content-images/')
  )
}

export type MessagePart = { type: 'text'; value: string } | { type: 'image'; alt: string; url: string }

/**
 * Divide o texto de uma mensagem em trechos de texto e imagens. Espaço em
 * branco entre os trechos some, para uma imagem na própria linha não deixar
 * uma linha vazia no balão.
 */
export function parseMessageBody(body: string): MessagePart[] {
  const parts: MessagePart[] = []
  let pending = ''
  let last = 0
  const flush = () => {
    const text = pending.trim()
    if (text) parts.push({ type: 'text', value: text })
    pending = ''
  }
  for (const m of body.matchAll(IMAGE_MD)) {
    const [raw, alt = '', url = ''] = m
    const at = m.index ?? 0
    pending += body.slice(last, at)
    last = at + raw.length
    if (!isChatImageUrl(url)) {
      pending += raw
      continue
    }
    flush()
    parts.push({ type: 'image', alt, url })
  }
  pending += body.slice(last)
  flush()
  return parts
}

/** O texto com cada imagem trocada por um marcador curto (prévias e avisos). */
export function withImageLabels(body: string, label: string): string {
  return body.replace(IMAGE_MD, (raw, _alt: string, url: string) =>
    isChatImageUrl(url) ? ` \u{1F4F7} ${label} ` : raw,
  )
}

/** O markdown de uma imagem, com o texto alternativo sem colchetes. */
export function imageMarkdown(url: string, alt: string): string {
  return `![${alt.replace(/[[\]\n]/g, ' ').trim()}](${url})`
}

/** Texto e imagem numa mensagem só, como o site faz: o texto primeiro. */
export function composeMessageBody(text: string, image: { url: string; alt: string } | null): string {
  const clean = text.trim()
  if (!image) return clean
  const md = imageMarkdown(image.url, image.alt)
  return clean ? `${clean}\n${md}` : md
}

/** O nome do arquivo de um caminho (Windows ou Unix), para o anexo. */
export function fileNameOf(path: string): string {
  const parts = path.split(/[\\/]/)
  return parts[parts.length - 1] || path
}

/** Se o caminho tem extensão de imagem aceita (filtro do arrastar). */
export function isChatImagePath(path: string): boolean {
  const ext = fileNameOf(path).split('.').pop()?.toLowerCase() ?? ''
  return CHAT_IMAGE_EXTENSIONS.includes(ext)
}
