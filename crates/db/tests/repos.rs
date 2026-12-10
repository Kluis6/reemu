//! Testes de integração dos repositórios não-cascata: core options,
//! audio config (linha única), installed cores (upsert de render), roms.

mod common;

use common::mem_db;
use db::{
    AudioConfigRepo, CoreOptionsRepo, InstalledCoresRepo, MetadataRepo, ProfileRepo, RomsRepo,
    SettingsRepo, ShaderChainRepo, SystemCoreRepo,
};
use domain::audio::{AudioConfig, AudioConfigRepository};
use domain::core_loader::SystemCoreRepository;
use domain::core_loader::{
    CoreRenderRequirements, InstalledCore, InstalledCoreRepository, RenderBackend,
};
use domain::core_options::{CoreOptionDefinition, CoreOptionType, CoreOptionsStore};
use domain::library::{Rom, RomRepository};
use domain::metadata::{MatchStatus, MetadataConfig, MetadataRepository, ScrapeCandidate};
use domain::profile::{Profile, ProfileRepository};
use domain::shader_chain::{
    AssignmentScope, ShaderChainResolver, ShaderChainStore, ShaderFormat, ShaderPreset,
};

fn rom(id: &str, crc: &str, system: &str) -> Rom {
    Rom {
        id: id.into(),
        file_path: format!("/roms/{id}.zip"),
        crc32: crc.into(),
        md5: format!("md5-{id}"),
        system_id: system.into(),
        added_at: 1_700_000_000,
        last_played_at: None,
        is_favorite: false,
        user_title: None,
        ..Default::default()
    }
}

#[tokio::test]
async fn roms_crud_and_lookups() {
    let repo = RomsRepo::new(mem_db().await);
    repo.add(&rom("r1", "AABBCCDD", "nes")).await.unwrap();
    repo.add(&rom("r2", "AABBCCDD", "nes")).await.unwrap(); // mesmo CRC
    repo.add(&rom("r3", "11223344", "snes")).await.unwrap();

    assert_eq!(repo.get("r1").await.unwrap().unwrap().system_id, "nes");
    assert!(repo.get("nao-existe").await.unwrap().is_none());

    assert_eq!(repo.find_by_crc32("AABBCCDD").await.unwrap().len(), 2);
    assert_eq!(
        repo.find_by_path("/roms/r3.zip").await.unwrap().unwrap().id,
        "r3"
    );
    assert_eq!(repo.list_by_system("nes").await.unwrap().len(), 2);

    // favoritos
    assert!(!repo.get("r3").await.unwrap().unwrap().is_favorite);
    repo.set_favorite("r3", true).await.unwrap();
    assert!(repo.get("r3").await.unwrap().unwrap().is_favorite);
    repo.set_favorite("r3", false).await.unwrap();
    assert!(!repo.get("r3").await.unwrap().unwrap().is_favorite);

    repo.remove("r1").await.unwrap();
    assert_eq!(repo.find_by_crc32("AABBCCDD").await.unwrap().len(), 1);
}

#[tokio::test]
async fn find_by_md5_is_case_insensitive_and_absent_is_none() {
    let repo = RomsRepo::new(mem_db().await);
    let mut r = rom("m1", "AABBCCDD", "nes");
    r.md5 = "0123456789ABCDEF0123456789abcdef".into();
    repo.add(&r).await.unwrap();
    assert_eq!(
        repo.find_by_md5("0123456789abcdef0123456789ABCDEF")
            .await
            .unwrap()
            .map(|r| r.id),
        Some("m1".to_string())
    );
    assert!(repo
        .find_by_md5("ffffffffffffffffffffffffffffffff")
        .await
        .unwrap()
        .is_none());
}

fn preset(id: &str, builtin: bool) -> ShaderPreset {
    ShaderPreset {
        id: id.into(),
        name: id.into(),
        source_path: id.into(),
        format: ShaderFormat::Slang,
        is_builtin: builtin,
        includes_bezel: false,
    }
}

#[tokio::test]
async fn shader_chain_assignment_cascade_and_replace() {
    let db = mem_db().await;
    let roms = RomsRepo::new(db.clone());
    roms.add(&rom("r1", "AA", "snes")).await.unwrap();
    let sc = ShaderChainRepo::new(db);

    sc.upsert_preset(&preset("crt", true)).await.unwrap();
    sc.upsert_preset(&preset("lcd", true)).await.unwrap();
    assert_eq!(sc.list_presets().await.unwrap().len(), 2);

    // sem atribuição → None
    assert!(sc.resolve("snes", Some("r1")).await.unwrap().is_none());

    // default
    sc.set_assignment(AssignmentScope::Default, None, None, "crt")
        .await
        .unwrap();
    assert_eq!(
        sc.resolve("snes", Some("r1"))
            .await
            .unwrap()
            .unwrap()
            .preset_id,
        "crt"
    );

    // rom vence default
    sc.set_assignment(AssignmentScope::Rom, None, Some("r1"), "lcd")
        .await
        .unwrap();
    assert_eq!(
        sc.resolve("snes", Some("r1"))
            .await
            .unwrap()
            .unwrap()
            .preset_id,
        "lcd"
    );

    // trocar a atribuição do escopo (não duplica)
    sc.set_assignment(AssignmentScope::Default, None, None, "lcd")
        .await
        .unwrap();
    sc.set_assignment(AssignmentScope::Default, None, None, "crt")
        .await
        .unwrap();

    // limpar rom → volta pro default
    sc.clear_assignment(AssignmentScope::Rom, None, Some("r1"))
        .await
        .unwrap();
    assert_eq!(
        sc.resolve("snes", Some("r1"))
            .await
            .unwrap()
            .unwrap()
            .preset_id,
        "crt"
    );
}

#[tokio::test]
async fn shader_parameter_overrides_roundtrip() {
    let db = mem_db().await;
    RomsRepo::new(db.clone())
        .add(&rom("r1", "AA", "snes"))
        .await
        .unwrap();
    let sc = ShaderChainRepo::new(db);
    sc.upsert_preset(&preset("crt", true)).await.unwrap();

    // sem atribuição no escopo → erro claro
    assert!(sc
        .set_parameter_override(AssignmentScope::Rom, None, Some("r1"), "SCANLINE", "0.4")
        .await
        .is_err());

    sc.set_assignment(AssignmentScope::Rom, None, Some("r1"), "crt")
        .await
        .unwrap();
    sc.set_parameter_override(AssignmentScope::Rom, None, Some("r1"), "SCANLINE", "0.4")
        .await
        .unwrap();
    sc.set_parameter_override(AssignmentScope::Rom, None, Some("r1"), "SCANLINE", "0.7")
        .await
        .unwrap(); // upsert, não duplica

    let a = sc.resolve("snes", Some("r1")).await.unwrap().unwrap();
    assert_eq!(
        a.parameter_overrides.get("SCANLINE").map(String::as_str),
        Some("0.7")
    );

    sc.clear_parameter_overrides(AssignmentScope::Rom, None, Some("r1"))
        .await
        .unwrap();
    let a = sc.resolve("snes", Some("r1")).await.unwrap().unwrap();
    assert!(a.parameter_overrides.is_empty());
}

fn candidate(title: &str, exact: bool) -> ScrapeCandidate {
    ScrapeCandidate {
        provider: "screenscraper".into(),
        external_id: "123".into(),
        title: title.into(),
        description: Some("desc".into()),
        cover_url: Some("http://x/c.png".into()),
        release_date: Some("1990".into()),
        genre: Some("Platform".into()),
        exact_hash_match: exact,
        exact_filename_match: false,
        details: Default::default(),
    }
}

#[tokio::test]
async fn metadata_config_scrape_and_pending_review() {
    let db = mem_db().await;
    RomsRepo::new(db.clone())
        .add(&rom("r1", "AA", "snes"))
        .await
        .unwrap();
    RomsRepo::new(db.clone())
        .add(&rom("r2", "BB", "nes"))
        .await
        .unwrap();
    let m = MetadataRepo::new(db);

    // config singleton
    assert_eq!(m.get_config().await.unwrap().provider, "screenscraper");
    m.set_config(&MetadataConfig {
        provider: "screenscraper".into(),
        screenscraper_user: Some("u".into()),
        screenscraper_password: Some("p".into()),
        thegamesdb_api_key: Some("k".into()),
    })
    .await
    .unwrap();
    assert_eq!(
        m.get_config().await.unwrap().screenscraper_user.as_deref(),
        Some("u")
    );
    assert_eq!(
        m.get_config().await.unwrap().thegamesdb_api_key.as_deref(),
        Some("k")
    );

    // fila = as 2 ROMs sem match
    assert_eq!(m.rom_ids_without_match().await.unwrap().len(), 2);

    // hash exato → auto (metadata aplicada na hora)
    m.record_match(
        "r1",
        &candidate("Super Mario World", true),
        MatchStatus::AutoMatched,
    )
    .await
    .unwrap();
    m.upsert_metadata(&domain::metadata::GameMetadata {
        rom_id: "r1".into(),
        title: "Super Mario World".into(),
        description: Some("desc".into()),
        cover_url: None,
        release_date: Some("1990".into()),
        genre: Some("Platform".into()),
        provider_source: Some("screenscraper".into()),
        game_uuid: None,
        details: domain::metadata::GameDetails {
            developer: Some("Nintendo EAD".into()),
            publisher: Some("Nintendo".into()),
            players: Some("1-2".into()),
            rating: Some(90),
            age_rating: Some("PEGI 3".into()),
            modes: Some("1 jogador, 2 jogadores (alternado)".into()),
            screenshot_url: Some("https://x/ss.png".into()),
            ..Default::default()
        },
    })
    .await
    .unwrap();
    assert_eq!(
        m.get_metadata("r1").await.unwrap().unwrap().title,
        "Super Mario World"
    );
    // a ficha técnica vai e volta do banco
    let d = m.get_metadata("r1").await.unwrap().unwrap().details;
    assert_eq!(d.developer.as_deref(), Some("Nintendo EAD"));
    assert_eq!(d.players.as_deref(), Some("1-2"));
    assert_eq!(d.rating, Some(90));
    assert_eq!(d.age_rating.as_deref(), Some("PEGI 3"));
    assert_eq!(d.screenshot_url.as_deref(), Some("https://x/ss.png"));

    // match por nome → pending; não aplica metadata até revisão
    m.record_match(
        "r2",
        &candidate("Some NES Game", false),
        MatchStatus::PendingReview,
    )
    .await
    .unwrap();
    assert!(m.get_metadata("r2").await.unwrap().is_none());
    let pending = m.list_pending().await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].rom_id, "r2");
    assert_eq!(pending[0].candidate.title, "Some NES Game");

    // aceitar → metadata aplicada, sai da fila de pendências
    m.resolve_pending("r2", true).await.unwrap();
    assert_eq!(
        m.get_metadata("r2").await.unwrap().unwrap().title,
        "Some NES Game"
    );
    assert!(m.list_pending().await.unwrap().is_empty());

    // já não há ROM sem match
    assert!(m.rom_ids_without_match().await.unwrap().is_empty());
}

#[tokio::test]
async fn play_time_accumulates_per_rom() {
    let repo = RomsRepo::new(mem_db().await);
    repo.add(&rom("r1", "AA", "nes")).await.unwrap();
    repo.add(&rom("r2", "BB", "nes")).await.unwrap();
    assert_eq!(repo.play_time("r1").await.unwrap(), 0);
    repo.add_play_time("r1", 90).await.unwrap();
    repo.add_play_time("r1", 30).await.unwrap();
    assert_eq!(repo.play_time("r1").await.unwrap(), 120);
    assert_eq!(
        repo.play_time("r2").await.unwrap(),
        0,
        "não vaza pra outra ROM"
    );
    assert_eq!(repo.play_time("nao-existe").await.unwrap(), 0);
}

#[tokio::test]
async fn play_times_maps_every_rom() {
    let repo = RomsRepo::new(mem_db().await);
    repo.add(&rom("a", "AA", "nes")).await.unwrap();
    repo.add(&rom("b", "BB", "nes")).await.unwrap();
    repo.add_play_time("a", 90).await.unwrap();
    let m = repo.play_times().await.unwrap();
    assert_eq!(m.len(), 2);
    assert_eq!(m["a"], 90);
    assert_eq!(m["b"], 0);
}

#[tokio::test]
async fn roms_duplicate_path_is_error() {
    let repo = RomsRepo::new(mem_db().await);
    repo.add(&rom("r1", "AA", "nes")).await.unwrap();
    let mut dup = rom("r2", "BB", "nes");
    dup.file_path = "/roms/r1.zip".into();
    assert!(repo.add(&dup).await.is_err());
}

#[tokio::test]
async fn audio_config_is_single_row_get_update() {
    let repo = AudioConfigRepo::new(mem_db().await);

    // migration semeia o default
    let cfg = repo.get().await.unwrap();
    assert!(cfg.rate_control_enabled);
    assert!((cfg.rate_control_delta - 0.005).abs() < 1e-6);
    assert_eq!(cfg.output_device_id, None);

    let updated = AudioConfig {
        output_device_id: Some("alsa:card0".into()),
        output_device_name: Some("Placa X".into()),
        rate_control_enabled: false,
        rate_control_delta: 0.01,
        sample_rate_preference: Some(48_000),
    };
    repo.update(&updated).await.unwrap();

    let cfg = repo.get().await.unwrap();
    assert_eq!(cfg, updated);
}

#[tokio::test]
async fn profile_is_single_row_get_update() {
    let repo = ProfileRepo::new(mem_db().await);

    // migration semeia a linha vazia, sem onboarding
    let p = repo.get().await.unwrap();
    assert!(!p.onboarded);
    assert_eq!(p.name, "");
    assert_eq!(p.bio, None);
    assert_eq!(p.avatar, "preset:1");

    let updated = Profile {
        name: "Marco".into(),
        bio: Some("speedrunner de SMW".into()),
        avatar: "preset:3".into(),
        onboarded: true,
    };
    repo.update(&updated).await.unwrap();
    assert_eq!(repo.get().await.unwrap(), updated);

    // bio vazia volta como None
    repo.update(&Profile {
        bio: Some(String::new()),
        ..updated.clone()
    })
    .await
    .unwrap();
    assert_eq!(repo.get().await.unwrap().bio, None);
}

#[tokio::test]
async fn installed_cores_register_is_idempotent_and_render_upsert_separate() {
    let repo = InstalledCoresRepo::new(mem_db().await);

    let mut core = InstalledCore {
        core_id: "mesen".into(),
        version: "1.0".into(),
        installed_at: 100,
        render_requirements: None,
    };
    repo.register(&core).await.unwrap();

    // re-registrar (ex: update do core) não explode e atualiza a versão
    core.version = "1.1".into();
    core.installed_at = 200;
    repo.register(&core).await.unwrap();
    let got = repo.get("mesen").await.unwrap().unwrap();
    assert_eq!(got.version, "1.1");
    assert!(got.render_requirements.is_none());

    // primeiro load detecta os requisitos -> upsert só nesses campos
    let reqs = CoreRenderRequirements {
        render_backend: RenderBackend::OpenGl,
        gl_version_min: Some("3.3".into()),
        gl_profile: Some("core".into()),
        needs_depth_stencil: true,
    };
    repo.set_render_requirements("mesen", &reqs).await.unwrap();

    let got = repo.get("mesen").await.unwrap().unwrap();
    assert_eq!(got.version, "1.1"); // identidade preservada
    assert_eq!(got.render_requirements.as_ref().unwrap(), &reqs);

    // set_render_requirements em core não registrado é erro
    assert!(repo
        .set_render_requirements("fantasma", &reqs)
        .await
        .is_err());
}

#[tokio::test]
async fn installed_cores_render_backend_maps_to_lowercase_db_value() {
    let db = mem_db().await;
    let repo = InstalledCoresRepo::new(db.clone());
    repo.register(&InstalledCore {
        core_id: "flycast".into(),
        version: "2".into(),
        installed_at: 1,
        render_requirements: None,
    })
    .await
    .unwrap();
    repo.set_render_requirements(
        "flycast",
        &CoreRenderRequirements {
            render_backend: RenderBackend::Vulkan,
            gl_version_min: None,
            gl_profile: None,
            needs_depth_stencil: false,
        },
    )
    .await
    .unwrap();

    // valor cru no banco tem que bater com o CHECK ('software'|'opengl'|'vulkan')
    let raw: (String,) =
        sqlx::query_as("SELECT render_backend FROM installed_cores WHERE core_id = 'flycast'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(raw.0, "vulkan");
}

#[tokio::test]
async fn core_options_schema_replace_get_set() {
    let db = mem_db().await;
    // schema tem FK -> o core precisa existir
    let cores = InstalledCoresRepo::new(db.clone());
    cores
        .register(&InstalledCore {
            core_id: "pcsx2".into(),
            version: "1".into(),
            installed_at: 1,
            render_requirements: None,
        })
        .await
        .unwrap();

    let opts = CoreOptionsRepo::new(db.clone());
    let defs = vec![
        CoreOptionDefinition {
            option_key: "internal_res".into(),
            display_name: "Resolução interna".into(),
            option_type: CoreOptionType::Combo {
                choices: vec!["1x".into(), "2x".into(), "4x".into()],
            },
            default_value: "1x".into(),
        },
        CoreOptionDefinition {
            option_key: "widescreen".into(),
            display_name: "Widescreen".into(),
            option_type: CoreOptionType::Bool,
            default_value: "false".into(),
        },
        CoreOptionDefinition {
            option_key: "audio_latency".into(),
            display_name: "Latência de áudio".into(),
            option_type: CoreOptionType::Range {
                min: 0.0,
                max: 100.0,
                step: 5.0,
            },
            default_value: "60".into(),
        },
    ];
    opts.replace_schema("pcsx2", &defs).await.unwrap();

    let loaded = opts.schema_for("pcsx2").await.unwrap();
    assert_eq!(loaded.len(), 3);
    let combo = loaded
        .iter()
        .find(|d| d.option_key == "internal_res")
        .unwrap();
    match &combo.option_type {
        CoreOptionType::Combo { choices } => assert_eq!(choices, &["1x", "2x", "4x"]),
        other => panic!("esperava Combo, veio {other:?}"),
    }
    let range = loaded
        .iter()
        .find(|d| d.option_key == "audio_latency")
        .unwrap();
    match range.option_type {
        CoreOptionType::Range { min, max, step } => {
            assert_eq!((min, max, step), (0.0, 100.0, 5.0));
        }
        ref other => panic!("esperava Range, veio {other:?}"),
    }

    // valor default até o usuário setar
    assert!(opts
        .get_value("pcsx2", "internal_res")
        .await
        .unwrap()
        .is_none());
    opts.set_value("pcsx2", "internal_res", "4x").await.unwrap();
    opts.set_value("pcsx2", "internal_res", "2x").await.unwrap(); // upsert
    assert_eq!(
        opts.get_value("pcsx2", "internal_res")
            .await
            .unwrap()
            .as_deref(),
        Some("2x")
    );

    // values_for devolve todos os valores escolhidos do core
    opts.set_value("pcsx2", "frame_skip", "1").await.unwrap();
    let all = opts.values_for("pcsx2").await.unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all.get("internal_res").map(String::as_str), Some("2x"));
    assert_eq!(all.get("frame_skip").map(String::as_str), Some("1"));
    assert!(opts.values_for("desconhecido").await.unwrap().is_empty());

    // replace_schema substitui, não acumula
    opts.replace_schema("pcsx2", &defs[..1]).await.unwrap();
    assert_eq!(opts.schema_for("pcsx2").await.unwrap().len(), 1);
}

#[tokio::test]
async fn core_options_schema_requires_registered_core() {
    let opts = CoreOptionsRepo::new(mem_db().await);
    let res = opts
        .replace_schema(
            "core-fantasma",
            &[CoreOptionDefinition {
                option_key: "k".into(),
                display_name: "K".into(),
                option_type: CoreOptionType::Bool,
                default_value: "false".into(),
            }],
        )
        .await;
    assert!(res.is_err(), "FK deveria barrar schema de core inexistente");
}

#[tokio::test]
async fn system_core_prefs_upsert_and_clear() {
    let repo = SystemCoreRepo::new(mem_db().await);
    assert!(repo.all().await.unwrap().is_empty());
    repo.set("snes", "snes9x").await.unwrap();
    repo.set("n64", "parallel_n64").await.unwrap();
    repo.set("snes", "bsnes").await.unwrap(); // upsert
    let mut all = repo.all().await.unwrap();
    all.sort();
    assert_eq!(
        all,
        vec![
            ("n64".to_string(), "parallel_n64".to_string()),
            ("snes".to_string(), "bsnes".to_string()),
        ]
    );
    repo.clear("snes").await.unwrap();
    assert_eq!(
        repo.all().await.unwrap(),
        vec![("n64".to_string(), "parallel_n64".to_string())]
    );
}

/// Remover uma pasta da biblioteca tira só o que está nela, com `\` (Windows)
/// ou `/`, e sem confundir `roms` com `roms2` nem tratar `_` como curinga.
#[tokio::test]
async fn remove_under_dir_handles_both_separators() {
    let db = db::connect_in_memory().await.unwrap();
    let repo = db::RomsRepo::new(db);
    for (i, p) in [
        r"E:\roms\snes\a.sfc",
        r"E:\roms\b.sfc",
        r"E:\roms2\c.sfc",
        r"E:\rom_s\d.sfc",
        "/home/u/roms/e.sfc",
    ]
    .iter()
    .enumerate()
    {
        repo.add(&domain::library::Rom {
            id: i.to_string(),
            file_path: p.to_string(),
            crc32: "0".into(),
            md5: "0".into(),
            system_id: "snes".into(),
            added_at: 0,
            last_played_at: None,
            is_favorite: false,
            user_title: None,
            ..Default::default()
        })
        .await
        .unwrap();
    }
    assert_eq!(repo.remove_under_dir(r"E:\roms\").await.unwrap(), 2);
    assert_eq!(repo.remove_under_dir(r"E:\rom-s").await.unwrap(), 0);
    assert_eq!(repo.remove_under_dir("/home/u/roms").await.unwrap(), 1);
    assert_eq!(repo.list().await.unwrap().len(), 2);
}

#[tokio::test]
async fn video_config_hdr_roundtrip_and_defaults() {
    use domain::video::{VideoConfig, VideoConfigRepository};
    let repo = db::VideoConfigRepo::new(mem_db().await);
    // A migration 0016 semeia: HDR desligado, nits automáticos, realce ligado.
    assert_eq!(repo.get().await.unwrap(), VideoConfig::default());
    let cfg = VideoConfig {
        integer_scaling: true,
        hdr: true,
        hdr_paper_white_nits: 260,
        hdr_highlights: false,
        hdr_peak_nits: 1000,
        vsync: domain::video::VsyncMode::Off,
    };
    repo.update(&cfg).await.unwrap();
    assert_eq!(repo.get().await.unwrap(), cfg);
}

#[tokio::test]
async fn metadata_rescrape_preserves_independent_local_edits() {
    use domain::metadata::GameMetadataEdits;

    let pool = db::connect_in_memory().await.unwrap();
    let roms = RomsRepo::new(pool.clone());
    roms.add(&rom("r1", "AA", "snes")).await.unwrap();
    let metadata = MetadataRepo::new(pool);
    let mut imported = candidate("Mario", false);
    imported.provider = "gamekave".into();
    imported.details.gamekave = Some(domain::metadata::GameKaveData {
        covers: vec!["https://cdn.gamekave.net/box.png".into()],
        ..Default::default()
    });
    metadata
        .record_match("r1", &imported, MatchStatus::PendingReview)
        .await
        .unwrap();
    metadata.resolve_pending("r1", true).await.unwrap();

    let edits = GameMetadataEdits {
        description: Some("Minha descrição".into()),
        ..Default::default()
    };
    roms.set_metadata_and_details("r1", Some("Meu Mario"), None, Some(&edits))
        .await
        .unwrap();
    let art = GameMetadataEdits {
        cover_url: Some("https://example.com/box.png".into()),
        ..Default::default()
    };
    roms.set_metadata_and_details("r1", None, None, Some(&art))
        .await
        .unwrap();

    imported.description = Some("Updated from the provider".into());
    metadata
        .record_match("r1", &imported, MatchStatus::PendingReview)
        .await
        .unwrap();
    metadata.resolve_pending("r1", true).await.unwrap();
    let saved = metadata.get_metadata("r1").await.unwrap().unwrap();
    assert_eq!(saved.description, imported.description);
    assert_eq!(saved.details.gamekave, imported.details.gamekave);
    let edits = metadata.get_edits("r1").await.unwrap().unwrap();
    assert_eq!(edits.description.as_deref(), Some("Minha descrição"));
    assert_eq!(edits.cover_url, art.cover_url);
    assert_eq!(
        roms.get("r1").await.unwrap().unwrap().user_title.as_deref(),
        Some("Meu Mario")
    );
}

#[tokio::test]
async fn metadata_review_refresh_keeps_current_until_applying_edits() {
    use domain::metadata::GameMetadataEdits;

    let pool = mem_db().await;
    let roms = RomsRepo::new(pool.clone());
    roms.add(&rom("r1", "AA", "snes")).await.unwrap();
    let metadata = MetadataRepo::new(pool);
    metadata
        .record_match(
            "r1",
            &candidate("Current", false),
            MatchStatus::PendingReview,
        )
        .await
        .unwrap();
    metadata.resolve_pending("r1", true).await.unwrap();
    metadata
        .record_match(
            "r1",
            &candidate("Initial", false),
            MatchStatus::PendingReview,
        )
        .await
        .unwrap();

    let next = candidate("Refreshed", true);
    assert!(metadata
        .replace_pending_candidate("r1", &next)
        .await
        .unwrap());
    assert_eq!(
        metadata
            .pending_candidate("r1")
            .await
            .unwrap()
            .unwrap()
            .title,
        next.title
    );
    assert_eq!(
        metadata.get_metadata("r1").await.unwrap().unwrap().title,
        "Current"
    );

    let edits = GameMetadataEdits {
        description: Some("Edited description".into()),
        cover_url: Some("data:image/png;base64,iVBORw0KGgo=".into()),
        ..Default::default()
    };
    metadata
        .resolve_pending_with_edits("r1", true, Some("Edited title"), Some(&edits))
        .await
        .unwrap();
    assert_eq!(
        metadata.get_metadata("r1").await.unwrap().unwrap().title,
        next.title
    );
    assert_eq!(
        metadata.get_edits("r1").await.unwrap().unwrap().description,
        edits.description
    );
    assert_eq!(
        metadata.cover_override("r1").await.unwrap(),
        edits.cover_url
    );
    assert!(metadata.cover_override_ids().await.unwrap().contains("r1"));
    assert_eq!(
        roms.get("r1").await.unwrap().unwrap().user_title.as_deref(),
        Some("Edited title")
    );
    assert!(metadata.list_pending().await.unwrap().is_empty());
    assert!(!metadata
        .replace_pending_candidate("r1", &next)
        .await
        .unwrap());
}

#[tokio::test]
async fn settings_rom_identities_carry_serial_name_and_size() {
    let db = mem_db().await;
    let roms = RomsRepo::new(db.clone());
    roms.add(&rom("a", "AABBCCDD", "snes")).await.unwrap();
    let mut chd = rom("b", "", "psx");
    chd.serial = Some("SLUS-00594".into());
    chd.ident_name = Some("Game.chd".into());
    chd.ident_size = Some(700_000_000);
    roms.add(&chd).await.unwrap();

    let mut tx = SettingsRepo::new(db).read().await.unwrap();
    let ids = tx.rom_identities().await.unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0].id, "a");
    assert_eq!(ids[0].crc32, "AABBCCDD");
    assert_eq!(ids[0].serial, None);
    assert_eq!(ids[0].ident_size, None);
    assert_eq!(ids[0].file_path, "/roms/a.zip");
    assert_eq!(ids[1].id, "b");
    assert_eq!(ids[1].crc32, "");
    assert_eq!(ids[1].system_id, "psx");
    assert_eq!(ids[1].serial.as_deref(), Some("SLUS-00594"));
    assert_eq!(ids[1].ident_name.as_deref(), Some("Game.chd"));
    assert_eq!(ids[1].ident_size, Some(700_000_000));
}

#[tokio::test]
async fn metadata_resolve_pending_bulk_accepts_and_rejects_across_chunks() {
    let pool = mem_db().await;
    let roms = RomsRepo::new(pool.clone());
    let metadata = MetadataRepo::new(pool);

    for idx in 0..220 {
        let id = format!("rom-{idx:03}");
        roms.add(&rom(&id, &format!("{idx:08X}"), "snes"))
            .await
            .unwrap();
        let mut cand = candidate(&format!("Game {idx}"), false);
        cand.provider = "gamekave".into();
        cand.external_id = format!("uuid-{idx}");
        metadata
            .record_match(&id, &cand, MatchStatus::PendingReview)
            .await
            .unwrap();
    }

    let mut to_accept: Vec<String> = (0..205).map(|idx| format!("rom-{idx:03}")).collect();
    // Duplicados e IDs inexistentes devem ser ignorados sem falhar a transação.
    to_accept.push("rom-000".into());
    to_accept.push("inexistente".into());

    let accepted = metadata
        .resolve_pending_bulk(&to_accept, true)
        .await
        .unwrap();
    assert_eq!(accepted.len(), 205);
    assert_eq!(metadata.list_pending().await.unwrap().len(), 15);
    let first = metadata.get_metadata("rom-000").await.unwrap().unwrap();
    assert_eq!(first.title, "Game 0");
    assert_eq!(first.game_uuid.as_deref(), Some("uuid-0"));
    let boundary = metadata.get_metadata("rom-204").await.unwrap().unwrap();
    assert_eq!(boundary.title, "Game 204");

    let to_reject: Vec<String> = (200..220).map(|idx| format!("rom-{idx:03}")).collect();
    let rejected = metadata
        .resolve_pending_bulk(&to_reject, false)
        .await
        .unwrap();
    // 200..204 já estavam confirmados, então apenas 205..219 (15 itens) mudam.
    assert_eq!(rejected.len(), 15);
    assert!(metadata.list_pending().await.unwrap().is_empty());
    assert!(metadata.get_metadata("rom-219").await.unwrap().is_none());
}
