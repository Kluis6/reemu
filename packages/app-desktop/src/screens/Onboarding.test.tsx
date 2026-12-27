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
  getNavAcceleration: vi.fn(async () => false),
  setNavAcceleration: vi.fn<(enabled: boolean) => Promise<void>>().mockResolvedValue(undefined),
  setProfile: vi.fn<(name: string, bio: string | null, avatar: string) => Promise<void>>(),
  alvanistaCachedStatus: vi.fn<() => Promise<AlvanistaStatus>>(),
  raStatus: vi.fn<() => Promise<RaStatus>>(),
  raLogin: vi.fn<(u: string, p: string) => Promise<RaStatus>>(),
  externalGamesState: vi.fn<() => Promise<ExternalGamesStateDto>>(),
  externalGamesSetPrefs: vi.fn<() => Promise<ExternalGamesStateDto>>(),
  wallpaperPresetId: vi.fn<() => Promise<string | null>>(),
  wallpaperUrl: vi.fn<() => Promise<string | null>>(),
  pickFolder: vi.fn<() => Promise<string | null>>(),
  scanLibrary: vi.fn<(path: string) => Promise<unknown>>(),
  listCoreCatalog: vi.fn<() => Promise<unknown[]>>(),
  downloadCore: vi.fn<(id: string) => Promise<void>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    getProfile: mocks.getProfile,
    getNavAcceleration: mocks.getNavAcceleration,
    setNavAcceleration: mocks.setNavAcceleration,
    setProfile: mocks.setProfile,
    alvanistaCachedStatus: mocks.alvanistaCachedStatus,
    raStatus: mocks.raStatus,
    raLogin: mocks.raLogin,
    externalGamesState: mocks.externalGamesState,
    externalGamesSetPrefs: mocks.externalGamesSetPrefs,
    wallpaperPresetId: mocks.wallpaperPresetId,
    wallpaperUrl: mocks.wallpaperUrl,
    pickFolder: mocks.pickFolder,
    scanLibrary: mocks.scanLibrary,
    listCoreCatalog: mocks.listCoreCatalog,
    downloadCore: mocks.downloadCore,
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
    mocks.pickFolder.mockResolvedValue('D:/ROMs')
    // a varredura não termina no teste: o passo segue sem esperar por ela
    mocks.scanLibrary.mockReturnValue(new Promise(() => {}))
    mocks.listCoreCatalog.mockResolvedValue([
      {
        coreId: 'snes9x_libretro',
        name: 'Snes9x',
        systems: 'Super Nintendo',
        license: 'Non-commercial',
        installed: false,
        hw: 'software',
        renderers: [],
        hasPrevious: false,
      },
      {
        coreId: 'fceumm_libretro',
        name: 'FCEUmm',
        systems: 'NES / Famicom',
        license: 'GPLv2',
        installed: true,
        hw: 'software',
        renderers: [],
        hasPrevious: false,
      },
    ])
    mocks.downloadCore.mockResolvedValue(undefined)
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
    'avanca de Boas-vindas -> Acessibilidade -> Perfil -> Biblioteca -> Nucleos -> Contas e permite pular para Tudo pronto',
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

    // Passo 1 -> Acessibilidade (logo depois do idioma, XAG 112)
    await act(async () => {
      findButton(/^Continuar$/i).click()
      await new Promise((r) => setTimeout(r, 380))
    })
    expect(document.body.textContent).toContain('Ajuste o tamanho, o contraste e o movimento')
    expect(document.body.textContent).toContain('Alto contraste')
    expect(document.body.textContent).toContain('Reduzir movimento')
    const acceleration = Array.from(document.querySelectorAll('label'))
      .find((label) => label.textContent?.includes('Acelerar ao segurar uma direção'))
      ?.querySelector('input')
    await vi.waitFor(() => expect(acceleration?.disabled).toBe(false))
    expect(acceleration?.checked).toBe(false)
    await act(async () => {
      acceleration!.click()
    })
    expect(mocks.setNavAcceleration.mock.calls[0]?.[0]).toBe(true)
    await vi.waitFor(() => expect(acceleration?.checked).toBe(true))

    // Acessibilidade -> Perfil
    await act(async () => {
      findButton(/^Continuar$/i).click()
      await new Promise((r) => setTimeout(r, 380))
    })
    expect(document.body.textContent).toContain('Como podemos te chamar?')

    // Perfil -> Biblioteca: adicionar a pasta lista só ela e troca o "Pular
    // por agora" por "Continuar" sem esperar a varredura (segundo plano)
    await act(async () => {
      findButton(/^Continuar$/i).click()
      await new Promise((r) => setTimeout(r, 380))
    })
    expect(mocks.setProfile).toHaveBeenCalledWith('Edward', null, 'preset:1')
    expect(document.body.textContent).toContain('Onde estão seus jogos?')
    await act(async () => {
      await new Promise((r) => setTimeout(r, 40))
    })
    expect(findButton(/^Pular por agora$/)).toBeTruthy()
    await act(async () => {
      findButton(/Adicionar pasta$/).click()
      await new Promise((r) => setTimeout(r, 40))
    })
    expect(mocks.scanLibrary).toHaveBeenCalledWith('D:/ROMs', expect.any(Function))
    expect(document.body.textContent).toContain('D:/ROMs')
    expect(document.body.textContent).not.toContain('Pular por agora')

    // Biblioteca -> Núcleos: marcar o Snes9x e baixar ao continuar; o
    // instalado (FCEUmm) só informa
    await act(async () => {
      findButton(/^Continuar$/i).click()
      await new Promise((r) => setTimeout(r, 380))
    })
    expect(document.body.textContent).toContain('Escolha os núcleos')
    await act(async () => {
      await new Promise((r) => setTimeout(r, 40))
    })
    expect(document.body.textContent).toContain('Instalado')
    await act(async () => {
      findButton(/^Snes9x/).click()
    })
    expect(findButton(/^Snes9x/).getAttribute('aria-pressed')).toBe('true')
    await act(async () => {
      findButton(/^Baixar 1 e continuar$/).click()
      await new Promise((r) => setTimeout(r, 380))
    })
    expect(mocks.downloadCore).toHaveBeenCalledWith('snes9x_libretro')
    expect(mocks.downloadCore).toHaveBeenCalledTimes(1)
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

  it('sem rede, pula o passo de contas e vai direto para Tudo pronto', { timeout: 15_000 }, async () => {
    const online = vi.spyOn(window.navigator, 'onLine', 'get').mockReturnValue(false)
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <MemoryRouter initialEntries={['/onboarding']}>
              <Routes>
                <Route path="/onboarding" element={<Onboarding />} />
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
    // idioma -> acessibilidade -> perfil -> biblioteca -> núcleos
    for (let i = 0; i < 4; i++) {
      await act(async () => {
        await new Promise((r) => setTimeout(r, 40))
      })
      await act(async () => {
        findButton(/^(Continuar|Pular por agora)$/i).click()
        await new Promise((r) => setTimeout(r, 380))
      })
    }
    expect(document.body.textContent).toContain('Escolha os núcleos')
    await act(async () => {
      findButton(/Pular por agora/i).click()
      await new Promise((r) => setTimeout(r, 380))
    })
    expect(document.body.textContent).not.toContain('Conectar contas e lojas')
    expect(document.body.textContent).toContain('Bem-vindo, Edward!')
    online.mockRestore()
  })
})
