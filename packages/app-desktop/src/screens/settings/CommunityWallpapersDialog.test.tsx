// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import { NotificationBell } from '../../components/NotificationBell'
import { usePackUpdates } from '../../hooks/usePackUpdates'
import { useSettingsBadges } from '../../hooks/useSettingsBadges'
import * as tauri from '../../lib/tauri'
import { useNotificationStore } from '../../stores/useNotificationStore'
import { useToastStore } from '../../stores/useToastStore'
import { SettingsAppearance } from './SettingsAppearance'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(Element.prototype as { animate?: unknown }).animate = undefined

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    wallpaperUrl: vi.fn(() => Promise.resolve(null)),
    wallpaperPresetId: vi.fn(() => Promise.resolve(null)),
    setWallpaperPreset: vi.fn(() => Promise.resolve()),
    setWallpaperFile: vi.fn(() => Promise.resolve()),
    clearWallpaper: vi.fn(() => Promise.resolve()),
    activeCommunityWallpaper: vi.fn(() => Promise.resolve(null)),
    communityWallpapersList: vi.fn(),
    communityWallpaperDownload: vi.fn(),
    communityWallpaperApply: vi.fn(() => Promise.resolve()),
    communityWallpaperRemove: vi.fn(() => Promise.resolve()),
    communityWallpaperUpdates: vi.fn(() => Promise.resolve([])),
    communityWallpaperOpenAuthor: vi.fn(() => Promise.resolve()),
    readCommunityWallpaperPreview: vi.fn(() => Promise.resolve(new Uint8Array([1, 2, 3, 4]).buffer)),
    readCommunityWallpaperMedia: vi.fn(() => Promise.resolve(new Uint8Array([5, 6, 7, 8]).buffer)),
    bezelUpdates: vi.fn(() => Promise.resolve([])),
    shaderPackUpdate: vi.fn(() => Promise.resolve(false)),
    listPendingMatches: vi.fn(() => Promise.resolve([])),
    alvanistaCachedStatus: vi.fn(() =>
      Promise.resolve({
        connected: false,
        username: null,
        avatar_url: null,
        hero_url: null,
        bio: null,
        profile_url: null,
        offline: false,
        ended: false,
        card: null,
        fetched_at: null,
        connected_at: null,
        device_label: null,
        save_sync: null,
        scopes: [],
      }),
    ),
  }
})

const SAMPLE_ITEMS: tauri.CommunityWallpaper[] = [
  {
    id: 'neon-arcade',
    version: 2,
    mediaType: 'video',
    name: { 'pt-BR': 'Fliperama Neon', en: 'Neon Arcade', es: 'Arcade Neon' },
    description: {
      'pt-BR': 'Luzes de gabinete em movimento.',
      en: 'Moving cabinet lights.',
      es: 'Luces de cabina en movimiento.',
    },
    authorName: 'Kluis6',
    authorUrl: 'https://github.com/Kluis6',
    license: 'CC-BY-4.0',
    sizeBytes: 5 * 1024 * 1024,
    width: 1920,
    height: 1080,
    durationSecs: 20,
    previewUrl: null,
    mediaMime: 'video/webm',
    previewMime: 'image/webp',
    installedVersion: 1,
    updateAvailable: true,
    active: false,
    removedFromIndex: false,
  },
  {
    id: 'pixel-sunset',
    version: 1,
    mediaType: 'image',
    name: { 'pt-BR': 'Crepusculo Pixel', en: 'Pixel Sunset', es: 'Ocaso Pixel' },
    description: {
      'pt-BR': 'Arte estatica em 16 bits.',
      en: '16-bit static artwork.',
      es: 'Arte estatico en 16 bits.',
    },
    authorName: 'PixelArtist',
    authorUrl: null,
    license: 'CC0-1.0',
    sizeBytes: 2 * 1024 * 1024,
    width: 1920,
    height: 1080,
    durationSecs: null,
    previewUrl: 'https://raw.githubusercontent.com/Kluis6/reemu-community/main/pixel-sunset.webp',
    mediaMime: null,
    previewMime: null,
    installedVersion: null,
    updateAvailable: false,
    active: false,
    removedFromIndex: false,
  },
]

function BadgeProbe() {
  usePackUpdates()
  const badgeFor = useSettingsBadges()
  return (
    <div data-testid="appearance-badge">
      {badgeFor('/settings/aparencia')}:{badgeFor('/settings/aparencia/papel-de-parede')}
    </div>
  )
}

let host: HTMLDivElement
let unmount: (() => Promise<void>) | null = null

async function flush() {
  for (let i = 0; i < 6; i++) {
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10))
    })
  }
}

async function mountScreen(extra?: React.ReactNode) {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  await act(async () => {
    root.render(
      <QueryClientProvider client={qc}>
        <FluentProvider theme={webDarkTheme}>
          <MemoryRouter initialEntries={['/settings/aparencia/papel-de-parede']}>
            {extra}
            <SettingsAppearance section="papel-de-parede" />
          </MemoryRouter>
        </FluentProvider>
      </QueryClientProvider>,
    )
  })
  await flush()
  unmount = async () => {
    await act(async () => root.unmount())
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  useNotificationStore.setState({ items: [] })
  useToastStore.setState({ queue: [] })
})

afterEach(async () => {
  if (unmount) {
    await unmount()
    unmount = null
  }
  document.body.innerHTML = ''
  vi.useRealTimers()
})

describe('CommunityWallpapersDialog e SettingsAppearance', () => {
  it('mantem os 6 fundos embutidos e exibe estado amigavel antes do primeiro release (repoReady = false)', async () => {
    vi.mocked(tauri.communityWallpapersList).mockResolvedValue({
      items: [],
      activeId: null,
      repoReady: false,
    })

    await mountScreen()

    // Os 6 presets embutidos continuam presentes.
    const presetButtons = Array.from(host.querySelectorAll('button')).filter((b) =>
      b.getAttribute('aria-label')?.includes('papel de parede'),
    )
    expect(presetButtons.length).toBe(6)

    const openBtn = Array.from(host.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Galeria da comunidade'),
    )
    expect(openBtn).toBeTruthy()

    await act(async () => {
      openBtn!.click()
    })
    await flush()

    // Dialog renderizado num portal no document.body
    expect(document.body.textContent).toContain('Catálogo em preparação')
    const searchInput = document.body.querySelector('input[data-local-search]')
    expect(searchInput).not.toBeNull()
  })

  it('filtra por tipo, baixa, atualiza, aplica, remove e abre link validado do autor via Rust', async () => {
    let catalogState: tauri.CommunityWallpaper[] = structuredClone(SAMPLE_ITEMS)

    vi.mocked(tauri.communityWallpapersList).mockImplementation(async () => ({
      items: structuredClone(catalogState),
      activeId: catalogState.find((i) => i.active)?.id ?? null,
      repoReady: true,
    }))
    vi.mocked(tauri.communityWallpaperUpdates).mockResolvedValue(['neon-arcade'])

    vi.mocked(tauri.communityWallpaperDownload).mockImplementation(async (id: string) => {
      catalogState = catalogState.map((item) =>
        item.id === id
          ? {
              ...item,
              installedVersion: item.version,
              updateAvailable: false,
              mediaMime: item.mediaType === 'video' ? 'video/webm' : 'image/webp',
              previewMime: 'image/webp',
              previewUrl: null,
            }
          : item,
      )
      return catalogState.find((i) => i.id === id)!
    })

    vi.mocked(tauri.communityWallpaperApply).mockImplementation(async (id: string) => {
      catalogState = catalogState.map((item) => ({ ...item, active: item.id === id }))
    })

    vi.mocked(tauri.communityWallpaperRemove).mockImplementation(async (id: string) => {
      catalogState = catalogState.map((item) =>
        item.id === id ? { ...item, installedVersion: null, active: false, updateAvailable: false } : item,
      )
    })

    await mountScreen()

    // Botao "Galeria da comunidade" exibe o contador de atualizacoes (1)
    const openBtn = Array.from(host.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Galeria da comunidade'),
    )
    expect(openBtn?.textContent).toContain('1')

    await act(async () => {
      openBtn!.click()
    })
    await flush()

    // Primeiro item selecionado por padrao: Fliperama Neon (com atualizacao disponivel e link de autor)
    const detail = document.body.querySelector('[data-testid="community-detail-panel"]')!
    expect(detail.textContent).toContain('Fliperama Neon')
    expect(detail.textContent).toContain('CC BY 4.0')

    // Clicar em "Pagina do autor" chama o comando Rust (nunca window.open)
    const authorBtn = Array.from(detail.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Página do autor'),
    )!
    await act(async () => {
      authorBtn.click()
    })
    expect(tauri.communityWallpaperOpenAuthor).toHaveBeenCalledWith('neon-arcade')

    // Clicar em "Atualizar" baixa a versao 2
    const updateBtn = Array.from(detail.querySelectorAll('button')).find(
      (b) => b.textContent?.trim() === 'Atualizar',
    )!
    await act(async () => {
      updateBtn.click()
    })
    await flush()
    expect(tauri.communityWallpaperDownload).toHaveBeenCalledWith('neon-arcade')

    // Seleciona o segundo cartao (Crepusculo Pixel, CC0, ainda nao baixado)
    const pixelCard = document.body.querySelector<HTMLButtonElement>(
      '[data-testid="community-card-pixel-sunset"]',
    )!
    await act(async () => {
      pixelCard.click()
    })
    await flush()
    expect(detail.textContent).toContain('Crepusculo Pixel')
    expect(detail.textContent).toContain('CC0')

    // Baixar e depois Aplicar
    const downloadBtn = Array.from(detail.querySelectorAll('button')).find(
      (b) => b.textContent?.trim() === 'Baixar',
    )!
    await act(async () => {
      downloadBtn.click()
    })
    await flush()
    expect(tauri.communityWallpaperDownload).toHaveBeenCalledWith('pixel-sunset')

    const applyBtn = Array.from(detail.querySelectorAll('button')).find(
      (b) => b.textContent?.trim() === 'Aplicar',
    )!
    await act(async () => {
      applyBtn.click()
    })
    await flush()
    expect(tauri.communityWallpaperApply).toHaveBeenCalledWith('pixel-sunset')
    expect(document.body.querySelector('[data-testid="community-in-use"]')).not.toBeNull()

    // Filtrar apenas Fundos animados (1)
    const videosFilterBtn = Array.from(document.body.querySelectorAll('button')).find((b) =>
      b.textContent?.includes('Fundos animados (1)'),
    )!
    await act(async () => {
      videosFilterBtn.click()
    })
    await flush()
    expect(document.body.querySelector('[data-testid="community-card-pixel-sunset"]')).toBeNull()
    expect(document.body.querySelector('[data-testid="community-card-neon-arcade"]')).not.toBeNull()

    // Remover o fundo instalado
    const removeBtn = Array.from(detail.querySelectorAll('button')).find(
      (b) => b.textContent?.trim() === 'Remover',
    )!
    await act(async () => {
      removeBtn.click()
    })
    await flush()
    expect(tauri.communityWallpaperRemove).toHaveBeenCalledWith('neon-arcade')
  })

  it('acende o sino e o contador de Configuracoes > Aparencia quando ha atualizacao', async () => {
    vi.useFakeTimers()
    vi.mocked(tauri.communityWallpaperUpdates).mockResolvedValue(['neon-arcade', 'crt-wave'])

    host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    await act(async () => {
      root.render(
        <QueryClientProvider client={qc}>
          <FluentProvider theme={webDarkTheme}>
            <MemoryRouter>
              <NotificationBell />
              <BadgeProbe />
            </MemoryRouter>
          </FluentProvider>
        </QueryClientProvider>,
      )
    })

    await act(async () => {
      vi.advanceTimersByTime(26_000)
    })
    for (let i = 0; i < 6; i++) {
      await act(async () => {
        await Promise.resolve()
        vi.advanceTimersByTime(20)
      })
    }

    const notice = useNotificationStore
      .getState()
      .items.find((n) => n.id === 'community-wallpaper-updates')
    expect(notice?.kind).toBe('notice')
    if (notice?.kind === 'notice') {
      expect(notice.count).toBe(2)
      expect(notice.route).toBe('/settings/aparencia/papel-de-parede')
    }
    expect(host.querySelector('[data-testid="appearance-badge"]')?.textContent).toBe('2:2')

    unmount = async () => {
      await act(async () => root.unmount())
    }
  })
})
