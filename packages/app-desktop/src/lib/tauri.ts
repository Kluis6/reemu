// Wrappers finos sobre os comandos/eventos do backend Rust.
// Tudo tolera rodar fora do Tauri (ex: `vite` puro no navegador) — nesse
// caso os comandos rejeitam e os listeners viram no-op.

import { open as openNativeDialog } from '@tauri-apps/plugin-dialog'
import i18n from '../i18n'
import { useFilePickerStore } from '../stores/useFilePickerStore'
import { inNavMode } from './focusNav'
import type { InputFocus } from '../stores/useFocusStore'
// Gerados do Rust (`cargo test`, ts-rs). Não editar à mão.
import type { CatalogCore } from './bindings/CatalogCore'
import type { CatalogSearchGame } from './bindings/CatalogSearchGame'
import type { CatalogStatus } from './bindings/CatalogStatus'
import type { LiveState } from './bindings/LiveState'
import type { VoiceDevicesDto } from './bindings/VoiceDevicesDto'
import type { VoiceStatusDto } from './bindings/VoiceStatusDto'
import type { AspectInfo } from './bindings/AspectInfo'
import type { AspectSettings } from './bindings/AspectSettings'
import type { AudioConfig } from './bindings/AudioConfig'
import type { BezelCatalogItem } from './bindings/BezelCatalogItem'
import type { BezelProgress } from './bindings/BezelProgress'
import type { BiosStatus } from './bindings/BiosStatus'
import type { BiosScanResult } from './bindings/BiosScanResult'
import type { Cheat } from './bindings/Cheat'
import type { ControllerDriverSettings } from './bindings/ControllerDriverSettings'
import type { ControllerPortState } from './bindings/ControllerPortState'
import type { ControllerTypeChoice } from './bindings/ControllerTypeChoice'
import type { CoreOption } from './bindings/CoreOption'
import type { CuratedPreset } from './bindings/CuratedPreset'
import type { DevicePort } from './bindings/DevicePort'
import type { DirListing } from './bindings/DirListing'
import type { DiskControlState } from './bindings/DiskControlState'
import type { GameMetadata } from './bindings/GameMetadata'
import type { Gamepad } from './bindings/Gamepad'
import type { HardwareInfo } from './bindings/HardwareInfo'
import type { HardwarePayload } from './bindings/HardwarePayload'
import type { AppearanceDoc } from './appearanceGroup'
import type { CopyReport } from './bindings/CopyReport'
import type { SettingsGroupReport } from './bindings/SettingsGroupReport'
import type { SettingsGroupSent } from './bindings/SettingsGroupSent'
import type { SettingsPreview } from './bindings/SettingsPreview'
import type { SettingsSent } from './bindings/SettingsSent'
import type { SettingsUndoInfo } from './bindings/SettingsUndoInfo'
import type { SettingsUpload } from './bindings/SettingsUpload'
import type { Quota } from './bindings/Quota'
import type { SaveLineStatus } from './bindings/SaveLineStatus'
import type { Side } from './bindings/Side'
import type { SyncConflict } from './bindings/SyncConflict'
import type { SyncMachine } from './bindings/SyncMachine'
import type { SyncStatus } from './bindings/SyncStatus'
import type { SyncVersion } from './bindings/SyncVersion'
import type { HdrStatus } from './bindings/HdrStatus'
import type { VsyncStatus } from './bindings/VsyncStatus'
import type { VsyncMode } from './bindings/VsyncMode'
import type { KeyboardBinding } from './bindings/KeyboardBinding'
import type { MetadataConfig } from './bindings/MetadataConfig'
import type { PendingMatch } from './bindings/PendingMatch'
import type { Profile } from './bindings/Profile'
import type { RomEntry } from './bindings/RomEntry'
import type { RomShader } from './bindings/RomShader'
import type { RomSource } from './bindings/RomSource'
import type { RemoteState } from './bindings/RemoteState'
import type { RemoteStates } from './bindings/RemoteStates'
import type { SaveState } from './bindings/SaveState'
import type { StateNote } from './bindings/StateNote'
import type { ScanProgress } from './bindings/ScanProgress'
import type { ScanReport } from './bindings/ScanReport'
import type { ScrapeProgress } from './bindings/ScrapeProgress'
import type { ShaderAssignments } from './bindings/ShaderAssignments'
import type { ShaderInfo } from './bindings/ShaderInfo'
import type { ShaderPackProgress } from './bindings/ShaderPackProgress'
import { isWallpaperId, type WallpaperId } from './wallpapers'
import type { ShaderPackStatus } from './bindings/ShaderPackStatus'
import type { ShaderParam } from './bindings/ShaderParam'
import type { UserShaderPreset } from './bindings/UserShaderPreset'
import type { SlangpEntry } from './bindings/SlangpEntry'
import type { RewindSettings } from './bindings/RewindSettings'
import type { RunAheadSettings } from './bindings/RunAheadSettings'
import type { SystemSettings } from './bindings/SystemSettings'
import type { BackgroundStatus } from './bindings/BackgroundStatus'
import type { BackgroundWorkload } from './bindings/BackgroundWorkload'
import type { RadarCommunity } from './bindings/RadarCommunity'
import type { RadarEpisode } from './bindings/RadarEpisode'
import type { RadarEpisodesPage } from './bindings/RadarEpisodesPage'
import type { RadarEventInput } from './bindings/RadarEventInput'
import type { RadarFeed } from './bindings/RadarFeed'
import type { RadarItem } from './bindings/RadarItem'
import type { RadarListenReportInput } from './bindings/RadarListenReportInput'
import type { RadarMedia } from './bindings/RadarMedia'
import type { RadarNotification } from './bindings/RadarNotification'
import type { RadarPodcastSummary } from './bindings/RadarPodcastSummary'
import type { RadarPublisher } from './bindings/RadarPublisher'
import type { UpdateInfo } from './bindings/UpdateInfo'
import type { VideoConfig } from './bindings/VideoConfig'
import type { InstalledCore } from './bindings/InstalledCore'
import type { LoadedGame } from './bindings/LoadedGame'
import type { RaAchievement } from './bindings/RaAchievement'
import type { RaChallenge } from './bindings/RaChallenge'
import type { RaGameLoadedEvent } from './bindings/RaGameLoadedEvent'
import type { RaGameView } from './bindings/RaGameView'
import type { RaHardcoreNoticeEvent } from './bindings/RaHardcoreNoticeEvent'
import type { RaLeaderboard } from './bindings/RaLeaderboard'
import type { RaLeaderboardEntriesView } from './bindings/RaLeaderboardEntriesView'
import type { RaLeaderboardEntry } from './bindings/RaLeaderboardEntry'
import type { RaLeaderboardEvent } from './bindings/RaLeaderboardEvent'
import type { RaLiveUpdatedEvent } from './bindings/RaLiveUpdatedEvent'
import type { RaPauseBlockedEvent } from './bindings/RaPauseBlockedEvent'
import type { RaStatus } from './bindings/RaStatus'
import type { RaTracker } from './bindings/RaTracker'
import type { RaUnlockEvent } from './bindings/RaUnlockEvent'
import type { PartnerGameAchievementItem } from './bindings/PartnerGameAchievementItem'
import type { PartnerGameAchievements } from './bindings/PartnerGameAchievements'
import type { PartnerGameRankingEntry } from './bindings/PartnerGameRankingEntry'
import type { PartnerGameRankings } from './bindings/PartnerGameRankings'
import type { PartnerGameRankingYourPosition } from './bindings/PartnerGameRankingYourPosition'
import type { PartnerRankingEntry } from './bindings/PartnerRankingEntry'
import type { PartnerRankingsPage } from './bindings/PartnerRankingsPage'
import type { PartnerRankingYourPosition } from './bindings/PartnerRankingYourPosition'
import type { NetplayInviteDto } from './bindings/NetplayInviteDto'
import type { NetplayPeerDto } from './bindings/NetplayPeerDto'
import type { NetplayPhase } from './bindings/NetplayPhase'
import type { NetplaySettings } from './bindings/NetplaySettings'
import type { NetplayStatusDto } from './bindings/NetplayStatusDto'
import type { NetplayTransferDto } from './bindings/NetplayTransferDto'
import type { NetplayVerifiedDto } from './bindings/NetplayVerifiedDto'
import type { PartyInviteEventDto } from './bindings/PartyInviteEventDto'
import type { PartyListDto } from './bindings/PartyListDto'
import type { PartyRequestEventDto } from './bindings/PartyRequestEventDto'
import type { PartyUpdatedEventDto } from './bindings/PartyUpdatedEventDto'
import type { PartyDto } from './bindings/PartyDto'
import type { ActiveCommunityWallpaper } from './bindings/ActiveCommunityWallpaper'
import type { CommunityCatalog } from './bindings/CommunityCatalog'
import type { CommunityLocalizedText } from './bindings/CommunityLocalizedText'
import type { CommunityWallpaper } from './bindings/CommunityWallpaper'

const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!inTauri) throw new Error(`fora do Tauri: ${cmd}`)
  const { invoke } = await import('@tauri-apps/api/core')
  return invoke<T>(cmd, args)
}

export async function onFocusChanged(cb: (focus: InputFocus) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<{ focus: InputFocus }>('focus-changed', (e) => cb(e.payload.focus))
}

export const toggleFocus = () => invoke<InputFocus>('toggle_focus')
export const inputKey = (
  code: string,
  pressed: boolean,
  key?: string,
  modifiers?: number,
  repeat?: boolean,
) => invoke<void>('input_key', { code, pressed, key, modifiers, repeat })
export const currentFocus = () => invoke<InputFocus>('current_focus')
export const sessionState = () => invoke<'Idle' | 'Running' | 'Paused'>('session_state')

export type { LoadedGame }
/** Um conflito do game save achado pela checagem da nuvem antes de abrir para o
 *  load com o código `syncConflict` (nenhum core abre). `decideLater`: a pessoa
 *  já respondeu "Decidir depois", e o jogo abre com o save desta máquina. */
export const loadGame = (coreId: string, romPath: string, romId?: string, decideLater = false) =>
  invoke<LoadedGame>('load_game', { coreId, romPath, romId: romId ?? null, decideLater })
export const unloadGame = () => invoke<void>('unload_game')

export type { ControllerPortState, ControllerTypeChoice, DiskControlState }

export const getDiskState = () => invoke<DiskControlState | null>('get_disk_state')
export const switchDisk = (index: number) => invoke<DiskControlState>('switch_disk', { index })
export const getControllerPorts = () => invoke<ControllerPortState[]>('get_controller_ports')
export const setControllerPortDevice = (port: number, deviceId: number) =>
  invoke<boolean>('set_controller_port_device', { port, deviceId })

/** Quadro do jogo: cabeçalho de `FRAME_HEADER` bytes (`[w][h][decoGen]
 *  [cx cy hw hh f32][proporção f32][zoom da moldura f32]`, LE) + RGBA8.
 *  Vazio = sem quadro novo. */
export const pollFrame = () => invoke<ArrayBuffer>('poll_frame')

/** Modo canvas: tamanho, em pixels físicos, da área onde o jogo é desenhado —
 *  o "viewport" dos shaders (spec slang: `FinalViewportSize`). */
export const setVideoViewport = (width: number, height: number) =>
  invoke<void>('set_video_viewport', { width, height })
export const FRAME_HEADER = 36

/** Moldura ativa do modo canvas: `[decoGen][w][h]` (u32 LE) + RGBA8.
 *  Vazio = sem moldura. Buscada só quando `decoGen` do quadro muda. */
export const decorationImage = () => invoke<ArrayBuffer>('decoration_image')

/** `true` = vídeo numa surface nativa atrás da webview (`REEMU_NATIVE_VIDEO=1`);
 *  a PlayScreen fica transparente e não roda o loop do canvas. */
export const nativeVideoActive = () => invoke<boolean>('native_video_active')
/** Protótipo `REEMU_WIN_OVERLAY` (Windows): jogo atrás da webview transparente —
 *  o menu de pausa fica por cima do jogo, sem print de fundo. */
export const nativeVideoOverlay = () => invoke<boolean>('native_video_overlay')

// Configurações › Sistema (src-tauri/src/system.rs) e segundo plano (`background.rs`).
export type {
  BackgroundStatus,
  BackgroundWorkload,
  RewindSettings,
  RunAheadSettings,
  SystemSettings,
}
export const getSystemSettings = () => invoke<SystemSettings>('get_system_settings')
export const getBackgroundStatus = () => invoke<BackgroundStatus>('background_status')
export async function onBackgroundState(
  cb: (status: BackgroundStatus) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<BackgroundStatus>('background-state', (e) => cb(e.payload))
}
export const getRewindSettings = () => invoke<RewindSettings>('get_rewind_settings')
export const setRewindSettings = (enabled: boolean, budgetMb: number) =>
  invoke<RewindSettings>('set_rewind_settings', { enabled, budgetMb })
export const getRunAheadSettings = () => invoke<RunAheadSettings>('get_run_ahead_settings')
export const setRunAheadSettings = (frames: number) =>
  invoke<RunAheadSettings>('set_run_ahead_settings', { frames })
export async function onRewindState(cb: (active: boolean) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<{ active: boolean }>('rewind-state', (e) => cb(e.payload.active))
}

/** Configurações › Sistema › Hardware (`commands/hardware.rs`). */
export type { HardwareInfo }
export const getHardwareInfo = () => invoke<HardwareInfo>('get_hardware_info')

/** Prévia de shader (Configurações › Vídeo): a cena de exemplo sem shader
 *  (PNG 320×240) e com o preset ativo, renderizada em `width`×`height`. */
export type PreviewScene = '2d' | '3d'
export const shaderPreviewSource = (scene: PreviewScene) =>
  invoke<ArrayBuffer>('shader_preview_source', { scene })
export const renderShaderPreview = (width: number, height: number, scene: PreviewScene) =>
  invoke<ArrayBuffer>('render_shader_preview', { width, height, scene })
export const setAutostart = (enabled: boolean) => invoke<void>('set_autostart', { enabled })
export const setStartFullscreen = (enabled: boolean) =>
  invoke<void>('set_start_fullscreen', { enabled })
export const setMinimizeToTray = (enabled: boolean) =>
  invoke<void>('set_minimize_to_tray', { enabled })
export const setCloseToTray = (enabled: boolean) =>
  invoke<void>('set_close_to_tray', { enabled })
export const setStartInTray = (enabled: boolean) =>
  invoke<void>('set_start_in_tray', { enabled })
export const enterTray = () => invoke<void>('enter_tray')

/** Driver de controle do SDL (Configurações › Controles, só no Windows —
 *  `input_desktop::pad_source::Driver`). */
export type ControllerDriver = 'auto' | 'xinput' | 'directinput' | 'wgi'
export const CONTROLLER_DRIVERS: ControllerDriver[] = ['auto', 'xinput', 'directinput', 'wgi']
export type { ControllerDriverSettings }
export const getControllerDriver = () =>
  invoke<ControllerDriverSettings>('get_controller_driver')
/** Troca na hora (reinicia só a leitura dos controles) e salva. */
export const setControllerDriver = (driver: ControllerDriver) =>
  invoke<void>('set_controller_driver', { driver })
export const getNavAcceleration = () => invoke<boolean>('get_nav_acceleration')
export const setNavAcceleration = (enabled: boolean) =>
  invoke<void>('set_nav_acceleration', { enabled })
/** Rótulos localizados do menu e status do ícone da bandeja. */
export const setTrayLabels = (
  open: string,
  quit: string,
  extra?: {
    idleStatus?: string
    syncNow?: string
    syncingSaves?: string
    syncingCatalog?: string
  },
) =>
  invoke<void>('set_tray_labels', {
    open,
    quit,
    idleStatus: extra?.idleStatus ?? null,
    syncNow: extra?.syncNow ?? null,
    syncingSaves: extra?.syncingSaves ?? null,
    syncingCatalog: extra?.syncingCatalog ?? null,
  })

export type { AudioConfig }
export const getAudioConfig = () => invoke<AudioConfig>('get_audio_config')
export const updateAudioConfig = (config: AudioConfig) =>
  invoke<void>('update_audio_config', { config })

export type { VideoConfig }
export const getVideoConfig = () => invoke<VideoConfig>('get_video_config')

/** Estado do HDR na janela do jogo (`video_hdr_status`). */
export type { HdrStatus }
export const getHdrStatus = () => invoke<HdrStatus>('video_hdr_status')
/** Sincronia vertical da janela do jogo (`video_vsync_status`, issue #112). */
export type { VsyncStatus, VsyncMode }
export const getVsyncStatus = () => invoke<VsyncStatus>('video_vsync_status')
export const updateVideoConfig = (config: VideoConfig) =>
  invoke<void>('update_video_config', { config })

export const quitApp = () => invoke<void>('quit_app')

/** Desliga o computador pelo menu de energia. */
export const shutdownSystem = () => invoke<void>('shutdown_system')

/** Reinicia o computador pelo menu de energia. */
export const restartSystem = () => invoke<void>('restart_system')
export const isFullscreen = () => invoke<boolean>('is_fullscreen')
export const setFullscreen = (value: boolean) => invoke<void>('set_fullscreen', { value })

/** Preset "de 1 clique" que aponta pro pacote `slang-shaders`. */
export type { CuratedPreset }
export type { ShaderAssignments, ShaderInfo }
export const getShaderInfo = () => invoke<ShaderInfo>('get_shader_info')
export const getShaderAssignments = () => invoke<ShaderAssignments>('get_shader_assignments')

export type ShaderScope = 'default' | 'system' | 'rom'
/** Problema conhecido de um preset na GPU (lista em `gpu/known_issues.txt`):
 *  `gpuHang` = trava a GPU (a imagem para); `renderError` = erro ao
 *  renderizar (o ReEmu volta pro padrão sozinho). */
export type ShaderIssue = 'gpuHang' | 'renderError'
/** `scope`: undefined = só nesta sessão; 'default' = todos os jogos;
 *  'system' (+`systemId` ou derivado do `romId`) = uma plataforma;
 *  'rom' (+`romId`) = só esse jogo (`name` vazio = limpar a atribuição). */
export const setShader = (
  name: string,
  scope?: ShaderScope,
  romId?: string,
  systemId?: string,
) =>
  // devolve o problema conhecido do preset escolhido, se houver
  invoke<ShaderIssue | null>('set_shader', {
    name,
    scope: scope ?? null,
    systemId: systemId ?? null,
    romId: romId ?? null,
  })

export type { RomShader }
export const getRomShader = (romId: string) => invoke<RomShader>('get_rom_shader', { romId })

/** Um `.slangp` achado varrendo a pasta de shaders do usuário. `category` é a
 *  subpasta de topo (`crt`, `handheld`…) ou `''` pros presets na raiz. */
export type { SlangpEntry }
export const listSlangpDir = (root: string) =>
  invoke<SlangpEntry[]>('list_slangp_dir', { root })

/** Parâmetro ajustável do shader ativo (`#pragma parameter`). Vazio pros
 *  builtins (plain/crt/lcd). */
export type { ShaderParam }
export const getShaderParams = (
  scope?: ShaderScope,
  romId?: string,
  systemId?: string,
) =>
  invoke<ShaderParam[]>('get_shader_params', {
    scope: typeof scope === 'string' ? scope : null,
    systemId: typeof systemId === 'string' ? systemId : null,
    romId: typeof romId === 'string' ? romId : null,
  })
/** Ajusta um parâmetro agora; `scope` (+`systemId`/`romId`) persiste. */
export const setShaderParam = (
  name: string,
  value: number,
  scope?: ShaderScope,
  romId?: string,
  systemId?: string,
) =>
  invoke<void>('set_shader_param', {
    name,
    value,
    scope: scope ?? null,
    systemId: systemId ?? null,
    romId: romId ?? null,
  })
/** Volta os parâmetros pros defaults do preset (limpa os overrides do escopo). */
export const resetShaderParams = (
  scope?: ShaderScope,
  romId?: string,
  systemId?: string,
) =>
  invoke<void>('reset_shader_params', {
    scope: scope ?? null,
    systemId: systemId ?? null,
    romId: romId ?? null,
  })

/** Preset de shader do usuário (docs/ai-context/31-presets-de-shader.md):
 *  `id` é `user:<id>`, o valor que `setShader` aceita. */
export type { UserShaderPreset }
export const listUserShaderPresets = () =>
  invoke<UserShaderPreset[]>('list_shader_user_presets')
/** Salva o shader e os valores que valem agora no escopo como um preset novo;
 *  o escopo passa a usá-lo. */
export const saveUserShaderPreset = (
  name: string,
  description: string,
  scope: ShaderScope,
  romId?: string,
  systemId?: string,
) =>
  invoke<UserShaderPreset>('save_shader_user_preset', {
    name,
    description,
    scope,
    systemId: systemId ?? null,
    romId: romId ?? null,
  })
/** Leva os ajustes do escopo para o preset que ele usa (vale em todos os
 *  lugares com o preset). */
export const updateUserShaderPreset = (
  id: string,
  scope: ShaderScope,
  romId?: string,
  systemId?: string,
) =>
  invoke<UserShaderPreset>('update_shader_user_preset', {
    id,
    scope,
    systemId: systemId ?? null,
    romId: romId ?? null,
  })
export const renameUserShaderPreset = (id: string, name: string, description: string) =>
  invoke<UserShaderPreset>('rename_shader_user_preset', { id, name, description })
export const duplicateUserShaderPreset = (id: string, name: string) =>
  invoke<UserShaderPreset>('duplicate_shader_user_preset', { id, name })
/** Apaga o preset; quem o usava fica com o shader-base e os mesmos valores.
 *  Devolve quantos lugares foram convertidos. */
export const deleteUserShaderPreset = (id: string) =>
  invoke<number>('delete_shader_user_preset', { id })
export const exportUserShaderPreset = (id: string, destDir: string) =>
  invoke<string>('export_shader_user_preset', { id, destDir })
export const importUserShaderPreset = (srcPath: string, name?: string) =>
  invoke<UserShaderPreset>('import_shader_user_preset', { srcPath, name: name ?? null })

/** Importa uma pasta de bezels (formato Bezel Project/RetroBat). Devolve
 *  quantas atribuições foram gravadas. */
export const importDecorationPack = (path: string) =>
  invoke<number>('import_decoration_pack', { path })
export const clearDecorations = () => invoke<void>('clear_decorations')

/** Um sistema do catálogo de bezels do The Bezel Project. */
export type { BezelCatalogItem }
export const bezelCatalog = () =>
  invoke<BezelCatalogItem[]>('bezel_catalog')
/** Sistemas com molduras baixadas que têm versão nova no The Bezel Project.
 *  O backend consulta o GitHub no máximo a cada 6 h; `force` consulta agora. */
export const bezelUpdates = (force = false) =>
  invoke<string[]>('bezel_updates', { force })
/** O pacote `slang-shaders` baixado tem versão nova no GitHub? O backend
 *  consulta no máximo a cada 6 h; `force` consulta agora. */
export const shaderPackUpdate = (force = false) =>
  invoke<boolean>('shader_pack_update', { force })

export type { BezelProgress }
/** Baixa o pack de bezels de um sistema (The Bezel Project) e re-importa a
 *  árvore. Devolve o total de atribuições gravadas. */
export async function downloadBezelPack(
  systemId: string,
  onProgress?: (p: BezelProgress) => void,
): Promise<number> {
  if (!inTauri) throw new Error('fora do Tauri: download_bezel_pack')
  const { invoke: raw, Channel } = await import('@tauri-apps/api/core')
  const ch = new Channel<BezelProgress>()
  if (onProgress) ch.onmessage = onProgress
  return raw<number>('download_bezel_pack', { systemId, onProgress: ch })
}

export type { InstalledCore }
export const listInstalledCores = () => invoke<InstalledCore[]>('list_installed_cores')

/** Proporção da imagem: a do core, fixa, ou a janela inteira. */
export type AspectValue = 'core' | '4:3' | '16:9' | 'fill'
export type AspectScope = 'rom' | 'system' | 'default'
export type { AspectInfo, AspectSettings }
export const getAspectSettings = () => invoke<AspectSettings>('get_aspect_settings')
export const getAspect = (romId: string) => invoke<AspectInfo>('get_aspect', { romId })
/** `aspect` null = volta a herdar. Com um jogo aberto, vale na hora. */
export const setAspect = (
  scope: AspectScope,
  romId: string,
  aspect: AspectValue | null,
  systemId?: string,
) =>
  invoke<void>('set_aspect', {
    scope,
    romId: romId || null,
    systemId: systemId ?? null,
    aspect,
  })
/** A moldura saiu porque a imagem do jogo está larga demais pra ela. */
export async function onWideBezelOff(cb: () => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen('wide-bezel-off', () => cb())
}

export type { CoreOption }
export const getCoreOptions = (coreId: string, romId?: string) =>
  invoke<CoreOption[]>('get_core_options', { coreId, romId: romId ?? null })
/** `romId` ausente = valor por core; presente = override do jogo. `value`
 *  vazio = limpar (herdar). */
export const setCoreOption = (
  coreId: string,
  key: string,
  value: string,
  romId?: string,
) => invoke<void>('set_core_option', { coreId, key, value, romId: romId ?? null })
export const resetCoreOptions = (coreId: string, romId?: string) =>
  invoke<void>('reset_core_options', { coreId, romId: romId ?? null })

export type { CatalogCore }
export const listCoreCatalog = () => invoke<CatalogCore[]>('list_core_catalog')
export const downloadCore = (coreId: string) => invoke<void>('download_core', { coreId })
export const removeCore = (coreId: string) => invoke<void>('remove_core', { coreId })
/** Ids dos cores instalados com versão nova no buildbot. */
export const checkCoreUpdates = () => invoke<string[]>('check_core_updates')
export const restorePreviousCore = (coreId: string) =>
  invoke<void>('restore_previous_core', { coreId })

/** Arquivo de sistema (BIOS) — status contra `<dados>/system`. Nunca baixa
 *  nada (copyright da fabricante); só confere o que já está no disco. */
export type { BiosStatus }
export const listBiosStatus = (coreId?: string) => invoke<BiosStatus[]>('list_bios_status', { coreId })
export const scanBiosFolder = (path: string) => invoke<BiosScanResult>('scan_bios_folder', { path })
export const importBiosFile = (systemId: string, filename: string, path: string) =>
  invoke<void>('import_bios_file', { systemId, filename, path })
export const removeBiosFile = (systemId: string, filename: string) =>
  invoke<void>('remove_bios_file', { systemId, filename })
/** Pasta `PPSSPP/` (assets do core de PSP) instalada na pasta de sistema? */
export const ppssppAssetsInstalled = () => invoke<boolean>('ppsspp_assets_installed')
/** Baixa os assets do PPSSPP (GPL, buildbot da libretro). Devolve nº de arquivos. */
export const downloadPpssppAssets = () => invoke<number>('download_ppsspp_assets')
/** Pasta `dolphin-emu/Sys/` instalada na pasta de sistema? */
export const dolphinAssetsInstalled = () => invoke<boolean>('dolphin_assets_installed')
/** Baixa os dados `dolphin-emu/Sys/` do buildbot da libretro. Devolve nº de arquivos. */
export const downloadDolphinAssets = () => invoke<number>('download_dolphin_assets')

/** Diálogo nativo de seleção de um arquivo de BIOS (sem filtro de extensão —
 *  vem em `.bin`/`.zip`/etc conforme o sistema). */
export function pickBiosFile(): Promise<string | null> {
  return pickPath({ title: i18n.t('dialogs.pickBios') })
}

/** Grava o diagnóstico num arquivo local e devolve o caminho. */
export const exportDiagnostics = (report: string) =>
  invoke<string>('export_diagnostics', { report })

export const browseDir = (path: string | null, extensions: string[], dirsOnly: boolean) =>
  invoke<DirListing>('browse_dir', { path, extensions, dirsOnly })

/** Com o controle, o navegador do app; com mouse e teclado, a janela do sistema. */
async function pickPath({
  title,
  directory = false,
  extensions = [],
  filterName = '',
}: {
  title: string
  directory?: boolean
  extensions?: string[]
  filterName?: string
}): Promise<string | null> {
  if (!inTauri) return null
  if (inNavMode()) return useFilePickerStore.getState().ask({ title, directory, extensions })
  const sel = await openNativeDialog({
    directory,
    multiple: false,
    title,
    filters: extensions.length > 0 ? [{ name: filterName, extensions }] : undefined,
  })
  return typeof sel === 'string' ? sel : null
}

export type { RomEntry }
export const listRoms = () => invoke<RomEntry[]>('list_roms')
export const removeRom = (romId: string) => invoke<void>('remove_rom', { romId })
export const setRomFavorite = (romId: string, favorite: boolean) =>
  invoke<void>('set_rom_favorite', { romId, favorite })

/** Edição manual: `title` vazio volta pro nome do arquivo; `systemId` vazio não
 *  mexe na plataforma. */
export type GameMetadataEdits = Partial<Record<
  'description' | 'releaseDate' | 'genre' | 'developer' | 'publisher' | 'players' |
  'rating' | 'ageRating' | 'modes' | 'coverUrl' | 'fanartUrl' | 'screenshotUrl' | 'logoUrl',
  string
>>

export const setRomMetadata = (
  romId: string,
  title?: string,
  systemId?: string,
  details?: GameMetadataEdits,
) =>
  invoke<void>('set_rom_metadata', {
    romId,
    title: title ?? null,
    systemId: systemId ?? null,
    details: details ?? null,
  })

// --- metadata / scraping (etapa 09) ---
export type { MetadataConfig }
export const getMetadataConfig = () => invoke<MetadataConfig>('get_metadata_config')
export const setMetadataConfig = (config: MetadataConfig) =>
  invoke<void>('set_metadata_config', { config })

export type { GameMetadata }
export const getRomMetadata = (romId: string, language?: string) =>
  invoke<GameMetadata | null>('get_rom_metadata', { romId, language: language ?? null })

export type { PendingMatch }
export const listPendingMatches = () => invoke<PendingMatch[]>('list_pending_matches')
export const reviewPendingMatch = (romId: string, refresh = false) =>
  invoke<GameMetadata | null>('review_pending_match', { romId, refresh })
export const readGameArtworkFile = (path: string) => invoke<string>('read_game_artwork', { path })
export const resolvePendingMatch = (romId: string, accept: boolean, title?: string, details?: GameMetadataEdits) =>
  invoke<void>('resolve_pending_match', { romId, accept, title: title ?? null, details: details ?? null })
export const resolvePendingMatchesBulk = (romIds: string[], accept: boolean) =>
  invoke<number>('resolve_pending_matches_bulk', { romIds, accept })

export type { ScrapeProgress }
export const metadataScanProgress = () => invoke<ScrapeProgress>('metadata_scan_progress')
export const startMetadataScan = () => invoke<void>('start_metadata_scan')
/** "Buscar de novo" de um jogo: `auto` = aplicado, `pending` = foi pra revisão,
 *  `none` = nenhum provedor achou. Erro `ss_dev_login` = ScreenScraper recusou o app. */
export const rescrapeRom = (romId: string) =>
  invoke<'auto' | 'pending' | 'none'>('rescrape_rom', { romId })
export const cancelMetadataScan = () => invoke<void>('cancel_metadata_scan')

export type { RomSource }
export const listRomSources = () => invoke<RomSource[]>('list_rom_sources')
/** Remove todas as ROMs sob `path`. Devolve quantas saíram. */
export const removeRomSource = (path: string) => invoke<number>('remove_rom_source', { path })
/** Remove todas as ROMs de um sistema (snes, nes, …). Devolve quantas saíram. */
export const removeRomSystem = (systemId: string) =>
  invoke<number>('remove_rom_system', { systemId })
/** Esvazia a biblioteca inteira. Devolve quantas ROMs saíram. */
export const clearLibrary = () => invoke<number>('clear_library')

export type { ShaderPackStatus }
export const shaderPackStatus = () =>
  invoke<ShaderPackStatus>('shader_pack_status')
export type { ShaderPackProgress }
/** Baixa o pacote de slang shaders (buildbot da libretro; GitHub como
 * fallback) — os mesmos que o RetroArch usa. Devolve o caminho instalado. */
export async function downloadShaderPack(
  onProgress?: (p: ShaderPackProgress) => void,
): Promise<string> {
  if (!inTauri) throw new Error('fora do Tauri: download_shader_pack')
  const { invoke: raw, Channel } = await import('@tauri-apps/api/core')
  const ch = new Channel<ShaderPackProgress>()
  if (onProgress) ch.onmessage = onProgress
  return raw<string>('download_shader_pack', { onProgress: ch })
}
export const listSystemCores = () =>
  invoke<Record<string, string>>('list_system_cores')
/** `coreId` vazio limpa a preferência da plataforma. */
export const setSystemCore = (systemId: string, coreId: string) =>
  invoke<void>('set_system_core', { systemId, coreId })

export type { ScanReport }
export type { ScanProgress }
export async function scanLibrary(
  path: string,
  onProgress?: (p: ScanProgress) => void,
): Promise<ScanReport> {
  if (!inTauri) throw new Error('fora do Tauri: scan_library')
  const { invoke: raw, Channel } = await import('@tauri-apps/api/core')
  const ch = new Channel<ScanProgress>()
  if (onProgress) ch.onmessage = onProgress
  return raw<ScanReport>('scan_library', { path, onProgress: ch })
}

/** Varre de novo todas as pastas já adicionadas ("Atualizar biblioteca"). */
export async function rescanLibrary(
  onProgress?: (p: ScanProgress) => void,
): Promise<ScanReport> {
  if (!inTauri) throw new Error('fora do Tauri: rescan_library')
  const { invoke: raw, Channel } = await import('@tauri-apps/api/core')
  const ch = new Channel<ScanProgress>()
  if (onProgress) ch.onmessage = onProgress
  return raw<ScanReport>('rescan_library', { onProgress: ch })
}

/** Diálogo nativo de seleção de pasta. `null` se cancelado / fora do Tauri. */
export function pickFolder(title = i18n.t('dialogs.pickRomFolder')): Promise<string | null> {
  return pickPath({ title, directory: true })
}

/** Diálogo nativo de seleção de arquivo `.slangp`. */
export function pickSlangp(): Promise<string | null> {
  return pickPath({
    title: i18n.t('dialogs.pickSlangp'),
    extensions: ['slangp'],
    filterName: 'slang preset',
  })
}

/** Diálogo de seleção de arquivo `.cht` (libretro cheat). */
export function pickChtFile(): Promise<string | null> {
  return pickPath({
    title: i18n.t('dialogs.pickCht'),
    extensions: ['cht'],
    filterName: 'libretro cheat (.cht)',
  })
}

export type { SaveState }
/** JSON da escolha de tema salva no Rust (`""` se nunca escolheu). */
export const getThemeSelection = () => invoke<string>('get_theme_selection')
export const setThemeSelection = (json: string) => invoke<void>('set_theme_selection', { json })
/** Tempo total de jogo da ROM, em segundos. */
export const getRomPlayTime = (romId: string) => invoke<number>('rom_play_time', { romId })
export const saveState = (romId: string, slot: number | null) =>
  invoke<SaveState>('save_state', { romId, slot })
export const listSaveStates = (romId: string) =>
  invoke<SaveState[]>('list_save_states', { romId })

/** Save state recente de qualquer jogo (`list_recent_save_states`); a miniatura
 *  carrega por `SaveStateThumb` com `stateId`. */
export interface RecentSaveState {
  id: string
  romId: string
  romTitle: string
  slot: number | null
  createdAt: number
  playTimeAtSave: number | null
}
export const listRecentSaveStates = (limit: number) =>
  invoke<RecentSaveState[]>('list_recent_save_states', { limit })

/** Cheat por código de um jogo (`commands/cheats.rs`, doc 17). */
export type { Cheat }
export const listCheats = (romId: string) => invoke<Cheat[]>('list_cheats', { romId })
/** Entra ligado; vale na hora no jogo aberto. */
export const addCheat = (romId: string, description: string, code: string) =>
  invoke<Cheat>('add_cheat', { romId, description, code })
export const updateCheat = (id: number, description: string, code: string, enabled: boolean) =>
  invoke<Cheat>('update_cheat', { id, description, code, enabled })
export const deleteCheat = (id: number) => invoke<void>('delete_cheat', { id })
export const importCheatsCht = (romId: string, path: string) =>
  invoke<number>('import_cheats_cht', { romId, path })
export const downloadLibretroCheats = (romId: string) =>
  invoke<number>('download_libretro_cheats', { romId })
export const loadSaveState = (stateId: string) =>
  invoke<void>('load_save_state', { stateId })
export const deleteSaveState = (stateId: string) =>
  invoke<void>('delete_save_state', { stateId })

/** PNG do frame que estava na tela quando o menu de pausa abriu (vídeo nativo),
 *  como `blob:` URL. `null` se não há (modo canvas ou sem captura ainda). */
export async function pauseBackgroundUrl(): Promise<string | null> {
  if (!inTauri) return null
  const buf = await invoke<ArrayBuffer>('pause_background')
  if (buf.byteLength === 0) return null
  return URL.createObjectURL(new Blob([buf], { type: 'image/png' }))
}

/** PNG do thumbnail de um save state como `blob:` URL, ou `null` se não tem. */
export async function saveThumbnailUrl(stateId: string): Promise<string | null> {
  if (!inTauri) return null
  const buf = await invoke<ArrayBuffer>('read_save_thumbnail', { stateId })
  if (buf.byteLength === 0) return null
  return URL.createObjectURL(new Blob([buf], { type: 'image/png' }))
}

// --- Entrar com Alvanista ----------------------------------------------

/** As cores do plano, como o Alvanista desenha o anel e o chip. Vêm do servidor
 *  para o ReEmu não guardar a tabela; `lib/tierRing` confere antes de usar. */
export interface AlvanistaTierColors {
  ring?: { kind?: string; angle?: number; stops?: string[] }
  glow?: { color?: string; alpha?: number }
  accent?: string
}

/** O cartão do perfil, como o servidor o manda: todo campo é opcional. */
export interface AlvanistaCard {
  state?: 'public' | 'restricted' | string
  /** O ano em que a conta começou (2010), não um instante Unix. */
  member_since?: number
  identity?: {
    avatar_url?: string
    hero_url?: string
    bio?: string
    location?: string
    level?: number
    hero_position_x?: number
    hero_position_y?: number
    tier?: { slug: string; rank: number; name?: Record<string, string>; colors?: AlvanistaTierColors }
  }
  reino_title_text?: Record<string, string>
  palette?: { base: string; mid: string; accent: string; source: string }
  proofs?: {
    collection?: { games: number; platforms?: number }
    trophies?: { count: number; networks: string[] }
  }
  ledger?: { hours?: number; finished?: number; checkins?: number; gamers?: number }
  badges?: { count: number; recent: { name: string; icon_url: string; names?: Record<string, string> }[] }
  platforms?: { label: string; count: number }[]
  playing_now?: { title: string; cover_url?: string }
  competitive?: {
    participate_rankings?: boolean
    show_achievements?: boolean
  }
  partial?: string[]
  computed_at?: string
}

/** Estado da conexão com o Alvanista. Nunca leva token. */
export interface AlvanistaStatus {
  connected: boolean
  username: string | null
  avatar_url: string | null
  /** Capa do perfil: o banner do drawer de perfil. */
  hero_url: string | null
  bio: string | null
  profile_url: string | null
  /** Mostrando o último perfil guardado: o Alvanista não respondeu. */
  offline: boolean
  /** A conexão acabou (revogada no site): voltar ao perfil local. */
  ended: boolean
  /** O cartão do perfil que o `/me` mandou (ou o último guardado). */
  card: AlvanistaCard | null
  /** Quando o perfil foi lido do Alvanista (segundos Unix). */
  fetched_at: number | null
  /** Quando esta conexão começou (segundos Unix); null em sessões antigas. */
  connected_at: number | null
  /** O rótulo deste aparelho no Alvanista, quando conectado. */
  device_label: string | null
  /** O plano da conta libera o sync de saves? null: o `/me` ainda não disse. */
  save_sync: boolean | null
  /** Escopos desta sessão; vazio sem conexão. */
  scopes: string[]
}

/** Confirma com o Alvanista (rede, até ~15 s) e renova o espelho. */
export const alvanistaStatus = () => invoke<AlvanistaStatus>('alvanista_status')
/** Só o que está no aparelho, sem rede: para a tela abrir na hora. */
export const alvanistaCachedStatus = () => invoke<AlvanistaStatus>('alvanista_cached_status')
/** Abre o navegador e espera a aprovação (até 5 minutos). `lang` é o idioma da
 *  página que o navegador mostra no fim. `saves`: pede também o escopo do cloud
 *  save no mesmo consentimento. `scopes`: escopos incrementais adicionais unidos
 *  aos da sessão atual. Rejeita com um código curto: `cancelled`, `denied`,
 *  `timeout`, `offline`, `keyring` ou `failed`. */
export const alvanistaConnect = (
  lang: string = i18n.language,
  saves = false,
  scopes?: string[],
) => invoke<AlvanistaStatus>('alvanista_connect', { lang, saves, scopes: scopes ?? null })
export const alvanistaCancel = () => invoke<void>('alvanista_cancel')
export const alvanistaDisconnect = () => invoke<void>('alvanista_disconnect')
/** Abre o perfil do Alvanista no navegador do sistema. */
export const alvanistaOpenProfile = () => invoke<void>('alvanista_open_profile')
/** Abre uma página do site do Alvanista: editar perfil, apps conectados, os
 *  aparelhos do sync ou os planos. */
export const alvanistaOpenSite = (
  page:
    | 'edit'
    | 'privacy'
    | 'apps'
    | 'sync'
    | 'plans'
    | 'collection'
    | 'checkins'
    | 'rankings'
    | 'notifications'
    | 'chat',
) =>
  invoke<void>('alvanista_open_site', { page })
export const alvanistaOpenGame = (gameId: string) => invoke<void>('alvanista_open_game', { gameId })
/** Abre o perfil público de um Gamer conectado no navegador do sistema. */
export const alvanistaOpenUser = (username: string) =>
  invoke<void>('alvanista_open_user', { username })
/** Informa ao coordenador Rust se a interface WebView esta visivel e com foco. */
export const alvanistaSetUiActive = (visible: boolean, focused: boolean) =>
  invoke<void>('alvanista_set_ui_active', { visible, focused })

export interface PartnerFriendPlaying {
  gameId: string | null
  title: string | null
  platform: string | null
  customMessage: string | null
}

export interface PartnerFriend {
  id: string
  username: string
  avatarUrl: string | null
  profileUrl: string
  online: boolean
  playingNow: PartnerFriendPlaying | null
}

export interface PartnerPlatformStat {
  platform: string
  total: number
  unlocked: number
  completionPercentage: number
}

export interface PartnerAchievementStats {
  total: number
  unlocked: number
  totalPoints: number
  completionPercentage: number
  byPlatform: PartnerPlatformStat[]
}

export interface PartnerPlatformSummary {
  platform: string
  status: string
  lastSynced: string | null
  totalGames: number
  totalAchievements: number
}

export interface PartnerAchievementItem {
  source: string
  name: string
  description: string | null
  iconUrl: string | null
  gameOrApp: string | null
  gameId: string | null
  unlockedAt: string | null
  points: number
  names: Record<string, string>
  descriptions: Record<string, string>
}

export interface PartnerAchievements {
  stats: PartnerAchievementStats
  platforms: PartnerPlatformSummary[]
  recent: PartnerAchievementItem[]
}

export const alvanistaFriends = () => invoke<PartnerFriend[]>('alvanista_friends')
export const alvanistaAchievements = () =>
  invoke<PartnerAchievements>('alvanista_achievements')

export type {
  PartnerGameRankingEntry,
  PartnerGameRankings,
  PartnerGameRankingYourPosition,
  PartnerRankingEntry,
  PartnerRankingsPage,
  PartnerRankingYourPosition,
}

export type AlvanistaRankingScope = 'global' | 'friends' | 'platform'
export type AlvanistaRankingWindow = 'alltime' | 'monthly'
export type AlvanistaRankingPlatform =
  | 'retroachievements'
  | 'steam'
  | 'psn'
  | 'xbox'
  | 'gog'
  | 'epic'

export const alvanistaRankingsEnabled = () => invoke<boolean>('alvanista_rankings_enabled')
export const alvanistaSetRankingsEnabled = (enabled: boolean) =>
  invoke<boolean>('alvanista_set_rankings_enabled', { enabled })

export async function onAlvanistaRankingsPrefs(
  cb: (enabled: boolean) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<boolean>('alvanista-rankings-prefs', (e) => cb(e.payload))
}

export const alvanistaRankings = (args: {
  scope: AlvanistaRankingScope
  window: AlvanistaRankingWindow
  platform?: AlvanistaRankingPlatform | string | null
  page?: number
  perPage?: number
}) =>
  invoke<PartnerRankingsPage>('alvanista_rankings', {
    scope: args.scope,
    window: args.window,
    platform: args.platform ?? null,
    page: args.page ?? 1,
    perPage: args.perPage ?? 50,
  })

export type {
  PartnerGameAchievementItem,
  PartnerGameAchievements,
}

export const alvanistaGameAchievements = (args: {
  gameId: string
  platform?: string | null
  preferPlatform?: string | null
}) =>
  invoke<PartnerGameAchievements>('alvanista_game_achievements', {
    gameId: args.gameId,
    platform: args.platform ?? null,
    preferPlatform: args.preferPlatform ?? null,
  })

export const alvanistaGameRankings = (args: {
  gameId: string
  scope: 'global' | 'friends'
  platform?: AlvanistaRankingPlatform | string | null
  limit?: number
}) =>
  invoke<PartnerGameRankings>('alvanista_game_rankings', {
    gameId: args.gameId,
    scope: args.scope,
    platform: args.platform ?? null,
    limit: args.limit ?? 50,
  })

export interface AlvanistaProfileCheckin {
  id: string
  gameId: string | null
  title: string | null
  coverUrl: string | null
  status: string | null
  createdAt: string | null
}

export const alvanistaProfileCheckins = (page: number) =>
  invoke<{ items: AlvanistaProfileCheckin[]; nextPage: number | null }>('alvanista_profile_checkins', { page })

export const alvanistaContactCheckins = (authorId: string, page: number) =>
  invoke<{ items: AlvanistaProfileCheckin[]; nextPage: number | null }>('alvanista_contact_checkins', {
    authorId,
    page,
  })

export const alvanistaContactProfile = (username: string) =>
  invoke<AlvanistaCard | null>('alvanista_contact_profile', { username })
/** Resultado da renovação que o app faz sozinho ao abrir (evento do Rust). */
export async function onAlvanistaStatus(cb: (st: AlvanistaStatus) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<AlvanistaStatus>('alvanista-status', (e) => cb(e.payload))
}

export type AlvanistaHomeItemKind = 'article' | 'review' | 'event' | 'live'

export interface AlvanistaHomeItem {
  id: string
  kind: AlvanistaHomeItemKind | string
  title: string
  summary: string
  imageUrl: string | null
  startsAt?: string | null
}

export type AlvanistaHomeSection = 'articles' | 'coop' | 'communities' | 'home'

export interface AlvanistaHomeView {
  enabled: boolean
  items: AlvanistaHomeItem[]
  events?: AlvanistaHomeItem[]
  lives?: AlvanistaHomeItem[]
}

export const alvanistaHomeHighlights = (lang: string = i18n.language) =>
  invoke<AlvanistaHomeView>('alvanista_home_highlights', { lang })

export const alvanistaSetHomeHighlightsEnabled = (enabled: boolean) =>
  invoke<void>('alvanista_set_home_highlights_enabled', { enabled })

export const alvanistaOpenHomeItem = (id: string) =>
  invoke<void>('alvanista_open_home_item', { id })

export const alvanistaOpenHomeSection = (section: AlvanistaHomeSection) =>
  invoke<void>('alvanista_open_home_section', { section })

export async function onAlvanistaHome(cb: (view: AlvanistaHomeView) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<AlvanistaHomeView>('alvanista-home', (e) => cb(e.payload))
}

export type AlvanistaArticleScope = 'all' | 'featured' | 'reemu'

export interface AlvanistaArticleDto {
  id: string
  kind: 'article' | 'review' | string
  title: string
  summary: string
  imageUrl: string | null
  authorUsername: string | null
  authorAvatarUrl: string | null
  tags: string[]
  featured: boolean
  publishedAt: string | null
}

export interface AlvanistaArticlesPageDto {
  items: AlvanistaArticleDto[]
  total: number
  page: number
  pageSize: number
  hasMore: boolean
  offline: boolean
}

export const alvanistaArticlesList = (opts?: {
  scope?: AlvanistaArticleScope
  page?: number
  query?: string
  lang?: string
  forceRefresh?: boolean
}) =>
  invoke<AlvanistaArticlesPageDto>('alvanista_articles_list', {
    scope: opts?.scope ?? 'all',
    page: opts?.page ?? 1,
    query: opts?.query ?? null,
    lang: opts?.lang ?? i18n.language,
    forceRefresh: opts?.forceRefresh ?? false,
  })

export const alvanistaOpenArticle = (id: string) =>
  invoke<void>('alvanista_open_article', { id })

/** Artigo para ler no ReEmu. `contentHtml` é o HTML do Alvanista como veio:
 *  só passa pela lista permitida de `lib/articleContent.ts`, nunca por
 *  `innerHTML`. */
export interface AlvanistaArticleDetailDto {
  article: AlvanistaArticleDto
  contentHtml: string
  spoiler: boolean
  offline: boolean
}

export const alvanistaArticleDetail = (id: string) =>
  invoke<AlvanistaArticleDetailDto>('alvanista_article_detail', { id })

/** Abre no navegador um link do texto do artigo `id`; o backend recusa o que
 *  não estiver no artigo guardado. */
export const alvanistaOpenArticleLink = (id: string, url: string) =>
  invoke<void>('alvanista_open_article_link', { id, url })

// --- catálogo de jogos do Alvanista (D140, D147) ------------------------

export type { CatalogSearchGame, CatalogStatus }

export type CatalogEvent =
  | { type: 'pass'; found: number; pending: number; unknown: number }
  | { type: 'status' }

export type CatalogMediaKind = 'hero' | 'logo' | 'title' | 'screenshot'

/** URL do protocolo `media://` (ou `http://media.localhost/` no Windows) para
 *  uma mídia guardada em disco por `gameUuid`. Preserva `data:` locais e faz
 *  fallback para `rawUrl` fora do Tauri ou quando `gameUuid` não existe. */
export function catalogMediaUrl(
  gameUuid: string | null | undefined,
  rawUrl: string | null | undefined,
  kind: CatalogMediaKind,
  index = 0,
): string | undefined {
  if (!rawUrl) return undefined
  if (rawUrl.startsWith('data:')) return rawUrl
  if (!gameUuid || !inTauri) return rawUrl
  const internals = (
    window as unknown as {
      __TAURI_INTERNALS__?: { convertFileSrc?: (path: string, protocol?: string) => string }
    }
  ).__TAURI_INTERNALS__
  const base =
    internals?.convertFileSrc?.('', 'media') ??
    (typeof navigator !== 'undefined' && navigator.userAgent.includes('Windows')
      ? 'http://media.localhost/'
      : 'media://localhost/')
  const prefix = base.endsWith('/') ? base : `${base}/`
  return `${prefix}${gameUuid}/${kind}/${index}`
}

export const catalogStatus = () => invoke<CatalogStatus>('catalog_status')
export const catalogSetEnabled = (enabled: boolean) =>
  invoke<CatalogStatus>('catalog_set_enabled', { enabled })
export const catalogRunNow = (lang: string = i18n.language) =>
  invoke<CatalogStatus>('catalog_run_now', { lang })
export const catalogSearch = (q: string, system: string) =>
  invoke<CatalogSearchGame[]>('catalog_search', { q, system })
export const catalogPick = (romId: string, gameId: string, lang: string = i18n.language) =>
  invoke<GameMetadata>('catalog_pick', { romId, gameId, lang })
export async function onCatalogEvent(cb: (e: CatalogEvent) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<CatalogEvent>('catalog', (e) => cb(e.payload))
}

// --- coleção, jornada e lista de desejos no Alvanista (D160) ------------

export type CollectionJourneyStatus =
  | 'no_status'
  | 'unplayed'
  | 'want_to_play'
  | 'backlog'
  | 'playing'
  | 'played'
  | 'finished'
  | 'completed'
  | 'abandoned'

export interface CollectionItem {
  gameId: string
  inCollection: boolean
  possessed: boolean
  ownership: string
  inWishlist: boolean
  interest: string
  status: CollectionJourneyStatus | string
  playtimeMinutes: number
  lastPlayedAt: string | null
}

export interface CollectionPatch {
  system?: string
  inCollection?: boolean
  inWishlist?: boolean
  status?: CollectionJourneyStatus
  playtimeMinutes?: number
}

export const alvanistaCollectionStatus = (gameIds: string[]) =>
  invoke<CollectionItem[]>('alvanista_collection_status', { gameIds })

export const alvanistaCollectionUpdate = (gameId: string, patch: CollectionPatch) =>
  invoke<CollectionItem>('alvanista_collection_update', { gameId, patch })

export interface CollectionSyncReport {
  scanned: number
  alreadyInCollection: number
  added: number
  updatedPlaytime: number
  failed: number
}

export const alvanistaCollectionSyncLibrary = () =>
  invoke<CollectionSyncReport>('alvanista_collection_sync_library')

// --- cloud save: esta máquina como aparelho da conta --------------------

/** Os nomes dos seis grupos de configurações (a aparência inclusive). */
export type SettingsGroupName = SettingsGroupSent['group']
/** Os cinco grupos do banco: o que `syncSettingsCopy` aceita em `groups`. */
export type SettingsDbGroup = SettingsGroupReport['group']

export type {
  CopyReport,
  HardwarePayload,
  Quota,
  RemoteState,
  RemoteStates,
  SaveLineStatus,
  SettingsPreview,
  SettingsSent,
  SettingsUndoInfo,
  SettingsUpload,
  Side,
  StateNote,
  SyncConflict,
  SyncMachine,
  SyncStatus,
  SyncVersion,
}

/** Eventos do canal `sync`. `status`: a tela relê o estado. */
export type SyncEvent =
  | { type: 'status' }
  /** `backedUp`: saves apagados no site que foram para a pasta de resguardo. */
  | { type: 'pass'; uploaded: number; downloaded: number; backedUp: number }
  | { type: 'conflict'; key: string }
  | { type: 'error'; code: string }
  | { type: 'quota'; usedBytes: number; limitBytes: number }
  /** A checagem de antes de abrir um jogo terminou. `skipped`: o jogo abriu com
   *  o save desta máquina; `reason` é o código (`timeout`, `offline`...). */
  | {
      type: 'prelaunch'
      outcome: 'up_to_date' | 'downloaded' | 'conflict' | 'skipped'
      reason: string | null
    }

// Os comandos rejeitam com o código do erro: `no_account`, `no_tier`,
// `needs_consent`, `revoked`, `paused`, `quota`, `offline`, `keyring`,
// `failed` e, ao ligar, `cancelled`, `denied` ou `timeout` da reconexão.
/** O estado da página. Pergunta a lista de aparelhos ao Alvanista (rede). */
export const syncStatus = () => invoke<SyncStatus>('sync_status')
/** Ligar cria o aparelho (pedindo o consentimento no navegador se faltar o
 *  escopo); desligar revoga o aparelho e o esquece. */
export const syncSetEnabled = (enabled: boolean, lang: string = i18n.language) =>
  invoke<SyncStatus>('sync_set_enabled', { enabled, lang })
/** Nome do aparelho, de 1 a 80 caracteres. */
export const syncSetLabel = (label: string) => invoke<SyncStatus>('sync_set_label', { label })
/** Pausa só nesta máquina. */
export const syncSetPaused = (paused: boolean) => invoke<SyncStatus>('sync_set_paused', { paused })
/** O interruptor dos game saves (os states e as configurações têm o deles). */
export const syncSetSavesEnabled = (enabled: boolean) =>
  invoke<SyncStatus>('sync_set_saves_enabled', { enabled })
/** O interruptor dos save states: desligado, nenhum state sobe (a base e os
 *  arquivos ficam como estão). */
export const syncSetStatesEnabled = (enabled: boolean) =>
  invoke<SyncStatus>('sync_set_states_enabled', { enabled })
/** O interruptor separado do inventário de jogos instalados desta máquina
 *  (`PUT /api/v1/saves/device/games`, desligado por padrão). */
export const syncSetGamesInventoryEnabled = (enabled: boolean) =>
  invoke<SyncStatus>('sync_set_games_inventory_enabled', { enabled })
/** "Enviar os states antigos também": os states que um "apagar tudo" no site
 *  deixou só nesta máquina sobem de novo. */
export const syncUploadOldStates = () => invoke<SyncStatus>('sync_upload_old_states')
export const syncMachines = () => invoke<SyncMachine[]>('sync_machines')
export const syncNow = () => invoke<SyncStatus>('sync_now')
/** Os conflitos abertos de save (sem rede). */
export const syncConflicts = () => invoke<SyncConflict[]>('sync_conflicts')
/** Fecha um conflito: `local` mantém o save desta máquina, `remote` o da nuvem.
 *  O outro vai para o histórico e para a pasta de resguardo. */
export const syncResolve = (key: string, keep: 'local' | 'remote') =>
  invoke<void>('sync_resolve', { key, keep })
/** As versões de um save, da mais nova para a mais velha. */
export const syncVersions = (key: string) => invoke<SyncVersion[]>('sync_versions', { key })
/** Volta uma versão do histórico; o save de agora vai para o resguardo. */
export const syncRestore = (key: string, versionId: string) =>
  invoke<void>('sync_restore', { key, versionId })
/** A linha de save da página do jogo (só disco e SQLite, sem rede). */
export const syncSaveStatus = (romId: string) => invoke<SaveLineStatus>('sync_save_status', { romId })
/** Os save states que as outras máquinas da conta subiram para esta ROM. Só lê:
 *  sem sync, com os states desligados ou com a nuvem fora vem `offline` e a lista
 *  vazia. `coreId`: o core escolhido; sem ele vale o que está aberto. */
export const syncStatesFor = (romId: string, coreId: string | null) =>
  invoke<RemoteStates>('sync_states_for', { romId, coreId })
/** Baixa um state de outra máquina para a vaga dele, quando o core e a versão
 *  batem. Rejeita com `slot_occupied` se a vaga tem um state e `overwrite` é
 *  falso; o de agora vai para a pasta de resguardo antes de ser trocado. */
export const syncDownloadState = (romId: string, coreId: string | null, saveId: string, overwrite: boolean) =>
  invoke<SaveState>('sync_download_state', { romId, coreId, saveId, overwrite })
/** Por que cada state desta ROM fica só nesta máquina, pelo id do state, como a
 *  última passada contou (`too_large`, `rejected`, `unversioned`...). Sem rede;
 *  vazia com o sync ou os states desligados. */
export const syncStateNotes = (romId: string) => invoke<StateNote[]>('sync_state_notes', { romId })
/** A miniatura de um state de outra máquina como `blob:` URL (`null` se não tem). */
export async function syncStateThumbnailUrl(saveId: string): Promise<string | null> {
  if (!inTauri) return null
  const buf = await invoke<ArrayBuffer>('sync_state_thumbnail', { saveId })
  if (buf.byteLength === 0) return null
  return URL.createObjectURL(new Blob([buf], { type: 'image/png' }))
}
// --- configurações entre máquinas (D114) --------------------------------
// Rejeitam com os códigos de `sync.err`, mais `game_open` (copiar ou desfazer
// com um jogo aberto), `settings_version` (veio de um ReEmu mais novo),
// `settings_invalid`, `settings_missing` (a outra máquina não enviou o grupo) e
// `backup_failed` (o backup desta máquina não gravou ou não leu: nada mudou).

/** "Enviar as desta máquina": um documento por grupo, a aparência vinda da tela
 *  (`exportAppearance()`). Devolve o resultado de cada grupo (o que vale) e a
 *  data, quando algum subiu; rejeita só quando nada pôde ser tentado. O texto
 *  do erro de um grupo vem de `settingsGroupErrorText`. */
export const syncSettingsUpload = (appearance: AppearanceDoc) =>
  invoke<SettingsUpload>('sync_settings_upload', { appearance })
/** O último envio e os grupos que mudaram desde ele (sem rede). */
export const syncSettingsSent = (appearance: AppearanceDoc) =>
  invoke<SettingsSent>('sync_settings_sent', { appearance })
/** O que a cópia das configurações de outra máquina traria (não muda nada). */
export const syncSettingsPreview = (deviceId: string) =>
  invoke<SettingsPreview>('sync_settings_preview', { deviceId })
/** Copia os grupos marcados (os do banco; a aparência vai em `appearanceWanted`
 *  e volta em `appearanceDoc`, para a tela aplicar e guardar a de antes em
 *  `reemu.sync.appearanceUndo`). Os de agora ficam num backup para desfazer. */
export const syncSettingsCopy = (deviceId: string, groups: SettingsDbGroup[], appearanceWanted: boolean) =>
  invoke<CopyReport>('sync_settings_copy', { deviceId, groups, appearanceWanted })
/** A cópia que o "Desfazer" volta (de qual máquina, quando, quais grupos), ou
 *  `null` sem cópia a desfazer. Sem rede: vale ao abrir o app de novo. */
export const syncSettingsUndoInfo = () => invoke<SettingsUndoInfo | null>('sync_settings_undo_info')
/** Volta as configurações de antes da última cópia, uma vez por cópia; as de
 *  agora vão antes para a pasta de resguardo. `false` quando não há cópia a
 *  desfazer. A aparência a tela volta sozinha. */
export const syncSettingsUndo = () => invoke<boolean>('sync_settings_undo')
/** "Esquecer" a última cópia cujo "Desfazer" não volta (o backup sumiu ou não
 *  confere): só o registro dela sai. Os arquivos ficam na pasta de resguardo e
 *  nenhuma configuração muda. */
export const syncSettingsUndoForget = () => invoke<void>('sync_settings_undo_forget')
/** Abre a pasta dos backups do sync no gerenciador de arquivos. Com a chave de
 *  um save apagado no site, abre a pasta onde o arquivo dele foi parar. */
export const syncOpenBackups = (key?: string) => invoke<void>('sync_open_backups', { key: key ?? null })
export async function onSyncEvent(cb: (e: SyncEvent) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<SyncEvent>('sync', (e) => cb(e.payload))
}

// --- perfil local (um por instalação) ----------------------------------

export type { Profile }
export const getProfile = () => invoke<Profile>('get_profile')

/** `name` obrigatório; `avatar` = 'preset:N' (1..5) ou 'file'. Marca o
 *  onboarding como concluído. */
export const setProfile = (name: string, bio: string | null, avatar: string) =>
  invoke<void>('set_profile', { name, bio: bio ?? null, avatar })

/** Copia a imagem escolhida pra `<dados>/profile/avatar.<ext>`. */
export const setProfileAvatarFile = (srcPath: string) =>
  invoke<void>('set_profile_avatar_file', { srcPath })

/** A imagem de avatar do usuário como `blob:` URL, ou `null` se ele usa um
 *  preset / ainda não escolheu. Passe um nonce pra furar cache após troca. */
export async function profileAvatarUrl(): Promise<string | null> {
  if (!inTauri) return null
  const buf = await invoke<ArrayBuffer>('read_profile_avatar')
  if (buf.byteLength === 0) return null
  return URL.createObjectURL(new Blob([buf]))
}

/** Diálogo nativo pra escolher uma imagem (avatar, papel de parede…). */
export function pickImage(title = i18n.t('dialogs.pickImage')): Promise<string | null> {
  return pickPath({ title, extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif'], filterName: i18n.t('dialogs.imageFilter') })
}

// --- papel de parede da tela inicial (opcional) --------------------------

/** Copia a imagem escolhida pra `<dados>/appearance/wallpaper.<ext>`. */
export const setWallpaperFile = (srcPath: string) =>
  invoke<void>('set_wallpaper_file', { srcPath })

/** Remove o papel de parede — a tela inicial volta a mostrar só a cor do tema. */
export const clearWallpaper = () => invoke<void>('clear_wallpaper')

/** Escolhe um dos papéis de parede embutidos em vídeo (`lib/wallpapers.ts`). */
export const setWallpaperPreset = (id: WallpaperId) => invoke<void>('set_wallpaper_preset', { id })

/** A imagem escolhida como `blob:` URL, ou `null` se não há nenhuma. */
export async function wallpaperUrl(): Promise<string | null> {
  if (!inTauri) return null
  const buf = await invoke<ArrayBuffer>('read_wallpaper')
  if (buf.byteLength === 0) return null
  return URL.createObjectURL(new Blob([buf]))
}

/** Qual papel de parede embutido está escolhido (`null` = nenhum ou imagem da pessoa). */
export async function wallpaperPresetId(): Promise<WallpaperId | null> {
  if (!inTauri) return null
  const id = await invoke<string | null>('get_wallpaper_preset')
  return isWallpaperId(id) ? id : null
}

// --- conteúdo da comunidade: papéis de parede e fundos animados (doc 35) ---

export type {
  ActiveCommunityWallpaper,
  CommunityCatalog,
  CommunityLocalizedText,
  CommunityWallpaper,
}

export const communityWallpapersList = (forceRefresh = false) =>
  invoke<CommunityCatalog>('community_wallpapers_list', { forceRefresh })

export const communityWallpaperDownload = (id: string) =>
  invoke<CommunityWallpaper>('community_wallpaper_download', { id })

export const communityWallpaperApply = (id: string) =>
  invoke<void>('community_wallpaper_apply', { id })

export const communityWallpaperRemove = (id: string) =>
  invoke<void>('community_wallpaper_remove', { id })

export async function activeCommunityWallpaper(): Promise<ActiveCommunityWallpaper | null> {
  if (!inTauri) return null
  return invoke<ActiveCommunityWallpaper | null>('get_active_community_wallpaper')
}

export async function readCommunityWallpaperMedia(id?: string): Promise<ArrayBuffer> {
  if (!inTauri) return new ArrayBuffer(0)
  return invoke<ArrayBuffer>('read_community_wallpaper_media', { id: id ?? null })
}

export async function readCommunityWallpaperPreview(id: string): Promise<ArrayBuffer> {
  if (!inTauri) return new ArrayBuffer(0)
  return invoke<ArrayBuffer>('read_community_wallpaper_preview', { id })
}

export const communityWallpaperUpdates = (force = false) =>
  invoke<string[]>('community_wallpaper_updates', { force })

export const communityWallpaperOpenAuthor = (id: string) =>
  invoke<void>('community_wallpaper_open_author', { id })

// --- input / captura de binding (etapa 05) -------------------------------

/** Espelha `domain::input::RawInputEvent` (serde externally tagged). */
export type RawInputEvent =
  | { Keyboard: { scancode: number } }
  | { GamepadButton: { device_guid: string; index: number } }
  | { GamepadAxis: { device_guid: string; index: number; value: number } }

/** Alvo da captura: hotkey de sistema ou mapeamento de controle. */
export type BindingTarget = 'system_hotkey' | 'controller_mapping'

/** `SystemAction::as_wire()` do backend. */
export type SystemActionKey =
  | 'toggle_menu_overlay'
  | 'quick_save'
  | 'quick_load'
  | 'rewind'
  | 'capture_screenshot'
  | 'toggle_audio_note'
  | 'toggle_video_recording'
  | 'toggle_mic_mute'

export async function onRawInputCaptured(
  cb: (ev: RawInputEvent) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RawInputEvent>('raw-input-captured', (e) => cb(e.payload))
}

export interface HotkeyActionEvent {
  action: SystemActionKey
  ok: boolean
  message: string
}

/** Ação de hotkey executada no backend (`quick_save`/`quick_load` — o toggle
 *  de menu o backend já trata sozinho). */
export async function onHotkeyAction(
  cb: (e: HotkeyActionEvent) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<HotkeyActionEvent>('hotkey-action', (e) => cb(e.payload))
}

/** Pulso de navegação de menu vindo do gamepad (resolvido pelo gilrs no
 *  backend — a Gamepad API do WebKitGTK não funciona nesse setup). */
export type MenuNav =
  | 'up'
  | 'down'
  | 'left'
  | 'right'
  | 'confirm'
  | 'back'
  | 'search'
  | 'context'
  | 'action'
  | 'tabPrev'
  | 'tabNext'
  | 'pageUp'
  | 'pageDown'
  | 'view'
  | 'scrollUp'
  | 'scrollDown'

export async function onMenuNav(cb: (nav: MenuNav) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<MenuNav>('menu-nav', (e) => cb(e.payload))
}

export const startBindingCapture = () => invoke<void>('start_binding_capture')
export const cancelBindingCapture = () => invoke<void>('cancel_binding_capture')
export const saveBinding = (
  target: BindingTarget,
  targetKey: string,
  trigger: RawInputEvent[],
) => invoke<void>('save_binding', { target, targetKey, trigger })

export interface HotkeyBinding {
  action: SystemActionKey
  trigger: RawInputEvent[]
}
export const listSystemHotkeys = () => invoke<HotkeyBinding[]>('list_system_hotkeys')
export const clearSystemHotkey = (action: SystemActionKey) =>
  invoke<void>('clear_system_hotkey', { action })

export interface ControllerEntry {
  button: string
  trigger: RawInputEvent[]
}
export interface ControllerMapping {
  guid: string
  displayName: string
  source: string
  entries: ControllerEntry[]
}
export const listControllerMappings = () =>
  invoke<ControllerMapping[]>('list_controller_mappings')
export const clearControllerMapping = (guid: string) =>
  invoke<void>('clear_controller_mapping', { guid })

export type { Gamepad }
export const listGamepads = () => invoke<Gamepad[]>('list_gamepads')

/** Um alvo do teclado (botão do RetroPad ou direção de analógico) e a tecla
 *  dele (`KeyboardEvent.code`; vazio = sem tecla). */
export type { KeyboardBinding }
export const listKeyboardBindings = () => invoke<KeyboardBinding[]>('list_keyboard_bindings')
export const setKeyboardBinding = (target: string, code: string) =>
  invoke<void>('set_keyboard_binding', { target, code })
export const resetKeyboardBindings = () => invoke<void>('reset_keyboard_bindings')

/** Controle plugado agora (toast + ícone na topbar). */
export async function onGamepadConnected(cb: (g: Gamepad) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<Gamepad>('gamepad-connected', (e) => cb(e.payload))
}

/** Controle desligado agora — `guid_hex`. Some do ícone, sem toast. */
export async function onGamepadDisconnected(cb: (guid: string) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<string>('gamepad-disconnected', (e) => cb(e.payload))
}

export type { DevicePort }
export const listDevicePorts = () => invoke<DevicePort[]>('list_device_ports')
export const setDevicePort = (guid: string, port: number) =>
  invoke<void>('set_device_port', { guid, port })
export const clearDevicePort = (guid: string) =>
  invoke<void>('clear_device_port', { guid })

/** Ordem canônica dos botões RetroPad (bate com `domain::input::RetroPadButton`). */
export const RETROPAD_BUTTONS = [
  'Up', 'Down', 'Left', 'Right',
  'A', 'B', 'X', 'Y',
  'L1', 'R1', 'L2', 'R2', 'L3', 'R3',
  'Start', 'Select',
] as const

/** Nome físico do botão do gamepad (bate com `input_desktop::gilrs_button_index`). */
// Função (não constante): os rótulos com texto seguem o idioma ativo.
const gamepadButtonNames = (): Record<number, string> => ({
  0: i18n.t('input.pad.south'), 1: i18n.t('input.pad.east'), 2: i18n.t('input.pad.north'), 3: i18n.t('input.pad.west'),
  4: 'C', 5: 'Z',
  6: 'L1', 7: 'L2', 8: 'R1', 9: 'R2',
  10: 'Select', 11: 'Start', 12: i18n.t('input.pad.guide'),
  13: 'L3', 14: 'R3',
  15: 'D-pad ↑', 16: 'D-pad ↓', 17: 'D-pad ←', 18: 'D-pad →',
})

function fnv1aKeyScancode(code: string): number {
  let h = 0x811c9dc5
  for (let i = 0; i < code.length; i++) {
    h ^= code.charCodeAt(i)
    h = Math.imul(h, 0x01000193) >>> 0
  }
  return h >>> 0
}

const KNOWN_SCANCODE_LABELS: Map<number, string> = (() => {
  const map = new Map<number, string>()
  const add = (code: string, label = code) => map.set(fnv1aKeyScancode(code), label)
  for (let n = 1; n <= 24; n++) add(`F${n}`)
  for (let c = 65; c <= 90; c++) {
    const ch = String.fromCharCode(c)
    add(`Key${ch}`, ch)
  }
  for (let d = 0; d <= 9; d++) {
    add(`Digit${d}`, String(d))
    add(`Numpad${d}`, `Num ${d}`)
  }
  add('ShiftLeft', 'Shift')
  add('ShiftRight', 'RShift')
  add('ControlLeft', 'Ctrl')
  add('ControlRight', 'RCtrl')
  add('AltLeft', 'Alt')
  add('AltRight', 'RAlt')
  add('Space', 'Space')
  add('Enter', 'Enter')
  add('Backspace', 'Backspace')
  add('PrintScreen', 'PrintScreen')
  add('Insert', 'Insert')
  add('Delete', 'Delete')
  add('Home', 'Home')
  add('End', 'End')
  add('PageUp', 'PageUp')
  add('PageDown', 'PageDown')
  add('Backquote', '`')
  add('Minus', '-')
  add('Equal', '=')
  add('BracketLeft', '[')
  add('BracketRight', ']')
  add('Backslash', '\\')
  add('Semicolon', ';')
  add('Quote', "'")
  add('Comma', ',')
  add('Period', '.')
  add('Slash', '/')
  return map
})()

/** Rótulo curto e legível de um evento bruto (pra chips da UI de captura). */
export function describeRawInput(ev: RawInputEvent): string {
  if ('Keyboard' in ev) {
    return KNOWN_SCANCODE_LABELS.get(ev.Keyboard.scancode >>> 0) ?? i18n.t('input.key')
  }
  if ('GamepadButton' in ev)
    return (
      gamepadButtonNames()[ev.GamepadButton.index] ??
      i18n.t('input.button', { n: ev.GamepadButton.index })
    )
  return i18n.t('input.axis', { n: ev.GamepadAxis.index })
}

/** Manda uma linha pro log do Rust (terminal do `tauri dev` / log do app) —
 *  diagnóstico da webview. Nunca lança. */
export const jsLog = (level: 'info' | 'warn' | 'error', message: string) =>
  invoke<void>('js_log', { level, message }).catch(() => {})

// ── Atualização do app (`src-tauri/src/updates.rs`) ─────────────────────

export type { UpdateInfo }

/** `null` = já está na última versão (ou auto-update sem chave configurada). */
export const checkForUpdate = () => invoke<UpdateInfo | null>('update_check')

/** Baixa, instala e reinicia o app — só retorna se der erro. */
export const installUpdate = () => invoke<void>('update_install')

/** Shader que impediu o jogo de aparecer e saiu da atribuição
 *  (`shader_failure.rs`, evento `shader-failed`). */
export interface ShaderFailure {
  source: string
  name: string
  /** `build` = não montou; `knownGpuHang` = trava a GPU (nem aplicado);
   *  `gpu` = erro da GPU no meio do jogo */
  kind: 'build' | 'knownGpuHang' | 'gpu'
  /** de onde saiu; null = não estava atribuído */
  scope: 'rom' | 'system' | 'default' | null
  systemId: string | null
  error: string
}
export async function onShaderFailed(cb: (f: ShaderFailure) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<ShaderFailure>('shader-failed', (e) => cb(e.payload))
}

export async function onUpdateProgress(
  cb: (p: { downloaded: number; total: number | null }) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<{ downloaded: number; total: number | null }>('update-progress', (e) =>
    cb(e.payload),
  )
}

/** Versão do app instalado (`tauri.conf.json` › `version`). */
export async function appVersion(): Promise<string> {
  if (!inTauri) throw new Error('fora do Tauri: appVersion')
  const { getVersion } = await import('@tauri-apps/api/app')
  return getVersion()
}

// --- RetroAchievements (`src-tauri/src/ra.rs`) ----------------------------

export type {
  RaAchievement,
  RaChallenge,
  RaGameLoadedEvent,
  RaGameView,
  RaHardcoreNoticeEvent,
  RaLeaderboard,
  RaLeaderboardEntriesView,
  RaLeaderboardEntry,
  RaLeaderboardEvent,
  RaLiveUpdatedEvent,
  RaPauseBlockedEvent,
  RaStatus,
  RaTracker,
  RaUnlockEvent,
}

export const raStatus = () => invoke<RaStatus>('ra_status')

export const raLogin = (username: string, password: string) =>
  invoke<RaStatus>('ra_login', { username, password })

export const raLogout = () => invoke<RaStatus>('ra_logout')

export const raSetPreferences = (prefs: {
  enabled?: boolean
  hardcore?: boolean
  unofficial?: boolean
  encore?: boolean
}) =>
  invoke<RaStatus>('ra_set_preferences', {
    enabled: prefs.enabled ?? null,
    hardcore: prefs.hardcore ?? null,
    unofficial: prefs.unofficial ?? null,
    encore: prefs.encore ?? null,
  })

export const raGameAchievements = (romId: string) =>
  invoke<RaGameView>('ra_game_achievements', { romId })

export const raGameLeaderboardEntries = (
  leaderboardId: number,
  scope: 'global' | 'around_user' = 'global',
  count = 50,
) =>
  invoke<RaLeaderboardEntriesView>('ra_game_leaderboard_entries', {
    leaderboardId,
    scope,
    count,
  })

export async function onRaStatusChanged(cb: (st: RaStatus) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RaStatus>('ra-status-changed', (e) => cb(e.payload))
}

export async function onRaGameLoaded(cb: (ev: RaGameLoadedEvent) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RaGameLoadedEvent>('ra-game-loaded', (e) => cb(e.payload))
}

export async function onRaAchievementUnlocked(cb: (ev: RaUnlockEvent) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RaUnlockEvent>('ra-achievement-unlocked', (e) => cb(e.payload))
}

export async function onRaLeaderboardEvent(
  cb: (ev: RaLeaderboardEvent) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RaLeaderboardEvent>('ra-leaderboard-event', (e) => cb(e.payload))
}

export async function onRaLiveUpdated(cb: (ev: RaLiveUpdatedEvent) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RaLiveUpdatedEvent>('ra-live-updated', (e) => cb(e.payload))
}

export async function onRaPauseBlocked(
  cb: (ev: RaPauseBlockedEvent) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RaPauseBlockedEvent>('ra-pause-blocked', (e) => cb(e.payload))
}

export async function onRaHardcoreNotice(
  cb: (ev: RaHardcoreNoticeEvent) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RaHardcoreNoticeEvent>('ra-hardcore-notice', (e) => cb(e.payload))
}

// --- Meu Log + thread automatica de check-in da sessao (`gamelog.rs`) -----

export type GamelogVisibility = 'public' | 'friends' | 'private'
export type GamelogKind = 'note' | 'screenshot' | 'video' | 'audio'

export interface GamelogPrefs {
  autoSessionCheckin: boolean
  autoAttachCaptures: boolean
  visibility: GamelogVisibility | string
}

export interface GamelogRuntimeState {
  audioRecording: boolean
  audioElapsedMs: number
  videoRecording: boolean
  videoElapsedMs: number
  ffmpegAvailable: boolean
  activeRomId: string | null
  activeGameId: string | null
  activeSessionPostId: string | null
  activeRaGameId: number
  prefs: GamelogPrefs
}

export interface GamelogUsage {
  usedBytes: number
  quotaBytes: number
}

export interface GamelogMedia {
  key: string
  url: string
  mimeType: string
  sizeBytes: number
  width: number | null
  height: number | null
  durationMs: number | null
  posterUrl: string | null
}

export interface GamelogItem {
  id: string
  gameId: string
  kind: GamelogKind | string
  title: string | null
  body: string
  platformId: string | null
  visibility: GamelogVisibility | string
  state: string
  takenAt: string | null
  createdAt: string
  updatedAt: string
  media: GamelogMedia[]
}

export interface GamelogList {
  items: GamelogItem[]
  nextCursor: string | null
}

export interface GamelogCaptureResult {
  localPath: string
  uploadedItem: GamelogItem | null
  attachedPostId: string | null
  warning: string | null
}

export interface LocalGameScreenshot {
  relPath: string
  fileName: string
  romId: string
  sizeBytes: number
  capturedAtMs: number
  uploadedItemId: string | null
}

export interface LocalScreenshotsUploadReport {
  uploaded: GamelogItem[]
  failedCount: number
  lastError: string | null
}

export const gamelogState = () => invoke<GamelogRuntimeState>('gamelog_state')

export const gamelogSetPrefs = (prefs: {
  autoSessionCheckin?: boolean
  autoAttachCaptures?: boolean
  visibility?: GamelogVisibility
}) =>
  invoke<GamelogPrefs>('gamelog_set_prefs', {
    autoSessionCheckin: prefs.autoSessionCheckin ?? null,
    autoAttachCaptures: prefs.autoAttachCaptures ?? null,
    visibility: prefs.visibility ?? null,
  })

export const gamelogUsage = () => invoke<GamelogUsage>('gamelog_usage')

export const gamelogListItems = (gameId: string, cursor?: string | null, limit = 20) =>
  invoke<GamelogList>('gamelog_list_items', {
    gameId,
    cursor: cursor ?? null,
    limit,
  })

export const gamelogCreateNote = (args: {
  gameId: string
  romId?: string | null
  title?: string | null
  body: string
  visibility?: GamelogVisibility
  attachToSession?: boolean
}) =>
  invoke<GamelogItem>('gamelog_create_note', {
    gameId: args.gameId,
    romId: args.romId ?? null,
    title: args.title ?? null,
    body: args.body,
    visibility: args.visibility ?? null,
    attachToSession: args.attachToSession ?? null,
  })

export const gamelogUploadFile = (args: {
  gameId: string
  romId?: string | null
  filePath: string
  kind?: GamelogKind | null
  title?: string | null
  caption?: string | null
  visibility?: GamelogVisibility
  attachToSession?: boolean
}) =>
  invoke<GamelogItem>('gamelog_upload_file', {
    gameId: args.gameId,
    romId: args.romId ?? null,
    filePath: args.filePath,
    kind: args.kind ?? null,
    title: args.title ?? null,
    caption: args.caption ?? null,
    visibility: args.visibility ?? null,
    attachToSession: args.attachToSession ?? null,
  })

export const gamelogPatchItem = (args: {
  itemId: string
  title?: string | null
  body?: string | null
  visibility?: GamelogVisibility
}) =>
  invoke<GamelogItem>('gamelog_patch_item', {
    itemId: args.itemId,
    title: args.title ?? null,
    body: args.body ?? null,
    visibility: args.visibility ?? null,
  })

export const gamelogDeleteItem = (itemId: string) =>
  invoke<void>('gamelog_delete_item', { itemId })

export const gamelogAttachToSession = (args: {
  itemId: string
  gameId?: string | null
  caption?: string | null
  visibility?: GamelogVisibility
}) =>
  invoke<string | null>('gamelog_attach_to_session', {
    itemId: args.itemId,
    gameId: args.gameId ?? null,
    caption: args.caption ?? null,
    visibility: args.visibility ?? null,
  })

export const gamelogCaptureScreenshot = (args?: {
  caption?: string | null
  attachToSession?: boolean
}) =>
  invoke<GamelogCaptureResult>('gamelog_capture_screenshot', {
    caption: args?.caption ?? null,
    attachToSession: args?.attachToSession ?? null,
  })

export const gamelogStartAudioNote = (args?: {
  romId?: string | null
  gameId?: string | null
  title?: string | null
  caption?: string | null
}) =>
  invoke<GamelogRuntimeState>('gamelog_start_audio_note', {
    romId: args?.romId ?? null,
    gameId: args?.gameId ?? null,
    title: args?.title ?? null,
    caption: args?.caption ?? null,
  })

export const gamelogStopAudioNote = (args?: {
  title?: string | null
  caption?: string | null
  attachToSession?: boolean
}) =>
  invoke<GamelogCaptureResult>('gamelog_stop_audio_note', {
    title: args?.title ?? null,
    caption: args?.caption ?? null,
    attachToSession: args?.attachToSession ?? null,
  })

export const gamelogCancelAudioNote = () =>
  invoke<GamelogRuntimeState>('gamelog_cancel_audio_note')

export const gamelogStartVideoRecording = (caption?: string | null) =>
  invoke<GamelogRuntimeState>('gamelog_start_video_recording', {
    caption: caption ?? null,
  })

export const gamelogStopVideoRecording = (args?: {
  caption?: string | null
  attachToSession?: boolean
}) =>
  invoke<GamelogCaptureResult>('gamelog_stop_video_recording', {
    caption: args?.caption ?? null,
    attachToSession: args?.attachToSession ?? null,
  })

export const gamelogOpenCapturesDir = (romId?: string | null) =>
  invoke<void>('gamelog_open_captures_dir', { romId: romId ?? null })

export const gamelogOpenSessionPost = (postId: string) =>
  invoke<void>('gamelog_open_session_post', { postId })

export const gamelogListLocalScreenshots = (romId: string, gameId?: string | null) =>
  inTauri
    ? invoke<LocalGameScreenshot[]>('gamelog_list_local_screenshots', {
        romId,
        gameId: gameId ?? null,
      })
    : Promise.resolve<LocalGameScreenshot[]>([])

export async function gamelogLocalScreenshotUrl(relPath: string): Promise<string | null> {
  if (!inTauri) return null
  try {
    const buf = await invoke<ArrayBuffer>('gamelog_read_local_screenshot', { relPath })
    if (buf.byteLength === 0) return null
    const ext = relPath.split('.').pop()?.toLowerCase() ?? 'png'
    const mime =
      ext === 'jpg' || ext === 'jpeg'
        ? 'image/jpeg'
        : ext === 'webp'
          ? 'image/webp'
          : ext === 'gif'
            ? 'image/gif'
            : 'image/png'
    return URL.createObjectURL(new Blob([buf], { type: mime }))
  } catch {
    return null
  }
}

export const gamelogUploadLocalScreenshots = (args: {
  gameId: string
  romId?: string | null
  relPaths: string[]
  caption?: string | null
  visibility?: GamelogVisibility
  attachToSession?: boolean
}) =>
  invoke<LocalScreenshotsUploadReport>('gamelog_upload_local_screenshots', {
    gameId: args.gameId,
    romId: args.romId ?? null,
    relPaths: args.relPaths,
    caption: args.caption ?? null,
    visibility: args.visibility ?? null,
    attachToSession: args.attachToSession ?? null,
  })

export function pickGamelogMediaFile(title = i18n.t('gamelog.pickMediaTitle')): Promise<string | null> {
  return pickPath({
    title,
    extensions: [
      'png',
      'jpg',
      'jpeg',
      'webp',
      'gif',
      'mp4',
      'webm',
      'mov',
      'wav',
      'mp3',
      'm4a',
      'ogg',
      'flac',
    ],
    filterName: i18n.t('gamelog.mediaFilter'),
  })
}

export async function onGamelogStateChanged(
  cb: (st: GamelogRuntimeState) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<GamelogRuntimeState>('gamelog-state-changed', (e) => cb(e.payload))
}

export async function onGamelogUpdated(
  cb: (ev: { gameId: string | null }) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<{ gameId: string | null }>('gamelog-updated', (e) => cb(e.payload))
}

// --- Transmissao ao vivo pelo Alvanista (`live`) ---------------------------

export type { LiveState }
export type { LiveBlock } from './bindings/LiveBlock'
export type { LiveEnd } from './bindings/LiveEnd'
export type { LivePhase } from './bindings/LivePhase'

/** O estado da transmissão. `refresh` manda o Rust reler os fatos no servidor. */
export const liveState = (refresh?: boolean) =>
  invoke<LiveState>('live_state', { refresh: refresh ?? null })
export const liveStart = () => invoke<void>('live_start')
export const liveEnd = () => invoke<void>('live_end')
/** Abre a página pública da live no navegador; o endereço fica no Rust. */
export const liveOpenPage = () => invoke<void>('live_open_page')
/** Os textos do aviso do sistema (bandeja no ar e fim por prazo), no idioma da interface, com
 *  `{minutes}` intacto: o Rust põe o número. */
export const liveSetNoticeLabels = (
  stillLiveTitle: string,
  stillLiveBody: string,
  endedTitle: string,
  endedBody: string,
) => invoke<void>('live_set_notice_labels', { stillLiveTitle, stillLiveBody, endedTitle, endedBody })

export async function onLiveStateChanged(cb: (s: LiveState) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<LiveState>('live-state-changed', (e) => cb(e.payload))
}

// --- Radar de Criadores & Podcast Player (Alvanista Partner `roster`) ----

export type {
  RadarCommunity,
  RadarEpisode,
  RadarEpisodesPage,
  RadarEventInput,
  RadarFeed,
  RadarItem,
  RadarListenReportInput,
  RadarMedia,
  RadarNotification,
  RadarPodcastSummary,
  RadarPublisher,
}

export const alvanistaRadarFeed = () => invoke<RadarFeed>('alvanista_radar_feed')

export const alvanistaRadarCommunityEpisodes = (communityId: string, page: number) =>
  invoke<RadarEpisodesPage>('alvanista_radar_community_episodes', { communityId, page })

export const alvanistaRadarResolveMedia = (
  kind: 'podcast_episode' | 'youtube_video',
  communityId: string,
  itemId: string,
) => invoke<string>('alvanista_radar_resolve_media', { kind, communityId, itemId })

export const alvanistaRadarMarkSeen = (seenAt?: string | null) =>
  invoke<void>('alvanista_radar_mark_seen', { seenAt: seenAt ?? null })

export const alvanistaRadarSaveProgress = (
  postId: string,
  positionMs: number,
  durationMs: number,
  completed: boolean,
) =>
  invoke<void>('alvanista_radar_save_progress', {
    postId,
    positionMs,
    durationMs,
    completed,
  })

export const alvanistaRadarTrackEvents = (events: RadarEventInput[]) =>
  invoke<void>('alvanista_radar_track_events', { events })

export const alvanistaRadarReportListen = (report: RadarListenReportInput) =>
  invoke<void>('alvanista_radar_report_listen', { report })

export const alvanistaRadarOpenExternal = (url: string) =>
  invoke<void>('alvanista_radar_open_external', { url })

export const podcastSetPlaybackState = (args: {
  loaded: boolean
  playing: boolean
  title: string | null
  progressPct: number | null
  toggleLabel: string
  forwardLabel: string
  stopLabel: string
}) => invoke<void>('podcast_set_playback_state', args)

export async function onCreatorRadarFeed(cb: (feed: RadarFeed) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RadarFeed>('creator-radar-feed', (e) => cb(e.payload))
}

export async function onCreatorRadarNotification(
  cb: (notif: RadarNotification) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RadarNotification>('creator-radar-notification', (e) => cb(e.payload))
}

export type PodcastTrayCommand = 'toggle' | 'forward' | 'stop'

export async function onPodcastTrayCommand(
  cb: (cmd: PodcastTrayCommand) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<string>('podcast-tray-command', (e) => {
    if (e.payload === 'toggle' || e.payload === 'forward' || e.payload === 'stop') {
      cb(e.payload)
    }
  })
}

// --- TV e Transmissão (Google Chromecast / Google TV / Apple TV Moonlight / Gamepad Wi-Fi) ---

export type RemoteClientKind =
  | 'chromecast'
  | 'google_tv'
  | 'webos_tv'
  | 'apple_tv_moonlight'
  | 'wifi_gamepad'
export type RemoteInputMode = 'hybrid' | 'pc_only' | 'remote_only'
export type RemoteVideoResolution = 'p720' | 'p1080'
export type RemoteEncoderPreference = 'auto' | 'nvenc' | 'amf' | 'qsv' | 'vaapi' | 'software'

export interface RemotePairedClient {
  id: string
  name: string
  kind: RemoteClientKind
  secretHash: string
  pairedAt: string
}

export interface RemotePlayConfig {
  enabled: boolean
  hostName: string
  hostUuid: string
  lanPort: number
  moonlightEnabled: boolean
  moonlightHttpPort: number
  moonlightHttpsPort: number
  moonlightRtspPort: number
  chromecastEnabled: boolean
  castAppId: string
  inputMode: RemoteInputMode
  reservePcPlayer1?: boolean
  gamepadPortOverrides?: Record<string, number>
  resolution: RemoteVideoResolution
  targetFps: number
  bitrateKbps: number
  jpegQuality: number
  encoder: RemoteEncoderPreference
  pairedClients: RemotePairedClient[]
}

export interface DiscoveredChromecast {
  id: string
  name: string
  model: string
  host: string
  port: number
  statusText: string
}

export interface ActiveCastSession {
  deviceId: string
  deviceName: string
  host: string
  port: number
  appId: string
  sessionId: string | null
  transportId: string | null
}

export interface ActiveRemoteSession {
  id: string
  label: string
  kind: RemoteClientKind
  connectedAt: string
}

export interface ConnectedRemoteGamepad {
  id: string
  name: string
  peerIp: string
  port: number
}

export interface RemotePinStatus {
  code: string
  remainingSecs: number
}

export interface RemotePlayStatus {
  running: boolean
  lanIp: string
  tvUrl: string
  gamepadUrl: string
  receiverUrl: string
  config: RemotePlayConfig
  activePin: RemotePinStatus | null
  discoveredChromecasts: DiscoveredChromecast[]
  activeCast: ActiveCastSession | null
  activeSessions: ActiveRemoteSession[]
  remoteGamepads: ConnectedRemoteGamepad[]
  activeViewers: number
}

export const remotePlayStatus = () => invoke<RemotePlayStatus>('remote_play_status')

export const remotePlayUpdateConfig = (config: RemotePlayConfig) =>
  invoke<RemotePlayStatus>('remote_play_update_config', { config })

export const remotePlayGeneratePin = () => invoke<RemotePinStatus>('remote_play_generate_pin')

export const remotePlayRevokeClient = (clientId: string) =>
  invoke<RemotePlayStatus>('remote_play_revoke_client', { clientId })

export const remotePlaySetGamepadPort = (gamepadId: string, port: number) =>
  invoke<RemotePlayStatus>('remote_play_set_gamepad_port', { gamepadId, port })

export const remotePlayScanChromecasts = () =>
  invoke<DiscoveredChromecast[]>('remote_play_scan_chromecasts')

export const remotePlayCastTo = (deviceId: string) =>
  invoke<ActiveCastSession>('remote_play_cast_to', { deviceId })

export const remotePlayStopCast = () => invoke<void>('remote_play_stop_cast')

export async function onRemotePlayStatus(
  cb: (st: RemotePlayStatus) => void,
): Promise<() => void> {
  if (!inTauri) return () => { }
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RemotePlayStatus>('remote-play-status', (e) => cb(e.payload))
}

// --- Alvanista: notificações e chat em tempo real (escopos `notifications` e
// `chat`; `apps/desktop/src-tauri/src/realtime.rs`) ------------------------
// Todo id de pessoa aqui é um AlvaID (`alva_…`). Os comandos rejeitam com um
// código curto: `no_account`, `offline`, `needs_consent` (falta o escopo),
// `not_friends`, `forbidden`, `not_found`, `rate_limited`, `invalid_request`
// ou `failed` (e, raramente, outro código que o servidor mandou).

export interface RealtimePrefs {
  /** Avisos (toasts) do Alvanista ligados. */
  toastsEnabled: boolean
  /** Avisos também por cima do jogo (`/play/`). */
  toastsInGame: boolean
}

export interface RealtimeStateSnapshot {
  streamConnected: boolean
  selfId: string | null
  unreadNotifications: number
  unreadMessages: number
  onlineFriendIds: string[]
  prefs: RealtimePrefs
}

export interface PartnerNotification {
  id: string
  /** Tipo do evento no Alvanista (`social.comment`, `social.like`…). */
  kind: string
  /** Frase pronta, no idioma pedido (ex.: "kess comentou no seu post."). */
  title: string
  /** Trecho do conteúdo; pode vir vazio. */
  body: string
  actorId: string | null
  actorUsername: string | null
  actorAvatarUrl: string | null
  /** Arte do aviso (badge, conquista), só `https`. */
  imageUrl: string | null
  /** Onde abre no site; sempre do domínio do Alvanista. */
  webUrl: string | null
  isRead: boolean
  /** RFC 3339. */
  createdAt: string
}

export interface PartnerNotificationsPage {
  items: PartnerNotification[]
  total: number
  unread: number
  page: number
  pageSize: number
}

/**
 * A mensagem que uma resposta cita, como o servidor a manda: `body` com até
 * 160 caracteres em uma linha e sem as imagens (`hasImage` diz que havia).
 * `senderId` vem vazio quando o autor foi removido; `deleted` vem com `body`
 * vazio.
 */
export interface PartnerMessageQuote {
  id: number
  senderId: string
  body: string
  hasImage: boolean
  deleted: boolean
}

export interface PartnerMessage {
  id: number
  messageId: string
  senderId: string
  senderUsername: string | null
  senderAvatarUrl: string | null
  recipientId: string
  body: string
  isRead: boolean
  /** Cartão que só o site desenha: o corpo vem vazio. */
  isSystem: boolean
  deleted: boolean
  createdAt: string
  /** Só a linha de uma ligação de voz traz isto (`kind: "voice_call"`). */
  metadata?: Record<string, unknown> | null
  /** Só quando a mensagem responde a outra; a lista de conversas nunca traz. */
  replyTo?: PartnerMessageQuote | null
}

export interface PartnerConversation {
  otherId: string
  otherUsername: string
  otherAvatarUrl: string | null
  online: boolean
  unreadCount: number
  lastMessage: PartnerMessage | null
}

export interface PartnerConversationsPage {
  items: PartnerConversation[]
  total: number
  unreadTotal: number
  page: number
  pageSize: number
}

export interface PartnerChatThread {
  otherId: string
  otherUsername: string
  otherAvatarUrl: string | null
  online: boolean
  isFriend: boolean
  /** Mais nova primeiro. */
  items: PartnerMessage[]
  total: number
  page: number
  pageSize: number
}

export type RealtimeEventType =
  | 'notification'
  | 'new_message'
  | 'delete_message'
  | 'message_read'
  | 'typing'
  | 'presence_online'
  | 'presence_offline'
  | 'friend_event'
  /** O servidor perdeu eventos (o app ficou para trás): reler as listas. */
  | 'resync'

export interface RealtimeEvent {
  eventType: RealtimeEventType
  notification?: PartnerNotification | null
  message?: PartnerMessage | null
  deleteMessage?: {
    messageId: number
    deletedBy: string
    senderId: string
    recipientId: string
  } | null
  messageRead?: { readerId: string; threadWith: string } | null
  typing?: { userId: string; username: string } | null
  presenceUserId?: string | null
  friendEventKind?: string | null
}

export const alvanistaRealtimeState = () =>
  invoke<RealtimeStateSnapshot>('alvanista_realtime_state')
export const alvanistaSetRealtimePrefs = (patch: Partial<RealtimePrefs>) =>
  invoke<RealtimePrefs>('alvanista_set_realtime_prefs', {
    toastsEnabled: patch.toastsEnabled ?? null,
    toastsInGame: patch.toastsInGame ?? null,
  })
export const alvanistaRealtimeReconnect = () => invoke<void>('alvanista_realtime_reconnect')
/** Idioma da interface (`pt-BR`, `en`…): o servidor escreve nele os títulos
 *  das notificações. O Rust normaliza. */
export const alvanistaRealtimeSetLanguage = (lang: string) =>
  invoke<void>('alvanista_realtime_set_language', { lang })

export const alvanistaNotificationsList = (
  args: { page?: number; pageSize?: number; unreadOnly?: boolean; category?: string } = {},
) =>
  invoke<PartnerNotificationsPage>('alvanista_notifications_list', {
    page: args.page ?? null,
    pageSize: args.pageSize ?? null,
    unreadOnly: args.unreadOnly ?? null,
    category: args.category ?? null,
  })
export const alvanistaNotificationMarkRead = (notificationId: string) =>
  invoke<void>('alvanista_notification_mark_read', { notificationId })
/** Devolve quantas foram marcadas. */
export const alvanistaNotificationsMarkAllRead = () =>
  invoke<number>('alvanista_notifications_mark_all_read')
/** Abre no navegador do sistema; o Rust recusa URL fora do Alvanista. */
export const alvanistaOpenNotificationUrl = (url: string) =>
  invoke<void>('alvanista_open_notification_url', { url })

export const alvanistaChatConversations = (args: { page?: number; pageSize?: number } = {}) =>
  invoke<PartnerConversationsPage>('alvanista_chat_conversations', {
    page: args.page ?? null,
    pageSize: args.pageSize ?? null,
  })
export const alvanistaChatThread = (
  alvaId: string,
  args: { page?: number; pageSize?: number } = {},
) =>
  invoke<PartnerChatThread>('alvanista_chat_thread', {
    alvaId,
    page: args.page ?? null,
    pageSize: args.pageSize ?? null,
  })
/**
 * O corpo vai aparado; 1 a 4000 caracteres. `replyToId` (id numérico de uma
 * mensagem desta conversa) faz a nova mensagem citá-la; sem ele o Rust recebe
 * `null` e o corpo do envio não leva a chave `reply_to_id`.
 */
export const alvanistaChatSend = (recipientId: string, body: string, replyToId?: number) =>
  invoke<PartnerMessage>('alvanista_chat_send', { recipientId, body, replyToId: replyToId ?? null })
export const alvanistaChatMarkRead = (alvaId: string) =>
  invoke<void>('alvanista_chat_mark_read', { alvaId })
/** Só as próprias mensagens; `messageId` é o `id` numérico. */
export const alvanistaChatDeleteMessage = (messageId: number) =>
  invoke<void>('alvanista_chat_delete_message', { messageId })
/** "Digitando": a tela limita a um aviso a cada 6 s por conversa. */
export const alvanistaChatTyping = (recipientId: string) =>
  invoke<void>('alvanista_chat_typing', { recipientId })

/**
 * Sobe uma imagem do disco para o chat (clipe ou arrastar) e devolve a URL que
 * vai no texto da mensagem como `![alt](url)`. Erros: `image_too_large`,
 * `image_unsupported`, `image_unreadable`, `email_not_verified` e os do chat.
 */
export const alvanistaChatUploadImage = (path: string) =>
  invoke<{ url: string }>('alvanista_chat_upload_image', { path })

/** Prepara uma imagem colada com Ctrl+V (Base64) num arquivo temporário validado. */
export const alvanistaStageChatImage = (dataBase64: string) =>
  invoke<string>('alvanista_stage_chat_image', { dataBase64 })

/** Abre uma imagem do chat no navegador (só as do CDN do Alvanista). */
export const alvanistaOpenChatImage = (url: string) =>
  invoke<void>('alvanista_open_chat_image', { url })

/** Seletor de imagem para o chat. `null` se cancelado / fora do Tauri. */
export function pickChatImage(title: string, filterName: string): Promise<string | null> {
  return pickPath({ title, extensions: ['png', 'jpg', 'jpeg', 'gif', 'webp'], filterName })
}

export type FileDropEvent =
  | { type: 'enter'; paths: string[] }
  | { type: 'over' }
  | { type: 'drop'; paths: string[] }
  | { type: 'leave' }

/**
 * Arquivos arrastados para a janela. O Tauri intercepta o drop do HTML e
 * entrega os caminhos, não o arquivo; quem lê o arquivo é o Rust.
 */
export async function onWindowFileDrop(cb: (e: FileDropEvent) => void): Promise<() => void> {
  if (!inTauri) return () => {}
  const { getCurrentWebview } = await import('@tauri-apps/api/webview')
  return getCurrentWebview().onDragDropEvent((event) => {
    const p = event.payload
    if (p.type === 'enter' || p.type === 'drop') cb({ type: p.type, paths: p.paths })
    else cb({ type: p.type })
  })
}

export async function onAlvanistaRealtimeState(
  cb: (s: RealtimeStateSnapshot) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RealtimeStateSnapshot>('alvanista-realtime-state', (e) => cb(e.payload))
}

export async function onAlvanistaRealtimeEvent(
  cb: (ev: RealtimeEvent) => void,
): Promise<() => void> {
  if (!inTauri) return () => {}
  const { listen } = await import('@tauri-apps/api/event')
  return listen<RealtimeEvent>('alvanista-realtime-event', (e) => cb(e.payload))
}

export type {
  NetplayInviteDto,
  NetplayPeerDto,
  NetplayPhase,
  NetplaySettings,
  NetplayStatusDto,
  NetplayTransferDto,
  NetplayVerifiedDto,
}

export const netplayInvite = (
  alvaId: string,
  romId: string,
  partyId?: string | null,
) =>
  invoke<NetplayStatusDto>('netplay_invite', {
    alvaId,
    romId,
    partyId: partyId ?? null,
  })
export const netplayCancel = () => invoke<void>('netplay_cancel')
export const netplayAccept = (sessionId: string) =>
  invoke<NetplayStatusDto>('netplay_accept', { sessionId })
export const netplayDecline = (sessionId: string) =>
  invoke<void>('netplay_decline', { sessionId })
export const netplayLeave = () => invoke<void>('netplay_leave')
export const netplaySetInputDelay = (frames: number) =>
  invoke<void>('netplay_set_input_delay', { frames })
export const netplaySwapSides = () => invoke<void>('netplay_swap_sides')
export const netplayState = () => invoke<NetplayStatusDto>('netplay_state')
export const netplayCoreVerified = (coreId: string, romId?: string | null) =>
  invoke<NetplayVerifiedDto | null>('netplay_core_verified', {
    coreId,
    romId: romId ?? null,
  })
export const getNetplaySettings = () => invoke<NetplaySettings>('get_netplay_settings')
export const setNetplaySettings = (settings: NetplaySettings) =>
  invoke<NetplaySettings>('set_netplay_settings', { settings })

function listenAppEvent<T>(eventName: string, cb: (payload: T) => void): () => void {
  if (!inTauri) return () => {}
  let cancelled = false
  let off: (() => void) | null = null
  void import('@tauri-apps/api/event')
    .then(({ listen }) =>
      listen<T>(eventName, (e) => {
        if (!cancelled) cb(e.payload)
      }),
    )
    .then((fn) => {
      if (cancelled) fn()
      else off = fn
    })
    .catch(() => {})
  return () => {
    cancelled = true
    off?.()
  }
}

export function onNetplayStatus(cb: (s: NetplayStatusDto) => void): () => void {
  return listenAppEvent<NetplayStatusDto>('netplay-status', cb)
}

export function onNetplayInvite(cb: (i: NetplayInviteDto) => void): () => void {
  return listenAppEvent<NetplayInviteDto>('netplay-invite', cb)
}

export function onNetplayToast(cb: (kind: string) => void): () => void {
  return listenAppEvent<string>('netplay-toast', cb)
}

export function onNetplaySettingsChanged(cb: (s: NetplaySettings) => void): () => void {
  return listenAppEvent<NetplaySettings>('netplay-settings-changed', cb)
}

export type {
  PartyDto,
  PartyInviteEventDto,
  PartyListDto,
  PartyRequestEventDto,
  PartyUpdatedEventDto,
}
export type { PartyGameDto } from './bindings/PartyGameDto'
export type { PartyMemberDto } from './bindings/PartyMemberDto'

// Partidas marcadas. Os erros sobem como códigos (`account_muted`,
// `party_not_found`, `game_unresolved`, `forbidden`...): o texto é de `errors.rules.*`.
export const partyList = () => invoke<PartyListDto>('party_list')
export const partyBoard = (limit?: number) =>
  invoke<PartyDto[]>('party_board', { limit: limit ?? null })
export const partyCreate = (
  romId: string,
  startsAt: string | null,
  inviteeAlvaId: string | null,
  note: string | null,
) => invoke<PartyDto>('party_create', { romId, startsAt, inviteeAlvaId, note })
export const partyGet = (partyId: string) => invoke<PartyDto>('party_get', { partyId })
export const partyReschedule = (partyId: string, startsAt: string | null, note: string | null) =>
  invoke<PartyDto>('party_reschedule', { partyId, startsAt, note })
export const partyCancel = (partyId: string) => invoke<void>('party_cancel', { partyId })
export const partyAcceptInvite = (partyId: string) =>
  invoke<void>('party_accept_invite', { partyId })
export const partyDeclineInvite = (partyId: string) =>
  invoke<void>('party_decline_invite', { partyId })
export const partyJoin = (partyId: string, note: string | null) =>
  invoke<string>('party_join', { partyId, note })
export const partyLeave = (partyId: string) => invoke<void>('party_leave', { partyId })
export const partyAcceptRequest = (partyId: string, alvaId: string) =>
  invoke<void>('party_accept_request', { partyId, alvaId })
export const partyDeclineRequest = (partyId: string, alvaId: string) =>
  invoke<void>('party_decline_request', { partyId, alvaId })
export const partySetRom = (partyId: string, romId: string) =>
  invoke<void>('party_set_rom', { partyId, romId })
export const partyArmLaunch = (partyId: string, romId: string, inviteAlvaId: string | null) =>
  invoke<void>('party_arm_launch', { partyId, romId, inviteAlvaId })
/** Abre a publicação da partida no navegador; o Rust monta a URL. */
export const partyOpenPost = (postId: string) => invoke<void>('party_open_post', { postId })

export function onPartyInvite(cb: (i: PartyInviteEventDto) => void): () => void {
  return listenAppEvent<PartyInviteEventDto>('party-invite', cb)
}
export function onPartyRequest(cb: (r: PartyRequestEventDto) => void): () => void {
  return listenAppEvent<PartyRequestEventDto>('party-request', cb)
}
export function onPartyUpdated(cb: (u: PartyUpdatedEventDto) => void): () => void {
  return listenAppEvent<PartyUpdatedEventDto>('party-updated', cb)
}

// --- Jogar junto pela live (`deep_link.rs` + `live_seats/`) -----------------

export interface DeepLinkAction {
  liveId: string
  mode: 'coop' | 'takeover' | string
}

export interface HostSeatEntryDto {
  seatId: string | null
  port: number
  mode: 'coop' | 'takeover' | string
  alvaId: string
  username: string
  avatarUrl: string | null
}

export interface HostSeatRequestDto {
  id: string
  alvaId: string
  username: string
  avatarUrl: string | null
  mode: 'coop' | 'takeover' | string
  client: 'browser' | 'reemu' | string
  state: string
  port: number
  seatId: string | null
}

export interface HostSeatBackupDto {
  backupId: string
  romId: string
  seatId: string
  guestUsername: string
  createdAtMs: number
  hasSram: boolean
  hasState: boolean
}

export interface HostLiveSeatsStateDto {
  available: boolean
  liveId: string | null
  supported: boolean
  requestsOpen: boolean
  ports: number
  canCoop: boolean
  canTakeover: boolean
  seats: HostSeatEntryDto[]
  requests: HostSeatRequestDto[]
  backups: HostSeatBackupDto[]
}

export interface RestoreBackupReportDto {
  restoredSram: boolean
  restoredState: boolean
  hardcoreBlockedState: boolean
}

export interface GuestLivePreviewDto {
  liveId: string
  postId: string
  state: string
  hostAlvaId: string
  hostUsername: string
  gameTitle: string
  viewers: number
  supported: boolean
  requestsOpen: boolean
  canCoop: boolean
  canTakeover: boolean
}

export interface GuestLiveSeatStateDto {
  phase: 'idle' | 'joining' | 'pending' | 'accepted' | 'connecting' | 'playing' | 'closed' | 'error' | string
  liveId: string | null
  hostUsername: string | null
  gameTitle: string | null
  mode: string | null
  port: number | null
  seatId: string | null
  reason: string | null
  whepReady: boolean
}

export const deepLinkTakePending = () => invoke<DeepLinkAction | null>('deep_link_take_pending')

export function onDeepLink(cb: (action: DeepLinkAction) => void): () => void {
  return listenAppEvent<DeepLinkAction>('reemu-deep-link', cb)
}

export interface LiveSeatRequestNoticeDto {
  id: string
  username: string
  mode: string
}

export const liveSeatsHostState = (refresh = false) =>
  invoke<HostLiveSeatsStateDto>('live_seats_host_state', { refresh })
export const liveSeatsShowRequestNotice = (title: string, body: string) =>
  invoke<void>('live_seats_show_request_notice', { title, body })
export const liveSeatsAccept = (requestId: string, port?: number) =>
  invoke<HostLiveSeatsStateDto>('live_seats_accept', { requestId, port: port ?? null })
export const liveSeatsDecline = (requestId: string) =>
  invoke<HostLiveSeatsStateDto>('live_seats_decline', { requestId })
export const liveSeatsBlock = (requestId: string) =>
  invoke<HostLiveSeatsStateDto>('live_seats_block', { requestId })
export const liveSeatsRemove = (seatId: string) =>
  invoke<HostLiveSeatsStateDto>('live_seats_remove', { seatId })
export const liveSeatsRestoreControl = (seatId: string) =>
  invoke<HostLiveSeatsStateDto>('live_seats_restore_control', { seatId })
export const liveSeatsSetRequestsOpen = (requestsOpen: boolean) =>
  invoke<HostLiveSeatsStateDto>('live_seats_set_requests_open', { requestsOpen })
export const liveSeatsRestoreBackup = (backupId: string) =>
  invoke<RestoreBackupReportDto>('live_seats_restore_backup', { backupId })

export function onLiveSeatsHostChanged(cb: (st: HostLiveSeatsStateDto) => void): () => void {
  return listenAppEvent<HostLiveSeatsStateDto>('live-seats-host-changed', cb)
}
export function onLiveSeatRequestChime(cb: (req?: LiveSeatRequestNoticeDto | null) => void): () => void {
  return listenAppEvent<LiveSeatRequestNoticeDto | null>('live-seat-request-arrived', (payload) => cb(payload))
}

export const liveSeatGuestState = () => invoke<GuestLiveSeatStateDto>('live_seat_guest_state')
export const liveSeatGuestPreview = (liveId: string) =>
  invoke<GuestLivePreviewDto>('live_seat_guest_preview', { liveId })
export const liveSeatGuestStart = (
  liveId: string,
  mode: string,
  hostUsername: string,
  gameTitle: string,
) => invoke<GuestLiveSeatStateDto>('live_seat_guest_start', { liveId, mode, hostUsername, gameTitle })
export const liveSeatGuestWhepStart = (offerSdp: string) =>
  invoke<string>('live_seat_guest_whep_start', { offerSdp })
export const liveSeatGuestWhepStop = () => invoke<void>('live_seat_guest_whep_stop')
export const liveSeatGuestLeave = () => invoke<void>('live_seat_guest_leave')

export function onLiveSeatGuestChanged(cb: (st: GuestLiveSeatStateDto) => void): () => void {
  return listenAppEvent<GuestLiveSeatStateDto>('live-seats-guest-changed', cb)
}

// --- voz (ligação 1x1 pelo parceiro do Alvanista) ---

export type { VoiceDevicesDto, VoiceStatusDto }
export type { VoiceCallDto } from './bindings/VoiceCallDto'
export type { VoicePersonDto } from './bindings/VoicePersonDto'

/** `refresh`: confere de verdade com o servidor (a leitura sem ele é a local). */
export const voiceState = (refresh = false) => invoke<VoiceStatusDto>('voice_state', { refresh })
export const voiceCallStart = (alvaId: string) => invoke<VoiceStatusDto>('voice_call_start', { alvaId })
export const voiceCallAccept = () => invoke<VoiceStatusDto>('voice_call_accept')
export const voiceCallDecline = () => invoke<VoiceStatusDto>('voice_call_decline')
export const voiceCallHangup = () => invoke<VoiceStatusDto>('voice_call_hangup')
export const voiceSetMic = (on: boolean) => invoke<VoiceStatusDto>('voice_set_mic', { on })
export const voiceCanCall = (alvaId: string) => invoke<boolean>('voice_can_call', { alvaId })
export const voicePrefsGet = () => invoke<boolean>('voice_prefs_get')
export const voicePrefsSet = (autoNetplay: boolean) =>
  invoke<boolean>('voice_prefs_set', { autoNetplay })
export const voiceReport = (reason: string, description: string) =>
  invoke<void>('voice_report', { reason, description })
export const voiceDevices = () => invoke<VoiceDevicesDto>('voice_devices')
export const voiceSetDevices = (input: string | null, output: string | null) =>
  invoke<VoiceDevicesDto>('voice_set_devices', { input, output })

export function onVoiceStatus(cb: (st: VoiceStatusDto) => void): () => void {
  return listenAppEvent<VoiceStatusDto>('voice-status', cb)
}

// --- jogos externos de PC (Steam, Epic, GOG, Heroic e executáveis manuais) ---

export type ExternalStore =
  | 'steam'
  | 'epic'
  | 'gog'
  | 'xbox'
  | 'ea'
  | 'ubisoft'
  | 'battlenet'
  | 'amazon'
  | 'riot'
  | 'local'
  | 'custom'

export type ExternalDetectionSource =
  | 'steam_registry'
  | 'process_path'
  | 'process_name_fallback'
  | 'custom_executable'

export type ExternalScreenshotSource =
  | 'steam'
  | 'windows_captures'
  | 'nvidia'
  | 'amd'
  | 'system_screenshots'
  | 'custom_folder'

export interface ExternalGamesPrefs {
  enabled: boolean
  showInLibrary: boolean
  sharePresence: boolean
  autoLinkCatalog: boolean
  autoCheckin: boolean
  minStableSecs: number
  watchScreenshots: boolean
  autoUploadScreenshots: boolean
  extraScreenshotDirs: string[]
  extraGameDirs: string[]
}

export interface ExternalScreenshotDto {
  path: string
  fileName: string
  gameKey: string
  gameTitle: string
  source: ExternalScreenshotSource
  capturedAtMs: number
  status: 'detected' | 'uploaded' | 'unlinked' | 'error' | string
  itemId: string | null
  error: string | null
}

export interface ExternalRunningGameDto {
  key: string
  store: ExternalStore
  storeId: string
  title: string
  source: ExternalDetectionSource
  matchedProcess: string | null
  gameId: string | null
  alvanistaTitle: string | null
  cover: string | null
}

export interface ExternalInstalledGameDto {
  key: string
  store: ExternalStore
  storeId: string
  title: string
  installDir: string
  isCustom: boolean
  gameId: string | null
  alvanistaTitle: string | null
  cover: string | null
  ignored: boolean
  autoMatched: boolean
  running: boolean
  launchable: boolean
}

export interface ExternalGamesStateDto {
  prefs: ExternalGamesPrefs
  running: ExternalRunningGameDto | null
  pendingTitle: string | null
  games: ExternalInstalledGameDto[]
  recentScreenshots: ExternalScreenshotDto[]
}

export interface ExternalCatalogHitDto {
  gameId: string
  title: string
  platforms: string[]
  releaseDate: string | null
  cover: string | null
}

export const externalGamesState = () => invoke<ExternalGamesStateDto>('external_games_state')

export const externalGamesSetPrefs = (
  enabled: boolean,
  autoCheckin: boolean,
  minStableSecs: number,
  showInLibrary?: boolean,
  sharePresence?: boolean,
  autoLinkCatalog?: boolean,
) =>
  invoke<ExternalGamesStateDto>('external_games_set_prefs', {
    enabled,
    autoCheckin,
    minStableSecs,
    showInLibrary: showInLibrary ?? null,
    sharePresence: sharePresence ?? null,
    autoLinkCatalog: autoLinkCatalog ?? null,
  })

export const externalGamesLaunch = (key: string) =>
  invoke<void>('external_games_launch', { key })

export const externalGamesRescan = () => invoke<ExternalGamesStateDto>('external_games_rescan')

export const externalGamesAddGameDir = (dirPath: string) =>
  invoke<ExternalGamesStateDto>('external_games_add_game_dir', { dirPath })

export const externalGamesRemoveGameDir = (dirPath: string) =>
  invoke<ExternalGamesStateDto>('external_games_remove_game_dir', { dirPath })

export const externalGamesAddCustom = (exePath: string, title?: string | null) =>
  invoke<ExternalGamesStateDto>('external_games_add_custom', {
    exePath,
    title: title ?? null,
  })

export const externalGamesRemoveCustom = (key: string) =>
  invoke<ExternalGamesStateDto>('external_games_remove_custom', { key })

export const externalGamesSetLink = (
  key: string,
  gameId: string | null,
  gameTitle: string | null,
  cover: string | null,
) =>
  invoke<ExternalGamesStateDto>('external_games_set_link', {
    key,
    gameId,
    gameTitle,
    cover,
  })

export const externalGamesSetIgnored = (key: string, ignored: boolean) =>
  invoke<ExternalGamesStateDto>('external_games_set_ignored', { key, ignored })

export const externalGamesSetScreenshotPrefs = (
  watchScreenshots: boolean,
  autoUploadScreenshots: boolean,
) =>
  invoke<ExternalGamesStateDto>('external_games_set_screenshot_prefs', {
    watchScreenshots,
    autoUploadScreenshots,
  })

export const externalGamesAddScreenshotDir = (dirPath: string) =>
  invoke<ExternalGamesStateDto>('external_games_add_screenshot_dir', { dirPath })

export const externalGamesRemoveScreenshotDir = (dirPath: string) =>
  invoke<ExternalGamesStateDto>('external_games_remove_screenshot_dir', { dirPath })

export const externalGamesUploadScreenshot = (path: string) =>
  invoke<ExternalGamesStateDto>('external_games_upload_screenshot', { path })

export const externalGamesSearchCatalog = (query: string) =>
  invoke<ExternalCatalogHitDto[]>('external_games_search_catalog', { query })

export function pickPcExecutable(title = i18n.t('pcGames.pickExeTitle')): Promise<string | null> {
  return pickPath({
    title,
    extensions: ['exe', 'AppImage', 'sh'],
    filterName: i18n.t('pcGames.pickExeFilter'),
  })
}

export function onExternalGamesChanged(cb: (st: ExternalGamesStateDto) => void): () => void {
  return listenAppEvent<ExternalGamesStateDto>('external-games-changed', cb)
}

export function onAlvanistaAchievementsRefresh(
  cb: (ev: { gameId?: string | null }) => void,
): () => void {
  return listenAppEvent<{ gameId?: string | null }>('alvanista-achievements-refresh', cb)
}

// --- Cloud Save de jogos de PC (crates/pc-saves) ---

export interface PcSavesStatusDto {
  running: boolean
  optedIn: boolean
  paused: string | null
  hasSyncToken: boolean
  companionRunning: boolean
}

export type PcSaveStatus =
  | { kind: 'up_to_date' }
  | { kind: 'uploading' }
  | { kind: 'downloading' }
  | { kind: 'conflict' }
  | { kind: 'no_match' }
  | { kind: 'unsupported'; reason: string }
  | { kind: 'too_large' }
  | { kind: 'excluded' }
  | { kind: 'waiting' }
  | { kind: 'behind'; error: string }
  | { kind: 'never_synced' }

export interface PcSaveGameView {
  key: string
  title: string
  store: string
  store_id: string
  install_dir: string
  status: PcSaveStatus
  enabled: boolean
  include_config: boolean
  total_bytes: number
  snapshot_count: number
  last_saved_at: string | null
  last_device: string | null
  manifest_name: string | null
  conflict: {
    cloud_version: string
    cloud_at: string | null
    local_at: string | null
  } | null
}

export interface PcSaveSnapshotRow {
  versionId: string
  uploadedAt: string
  sizeBytes: number
  deviceLabel: string | null
}

export type PcSavesEvent =
  | { type: 'games'; games: PcSaveGameView[] }
  | { type: 'progress'; key: string; done: number; total: number }
  | { type: 'conflict'; key: string; title: string }
  | { type: 'error'; key: string | null; code: string | null; message: string }
  | { type: 'quota'; used_bytes: number; limit_bytes: number }

export const pcSavesStatus = () => invoke<PcSavesStatusDto>('pc_saves_status')
export const pcSavesStart = () => invoke<PcSavesStatusDto>('pc_saves_start')
export const pcSavesStop = () => invoke<PcSavesStatusDto>('pc_saves_stop')
export const pcSavesList = () => invoke<PcSaveGameView[]>('pc_saves_list')
export const pcSavesRescan = () => invoke<PcSaveGameView[]>('pc_saves_rescan')
export const pcSavesSyncNow = () => invoke<void>('pc_saves_sync_now')
export const pcSavesSetEnabled = (key: string, on: boolean) =>
  invoke<void>('pc_saves_set_enabled', { key, on })
export const pcSavesSetIncludeConfig = (key: string, on: boolean) =>
  invoke<void>('pc_saves_set_include_config', { key, on })
export const pcSavesResolveConflict = (key: string, keepCloud: boolean) =>
  invoke<void>('pc_saves_resolve_conflict', { key, keepCloud })
export const pcSavesRestore = (key: string, versionId: string) =>
  invoke<void>('pc_saves_restore', { key, versionId })
export const pcSavesSearchManifest = (query: string) =>
  invoke<string[]>('pc_saves_search_manifest', { query })
export const pcSavesPickManifest = (store: string, storeId: string, manifestName: string) =>
  invoke<void>('pc_saves_pick_manifest', { store, storeId, manifestName })
export const pcSavesSnapshots = (key: string) =>
  invoke<PcSaveSnapshotRow[]>('pc_saves_snapshots', { key })

export function onPcSavesEvent(cb: (ev: PcSavesEvent) => void): () => void {
  return listenAppEvent<PcSavesEvent>('pc-saves', cb)
}

// --- Pareamento WebDAV do RetroArch ---

export interface RetroArchStatusDto {
  installed: boolean
  running: boolean
  connected: boolean
  hasSyncToken: boolean
  configs: string[]
}

export interface RetroArchAppliedDto {
  path: string
  backup: string
  label: string
}

export const retroarchStatus = () => invoke<RetroArchStatusDto>('retroarch_status')
export const retroarchPickConfig = (configPath: string) =>
  invoke<RetroArchStatusDto>('retroarch_pick_config', { configPath })
export const retroarchApplyReemuToken = (configPath: string) =>
  invoke<RetroArchAppliedDto>('retroarch_apply_reemu_token', { configPath })
export const retroarchPairWithCode = (code: string, configPath: string) =>
  invoke<RetroArchAppliedDto>('retroarch_pair_with_code', { code, configPath })

export function pickRetroArchCfg(
  title = i18n.t('pcGames.retroarch.pickCfgTitle'),
): Promise<string | null> {
  return pickPath({
    title,
    extensions: ['cfg'],
    filterName: 'retroarch.cfg',
  })
}
