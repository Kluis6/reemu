// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type { BackgroundStatus } from '../lib/tauri'
import { useBackgroundRuntimeSync, useBackgroundStore } from './useBackgroundRuntime'
import { useClock } from './useClock'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let listener: ((status: BackgroundStatus) => void) | null = null

const mocks = vi.hoisted(() => ({
  getBackgroundStatus: vi.fn<() => Promise<BackgroundStatus>>(),
  setTrayLabels: vi.fn<(...args: unknown[]) => Promise<void>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    getBackgroundStatus: mocks.getBackgroundStatus,
    setTrayLabels: mocks.setTrayLabels,
    onBackgroundState: vi.fn(async (cb: (status: BackgroundStatus) => void) => {
      listener = cb
      return () => {
        listener = null
      }
    }),
  }
})

function Probe() {
  useBackgroundRuntimeSync()
  const inTray = useBackgroundStore((s) => s.inTray)
  const suspended = useBackgroundStore((s) => s.webviewSuspended)
  const caps = useBackgroundStore((s) => s.activeCapabilities)
  const clock = useClock()
  return (
    <div data-testid="probe">
      {`${inTray ? 'tray' : 'fg'}|${suspended ? 'suspended' : 'live'}|${caps.join(',')}|${clock}`}
    </div>
  )
}

describe('useBackgroundRuntimeSync & useClock', () => {
  beforeEach(() => {
    listener = null
    useBackgroundStore.getState().reset()
    mocks.getBackgroundStatus.mockReset()
    mocks.setTrayLabels.mockReset()
    mocks.setTrayLabels.mockResolvedValue()
    mocks.getBackgroundStatus.mockResolvedValue({
      inTray: false,
      webviewSuspended: false,
      activeCapabilities: [],
      workloads: [],
    })
  })

  it('syncs localized tray labels and reacts to tray suspension and active workloads', async () => {
    const host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)

    await act(async () => {
      root.render(<Probe />)
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(mocks.setTrayLabels).toHaveBeenCalled()
    expect(host.querySelector('[data-testid="probe"]')?.textContent).toContain('fg|live|')

    await act(async () => {
      listener?.({
        inTray: true,
        webviewSuspended: true,
        activeCapabilities: ['audio_output'],
        workloads: [
          {
            id: 1,
            kind: 'podcast_player',
            title: 'Podcast Ep. 99',
            capabilities: ['audio_output'],
            progress: 50,
          },
        ],
      })
    })

    expect(host.querySelector('[data-testid="probe"]')?.textContent).toContain(
      'tray|suspended|audio_output|',
    )

    await act(async () => root.unmount())
    host.remove()
  })
})
