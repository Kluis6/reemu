//! `EmuSession` (processo filho descartável) + `FocusController`, contra o
//! core-fake do `core-loader-desktop` — agora spawnado de verdade como
//! `reemu-core-host` (não mais in-process). Os testes serializam por `LOCK`
//! porque libretro é um-core-por-processo E porque cada teste sobe/mata
//! processos reais (evita competir por porta/socket entre testes paralelos).

use core_loader_desktop::testcore_path;
use domain::focus::{FocusManager, InputFocus};
use emu_session::{EmuSession, FocusController, SessionConfig, SessionState};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::Duration;

static LOCK: Mutex<()> = Mutex::new(());
static NONCE: AtomicU32 = AtomicU32::new(0);

fn lock() -> std::sync::MutexGuard<'static, ()> {
    // `cargo test -p emu-session` isolado NÃO recompila o binário irmão
    // `reemu-core-host` (crate separada) — sem isto os testes rodariam contra
    // uma versão velha do IPC. `cargo test --workspace` (CI) já compila tudo,
    // então lá isto é no-op rápido.
    static BUILT: std::sync::Once = std::sync::Once::new();
    BUILT.call_once(|| {
        // Na mesma pasta `target` deste teste (`<target>/debug/deps/<teste>`),
        // que é onde a sessão procura o binário. Sem `--target-dir`, o `cargo`
        // de dentro do teste compilava no `target/` padrão quando o teste rodava
        // com outro `CARGO_TARGET_DIR`; a sessão não achava o binário e caía no
        // ReEmu instalado em `/usr/lib/ReEmu`, com um IPC de outra versão.
        let exe = std::env::current_exe().expect("caminho do teste");
        let target_dir = exe
            .ancestors()
            .nth(3)
            .expect("teste fora de <target>/<perfil>/deps");
        let ok = std::process::Command::new(env!("CARGO"))
            .args([
                "build",
                "-p",
                "core-host-desktop",
                "--quiet",
                "--target-dir",
            ])
            .arg(target_dir)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(ok, "falha ao compilar reemu-core-host pros testes");
    });
    LOCK.lock().unwrap_or_else(|p| p.into_inner())
}

/// O core-fake tem `need_fullpath = false` → o loader lê o arquivo. Cria um.
fn rom() -> std::path::PathBuf {
    let n = NONCE.fetch_add(1, Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("reemu-sess-{}-{n}.bin", std::process::id()));
    std::fs::write(&p, b"content").unwrap();
    p
}

fn session() -> EmuSession {
    let tmp = std::env::temp_dir();
    EmuSession::spawn(SessionConfig::new(tmp.clone(), tmp.clone(), tmp))
}

/// `s.load(testcore_path(), <rom>)` sem opções — o caso comum dos testes.
fn load(
    s: &EmuSession,
    rom: &std::path::Path,
) -> Result<domain::core_loader::SystemAvInfo, emu_session::SessionError> {
    s.load(testcore_path(), rom.to_str().unwrap(), HashMap::new())
}

#[test]
fn load_runs_and_frames_advance() {
    let _g = lock();
    let s = session();
    assert_eq!(s.state(), SessionState::Idle);

    let av = load(&s, &rom()).expect("load");
    assert_eq!(av.geometry.base_width, 64);
    assert_eq!(av.timing.fps, 60.0);
    assert_eq!(s.state(), SessionState::Running);

    sleep(Duration::from_millis(200));
    let seq = s.frame_seq();
    assert!(seq >= 4, "esperava ~7 frames em 120ms, veio {seq}");

    let frame = s.take_latest_frame().expect("frame publicado");
    assert_eq!(frame.metadata.native_width, 64);
    assert_eq!(frame.metadata.native_height, 48);
    assert!(!s.drain_audio().is_empty());

    s.unload().unwrap();
    assert_eq!(s.state(), SessionState::Idle);
}

/// Simula o `reemu-video-pump`: espera o frame, "renderiza" (3 ms), repete.
/// Devolve `(recebidos do core, apresentados)` no período.
fn present_loop(s: &EmuSession, dur: Duration) -> (u64, u64) {
    let _ = s.take_latest_frame();
    let start_seq = s.frame_seq();
    let t0 = std::time::Instant::now();
    let mut presented = 0;
    while t0.elapsed() < dur {
        if s.take_latest_frame().is_some() {
            presented += 1;
            sleep(Duration::from_millis(3)); // custo de render
        }
        s.wait_for_frame(Duration::from_millis(20));
    }
    (s.frame_seq() - start_seq, presented)
}

/// O pump dormia 15 ms fixos + o render: fora de fase com os 16,67 ms do
/// core, sobrescrevia frames antes de apresentar (micro-engasgo). Acordando
/// pelo `wait_for_frame`, apresenta tudo que chega.
#[test]
fn presenter_waking_on_frame_does_not_drop_frames() {
    let _g = lock();
    let s = session();
    load(&s, &rom()).unwrap();
    sleep(Duration::from_millis(100));

    let (received, presented) = present_loop(&s, Duration::from_millis(1500));
    assert!(
        received >= 80,
        "o core deveria entregar ~90 frames, veio {received}"
    );
    assert!(
        presented + 2 >= received,
        "perdeu {} de {received} frames",
        received - presented
    );
    s.unload().unwrap();
}

#[test]
fn pause_freezes_emulation_then_resume() {
    let _g = lock();
    let s = session();
    load(&s, &rom()).unwrap();
    sleep(Duration::from_millis(100));

    s.set_paused(true); // round-trip: aplicado quando retorna
    assert_eq!(s.state(), SessionState::Paused);
    let frozen_at = s.frame_seq();
    sleep(Duration::from_millis(120));
    assert_eq!(s.frame_seq(), frozen_at, "pausado não deve rodar frame");

    s.set_paused(false);
    assert_eq!(s.state(), SessionState::Running);
    sleep(Duration::from_millis(120));
    assert!(s.frame_seq() > frozen_at, "resumido volta a rodar");
}

#[test]
fn save_and_restore_state_through_session() {
    let _g = lock();
    let s = session();
    load(&s, &rom()).unwrap();
    sleep(Duration::from_millis(100));

    let snap = s.save_state().unwrap().expect("core-fake serializa");
    assert!(!snap.is_empty());
    assert!(s.restore_state(snap).unwrap(), "unserialize ok");
}

#[test]
fn focus_controller_pauses_and_resumes_session() {
    let _g = lock();
    let s = Arc::new(session());
    load(&s, &rom()).unwrap();
    sleep(Duration::from_millis(100));

    let mut focus = FocusController::new(Arc::clone(&s));
    assert_eq!(focus.current(), InputFocus::GameFocused);

    focus.toggle();
    assert_eq!(focus.current(), InputFocus::MenuFocused);
    assert_eq!(s.state(), SessionState::Paused);
    let frozen = s.frame_seq();
    sleep(Duration::from_millis(120));
    assert_eq!(s.frame_seq(), frozen, "MenuFocused pausa o core");

    focus.toggle();
    assert_eq!(focus.current(), InputFocus::GameFocused);
    assert_eq!(s.state(), SessionState::Running);
    sleep(Duration::from_millis(120));
    assert!(s.frame_seq() > frozen);
}

#[test]
fn reload_after_unload_and_bad_core_reports_error() {
    let _g = lock();
    let s = session();

    let err = s
        .load("/nao/existe/core.so", "/tmp/x", HashMap::new())
        .unwrap_err();
    assert!(matches!(err, emu_session::SessionError::Load(_)), "{err:?}");
    assert_eq!(s.state(), SessionState::Idle);

    load(&s, &rom()).unwrap();
    s.unload().unwrap();
    load(&s, &rom()).unwrap();
    assert_eq!(s.state(), SessionState::Running);
}

/// Outro PPSSPP aberto (o `/PPSSPP_ID` existe): o PPSSPP não abre, com o
/// erro próprio, antes de subir qualquer processo. Sem ele, o mesmo pedido
/// passa da checagem e falha só por não haver o core.
#[cfg(windows)]
#[test]
fn ppsspp_does_not_open_beside_another_ppsspp() {
    let _g = lock();
    let s = session();
    let Some(other) = core_loader_desktop::FakePpsspp::hold() else {
        eprintln!("já há um PPSSPP aberto nesta sessão; teste pulado");
        return;
    };
    let rom = rom();
    let err = s
        .load("ppsspp_libretro", rom.to_str().unwrap(), HashMap::new())
        .unwrap_err();
    assert!(
        matches!(
            err,
            emu_session::SessionError::Load(
                domain::core_loader::CoreLoadError::EmulatorAlreadyOpen(_)
            )
        ),
        "{err:?}"
    );
    assert_eq!(s.state(), SessionState::Idle);

    drop(other);
    let err = s
        .load("ppsspp_libretro", rom.to_str().unwrap(), HashMap::new())
        .unwrap_err();
    assert!(
        !matches!(
            err,
            emu_session::SessionError::Load(
                domain::core_loader::CoreLoadError::EmulatorAlreadyOpen(_)
            )
        ),
        "{err:?}"
    );
    // Outro core não é afetado.
    load(&s, &rom).unwrap();
    s.unload().unwrap();
}

/// Garantia estrutural do fix do reload de N64: cada `load` sobe um
/// processo `reemu-core-host` NOVO, nunca reusa o anterior — mesmo
/// trocando pro MESMO core. O core-fake em si é re-entrante (não reproduz o
/// crash do parallel_n64), mas isto testa o mecanismo que faz a
/// re-entrância do core deixar de importar: memória de processo sempre
/// parte limpa a cada troca.
#[test]
fn each_load_spawns_a_fresh_process() {
    let _g = lock();
    let s = session();

    load(&s, &rom()).unwrap();
    let pid1 = s.debug_child_pid().expect("pid do 1º processo");

    // Troca pro MESMO core+rom — se fosse reaproveitar o processo, o pid
    // seria igual.
    load(&s, &rom()).unwrap();
    let pid2 = s.debug_child_pid().expect("pid do 2º processo");
    assert_ne!(
        pid1, pid2,
        "o load deveria subir um processo novo, não reusar"
    );

    s.unload().unwrap();
    assert_eq!(s.debug_child_pid(), None, "unload mata o processo");

    load(&s, &rom()).unwrap();
    let pid3 = s.debug_child_pid().expect("pid do 3º processo");
    assert_ne!(pid2, pid3);
}

#[test]
fn save_ram_round_trips_through_session() {
    let _g = lock();
    let rom_path = rom();
    let srm = std::env::temp_dir().join(format!(
        "{}.srm",
        rom_path.file_stem().unwrap().to_str().unwrap()
    ));
    let mut want = vec![0u8; 64];
    want[0] = 0x11;
    want[63] = 0xEE;
    std::fs::write(&srm, &want).unwrap();

    let s = session();
    load(&s, &rom_path).unwrap();
    sleep(Duration::from_millis(80));
    s.unload().unwrap(); // grava a save RAM de volta

    // O `.srm` foi carregado no core no load e regravado no unload. O byte 2 é
    // sobrescrito pelo testcore com a core option `testcore_mark` (default "A");
    // os demais bytes vêm do arquivo original.
    let got = std::fs::read(&srm).unwrap();
    assert_eq!(got.len(), 64);
    assert_eq!(got[0], 0x11, "byte que veio do arquivo");
    assert_eq!(got[63], 0xEE, "byte que veio do arquivo");
    assert_eq!(got[2], b'A', "byte que o core escreveu (core option)");

    std::fs::remove_file(&srm).ok();
    std::fs::remove_file(&rom_path).ok();
}

/// O buffer de um quadro devolvido com `recycle_frame` é reaproveitado pelo
/// próximo quadro do core — sem alocar um `Vec` novo a cada quadro.
#[test]
fn recycled_frame_buffer_is_reused() {
    use domain::frame_source::FrameOrigin;
    let _g = lock();
    let s = session();
    load(&s, &rom()).expect("load");

    let data_ptr = |f: &domain::frame_source::Frame| match &f.origin {
        FrameOrigin::SoftwareRawBuffer { data, .. } => data.as_ptr() as usize,
        _ => panic!("core-fake entrega quadro software"),
    };

    // Esvazia o pool e o quadro pendente, depois pega um quadro e o devolve.
    let _ = s.take_latest_frame();
    s.wait_for_frame(Duration::from_millis(200));
    let first = s.take_latest_frame().expect("quadro");
    let ptr = data_ptr(&first);
    s.recycle_frame(first);

    // Um dos próximos quadros sai no mesmo buffer (o pool guarda até 2; um
    // quadro que chegue no meio do caminho pode usar o outro).
    let mut seen = Vec::new();
    for _ in 0..4 {
        s.wait_for_frame(Duration::from_millis(200));
        let f = s.take_latest_frame().expect("próximo quadro");
        assert_eq!(f.metadata.native_width, 64);
        seen.push(data_ptr(&f));
        s.recycle_frame(f);
    }
    assert!(
        seen.contains(&ptr),
        "buffer reaproveitado: {ptr:#x} em {seen:x?}"
    );

    s.unload().unwrap();
}

#[test]
fn rewind_steps_frames_backwards_mutes_audio_and_clears_on_restore() {
    use domain::frame_source::FrameOrigin;
    let _g = lock();
    let s = session();
    load(&s, &rom()).expect("load");
    s.configure_rewind(true, 32 * 1024 * 1024, 1);

    let first_pixel_u16 = |f: &domain::frame_source::Frame| match &f.origin {
        FrameOrigin::SoftwareRawBuffer { data, .. } => u16::from_le_bytes([data[0], data[1]]),
        _ => panic!("esperado quadro software"),
    };

    // Avança alguns quadros normais (testcore pinta `frame_n * 111 + 1` em RGB565).
    let mut forward_colors = Vec::new();
    for _ in 0..10 {
        s.wait_for_frame(Duration::from_millis(200));
        if let Some(f) = s.take_latest_frame() {
            forward_colors.push(first_pixel_u16(&f));
            s.recycle_frame(f);
        }
    }
    assert!(forward_colors.len() >= 6);
    assert!(!s.drain_audio().is_empty(), "modo normal produz áudio");
    let snap_mid = s.save_state().unwrap().expect("save_state");

    // Liga o rewind: o áudio é limpo/silenciado e os quadros voltam a cores anteriores.
    s.set_rewinding(true);
    assert!(s.is_rewinding());
    let _ = s.take_latest_frame();
    let mut rewound_colors = Vec::new();
    for _ in 0..5 {
        s.wait_for_frame(Duration::from_millis(200));
        if let Some(f) = s.take_latest_frame() {
            rewound_colors.push(first_pixel_u16(&f));
            s.recycle_frame(f);
        }
    }
    assert!(!rewound_colors.is_empty());
    assert!(
        s.drain_audio().is_empty(),
        "durante o rewind o áudio deve ficar completamente mudo"
    );
    // Algum quadro rebobinado deve corresponder a um estado anterior já visto.
    assert!(
        rewound_colors.iter().any(|c| forward_colors.contains(c)),
        "esperava voltar a cores anteriores ({forward_colors:?}), veio {rewound_colors:?}"
    );

    // Solta o rewind: retoma execução normal e volta a emitir áudio.
    s.set_rewinding(false);
    assert!(!s.is_rewinding());
    sleep(Duration::from_millis(120));
    assert!(
        !s.drain_audio().is_empty(),
        "áudio volta ao soltar o rewind"
    );

    // `restore_state` externo descarta o histórico sem quebrar a sessão.
    assert!(s.restore_state(snap_mid).unwrap());
    s.unload().unwrap();
}

/// Fase 2 do Direct3D (docs/ai-context/24): o PPSSPP com
/// `ppsspp_backend=d3d11` pelo caminho do app — sessão, IPC, processo filho
/// e D3D11 v1 com leitura pela CPU. Precisa da DLL, da ROM e de GPU D3D11:
/// `REEMU_D3D_CORES=<pasta com ppsspp_libretro.dll>`,
/// `REEMU_D3D_SYSTEM=<pasta de sistema com PPSSPP/>` e
/// `REEMU_D3D_PSP_ROM=<.iso>`.
#[cfg(windows)]
#[test]
#[ignore = "precisa do PPSSPP, de uma ROM de PSP e de GPU D3D11"]
fn ppsspp_d3d11_through_the_session() {
    let _g = lock();
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("defina {k}"));
    let (cores, system, rom) = (
        var("REEMU_D3D_CORES"),
        var("REEMU_D3D_SYSTEM"),
        var("REEMU_D3D_PSP_ROM"),
    );
    let save = std::env::temp_dir().join(format!("reemu-d3d-save-{}", std::process::id()));
    std::fs::create_dir_all(&save).unwrap();
    let s = EmuSession::spawn(SessionConfig::new(cores.into(), system.into(), save));
    let opts = HashMap::from([("ppsspp_backend".to_string(), "d3d11".to_string())]);

    // Duas cargas seguidas: a segunda sobe um processo novo e um device novo.
    for round in 0..2 {
        s.load("ppsspp_libretro", &rom, opts.clone())
            .unwrap_or_else(|e| panic!("load {round}: {e}"));
        assert_eq!(s.state(), SessionState::Running);

        // A abertura do jogo passa por telas pretas; espera um quadro com cor.
        let deadline = std::time::Instant::now() + Duration::from_secs(40);
        let colored = loop {
            if let Some(frame) = s.take_latest_frame() {
                if let domain::frame_source::FrameOrigin::SoftwareRawBuffer {
                    data,
                    pitch,
                    format,
                } = &frame.origin
                {
                    let rgba = domain::frame_source::to_rgba8(
                        data,
                        frame.metadata.native_width,
                        frame.metadata.native_height,
                        *pitch,
                        *format,
                    );
                    if rgba
                        .chunks_exact(4)
                        .any(|p| p[0] > 16 || p[1] > 16 || p[2] > 16)
                    {
                        break Some(frame.metadata.native_width);
                    }
                }
            }
            if std::time::Instant::now() > deadline {
                break None;
            }
            sleep(Duration::from_millis(50));
        };
        assert!(
            colored.is_some(),
            "rodada {round}: nenhum quadro com cor em 40 s"
        );

        s.set_paused(true);
        let frozen = s.frame_seq();
        sleep(Duration::from_millis(200));
        assert_eq!(s.frame_seq(), frozen, "pausado não roda quadro");
        s.set_paused(false);

        let snap = s.save_state().unwrap().expect("PPSSPP serializa");
        assert!(s.restore_state(snap).unwrap(), "restaura o estado");
        sleep(Duration::from_millis(300));
        assert!(s.frame_seq() > frozen, "volta a rodar depois do estado");

        s.unload().unwrap();
        assert_eq!(s.state(), SessionState::Idle);
    }
}

/// Ciclo de vida de um core Direct3D pela sessão (matriz das Fases 2 e 4 do
/// docs/ai-context/24): em cada rodada carrega um jogo, espera um quadro com
/// cor, pausa, salva e restaura o estado, troca a escala interna com o jogo
/// rodando e encerra. A segunda rodada abre outro jogo (`REEMU_D3D_ROM2`), o
/// que sobe um processo e um device novos — o "trocar de jogo" do app.
/// Quadros pela CPU (sem o app, não há anel); o anel tem o teste próprio
/// (`d3d11_zero_copy_frames_flow_through_the_ring`).
///
/// `REEMU_D3D_CORES`, `REEMU_D3D_SYSTEM` (cópias, nunca a pasta do app),
/// `REEMU_TEST_D3D_CORE` (nome da DLL), `REEMU_D3D_ROM`, `REEMU_D3D_ROM2`
/// (opcional), `REEMU_TEST_D3D_OPTS` (`chave=valor;…`, a rota D3D) e
/// `REEMU_TEST_SCALE_KEY` (opção da escala interna; o teste escolhe o valor
/// seguinte da lista do core). A escala trocada com o jogo rodando segue para
/// a rodada seguinte, como o app guarda a opção: o Dolphin só muda o tamanho
/// da imagem entregue ao criar o contexto (`Video.cpp`, swapchain de "base ×
/// efbScale").
#[cfg(windows)]
#[test]
#[ignore = "precisa de um core Direct3D, das ROMs e de GPU"]
fn d3d_core_lifecycle_through_the_session() {
    let _g = lock();
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("defina {k}"));
    let (cores, system, core) = (
        var("REEMU_D3D_CORES"),
        var("REEMU_D3D_SYSTEM"),
        var("REEMU_TEST_D3D_CORE"),
    );
    let rom1 = var("REEMU_D3D_ROM");
    let rom2 = std::env::var("REEMU_D3D_ROM2").unwrap_or_else(|_| rom1.clone());
    let mut opts: HashMap<String, String> = std::env::var("REEMU_TEST_D3D_OPTS")
        .unwrap_or_default()
        .split(';')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let scale_key = std::env::var("REEMU_TEST_SCALE_KEY").ok();
    let save = std::env::temp_dir().join(format!("reemu-d3d-life-{}", std::process::id()));
    std::fs::create_dir_all(&save).unwrap();
    let s = EmuSession::spawn(SessionConfig::new(
        cores.into(),
        system.into(),
        save.clone(),
    ));

    // Quadro com cor mais recente: (largura, altura).
    let wait_colored = |s: &EmuSession, secs: u64| -> Option<(u32, u32)> {
        let deadline = std::time::Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(frame) = s.take_latest_frame() {
                if let domain::frame_source::FrameOrigin::SoftwareRawBuffer {
                    data,
                    pitch,
                    format,
                } = &frame.origin
                {
                    let (w, h) = (frame.metadata.native_width, frame.metadata.native_height);
                    let rgba = domain::frame_source::to_rgba8(data, w, h, *pitch, *format);
                    if rgba
                        .chunks_exact(4)
                        .any(|p| p[0] > 16 || p[1] > 16 || p[2] > 16)
                    {
                        return Some((w, h));
                    }
                }
            }
            if std::time::Instant::now() > deadline {
                return None;
            }
            sleep(Duration::from_millis(50));
        }
    };

    for (round, rom) in [rom1.as_str(), rom2.as_str()].into_iter().enumerate() {
        let t0 = std::time::Instant::now();
        s.load(&core, rom, opts.clone())
            .unwrap_or_else(|e| panic!("rodada {round}: load: {e}"));
        assert_eq!(s.state(), SessionState::Running);
        let first = wait_colored(&s, 90)
            .unwrap_or_else(|| panic!("rodada {round}: nenhum quadro com cor em 90 s"));
        eprintln!(
            "ciclo {round}: {} — primeiro quadro com cor {}x{} em {:.1} s",
            std::path::Path::new(rom)
                .file_name()
                .unwrap()
                .to_string_lossy(),
            first.0,
            first.1,
            t0.elapsed().as_secs_f32()
        );

        s.set_paused(true);
        sleep(Duration::from_millis(100));
        let frozen = s.frame_seq();
        sleep(Duration::from_millis(400));
        assert_eq!(
            s.frame_seq(),
            frozen,
            "rodada {round}: pausado não roda quadro"
        );
        s.set_paused(false);
        sleep(Duration::from_millis(300));
        assert!(
            s.frame_seq() > frozen,
            "rodada {round}: não voltou da pausa"
        );
        eprintln!("ciclo {round}: pausa ok");

        match s.save_state().unwrap() {
            Some(snap) => {
                let len = snap.len();
                assert!(
                    s.restore_state(snap).unwrap(),
                    "rodada {round}: restaura o estado"
                );
                let after = s.frame_seq();
                sleep(Duration::from_millis(500));
                assert!(
                    s.frame_seq() > after,
                    "rodada {round}: parou depois do estado"
                );
                assert!(
                    wait_colored(&s, 20).is_some(),
                    "rodada {round}: sem imagem depois do estado"
                );
                eprintln!("ciclo {round}: save state ok ({len} bytes), restaurado com imagem");
            }
            None => eprintln!("ciclo {round}: o core não serializa (save state None)"),
        }

        if let Some(key) = scale_key.as_deref() {
            let (defs, values) = s.core_options();
            let def = defs.iter().find(|d| d.option_key == key);
            let choices: Vec<String> = match def.map(|d| &d.option_type) {
                Some(domain::core_options::CoreOptionType::Combo { choices }) => choices.clone(),
                _ => Vec::new(),
            };
            let current = values
                .get(key)
                .cloned()
                .or_else(|| def.map(|d| d.default_value.clone()))
                .unwrap_or_default();
            let next = choices
                .iter()
                .position(|c| *c == current)
                .and_then(|i| choices.get(i + 1))
                .cloned();
            match next {
                Some(next) => {
                    let before = wait_colored(&s, 10);
                    assert!(
                        s.set_core_option(key, &next),
                        "rodada {round}: set_core_option"
                    );
                    // O core aplica no próximo `retro_run` (ou depois de alguns).
                    let deadline = std::time::Instant::now() + Duration::from_secs(20);
                    let mut after = before;
                    while std::time::Instant::now() < deadline {
                        after = wait_colored(&s, 5);
                        if after.is_some() && after != before {
                            break;
                        }
                    }
                    assert!(
                        after.is_some(),
                        "rodada {round}: sem imagem depois da escala"
                    );
                    eprintln!(
                        "ciclo {round}: escala {key} {current} → {next}: quadro {:?} → {:?}",
                        before, after
                    );
                    opts.insert(key.to_string(), next);
                }
                None => eprintln!(
                    "ciclo {round}: escala {key}: sem valor seguinte a {current:?} em {choices:?}"
                ),
            }
        }

        s.unload().unwrap();
        assert_eq!(s.state(), SessionState::Idle);
        eprintln!("ciclo {round}: encerrado");
    }
    drop(s);
    let _ = std::fs::remove_dir_all(&save);
}

/// `kill_child_for_test` mata o filho sem `Shutdown`, como uma queda. O
/// preparo de netplay depois disso falha logo com `Netplay` (hoje o próprio
/// envio já vê o canal fechado), sem esperar o prazo do `NetplayLocal`, e o
/// `unload` ainda limpa a sessão.
#[test]
fn killed_child_fails_the_netplay_prepare_at_once() {
    let _g = lock();
    let s = session();
    load(&s, &rom()).expect("load");
    s.kill_child_for_test();

    let t0 = std::time::Instant::now();
    let err = s
        .netplay_prepare(emu_session::NetplayPrepareArgs {
            session_id: "sessao-de-teste".into(),
            role: netplay::Role::Guest,
            system: "nes".into(),
            buttons: 0x0fff,
            stun_servers: Vec::new(),
            relay: None,
            rom_offer: false,
            relay_only: false,
        })
        .expect_err("com o filho morto, o preparo falha");
    assert!(
        matches!(err, emu_session::SessionError::Netplay(_)),
        "{err:?}"
    );
    assert!(
        t0.elapsed() < Duration::from_secs(5),
        "o preparo devia falhar na hora, levou {:?}",
        t0.elapsed()
    );
    assert!(!s.netplay_active());

    s.unload().unwrap();
    assert_eq!(s.state(), SessionState::Idle);
}
