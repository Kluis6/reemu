// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import {
  INITIAL_NETPLAY_STATUS,
  useNetplayStore,
} from '../../stores/useNetplayStore'
import { INITIAL_VOICE_STATUS, useVoiceStore } from '../../stores/useVoiceStore'
import { NetplayHud } from './NetplayHud'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  getNetplaySettings: vi.fn(),
  onNetplaySettingsChanged: vi.fn(() => () => {}),
  alvanistaCachedStatus: vi.fn(),
  voiceCanCall: vi.fn(),
  voiceSetMic: vi.fn(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    getNetplaySettings: mocks.getNetplaySettings,
    onNetplaySettingsChanged: mocks.onNetplaySettingsChanged,
    alvanistaCachedStatus: mocks.alvanistaCachedStatus,
    voiceCanCall: mocks.voiceCanCall,
    voiceSetMic: mocks.voiceSetMic,
  }
})

describe('NetplayHud', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.clearAllMocks()
    host = document.createElement('div')
    document.body.appendChild(host)
    useNetplayStore.setState({
      status: INITIAL_NETPLAY_STATUS,
      invite: null,
    })
    mocks.getNetplaySettings.mockResolvedValue({
      inputDelay: 0,
      relayOnly: false,
      showHud: true,
    })
    useVoiceStore.setState({ status: INITIAL_VOICE_STATUS })
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: true,
      ended: false,
      username: 'me',
      scopes: ['chat', 'voice'],
    })
    mocks.voiceCanCall.mockResolvedValue(true)
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
  })

  async function mountHud() {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <NetplayHud />
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20))
    })
    unmount = async () => {
      await act(async () => root.unmount())
    }
  }

  it('renders rtt and rollback and turns amber on stall and red on high rtt', async () => {
    useNetplayStore.setState({
      status: {
        ...INITIAL_NETPLAY_STATUS,
        phase: 'running',
        rttMs: 42,
        rollbackAvg: 1.5,
        localPort: 1,
      },
    })
    await mountHud()

    const hud = host.querySelector<HTMLElement>('[data-testid="netplay-hud"]')
    expect(hud).toBeTruthy()
    expect(hud!.textContent).toContain('P2')
    expect(hud!.textContent).toContain('42 ms')
    expect(hud!.textContent).toContain('1.5 fr')
    expect(hud!.getAttribute('data-tone')).toBe('normal')

    await act(async () => {
      useNetplayStore.setState({
        status: {
          ...INITIAL_NETPLAY_STATUS,
          phase: 'running',
          rttMs: 42,
          rollbackAvg: 1.5,
          stalled: true,
        },
      })
    })
    expect(hud!.getAttribute('data-tone')).toBe('amber')

    await act(async () => {
      useNetplayStore.setState({
        status: {
          ...INITIAL_NETPLAY_STATUS,
          phase: 'running',
          rttMs: 245,
          rollbackAvg: 3,
          stalled: false,
        },
      })
    })
    expect(hud!.getAttribute('data-tone')).toBe('red')
  })

  it('shows transfer progress during the initial state transfer', async () => {
    useNetplayStore.setState({
      status: {
        ...INITIAL_NETPLAY_STATUS,
        phase: 'connecting',
        transfer: { received: 512, total: 1024 },
      },
    })
    await mountHud()

    const hud = host.querySelector<HTMLElement>('[data-testid="netplay-hud"]')
    expect(hud).toBeTruthy()
    expect(hud!.textContent).toContain('Recebendo o estado inicial: 50%')
  })

  it('renders nothing when show_hud is off', async () => {
    mocks.getNetplaySettings.mockResolvedValue({
      inputDelay: 0,
      relayOnly: false,
      showHud: false,
    })
    useNetplayStore.setState({
      status: {
        ...INITIAL_NETPLAY_STATUS,
        phase: 'running',
        rttMs: 30,
        rollbackAvg: 0,
      },
    })
    await mountHud()

    expect(host.querySelector('[data-testid="netplay-hud"]')).toBeNull()
  })
  const person = (username: string) => ({
    alvaId: `alva_${username}`,
    username,
    avatarUrl: null,
  })
  const activeCall = {
    id: 'c1',
    caller: person('me'),
    callee: person('fulano'),
    state: 'active',
    origin: 'netplay_auto',
    createdAt: '',
    expiresAt: null,
    answeredAt: null,
    endedAt: null,
    endedReason: null,
  }

  it('NetplayHud shows who is speaking and the mic state', async () => {
    mocks.voiceSetMic.mockResolvedValue({
      ...INITIAL_VOICE_STATUS,
      phase: 'active',
      call: activeCall,
      micOn: false,
    })
    useNetplayStore.setState({
      status: { ...INITIAL_NETPLAY_STATUS, phase: 'running', peer: person('fulano') },
    })
    useVoiceStore.setState({
      status: {
        ...INITIAL_VOICE_STATUS,
        phase: 'active',
        call: activeCall,
        micOn: true,
        speaking: ['alva_fulano'],
      },
    })
    await mountHud()

    const voice = host.querySelector<HTMLElement>('[data-testid="netplay-voice-hud"]')
    expect(voice).toBeTruthy()
    expect(voice!.textContent).toContain('@fulano está falando')
    expect(voice!.getAttribute('data-mic')).toBe('on')
    const mic = voice!.querySelector<HTMLElement>('[data-testid="voice-mic-button"]')
    expect(mic!.getAttribute('aria-label')).toBe('Microfone aberto')

    await act(async () => {
      mic!.click()
    })
    expect(mocks.voiceSetMic).toHaveBeenCalledWith(false)
    expect(
      host
        .querySelector('[data-testid="netplay-voice-hud"]')!
        .getAttribute('data-mic'),
    ).toBe('off')
  })

  it('offers to call the partner when there is no call or after a previous call ended', async () => {
    useNetplayStore.setState({
      status: { ...INITIAL_NETPLAY_STATUS, phase: 'running', peer: person('fulano') },
    })
    useVoiceStore.setState({ status: { ...INITIAL_VOICE_STATUS, phase: 'idle' } })
    await mountHud()
    expect(
      host.querySelector<HTMLElement>('[data-testid="netplay-voice-hud"]')?.textContent,
    ).toContain('Ligar para @fulano')

    await act(async () => {
      useVoiceStore.getState().setStatus({
        ...INITIAL_VOICE_STATUS,
        phase: 'ended',
        endedReason: 'hangup',
      })
    })
    expect(
      host.querySelector<HTMLElement>('[data-testid="netplay-voice-hud"]')?.textContent,
    ).toContain('Ligar para @fulano')
  })

  it('shows nothing voice-related in play when show_hud is off', async () => {
    mocks.getNetplaySettings.mockResolvedValue({
      inputDelay: 0,
      relayOnly: false,
      showHud: false,
    })
    useNetplayStore.setState({
      status: { ...INITIAL_NETPLAY_STATUS, phase: 'running', peer: person('fulano') },
    })
    useVoiceStore.setState({
      status: { ...INITIAL_VOICE_STATUS, phase: 'active', call: activeCall, micOn: true },
    })
    await mountHud()
    expect(host.querySelector('[data-testid="netplay-voice-hud"]')).toBeNull()
  })

  it('draws no voice when the voice is disabled', async () => {
    useNetplayStore.setState({
      status: { ...INITIAL_NETPLAY_STATUS, phase: 'running', peer: person('fulano') },
    })
    await mountHud()
    expect(host.querySelector('[data-testid="netplay-voice-hud"]')).toBeNull()
  })
})
