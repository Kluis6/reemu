// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from '../i18n'
import { resetTypingThrottle } from '../lib/realtimeChat'
import type {
  AlvanistaStatus,
  FileDropEvent,
  PartnerChatThread,
  PartnerMessage,
  PartnerMessageQuote,
  RealtimeEvent,
  RealtimeStateSnapshot,
} from '../lib/tauri'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore } from '../stores/useToastStore'
import { INITIAL_VOICE_STATUS, useVoiceStore } from '../stores/useVoiceStore'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const listeners = vi.hoisted(() => ({
  event: null as ((ev: RealtimeEvent) => void) | null,
  drop: null as ((ev: FileDropEvent) => void) | null,
}))

const api = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn(),
  alvanistaConnect: vi.fn(),
  alvanistaRealtimeState: vi.fn(),
  alvanistaRealtimeSetLanguage: vi.fn(),
  alvanistaChatConversations: vi.fn(),
  alvanistaChatThread: vi.fn(),
  alvanistaChatMarkRead: vi.fn(),
  alvanistaChatSend: vi.fn(),
  alvanistaChatDeleteMessage: vi.fn(),
  alvanistaChatTyping: vi.fn(),
  alvanistaFriends: vi.fn(),
  alvanistaOpenSite: vi.fn(),
  voiceCanCall: vi.fn(),
  alvanistaChatUploadImage: vi.fn(),
  alvanistaStageChatImage: vi.fn(),
  alvanistaOpenChatImage: vi.fn(),
  pickChatImage: vi.fn(),
  onWindowFileDrop: vi.fn((cb: (ev: FileDropEvent) => void) => {
    listeners.drop = cb
    return Promise.resolve(() => {
      listeners.drop = null
    })
  }),
  onAlvanistaRealtimeEvent: vi.fn((cb: (ev: RealtimeEvent) => void) => {
    listeners.event = cb
    return Promise.resolve(() => {
      listeners.event = null
    })
  }),
  onAlvanistaRealtimeState: vi.fn(() => Promise.resolve(() => {})),
}))

vi.mock('../lib/tauri', async (orig) => ({
  ...(await orig<typeof import('../lib/tauri')>()),
  ...api,
}))

import { useAlvanistaRealtimeEvents } from '../hooks/useAlvanistaRealtime'
import { ALVANISTA_CACHED_KEY } from '../hooks/useEffectiveProfile'
import { Messages } from './Messages'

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
  scopes: ['profile:read', 'notifications', 'chat', 'friends:read'],
}

const IMG = 'https://cdn.alvanista.com/content-images/0c7e/1764460000-ab12cd34-rs.webp'

const SNAP: RealtimeStateSnapshot = {
  streamConnected: true,
  selfId: 'alva_me',
  unreadNotifications: 0,
  unreadMessages: 2,
  onlineFriendIds: ['alva_kess'],
  prefs: { toastsEnabled: true, toastsInGame: true },
}

const msg = (id: number, from: 'kess' | 'me', body: string, over: Partial<PartnerMessage> = {}): PartnerMessage => ({
  id,
  messageId: `m${id}`,
  senderId: from === 'kess' ? 'alva_kess' : 'alva_me',
  senderUsername: from,
  senderAvatarUrl: null,
  recipientId: from === 'kess' ? 'alva_me' : 'alva_kess',
  body,
  isRead: from === 'me',
  isSystem: false,
  deleted: false,
  createdAt: new Date(Date.UTC(2026, 10, 30, 12, 0, id)).toISOString(),
  ...over,
})

const thread = (items: PartnerMessage[], over: Partial<PartnerChatThread> = {}): PartnerChatThread => ({
  otherId: 'alva_kess',
  otherUsername: 'kess',
  otherAvatarUrl: null,
  online: true,
  isFriend: true,
  items,
  total: items.length,
  page: 1,
  pageSize: 30,
  ...over,
})

function Harness() {
  useAlvanistaRealtimeEvents()
  return (
    <Routes>
      <Route path="/mensagens" element={<Messages />} />
    </Routes>
  )
}

let host: HTMLDivElement
let unmount: () => Promise<void>

async function settle() {
  for (let i = 0; i < 8; i++) {
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0))
    })
  }
}

async function mount(entry: string) {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  await act(async () =>
    root.render(
      <QueryClientProvider client={qc}>
        <FluentProvider theme={webDarkTheme}>
          <MemoryRouter initialEntries={[entry]}>
            <Harness />
          </MemoryRouter>
        </FluentProvider>
      </QueryClientProvider>,
    ),
  )
  await settle()
  unmount = () => act(async () => root.unmount())
  return qc
}

const bubbles = () =>
  [...host.querySelectorAll('[data-testid="chat-message"]')].map((el) => el.textContent ?? '')
const byText = (text: string) =>
  [...document.body.querySelectorAll('button')].find((b) => b.textContent?.includes(text))
// O React Query avisa os observadores num `setTimeout(0)`: espera a tela.
async function emit(ev: RealtimeEvent) {
  await act(async () => listeners.event!(ev))
  await settle()
}

async function type(text: string) {
  const ta = host.querySelector('textarea')!
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(ta, text)
    ta.dispatchEvent(new Event('input', { bubbles: true }))
  })
}

async function pressEnter() {
  const ta = host.querySelector('textarea')!
  await act(async () => {
    ta.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))
  })
}

beforeEach(() => {
  ;(Element.prototype as { animate?: unknown }).animate = undefined
  Object.values(api).forEach((f) => f.mockClear())
  resetTypingThrottle()
  api.alvanistaCachedStatus.mockResolvedValue(CONNECTED)
  api.alvanistaRealtimeState.mockResolvedValue(SNAP)
  api.alvanistaRealtimeSetLanguage.mockResolvedValue(undefined)
  api.alvanistaChatMarkRead.mockResolvedValue(undefined)
  api.alvanistaChatTyping.mockResolvedValue(undefined)
  api.alvanistaFriends.mockResolvedValue([])
  api.alvanistaChatDeleteMessage.mockResolvedValue(undefined)
  api.alvanistaOpenSite.mockResolvedValue(undefined)
  api.alvanistaOpenChatImage.mockResolvedValue(undefined)
  api.pickChatImage.mockResolvedValue(null)
  api.alvanistaConnect.mockReturnValue(new Promise(() => {}))
  api.alvanistaChatConversations.mockResolvedValue({
    items: [
      {
        otherId: 'alva_kess',
        otherUsername: 'kess',
        otherAvatarUrl: null,
        online: true,
        unreadCount: 2,
        lastMessage: msg(2, 'kess', 'Bora jogar?'),
      },
      {
        otherId: 'alva_rex',
        otherUsername: 'rex',
        otherAvatarUrl: null,
        online: false,
        unreadCount: 0,
        lastMessage: { ...msg(1, 'me', 'valeu'), recipientId: 'alva_rex' },
      },
    ],
    total: 2,
    unreadTotal: 2,
    page: 1,
    pageSize: 30,
  })
  api.alvanistaChatThread.mockResolvedValue(
    thread([msg(2, 'me', 'tudo e vc?'), msg(1, 'kess', 'oi')]),
  )
  useRealtimeStore.getState().reset()
  useToastStore.setState({ queue: [] })
  useVoiceStore.setState({ status: INITIAL_VOICE_STATUS })
  api.voiceCanCall.mockResolvedValue(true)
})

afterEach(async () => {
  await unmount()
  host.remove()
  document.body.innerHTML = ''
})

describe('Messages', () => {
  it('does not show the previous account’s thread while the new account loads', async () => {
    const qc = await mount('/mensagens?c=alva_kess')
    expect(bubbles()).toHaveLength(2)

    api.alvanistaChatThread.mockReturnValueOnce(new Promise(() => {}))
    await act(async () => {
      qc.setQueryData(ALVANISTA_CACHED_KEY, { ...CONNECTED, username: 'other-account' })
    })
    await settle()

    expect(api.alvanistaChatThread).toHaveBeenCalledTimes(2)
    expect(bubbles()).toHaveLength(0)
  })

  it('lists conversations with unread counts and previews and opens one', async () => {
    await mount('/mensagens')
    expect(api.alvanistaChatConversations).toHaveBeenCalledWith({ page: 1, pageSize: 30 })
    const kess = host.querySelector<HTMLButtonElement>('[data-testid="conversation-alva_kess"]')!
    expect(kess.getAttribute('aria-label')).toBe('Conversa com kess, 2 mensagens novas')
    expect(kess.textContent).not.toContain('Online')
    expect(kess.textContent).toContain('Bora jogar?')
    expect(kess.querySelector('.fui-CounterBadge')!.textContent).toBe('2')
    const rex = host.querySelector('[data-testid="conversation-alva_rex"]')!
    expect(rex.textContent).toContain('Você: valeu')
    expect(host.querySelector('[aria-label="Painel de conversa"] h2')?.textContent).toBe('Selecione um contato para conversar')

    await act(async () => kess.click())
    await settle()
    expect(api.alvanistaChatThread).toHaveBeenCalledWith('alva_kess', { page: 1, pageSize: 30 })
    expect(bubbles()).toHaveLength(2)
    expect(host.querySelector('[data-testid="conversation-alva_kess"]')?.getAttribute('aria-current')).toBe('true')
    expect(host.querySelector('[data-testid="conversation-alva_rex"]')).toBeTruthy()
    expect(host.querySelector('[aria-label="Painel de conversa"] h2')?.textContent).toBe('kess')
  })

  it('opens a Gamer who has not started a conversation, alongside existing conversations', async () => {
    api.alvanistaFriends.mockResolvedValue([
      { id: 'alva_kess', username: 'kess', avatarUrl: null, online: true },
      { id: 'alva_new', username: 'new', avatarUrl: null, online: false },
    ])
    await mount('/mensagens')
    expect(host.querySelectorAll('[data-testid="conversation-alva_kess"]')).toHaveLength(1)
    const contact = host.querySelector<HTMLButtonElement>('[data-testid="conversation-alva_new"]')!
    expect(contact.textContent).toContain('Sem mensagens')
    await act(async () => contact.click())
    await settle()
    expect(api.alvanistaChatThread).toHaveBeenCalledWith('alva_new', { page: 1, pageSize: 30 })
    expect(host.querySelector('[aria-label="Voltar para os contatos"]')).toBeNull()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="conversation-alva_kess"]')!.click())
    await settle()
    expect(api.alvanistaChatThread).toHaveBeenLastCalledWith('alva_kess', { page: 1, pageSize: 30 })
  })

  it('asks for the chat scope when it is missing', async () => {
    api.alvanistaCachedStatus.mockResolvedValue({ ...CONNECTED, scopes: ['profile:read'] })
    await mount('/mensagens')
    expect(api.alvanistaChatConversations).not.toHaveBeenCalled()
    expect(host.textContent).toContain('Autorize o chat')
    await act(async () => byText('Autorizar notificações e chat')!.click())
    expect(api.alvanistaConnect).toHaveBeenCalledWith('pt-BR', false, ['notifications', 'chat'])
  })

  it('thread: oldest on top, marked read on open, live messages appended once and marked read', async () => {
    await mount('/mensagens?c=alva_kess')
    expect(bubbles()[0]).toContain('oi')
    expect(bubbles()[1]).toContain('tudo e vc?')
    expect(api.alvanistaChatMarkRead).toHaveBeenCalledTimes(1)
    expect(api.alvanistaChatMarkRead).toHaveBeenCalledWith('alva_kess')

    const live = msg(3, 'kess', 'partiu?')
    await emit({ eventType: 'new_message', message: live })
    await settle()
    await emit({ eventType: 'new_message', message: live })
    await settle()
    expect(bubbles()).toHaveLength(3)
    expect(bubbles()[2]).toContain('partiu?')
    // nova mensagem com a conversa aberta: lida de novo, sem aviso
    expect(api.alvanistaChatMarkRead).toHaveBeenCalledTimes(2)
    expect(useToastStore.getState().queue).toHaveLength(0)
    // e a lista de conversas é relida para o contador do Rust voltar certo
    expect(api.alvanistaChatConversations).toHaveBeenCalled()
  })

  it('send: optimistic bubble, reconciled with the echo and the response without duplicates', async () => {
    let resolveSend!: (m: PartnerMessage) => void
    api.alvanistaChatSend.mockReturnValue(new Promise((res) => (resolveSend = res)))
    await mount('/mensagens?c=alva_kess')

    await type('  Bora!  ')
    await pressEnter()
    expect(api.alvanistaChatSend).toHaveBeenCalledWith('alva_kess', 'Bora!')
    expect(host.querySelector('textarea')!.value).toBe('')
    expect(bubbles()).toHaveLength(3)
    expect(bubbles()[2]).toContain('Enviando…')

    // o eco do stream chega antes da resposta
    const sent = msg(50, 'me', 'Bora!', { isRead: false })
    await emit({ eventType: 'new_message', message: sent })
    expect(bubbles().filter((b) => b.includes('Bora!'))).toHaveLength(1)
    expect(bubbles().join()).not.toContain('Enviando…')

    await act(async () => resolveSend(sent))
    await settle()
    expect(bubbles().filter((b) => b.includes('Bora!'))).toHaveLength(1)
    expect(bubbles()).toHaveLength(3)
  })

  it('send failure: friendly text with retry; typing is throttled', async () => {
    api.alvanistaChatSend.mockRejectedValueOnce('offline')
    await mount('/mensagens?c=alva_kess')
    await type('o')
    await type('oi')
    expect(api.alvanistaChatTyping).toHaveBeenCalledTimes(1)
    await pressEnter()
    await settle()
    expect(bubbles()[2]).toContain('Não enviada: Sem conexão com o Alvanista.')

    api.alvanistaChatSend.mockResolvedValueOnce(msg(60, 'me', 'oi'))
    await act(async () => byText('Tentar de novo')!.click())
    await settle()
    expect(api.alvanistaChatSend).toHaveBeenCalledTimes(2)
    expect(bubbles()).toHaveLength(3)
    expect(bubbles().join()).not.toContain('Não enviada')
  })

  it('deletes my own message after confirming, and follows deletes from the stream', async () => {
    await mount('/mensagens?c=alva_kess')
    const del = host.querySelector<HTMLButtonElement>('button[aria-label="Apagar mensagem"]')!
    // só nas minhas
    expect(host.querySelectorAll('button[aria-label="Apagar mensagem"]')).toHaveLength(1)
    await act(async () => del.click())
    await settle()
    expect(document.body.textContent).toContain('Apagar esta mensagem?')
    const confirm = [...document.body.querySelectorAll('.fui-DialogActions button')].find(
      (b) => b.textContent === 'Apagar',
    ) as HTMLButtonElement
    await act(async () => confirm.click())
    await settle()
    expect(api.alvanistaChatDeleteMessage).toHaveBeenCalledWith(2)
    expect(bubbles()[1]).toContain('Mensagem apagada')

    await emit({
      eventType: 'delete_message',
      deleteMessage: { messageId: 1, deletedBy: 'alva_kess', senderId: 'alva_kess', recipientId: 'alva_me' },
    })
    expect(bubbles()[0]).toContain('Mensagem apagada')
  })

  it('placeholders for system and deleted messages; not connected Gamers cannot write', async () => {
    api.alvanistaChatThread.mockResolvedValue(
      thread(
        [msg(2, 'kess', '', { isSystem: true }), msg(1, 'kess', '', { deleted: true })],
        { isFriend: false },
      ),
    )
    await mount('/mensagens?c=alva_kess')
    expect(bubbles()[0]).toContain('Mensagem apagada')
    expect(bubbles()[1]).toContain('Este conteúdo só aparece no site do Alvanista.')
    await act(async () => byText('Abrir no Alvanista')!.click())
    expect(api.alvanistaOpenSite).toHaveBeenCalledWith('chat')
    expect(host.textContent).toContain('Vocês precisam ser Gamers conectados para conversar.')
    expect(host.querySelector('textarea')!.disabled).toBe(true)
  })

  it('draws a voice call line for each outcome instead of the site-only placeholder', async () => {
    const line = (id: number, outcome: string, duration_s: number) =>
      msg(id, 'kess', 'Chamada de voz', {
        isSystem: true,
        metadata: { kind: 'voice_call', call_id: `c${id}`, outcome, duration_s },
      })
    api.alvanistaChatThread.mockResolvedValue(
      thread([line(3, 'declined', 0), line(2, 'missed', 0), line(1, 'answered', 125)]),
    )
    await mount('/mensagens?c=alva_kess')
    const lines = [...host.querySelectorAll('[data-testid="call-line"]')].map((e) => e.textContent)
    expect(lines).toEqual(['Ligação de voz, 3 min', 'Ligação perdida', 'Ligação recusada'])
    expect(host.textContent).not.toContain('só aparece no site')
  })

  it('puts the call button in the thread header only when voice is on', async () => {
    await mount('/mensagens?c=alva_kess')
    expect(host.querySelector('[data-testid="voice-call-button"]')).toBeNull()
    await unmount()
    host.remove()
    useVoiceStore.setState({ status: { ...INITIAL_VOICE_STATUS, phase: 'idle' } })
    await mount('/mensagens?c=alva_kess')
    expect(host.querySelector('[data-testid="voice-call-button"]')).not.toBeNull()
    // Sem o escopo `voice` o servidor não responde: o botão fica e leva ao consentimento.
    expect(api.voiceCanCall).not.toHaveBeenCalled()
  })

  it('shows "digitando…" in the header while the other person types', async () => {
    await mount('/mensagens?c=alva_kess')
    await emit({ eventType: 'typing', typing: { userId: 'alva_kess', username: 'kess' } })
    expect(host.querySelector('[aria-live="polite"]')!.textContent).toBe('digitando…')
  })

  it('shows pictures from the chat inline and opens one bigger', async () => {
    api.alvanistaChatThread.mockResolvedValue(
      thread([
        msg(2, 'kess', `olha\n![Imagem](${IMG})`),
        msg(1, 'kess', '![x](https://evil.example/track.gif)'),
      ]),
    )
    await mount('/mensagens?c=alva_kess')
    const imgs = host.querySelectorAll<HTMLImageElement>('[data-testid="chat-message"] img')
    expect(imgs).toHaveLength(1)
    expect(imgs[0].getAttribute('src')).toBe(IMG)
    expect(bubbles()[1]).toContain('olha')
    // markdown para fora do Alvanista fica como texto, sem buscar nada
    expect(bubbles()[0]).toContain('![x](https://evil.example/track.gif)')

    await act(async () => imgs[0].closest('button')!.click())
    await settle()
    const viewer = document.body.querySelector<HTMLImageElement>('.fui-DialogSurface img')!
    expect(viewer.getAttribute('src')).toBe(IMG)
    await act(async () => byText('Abrir no navegador')!.click())
    expect(api.alvanistaOpenChatImage).toHaveBeenCalledWith(IMG)
  })

  it('attaches a picture with the paperclip and sends text and picture in one message', async () => {
    const path = 'C:\\Users\\toy\\Pictures\\print.png'
    api.pickChatImage.mockResolvedValue(path)
    let resolveUpload!: (v: { url: string }) => void
    api.alvanistaChatUploadImage.mockReturnValue(new Promise((res) => (resolveUpload = res)))
    api.alvanistaChatSend.mockResolvedValue(msg(70, 'me', `veja\n![Imagem](${IMG})`))
    await mount('/mensagens?c=alva_kess')

    const attach = host.querySelector<HTMLButtonElement>('button[aria-label="Anexar imagem"]')!
    expect(attach.textContent).toBe('')
    await act(async () => attach.click())
    await settle()
    expect(api.pickChatImage).toHaveBeenCalled()
    expect(host.querySelector('[data-testid="chat-attachment"]')!.textContent).toContain('print.png')

    await type('veja')
    const send = host.querySelector<HTMLButtonElement>('button[aria-label="Enviar"]')!
    expect(send.textContent).toBe('')
    await act(async () => send.click())
    expect(api.alvanistaChatUploadImage).toHaveBeenCalledWith(path)
    expect(host.textContent).toContain('Enviando imagem…')
    expect(api.alvanistaChatSend).not.toHaveBeenCalled()

    await act(async () => resolveUpload({ url: IMG }))
    await settle()
    expect(api.alvanistaChatSend).toHaveBeenCalledWith('alva_kess', `veja\n![Imagem](${IMG})`)
    expect(host.querySelector('[data-testid="chat-attachment"]')).toBeNull()
    expect(host.querySelector('textarea')!.value).toBe('')
  })

  it('a dropped picture is attached; a failed upload keeps it and says why', async () => {
    api.alvanistaChatUploadImage.mockRejectedValue('email_not_verified')
    await mount('/mensagens?c=alva_kess')
    expect(listeners.drop).toBeTruthy()

    await act(async () => listeners.drop!({ type: 'enter', paths: ['C:\\fotos\\a.webp'] }))
    expect(host.querySelector('[data-testid="chat-drop-overlay"]')).toBeTruthy()
    await act(async () =>
      listeners.drop!({ type: 'drop', paths: ['C:\\roms\\game.sfc', 'C:\\fotos\\a.webp'] }),
    )
    expect(host.querySelector('[data-testid="chat-drop-overlay"]')).toBeNull()
    expect(host.querySelector('[data-testid="chat-attachment"]')!.textContent).toContain('a.webp')

    await pressEnter()
    await settle()
    expect(api.alvanistaChatSend).not.toHaveBeenCalled()
    const toast = useToastStore.getState().queue.at(-1)!
    expect(toast.message).toBe('A imagem não foi enviada.')
    expect(toast.detail).toContain('Verifique o e-mail')
    expect(host.querySelector('[data-testid="chat-attachment"]')).toBeTruthy()

    // um arquivo que não é imagem não anexa
    await act(async () =>
      host.querySelector<HTMLButtonElement>('button[aria-label="Tirar a imagem"]')!.click(),
    )
    await act(async () => listeners.drop!({ type: 'drop', paths: ['C:\\roms\\game.sfc'] }))
    expect(host.querySelector('[data-testid="chat-attachment"]')).toBeNull()
    expect(useToastStore.getState().queue.at(-1)!.message).toContain('Só dá para anexar imagens')
  })

  it('a picture shows as "Imagem" in the conversation preview', async () => {
    api.alvanistaChatConversations.mockResolvedValue({
      items: [
        {
          otherId: 'alva_kess',
          otherUsername: 'kess',
          otherAvatarUrl: null,
          online: false,
          unreadCount: 1,
          lastMessage: msg(5, 'kess', `![Imagem](${IMG})`),
        },
      ],
      total: 1,
      unreadTotal: 1,
      page: 1,
      pageSize: 30,
    })
    await mount('/mensagens')
    const card = host.querySelector('[data-testid="conversation-alva_kess"]')!
    expect(card.textContent).toContain('\u{1F4F7} Imagem')
    expect(card.textContent).not.toContain('cdn.alvanista.com')
  })

  it('pastes an image from the clipboard via Ctrl+V and attaches it to the composer', async () => {
    const stagedPath = 'C:\\Temp\\reemu-chat-paste\\colada-1.png'
    api.alvanistaStageChatImage.mockResolvedValue(stagedPath)
    await mount('/mensagens?c=alva_kess')

    const textarea = host.querySelector('textarea')!
    const pngBytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])
    const file = new File([pngBytes], 'clipboard.png', { type: 'image/png' })
    const pasteEvent = new Event('paste', { bubbles: true, cancelable: true })
    Object.defineProperty(pasteEvent, 'clipboardData', {
      value: {
        items: [{ kind: 'file', type: 'image/png', getAsFile: () => file }],
        files: [file],
      },
    })

    await act(async () => {
      textarea.dispatchEvent(pasteEvent)
    })
    await settle()

    expect(api.alvanistaStageChatImage).toHaveBeenCalledTimes(1)
    expect(host.querySelector('[data-testid="chat-attachment"]')!.textContent).toContain('colada-1.png')
  })

  describe('reply to a message', () => {
    const quoteOf = (id: number, over: Partial<PartnerMessageQuote> = {}): PartnerMessageQuote => ({
      id,
      senderId: 'alva_kess',
      body: 'oi',
      hasImage: false,
      deleted: false,
      ...over,
    })
    const realClipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard')
    const realScrollIntoView = (HTMLElement.prototype as { scrollIntoView?: unknown }).scrollIntoView
    afterEach(() => {
      if (realClipboard) Object.defineProperty(navigator, 'clipboard', realClipboard)
      else delete (navigator as { clipboard?: unknown }).clipboard
      ;(HTMLElement.prototype as { scrollIntoView?: unknown }).scrollIntoView = realScrollIntoView
    })
    const rows = () => [...host.querySelectorAll<HTMLElement>('[data-testid="chat-message"]')]
    const replyBtn = (i: number) => rows()[i].querySelector<HTMLButtonElement>('button[aria-label="Responder"]')
    const strip = () => host.querySelector('[data-testid="chat-reply-strip"]')
    const click = async (el: Element | null | undefined) => {
      await act(async () => (el as HTMLElement).click())
      await settle()
    }
    const openMenuKey = async (row: Element) => {
      await act(async () => {
        row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }))
      })
      await settle()
    }

    it('shows the quote with author and excerpt, a picture marker, the deleted line and no author when purged', async () => {
      api.alvanistaChatThread.mockResolvedValue(
        thread([
          msg(14, 'kess', 'sem autor', { replyTo: quoteOf(1, { senderId: '', body: 'antigo' }) }),
          msg(13, 'me', 'apagada', { replyTo: quoteOf(7, { body: '', deleted: true }) }),
          msg(12, 'kess', 'foto', { replyTo: quoteOf(2, { senderId: 'alva_me', body: '', hasImage: true }) }),
          msg(11, 'me', 'com texto', { replyTo: quoteOf(1, { body: 'oi' }) }),
          msg(2, 'me', 'tudo e vc?'),
          msg(1, 'kess', 'oi'),
        ]),
      )
      await mount('/mensagens?c=alva_kess')
      const quotes = [...host.querySelectorAll('[data-testid="chat-quote"]')].map((q) => q.textContent)
      expect(quotes).toEqual([
        'Ir para a mensagem originalkessoi',
        'Ir para a mensagem originalVocê\u{1F4F7} Imagem',
        'kessMensagem apagada',
        'Ir para a mensagem originalantigo',
      ])
      // a apagada não é botão; as outras levam à original
      const all = [...host.querySelectorAll('[data-testid="chat-quote"]')]
      expect(all.map((q) => q.tagName)).toEqual(['BUTTON', 'BUTTON', 'DIV', 'BUTTON'])
    })

    it('Responder opens the strip, the send carries the id and the strip goes away; without reply it keeps two arguments', async () => {
      api.alvanistaChatSend.mockResolvedValue(msg(50, 'me', 'Bora', { replyTo: quoteOf(1) }))
      await mount('/mensagens?c=alva_kess')
      await click(replyBtn(0))
      expect(strip()!.textContent).toContain('Respondendo a kess')
      expect(strip()!.textContent).toContain('oi')
      const ta = host.querySelector('textarea')!
      const described = host.querySelector('#' + CSS.escape(ta.getAttribute('aria-describedby')!))!
      // só o texto da tira descreve o campo: nem a tira inteira, nem o botão de cancelar
      const cancel = host.querySelector('button[aria-label="Cancelar resposta"]')!
      expect(described).not.toBe(strip())
      expect(described.tagName).toBe('SPAN')
      expect(strip()!.contains(described)).toBe(true)
      expect(described.contains(cancel)).toBe(false)
      expect(described.textContent).toContain('Respondendo a kess')
      expect(document.activeElement).toBe(ta)

      await type('Bora')
      await pressEnter()
      await settle()
      expect(api.alvanistaChatSend).toHaveBeenCalledWith('alva_kess', 'Bora', 1)
      expect(strip()).toBeNull()
      expect(host.querySelector('textarea')!.hasAttribute('aria-describedby')).toBe(false)
      expect(host.querySelectorAll('[data-testid="chat-quote"]')).toHaveLength(1)

      api.alvanistaChatSend.mockResolvedValue(msg(51, 'me', 'solto'))
      await type('solto')
      await pressEnter()
      await settle()
      expect(api.alvanistaChatSend).toHaveBeenLastCalledWith('alva_kess', 'solto')
      expect(api.alvanistaChatSend.mock.calls.at(-1)).toHaveLength(2)

      // a minha mensagem: "à sua mensagem"
      await click(replyBtn(1))
      expect(strip()!.textContent).toContain('Respondendo à sua mensagem')
      // como um clique ou a tecla Enter: o foco está no X quando ele age
      const x = host.querySelector<HTMLElement>('button[aria-label="Cancelar resposta"]')!
      x.focus()
      expect(document.activeElement).toBe(x)
      await click(x)
      expect(strip()).toBeNull()
      expect(document.activeElement).toBe(host.querySelector('textarea'))
    })

    it('a failed reply is retried with the same id', async () => {
      api.alvanistaChatSend.mockRejectedValueOnce('offline')
      await mount('/mensagens?c=alva_kess')
      await click(replyBtn(0))
      await type('Bora')
      await pressEnter()
      await settle()
      expect(bubbles()[2]).toContain('Não enviada')
      expect(bubbles()[2]).toContain('oi')
      api.alvanistaChatSend.mockResolvedValueOnce(msg(60, 'me', 'Bora', { replyTo: quoteOf(1) }))
      await click(byText('Tentar de novo'))
      expect(api.alvanistaChatSend).toHaveBeenNthCalledWith(1, 'alva_kess', 'Bora', 1)
      expect(api.alvanistaChatSend).toHaveBeenNthCalledWith(2, 'alva_kess', 'Bora', 1)
    })

    it('reply_not_found: its own line, no quote, the strip goes away and the retry has no quote', async () => {
      api.alvanistaChatSend.mockRejectedValueOnce('reply_not_found')
      await mount('/mensagens?c=alva_kess')
      await click(replyBtn(0))
      await type('Bora')
      await pressEnter()
      await settle()
      expect(bubbles()[2]).toContain(
        'Não enviada: A mensagem que você estava respondendo não existe mais. Envie de novo sem a citação.',
      )
      expect(strip()).toBeNull()
      expect(host.querySelectorAll('[data-testid="chat-quote"]')).toHaveLength(0)
      api.alvanistaChatSend.mockResolvedValueOnce(msg(61, 'me', 'Bora'))
      await click(byText('Tentar de novo'))
      expect(api.alvanistaChatSend).toHaveBeenLastCalledWith('alva_kess', 'Bora')
      expect(api.alvanistaChatSend.mock.calls.at(-1)).toHaveLength(2)
    })

    it('delete_message of the original removes the strip and keeps the draft; the quotes lose their text for good', async () => {
      api.alvanistaChatThread.mockResolvedValue(
        thread([msg(3, 'me', 'citei', { replyTo: quoteOf(1) }), msg(1, 'kess', 'oi')]),
      )
      await mount('/mensagens?c=alva_kess')
      await click(replyBtn(0))
      await type('rascunho')
      expect(strip()).not.toBeNull()
      await emit({
        eventType: 'delete_message',
        deleteMessage: { messageId: 1, deletedBy: 'alva_kess', senderId: 'alva_kess', recipientId: 'alva_me' },
      })
      expect(strip()).toBeNull()
      expect(host.querySelector('textarea')!.value).toBe('rascunho')
      expect(host.querySelector('[data-testid="chat-quote"]')!.textContent).toBe('kessMensagem apagada')
      // um eco tardio de uma citação da mesma original não traz o texto de volta
      await emit({ eventType: 'new_message', message: msg(9, 'kess', 'tarde', { replyTo: quoteOf(1) }) })
      const texts = [...host.querySelectorAll('[data-testid="chat-quote"]')].map((q) => q.textContent)
      expect(texts).toEqual(['kessMensagem apagada', 'kessMensagem apagada'])
    })

    it('switching conversation clears the strip, and a send finishing later stays in its own conversation', async () => {
      let resolveSend!: (m: PartnerMessage) => void
      api.alvanistaChatSend.mockReturnValue(new Promise((res) => (resolveSend = res)))
      api.alvanistaChatThread.mockImplementation((id: string) =>
        Promise.resolve(
          id === 'alva_rex'
            ? thread([{ ...msg(1, 'me', 'valeu'), recipientId: 'alva_rex' }], {
                otherId: 'alva_rex',
                otherUsername: 'rex',
              })
            : thread([msg(2, 'me', 'tudo e vc?'), msg(1, 'kess', 'oi')]),
        ),
      )
      await mount('/mensagens?c=alva_kess')
      await click(replyBtn(0))
      await type('Bora')
      await pressEnter()
      // outra reply aberta em kess, e a mudança de conversa
      await click(replyBtn(0))
      expect(strip()).not.toBeNull()
      await click(host.querySelector('[data-testid="conversation-alva_rex"]'))
      expect(strip()).toBeNull()
      await type('rascunho do rex')

      await act(async () => resolveSend(msg(50, 'me', 'Bora', { replyTo: quoteOf(1) })))
      await settle()
      expect(bubbles()).toHaveLength(1)
      expect(bubbles()[0]).toContain('valeu')
      expect(host.querySelector('textarea')!.value).toBe('rascunho do rex')
      expect(strip()).toBeNull()

      await click(host.querySelector('[data-testid="conversation-alva_kess"]'))
      expect(bubbles().filter((b) => b.includes('Bora'))).toHaveLength(1)
      expect(bubbles().join()).not.toContain('Enviando…')
    })

    it('the menu key (contextmenu event) opens the menu with Responder, Copiar texto and, on mine, Apagar mensagem', async () => {
      const write = vi.fn().mockResolvedValue(undefined)
      Object.defineProperty(navigator, 'clipboard', { value: { writeText: write }, configurable: true })
      api.alvanistaChatThread.mockResolvedValue(
        thread([msg(2, 'me', `minha\n![Imagem](${IMG})`), msg(1, 'kess', 'oi')]),
      )
      await mount('/mensagens?c=alva_kess')
      await openMenuKey(rows()[0])
      const items = () =>
        [...document.body.querySelectorAll('.fui-DialogSurface [data-testid^="chat-menu-"]')].map(
          (b) => b.textContent,
        )
      expect(document.body.textContent).toContain('Opções da mensagem')
      expect(items()).toEqual(['Responder', 'Copiar texto'])
      await click(document.body.querySelector('[data-testid="chat-menu-copy"]'))
      expect(write).toHaveBeenCalledWith('oi')

      await openMenuKey(rows()[1])
      expect(items()).toEqual(['Responder', 'Copiar texto', 'Apagar mensagem'])
      await click(document.body.querySelector('[data-testid="chat-menu-copy"]'))
      expect(write).toHaveBeenLastCalledWith('minha')
      await openMenuKey(rows()[1])
      await click(document.body.querySelector('[data-testid="chat-menu-delete"]'))
      expect(document.body.textContent).toContain('Apagar esta mensagem?')
      await openMenuKey(rows()[0])
      await click(document.body.querySelector('[data-testid="chat-menu-reply"]'))
      expect(strip()!.textContent).toContain('Respondendo a kess')
    })

    it('system, deleted, pending messages and a conversation without friendship have no Responder', async () => {
      api.alvanistaChatThread.mockResolvedValue(
        thread([
          msg(3, 'kess', '', { isSystem: true }),
          msg(2, 'kess', '', { deleted: true }),
          msg(1, 'kess', 'oi'),
        ]),
      )
      api.alvanistaChatSend.mockReturnValue(new Promise(() => {}))
      await mount('/mensagens?c=alva_kess')
      expect(rows().map((_, i) => Boolean(replyBtn(i)))).toEqual([true, false, false])
      await type('pendente')
      await pressEnter()
      expect(rows().map((_, i) => Boolean(replyBtn(i)))).toEqual([true, false, false, false])
      await openMenuKey(rows()[2])
      expect(document.body.querySelector('.fui-DialogSurface')).toBeNull()
      await unmount()
      host.remove()

      api.alvanistaChatThread.mockResolvedValue(thread([msg(1, 'kess', 'oi')], { isFriend: false }))
      await mount('/mensagens?c=alva_kess')
      expect(replyBtn(0)).toBeNull()
      await openMenuKey(rows()[0])
      expect(document.body.querySelector('[data-testid="chat-menu-reply"]')).toBeNull()
    })

    const confirmBtn = () =>
      [...document.body.querySelectorAll('.fui-DialogActions button')].find(
        (b) => b.textContent === 'Apagar',
      ) as HTMLButtonElement
    const cancelBtn = () =>
      [...document.body.querySelectorAll('.fui-DialogActions button')].find(
        (b) => b.textContent === 'Cancelar',
      ) as HTMLButtonElement
    const frame = async () => {
      await act(async () => {
        await new Promise((r) => setTimeout(r, 40))
      })
    }

    it('focus comes back after the delete confirmation, from the menu and from the Delete button', async () => {
      await mount('/mensagens?c=alva_kess')
      const log = host.querySelector<HTMLElement>('[role="log"]')!
      // menu -> Apagar -> Cancelar: volta ao primeiro botão da bolha (Responder)
      await openMenuKey(rows()[1])
      await click(document.body.querySelector('[data-testid="chat-menu-delete"]'))
      await click(cancelBtn())
      await frame()
      expect(document.activeElement).toBe(rows()[1].querySelector('[data-reply-btn]'))
      // menu -> Apagar -> confirmar: os botões somem, o foco vai para a conversa
      await openMenuKey(rows()[1])
      await click(document.body.querySelector('[data-testid="chat-menu-delete"]'))
      await click(confirmBtn())
      await frame()
      expect(bubbles()[1]).toContain('Mensagem apagada')
      expect(document.activeElement).toBe(log)
    })

    it('after a delete the focus goes to the conversation even when the frame runs before the render', async () => {
      const realRaf = window.requestAnimationFrame
      window.requestAnimationFrame = ((cb: FrameRequestCallback) => {
        queueMicrotask(() => cb(0))
        return 0
      }) as typeof window.requestAnimationFrame
      try {
        await mount('/mensagens?c=alva_kess')
        const log = host.querySelector<HTMLElement>('[role="log"]')!
        const del = rows()[1].querySelector<HTMLElement>('[data-delete-btn]')!
        await click(del)
        await click(confirmBtn())
        await frame()
        expect(bubbles()[1]).toContain('Mensagem apagada')
        expect(document.activeElement).toBe(log)
      } finally {
        window.requestAnimationFrame = realRaf
      }
    })

    it('focus returns from the direct Delete button as well', async () => {
      await mount('/mensagens?c=alva_kess')
      const del = rows()[1].querySelector<HTMLButtonElement>('[data-delete-btn]')!
      await click(del)
      await click(cancelBtn())
      await frame()
      expect(document.activeElement).toBe(del)
      await click(del)
      await click(confirmBtn())
      await frame()
      expect(document.activeElement).toBe(host.querySelector('[role="log"]'))
    })

    it('a row has data-nav-menu exactly when it has a menu', async () => {
      api.alvanistaChatThread.mockResolvedValue(
        thread([msg(3, 'kess', '', { isSystem: true }), msg(2, 'kess', '', { deleted: true }), msg(1, 'kess', 'oi')]),
      )
      api.alvanistaChatSend.mockReturnValue(new Promise(() => {}))
      await mount('/mensagens?c=alva_kess')
      expect(rows().map((r) => r.hasAttribute('data-nav-menu'))).toEqual([true, false, false])
      await type('pendente')
      await pressEnter()
      expect(rows().map((r) => r.hasAttribute('data-nav-menu'))).toEqual([true, false, false, true])
    })

    it('Esc in the field cancels the reply, keeps the text and the focus; without a strip it does nothing', async () => {
      await mount('/mensagens?c=alva_kess')
      const esc = async (cancelable = true) => {
        const ta = host.querySelector('textarea')!
        const ev = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable })
        await act(async () => {
          ta.dispatchEvent(ev)
        })
        return ev
      }
      await click(replyBtn(0))
      await type('rascunho')
      const ev = await esc()
      expect(strip()).toBeNull()
      expect(ev.defaultPrevented).toBe(true)
      expect(host.querySelector('textarea')!.value).toBe('rascunho')
      expect(document.activeElement).toBe(host.querySelector('textarea'))
      const again = await esc()
      expect(again.defaultPrevented).toBe(false)
      expect(host.querySelector('textarea')!.value).toBe('rascunho')
    })

    it('the quote button is named by the action and its visible content, without a hard-coded label', async () => {
      api.alvanistaChatThread.mockResolvedValue(
        thread([msg(3, 'me', 'citei', { replyTo: quoteOf(1) }), msg(1, 'kess', 'oi')]),
      )
      await mount('/mensagens?c=alva_kess')
      const btn = host.querySelector<HTMLElement>('button[data-testid="chat-quote"]')!
      expect(btn.hasAttribute('aria-label')).toBe(false)
      const ids = btn.getAttribute('aria-labelledby')!.split(' ')
      const name = ids.map((id) => document.getElementById(id)!.textContent).join(' ')
      expect(name).toBe('Ir para a mensagem original kess oi')
    })

    it('the strip goes away when the friendship ends', async () => {
      await mount('/mensagens?c=alva_kess')
      await click(replyBtn(0))
      expect(strip()).not.toBeNull()
      api.alvanistaChatThread.mockResolvedValue(
        thread([msg(2, 'me', 'tudo e vc?'), msg(1, 'kess', 'oi')], { isFriend: false }),
      )
      await emit({ eventType: 'friend_event' })
      expect(host.querySelector('textarea')!.disabled).toBe(true)
      expect(strip()).toBeNull()
    })

    it('upload held: a reply cancelled meanwhile is sent without a reply id', async () => {
      let resolveUpload!: (v: { url: string }) => void
      api.alvanistaChatUploadImage.mockReturnValue(new Promise((res) => (resolveUpload = res)))
      api.alvanistaChatSend.mockResolvedValue(msg(70, 'me', `veja\n![Imagem](${IMG})`))
      api.pickChatImage.mockResolvedValue('C:\\fotos\\a.png')
      await mount('/mensagens?c=alva_kess')
      await click(host.querySelector('button[aria-label="Anexar imagem"]'))
      await click(replyBtn(0))
      await type('veja')
      await click(host.querySelector('button[aria-label="Enviar"]'))
      await click(host.querySelector('button[aria-label="Cancelar resposta"]'))
      expect(strip()).toBeNull()
      await act(async () => resolveUpload({ url: IMG }))
      await settle()
      expect(api.alvanistaChatSend).toHaveBeenCalledTimes(1)
      expect(api.alvanistaChatSend.mock.calls[0]).toHaveLength(2)
      expect(host.querySelectorAll('[data-testid="chat-quote"]')).toHaveLength(0)
    })

    it('upload held: a delete of the original meanwhile leaves no deleted text and no reply id', async () => {
      let resolveUpload!: (v: { url: string }) => void
      api.alvanistaChatUploadImage.mockReturnValue(new Promise((res) => (resolveUpload = res)))
      api.alvanistaChatSend.mockRejectedValue('offline')
      api.pickChatImage.mockResolvedValue('C:\\fotos\\a.png')
      await mount('/mensagens?c=alva_kess')
      await click(host.querySelector('button[aria-label="Anexar imagem"]'))
      await click(replyBtn(0))
      await type('veja')
      await click(host.querySelector('button[aria-label="Enviar"]'))
      await emit({
        eventType: 'delete_message',
        deleteMessage: { messageId: 1, deletedBy: 'alva_kess', senderId: 'alva_kess', recipientId: 'alva_me' },
      })
      expect(strip()).toBeNull()
      expect(host.textContent).not.toContain('Respondendo a kess')
      await act(async () => resolveUpload({ url: IMG }))
      await settle()
      expect(api.alvanistaChatSend).toHaveBeenCalledTimes(1)
      expect(api.alvanistaChatSend.mock.calls[0]).toHaveLength(2)
      // a mensagem falhou, e nenhuma citação (nem a apagada) aparece nela
      expect(bubbles().at(-1)).toContain('Não enviada')
      expect([...host.querySelectorAll('[data-testid="chat-quote"]')].map((q) => q.textContent)).toEqual([])
    })

    it('the open menu acts on the live message: a deleted one is not copied', async () => {
      const write = vi.fn().mockResolvedValue(undefined)
      Object.defineProperty(navigator, 'clipboard', { value: { writeText: write }, configurable: true })
      await mount('/mensagens?c=alva_kess')
      await openMenuKey(rows()[0])
      expect(document.body.querySelector('[data-testid="chat-menu-copy"]')).not.toBeNull()
      await emit({
        eventType: 'delete_message',
        deleteMessage: { messageId: 1, deletedBy: 'alva_kess', senderId: 'alva_kess', recipientId: 'alva_me' },
      })
      expect(document.body.querySelector('[data-testid="chat-menu-copy"]')).toBeNull()
      expect(document.body.querySelector('[data-testid="chat-menu-reply"]')).toBeNull()
      expect(write).not.toHaveBeenCalled()
    })

    it('a menu whose message is deleted under it closes, clears its state and gives focus back', async () => {
      await mount('/mensagens?c=alva_kess')
      await openMenuKey(rows()[0])
      expect(document.body.querySelector('[data-testid="chat-menu-reply"]')).not.toBeNull()
      await emit({
        eventType: 'delete_message',
        deleteMessage: { messageId: 1, deletedBy: 'alva_kess', senderId: 'alva_kess', recipientId: 'alva_me' },
      })
      await new Promise((r) => setTimeout(r, 40))
      expect(document.body.querySelector('[data-testid="chat-menu-reply"]')).toBeNull()
      expect(document.activeElement).not.toBe(document.body)
      expect(host.querySelector('[role="log"]')!.contains(document.activeElement)).toBe(true)
    })

    it('a menu that lost every action does not reopen when the action comes back', async () => {
      api.alvanistaChatThread.mockResolvedValue(thread([msg(1, 'kess', `![Imagem](${IMG})`)]))
      await mount('/mensagens?c=alva_kess')
      await openMenuKey(rows()[0])
      expect(document.body.querySelector('[data-testid="chat-menu-reply"]')).not.toBeNull()
      api.alvanistaChatThread.mockResolvedValue(thread([msg(1, 'kess', `![Imagem](${IMG})`)], { isFriend: false }))
      await emit({ eventType: 'friend_event' })
      await new Promise((r) => setTimeout(r, 40))
      expect(document.body.querySelector('[data-testid="chat-menu-reply"]')).toBeNull()
      expect(document.activeElement).not.toBe(document.body)
      api.alvanistaChatThread.mockResolvedValue(thread([msg(1, 'kess', `![Imagem](${IMG})`)]))
      await emit({ eventType: 'friend_event' })
      expect(document.body.querySelector('[data-testid="chat-menu-reply"]')).toBeNull()
    })

    it('X during an image upload leaves the focus on the conversation, not on body', async () => {
      api.alvanistaChatUploadImage.mockReturnValue(new Promise(() => {}))
      api.pickChatImage.mockResolvedValue('C:\\fotos\\a.png')
      await mount('/mensagens?c=alva_kess')
      await click(host.querySelector('button[aria-label="Anexar imagem"]'))
      await click(replyBtn(0))
      await type('veja')
      await click(host.querySelector('button[aria-label="Enviar"]'))
      expect(host.querySelector('textarea')!.disabled).toBe(true)
      const x = host.querySelector<HTMLElement>('button[aria-label="Cancelar resposta"]')!
      x.focus()
      await click(x)
      expect(strip()).toBeNull()
      expect(document.activeElement).toBe(host.querySelector('[role="log"]'))
    })

    it('Copiar texto says it worked, and says when the clipboard refuses', async () => {
      const write = vi.fn().mockResolvedValueOnce(undefined).mockRejectedValueOnce(new Error('denied'))
      Object.defineProperty(navigator, 'clipboard', { value: { writeText: write }, configurable: true })
      await mount('/mensagens?c=alva_kess')
      await openMenuKey(rows()[0])
      await click(document.body.querySelector('[data-testid="chat-menu-copy"]'))
      expect(useToastStore.getState().queue.at(-1)!.message).toBe('Texto copiado.')
      await openMenuKey(rows()[0])
      await click(document.body.querySelector('[data-testid="chat-menu-copy"]'))
      await settle()
      expect(useToastStore.getState().queue.at(-1)).toMatchObject({
        message: 'Não foi possível copiar o texto.',
        variant: 'Error',
      })
    })

    describe('jump to the original', () => {
      const PAGE = 2
      const paged = (total: number, hostQuote: PartnerMessageQuote) => {
        api.alvanistaChatThread.mockImplementation((_id: string, o: { page: number }) => {
          const top = total - (o.page - 1) * PAGE
          const ids = [top, top - 1].filter((n) => n >= 1)
          return Promise.resolve(
            thread(
              ids.map((n) =>
                n === total ? msg(n, 'me', 'a resposta', { replyTo: hostQuote }) : msg(n, 'kess', `msg ${n}`),
              ),
              { total, pageSize: PAGE, page: o.page },
            ),
          )
        })
      }
      let top = 0
      // espera a condição (a busca leva um timer por página), nunca um número fixo de rodadas
      const until = (check: () => void) => act(async () => vi.waitFor(check, { timeout: 5000, interval: 5 }))
      const box = () => host.querySelector<HTMLElement>('[role="log"]')!
      let scrolled: Element[] = []
      const fakeGeometry = (scrollTo: number, grow = false) => {
        top = 1600
        scrolled = []
        // cada página que entra aumenta a conversa: o que a pessoa vê precisa do ponto de ancoragem
        Object.defineProperty(box(), 'scrollHeight', {
          get: () => 2000 + (grow ? 100 * (api.alvanistaChatThread.mock.calls.length - 1) : 0),
          configurable: true,
        })
        Object.defineProperty(box(), 'clientHeight', { value: 400, configurable: true })
        Object.defineProperty(box(), 'scrollTop', { get: () => top, set: (v: number) => {
            top = v
          }, configurable: true })
        ;(HTMLElement.prototype as { scrollIntoView?: unknown }).scrollIntoView = vi.fn(function (
          this: Element,
        ) {
          scrolled.push(this)
          top = scrollTo
        })
      }

      it('loads older pages until it finds the original, then scrolls there', async () => {
        paged(12, quoteOf(1, { body: 'msg 1' }))
        await mount('/mensagens?c=alva_kess')
        fakeGeometry(100)
        await click(host.querySelector('[data-testid="chat-quote"]'))
        await until(() => expect(scrolled).toHaveLength(1))
        // 1 página inicial + 5 anteriores (ids 12..1 em páginas de 2)
        expect(api.alvanistaChatThread).toHaveBeenCalledTimes(6)
        expect(rows()[0].getAttribute('data-message-id')).toBe('1')
        expect(scrolled).toEqual([rows()[0]])
        // o foco vai a um botão da bolha alcançada, não à própria linha
        expect(rows()[0].contains(document.activeElement)).toBe(true)
        expect(document.activeElement).not.toBe(rows()[0])
        expect(rows()[0].hasAttribute('tabindex')).toBe(false)
        // longe do fim: uma mensagem nova não puxa a pessoa de volta
        await emit({ eventType: 'new_message', message: msg(99, 'kess', 'nova') })
        expect(top).toBe(100)
      })

      it('a target right at the end still follows new messages', async () => {
        paged(12, quoteOf(1, { body: 'msg 1' }))
        await mount('/mensagens?c=alva_kess')
        fakeGeometry(1590)
        await click(host.querySelector('[data-testid="chat-quote"]'))
        await until(() => expect(scrolled).toHaveLength(1))
        await emit({ eventType: 'new_message', message: msg(99, 'kess', 'nova') })
        expect(top).toBe(2000)
      })

      it('a jump is consumed once: a new `t` does not refocus, re-scroll or toast', async () => {
        paged(12, quoteOf(1, { body: 'msg 1' }))
        await mount('/mensagens?c=alva_kess')
        fakeGeometry(100)
        await click(host.querySelector('[data-testid="chat-quote"]'))
        await until(() => expect(scrolled).toHaveLength(1))
        const toasts = useToastStore.getState().queue.length
        ;(document.activeElement as HTMLElement).blur()
        try {
          await act(async () => {
            await i18n.changeLanguage('en')
          })
          await settle()
        } finally {
          await act(async () => {
            await i18n.changeLanguage('pt-BR')
          })
        }
        await settle()
        expect(scrolled).toHaveLength(1)
        expect(useToastStore.getState().queue.length).toBe(toasts)
        expect(document.activeElement).toBe(document.body)
      })

      it('gives up after 10 pages with a toast, and stays put', async () => {
        paged(60, quoteOf(999))
        await mount('/mensagens?c=alva_kess')
        fakeGeometry(100, true)
        await click(host.querySelector('[data-testid="chat-quote"]'))
        await until(() => {
          expect(api.alvanistaChatThread).toHaveBeenCalledTimes(11)
          expect(useToastStore.getState().queue.at(-1)?.message).toBe('Não foi possível abrir a mensagem original.')
        })
        await settle()
        expect(api.alvanistaChatThread).toHaveBeenCalledTimes(11)
        expect(useToastStore.getState().queue.at(-1)!.message).toBe('Não foi possível abrir a mensagem original.')
        expect(HTMLElement.prototype.scrollIntoView).not.toHaveBeenCalled()
        // sem achar, a pessoa continua onde estava (a conversa cresceu 10 páginas)
        expect(top).toBe(box().scrollHeight - 400)
      })

      it('the reason of a failed search is in the toast', async () => {
        paged(60, quoteOf(999))
        await mount('/mensagens?c=alva_kess')
        fakeGeometry(100)
        api.alvanistaChatThread.mockRejectedValueOnce('offline')
        await click(host.querySelector('[data-testid="chat-quote"]'))
        await until(() => expect(useToastStore.getState().queue.length).toBeGreaterThan(0))
        const toast = useToastStore.getState().queue.at(-1)!
        expect(toast.message).toBe('Não foi possível abrir a mensagem original.')
        expect(toast.detail).toContain('Sem conexão com o Alvanista')
      })

      it('with no button in the target row, focus goes to the conversation', async () => {
        paged(12, quoteOf(1, { body: 'msg 1' }))
        const base = api.alvanistaChatThread.getMockImplementation()!
        api.alvanistaChatThread.mockImplementation(async (id: string, o: { page: number }) => ({
          ...(await base(id, o)),
          isFriend: false,
        }))
        await mount('/mensagens?c=alva_kess')
        fakeGeometry(100)
        await click(host.querySelector('[data-testid="chat-quote"]'))
        await until(() => expect(scrolled).toHaveLength(1))
        expect(scrolled).toEqual([rows()[0]])
        expect(document.activeElement).toBe(box())
      })

      it('the menu opened on the reached row returns to a real button, never the row', async () => {
        const write = vi.fn().mockResolvedValue(undefined)
        Object.defineProperty(navigator, 'clipboard', { value: { writeText: write }, configurable: true })
        paged(12, quoteOf(1, { body: 'msg 1' }))
        await mount('/mensagens?c=alva_kess')
        fakeGeometry(100)
        await click(host.querySelector('[data-testid="chat-quote"]'))
        await until(() => expect(scrolled).toHaveLength(1))
        const focused = document.activeElement
        await openMenuKey(rows()[0])
        await click(document.body.querySelector('[data-testid="chat-menu-copy"]'))
        await new Promise((r) => setTimeout(r, 40))
        expect(document.activeElement).toBe(focused)
        expect(document.activeElement).not.toBe(rows()[0])
      })
    })
  })
})
