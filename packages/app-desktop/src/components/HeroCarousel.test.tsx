// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type { AlvanistaHomeItem, AlvanistaStatus, RomEntry } from '../lib/tauri'
import { party as partyFixture } from '../screens/parties/partyFixtures'
import {
  HeroCarousel,
  isHeroPlayingNowFresh,
  type HeroAlvanistaProps,
  type HeroPartyProps,
} from './HeroCarousel'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const NOW = 1_760_000_000

const GAME_1: RomEntry = {
  id: 'rom-1',
  title: 'Chrono Trigger',
  systemId: 'snes',
  filePath: '/roms/ct.sfc',
  addedAt: NOW - 100,
  lastPlayedAt: NOW - 50,
  playTimeSecs: 3600,
  isFavorite: true,
  boxart: 'https://cdn.example/ct.jpg',
}

const DISCONNECTED_STATUS: AlvanistaStatus = {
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
}

const NEWS: AlvanistaHomeItem[] = [
  {
    id: 'art-1',
    kind: 'article',
    title: 'Os classicos de 16 bits',
    summary: 'Um passeio pela geracao dourada dos RPGs.',
    imageUrl: 'https://cdn.alvanista.com/art-1.jpg',
  },
  {
    id: 'rev-1',
    kind: 'review',
    title: 'Analise: Super Metroid',
    summary: 'Design de mapa e atmosfera inigualaveis.',
    imageUrl: 'https://cdn.alvanista.com/rev-1.jpg',
  },
  {
    id: 'art-extra',
    kind: 'article',
    title: 'Terceiro artigo excedente',
    summary: 'Nao deve aparecer por causa do limite de 2.',
    imageUrl: 'https://cdn.alvanista.com/art-3.jpg',
  },
]

let host: HTMLDivElement | null = null
let cleanupRoot: (() => Promise<void>) | null = null

async function renderHero({
  items = [GAME_1],
  onOpen = vi.fn(),
  alvanista,
  party,
}: {
  items?: readonly RomEntry[]
  onOpen?: (id: string) => void
  alvanista?: HeroAlvanistaProps
  party?: HeroPartyProps
}) {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () => {
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <HeroCarousel items={items} onOpen={onOpen} alvanista={alvanista} party={party} />
      </FluentProvider>,
    )
  })
  cleanupRoot = () => act(async () => root.unmount())
  return { onOpen }
}

afterEach(async () => {
  if (cleanupRoot) await cleanupRoot()
  cleanupRoot = null
  host?.remove()
  host = null
})

describe('HeroCarousel with Alvanista highlights', () => {
  it('shows only library game slides when highlights are disabled', async () => {
    await renderHero({
      alvanista: {
        enabled: false,
        status: DISCONNECTED_STATUS,
        news: NEWS,
        nowSecs: NOW,
      },
    })
    const slideButtons = host!.querySelectorAll('button[data-slide-kind]')
    expect(slideButtons).toHaveLength(1)
    expect(host!.textContent).toContain('Chrono Trigger')
    expect(host!.textContent).not.toContain('Entrar com Alvanista')
    expect(host!.textContent).not.toContain('Os classicos de 16 bits')
  })

  it('disconnected: renders invite slide plus at most 2 curated news slides and triggers callbacks', async () => {
    const onConnectClick = vi.fn()
    const onOpenNews = vi.fn()
    await renderHero({
      alvanista: {
        enabled: true,
        status: DISCONNECTED_STATUS,
        news: NEWS,
        nowSecs: NOW,
        onConnectClick,
        onOpenNews,
      },
    })

    const slideButtons = [...host!.querySelectorAll<HTMLButtonElement>('button[data-slide-kind]')]
    // 1 jogo + 1 convite + 2 novidades (o 3º é descartado) = 4 slides
    expect(slideButtons).toHaveLength(4)
    expect(host!.textContent).toContain('Entrar com Alvanista')
    expect(host!.textContent).toContain('Artigo no Alvanista')
    expect(host!.textContent).toContain('Review no Alvanista')
    expect(host!.textContent).not.toContain('Terceiro artigo excedente')

    await act(async () => slideButtons[1].click())
    expect(onConnectClick).toHaveBeenCalledTimes(1)

    await act(async () => slideButtons[2].click())
    expect(onOpenNews).toHaveBeenCalledWith('art-1')

    await act(async () => slideButtons[3].click())
    expect(onOpenNews).toHaveBeenCalledWith('rev-1')
  })

  it('connected with fresh playing_now (<= 30 min): shows Jogando agora slide and navigates to profile', async () => {
    const onProfileClick = vi.fn()
    await renderHero({
      alvanista: {
        enabled: true,
        nowSecs: NOW,
        status: {
          ...DISCONNECTED_STATUS,
          connected: true,
          username: 'kluis',
          fetched_at: NOW - 600,
          card: {
            playing_now: {
              title: 'Castlevania: Symphony of the Night',
              cover_url: 'https://cdn.alvanista.com/sotn.jpg',
            },
            badges: {
              count: 3,
              recent: [{ name: 'Pioneiro', icon_url: 'https://cdn.alvanista.com/b1.png' }],
            },
          },
        },
        onProfileClick,
      },
    })

    const slideButtons = [...host!.querySelectorAll<HTMLButtonElement>('button[data-slide-kind]')]
    expect(slideButtons).toHaveLength(2)
    expect(host!.textContent).toContain('Jogando agora')
    expect(host!.textContent).toContain('Castlevania: Symphony of the Night')
    expect(host!.querySelector('img[src="https://cdn.alvanista.com/sotn.jpg"]')).toBeTruthy()

    await act(async () => slideButtons[1].click())
    expect(onProfileClick).toHaveBeenCalledTimes(1)
  })

  it('connected with stale playing_now (> 30 min): falls back to recent badge slide', async () => {
    const onProfileClick = vi.fn()
    await renderHero({
      alvanista: {
        enabled: true,
        nowSecs: NOW,
        status: {
          ...DISCONNECTED_STATUS,
          connected: true,
          username: 'kluis',
          fetched_at: NOW - 2400, // 40 min atrás (> 1800s)
          card: {
            playing_now: {
              title: 'Jogo antigo da sessao passada',
              cover_url: 'https://cdn.alvanista.com/old.jpg',
            },
            badges: {
              count: 4,
              recent: [
                {
                  name: 'Collector',
                  icon_url: 'https://cdn.alvanista.com/badge.png',
                  names: { pt: 'Colecionador' },
                },
              ],
            },
          },
        },
        onProfileClick,
      },
    })

    expect(host!.textContent).not.toContain('Jogo antigo da sessao passada')
    expect(host!.textContent).toContain('Nova badge no Alvanista')
    expect(host!.textContent).toContain('Colecionador')
    const badge = host!.querySelector<HTMLImageElement>('img[src="https://cdn.alvanista.com/badge.png"]')
    expect(badge?.parentElement?.style.getPropertyValue('--badge-art')).toContain('https://cdn.alvanista.com/badge.png')
    expect(badge?.parentElement?.hasAttribute('tabindex')).toBe(false)
  })

  it('validates the 30-minute playing_now freshness helper', () => {
    expect(
      isHeroPlayingNowFresh(
        { playing_now: { title: 'Zelda' } },
        NOW - 1800,
        NOW,
      ),
    ).toBe(true)
    expect(
      isHeroPlayingNowFresh(
        { playing_now: { title: 'Zelda' } },
        NOW - 1801,
        NOW,
      ),
    ).toBe(false)
    expect(
      isHeroPlayingNowFresh(
        {
          playing_now: { title: 'Zelda' },
          computed_at: new Date((NOW - 3600) * 1000).toISOString(),
        },
        NOW - 10,
        NOW,
      ),
    ).toBe(false)
  })
})

describe('HeroCarousel with the next party', () => {
  it('party_slide_comes_first_with_its_play_button', async () => {
    const onPartyOpen = vi.fn()
    const onPlay = vi.fn()
    const { onOpen } = await renderHero({
      party: {
        next: partyFixture({
          id: 'p1',
          game: { ...partyFixture().game, title: 'Super Game', coverUrl: 'https://cdn.example/sg.jpg' },
        }),
        sub: 'Começa em 1 hora · com bruno',
        onOpen: onPartyOpen,
        play: { label: 'Jogar com bruno', onClick: onPlay },
      },
    })

    const slideButtons = [...host!.querySelectorAll<HTMLButtonElement>('button[data-slide-kind]')]
    expect(slideButtons).toHaveLength(2)
    expect(slideButtons[0].dataset.slideKind).toBe('party')
    expect(slideButtons[0].querySelector('img[src="https://cdn.example/sg.jpg"]')).toBeTruthy()
    expect(slideButtons[1].dataset.slideKind).toBe('game')

    // O texto fica no mesmo lugar do texto dos jogos, fora do botão do slide,
    // e dá o nome do botão (aria-labelledby).
    const card = slideButtons[0].closest<HTMLElement>('.fui-CarouselCard')!
    expect(card.textContent).toContain('Próxima partida')
    expect(card.textContent).toContain('Super Game')
    expect(card.textContent).toContain('Começa em 1 hora · com bruno')
    const name = (slideButtons[0].getAttribute('aria-labelledby') ?? '')
      .split(' ')
      .map((id) => document.getElementById(id)?.textContent ?? '')
      .join(' ')
    expect(name).toBe('Próxima partida Super Game Começa em 1 hora · com bruno')

    // O botão da ação é irmão do botão do slide, nunca dentro dele, e fica na
    // linha do horário (mesmo pai do texto "Começa em").
    expect(host!.querySelector('button button')).toBeNull()
    const playBtn = [...host!.querySelectorAll<HTMLButtonElement>('button')].find(
      (b) => b.textContent?.trim() === 'Jogar com bruno',
    )
    expect(playBtn).toBeTruthy()
    expect(playBtn!.closest('button[data-slide-kind]')).toBeNull()
    expect(card.contains(playBtn!)).toBe(true)
    const subLine = [...card.querySelectorAll('span')].find(
      (el) => el.textContent === 'Começa em 1 hora · com bruno',
    )!
    expect(playBtn!.parentElement).toBe(subLine.parentElement)

    await act(async () => playBtn!.click())
    expect(onPlay).toHaveBeenCalledTimes(1)
    expect(onPartyOpen).not.toHaveBeenCalled()

    await act(async () => slideButtons[0].click())
    expect(onPartyOpen).toHaveBeenCalledTimes(1)
    expect(onOpen).not.toHaveBeenCalled()
  })

  it('without_a_next_party_the_slides_stay_as_today', async () => {
    await renderHero({
      party: { next: null, sub: '', onOpen: vi.fn() },
    })
    const slideButtons = [...host!.querySelectorAll<HTMLButtonElement>('button[data-slide-kind]')]
    expect(slideButtons).toHaveLength(1)
    expect(slideButtons[0].dataset.slideKind).toBe('game')
    expect(host!.textContent).not.toContain('Próxima partida')
    expect(host!.querySelectorAll('button:not([data-slide-kind])')).toHaveLength(0)
  })

  it('growing_from_one_slide_to_two_and_back_never_throws', async () => {
    // Uma biblioteca de um jogo e a partida chegando depois: o carrossel
    // passa de 1 para 2 slides (liga o avanço automático) e volta para 1.
    host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)
    cleanupRoot = () => act(async () => root.unmount())
    const view = (party?: HeroPartyProps) => (
      <FluentProvider theme={webDarkTheme}>
        <HeroCarousel items={[GAME_1]} onOpen={vi.fn()} party={party} />
      </FluentProvider>
    )
    const slides = () => host!.querySelectorAll('button[data-slide-kind]')

    await act(async () => root.render(view()))
    expect(slides()).toHaveLength(1)

    await act(async () =>
      root.render(view({ next: partyFixture({ id: 'p1' }), sub: 'Começa agora', onOpen: vi.fn() })),
    )
    expect(slides()).toHaveLength(2)
    expect(host!.textContent).toContain('Próxima partida')

    await act(async () => root.render(view()))
    expect(slides()).toHaveLength(1)
    expect(host!.textContent).toContain('Chrono Trigger')
  })

  it('a party slide without play has no action button', async () => {
    await renderHero({
      items: [],
      party: { next: partyFixture({ id: 'p1' }), sub: 'Começa agora', onOpen: vi.fn() },
    })
    const slideButtons = [...host!.querySelectorAll<HTMLButtonElement>('button[data-slide-kind]')]
    expect(slideButtons).toHaveLength(1)
    expect(slideButtons[0].dataset.slideKind).toBe('party')
    expect(host!.querySelectorAll('button:not([data-slide-kind])')).toHaveLength(0)
  })
})
