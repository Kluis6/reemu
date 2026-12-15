// @vitest-environment happy-dom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { InstalledCore, RemoteState, RomEntry, SaveState, SyncConflict } from '../lib/tauri'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const api = vi.hoisted(() => ({
  listRoms: vi.fn(),
  listInstalledCores: vi.fn(),
  getRomMetadata: vi.fn(),
  syncStatus: vi.fn(),
  syncSaveStatus: vi.fn(),
  syncConflicts: vi.fn(),
  syncResolve: vi.fn(),
  listSaveStates: vi.fn(),
  syncStatesFor: vi.fn(),
  syncDownloadState: vi.fn(),
  syncStateNotes: vi.fn(),
  netplayCoreVerified: vi.fn(),
  alvanistaCachedStatus: vi.fn(),
  alvanistaConnect: vi.fn(),
  alvanistaFriends: vi.fn(),
  catalogStatus: vi.fn(),
  partyCreate: vi.fn(),
  partyArmLaunch: vi.fn(),
}))
vi.mock('../lib/tauri', async (orig) => ({ ...(await orig<typeof import('../lib/tauri')>()), ...api }))
// O Dialog do Fluent não monta no happy-dom desta árvore ("presenceFn is not a
// function"): o diálogo de tela cheia vira uma camada simples.
vi.mock('../components/FullscreenDialog', () => ({
  FullscreenDialog: (p: {
    open: boolean
    onClose: () => void
    title: string
    children: React.ReactNode
    actions?: React.ReactNode
  }) =>
    p.open ? (
      <div className="fui-DialogSurface" role="dialog">
        <h2>{p.title}</h2>
        <button onClick={p.onClose}>fechar</button>
        {p.children}
        {p.actions}
      </div>
    ) : null,
}))

import i18n from '../i18n'
import { useToastStore } from '../stores/useToastStore'
import { STATUS } from '../components/sync/syncTestSupport'
import { RomDetail } from './RomDetail'

const ROM: RomEntry = {
  id: 'r1',
  title: 'Zelda',
  systemId: 'gba',
  filePath: 'C:/roms/Zelda.gba',
  boxart: null,
  lastPlayedAt: null,
  addedAt: 1,
  isFavorite: false,
  playTimeSecs: 0,
}
const CORE: InstalledCore = {
  coreId: 'mgba_libretro',
  name: 'mGBA',
  version: '1',
  extensions: ['gba'],
  renderBackend: null,
  systems: ['gba'],
}
const KEY = 'file:gba/Zelda.srm'
const CONFLICT: SyncConflict = {
  key: KEY,
  romId: 'r1',
  title: 'Zelda',
  local: { machine: 'PC-ED', deviceId: 'dev1', savedAt: 1_700_000_000, size: 2048, deleted: false },
  remote: { machine: 'Notebook-Ed', deviceId: 'dev2', savedAt: 1_700_003_600, size: 4096, deleted: false },
}

function Where() {
  const loc = useLocation()
  return (
    <div data-testid="where" data-search={loc.search} data-state={JSON.stringify(loc.state ?? null)}>
      {loc.pathname}
    </div>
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

async function mount() {
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  await act(async () =>
    root.render(
      <QueryClientProvider client={qc}>
        <MemoryRouter initialEntries={['/game/r1']}>
          <Where />
          <Routes>
            <Route path="/game/:romId" element={<RomDetail />} />
            <Route path="/play/:romId" element={<div>jogando</div>} />
          </Routes>
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  )
  await settle()
  unmount = () => act(async () => root.unmount())
}

const where = () => host.querySelector('[data-testid="where"]')!.textContent
const search = () => host.querySelector('[data-testid="where"]')!.getAttribute('data-search')
const byText = (text: string) =>
  [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === text)
const dialog = () => document.querySelector('.fui-DialogSurface')

async function play() {
  await act(async () => byText('Jogar')!.click())
  await settle()
}

beforeEach(() => {
  Object.values(api).forEach((f) => f.mockReset())
  api.listRoms.mockResolvedValue([ROM])
  api.listInstalledCores.mockResolvedValue([CORE])
  api.getRomMetadata.mockResolvedValue(null)
  api.syncStatus.mockResolvedValue(STATUS)
  api.syncResolve.mockResolvedValue(undefined)
  api.syncConflicts.mockResolvedValue([CONFLICT])
  api.syncSaveStatus.mockResolvedValue({ state: 'conflict', syncedAt: null, versions: 2, key: KEY })
  api.listSaveStates.mockResolvedValue([])
  api.syncStatesFor.mockResolvedValue({ states: [], offline: false, installedVersion: null })
  api.syncStateNotes.mockResolvedValue([])
  // Fora do Tauri, como antes do mock: sem core verificado, sem conta, sem catálogo.
  api.netplayCoreVerified.mockResolvedValue(null)
  api.alvanistaCachedStatus.mockRejectedValue(new Error('fora do Tauri'))
  api.catalogStatus.mockRejectedValue(new Error('fora do Tauri'))
  api.alvanistaFriends.mockResolvedValue([])
})
afterEach(async () => {
  await unmount()
  host.remove()
})

describe('RomDetail play with a game save conflict', () => {
  it('launches a recognized arcade board with its installed dedicated core', async () => {
    api.listRoms.mockResolvedValue([
      { ...ROM, systemId: 'arcade', arcadeBoard: 'cps2', filePath: 'C:/roms/CPS-2/game.zip' },
    ])
    api.listInstalledCores.mockResolvedValue([
      { ...CORE, coreId: 'fbneo_libretro', name: 'FinalBurn Neo', extensions: ['zip'], systems: ['arcade'] },
      { ...CORE, coreId: 'fbalpha2012_cps2_libretro', name: 'FB Alpha 2012 CPS-2', extensions: ['zip'], systems: ['arcade'] },
    ])
    api.syncSaveStatus.mockResolvedValue(null)
    await mount()
    expect(host.textContent).toContain('Capcom CPS-2')
    await play()
    expect(where()).toBe('/play/r1')
    expect(search()).toContain('core=fbalpha2012_cps2_libretro')
  })

  it('play asks before launching a conflicted game, and Decidir depois launches anyway', async () => {
    await mount()
    await play()
    expect(api.syncSaveStatus).toHaveBeenCalledWith('r1')
    expect(where()).toBe('/game/r1')
    expect(dialog()?.textContent).toContain('Zelda mudou nas duas máquinas')
    await act(async () => byText('Decidir depois')!.click())
    await settle()
    expect(api.syncResolve).not.toHaveBeenCalled()
    expect(where()).toBe('/play/r1')
    // A tela de jogo não pergunta de novo pelo mesmo conflito guardado.
    expect(search()).toContain('sync=later')
  })

  it('choosing a side resolves it and then launches', async () => {
    await mount()
    await play()
    await act(async () => byText('Manter esta')!.click())
    await settle()
    expect(api.syncResolve).toHaveBeenCalledWith(KEY, 'local')
    expect(where()).toBe('/play/r1')
    expect(search()).not.toContain('sync=later')
  })

  it('closing the dialog gives up on launching', async () => {
    await mount()
    await play()
    await act(async () => byText('fechar')!.click())
    await settle()
    expect(where()).toBe('/game/r1')
    expect(dialog()).toBeNull()
  })

  it('launches straight when there is no conflict', async () => {
    api.syncSaveStatus.mockResolvedValue({ state: 'synced', syncedAt: 1, versions: 1, key: KEY })
    await mount()
    await play()
    expect(dialog()).toBeNull()
    expect(where()).toBe('/play/r1')
  })

  it('never blocks play: a failing check (no account, offline) launches normally', async () => {
    api.syncSaveStatus.mockRejectedValue('no_account')
    await mount()
    await play()
    expect(where()).toBe('/play/r1')
  })

  it('state none (sync off, revoked or saves off) launches straight, and the page never calls syncStatus', async () => {
    api.syncSaveStatus.mockResolvedValue({ state: 'none', syncedAt: null, versions: 0, key: null })
    await mount()
    await play()
    expect(api.syncSaveStatus).toHaveBeenCalledWith('r1')
    expect(api.syncStatus).not.toHaveBeenCalled()
    expect(where()).toBe('/play/r1')
  })

  it('a second Jogar while the check runs is ignored', async () => {
    let finish!: (v: unknown) => void
    api.syncSaveStatus.mockReturnValue(new Promise((r) => (finish = r)))
    await mount()
    // a linha do jogo já fez a sua consulta ao montar
    const before = api.syncSaveStatus.mock.calls.length
    await act(async () => byText('Jogar')!.click())
    await act(async () => byText('Jogar')!.click())
    expect(api.syncSaveStatus.mock.calls.length - before).toBe(1)
    await act(async () => finish({ state: 'conflict', syncedAt: null, versions: 2, key: KEY }))
    await settle()
    expect(dialog()).not.toBeNull()
  })
})

const remote = (over: Partial<RemoteState>): RemoteState => ({
  id: 's1',
  machine: 'Notebook',
  slot: 1,
  createdAt: 1_700_000_000,
  core: 'mgba_libretro',
  coreVersion: '0.10.1',
  available: true,
  reason: null,
  hasThumbnail: false,
  size: 10,
  ...over,
})
const SAVED: SaveState = {
  id: 'local-1',
  slot: 1,
  createdAt: 1,
  filePath: 'x',
  hasThumbnail: false,
  playTimeAtSave: null,
  coreVersion: '0.10.1',
  versionChanged: false,
}
const OTHER_BUILD = remote({
  id: 's2',
  machine: 'Deck',
  slot: 2,
  coreVersion: '0.10.0',
  available: false,
  reason: 'other_version',
})

async function openStates() {
  await act(async () => byText('Save states')!.click())
  await settle()
}
const rows = (kind: 'available' | 'unavailable') =>
  [...document.querySelectorAll<HTMLElement>(`[data-remote-state="${kind}"]`)]

describe('RomDetail states from other machines', () => {
  beforeEach(() => {
    api.syncStatesFor.mockResolvedValue({
      states: [remote({}), OTHER_BUILD],
      offline: false,
      installedVersion: '0.10.1',
    })
    api.syncDownloadState.mockResolvedValue(SAVED)
    api.syncSaveStatus.mockResolvedValue({ state: 'synced', syncedAt: 1, versions: 1, key: KEY })
  })

  it('shows both kinds of row, and the dimmed one has no button', async () => {
    await mount()
    await openStates()
    expect(api.syncStatesFor).toHaveBeenCalledWith('r1', 'mgba_libretro')
    const [ok] = rows('available')
    expect(ok.textContent).toContain('Notebook')
    expect(ok.textContent).toContain('mesmo núcleo e versão')
    expect([...ok.querySelectorAll('button')].map((b) => b.textContent)).toEqual(['Baixar e carregar'])
    const [dim] = rows('unavailable')
    expect(dim.textContent).toContain('mgba_libretro 0.10.0 em Deck, 0.10.1 aqui')
    expect(dim.querySelectorAll('button, a, input')).toHaveLength(0)
    expect(document.querySelectorAll('[data-remote-state]')).toHaveLength(2)
  })

  it('download and load: downloads into the slot and launches with that state', async () => {
    await mount()
    await openStates()
    await act(async () => byText('Baixar e carregar')!.click())
    await settle()
    expect(api.syncDownloadState).toHaveBeenCalledWith('r1', 'mgba_libretro', 's1', false)
    expect(where()).toBe('/play/r1')
    expect(host.querySelector('[data-testid="where"]')!.getAttribute('data-search')).toContain('loadState=local-1')
  })

  it('an occupied slot asks first: Cancelar keeps everything, Substituir retries with overwrite', async () => {
    api.syncDownloadState.mockRejectedValueOnce('slot_occupied')
    await mount()
    await openStates()
    await act(async () => byText('Baixar e carregar')!.click())
    await settle()
    expect(document.body.textContent).toContain('O state de agora deste slot vai para a pasta de resguardo.')
    expect(api.syncDownloadState).toHaveBeenCalledTimes(1)
    // o foco cai no Cancelar, o lado seguro
    expect(document.activeElement?.textContent).toBe('Cancelar')

    await act(async () => byText('Cancelar')!.click())
    await settle()
    expect(document.body.textContent).not.toContain('vai para a pasta de resguardo')
    expect(where()).toBe('/game/r1')
    expect(api.syncDownloadState).toHaveBeenCalledTimes(1)
    // o foco volta ao botão da linha
    expect(document.activeElement?.textContent).toBe('Baixar e carregar')

    api.syncDownloadState.mockRejectedValueOnce('slot_occupied')
    await act(async () => byText('Baixar e carregar')!.click())
    await settle()
    await act(async () => byText('Substituir')!.click())
    await settle()
    expect(api.syncDownloadState).toHaveBeenLastCalledWith('r1', 'mgba_libretro', 's1', true)
    expect(where()).toBe('/play/r1')
  })

  it('a download that fails stays on the page and says why', async () => {
    api.syncDownloadState.mockRejectedValueOnce('hash_mismatch')
    await mount()
    await openStates()
    await act(async () => byText('Baixar e carregar')!.click())
    await settle()
    expect(where()).toBe('/game/r1')
    expect(byText('Baixar e carregar')).toBeDefined()
    const texts = useToastStore.getState().queue.map((q) => q.message)
    expect(texts).toContain('O state chegou incompleto. Nada foi trocado. Tente de novo.')
  })

  it('a known remote version with an unknown local one says so, and a core that is not chosen asks nothing', async () => {
    api.syncStatesFor.mockResolvedValue({
      states: [{ ...OTHER_BUILD, reason: 'unversioned' }],
      offline: false,
      installedVersion: null,
    })
    await mount()
    await openStates()
    const [dim] = rows('unavailable')
    expect(dim.textContent).toContain('mgba_libretro 0.10.0 em Deck, versão daqui desconhecida')
    expect(dim.textContent).not.toContain('sem a versão do núcleo registrada')
    await unmount()
    host.remove()

    api.syncStatesFor.mockClear()
    api.listInstalledCores.mockResolvedValue([])
    await mount()
    await openStates()
    expect(api.syncStatesFor).not.toHaveBeenCalled()
  })

  it('asks nothing with the states switch off, offline or with no rows', async () => {
    api.syncStatus.mockResolvedValue({ ...STATUS, statesEnabled: false })
    await mount()
    await openStates()
    expect(api.syncStatesFor).not.toHaveBeenCalled()
    expect(document.querySelectorAll('[data-remote-state]')).toHaveLength(0)
    await unmount()
    host.remove()

    api.syncStatus.mockResolvedValue(STATUS)
    api.syncStatesFor.mockResolvedValue({ states: [], offline: true, installedVersion: null })
    await mount()
    await openStates()
    expect(api.syncStatesFor).toHaveBeenCalled()
    expect(document.querySelectorAll('[data-remote-state]')).toHaveLength(0)
    expect(document.body.textContent).not.toContain('Em outras máquinas')
  })

  it('paused on the site, the other machines are not asked (D128)', async () => {
    api.syncStatus.mockResolvedValue({ ...STATUS, pausedSite: true })
    await mount()
    await openStates()
    expect(api.syncStatesFor).not.toHaveBeenCalled()
    expect(document.querySelectorAll('[data-remote-state]')).toHaveLength(0)
  })

  it('a download that ends after the person started the game does not launch it again', async () => {
    let finish!: (s: SaveState) => void
    api.syncDownloadState.mockReturnValue(new Promise<SaveState>((r) => (finish = r)))
    await mount()
    await openStates()
    await act(async () => byText('Baixar e carregar')!.click())
    // "Jogar" segue na página: o jogo abre com o save de agora.
    await play()
    expect(where()).toBe('/play/r1')
    const search = () => host.querySelector('[data-testid="where"]')!.getAttribute('data-search')
    expect(search()).not.toContain('loadState')
    await act(async () => finish(SAVED))
    await settle()
    expect(where()).toBe('/play/r1')
    expect(search()).not.toContain('loadState')
    expect(api.syncSaveStatus).toHaveBeenCalledTimes(2)
  })

  it('closing the panel during a download leaves the page where it is', async () => {
    let finish!: (s: SaveState) => void
    api.syncDownloadState.mockReturnValue(new Promise<SaveState>((r) => (finish = r)))
    await mount()
    await openStates()
    await act(async () => byText('Baixar e carregar')!.click())
    await act(async () => byText('fechar')!.click())
    await settle()
    await act(async () => finish(SAVED))
    await settle()
    expect(where()).toBe('/game/r1')
  })
})

const local = (over: Partial<SaveState>): SaveState => ({ ...SAVED, ...over })

describe('RomDetail local states that stay on this machine', () => {
  beforeEach(() => {
    api.syncSaveStatus.mockResolvedValue({ state: 'synced', syncedAt: 1, versions: 1, key: KEY })
    api.listSaveStates.mockResolvedValue([
      local({ id: 'old', slot: 1, coreVersion: null }),
      local({ id: 'big', slot: 2 }),
      local({ id: 'bad', slot: 3 }),
      local({ id: 'ok', slot: 4 }),
    ])
    api.syncStateNotes.mockResolvedValue([
      { stateId: 'big', reason: 'too_large' },
      { stateId: 'bad', reason: 'rejected' },
      { stateId: 'ok', reason: 'wiped' },
    ])
  })
  const notes = () => [...document.querySelectorAll<HTMLElement>('[data-state-note]')].map((n) => n.textContent)

  it('each slot says why it stays here: no core version, too large, refused', async () => {
    await mount()
    await openStates()
    expect(api.syncStateNotes).toHaveBeenCalledWith('r1')
    // Na ordem das vagas; o apagado no site (o slot 4) não ganha nota aqui.
    expect(notes()).toEqual([
      'Feito antes de o ReEmu registrar a versão do núcleo: fica só nesta máquina.',
      'Grande demais para a nuvem: fica só nesta máquina.',
      'A nuvem recusou este state: fica só nesta máquina.',
    ])
  })

  it('says nothing with the states switch off or sync off, and asks nothing', async () => {
    api.syncStatus.mockResolvedValue({ ...STATUS, statesEnabled: false })
    await mount()
    await openStates()
    expect(notes()).toEqual([])
    expect(api.syncStateNotes).not.toHaveBeenCalled()
    await unmount()
    host.remove()

    api.syncStatus.mockResolvedValue({ ...STATUS, enabled: false })
    await mount()
    await openStates()
    expect(notes()).toEqual([])
    expect(api.syncStateNotes).not.toHaveBeenCalled()
  })
})

describe('RomDetail title precedence', () => {
  it('rom_detail_keeps_user_title', async () => {
    api.listRoms.mockResolvedValue([
      {
        ...ROM,
        title: 'Meu Zelda Favorito',
        userTitle: 'Meu Zelda Favorito',
      },
    ])
    api.getRomMetadata.mockResolvedValue({
      title: 'The Legend of Zelda: The Minish Cap',
      description: null,
      coverUrl: null,
      releaseDate: null,
      genre: null,
      providerSource: 'alvanista',
      gameUuid: '01950f10-1111-7222-8333-444455556666',
      developer: null,
      publisher: null,
      players: null,
      rating: null,
      ageRating: null,
      modes: null,
      screenshotUrl: null,
      titleScreenUrl: null,
      fanartUrl: null,
      logoUrl: null,
      videoUrl: null,
      gamekave: null,
    })
    await mount()
    expect(host.querySelector('h1')?.textContent).toBe('Meu Zelda Favorito')
  })

  it('shows_region_badge_and_version_selector_for_grouped_regional_roms', async () => {
    api.listRoms.mockResolvedValue([
      {
        ...ROM,
        id: 'r1',
        title: 'The Minish Cap',
        filePath: 'C:/roms/Zelda (USA).gba',
        groupKey: 'game:uuid-minish',
        region: 'NA',
      },
      {
        ...ROM,
        id: 'r2',
        title: 'The Minish Cap',
        filePath: 'C:/roms/Zelda (Europe).gba',
        groupKey: 'game:uuid-minish',
        region: 'EU',
      },
    ])
    api.getRomMetadata.mockResolvedValue(null)
    await mount()
    expect(host.querySelector('[data-testid="rom-region-badge"]')?.textContent).toContain('NTSC')
    expect(host.textContent).toContain('Versão e região')
  })
})

describe('RomDetail Marcar partida', () => {
  const VERIFIED = {
    coreId: 'mgba_libretro',
    libraryVersion: '1',
    testedOn: '2026-12-04',
    notes: '',
    singlePort: false,
    hasRtc: false,
  }
  const ALVA = {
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
  }
  const CATALOG_ON = {
    connected: true,
    enabled: true,
    disabledByServer: false,
    running: false,
    found: 1,
    pending: 0,
    unknown: 0,
  }
  const META = {
    title: 'The Legend of Zelda: The Minish Cap',
    description: null,
    coverUrl: null,
    releaseDate: null,
    genre: null,
    providerSource: 'alvanista',
    gameUuid: '01950f10-1111-7222-8333-444455556666',
    developer: null,
    publisher: null,
    players: null,
    rating: null,
    ageRating: null,
    modes: null,
    screenshotUrl: null,
    titleScreenUrl: null,
    fanartUrl: null,
    logoUrl: null,
    videoUrl: null,
    gamekave: null,
  }
  const markLabel = () => i18n.t('parties.mark.button')
  const markButton = () =>
    [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === markLabel())

  beforeEach(() => {
    api.netplayCoreVerified.mockResolvedValue(VERIFIED)
    api.alvanistaCachedStatus.mockResolvedValue(ALVA)
  })

  it('without the game identity it is disabled and points to the catalog pick', async () => {
    api.catalogStatus.mockResolvedValue(CATALOG_ON)
    await mount()
    expect(markButton()).toBeTruthy()
    expect(markButton()!.disabled).toBe(true)
    expect(markButton()!.title).toBe(i18n.t('parties.mark.needsIdentityPick'))
  })

  it('without the catalog the hint says how to identify the game', async () => {
    await mount()
    expect(markButton()!.disabled).toBe(true)
    expect(markButton()!.title).toBe(i18n.t('parties.mark.needsIdentity'))
  })

  it('an unverified core keeps it disabled with the online play reason', async () => {
    api.netplayCoreVerified.mockResolvedValue(null)
    api.getRomMetadata.mockResolvedValue(META)
    await mount()
    expect(markButton()!.disabled).toBe(true)
    expect(markButton()!.title).toBe(i18n.t('netplay.playOnlineHint.unverifiedCore'))
  })

  it('a Mega Drive ROM with a verified core and a gameUuid is enabled', async () => {
    api.listRoms.mockResolvedValue([
      { ...ROM, title: 'Sonic', systemId: 'megadrive', filePath: 'C:/roms/Sonic.md' },
    ])
    api.listInstalledCores.mockResolvedValue([
      { ...CORE, coreId: 'clownmdemu_libretro', name: 'clownmdemu', extensions: ['md'], systems: ['megadrive'] },
    ])
    api.netplayCoreVerified.mockResolvedValue({ ...VERIFIED, coreId: 'clownmdemu_libretro' })
    api.getRomMetadata.mockResolvedValue(META)
    await mount()
    expect(markButton()!.disabled).toBe(false)
    expect(markButton()!.title).toBe('')
  })

  it('a PlayStation disc with a verified core can play online immediately, while Marcar partida stays disabled', async () => {
    api.listRoms.mockResolvedValue([
      { ...ROM, title: 'Tekken 3', systemId: 'psx', filePath: 'C:/roms/Tekken3.chd' },
    ])
    api.listInstalledCores.mockResolvedValue([
      { ...CORE, coreId: 'pcsx_rearmed_libretro', name: 'PCSX ReARMed', extensions: ['chd'], systems: ['psx'] },
    ])
    api.netplayCoreVerified.mockResolvedValue({ ...VERIFIED, coreId: 'pcsx_rearmed_libretro' })
    api.getRomMetadata.mockResolvedValue(META)
    await mount()
    expect(api.netplayCoreVerified).toHaveBeenCalledWith('pcsx_rearmed_libretro', 'r1')
    expect(markButton()!.disabled).toBe(true)
    expect(markButton()!.title).toBe(i18n.t('parties.mark.systemNotSupported'))
    await act(async () => markButton()!.click())
    await settle()
    expect(dialog()).toBeNull()
  })

  it('a Sega CD disc passes romId to netplayCoreVerified and disables both online buttons when rejected', async () => {
    api.listRoms.mockResolvedValue([
      { ...ROM, title: 'Sonic CD', systemId: 'segacd', filePath: 'C:/roms/SonicCD.cue' },
    ])
    api.listInstalledCores.mockResolvedValue([
      { ...CORE, coreId: 'clownmdemu_libretro', name: 'clownmdemu', extensions: ['cue'], systems: ['segacd'] },
    ])
    api.netplayCoreVerified.mockResolvedValue(null)
    api.getRomMetadata.mockResolvedValue(META)
    await mount()
    expect(api.netplayCoreVerified).toHaveBeenCalledWith('clownmdemu_libretro', 'r1')
    expect(markButton()!.disabled).toBe(true)
    expect(markButton()!.title).toBe(i18n.t('netplay.playOnlineHint.unverifiedCore'))
  })

  it('a Super Nintendo ROM with a verified core and a gameUuid is enabled', async () => {
    api.listRoms.mockResolvedValue([
      { ...ROM, title: 'Super Metroid', systemId: 'snes', filePath: 'C:/roms/SuperMetroid.sfc' },
    ])
    api.listInstalledCores.mockResolvedValue([
      { ...CORE, coreId: 'snes9x_libretro', name: 'Snes9x', extensions: ['sfc'], systems: ['snes'] },
    ])
    api.netplayCoreVerified.mockResolvedValue({ ...VERIFIED, coreId: 'snes9x_libretro' })
    api.getRomMetadata.mockResolvedValue(META)
    await mount()
    expect(markButton()!.disabled).toBe(false)
    expect(markButton()!.title).toBe('')
  })

  it('without the netplay permission the click asks for it', async () => {
    api.getRomMetadata.mockResolvedValue(META)
    api.alvanistaCachedStatus.mockResolvedValue({ ...ALVA, scopes: ['profile:read'] })
    api.alvanistaConnect.mockReturnValue(new Promise(() => {}))
    await mount()
    expect(markButton()!.disabled).toBe(false)
    await act(async () => markButton()!.click())
    await settle()
    expect(api.alvanistaConnect).toHaveBeenCalledWith('pt-BR', false, ['netplay', 'friends:read'])
    expect(dialog()).toBeNull()
  })

  it('Agora goes through Jogar: the save conflict is asked, then the game opens with the party intent', async () => {
    api.getRomMetadata.mockResolvedValue(META)
    api.alvanistaFriends.mockResolvedValue([
      { id: 'alva_g', username: 'kess', avatarUrl: null, profileUrl: 'x', online: true, playingNow: null },
    ])
    api.partyCreate.mockResolvedValue({ id: 'p1' })
    await mount()
    await act(async () => markButton()!.click())
    await settle()
    const inDialog = (label: string) =>
      [...dialog()!.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.includes(label))
    await act(async () => inDialog('kess')!.click())
    await act(async () => inDialog(i18n.t('parties.mark.when.now'))!.click())
    await act(async () => inDialog(i18n.t('parties.mark.submit'))!.click())
    await settle()
    expect(api.partyCreate).toHaveBeenCalledWith('r1', null, 'alva_g', null)
    // O conflito de save da página é perguntado antes de abrir.
    expect(where()).toBe('/game/r1')
    expect(dialog()?.textContent).toContain('Zelda mudou nas duas máquinas')
    await act(async () => byText('Decidir depois')!.click())
    await settle()
    expect(where()).toBe('/play/r1')
    const state = JSON.parse(host.querySelector('[data-testid="where"]')!.getAttribute('data-state')!)
    expect(state.netplay).toEqual({ kind: 'host', partyId: 'p1', inviteAlvaId: 'alva_g' })
    expect(api.partyArmLaunch).not.toHaveBeenCalled()
  })
})
