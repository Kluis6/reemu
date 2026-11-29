// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import { PowerMenuDialog } from './PowerMenuDialog'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(Element.prototype as { animate?: unknown }).animate = undefined

const mocks = vi.hoisted(() => ({
  enterTray: vi.fn<() => Promise<void>>(),
  quitApp: vi.fn<() => Promise<void>>(),
  restartSystem: vi.fn<() => Promise<void>>(),
  shutdownSystem: vi.fn<() => Promise<void>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    enterTray: mocks.enterTray,
    quitApp: mocks.quitApp,
    restartSystem: mocks.restartSystem,
    shutdownSystem: mocks.shutdownSystem,
  }
})

describe('PowerMenuDialog', () => {
  beforeEach(() => {
    mocks.enterTray.mockReset()
    mocks.quitApp.mockReset()
    mocks.restartSystem.mockReset()
    mocks.shutdownSystem.mockReset()
  })

  it('offers sending ReEmu to background tray and closes menu on success', async () => {
    mocks.enterTray.mockResolvedValue()
    const onOpenChange = vi.fn()
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const host = document.createElement('div')
    document.body.appendChild(host)
    const root = createRoot(host)

    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <PowerMenuDialog open onOpenChange={onOpenChange} />
          </QueryClientProvider>
        </FluentProvider>,
      )
    })

    const buttons = Array.from(document.body.querySelectorAll('button'))
    const trayBtn = buttons.find((b) =>
      b.textContent?.toLowerCase().includes('segundo plano'),
    )
    expect(trayBtn).toBeTruthy()

    await act(async () => {
      trayBtn!.click()
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(mocks.enterTray).toHaveBeenCalledTimes(1)
    expect(onOpenChange).toHaveBeenCalledWith(false)

    await act(async () => root.unmount())
    host.remove()
  })
})
