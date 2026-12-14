// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import type { ExternalCatalogHitDto, ExternalGamesStateDto } from '../../lib/tauri'
import { SettingsPcGames } from './SettingsPcGames'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const mocks = vi.hoisted(() => ({
  externalGamesState: vi.fn<() => Promise<ExternalGamesStateDto>>(),
  externalGamesSetPrefs:
    vi.fn<
      (
        enabled: boolean,
        autoCheckin: boolean,
        minStableSecs: number,
        showInLibrary?: boolean,
        sharePresence?: boolean,
        autoLinkCatalog?: boolean,
      ) => Promise<ExternalGamesStateDto>
    >(),
  externalGamesLaunch: vi.fn<(key: string) => Promise<void>>(),
  externalGamesRescan: vi.fn<() => Promise<ExternalGamesStateDto>>(),
  externalGamesAddGameDir: vi.fn<(dirPath: string) => Promise<ExternalGamesStateDto>>(),
  externalGamesRemoveGameDir: vi.fn<(dirPath: string) => Promise<ExternalGamesStateDto>>(),
  pickFolder: vi.fn<() => Promise<string | null>>(),
  externalGamesSetLink:
    vi.fn<
      (
        key: string,
        gameId: string | null,
        gameTitle: string | null,
        cover: string | null,
      ) => Promise<ExternalGamesStateDto>
    >(),
  externalGamesSetIgnored:
    vi.fn<(key: string, ignored: boolean) => Promise<ExternalGamesStateDto>>(),
  externalGamesSetScreenshotPrefs:
    vi.fn<(watch: boolean, autoUpload: boolean) => Promise<ExternalGamesStateDto>>(),
  externalGamesUploadScreenshot: vi.fn<(path: string) => Promise<ExternalGamesStateDto>>(),
  externalGamesSearchCatalog: vi.fn<(query: string) => Promise<ExternalCatalogHitDto[]>>(),
  onExternalGamesChanged: vi.fn(() => () => {}),
  pcSavesStatus: vi.fn(),
  pcSavesList: vi.fn(),
  pcSavesSyncNow: vi.fn(),
  onPcSavesEvent: vi.fn(() => () => {}),
  retroarchStatus: vi.fn(),
  retroarchApplyReemuToken: vi.fn(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    externalGamesState: mocks.externalGamesState,
    externalGamesSetPrefs: mocks.externalGamesSetPrefs,
    externalGamesLaunch: mocks.externalGamesLaunch,
    externalGamesRescan: mocks.externalGamesRescan,
    externalGamesAddGameDir: mocks.externalGamesAddGameDir,
    externalGamesRemoveGameDir: mocks.externalGamesRemoveGameDir,
    pickFolder: mocks.pickFolder,
    externalGamesSetLink: mocks.externalGamesSetLink,
    externalGamesSetIgnored: mocks.externalGamesSetIgnored,
    externalGamesSetScreenshotPrefs: mocks.externalGamesSetScreenshotPrefs,
    externalGamesUploadScreenshot: mocks.externalGamesUploadScreenshot,
    externalGamesSearchCatalog: mocks.externalGamesSearchCatalog,
    onExternalGamesChanged: mocks.onExternalGamesChanged,
    pcSavesStatus: mocks.pcSavesStatus,
    pcSavesList: mocks.pcSavesList,
    pcSavesSyncNow: mocks.pcSavesSyncNow,
    onPcSavesEvent: mocks.onPcSavesEvent,
    retroarchStatus: mocks.retroarchStatus,
    retroarchApplyReemuToken: mocks.retroarchApplyReemuToken,
  }
})

const sampleState: ExternalGamesStateDto = {
  prefs: {
    enabled: true,
    sharePresence: false,
    autoLinkCatalog: false,
    autoCheckin: false,
    minStableSecs: 30,
    showInLibrary: true,
    watchScreenshots: true,
    autoUploadScreenshots: false,
    extraScreenshotDirs: [],
    extraGameDirs: [],
  },
  running: {
    key: 'steam:1145360',
    store: 'steam',
    storeId: '1145360',
    title: 'Hades',
    source: 'steam_registry',
    matchedProcess: null,
    gameId: null,
    alvanistaTitle: null,
    cover: null,
  },
  pendingTitle: null,
  games: [
    {
      key: 'steam:1145360',
      store: 'steam',
      storeId: '1145360',
      title: 'Hades',
      installDir: 'D:\\SteamLibrary\\steamapps\\common\\Hades',
      isCustom: false,
      gameId: null,
      alvanistaTitle: null,
      cover: null,
      ignored: false,
      autoMatched: false,
      running: true,
      launchable: true,
    },
  ],
  recentScreenshots: [
    {
      path: 'D:\\Steam\\userdata\\123\\760\\remote\\1145360\\screenshots\\20261212_1.png',
      fileName: '20261212_1.png',
      gameKey: 'steam:1145360',
      gameTitle: 'Hades',
      source: 'steam',
      capturedAtMs: 1797100000000,
      status: 'detected',
      itemId: null,
      error: null,
    },
  ],
}

describe('SettingsPcGames', () => {
  let host: HTMLDivElement
  let unmount: (() => Promise<void>) | null = null

  beforeEach(() => {
    vi.clearAllMocks()
    host = document.createElement('div')
    document.body.appendChild(host)
    mocks.externalGamesState.mockResolvedValue(sampleState)
    mocks.pcSavesStatus.mockResolvedValue({
      running: true,
      optedIn: true,
      paused: null,
      hasSyncToken: true,
      companionRunning: false,
    })
    mocks.pcSavesList.mockResolvedValue([
      {
        key: 'steam:1145360',
        title: 'Hades',
        store: 'steam',
        store_id: '1145360',
        install_dir: 'D:\\SteamLibrary\\steamapps\\common\\Hades',
        status: { kind: 'up_to_date' },
        enabled: true,
        include_config: false,
        total_bytes: 2048,
        snapshot_count: 2,
        last_saved_at: null,
        last_device: 'ReEmu (Windows)',
        manifest_name: 'Hades',
        conflict: null,
      },
    ])
    mocks.pcSavesSyncNow.mockResolvedValue(undefined)
    mocks.retroarchStatus.mockResolvedValue({
      installed: true,
      running: false,
      connected: false,
      hasSyncToken: true,
      configs: ['C:\\RetroArch\\retroarch.cfg'],
    })
    mocks.retroarchApplyReemuToken.mockResolvedValue({
      path: 'C:\\RetroArch\\retroarch.cfg',
      backup: 'C:\\RetroArch\\retroarch.cfg.alvanista.bak',
      label: 'ReEmu (Windows)',
    })
    mocks.externalGamesSearchCatalog.mockResolvedValue([
      {
        gameId: '550e8400-e29b-41d4-a716-446655440000',
        title: 'Hades',
        platforms: ['pc'],
        releaseDate: '2020-09-17',
        cover: null,
      },
    ])
    mocks.externalGamesSetLink.mockResolvedValue({
      ...sampleState,
      running: {
        ...sampleState.running!,
        gameId: '550e8400-e29b-41d4-a716-446655440000',
        alvanistaTitle: 'Hades',
      },
    })
  })

  afterEach(async () => {
    if (unmount) {
      await unmount()
      unmount = null
    }
    host.remove()
  })

  async function mountScreen() {
    const root = createRoot(host)
    await act(async () => {
      root.render(
        <FluentProvider theme={webDarkTheme}>
          <SettingsPcGames />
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

  function findButton(label: RegExp): HTMLButtonElement {
    const btn = Array.from(host.querySelectorAll('button')).find((b) =>
      label.test(b.textContent ?? ''),
    )
    expect(btn).toBeTruthy()
    return btn!
  }

  it('exibe jogo rodando e permite vincular manualmente ao catálogo do Alvanista', async () => {
    await mountScreen()
    expect(host.textContent).toContain('Jogando Hades')

    await act(async () => {
      findButton(/Vincular ao Alvanista/i).click()
    })

    await act(async () => {
      findButton(/^Buscar$/i).click()
      await new Promise((r) => setTimeout(r, 25))
    })

    expect(mocks.externalGamesSearchCatalog).toHaveBeenCalledWith('Hades')

    await act(async () => {
      findButton(/Selecionar/i).click()
      await new Promise((r) => setTimeout(r, 25))
    })

    expect(mocks.externalGamesSetLink).toHaveBeenCalledWith(
      'steam:1145360',
      '550e8400-e29b-41d4-a716-446655440000',
      'Hades',
      null,
    )

    // Verifica que a screenshot detectada na sessão aparece e pode ser enviada manualmente.
    expect(host.textContent).toContain('20261212_1.png')
    mocks.externalGamesUploadScreenshot.mockResolvedValue({
      ...sampleState,
      recentScreenshots: [
        { ...sampleState.recentScreenshots[0], status: 'uploaded', itemId: 'item-1' },
      ],
    })
    await act(async () => {
      findButton(/Enviar agora/i).click()
      await new Promise((r) => setTimeout(r, 25))
    })
    expect(mocks.externalGamesUploadScreenshot).toHaveBeenCalledWith(
      'D:\\Steam\\userdata\\123\\760\\remote\\1145360\\screenshots\\20261212_1.png',
    )

    // Verifica que a seção de Cloud Save de PC renderiza e dispara sincronização.
    expect(host.textContent).toContain('Cloud Save de jogos do PC')
    await act(async () => {
      findButton(/Sincronizar agora/i).click()
      await new Promise((r) => setTimeout(r, 25))
    })
    expect(mocks.pcSavesSyncNow).toHaveBeenCalledTimes(1)

    // Verifica que o pareamento RetroArch aparece e emite um token exclusivo.
    expect(host.textContent).toContain('Pareamento WebDAV do RetroArch')
    await act(async () => {
      findButton(/Emitir token exclusivo para o RetroArch/i).click()
      await new Promise((r) => setTimeout(r, 25))
    })
    expect(mocks.retroarchApplyReemuToken).toHaveBeenCalledWith('C:\\RetroArch\\retroarch.cfg')
  })

  it('exibe jogos do Xbox e locais e permite adicionar pasta extra de jogos locais', async () => {
    const xboxAndLocalState: ExternalGamesStateDto = {
      ...sampleState,
      running: null,
      games: [
        {
          key: 'xbox:9NC7NRD0CM11',
          store: 'xbox',
          storeId: '9NC7NRD0CM11',
          title: 'Heretic + Hexen',
          installDir: 'D:\\games\\Heretic + Hexen',
          isCustom: false,
          gameId: null,
          alvanistaTitle: null,
          cover: null,
          ignored: false,
          autoMatched: false,
          running: false,
          launchable: true,
        },
        {
          key: 'local:c:/game/factorynightshift',
          store: 'local',
          storeId: 'c:/game/factorynightshift',
          title: 'FactoryNightShift',
          installDir: 'C:\\Game\\FactoryNightShift',
          isCustom: false,
          gameId: null,
          alvanistaTitle: null,
          cover: null,
          ignored: false,
          autoMatched: false,
          running: false,
          launchable: true,
        },
      ],
    }
    mocks.externalGamesState.mockResolvedValueOnce(xboxAndLocalState)
    mocks.pickFolder.mockResolvedValueOnce('E:\\MeusJogos')
    mocks.externalGamesAddGameDir.mockResolvedValueOnce({
      ...xboxAndLocalState,
      prefs: {
        ...xboxAndLocalState.prefs,
        extraGameDirs: ['E:\\MeusJogos'],
      },
    })

    await mountScreen()
    expect(host.textContent).toContain('Heretic + Hexen')
    expect(host.textContent).toContain('Xbox')
    expect(host.textContent).toContain('FactoryNightShift')
    expect(host.textContent).toContain('Local')

    await act(async () => {
      findButton(/Adicionar pasta de jogos/i).click()
      await new Promise((r) => setTimeout(r, 25))
    })

    expect(mocks.externalGamesAddGameDir).toHaveBeenCalledWith('E:\\MeusJogos')
    expect(host.textContent).toContain('E:\\MeusJogos')
  })

  it('exibe interruptores de presença e vínculo automático desligados por padrão e permite ativá-los', async () => {
    mocks.externalGamesSetPrefs.mockImplementation(
      async (enabled, autoCheckin, minStableSecs, showInLibrary, sharePresence, autoLinkCatalog) => ({
        ...sampleState,
        prefs: {
          ...sampleState.prefs,
          enabled,
          autoCheckin,
          minStableSecs,
          showInLibrary: showInLibrary ?? sampleState.prefs.showInLibrary,
          sharePresence: sharePresence ?? sampleState.prefs.sharePresence,
          autoLinkCatalog: autoLinkCatalog ?? sampleState.prefs.autoLinkCatalog,
        },
      }),
    )

    await mountScreen()
    expect(host.textContent).toContain('Mostrar jogos de PC na presença do Alvanista')
    expect(host.textContent).toContain('Vincular automaticamente ao catálogo do Alvanista')

    const switches = Array.from(host.querySelectorAll<HTMLInputElement>('input[role="switch"]'))
    // Ordem em Detecção de jogos do PC: enabled (0), showInLibrary (1), sharePresence (2), autoLinkCatalog (3), autoCheckin (4)
    expect(switches[2]?.checked).toBe(false)
    expect(switches[3]?.checked).toBe(false)

    await act(async () => {
      switches[2]!.click()
      await new Promise((r) => setTimeout(r, 25))
    })
    expect(mocks.externalGamesSetPrefs).toHaveBeenCalledWith(true, false, 30, true, true, false)

    await act(async () => {
      switches[3]!.click()
      await new Promise((r) => setTimeout(r, 25))
    })
    expect(mocks.externalGamesSetPrefs).toHaveBeenCalledWith(true, false, 30, true, true, true)
  })
})
