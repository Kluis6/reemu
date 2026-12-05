// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import type { SystemSettings } from '../../lib/tauri'
import { SettingsSystem } from './SettingsSystem'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(Element.prototype as { animate?: unknown }).animate = undefined

const mocks = vi.hoisted(() => ({
  getSystemSettings: vi.fn<() => Promise<SystemSettings>>(),
  setCloseToTray: vi.fn<(enabled: boolean) => Promise<void>>(),
  setStartInTray: vi.fn<(enabled: boolean) => Promise<void>>(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    getSystemSettings: mocks.getSystemSettings,
    setCloseToTray: mocks.setCloseToTray,
    setStartInTray: mocks.setStartInTray,
    getHardwareInfo: vi.fn().mockResolvedValue({
      os: 'Windows 11',
      arch: 'x86_64',
      cpu: 'AMD Ryzen',
      cpuCores: 8,
      cpuThreads: 16,
      memoryBytes: 16 * 1024 ** 3,
      gpu: 'RTX',
      gpuBackend: 'Vulkan',
      gpuDriver: '560',
    }),
    getVideoConfig: vi.fn().mockResolvedValue({ integerScaling: false, hdr: 'off' }),
    getHdrStatus: vi.fn().mockResolvedValue({ supported: false, active: false }),
    getVsyncStatus: vi.fn().mockResolvedValue({ surface: false, canDisable: false, active: null, forced: false }),
    getRewindSettings: vi.fn().mockResolvedValue({ enabled: false, budgetMb: 128 }),
    raStatus: vi.fn().mockResolvedValue({
      connected: false,
      enabled: true,
      hardcore: false,
      unofficial: false,
      encore: false,
      username: null,
      displayName: null,
      avatarUrl: null,
      score: 0,
      scoreSoftcore: 0,
      linkedAlvanistaUsername: null,
    }),
  }
})

describe('SettingsSystem tray options', () => {
  beforeEach(() => {
    mocks.getSystemSettings.mockReset()
    mocks.setCloseToTray.mockReset()
    mocks.setStartInTray.mockReset()
    mocks.setCloseToTray.mockResolvedValue()
    mocks.setStartInTray.mockResolvedValue()
    mocks.getSystemSettings.mockResolvedValue({
      autostart: false,
      startFullscreen: false,
      minimizeToTray: true,
      closeToTray: false,
      startInTray: false,
    })
  })

  it('renders and persists startInTray and closeToTray preferences', async () => {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)

    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <MemoryRouter initialEntries={['/settings/sistema/opcoes']}>
              <SettingsSystem section="opcoes" />
            </MemoryRouter>
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    await act(async () => {
      await new Promise((r) => setTimeout(r, 30))
    })

    expect(host.textContent).toContain('Iniciar minimizado na bandeja')
    expect(host.textContent).toContain('Manter em segundo plano ao fechar')

    const findSwitch = (text: string) =>
      [...host.querySelectorAll('label')]
        .find((label) => label.textContent?.includes(text))
        ?.querySelector<HTMLInputElement>('input[type="checkbox"]')
    const startInTray = findSwitch('Iniciar minimizado na bandeja')
    const closeToTray = findSwitch('Manter em segundo plano ao fechar')
    expect(startInTray).toBeTruthy()
    expect(closeToTray).toBeTruthy()

    await act(async () => { startInTray!.click() })
    expect(mocks.setStartInTray).toHaveBeenCalledWith(true)

    await act(async () => { closeToTray!.click() })
    expect(mocks.setCloseToTray).toHaveBeenCalledWith(true)
    await act(async () => root.unmount())
    host.remove()
  })
})
