// @vitest-environment happy-dom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import type { AlvanistaStatus, RealtimeStateSnapshot } from '../../lib/tauri'
import { useRealtimeStore } from '../../stores/useRealtimeStore'
import { useToastStore } from '../../stores/useToastStore'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const api = vi.hoisted(() => ({
  alvanistaConnect: vi.fn(),
  alvanistaRealtimeState: vi.fn(),
  alvanistaSetRealtimePrefs: vi.fn(),
  alvanistaRealtimeReconnect: vi.fn(),
}))

vi.mock('../../lib/tauri', async (orig) => ({
  ...(await orig<typeof import('../../lib/tauri')>()),
  ...api,
}))

import { AlvanistaRealtimeSettings } from './AlvanistaRealtimeSettings'

const CONNECTED: AlvanistaStatus = {
  connected: true,
  username: 'toy',
  avatar_url: null,
  hero_url: null,
  bio: null,
  profile_url: null,
  offline: false,
  ended: false,
  card: null,
  fetched_at: null,
  connected_at: null,
  device_label: null,
  save_sync: null,
  scopes: ['profile:read', 'notifications', 'chat'],
}

const SNAP: RealtimeStateSnapshot = {
  streamConnected: true,
  selfId: 'alva_me',
  unreadNotifications: 0,
  unreadMessages: 0,
  onlineFriendIds: [],
  prefs: { toastsEnabled: true, toastsInGame: true },
}

let host: HTMLDivElement
let unmount: () => Promise<void>

async function settle() {
  for (let i = 0; i < 6; i++) {
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0))
    })
  }
}

async function mount(status: AlvanistaStatus = CONNECTED) {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  await act(async () =>
    root.render(
      <QueryClientProvider client={qc}>
        <AlvanistaRealtimeSettings status={status} />
      </QueryClientProvider>,
    ),
  )
  await settle()
  unmount = () => act(async () => root.unmount())
}

const switches = () => [...host.querySelectorAll<HTMLInputElement>('input[role="switch"]')]
const byText = (text: string) =>
  [...host.querySelectorAll('button')].find((b) => b.textContent?.includes(text))

beforeEach(() => {
  Object.values(api).forEach((f) => f.mockReset())
  api.alvanistaRealtimeState.mockResolvedValue(SNAP)
  api.alvanistaRealtimeReconnect.mockResolvedValue(undefined)
  api.alvanistaConnect.mockReturnValue(new Promise(() => {}))
  api.alvanistaSetRealtimePrefs.mockImplementation(async (patch) => ({
    ...useRealtimeStore.getState().prefs,
    ...patch,
  }))
  useRealtimeStore.getState().reset()
  useToastStore.setState({ queue: [] })
})

afterEach(async () => {
  await unmount()
  host.remove()
})

describe('AlvanistaRealtimeSettings', () => {
  it('shows the live status and both switches bound to alvanista_set_realtime_prefs', async () => {
    await mount()
    expect(host.textContent).toContain('Notificações e chat')
    expect(host.textContent).toContain('Conectado: avisos e mensagens chegam em tempo real.')
    expect(host.textContent).toContain('Mostrar avisos do Alvanista')
    expect(host.textContent).toContain('Mostrar avisos durante o jogo')
    const [enabled, inGame] = switches()
    expect(enabled.checked).toBe(true)
    expect(inGame.checked).toBe(true)

    await act(async () => inGame.click())
    await settle()
    expect(api.alvanistaSetRealtimePrefs).toHaveBeenLastCalledWith({ toastsInGame: false })
    expect(useRealtimeStore.getState().prefs).toEqual({ toastsEnabled: true, toastsInGame: false })

    await act(async () => enabled.click())
    await settle()
    expect(api.alvanistaSetRealtimePrefs).toHaveBeenLastCalledWith({ toastsEnabled: false })
    // sem avisos, o "durante o jogo" fica desligado e travado
    expect(switches()[1].disabled).toBe(true)
  })

  it('a failed save puts the switch back and toasts the error', async () => {
    api.alvanistaSetRealtimePrefs.mockRejectedValue('failed')
    await mount()
    await act(async () => switches()[0].click())
    await settle()
    expect(useRealtimeStore.getState().prefs.toastsEnabled).toBe(true)
    expect(switches()[0].checked).toBe(true)
    expect(useToastStore.getState().queue.some((t) => t.variant === 'Error')).toBe(true)
  })

  it('stream down: offline status and Reconectar', async () => {
    api.alvanistaRealtimeState.mockResolvedValue({ ...SNAP, streamConnected: false })
    await mount()
    expect(host.textContent).toContain('Sem conexão em tempo real com o Alvanista no momento.')
    await act(async () => byText('Reconectar')!.click())
    expect(api.alvanistaRealtimeReconnect).toHaveBeenCalledTimes(1)
  })

  it('missing scopes: consent button asks for notifications and chat; no switches without any scope', async () => {
    await mount({ ...CONNECTED, scopes: ['profile:read'] })
    expect(switches()).toHaveLength(0)
    await act(async () => byText('Autorizar notificações e chat')!.click())
    expect(api.alvanistaConnect).toHaveBeenCalledWith('pt-BR', false, ['notifications', 'chat'])
  })

  it('renders nothing when not connected to Alvanista', async () => {
    await mount({ ...CONNECTED, connected: false, scopes: [] })
    expect(host.textContent).toBe('')
  })
})
