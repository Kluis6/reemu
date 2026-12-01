// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from 'vitest'
import indexCss from '../index.css?inline'

// O brilho do foco é um `::before` para fora da caixa, e a seção "foco" do
// `index.css` abre o `overflow` de quem está em foco para ele aparecer. Numa
// área que ROLA isso desliga a rolagem: a conversa aberta em Mensagens
// (`role="log"`) despejava as mensagens por cima do campo de escrita ao
// primeiro clique.
//
// O happy-dom não monta a cascata desta folha (perde regras de seletor longo
// e não abre o atalho `overflow` em `overflow-y`), mas casa os seletores.
// Então as regras saem do texto e o `matches` diz quais pegam o elemento
// (com o seletor numa linha só: com quebra de linha o `matches` dele falha).
//
// Fica de fora o foco pelo controle (`html[data-nav-focus] ...` dentro de um
// `:is()`): o happy-dom não casa seletor com combinador ali dentro, e o caso
// passaria sem provar nada. As exceções da regra valem para os dois focos.
const RULES = [...indexCss.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{}]+)\{([^{}]*)\}/g)]
  .map((m) => ({ selector: m[1].trim().replace(/\s+/g, ' '), body: m[2] }))
  .filter((r) => !r.selector.startsWith('@'))

const OPENS_OVERFLOW = RULES.filter((r) => /(^|;)\s*overflow\s*:\s*visible/.test(r.body))
// O `::before` só existe com `content`; dentro de uma área rolável ele rola
// junto com o conteúdo e ainda aumenta a área de rolagem.
const CREATES_BEFORE = RULES.filter((r) => r.selector.includes('::before') && /(^|;)\s*content\s*:/.test(r.body))

function focused(html: string): HTMLElement {
  document.body.innerHTML = html
  const el = document.body.firstElementChild as HTMLElement
  el.focus()
  expect(document.activeElement).toBe(el)
  return el
}

const hits = (rules: typeof RULES, el: HTMLElement) =>
  rules.filter((r) => el.matches(r.selector.replaceAll('::before', ''))).map((r) => r.selector)

afterEach(() => {
  document.body.innerHTML = ''
})

describe('foco numa área rolável', () => {
  // Sem este controle os casos abaixo passariam também se a leitura das
  // regras ou o `matches` deixassem de funcionar.
  it('controle: um elemento focável comum ganha o overflow aberto e o brilho', () => {
    const el = focused('<div tabindex="0"></div>')
    expect(hits(OPENS_OVERFLOW, el)).not.toEqual([])
    expect(hits(CREATES_BEFORE, el)).not.toEqual([])
  })

  it.each(['log', 'region', 'tabpanel'])('role="%s" continua rolando em foco', (role) => {
    const el = focused(`<div role="${role}" tabindex="0"></div>`)
    expect(hits(OPENS_OVERFLOW, el)).toEqual([])
    expect(hits(CREATES_BEFORE, el)).toEqual([])
  })
})
