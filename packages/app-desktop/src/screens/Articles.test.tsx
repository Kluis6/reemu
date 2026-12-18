// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes, useParams } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type { AlvanistaArticlesPageDto, AlvanistaArticleScope } from '../lib/tauri'
import { Articles } from './Articles'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  alvanistaArticlesList:
    vi.fn<
      (opts?: {
        scope?: AlvanistaArticleScope
        page?: number
        query?: string
        lang?: string
        forceRefresh?: boolean
      }) => Promise<AlvanistaArticlesPageDto>
    >(),
  alvanistaOpenArticle: vi.fn<(id: string) => Promise<void>>(),
  alvanistaOpenHomeSection: vi.fn<(section: string) => Promise<void>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    alvanistaArticlesList: mocks.alvanistaArticlesList,
    alvanistaOpenArticle: mocks.alvanistaOpenArticle,
    alvanistaOpenHomeSection: mocks.alvanistaOpenHomeSection,
  }
})

function ReaderStub() {
  const { articleId } = useParams()
  return <div data-testid="reader-stub">{articleId}</div>
}

describe('Articles', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.clearAllMocks()
    host = document.createElement('div')
    document.body.appendChild(host)
    mocks.alvanistaOpenArticle.mockResolvedValue(undefined)
    mocks.alvanistaOpenHomeSection.mockResolvedValue(undefined)
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
  })

  async function mountArticles(initialPath = '/artigos') {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <MemoryRouter initialEntries={[initialPath]}>
              <Routes>
                <Route path="/artigos" element={<Articles />} />
                <Route path="/artigos/:articleId" element={<ReaderStub />} />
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

  it('lista artigos e analises publicos, abre por id e alterna o filtro ReEmu', async () => {
    mocks.alvanistaArticlesList.mockImplementation(async (opts) => {
      if (opts?.scope === 'reemu') {
        return {
          items: [
            {
              id: 'art-reemu-1',
              kind: 'article',
              title: 'Guia oficial de shaders no ReEmu',
              summary: 'Como calibrar CRT Royale e presets personalizados.',
              imageUrl: 'https://cdn.alvanista.com/reemu-crt.webp',
              authorUsername: 'edward',
              authorAvatarUrl: null,
              tags: ['ReEmu', 'Shaders'],
              featured: true,
              publishedAt: '2026-12-15T14:00:00Z',
            },
          ],
          total: 1,
          page: 1,
          pageSize: 20,
          hasMore: false,
          offline: false,
        }
      }
      return {
        items: [
          {
            id: 'art-all-1',
            kind: 'review',
            title: 'Chrono Trigger: 30 Anos',
            summary: 'Os bastidores do classico de 16 bits.',
            imageUrl: 'https://cdn.alvanista.com/ct.webp',
            authorUsername: 'toymak3r',
            authorAvatarUrl: null,
            tags: ['JRPG'],
            featured: true,
            publishedAt: '2026-12-14T10:00:00Z',
          },
        ],
        total: 1,
        page: 1,
        pageSize: 20,
        hasMore: false,
        offline: false,
      }
    })

    await mountArticles()
    expect(host.textContent).toContain('Chrono Trigger: 30 Anos')
    expect(host.textContent).toContain('@toymak3r')

    const reemuTab = Array.from(host.querySelectorAll<HTMLButtonElement>('button[aria-pressed]')).find(
      (b) => b.textContent?.trim() === 'ReEmu',
    )
    expect(reemuTab).toBeTruthy()
    await act(async () => {
      reemuTab!.click()
    })
    for (let i = 0; i < 10 && !host.textContent?.includes('Guia oficial de shaders no ReEmu'); i++) {
      await act(async () => {
        await new Promise((r) => setTimeout(r, 30))
      })
    }

    expect(host.textContent).toContain('Guia oficial de shaders no ReEmu')
    expect(mocks.alvanistaArticlesList).toHaveBeenCalledWith(
      expect.objectContaining({ scope: 'reemu', page: 1 }),
    )

    const firstCard = host.querySelector<HTMLButtonElement>('[data-testid="article-card-art-reemu-1"]')
    expect(firstCard).toBeTruthy()
    await act(async () => {
      firstCard!.click()
    })
    // O card abre a leitura dentro do ReEmu, não o navegador.
    expect(host.querySelector('[data-testid="reader-stub"]')?.textContent).toBe('art-reemu-1')
    expect(mocks.alvanistaOpenArticle).not.toHaveBeenCalled()
  })
})
