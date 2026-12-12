// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import { useVoiceEvents } from '../../hooks/useVoice'
import type { VoiceStatusDto } from '../../lib/tauri'
import { useToastStore } from '../../stores/useToastStore'
import { INITIAL_VOICE_STATUS, useVoiceStore } from '../../stores/useVoiceStore'
import { CALL_ENDED_DISMISS_MS, CallBar } from './CallBar'
import { CallButton } from './CallButton'
import { callMinutes } from '../../lib/voiceCallLine'
import { CallLine } from './CallLine'
import { IncomingCallDialog } from './IncomingCallDialog'
import { PauseVoiceSection } from './PauseVoiceSection'
import { VoiceScopePrompt } from './VoiceScopePrompt'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn(),
  alvanistaConnect: vi.fn(),
  alvanistaOpenUser: vi.fn(),
  voiceState: vi.fn(),
  voiceCanCall: vi.fn(),
  voiceCallStart: vi.fn(),
  voiceCallAccept: vi.fn(),
  voiceCallDecline: vi.fn(),
  voiceCallHangup: vi.fn(),
  voiceSetMic: vi.fn(),
  voiceReport: vi.fn(),
  voicePrefsGet: vi.fn(),
  onVoiceStatus: vi.fn(),
  emit: null as ((st: VoiceStatusDto) => void) | null,
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    alvanistaCachedStatus: mocks.alvanistaCachedStatus,
    alvanistaConnect: mocks.alvanistaConnect,
    alvanistaOpenUser: mocks.alvanistaOpenUser,
    voiceState: mocks.voiceState,
    voiceCanCall: mocks.voiceCanCall,
    voiceCallStart: mocks.voiceCallStart,
    voiceCallAccept: mocks.voiceCallAccept,
    voiceCallDecline: mocks.voiceCallDecline,
    voiceCallHangup: mocks.voiceCallHangup,
    voiceSetMic: mocks.voiceSetMic,
    voiceReport: mocks.voiceReport,
    voicePrefsGet: mocks.voicePrefsGet,
    onVoiceStatus: mocks.onVoiceStatus,
  }
})

const alvaStatus = (scopes: string[]) => ({
  connected: true,
  ended: false,
  offline: false,
  username: 'me',
  scopes,
})

const person = (username: string) => ({ alvaId: `alva_${username}`, username, avatarUrl: null })

const call = (state = 'ringing') => ({
  id: 'c1',
  caller: person('fulano'),
  callee: null,
  state,
  origin: 'manual',
  createdAt: '2026-12-12T10:00:00Z',
  expiresAt: null,
  answeredAt: null,
  endedAt: null,
  endedReason: null,
})

const status = (patch: Partial<VoiceStatusDto>): VoiceStatusDto => ({
  ...INITIAL_VOICE_STATUS,
  phase: 'idle',
  ...patch,
})

const flush = async () => {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0))
  })
}

describe('voice screens', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.clearAllMocks()
    vi.spyOn(Element.prototype, 'animate').mockImplementation(
      () =>
        ({
          cancel: () => {},
          finish: () => {},
          play: () => {},
          pause: () => {},
          addEventListener: () => {},
          removeEventListener: () => {},
          finished: Promise.resolve(),
          onfinish: null,
          oncancel: null,
        }) as unknown as Animation,
    )
    localStorage.clear()
    host = document.createElement('div')
    document.body.appendChild(host)
    useToastStore.setState({ queue: [] } as never)
    useVoiceStore.setState({
      status: INITIAL_VOICE_STATUS,
      autoNetplay: false,
      lastOther: null,
      endedDismissed: false,
      dismissedCallId: null,
      report: { open: false, username: '' },
    })
    mocks.alvanistaCachedStatus.mockResolvedValue(alvaStatus(['chat', 'voice']))
    mocks.voiceCanCall.mockResolvedValue(true)
    mocks.voiceState.mockResolvedValue(status({}))
    mocks.voicePrefsGet.mockResolvedValue(false)
    mocks.onVoiceStatus.mockImplementation((cb: (st: VoiceStatusDto) => void) => {
      mocks.emit = cb
      return () => {}
    })
  })

  afterEach(async () => {
    if (unmount) await unmount()
    unmount = null
    host.remove()
    document.body.innerHTML = ''
  })

  async function mount(ui: ReactNode, path = '/') {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <QueryClientProvider client={qc}>
          <FluentProvider theme={webDarkTheme}>
            <MemoryRouter initialEntries={[path]}>{ui}</MemoryRouter>
          </FluentProvider>
        </QueryClientProvider>,
      )
    })
    await flush()
    unmount = async () => {
      await act(async () => root.unmount())
    }
  }

  const q = (id: string) => document.querySelector(`[data-testid="${id}"]`) as HTMLElement | null
  const click = async (el: Element | null) => {
    expect(el).not.toBeNull()
    await act(async () => {
      ;(el as HTMLElement).click()
    })
    await flush()
  }
  const byText = (text: string) =>
    [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(text)) ?? null

  describe('CallButton', () => {
    it('is absent when voice is disabled or the other cannot be called', async () => {
      useVoiceStore.setState({ status: status({ phase: 'disabled' }) })
      await mount(<CallButton alvaId="alva_x" />)
      expect(q('voice-call-button')).toBeNull()
      await unmount!()
      unmount = null

      useVoiceStore.setState({ status: status({}) })
      mocks.voiceCanCall.mockResolvedValue(false)
      await mount(<CallButton alvaId="alva_x" />)
      expect(q('voice-call-button')).toBeNull()
    })

    it('calls straight away when the scope is there', async () => {
      useVoiceStore.setState({ status: status({}) })
      mocks.voiceCallStart.mockResolvedValue(status({ phase: 'outgoing' }))
      await mount(<CallButton alvaId="alva_x" />)
      await click(q('voice-call-button'))
      expect(mocks.alvanistaConnect).not.toHaveBeenCalled()
      expect(mocks.voiceCallStart).toHaveBeenCalledWith('alva_x')
    })

    it('asks for the voice scope first when it is missing', async () => {
      mocks.alvanistaCachedStatus.mockResolvedValue(alvaStatus(['chat']))
      useVoiceStore.setState({ status: status({}) })
      mocks.alvanistaConnect.mockResolvedValue(alvaStatus(['chat', 'voice']))
      mocks.voiceCallStart.mockResolvedValue(status({ phase: 'outgoing' }))
      await mount(<CallButton alvaId="alva_x" />)
      expect(mocks.voiceCanCall).not.toHaveBeenCalled()
      await click(q('voice-call-button'))
      expect(mocks.alvanistaConnect).toHaveBeenCalledTimes(1)
      expect(mocks.alvanistaConnect.mock.calls[0][2]).toEqual(['voice'])
      expect(mocks.voiceCallStart).toHaveBeenCalledWith('alva_x')
    })

    it('does not call when the consent is cancelled', async () => {
      mocks.alvanistaCachedStatus.mockResolvedValue(alvaStatus(['chat']))
      useVoiceStore.setState({ status: status({}) })
      mocks.alvanistaConnect.mockRejectedValue('cancelled')
      await mount(<CallButton alvaId="alva_x" />)
      await click(q('voice-call-button'))
      expect(mocks.voiceCallStart).not.toHaveBeenCalled()
    })
  })

  describe('incoming call', () => {
    it('ringing outside play opens the incoming dialog', async () => {
      useVoiceStore.setState({
        status: status({ phase: 'incoming', call: call() }),
      })
      mocks.voiceCallAccept.mockResolvedValue(status({ phase: 'connecting' }))
      await mount(<IncomingCallDialog />)
      expect(q('incoming-call-dialog')?.textContent).toContain('@fulano')
      await click(byText('Atender'))
      expect(mocks.voiceCallAccept).toHaveBeenCalled()
    })

    it('ringing during play shows nothing over the game and offers answer in the pause menu', async () => {
      useVoiceStore.setState({ status: status({ phase: 'incoming', call: call() }) })
      mocks.voiceCallAccept.mockResolvedValue(status({ phase: 'connecting' }))
      await mount(
        <>
          <IncomingCallDialog />
          <CallBar />
          <PauseVoiceSection partner={null} />
        </>,
        '/play/rom-1',
      )
      expect(q('incoming-call-dialog')).toBeNull()
      expect(q('call-bar')).toBeNull()
      expect(q('pause-voice-ringing')).not.toBeNull()
      await click(q('pause-voice-accept'))
      expect(mocks.voiceCallAccept).toHaveBeenCalled()
    })

    it('declines from the pause menu', async () => {
      useVoiceStore.setState({ status: status({ phase: 'incoming', call: call() }) })
      mocks.voiceCallDecline.mockResolvedValue(status({}))
      await mount(<PauseVoiceSection partner={null} />, '/play/rom-1')
      await click(q('pause-voice-decline'))
      expect(mocks.voiceCallDecline).toHaveBeenCalled()
    })

    it('answering without the voice scope asks for it and reports a call that ended meanwhile', async () => {
      mocks.alvanistaCachedStatus.mockResolvedValue(alvaStatus(['chat']))
      useVoiceStore.setState({
        status: status({ phase: 'incoming', call: call(), needsScope: true }),
      })
      mocks.alvanistaConnect.mockImplementation(async () => {
        // O toque acabou enquanto a pessoa consentia.
        mocks.voiceState.mockResolvedValue(status({ phase: 'idle' }))
        return alvaStatus(['chat', 'voice'])
      })
      await mount(<IncomingCallDialog />)
      const enable = byText('Ativar a voz para atender')
      expect(enable).not.toBeNull()
      await click(enable)
      expect(mocks.alvanistaConnect.mock.calls[0][2]).toEqual(['voice'])
      expect(mocks.voiceCallAccept).not.toHaveBeenCalled()
      expect(q('call-ended-note')?.textContent).toBe('A ligação acabou')
      expect(useToastStore.getState().queue?.length ?? 0).toBe(0)
    })

    it('answers right after the consent when the call is still ringing', async () => {
      mocks.alvanistaCachedStatus.mockResolvedValue(alvaStatus(['chat']))
      useVoiceStore.setState({
        status: status({ phase: 'incoming', call: call(), needsScope: true }),
      })
      mocks.alvanistaConnect.mockResolvedValue(alvaStatus(['chat', 'voice']))
      mocks.voiceState.mockResolvedValue(status({ phase: 'incoming', call: call() }))
      mocks.voiceCallAccept.mockResolvedValue(status({ phase: 'connecting' }))
      await mount(<IncomingCallDialog />)
      await click(byText('Ativar a voz para atender'))
      expect(mocks.voiceCallAccept).toHaveBeenCalled()
    })

    it('a not_ringing answer is the same "call ended" note, not an error', async () => {
      useVoiceStore.setState({ status: status({ phase: 'incoming', call: call() }) })
      mocks.voiceCallAccept.mockRejectedValue('not_ringing')
      await mount(<IncomingCallDialog />)
      await click(byText('Atender'))
      // O toque já saiu do estado; o aviso fica no lugar do diálogo.
      expect(useToastStore.getState().queue?.length ?? 0).toBe(0)
    })
  })

  describe('consent is only ever user-initiated', () => {
    it('a status with needs_scope alone does not call alvanistaConnect', async () => {
      mocks.alvanistaCachedStatus.mockResolvedValue(alvaStatus(['chat']))
      mocks.voiceState.mockResolvedValue(status({ needsScope: true }))
      function Probe() {
        useVoiceEvents()
        return null
      }
      await mount(
        <>
          <Probe />
          <IncomingCallDialog />
          <CallButton alvaId="alva_x" />
        </>,
      )
      await act(async () => {
        mocks.emit?.(status({ phase: 'incoming', call: call(), needsScope: true }))
      })
      await flush()
      expect(useVoiceStore.getState().status.needsScope).toBe(true)
      expect(mocks.alvanistaConnect).not.toHaveBeenCalled()
    })
  })

  describe('VoiceScopePrompt', () => {
    it('the scope prompt shows once', async () => {
      mocks.alvanistaCachedStatus.mockResolvedValue(alvaStatus(['chat']))
      useVoiceStore.setState({ status: status({ needsScope: true }) })
      await mount(<VoiceScopePrompt />)
      expect(q('voice-scope-prompt')?.textContent).toContain(
        'Ative a voz para ligar e receber ligações',
      )
      expect(localStorage.getItem('reemu.voice.scopePromptShown')).toBe('1')
      expect(mocks.alvanistaConnect).not.toHaveBeenCalled()
      await unmount!()
      unmount = null
      await mount(<VoiceScopePrompt />)
      expect(q('voice-scope-prompt')).toBeNull()
    })

    it('stays away from accounts that already have the scope', async () => {
      await mount(<VoiceScopePrompt />)
      expect(q('voice-scope-prompt')).toBeNull()
    })
  })

  describe('CallLine', () => {
    it('CallLine renders each outcome and rounds minutes up', async () => {
      await mount(
        <>
          <CallLine outcome="answered" durationS={61} />
          <CallLine outcome="answered" durationS={5} />
          <CallLine outcome="missed" durationS={0} />
          <CallLine outcome="declined" durationS={0} />
        </>,
      )
      const lines = [...document.querySelectorAll('[data-testid="call-line"]')].map(
        (e) => e.textContent,
      )
      expect(lines).toEqual([
        'Ligação de voz, 2 min',
        'Ligação de voz, 1 min',
        'Ligação perdida',
        'Ligação recusada',
      ])
      expect(callMinutes(60)).toBe(1)
      expect(callMinutes(0)).toBe(1)
    })
  })

  describe('CallBar', () => {
    it('CallBar reports and then offers to block', async () => {
      useVoiceStore.setState({
        status: status({
          phase: 'active',
          call: { ...call('active'), caller: person('me'), callee: person('fulano') },
          speaking: ['alva_fulano'],
        }),
      })
      mocks.voiceReport.mockResolvedValue(undefined)
      await mount(<CallBar />)
      expect(q('call-bar')?.textContent).toContain('@fulano')
      expect(q('call-bar')?.querySelector('[data-speaking="true"]')).not.toBeNull()
      await click(q('call-bar-report'))
      const send = q('voice-report-send') as HTMLButtonElement
      expect(send.disabled).toBe(false)
      const area = document.querySelector('textarea') as HTMLTextAreaElement
      await act(async () => {
        const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!
        set.call(area, 'xingou o tempo todo')
        area.dispatchEvent(new Event('input', { bubbles: true }))
      })
      await click(q('voice-report-send'))
      expect(mocks.voiceReport).toHaveBeenCalledWith('harassment', 'xingou o tempo todo')
      expect(q('voice-report-done')).not.toBeNull()
      expect(q('voice-also-block')?.textContent).toContain('site')
      await click(q('voice-also-block'))
      expect(mocks.alvanistaOpenUser).toHaveBeenCalledWith('fulano')
    })

    const activeStatus = () =>
      status({
        phase: 'active',
        call: { ...call('active'), caller: person('me'), callee: person('fulano') },
      })
    const typeDescription = async (text: string) => {
      const area = document.querySelector('textarea') as HTMLTextAreaElement
      await act(async () => {
        const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!
        set.call(area, text)
        area.dispatchEvent(new Event('input', { bubbles: true }))
      })
    }
    const pickReason = async (value: string) => {
      const sel = document.querySelector(
        '[data-testid="voice-report-dialog"] select',
      ) as HTMLSelectElement
      await act(async () => {
        sel.value = value
        sel.dispatchEvent(new Event('change', { bubbles: true }))
      })
    }

    it('needs a description only when the reason is "other"', async () => {
      useVoiceStore.setState({ status: activeStatus() })
      mocks.voiceReport.mockResolvedValue(undefined)
      await mount(<CallBar />)
      await click(q('call-bar-report'))
      expect((q('voice-report-send') as HTMLButtonElement).disabled).toBe(false)
      await pickReason('other')
      expect((q('voice-report-send') as HTMLButtonElement).disabled).toBe(true)
      await typeDescription('detalhe')
      expect((q('voice-report-send') as HTMLButtonElement).disabled).toBe(false)
      await pickReason('spam')
      await typeDescription('')
      await click(q('voice-report-send'))
      expect(mocks.voiceReport).toHaveBeenCalledWith('spam', '')
    })

    it('shows report-specific text when the report fails', async () => {
      useVoiceStore.setState({ status: activeStatus() })
      mocks.voiceReport.mockRejectedValue('report_limit_reached')
      await mount(<CallBar />)
      await click(q('call-bar-report'))
      await click(q('voice-report-send'))
      const toasts = useToastStore.getState().queue.map((t) => t.message)
      expect(toasts).toEqual(['Você atingiu o limite de denúncias. Tente de novo mais tarde.'])
    })

    it('a report opened during the call survives the hang-up and still sends', async () => {
      useVoiceStore.setState({ status: activeStatus() })
      mocks.voiceReport.mockResolvedValue(undefined)
      await mount(<CallBar />)
      await click(q('call-bar-report'))
      await pickReason('other')
      await typeDescription('xingou o tempo todo')
      await act(async () => {
        useVoiceStore.getState().setStatus(status({ phase: 'ended', endedReason: 'hangup' }))
      })
      expect(q('call-bar')).toBeNull()
      expect((document.querySelector('textarea') as HTMLTextAreaElement).value).toBe(
        'xingou o tempo todo',
      )
      await click(q('voice-report-send'))
      expect(mocks.voiceReport).toHaveBeenCalledWith('other', 'xingou o tempo todo')
      expect(q('voice-report-done')).not.toBeNull()
    })

    it('after a hang-up Denunciar is still offered while the ended state shows', async () => {
      useVoiceStore.setState({ status: activeStatus() })
      mocks.voiceCallHangup.mockResolvedValue(status({ phase: 'ended', endedReason: 'hangup' }))
      mocks.voiceReport.mockResolvedValue(undefined)
      await mount(<CallBar />)
      await click(q('call-bar-hangup'))
      expect(q('call-bar')).toBeNull()
      expect(q('call-ended-bar')?.textContent).toContain('@fulano')
      await click(q('call-ended-report'))
      await click(q('voice-report-send'))
      expect(mocks.voiceReport).toHaveBeenCalledWith('harassment', '')
      await act(async () => {
        useVoiceStore.getState().setStatus(status({}))
      })
      expect(q('call-ended-bar')).toBeNull()
    })

    it('mutes from the bar and hangs up', async () => {
      useVoiceStore.setState({
        status: status({
          phase: 'active',
          call: { ...call('active'), caller: person('me'), callee: person('fulano') },
        }),
      })
      mocks.voiceSetMic.mockResolvedValue(
        status({
          phase: 'active',
          micOn: false,
          call: { ...call('active'), caller: person('me'), callee: person('fulano') },
        }),
      )
      mocks.voiceCallHangup.mockResolvedValue(status({}))
      await mount(<CallBar />)
      await click(q('voice-mic-button'))
      expect(mocks.voiceSetMic).toHaveBeenCalledWith(false)
      await click(q('call-bar-hangup'))
      expect(mocks.voiceCallHangup).toHaveBeenCalled()
    })

    it('closes the ended notice immediately when the close button is clicked', async () => {
      const endedCall = { ...call('ended'), caller: person('me'), callee: person('fulano') }
      useVoiceStore.setState({
        status: status({
          phase: 'outgoing',
          call: { ...endedCall, state: 'ringing' },
        }),
      })
      mocks.voiceCallHangup.mockResolvedValue(
        status({ phase: 'ended', call: endedCall, endedReason: 'hangup' }),
      )
      await mount(<CallBar />)
      await click(q('call-bar-hangup'))
      expect(q('call-ended-bar')).not.toBeNull()
      await click(q('call-ended-close'))
      expect(q('call-ended-bar')).toBeNull()
    })

    it('auto-dismisses the ended notice after timeout while keeping an open report dialog', async () => {
      vi.useFakeTimers({ shouldAdvanceTime: true })
      try {
        const endedCall = { ...call('ended'), caller: person('me'), callee: person('fulano') }
        useVoiceStore.setState({
          status: status({
            phase: 'outgoing',
            call: { ...endedCall, state: 'ringing' },
          }),
        })
        await mount(<CallBar />)
        await act(async () => {
          useVoiceStore
            .getState()
            .setStatus(status({ phase: 'ended', call: endedCall, endedReason: 'timeout' }))
        })
        expect(q('call-ended-bar')?.textContent).toContain('@fulano')
        await click(q('call-ended-report'))
        expect(q('voice-report-dialog')).not.toBeNull()

        await act(async () => {
          vi.advanceTimersByTime(CALL_ENDED_DISMISS_MS)
        })
        expect(q('call-ended-bar')).toBeNull()
        expect(q('voice-report-dialog')).not.toBeNull()
      } finally {
        vi.useRealTimers()
      }
    })
  })
})
