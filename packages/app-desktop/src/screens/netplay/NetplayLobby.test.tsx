// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from '../../i18n'
import {
  INITIAL_NETPLAY_STATUS,
  useNetplayStore,
} from '../../stores/useNetplayStore'
import { usePartiesStore } from '../../stores/usePartiesStore'
import { INITIAL_VOICE_STATUS, useVoiceStore } from '../../stores/useVoiceStore'
import { NetplayLobby } from './NetplayLobby'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  alvanistaCachedStatus: vi.fn(),
  alvanistaConnect: vi.fn(),
  alvanistaFriends: vi.fn(),
  netplayInvite: vi.fn(),
  netplayCancel: vi.fn(),
  netplayCoreVerified: vi.fn(),
  netplaySetInputDelay: vi.fn(),
  getNetplaySettings: vi.fn(),
  voiceCanCall: vi.fn(),
  voicePrefsSet: vi.fn(),
  voiceState: vi.fn(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    alvanistaCachedStatus: mocks.alvanistaCachedStatus,
    alvanistaConnect: mocks.alvanistaConnect,
    alvanistaFriends: mocks.alvanistaFriends,
    netplayInvite: mocks.netplayInvite,
    netplayCancel: mocks.netplayCancel,
    netplayCoreVerified: mocks.netplayCoreVerified,
    netplaySetInputDelay: mocks.netplaySetInputDelay,
    getNetplaySettings: mocks.getNetplaySettings,
    voiceCanCall: mocks.voiceCanCall,
    voicePrefsSet: mocks.voicePrefsSet,
    voiceState: mocks.voiceState,
  }
})

function Where() {
  const loc = useLocation()
  return <div data-testid="where">{loc.pathname + loc.search}</div>
}

describe('NetplayLobby', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.clearAllMocks()
    vi.spyOn(Element.prototype, 'animate').mockImplementation(
      () =>
        ({
          cancel: () => {},
          finish: () => {},
          play: () => {},
          pause: () => {},
          addEventListener: () => {},
          removeEventListener: () => {},
          finished: Promise.resolve(),
          onfinish: null,
          oncancel: null,
        }) as unknown as Animation,
    )
    host = document.createElement('div')
    document.body.appendChild(host)
    useNetplayStore.setState({
      status: INITIAL_NETPLAY_STATUS,
      invite: null,
    })
    usePartiesStore.setState({ autoInvitedFor: {} })
    localStorage.clear()
    useVoiceStore.setState({
      status: { ...INITIAL_VOICE_STATUS, phase: 'idle' },
      autoNetplay: false,
    })
    mocks.voiceCanCall.mockResolvedValue(true)
    mocks.voiceState.mockResolvedValue({ ...INITIAL_VOICE_STATUS, phase: 'idle' })
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: true,
      ended: false,
      offline: false,
      username: 'toymak3r',
      avatar_url: null,
      hero_url: null,
      bio: null,
      profile_url: null,
      card: null,
      fetched_at: 1,
      connected_at: 1,
      device_label: 'ReEmu',
      save_sync: true,
      scopes: ['profile:read', 'netplay', 'friends:read'],
    })
    mocks.getNetplaySettings.mockResolvedValue({
      inputDelay: 0,
      relayOnly: false,
      showHud: true,
    })
    mocks.netplayCoreVerified.mockResolvedValue({
      coreId: 'snes9x_libretro',
      libraryVersion: '1.63',
      testedOn: '2026-12-04',
      notes: '',
      singlePort: false,
      hasRtc: false,
    })
    mocks.netplayCancel.mockResolvedValue(undefined)
    mocks.netplaySetInputDelay.mockResolvedValue(undefined)
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
    vi.restoreAllMocks()
  })

  async function renderLobby(
    onClose = vi.fn(),
    party: { partyId?: string | null; inviteAlvaId?: string | null } = {},
  ) {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <QueryClientProvider client={qc}>
            <MemoryRouter initialEntries={['/play/rom-1']}>
              <Where />
              <NetplayLobby
                open
                onClose={onClose}
                romId="rom-1"
                coreId="snes9x_libretro"
                coreVersion="1.63"
                {...party}
              />
            </MemoryRouter>
          </QueryClientProvider>
        </FluentProvider>,
      )
    })
    await act(async () => {
      await new Promise((r) => setTimeout(r, 25))
    })
    unmount = async () => {
      await act(async () => root.unmount())
    }
  }

  it('lists online friends first and invites the chosen one', async () => {
    mocks.alvanistaFriends.mockResolvedValue([
      {
        id: 'alva_off',
        username: 'adrian',
        avatarUrl: null,
        profileUrl: 'https://www.alvanista.com/adrian',
        online: false,
        playingNow: null,
      },
      {
        id: 'alva_g',
        username: 'kess',
        avatarUrl: null,
        profileUrl: 'https://www.alvanista.com/kess',
        online: true,
        playingNow: {
          gameId: null,
          title: 'Super Metroid',
          platform: 'snes',
          customMessage: null,
        },
      },
    ])
    mocks.netplayInvite.mockResolvedValue({
      ...INITIAL_NETPLAY_STATUS,
      phase: 'hosting',
      sessionId: 's1',
    })

    await renderLobby()

    const text = document.body.textContent ?? ''
    expect(text.indexOf('kess')).toBeGreaterThan(-1)
    expect(text.indexOf('adrian')).toBeGreaterThan(text.indexOf('kess'))

    const inviteButtons = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).filter((b) => b.textContent?.trim() === 'Convidar')
    expect(inviteButtons).toHaveLength(2)

    await act(async () => {
      inviteButtons[0].click()
    })
    expect(mocks.netplayInvite).toHaveBeenCalledWith('alva_g', 'rom-1', null)
  })

  it('shows the waiting state with a countdown and cancel while hosting', async () => {
    mocks.alvanistaFriends.mockResolvedValue([])
    const expiresAt = new Date(Date.now() + 90_000).toISOString()
    useNetplayStore.setState({
      status: {
        ...INITIAL_NETPLAY_STATUS,
        phase: 'hosting',
        sessionId: 's1',
        role: 'host',
        peer: { alvaId: 'alva_g', username: 'kess', avatarUrl: null },
        expiresAt,
      },
      invite: null,
    })

    await renderLobby()

    expect(document.body.textContent).toContain('Esperando kess aceitar')
    expect(document.body.textContent).toMatch(/(89|90) s/)

    const cancelBtn = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).find((b) => b.textContent?.trim() === 'Cancelar')
    expect(cancelBtn).toBeTruthy()

    await act(async () => {
      cancelBtn!.click()
    })
    expect(mocks.netplayCancel).toHaveBeenCalledTimes(1)
  })

  it('surfaces invitee_busy as the friendly message', async () => {
    mocks.alvanistaFriends.mockResolvedValue([
      {
        id: 'alva_g',
        username: 'kess',
        avatarUrl: null,
        profileUrl: 'https://www.alvanista.com/kess',
        online: true,
        playingNow: null,
      },
    ])
    mocks.netplayInvite.mockRejectedValue('invitee_busy')

    await renderLobby()

    const inviteBtn = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).find((b) => b.textContent?.trim() === 'Convidar')
    expect(inviteBtn).toBeTruthy()

    await act(async () => {
      inviteBtn!.click()
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(document.body.textContent).toContain(
      'Esse Gamer já está numa partida.',
    )
  })

  it('offers a direct authorization button when netplay scope is missing', async () => {
    mocks.alvanistaCachedStatus.mockResolvedValue({
      connected: true,
      ended: false,
      offline: false,
      username: 'toymak3r',
      avatar_url: null,
      hero_url: null,
      bio: null,
      profile_url: null,
      card: null,
      fetched_at: 1,
      connected_at: 1,
      device_label: 'ReEmu',
      save_sync: true,
      scopes: ['profile:read'],
    })
    mocks.alvanistaConnect.mockResolvedValue({
      connected: true,
      ended: false,
      offline: false,
      username: 'toymak3r',
      avatar_url: null,
      hero_url: null,
      bio: null,
      profile_url: null,
      card: null,
      fetched_at: 2,
      connected_at: 1,
      device_label: 'ReEmu',
      save_sync: true,
      scopes: ['profile:read', 'netplay', 'friends:read'],
    })
    mocks.alvanistaFriends.mockResolvedValue([])

    await renderLobby()

    const authBtn = Array.from(
      document.body.querySelectorAll<HTMLButtonElement>('button'),
    ).find((b) => b.textContent?.trim() === 'Autorizar jogar online')
    expect(authBtn).toBeTruthy()

    await act(async () => {
      authBtn!.click()
      await new Promise((r) => setTimeout(r, 20))
    })

    expect(mocks.alvanistaConnect).toHaveBeenCalledWith('pt-BR', false, [
      'netplay',
      'friends:read',
    ])
  })

  describe('with a party', () => {
    const KESS = {
      id: 'alva_g',
      username: 'kess',
      avatarUrl: null,
      profileUrl: 'https://www.alvanista.com/kess',
      online: true,
      playingNow: null,
    }
    const ADRIAN = { ...KESS, id: 'alva_off', username: 'adrian', online: false }
    const PARTY = { partyId: 'p1', inviteAlvaId: 'alva_g' }
    const where = () => document.body.querySelector('[data-testid="where"]')!.textContent
    const button = (label: string) =>
      Array.from(document.body.querySelectorAll<HTMLButtonElement>('button')).find(
        (b) => b.textContent?.trim() === label,
      )

    beforeEach(() => {
      mocks.alvanistaFriends.mockResolvedValue([ADRIAN, KESS])
      // Como o pai: emite `netplay-status` (hosting, com o alva_id no lugar do
      // nome) antes de responder ao `netplay_invite`.
      mocks.netplayInvite.mockImplementation(async () => {
        const hosting = {
          ...INITIAL_NETPLAY_STATUS,
          phase: 'hosting' as const,
          sessionId: 's1',
          role: 'host',
          peer: { alvaId: 'alva_g', username: 'alva_g', avatarUrl: null },
          expiresAt: new Date(Date.now() + 90_000).toISOString(),
          partyId: 'p1',
        }
        useNetplayStore.setState({ status: hosting })
        return hosting
      })
    })

    it('with_a_party_it_invites_the_member_once_on_open', async () => {
      await renderLobby(vi.fn(), PARTY)

      expect(mocks.netplayInvite).toHaveBeenCalledTimes(1)
      expect(mocks.netplayInvite).toHaveBeenCalledWith('alva_g', 'rom-1', 'p1')
      const text = document.body.textContent ?? ''
      expect(text).toContain(i18n.t('netplay.lobby.partyTitle'))
      expect(text).toContain(i18n.t('netplay.lobby.partyWaiting', { user: 'kess' }))
      // Sem a lista de Gamers: nem o outro, nem o botão de convidar.
      expect(text).not.toContain('adrian')
      expect(button(i18n.t('netplay.lobby.invite'))).toBeUndefined()

      // Remontar (fechar e abrir o lobby, StrictMode) não convida de novo,
      // nem com a sessão já desfeita.
      await unmount!()
      unmount = null
      useNetplayStore.setState({ status: INITIAL_NETPLAY_STATUS })
      await renderLobby(vi.fn(), PARTY)
      expect(mocks.netplayInvite).toHaveBeenCalledTimes(1)
    })

    it('after_expiry_the_card_offers_call_again', async () => {
      await renderLobby(vi.fn(), PARTY)
      expect(mocks.netplayInvite).toHaveBeenCalledTimes(1)
      expect(button(i18n.t('parties.actions.callAgain'))).toBeUndefined()

      await act(async () => {
        useNetplayStore.setState({
          status: {
            ...INITIAL_NETPLAY_STATUS,
            phase: 'ended',
            sessionId: 's1',
            role: 'host',
            endReason: 'expired',
            partyId: 'p1',
          },
        })
      })
      // O estado mudou: o convite automático não volta sozinho.
      expect(mocks.netplayInvite).toHaveBeenCalledTimes(1)
      const again = button(i18n.t('parties.actions.callAgain'))
      expect(again).toBeTruthy()

      await act(async () => {
        again!.click()
        await new Promise((r) => setTimeout(r, 20))
      })
      expect(mocks.netplayInvite).toHaveBeenCalledTimes(2)
      expect(mocks.netplayInvite).toHaveBeenLastCalledWith('alva_g', 'rom-1', 'p1')
    })

    it('a declined invite also offers call again', async () => {
      await renderLobby(vi.fn(), PARTY)
      await act(async () => {
        useNetplayStore.setState({
          status: { ...INITIAL_NETPLAY_STATUS, phase: 'ended', endReason: 'declined', partyId: 'p1' },
        })
      })
      expect(button(i18n.t('parties.actions.callAgain'))).toBeTruthy()
    })

    it('cancel stops the netplay session and goes to the parties tab, keeping the party', async () => {
      await renderLobby(vi.fn(), PARTY)
      await act(async () => {
        useNetplayStore.setState({
          status: {
            ...INITIAL_NETPLAY_STATUS,
            phase: 'hosting',
            sessionId: 's1',
            role: 'host',
            peer: { alvaId: 'alva_g', username: 'kess', avatarUrl: null },
            expiresAt: new Date(Date.now() + 90_000).toISOString(),
            partyId: 'p1',
          },
        })
      })
      const cancel = button(i18n.t('netplay.lobby.partyBack'))
      expect(cancel).toBeTruthy()
      await act(async () => {
        cancel!.click()
        await new Promise((r) => setTimeout(r, 20))
      })
      expect(mocks.netplayCancel).toHaveBeenCalledTimes(1)
      expect(where()).toBe('/rede?aba=partidas')
    })

    it('a party error from the server has its own text', async () => {
      mocks.netplayInvite.mockRejectedValue('party_closed')
      await renderLobby(vi.fn(), PARTY)
      expect(document.body.textContent).toContain(i18n.t('netplay.errors.party_closed'))
      expect(button(i18n.t('parties.actions.callAgain'))).toBeTruthy()
    })

    it('the guest outside the friends list shows by the alva id', async () => {
      mocks.alvanistaFriends.mockResolvedValue([ADRIAN])
      await renderLobby(vi.fn(), PARTY)
      expect(document.body.textContent).toContain(
        i18n.t('netplay.lobby.partyWaiting', { user: 'alva_g' }),
      )
    })
  })
  describe('automatic voice question', () => {
    const peer = { alvaId: 'alva_kess', username: 'kess', avatarUrl: null }
    const withPeer = () =>
      useNetplayStore.setState({
        status: { ...INITIAL_NETPLAY_STATUS, phase: 'running', peer },
      })
    const byText = (text: string) =>
      [...document.querySelectorAll('button')].find((b) => b.textContent?.includes(text))

    beforeEach(() => {
      mocks.alvanistaFriends.mockResolvedValue([])
    })

    it('the lobby asks about automatic voice once and saves the answer', async () => {
      withPeer()
      mocks.alvanistaConnect.mockResolvedValue({
        connected: true,
        ended: false,
        username: 'toymak3r',
        scopes: ['profile:read', 'netplay', 'friends:read', 'voice'],
      })
      mocks.voicePrefsSet.mockResolvedValue(true)
      await renderLobby()

      const question = document.querySelector('[data-testid="auto-voice-question"]')
      expect(question?.textContent).toContain(
        'Conectar a voz sozinha com @kess quando a partida começar?',
      )
      expect(mocks.alvanistaConnect).not.toHaveBeenCalled()

      await act(async () => {
        ;(document.querySelector('[data-testid="auto-voice-yes"]') as HTMLElement).click()
      })
      await act(async () => {
        await new Promise((r) => setTimeout(r, 20))
      })
      // Faltava o escopo: o consentimento veio do clique, e só depois a preferência.
      expect(mocks.alvanistaConnect.mock.calls[0][2]).toEqual(['voice'])
      expect(mocks.voicePrefsSet).toHaveBeenCalledWith(true)
      expect(localStorage.getItem('reemu.voice.autoNetplayAsked')).toBe('1')
      expect(document.querySelector('[data-testid="auto-voice-question"]')).toBeNull()

      // Reaberto o lobby, não pergunta de novo.
      await unmount!()
      unmount = null
      useVoiceStore.setState({ autoNetplay: false })
      await renderLobby()
      expect(document.querySelector('[data-testid="auto-voice-question"]')).toBeNull()
    })

    it('Agora não closes the question for good without saving anything', async () => {
      withPeer()
      await renderLobby()
      await act(async () => {
        ;(document.querySelector('[data-testid="auto-voice-no"]') as HTMLElement).click()
      })
      expect(mocks.voicePrefsSet).not.toHaveBeenCalled()
      expect(mocks.alvanistaConnect).not.toHaveBeenCalled()
      expect(localStorage.getItem('reemu.voice.autoNetplayAsked')).toBe('1')
      expect(document.querySelector('[data-testid="auto-voice-question"]')).toBeNull()
    })

    it('offers to call the partner from the lobby', async () => {
      withPeer()
      await renderLobby()
      expect(byText('Ligar para @kess')).toBeTruthy()
    })
  })
})
