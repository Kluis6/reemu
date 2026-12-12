// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../i18n'
import { resetTypingThrottle } from '../lib/realtimeChat'
import type {
  AlvanistaStatus,
  FileDropEvent,
  PartnerChatThread,
  PartnerMessage,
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
})
