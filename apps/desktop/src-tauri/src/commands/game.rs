//! Carregar/descarregar jogo, frames de vídeo, decoração/bezel e janela.

use super::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "LoadedGame"))]
pub struct LoadedGame {
    base_width: u32,
    base_height: u32,
    fps: f64,
    sample_rate: f64,
    /// Proporção de exibição pedida pelo core (ex: ~1.306 pra SNES 4:3). `0`
    /// = usar `base_width/base_height`.
    aspect_ratio: f32,
}

/// `decide_later`: a pessoa já respondeu "Decidir depois" a um conflito do
/// save deste jogo, e ele abre com o save daqui mesmo que a checagem da nuvem
/// ache o conflito de novo.
#[tauri::command]
pub async fn load_game(
    app: AppHandle,
    core_id: String,
    rom_path: String,
    rom_id: Option<String>,
    decide_later: Option<bool>,
) -> Result<LoadedGame, crate::app_error::AppError> {
    use domain::core_options::CoreOptionsStore;
    let state = app.state::<AppState>();
    let session = Arc::clone(&state.session);

    if core_id == "dirksimple_libretro"
        && crate::system_files::needs_dirksimple_data(
            &state.system_dir,
            std::path::Path::new(&rom_path),
        )
    {
        crate::system_files::ensure_dirksimple(&state.system_dir)
            .await
            .map_err(|e| format!("Dados do DirkSimple: {e}"))?;
    }
    if core_id == "dolphin_libretro" && !crate::system_files::dolphin_installed(&state.system_dir) {
        crate::system_files::ensure_dolphin(&state.system_dir)
            .await
            .map_err(|e| {
                format!(
                    "Dados Sys do Dolphin ausentes ({e}). Baixe o pacote em Configurações > BIOS."
                )
            })?;
    }

    // Vídeo nativo: volta pro estado "jogando" e descarta o print do menu. A
    // subsurface fica escondida pelo `reemu-video-pump` (dono único da conexão
    // Wayland) durante todo o load — senão o último frame do jogo anterior fica
    // grudado no `wl_surface` por cima da tela de "Carregando…".
    state
        .loading_game
        .store(true, std::sync::atomic::Ordering::Relaxed);
    *state.video_menu.lock().unwrap_or_else(|p| p.into_inner()) = VideoMenu::Playing;
    *state.pause_bg.lock().unwrap_or_else(|p| p.into_inner()) = None;
    crate::live_seats::on_game_unloaded(&app).await;
    crate::live::on_game_unloaded(&app).await;
    crate::gamelog::on_game_unloaded(&app).await;
    crate::netplay::on_game_unloaded(&app);
    crate::ra::on_game_unloaded(&app);

    // Valores de opção salvos — o filho os aplica já durante o load (ele
    // pede via `GET_VARIABLE`), mandados junto no `EmuSession::load`. Cascata:
    // valores por core, com os overrides deste jogo por cima.
    let mut initial_option_values = match state.db.clone() {
        Some(pool) => {
            let repo = db::CoreOptionsRepo::new(pool.clone());
            let mut v = repo.values_for(&core_id).await.unwrap_or_default();
            if let Some(rid) = &rom_id {
                for (k, val) in repo
                    .overrides_for_rom(rid, &core_id)
                    .await
                    .unwrap_or_default()
                {
                    v.insert(k, val);
                }
                // O core identifica ROMs conhecidas pelo CRC. Para homebrews
                // de Interton, usa o sistema da biblioteca como padrão.
                if core_id == "amiarcadia_libretro"
                    && !v.contains_key("amiarcadia_machine")
                    && db::RomsRepo::new(pool)
                        .get(rid)
                        .await
                        .ok()
                        .flatten()
                        .is_some_and(|rom| rom.system_id == "vc4000")
                {
                    v.insert("amiarcadia_machine".into(), "Interton".into());
                }
            }
            v
        }
        None => Default::default(),
    };

    let pre_adjusted_options = crate::ra::prepare_core_options_for_launch(
        &app,
        &core_id,
        rom_id.as_deref(),
        &rom_path,
        &mut initial_option_values,
    )
    .await;

    // Cloud save: antes de o core abrir, o save deste jogo vem da nuvem se lá
    // estiver mais novo (no máximo 5 s; passado isso, abre com o local). Um
    // conflito achado agora (a página do jogo só vê os já guardados) para o
    // load aqui, sem core aberto: a tela de jogo pergunta e chama de novo.
    if let Some(rid) = rom_id.as_deref() {
        let gate =
            crate::sync::engine::before_launch(&app, rid, decide_later.unwrap_or(false)).await;
        if let Err(e) = gate {
            // Sem jogo abrindo: resolver o conflito pode escrever o save.
            state
                .loading_game
                .store(false, std::sync::atomic::Ordering::Relaxed);
            return Err(e);
        }
    }

    // PPSSPP: cópia do cartão de memória antes de o core abrir, se mudou
    // desde a última (um save recusado costuma ser sobrescrito por um perfil
    // novo). Uma falha aqui não impede o jogo de abrir.
    if emu_session::is_ppsspp(&core_id) {
        let save_dir = state.save_dir.clone();
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
        let started = std::time::Instant::now();
        match tauri::async_runtime::spawn_blocking(move || {
            crate::psp_save_backup::backup_if_changed(&save_dir, &stamp)
        })
        .await
        {
            Ok(Ok(Some(dir))) => log::info!(
                "PSP: cartão de memória copiado para {} em {:?}",
                dir.display(),
                started.elapsed()
            ),
            Ok(Ok(None)) => {}
            Ok(Err(e)) => log::warn!("PSP: cópia do cartão de memória falhou: {e}"),
            Err(e) => log::warn!("PSP: cópia do cartão de memória falhou: {e}"),
        }
    }

    // O load é bloqueante (spawna o processo filho + espera o `Loaded`);
    // tira da thread async.
    let av = {
        let core_id = core_id.clone();
        let rom_path = rom_path.clone();
        let joined = tauri::async_runtime::spawn_blocking(move || {
            session.load(&core_id, &rom_path, initial_option_values)
        })
        .await;
        match joined {
            Ok(Ok(av)) => av,
            Ok(Err(e)) => {
                state
                    .loading_game
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                return Err(e.into());
            }
            Err(e) => {
                state
                    .loading_game
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                return Err(e.to_string().into());
            }
        }
    };

    // Persiste o schema que o core declarou (repopula todo load). Antes,
    // garante a linha em `installed_cores` — `core_options_schema.core_id` tem
    // FK pra ela, e a descoberta de cores (varredura de disco) não registra
    // nada sozinha.
    if let Some(pool) = state.db.clone() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let cores = db::InstalledCoresRepo::new(pool.clone());
        if matches!(cores.get(&core_id).await, Ok(None)) {
            let version = emu_session::discover_cores(&state.cores_dir)
                .into_iter()
                .find(|c| c.core_id == core_id)
                .map(|c| c.library_version)
                .unwrap_or_default();
            if let Err(e) = cores
                .register(&domain::core_loader::InstalledCore {
                    core_id: core_id.clone(),
                    version,
                    installed_at: now,
                    render_requirements: None,
                })
                .await
            {
                log::warn!("registrando core em installed_cores: {e}");
            }
        }

        let (schema, _) = state.session.core_options();
        if let Err(e) = db::CoreOptionsRepo::new(pool)
            .replace_schema(&core_id, &schema)
            .await
        {
            log::warn!("salvando schema de core options: {e}");
        }
    }

    // "Continuar jogando" — marca a hora do load.
    if let (Some(pool), Some(rid)) = (state.db.clone(), rom_id.as_deref()) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let _ = db::RomsRepo::new(pool).mark_played(rid, now).await;
    }

    // RetroAchievements: liga o cliente na memória do core. Em modo Hardcore,
    // cheats, rewind, opções proibidas e carregamento de save states ficam bloqueados.
    let hardcore_ra = crate::ra::on_game_launched(
        &app,
        Some(&core_id),
        rom_id.as_deref(),
        &rom_path,
        pre_adjusted_options,
    )
    .await;

    // Cheats deste jogo (doc 17): em Hardcore manda lista vazia (`reset`).
    super::cheats::apply_cheats(&state, hardcore_ra, rom_id.as_deref()).await;

    // Rewind em tempo real (doc 17, fase 3): configurado conforme sistema/core e Hardcore.
    super::apply_rewind_for_session(&app, hardcore_ra, rom_id.as_deref(), &core_id).await;

    // Run-Ahead especulativo (0..=2 quadros em cores de software; desligado em Hardcore).
    super::apply_run_ahead_for_session(&app, hardcore_ra).await;

    // Proporção da imagem (rom → sistema → todos, ou a do core).
    apply_resolved_aspect(&state, rom_id.as_deref()).await;
    // Shader atribuído (rom → sistema → default, ou `plain`); depois a
    // decoração — pulada se o shader já desenha a própria moldura.
    let shader_has_bezel = apply_resolved_shader(&state, rom_id.as_deref()).await;
    apply_resolved_decoration(&state, rom_id.as_deref(), shader_has_bezel).await;

    let display_aspect = {
        let guard = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
        guard.as_ref().map_or(av.geometry.aspect_ratio, |fp| {
            fp.decoration_aspect()
                .unwrap_or_else(|| fp.effective_aspect(av.geometry.aspect_ratio))
        })
    };

    // Guarda o `rom_id` (do DB) pro QuickSave/QuickLoad; `None` se o jogo veio
    // de fora da biblioteca.
    let launched_rom = rom_id.clone();
    *state.current_rom.lock().unwrap_or_else(|p| p.into_inner()) = rom_id;
    crate::netplay::clear_ephemeral_rom(&app);
    crate::gamelog::on_game_launched(&app, launched_rom.as_deref()).await;
    persist_core_set_options(&state).await;
    // Load concluído: o pump pode voltar a apresentar a subsurface (agora com
    // frames do jogo NOVO — `latest_frame` foi zerado no `Command::Load`).
    state
        .loading_game
        .store(false, std::sync::atomic::Ordering::Relaxed);
    Ok(LoadedGame {
        base_width: av.geometry.base_width,
        base_height: av.geometry.base_height,
        fps: av.timing.fps,
        sample_rate: av.timing.sample_rate,
        aspect_ratio: display_aspect,
    })
}

/// Metadados do convite para abrir o jogo temporário do convidado no netplay.
pub(crate) struct EphemeralNetplayGameMeta {
    pub game_id: Option<String>,
    pub ra_game_id: u32,
    pub game_title: String,
    pub system_id: String,
}

/// Abre a ROM temporária recebida no netplay reutilizando o processo filho que
/// já segura o link QUIC estacionado (`load_for_netplay_guest`). Nunca grava
/// na biblioteca (`RomsRepo`), nunca sincroniza Cloud Save nem grava `.srm`,
/// mantendo RetroAchievements em softcore e o check-in compartilhado.
pub(crate) async fn load_ephemeral_netplay_game(
    app: &AppHandle,
    core_id: &str,
    rom_path: &str,
    host_options: &[(String, String)],
    meta: EphemeralNetplayGameMeta,
) -> Result<LoadedGame, crate::app_error::AppError> {
    use domain::core_options::CoreOptionsStore;
    let state = app.state::<AppState>();
    let session = Arc::clone(&state.session);

    state
        .loading_game
        .store(true, std::sync::atomic::Ordering::Relaxed);
    *state.video_menu.lock().unwrap_or_else(|p| p.into_inner()) = VideoMenu::Playing;
    *state.pause_bg.lock().unwrap_or_else(|p| p.into_inner()) = None;
    crate::gamelog::on_game_unloaded(app).await;
    crate::ra::on_game_unloaded(app);

    let mut initial_option_values = match state.db.clone() {
        Some(pool) => db::CoreOptionsRepo::new(pool)
            .values_for(core_id)
            .await
            .unwrap_or_default(),
        None => Default::default(),
    };
    for (k, v) in host_options {
        initial_option_values.insert(k.clone(), v.clone());
    }

    let pre_adjusted_options = crate::ra::prepare_core_options_for_launch(
        app,
        core_id,
        None,
        rom_path,
        &mut initial_option_values,
    )
    .await;
    for (k, v) in host_options {
        initial_option_values.insert(k.clone(), v.clone());
    }

    let av = {
        let core_id_owned = core_id.to_owned();
        let rom_path_owned = rom_path.to_owned();
        let joined = tauri::async_runtime::spawn_blocking(move || {
            session.load_for_netplay_guest(&core_id_owned, &rom_path_owned, initial_option_values)
        })
        .await;
        match joined {
            Ok(Ok(av)) => av,
            Ok(Err(e)) => {
                state
                    .loading_game
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                return Err(e.into());
            }
            Err(e) => {
                state
                    .loading_game
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                return Err(e.to_string().into());
            }
        }
    };

    if let Some(pool) = state.db.clone() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let cores = db::InstalledCoresRepo::new(pool.clone());
        if matches!(cores.get(core_id).await, Ok(None)) {
            let version = emu_session::discover_cores(&state.cores_dir)
                .into_iter()
                .find(|c| c.core_id == core_id)
                .map(|c| c.library_version)
                .unwrap_or_default();
            let _ = cores
                .register(&domain::core_loader::InstalledCore {
                    core_id: core_id.to_owned(),
                    version,
                    installed_at: now,
                    render_requirements: None,
                })
                .await;
        }
        let (schema, _) = state.session.core_options();
        let _ = db::CoreOptionsRepo::new(pool)
            .replace_schema(core_id, &schema)
            .await;
    }

    let _ =
        crate::ra::on_game_launched(app, Some(core_id), None, rom_path, pre_adjusted_options).await;

    // Durante partida online, cheats e rewind ficam desligados.
    super::cheats::apply_cheats(&state, true, None).await;
    super::apply_rewind_for_session(app, true, None, core_id).await;

    if let Some(pool) = state.db.clone() {
        let aspect = db::AspectRepo::new(pool)
            .get(None, &meta.system_id)
            .await
            .map(|a| a.resolved().to_string())
            .unwrap_or_else(|_| "core".into());
        if let Some(fp) = state.gpu.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
            fp.set_aspect_mode(crate::gpu::AspectMode::parse(&aspect));
        }
    }
    let shader_has_bezel = apply_scope_shader_ex(&state, Some(&meta.system_id), None, false).await;
    apply_resolved_decoration(&state, None, shader_has_bezel).await;

    let display_aspect = {
        let guard = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
        guard.as_ref().map_or(av.geometry.aspect_ratio, |fp| {
            fp.decoration_aspect()
                .unwrap_or_else(|| fp.effective_aspect(av.geometry.aspect_ratio))
        })
    };

    *state.current_rom.lock().unwrap_or_else(|p| p.into_inner()) = None;
    let _ = state.session.take_core_set_options();
    crate::gamelog::on_ephemeral_netplay_game_launched(
        app,
        meta.game_id,
        meta.ra_game_id,
        Some(meta.game_title),
        Some(meta.system_id),
    )
    .await;
    state
        .loading_game
        .store(false, std::sync::atomic::Ordering::Relaxed);
    Ok(LoadedGame {
        base_width: av.geometry.base_width,
        base_height: av.geometry.base_height,
        fps: av.timing.fps,
        sample_rate: av.timing.sample_rate,
        aspect_ratio: display_aspect,
    })
}

/// Traduz `scope` ("default" | "system" | "rom") + alvos num
/// `(AssignmentScope, system_id, rom_id)` pros repos de shader. Pro escopo
/// `"system"` aceita `system_id` direto ou deriva de `rom_id`.
pub(super) async fn shader_scope_args(
    pool: &db::Db,
    scope: &str,
    system_id: Option<&str>,
    rom_id: Option<&str>,
) -> Result<(AssignmentScope, Option<String>, Option<String>), AppError> {
    match scope {
        "default" => Ok((AssignmentScope::Default, None, None)),
        "system" => {
            let sys = match system_id {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => {
                    let rid = rom_id.ok_or("scope 'system' precisa de system_id ou rom_id")?;
                    let s = system_of(pool, Some(rid)).await;
                    if s.is_empty() {
                        return Err("não consegui achar o sistema do jogo".into());
                    }
                    s
                }
            };
            Ok((AssignmentScope::System, Some(sys), None))
        }
        "rom" => Ok((
            AssignmentScope::Rom,
            None,
            Some(rom_id.ok_or("scope 'rom' precisa de rom_id")?.to_string()),
        )),
        other => Err(AppError::from(format!("scope desconhecido '{other}'"))),
    }
}

/// `system_id` de uma rom (ou `""` sem rom).
pub(super) async fn system_of(pool: &db::Db, rom_id: Option<&str>) -> String {
    match rom_id {
        Some(rid) => db::RomsRepo::new(pool.clone())
            .get(rid)
            .await
            .ok()
            .flatten()
            .map(|r| r.system_id)
            .unwrap_or_default(),
        None => String::new(),
    }
}

/// Resolve a proporção do jogo (cascata rom → sistema → todos) e aplica no
/// `FrameProcessor`.
pub(super) async fn apply_resolved_aspect(state: &AppState, rom_id: Option<&str>) {
    let Some(pool) = state.db.clone() else {
        return;
    };
    let system = system_of(&pool, rom_id).await;
    let aspect = db::AspectRepo::new(pool)
        .get(rom_id, &system)
        .await
        .map(|a| a.resolved().to_string())
        .unwrap_or_else(|_| "core".into());
    if let Some(fp) = state.gpu.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        fp.set_aspect_mode(crate::gpu::AspectMode::parse(&aspect));
    }
}

/// O que está atribuído em cada escopo da proporção do jogo.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "AspectInfo"))]
pub struct AspectInfo {
    #[cfg_attr(test, ts(type = "'core' | '4:3' | '16:9' | 'fill' | null"))]
    at_rom: Option<String>,
    #[cfg_attr(test, ts(type = "'core' | '4:3' | '16:9' | 'fill' | null"))]
    at_system: Option<String>,
    #[cfg_attr(test, ts(type = "'core' | '4:3' | '16:9' | 'fill' | null"))]
    at_default: Option<String>,
    system_id: String,
}

/// Proporção padrão geral e overrides por plataforma, para Configurações > Vídeo.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "AspectSettings"))]
pub struct AspectSettings {
    #[cfg_attr(test, ts(type = "'core' | '4:3' | '16:9' | 'fill' | null"))]
    pub at_default: Option<String>,
    #[cfg_attr(test, ts(type = "Record<string, 'core' | '4:3' | '16:9' | 'fill'>"))]
    pub systems: std::collections::BTreeMap<String, String>,
}

#[tauri::command]
pub async fn get_aspect_settings(state: State<'_, AppState>) -> Result<AspectSettings, AppError> {
    let repo = db::AspectRepo::new(pool(&state)?);
    let at_default = repo.get_default().await.map_err(AppError::from)?;
    let systems = repo
        .list_systems()
        .await
        .map_err(AppError::from)?
        .into_iter()
        .collect();
    Ok(AspectSettings {
        at_default,
        systems,
    })
}

#[tauri::command]
pub async fn get_aspect(
    state: State<'_, AppState>,
    rom_id: String,
) -> Result<AspectInfo, AppError> {
    let pool = pool(&state)?;
    let system_id = system_of(&pool, Some(&rom_id)).await;
    let a = db::AspectRepo::new(pool)
        .get(Some(&rom_id), &system_id)
        .await
        .map_err(AppError::from)?;
    Ok(AspectInfo {
        at_rom: a.at_rom,
        at_system: a.at_system,
        at_default: a.at_default,
        system_id,
    })
}

/// Grava a proporção no escopo (`rom`, `system` ou `default`); `aspect` `None`
/// (ou vazio) volta a herdar. Com um jogo aberto, vale na hora.
#[tauri::command]
pub async fn set_aspect(
    state: State<'_, AppState>,
    scope: String,
    rom_id: Option<String>,
    system_id: Option<String>,
    aspect: Option<String>,
) -> Result<(), AppError> {
    let aspect = aspect.as_deref().filter(|s| !s.is_empty());
    if let Some(a) = aspect {
        if !matches!(a, "core" | "4:3" | "16:9" | "fill") {
            return Err(AppError::from(format!("proporção desconhecida: {a}")));
        }
    }
    let pool = pool(&state)?;
    let target = match scope.as_str() {
        "rom" => rom_id
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AppError::from("escopo 'rom' precisa de rom_id"))?,
        "system" => match system_id {
            Some(s) if !s.is_empty() => s,
            _ => {
                let s = system_of(&pool, rom_id.as_deref()).await;
                if s.is_empty() {
                    return Err(AppError::from(
                        "escopo 'system' precisa de system_id ou rom_id",
                    ));
                }
                s
            }
        },
        "default" => String::new(),
        other => return Err(AppError::from(format!("escopo desconhecido: {other}"))),
    };
    db::AspectRepo::new(pool)
        .set(&scope, &target, aspect)
        .await
        .map_err(AppError::from)?;
    let current = state
        .current_rom
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    if current.is_some() {
        apply_resolved_aspect(&state, current.as_deref()).await;
    }
    Ok(())
}

/// Resolve o shader do jogo e aplica no `FrameProcessor`. Devolve se o preset
/// ativo desenha a própria moldura (`includes_bezel`) — pra exclusão mútua.
async fn apply_resolved_shader(state: &AppState, rom_id: Option<&str>) -> bool {
    apply_resolved_shader_ex(state, rom_id, false).await
}

/// Resolve o shader do jogo (cascata rom→sistema→default), aplica o preset e os
/// overrides de parâmetro no processador GPU. `force` recarrega o preset mesmo
/// se já for o ativo (usado ao "restaurar padrões" — o `set_preset` zera os
/// params antes dos overrides). Devolve `includes_bezel` (exclusão mútua).
pub(super) async fn apply_resolved_shader_ex(
    state: &AppState,
    rom_id: Option<&str>,
    force: bool,
) -> bool {
    apply_scope_shader_ex(state, None, rom_id, force).await
}

pub(super) async fn apply_scope_shader_ex(
    state: &AppState,
    system_id: Option<&str>,
    rom_id: Option<&str>,
    force: bool,
) -> bool {
    use domain::shader_chain::ShaderChainResolver;
    let Some(pool) = state.db.clone() else {
        return false;
    };
    let system = match system_id {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => system_of(&pool, rom_id).await,
    };
    let sc = db::ShaderChainRepo::new(pool);
    let mut active = None;
    let (target, has_bezel, overrides) = match sc.resolve(&system, rom_id).await {
        Ok(Some(a)) => {
            let origin = (a.scope, a.system_id.clone(), a.rom_id.clone());
            let (src, bezel) = sc
                .list_presets()
                .await
                .ok()
                .and_then(|ps| ps.into_iter().find(|p| p.id == a.preset_id))
                .map(|p| (p.source_path, p.includes_bezel))
                .unwrap_or_else(|| ("plain".into(), false));
            active = Some(crate::shader_failure::ActiveShader {
                source: src.clone(),
                scope: origin.0,
                system_id: origin.1,
                rom_id: origin.2,
            });
            (src, bezel, a.parameter_overrides)
        }
        _ => ("plain".into(), false, Default::default()),
    };
    *state
        .active_shader
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = active;
    use crate::shader_failure::{report, FailureKind};
    let mut guard = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(fp) = guard.as_mut() {
        let hang = crate::gpu::shader_issue(&target) == Some(crate::gpu::ShaderIssue::GpuHang);
        if hang {
            let _ = fp.set_preset("plain");
            report(
                &target,
                FailureKind::KnownGpuHang,
                "o preset trava a GPU (lista de problemas conhecidos do ReEmu)".into(),
            );
            return false;
        }
        if force || fp.preset_source() != target {
            if let Err(e) = fp.set_preset(&target) {
                log::warn!("shader do jogo: {e}");
                let _ = fp.set_preset("plain");
                report(&target, FailureKind::Build, e);
                return false;
            }
            for (k, v) in &overrides {
                if let Ok(val) = v.parse::<f32>() {
                    fp.set_shader_param(k, val);
                }
            }
        } else {
            let defaults: Vec<(String, f32)> = fp
                .shader_param_meta()
                .iter()
                .map(|m| (m.name.clone(), m.default))
                .collect();
            for (name, def) in defaults {
                let val = overrides
                    .get(&name)
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(def);
                fp.set_shader_param(&name, val);
            }
        }
    }
    has_bezel
}

/// Resolve a decoração do jogo (`DecorationRepo`) e aplica no `FrameProcessor`.
/// Pulada quando `shader_has_bezel` (exclusão mútua Mega Bezel × decoração).
async fn apply_resolved_decoration(state: &AppState, rom_id: Option<&str>, shader_has_bezel: bool) {
    // Override de teste: REEMU_BEZEL=/caminho/bezel.png
    let want = if let Some(p) = std::env::var_os("REEMU_BEZEL") {
        let path = std::path::PathBuf::from(p);
        crate::decoration::decode_png(&path)
            .inspect_err(|e| log::warn!("REEMU_BEZEL: {e}"))
            .ok()
            .map(|(rgba, w, h)| {
                let vp = deco_viewport(&path, &rgba, w, h);
                log::info!("decoração: REEMU_BEZEL {} ({w}x{h})", path.display());
                (rgba, w, h, vp)
            })
    } else if shader_has_bezel {
        log::info!("decoração: pulada (shader ativo já desenha moldura)");
        None
    } else {
        resolve_decoration(state, rom_id).await
    };
    if want.is_none() {
        log::info!("decoração: nenhuma pra este jogo");
    }
    let mut guard = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(fp) = guard.as_mut() {
        fp.set_decoration(want);
    } else {
        log::warn!("decoração: sem GPU");
    }
}

async fn resolve_decoration(
    state: &AppState,
    rom_id: Option<&str>,
) -> Option<(Vec<u8>, u32, u32, Option<crate::gpu::DecoViewport>)> {
    use domain::decoration::DecorationResolver;
    let pool = state.db.clone()?;
    let system = system_of(&pool, rom_id).await;
    let a = match db::DecorationRepo::new(pool).resolve(&system, rom_id).await {
        Ok(Some(a)) => a,
        Ok(None) => {
            log::info!("decoração: sem atribuição (sistema '{system}', rom {rom_id:?})");
            return None;
        }
        Err(e) => {
            log::warn!("decoração: erro ao resolver: {e}");
            return None;
        }
    };
    log::info!("decoração: atribuição {:?} → {}", a.scope, a.asset_path);
    let path = std::path::Path::new(&a.asset_path);
    let (rgba, w, h) = crate::decoration::decode_png(path)
        .inspect_err(|e| log::warn!("decoração {}: {e}", a.asset_path))
        .ok()?;
    let vp = deco_viewport(path, &rgba, w, h);
    log::info!("decoração: {} ({w}x{h})", a.asset_path);
    Some((rgba, w, h, vp))
}

/// Retângulo do jogo dentro da moldura: usa o `custom_viewport_*` do `.cfg`
/// irmão se houver; senão descobre pela janela transparente da própria arte
/// (The Bezel Project não põe viewport nos `.cfg` dos packs "games"). Loga qual
/// fonte venceu — sem nenhuma das duas, o compositor centraliza com a AR do
/// core (só serve pra 4:3 de altura cheia).
fn deco_viewport(
    path: &std::path::Path,
    rgba: &[u8],
    w: u32,
    h: u32,
) -> Option<crate::gpu::DecoViewport> {
    if let Some(v) = library_scan::viewport_for_image(path) {
        log::info!(
            "decoração: viewport do .cfg ({},{} {}×{})",
            v.x,
            v.y,
            v.w,
            v.h
        );
        return Some(crate::gpu::DecoViewport {
            x: v.x as f32,
            y: v.y as f32,
            w: v.w as f32,
            h: v.h as f32,
        });
    }
    match crate::decoration::transparent_bbox(rgba, w, h) {
        Some(v) => {
            log::info!(
                "decoração: viewport pela transparência ({},{} {}×{})",
                v.x,
                v.y,
                v.w,
                v.h
            );
            Some(v)
        }
        None => {
            log::info!("decoração: sem viewport (fallback: centralizado, AR do core)");
            None
        }
    }
}

#[tauri::command]
pub async fn import_decoration_pack(
    state: State<'_, AppState>,
    path: String,
) -> Result<usize, AppError> {
    let pool = pool(&state)?;
    crate::decoration::import_pack(&pool, std::path::Path::new(&path))
        .await
        .map_err(AppError::from)
}

/// Remove todas as decorações (packs + atribuições) e tira a moldura ativa.
#[tauri::command]
pub async fn clear_decorations(state: State<'_, AppState>) -> Result<(), AppError> {
    use domain::decoration::DecorationStore;
    if let Some(pool) = state.db.clone() {
        db::DecorationRepo::new(pool)
            .clear_all()
            .await
            .map_err(AppError::from)?;
    }
    let mut guard = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(fp) = guard.as_mut() {
        fp.set_decoration(None);
    }
    Ok(())
}

/// Catálogo de bezels do The Bezel Project + quais já estão baixados.
#[tauri::command]
pub fn bezel_catalog(state: State<'_, AppState>) -> Vec<crate::bezel_pack::CatalogItem> {
    crate::bezel_pack::catalog(&state.decorations_dir)
}

/// Sistemas com molduras baixadas que têm versão nova no The Bezel Project
/// (consulta o GitHub no máximo a cada 6 h; `force` consulta agora).
#[tauri::command]
pub async fn bezel_updates(
    state: State<'_, AppState>,
    force: Option<bool>,
) -> Result<Vec<String>, AppError> {
    let dir = state.decorations_dir.clone();
    Ok(crate::bezel_pack::updates(&dir, force.unwrap_or(false)).await)
}

/// Baixa o pack de bezels de `system_id` (The Bezel Project) e re-importa a
/// árvore. Devolve o total de atribuições gravadas.
#[tauri::command]
pub async fn download_bezel_pack(
    state: State<'_, AppState>,
    system_id: String,
    on_progress: tauri::ipc::Channel<crate::bezel_pack::DownloadProgress>,
) -> Result<usize, AppError> {
    let pool = pool(&state)?;
    let dir = state.decorations_dir.clone();
    crate::bezel_pack::download(&dir, &pool, &system_id, on_progress)
        .await
        .map_err(AppError::from)
}

#[tauri::command]
pub async fn unload_game(app: AppHandle) -> Result<(), AppError> {
    super::stop_rewinding_if_active(&app);
    let state = app.state::<AppState>();
    let session = Arc::clone(&state.session);
    // A ROM que fecha: a passada do cloud save depois do unload é dela.
    let rom_id = state
        .current_rom
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take();
    *state.video_menu.lock().unwrap_or_else(|p| p.into_inner()) = VideoMenu::Playing;
    *state.pause_bg.lock().unwrap_or_else(|p| p.into_inner()) = None;
    crate::live_seats::on_game_unloaded(&app).await;
    crate::live::on_game_unloaded(&app).await;
    crate::gamelog::on_game_unloaded(&app).await;
    crate::netplay::on_game_unloaded(&app);
    crate::ra::on_game_unloaded(&app);
    // A subsurface é escondida pelo `reemu-video-pump` assim que a sessão fica
    // `Idle` (que `Command::Unload` marca antes do teardown bloqueante). Tocar
    // na conexão Wayland fora da thread do pump corrompe o `wl_display`
    // (o driver Vulkan da NVIDIA também escreve nela no present) → app fecha.
    let _ = state.session.take_latest_frame();
    let r = tauri::async_runtime::spawn_blocking(move || session.unload())
        .await
        .map_err(AppError::from)?
        .map_err(AppError::from);
    crate::netplay::clear_ephemeral_rom(&app);
    persist_core_set_options(&state).await;
    // O save está em disco: sobe em segundo plano, sem segurar a volta ao menu.
    if let (Ok(()), Some(rid)) = (&r, rom_id) {
        crate::sync::engine::after_unload(&app, rid);
    }
    r
}

/// Grava como opção do core (escopo do core, todos os jogos) o que o core
/// trocou sozinho via `RETRO_ENVIRONMENT_SET_VARIABLE`. É assim que o
/// PPSSPP fixa o MAC sorteado na 1ª vez (`ppsspp_change_mac_address01..12`):
/// o RetroArch guarda essas trocas nas opções do core. Sem guardar, cada
/// sessão sorteava um MAC novo e jogos que amarram o save ao console (o
/// Tekken Dark Resurrection) diziam "Game data is corrupted".
async fn persist_core_set_options(state: &AppState) {
    use domain::core_options::CoreOptionsStore;
    let changes = state.session.take_core_set_options();
    let Some(pool) = state.db.clone() else {
        return;
    };
    let repo = db::CoreOptionsRepo::new(pool);
    for (core, key, value) in changes {
        if let Err(e) = repo.set_scoped_value(&core, None, &key, Some(&value)).await {
            log::warn!("guardando a opção '{key}' que o core {core} trocou: {e}");
        } else {
            log::info!("opção '{key}' = '{value}' do core {core} guardada");
        }
    }
}

/// `true` quando o vídeo do jogo sai numa surface nativa atrás da webview
/// (subsurface anexada — padrão no Wayland) — a `PlayScreen` fica
/// transparente e não roda o loop do canvas.
#[tauri::command]
pub fn native_video_active(state: State<'_, AppState>) -> bool {
    state
        .video
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_some()
}

/// Protótipo `REEMU_WIN_OVERLAY` (Windows): o jogo fica atrás da webview
/// transparente — o menu de pausa é desenhado por cima do jogo ao vivo, sem o
/// print de fundo (`pause_background`).
#[tauri::command]
pub fn native_video_overlay(state: State<'_, AppState>) -> bool {
    state
        .video
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .is_some_and(|vs| vs.overlay())
}

/// Tamanho do cabeçalho do `poll_frame`: `[w u32][h u32][deco_gen u32]
/// [retângulo do jogo na moldura: cx, cy, meia_l, meia_a em f32 NDC]
/// [proporção de exibição f32]`, tudo LE. `deco_gen == 0` = sem moldura (o
/// retângulo não vale). A proporção vem de cada quadro — muda quando o core
/// pede `SET_GEOMETRY` em runtime.
const FRAME_HEADER: usize = 32;

fn frame_header(w: u32, h: u32, aspect: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAME_HEADER + w as usize * h as usize * 4);
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for v in [0.0f32, 0.0, 1.0, 1.0, aspect] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Frame mais recente do core como RGBA8, com o cabeçalho de
/// `FRAME_HEADER` bytes na frente. Corpo vazio = sem frame novo. A
/// `PlayScreen` consome num loop e pinta no canvas. Com moldura, o quadro é
/// SÓ o jogo: a moldura vem uma vez por `decoration_image` e o WebView
/// empilha as duas (ver `FrameProcessor::split_decoration`).
/// Modo canvas: a webview informa o tamanho, em pixels físicos, da área onde
/// desenha o jogo — o viewport dos shaders (ver `set_canvas_viewport`).
#[tauri::command]
pub fn set_video_viewport(state: State<'_, AppState>, width: u32, height: u32) {
    if let Some(fp) = state.gpu.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        fp.set_canvas_viewport(width, height);
    }
}

#[tauri::command]
pub fn poll_frame(state: State<'_, AppState>) -> tauri::ipc::Response {
    use domain::frame_source::{rotate_rgba, to_rgba8, to_rgba8_slice, FrameOrigin};
    // Slots do interop de quadros anteriores (Windows, B5) voltam ao core.
    super::flush_interop_slots(&state);
    let Some(frame) = state.session.take_latest_frame() else {
        return tauri::ipc::Response::new(Vec::new());
    };
    crate::live::offer_frame(&frame);
    let rot = frame.metadata.rotation_degrees;

    // Caminho GPU (etapa 04 — shader chain). A rotação (`SET_ROTATION`) já é
    // aplicada dentro da chain (antes da moldura). Cai no CPU em qualquer falha.
    {
        let mut gpu = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(fp) = gpu.as_mut() {
            if let Some(packed) = fp.process_packed_split(&frame) {
                drop(gpu);
                // a GPU já copiou o quadro: o buffer volta pro pool da sessão
                state.session.recycle_frame(frame);
                super::flush_interop_slots(&state);
                let w = u32::from_le_bytes(packed[0..4].try_into().unwrap_or_default());
                let h = u32::from_le_bytes(packed[4..8].try_into().unwrap_or_default());
                cache_thumb_frame(&state, w, h, &packed[FRAME_HEADER..]);
                return tauri::ipc::Response::new(packed);
            }
        }
    }

    let FrameOrigin::SoftwareRawBuffer {
        ref data,
        pitch,
        format,
    } = frame.origin
    else {
        return tauri::ipc::Response::new(Vec::new());
    };
    let (w, h) = (frame.metadata.native_width, frame.metadata.native_height);
    let aspect = frame.metadata.aspect_ratio;
    if !matches!(rot, 90 | 180 | 270) {
        // Sem rotação (quase sempre): converte direto no `Vec` da resposta,
        // depois do cabeçalho — sem o RGBA intermediário nem a cópia do
        // `pack_frame`.
        let n = w as usize * h as usize * 4;
        let mut out = frame_header(w, h, aspect);
        out.resize(FRAME_HEADER + n, 0);
        to_rgba8_slice(&mut out[FRAME_HEADER..], data, w, h, pitch, format);
        state.session.recycle_frame(frame);
        cache_thumb_frame(&state, w, h, &out[FRAME_HEADER..]);
        return tauri::ipc::Response::new(out);
    }
    let rgba = to_rgba8(data, w, h, pitch, format);
    state.session.recycle_frame(frame);
    let (rgba, w, h) = rotate_rgba(rgba, w, h, rot);
    cache_thumb_frame(&state, w, h, &rgba);
    let mut out = frame_header(w, h, aspect);
    out.extend_from_slice(&rgba);
    tauri::ipc::Response::new(out)
}

/// Imagem da moldura ativa pro modo canvas: `[deco_gen u32][w u32][h u32]`
/// + RGBA8. Corpo vazio = sem moldura. Buscada quando o `deco_gen` do
/// `poll_frame` muda — não a cada quadro.
#[tauri::command]
pub fn decoration_image(state: State<'_, AppState>) -> tauri::ipc::Response {
    let gpu = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
    let Some((gen, rgba, w, h)) = gpu.as_ref().and_then(|fp| fp.decoration_image()) else {
        return tauri::ipc::Response::new(Vec::new());
    };
    let mut out = Vec::with_capacity(12 + rgba.len());
    out.extend_from_slice(&gen.to_le_bytes());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(rgba);
    tauri::ipc::Response::new(out)
}

/// Guarda uma cópia do frame pra thumbnail do save state — no máximo 1×/500ms
/// (o clone de um frame grande custa; a frescura do thumb não precisa de 60fps).
fn cache_thumb_frame(state: &AppState, w: u32, h: u32, rgba: &[u8]) {
    if crate::remote_play::should_sample_video_frame() {
        crate::remote_play::push_video_frame(w, h, rgba.to_vec());
    }
    if crate::gamelog::should_sample_video_frame() {
        crate::gamelog::push_video_frame(w, h, rgba.to_vec());
    }
    let mut slot = state.last_frame.lock().unwrap_or_else(|p| p.into_inner());
    let stale = slot
        .as_ref()
        .map_or(true, |c| c.at.elapsed().as_millis() >= 500);
    if stale {
        *slot = Some(CachedFrame {
            w,
            h,
            rgba: rgba.to_vec(),
            at: std::time::Instant::now(),
        });
    }
}

/// PNG do frame que estava na tela quando o menu de pausa abriu (vídeo nativo).
/// A `PlayScreen` usa de fundo do menu. Corpo vazio se não há.
#[tauri::command]
pub fn pause_background(state: State<'_, AppState>) -> tauri::ipc::Response {
    let bg = state.pause_bg.lock().unwrap_or_else(|p| p.into_inner());
    let png = bg
        .as_ref()
        .and_then(|(w, h, rgba)| thumbnail_png(*w, *h, rgba, 960));
    tauri::ipc::Response::new(png.unwrap_or_default())
}

/// Fecha o app explicitamente. Marca `explicit_exit` para não ser interceptado
/// por `close_to_tray`; o flush final da save RAM acontece em `ExitRequested`.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    crate::system::mark_explicit_exit(&app);
    app.exit(0);
}

enum PowerAction {
    Shutdown,
    Restart,
}

fn system_power_command(action: PowerAction) -> Result<std::process::Command, AppError> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

        let system_root = std::env::var_os("SystemRoot").ok_or("SystemRoot ausente")?;
        let executable = std::path::PathBuf::from(system_root).join("System32/shutdown.exe");
        let mut command = std::process::Command::new(executable);
        let mode = match action {
            PowerAction::Shutdown => "/s",
            PowerAction::Restart => "/r",
        };
        // Um timeout positivo faz o Windows forçar o fechamento dos aplicativos.
        command
            .args([mode, "/t", "0"])
            .creation_flags(CREATE_NO_WINDOW);
        Ok(command)
    }
    #[cfg(target_os = "linux")]
    {
        let mut command = std::process::Command::new("systemctl");
        command.arg(match action {
            PowerAction::Shutdown => "poweroff",
            PowerAction::Restart => "reboot",
        });
        Ok(command)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = action;
        Err("Ação de energia indisponível neste sistema".into())
    }
}

async fn request_system_power(app: AppHandle, action: PowerAction) -> Result<(), AppError> {
    let mut command = system_power_command(action)?;
    // O encerramento pelo sistema pode pular o ExitRequested do Tauri.
    // Descarrega um jogo ativo antes do pedido para gravar a save RAM.
    if app.state::<AppState>().session.state() != SessionState::Idle {
        unload_game(app).await?;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let output = command.output()?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let details = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        let program = command.get_program().to_string_lossy();
        let status = output.status;
        let message = if details.is_empty() {
            format!("{program} ({status})")
        } else {
            format!("{program} ({status}): {details}")
        };
        Err(message.into())
    })
    .await?
}

#[tauri::command]
pub async fn shutdown_system(app: AppHandle) -> Result<(), AppError> {
    request_system_power(app, PowerAction::Shutdown).await
}

#[tauri::command]
pub async fn restart_system(app: AppHandle) -> Result<(), AppError> {
    request_system_power(app, PowerAction::Restart).await
}

#[cfg(all(test, target_os = "windows"))]
#[test]
fn windows_power_commands_use_system_shutdown_without_force() {
    for (action, mode) in [(PowerAction::Shutdown, "/s"), (PowerAction::Restart, "/r")] {
        let command = system_power_command(action).unwrap();
        let executable = std::path::Path::new(command.get_program());
        assert!(executable.ends_with("System32/shutdown.exe") && executable.is_file());
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, [mode, "/t", "0"]);
    }
}

#[tauri::command]
pub fn is_fullscreen(window: tauri::WebviewWindow) -> bool {
    window.is_fullscreen().unwrap_or(false)
}

#[tauri::command]
pub fn set_fullscreen(window: tauri::WebviewWindow, value: bool) -> Result<(), AppError> {
    window.set_fullscreen(value).map_err(AppError::from)
}

#[tauri::command]
pub fn session_state(state: State<'_, AppState>) -> &'static str {
    match state.session.state() {
        SessionState::Idle => "Idle",
        SessionState::Running => "Running",
        SessionState::Paused => "Paused",
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "DiskControlState"))]
pub struct DiskControlStateDto {
    pub ejected: bool,
    pub num_images: u32,
    pub current_index: Option<u32>,
    pub labels: Vec<String>,
}

impl From<domain::core_loader::DiskControlState> for DiskControlStateDto {
    fn from(s: domain::core_loader::DiskControlState) -> Self {
        Self {
            ejected: s.ejected,
            num_images: s.num_images,
            current_index: s.current_index,
            labels: s.labels,
        }
    }
}

#[tauri::command]
pub async fn get_disk_state(
    state: State<'_, AppState>,
) -> Result<Option<DiskControlStateDto>, AppError> {
    let session = Arc::clone(&state.session);
    let res = tauri::async_runtime::spawn_blocking(move || session.disk_state())
        .await
        .map_err(AppError::from)?;
    Ok(res.map(Into::into))
}

#[tauri::command]
pub async fn switch_disk(
    state: State<'_, AppState>,
    index: u32,
) -> Result<DiskControlStateDto, AppError> {
    let session = Arc::clone(&state.session);
    let res = tauri::async_runtime::spawn_blocking(move || session.switch_disk(index))
        .await
        .map_err(AppError::from)?
        .map_err(AppError::from)?;
    Ok(res.into())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "ControllerTypeChoice"))]
pub struct ControllerTypeChoiceDto {
    pub id: u32,
    pub label: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "ControllerPortState"))]
pub struct ControllerPortStateDto {
    pub port: u32,
    pub current_id: u32,
    pub choices: Vec<ControllerTypeChoiceDto>,
}

impl From<domain::core_loader::ControllerPortState> for ControllerPortStateDto {
    fn from(p: domain::core_loader::ControllerPortState) -> Self {
        Self {
            port: p.port,
            current_id: p.current_id,
            choices: p
                .choices
                .into_iter()
                .map(|c| ControllerTypeChoiceDto {
                    id: c.id,
                    label: c.label,
                })
                .collect(),
        }
    }
}

#[tauri::command]
pub async fn get_controller_ports(
    state: State<'_, AppState>,
) -> Result<Vec<ControllerPortStateDto>, AppError> {
    let session = Arc::clone(&state.session);
    let ports = tauri::async_runtime::spawn_blocking(move || session.controller_ports())
        .await
        .map_err(AppError::from)?;
    Ok(ports.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn set_controller_port_device(
    state: State<'_, AppState>,
    port: u32,
    device_id: u32,
) -> Result<bool, AppError> {
    let session = Arc::clone(&state.session);
    tauri::async_runtime::spawn_blocking(move || {
        session.set_controller_port_device(port, device_id)
    })
    .await
    .map_err(AppError::from)
}
