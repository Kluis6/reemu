//! Catálogo de cores (etapa 10, MVP).

use super::*;
use crate::app_error::AppError;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "CatalogCore"))]
pub struct CatalogCoreDto {
    pub core_id: String,
    pub name: String,
    pub systems: String,
    pub license: String,
    pub installed: bool,
    /// `"software"` = buffer cru; `"opengl"` = renderiza em GL (o frontend cria
    /// o contexto offscreen; precisa de GPU + libEGL).
    #[cfg_attr(test, ts(type = "'software' | 'opengl' | 'vulkan'"))]
    pub hw: &'static str,
    /// Renderizadores de GPU que o core oferece e o ReEmu roda, para os
    /// selos da lista (`opengl`, `vulkan`, `directx`).
    #[cfg_attr(test, ts(type = "Array<'opengl' | 'vulkan' | 'directx'>"))]
    pub renderers: Vec<&'static str>,
    /// Tem versão anterior guardada, de uma atualização.
    pub has_previous: bool,
}

#[tauri::command]
pub fn list_core_catalog(state: State<'_, AppState>) -> Vec<CatalogCoreDto> {
    // Só os nomes dos arquivos: o catálogo não precisa carregar as DLLs
    // (ver `core_loader_desktop::discover`).
    let installed: std::collections::HashSet<String> =
        emu_session::installed_core_ids(&state.cores_dir)
            .into_iter()
            .collect();
    core_catalog::CATALOG
        .iter()
        .map(|e| CatalogCoreDto {
            core_id: e.id.to_string(),
            name: e.name.to_string(),
            systems: e.systems.to_string(),
            license: e.license.to_string(),
            installed: installed.contains(e.id),
            hw: e.hw.as_str(),
            renderers: e.renderers().to_vec(),
            has_previous: core_catalog::has_previous(&state.cores_dir, e.id),
        })
        .collect()
}

pub(crate) async fn install_core_by_id(state: &AppState, core_id: &str) -> Result<(), AppError> {
    if core_id == "dirksimple_libretro" {
        crate::system_files::ensure_dirksimple(&state.system_dir)
            .await
            .map_err(|e| format!("Dados do DirkSimple: {e}"))?;
    }
    if core_id == "dolphin_libretro" {
        crate::system_files::ensure_dolphin(&state.system_dir)
            .await
            .map_err(|e| {
                format!("Dados Sys do Dolphin: {e}. Tente novamente em Configurações > BIOS.")
            })?;
    }
    let dir = state.cores_dir.clone();
    core_catalog::download(&dir, core_id).await?;
    log::info!("core instalado: {core_id}");
    Ok(())
}

#[tauri::command]
pub async fn download_core(state: State<'_, AppState>, core_id: String) -> Result<(), AppError> {
    install_core_by_id(&state, &core_id).await
}

#[tauri::command]
pub fn remove_core(state: State<'_, AppState>, core_id: String) -> Result<(), AppError> {
    Ok(core_catalog::remove(&state.cores_dir, &core_id)?)
}

/// Os cores instalados com versão nova no buildbot (`core_catalog::updates`).
#[tauri::command]
pub async fn check_core_updates(state: State<'_, AppState>) -> Result<Vec<String>, AppError> {
    let dir = state.cores_dir.clone();
    Ok(core_catalog::updates::check(&dir).await?)
}

/// Volta um core para a versão guardada na última atualização.
#[tauri::command]
pub fn restore_previous_core(state: State<'_, AppState>, core_id: String) -> Result<(), AppError> {
    core_catalog::restore_previous(&state.cores_dir, &core_id)?;
    log::info!("core de volta à versão anterior: {core_id}");
    Ok(())
}
