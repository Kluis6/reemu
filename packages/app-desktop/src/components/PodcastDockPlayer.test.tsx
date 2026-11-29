// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes, useNavigate } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import * as tauri from '../lib/tauri'
import { usePodcastPlayerStore } from '../stores/usePodcastPlayerStore'
import { PodcastDockPlayer } from './PodcastDockPlayer'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let trayCommandListener: ((cmd: tauri.PodcastTrayCommand) => void) | null = null

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    alvanistaRadarSaveProgress: vi.fn(() => Promise.resolve()),
    alvanistaRadarReportListen: vi.fn(() => Promise.resolve()),
    alvanistaRadarTrackEvents: vi.fn(() => Promise.resolve()),
    podcastSetPlaybackState: vi.fn(() => Promise.resolve()),
    onPodcastTrayCommand: vi.fn((cb: (cmd: tauri.PodcastTrayCommand) => void) => {
      trayCommandListener = cb
      return Promise.resolve(() => {
        trayCommandListener = null
      })
    }),
  }
})

function NavHelper() {
  const navigate = useNavigate()
  return (
    <button type="button" data-testid="launch-game-btn" onClick={() => navigate('/play/rom-snes-1')}>
      Abrir jogo
    </button>
  )
}

let host: HTMLDivElement
let unmount: () => Promise<void>

async function mountDock(initialPath = '/radar') {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  await act(async () => {
    root.render(
      <QueryClientProvider client={qc}>
        <FluentProvider theme={webDarkTheme}>
          <MemoryRouter initialEntries={[initialPath]}>
            <Routes>
              <Route path="*" element={<NavHelper />} />
            </Routes>
            <PodcastDockPlayer />
          </MemoryRouter>
        </FluentProvider>
      </QueryClientProvider>,
    )
  })
  unmount = () => act(async () => root.unmount())
}

describe('PodcastDockPlayer', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    localStorage.clear()
    trayCommandListener = null
    usePodcastPlayerStore.getState().reset()
    vi.spyOn(window.HTMLMediaElement.prototype, 'play').mockImplementation(() => Promise.resolve())
    vi.spyOn(window.HTMLMediaElement.prototype, 'pause').mockImplementation(() => {})
    vi.spyOn(window.HTMLMediaElement.prototype, 'load').mockImplementation(() => {})
  })

  afterEach(async () => {
    await unmount?.()
    host?.remove()
  })

  it('restores continuity position, flushes ListenTracker + progress on pause, and obeys System Tray commands', async () => {
    await mountDock('/radar')

    await act(async () => {
      usePodcastPlayerStore.getState().playTrack({
        id: '11111111-2222-3333-4444-555555555555',
        postId: '11111111-2222-3333-4444-555555555555',
        title: 'Retro Cast #42',
        communityId: 'comm-1',
        communityName: 'SNES Club',
        communitySlug: 'snes-club',
        publisherHandle: 'toymaker',
        audioUrl: 'https://cdn.alvanista.com/podcasts/ep42.mp3',
        artworkUrl: null,
        postUrl: 'https://www.alvanista.com/posts/11111111-2222-3333-4444-555555555555',
        durationS: 1800,
        initialResumeS: 300,
      })
    })

    const audio = host.querySelector<HTMLAudioElement>('[data-testid="podcast-audio-element"]')!
    expect(audio).not.toBeNull()
    Object.defineProperty(audio, 'duration', { configurable: true, value: 1800 })

    // Carrega metadados -> aplica retomada automatica em 300s (5:00)
    await act(async () => {
      audio.dispatchEvent(new Event('loadedmetadata'))
      audio.dispatchEvent(new Event('play'))
    })
    expect(audio.currentTime).toBe(300)

    expect(tauri.podcastSetPlaybackState).toHaveBeenCalledWith(
      expect.objectContaining({
        loaded: true,
        playing: true,
        title: 'Retro Cast #42 · SNES Club',
      }),
    )

    // Simula 6 segundos continuos de reproducao (ultrapassa o piso de 5s do ListenTracker)
    await act(async () => {
      for (let s = 301; s <= 306; s += 1) {
        audio.currentTime = s
        audio.dispatchEvent(new Event('timeupdate'))
      }
      audio.dispatchEvent(new Event('pause'))
    })

    expect(tauri.alvanistaRadarReportListen).toHaveBeenCalledWith(
      expect.objectContaining({
        postId: '11111111-2222-3333-4444-555555555555',
        surface: 'roster',
        msPlayed: 6000,
        positionMs: 306000,
      }),
    )
    expect(tauri.alvanistaRadarSaveProgress).toHaveBeenCalledWith(
      '11111111-2222-3333-4444-555555555555',
      306000,
      1800000,
      false,
    )

    // Comando "forward" vindo do System Tray avanca +15s mesmo em segundo plano
    expect(trayCommandListener).not.toBeNull()
    await act(async () => {
      trayCommandListener?.('forward')
    })
    expect(audio.currentTime).toBe(321)

    // Entrar em `/play/rom-snes-1` pausa automaticamente para nao disputar audio com o jogo
    await act(async () => {
      usePodcastPlayerStore.getState().syncAudioSnapshot({ playing: true })
    })
    const launchBtn = host.querySelector<HTMLButtonElement>('[data-testid="launch-game-btn"]')!
    await act(async () => {
      launchBtn.click()
    })
    expect(usePodcastPlayerStore.getState().playing).toBe(false)
  })
})
