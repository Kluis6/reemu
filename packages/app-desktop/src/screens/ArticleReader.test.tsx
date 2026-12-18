// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type { AlvanistaArticleDetailDto } from '../lib/tauri'
import { ArticleReader } from './ArticleReader'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  alvanistaArticleDetail: vi.fn<(id: string) => Promise<AlvanistaArticleDetailDto>>(),
  alvanistaOpenArticle: vi.fn<(id: string) => Promise<void>>(),
  alvanistaOpenArticleLink: vi.fn<(id: string, url: string) => Promise<void>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    alvanistaArticleDetail: mocks.alvanistaArticleDetail,
    alvanistaOpenArticle: mocks.alvanistaOpenArticle,
    alvanistaOpenArticleLink: mocks.alvanistaOpenArticleLink,
  }
})

const ID = '5488f64e-1285-4938-bc74-34162603f734'

function detail(over: Partial<AlvanistaArticleDetailDto> = {}): AlvanistaArticleDetailDto {
  return {
    article: {
      id: ID,
      kind: 'article',
      title: 'CORDURA chega ao Steam',
      summary: 'Resumo',
      imageUrl: 'https://cdn.example/capa.webp',
      authorUsername: 'edward',
      authorAvatarUrl: null,
      tags: ['Indie'],
      featured: true,
      publishedAt: '2026-12-17T10:00:00Z',
    },
    contentHtml:
      '<h2>Demo aberta</h2><p>Veja na <a href="https://store.steampowered.com/app/1">loja</a>.</p>' +
      '<p onclick="alert(1)">Segundo <b>parágrafo</b>.</p><script>window.__pwned = 1</script>',
    spoiler: true,
    offline: false,
    ...over,
  }
}

describe('ArticleReader', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.clearAllMocks()
    host = document.createElement('div')
    document.body.appendChild(host)
    mocks.alvanistaOpenArticle.mockResolvedValue(undefined)
    mocks.alvanistaOpenArticleLink.mockResolvedValue(undefined)
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
  })

  async function mount() {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <MemoryRouter initialEntries={[`/artigos/${ID}`]}>
              <Routes>
                <Route path="/artigos/:articleId" element={<ArticleReader />} />
              </Routes>
            </MemoryRouter>
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    for (let i = 0; i < 10 && host.textContent?.includes('Carregando'); i++) {
      await act(async () => {
        await new Promise((r) => setTimeout(r, 30))
      })
    }
    unmount = async () => {
      await act(async () => root.unmount())
    }
  }

  it('mostra o artigo pela lista permitida e abre links e o site pelo backend', async () => {
    mocks.alvanistaArticleDetail.mockResolvedValue(detail())
    await mount()

    expect(mocks.alvanistaArticleDetail).toHaveBeenCalledWith(ID)
    expect(host.querySelector('h1')?.textContent).toBe('CORDURA chega ao Steam')
    expect(host.textContent).toContain('@edward')
    expect(host.textContent).toContain('Contém spoilers')

    const body = host.querySelector('[data-testid="article-body"]')!
    expect(body.querySelector('h2')?.textContent).toBe('Demo aberta')
    expect(body.querySelectorAll('p')).toHaveLength(2)
    expect(body.querySelector('strong')?.textContent).toBe('parágrafo')
    expect(body.innerHTML).not.toMatch(/script|onclick|pwned/)
    expect((window as { __pwned?: number }).__pwned).toBeUndefined()

    const link = body.querySelector<HTMLAnchorElement>('a')!
    const click = new MouseEvent('click', { bubbles: true, cancelable: true })
    await act(async () => {
      link.dispatchEvent(click)
    })
    expect(click.defaultPrevented).toBe(true)
    expect(mocks.alvanistaOpenArticleLink).toHaveBeenCalledWith(ID, 'https://store.steampowered.com/app/1')

    // Sem "Voltar" na página: o `<` da barra do topo volta para a anterior.
    const buttons = Array.from(host.querySelectorAll('button'))
    expect(buttons.some((b) => b.textContent?.trim() === 'Voltar')).toBe(false)
    expect(host.textContent).toContain('Sobre o artigo')
    const openSite = buttons.find((b) => b.textContent?.trim() === 'Ver no Alvanista')!
    await act(async () => {
      openSite.click()
    })
    expect(mocks.alvanistaOpenArticle).toHaveBeenCalledWith(ID)
  })

  it('avisa quando o artigo não existe mais', async () => {
    mocks.alvanistaArticleDetail.mockRejectedValue({ code: 'notFound', message: 'artigo não público' })
    await mount()
    expect(host.textContent).toContain('Artigo indisponível')
  })
})
