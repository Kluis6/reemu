// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from '../../i18n'
import type {
  ControllerPortState,
  DiskControlState,
  RomShader,
  SaveState,
  UserShaderPreset,
} from '../../lib/tauri'
import { INITIAL_NETPLAY_STATUS, useNetplayStore } from '../../stores/useNetplayStore'
import { INITIAL_VOICE_STATUS, useVoiceStore } from '../../stores/useVoiceStore'
import { PauseMenu } from './PauseMenu'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  netplayLeave: vi.fn(),
  netplayCoreVerified: vi.fn(),
  netplaySetInputDelay: vi.fn(),
  netplaySwapSides: vi.fn(),
  alvanistaCachedStatus: vi.fn(),
  listSaveStates: vi.fn<(romId: string) => Promise<SaveState[]>>(),
  getDiskState: vi.fn<() => Promise<DiskControlState | null>>(),
  switchDisk: vi.fn<(index: number) => Promise<DiskControlState>>(),
  getControllerPorts: vi.fn<() => Promise<ControllerPortState[]>>(),
  setControllerPortDevice: vi.fn<(port: number, deviceId: number) => Promise<boolean>>(),
  listUserShaderPresets: vi.fn<() => Promise<UserShaderPreset[]>>(),
  getRomShader: vi.fn<(romId: string) => Promise<RomShader>>(),
  setShader: vi.fn<(...args: unknown[]) => Promise<null>>(),
  isFullscreen: vi.fn<() => Promise<boolean>>(),
  voiceCanCall: vi.fn(),
  voiceCallAccept: vi.fn(),
  voiceCallDecline: vi.fn(),
  voiceCallHangup: vi.fn(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    ...mocks,
  }
})

async function flush() {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 25))
  })
}

function stubAnimate() {
  return vi.spyOn(Element.prototype, 'animate').mockImplementation(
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
        playState: 'finished',
      }) as unknown as Animation,
  )
}

describe('PauseMenu netplay integration', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.clearAllMocks()
    stubAnimate()
    host = document.createElement('div')
    document.body.appendChild(host)
    useNetplayStore.setState({
      status: INITIAL_NETPLAY_STATUS,
      invite: null,
    })
    mocks.netplayLeave.mockResolvedValue(undefined)
    mocks.netplaySetInputDelay.mockResolvedValue(undefined)
    mocks.netplaySwapSides.mockResolvedValue(undefined)
    mocks.netplayCoreVerified.mockResolvedValue({
      coreId: 'snes9x_libretro',
      libraryVersion: '1.63',
      testedOn: '2026-12-04',
      notes: '',
    })
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: true,
      ended: false,
      offline: false,
      scopes: ['profile:read', 'netplay'],
      username: 'toy',
      avatar_url: null,
      hero_url: null,
      bio: null,
      profile_url: null,
      card: null,
      fetched_at: null,
      connected_at: 1,
      device_label: 'PC',
      save_sync: null,
    })
    mocks.listSaveStates.mockResolvedValue([])
    mocks.getDiskState.mockResolvedValue(null)
    mocks.getControllerPorts.mockResolvedValue([])
    mocks.listUserShaderPresets.mockResolvedValue([])
    mocks.getRomShader.mockResolvedValue({
      sourcePath: null,
      fromRom: false,
      resolvedScope: 'none',
      systemId: 'snes',
      atRom: null,
      atSystem: null,
      atDefault: null,
    })
    mocks.isFullscreen.mockResolvedValue(false)
    useVoiceStore.setState({ status: INITIAL_VOICE_STATUS })
    mocks.voiceCanCall.mockResolvedValue(true)
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  async function mountPause(onInviteGamer = vi.fn()) {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <PauseMenu
              open
              romId="rom-1"
              coreId="snes9x_libretro"
              onInviteGamer={onInviteGamer}
              onResume={() => {}}
              onQuit={() => {}}
            />
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    await act(async () => {
      await new Promise((r) => setTimeout(r, 30))
    })
    unmount = async () => {
      await act(async () => root.unmount())
    }
  }

  it('locks states and cheats tabs during a match and shows leave', async () => {
    useNetplayStore.setState({
      status: {
        ...INITIAL_NETPLAY_STATUS,
        phase: 'running',
        sessionId: 's1',
        path: 'direct6',
        rttMs: 38,
        rollbackAvg: 1.2,
        inputDelay: 2,
        localPort: 0,
        swapSidesSupported: true,
      },
    })

    await mountPause()

    const tabs = Array.from(document.body.querySelectorAll<HTMLButtonElement>('[role="tab"]'))
    expect(tabs.length).toBe(4)
    expect(tabs[0].disabled).toBe(true)
    expect(tabs[0].getAttribute('title')).toBe('Indisponível durante a partida online')
    expect(tabs[1].disabled).toBe(true)
    expect(tabs[1].getAttribute('title')).toBe('Indisponível durante a partida online')
    expect(tabs[2].disabled).toBe(false)

    expect(document.body.textContent).toContain(
      'Conexão direta (IPv6), 38 ms, rollback médio 1.2',
    )

    const swapBtn = document.body.querySelector<HTMLButtonElement>(
      '[data-testid="netplay-swap-sides"]',
    )
    expect(swapBtn).toBeTruthy()
    expect(swapBtn!.textContent).toContain('Trocar controle (você: P1)')
    await act(async () => {
      swapBtn!.click()
    })
    expect(mocks.netplaySwapSides).toHaveBeenCalledTimes(1)

    const leaveBtn = document.body.querySelector<HTMLButtonElement>(
      'button[aria-label="Sair da partida"]',
    )
    expect(leaveBtn).toBeTruthy()
    await act(async () => {
      leaveBtn!.click()
    })
    expect(mocks.netplayLeave).toHaveBeenCalledTimes(1)
  })

  it('host_with_party_sees_end_party_and_confirms', async () => {
    const confirm = vi.fn(() => false)
    vi.stubGlobal('confirm', confirm)
    useNetplayStore.setState({
      status: {
        ...INITIAL_NETPLAY_STATUS,
        phase: 'running',
        sessionId: 's1',
        role: 'host',
        partyId: 'p1',
      },
    })

    await mountPause()

    expect(
      document.body.querySelector('button[aria-label="Sair da partida"]'),
    ).toBeNull()
    const endBtn = document.body.querySelector<HTMLButtonElement>(
      'button[aria-label="Encerrar partida"]',
    )
    expect(endBtn).toBeTruthy()
    await act(async () => {
      endBtn!.click()
    })
    expect(confirm).toHaveBeenCalledWith(i18n.t('netplay.pause.endPartyConfirm'))
    expect(mocks.netplayLeave).not.toHaveBeenCalled()

    confirm.mockReturnValue(true)
    await act(async () => {
      endBtn!.click()
    })
    expect(mocks.netplayLeave).toHaveBeenCalledTimes(1)
  })

  it('guest_with_party_keeps_leave_match', async () => {
    const confirm = vi.fn(() => true)
    vi.stubGlobal('confirm', confirm)
    useNetplayStore.setState({
      status: {
        ...INITIAL_NETPLAY_STATUS,
        phase: 'running',
        sessionId: 's1',
        role: 'guest',
        partyId: 'p1',
      },
    })

    await mountPause()

    expect(
      document.body.querySelector('button[aria-label="Encerrar partida"]'),
    ).toBeNull()
    const leaveBtn = document.body.querySelector<HTMLButtonElement>(
      'button[aria-label="Sair da partida"]',
    )
    expect(leaveBtn).toBeTruthy()
    await act(async () => {
      leaveBtn!.click()
    })
    expect(confirm).not.toHaveBeenCalled()
    expect(mocks.netplayLeave).toHaveBeenCalledTimes(1)
  })

  it('offers Invite Gamer in idle when core is verified and account has netplay scope', async () => {
    const onInvite = vi.fn()
    await mountPause(onInvite)

    const inviteBtn = document.body.querySelector<HTMLButtonElement>(
      'button[aria-label="Convidar Gamer"]',
    )
    expect(inviteBtn).toBeTruthy()
    await act(async () => {
      inviteBtn!.click()
    })
    expect(onInvite).toHaveBeenCalledTimes(1)
  })

  const fulano = { alvaId: 'alva_fulano', username: 'fulano', avatarUrl: null }
  const ringingCall = {
    id: 'c1',
    caller: fulano,
    callee: null,
    state: 'ringing',
    origin: 'manual',
    createdAt: '',
    expiresAt: null,
    answeredAt: null,
    endedAt: null,
    endedReason: null,
  }

  it('answers and declines a ringing call from the pause menu', async () => {
    useVoiceStore.setState({
      status: { ...INITIAL_VOICE_STATUS, phase: 'incoming', call: ringingCall },
    })
    mocks.voiceCallAccept.mockResolvedValue({ ...INITIAL_VOICE_STATUS, phase: 'connecting' })
    mocks.voiceCallDecline.mockResolvedValue({ ...INITIAL_VOICE_STATUS, phase: 'idle' })
    await mountPause()
    expect(document.body.textContent).toContain('@fulano está ligando')
    await act(async () => {
      document.querySelector<HTMLElement>('[data-testid="pause-voice-decline"]')!.click()
    })
    expect(mocks.voiceCallDecline).toHaveBeenCalled()
    await act(async () => {
      document.querySelector<HTMLElement>('[data-testid="pause-voice-accept"]')?.click()
    })
  })

  it('shows microphone and hang up during a call, and call partner without one', async () => {
    useNetplayStore.setState({
      status: { ...INITIAL_NETPLAY_STATUS, phase: 'running', sessionId: 's1', peer: fulano },
    })
    useVoiceStore.setState({ status: { ...INITIAL_VOICE_STATUS, phase: 'idle' } })
    await mountPause()
    expect(document.querySelector('[data-testid="pause-voice-call"]')?.textContent).toContain(
      'Ligar para @fulano',
    )
    await act(async () => {
      useVoiceStore.setState({
        status: {
          ...INITIAL_VOICE_STATUS,
          phase: 'active',
          call: { ...ringingCall, state: 'active', caller: { ...fulano, username: 'toy' }, callee: fulano },
        },
      })
    })
    expect(document.querySelector('[data-testid="pause-voice-active"]')).toBeTruthy()
    expect(document.querySelector('[data-testid="voice-mic-button"]')).toBeTruthy()
    mocks.voiceCallHangup.mockResolvedValue({ ...INITIAL_VOICE_STATUS, phase: 'idle' })
    await act(async () => {
      document.querySelector<HTMLElement>('[data-testid="pause-voice-hangup"]')!.click()
    })
    expect(mocks.voiceCallHangup).toHaveBeenCalled()
  })

})

describe('PauseMenu quick emulation controls', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    stubAnimate()
    useNetplayStore.setState({
      status: INITIAL_NETPLAY_STATUS,
      invite: null,
    })
    mocks.listSaveStates.mockResolvedValue([])
    mocks.isFullscreen.mockResolvedValue(false)
    mocks.getDiskState.mockResolvedValue({
      ejected: false,
      numImages: 2,
      currentIndex: 0,
      labels: ['FF7 Disc 1', 'FF7 Disc 2'],
    })
    mocks.switchDisk.mockResolvedValue({
      ejected: false,
      numImages: 2,
      currentIndex: 1,
      labels: ['FF7 Disc 1', 'FF7 Disc 2'],
    })
    mocks.getControllerPorts.mockResolvedValue([
      {
        port: 0,
        currentId: 1,
        choices: [
          { id: 1, label: 'GameCube Controller' },
          { id: 1281, label: 'Classic Controller' },
        ],
      },
    ])
    mocks.setControllerPortDevice.mockResolvedValue(true)
    mocks.listUserShaderPresets.mockResolvedValue([
      {
        id: 'user:p1',
        name: 'CRT Sala',
        description: '',
        baseSource: 'crt',
        baseName: 'crt',
        params: {},
        uses: 1,
        baseAvailable: true,
      },
    ])
    mocks.getRomShader.mockResolvedValue({
      sourcePath: null,
      fromRom: false,
      resolvedScope: 'none',
      systemId: 'psx',
      atRom: null,
      atSystem: null,
      atDefault: null,
    })
    mocks.setShader.mockResolvedValue(null)
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('mostra e aciona troca de disco, subtipo de controle e preset de shader salvo', async () => {
    const container = document.createElement('div')
    document.body.appendChild(container)
    const root = createRoot(container)
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })

    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <PauseMenu open romId="rom-ff7" onResume={() => {}} onQuit={() => {}} />
          </QueryClientProvider>
        </FluentProvider>,
      )
    })

    await vi.waitFor(async () => {
      await flush()
      expect(document.body.textContent).toContain('FF7 Disc 1')
      expect(document.body.textContent).toContain('GameCube Controller')
      expect(document.body.textContent).toContain('Preset de shader')
    })

    const buttons = Array.from(document.body.querySelectorAll('button'))
    const diskTrigger = buttons.find((b) => b.textContent?.includes('FF7 Disc 1'))
    expect(diskTrigger).toBeDefined()
    await act(async () => {
      diskTrigger!.click()
    })
    await flush()

    const disc2Item = Array.from(document.body.querySelectorAll('[role="menuitemradio"]')).find(
      (el) => el.textContent?.includes('FF7 Disc 2'),
    ) as HTMLElement | undefined
    expect(disc2Item).toBeDefined()
    await act(async () => {
      disc2Item!.click()
    })
    await flush()
    expect(mocks.switchDisk).toHaveBeenCalledWith(1)

    await act(async () => root.unmount())
    container.remove()
  })
})
