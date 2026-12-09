// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import type { RemotePlayStatus } from '../../lib/tauri'
import { SettingsRemotePlay } from './SettingsRemotePlay'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(Element.prototype as { animate?: unknown }).animate = undefined

function sampleStatus(): RemotePlayStatus {
  return {
    running: true,
    lanIp: '192.168.1.42',
    tvUrl: 'http://192.168.1.42:47990/tv',
    gamepadUrl: 'http://192.168.1.42:47990/gamepad',
    receiverUrl: 'http://192.168.1.42:47990/receiver',
    config: {
      enabled: true,
      hostName: 'ReEmu Sala',
      hostUuid: 'uuid-test',
      lanPort: 47990,
      moonlightEnabled: true,
      moonlightHttpPort: 47989,
      moonlightHttpsPort: 47984,
      moonlightRtspPort: 48010,
      chromecastEnabled: true,
      castAppId: '',
      inputMode: 'hybrid',
      reservePcPlayer1: false,
      resolution: 'p720',
      targetFps: 60,
      bitrateKbps: 12000,
      jpegQuality: 76,
      encoder: 'auto',
      pairedClients: [],
    },
    activePin: { code: '4821', remainingSecs: 150 },
    discoveredChromecasts: [
      {
        id: 'cc-1',
        name: 'TV da Sala',
        model: 'Chromecast with Google TV',
        host: '192.168.1.88',
        port: 8009,
        statusText: '',
      },
    ],
    activeCast: null,
    activeSessions: [],
    remoteGamepads: [
      { id: 'conn-1:0', name: 'LG-webOS-TV', peerIp: '192.168.1.50', port: 0 },
      { id: 'conn-2:0', name: 'Controle Wi-Fi', peerIp: '192.168.1.90', port: 1 },
    ],
    activeViewers: 1,
  }
}

const mocks = vi.hoisted(() => ({
  remotePlayStatus: vi.fn<() => Promise<RemotePlayStatus>>(),
  remotePlayUpdateConfig: vi.fn(),
  remotePlayGeneratePin: vi.fn(),
  remotePlayRevokeClient: vi.fn(),
  remotePlaySetGamepadPort: vi.fn(),
  remotePlayScanChromecasts: vi.fn(),
  remotePlayCastTo: vi.fn(),
  remotePlayStopCast: vi.fn(),
  onRemotePlayStatus: vi.fn(async () => () => {}),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    ...mocks,
  }
})

let host: HTMLDivElement
let unmount: (() => Promise<void>) | undefined

async function settle() {
  for (let i = 0; i < 5; i++) {
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0))
    })
  }
}

describe('SettingsRemotePlay', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    const st = sampleStatus()
    mocks.remotePlayStatus.mockResolvedValue(st)
    mocks.remotePlayUpdateConfig.mockImplementation(async (config) => ({
      ...st,
      config,
    }))
    mocks.remotePlaySetGamepadPort.mockImplementation(async (gamepadId: string, port: number) => ({
      ...st,
      remoteGamepads: st.remoteGamepads.map((g) => (g.id === gamepadId ? { ...g, port } : g)),
    }))
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = undefined
    }
    host?.remove()
    document.body.innerHTML = ''
  })

  it('renders LAN URLs, PIN, discovered Chromecasts and connected remote gamepads', async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)

    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <MemoryRouter>
              <SettingsRemotePlay />
            </MemoryRouter>
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    unmount = () => act(async () => root.unmount())
    await settle()

    const text = host.textContent ?? ''
    expect(text).toContain('http://192.168.1.42:47990/tv')
    expect(text).toContain('http://192.168.1.42:47990/gamepad')
    expect(text).toContain('4821')
    expect(text).toContain('TV da Sala')
    expect(text).toContain('Controle Wi-Fi')
  })

  it('renders vector QR codes with active PIN hint and allows reassigning remote gamepad ports', async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)

    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <MemoryRouter>
              <SettingsRemotePlay />
            </MemoryRouter>
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    unmount = () => act(async () => root.unmount())
    await settle()

    const qrImgs = host.querySelectorAll('[role="img"] svg path')
    expect(qrImgs.length).toBe(2)

    const selects = host.querySelectorAll('select')
    expect(selects.length).toBe(2)
    expect((selects[0] as HTMLSelectElement).value).toBe('0')
    expect((selects[1] as HTMLSelectElement).value).toBe('1')

    await act(async () => {
      const sel = selects[1] as HTMLSelectElement
      sel.value = '2'
      sel.dispatchEvent(new Event('change', { bubbles: true }))
    })
    await settle()

    expect(mocks.remotePlaySetGamepadPort).toHaveBeenCalledWith('conn-2:0', 2)
  })
})
