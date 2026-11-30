// @vitest-environment happy-dom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type {
  PartnerMessage,
  PartnerNotification,
  RealtimeEvent,
  RealtimeStateSnapshot,
} from '../lib/tauri'
import { TYPING_TTL_MS, useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore } from '../stores/useToastStore'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const listeners = vi.hoisted(() => ({
  event: null as ((ev: RealtimeEvent) => void) | null,
  state: null as ((s: RealtimeStateSnapshot) => void) | null,
}))

const api = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn(),
  alvanistaRealtimeState: vi.fn(),
  alvanistaRealtimeSetLanguage: vi.fn(),
  alvanistaNotificationMarkRead: vi.fn(),
  alvanistaOpenNotificationUrl: vi.fn(),
  alvanistaChatConversations: vi.fn(),
  onAlvanistaRealtimeEvent: vi.fn((cb: (ev: RealtimeEvent) => void) => {
    listeners.event = cb
    return Promise.resolve(() => {
      listeners.event = null
    })
  }),
  onAlvanistaRealtimeState: vi.fn((cb: (s: RealtimeStateSnapshot) => void) => {
    listeners.state = cb
    return Promise.resolve(() => {
      listeners.state = null
    })
  }),
}))

vi.mock('../lib/tauri', async (orig) => ({
  ...(await orig<typeof import('../lib/tauri')>()),
  ...api,
}))

import { useAlvanistaRealtimeEvents } from './useAlvanistaRealtime'

const SNAP: RealtimeStateSnapshot = {
  streamConnected: true,
  selfId: 'alva_me',
  unreadNotifications: 2,
  unreadMessages: 1,
  onlineFriendIds: ['alva_kess'],
  prefs: { toastsEnabled: true, toastsInGame: true },
}

const NOTIF: PartnerNotification = {
  id: 'n1',
  kind: 'social.comment',
  title: 'kess comentou no seu post.',
  body: 'Que run!',
  actorId: 'alva_kess',
  actorUsername: 'kess',
  actorAvatarUrl: null,
  imageUrl: null,
  webUrl: 'https://www.alvanista.com/posts/1',
  isRead: false,
  createdAt: '2026-11-30T12:00:00Z',
}

const MSG = (over: Partial<PartnerMessage> = {}): PartnerMessage => ({
  id: 7,
  messageId: 'm7',
  senderId: 'alva_kess',
  senderUsername: 'kess',
  senderAvatarUrl: null,
  recipientId: 'alva_me',
  body: 'Bora jogar?',
  isRead: false,
  isSystem: false,
  deleted: false,
  createdAt: '2026-11-30T12:00:00Z',
  ...over,
})

let host: HTMLDivElement
let unmount: () => Promise<void>

function Harness() {
  useAlvanistaRealtimeEvents()
  const loc = useLocation()
  return <span data-testid="location">{loc.pathname + loc.search}</span>
}

const currentLocation = () => host.querySelector('[data-testid="location"]')!.textContent

async function settle() {
  for (let i = 0; i < 5; i++) {
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0))
    })
  }
}

async function mount() {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  await act(async () =>
    root.render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={['/']}>
          <Harness />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  )
  await settle()
  unmount = () => act(async () => root.unmount())
}

const emit = (ev: RealtimeEvent) => act(async () => listeners.event!(ev))
const toasts = () => useToastStore.getState().queue

beforeEach(() => {
  Object.values(api).forEach((f) => 'mockClear' in f && f.mockClear())
  api.alvanistaRealtimeState.mockResolvedValue(SNAP)
  api.alvanistaRealtimeSetLanguage.mockResolvedValue(undefined)
  api.alvanistaNotificationMarkRead.mockResolvedValue(undefined)
  api.alvanistaOpenNotificationUrl.mockResolvedValue(undefined)
  api.alvanistaChatConversations.mockResolvedValue({
    items: [],
    total: 0,
    unreadTotal: 0,
    page: 1,
    pageSize: 30,
  })
  useRealtimeStore.getState().reset()
  useToastStore.setState({ queue: [] })
  window.location.hash = ''
})

afterEach(async () => {
  await unmount()
  host.remove()
  window.location.hash = ''
  vi.useRealTimers()
})

describe('useAlvanistaRealtimeEvents', () => {
  it('loads the snapshot, tells Rust the UI language and follows state events', async () => {
    await mount()
    expect(api.alvanistaRealtimeSetLanguage).toHaveBeenCalledWith('pt-BR')
    expect(useRealtimeStore.getState()).toMatchObject({ loaded: true, selfId: 'alva_me', unreadNotifications: 2 })
    await act(async () => listeners.state!({ ...SNAP, unreadMessages: 4 }))
    expect(useRealtimeStore.getState().unreadMessages).toBe(4)
  })

  it('notification: toast with the ready title and "Ver", which opens the URL and marks it read', async () => {
    await mount()
    await emit({ eventType: 'notification', notification: NOTIF })
    expect(toasts()).toHaveLength(1)
    const toast = toasts()[0]
    expect(toast).toMatchObject({ title: 'kess comentou no seu post.', message: 'Que run!' })
    expect(toast.action?.label).toBe('Ver')
    await act(async () => toast.action!.onClick())
    expect(api.alvanistaOpenNotificationUrl).toHaveBeenCalledWith('https://www.alvanista.com/posts/1')
    expect(api.alvanistaNotificationMarkRead).toHaveBeenCalledWith('n1')
  })

  it('no toast at all when "Mostrar avisos do Alvanista" is off', async () => {
    api.alvanistaRealtimeState.mockResolvedValue({ ...SNAP, prefs: { toastsEnabled: false, toastsInGame: true } })
    await mount()
    await emit({ eventType: 'notification', notification: NOTIF })
    await emit({ eventType: 'new_message', message: MSG() })
    expect(toasts()).toHaveLength(0)
  })

  it('during a game: no toast with "durante o jogo" off; informative toast (no Reply) with it on', async () => {
    api.alvanistaRealtimeState.mockResolvedValue({ ...SNAP, prefs: { toastsEnabled: true, toastsInGame: false } })
    await mount()
    window.location.hash = '#/play/42'
    await emit({ eventType: 'notification', notification: NOTIF })
    await emit({ eventType: 'new_message', message: MSG() })
    expect(toasts()).toHaveLength(0)

    await act(async () => listeners.state!({ ...SNAP, prefs: { toastsEnabled: true, toastsInGame: true } }))
    await emit({ eventType: 'new_message', message: MSG({ id: 8 }) })
    expect(toasts()).toHaveLength(1)
    expect(toasts()[0].title).toBe('Mensagem de kess')
    // "Responder" tiraria a pessoa da partida
    expect(toasts()[0].action).toBeUndefined()
  })

  it('new message from someone else: "Mensagem de" toast whose Reply opens the conversation', async () => {
    await mount()
    await emit({ eventType: 'new_message', message: MSG() })
    expect(toasts()).toHaveLength(1)
    expect(toasts()[0]).toMatchObject({ title: 'Mensagem de kess', message: 'Bora jogar?' })
    expect(toasts()[0].action?.label).toBe('Responder')
    await act(async () => toasts()[0].action!.onClick())
    expect(currentLocation()).toBe('/mensagens?c=alva_kess')
  })

  it('no toast for my own message, a deleted one, or the conversation already on screen', async () => {
    await mount()
    await emit({ eventType: 'new_message', message: MSG({ senderId: 'alva_me', recipientId: 'alva_kess' }) })
    await emit({ eventType: 'new_message', message: MSG({ id: 9, deleted: true }) })
    useRealtimeStore.getState().setOpenConversation('alva_kess')
    await emit({ eventType: 'new_message', message: MSG({ id: 10 }) })
    expect(toasts()).toHaveLength(0)
    // outra conversa continua avisando
    await emit({ eventType: 'new_message', message: MSG({ id: 11, senderId: 'alva_rex', senderUsername: 'rex' }) })
    expect(toasts().map((t) => t.title)).toEqual(['Mensagem de rex'])
  })

  it('system messages get a localized placeholder instead of the empty body', async () => {
    await mount()
    await emit({ eventType: 'new_message', message: MSG({ isSystem: true, body: '' }) })
    expect(toasts()[0].message).toBe('Enviou um conteúdo que só aparece no site do Alvanista.')
  })

  it('typing shows for ~5 s and a message from that person clears it', async () => {
    await mount()
    vi.useFakeTimers()
    await emit({ eventType: 'typing', typing: { userId: 'alva_kess', username: 'kess' } })
    expect(useRealtimeStore.getState().typing.alva_kess?.username).toBe('kess')
    await act(async () => vi.advanceTimersByTime(TYPING_TTL_MS + 10))
    expect(useRealtimeStore.getState().typing.alva_kess).toBeUndefined()

    await emit({ eventType: 'typing', typing: { userId: 'alva_kess', username: 'kess' } })
    await emit({ eventType: 'new_message', message: MSG({ id: 12 }) })
    expect(useRealtimeStore.getState().typing.alva_kess).toBeUndefined()
    // o próprio "digitando" (outra aba) não aparece
    await emit({ eventType: 'typing', typing: { userId: 'alva_me', username: 'me' } })
    expect(useRealtimeStore.getState().typing.alva_me).toBeUndefined()
  })

  it('message_read by my own account re-reads the conversations so the unread count corrects', async () => {
    await mount()
    await emit({ eventType: 'message_read', messageRead: { readerId: 'alva_me', threadWith: 'alva_kess' } })
    await settle()
    expect(api.alvanistaChatConversations).toHaveBeenCalledWith({ page: 1, pageSize: 30 })
  })

  it('resync (events lost on the way) re-reads the snapshot and the conversations', async () => {
    await mount()
    api.alvanistaRealtimeState.mockClear()
    await emit({ eventType: 'resync' })
    await settle()
    expect(api.alvanistaRealtimeState).toHaveBeenCalledTimes(1)
    expect(api.alvanistaChatConversations).toHaveBeenCalledWith({ page: 1, pageSize: 30 })
    expect(toasts()).toHaveLength(0)
  })
})
