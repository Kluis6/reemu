// Texto de artigo do Alvanista para a leitura no ReEmu, sem biblioteca nova.
//
// O HTML chega do backend como veio do site. Aqui ele é lido com o
// `DOMParser` ("text/html"), que marca os `<script>` como não executáveis e
// deixa o documento inerte; o MDN avisa que ele ainda pode baixar o que está
// em `<img>` e `<iframe>`
// (https://developer.mozilla.org/en-US/docs/Web/API/DOMParser/parseFromString),
// e a CSP do app limita isso a imagens `https` e quadros do YouTube e da
// Twitch. Daí sai uma árvore de dados só com as tags e os atributos da lista
// abaixo, que a tela monta como elementos React. Nada vai para `innerHTML`.
//
// - Tags fora da lista somem, mas o texto delas fica (`div`, `span`...); as de
//   `DROP_WITH_CONTENT` somem com o conteúdo (scripts, estilos, formulários).
// - Nenhum atributo passa adiante, só `href` (https), `src` e `alt` de imagem
//   (https) e o id do vídeo do YouTube, remontado em youtube-nocookie.
// - Limites de profundidade e de nós evitam que um texto enorme trave a tela.

import { extractYouTubeVideoId } from './creatorRadarCatalog'

export type ArticleBlockTag =
  | 'p'
  | 'h2'
  | 'h3'
  | 'ul'
  | 'ol'
  | 'li'
  | 'blockquote'
  | 'figure'
  | 'figcaption'
  | 'pre'
export type ArticleInlineTag = 'strong' | 'em' | 'code' | 's' | 'u' | 'sub' | 'sup'

export type ArticleNode =
  | { kind: 'text'; text: string }
  | { kind: 'element'; tag: ArticleBlockTag | ArticleInlineTag; children: ArticleNode[] }
  | { kind: 'link'; href: string; children: ArticleNode[] }
  | { kind: 'image'; src: string; alt: string }
  | { kind: 'youtube'; videoId: string; title: string }
  | { kind: 'break' }
  | { kind: 'rule' }

const TAG_MAP: Record<string, ArticleBlockTag | ArticleInlineTag> = {
  p: 'p',
  h1: 'h2',
  h2: 'h2',
  h3: 'h3',
  h4: 'h3',
  h5: 'h3',
  h6: 'h3',
  ul: 'ul',
  ol: 'ol',
  li: 'li',
  blockquote: 'blockquote',
  figure: 'figure',
  figcaption: 'figcaption',
  pre: 'pre',
  strong: 'strong',
  b: 'strong',
  em: 'em',
  i: 'em',
  code: 'code',
  s: 's',
  del: 's',
  strike: 's',
  u: 'u',
  sub: 'sub',
  sup: 'sup',
}

const DROP_WITH_CONTENT = new Set([
  'script',
  'style',
  'noscript',
  'template',
  'head',
  'title',
  'meta',
  'link',
  'base',
  'object',
  'embed',
  'applet',
  'form',
  'input',
  'button',
  'select',
  'textarea',
  'option',
  'svg',
  'math',
  'canvas',
  'video',
  'audio',
  'source',
  'track',
  'map',
  'area',
  'dialog',
  'frame',
  'frameset',
])

const MAX_DEPTH = 32
const MAX_NODES = 6000
const MAX_URL_CHARS = 2048

/** `https://` com host e sem usuário/senha; devolve a URL normalizada. */
export function safeHttpsUrl(raw: string | null | undefined): string | null {
  if (!raw) return null
  const trimmed = raw.trim()
  if (!trimmed || trimmed.length > MAX_URL_CHARS) return null
  try {
    const u = new URL(trimmed)
    if (u.protocol !== 'https:' || !u.hostname || u.username || u.password) return null
    return u.href
  } catch {
    return null
  }
}

function youtubeFromIframe(el: Element): ArticleNode | null {
  const src = safeHttpsUrl(el.getAttribute('src'))
  if (!src) return null
  const host = new URL(src).hostname.replace(/^www\./, '')
  if (host !== 'youtube.com' && host !== 'youtube-nocookie.com') return null
  const videoId = extractYouTubeVideoId(src)
  if (!videoId) return null
  return { kind: 'youtube', videoId, title: (el.getAttribute('title') ?? '').trim().slice(0, 200) }
}

/** Tira nós de texto vazios das bordas e junta textos vizinhos. */
function tidy(nodes: ArticleNode[]): ArticleNode[] {
  const out: ArticleNode[] = []
  for (const node of nodes) {
    const prev = out[out.length - 1]
    if (node.kind === 'text' && prev?.kind === 'text') {
      prev.text += node.text
    } else {
      out.push(node)
    }
  }
  return out
}

function hasVisibleContent(nodes: ArticleNode[]): boolean {
  return nodes.some((n) =>
    n.kind === 'text' ? n.text.trim().length > 0 : n.kind !== 'break',
  )
}

export function parseArticleHtml(html: string): ArticleNode[] {
  if (!html.trim()) return []
  const doc = new DOMParser().parseFromString(html, 'text/html')
  let budget = MAX_NODES

  const walk = (parent: Node, depth: number): ArticleNode[] => {
    const out: ArticleNode[] = []
    for (const child of Array.from(parent.childNodes)) {
      if (budget <= 0) break
      budget -= 1
      if (child.nodeType === Node.TEXT_NODE) {
        const text = child.textContent ?? ''
        if (text) out.push({ kind: 'text', text })
        continue
      }
      if (child.nodeType !== Node.ELEMENT_NODE) continue
      const el = child as Element
      const name = el.localName.toLowerCase()
      if (DROP_WITH_CONTENT.has(name)) continue
      if (name === 'br') {
        out.push({ kind: 'break' })
        continue
      }
      if (name === 'hr') {
        out.push({ kind: 'rule' })
        continue
      }
      if (name === 'img') {
        const src = safeHttpsUrl(el.getAttribute('src'))
        if (src) out.push({ kind: 'image', src, alt: (el.getAttribute('alt') ?? '').slice(0, 300) })
        continue
      }
      if (name === 'iframe') {
        const yt = youtubeFromIframe(el)
        if (yt) out.push(yt)
        continue
      }
      if (depth >= MAX_DEPTH) continue
      const children = tidy(walk(el, depth + 1))
      if (name === 'a') {
        const href = safeHttpsUrl(el.getAttribute('href'))
        if (href && hasVisibleContent(children)) out.push({ kind: 'link', href, children })
        else out.push(...children)
        continue
      }
      const tag = TAG_MAP[name]
      if (!tag) {
        out.push(...children)
        continue
      }
      // Parágrafo, título ou item vazio não ocupa espaço na leitura.
      if (!hasVisibleContent(children)) continue
      out.push({ kind: 'element', tag, children })
    }
    return out
  }

  return tidy(walk(doc.body, 0))
}
