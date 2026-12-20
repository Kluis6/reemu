// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type {
  AlvanistaArticlesPageDto,
  AlvanistaHomeView,
  AlvanistaStatus,
  RadarFeed,
} from '../lib/tauri'
import { HomeHighlights } from './HomeHighlights'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  alvanistaHomeHighlights: vi.fn<(lang?: string) => Promise<AlvanistaHomeView>>(),
  alvanistaOpenHomeItem: vi.fn<(id: string) => Promise<void>>(),
  alvanistaOpenHomeSection: vi.fn<(section: string) => Promise<void>>(),
  alvanistaCachedStatus: vi.fn<() => Promise<AlvanistaStatus>>(),
  alvanistaRadarFeed: vi.fn<() => Promise<RadarFeed>>(),
  alvanistaArticlesList: vi.fn<() => Promise<AlvanistaArticlesPageDto>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    ...mocks,
  }
})

function LocationProbe({ onRoute }: { onRoute: (path: string) => void }) {
  const loc = useLocation()
  onRoute(`${loc.pathname}${loc.search}`)
  return null
}

describe('HomeHighlights', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.clearAllMocks()
    host = document.createElement('div')
    document.body.appendChild(host)
    mocks.alvanistaOpenHomeItem.mockResolvedValue(undefined)
    mocks.alvanistaOpenHomeSection.mockResolvedValue(undefined)
    mocks.alvanistaArticlesList.mockResolvedValue({
      items: [],
      total: 0,
      page: 1,
      pageSize: 12,
      hasMore: false,
      offline: false,
    })
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: true,
      ended: false,
      offline: false,
      scopes: ['profile:read', 'roster'],
      username: 'toymak3r',
      avatar_url: null,
      hero_url: null,
      bio: null,
      profile_url: null,
      card: null,
      fetched_at: null,
      connected_at: 1,
      device_label: 'PC',
      save_sync: null,
    })
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
  })

  async function renderHighlights() {
    let currentRoute = '/'
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <MemoryRouter initialEntries={['/']}>
              <LocationProbe onRoute={(p) => (currentRoute = p)} />
              <HomeHighlights />
            </MemoryRouter>
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    for (let i = 0; i < 4; i++) {
      await act(async () => {
        await new Promise((r) => setTimeout(r, 15))
      })
    }
    unmount = async () => {
      await act(async () => root.unmount())
    }
    return () => currentRoute
  }

  it('preenche os 4 cartoes com dados reais do Alvanista e do Radar de Criadores e aciona cada destino', async () => {
    mocks.alvanistaHomeHighlights.mockResolvedValue({
      enabled: true,
      items: [
        {
          id: 'art-ct',
          kind: 'article',
          title: 'Chrono Trigger: 30 Anos',
          summary: 'Os bastidores do RPG de 16 bits.',
          imageUrl: 'https://cdn.alvanista.com/ct.webp',
        },
      ],
      events: [
        {
          id: 'ev-mk',
          kind: 'event',
          title: 'Super Mario Kart Co-op',
          summary: '3/4 gamers · Copa Especial',
          imageUrl: 'https://cdn.alvanista.com/mk.webp',
          startsAt: '2099-12-20T22:00:00Z',
        },
      ],
      lives: [],
    })
    mocks.alvanistaRadarFeed.mockResolvedValue({
      generatedAt: '2026-12-10T18:00:00Z',
      lastSeenAt: null,
      offline: false,
      items: [
        {
          id: 'vid-1',
          kind: 'youtube_video',
          title: 'Analise completa de Castlevania SOTN',
          publishedAt: '2026-12-10T15:00:00Z',
          unseen: true,
          community: {
            id: 'c1',
            slug: 'retrocast',
            name: 'RetroCast',
            url: null,
            iconUrl: null,
          },
          publisher: {
            id: 'u1',
            handle: 'retrocast',
            avatarUrl: null,
            creatorFlairs: [],
          },
          media: {
            platform: 'youtube',
            channelOrVideoId: 'dQw4w9WgXcQ',
            externalUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
            startedAt: null,
            expiresAt: null,
            audioUrl: null,
            artworkUrl: null,
            videoUrl: null,
            thumbnailUrl: 'https://cdn.alvanista.com/sotn.jpg',
            postUrl: null,
            durationS: 900,
            resumePositionS: null,
            completed: false,
          },
        },
        {
          id: 'live-radar-1',
          kind: 'live_stream',
          title: 'Speedrun Super Metroid Any%',
          publishedAt: '2026-12-10T17:30:00Z',
          unseen: true,
          community: {
            id: 'c2',
            slug: 'metroidbr',
            name: 'Metroid BR',
            url: null,
            iconUrl: null,
          },
          publisher: {
            id: 'u2',
            handle: 'samus',
            avatarUrl: null,
            creatorFlairs: [],
          },
          media: {
            platform: 'twitch',
            channelOrVideoId: 'metroidbr',
            externalUrl: 'https://www.twitch.tv/metroidbr',
            startedAt: '2026-12-10T17:30:00Z',
            expiresAt: null,
            audioUrl: null,
            artworkUrl: null,
            videoUrl: null,
            thumbnailUrl: 'https://cdn.alvanista.com/sm.jpg',
            postUrl: null,
            durationS: null,
            resumePositionS: null,
            completed: false,
          },
        },
      ],
    })

    const getRoute = await renderHighlights()

    const cardAlva = host.querySelector<HTMLButtonElement>('[data-testid="home-highlight-alvanista"]')
    const cardVideos = host.querySelector<HTMLButtonElement>('[data-testid="home-highlight-videos"]')
    const cardStreams = host.querySelector<HTMLButtonElement>('[data-testid="home-highlight-streams"]')
    const cardCommunity = host.querySelector<HTMLButtonElement>(
      '[data-testid="home-highlight-community"]',
    )

    expect(cardAlva?.textContent).toContain('Chrono Trigger: 30 Anos')
    expect(cardVideos?.textContent).toContain('Analise completa de Castlevania SOTN')
    expect(cardStreams?.textContent).toContain('Speedrun Super Metroid Any%')
    expect(cardStreams?.textContent).toContain('AO VIVO')
    expect(cardCommunity?.textContent).toContain('Super Mario Kart Co-op')
    expect(cardCommunity?.textContent).toContain('3/4 gamers · Copa Especial')

    await act(async () => {
      cardAlva!.click()
    })
    // Leva para a lista de Artigos do ReEmu, não para o site.
    expect(getRoute()).toBe('/artigos')
    expect(mocks.alvanistaOpenHomeItem).not.toHaveBeenCalledWith('art-ct')

    await act(async () => {
      cardCommunity!.click()
    })
    expect(mocks.alvanistaOpenHomeItem).toHaveBeenCalledWith('ev-mk')

    await act(async () => {
      cardVideos!.click()
    })
    expect(getRoute()).toBe('/radar?scope=video&focus=vid-1')

    await act(async () => {
      cardStreams!.click()
    })
    expect(getRoute()).toBe('/radar?scope=live_stream&focus=live-radar-1')
  })

  it('usa rotas de fallback seguras quando ainda nao ha itens e remove textos em breve', async () => {
    mocks.alvanistaHomeHighlights.mockResolvedValue({
      enabled: true,
      items: [],
      events: [],
      lives: [],
    })
    mocks.alvanistaRadarFeed.mockResolvedValue({
      generatedAt: '2026-12-10T18:00:00Z',
      lastSeenAt: null,
      offline: false,
      items: [],
    })

    const getRoute = await renderHighlights()

    const cardAlva = host.querySelector<HTMLButtonElement>('[data-testid="home-highlight-alvanista"]')
    const cardCommunity = host.querySelector<HTMLButtonElement>(
      '[data-testid="home-highlight-community"]',
    )
    const cardVideos = host.querySelector<HTMLButtonElement>('[data-testid="home-highlight-videos"]')

    expect(host.textContent).not.toContain('em breve')

    await act(async () => {
      cardAlva!.click()
    })
    expect(getRoute()).toBe('/artigos')
    expect(mocks.alvanistaOpenHomeSection).not.toHaveBeenCalledWith('articles')

    await act(async () => {
      cardCommunity!.click()
    })
    expect(mocks.alvanistaOpenHomeSection).toHaveBeenCalledWith('coop')

    await act(async () => {
      cardVideos!.click()
    })
    expect(getRoute()).toBe('/radar?scope=video')
  })

  it('mostra a capa do ultimo artigo publicado e leva para a lista de Artigos', async () => {
    mocks.alvanistaHomeHighlights.mockResolvedValue({
      enabled: true,
      items: [
        {
          id: 'art-editorial',
          kind: 'article',
          title: 'Destaque editorial',
          summary: '',
          imageUrl: 'https://cdn.alvanista.com/editorial.webp',
        },
      ],
      events: [],
      lives: [],
    })
    mocks.alvanistaRadarFeed.mockResolvedValue({
      generatedAt: '2026-12-10T18:00:00Z',
      lastSeenAt: null,
      offline: false,
      items: [],
    })
    mocks.alvanistaArticlesList.mockResolvedValue({
      items: [
        {
          id: 'antigo',
          kind: 'article',
          title: 'Artigo antigo',
          summary: 'Resumo antigo',
          imageUrl: 'https://cdn.alvanista.com/antigo.webp',
          authorUsername: null,
          authorAvatarUrl: null,
          tags: [],
          featured: false,
          publishedAt: '2026-12-01T10:00:00Z',
        },
        {
          id: 'novo',
          kind: 'article',
          title: 'Artigo novo',
          summary: 'Resumo novo',
          imageUrl: 'https://cdn.alvanista.com/novo.webp',
          authorUsername: null,
          authorAvatarUrl: null,
          tags: [],
          featured: false,
          publishedAt: '2026-12-20T02:02:43Z',
        },
        {
          id: 'sem-data',
          kind: 'article',
          title: 'Artigo sem-data',
          summary: 'Resumo sem-data',
          imageUrl: 'https://cdn.alvanista.com/sem-data.webp',
          authorUsername: null,
          authorAvatarUrl: null,
          tags: [],
          featured: false,
          publishedAt: null,
        },
      ],
      total: 3,
      page: 1,
      pageSize: 12,
      hasMore: false,
      offline: false,
    })

    const getRoute = await renderHighlights()

    const cardAlva = host.querySelector<HTMLButtonElement>('[data-testid="home-highlight-alvanista"]')
    expect(cardAlva?.textContent).toContain('Artigo novo')
    expect(cardAlva?.querySelector('img')?.getAttribute('src')).toBe('https://cdn.alvanista.com/novo.webp')

    await act(async () => {
      cardAlva!.click()
    })
    expect(getRoute()).toBe('/artigos')
  })
})
