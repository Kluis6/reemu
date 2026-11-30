// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from '../i18n'
import { ALVANISTA_CACHED_KEY } from '../hooks/useEffectiveProfile'
import type { AlvanistaStatus, PartnerFriend } from '../lib/tauri'
import { ContactProfile } from './ContactProfile'
import { Network } from './Network'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const tauriMocks = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn<() => Promise<AlvanistaStatus>>(),
  alvanistaConnect: vi.fn<(...args: unknown[]) => Promise<AlvanistaStatus>>(),
  alvanistaCancel: vi.fn<() => Promise<void>>(),
  alvanistaFriends: vi.fn<() => Promise<PartnerFriend[]>>(),
  alvanistaOpenUser: vi.fn<(u: string) => Promise<void>>(),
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
      online: i === 0,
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
    // Spotlight section highlights online friend
    await waitForView(() => expect(host.querySelector('[data-testid="network-spotlight"]')).toBeTruthy())
    // Local search input marked for (Y) Buscar
    expect(host.querySelector('input[data-local-search]')).toBeTruthy()
    // Pagination renders when > 36 Gamers
    expect(host.querySelector('[data-testid="network-pagination"]')).toBeTruthy()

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

  it('loads a contact URL directly and respects the presence setting from the drawer', async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const onClose = vi.fn()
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
              <Network drawer={{ search: '', onClose }} />
            </MemoryRouter>
          </FluentProvider>
        </QueryClientProvider>,
      )
    })
    await waitForView(() => {
      expect(host.querySelector('[data-testid="profile-hero"] h1')?.textContent).toBe('player')
      expect(host.querySelector('input[type="checkbox"]')).toBeTruthy()
    })
    const activityTitle = i18n.t('network.contactActivityTitle')
    expect(host.textContent).not.toContain(activityTitle)
    const toggle = host.querySelector<HTMLInputElement>('input[type="checkbox"]')
    await act(async () => toggle?.click())
    expect([...host.querySelectorAll('section h2')].find((heading) => heading.textContent === activityTitle)
      ?.closest('section')?.textContent).toContain('Chrono Trigger')
    await act(async () => toggle?.click())
    expect(host.textContent).not.toContain(activityTitle)

    const card = host.querySelector<HTMLButtonElement>('[data-testid="gamer-card-player"]')
    expect(card).toBeTruthy()
    await act(async () => card?.click())
    expect(onClose).toHaveBeenCalledWith(false)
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
})
