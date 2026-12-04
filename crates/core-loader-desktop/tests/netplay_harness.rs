//! Harness de determinismo do netplay (spec 5.9). Prova três coisas sobre um
//! core libretro, nesta ordem:
//!
//! 1. gêmeos: dois processos alimentados com as mesmas entradas, nas portas
//!    0 e 1, ficam idênticos (hash xxh32 da RAM do sistema a cada 60 frames);
//! 2. fidelidade: o savestate captura tudo (salva, avança 8 frames, restaura,
//!    avança os mesmos 8 e compara), em 50 pontos de uma partida longa;
//! 3. orçamento: um rollback de 4 frames cabe em um tempo de frame.
//!
//! Na CI roda o que dá para provar com o core falso, que espelha o frame e o
//! input na RAM (então os gêmeos dele conseguem divergir): gêmeos iguais, um
//! controle negativo (sementes diferentes divergem e a comparação acusa) e as
//! partes puras. Os demais são `#[ignore]` e rodam à mão contra cores reais.
//! Um core por processo (libretro), então uma execução por core:
//!
//! ```text
//! REEMU_NETPLAY_CORE=<dll/so do core> REEMU_NETPLAY_ROM=<rom> \
//!   [REEMU_NETPLAY_SYSTEM=<pasta system/BIOS>] [REEMU_NETPLAY_FRAMES=10000] \
//!   [REEMU_NETPLAY_SEED=1] [REEMU_NETPLAY_DATE=AAAA-MM-DD] \
//!   [REEMU_NETPLAY_BUTTONS=0xfff] \
//!   cargo test -p core-loader-desktop --features test-fixtures \
//!     --test netplay_harness -- --ignored --nocapture verify_core
//! ```
//!
//! `verify_core` roda os três verificadores e só então imprime a linha
//! `VERIFIED ...`, que vira uma entrada da tabela de cores verificados.
//! Sem as variáveis, os testes ignorados avisam em uma linha e passam.
//!
//! `REEMU_NETPLAY_BUTTONS` limita os botões que o harness aperta (máscara do
//! retropad em hex; sem valor, todos). Alguns cores guardam contadores movidos
//! por botão no glue libretro, fora do savestate (no gambatte, turbo em X/Y e
//! troca de paleta em L/R): com a máscara do sistema o core passa, e a tabela
//! de verificados registra a máscara que passou.
//!
//! Os gêmeos são dois processos filhos: o binário de teste se relança
//! (`current_exe()`) no papel `twin_child`, com as variáveis
//! `REEMU_NETPLAY_TWIN_*`. Tempos em microssegundos inteiros: um core pode
//! mudar o modo do FPU do processo e fazer o ponto flutuante mentir.

#![cfg(feature = "test-fixtures")]

use core_loader_desktop::{
    core_version, retropad, serialization_quirks, testcore_path, DesktopCore, DesktopCoreLoader,
};
use domain::core_loader::{serialization_quirk, CoreId, LoadedCore};
use domain::frame_source::FrameSource;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;
use twox_hash::XxHash32;

const DEFAULT_FRAMES: u32 = 10_000;
const DEFAULT_SEED: u64 = 1;
/// Frames de aquecimento antes de salvar/medir (sai do boot).
const WARMUP_FRAMES: u32 = 600;
/// Pontos de salvar-avançar-restaurar-comparar.
const FIDELITY_POINTS: u32 = 50;
/// Frames avançados depois de cada salvamento.
const FIDELITY_ADVANCE: usize = 8;
/// Amostras de cada operação do orçamento.
const SAMPLES: usize = 20;
/// De quantos em quantos frames o filho imprime o hash.
const HASH_EVERY: u32 = 60;
/// Portas com input: a 0 (host) e a 1 (convidado, D203), por onde chega o
/// input da rede que dispara o rollback.
const PORTS: usize = 2;

/// Input de um frame, uma máscara do retropad por porta.
type Inputs = [u16; PORTS];

/// Libretro é estado global do processo e o `cargo test` roda testes em
/// threads: os testes que carregam core neste processo andam em série.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn xxh32(data: &[u8]) -> u32 {
    XxHash32::oneshot(0, data)
}

/// Gerador xorshift64*: determinístico e sem dependência.
fn xorshift(seed: u64) -> impl FnMut() -> u64 {
    // estado zero travaria o gerador
    let mut s = if seed == 0 {
        0x9E37_79B9_7F4A_7C15
    } else {
        seed
    };
    move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        s.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// Máscaras do retropad de uma porta, uma por frame: a máscara muda a cada 8 a
/// 40 frames; só bits de B, A, Y, X, L, R, Start/Select e d-pad, nunca Start
/// e Select juntos, e só dentro de `buttons` (`REEMU_NETPLAY_BUTTONS`).
fn seeded_masks(seed: u64, frames: u32, buttons: u16) -> Vec<u16> {
    // ids libretro: B=0 Y=1 SELECT=2 START=3 UP=4 DOWN=5 LEFT=6 RIGHT=7 A=8 X=9 L=10 R=11
    const ALLOWED: u16 = 0b1111_1111_1111;
    const SELECT: u16 = 1 << 2;
    const START: u16 = 1 << 3;
    let mut next = xorshift(seed);
    let mut out = Vec::with_capacity(frames as usize);
    while out.len() < frames as usize {
        let mut mask = (next() as u16) & ALLOWED & buttons;
        if mask & SELECT != 0 && mask & START != 0 {
            mask &= !SELECT;
        }
        let hold = 8 + (next() % 33) as usize; // 8..=40
        for _ in 0..hold.min(frames as usize - out.len()) {
            out.push(mask);
        }
    }
    out
}

/// Input das portas 0 e 1, um por frame: duas sequências independentes da
/// mesma semente (a porta `p` usa `seed ^ p × constante`).
fn seeded_inputs(seed: u64, frames: u32, buttons: u16) -> Vec<Inputs> {
    let ports: [Vec<u16>; PORTS] = std::array::from_fn(|p| {
        seeded_masks(
            seed ^ (p as u64).wrapping_mul(0xD1B5_4A32_D192_ED03),
            frames,
            buttons,
        )
    });
    (0..frames as usize)
        .map(|i| std::array::from_fn(|p| ports[p][i]))
        .collect()
}

/// Parte pura de `ram_hash`: xxh32 da RAM, ou do estado quando não há RAM.
fn hash_of(ram: Option<&[u8]>, state: &[u8]) -> u32 {
    xxh32(ram.unwrap_or(state))
}

/// xxh32 de `system_ram()`, ou do `serialize_state()` quando o core não
/// expõe RAM de sistema.
fn ram_hash(core: &mut DesktopCore) -> u32 {
    let ram = core.system_ram();
    let state = if ram.is_none() {
        core.serialize_state().unwrap_or_default()
    } else {
        Vec::new()
    };
    hash_of(ram.as_deref(), &state)
}

/// Aplica o input das portas 0 e 1.
fn set_inputs(inputs: Inputs) {
    for (port, mask) in inputs.into_iter().enumerate() {
        retropad().set_mask(port, mask);
    }
}

/// Um frame ao vivo com o input das portas 0 e 1; descarta o áudio produzido.
fn step(core: &mut DesktopCore, inputs: Inputs) {
    set_inputs(inputs);
    let _ = core.next_frame();
    let _ = core.drain_audio();
}

fn tmp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("reemu-netplay-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("cria pasta temporária");
    dir
}

fn open_at(core: &Path, rom: &Path, system: Option<&Path>) -> DesktopCore {
    let tmp = tmp_dir();
    let cores_dir = core.parent().map_or_else(|| tmp.clone(), Path::to_path_buf);
    let system = system.map_or_else(|| tmp.clone(), Path::to_path_buf);
    let loader = DesktopCoreLoader::new(cores_dir, system, tmp);
    loader
        .open_core(
            &CoreId(core.to_string_lossy().into_owned()),
            &rom.to_string_lossy(),
        )
        .expect("abre o core")
}

fn open_fake(rom_bytes: &[u8]) -> DesktopCore {
    let rom = tmp_dir().join("game.rom");
    std::fs::write(&rom, rom_bytes).expect("escreve a ROM");
    open_at(Path::new(testcore_path()), &rom, None)
}

fn stem_of(core: &Path) -> String {
    core.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

// ---------------------------------------------------------------------------
// Gêmeos
// ---------------------------------------------------------------------------

/// Papel de filho: carrega o core e a ROM das variáveis REEMU_NETPLAY_TWIN_*,
/// roda os frames com as máscaras da semente e imprime `HASH <frame> <xxh32>`
/// a cada 60 frames e `DONE <frames>` no fim. Chamado pelo próprio binário de
/// teste (`current_exe()`), uma vez por processo, porque libretro é uma
/// instância por processo.
#[test]
#[ignore = "papel de processo filho dos testes de gêmeos"]
fn twin_child() {
    let Some(core) = std::env::var_os("REEMU_NETPLAY_TWIN_CORE") else {
        return; // chamado à mão com --ignored: não imprime nada
    };
    let rom = std::env::var_os("REEMU_NETPLAY_TWIN_ROM").expect("REEMU_NETPLAY_TWIN_ROM");
    let system = std::env::var_os("REEMU_NETPLAY_TWIN_SYSTEM").map(PathBuf::from);
    let frames: u32 = std::env::var("REEMU_NETPLAY_TWIN_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .expect("REEMU_NETPLAY_TWIN_FRAMES");
    let seed: u64 = std::env::var("REEMU_NETPLAY_TWIN_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .expect("REEMU_NETPLAY_TWIN_SEED");
    let buttons = parse_buttons(std::env::var("REEMU_NETPLAY_TWIN_BUTTONS").ok());

    let mut c = open_at(Path::new(&core), Path::new(&rom), system.as_deref());
    let inputs = seeded_inputs(seed, frames, buttons);
    // o libtest deixa "test twin_child ... " sem quebra de linha: começa limpo
    println!();
    for (i, input) in inputs.iter().enumerate() {
        step(&mut c, *input);
        let frame = i as u32 + 1;
        if frame.is_multiple_of(HASH_EVERY) {
            println!("HASH {frame} {:08x}", ram_hash(&mut c));
        }
    }
    println!("DONE {frames}");
}

/// Saída de um filho: as linhas `HASH` em ordem e o `DONE`.
struct TwinOutput {
    hashes: Vec<(u32, String)>,
    done: Option<u32>,
}

fn parse_twin_output(stdout: &str) -> TwinOutput {
    let mut out = TwinOutput {
        hashes: Vec::new(),
        done: None,
    };
    for line in stdout.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("HASH ") {
            let mut f = rest.split_whitespace();
            if let (Some(frame), Some(hash)) = (f.next(), f.next()) {
                if let Ok(frame) = frame.parse() {
                    out.hashes.push((frame, hash.to_string()));
                }
            }
        } else if let Some(rest) = line.strip_prefix("DONE ") {
            out.done = rest.trim().parse().ok();
        }
    }
    out
}

/// Relança este binário de teste no papel `twin_child`.
fn spawn_twin(
    core: &Path,
    rom: &Path,
    system: Option<&Path>,
    frames: u32,
    seed: u64,
    buttons: u16,
) -> Child {
    let exe = std::env::current_exe().expect("caminho do binário de teste");
    let mut cmd = Command::new(exe);
    cmd.args(["--exact", "twin_child", "--ignored", "--nocapture"])
        .env("REEMU_NETPLAY_TWIN_CORE", core)
        .env("REEMU_NETPLAY_TWIN_ROM", rom)
        .env("REEMU_NETPLAY_TWIN_FRAMES", frames.to_string())
        .env("REEMU_NETPLAY_TWIN_SEED", seed.to_string())
        .env("REEMU_NETPLAY_TWIN_BUTTONS", format!("0x{buttons:04x}"));
    if let Some(system) = system {
        cmd.env("REEMU_NETPLAY_TWIN_SYSTEM", system);
    }
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("lança o filho")
}

/// Espera o filho e lê o que ele imprimiu; um filho que falhou derruba o teste.
fn twin_output(name: &str, child: Child) -> TwinOutput {
    let o = child.wait_with_output().expect("espera o gêmeo");
    assert!(
        o.status.success(),
        "gêmeo {name} falhou ({}):
{}
{}",
        o.status,
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    parse_twin_output(&String::from_utf8_lossy(&o.stdout))
}

/// Os dois filhos terminaram os `frames`, imprimiram todos os `HASH` e os
/// `HASH` batem frame a frame. `Err` diz onde divergiram.
fn compare_twins(a: &TwinOutput, b: &TwinOutput, frames: u32) -> Result<(), String> {
    for (name, t) in [("A", a), ("B", b)] {
        if t.done != Some(frames) {
            return Err(format!("gêmeo {name} não terminou os {frames} frames"));
        }
        let expected = (frames / HASH_EVERY) as usize;
        if t.hashes.len() != expected {
            return Err(format!(
                "gêmeo {name}: {} linhas HASH, esperava {expected}",
                t.hashes.len()
            ));
        }
    }
    for (x, y) in a.hashes.iter().zip(&b.hashes) {
        if x != y {
            return Err(format!(
                "gêmeos divergem no frame {} (A={} B={})",
                x.0.min(y.0),
                x.1,
                y.1
            ));
        }
    }
    Ok(())
}

/// Dois filhos ao mesmo tempo, com as mesmas entradas; compara o que cada um
/// imprimiu e devolve a linha `TWINS`.
fn run_twins(
    core: &Path,
    rom: &Path,
    system: Option<&Path>,
    frames: u32,
    seed: u64,
    buttons: u16,
) -> String {
    let a = spawn_twin(core, rom, system, frames, seed, buttons);
    let b = spawn_twin(core, rom, system, frames, seed, buttons);
    let (a, b) = (twin_output("A", a), twin_output("B", b));
    if let Err(e) = compare_twins(&a, &b, frames) {
        panic!("{e}");
    }
    format!(
        "TWINS core={} frames={frames} buttons=0x{buttons:04x} ports={PORTS} hashes={} ok",
        stem_of(core),
        a.hashes.len()
    )
}

// ---------------------------------------------------------------------------
// Fidelidade do savestate
// ---------------------------------------------------------------------------

/// Roda sobre um core já carregado: libretro é uma instância por processo,
/// então quem chama carrega uma vez e reusa a instância (ver `verify_core`).
fn run_fidelity(c: &mut DesktopCore, name: &str, frames: u32, seed: u64, buttons: u16) -> String {
    let stride = (frames / FIDELITY_POINTS).max(1) as usize;
    let total =
        WARMUP_FRAMES as usize + (FIDELITY_POINTS as usize + 1) * (stride + FIDELITY_ADVANCE);
    let inputs = seeded_inputs(seed, total as u32, buttons);
    let mut cursor = 0usize;
    let advance = |c: &mut DesktopCore, cursor: &mut usize, n: usize| {
        for _ in 0..n {
            step(c, inputs[*cursor]);
            *cursor += 1;
        }
    };
    advance(c, &mut cursor, WARMUP_FRAMES as usize);

    let quirks = serialization_quirks();
    assert_eq!(
        quirks & serialization_quirk::INCOMPLETE,
        0,
        "o core declara savestate INCOMPLETE (quirks=0x{quirks:x})"
    );
    assert_eq!(
        quirks & serialization_quirk::SINGLE_SESSION,
        0,
        "o core declara savestate SINGLE_SESSION (quirks=0x{quirks:x})"
    );

    // contexto do anel de netplay (RUNAHEAD_SAME_INSTANCE)
    let size = c.rewind_serialize_size();
    assert!(size > 0, "o core não dá tamanho de savestate de rewind");
    let mut buf = vec![0u8; size];
    for k in 0..FIDELITY_POINTS {
        advance(c, &mut cursor, stride);
        assert!(
            c.serialize_rewind_into(&mut buf),
            "ponto {k}: salvar falhou"
        );
        let start = cursor;
        advance(c, &mut cursor, FIDELITY_ADVANCE);
        let a = ram_hash(c);
        assert!(c.restore_rewind_state(&buf), "ponto {k}: restaurar falhou");
        cursor = start;
        advance(c, &mut cursor, FIDELITY_ADVANCE);
        let b = ram_hash(c);
        assert_eq!(a, b, "ponto {k}");
    }

    // contexto normal de savestate, uma vez
    advance(c, &mut cursor, stride);
    let state = c.serialize_state().expect("serialize_state");
    let start = cursor;
    advance(c, &mut cursor, FIDELITY_ADVANCE);
    let a = ram_hash(c);
    assert!(c.restore_state(&state), "restore_state falhou");
    cursor = start;
    advance(c, &mut cursor, FIDELITY_ADVANCE);
    let b = ram_hash(c);
    assert_eq!(a, b, "contexto normal de savestate");

    format!(
        "FIDELITY core={} points={FIDELITY_POINTS} advance={FIDELITY_ADVANCE} state_bytes={size} quirks=0x{quirks:x} ok",
        name
    )
}

// ---------------------------------------------------------------------------
// Orçamento do rollback
// ---------------------------------------------------------------------------

/// Resultado do orçamento: linha impressa, total de 4 frames e orçamento (µs).
struct Budget {
    line: String,
    total_us: u128,
    budget_us: u128,
}

/// Roda sobre um core já carregado (uma instância por processo).
fn run_budget(c: &mut DesktopCore, name: &str, seed: u64, buttons: u16) -> Budget {
    let inputs = seeded_inputs(seed, WARMUP_FRAMES + SAMPLES as u32, buttons);
    for input in inputs.iter().take(WARMUP_FRAMES as usize) {
        step(c, *input);
    }
    let fps = c.system_av_info().timing.fps;
    assert!(fps > 0.0, "o core não informou fps");
    // inteiro, como as demais medidas
    let budget_us = (1_000_000.0 / fps).round() as u128;

    let size = c.rewind_serialize_size();
    assert!(size > 0, "o core não dá tamanho de savestate de rewind");
    let mut buf = vec![0u8; size];
    let (mut ser, mut res, mut head, mut live) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..SAMPLES {
        let t = Instant::now();
        let ok = c.serialize_rewind_into(&mut buf);
        ser.push(t.elapsed().as_micros());
        assert!(ok, "amostra {i}: salvar falhou");

        let t = Instant::now();
        let ok = c.restore_rewind_state(&buf);
        res.push(t.elapsed().as_micros());
        assert!(ok, "amostra {i}: restaurar falhou");

        let t = Instant::now();
        let ok = c.run_headless_frame();
        head.push(t.elapsed().as_micros());
        assert!(
            ok,
            "amostra {i}: o core não roda frame headless (precisa ser de software)"
        );

        set_inputs(inputs[WARMUP_FRAMES as usize + i]);
        let t = Instant::now();
        let _ = c.next_frame();
        live.push(t.elapsed().as_micros());
        let _ = c.drain_audio();
    }
    let avg = |v: &[u128]| v.iter().sum::<u128>() / v.len() as u128;
    let max = |v: &[u128]| v.iter().copied().max().unwrap_or(0);
    let (s, r, h, l) = (avg(&ser), avg(&res), avg(&head), avg(&live));
    let total_us = r + 4 * h + l + s;
    let line = format!(
        "BUDGET core={} fps={fps:.2} serialize={s} restore={r} headless={h} live={l} \
         total4={total_us} budget={budget_us} (max serialize={} restore={} headless={} live={})",
        name,
        max(&ser),
        max(&res),
        max(&head),
        max(&live),
    );
    assert!(
        total_us <= budget_us,
        "rollback de 4 frames estoura o orçamento: {line}"
    );
    Budget {
        line,
        total_us,
        budget_us,
    }
}

// ---------------------------------------------------------------------------
// Configuração dos testes com core real
// ---------------------------------------------------------------------------

struct RealEnv {
    core: PathBuf,
    rom: PathBuf,
    system: Option<PathBuf>,
    frames: u32,
    seed: u64,
    buttons: u16,
}

fn real_env() -> Option<RealEnv> {
    let (Some(core), Some(rom)) = (
        std::env::var_os("REEMU_NETPLAY_CORE"),
        std::env::var_os("REEMU_NETPLAY_ROM"),
    ) else {
        eprintln!("defina REEMU_NETPLAY_CORE e REEMU_NETPLAY_ROM");
        return None;
    };
    Some(RealEnv {
        core: PathBuf::from(core),
        rom: PathBuf::from(rom),
        system: std::env::var_os("REEMU_NETPLAY_SYSTEM").map(PathBuf::from),
        frames: std::env::var("REEMU_NETPLAY_FRAMES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_FRAMES),
        seed: std::env::var("REEMU_NETPLAY_SEED")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_SEED),
        buttons: parse_buttons(std::env::var("REEMU_NETPLAY_BUTTONS").ok()),
    })
}

/// Máscara de botões, `0x...` ou decimal; sem valor, todos (`0xffff`).
fn parse_buttons(v: Option<String>) -> u16 {
    v.and_then(|v| {
        let v = v.trim();
        match v.strip_prefix("0x") {
            Some(hex) => u16::from_str_radix(hex, 16).ok(),
            None => v.parse().ok(),
        }
    })
    .unwrap_or(0xffff)
}

/// Data de hoje `AAAA-MM-DD`: `REEMU_NETPLAY_DATE` ou o relógio do sistema.
fn today() -> String {
    if let Ok(d) = std::env::var("REEMU_NETPLAY_DATE") {
        return d;
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Inversa de `day_number` do catálogo (`days_from_civil`): dias desde 1970 →
/// (ano, mês, dia).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

// ---------------------------------------------------------------------------
// Testes
// ---------------------------------------------------------------------------

#[test]
fn twins_agree_with_the_fake_core() {
    let rom = tmp_dir().join("twin.rom");
    std::fs::write(&rom, b"NETPLAY!").expect("escreve a ROM");
    let summary = run_twins(Path::new(testcore_path()), &rom, None, 600, 7, 0xffff);
    assert!(summary.contains("hashes=10"), "{summary}");
}

/// Controle negativo: o core falso espelha o frame e o input na WRAM, então
/// filhos com sementes diferentes divergem, e a comparação acusa.
#[test]
fn twins_with_different_inputs_diverge() {
    let rom = tmp_dir().join("twin-diverge.rom");
    std::fs::write(&rom, b"NETPLAY!").expect("escreve a ROM");
    let core = Path::new(testcore_path());
    let a = spawn_twin(core, &rom, None, 600, 7, 0xffff);
    let b = spawn_twin(core, &rom, None, 600, 8, 0xffff);
    let (a, b) = (twin_output("A", a), twin_output("B", b));
    let err = compare_twins(&a, &b, 600).expect_err("sementes diferentes têm de divergir");
    assert!(err.contains("divergem"), "{err}");
}

#[test]
fn compare_twins_catches_each_kind_of_failure() {
    let out = |hashes: &[(u32, &str)], done| TwinOutput {
        hashes: hashes.iter().map(|(f, h)| (*f, h.to_string())).collect(),
        done,
    };
    let ok = out(&[(60, "aa"), (120, "bb")], Some(120));
    assert!(compare_twins(&ok, &ok, 120).is_ok());
    let other = out(&[(60, "aa"), (120, "cc")], Some(120));
    let err = compare_twins(&ok, &other, 120).unwrap_err();
    assert!(err.contains("frame 120"), "{err}");
    let short = out(&[(60, "aa")], Some(120));
    assert!(compare_twins(&ok, &short, 120).is_err());
    let unfinished = out(&[(60, "aa"), (120, "bb")], None);
    assert!(compare_twins(&unfinished, &ok, 120).is_err());
}

#[test]
#[ignore = "precisa de core e ROM reais (REEMU_NETPLAY_CORE/ROM)"]
fn twins_agree_on_memory_hash() {
    let Some(e) = real_env() else { return };
    println!(
        "{}",
        run_twins(
            &e.core,
            &e.rom,
            e.system.as_deref(),
            e.frames,
            e.seed,
            e.buttons,
        )
    );
}

#[test]
#[ignore = "precisa de core e ROM reais (REEMU_NETPLAY_CORE/ROM)"]
fn savestate_round_trip_is_exact() {
    let Some(e) = real_env() else { return };
    let _g = serial();
    let mut c = open_at(&e.core, &e.rom, e.system.as_deref());
    println!(
        "{}",
        run_fidelity(&mut c, &stem_of(&e.core), e.frames, e.seed, e.buttons)
    );
}

#[test]
#[ignore = "precisa de core e ROM reais (REEMU_NETPLAY_CORE/ROM)"]
fn rollback_fits_the_frame_budget() {
    let Some(e) = real_env() else { return };
    let _g = serial();
    let mut c = open_at(&e.core, &e.rom, e.system.as_deref());
    println!(
        "{}",
        run_budget(&mut c, &stem_of(&e.core), e.seed, e.buttons).line
    );
}

#[test]
#[ignore = "roda os três acima e imprime a linha VERIFIED (REEMU_NETPLAY_CORE/ROM)"]
fn verify_core() {
    let Some(e) = real_env() else { return };
    println!(
        "{}",
        run_twins(
            &e.core,
            &e.rom,
            e.system.as_deref(),
            e.frames,
            e.seed,
            e.buttons,
        )
    );
    // o core real é carregado uma vez: fidelidade e orçamento usam a instância
    let stem = stem_of(&e.core);
    let _g = serial();
    let mut c = open_at(&e.core, &e.rom, e.system.as_deref());
    println!(
        "{}",
        run_fidelity(&mut c, &stem, e.frames, e.seed, e.buttons)
    );
    let budget = run_budget(&mut c, &stem, e.seed, e.buttons);
    println!("{}", budget.line);

    let dir = e.core.parent().unwrap_or_else(|| Path::new("."));
    let version = core_version(dir, &stem).unwrap_or_else(|| "unknown".to_string());
    println!(
        "VERIFIED core_id={stem} library_version={version} tested_on={} machine={}-{} buttons=0x{:04x} ports={PORTS} \
         notes=twins_{}f_fidelity_{FIDELITY_POINTS}pts_budget_{}us_of_{}us",
        today(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        e.buttons,
        e.frames,
        budget.total_us,
        budget.budget_us,
    );
}

#[test]
fn ram_hash_falls_back_to_the_state() {
    let _g = serial();
    // `ram_hash` é um invólucro de `hash_of`, puro
    assert_eq!(hash_of(Some(&b"ram"[..]), b"estado"), xxh32(b"ram"));
    assert_eq!(hash_of(None, b"estado"), xxh32(b"estado"));
    // com o core falso (que expõe WRAM) o invólucro usa a RAM
    let mut c = open_fake(b"NETPLAY!");
    let ram = c.system_ram().unwrap();
    assert_eq!(ram_hash(&mut c), xxh32(&ram));
}

#[test]
fn seeded_inputs_drive_both_ports_independently() {
    let inputs = seeded_inputs(1, 10_000, 0xffff);
    assert_eq!(inputs.len(), 10_000);
    assert!(inputs.iter().any(|i| i[1] != 0), "a porta 1 recebe input");
    assert!(
        inputs.iter().filter(|i| i[0] != i[1]).count() > 5_000,
        "as duas portas não andam juntas"
    );
    // a porta 0 é a mesma sequência de antes (uma porta só)
    let port0: Vec<u16> = inputs.iter().map(|i| i[0]).collect();
    assert_eq!(port0, seeded_masks(1, 10_000, 0xffff));
    // mesma semente, mesmas entradas
    assert_eq!(inputs, seeded_inputs(1, 10_000, 0xffff));
}
