// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import { NotificationBell } from '../components/NotificationBell'
import { useCreatorRadarEvents } from '../hooks/useCreatorRadar'
import * as tauri from '../lib/tauri'
import { useNotificationStore } from '../stores/useNotificationStore'
import { usePodcastPlayerStore } from '../stores/usePodcastPlayerStore'
import { useToastStore } from '../stores/useToastStore'
import { CreatorRadar } from './CreatorRadar'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let notifListener: ((n: tauri.RadarNotification) => void) | null = null

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    alvanistaCachedStatus: vi.fn(),
    alvanistaConnect: vi.fn(),
    alvanistaRadarFeed: vi.fn(),
    alvanistaRadarMarkSeen: vi.fn(() => Promise.resolve()),
    alvanistaRadarTrackEvents: vi.fn(() => Promise.resolve()),
    alvanistaRadarSaveProgress: vi.fn(() => Promise.resolve()),
    alvanistaRadarReportListen: vi.fn(() => Promise.resolve()),
    alvanistaRadarOpenExternal: vi.fn(() => Promise.resolve()),
    alvanistaRadarCommunityEpisodes: vi.fn(),
    alvanistaRadarResolveMedia: vi.fn(),
    onCreatorRadarFeed: vi.fn(() => Promise.resolve(() => {})),
    onCreatorRadarNotification: vi.fn((cb: (n: tauri.RadarNotification) => void) => {
      notifListener = cb
      return Promise.resolve(() => {
        notifListener = null
      })
    }),
  }
})

const CONNECTED_WITH_ROSTER: tauri.AlvanistaStatus = {
  connected: true,
  username: 'toymak3r',
  avatar_url: null,
  hero_url: null,
  bio: null,
  profile_url: 'https://www.alvanista.com/users/toymak3r',
  offline: false,
  ended: false,
  card: null,
  fetched_at: 1_700_000_000,
  connected_at: 1_700_000_000,
  device_label: 'PC',
  save_sync: true,
  scopes: ['profile:read', 'roster'],
}

function Harness() {
  useCreatorRadarEvents()
  return (
    <>
      <NotificationBell />
      <CreatorRadar />
    </>
  )
}

let host: HTMLDivElement
let unmount: () => Promise<void>

async function mountRadar(initialEntry = '/radar') {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  await act(async () => {
    root.render(
      <QueryClientProvider client={qc}>
        <FluentProvider theme={webDarkTheme}>
          <MemoryRouter initialEntries={[initialEntry]}>
            <Routes>
              <Route path="/radar" element={<Harness />} />
            </Routes>
          </MemoryRouter>
        </FluentProvider>
      </QueryClientProvider>,
    )
  })
  // Aguarda microtasks encadeadas das duas queries (status -> feed)
  for (let i = 0; i < 10; i++) {
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10))
    })
  }
  unmount = () => act(async () => root.unmount())
}

describe('CreatorRadar screen and notifications', () => {
  beforeEach(() => {
    ;(Element.prototype as { animate?: unknown }).animate = undefined
    vi.clearAllMocks()
    localStorage.clear()
    notifListener = null
    usePodcastPlayerStore.getState().reset()
    useNotificationStore.setState({ items: [], dialog: null, shaderDialog: null })
    useToastStore.setState({ queue: [] })
  })

  afterEach(async () => {
    await unmount?.()
    host?.remove()
  })

  it('prompts for incremental roster consent when connected without scope', async () => {
    vi.mocked(tauri.alvanistaCachedStatus).mockResolvedValue({
      ...CONNECTED_WITH_ROSTER,
      scopes: ['profile:read'],
    })

    await mountRadar()

    expect(host.textContent).toContain('Autorize o Radar de Criadores')
    const buttons = Array.from(host.querySelectorAll('button'))
    expect(buttons.some((b) => b.textContent?.includes('Autorizar Radar de Criadores'))).toBe(true)
  })

  it('renders live spotlight, resumes podcast episodes, opens video player, and delivers notifications', async () => {
    vi.mocked(tauri.alvanistaCachedStatus).mockResolvedValue(CONNECTED_WITH_ROSTER)
    vi.mocked(tauri.alvanistaRadarFeed).mockResolvedValue({
      generatedAt: '2026-11-29T13:00:00Z',
      lastSeenAt: '2026-11-28T12:00:00Z',
      offline: false,
      items: [
        {
          id: '22222222-2222-3333-4444-555555555555',
          kind: 'live_stream',
          title: 'Maratona Chrono Trigger 100%',
          community: {
            id: 'comm-snes',
            slug: 'snes-brasil',
            name: 'SNES Brasil',
            url: 'https://www.alvanista.com/communities/snes-brasil',
            iconUrl: 'https://cdn.alvanista.com/communities/snes-brasil.png',
          },
          publisher: {
            id: 'alva_1',
            handle: 'speedrunner',
            avatarUrl: 'https://cdn.alvanista.com/avatars/speedrunner.png',
            creatorFlairs: [],
          },
          publishedAt: '2026-11-29T12:50:00Z',
          unseen: true,
          media: {
            platform: 'youtube',
            channelOrVideoId: 'dQw4w9WgXcQ',
            externalUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
            startedAt: '2026-11-29T12:50:00Z',
            expiresAt: null,
            audioUrl: null,
            artworkUrl: null,
            videoUrl: null,
            thumbnailUrl: null,
            postUrl: 'https://www.alvanista.com/posts/22222222-2222-3333-4444-555555555555',
            durationS: null,
            resumePositionS: null,
            completed: false,
          },
        },
        {
          id: '33333333-2222-3333-4444-555555555555',
          kind: 'podcast_episode',
          title: 'Cast #88: Bastidores do Mega Drive',
          community: {
            id: 'comm-sega',
            slug: 'sega-club',
            name: 'Sega Club',
            url: 'https://www.alvanista.com/communities/sega-club',
            iconUrl: null,
          },
          publisher: {
            id: 'alva_2',
            handle: 'segafan',
            avatarUrl: null,
            creatorFlairs: [],
          },
          publishedAt: '2026-11-29T10:00:00Z',
          unseen: true,
          media: {
            platform: null,
            channelOrVideoId: null,
            externalUrl: null,
            startedAt: null,
            expiresAt: null,
            audioUrl: 'https://cdn.alvanista.com/podcasts/ep88.mp3',
            artworkUrl: null,
            videoUrl: null,
            thumbnailUrl: null,
            postUrl: 'https://www.alvanista.com/posts/33333333-2222-3333-4444-555555555555',
            durationS: 2400,
            resumePositionS: 860,
            completed: false,
          },
        },
      ],
    })

    await mountRadar()

    // Exibe o botao de retomada com o tempo vindo do servidor (860s -> 14:20)
    expect(host.textContent).toContain('Continuar de 14:20')

    // A live sai com o logo e o nome da comunidade, nunca com o admin que ligou o canal
    const liveCard = Array.from(host.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Maratona Chrono Trigger 100%'),
    )!
    expect(liveCard.querySelector('img')?.getAttribute('src')).toBe(
      'https://cdn.alvanista.com/communities/snes-brasil.png',
    )
    expect(liveCard.textContent).toContain('SNES Brasil')
    expect(host.textContent).not.toContain('@speedrunner')

    // Campo de busca local declarado com data-local-search para o atalho (Y) Buscar
    const searchInput = host.querySelector('input[data-local-search]')
    expect(searchInput).not.toBeNull()

    // Clicar no podcast inicia o player na posicao 860s
    const podcastBtn = Array.from(host.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Cast #88: Bastidores do Mega Drive'),
    )!
    expect(podcastBtn).toBeDefined()
    await act(async () => {
      podcastBtn.click()
    })
    expect(usePodcastPlayerStore.getState().track?.id).toBe('33333333-2222-3333-4444-555555555555')
    expect(usePodcastPlayerStore.getState().track?.initialResumeS).toBe(860)

    // Clicar na live abre o CreatorVideoDialog (renderizado em portal no document.body)
    const liveBtn = Array.from(host.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Maratona Chrono Trigger 100%'),
    )!
    expect(liveBtn).toBeDefined()
    await act(async () => {
      liveBtn.click()
    })
    const iframe = document.body.querySelector('iframe[title="Maratona Chrono Trigger 100%"]')
    expect(iframe).not.toBeNull()
    expect(iframe?.getAttribute('src')).toContain('youtube-nocookie.com/embed/dQw4w9WgXcQ')
    // Sandbox sem navegação do topo nem pop-ups (lib/embed.ts).
    expect(iframe?.getAttribute('sandbox')).toBe('allow-scripts allow-same-origin allow-presentation')
    expect(usePodcastPlayerStore.getState().playing).toBe(false)

    // Notificacao de novo video vinda do Rust entra no NotificationBell e na fila de toasts
    expect(notifListener).not.toBeNull()
    await act(async () => {
      notifListener?.({
        id: '44444444-2222-3333-4444-555555555555',
        kind: 'video',
        title: 'Documentario Saturn',
        communityName: 'Sega Club',
        communitySlug: 'sega-club',
        publisherHandle: 'segafan',
        publishedAt: '2026-11-29T13:05:00Z',
        artworkUrl: null,
      })
    })
    expect(useNotificationStore.getState().items[0]).toMatchObject({
      kind: 'creatorRadar',
      title: 'Novo vídeo em Sega Club',
    })
    expect(useToastStore.getState().queue).toHaveLength(1)
  })
})
