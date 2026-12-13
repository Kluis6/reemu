//! BIOS (arquivos de sistema).

use super::*;
use crate::app_error::AppError;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "BiosStatus"))]
pub struct BiosStatusDto {
    pub system_id: String,
    pub filename: String,
    pub required: bool,
    pub note: String,
    pub present: bool,
    pub hash_ok: Option<bool>,
    pub any_of_folder: Option<String>,
}

/// Confere `<dados>/system` contra a tabela de BIOS conhecida
/// (`domain::bios`) — presença + MD5 quando documentado. Nunca baixa nada.
#[tauri::command]
pub fn list_bios_status(state: State<'_, AppState>, core_id: Option<String>) -> Vec<BiosStatusDto> {
    crate::bios::check_all(&state.system_dir)
        .into_iter()
        .map(|s| BiosStatusDto {
            required: s.required
                || core_id.as_deref().is_some_and(|core_id| {
                    domain::bios::bios_required_for_core(&s.system_id, &s.filename, core_id)
                }),
            system_id: s.system_id,
            filename: s.filename,
            note: s.note,
            present: s.present,
            hash_ok: s.hash_ok,
            any_of_folder: s.any_of_folder,
        })
        .collect()
}

#[tauri::command]
pub async fn scan_bios_folder(
    state: State<'_, AppState>,
    path: String,
) -> Result<crate::bios::BiosScanResult, AppError> {
    let system_dir = state.system_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::bios::scan_bios_folder(&system_dir, std::path::Path::new(&path))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(AppError::from)
}

/// Copia `path` (escolhido no file picker do frontend) pro lugar/nome
/// esperado dentro de `<dados>/system`.
#[tauri::command]
pub fn import_bios_file(
    state: State<'_, AppState>,
    system_id: String,
    filename: String,
    path: String,
) -> Result<(), AppError> {
    crate::bios::import_bios_file(
        &state.system_dir,
        &system_id,
        &filename,
        std::path::Path::new(&path),
    )
    .map_err(AppError::from)
}

#[tauri::command]
pub fn remove_bios_file(
    state: State<'_, AppState>,
    system_id: String,
    filename: String,
) -> Result<(), AppError> {
    crate::bios::remove_bios_file(&state.system_dir, &system_id, &filename).map_err(AppError::from)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "CoreOption"))]
pub struct CoreOptionDto {
    pub key: String,
    pub display_name: String,
    /// Escolhas possíveis (as opções libretro são sempre enumeradas).
    pub choices: Vec<String>,
    pub default_value: String,
    /// Valor efetivo (rom → core → default).
    pub value: String,
    /// Valor salvo por core (`null` = usa o default do schema).
    pub core_value: Option<String>,
    /// Override deste jogo (`null` = herda o valor por core). Só quando
    /// `rom_id` foi passado.
    pub rom_value: Option<String>,
}

/// Schema + valores das core options em cascata. `rom_id` (opcional) traz
/// também o override do jogo. Schema vem do core carregado se for esse
/// `core_id` (mais atual); os valores vêm sempre do DB.
#[tauri::command]
pub async fn get_core_options(
    state: State<'_, AppState>,
    core_id: String,
    rom_id: Option<String>,
) -> Result<Vec<CoreOptionDto>, AppError> {
    use domain::core_options::{CoreOptionType, CoreOptionsStore};

    let live_matches = state.session.loaded_core().as_deref() == Some(core_id.as_str());
    let (defs, core_values, rom_values) = if let Some(pool) = state.db.clone() {
        let repo = db::CoreOptionsRepo::new(pool);
        // Saindo do jogo, o core ainda consta como carregado mas já não responde:
        // lista vazia cai no schema guardado.
        let live_defs = if live_matches {
            state.session.core_options().0
        } else {
            Vec::new()
        };
        let defs = if live_defs.is_empty() {
            repo.schema_for(&core_id).await.map_err(AppError::from)?
        } else {
            live_defs
        };
        let core_values = repo.values_for(&core_id).await.map_err(AppError::from)?;
        let rom_values = match &rom_id {
            Some(rid) => repo
                .overrides_for_rom(rid, &core_id)
                .await
                .map_err(AppError::from)?,
            None => Default::default(),
        };
        (defs, core_values, rom_values)
    } else if live_matches {
        (
            state.session.core_options().0,
            Default::default(),
            Default::default(),
        )
    } else {
        (Vec::new(), Default::default(), Default::default())
    };

    // Opção do ReEmu (não do core) para os cores que escolhem a API gráfica
    // pelo que o app responde (`GET_PREFERRED_HW_RENDER`): vem primeiro, e o
    // frontend traduz o nome e os valores.
    let app_renderer = (!defs.is_empty())
        .then(|| core_catalog::app_renderer_choices(&core_id))
        .flatten()
        .map(|choices| {
            let key = core_catalog::APP_RENDERER_OPTION;
            let core_value = core_values.get(key).cloned();
            let rom_value = rom_values.get(key).cloned();
            CoreOptionDto {
                key: key.to_string(),
                display_name: "Renderer".to_string(),
                choices: choices.iter().map(|c| c.to_string()).collect(),
                default_value: "default".to_string(),
                value: rom_value
                    .clone()
                    .or_else(|| core_value.clone())
                    .unwrap_or_else(|| "default".to_string()),
                core_value,
                rom_value,
            }
        });

    Ok(app_renderer
        .into_iter()
        .chain(defs.into_iter().map(|d| {
            let choices = match d.option_type {
                CoreOptionType::Combo { choices } => choices,
                CoreOptionType::Bool => vec!["disabled".into(), "enabled".into()],
                CoreOptionType::Range { .. } => Vec::new(),
            };
            let core_value = core_values.get(&d.option_key).cloned();
            let rom_value = rom_values.get(&d.option_key).cloned();
            // O padrão do ReEmu, quando ele difere do do core, é o que vale
            // ao abrir o jogo (`core_catalog::apply_app_option_defaults`).
            let default_value = core_catalog::app_option_default(&core_id, &d.option_key)
                .map(str::to_string)
                .unwrap_or(d.default_value);
            let value = rom_value
                .clone()
                .or_else(|| core_value.clone())
                .unwrap_or_else(|| default_value.clone());
            CoreOptionDto {
                key: d.option_key,
                display_name: d.display_name,
                choices,
                default_value,
                value,
                core_value,
                rom_value,
            }
        }))
        .collect())
}

/// Troca (ou limpa, com `value` vazio) uma core option num escopo:
/// `rom_id` ausente → valor por core; presente → override do jogo. Aplica no
/// core carregado se for esse core E (sem rom_id, ou a rom carregada bate).
#[tauri::command]
pub async fn set_core_option(
    state: State<'_, AppState>,
    ra: State<'_, crate::ra::RaState>,
    core_id: String,
    key: String,
    value: String,
    rom_id: Option<String>,
) -> Result<(), AppError> {
    use domain::core_options::CoreOptionsStore;

    let clear = value.is_empty();
    let live_rom = state
        .current_rom
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    // A opção do app (renderizador) não é do core: só vale ao abrir o jogo.
    let live = key != core_catalog::APP_RENDERER_OPTION
        && state.session.loaded_core().as_deref() == Some(core_id.as_str())
        && match (&rom_id, &live_rom) {
            (None, _) => true,
            (Some(rid), Some(lr)) => rid == lr,
            _ => false,
        };
    if live && ra.is_hardcore_active() {
        let effective = if !clear {
            Some(value.clone())
        } else {
            let (defs, _) = state.session.core_options();
            let core_fallback = if rom_id.is_some() {
                match state.db.clone() {
                    Some(pool) => db::CoreOptionsRepo::new(pool)
                        .values_for(&core_id)
                        .await
                        .ok()
                        .and_then(|m| m.get(&key).cloned()),
                    None => None,
                }
            } else {
                None
            };
            core_fallback
                .or_else(|| core_catalog::app_option_default(&core_id, &key).map(str::to_string))
                .or_else(|| {
                    defs.into_iter()
                        .find(|d| d.option_key == key)
                        .map(|d| d.default_value)
                })
        };
        if let Some(eff) = effective {
            ra.ensure_live_option_allowed(&key, &eff)?;
            if clear {
                let _ = state.session.set_core_option(&key, &eff);
            }
        }
    }
    if live && !clear && !state.session.set_core_option(&key, &value) {
        return Err("opção ou valor inválido pro core carregado".into());
    }
    if let Some(pool) = state.db.clone() {
        db::CoreOptionsRepo::new(pool)
            .set_scoped_value(
                &core_id,
                rom_id.as_deref(),
                &key,
                (!clear).then_some(value.as_str()),
            )
            .await
            .map_err(AppError::from)?;
    }
    Ok(())
}

/// Limpa TODOS os valores de um escopo (volta pro default do schema, ou pro
/// valor por core no caso de escopo de jogo). Não recarrega o core — vale no
/// próximo load.
#[tauri::command]
pub async fn reset_core_options(
    state: State<'_, AppState>,
    core_id: String,
    rom_id: Option<String>,
) -> Result<(), AppError> {
    use domain::core_options::CoreOptionsStore;
    if let Some(pool) = state.db.clone() {
        db::CoreOptionsRepo::new(pool)
            .reset_scope(&core_id, rom_id.as_deref())
            .await
            .map_err(AppError::from)?;
    }
    Ok(())
}

/// Pasta `PPSSPP/` (assets do core de PSP) instalada em `<system_dir>/`?
#[tauri::command]
pub fn ppsspp_assets_installed(state: State<'_, AppState>) -> bool {
    crate::system_files::ppsspp_installed(&state.system_dir)
}

/// Baixa os assets do PPSSPP do buildbot da libretro (GPL — ao contrário de
/// BIOS, pode ser baixado). Devolve quantos arquivos foram instalados.
#[tauri::command]
pub async fn download_ppsspp_assets(state: State<'_, AppState>) -> Result<usize, AppError> {
    crate::system_files::download_ppsspp(&state.system_dir)
        .await
        .map_err(AppError::from)
}

/// Pasta `dolphin-emu/Sys/` instalada em `<system_dir>/`?
#[tauri::command]
pub fn dolphin_assets_installed(state: State<'_, AppState>) -> bool {
    crate::system_files::dolphin_installed(&state.system_dir)
}

/// Baixa os dados `dolphin-emu/Sys/` do buildbot oficial da libretro.
#[tauri::command]
pub async fn download_dolphin_assets(state: State<'_, AppState>) -> Result<usize, AppError> {
    crate::system_files::download_dolphin(&state.system_dir)
        .await
        .map_err(AppError::from)
}
