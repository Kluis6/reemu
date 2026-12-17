// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type { AlvanistaStatus, ExternalGamesStateDto, Profile, RaStatus } from '../lib/tauri'
import { Onboarding } from './Onboarding'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  getProfile: vi.fn<() => Promise<Profile>>(),
  setProfile: vi.fn<(name: string, bio: string | null, avatar: string) => Promise<void>>(),
  alvanistaCachedStatus: vi.fn<() => Promise<AlvanistaStatus>>(),
  raStatus: vi.fn<() => Promise<RaStatus>>(),
  raLogin: vi.fn<(u: string, p: string) => Promise<RaStatus>>(),
  externalGamesState: vi.fn<() => Promise<ExternalGamesStateDto>>(),
  externalGamesSetPrefs: vi.fn<() => Promise<ExternalGamesStateDto>>(),
  wallpaperPresetId: vi.fn<() => Promise<string | null>>(),
  wallpaperUrl: vi.fn<() => Promise<string | null>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    getProfile: mocks.getProfile,
    setProfile: mocks.setProfile,
    alvanistaCachedStatus: mocks.alvanistaCachedStatus,
    raStatus: mocks.raStatus,
    raLogin: mocks.raLogin,
    externalGamesState: mocks.externalGamesState,
    externalGamesSetPrefs: mocks.externalGamesSetPrefs,
    wallpaperPresetId: mocks.wallpaperPresetId,
    wallpaperUrl: mocks.wallpaperUrl,
  }
})

vi.mock('../hooks/useAlvanistaConnect', () => ({
  useAlvanistaConnect: () => ({
    connect: vi.fn(),
    cancel: vi.fn(),
    connecting: false,
    outcome: null,
  }),
}))

describe('Onboarding accounts step', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null
  const origAnimate = Element.prototype.animate

  beforeEach(() => {
    vi.clearAllMocks()
    // happy-dom@21 rejeita `animation.finished` com AbortError nao tratado ao cancelar Web Animations do Fluent Motion.
    Element.prototype.animate = vi.fn(() => {
      const anim = {
        cancel: () => {},
        finish: () => {},
        play: () => {},
        pause: () => {},
        addEventListener: () => {},
        removeEventListener: () => {},
        onfinish: null as ((ev: AnimationPlaybackEvent) => void) | null,
        oncancel: null as ((ev: AnimationPlaybackEvent) => void) | null,
        finished: Promise.resolve(),
        playState: 'finished',
      }
      return anim as unknown as Animation
    })
    host = document.createElement('div')
    document.body.appendChild(host)
    mocks.wallpaperPresetId.mockResolvedValue(null)
    mocks.wallpaperUrl.mockResolvedValue(null)
    mocks.getProfile.mockResolvedValue({
      name: 'Edward',
      bio: null,
      avatar: 'preset:1',
      onboarded: false,
    })
    mocks.setProfile.mockResolvedValue(undefined)
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: false,
      ended: false,
      offline: false,
      scopes: [],
      username: null,
      avatar_url: null,
      hero_url: null,
      bio: null,
      profile_url: null,
      card: null,
      fetched_at: null,
      connected_at: null,
      device_label: null,
      save_sync: null,
    })
    mocks.raStatus.mockResolvedValue({
      connected: false,
      username: null,
      displayName: null,
      avatarUrl: null,
      score: 0,
      softcoreScore: 0,
      hardcore: true,
      encore: false,
      notifications: true,
      sound: true,
      linkedAlvanistaUsername: null,
    } as unknown as RaStatus)
    mocks.externalGamesState.mockResolvedValue({
      prefs: {
        enabled: true,
        showInLibrary: true,
        sharePresence: false,
        autoLinkCatalog: false,
        autoCheckin: false,
        minStableSecs: 30,
        watchScreenshots: true,
        autoUploadScreenshots: false,
        extraScreenshotDirs: [],
        extraGameDirs: [],
      },
      running: null,
      pendingTitle: null,
      games: [],
      recentScreenshots: [],
    })
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
    Element.prototype.animate = origAnimate
  })

  function findButton(label: RegExp): HTMLButtonElement {
    const btn = Array.from(document.body.querySelectorAll<HTMLButtonElement>('button')).find((b) =>
      label.test(b.textContent ?? ''),
    )
    expect(btn).toBeTruthy()
    return btn!
  }

  it(
    'avanca de Boas-vindas -> Perfil -> Contas e permite pular para Tudo pronto',
    { timeout: 15_000 },
    async () => {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <MemoryRouter initialEntries={['/onboarding']}>
              <Routes>
                <Route path="/onboarding" element={<Onboarding />} />
                <Route path="/" element={<div data-testid="home-screen">HOME</div>} />
              </Routes>
            </MemoryRouter>
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    await act(async () => {
      await new Promise((r) => setTimeout(r, 40))
    })
    unmount = async () => {
      await act(async () => root.unmount())
    }

    expect(document.body.textContent).toContain('Bem-vindo ao ReEmu')

    // Passo 1 -> Passo 2 (Perfil)
    await act(async () => {
      findButton(/^Continuar$/i).click()
      await new Promise((r) => setTimeout(r, 380))
    })
    expect(document.body.textContent).toContain('Como podemos te chamar?')

    // Passo 2 -> Passo 3 (Contas)
    await act(async () => {
      findButton(/^Continuar$/i).click()
      await new Promise((r) => setTimeout(r, 380))
    })
    expect(mocks.setProfile).toHaveBeenCalledWith('Edward', null, 'preset:1')
    expect(document.body.textContent).toContain('Conectar contas e lojas (opcional)')
    expect(document.body.textContent).toContain('Entrar com Alvanista')
    expect(document.body.textContent).toContain('RetroAchievements')

    // Passo 3 -> Passo 4 (Tudo pronto, pulando contas)
    await act(async () => {
      findButton(/Pular por agora/i).click()
      await new Promise((r) => setTimeout(r, 380))
    })
    expect(document.body.textContent).toContain('Bem-vindo, Edward!')
    expect(document.body.textContent).toContain('Tudo pronto para começar')
  })
})
