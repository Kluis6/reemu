// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from '../i18n'
import type { LiveBlock } from '../lib/bindings/LiveBlock'
import type { LiveEnd } from '../lib/bindings/LiveEnd'
import type { LiveState } from '../lib/bindings/LiveState'
import { LiveBroadcastCard, formatClock } from './LiveBroadcastCard'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  liveState: vi.fn(),
  liveStart: vi.fn(),
  liveEnd: vi.fn(),
  liveOpenPage: vi.fn(),
  onLiveStateChanged: vi.fn(),
  alvanistaOpenSite: vi.fn(),
  connect: vi.fn(),
  useAlvanistaConnect: vi.fn(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    liveState: mocks.liveState,
    liveStart: mocks.liveStart,
    liveEnd: mocks.liveEnd,
    liveOpenPage: mocks.liveOpenPage,
    onLiveStateChanged: mocks.onLiveStateChanged,
    alvanistaOpenSite: mocks.alvanistaOpenSite,
  }
})

vi.mock('../hooks/useAlvanistaConnect', () => ({
  useAlvanistaConnect: mocks.useAlvanistaConnect,
}))

const ALL_BLOCKS: LiveBlock[] = [
  'needsAuth',
  'autoCheckinOff',
  'gpuGame',
  'noFfmpeg',
  'noCatalogGame',
  'paused',
  'dailyLimit',
  'budget',
  'tier',
  'visibilityPrivate',
  'noSession',
  'capacity',
  'unreachable',
]

const ALL_ENDS: LiveEnd[] = [
  'host',
  'sessionEnded',
  'timeLimit',
  'budgetLimit',
  'bitrateLimit',
  'signalLost',
  'neverStarted',
  'nodeLost',
  'admin',
  'other',
  'encoderStopped',
  'gpuGame',
  'connectionLost',
  'mediaClosed',
  'startFailed',
  'authEnded',
  'backgroundTimeout',
]

/** Os fins em que nada falhou: um toque basta para transmitir de novo. */
const VOLUNTARY_ENDS: LiveEnd[] = ['host', 'backgroundTimeout']

function make(over: Partial<LiveState>): LiveState {
  return {
    phase: 'ready',
    block: null,
    end: null,
    unlimited: false,
    maxSeconds: 180,
    dailySecondsLeft: 540,
    resetsAt: null,
    startedAt: null,
    endsAt: null,
    viewers: 0,
    canOpenPage: false,
    ...over,
  }
}

type Listener = (s: LiveState) => void
let listeners: Listener[] = []
let calls: string[] = []

async function mount(props: { onFocusAutoCheckin?: () => void; onFocusVisibility?: () => void } = {}) {
  const host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () => {
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <LiveBroadcastCard {...props} />
      </FluentProvider>,
    )
  })
  return {
    host,
    unmount: async () => {
      await act(async () => root.unmount())
      host.remove()
    },
  }
}

function button(host: HTMLElement, label: string): HTMLButtonElement | undefined {
  return Array.from(host.querySelectorAll('button')).find((b) => b.textContent?.trim() === label)
}

async function press(el: HTMLElement | undefined) {
  expect(el).toBeTruthy()
  await act(async () => {
    el!.click()
  })
}

async function emit(s: LiveState) {
  await act(async () => {
    for (const l of listeners) l(s)
  })
}

const text = (host: HTMLElement) => host.textContent ?? ''

beforeAll(async () => {
  await i18n.changeLanguage('pt-BR')
})

beforeEach(() => {
  vi.clearAllMocks()
  listeners = []
  calls = []
  mocks.liveState.mockImplementation(() => {
    calls.push('state')
    return Promise.resolve(make({}))
  })
  mocks.liveStart.mockResolvedValue(undefined)
  mocks.liveEnd.mockResolvedValue(undefined)
  mocks.liveOpenPage.mockResolvedValue(undefined)
  mocks.alvanistaOpenSite.mockResolvedValue(undefined)
  mocks.onLiveStateChanged.mockImplementation((cb: Listener) => {
    calls.push('listen')
    listeners.push(cb)
    return Promise.resolve(() => {
      listeners = listeners.filter((l) => l !== cb)
    })
  })
  mocks.useAlvanistaConnect.mockReturnValue({
    connect: mocks.connect,
    cancel: vi.fn(),
    connecting: false,
    outcome: null,
  })
})

afterEach(() => {
  vi.useRealTimers()
  document.body.innerHTML = ''
})

describe('formatClock', () => {
  it('formats minutes and seconds and never goes negative', () => {
    expect(formatClock(161)).toBe('02:41')
    expect(formatClock(0)).toBe('00:00')
    expect(formatClock(-5)).toBe('00:00')
  })

  it('adds the hours from one hour on', () => {
    expect(formatClock(3599)).toBe('59:59')
    expect(formatClock(3600)).toBe('1:00:00')
    expect(formatClock(8225)).toBe('2:17:05')
  })
})

describe('LiveBroadcastCard', () => {
  it('renders nothing while unavailable', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'unavailable' }))
    const view = await mount()
    expect(view.host.querySelector('[data-testid="live-broadcast-card"]')).toBeNull()
    await view.unmount()
  })

  it('renders nothing when the state cannot be read', async () => {
    mocks.liveState.mockRejectedValue('sem servico')
    const view = await mount()
    expect(view.host.querySelector('[data-testid="live-broadcast-card"]')).toBeNull()
    await view.unmount()
  })

  it('asks for a refreshed state when it mounts', async () => {
    const view = await mount()
    expect(mocks.liveState).toHaveBeenCalledWith(true)
    await view.unmount()
  })

  it('subscribes to the event before asking for the state', async () => {
    const view = await mount()
    expect(calls.indexOf('listen')).toBeGreaterThanOrEqual(0)
    expect(calls.indexOf('listen')).toBeLessThan(calls.indexOf('state'))
    await view.unmount()
  })

  it('an event that arrives before the first answer is not overwritten by it', async () => {
    let answer: (s: LiveState) => void = () => {}
    mocks.liveState.mockImplementation(
      () =>
        new Promise<LiveState>((resolve) => {
          answer = resolve
        }),
    )
    const view = await mount()
    await emit(make({ phase: 'blocked', block: 'paused' }))
    await act(async () => {
      answer(make({ phase: 'ready' }))
    })
    expect(text(view.host)).toContain('As transmissões estão pausadas agora')
    expect(button(view.host, 'Transmitir')).toBeUndefined()
    await view.unmount()
  })

  it('shows the limits and the start button when ready on a limited plan', async () => {
    const view = await mount()
    expect(text(view.host)).toContain('Até 3 min por live · restam 9 min hoje')
    expect(button(view.host, 'Transmitir')).toBeTruthy()
    await view.unmount()
  })

  it('shows no time limit on an unlimited plan', async () => {
    mocks.liveState.mockResolvedValue(
      make({ unlimited: true, maxSeconds: null, dailySecondsLeft: null }),
    )
    const view = await mount()
    expect(text(view.host)).toContain('Sem limite de tempo')
    await view.unmount()
  })

  it('calls liveStart once when the start button is pressed twice quickly', async () => {
    mocks.liveStart.mockImplementation(() => new Promise(() => {}))
    const view = await mount()
    const start = button(view.host, 'Transmitir')
    expect(start).toBeTruthy()
    await act(async () => {
      start!.click()
      start!.click()
    })
    expect(mocks.liveStart).toHaveBeenCalledTimes(1)
    await view.unmount()
  })

  it('keeps the state when a command is rejected', async () => {
    mocks.liveStart.mockRejectedValue('falhou')
    const view = await mount()
    await press(button(view.host, 'Transmitir'))
    expect(text(view.host)).toContain('Até 3 min por live')
    await view.unmount()
  })

  it.each(ALL_BLOCKS)('shows the text of block %s', async (block) => {
    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block }))
    const view = await mount()
    const expected = i18n.t(
      block === 'dailyLimit'
        ? 'live.block.dailyLimitNoTime'
        : block === 'budget'
          ? 'live.block.budgetNoDate'
          : `live.block.${block}`,
    )
    expect(text(view.host)).toContain(expected)
    await view.unmount()
  })

  it('offers authorize for needsAuth and asks for both scopes', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block: 'needsAuth' }))
    const view = await mount()
    expect(mocks.useAlvanistaConnect).toHaveBeenCalledWith({ scopes: ['live', 'gamelog'] })
    await press(button(view.host, 'Autorizar'))
    expect(mocks.connect).toHaveBeenCalledTimes(1)
    await view.unmount()
  })

  it('offers the plans page for tier', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block: 'tier' }))
    const view = await mount()
    await press(button(view.host, 'Ver planos'))
    expect(mocks.alvanistaOpenSite).toHaveBeenCalledWith('plans')
    await view.unmount()
  })

  it.each(['noSession', 'capacity', 'unreachable'] as const)(
    'offers retry for %s',
    async (block) => {
      mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block }))
      const view = await mount()
      await press(button(view.host, 'Tentar de novo'))
      expect(mocks.liveStart).toHaveBeenCalledTimes(1)
      await view.unmount()
    },
  )

  it('offers retry for an ended broadcast', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'ended', end: 'signalLost' }))
    const view = await mount()
    await press(button(view.host, 'Tentar de novo'))
    expect(mocks.liveStart).toHaveBeenCalledTimes(1)
    await view.unmount()
  })

  it('offers Transmitir with one press after a voluntary end', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'ended', end: 'host' }))
    const view = await mount()
    expect(button(view.host, 'Tentar de novo')).toBeUndefined()
    await press(button(view.host, 'Transmitir'))
    expect(mocks.liveStart).toHaveBeenCalledTimes(1)
    await view.unmount()
  })

  it('offers Transmitir with one press after the background limit ended the broadcast', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'ended', end: 'backgroundTimeout' }))
    const view = await mount()
    expect(button(view.host, 'Tentar de novo')).toBeUndefined()
    await press(button(view.host, 'Transmitir'))
    expect(mocks.liveStart).toHaveBeenCalledTimes(1)
    await view.unmount()
  })

  it('says the broadcast ended because the app stayed in the background', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'ended', end: 'backgroundTimeout' }))
    const view = await mount()
    expect(text(view.host)).toContain(
      'A transmissão foi encerrada porque o ReEmu ficou em segundo plano',
    )
    await view.unmount()
  })

  it.each(ALL_ENDS.filter((end) => !VOLUNTARY_ENDS.includes(end)))(
    'keeps Tentar de novo after the end %s',
    async (end) => {
      mocks.liveState.mockResolvedValue(make({ phase: 'ended', end }))
      const view = await mount()
      expect(button(view.host, 'Tentar de novo')).toBeDefined()
      expect(button(view.host, 'Transmitir')).toBeUndefined()
      await view.unmount()
    },
  )

  it('shows the ffmpeg hint under noFfmpeg', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block: 'noFfmpeg' }))
    const view = await mount()
    expect(text(view.host)).toContain(i18n.t('gamelog.ffmpegMissingHint'))
    await view.unmount()
  })

  it('moves focus to the check-in preference for autoCheckinOff when the panel offers it', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block: 'autoCheckinOff' }))
    const onFocus = vi.fn()
    const view = await mount({ onFocusAutoCheckin: onFocus })
    await press(button(view.host, 'Ir ao check-in automático'))
    expect(onFocus).toHaveBeenCalledTimes(1)
    await view.unmount()
  })

  it('moves focus to the visibility selector for visibilityPrivate when the panel offers it', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block: 'visibilityPrivate' }))
    const onFocus = vi.fn()
    const view = await mount({ onFocusVisibility: onFocus })
    await press(button(view.host, 'Ir à visibilidade'))
    expect(onFocus).toHaveBeenCalledTimes(1)
    await view.unmount()
  })

  it('shows only the text for visibilityPrivate', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block: 'visibilityPrivate' }))
    const view = await mount({ onFocusAutoCheckin: vi.fn() })
    expect(view.host.querySelectorAll('button').length).toBe(0)
    await view.unmount()
  })

  it('shows the reset time for dailyLimit and falls back without it', async () => {
    const resetsAt = '2026-12-07T03:00:00Z'
    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block: 'dailyLimit', resetsAt }))
    const view = await mount()
    const hour = new Intl.DateTimeFormat('pt-BR', { hour: '2-digit', minute: '2-digit' }).format(
      new Date(resetsAt),
    )
    expect(text(view.host)).toContain(`Volta às ${hour}`)
    await view.unmount()

    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block: 'dailyLimit' }))
    const bare = await mount()
    expect(text(bare.host)).toContain('Você usou o tempo de hoje')
    expect(text(bare.host)).not.toContain('Volta')
    await bare.unmount()
  })

  it('shows the return date for budget and falls back without it', async () => {
    const resetsAt = '2027-01-01T03:00:00Z'
    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block: 'budget', resetsAt }))
    const view = await mount()
    const date = new Intl.DateTimeFormat('pt-BR', { day: '2-digit', month: '2-digit' }).format(
      new Date(resetsAt),
    )
    expect(text(view.host)).toContain(`A cota de transmissão do mês acabou. Volta em ${date}`)
    await view.unmount()

    mocks.liveState.mockResolvedValue(make({ phase: 'blocked', block: 'budget' }))
    const bare = await mount()
    expect(text(bare.host)).toContain('A cota de transmissão do mês acabou')
    expect(text(bare.host)).not.toContain('Volta')
    await bare.unmount()
  })

  it('counts down from endsAt', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-12-07T12:00:00Z'))
    mocks.liveState.mockResolvedValue(
      make({
        phase: 'live',
        startedAt: '2026-12-07T11:59:00Z',
        endsAt: '2026-12-07T12:02:41Z',
      }),
    )
    const view = await mount()
    expect(text(view.host)).toContain('02:41 restantes')
    await act(async () => {
      vi.advanceTimersByTime(1000)
    })
    expect(text(view.host)).toContain('02:40 restantes')
    await view.unmount()
  })

  it('the countdown never goes below zero', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-12-07T12:00:00Z'))
    mocks.liveState.mockResolvedValue(
      make({ phase: 'live', startedAt: '2026-12-07T11:40:00Z', endsAt: '2026-12-07T11:50:00Z' }),
    )
    const view = await mount()
    expect(text(view.host)).toContain('00:00 restantes')
    await view.unmount()
  })

  it('shows the time on air when there is no endsAt', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-12-07T12:00:00Z'))
    mocks.liveState.mockResolvedValue(
      make({ phase: 'live', startedAt: '2026-12-07T11:58:45Z', endsAt: null }),
    )
    const view = await mount()
    expect(text(view.host)).toContain('01:15 no ar')
    await view.unmount()
  })

  it('shows the hours of a broadcast past one hour', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-12-07T12:00:00Z'))
    mocks.liveState.mockResolvedValue(
      make({ phase: 'live', startedAt: '2026-12-07T09:42:55Z', endsAt: null }),
    )
    const view = await mount()
    expect(text(view.host)).toContain('2:17:05 no ar')
    await view.unmount()
  })

  it('shows viewers and the page button on air', async () => {
    mocks.liveState.mockResolvedValue(
      make({ phase: 'live', viewers: 3, canOpenPage: true, startedAt: new Date().toISOString() }),
    )
    const view = await mount()
    expect(text(view.host)).toContain('AO VIVO')
    expect(text(view.host)).toContain('3 assistindo')
    await press(button(view.host, 'Abrir a página da live'))
    expect(mocks.liveOpenPage).toHaveBeenCalledTimes(1)
    expect(button(view.host, 'Encerrar')).toBeTruthy()
    await view.unmount()
  })

  it('hides the page button without canOpenPage', async () => {
    mocks.liveState.mockResolvedValue(
      make({ phase: 'live', viewers: 1, canOpenPage: false, startedAt: new Date().toISOString() }),
    )
    const view = await mount()
    expect(button(view.host, 'Abrir a página da live')).toBeUndefined()
    await view.unmount()
  })

  it.each(['starting', 'awaitingVideo', 'reconnecting'] as const)(
    'offers end while %s',
    async (phase) => {
      mocks.liveState.mockResolvedValue(make({ phase }))
      const view = await mount()
      await press(button(view.host, 'Encerrar'))
      expect(mocks.liveEnd).toHaveBeenCalledTimes(1)
      await view.unmount()
    },
  )

  it.each(ALL_ENDS)('shows the text of end reason %s', async (end) => {
    mocks.liveState.mockResolvedValue(make({ phase: 'ended', end }))
    const view = await mount()
    expect(text(view.host)).toContain(i18n.t(`live.end.${end}`))
    await view.unmount()
  })

  it('follows live-state-changed events', async () => {
    const view = await mount()
    expect(button(view.host, 'Transmitir')).toBeTruthy()
    await emit(make({ phase: 'awaitingVideo' }))
    expect(text(view.host)).toContain('Conectado. Esperando o vídeo chegar...')
    expect(button(view.host, 'Transmitir')).toBeUndefined()
    await view.unmount()
  })
})

describe('LiveBroadcastCard with the keyboard or the controller', () => {
  const card = (host: HTMLElement) =>
    host.querySelector<HTMLElement>('[data-testid="live-broadcast-card"]')!

  /** O A do controle e o Enter: um clique no que tem o foco. */
  async function confirm() {
    await act(async () => {
      ;(document.activeElement as HTMLElement | null)?.click()
    })
  }

  it('keeps the focus in the card when Transmitir gives way to Encerrar, and a second press does nothing', async () => {
    vi.useFakeTimers()
    const view = await mount()
    button(view.host, 'Transmitir')!.focus()
    await confirm()
    expect(mocks.liveStart).toHaveBeenCalledTimes(1)

    await emit(make({ phase: 'starting' }))
    expect(button(view.host, 'Transmitir')).toBeUndefined()
    expect(card(view.host).contains(document.activeElement)).toBe(true)
    expect(document.activeElement).toBe(button(view.host, 'Encerrar'))

    // O segundo toque logo depois do primeiro não encerra o que acabou de começar.
    await confirm()
    expect(mocks.liveEnd).not.toHaveBeenCalled()

    await act(async () => {
      vi.advanceTimersByTime(1000)
    })
    expect(document.activeElement).toBe(button(view.host, 'Encerrar'))
    await confirm()
    expect(mocks.liveEnd).toHaveBeenCalledTimes(1)
    await view.unmount()
  })

  it('keeps the focus in the card when Encerrar gives way to Transmitir', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'live', startedAt: new Date().toISOString() }))
    const view = await mount()
    button(view.host, 'Encerrar')!.focus()
    await confirm()
    expect(mocks.liveEnd).toHaveBeenCalledTimes(1)

    await emit(make({ phase: 'ended', end: 'host' }))
    expect(card(view.host).contains(document.activeElement)).toBe(true)
    expect(document.activeElement).toBe(button(view.host, 'Transmitir'))
    await view.unmount()
  })

  it('keeps the focus in the card when Tentar de novo gives way to Transmitir', async () => {
    mocks.liveState.mockResolvedValue(make({ phase: 'ended', end: 'signalLost' }))
    const view = await mount()
    button(view.host, 'Tentar de novo')!.focus()
    await confirm()
    expect(mocks.liveStart).toHaveBeenCalledTimes(1)

    await emit(make({ phase: 'ready' }))
    expect(card(view.host).contains(document.activeElement)).toBe(true)
    expect(document.activeElement).toBe(button(view.host, 'Transmitir'))
    await view.unmount()
  })

  it('never pulls the focus from outside the card', async () => {
    const outside = document.createElement('button')
    outside.textContent = 'fora'
    document.body.appendChild(outside)
    const view = await mount()
    outside.focus()
    await emit(make({ phase: 'starting' }))
    expect(document.activeElement).toBe(outside)
    await emit(make({ phase: 'ended', end: 'host' }))
    expect(document.activeElement).toBe(outside)

    // Sem foco nenhum antes da troca, o cartão também não o toma.
    outside.blur()
    await emit(make({ phase: 'ready' }))
    expect(card(view.host).contains(document.activeElement)).toBe(false)
    await view.unmount()
  })

  it('announces the phase line, always in the same region, and not the clock or the viewers', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-12-07T12:00:00Z'))
    const view = await mount()
    const announced = () => card(view.host).querySelectorAll('[role="status"], [aria-live]')
    const status = card(view.host).querySelector('[role="status"]')
    expect(announced()).toHaveLength(1)
    expect(status?.textContent).toContain('Até 3 min por live')

    await emit(make({ phase: 'starting' }))
    expect(card(view.host).querySelector('[role="status"]')).toBe(status)
    expect(status?.textContent).toBe(i18n.t('live.starting'))

    await emit(make({ phase: 'live', startedAt: '2026-12-07T11:58:45Z', viewers: 3 }))
    expect(announced()).toHaveLength(1)
    expect(card(view.host).querySelector('[role="status"]')).toBe(status)
    expect(text(view.host)).toContain('01:15 no ar')
    expect(text(view.host)).toContain('3 assistindo')
    expect(status?.textContent).toBe('')

    await emit(make({ phase: 'ended', end: 'host' }))
    expect(card(view.host).querySelector('[role="status"]')).toBe(status)
    expect(status?.textContent).toBe(i18n.t('live.end.host'))
    await view.unmount()
  })
})
