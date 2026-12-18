// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { parseArticleHtml, safeHttpsUrl, type ArticleNode } from './articleContent'

const json = (nodes: ArticleNode[]) => JSON.stringify(nodes)

describe('parseArticleHtml', () => {
  it('mantém só as tags permitidas e traduz b, i e títulos', () => {
    const nodes = parseArticleHtml(
      '<h1>Título</h1><p>Texto <b>forte</b> e <i>leve</i>.</p><h4>Sub</h4><ul><li>um</li><li>dois</li></ul>',
    )
    expect(nodes).toEqual([
      { kind: 'element', tag: 'h2', children: [{ kind: 'text', text: 'Título' }] },
      {
        kind: 'element',
        tag: 'p',
        children: [
          { kind: 'text', text: 'Texto ' },
          { kind: 'element', tag: 'strong', children: [{ kind: 'text', text: 'forte' }] },
          { kind: 'text', text: ' e ' },
          { kind: 'element', tag: 'em', children: [{ kind: 'text', text: 'leve' }] },
          { kind: 'text', text: '.' },
        ],
      },
      { kind: 'element', tag: 'h3', children: [{ kind: 'text', text: 'Sub' }] },
      {
        kind: 'element',
        tag: 'ul',
        children: [
          { kind: 'element', tag: 'li', children: [{ kind: 'text', text: 'um' }] },
          { kind: 'element', tag: 'li', children: [{ kind: 'text', text: 'dois' }] },
        ],
      },
    ])
  })

  it('descarta scripts, estilos, formulários e todo atributo de evento ou estilo', () => {
    const out = json(
      parseArticleHtml(
        '<p onclick="alert(1)" style="color:red" class="x">ok</p>' +
          '<script>alert(1)</script><style>p{}</style>' +
          '<form action="https://evil.example"><input value="x"><button>enviar</button></form>' +
          '<svg><script>alert(2)</script></svg><object data="x.swf"></object>',
      ),
    )
    expect(out).toBe(json([{ kind: 'element', tag: 'p', children: [{ kind: 'text', text: 'ok' }] }]))
    expect(out).not.toMatch(/alert|onclick|style|evil|enviar|swf/)
  })

  it('aceita só links e imagens https e guarda o texto de links recusados', () => {
    const nodes = parseArticleHtml(
      '<p><a href="https://store.steampowered.com/app/1?a=1&amp;b=2">loja</a> ' +
        '<a href="javascript:alert(1)">mau</a> <a href="http://inseguro.example">http</a> ' +
        '<a href="https://user:pw@evil.example">senha</a></p>' +
        '<figure><img src="https://cdn.example/a.png" alt="Capa" onerror="alert(1)">' +
        '<figcaption>Legenda</figcaption></figure>' +
        '<img src="http://cdn.example/b.png"><img src="data:image/png;base64,AAAA"><img src="javascript:x">',
    )
    expect(nodes[0]).toEqual({
      kind: 'element',
      tag: 'p',
      children: [
        {
          kind: 'link',
          href: 'https://store.steampowered.com/app/1?a=1&b=2',
          children: [{ kind: 'text', text: 'loja' }],
        },
        { kind: 'text', text: ' mau http senha' },
      ],
    })
    expect(nodes[1]).toEqual({
      kind: 'element',
      tag: 'figure',
      children: [
        { kind: 'image', src: 'https://cdn.example/a.png', alt: 'Capa' },
        { kind: 'element', tag: 'figcaption', children: [{ kind: 'text', text: 'Legenda' }] },
      ],
    })
    expect(nodes).toHaveLength(2)
  })

  it('aceita só vídeos do YouTube e remonta pelo id', () => {
    const nodes = parseArticleHtml(
      '<iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ?autoplay=1" title="Trailer"></iframe>' +
        '<iframe src="https://evil.example/embed/dQw4w9WgXcQ"></iframe>' +
        '<iframe src="https://www.youtube.com/embed/curto"></iframe>',
    )
    expect(nodes).toEqual([{ kind: 'youtube', videoId: 'dQw4w9WgXcQ', title: 'Trailer' }])
  })

  it('desembrulha div e span, pula parágrafos vazios e limita a profundidade', () => {
    expect(parseArticleHtml('<div><span>solto</span></div><p>  </p><p><br></p>')).toEqual([
      { kind: 'text', text: 'solto' },
    ])
    const deep = '<div>'.repeat(200) + 'fundo' + '</div>'.repeat(200)
    expect(json(parseArticleHtml(deep))).not.toContain('fundo')
    expect(parseArticleHtml('   ')).toEqual([])
  })
})

describe('safeHttpsUrl', () => {
  it('recusa o que não é https com host', () => {
    expect(safeHttpsUrl('https://www.alvanista.com/a')).toBe('https://www.alvanista.com/a')
    for (const bad of ['http://x.com', 'javascript:alert(1)', 'data:text/html,x', '//x.com', 'https://u:p@x.com', '']) {
      expect(safeHttpsUrl(bad)).toBeNull()
    }
  })
})
