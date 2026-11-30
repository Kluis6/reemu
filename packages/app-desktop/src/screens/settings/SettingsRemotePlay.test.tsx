// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import type { RemotePlayStatus } from '../../lib/tauri'
import { SettingsRemotePlay } from './SettingsRemotePlay'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(Element.prototype as { animate?: unknown }).animate = undefined

const sampleStatus: RemotePlayStatus = {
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
    { id: 'gp-1', name: 'Controle Wi-Fi', peerIp: '192.168.1.90', port: 0 },
  ],
  activeViewers: 1,
}

const mocks = vi.hoisted(() => ({
  remotePlayStatus: vi.fn<() => Promise<RemotePlayStatus>>(),
  remotePlayGeneratePin: vi.fn(),
  remotePlayScanChromecasts: vi.fn(),
  remotePlayCastTo: vi.fn(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    remotePlayStatus: mocks.remotePlayStatus,
    remotePlayGeneratePin: mocks.remotePlayGeneratePin,
    remotePlayScanChromecasts: mocks.remotePlayScanChromecasts,
    remotePlayCastTo: mocks.remotePlayCastTo,
    onRemotePlayStatus: vi.fn().mockResolvedValue(() => {}),
  }
})

describe('SettingsRemotePlay', () => {
  beforeEach(() => {
    mocks.remotePlayStatus.mockReset()
    mocks.remotePlayStatus.mockResolvedValue(sampleStatus)
  })

  it('renders LAN URLs, PIN, discovered Chromecasts and connected remote gamepads', async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const host = document.createElement('div')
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

    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 25))
    })

    const text = host.textContent ?? ''
    expect(text).toContain('http://192.168.1.42:47990/tv')
    expect(text).toContain('http://192.168.1.42:47990/gamepad')
    expect(text).toContain('4821')
    expect(text).toContain('TV da Sala')
    expect(text).toContain('Controle Wi-Fi')

    await act(async () => {
      root.unmount()
    })
    host.remove()
  })
})
