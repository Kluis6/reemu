// @vitest-environment happy-dom
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from '../i18n'
import type { LivePhase, LiveState } from '../lib/tauri'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore } from '../stores/useToastStore'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const listener = vi.hoisted(() => ({ cb: null as ((s: LiveState) => void) | null }))

const api = vi.hoisted(() => ({
  onLiveStateChanged: vi.fn((cb: (s: LiveState) => void) => {
    listener.cb = cb
    return Promise.resolve(() => {
      listener.cb = null
    })
  }),
  liveSetNoticeLabels: vi.fn<(...args: string[]) => Promise<void>>(() => Promise.resolve()),
}))

const sound = vi.hoisted(() => ({ play: vi.fn() }))

vi.mock('../lib/tauri', async (orig) => ({
  ...(await orig<typeof import('../lib/tauri')>()),
  ...api,
}))

vi.mock('../lib/uiPrefs', async (orig) => ({
  ...(await orig<typeof import('../lib/uiPrefs')>()),
  playUiSound: sound.play,
}))

import { noticeFor, useLiveNotices } from './useLiveNotices'

const NOW = Date.parse('2026-12-01T12:00:00Z')

function st(phase: LivePhase, over: Partial<LiveState> = {}): LiveState {
  return {
    phase,
    block: null,
    end: null,
    unlimited: false,
    maxSeconds: null,
    dailySecondsLeft: null,
    resetsAt: null,
    startedAt: null,
    endsAt: null,
    viewers: 0,
    canOpenPage: false,
    ...over,
  }
}

const inSeconds = (s: number) => new Date(NOW + s * 1000).toISOString()

describe('noticeFor', () => {
  it('notices the start when the phase becomes live', () => {
    expect(noticeFor(st('awaitingVideo'), st('live'), NOW, false)).toBe('started')
    expect(noticeFor(st('live'), st('live'), NOW, false)).toBeNull()
    expect(noticeFor(st('reconnecting'), st('live'), NOW, false)).toBeNull()
  })

  it('notices the end when a broadcast on air ends', () => {
    expect(noticeFor(st('live'), st('ended'), NOW, false)).toBe('ended')
    expect(noticeFor(st('reconnecting'), st('ended'), NOW, false)).toBe('ended')
    expect(noticeFor(st('live'), st('ready'), NOW, false)).toBe('ended')
    expect(noticeFor(st('ready'), st('blocked'), NOW, false)).toBeNull()
  })

  it('does not notice an end that was never on air', () => {
    expect(noticeFor(st('starting'), st('ended'), NOW, false)).toBeNull()
    expect(noticeFor(st('awaitingVideo'), st('ended'), NOW, false)).toBeNull()
  })

  it('warns once when thirty seconds are left', () => {
    const at = (s: number) => st('live', { endsAt: inSeconds(s) })
    expect(noticeFor(at(40), at(31), NOW, false)).toBeNull()
    expect(noticeFor(at(31), at(30), NOW, false)).toBe('endingSoon')
    expect(noticeFor(at(30), at(30), NOW, true)).toBeNull()
    expect(noticeFor(at(5), at(0), NOW, false)).toBeNull()
  })

  it('never warns on an unlimited plan', () => {
    expect(noticeFor(st('live'), st('live', { unlimited: true }), NOW, false)).toBeNull()
  })

  it('has nothing to announce without a previous state', () => {
    expect(noticeFor(null, st('live'), NOW, false)).toBeNull()
    expect(noticeFor(null, st('ended'), NOW, false)).toBeNull()
    expect(noticeFor(null, st('live', { endsAt: inSeconds(10) }), NOW, false)).toBe('endingSoon')
  })
})

describe('useLiveNotices', () => {
  let root: ReturnType<typeof createRoot>
  let host: HTMLElement

  const emit = (s: LiveState) => act(() => listener.cb?.(s))

  beforeEach(async () => {
    vi.useFakeTimers()
    vi.setSystemTime(NOW)
    sound.play.mockClear()
    api.liveSetNoticeLabels.mockClear()
    useToastStore.setState({ queue: [] })
    useRealtimeStore.setState((s) => ({ prefs: { ...s.prefs, toastsEnabled: true, toastsInGame: true } }))
    host = document.createElement('div')
    document.body.append(host)
    root = createRoot(host)
    function Probe() {
      useLiveNotices()
      return null
    }
    await act(async () => {
      root.render(createElement(Probe))
    })
  })

  afterEach(async () => {
    await act(async () => {
      await i18n.changeLanguage('pt-BR')
    })
    await act(async () => root.unmount())
    host.remove()
    vi.useRealTimers()
  })

  it('plays one sound per notice', async () => {
    await emit(st('awaitingVideo'))
    await emit(st('live', { endsAt: inSeconds(600) }))
    expect(sound.play).toHaveBeenLastCalledWith('liveStart')

    await act(async () => {
      vi.advanceTimersByTime(570_000)
    })
    expect(sound.play).toHaveBeenLastCalledWith('liveEnding')
    await act(async () => {
      vi.advanceTimersByTime(5_000)
    })
    expect(sound.play.mock.calls.filter((c) => c[0] === 'liveEnding')).toHaveLength(1)

    await emit(st('ended', { end: 'timeLimit' }))
    expect(sound.play).toHaveBeenLastCalledWith('liveEnd')
    expect(sound.play).toHaveBeenCalledTimes(3)
  })

  it('shows the text notice only when in-game notices are allowed', async () => {
    await emit(st('awaitingVideo'))
    await emit(st('live'))
    expect(useToastStore.getState().queue).toHaveLength(1)

    useToastStore.setState({ queue: [] })
    useRealtimeStore.setState((s) => ({ prefs: { ...s.prefs, toastsEnabled: false } }))
    await emit(st('ended', { end: 'host' }))
    expect(useToastStore.getState().queue).toHaveLength(0)
    expect(sound.play).toHaveBeenLastCalledWith('liveEnd')
  })

  it('hands the system notice texts of the current language to the app, on mount and on every language change', async () => {
    const calls = () => api.liveSetNoticeLabels.mock.calls
    const labels = (lng: string) => [
      i18n.t('live.osNotice.stillLiveTitle', { lng }),
      i18n.t('live.osNotice.stillLiveBody', { lng }),
      i18n.t('live.osNotice.endedTitle', { lng }),
      i18n.t('live.osNotice.endedBody', { lng }),
    ]
    expect(calls().length).toBeGreaterThan(0)
    expect(calls().at(-1)).toEqual(labels(i18n.language))
    expect(calls().at(-1)?.[1]).toContain('{minutes}')

    await act(async () => {
      await i18n.changeLanguage('en')
    })
    expect(calls().at(-1)).toEqual(labels('en'))
    expect(calls().at(-1)?.[0]).toBe('You are still live')
    expect(calls().at(-1)?.[3]).toContain('{minutes}')

    await act(async () => {
      await i18n.changeLanguage('pt-BR')
    })
    expect(calls().at(-1)?.[0]).toBe('Você continua ao vivo')
  })

  it('stops the one second timer when the broadcast leaves the air', async () => {
    await emit(st('awaitingVideo'))
    await emit(st('live', { endsAt: inSeconds(600) }))
    expect(vi.getTimerCount()).toBe(1)
    await emit(st('ended', { end: 'host' }))
    expect(vi.getTimerCount()).toBe(0)
  })
})
