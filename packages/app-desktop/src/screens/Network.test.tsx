// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from '../i18n'
import { ALVANISTA_CACHED_KEY } from '../hooks/useEffectiveProfile'
import type { AlvanistaCard, AlvanistaProfileCheckin, AlvanistaStatus, PartnerFriend, RomEntry } from '../lib/tauri'
import { ContactProfile } from './ContactProfile'
import { Network } from './Network'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const tauriMocks = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn<() => Promise<AlvanistaStatus>>(),
  alvanistaConnect: vi.fn<(...args: unknown[]) => Promise<AlvanistaStatus>>(),
  alvanistaCancel: vi.fn<() => Promise<void>>(),
  alvanistaFriends: vi.fn<() => Promise<PartnerFriend[]>>(),
  alvanistaOpenUser: vi.fn<(u: string) => Promise<void>>(),
  alvanistaOpenGame: vi.fn<(id: string) => Promise<void>>(),
  alvanistaContactProfile: vi.fn<(u: string) => Promise<AlvanistaCard | null>>(),
  alvanistaContactCheckins: vi.fn<(authorId: string, page: number) => Promise<{ items: AlvanistaProfileCheckin[]; nextPage: number | null }>>(),
  listRoms: vi.fn<() => Promise<RomEntry[]>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    ...tauriMocks,
  }
})

function makeStatus(scopes: string[]): AlvanistaStatus {
  return {
    connected: true,
    username: 'toy',
    avatar_url: null,
    hero_url: null,
    bio: null,
    profile_url: 'https://www.alvanista.com/users/toy',
    offline: false,
    ended: false,
    card: null,
    fetched_at: 1700000000,
    connected_at: 1700000000,
    device_label: 'ReEmu (Windows)',
    save_sync: true,
    scopes,
  }
}

async function flush() {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 20))
  })
}

async function waitForView(assertion: () => void) {
  await vi.waitFor(async () => {
    await flush()
    assertion()
  })
}

describe('Network screen', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    tauriMocks.alvanistaCachedStatus.mockResolvedValue(makeStatus(['profile:read', 'friends:read']))
    window.localStorage.removeItem('reemu.network.showOnline')
    tauriMocks.alvanistaOpenUser.mockResolvedValue()
    tauriMocks.alvanistaOpenGame.mockResolvedValue()
    tauriMocks.alvanistaContactProfile.mockResolvedValue(null)
    tauriMocks.alvanistaContactCheckins.mockResolvedValue({ items: [], nextPage: null })
    tauriMocks.listRoms.mockResolvedValue([])
  })

  it('keeps online presence hidden by default until the user turns the toggle on', async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    qc.setQueryData(ALVANISTA_CACHED_KEY, makeStatus(['profile:read', 'friends:read']))
    tauriMocks.alvanistaFriends.mockResolvedValue([
      {
        id: 'alva_kluis',
        username: 'kluis',
        avatarUrl: null,
        profileUrl: 'https://www.alvanista.com/users/kluis',
        online: true,
        playingNow: {
          gameId: null,
          title: 'Chrono Trigger',
          platform: 'SNES',
          customMessage: null,
        },
      },
    ])

    const host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <QueryClientProvider client={qc}>
          <FluentProvider theme={webDarkTheme}>
            <MemoryRouter>
              <Network />
            </MemoryRouter>
          </FluentProvider>
        </QueryClientProvider>,
      )
    })
    await waitForView(() => expect(host.textContent).toContain('kluis'))
    expect(host.textContent).not.toContain('Chrono Trigger')

    const toggle = host.querySelector('input[type="checkbox"]') as HTMLInputElement
    expect(toggle).toBeTruthy()
    await act(async () => {
      toggle.click()
    })
    await flush()

    expect(host.textContent).toContain('Chrono Trigger')

    await act(async () => root.unmount())
    host.remove()
  })

  it('opens the contact inside ReEmu from the network directory', async () => {
    window.localStorage.setItem('reemu.network.showOnline', '1')
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    qc.setQueryData(ALVANISTA_CACHED_KEY, makeStatus(['profile:read', 'friends:read']))

    const manyFriends: PartnerFriend[] = Array.from({ length: 40 }, (_, i) => ({
      id: `alva_gamer_${i}`,
      username: `gamer_${String(i).padStart(2, '0')}`,
      avatarUrl: null,
      profileUrl: `https://www.alvanista.com/users/gamer_${String(i).padStart(2, '0')}`,
      online: i < 2,
      playingNow:
        i === 0
          ? {
              gameId: null,
              title: 'Final Fantasy VI',
              platform: 'SNES',
              customMessage: null,
            }
          : null,
    }))
    tauriMocks.alvanistaFriends.mockResolvedValue(manyFriends)

    const host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <QueryClientProvider client={qc}>
          <FluentProvider theme={webDarkTheme}>
            <MemoryRouter initialEntries={['/rede']}>
              <Routes>
                <Route path="/rede" element={<Network />} />
                <Route path="/rede/:contactId" element={<ContactProfile />} />
              </Routes>
            </MemoryRouter>
          </FluentProvider>
        </QueryClientProvider>,
      )
    })
    await waitForView(() => expect(host.querySelector('[data-testid="gamer-card-gamer_00"]')).toBeTruthy())
    expect(host.querySelector('h2')).toBeNull()
    // Local search input marked for (Y) Buscar
    expect(host.querySelector('input[data-local-search]')).toBeTruthy()
    // Pagination renders when > 36 Gamers
    expect(host.querySelector('[data-testid="network-pagination"]')).toBeTruthy()

    const active = [...host.querySelectorAll<HTMLButtonElement>('header button')].find(
      (button) => button.textContent === i18n.t('network.scopeOnline', { count: 2 }),
    )!
    await act(async () => active.click())
    expect(active.getAttribute('aria-pressed')).toBe('true')
    expect([...host.querySelectorAll('[data-testid^="gamer-card-"]')].map((card) => card.getAttribute('data-testid')))
      .toEqual(['gamer-card-gamer_00', 'gamer-card-gamer_01'])

    // The whole card opens the internal route.
    const cardBtn = host.querySelector(
      'button[data-testid="gamer-card-gamer_00"]',
    ) as HTMLButtonElement
    expect(cardBtn).toBeTruthy()
    await act(async () => {
      cardBtn.click()
    })
    await waitForView(() => expect(host.querySelector('[data-testid="profile-hero"] h1')?.textContent).toBe('gamer_00'))
    expect(host.textContent).toContain('Final Fantasy VI')
    expect(tauriMocks.alvanistaOpenUser).not.toHaveBeenCalled()

    const viewOnAlvanista = [...host.querySelectorAll('button')].find(
      (button) => button.textContent === i18n.t('profilePage.viewOnAlvanista'),
    )
    expect(viewOnAlvanista).toBeTruthy()
    await act(async () => viewOnAlvanista?.click())
    expect(tauriMocks.alvanistaOpenUser).toHaveBeenCalledWith('gamer_00')

    await act(async () => root.unmount())
    host.remove()
  })

  it('loads a contact URL directly, hides presence by default, and requires consent', async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    tauriMocks.alvanistaFriends.mockResolvedValue([{
      id: 'contact-1',
      username: 'player',
      avatarUrl: null,
      profileUrl: 'https://www.alvanista.com/users/player',
      online: true,
      playingNow: { gameId: null, title: 'Chrono Trigger', platform: 'SNES', customMessage: null },
    }])

    const host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <QueryClientProvider client={qc}>
          <FluentProvider theme={webDarkTheme}>
            <MemoryRouter initialEntries={['/rede/contact-1']}>
              <Routes>
                <Route path="/rede/:contactId" element={<ContactProfile />} />
              </Routes>
            </MemoryRouter>
          </FluentProvider>
        </QueryClientProvider>,
      )
    })
    await waitForView(() => expect(host.querySelector('[data-testid="profile-hero"] h1')?.textContent).toBe('player'))
    expect(host.textContent).not.toContain(i18n.t('network.contactActivityTitle'))
    expect(host.textContent).not.toContain('Chrono Trigger')
    expect(tauriMocks.alvanistaOpenUser).not.toHaveBeenCalled()

    await act(async () => {
      qc.setQueryData(ALVANISTA_CACHED_KEY, makeStatus(['profile:read']))
    })
    await waitForView(() => {
      expect(host.querySelector('[data-testid="profile-hero"]')).toBeNull()
      expect(host.textContent).toContain(i18n.t('network.consentHint'))
    })

    await act(async () => root.unmount())
    host.remove()
  })

  it('polls friends every 60s only when showOnline is enabled and the window is focused in foreground', async () => {
    vi.useFakeTimers()
    const hasFocusSpy = vi.spyOn(document, 'hasFocus').mockReturnValue(true)
    const visibilitySpy = vi
      .spyOn(document, 'visibilityState', 'get')
      .mockReturnValue('visible')

    try {
      const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
      qc.setQueryData(ALVANISTA_CACHED_KEY, makeStatus(['profile:read', 'friends:read']))
      tauriMocks.alvanistaFriends.mockResolvedValue([
        {
          id: 'alva_kluis',
          username: 'kluis',
          avatarUrl: null,
          profileUrl: 'https://www.alvanista.com/users/kluis',
          online: true,
          playingNow: {
            gameId: null,
            title: 'Chrono Trigger',
            platform: 'SNES',
            customMessage: null,
          },
        },
      ])

      const host = document.createElement('div')
      document.body.appendChild(host)
      const root = createRoot(host)
      await act(async () => {
        root.render(
          <QueryClientProvider client={qc}>
            <FluentProvider theme={webDarkTheme}>
              <MemoryRouter>
                <Network />
              </MemoryRouter>
            </FluentProvider>
          </QueryClientProvider>,
        )
      })
      await act(async () => {
        await vi.advanceTimersByTimeAsync(50)
      })
      expect(tauriMocks.alvanistaFriends).toHaveBeenCalledTimes(1)

      // Com showOnline desligado, nao faz polling periodico.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(120_000)
      })
      expect(tauriMocks.alvanistaFriends).toHaveBeenCalledTimes(1)

      // Liga showOnline em primeiro plano: atualiza a cada 60s.
      const toggle = host.querySelector('input[type="checkbox"]') as HTMLInputElement
      await act(async () => {
        toggle.click()
        await vi.advanceTimersByTimeAsync(50)
      })
      await act(async () => {
        await vi.advanceTimersByTimeAsync(60_000)
      })
      expect(tauriMocks.alvanistaFriends).toHaveBeenCalledTimes(2)

      // Perde o foco / vai para segundo plano: zero requisicoes em background.
      hasFocusSpy.mockReturnValue(false)
      visibilitySpy.mockReturnValue('hidden')
      await act(async () => {
        window.dispatchEvent(new Event('blur'))
        document.dispatchEvent(new Event('visibilitychange'))
        await vi.advanceTimersByTimeAsync(50)
      })
      await act(async () => {
        await vi.advanceTimersByTimeAsync(180_000)
      })
      expect(tauriMocks.alvanistaFriends).toHaveBeenCalledTimes(2)

      await act(async () => root.unmount())
      host.remove()
    } finally {
      hasFocusSpy.mockRestore()
      visibilitySpy.mockRestore()
      vi.useRealTimers()
    }
  })

  it('starts a 1:1 message thread from Minha Rede and renders contact card, common games, and check-ins', async () => {
    const sharedUuid = '020b5499-ccb5-48d6-b5c7-eb7fff60c502'
    const remoteOnlyUuid = '99999999-1111-2222-3333-444444444444'
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    qc.setQueryData(ALVANISTA_CACHED_KEY, makeStatus(['profile:read', 'friends:read', 'chat']))
    tauriMocks.alvanistaFriends.mockResolvedValue([
      {
        id: 'alva_romulo',
        username: 'romulo',
        avatarUrl: null,
        profileUrl: 'https://www.alvanista.com/users/romulo',
        online: false,
        playingNow: null,
      },
    ])
    tauriMocks.alvanistaContactProfile.mockResolvedValue({
      state: 'public',
      member_since: 2014,
      identity: {
        bio: 'Colecionador de SNES',
        level: 24,
      },
      proofs: {
        collection: { games: 87 },
        trophies: { count: 140, networks: ['retroachievements'] },
      },
      ledger: { finished: 31, hours: 420 },
      badges: {
        count: 1,
        recent: [{ name: 'Pioneiro', icon_url: 'https://cdn.alvanista.com/b.png' }],
      },
      platforms: [{ label: 'SNES', count: 40 }],
    })
    tauriMocks.alvanistaContactCheckins.mockResolvedValue({
      items: [
        {
          id: 'ck-1',
          gameId: sharedUuid,
          title: 'Super Mario Kart',
          coverUrl: null,
          status: 'finished',
          createdAt: '2026-12-10T10:00:00Z',
        },
        {
          id: 'ck-2',
          gameId: remoteOnlyUuid,
          title: 'Chrono Trigger',
          coverUrl: null,
          status: 'playing',
          createdAt: '2026-12-09T10:00:00Z',
        },
      ],
      nextPage: null,
    })
    tauriMocks.listRoms.mockResolvedValue([
      {
        id: 'rom-smk',
        title: 'Super Mario Kart (USA)',
        filePath: '/roms/smk.sfc',
        systemId: 'snes',
        crc32: '1',
        md5: '2',
        addedAt: 1,
        lastPlayedAt: null,
        playTimeSeconds: 0,
        isFavorite: false,
        boxart: null,
        gameUuid: sharedUuid,
        catalogStatus: 'found',
      } as unknown as RomEntry,
    ])

    const host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <QueryClientProvider client={qc}>
          <FluentProvider theme={webDarkTheme}>
            <MemoryRouter initialEntries={['/rede']}>
              <Routes>
                <Route path="/rede" element={<Network />} />
                <Route path="/rede/:contactId" element={<ContactProfile />} />
                <Route path="/mensagens" element={<div data-testid="messages-dest">chat-open</div>} />
                <Route path="/rom/:romId" element={<div data-testid="rom-dest">rom-open</div>} />
              </Routes>
            </MemoryRouter>
          </FluentProvider>
        </QueryClientProvider>,
      )
    })

    await waitForView(() =>
      expect(host.querySelector('[data-testid="gamer-message-romulo"]')).toBeTruthy(),
    )

    // Abre o perfil completo do contato primeiro
    await act(async () => {
      ;(host.querySelector('[data-testid="gamer-card-romulo"]') as HTMLButtonElement).click()
    })
    await waitForView(() => {
      expect(host.textContent).toContain('Colecionador de SNES')
      expect(host.querySelector('[data-testid="contact-alvanista-stats"]')).toBeTruthy()
      expect(host.querySelector('[data-testid="contact-common-games"]')).toBeTruthy()
      expect(host.querySelector('[data-testid="contact-alvanista-finished"]')).toBeTruthy()
      expect(host.querySelector('[data-testid="contact-alvanista-checkins"]')).toBeTruthy()
    })
    expect(host.textContent).toContain('Chrono Trigger')

    // Clica em Enviar mensagem direto do perfil do contato
    const msgBtn = host.querySelector('[data-testid="contact-message-button"]') as HTMLButtonElement
    expect(msgBtn).toBeTruthy()
    await act(async () => {
      msgBtn.click()
    })
    await waitForView(() => expect(host.querySelector('[data-testid="messages-dest"]')).toBeTruthy())

    await act(async () => root.unmount())
    host.remove()
  })
})

describe('Network tabs', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    tauriMocks.alvanistaCachedStatus.mockResolvedValue(makeStatus(['profile:read', 'friends:read']))
    tauriMocks.alvanistaFriends.mockResolvedValue([])
    tauriMocks.alvanistaConnect.mockReturnValue(new Promise(() => {}))
    tauriMocks.alvanistaCancel.mockResolvedValue()
    tauriMocks.listRoms.mockResolvedValue([])
  })

  async function mountAt(entry: string) {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    qc.setQueryData(ALVANISTA_CACHED_KEY, makeStatus(['profile:read', 'friends:read']))
    const where: string[] = []
    function Where() {
      const loc = useLocation()
      where.push(`${loc.pathname}${loc.search}`)
      return null
    }
    const host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <QueryClientProvider client={qc}>
          <FluentProvider theme={webDarkTheme}>
            <MemoryRouter initialEntries={[entry]}>
              <Where />
              <Routes>
                <Route path="/rede" element={<Network />} />
              </Routes>
            </MemoryRouter>
          </FluentProvider>
        </QueryClientProvider>,
      )
    })
    const done = async () => {
      await act(async () => root.unmount())
      host.remove()
    }
    return { host, where, done }
  }

  const tab = (host: HTMLElement, label: string) =>
    [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find((b) =>
      b.textContent?.startsWith(label),
    )

  it('starts on Gamers and moves to ?aba=partidas on the Partidas tab', async () => {
    const { host, where, done } = await mountAt('/rede')
    await waitForView(() => expect(tab(host, i18n.t('network.tabs.gamers'))).toBeTruthy())
    expect(tab(host, i18n.t('network.tabs.gamers'))?.getAttribute('aria-selected')).toBe('true')
    await act(async () => tab(host, i18n.t('network.tabs.parties'))?.click())
    await waitForView(() => expect(where.at(-1)).toBe('/rede?aba=partidas'))
    expect(tab(host, i18n.t('network.tabs.parties'))?.getAttribute('aria-selected')).toBe('true')
    await done()
  })

  it('the Partidas tab asks for the netplay scopes, not only friends:read', async () => {
    const { host, done } = await mountAt('/rede?aba=partidas')
    await waitForView(() => expect(host.textContent).toContain(i18n.t('parties.connect.consentHint')))
    expect(host.textContent).not.toContain(i18n.t('network.consentHint'))
    const connect = [...host.querySelectorAll('button')].find(
      (b) => b.textContent === i18n.t('parties.connect.connectButton'),
    )!
    await act(async () => connect.click())
    expect(tauriMocks.alvanistaConnect).toHaveBeenCalledWith(
      expect.any(String),
      false,
      ['netplay', 'friends:read'],
    )
    await done()
  })
})
