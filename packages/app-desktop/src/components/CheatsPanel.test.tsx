// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Cheat, RaStatus } from '../lib/tauri'
import { CheatsPanel } from './CheatsPanel'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const tauriMocks = vi.hoisted(() => ({
  listCheats: vi.fn<(romId: string) => Promise<Cheat[]>>(),
  raStatus: vi.fn<() => Promise<RaStatus>>(),
}))

vi.mock('../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../lib/tauri')>()
  return {
    ...actual,
    ...tauriMocks,
  }
})

async function flush() {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 20))
  })
}

describe('CheatsPanel', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    tauriMocks.raStatus.mockResolvedValue({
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
    })
  })

  it('exibe busca instantanea em listas grandes e filtra por nome ou codigo', async () => {
    const sample: Cheat[] = [
      { id: 1, romId: 'r1', description: 'Vidas infinitas', code: '7E0DBE09', enabled: false },
      { id: 2, romId: 'r1', description: 'Invencivel', code: '7E1497FF', enabled: true },
      { id: 3, romId: 'r1', description: 'Moedas maximas', code: '7E0DBF63', enabled: false },
      { id: 4, romId: 'r1', description: 'Pulo alto', code: '7E001902', enabled: false },
      { id: 5, romId: 'r1', description: 'Tempo infinito', code: '7E0F3109', enabled: false },
      { id: 6, romId: 'r1', description: 'Yoshi azul', code: '7E0DC102', enabled: false },
    ]
    tauriMocks.listCheats.mockResolvedValue(sample)

    const container = document.createElement('div')
    document.body.appendChild(container)
    const root = createRoot(container)
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })

    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <CheatsPanel romId="r1" />
          </QueryClientProvider>
        </FluentProvider>,
      )
    })

    await vi.waitFor(async () => {
      await flush()
      expect(container.textContent).toContain('Yoshi azul')
    })

    const searchInput = container.querySelector<HTMLInputElement>('input[type="search"]')
    expect(searchInput).not.toBeNull()

    await act(async () => {
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set
      setter?.call(searchInput, '7E1497FF')
      searchInput!.dispatchEvent(new Event('input', { bubbles: true }))
      searchInput!.dispatchEvent(new Event('change', { bubbles: true }))
    })
    await flush()

    expect(container.textContent).toContain('Invencivel')
    expect(container.textContent).not.toContain('Yoshi azul')
    expect(container.textContent).toContain('CC-BY-SA 4.0')

    await act(async () => root.unmount())
    container.remove()
  })
})
