// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type { AlvanistaStatus, PartnerRankingsPage } from '../lib/tauri'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(Element.prototype as { animate?: unknown }).animate = undefined

const api = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn<() => Promise<AlvanistaStatus>>(),
  alvanistaRankingsEnabled: vi.fn<() => Promise<boolean>>(),
  alvanistaSetRankingsEnabled: vi.fn<(enabled: boolean) => Promise<boolean>>(),
  alvanistaRankings: vi.fn<
    (args: {
      scope: string
      window: string
      platform?: string | null
      page?: number
      perPage?: number
    }) => Promise<PartnerRankingsPage>
  >(),
  alvanistaOpenSite: vi.fn<(page: string) => Promise<void>>(),
  alvanistaOpenUser: vi.fn<(username: string) => Promise<void>>(),
  alvanistaConnect: vi.fn(),
  alvanistaCancel: vi.fn(),
  onAlvanistaRankingsPrefs: vi.fn<() => Promise<() => void>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    ...api,
  }
})

import { Rankings } from './Rankings'

const CONNECTED_STATUS: AlvanistaStatus = {
  connected: true,
  username: 'toymak3r',
  avatar_url: null,
  hero_url: null,
  bio: null,
  profile_url: 'https://www.alvanista.com/users/toymak3r',
  offline: false,
  ended: false,
  card: {
    identity: { level: 14 },
    competitive: { participate_rankings: true, show_achievements: true },
  },
  fetched_at: 1_700_000_000,
  connected_at: 1_700_000_000,
  device_label: 'PC',
  save_sync: true,
  scopes: ['profile:read'],
}

const SAMPLE_PAGE: PartnerRankingsPage = {
  scope: 'global',
  window: 'alltime',
  platform: null,
  page: 1,
  perPage: 50,
  hasMore: false,
  yourPosition: {
    rank: 2,
    rankApproximate: false,
    score: 9800,
    level: 14,
  },
  entries: [
    {
      rank: 1,
      id: 'alva_champ',
      username: 'champ',
      avatarUrl: null,
      profileUrl: 'https://www.alvanista.com/users/champ',
      level: 20,
      score: 15400,
    },
    {
      rank: 2,
      id: 'alva_toy',
      username: 'toymak3r',
      avatarUrl: null,
      profileUrl: 'https://www.alvanista.com/users/toymak3r',
      level: 14,
      score: 9800,
    },
  ],
}

let host: HTMLDivElement
let unmount: () => Promise<void>

async function settle() {
  for (let i = 0; i < 6; i++) {
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0))
    })
  }
}

async function mount(initialEntry = '/rankings') {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  await act(async () => {
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <QueryClientProvider client={qc}>
          <MemoryRouter initialEntries={[initialEntry]}>
            <Routes>
              <Route path="/rankings" element={<Rankings />} />
              <Route path="/perfil" element={<div>meu perfil</div>} />
              <Route path="/settings/perfil" element={<div>ajustes perfil</div>} />
            </Routes>
          </MemoryRouter>
        </QueryClientProvider>
      </FluentProvider>,
    )
  })
  await settle()
  unmount = async () => {
    await act(async () => root.unmount())
    host.remove()
  }
}

const buttonByText = (label: string) =>
  [...host.querySelectorAll('button')].find((b) => b.textContent?.includes(label))

describe('Rankings screen', () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset())
    api.alvanistaCachedStatus.mockResolvedValue(CONNECTED_STATUS)
    api.alvanistaRankingsEnabled.mockResolvedValue(true)
    api.alvanistaSetRankingsEnabled.mockImplementation(async (on) => on)
    api.alvanistaRankings.mockResolvedValue(SAMPLE_PAGE)
    api.alvanistaOpenSite.mockResolvedValue(undefined)
    api.alvanistaOpenUser.mockResolvedValue(undefined)
    api.onAlvanistaRankingsPrefs.mockResolvedValue(() => {})
  })

  afterEach(async () => {
    if (unmount) await unmount()
  })

  it('blocks rankings when participate_rankings is disabled on Alvanista profile', async () => {
    api.alvanistaCachedStatus.mockResolvedValue({
      ...CONNECTED_STATUS,
      card: {
        competitive: { participate_rankings: false, show_achievements: true },
      },
    })
    await mount()
    expect(api.alvanistaRankings).not.toHaveBeenCalled()
    expect(host.textContent).toContain('Competitividade desligada no perfil')
    await act(async () => {
      buttonByText('Gerenciar Competitividade no Alvanista')!.click()
    })
    expect(api.alvanistaOpenSite).toHaveBeenCalledWith('privacy')
  })

  it('allows re-enabling rankings locally when hidden in ReEmu', async () => {
    api.alvanistaRankingsEnabled.mockResolvedValue(false)
    await mount()
    expect(api.alvanistaRankings).not.toHaveBeenCalled()
    expect(host.textContent).toContain('Rankings ocultos no ReEmu')
    await act(async () => {
      buttonByText('Ativar rankings neste aparelho')!.click()
    })
    await settle()
    expect(api.alvanistaSetRankingsEnabled).toHaveBeenCalledWith(true)
    expect(api.alvanistaRankings).toHaveBeenCalled()
  })

  it('renders Global XP ranking, filters by network/window, and opens user profile', async () => {
    await mount()
    const list = host.querySelector('ol[data-testid="rankings-entries"]')
    expect(host.querySelector('h1')?.textContent).toBe('Rankings')
    expect(list?.querySelectorAll('li')).toHaveLength(2)
    expect(list?.parentElement?.previousElementSibling?.querySelector('input')).toBeTruthy()
    expect(host.textContent).toContain('#2')
    expect(host.textContent).toContain('champ')
    expect(host.textContent).toContain('toymak3r')
    expect(host.textContent).toContain('Você')

    await act(async () => {
      buttonByText('RetroAchievements')!.click()
    })
    await settle()
    expect(api.alvanistaRankings).toHaveBeenLastCalledWith(
      expect.objectContaining({
        scope: 'platform',
        platform: 'retroachievements',
        window: 'alltime',
      }),
    )

    await act(async () => {
      buttonByText('Mensal (30d)')!.click()
    })
    await settle()
    expect(api.alvanistaRankings).toHaveBeenLastCalledWith(
      expect.objectContaining({
        scope: 'platform',
        platform: 'retroachievements',
        window: 'monthly',
      }),
    )

    const champCard = [...host.querySelectorAll('button')].find((b) =>
      b.getAttribute('aria-label')?.includes('champ'),
    )!
    await act(async () => {
      champCard.click()
    })
    expect(api.alvanistaOpenUser).toHaveBeenCalledWith('champ')
  })

  it('prompts incremental friends:read consent when Friends scope lacks scope', async () => {
    api.alvanistaRankings.mockRejectedValue('needs_consent')
    await mount('/rankings?scope=friends')
    expect(host.textContent).toContain('Autorize a leitura da sua rede')
    expect(buttonByText('Conectar minha rede')).toBeTruthy()
  })
})
