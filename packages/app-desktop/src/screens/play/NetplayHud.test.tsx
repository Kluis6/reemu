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
import { NetplayHud } from './NetplayHud'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  getNetplaySettings: vi.fn(),
  onNetplaySettingsChanged: vi.fn(() => () => {}),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    getNetplaySettings: mocks.getNetplaySettings,
    onNetplaySettingsChanged: mocks.onNetplaySettingsChanged,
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
      romOfferDefault: false,
    })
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

    await act(async () => {
      useNetplayStore.setState({
        status: {
          ...INITIAL_NETPLAY_STATUS,
          phase: 'connecting',
          transfer: { received: 512, total: 1024 },
          transferKind: 'rom',
        },
      })
    })
    expect(hud!.textContent).toContain('Recebendo o jogo: 50%')
  })

  it('renders nothing when show_hud is off', async () => {
    mocks.getNetplaySettings.mockResolvedValue({
      inputDelay: 0,
      relayOnly: false,
      showHud: false,
      romOfferDefault: false,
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
})
