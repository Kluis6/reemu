mod alvanista;
mod app_error;
mod appearance;
pub mod background;
mod bezel_pack;
mod bios;
mod bundled_shaders;
mod catalog;
mod collection;
mod commands;
mod covers;
mod credentials;
mod decoration;
mod deep_link;
mod external_games;
mod gamelog;
mod gas;
mod gpu;

/// Quadros do jogo novo apresentados antes de a janela de vídeo reaparecer.
/// No Windows são 2: o present é assíncrono e o Vulkan não garante quando a
/// imagem fica visível (`vkQueuePresentKHR`). Pegar a imagem do 2º quadro
/// tende a esperar o 1º sair da fila, mas a latência de quadro do wgpu é só
/// uma sugestão ao driver ("ultimately a hint to the backend",
/// `SurfaceConfiguration::desired_maximum_frame_latency`, wgpu-types 30).
/// Garantia mesmo só com `VK_KHR_present_wait`, que o wgpu não expõe.
/// **Não verificado:** a validar no Windows. No Linux, a subsurface do
/// Wayland troca o buffer no commit: 1 basta.
const SHOW_AFTER_PRESENTS: u32 = if cfg!(target_os = "windows") { 2 } else { 1 };
mod live;
mod live_seats;
mod netplay;
mod netplay_dev;
mod parties;
mod pc_saves;
mod perf;
mod play_clock;
mod pointer;
pub mod presence;
mod profile;
mod psp_save_backup;
mod ra;
mod radar;
mod realtime;
mod remote_play;
mod retroarch;
mod shader_failure;
mod shader_pack;
mod social;
mod sync;
mod system;
mod system_files;
mod updates;
mod video;
mod voice;

pub mod save_state;

use commands::AppState;
use domain::audio::AudioConfigRepository as _;
use domain::video::VideoConfigRepository as _;
use tauri::{Emitter, Manager};

/// Flag por env var com um default: ligada, salvo `KEY=0|false|off|no`.
fn env_flag(key: &str, default: bool) -> bool {
    match std::env::var(key) {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => default,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cli_args: Vec<String> = std::env::args().collect();
    let early_dir = deep_link::early_data_dir();
    let primary_guard = match deep_link::claim_or_forward(&early_dir, &cli_args) {
        deep_link::InstanceClaim::Primary(guard) => guard,
        deep_link::InstanceClaim::ForwardedToRunning => return,
    };
    deep_link::register_url_scheme_best_effort();

    // Pânico em qualquer thread vai pro log com o nome dela, além do stderr
    // de sempre. Sem isso, a thread do vídeo morria (ex.: erro do wgpu
    // tratado como fatal, ver `gpu::install_gpu_error_handler`) e o log só
    // dizia "Handling wgpu errors as fatal by default", sem a causa.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        log::error!(
            "pânico na thread '{}': {info}",
            thread.name().unwrap_or("?")
        );
        default_hook(info);
    }));

    let app = ra::register(covers::register(tauri::Builder::default()))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .manage(deep_link::DeepLinkState::new(primary_guard))
        .manage(live::notice::NoticeState::default())
        .manage(updates::UpdateState::default())
        .manage(ra::RaState::default())
        .manage(gas::GasState::default())
        .manage(presence::ActivityCoordinator::new())
        .manage(background::BackgroundRuntime::new())
        .manage(radar::RadarState::default())
        .setup(|app| {
            shader_failure::init(app.handle().clone());
            gpu::set_shader_failure_hook(|source, error| {
                shader_failure::report(source, shader_failure::FailureKind::Gpu, error)
            });
            gpu::set_wide_bezel_hook(shader_failure::report_wide_bezel);
            // Também na versão instalada: é o log que entra no diagnóstico.
            {
                app.handle().plugin(
                    // Padrão do plugin: 40 KB e só o arquivo atual
                    // (`KeepOne`) — com `REEMU_PERF` (1 linha/s) um teste
                    // de 30 s apagava o anterior. 5 MB e os 5 últimos.
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .max_file_size(5_000_000)
                        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5))
                        .build(),
                )?;
            }
            let base = data_dir(app.handle());
            log::info!("dados: {}", base.display());
            enter_core_cwd(&base);
            // Configurações › Sistema: lido antes do restante do setup. A janela
            // aplica tela cheia ou bandeja inicial logo após `AppState` nascer,
            // ainda antes da surface nativa de vídeo.
            let system_prefs = system::init(app.handle(), &base);
            let db = open_db(&base);
            let audio_config = db
                .as_ref()
                .and_then(|pool| {
                    tauri::async_runtime::block_on(db::AudioConfigRepo::new(pool.clone()).get())
                        .ok()
                })
                .unwrap_or_default();
            let video_config = db
                .as_ref()
                .and_then(|pool| {
                    tauri::async_runtime::block_on(db::VideoConfigRepo::new(pool.clone()).get())
                        .ok()
                })
                .unwrap_or_default();
            if let Some(pool) = db.as_ref() {
                tauri::async_runtime::block_on(gamelog::seed_default_hotkeys_once(&base, pool));
                let sys_state = app.state::<system::SystemState>();
                tauri::async_runtime::block_on(system::seed_rewind_hotkey_once(&sys_state, pool));
            }
            let hotkeys = db
                .as_ref()
                .and_then(|pool| {
                    tauri::async_runtime::block_on(commands::load_system_hotkeys(pool)).ok()
                })
                .unwrap_or_default();
            app.manage(std::sync::Arc::new(gamelog::GamelogState::new(
                base.clone(),
            )));
            // Notificações e chat do Alvanista: preferências dos avisos num
            // arquivo da pasta de dados; o stream sobe no `refresh_on_start`.
            app.manage(std::sync::Arc::new(realtime::RealtimeState::new(
                base.clone(),
            )));
            if let Some(pool) = db.as_ref() {
                tauri::async_runtime::block_on(commands::load_controller_mappings(pool));
                tauri::async_runtime::block_on(commands::seed_builtin_shader_presets(pool));
            }
            // Controles: o SDL (Windows) exige o `SDL_Init` na thread
            // principal — o `setup` roda nela; o `AppState::new` liga a
            // thread que lê os controles.
            input_desktop::pad_source::init_on_main_thread(system_prefs.controller_driver());
            // "Entrar com Alvanista": um cliente e um armazenamento para todos os
            // comandos (sem SQLite não há onde guardar a sessão: ficam sem estado).
            if let Some(pool) = db.clone() {
                credentials::log_keyring_service();
                let keyring: alvanista::store::SharedSecrets =
                    std::sync::Arc::new(credentials::OsKeyring);
                let store = alvanista::store::Store::new(pool.clone(), keyring.clone());
                app.manage(alvanista::Alvanista::new(alvanista::client::Client::new(
                    store,
                )));
                // A transmissão ao vivo alcança a conta pelo estado, então vem depois dela.
                live::commands::install(app.handle());
                // O cloud save: a máquina vira um aparelho da conta. O token do
                // aparelho vai para o mesmo chaveiro, em outra conta.
                let sync_service = std::sync::Arc::new(sync::SyncService::new(
                    sync::api::SavesApi::new(alvanista::config::base_urls().1),
                    sync::device::DeviceStore::new(pool, keyring),
                ));
                // Desconectar revoga o aparelho; a conta que acaba no site o esquece.
                let alva_state = app.state::<alvanista::Alvanista>();
                alva_state.attach_sync(sync_service.clone());
                alva_state
                    .attach_presence(app.state::<presence::ActivityCoordinator>().inner().clone());
                app.manage(sync_service);
            }
            let sync_pool = db.clone();
            app.manage(AppState::new(base.clone(), db, audio_config, hotkeys));
            background::install_app_bridge(
                app.handle(),
                app.state::<background::BackgroundRuntime>().inner(),
            );
            presence::install_session_probe(app.handle());
            system::apply_startup_window_mode(app.handle(), &system_prefs);
            presence::sync_from_main_window(app.handle());
            ra::install_session_bridge(app.handle());
            let sync_service = app
                .try_state::<std::sync::Arc<sync::SyncService>>()
                .map(|s| s.inner().clone());
            if let (Some(pool), Some(sync_service)) = (sync_pool, sync_service) {
                // As passadas dos game saves: sabem pelo `AppState` se um jogo
                // está aberto e usam as mesmas pastas da sessão.
                let dirs = {
                    let state = app.state::<AppState>();
                    sync::engine::Dirs {
                        data: base.clone(),
                        saves: state.save_dir.clone(),
                        system: state.system_dir.clone(),
                        shaders: state.shaders_dir.clone(),
                        decorations: state.decorations_dir.clone(),
                        cores: state.cores_dir.clone(),
                    }
                };
                let covers_dir = app.state::<AppState>().covers_dir.clone();
                catalog::install(app.handle(), pool.clone(), covers_dir);
                sync::engine::install(app.handle(), sync_service, pool, dirs);
                // Renova o espelho do perfil em segundo plano e depois roda a
                // primeira passada do sync. Sem sessão não lê o chaveiro nem
                // acessa a rede.
                alvanista::refresh_on_start(app.handle());
            }
            remote_play::init(app.handle(), &base);
            netplay_dev::init(app.handle());
            netplay::init(app.handle());
            parties::init(app.handle());
            live_seats::init(app.handle(), base.clone());
            voice::init(app.handle(), base.clone());
            external_games::init(app.handle(), base.clone());
            pc_saves::init(app.handle(), base.clone());
            retroarch::init(app.handle(), base.clone());
            app.state::<deep_link::DeepLinkState>()
                .attach_app(app.handle().clone());

            // Contexto GPU pro processamento de frame (etapa 04 — shader chain).
            // Headless: sem surface, não conflita com o GTK. Se não houver
            // adapter, o `poll_frame` segue no caminho CPU.
            match gpu::FrameProcessor::new() {
                Some(mut fp) => {
                    let state = app.state::<AppState>();
                    fp.set_integer_scaling(video_config.integer_scaling);
                    fp.set_hdr(commands::hdr_settings(&video_config));
                    fp.set_vsync(video_config.vsync);
                    // Etapa 12 B3b: publica os handles do `VkDevice` do
                    // compositor na sessão. Com `REEMU_HW=vulkan`, um core que
                    // negocia Vulkan passa a rodar in-process no mesmo device.
                    if let Some(dev) = fp.vulkan_shared_device() {
                        state.session.attach_vulkan_device(dev);
                    }
                    // Interop GL: o filho aloca o dma_buf só com os
                    // modificadores que este device importa.
                    #[cfg(target_os = "linux")]
                    {
                        let mods = fp.dmabuf_import_modifiers();
                        log::info!(
                            "interop dma_buf: {} modificador(es) aceitos pelo Vulkan",
                            mods.len()
                        );
                        state.session.set_dmabuf_modifiers(mods);
                    }
                    // Interop GL → Vulkan no Windows (B1): o filho compara com
                    // o contexto WGL dele e registra se seria possível.
                    #[cfg(windows)]
                    {
                        let id = fp.vk_interop_id();
                        log::info!(
                            "interop GL→Vulkan: Vulkan do app {}",
                            match &id {
                                Some(v) => format!(
                                    "com external_memory_win32={} external_semaphore_win32={}",
                                    v.external_memory_win32, v.external_semaphore_win32
                                ),
                                None => "indisponível".into(),
                            }
                        );
                        state.session.set_vk_interop(id);
                        // B2: com o interop pedido, o app aloca o anel quando
                        // o filho pedir.
                        if gpu::win_interop::requested() {
                            let handle = app.handle().clone();
                            state.session.set_interop_provider(std::sync::Arc::new(
                                move |w, h, pid, vulkan| {
                                    let st = handle.state::<AppState>();
                                    let mut gpu = st.gpu.lock().unwrap_or_else(|p| p.into_inner());
                                    let fp = gpu.as_mut().ok_or("sem GPU")?;
                                    fp.install_interop_ring(w, h, pid, vulkan)
                                },
                            ));
                            // Cópia zero de um core Direct3D 11.
                            let handle = app.handle().clone();
                            state
                                .session
                                .set_d3d11_interop_provider(std::sync::Arc::new(
                                    move |share, pid| {
                                        let st = handle.state::<AppState>();
                                        let mut gpu =
                                            st.gpu.lock().unwrap_or_else(|p| p.into_inner());
                                        let fp = gpu.as_mut().ok_or("sem GPU")?;
                                        fp.install_d3d11_ring(&share, pid)
                                    },
                                ));
                        }
                    }
                    state.gpu.lock().unwrap().replace(fp);
                }
                None => log::warn!("sem GPU wgpu — frame do core vai cru pro canvas"),
            }

            // Ponte de input gamepad → frontend numa thread própria. O event
            // loop do Tauri fica em `Wait` quando a webview está ociosa (sem
            // animação), então `MainEventsCleared` NÃO tiquetaqueia no launcher
            // — era por isso que o controle não navegava os menus (só durante
            // o jogo, quando o `poll_frame` do canvas acorda o loop). Esta
            // thread roda sempre, ~60Hz.
            spawn_input_bridge(app.handle().clone());
            play_clock::spawn(app.handle().clone());

            // Surface nativa de vídeo — padrão no Linux/Wayland (wl_subsurface
            // `place_above`) e no Windows (janela filha acima do WebView2), ver
            // `video.rs`. `REEMU_NATIVE_VIDEO=0` volta pro `<canvas>` na
            // webview. Sem Wayland, `VideoSurface::spawn` devolve `None` e o
            // canvas assume sozinho. No macOS o padrão segue o canvas (sem
            // implementação de esconder/mostrar pro menu de pausa).
            if env_flag(
                "REEMU_NATIVE_VIDEO",
                cfg!(any(target_os = "linux", target_os = "windows")),
            ) {
                let win_size = app
                    .handle()
                    .get_webview_window("main")
                    .and_then(|w| w.inner_size().ok())
                    .unwrap_or_default();
                match video::VideoSurface::spawn(app.handle()) {
                    Some((vs, h)) => {
                        let state = app.state::<AppState>();
                        let mut gpu = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
                        // SAFETY: `vs` (subsurface + conn) vive no AppState pelo
                        // resto do app, mantendo os handles válidos.
                        let attached = match gpu.as_mut() {
                            Some(fp) => unsafe {
                                fp.attach_surface(
                                    h.display,
                                    h.window,
                                    win_size.width,
                                    win_size.height,
                                )
                            },
                            None => false,
                        };
                        drop(gpu);
                        if attached {
                            state
                                .video
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .replace(vs);
                            // Aplica a geometria UMA vez agora — o `Resized` não
                            // dispara na carga inicial, então sem isto a
                            // subsurface fica no tamanho/posição do spawn (a
                            // janela ainda podia estar assentando) e o jogo sai
                            // torto. O pump reconfigura no 1º tick.
                            *state
                                .pending_surface_geom
                                .lock()
                                .unwrap_or_else(|p| p.into_inner()) =
                                Some(current_surface_geom(app.handle()));
                            spawn_video_pump(app.handle().clone());
                            log::info!("vídeo nativo ativo");
                            // SAFETY: os ponteiros wl vivem enquanto o `vs` no
                            // AppState viver (resto do app). Só o pump usa isto
                            // (única thread dona da conexão Wayland).
                            *state.vk_reattach.lock().unwrap_or_else(|p| p.into_inner()) = Some((
                                unsafe { gpu::SendHandles::new(h.display, h.window) },
                                win_size.width,
                                win_size.height,
                            ));
                        } else {
                            log::warn!("attach_surface falhou — segue no canvas");
                        }
                    }
                    None => log::warn!("surface de vídeo indisponível — modo canvas"),
                }
            }

            // Negociador Vulkan §Beetle (D2/D3): com `REEMU_HW=vulkan`, um core
            // que EXIGE criar o `VkDevice` (Beetle PSX HW) chama isto — recria o
            // `FrameProcessor` no device do core, reanexa a surface, e devolve
            // os handles pra `emu-session` montar a ponte de frame.
            {
                let app_h = app.handle().clone();
                let negotiator: domain::core_loader::VulkanDeviceNegotiator =
                    std::sync::Arc::new(move |neg| {
                        // Roda numa thread do `emu-session` — NÃO pode tocar
                        // Wayland/wgpu-surface. Só constrói o FP e deixa em
                        // `pending_gpu`; o video pump faz a troca.
                        log::info!("§Beetle: negociador Vulkan chamado pelo core");
                        let (fp, shared) =
                            match unsafe { gpu::FrameProcessor::from_core_negotiation(neg) } {
                                Ok(v) => v,
                                Err(e) => {
                                    log::error!("§Beetle: from_core_negotiation FALHOU: {e}");
                                    return Err(e);
                                }
                            };
                        *app_h
                            .state::<AppState>()
                            .pending_gpu
                            .lock()
                            .unwrap_or_else(|p| p.into_inner()) = Some(fp);
                        log::info!("§Beetle: FrameProcessor reconstruído no device do core");
                        Ok(shared)
                    });
                app.state::<AppState>()
                    .session
                    .attach_vulkan_negotiator(negotiator);
            }

            #[cfg(feature = "dev-autoload")]
            dev_autoload(&app.state::<AppState>().session);
            live::dev::spawn_if_requested(app.handle());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            live::commands::live_state,
            live::commands::live_start,
            live::commands::live_end,
            live::commands::live_open_page,
            live::notice::live_set_notice_labels,
            alvanista::alvanista_connect,
            alvanista::alvanista_status,
            alvanista::alvanista_cached_status,
            alvanista::alvanista_disconnect,
            alvanista::alvanista_cancel,
            alvanista::alvanista_open_profile,
            alvanista::alvanista_open_site,
            alvanista::home::alvanista_home_highlights,
            alvanista::home::alvanista_set_home_highlights_enabled,
            alvanista::home::alvanista_open_home_item,
            alvanista::home::alvanista_open_home_section,
            presence::alvanista_set_ui_active,
            catalog::catalog_status,
            catalog::catalog_set_enabled,
            catalog::catalog_run_now,
            catalog::catalog_search,
            catalog::catalog_pick,
            collection::alvanista_collection_status,
            collection::alvanista_collection_update,
            collection::alvanista_collection_sync_library,
            alvanista::alvanista_open_user,
            alvanista::alvanista_open_game,
            social::alvanista_friends,
            social::alvanista_profile_checkins,
            social::alvanista_contact_checkins,
            social::alvanista_contact_profile,
            social::alvanista_achievements,
            social::alvanista_game_achievements,
            social::alvanista_rankings_enabled,
            social::alvanista_set_rankings_enabled,
            social::alvanista_rankings,
            social::alvanista_game_rankings,
            sync::sync_status,
            sync::sync_set_enabled,
            sync::sync_set_label,
            sync::sync_set_paused,
            sync::sync_set_saves_enabled,
            sync::sync_set_states_enabled,
            sync::sync_set_games_inventory_enabled,
            sync::sync_upload_old_states,
            sync::sync_machines,
            sync::sync_now,
            sync::sync_open_backups,
            sync::sync_conflicts,
            sync::sync_resolve,
            sync::sync_versions,
            sync::sync_restore,
            sync::sync_save_status,
            sync::sync_states_for,
            sync::sync_download_state,
            sync::sync_state_thumbnail,
            sync::sync_state_notes,
            sync::sync_settings_upload,
            sync::sync_settings_sent,
            sync::sync_settings_preview,
            sync::sync_settings_copy,
            sync::sync_settings_undo_info,
            sync::sync_settings_undo,
            sync::sync_settings_undo_forget,
            ra::ra_status,
            ra::ra_login,
            ra::ra_logout,
            ra::ra_set_preferences,
            ra::ra_game_achievements,
            ra::ra_game_leaderboard_entries,
            gamelog::gamelog_state,
            gamelog::gamelog_set_prefs,
            gamelog::gamelog_usage,
            gamelog::gamelog_list_items,
            gamelog::gamelog_create_note,
            gamelog::gamelog_upload_file,
            gamelog::gamelog_patch_item,
            gamelog::gamelog_delete_item,
            gamelog::gamelog_attach_to_session,
            gamelog::gamelog_capture_screenshot,
            gamelog::gamelog_start_audio_note,
            gamelog::gamelog_stop_audio_note,
            gamelog::gamelog_cancel_audio_note,
            gamelog::gamelog_start_video_recording,
            gamelog::gamelog_stop_video_recording,
            gamelog::gamelog_open_captures_dir,
            gamelog::gamelog_open_session_post,
            gamelog::gamelog_list_local_screenshots,
            gamelog::gamelog_read_local_screenshot,
            gamelog::gamelog_upload_local_screenshots,
            commands::js_log,
            commands::current_focus,
            commands::toggle_focus,
            commands::load_game,
            commands::unload_game,
            commands::get_disk_state,
            commands::switch_disk,
            commands::get_controller_ports,
            commands::set_controller_port_device,
            commands::poll_frame,
            commands::set_video_viewport,
            commands::native_video_active,
            commands::native_video_overlay,
            commands::pause_background,
            commands::session_state,
            commands::get_audio_config,
            commands::update_audio_config,
            commands::get_video_config,
            commands::update_video_config,
            commands::video_hdr_status,
            commands::video_vsync_status,
            commands::list_installed_cores,
            commands::get_core_options,
            commands::set_core_option,
            commands::reset_core_options,
            commands::get_shader_info,
            commands::get_shader_assignments,
            commands::set_shader,
            commands::get_rom_shader,
            commands::list_slangp_dir,
            commands::shader_pack_status,
            commands::download_shader_pack,
            commands::get_shader_params,
            commands::set_shader_param,
            commands::reset_shader_params,
            commands::list_shader_user_presets,
            commands::save_shader_user_preset,
            commands::update_shader_user_preset,
            commands::rename_shader_user_preset,
            commands::duplicate_shader_user_preset,
            commands::delete_shader_user_preset,
            commands::export_shader_user_preset,
            commands::import_shader_user_preset,
            commands::import_decoration_pack,
            commands::clear_decorations,
            commands::bezel_catalog,
            commands::bezel_updates,
            commands::shader_pack_update,
            commands::download_bezel_pack,
            profile::get_profile,
            profile::read_profile_avatar,
            profile::set_profile,
            profile::set_profile_avatar_file,
            appearance::read_wallpaper,
            appearance::set_wallpaper_file,
            appearance::set_wallpaper_preset,
            appearance::get_wallpaper_preset,
            appearance::clear_wallpaper,
            appearance::get_theme_selection,
            appearance::set_theme_selection,
            commands::is_fullscreen,
            commands::set_fullscreen,
            commands::quit_app,
            commands::decoration_image,
            updates::update_check,
            updates::update_install,
            background::background_status,
            radar::alvanista_radar_feed,
            radar::alvanista_radar_community_episodes,
            radar::alvanista_radar_resolve_media,
            radar::alvanista_radar_mark_seen,
            radar::alvanista_radar_save_progress,
            radar::alvanista_radar_track_events,
            radar::alvanista_radar_report_listen,
            radar::alvanista_radar_open_external,
            radar::podcast_set_playback_state,
            remote_play::remote_play_status,
            remote_play::remote_play_update_config,
            remote_play::remote_play_generate_pin,
            remote_play::remote_play_revoke_client,
            remote_play::remote_play_set_gamepad_port,
            remote_play::remote_play_scan_chromecasts,
            remote_play::remote_play_cast_to,
            remote_play::remote_play_stop_cast,
            netplay_dev::netplay_dev_host,
            netplay_dev::netplay_dev_join,
            netplay_dev::netplay_dev_start,
            netplay_dev::netplay_dev_state,
            netplay_dev::netplay_dev_leave,
            netplay::netplay_invite,
            netplay::netplay_cancel,
            netplay::netplay_accept,
            netplay::netplay_decline,
            netplay::netplay_leave,
            netplay::netplay_set_input_delay,
            netplay::netplay_swap_sides,
            netplay::netplay_state,
            netplay::netplay_core_verified,
            parties::party_list,
            parties::party_board,
            parties::party_create,
            parties::party_get,
            parties::party_reschedule,
            parties::party_cancel,
            parties::party_accept_invite,
            parties::party_decline_invite,
            parties::party_join,
            parties::party_leave,
            parties::party_accept_request,
            parties::party_decline_request,
            parties::party_set_rom,
            parties::party_arm_launch,
            parties::party_open_post,
            realtime::alvanista_realtime_state,
            realtime::alvanista_set_realtime_prefs,
            realtime::alvanista_realtime_reconnect,
            realtime::alvanista_realtime_set_language,
            realtime::alvanista_notifications_list,
            realtime::alvanista_notification_mark_read,
            realtime::alvanista_notifications_mark_all_read,
            realtime::alvanista_open_notification_url,
            realtime::alvanista_chat_conversations,
            realtime::alvanista_chat_thread,
            realtime::alvanista_chat_send,
            realtime::alvanista_chat_mark_read,
            realtime::alvanista_chat_delete_message,
            realtime::alvanista_chat_typing,
            realtime::alvanista_chat_upload_image,
            realtime::alvanista_stage_chat_image,
            realtime::alvanista_open_chat_image,
            system::get_system_settings,
            commands::get_hardware_info,
            commands::shader_preview_source,
            commands::render_shader_preview,
            system::set_autostart,
            system::set_start_fullscreen,
            system::set_minimize_to_tray,
            system::set_close_to_tray,
            system::set_start_in_tray,
            system::enter_tray,
            system::get_rewind_settings,
            system::set_rewind_settings,
            system::get_netplay_settings,
            system::set_netplay_settings,
            system::get_run_ahead_settings,
            system::set_run_ahead_settings,
            system::get_controller_driver,
            system::set_controller_driver,
            system::set_tray_labels,
            commands::shutdown_system,
            commands::restart_system,
            commands::list_core_catalog,
            commands::download_core,
            commands::remove_core,
            commands::check_core_updates,
            commands::restore_previous_core,
            commands::list_bios_status,
            commands::scan_bios_folder,
            commands::import_bios_file,
            commands::remove_bios_file,
            commands::ppsspp_assets_installed,
            commands::download_ppsspp_assets,
            commands::dolphin_assets_installed,
            commands::download_dolphin_assets,
            commands::browse_dir,
            commands::export_diagnostics,
            commands::list_roms,
            commands::remove_rom,
            commands::set_rom_favorite,
            commands::set_rom_metadata,
            commands::list_rom_sources,
            commands::remove_rom_source,
            commands::remove_rom_system,
            commands::list_system_cores,
            commands::rom_play_time,
            commands::set_system_core,
            commands::clear_library,
            commands::scan_library,
            commands::rescan_library,
            commands::get_metadata_config,
            commands::set_metadata_config,
            commands::get_rom_metadata,
            commands::list_pending_matches,
            commands::review_pending_match,
            commands::read_game_artwork,
            commands::resolve_pending_match,
            commands::resolve_pending_matches_bulk,
            commands::metadata_scan_progress,
            commands::cancel_metadata_scan,
            commands::start_metadata_scan,
            commands::rescrape_rom,
            commands::save_state,
            commands::list_save_states,
            commands::list_recent_save_states,
            commands::get_aspect_settings,
            commands::get_aspect,
            commands::set_aspect,
            commands::list_cheats,
            commands::add_cheat,
            commands::update_cheat,
            commands::delete_cheat,
            commands::import_cheats_cht,
            commands::download_libretro_cheats,
            commands::load_save_state,
            commands::delete_save_state,
            commands::read_save_thumbnail,
            commands::input_key,
            commands::start_binding_capture,
            commands::cancel_binding_capture,
            commands::save_binding,
            commands::list_keyboard_bindings,
            commands::set_keyboard_binding,
            commands::reset_keyboard_bindings,
            commands::list_system_hotkeys,
            commands::clear_system_hotkey,
            commands::list_controller_mappings,
            commands::clear_controller_mapping,
            commands::list_gamepads,
            commands::set_device_port,
            commands::clear_device_port,
            commands::list_device_ports,
            deep_link::deep_link_take_pending,
            live_seats::live_seats_host_state,
            live_seats::live_seats_show_request_notice,
            live_seats::live_seats_accept,
            live_seats::live_seats_decline,
            live_seats::live_seats_block,
            live_seats::live_seats_remove,
            live_seats::live_seats_restore_control,
            live_seats::live_seats_set_requests_open,
            live_seats::live_seats_restore_backup,
            live_seats::live_seat_guest_state,
            live_seats::live_seat_guest_preview,
            live_seats::live_seat_guest_start,
            live_seats::live_seat_guest_whep_start,
            live_seats::live_seat_guest_whep_stop,
            live_seats::live_seat_guest_leave,
            voice::voice_state,
            voice::voice_call_start,
            voice::voice_call_accept,
            voice::voice_call_decline,
            voice::voice_call_hangup,
            voice::voice_set_mic,
            voice::voice_can_call,
            voice::voice_prefs_get,
            voice::voice_prefs_set,
            voice::voice_report,
            voice::voice_devices,
            voice::voice_set_devices,
            external_games::external_games_state,
            external_games::external_games_set_prefs,
            external_games::external_games_launch,
            external_games::external_games_rescan,
            external_games::external_games_add_game_dir,
            external_games::external_games_remove_game_dir,
            external_games::external_games_add_custom,
            external_games::external_games_remove_custom,
            external_games::external_games_set_link,
            external_games::external_games_set_ignored,
            external_games::external_games_set_screenshot_prefs,
            external_games::external_games_add_screenshot_dir,
            external_games::external_games_remove_screenshot_dir,
            external_games::external_games_upload_screenshot,
            external_games::external_games_search_catalog,
            pc_saves::pc_saves_status,
            pc_saves::pc_saves_start,
            pc_saves::pc_saves_stop,
            pc_saves::pc_saves_list,
            pc_saves::pc_saves_rescan,
            pc_saves::pc_saves_sync_now,
            pc_saves::pc_saves_set_enabled,
            pc_saves::pc_saves_set_include_config,
            pc_saves::pc_saves_resolve_conflict,
            pc_saves::pc_saves_restore,
            pc_saves::pc_saves_search_manifest,
            pc_saves::pc_saves_pick_manifest,
            pc_saves::pc_saves_snapshots,
            retroarch::retroarch_status,
            retroarch::retroarch_pick_config,
            retroarch::retroarch_apply_reemu_token,
            retroarch::retroarch_pair_with_code,
        ])
        .build(tauri::generate_context!())
        .expect("erro ao construir o app Tauri");

    app.run(|app_handle, event| match event {
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Resized(size),
            ..
        } if label == "main" => {
            // Configurações › Sistema: minimizada vai pra bandeja.
            system::on_main_resized(app_handle);
            // Só REGISTRA a geometria — quem aplica (mexe na conexão Wayland +
            // no swapchain wgpu) é o `reemu-video-pump`, dono único disso.
            let state = app_handle.state::<AppState>();
            if state
                .video
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .is_some()
            {
                let (ox, oy) = csd_offset(app_handle);
                *state
                    .pending_surface_geom
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) =
                    Some((ox, oy, size.width.max(1), size.height.max(1)));
            }
            presence::sync_from_main_window(app_handle);
        }
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Focused(focused),
            ..
        } if label == "main" => {
            presence::on_main_window_focused(app_handle, focused);
        }
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } if label == "main" => {
            system::on_main_close_requested(app_handle, &api);
        }
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } if label == "main" => {
            presence::on_main_window_destroyed(app_handle);
        }
        // Fechamento (X da janela, Alt+F4, `quit_app`): descarrega o jogo antes
        // de sair pra fazer o flush final da save RAM `.srm`. Sem isso só o
        // flush periódico (10s) protegia. Idempotente se já não há jogo.
        tauri::RunEvent::ExitRequested { .. } => {
            tauri::async_runtime::block_on(async {
                // A transmissão primeiro, com teto: o app não espera mais que isto por ela.
                if tokio::time::timeout(
                    std::time::Duration::from_secs(2),
                    crate::live::on_app_exit(app_handle),
                )
                .await
                .is_err()
                {
                    log::warn!(target: "live", "o encerramento da transmissão passou de 2 s ao fechar o app");
                }
                pc_saves::on_app_exit(app_handle).await;
                external_games::on_app_exit(app_handle).await;
                gamelog::on_game_unloaded(app_handle).await;
                presence::on_app_exit(app_handle).await;
            });
            let _ = app_handle.state::<AppState>().session.unload();
        }
        _ => {}
    });
}

/// Thread dedicada que apresenta o frame do core na surface nativa (~60Hz).
/// Necessária porque, sem o `<canvas>` fazendo `poll_frame`, o event loop do
/// Tauri fica ocioso e `MainEventsCleared` não tiquetaqueia. `render_to_surface`
/// só toca wgpu (`Send`/`Sync`), então roda fora da thread principal.
/// Deslocamento do CSD (borda/título): `(0,0)` em fullscreen e no caso comum do
/// Wayland (não expõe posição global), a espessura da decoração em janela X11.
fn csd_offset(app: &tauri::AppHandle) -> (i32, i32) {
    // Windows: a janela filha do vídeo já é posicionada em coordenadas de
    // cliente do pai — a origem da área de conteúdo, sem borda a descontar.
    if cfg!(target_os = "windows") {
        return (0, 0);
    }
    app.get_webview_window("main")
        .and_then(|w| {
            let i = w.inner_position().ok()?;
            let o = w.outer_position().ok()?;
            Some(((i.x - o.x).max(0), (i.y - o.y).max(0)))
        })
        .unwrap_or((0, 0))
}

/// Geometria `(x, y, w, h)` que a subsurface de vídeo deve ter agora: tamanho =
/// área de conteúdo da janela, posição = deslocamento do CSD. Usado na carga
/// inicial e na troca de `FrameProcessor` (§Beetle) — o `Resized` usa o tamanho
/// que vem no evento.
fn current_surface_geom(app: &tauri::AppHandle) -> (i32, i32, u32, u32) {
    let size = app
        .get_webview_window("main")
        .and_then(|w| w.inner_size().ok())
        .unwrap_or_default();
    let (ox, oy) = csd_offset(app);
    (ox, oy, size.width.max(1), size.height.max(1))
}

fn spawn_video_pump(app: tauri::AppHandle) {
    std::thread::Builder::new()
        .name("reemu-video-pump".into())
        .spawn(move || {
            // A subsurface está escondida agora? (só o pump apresenta/esconde,
            // então este bool acompanha o estado real.)
            let mut hidden = true;
            // Quadros do jogo novo apresentados com a janela ainda escondida
            // (Windows: ver `SHOW_AFTER_PRESENTS`).
            let mut presents_while_hidden: u32 = 0;
            // A janela guarda um quadro de jogo (apresentado e ainda não
            // limpo de preto). O menu (`Opening(0)`) esconde sem limpar; sem
            // isto, sair pelo menu e abrir outro jogo pulava a limpeza e o
            // quadro do anterior podia aparecer (2026-12-04).
            let mut surface_dirty = false;
            // Toque na tela pelo mouse (`pointer.rs`): o último estado mandado.
            #[cfg(windows)]
            let mut pointer_pump = pointer::PointerPump::default();
            let mut diag = perf::enabled()
                .then(|| perf::PumpDiag::new(app.state::<AppState>().session.frame_seq()));
            // Último envio do período do monitor ao core-host (tarefa A4).
            let mut last_period_report: Option<std::time::Instant> = None;
            let video_gate = app
                .try_state::<background::BackgroundRuntime>()
                .map(|bg| bg.video_pump_gate());
            loop {
                if let Some(gate) = video_gate.as_ref() {
                    if !gate.is_open() {
                        if !hidden {
                            let state = app.state::<AppState>();
                            if let Some(vs) = state
                                .video
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .as_ref()
                            {
                                vs.set_hidden(true);
                            }
                            hidden = true;
                            presents_while_hidden = 0;
                        }
                        let _ = gate.wait_until_open();
                        continue;
                    }
                }
                let state = app.state::<AppState>();
                if let Some(d) = diag.as_mut() {
                    d.tick();
                }
                {
                    let vg = state.video.lock().unwrap_or_else(|p| p.into_inner());
                    if vg.is_none() {
                        break; // surface removida — encerra a thread
                    }
                }

                // Geometria pendente do último `Resized` (registrada pela thread
                // principal; aplicada AQUI porque só o pump toca Wayland + wgpu).
                if let Some((x, y, w, h)) = state
                    .pending_surface_geom
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .take()
                {
                    if let Some(vs) = state
                        .video
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                    {
                        vs.reconfigure(x, y, w, h);
                    }
                    if let Some(fp) = state.gpu.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
                        fp.resize_surface(w, h);
                    }
                }

                // Etapa 12 §Beetle: um core criou o `VkDevice` ele mesmo e o
                // negociador deixou um `FrameProcessor` novo em `pending_gpu`.
                // A troca (drop do antigo + `attach_surface` do novo) só pode
                // rodar AQUI — o pump é a única thread dona da conexão Wayland.
                // Antes do `step_vk_local` pra o 1º frame Vulkan já pegar o FP
                // do device certo.
                if let Some(mut new_fp) = state
                    .pending_gpu
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .take()
                {
                    let mut slot = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
                    // Preserva a config de integer scaling do FP antigo — ele
                    // nasce sempre com o padrão (`false`) em `assemble()`.
                    let prev_integer_scaling =
                        slot.as_ref().map(|f| f.integer_scaling()).unwrap_or(false);
                    new_fp.set_integer_scaling(prev_integer_scaling);
                    if let Some(h) = slot.as_ref().map(|f| f.hdr_settings()) {
                        new_fp.set_hdr(h);
                    }
                    if let Some(v) = slot.as_ref().map(|f| f.vsync()) {
                        new_fp.set_vsync(v);
                    }
                    // idem o viewport do modo canvas (o da surface nativa vem
                    // do `attach_surface` do novo FP)
                    if let Some((w, h)) = slot.as_ref().map(|f| f.viewport()) {
                        new_fp.set_canvas_viewport(w, h);
                    }
                    drop(slot.take()); // dropa o FP antigo (+ surface) nesta thread
                    if let Some((h, w, ht)) = state
                        .vk_reattach
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                    {
                        // SAFETY: os handles wl vivem enquanto o `VideoSurface`
                        // no AppState viver.
                        let ok = unsafe { new_fp.attach_surface(h.display(), h.window(), *w, *ht) };
                        if !ok {
                            log::warn!("§Beetle: reanexar surface no FP novo falhou — canvas");
                        }
                    }
                    *slot = Some(new_fp);
                    drop(slot);
                    // O FP novo nasceu com a config de surface do spawn —
                    // reconfigura pro tamanho/posição atuais no próximo tick.
                    *state
                        .pending_surface_geom
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = Some(current_surface_geom(&app));
                    log::info!("§Beetle: FrameProcessor trocado pro device do core");
                }

                // Etapa 12 B3b/D4: um core Vulkan in-process roda AQUI, nesta
                // thread — a mesma que submete o wgpu (o `retro_run` de cores
                // como o Beetle submete direto na `VkQueue` compartilhada). O
                // `step_vk_local` já faz o pacing; quando ele produz um frame,
                // NÃO dormimos no fim do loop. Sem core Vulkan local, cai pro
                // `take_latest_frame` de sempre (software/GL via `emu-session`).
                //
                // Portão da VkQueue: segurado durante `step_vk_local` + o submit
                // do wgpu (mais abaixo) — o `core_loop` pega o mesmo portão pra
                // `serialize_state`/`restore_state`. Sem core Vulkan local é
                // gratuito (sem contenção). Solto ANTES do sleep.
                let vk_gate = state.session.lock_vk_queue();
                let (frame, stepped_vk) = match state.session.step_vk_local() {
                    Some(f) => (Some(f), true),
                    None => (state.session.take_latest_frame(), false),
                };
                let idle = matches!(state.session.state(), emu_session::SessionState::Idle);
                let vm = *state.video_menu.lock().unwrap_or_else(|p| p.into_inner());

                let loading = state
                    .loading_game
                    .load(std::sync::atomic::Ordering::Relaxed);

                use commands::VideoMenu::*;
                match vm {
                    Playing => {
                        if loading || idle {
                            // Jogo descarregado, trocando de ROM ou em pleno
                            // load: esconde a subsurface pra a webview
                            // (biblioteca / "Carregando…") aparecer — sem deixar
                            // o último frame do jogo anterior grudado no
                            // `wl_surface`.
                            if !hidden || surface_dirty {
                                // Limpa de preto ANTES de esconder: no protótipo
                                // REEMU_WIN_OVERLAY (surface atrás da interface
                                // transparente) é isso que tira o jogo da tela;
                                // na janela filha do Windows, é o que ela guarda
                                // escondida. O present é assíncrono ("does not
                                // guarantee the image is visible" — Vulkan,
                                // vkQueuePresentKHR), então ao reaparecer depois
                                // do 1º present do jogo novo ela ainda podia
                                // mostrar o último quadro do anterior (visto em
                                // 2026-10-02). Agora o que pisca é preto.
                                let clear = cfg!(target_os = "windows")
                                    && state
                                        .video
                                        .lock()
                                        .unwrap_or_else(|p| p.into_inner())
                                        .is_some();
                                if clear {
                                    if let Some(fp) =
                                        state.gpu.lock().unwrap_or_else(|p| p.into_inner()).as_mut()
                                    {
                                        // Já escondida (veio do menu): o
                                        // present numa janela oculta troque o
                                        // que ela guarda não está garantido
                                        // pela especificação (vkQueuePresentKHR
                                        // não diz quando a imagem fica
                                        // visível) — não verificado.
                                        fp.clear_surface();
                                    }
                                }
                                surface_dirty = false;
                                if let Some(vs) = state
                                    .video
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .as_ref()
                                {
                                    vs.set_hidden(true);
                                }
                                hidden = true;
                                presents_while_hidden = 0;
                            }
                        } else if let Some(f) = frame.as_ref() {
                            live::offer_frame(f);
                            // Mostrar não é mais implícito no present (ver
                            // `video.rs::Subsurface::set_hidden`) — a
                            // subsurface foi mandada pra TRÁS do parent ao
                            // esconder, então precisa voltar pra FRENTE
                            // antes do frame novo aparecer, senão ele
                            // renderiza atrás da webview (invisível).
                            if hidden {
                                if let Some(vs) = state
                                    .video
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .as_ref()
                                {
                                    vs.show();
                                }
                            }
                            let mut gpu = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
                            if let Some(fp) = gpu.as_mut() {
                                let t = std::time::Instant::now();
                                fp.render_to_surface(Some(f));
                                surface_dirty = true;
                                let want_gamelog = gamelog::should_sample_video_frame();
                                let want_remote = remote_play::should_sample_video_frame();
                                // Caminho ultrarrápido sem readback de GPU para cores Software:
                                // evita copiar 1920×1080 (8 MB) da GPU e reduz ~45 ms de input lag.
                                let mut remote_sent = false;
                                if want_remote && !want_gamelog {
                                    if let domain::frame_source::FrameOrigin::SoftwareRawBuffer {
                                        ref data,
                                        pitch,
                                        format,
                                    } = f.origin
                                    {
                                        let w = f.metadata.native_width;
                                        let h = f.metadata.native_height;
                                        if w > 0 && h > 0 {
                                            let rgba = domain::frame_source::to_rgba8(
                                                data, w, h, pitch, format,
                                            );
                                            remote_play::push_video_frame_with_aspect(
                                                w,
                                                h,
                                                f.metadata.aspect_ratio,
                                                rgba,
                                            );
                                            remote_sent = true;
                                        }
                                    }
                                }
                                if want_gamelog || (want_remote && !remote_sent) {
                                    if let Some((cw, ch, rgba)) = fp.capture_surface_frame() {
                                        if want_remote && !remote_sent && want_gamelog {
                                            remote_play::push_video_frame(cw, ch, rgba.clone());
                                            gamelog::push_video_frame(cw, ch, rgba);
                                        } else if want_remote && !remote_sent {
                                            remote_play::push_video_frame(cw, ch, rgba);
                                        } else {
                                            gamelog::push_video_frame(cw, ch, rgba);
                                        }
                                    }
                                }
                                // Tarefa A4: uma vez por segundo, manda o
                                // período medido do monitor pro core-host
                                // casar o ritmo (`RateMatch`).
                                if last_period_report.map_or(true, |t| {
                                    t.elapsed() >= std::time::Duration::from_secs(1)
                                }) {
                                    if let Some(period) = fp.display_period() {
                                        state.session.report_display_period(period);
                                        last_period_report = Some(std::time::Instant::now());
                                    }
                                }
                                if let Some(d) = diag.as_mut() {
                                    d.presented(t.elapsed());
                                    if let Some((acq, pre)) = fp.take_present_timing() {
                                        d.present_split(acq, pre);
                                    }
                                }
                            }
                            // Windows: a janela filha só aparece depois de
                            // `SHOW_AFTER_PRESENTS` quadros do jogo novo. O
                            // present é assíncrono ("does not guarantee the
                            // image is visible", vkQueuePresentKHR), então
                            // mostrar logo após o 1º às vezes exibia o que a
                            // janela guardava: o último quadro do jogo
                            // anterior (2026-10-02, também com o core Vulkan).
                            presents_while_hidden += 1;
                            if hidden && presents_while_hidden >= SHOW_AFTER_PRESENTS {
                                if let Some(vs) = state
                                    .video
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .as_ref()
                                {
                                    vs.show_after_present();
                                }
                                hidden = false;
                            }
                        } else {
                            if let Some(d) = diag.as_mut() {
                                d.empty();
                            }
                            // sem quadro novo (core mandou quadro repetido):
                            // se a última apresentação falhou, reapresenta
                            if !hidden {
                                if let Some(fp) =
                                    state.gpu.lock().unwrap_or_else(|p| p.into_inner()).as_mut()
                                {
                                    fp.redraw_surface_if_pending();
                                }
                            }
                        }
                    }
                    // Protótipo REEMU_WIN_OVERLAY: o menu é desenhado por cima do
                    // jogo ao vivo — sem print de fundo e sem esconder a surface.
                    Opening(0)
                        if state
                            .video
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_ref()
                            .is_some_and(|vs| vs.overlay()) =>
                    {
                        *state.pause_bg.lock().unwrap_or_else(|p| p.into_inner()) = None;
                        *state.video_menu.lock().unwrap_or_else(|p| p.into_inner()) = MenuUp;
                    }
                    Opening(0) => {
                        let cap = state
                            .gpu
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_mut()
                            .and_then(|fp| fp.capture_surface_frame());
                        *state.pause_bg.lock().unwrap_or_else(|p| p.into_inner()) = cap;
                        if let Some(vs) = state
                            .video
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_ref()
                        {
                            vs.set_hidden(true);
                        }
                        hidden = true;
                        *state.video_menu.lock().unwrap_or_else(|p| p.into_inner()) = MenuUp;
                    }
                    Opening(n) => {
                        // mantém o último frame fresco até capturar
                        if let (Some(f), Some(fp)) = (
                            frame.as_ref(),
                            state.gpu.lock().unwrap_or_else(|p| p.into_inner()).as_mut(),
                        ) {
                            fp.render_to_surface(Some(f));
                        }
                        *state.video_menu.lock().unwrap_or_else(|p| p.into_inner()) =
                            Opening(n - 1);
                    }
                    MenuUp => {}
                    Closing(0) => {
                        *state.video_menu.lock().unwrap_or_else(|p| p.into_inner()) = Playing;
                    }
                    Closing(n) => {
                        *state.video_menu.lock().unwrap_or_else(|p| p.into_inner()) =
                            Closing(n - 1);
                    }
                }

                // Toque na tela (`RETRO_DEVICE_POINTER`): só com o jogo à
                // mostra; no menu, no load ou sem foco, solta o toque.
                #[cfg(windows)]
                {
                    let target = (matches!(vm, Playing) && !hidden && !idle && !loading)
                        .then(|| {
                            state
                                .gpu
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .as_ref()
                                .and_then(|fp| fp.pointer_target())
                        })
                        .flatten();
                    let sample = target.and_then(|(hwnd, area)| pointer::sample(hwnd, area));
                    if let Some((x, y, pressed)) = pointer_pump.update(sample) {
                        state.session.send_pointer(x, y, pressed);
                    }
                }

                drop(vk_gate); // libera a VkQueue antes de dormir
                               // Quadro já apresentado: o buffer volta pro pool da sessão
                               // (o do core Vulkan local não é da sessão).
                if let (Some(f), false) = (frame, stepped_vk) {
                    state.session.recycle_frame(f);
                }
                commands::flush_interop_slots(&state);
                if let Some(d) = diag.as_mut() {
                    d.maybe_report(state.session.frame_seq());
                }

                // O `step_vk_local` já dá o ritmo (pacing por acumulador do
                // core). Sem core Vulkan local, acorda assim que o próximo
                // frame chegar do core — um tempo fixo (eram 15 ms) fica fora
                // de fase com os 16,67 ms de um core a 60 fps e perde/repete
                // frames. O teto de 20 ms mantém menu/resize/troca de FP
                // respondendo sem jogo rodando (e com o core pausado).
                if !stepped_vk {
                    state
                        .session
                        .wait_for_frame(std::time::Duration::from_millis(20));
                }
            }
        })
        .expect("spawn reemu-video-pump");
}

/// Thread dedicada que faz a ponte gamepad→frontend (~60Hz). Independente do
/// event loop do Tauri, que fica ocioso quando a webview não anima.
fn spawn_input_bridge(app: tauri::AppHandle) {
    std::thread::Builder::new()
        .name("reemu-input-bridge".into())
        .spawn(move || {
            let input_gate = app
                .try_state::<background::BackgroundRuntime>()
                .map(|bg| bg.input_bridge_gate());
            loop {
                if let Some(gate) = input_gate.as_ref() {
                    let _ = gate.wait_until_open();
                }
                std::thread::sleep(std::time::Duration::from_millis(16));
                let state = app.state::<AppState>();

                // Botão de menu do gamepad (`Mode`) -> alterna o foco (= Escape).
                if state.session.take_menu_request() {
                    commands::toggle_and_emit(&app);
                }

                // Eventos brutos capturados em modo de binding -> frontend.
                for ev in state.session.take_captured_inputs() {
                    let _ = app.emit("raw-input-captured", &ev);
                }

                // Navegação de menu pelo gamepad -> frontend (a Gamepad API do
                // WebKitGTK não enxerga o controle). O frontend (`useMenuNav`)
                // decide o contexto: no `/play` só age com o jogo pausado, então
                // durante a partida o d-pad vai só pro RetroPad. Emitir sempre
                // evita depender do timing do `SessionState`.
                for pulse in state.session.take_nav_pulses() {
                    let _ = app.emit("menu-nav", commands::nav_pulse_name(pulse));
                }

                // Controle plugado/desligado -> toast + ícone na topbar.
                for (guid, name) in state.session.take_gamepad_connected() {
                    let _ = app.emit("gamepad-connected", commands::GamepadDto { guid, name });
                }
                for guid in state.session.take_gamepad_disconnected() {
                    let _ = app.emit("gamepad-disconnected", &guid);
                }

                // Hotkeys de sistema (teclado + gamepad).
                commands::poll_hotkeys(&app);
            }
        })
        .expect("spawn reemu-input-bridge");
}

/// Diretório único de dados do app: `REEMU_DATA_DIR` (testes/dev) ou o
/// `app_data_dir` da plataforma, com `temp_dir` como último recurso. Tudo —
/// SQLite, cores, saves, system — pendura aqui.
fn data_dir<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> std::path::PathBuf {
    let dir = std::env::var_os("REEMU_DATA_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| app.path().app_data_dir().ok())
        .unwrap_or_else(std::env::temp_dir);
    // Absoluto antes de `enter_core_cwd` trocar a pasta atual.
    let dir = deep_link::absolute_from_cwd(dir);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::warn!("criando {dir:?}: {e}");
    }
    dir
}

/// Pasta atual do processo durante a vida do app: `<dados>/cores-cwd`.
///
/// Alguns cores gravam arquivos com caminho relativo, fora das pastas que o
/// libretro entrega. O Nuance grava `FlashEEPROM.bin` (2 MiB) na pasta atual
/// ao ser descarregado, pelos destrutores estáticos, mesmo sem `retro_init`
/// (medido em 2026-12-14). O app espia as DLLs no próprio processo
/// (`discover_cores`), e o `reemu-core-host` herda a pasta atual do app: sem
/// isto o arquivo ia parar onde o app foi aberto (no `tauri dev`,
/// `apps/desktop/src-tauri`, cuja mudança reiniciava o app em ciclo; no app
/// instalado, a pasta do atalho). `std::env::set_current_dir` vale para o
/// processo inteiro (doc da std).
fn enter_core_cwd(base: &std::path::Path) {
    let dir = base.join("cores-cwd");
    let entered = std::fs::create_dir_all(&dir).and_then(|()| std::env::set_current_dir(&dir));
    match entered {
        Ok(()) => log::info!("pasta atual: {}", dir.display()),
        Err(e) => log::warn!("pasta atual {}: {e}", dir.display()),
    }
}

/// Abre o SQLite em `<base>/reemu.db` (roda as migrations). `None` se falhar
/// — o app segue, os comandos de config retornam erro.
fn open_db(base: &std::path::Path) -> Option<db::Db> {
    let url = format!("sqlite://{}", base.join("reemu.db").display());
    match tauri::async_runtime::block_on(db::connect(&url)) {
        Ok(pool) => {
            log::info!("SQLite: {url}");
            Some(pool)
        }
        Err(e) => {
            log::error!("SQLite {url}: {e}");
            None
        }
    }
}

/// Carrega `REEMU_DEV_CORE`/`REEMU_DEV_ROM` no startup — só pra testar a
/// surface de vídeo enquanto a UI de biblioteca não existe.
#[cfg(feature = "dev-autoload")]
fn dev_autoload(session: &std::sync::Arc<emu_session::EmuSession>) {
    let (Ok(core), Ok(rom)) = (
        std::env::var("REEMU_DEV_CORE"),
        std::env::var("REEMU_DEV_ROM"),
    ) else {
        log::warn!("dev-autoload: defina REEMU_DEV_CORE e REEMU_DEV_ROM");
        return;
    };
    let session = std::sync::Arc::clone(session);
    std::thread::spawn(
        move || match session.load(&core, &rom, std::collections::HashMap::new()) {
            Ok(av) => log::info!(
                "dev-autoload: core {}x{} @ {} fps",
                av.geometry.base_width,
                av.geometry.base_height,
                av.timing.fps
            ),
            Err(e) => log::error!("dev-autoload: {e}"),
        },
    );
}

#[cfg(test)]
mod window_config_tests {
    /// O `tauri.windows.conf.json` entra por JSON Merge Patch (RFC 7396,
    /// `json_patch::merge` no `tauri-utils`), que troca a lista
    /// `app.windows` inteira: ele repete a janela do `tauri.conf.json`. Aqui
    /// os dois só podem diferir no `decorations: false` do Windows, que tira
    /// a barra nativa para a barra própria do app (`WindowCaption`), e no
    /// `fullscreen: false`: no Windows a tela cheia entra no `setup`
    /// (`system::apply_startup_window_mode`), não na criação da janela.
    #[test]
    fn windows_config_only_drops_the_native_title_bar() {
        let base: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let win: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.windows.conf.json")).unwrap();
        assert_eq!(
            win.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["app"],
            "o arquivo do Windows só mexe na janela"
        );
        assert_eq!(
            win["app"].as_object().unwrap().keys().collect::<Vec<_>>(),
            ["windows"]
        );
        let mut expected = base["app"]["windows"].clone();
        expected[0]["decorations"] = serde_json::Value::Bool(false);
        expected[0]["fullscreen"] = serde_json::Value::Bool(false);
        assert_eq!(win["app"]["windows"], expected);
    }
}
