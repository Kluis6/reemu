//! `reemu-core-host`: processo filho descartável que carrega e roda UM core
//! libretro. O pai (`emu-session`) mata este processo e sobe um novo a cada
//! `Load` — cores não re-entrantes (parallel_n64...) nunca veem um 2º
//! `retro_init` no mesmo processo, que é a causa raiz do crash que esta
//! arquitetura resolve. Ver `docs/ai-context/02-core-loader-desktop.md` e a
//! memória `n64-reload-crash`.
//!
//! Reusa `core-loader-desktop` inteiro (dlopen/FFI/GL/dmabuf) sem nenhuma
//! mudança de comportamento — só o "escrever em `Shared`" de
//! `emu_session::core_loop` vira "mandar mensagem `ToParent`".

mod netplay;

use crate::netplay::{
    empty_manifest, parse_candidates, FrameOutcome, LinkCut, NetplayConfig, NetplayHost,
};
use ::netplay::{EndReason, Role};
#[cfg(unix)]
use core_ipc::HwPlaneMeta;
use core_ipc::{Channel, FrameKind, NetplayEvent, PortInput, ToChild, ToParent};
use core_loader_desktop::{
    DesktopCore, DesktopCoreLoader, PaceStats, Pacer, RateMatch, RewindController,
};
use domain::core_loader::{CoreId, LoadedCore};
use domain::frame_source::{FrameOrigin, FrameSource};
use netplay_link::{BoundLoopback, LoopbackLink};
#[cfg(unix)]
use rustix::fd::{AsFd, FromRawFd, OwnedFd};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// Este processo só roda o core — sobe a prioridade dele pra, sob carga, o
/// escalonador não atrasar o `retro_run` (o pacing dorme o resto do quadro,
/// então não rouba CPU dos outros). Melhor esforço:
/// - Windows: classe `ABOVE_NORMAL` — não exige administrador.
/// - Unix: `nice -5` só com privilégio (`CAP_SYS_NICE` / `RLIMIT_NICE`); sem
///   ele o sistema recusa e o processo segue na prioridade normal.
fn raise_priority() {
    #[cfg(unix)]
    match rustix::process::setpriority_process(None, -5) {
        Ok(()) => log::info!("core-host: prioridade elevada (nice -5)"),
        Err(e) => log::debug!("core-host: prioridade normal (sem permissão pra elevar: {e})"),
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcess, SetPriorityClass, ABOVE_NORMAL_PRIORITY_CLASS,
        };
        // SAFETY: pseudo-handle do próprio processo, sempre válido.
        let ok = unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) } != 0;
        if ok {
            log::info!("core-host: prioridade ABOVE_NORMAL");
        } else {
            log::warn!("core-host: SetPriorityClass falhou — prioridade normal");
        }
    }
}

/// `reemu-core-host --probe <pasta de cores> <core_id>`: abre o core sem
/// jogo e sai. No Windows, encerra com a DLL carregada. Usado pelo teste de fumaça
/// do catálogo — num processo à parte, um core que cai no `retro_init` só
/// derruba este processo. Resultado numa linha com prefixo fixo no stdout
/// (o core pode escrever o que quiser antes): `REEMU_PROBE_OK\t<nome>\t
/// <versão>\t<extensões>` com saída 0, ou `REEMU_PROBE_ERR\t<erro>` com
/// saída 2.
fn probe(args: &[String]) -> ! {
    let (Some(cores_dir), Some(core_id)) = (args.first(), args.get(1)) else {
        eprintln!("uso: reemu-core-host --probe <pasta de cores> <core_id>");
        std::process::exit(64);
    };
    let sandbox = Sandbox::new("probe");
    let loader = DesktopCoreLoader::new(cores_dir, &sandbox.0, &sandbox.0);
    let core_id = CoreId(core_id.clone());
    #[cfg(windows)]
    let result = loader.probe_core_until_exit(&core_id);
    #[cfg(not(windows))]
    let result = loader.probe_core(&core_id);
    let code = match result {
        Ok(p) => {
            println!(
                "REEMU_PROBE_OK\t{}\t{}\t{}",
                p.library_name, p.library_version, p.valid_extensions
            );
            0
        }
        Err(e) => {
            println!("REEMU_PROBE_ERR\t{e}");
            2
        }
    };
    drop(sandbox);
    exit_without_dll_teardown(code);
}

/// Com `REEMU_HW_TRACE=1`, imprime o que o core pediu ao frontend no load
/// (`REEMU_HW\t<evento>…`) e as opções que parecem escolher o renderizador
/// (`REEMU_HW_OPTION\t<chave>\t<padrão>\t<valores>`). É a sondagem de
/// Direct3D da Fase 0 (docs/ai-context/24); combine com `REEMU_HW=d3d11|d3d12`.
/// Direct3D 11 (Fase 1 do plano 24): `REEMU_D3D11\t<quadros lidos>\t<Map
/// médio ms>\t<pior ms>\t<erros da camada de depuração>\t<adaptador>\t<quadros
/// pelo anel compartilhado>`.
fn print_d3d11_run_stats() {
    #[cfg(windows)]
    if let Some(s) = core_loader_desktop::take_d3d11_stats() {
        let k = s.frames.max(1) as f64;
        println!(
            "REEMU_D3D11\t{}\t{:.3}\t{:.3}\t{}\t{}\t{}",
            s.frames,
            (s.map_wait + s.copy).as_secs_f64() * 1000.0 / k,
            s.worst.as_secs_f64() * 1000.0,
            s.debug_errors,
            core_loader_desktop::d3d11_adapter_name().unwrap_or_default(),
            s.shared,
        );
    }
    // Direct3D 12 (Fase 3 do plano 24): `REEMU_D3D12\t<quadros lidos>\t<espera
    // da fence + cópia média ms>\t<pior ms>\t<erros da camada de
    // depuração>\t<adaptador>`.
    #[cfg(windows)]
    if let Some(s) = core_loader_desktop::take_d3d12_stats() {
        let k = s.frames.max(1) as f64;
        println!(
            "REEMU_D3D12\t{}\t{:.3}\t{:.3}\t{}\t{}",
            s.frames,
            (s.map_wait + s.copy).as_secs_f64() * 1000.0 / k,
            s.worst.as_secs_f64() * 1000.0,
            s.debug_errors,
            core_loader_desktop::d3d12_adapter_name().unwrap_or_default(),
        );
    }
}

fn print_hw_probe() {
    if std::env::var_os("REEMU_HW_TRACE").is_none() {
        return;
    }
    for event in core_loader_desktop::take_hw_trace() {
        println!("REEMU_HW\t{event}");
    }
    for def in core_loader_desktop::core_options() {
        let key = def.option_key.to_ascii_lowercase();
        if !["render", "backend", "gpu", "video_driver", "graphics"]
            .iter()
            .any(|word| key.contains(word))
        {
            continue;
        }
        let values = match &def.option_type {
            domain::core_options::CoreOptionType::Combo { choices } => choices.join("|"),
            other => format!("{other:?}"),
        };
        println!(
            "REEMU_HW_OPTION\t{}\t{}\t{values}",
            def.option_key, def.default_value
        );
    }
}

/// Pasta de sistema/saves só deste processo, vazia, apagada no fim. Não
/// usar o `temp_dir()` inteiro: o pcsx_rearmed, sem achar o BIOS pelos nomes
/// conhecidos, abre TODO arquivo da pasta de sistema (`find_any_bios`, em
/// frontend/libretro.c) — no runner do GitHub o `/tmp` tem FIFOs, e abrir
/// um FIFO bloqueia até alguém abrir a outra ponta (o probe travava em
/// `wait_for_partner` no `openat`).
struct Sandbox(std::path::PathBuf);

impl Sandbox {
    fn new(kind: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("reemu-{kind}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        Self(dir)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `reemu-core-host --run <pasta de cores> <core_id> <rom> <quadros> [pasta de firmware] [--paced]`: carrega
/// o jogo, roda `quadros` `retro_run` e sai — fase 2 do teste de fumaça do
/// catálogo. Resultado no stdout: `REEMU_RUN_OK\t<quadros de vídeo>\t
/// <quadros com cor>\t<amostras de áudio>\t<save state>` (saída 0) ou
/// `REEMU_RUN_ERR\t<erro>` (saída 2). "Com cor" = algum pixel não preto (as
/// ROMs de teste pintam o fundo). O save state é conferido no fim (ver
/// [`state_round_trip`]).
fn run_rom(args: &[String]) -> ! {
    let (Some(cores_dir), Some(core_id), Some(rom), Some(frames)) = (
        args.first(),
        args.get(1),
        args.get(2),
        args.get(3).and_then(|n| n.parse::<u32>().ok()),
    ) else {
        eprintln!(
            "uso: reemu-core-host --run <pasta de cores> <core_id> <rom> <quadros> [pasta de firmware] [--paced]"
        );
        std::process::exit(64);
    };
    let sandbox = Sandbox::new("run");
    let system_dir = args.get(4).map(std::path::Path::new).unwrap_or(&sandbox.0);
    // `REEMU_RUN_OPTIONS=chave=valor,chave=valor`: opções de core para o
    // teste, como o app as manda no `Load` (ex.: resolução interna).
    if let Ok(opts) = std::env::var("REEMU_RUN_OPTIONS") {
        let values: std::collections::HashMap<String, String> = opts
            .split(',')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        core_loader_desktop::set_pending_core_option_values(values);
    }
    // `REEMU_RUN_SAVE_DIR`: pasta de saves já pronta (uma cópia, nunca a do
    // app), para conferir como o core lê saves existentes.
    let save_dir = std::env::var_os("REEMU_RUN_SAVE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| sandbox.0.clone());
    let loader = DesktopCoreLoader::new(cores_dir, system_dir, &save_dir);
    let code = match loader.open_core(&CoreId(core_id.clone()), rom) {
        Err(e) => {
            print_hw_probe();
            println!("REEMU_RUN_ERR\t{e}");
            2
        }
        Ok(mut core) => {
            print_hw_probe();
            let (mut video, mut colored, mut audio) = (0u32, 0u32, 0usize);
            let (detailed, mut audible) = (args.get(4).is_some(), false);
            let mut pacer = (args.get(5).map(String::as_str) == Some("--paced")).then(|| {
                Pacer::new(Duration::from_secs_f64(
                    1.0 / core.system_av_info().timing.fps.max(1.0),
                ))
            });
            let mut size = (0, 0);
            let mut center = [0; 3];
            // `REEMU_RUN_DUMP=<arquivo.ppm>`: guarda o último quadro com cor,
            // para conferir a imagem (ordem dos canais, recorte) a olho.
            let dump_path = std::env::var_os("REEMU_RUN_DUMP");
            let mut dump: Option<(Vec<u8>, u32, u32)> = None;
            for _ in 0..frames {
                let frame = if pacer.is_some() {
                    core.next_realtime_frame()
                } else {
                    core.next_frame()
                };
                if let Some(frame) = frame {
                    video += 1;
                    size = (frame.metadata.native_width, frame.metadata.native_height);
                    if let FrameOrigin::SoftwareRawBuffer {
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
                        let x = frame.metadata.native_width as usize / 2;
                        let y = frame.metadata.native_height as usize / 2;
                        let offset = (y * frame.metadata.native_width as usize + x) * 4;
                        if let Some(rgb) = rgba.get(offset..offset + 3) {
                            center.copy_from_slice(rgb);
                        }
                        if rgba
                            .chunks_exact(4)
                            .any(|p| p[0] > 16 || p[1] > 16 || p[2] > 16)
                        {
                            colored += 1;
                            if dump_path.is_some() {
                                dump = Some((
                                    rgba.clone(),
                                    frame.metadata.native_width,
                                    frame.metadata.native_height,
                                ));
                            }
                        }
                    }
                }
                let samples = core.drain_audio();
                audio += samples.len();
                audible |= detailed && !audible && samples.iter().any(|sample| *sample != 0);
                if let Some(pacer) = &mut pacer {
                    pacer.pace();
                }
            }
            let state = state_round_trip(&mut core);
            println!("REEMU_RUN_OK\t{video}\t{colored}\t{audio}\t{state}");
            print_d3d11_run_stats();
            if let (Some(path), Some((rgba, w, h))) = (&dump_path, &dump) {
                let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
                for p in rgba.chunks_exact(4) {
                    ppm.extend_from_slice(&p[..3]);
                }
                if let Err(e) = std::fs::write(path, ppm) {
                    eprintln!("REEMU_RUN_DUMP: {e}");
                }
            }
            if detailed {
                println!("REEMU_RUN_SIZE\t{}\t{}", size.0, size.1);
                println!("REEMU_RUN_AUDIBLE\t{audible}");
                println!(
                    "REEMU_RUN_CENTER\t{}\t{}\t{}",
                    center[0], center[1], center[2]
                );
            }
            // o processo sai já: sem `retro_deinit` (alguns cores caem nele,
            // como o VBA-M no probe). `REEMU_RUN_TEARDOWN=1` faz a
            // desmontagem do app (a do `Shutdown`), para testar o fechamento.
            if std::env::var_os("REEMU_RUN_TEARDOWN").is_some() {
                watch_shutdown();
                let t0 = std::time::Instant::now();
                drop(core);
                println!("REEMU_RUN_TEARDOWN	{} ms", t0.elapsed().as_millis());
            } else {
                std::mem::forget(core);
            }
            0
        }
    };
    drop(sandbox);
    exit_without_dll_teardown(code);
}

/// Confere o save state do core com o jogo rodando: salva (A), roda alguns
/// quadros, restaura A e salva de novo (B). Resultado: `sem` (o core não
/// serializa), `recusou` (`retro_unserialize` falso), `ok` (B == A) ou
/// `diferente` (restaurou, mas o estado não volta byte a byte — comum em core
/// que guarda contadores do frontend no state; não é falha por si).
fn state_round_trip(core: &mut DesktopCore) -> &'static str {
    let Some(a) = core.serialize_state() else {
        return "sem";
    };
    for _ in 0..30 {
        let _ = core.next_frame();
        let _ = core.drain_audio();
    }
    if !core.restore_state(&a) {
        return "recusou";
    }
    match core.serialize_state() {
        Some(b) if b == a => "ok",
        Some(_) => "diferente",
        None => "sem",
    }
}

/// Sai sem a limpeza das DLLs carregadas. No Windows o `std::process::exit`
/// (`ExitProcess`) roda o `DLL_PROCESS_DETACH` de cada DLL, e com o jogo
/// ainda carregado os destrutores globais do Stella (8 e 2023) não terminam
/// ali: o `--run` imprimia `REEMU_RUN_OK` com os 180 quadros e o processo
/// nunca saía — a fumaça do catálogo marcava "travou" toda semana desde
/// 2026-09-28 (reproduzido nesta máquina, 2026-10-29). O `TerminateProcess`
/// encerra sem essa etapa ("The state of global data maintained by DLLs may
/// be compromised if TerminateProcess is used rather than ExitProcess",
/// learn.microsoft.com/windows/win32/api/processthreadsapi/
/// nf-processthreadsapi-terminateprocess) — o que este modo já faz de
/// propósito ao pular o `retro_deinit`. O stdout é esvaziado antes.
fn exit_without_dll_teardown(code: i32) -> ! {
    use std::io::Write as _;
    let _ = std::io::stdout().flush();
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        // SAFETY: pseudo-handle do próprio processo; terminar a si mesmo não
        // volta.
        unsafe { TerminateProcess(GetCurrentProcess(), code as u32) };
    }
    std::process::exit(code)
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--probe") {
        probe(&args[1..]);
    }
    if args.first().map(String::as_str) == Some("--run") {
        run_rom(&args[1..]);
    }
    raise_priority();

    let fd_arg = std::env::args()
        .skip_while(|a| a != "--fd")
        .nth(1)
        .expect("reemu-core-host: uso: --fd <numero>");
    // Tipo inferido do uso logo abaixo: `RawFd` (i32) no Unix, `ChannelArg`
    // (handles + nome do canal) no Windows.
    let fd_num = fd_arg.parse().expect("--fd inválido");

    // SAFETY: o pai deixou este fd/handle herdável especificamente pra este
    // processo herdar (ver `core-ipc::Channel::clear_cloexec`); ninguém mais
    // neste processo novo pode ter reivindicado o mesmo número ainda.
    let channel = unsafe { Channel::from_inherited_fd(fd_num) };

    let (tx, rx) = mpsc::channel::<ToChild>();
    {
        let channel = channel.clone();
        std::thread::Builder::new()
            .name("core-host-reader".into())
            .spawn(move || {
                loop {
                    match channel.recv::<ToChild>() {
                        Ok(Some((msg, _fds))) => {
                            if matches!(msg, ToChild::Shutdown) {
                                watch_shutdown();
                            }
                            if tx.send(msg).is_err() {
                                break;
                            }
                        }
                        Ok(None) => break, // pai fechou o canal
                        Err(e) => {
                            log::warn!("canal IPC: {e}");
                            break;
                        }
                    }
                }
            })
            .expect("spawn core-host-reader");
    }

    run(channel, rx);
    core_loader_desktop::stage::set(core_loader_desktop::stage::Stage::Exit);
    log::info!("reemu-core-host: encerrando");
}

/// Diagnóstico do fechamento: o app mata o filho que não sai em 3 s depois
/// do `Shutdown` ("não saiu em 3s ... matando"). Se ainda estiver vivo em
/// 1,5 s e em 2,5 s, registra a etapa em que o laço ficou preso
/// (`core_loader_desktop::stage`). Quando o filho sai antes, a thread morre
/// junto com o processo sem escrever nada.
fn watch_shutdown() {
    let _ = std::thread::Builder::new()
        .name("core-host-shutdown-watch".into())
        .spawn(|| {
            for (sleep_ms, total) in [(1500, "1,5"), (1000, "2,5")] {
                std::thread::sleep(Duration::from_millis(sleep_ms));
                log::warn!(
                    "fechamento: Shutdown há {total} s e o filho ainda está em: {}",
                    core_loader_desktop::stage::current()
                );
            }
        });
}

/// Diagnóstico de desempenho do loop do core, 1 linha por segundo no log.
/// Liga com `REEMU_PERF=1` (ou o antigo `REEMU_AUDIO_DEBUG=1`). Mede o que
/// as tarefas de desempenho do TASKS.md precisam pra decidir: regularidade
/// real entre frames, custo do `retro_run`, custo de mandar o frame pro pai
/// (anel + IPC) e quanto o pacing dorme vs. queima CPU em spin.
fn diag_enabled() -> bool {
    std::env::var_os("REEMU_PERF").is_some() || std::env::var_os("REEMU_AUDIO_DEBUG").is_some()
}

struct LoopDiag {
    since: Instant,
    last_frame_start: Option<Instant>,
    /// Intervalo entre o início de frames consecutivos, em ms.
    intervals: Vec<f32>,
    frames: u64,
    over_budget: u64,
    dup_frames: u64,
    busy: Duration,
    worst: Duration,
    send: Duration,
    send_worst: Duration,
    slept: Duration,
    spun: Duration,
    late: u64,
    audio_samples: u64,
}

impl Default for LoopDiag {
    fn default() -> Self {
        Self {
            since: Instant::now(),
            last_frame_start: None,
            intervals: Vec::with_capacity(128),
            frames: 0,
            over_budget: 0,
            dup_frames: 0,
            busy: Duration::ZERO,
            worst: Duration::ZERO,
            send: Duration::ZERO,
            send_worst: Duration::ZERO,
            slept: Duration::ZERO,
            spun: Duration::ZERO,
            late: 0,
            audio_samples: 0,
        }
    }
}

impl LoopDiag {
    fn frame_start(&mut self, now: Instant) {
        if let Some(prev) = self.last_frame_start {
            self.intervals
                .push(now.duration_since(prev).as_secs_f32() * 1000.0);
        }
        self.last_frame_start = Some(now);
    }

    fn record_frame(&mut self, took: Duration, budget: Duration, duped: bool) {
        self.frames += 1;
        self.busy += took;
        self.worst = self.worst.max(took);
        if took > budget {
            self.over_budget += 1;
        }
        if duped {
            self.dup_frames += 1;
        }
    }

    fn record_send(&mut self, took: Duration) {
        self.send += took;
        self.send_worst = self.send_worst.max(took);
    }

    fn record_pace(&mut self, p: &PaceStats) {
        self.slept += p.slept;
        self.spun += p.spun;
        if p.late {
            self.late += 1;
        }
    }

    fn maybe_report(&mut self, sample_rate: u32, budget: Duration) {
        let elapsed = self.since.elapsed();
        if elapsed.as_secs_f32() < 1.0 {
            return;
        }
        let secs = elapsed.as_secs_f32();
        let n = self.frames.max(1) as f32;
        let ms = |d: Duration| d.as_secs_f32() * 1000.0;
        let mut iv = std::mem::take(&mut self.intervals);
        iv.sort_by(f32::total_cmp);
        let pct = |p: f32| {
            iv.get(((iv.len() as f32 - 1.0) * p).round() as usize)
                .copied()
                .unwrap_or(0.0)
        };
        let expected = (sample_rate as f32 * secs * 2.0) as u64;
        log::info!(
            "perf core 1s: {:.1} fps (alvo {:.1}) | intervalo méd {:.2} p99 {:.2} máx {:.2} ms | \
             retro_run méd {:.2} pior {:.2} ms, {} acima do budget, {} sem frame novo | \
             envio méd {:.2} pior {:.2} ms | pacing: dormiu {:.0} ms, spin {:.1} ms \
             ({:.1}% de 1 CPU), {} atrasados | áudio {} amostras (esperado ~{})",
            self.frames as f32 / secs,
            1.0 / budget.as_secs_f32(),
            iv.iter().sum::<f32>() / iv.len().max(1) as f32,
            pct(0.99),
            iv.last().copied().unwrap_or(0.0),
            ms(self.busy) / n,
            ms(self.worst),
            self.over_budget,
            self.dup_frames,
            ms(self.send) / n,
            ms(self.send_worst),
            ms(self.slept),
            ms(self.spun),
            self.spun.as_secs_f32() / secs * 100.0,
            self.late,
            self.audio_samples,
            expected,
        );
        // Readback de CPU do HW render GL (fase A0 do TASKS, "GPU dos cores
        // no Windows"): já está dentro do `retro_run` acima; aqui separado
        // em espera da GPU, leitura e inversão das linhas.
        if let Some(rb) = core_loader_desktop::readback_stats::take() {
            let k = rb.frames as f32;
            log::info!(
                "perf readback 1s: {} quadros, {:.1} MB/quadro | glFinish méd {:.2} ms | \
                 glReadPixels méd {:.2} ms | flip CPU méd {:.2} ms | pior quadro {:.2} ms",
                rb.frames,
                rb.bytes as f32 / k / 1_048_576.0,
                ms(rb.finish) / k,
                ms(rb.read) / k,
                ms(rb.flip) / k,
                ms(rb.worst),
            );
        }
        #[cfg(windows)]
        if let Some(d3d) = core_loader_desktop::take_d3d11_stats() {
            let k = d3d.frames.max(1) as f32;
            log::info!(
                "perf D3D11 1s: {} quadros ({} sem cópia pela CPU, {} descartados) | \
                 Map (espera da GPU) méd {:.2} ms | \
                 cópia CPU méd {:.2} ms | pior quadro {:.2} ms | erros de depuração {}",
                d3d.frames,
                d3d.shared,
                d3d.dropped,
                ms(d3d.map_wait) / k,
                ms(d3d.copy) / k,
                ms(d3d.worst),
                d3d.debug_errors,
            );
        }
        #[cfg(windows)]
        if let Some(d3d) = core_loader_desktop::take_d3d12_stats() {
            let k = d3d.frames.max(1) as f32;
            log::info!(
                "perf D3D12 1s: {} quadros | espera da fence méd {:.2} ms | \
                 cópia CPU méd {:.2} ms | pior quadro {:.2} ms | erros de depuração {}",
                d3d.frames,
                ms(d3d.map_wait) / k,
                ms(d3d.copy) / k,
                ms(d3d.worst),
                d3d.debug_errors,
            );
        }
        let last = self.last_frame_start;
        *self = Self::default();
        self.last_frame_start = last;
    }
}

fn run(channel: Channel, rx: Receiver<ToChild>) {
    let mut core: Option<DesktopCore> = None;
    let mut rewind = RewindController::default();
    let mut ra: Option<achievements::LiveRuntime> = None;
    let mut ra_mem_gen = 0u64;
    let mut ring: Option<core_ipc::FrameRing> = None;
    let mut frame_slot = 0u32;
    let mut paused = false;
    let mut core_sample_rate = 32_000u32;
    let mut pacer = Pacer::new(Duration::from_micros(16_667));
    let mut diag = diag_enabled().then(LoopDiag::default);
    // Tarefa A4: ritmo do core casado com o do monitor (`RateMatch`).
    // `REEMU_VSYNC_PACING=0` desliga (sempre o período do core).
    let rate_match_enabled = std::env::var("REEMU_VSYNC_PACING").map_or(true, |v| v.trim() != "0");
    let mut rate = RateMatch::new(pacer.budget());
    // Netplay: o jogo aberto (a config da partida sai dele), o socket do
    // `NetplayPrepare` à espera do par e, do `NetplayPeer` ao fim, a partida.
    let mut game: Option<OpenGame> = None;
    let mut prepared: Option<Prepared> = None;
    let mut netplay: Option<NetplayHost> = None;
    let mut pinned_sram = PinnedSram::default();

    loop {
        core_loader_desktop::stage::set(core_loader_desktop::stage::Stage::Message);
        // `None`: nenhuma mensagem agora, roda um frame. Canal fechado (pai
        // sumiu/morreu): nada mais a fazer, ninguém vai ler o que a gente
        // mandar; sai em vez de girar pra sempre como órfão. Uma leitura só
        // por volta, para não engolir uma mensagem que chegue entre duas.
        let msg = if core.is_none() {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => break,
            }
        } else if netplay.is_some() {
            // A partida nunca bloqueia: o motor precisa do período inteiro,
            // inclusive pausado, para drenar o link e mandar o Ping.
            match rx.try_recv() {
                Ok(m) => Some(m),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        } else if paused {
            if ra.is_some() {
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(m) => Some(m),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if let (Some(rt), Some(c)) = (ra.as_mut(), core.as_mut()) {
                            let drain = rt.idle();
                            flush_ra_drain(&channel, c, &mut rewind, drain);
                        }
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match rx.recv() {
                    Ok(m) => Some(m),
                    Err(_) => break,
                }
            }
        } else {
            match rx.try_recv() {
                Ok(m) => Some(m),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        };

        let Some(msg) = msg else {
            if netplay.is_some() {
                if let Some(c) = core.as_mut() {
                    let mut out = FrameOut {
                        channel: &channel,
                        ring: ring.as_ref(),
                        frame_slot: &mut frame_slot,
                        sample_rate: &mut core_sample_rate,
                    };
                    run_netplay_frame(
                        &mut netplay,
                        c,
                        &mut out,
                        &mut pacer,
                        &mut rate,
                        &mut paused,
                        &mut pinned_sram,
                    );
                }
                continue;
            }
            run_one_frame(
                &mut core,
                &mut rewind,
                &mut ra,
                &mut ra_mem_gen,
                &channel,
                &mut ring,
                &mut frame_slot,
                &mut core_sample_rate,
                &mut pacer,
                &mut rate,
                &mut diag,
            );
            continue;
        };

        if let Some(host) = netplay.as_mut() {
            if handle_during_match(
                host,
                core.as_ref(),
                &channel,
                &pinned_sram,
                &mut paused,
                &msg,
            ) {
                continue;
            }
        }

        match msg {
            ToChild::Load {
                core_id,
                rom_path,
                cores_dir,
                system_dir,
                save_dir,
                initial_option_values,
                initial_save_ram,
                dmabuf_modifiers,
                vk_interop,
                vulkan_in_child,
            } => {
                close_match(
                    &mut netplay,
                    core.as_mut(),
                    &channel,
                    &mut pacer,
                    &rate,
                    &mut pinned_sram,
                );
                pinned_sram = PinnedSram::default();
                prepared = None;
                game = None;
                ra = None;
                core = None; // não deveria haver um core já — o pai mata e sobe de novo a cada troca.
                core_loader_desktop::set_dmabuf_import_modifiers(dmabuf_modifiers);
                core_loader_desktop::set_vk_interop(vk_interop.map(|b| *b));
                core_loader_desktop::silence_core_stdout();
                core_loader_desktop::set_pending_core_option_values(initial_option_values);
                rewind.clear();
                let opened = OpenGame {
                    core_id: core_id.clone(),
                    rom_path: rom_path.clone(),
                    cores_dir: cores_dir.clone(),
                    system_dir: system_dir.clone(),
                };
                let mut loader = DesktopCoreLoader::new(cores_dir, system_dir, save_dir);
                if vulkan_in_child {
                    // C3: o core Vulkan roda aqui, com device próprio.
                    loader = loader.vulkan_in_child();
                }
                match loader.open_core(&CoreId(core_id.clone()), &rom_path) {
                    Ok(mut c) => {
                        let restored = initial_save_ram.map(|bytes| {
                            let ok = c.restore_save_ram(&bytes);
                            if ok {
                                log::info!("save RAM restaurada ({} bytes)", bytes.len());
                            } else {
                                log::warn!("save RAM ignorada (tamanho não bate)");
                            }
                            ok
                        });

                        // O GW monta a tela do simulador no primeiro retro_run.
                        // Restaura a SRAM antes da inicialização e usa a geometria
                        // resultante para dimensionar o anel de vídeo.
                        if core_id == "gw_libretro" && c.next_frame().is_none() {
                            let _ = channel.send(
                                &ToParent::Loaded(Err(
                                    "O GW não conseguiu iniciar o simulador.".into()
                                )),
                                &[],
                            );
                            continue;
                        }

                        let av = c.system_av_info();
                        let fps = av.timing.fps.max(1.0);
                        pacer.set_budget(Duration::from_secs_f64(1.0 / fps));
                        rate.set_core_budget(pacer.budget());
                        core_sample_rate = (av.timing.sample_rate.round() as u32).max(1);
                        log::info!(
                            "core {core_id}: fps={:.3} sample_rate={:.0} Hz",
                            fps,
                            av.timing.sample_rate
                        );

                        let max_w = av.geometry.max_width.max(av.geometry.base_width).max(1);
                        let max_h = av.geometry.max_height.max(av.geometry.base_height).max(1);
                        let slot_size = (max_w * max_h * 4) as usize;
                        #[cfg(unix)]
                        let new_ring = core_ipc::FrameRing::create(slot_size);
                        #[cfg(windows)]
                        let new_ring = core_ipc::FrameRing::create(&channel, slot_size);
                        let new_ring = match new_ring {
                            Ok(r) => r,
                            Err(e) => {
                                let _ = channel.send(
                                    &ToParent::Loaded(Err(format!("anel de frame: {e}"))),
                                    &[],
                                );
                                continue;
                            }
                        };
                        // Unix: o memfd do anel vai junto via `SCM_RIGHTS`.
                        // Windows: o anel já é nomeado (derivado do nome do
                        // pipe, ver `core_ipc::shm_ring_win`) — o pai abre
                        // pelo mesmo nome, nada extra viaja na mensagem.
                        // Opções que o core fixou no load (o MAC do PPSSPP)
                        // chegam ao pai antes da resposta do load.
                        forward_core_set_options(&channel);
                        let _ = channel.send(
                            &ToParent::ExtractedContentPath(
                                c.extracted_rom_path().map(std::path::Path::to_path_buf),
                            ),
                            &[],
                        );
                        let _ = channel.send(
                            &ToParent::SerializationQuirks(
                                core_loader_desktop::serialization_quirks(),
                            ),
                            &[],
                        );
                        #[cfg(unix)]
                        let _ = channel.send(&ToParent::Loaded(Ok(av)), &[new_ring.fd()]);
                        #[cfg(windows)]
                        let _ = channel.send(&ToParent::Loaded(Ok(av)), &[]);
                        let _ = channel.send(&ToParent::SaveRamRestored(restored), &[]);
                        ring = Some(new_ring);
                        frame_slot = 0;
                        paused = false;
                        diag = diag_enabled().then(LoopDiag::default);
                        game = Some(opened);
                        core = Some(c);
                    }
                    Err(e) => {
                        let _ = channel.send(&ToParent::Loaded(Err(e.to_string())), &[]);
                    }
                }
            }
            ToChild::SetPaused(p) => {
                if p && !paused {
                    if let Some(Err(frames_remaining)) = ra.as_mut().map(|rt| rt.check_can_pause())
                    {
                        let _ = channel.send(
                            &ToParent::PausedAck {
                                applied: false,
                                frames_remaining,
                            },
                            &[],
                        );
                        continue;
                    }
                }
                if p {
                    rewind.set_rewinding(false);
                }
                if paused != p {
                    if let Some(c) = core.as_mut() {
                        c.reset_frame_time();
                    }
                }
                paused = p;
                if !p {
                    pacer.reset();
                }
                let _ = channel.send(
                    &ToParent::PausedAck {
                        applied: true,
                        frames_remaining: 0,
                    },
                    &[],
                );
            }
            ToChild::SetCheats(cheats) => {
                if let Some(c) = core.as_mut() {
                    c.set_cheats(&cheats);
                }
            }
            ToChild::ConfigureRewind {
                enabled,
                budget_bytes,
                stride,
            } => {
                rewind.configure(enabled, budget_bytes, stride);
            }
            ToChild::SetRewinding(active) => {
                rewind.set_rewinding(active);
            }
            ToChild::ClearRewind => {
                rewind.clear();
            }
            ToChild::SaveState => {
                let bytes =
                    core.as_mut()
                        .and_then(|c| c.serialize_state())
                        .map(|b| match ra.as_ref() {
                            Some(rt) => rt.pack_save_state(b),
                            None => b,
                        });
                let _ = channel.send(&ToParent::SaveStateResult(bytes), &[]);
            }
            ToChild::RestoreState(data) => {
                let (core_bytes, progress) = achievements::unpack_state_with_progress(&data);
                let ok = core
                    .as_mut()
                    .map(|c| c.restore_state(core_bytes))
                    .unwrap_or(false);
                if ok {
                    rewind.clear();
                    if let Some(rt) = ra.as_mut() {
                        rt.restore_progress(progress);
                    }
                }
                let _ = channel.send(&ToParent::RestoreStateResult(ok), &[]);
            }
            ToChild::GetSaveRam => {
                let bytes = pinned_sram.reply(|| core.as_ref().and_then(|c| c.save_ram()));
                let _ = channel.send(&ToParent::SaveRamResult(bytes), &[]);
            }
            ToChild::SetSaveRam(bytes) => {
                if let Some(c) = core.as_mut() {
                    c.restore_save_ram(&bytes);
                }
            }
            ToChild::Input { ports } => {
                apply_input(&ports);
            }
            ToChild::SetCoreOption { key, value } => {
                let ok = core_loader_desktop::set_core_option(&key, &value);
                let _ = channel.send(&ToParent::SetCoreOptionResult(ok), &[]);
            }
            ToChild::GetCoreOptions => {
                let _ = channel.send(
                    &ToParent::CoreOptionsSnapshot {
                        schema: core_loader_desktop::core_options(),
                        values: core_loader_desktop::core_option_values(),
                    },
                    &[],
                );
            }
            ToChild::DisplayPeriod { period_ns } => {
                if rate_match_enabled && core.is_some() {
                    let period = Duration::from_nanos(period_ns);
                    let (budget, change) = rate.on_display_period(period);
                    pacer.set_period(budget);
                    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
                    match change {
                        Some(true) => log::info!(
                            "ritmo: casado com o monitor ({:.3} ms por quadro; core pede {:.3} ms)",
                            ms(period),
                            ms(rate.core_budget())
                        ),
                        Some(false) => log::info!(
                            "ritmo: monitor ({:.3} ms) longe do core ({:.3} ms) — relógio do core",
                            ms(period),
                            ms(budget)
                        ),
                        None => {}
                    }
                }
            }
            ToChild::InteropImages {
                width,
                height,
                dedicated,
                images,
                image_flags,
                image_usage,
            } => {
                // B3: quem pediu (o contexto GL ou o apresentador Vulkan)
                // importa no próximo quadro e fica dono dos handles. Um anel
                // novo substitui o anterior.
                log::info!(
                    "anel compartilhado recebido — {} imagem(ns) {width}x{height}, dedicada={dedicated}",
                    images.len()
                );
                core_loader_desktop::offer_interop_images(Some(
                    core_loader_desktop::InteropOffer {
                        width,
                        height,
                        dedicated,
                        image_flags,
                        image_usage,
                        images: images
                            .iter()
                            .map(|i| core_loader_desktop::OfferedImage {
                                memory: i.handle,
                                alloc_size: i.alloc_size,
                                done_sem: i.done_sem,
                                free_sem: i.free_sem,
                                memory_type: i.memory_type,
                            })
                            .collect(),
                    },
                ));
            }
            ToChild::InteropSlotFree { slot } => core_loader_desktop::interop_slot_freed(slot),
            ToChild::D3d11InteropReady { width, height } => {
                log::info!("Direct3D: o app importou o anel {width}x{height}");
                // Só um dos dois tem anel aberto; o outro ignora.
                #[cfg(windows)]
                {
                    core_loader_desktop::d3d11_ring_accepted(width, height);
                    core_loader_desktop::d3d12_ring_accepted(width, height);
                }
            }
            ToChild::InitAchievements(cfg) => {
                if let Some(c) = core.as_mut() {
                    ra_mem_gen = c.memory_map_generation();
                    let descs = memory_descriptors_for_ra(c);
                    let mem = unsafe {
                        achievements::LibretroMemory::init(cfg.console_id, &descs, |id| {
                            c.core_memory_region(id)
                        })
                    };
                    match achievements::LiveRuntime::start(*cfg, mem) {
                        Ok((rt, drain)) => {
                            flush_ra_drain(&channel, c, &mut rewind, drain);
                            ra = Some(rt);
                        }
                        Err(e) => {
                            let _ = channel
                                .send(&ToParent::Warn(format!("RetroAchievements: {e}")), &[]);
                        }
                    }
                }
            }
            ToChild::RaHttpResponse {
                request_id,
                status_code,
                body,
            } => {
                if let (Some(rt), Some(c)) = (ra.as_mut(), core.as_mut()) {
                    let mut drain = rt.on_http_response(request_id, status_code, &body);
                    skip_ra_reset_in_match(&mut drain, netplay.is_some());
                    flush_ra_drain(&channel, c, &mut rewind, drain);
                }
            }
            ToChild::NetplayPrepare {
                session_id,
                role,
                system,
                buttons,
                ..
            } => {
                if netplay.is_some() {
                    warn_netplay(&channel, "NetplayPrepare com a partida já conectada");
                } else {
                    let ask = MatchRequest {
                        session_id,
                        role,
                        system,
                        buttons,
                    };
                    prepared = netplay_prepare(&channel, core.as_ref(), game.as_ref(), ask);
                }
            }
            ToChild::NetplayPeer { candidates, .. } => {
                if netplay.is_some() {
                    log::debug!("netplay: candidatos a mais ignorados, a partida já conectou");
                } else {
                    netplay = netplay_connect(&channel, core.as_mut(), &mut prepared, &candidates);
                    if netplay.is_some() {
                        // D216: do handshake ao fim, o período do core.
                        pacer.set_period(rate.core_budget());
                    }
                }
            }
            ToChild::NetplayStart {
                input_delay,
                local_port,
            } => match netplay.as_mut() {
                Some(host) => {
                    netplay_start(host, core.as_mut(), &mut rewind, input_delay, local_port)
                }
                None => warn_netplay(&channel, "NetplayStart sem partida conectada"),
            },
            ToChild::NetplaySetInputDelay(frames) => match netplay.as_mut() {
                Some(host) => host.set_input_delay(frames),
                None => warn_netplay(&channel, "NetplaySetInputDelay sem partida"),
            },
            // Com a partida conectada, o `handle_during_match` já tratou.
            ToChild::NetplayPause(_) => warn_netplay(&channel, "NetplayPause sem partida"),
            ToChild::NetplayStop { reason } => {
                log::info!("netplay: o app encerrou a partida ({reason:?})");
                prepared = None;
                close_match(
                    &mut netplay,
                    core.as_mut(),
                    &channel,
                    &mut pacer,
                    &rate,
                    &mut pinned_sram,
                );
            }
            ToChild::Shutdown => break,
        }
    }
    // `Shutdown` ou pai sumido no meio da partida: o `Bye` sai e a SRAM do
    // convidado volta ao core antes de ele descarregar.
    close_match(
        &mut netplay,
        core.as_mut(),
        &channel,
        &mut pacer,
        &rate,
        &mut pinned_sram,
    );
    drop(ra);
    core_loader_desktop::offer_interop_images(None);
    // `core` dropa aqui (se ainda `Some`) → `DesktopCore::Drop` faz o
    // teardown libretro/GL. O processo sai logo em seguida de qualquer jeito
    // — não importa mais se esse teardown deixa estado global sujo.
}

/// O que o `Load` abriu: a [`NetplayConfig`] sai daqui no `NetplayPrepare`.
struct OpenGame {
    core_id: String,
    rom_path: String,
    cores_dir: PathBuf,
    system_dir: PathBuf,
}

/// O que o pai pediu no `NetplayPrepare`; o resto da config vem do jogo aberto.
struct MatchRequest {
    session_id: String,
    role: Role,
    system: String,
    buttons: u16,
}

/// Do `NetplayPrepare` ao `NetplayPeer`: o socket aberto, cujo endereço já foi
/// ao pai, e a config da partida.
struct Prepared {
    socket: BoundLoopback,
    cfg: NetplayConfig,
}

/// Para onde vão a imagem e o som do frame ao vivo da partida.
struct FrameOut<'a> {
    channel: &'a Channel,
    ring: Option<&'a core_ipc::FrameRing>,
    frame_slot: &'a mut u32,
    sample_rate: &'a mut u32,
}

/// D214 depois do fim: a SRAM própria do convidado que o core recusou de
/// volta ([`NetplayHost::take_unrestored_sram`]). Enquanto ela existe, o
/// `GetSaveRam` responde com ela, dentro ou fora de outra partida, até o
/// próximo `Load`: sem isso, o próximo flush do pai gravaria no `.srm` do
/// convidado a SRAM que ficou no core, a do host.
#[derive(Default)]
struct PinnedSram(Option<Vec<u8>>);

impl PinnedSram {
    /// Guarda a SRAM que não voltou ao core. A primeira fica: numa partida
    /// seguinte, a "própria" que o anfitrião guardou já era a do host
    /// anterior.
    fn pin(&mut self, unrestored: Option<Vec<u8>>) {
        if self.0.is_none() {
            self.0 = unrestored;
        }
    }

    /// A resposta do `GetSaveRam`: a guardada, se houver; senão a de sempre
    /// (`current`, só chamada nesse caso).
    fn reply(&self, current: impl FnOnce() -> Option<Vec<u8>>) -> Option<Vec<u8>> {
        self.0.clone().or_else(current)
    }
}

/// Resposta das trancas da partida.
const MATCH_LOCK: &str = "indisponível durante a partida online";

fn send_netplay_event(channel: &Channel, event: NetplayEvent) {
    let _ = channel.send(&ToParent::NetplayEvent(event), &[]);
}

fn warn_netplay(channel: &Channel, what: &str) {
    let _ = channel.send(&ToParent::Warn(format!("netplay: {what}")), &[]);
}

/// `NetplayPrepare`. Sem jogo aberto, só o `NeedsLoad`, vazio (o fluxo do
/// convidado sem o jogo é do plano 4). Com jogo, monta a config da partida,
/// abre o socket do link de loopback e manda o endereço dele em
/// `NetplayLocal` (o PR 4 troca o loopback pelo transporte de verdade).
fn netplay_prepare(
    channel: &Channel,
    core: Option<&DesktopCore>,
    game: Option<&OpenGame>,
    ask: MatchRequest,
) -> Option<Prepared> {
    let (Some(core), Some(game)) = (core, game) else {
        send_netplay_event(
            channel,
            NetplayEvent::NeedsLoad {
                options: Vec::new(),
                manifest: Box::new(empty_manifest()),
                rom_bytes: None,
            },
        );
        return None;
    };
    let cfg = match_config(core, game, ask);
    match LoopbackLink::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))) {
        Ok((socket, addr)) => {
            let _ = channel.send(
                &ToParent::NetplayLocal {
                    fingerprint: String::new(),
                    candidates: vec![addr.to_string()],
                },
                &[],
            );
            Some(Prepared { socket, cfg })
        }
        Err(e) => {
            send_netplay_event(channel, NetplayEvent::Error(format!("netplay: {e}")));
            None
        }
    }
}

/// A config da partida: o pedido do pai, o jogo aberto e o core como está
/// agora (timing, quirks, opções). As opções são lidas de novo no
/// `NetplayPeer` ([`netplay_connect`]).
fn match_config(core: &DesktopCore, game: &OpenGame, ask: MatchRequest) -> NetplayConfig {
    let timing = core.system_av_info().timing;
    // O manifesto leva o hash da ROM, não o do .zip/.7z que a continha.
    let rom_path = core.extracted_rom_path().map_or_else(
        || game.rom_path.clone(),
        |path| path.to_string_lossy().into_owned(),
    );
    // Versão vazia nos dois lados compara igual; diferente, o motor só avisa.
    let library_version = core_loader_desktop::core_version(&game.cores_dir, &game.core_id)
        .unwrap_or_else(|| {
            log::warn!(
                "netplay: sem a versão do core {}; o Hello vai sem ela",
                game.core_id
            );
            String::new()
        });
    NetplayConfig {
        role: ask.role,
        session_id: ask.session_id,
        system: ask.system,
        buttons: ask.buttons,
        core_id: game.core_id.clone(),
        library_version,
        rom_path,
        system_dir: game.system_dir.clone(),
        fps: timing.fps,
        sample_rate: timing.sample_rate,
        quirks: core_loader_desktop::serialization_quirks(),
        options: core_options_now(),
    }
}

/// As opções do core agora, em ordem de chave.
fn core_options_now() -> Vec<(String, String)> {
    let mut options: Vec<(String, String)> = core_loader_desktop::core_option_values()
        .into_iter()
        .collect();
    options.sort();
    options
}

/// `NetplayPeer`: liga o socket do `NetplayPrepare` ao primeiro candidato que
/// serve e sobe o anfitrião, que já começa o handshake. Sem candidato que
/// sirva, o socket fica à espera de outro `NetplayPeer`.
///
/// As opções do core são lidas de novo aqui, e não só no `NetplayPrepare`: no
/// modo manual os dois passos ficam minutos separados, e o jogador ou o
/// próprio core (`SET_VARIABLE`) podem trocar uma opção nesse meio tempo, que
/// não é tranca (a partida ainda nem existe). O host manda ao convidado as que
/// o core roda quando o handshake começa, e o convidado volta, no fim, às
/// últimas que escolheu. Daqui em diante o `SetCoreOption` é recusado.
///
/// Só para teste, lê aqui `REEMU_NETPLAY_TEST_DROP_AFTER` ([`LinkCut`]).
fn netplay_connect(
    channel: &Channel,
    core: Option<&mut DesktopCore>,
    prepared: &mut Option<Prepared>,
    candidates: &[String],
) -> Option<NetplayHost> {
    let Some(peer) = parse_candidates(candidates).into_iter().next() else {
        send_netplay_event(
            channel,
            NetplayEvent::Error("netplay: nenhum candidato do outro jogador serve".into()),
        );
        return None;
    };
    let (Some(core), Some(Prepared { socket, mut cfg })) = (core, prepared.take()) else {
        send_netplay_event(
            channel,
            NetplayEvent::Error("netplay: NetplayPeer sem NetplayPrepare".into()),
        );
        return None;
    };
    cfg.options = core_options_now();
    let cut = LinkCut::from_env().unwrap_or_else(|why| {
        log::warn!("netplay: {why}");
        warn_netplay(channel, &why);
        None
    });
    let switch = cut.as_ref().map(LinkCut::switch);
    let host = socket
        .connect(peer, None, switch)
        .map_err(|e| format!("netplay: {e}"))
        .and_then(|link| NetplayHost::new(cfg, link, cut, core));
    match host {
        Ok(host) => {
            send_netplay_event(channel, NetplayEvent::Connected);
            Some(host)
        }
        Err(e) => {
            send_netplay_event(channel, NetplayEvent::Error(e));
            None
        }
    }
}

/// `NetplayStart`: abre o portão da partida e tira dela o que vinha de antes,
/// que seria diferente nos dois lados: o rewind (desligado e limpo), os cheats
/// (zerados; o `SetCheats` já está trancado desde o `NetplayPeer`) e o input.
/// O motor escreve só os botões das portas 0 e 1 a cada frame; o analógico e
/// as portas 2 e 3 ficariam com o que estava apertado antes.
fn netplay_start(
    host: &mut NetplayHost,
    core: Option<&mut DesktopCore>,
    rewind: &mut RewindController,
    input_delay: Option<u8>,
    local_port: u8,
) {
    host.start(input_delay, local_port);
    rewind.configure(false, 0, 0);
    rewind.clear();
    if let Some(core) = core {
        core.set_cheats(&[]);
    }
    core_loader_desktop::retropad().clear();
    core_loader_desktop::analog().clear();
}

/// Mensagens do pai que mudam com a partida ativa (do `NetplayPeer` ao fim).
/// O `Input` vira o input local do motor, sem `apply_input` (o
/// `set_local_input` deixa só os botões verificados do core, R1). O `SetPaused`
/// (pausa do jogador) e o `NetplayPause` (comando de netplay) são a mesma
/// pausa: a do motor, que vale nos dois lados, guardada num `paused` só, que
/// também segue a pausa e a retomada do outro jogador ([`run_netplay_frame`]).
/// Antes do início o motor não pausa, e o [`run_netplay_frame`] a aplica na
/// entrada; o laço a honra depois do fim. O `GetSaveRam` do convidado devolve
/// a SRAM própria (D214), e a guardada de uma partida anterior, se houver
/// ([`PinnedSram`]). As trancas recusam o que mudaria o jogo de um lado só (o
/// `InitAchievements` também: o RA se arma antes ou depois da partida; e o
/// `SetSaveRam`, que nenhum pai manda hoje e não tem resposta), e o
/// `DisplayPeriod` é ignorado (D216). `true` se a mensagem acabou aqui.
fn handle_during_match(
    host: &mut NetplayHost,
    core: Option<&DesktopCore>,
    channel: &Channel,
    pinned_sram: &PinnedSram,
    paused: &mut bool,
    msg: &ToChild,
) -> bool {
    let reply = match msg {
        ToChild::Input { ports } => {
            host.set_local_input(ports[0].joypad_mask);
            return true;
        }
        ToChild::SetPaused(on) => {
            host.set_paused(*on);
            *paused = *on;
            ToParent::PausedAck {
                applied: true,
                frames_remaining: 0,
            }
        }
        ToChild::NetplayPause(on) => {
            host.set_paused(*on);
            *paused = *on;
            return true;
        }
        ToChild::GetSaveRam => {
            ToParent::SaveRamResult(pinned_sram.reply(|| core.and_then(|c| host.disk_save_ram(c))))
        }
        ToChild::SaveState => ToParent::SaveStateResult(None),
        ToChild::RestoreState(_) => ToParent::RestoreStateResult(false),
        ToChild::SetCoreOption { .. } => {
            let _ = channel.send(&ToParent::Warn(MATCH_LOCK.into()), &[]);
            ToParent::SetCoreOptionResult(false)
        }
        ToChild::SetCheats(_)
        | ToChild::ConfigureRewind { .. }
        | ToChild::SetRewinding(_)
        | ToChild::ClearRewind
        | ToChild::SetSaveRam(_)
        | ToChild::InitAchievements(_) => ToParent::Warn(MATCH_LOCK.into()),
        ToChild::DisplayPeriod { .. } => return true,
        _ => return false,
    };
    let _ = channel.send(&reply, &[]);
    true
}

/// Um período com a partida ativa, no lugar de [`run_one_frame`]: o motor
/// decide o que o core roda ([`NetplayHost::frame`]); o frame ao vivo vai ao
/// pai como no jogo normal e o `Pacer` anda no período do core, esticado pela
/// deriva (D216). Sem frame ao vivo (handshake, pausa, stall), só espera o
/// período. No fim, o laço volta ao jogo normal.
fn run_netplay_frame(
    netplay: &mut Option<NetplayHost>,
    core: &mut DesktopCore,
    out: &mut FrameOut<'_>,
    pacer: &mut Pacer,
    rate: &mut RateMatch,
    paused: &mut bool,
    pinned_sram: &mut PinnedSram,
) {
    let Some(host) = netplay.as_mut() else { return };
    if let Some(t) = core.take_av_update() {
        // O mesmo nos dois lados: o core muda o timing no mesmo frame.
        let fps = t.fps.max(1.0);
        pacer.set_budget(Duration::from_secs_f64(1.0 / fps));
        rate.set_core_budget(pacer.budget());
        *out.sample_rate = (t.sample_rate.round() as u32).max(1);
        log::info!(
            "timing atualizado na partida: fps={fps:.3} sample_rate={} Hz",
            out.sample_rate
        );
    }
    core_loader_desktop::stage::set(core_loader_desktop::stage::Stage::RunFrame);
    let channel = out.channel;
    let mut entered = false;
    let outcome = host.frame(core, &mut |event| {
        match event {
            NetplayEvent::Running { .. } => entered = true,
            // A pausa do motor é uma só para os dois jogadores: quando o outro
            // pausa ou retoma, o `paused` guardado segue, o pai faz o mesmo
            // com a sessão e o áudio ao receber o `PeerPaused`, e o laço sai
            // da partida no estado que o pai viu por último.
            NetplayEvent::PeerPaused(on) => *paused = on,
            _ => {}
        }
        send_netplay_event(channel, event);
    });
    // O motor ignora a pausa antes da partida; a que o pai pediu entre o
    // `Connected` e o início vale aqui, na entrada.
    if entered && *paused {
        host.set_paused(true);
    }
    match outcome {
        FrameOutcome::Live {
            frame,
            audio,
            slowdown,
        } => {
            forward_core_set_options(channel);
            core_loader_desktop::stage::set(core_loader_desktop::stage::Stage::Send);
            if let (Some(frame), Some(ring)) = (frame, out.ring) {
                if let Some(buf) = send_frame(channel, ring, out.frame_slot, frame) {
                    core.recycle_frame_buffer(buf);
                }
            }
            if !audio.is_empty() {
                let _ = channel.send(
                    &ToParent::AudioBatch {
                        samples: audio,
                        sample_rate: *out.sample_rate,
                    },
                    &[],
                );
            }
            pacer.set_period(netplay_period(rate.core_budget(), slowdown));
        }
        FrameOutcome::Stalled => {}
        FrameOutcome::Ended(reason) => {
            return match_ended(netplay, core, channel, pacer, rate, reason, pinned_sram);
        }
    }
    core_loader_desktop::stage::set(core_loader_desktop::stage::Stage::Pace);
    pacer.pace();
}

/// Encerra a partida ativa, se houver, pelo `leave` (`NetplayStop`, `Load`,
/// `Shutdown`): o `Bye` sai e a SRAM do convidado volta ao core antes de o
/// anfitrião cair, e o pai recebe o `Ended`.
fn close_match(
    netplay: &mut Option<NetplayHost>,
    core: Option<&mut DesktopCore>,
    channel: &Channel,
    pacer: &mut Pacer,
    rate: &RateMatch,
    pinned_sram: &mut PinnedSram,
) {
    let (Some(host), Some(core)) = (netplay.as_mut(), core) else {
        return;
    };
    let reason = host.close(core, &mut |event| send_netplay_event(channel, event));
    match_ended(netplay, core, channel, pacer, rate, reason, pinned_sram);
}

/// Fim da partida, por qualquer caminho: o pai recebe o `Ended` e só depois o
/// anfitrião cai (o link fecha, com o `Bye` já na fila), deixando com o laço a
/// SRAM própria do convidado que o core recusou de volta ([`PinnedSram`]). O
/// laço volta ao jogo normal: o `Input` volta ao `apply_input`, o `Pacer` ao
/// período do core (o `RateMatch` volta no próximo `DisplayPeriod`) e o
/// relógio de parede do core recomeça, como na volta da pausa.
fn match_ended(
    netplay: &mut Option<NetplayHost>,
    core: &mut DesktopCore,
    channel: &Channel,
    pacer: &mut Pacer,
    rate: &RateMatch,
    reason: EndReason,
    pinned_sram: &mut PinnedSram,
) {
    log::info!("netplay: partida encerrada ({reason:?})");
    send_netplay_event(channel, NetplayEvent::Ended { reason });
    let unrestored = netplay
        .take()
        .and_then(|mut host| host.take_unrestored_sram());
    if unrestored.is_some() {
        log::warn!(
            "netplay: o .srm deste lado fica com a SRAM própria guardada até o próximo Load"
        );
    }
    pinned_sram.pin(unrestored);
    core.reset_frame_time();
    pacer.set_period(rate.core_budget());
}

/// Maior fração que o controle de deriva do motor pede (`netplay::drift`).
const MAX_SLOWDOWN: f32 = 0.02;

/// Período do `Pacer` durante a partida (D216): o do core (`budget`, 1/fps,
/// nunca o do monitor), esticado pela fração de deriva do motor. A deriva só
/// desacelera: fora de 0 a [`MAX_SLOWDOWN`] trava na ponta mais perto, e NaN vale 0.
fn netplay_period(budget: Duration, slowdown: f32) -> Duration {
    let slowdown = if slowdown.is_nan() {
        0.0
    } else {
        slowdown.clamp(0.0, MAX_SLOWDOWN)
    };
    budget + budget.mul_f64(f64::from(slowdown))
}

/// Nomes dos botões num `joypad_mask` (bit = id libretro), pro
/// `REEMU_INPUT_DEBUG`.
fn mask_names(mask: u16) -> String {
    const NAMES: [&str; 16] = [
        "B", "Y", "Select", "Start", "Cima", "Baixo", "Esq", "Dir", "A", "X", "L1", "R1", "L2",
        "R2", "L3", "R3",
    ];
    let v: Vec<&str> = (0..16)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| NAMES[i])
        .collect();
    if v.is_empty() {
        "(nada)".into()
    } else {
        v.join("+")
    }
}

fn apply_input(ports: &[PortInput; 4]) {
    static DEBUG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let debug = *DEBUG.get_or_init(|| std::env::var_os("REEMU_INPUT_DEBUG").is_some());
    let pad = core_loader_desktop::retropad();
    let analog = core_loader_desktop::analog();
    for (port, input) in ports.iter().enumerate() {
        // Diagnóstico: o que o core VAI ver nesta porta (botões + analógico
        // esquerdo), só quando muda.
        if debug && pad.mask(port) != input.joypad_mask {
            log::info!(
                "entrada porta {}: {} (analógico esq {:?})",
                port + 1,
                mask_names(input.joypad_mask),
                input.sticks[0]
            );
        }
        pad.set_mask(port, input.joypad_mask);
        analog.set_stick(port, 0, input.sticks[0].0, input.sticks[0].1);
        analog.set_stick(port, 1, input.sticks[1].0, input.sticks[1].1);
        analog.set_triggers(port, input.triggers.0, input.triggers.1);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_one_frame(
    core: &mut Option<DesktopCore>,
    rewind: &mut RewindController,
    ra: &mut Option<achievements::LiveRuntime>,
    ra_mem_gen: &mut u64,
    channel: &Channel,
    ring: &mut Option<core_ipc::FrameRing>,
    frame_slot: &mut u32,
    core_sample_rate: &mut u32,
    pacer: &mut Pacer,
    rate: &mut RateMatch,
    diag: &mut Option<LoopDiag>,
) {
    let Some(c) = core.as_mut() else { return };

    if let Some(t) = c.take_av_update() {
        let fps = t.fps.max(1.0);
        pacer.set_budget(Duration::from_secs_f64(1.0 / fps));
        // fps novo: volta ao período do core até o próximo do monitor.
        rate.set_core_budget(pacer.budget());
        *core_sample_rate = (t.sample_rate.round() as u32).max(1);
        log::info!(
            "timing atualizado em runtime: fps={:.3} sample_rate={} Hz",
            fps,
            core_sample_rate
        );
    }

    let t0 = diag.as_mut().map(|d| {
        let now = Instant::now();
        d.frame_start(now);
        now
    });
    core_loader_desktop::stage::set(core_loader_desktop::stage::Stage::RunFrame);
    let step = rewind.step_realtime(c);
    let produced = step.frame;
    if let (Some(d), Some(t0)) = (diag.as_mut(), t0) {
        d.record_frame(t0.elapsed(), pacer.budget(), produced.is_none());
    }
    if !step.rewound {
        if let Some(rt) = ra.as_mut() {
            let cur_gen = c.memory_map_generation();
            let needs_rebind = cur_gen != *ra_mem_gen
                || (!rt.has_valid_memory() && !c.core_memory_region(2).0.is_null());
            if needs_rebind {
                *ra_mem_gen = cur_gen;
                let descs = memory_descriptors_for_ra(c);
                let mem = unsafe {
                    achievements::LibretroMemory::init(rt.console_id(), &descs, |id| {
                        c.core_memory_region(id)
                    })
                };
                rt.update_memory(mem);
            }
            let drain = rt.do_frame();
            flush_ra_drain(channel, c, rewind, drain);
        }
    }
    // 1ª leitura de analógico pelo core → avisa o pai (uma vez por processo;
    // cada jogo roda num filho novo).
    static ANALOG_SENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if core_loader_desktop::analog().is_used()
        && !ANALOG_SENT.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        let _ = channel.send(&ToParent::AnalogUsed, &[]);
    }
    forward_core_set_options(channel);
    // Cópia zero do Direct3D: o filho criou o anel e pede que o app importe.
    #[cfg(windows)]
    if let Some(req) = core_loader_desktop::take_d3d11_ring_request()
        .or_else(core_loader_desktop::take_d3d12_ring_request)
    {
        log::info!(
            "Direct3D: pedindo ao app que importe o anel ({}x{}, {} texturas, {} fences)",
            req.width,
            req.height,
            req.handles.len(),
            req.ready_fences.len() + req.free_fences.len(),
        );
        let _ = channel.send(
            &ToParent::D3d11InteropRequest {
                width: req.width,
                height: req.height,
                format: req.format,
                handles: req.handles,
                ready_fences: req.ready_fences,
                free_fences: req.free_fences,
            },
            &[],
        );
    }
    // B2: contexto GL compatível + interop pedido → pede o anel ao pai.
    if let Some((max_w, max_h, vulkan)) = core_loader_desktop::take_interop_request() {
        // O mesmo anel serve aos dois produtores: o contexto GL (B2) e o
        // core Vulkan no filho (C3b, `vulkan = true`).
        let source = if vulkan { "core Vulkan" } else { "GL→Vulkan" };
        log::info!("anel compartilhado ({source}): pedindo as imagens ao app ({max_w}x{max_h})");
        let _ = channel.send(
            &ToParent::InteropRequest {
                max_w,
                max_h,
                vulkan,
            },
            &[],
        );
    }
    core_loader_desktop::stage::set(core_loader_desktop::stage::Stage::Send);
    if let (Some(frame), Some(ring)) = (produced, ring.as_ref()) {
        let ts = diag.as_ref().map(|_| Instant::now());
        if let Some(buf) = send_frame(channel, ring, frame_slot, frame) {
            c.recycle_frame_buffer(buf);
        }
        if let (Some(d), Some(ts)) = (diag.as_mut(), ts) {
            d.record_send(ts.elapsed());
        }
    }

    let audio = step.audio;
    if let Some(d) = diag.as_mut() {
        d.audio_samples += audio.len() as u64;
        d.maybe_report(*core_sample_rate, pacer.budget());
    }
    if !audio.is_empty() {
        let _ = channel.send(
            &ToParent::AudioBatch {
                samples: audio,
                sample_rate: *core_sample_rate,
            },
            &[],
        );
    }

    core_loader_desktop::stage::set(core_loader_desktop::stage::Stage::Pace);
    let p = pacer.pace();
    if let Some(d) = diag.as_mut() {
        d.record_pace(&p);
    }
}

fn send_frame(
    channel: &Channel,
    ring: &core_ipc::FrameRing,
    frame_slot: &mut u32,
    frame: domain::frame_source::Frame,
) -> Option<Vec<u8>> {
    match frame.origin {
        FrameOrigin::SoftwareRawBuffer {
            data,
            pitch,
            format,
        } => {
            let slot = *frame_slot;
            ring.write_slot(slot as usize, &data);
            *frame_slot = (slot + 1) % core_ipc::SLOTS as u32;
            let _ = channel.send(
                &ToParent::FrameReady {
                    slot,
                    meta: frame.metadata,
                    kind: FrameKind::Software { pitch, format },
                },
                &[],
            );
            // Já está no anel: o buffer volta pro core reusar no próximo quadro.
            Some(data)
        }
        FrameOrigin::HardwareVulkanImage(_) => {
            // HW render Vulkan (etapa 12) roda IN-PROCESS no pai (device do
            // compositor). Se chegou aqui é bug de roteamento — a VkImage não
            // cruza processo.
            log::error!("frame Vulkan no core-host (bug): HW render Vulkan é in-process");
            None
        }
        // Windows (B5): `slot` é o índice do anel do interop GL → Vulkan; o
        // GL já sinalizou o `done` dele. Sem plano nem fence.
        #[cfg(windows)]
        FrameOrigin::HardwareTexture(handle) => {
            let _ = channel.send(
                &ToParent::FrameReady {
                    slot: handle.slot(),
                    meta: frame.metadata,
                    kind: FrameKind::Hardware {
                        flip_y: handle.flip_y(),
                        plane: None,
                        sync: false,
                    },
                },
                &[],
            );
            None
        }
        #[cfg(unix)]
        FrameOrigin::HardwareTexture(handle) => {
            let flip_y = handle.flip_y();
            let slot = handle.slot();
            // SAFETY (os dois): `take_plane`/`take_sync_fd` transferem a posse
            // do fd (ver `domain::frame_source`) — fecham ao sair do escopo,
            // depois que `send` já os duplicou pro outro lado no `sendmsg`.
            let plane = handle.take_plane();
            let plane_fd = plane
                .as_ref()
                .map(|p| unsafe { OwnedFd::from_raw_fd(p.fd) });
            let sync_fd = handle
                .take_sync_fd()
                .map(|fd| unsafe { OwnedFd::from_raw_fd(fd) });
            let meta = plane.map(|plane| HwPlaneMeta {
                width: plane.width,
                height: plane.height,
                stride: plane.stride,
                offset: plane.offset,
                modifier: plane.modifier,
                fourcc: plane.fourcc,
            });
            // Ordem fora de banda: plano (se houver), depois a fence.
            let fds: Vec<_> = plane_fd
                .iter()
                .chain(sync_fd.iter())
                .map(|f| f.as_fd())
                .collect();
            let _ = channel.send(
                &ToParent::FrameReady {
                    slot,
                    meta: frame.metadata,
                    kind: FrameKind::Hardware {
                        flip_y,
                        plane: meta,
                        sync: sync_fd.is_some(),
                    },
                },
                &fds,
            );
            None
        }
    }
}

/// Repassa ao pai as opções que o core trocou sozinho (`SET_VARIABLE`).
fn forward_core_set_options(channel: &core_ipc::Channel) {
    for (key, value) in core_loader_desktop::take_core_set_options() {
        let _ = channel.send(&ToParent::CoreOptionSet { key, value }, &[]);
    }
}

fn memory_descriptors_for_ra(core: &DesktopCore) -> Vec<achievements::MemoryDescriptorInput> {
    core.memory_descriptors()
        .into_iter()
        .map(|d| achievements::MemoryDescriptorInput {
            flags: d.flags,
            ptr: d.ptr,
            offset: d.offset,
            start: d.start,
            select: d.select,
            disconnect: d.disconnect,
            len: d.len,
            addrspace: d.addrspace,
        })
        .collect()
}

/// Na partida, o RetroAchievements não reseta o core: um reset de um lado só
/// é desync, e no host arrastaria o convidado ao reset pela ressinc. O resto
/// do drain segue (a resposta HTTP que chega é de um pedido já feito).
fn skip_ra_reset_in_match(drain: &mut achievements::RuntimeDrain, in_match: bool) {
    if in_match && drain.reset_core {
        log::warn!("RetroAchievements pediu reset do core durante a partida; ignorado");
        drain.reset_core = false;
    }
}

fn flush_ra_drain(
    channel: &Channel,
    core: &mut DesktopCore,
    rewind: &mut RewindController,
    drain: achievements::RuntimeDrain,
) {
    if drain.reset_core {
        rewind.clear();
        core.reset_core();
    }
    for warn in drain.warnings {
        let _ = channel.send(&ToParent::Warn(warn), &[]);
    }
    if let Some(loaded) = drain.loaded {
        let _ = channel.send(&ToParent::RaGameLoaded(Box::new(loaded)), &[]);
    }
    if drain.session_inactive {
        let _ = channel.send(&ToParent::RaSessionInactive, &[]);
    }
    for ev in drain.events {
        let _ = channel.send(&ToParent::RaEvent(Box::new(ev)), &[]);
    }
    for req in drain.http_requests {
        let _ = channel.send(&ToParent::RaHttpRequest(req), &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_names_lists_pressed_buttons_in_libretro_order() {
        assert_eq!(mask_names(0), "(nada)");
        // B = bit 0, Start = bit 3, A = bit 8, R3 = bit 15
        assert_eq!(mask_names(1 | 1 << 3 | 1 << 8), "B+Start+A");
        assert_eq!(mask_names(1 << 15), "R3");
        assert_eq!(mask_names(u16::MAX).split('+').count(), 16);
    }

    #[test]
    fn sandbox_is_removed_on_drop() {
        let dir = {
            let sb = Sandbox::new("teste");
            assert!(sb.0.is_dir());
            std::fs::write(sb.0.join("x"), b"1").unwrap();
            sb.0.clone()
        };
        assert!(!dir.exists());
    }

    #[test]
    fn netplay_period_applies_the_slowdown_within_bounds() {
        let budget = Duration::from_micros(16_667);
        let near = |got: Duration, want: Duration| got.abs_diff(want) <= Duration::from_micros(1);
        assert_eq!(netplay_period(budget, 0.0), budget);
        assert!(near(netplay_period(budget, 0.02), budget.mul_f64(1.02)));
        assert!(near(netplay_period(budget, 0.01), budget.mul_f64(1.01)));
        // Acima do teto do motor, trava em ×1,02.
        assert!(near(netplay_period(budget, 0.5), budget.mul_f64(1.02)));
        // A deriva só desacelera: negativo e NaN ficam no período do core.
        assert_eq!(netplay_period(budget, -0.3), budget);
        assert_eq!(netplay_period(budget, f32::NAN), budget);
    }

    #[test]
    fn ra_reset_is_skipped_only_during_a_match() {
        let mut drain = achievements::RuntimeDrain {
            reset_core: true,
            warnings: vec!["aviso".into()],
            ..Default::default()
        };
        skip_ra_reset_in_match(&mut drain, false);
        assert!(drain.reset_core, "fora da partida o reset segue");
        skip_ra_reset_in_match(&mut drain, true);
        assert!(!drain.reset_core, "na partida o reset não acontece");
        assert_eq!(drain.warnings, ["aviso"], "o resto do drain segue");
    }

    #[test]
    fn pinned_sram_answers_until_the_next_load() {
        let host = || Some(vec![0x22; 4]);
        let mut pinned = PinnedSram::default();
        // Sem nada preso, a de sempre.
        assert_eq!(pinned.reply(host), host());
        pinned.pin(None);
        assert_eq!(pinned.reply(host), host());
        // Preso: a própria, mesmo com outra SRAM no core.
        pinned.pin(Some(vec![0x11; 4]));
        assert_eq!(pinned.reply(host), Some(vec![0x11; 4]));
        assert_eq!(pinned.reply(|| None), Some(vec![0x11; 4]));
        // Uma partida seguinte não troca a presa (a "própria" dela era a do
        // host anterior), com ou sem falha nova.
        pinned.pin(Some(vec![0x33; 4]));
        pinned.pin(None);
        assert_eq!(pinned.reply(host), Some(vec![0x11; 4]));
        // O `Load` começa outra.
        let pinned = PinnedSram::default();
        assert_eq!(pinned.reply(host), host());
    }

    #[test]
    fn apply_input_reaches_what_the_core_reads() {
        let mut ports = [PortInput {
            joypad_mask: 0,
            sticks: [(0, 0); 2],
            triggers: (0, 0),
        }; 4];
        ports[1] = PortInput {
            joypad_mask: 1 << 8,
            sticks: [(100, -200), (-0x8000, 0x7fff)],
            triggers: (10, 0x7fff),
        };
        apply_input(&ports);
        let pad = core_loader_desktop::retropad();
        let analog = core_loader_desktop::analog();
        assert_eq!(pad.mask(0), 0);
        assert_eq!(pad.mask(1), 1 << 8);
        assert_eq!(analog.sticks(1), [(100, -200), (-0x8000, 0x7fff)]);
        assert_eq!(analog.triggers(1), (10, 0x7fff));
    }
}
