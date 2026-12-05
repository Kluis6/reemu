//! Configs persistidas (crates/db): áudio e vídeo.

use super::*;
use crate::app_error::AppError;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "AudioConfig"))]
pub struct AudioConfigDto {
    pub output_device_id: Option<String>,
    pub output_device_name: Option<String>,
    pub rate_control_enabled: bool,
    pub rate_control_delta: f32,
    pub sample_rate_preference: Option<u32>,
}

impl From<AudioConfig> for AudioConfigDto {
    fn from(c: AudioConfig) -> Self {
        Self {
            output_device_id: c.output_device_id,
            output_device_name: c.output_device_name,
            rate_control_enabled: c.rate_control_enabled,
            rate_control_delta: c.rate_control_delta,
            sample_rate_preference: c.sample_rate_preference,
        }
    }
}

impl From<AudioConfigDto> for AudioConfig {
    fn from(c: AudioConfigDto) -> Self {
        Self {
            output_device_id: c.output_device_id,
            output_device_name: c.output_device_name,
            rate_control_enabled: c.rate_control_enabled,
            rate_control_delta: c.rate_control_delta,
            sample_rate_preference: c.sample_rate_preference,
        }
    }
}

#[tauri::command]
pub async fn get_audio_config(state: State<'_, AppState>) -> Result<AudioConfigDto, AppError> {
    let repo = db::AudioConfigRepo::new(pool(&state)?);
    repo.get().await.map(Into::into).map_err(AppError::from)
}

#[tauri::command]
pub async fn update_audio_config(
    state: State<'_, AppState>,
    config: AudioConfigDto,
) -> Result<(), AppError> {
    let cfg: AudioConfig = config.into();
    let repo = db::AudioConfigRepo::new(pool(&state)?);
    repo.update(&cfg).await.map_err(AppError::from)?;
    reload_audio_live(&state, cfg).await
}

/// Aplica ao vivo: recria o sink na thread do core com a config (inteira,
/// com o aparelho de saída dela).
pub(crate) async fn reload_audio_live(state: &AppState, cfg: AudioConfig) -> Result<(), AppError> {
    let session = state.session.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        session.reload_audio(Box::new(move || {
            match audio_desktop::CpalAudioSink::new(&cfg) {
                Ok(s) => Some(Box::new(s) as _),
                Err(e) => {
                    log::error!("áudio indisponível ({e}) — rodando sem som");
                    None
                }
            }
        }))
    })
    .await
    .map_err(AppError::from)?;
    r.map_err(AppError::from)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "VideoConfig"))]
pub struct VideoConfigDto {
    pub integer_scaling: bool,
    pub hdr: bool,
    /// 0 = automático (branco SDR do sistema).
    pub hdr_paper_white_nits: u32,
    pub hdr_highlights: bool,
    /// 0 = automático (brilho do monitor em tela cheia).
    pub hdr_peak_nits: u32,
    /// Sincronia vertical da janela do jogo (issue #112).
    #[serde(default)]
    pub vsync: VsyncModeDto,
}

/// `domain::video::VsyncMode` na interface: `auto`, `on` ou `off`.
#[derive(Serialize, Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "VsyncMode"))]
pub enum VsyncModeDto {
    #[default]
    Auto,
    On,
    Off,
}

impl From<VsyncMode> for VsyncModeDto {
    fn from(m: VsyncMode) -> Self {
        match m {
            VsyncMode::Auto => Self::Auto,
            VsyncMode::On => Self::On,
            VsyncMode::Off => Self::Off,
        }
    }
}

impl From<VsyncModeDto> for VsyncMode {
    fn from(m: VsyncModeDto) -> Self {
        match m {
            VsyncModeDto::Auto => Self::Auto,
            VsyncModeDto::On => Self::On,
            VsyncModeDto::Off => Self::Off,
        }
    }
}

impl From<VideoConfig> for VideoConfigDto {
    fn from(c: VideoConfig) -> Self {
        Self {
            integer_scaling: c.integer_scaling,
            hdr: c.hdr,
            hdr_paper_white_nits: c.hdr_paper_white_nits,
            hdr_highlights: c.hdr_highlights,
            hdr_peak_nits: c.hdr_peak_nits,
            vsync: c.vsync.into(),
        }
    }
}

impl From<VideoConfigDto> for VideoConfig {
    fn from(c: VideoConfigDto) -> Self {
        Self {
            integer_scaling: c.integer_scaling,
            hdr: c.hdr,
            hdr_paper_white_nits: c.hdr_paper_white_nits,
            hdr_highlights: c.hdr_highlights,
            hdr_peak_nits: c.hdr_peak_nits,
            vsync: c.vsync.into(),
        }
    }
}

/// `VideoConfig` → o que o `FrameProcessor` aplica na surface.
pub(crate) fn hdr_settings(c: &VideoConfig) -> crate::gpu::HdrSettings {
    crate::gpu::HdrSettings {
        enabled: c.hdr,
        paper_white_nits: c.hdr_paper_white_nits,
        highlights: c.hdr_highlights,
        peak_nits: c.hdr_peak_nits,
    }
}

/// Estado do HDR na janela do jogo (Configurações › Sistema › Vídeo).
#[tauri::command]
pub fn video_hdr_status(state: State<'_, AppState>) -> crate::gpu::HdrStatus {
    state
        .gpu
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|fp| fp.hdr_status())
        .unwrap_or_default()
}

/// Estado da sincronia vertical na janela do jogo (Configurações › Sistema ›
/// Vídeo, issue #112).
#[tauri::command]
pub fn video_vsync_status(state: State<'_, AppState>) -> crate::gpu::VsyncStatus {
    state
        .gpu
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|fp| fp.vsync_status())
        .unwrap_or_default()
}

#[tauri::command]
pub async fn get_video_config(state: State<'_, AppState>) -> Result<VideoConfigDto, AppError> {
    let repo = db::VideoConfigRepo::new(pool(&state)?);
    repo.get().await.map(Into::into).map_err(AppError::from)
}

#[tauri::command]
pub async fn update_video_config(
    state: State<'_, AppState>,
    config: VideoConfigDto,
) -> Result<(), AppError> {
    let cfg: VideoConfig = config.into();
    let repo = db::VideoConfigRepo::new(pool(&state)?);
    repo.update(&cfg).await.map_err(AppError::from)?;
    apply_video_live(&state, &cfg);
    Ok(())
}

/// Aplica ao vivo: o próximo `render_to_surface` já lê o valor novo.
pub(crate) fn apply_video_live(state: &AppState, cfg: &VideoConfig) {
    if let Some(fp) = state.gpu.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        fp.set_integer_scaling(cfg.integer_scaling);
        fp.set_hdr(hdr_settings(cfg));
        fp.set_vsync(cfg.vsync);
    }
}

/// Depois de copiar as configurações de outra máquina (ou de desfazer a
/// cópia): o banco mudou por baixo, e o que o app guarda em memória volta a
/// ser o dele. Atalhos, teclado, vídeo (a config inteira, os nits daqui
/// inclusive) e áudio (a config inteira, com o aparelho de saída daqui). Uma
/// parte que falha vai para o log e as outras seguem.
pub(crate) async fn reload_copied_settings(state: &AppState, pool: &db::Db) {
    if let Err(e) = super::input::refresh_hotkey_resolver(state, pool).await {
        log::warn!("configurações: atalhos não recarregados: {e}");
    }
    if let Err(e) =
        super::input::reload_keyboard(&db::KeyboardBindingsRepo::new(pool.clone())).await
    {
        log::warn!("configurações: teclado não recarregado: {e}");
    }
    match db::VideoConfigRepo::new(pool.clone()).get().await {
        Ok(cfg) => apply_video_live(state, &cfg),
        Err(e) => log::warn!("configurações: vídeo não relido: {e}"),
    }
    match db::AudioConfigRepo::new(pool.clone()).get().await {
        Ok(cfg) => {
            if let Err(e) = reload_audio_live(state, cfg).await {
                log::warn!("configurações: áudio não recarregado: {e}");
            }
        }
        Err(e) => log::warn!("configurações: áudio não relido: {e}"),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "InstalledCore"))]
pub struct InstalledCoreDto {
    pub core_id: String,
    /// Nome amigável do core (`retro_system_info.library_name`).
    pub name: String,
    pub version: String,
    /// Extensões de ROM aceitas, sem ponto.
    pub extensions: Vec<String>,
    /// Backend de render detectado num load anterior (`installed_cores`, se houver).
    pub render_backend: Option<String>,
    /// Sistemas (ids da varredura) que o core atende, pelo catálogo — pra
    /// escolher o core de um jogo pelo sistema antes da extensão.
    pub systems: Vec<String>,
}

/// Cores disponíveis: varre `<dados>/cores/*_libretro.<suf>` e cruza com a
/// tabela `installed_cores` (que guarda o backend de render detectado no
/// primeiro load).
#[tauri::command]
pub async fn list_installed_cores(
    state: State<'_, AppState>,
) -> Result<Vec<InstalledCoreDto>, AppError> {
    let discovered = emu_session::discover_cores(&state.cores_dir);

    let backends: std::collections::HashMap<String, Option<String>> = match state.db.as_ref() {
        Some(pool) => db::InstalledCoresRepo::new(pool.clone())
            .list()
            .await
            .map_err(AppError::from)?
            .into_iter()
            .map(|c| {
                (
                    c.core_id,
                    c.render_requirements
                        .map(|r| format!("{:?}", r.render_backend)),
                )
            })
            .collect(),
        None => Default::default(),
    };

    Ok(discovered
        .into_iter()
        .map(|c| InstalledCoreDto {
            name: if c.library_name.is_empty() {
                c.core_id.clone()
            } else {
                c.library_name
            },
            version: c.library_version,
            extensions: c.valid_extensions,
            render_backend: backends.get(&c.core_id).cloned().flatten(),
            systems: core_catalog::system_ids(&c.core_id)
                .into_iter()
                .map(String::from)
                .collect(),
            core_id: c.core_id,
        })
        .collect())
}
