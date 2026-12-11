// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import type { AlvanistaStatus, PartnerNotification } from '../lib/tauri'
import { useGamepadStore } from '../stores/useGamepadStore'
import { useNotificationStore } from '../stores/useNotificationStore'
import { useRealtimeStore } from '../stores/useRealtimeStore'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const api = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn(),
  alvanistaConnect: vi.fn(),
  alvanistaNotificationsList: vi.fn(),
  alvanistaNotificationMarkRead: vi.fn(),
  alvanistaNotificationsMarkAllRead: vi.fn(),
  alvanistaOpenNotificationUrl: vi.fn(),
  alvanistaOpenSite: vi.fn(),
  alvanistaRealtimeState: vi.fn(),
}))

vi.mock('../lib/tauri', async (orig) => ({
  ...(await orig<typeof import('../lib/tauri')>()),
  ...api,
}))

import { NotificationBell } from './NotificationBell'

let host: HTMLDivElement
let unmount: () => Promise<void>

async function settle() {
  for (let i = 0; i < 6; i++) {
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
        <FluentProvider theme={webDarkTheme}>
          <MemoryRouter>
            <NotificationBell />
          </MemoryRouter>
        </FluentProvider>
      </QueryClientProvider>,
    ),
  )
  await settle()
  unmount = () => act(async () => root.unmount())
}

const notice = (id: string, read = false) => ({
  id,
  kind: 'notice' as const,
  title: 'Aviso',
  summary: 'texto',
  at: Date.now(),
  read,
})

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

const remote = (id: string, over: Partial<PartnerNotification> = {}): PartnerNotification => ({
  id,
  kind: 'social.comment',
  title: `kess comentou no seu post ${id}.`,
  body: 'Que run!',
  actorId: 'alva_kess',
  actorUsername: 'kess',
  actorAvatarUrl: 'https://cdn.alvanista.com/a/kess.png',
  imageUrl: null,
  webUrl: `https://www.alvanista.com/posts/${id}`,
  isRead: false,
  createdAt: new Date().toISOString(),
  ...over,
})

const bell = () => host.querySelector('button')!
const bodyButtons = () => [...document.body.querySelectorAll('button')]
const byText = (text: string) => bodyButtons().find((b) => b.textContent?.includes(text))
const tab = (name: string) =>
  [...document.body.querySelectorAll<HTMLButtonElement>('button[role="tab"]')]
    .find((button) => button.textContent?.startsWith(name))!

async function openDrawer() {
  await act(async () => bell().click())
  await settle()
}

beforeEach(() => {
  ;(Element.prototype as { animate?: unknown }).animate = undefined
  Object.values(api).forEach((f) => f.mockReset())
  api.alvanistaCachedStatus.mockRejectedValue('failed')
  api.alvanistaRealtimeState.mockRejectedValue('failed')
  api.alvanistaNotificationMarkRead.mockResolvedValue(undefined)
  api.alvanistaNotificationsMarkAllRead.mockResolvedValue(2)
  api.alvanistaOpenNotificationUrl.mockResolvedValue(undefined)
  api.alvanistaOpenSite.mockResolvedValue(undefined)
  api.alvanistaConnect.mockReturnValue(new Promise(() => {}))
  api.alvanistaNotificationsList.mockResolvedValue({
    items: [remote('n1'), remote('n2', { isRead: true, imageUrl: 'https://cdn.alvanista.com/badge.png' })],
    total: 2,
    unread: 1,
    page: 1,
    pageSize: 20,
  })
  useNotificationStore.setState({ items: [] })
  useGamepadStore.getState().setAll([])
  useRealtimeStore.getState().reset()
})

afterEach(async () => {
  await unmount()
  host.remove()
  document.body.innerHTML = ''
})

describe('NotificationBell', () => {
  it('is an icon-only button without a badge when nothing is unread', async () => {
    await mount()
    const btn = bell()
    expect(btn.getAttribute('aria-label')).toBe('Notificações')
    expect(btn.querySelector('.fui-CounterBadge')).toBeNull()
    // sem filhos de texto: o Fluent trata como botão só de ícone (centralizado)
    expect(btn.classList.contains('fui-Button--iconOnly') || !btn.textContent?.trim()).toBe(true)
  })

  it('puts the unread badge inside the icon slot, over the bell', async () => {
    useNotificationStore.setState({ items: [notice('a'), notice('b'), notice('c', true)] })
    await mount()
    const btn = bell()
    expect(btn.getAttribute('aria-label')).toBe('Notificações — 2 novas')
    const badge = btn.querySelector('.fui-CounterBadge')!
    expect(badge.textContent).toBe('2')
    // o badge e o sino ficam juntos no slot do ícone (antes ia como texto do
    // botão e empurrava o sino pro lado)
    const icon = btn.querySelector('.fui-Button__icon')!
    expect(icon.contains(badge)).toBe(true)
    expect(icon.querySelector('svg')).not.toBeNull()
  })

  it('caps the count at 9+', async () => {
    useNotificationStore.setState({ items: Array.from({ length: 12 }, (_, i) => notice(String(i))) })
    await mount()
    expect(host.querySelector('.fui-CounterBadge')!.textContent).toBe('9+')
  })

  it('hides the close button when a controller connects and still closes with Escape', async () => {
    await mount()
    await openDrawer()
    const closeButton = () => document.body.querySelector('button[data-overlay-close]')
    const pad = { guid: 'test-pad', name: 'Test controller' }
    expect(closeButton()).not.toBeNull()

    await act(async () => useGamepadStore.getState().add(pad))
    expect(closeButton()).toBeNull()
    await act(async () => useGamepadStore.getState().remove(pad.guid))
    expect(closeButton()).not.toBeNull()

    await act(async () => useGamepadStore.getState().add(pad))
    await act(async () => {
      tab('ReEmu').dispatchEvent(new KeyboardEvent('keydown', {
        key: 'Escape', code: 'Escape', bubbles: true, cancelable: true,
      }))
    })
    await settle()
    expect(tab('ReEmu')).toBeUndefined()
  })

  it('badge = local unread + Alvanista unread (only with the notifications scope)', async () => {
    useNotificationStore.setState({ items: [notice('a'), notice('b')] })
    useRealtimeStore.setState({ unreadNotifications: 3 })
    api.alvanistaCachedStatus.mockResolvedValue({ ...CONNECTED, scopes: ['profile:read'] })
    await mount()
    expect(host.querySelector('.fui-CounterBadge')!.textContent).toBe('2')
    await unmount()
    host.remove()

    api.alvanistaCachedStatus.mockResolvedValue(CONNECTED)
    await mount()
    expect(bell().getAttribute('aria-label')).toBe('Notificações — 5 novas')
    expect(host.querySelector('.fui-CounterBadge')!.textContent).toBe('5')
  })

  it('Alvanista tab: click marks read, opens the URL and closes the drawer', async () => {
    api.alvanistaCachedStatus.mockResolvedValue(CONNECTED)
    useRealtimeStore.setState({ unreadNotifications: 1 })
    await mount()
    await openDrawer()
    expect(api.alvanistaNotificationsList).toHaveBeenCalledWith({ page: 1, pageSize: 20, unreadOnly: false })
    expect(tab('ReEmu').getAttribute('aria-selected')).toBe('true')
    expect(byText('kess comentou no seu post n1.')).toBeUndefined()
    await act(async () => tab('Alvanista').click())
    const unreadItem = byText('kess comentou no seu post n1.')!
    expect(unreadItem.hasAttribute('data-unread')).toBe(true)
    expect(byText('kess comentou no seu post n2.')!.hasAttribute('data-unread')).toBe(false)
    // arte do aviso no lugar do avatar quando existe
    expect(document.body.querySelector('img[src="https://cdn.alvanista.com/badge.png"]')).toBeTruthy()
    expect(document.body.querySelector('img[src="https://cdn.alvanista.com/a/kess.png"]')).toBeTruthy()

    await act(async () => unreadItem.click())
    await settle()
    expect(api.alvanistaNotificationMarkRead).toHaveBeenCalledWith('n1')
    expect(api.alvanistaOpenNotificationUrl).toHaveBeenCalledWith('https://www.alvanista.com/posts/n1')
    expect(useRealtimeStore.getState().unreadNotifications).toBe(0)
    expect(byText('kess comentou no seu post n1.')).toBeUndefined()
  })

  it('"Marcar todas como lidas" calls the command; closing marks only the local notices', async () => {
    api.alvanistaCachedStatus.mockResolvedValue(CONNECTED)
    useNotificationStore.setState({ items: [notice('a')] })
    useRealtimeStore.setState({ unreadNotifications: 1 })
    await mount()
    await openDrawer()
    expect(tab('ReEmu').querySelector('.fui-CounterBadge')?.textContent).toBe('1')
    expect(tab('Alvanista').querySelector('.fui-CounterBadge')?.textContent).toBe('1')
    expect(byText('Aviso')).toBeDefined()

    // fechar NÃO marca as do Alvanista
    await act(async () => document.body.querySelector<HTMLButtonElement>('[data-overlay-close]')!.click())
    await settle()
    expect(useNotificationStore.getState().items.every((i) => i.read)).toBe(true)
    expect(api.alvanistaNotificationsMarkAllRead).not.toHaveBeenCalled()
    expect(api.alvanistaNotificationMarkRead).not.toHaveBeenCalled()

    await openDrawer()
    expect(tab('ReEmu').querySelector('.fui-CounterBadge')).toBeNull()
    await act(async () => tab('Alvanista').click())
    expect(byText('Aviso')).toBeUndefined()
    const markAll = byText('Marcar todas como lidas')!
    expect(markAll.querySelector('svg')).toBeNull()
    expect(byText('Abrir no Alvanista')!.querySelector('svg')).toBeNull()
    await act(async () => markAll.click())
    await settle()
    expect(api.alvanistaNotificationsMarkAllRead).toHaveBeenCalledTimes(1)
    expect(useRealtimeStore.getState().unreadNotifications).toBe(0)
    expect(tab('Alvanista').querySelector('.fui-CounterBadge')).toBeNull()
    expect(byText('kess comentou no seu post n1.')!.hasAttribute('data-unread')).toBe(false)
    expect(byText('Marcar todas como lidas')).toBeUndefined()
  })

  it('"Mostrar apenas não lidas" asks the server for unread only', async () => {
    api.alvanistaCachedStatus.mockResolvedValue(CONNECTED)
    await mount()
    await openDrawer()
    const sw = document.body.querySelector<HTMLInputElement>('input[role="switch"]')!
    expect(sw.closest('.fui-DrawerHeader')).not.toBeNull()
    expect(sw.closest('.fui-DrawerBody')).toBeNull()
    await act(async () => sw.click())
    await settle()
    expect(api.alvanistaNotificationsList).toHaveBeenLastCalledWith({ page: 1, pageSize: 20, unreadOnly: true })
  })

  it('without the notifications scope: consent row instead of the list, and "Abrir no Alvanista"', async () => {
    api.alvanistaCachedStatus.mockResolvedValue({ ...CONNECTED, scopes: ['profile:read'] })
    await mount()
    await openDrawer()
    await act(async () => tab('Alvanista').click())
    expect(api.alvanistaNotificationsList).not.toHaveBeenCalled()
    expect(document.body.textContent).toContain('Autorize as notificações')
    await act(async () => byText('Autorizar notificações e chat')!.click())
    expect(api.alvanistaConnect).toHaveBeenCalledWith('pt-BR', false, ['notifications', 'chat'])
    await act(async () => byText('Abrir no Alvanista')!.click())
    expect(api.alvanistaOpenSite).toHaveBeenCalledWith('notifications')
  })
})
