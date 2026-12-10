//! Harness de determinismo do netplay (spec 5.9). Três verificadores sobre um
//! core libretro, nesta ordem:
//!
//! 1. gêmeos com rollback: dois processos com as mesmas entradas nas portas
//!    0 e 1. O gêmeo A roda tudo ao vivo; o gêmeo B faz rollback em pontos
//!    sorteados pela semente (um a cada ~120 frames, de 1 a 8 frames), como o
//!    par que errou a previsão: salva, roda os frames repetindo o último input
//!    real, restaura, re-simula em headless com o input real e roda o último
//!    ao vivo. O hash xxh32 da RAM do sistema a cada 60 frames, sempre do
//!    estado final do frame, tem de bater do começo ao fim. Prova que o core é
//!    determinístico, que o frame headless deixa o mesmo estado que o ao vivo,
//!    e que, nos rollbacks exercitados, o estado restaurado não esconde nada
//!    que só apareça depois: a comparação segue pela partida inteira, não só
//!    alguns frames depois. O B começa 1,5 s depois do A: um core que lê o
//!    relógio de parede vê horas diferentes nos dois e diverge, se a hora
//!    chegar à RAM. Cartuchos com relógio (RTC) têm a rodada própria em
//!    `verify_rtc_core` (Fase 1b, D225).
//!    Depois do primeiro frame, o B carrega o estado do A (contexto normal,
//!    como o convidado carrega o estado do host no handshake, D204): um core
//!    que sorteia RAM ou registradores no boot só passa se o savestate levar
//!    tudo o que o sorteio tocou.
//! 2. fidelidade: em 50 pontos de uma partida longa, salva, avança 8 frames
//!    ao vivo, restaura, re-simula 7 em headless e o 8º ao vivo (como o motor)
//!    e compara. Prova que a RAM volta igual em 50 pontos, 8 frames depois; o
//!    que o savestate perde e só aparece mais tarde fica para os gêmeos.
//! 3. orçamento: um rollback de 4 frames cabe em um tempo de frame. O custo é
//!    o do motor, que salva o estado antes de cada frame re-simulado e antes
//!    do ao vivo: `restore + 4 × (serialize + headless) + serialize + ao vivo`,
//!    com a média de 20 amostras de cada operação (o pior caso, com os
//!    máximos, sai impresso, mas não reprova).
//!
//! Na CI roda o que dá para provar com o core falso, que espelha o frame e o
//! input na RAM (então os gêmeos dele conseguem divergir) e conta na SRAM os
//! frames headless (B tem de re-simular em headless, A nunca): gêmeos iguais,
//! com ao menos um `HASH` em frame re-simulado, um controle negativo (sementes diferentes divergem e a comparação acusa) e as
//! partes puras. Os demais são `#[ignore]` e rodam à mão contra cores reais.
//! Um core por processo (libretro), então uma execução por core:
//!
//! ```text
//! REEMU_NETPLAY_CORE=<dll/so do core> REEMU_NETPLAY_ROM=<rom> \
//!   [REEMU_NETPLAY_SYSTEM=<pasta system/BIOS>] [REEMU_NETPLAY_FRAMES=10000] \
//!   [REEMU_NETPLAY_SEED=1] [REEMU_NETPLAY_DATE=AAAA-MM-DD] \
//!   [REEMU_NETPLAY_BUTTONS=0x01fd] \
//!   cargo test -p core-loader-desktop --features test-fixtures \
//!     --test netplay_harness -- --ignored --nocapture verify_core
//! ```
//!
//! `verify_core` roda os três verificadores e só então imprime a linha
//! `VERIFIED ...`, que vira uma entrada da tabela de cores verificados
//! (`core_catalog::netplay::NETPLAY_VERIFIED`): `core_id`, `library_version`,
//! `tested_on`, `machine`, `buttons` (a máscara que o harness apertou de fato),
//! `quirks`, `state_bytes`, `rollback_us` e `budget_us`. `ports=2` diz as
//! portas exercitadas e não entra na tabela. Valor com espaço sai entre aspas.
//! Sem as duas variáveis, os testes ignorados avisam em uma linha e passam;
//! com só uma delas, ou com valor inválido em `FRAMES`, `SEED` ou `BUTTONS`,
//! falham (um erro de digitação não vira "ok" nem o valor padrão).
//!
//! O gerador aperta só os ids 0 a 11 do retropad (B, Y, Select, Start,
//! direcional, A, X, L, R; nunca L2, R2, L3 nem R3) e nunca Start com Select
//! juntos. `REEMU_NETPLAY_BUTTONS` restringe mais (máscara em hex com `0x` ou
//! decimal; sem valor, nenhuma restrição). A linha `VERIFIED` traz a máscara
//! efetiva, `0x0fff & BUTTONS`: botão fora dela nunca foi apertado. Alguns
//! cores guardam contadores movidos por botão no glue libretro, fora do
//! savestate (no gambatte, turbo em X/Y): com a máscara do sistema o core
//! passa, e a tabela registra a máscara que passou.
//!
//! Os gêmeos são dois processos filhos: o binário de teste se relança
//! (`current_exe()`) no papel `twin_child`, com as variáveis
//! `REEMU_NETPLAY_TWIN_*`. Tempos em microssegundos inteiros: um core pode
//! mudar o modo do FPU do processo e fazer o ponto flutuante mentir.

#![cfg(feature = "test-fixtures")]

use core_loader_desktop::{
    core_options, core_version, retropad, serialization_quirks, set_pending_core_option_values,
    testcore_path, DesktopCore, DesktopCoreLoader,
};
use domain::core_loader::{serialization_quirk, CoreId, LoadedCore};
use domain::frame_source::FrameSource;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use twox_hash::XxHash32;

const DEFAULT_FRAMES: u32 = 10_000;
const DEFAULT_SEED: u64 = 1;
/// Frames de aquecimento antes de salvar/medir (sai do boot).
const WARMUP_FRAMES: u32 = 600;
/// Pontos de salvar-avançar-restaurar-comparar.
const FIDELITY_POINTS: u32 = 50;
/// Frames avançados depois de cada salvamento.
const FIDELITY_ADVANCE: usize = 8;
/// Rollback mais longo do motor (e dos gêmeos com rollback), em frames.
const MAX_ROLLBACK: usize = 8;
/// Atraso do gêmeo B: o relógio de parede dos dois filhos não coincide.
const TWIN_B_DELAY: Duration = Duration::from_millis(1_500);
/// Amostras de cada operação do orçamento.
const SAMPLES: usize = 20;
/// Quanto o gêmeo B espera o estado do A aparecer (carga do core + 1 frame).
const HANDOFF_WAIT: Duration = Duration::from_secs(30);
/// De quantos em quantos frames o filho imprime o hash.
const HASH_EVERY: u32 = 60;
/// Portas com input: a 0 (host) e a 1 (convidado, D203), por onde chega o
/// input da rede que dispara o rollback.
const PORTS: usize = 2;

/// Input de um frame, uma máscara do retropad por porta.
type Inputs = [u16; PORTS];

/// Botões que o gerador aperta, ids libretro: B=0 Y=1 SELECT=2 START=3 UP=4
/// DOWN=5 LEFT=6 RIGHT=7 A=8 X=9 L=10 R=11. L2, R2, L3 e R3 (12 a 15) ficam
/// fora.
const ALLOWED: u16 = 0x0fff;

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
/// expõe RAM de sistema. Sem nenhum dos dois não há o que comparar, e o hash
/// de um vetor vazio passaria sempre: falha alto.
fn ram_hash(core: &mut DesktopCore) -> u32 {
    let ram = core.system_ram();
    let state = if ram.is_none() {
        core.serialize_state()
            .expect("o core não expõe RAM de sistema nem serializa o estado: não há o que comparar")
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

/// Um frame headless, o da re-simulação do rollback (`RunFrame { live: false }`
/// no motor): sem vídeo nem áudio, e o core avisado pelo ambiente 47.
fn step_headless(core: &mut DesktopCore, inputs: Inputs) {
    set_inputs(inputs);
    assert!(
        core.run_headless_frame(),
        "o core não roda frame headless (precisa ser de software)"
    );
}

/// Re-simulação depois de um restore, como o motor: todos os frames de
/// `inputs` em headless, menos o último, que roda ao vivo.
fn resimulate(core: &mut DesktopCore, inputs: &[Inputs]) {
    let (last, headless) = inputs.split_last().expect("re-simula ao menos um frame");
    for input in headless {
        step_headless(core, *input);
    }
    step(core, *last);
}

/// Pasta temporária do processo (`reemu-netplay-<pid>`): ROMs falsas, o estado
/// de passagem entre os gêmeos e as pastas do loader.
fn tmp_path() -> PathBuf {
    std::env::temp_dir().join(format!("reemu-netplay-{}", std::process::id()))
}

fn tmp_dir() -> PathBuf {
    let dir = tmp_path();
    std::fs::create_dir_all(&dir).expect("cria pasta temporária");
    dir
}

/// Quantos testes deste processo seguram a pasta temporária agora.
static SCRATCH_HOLDERS: Mutex<usize> = Mutex::new(0);

/// Guard da pasta temporária: cada teste que escreve arquivos segura um, e o
/// último a soltar apaga a pasta, também em pânico. Os testes correm em
/// paralelo no mesmo processo e dividem a pasta, daí a contagem: um teste
/// terminando não pode apagar a ROM que o vizinho acabou de escrever. Cada
/// gêmeo é outro processo, com a pasta e o guard dele.
struct Scratch;

fn scratch() -> Scratch {
    let mut holders = SCRATCH_HOLDERS.lock().unwrap_or_else(|e| e.into_inner());
    *holders += 1;
    tmp_dir();
    Scratch
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let mut holders = SCRATCH_HOLDERS.lock().unwrap_or_else(|e| e.into_inner());
        *holders -= 1;
        if *holders == 0 {
            let _ = std::fs::remove_dir_all(tmp_path());
        }
    }
}

fn open_at(core: &Path, rom: &Path, system: Option<&Path>) -> DesktopCore {
    let tmp = tmp_dir();
    let cores_dir = core.parent().map_or_else(|| tmp.clone(), Path::to_path_buf);
    let system = system.map_or_else(|| tmp.clone(), Path::to_path_buf);
    if let Ok(raw) = std::env::var("REEMU_NETPLAY_OPTIONS") {
        let opts = parse_options(&raw)
            .unwrap_or_else(|| panic!("REEMU_NETPLAY_OPTIONS={raw:?} é inválido"));
        if !opts.is_empty() {
            set_pending_core_option_values(opts);
        }
    }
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
/// roda os frames com o input da semente (`play_twin`; com
/// `REEMU_NETPLAY_TWIN_ROLLBACK=1`, o gêmeo B, com rollbacks) e imprime
/// `HASH <frame> <xxh32>` a cada 60 frames e `DONE <frames> <rollbacks>
/// headless=<n> resim_hashes=<n>` no fim (rollbacks executados, não planejados). Chamado pelo próprio binário de teste (`current_exe()`), uma vez por
/// processo, porque libretro é uma instância por processo.
#[test]
#[ignore = "papel de processo filho dos testes de gêmeos"]
fn twin_child() {
    let Some(core) = std::env::var_os("REEMU_NETPLAY_TWIN_CORE") else {
        return; // chamado à mão com --ignored: não imprime nada
    };
    let _tmp = scratch();
    let rom = std::env::var_os("REEMU_NETPLAY_TWIN_ROM").expect("REEMU_NETPLAY_TWIN_ROM");
    let system = std::env::var_os("REEMU_NETPLAY_TWIN_SYSTEM").map(PathBuf::from);
    let frames = env_required("REEMU_NETPLAY_TWIN_FRAMES", parse_frames);
    let seed = env_required("REEMU_NETPLAY_TWIN_SEED", |v| v.parse().ok());
    let buttons = env_required("REEMU_NETPLAY_TWIN_BUTTONS", parse_buttons);

    let rollback = std::env::var("REEMU_NETPLAY_TWIN_ROLLBACK").is_ok_and(|v| v == "1");
    let handoff = match (
        std::env::var_os("REEMU_NETPLAY_TWIN_STATE_OUT"),
        std::env::var_os("REEMU_NETPLAY_TWIN_STATE_IN"),
    ) {
        (Some(p), None) => Some(Handoff::Write(PathBuf::from(p))),
        (None, Some(p)) => Some(Handoff::Load(PathBuf::from(p))),
        (None, None) => None,
        (Some(_), Some(_)) => {
            panic!("REEMU_NETPLAY_TWIN_STATE_OUT e REEMU_NETPLAY_TWIN_STATE_IN juntos")
        }
    };

    let mut c = open_at(Path::new(&core), Path::new(&rom), system.as_deref());
    let inputs = seeded_inputs(seed, frames, buttons);
    let plan = if rollback {
        rollback_plan(seed, frames)
    } else {
        Vec::new()
    };
    // o libtest deixa "test twin_child ... " sem quebra de linha: começa limpo
    println!();
    let run = play_twin(&mut c, &inputs, &plan, handoff.as_ref());
    // só o core falso conta frames headless (SRAM[8..12], fora da RAM hasheada)
    let headless = if Path::new(&core) == Path::new(testcore_path()) {
        c.save_ram()
            .filter(|r| r.len() >= 12)
            .map_or("-".to_string(), |r| {
                u32::from_le_bytes([r[8], r[9], r[10], r[11]]).to_string()
            })
    } else {
        "-".to_string()
    };
    println!(
        "DONE {frames} {} headless={headless} resim_hashes={} handoff={}",
        run.rollbacks, run.resim_hashes, run.handoff
    );
}

/// Passagem do estado do gêmeo A ao B depois do primeiro frame, como o
/// convidado parte do estado do host (D204): A escreve o estado em contexto
/// normal (`serialize_state`, o que cruza processos) e B o carrega com
/// `restore_state`. A escrita vai para `.part` e é renomeada, para B nunca ler
/// um arquivo pela metade.
enum Handoff {
    Write(PathBuf),
    Load(PathBuf),
}

fn do_handoff(c: &mut DesktopCore, h: &Handoff) -> &'static str {
    match h {
        Handoff::Write(path) => {
            let bytes = c
                .serialize_state()
                .expect("handoff: o core não serializa depois do primeiro frame");
            let part = path.with_extension("part");
            std::fs::write(&part, &bytes).expect("handoff: escreve o estado");
            std::fs::rename(&part, path).expect("handoff: publica o estado");
            "written"
        }
        Handoff::Load(path) => {
            let deadline = Instant::now() + HANDOFF_WAIT;
            let bytes = loop {
                if let Ok(b) = std::fs::read(path) {
                    break b;
                }
                assert!(
                    Instant::now() < deadline,
                    "handoff: o estado do gêmeo A não apareceu em {HANDOFF_WAIT:?}"
                );
                std::thread::sleep(Duration::from_millis(50));
            };
            assert!(
                c.restore_state(&bytes),
                "handoff: o core recusou o estado do gêmeo A"
            );
            "loaded"
        }
    }
}

/// Pontos de rollback do gêmeo B, `(k, d)`: depois do frame `k`, `d` frames
/// (1 a 8) de previsão errada. Um a cada ~120 frames (o intervalo sorteado vai
/// de 60 a 180), de uma sequência da semente separada da do input; `k` nunca é
/// menor que 60, e `k + d` nunca passa de `frames`.
fn rollback_plan(seed: u64, frames: u32) -> Vec<(usize, usize)> {
    let mut next = xorshift(seed ^ 0xA076_1D64_78BD_642F);
    let mut plan = Vec::new();
    let mut k = 0usize;
    loop {
        k += 60 + (next() % 121) as usize;
        let d = 1 + (next() % MAX_ROLLBACK as u64) as usize;
        if k + d > frames as usize {
            return plan;
        }
        plan.push((k, d));
        k += d;
    }
}

/// `HASH <frame> <xxh32>` quando `frame` (1 = o primeiro) é múltiplo de 60;
/// devolve se imprimiu.
fn emit_hash(c: &mut DesktopCore, frame: usize) -> bool {
    let due = (frame as u32).is_multiple_of(HASH_EVERY);
    if due {
        println!("HASH {frame} {:08x}", ram_hash(c));
    }
    due
}

/// Salva o estado de rewind em `buf`, com o tamanho que o core dá AGORA
/// (perguntado a cada save: um core `MUST_INITIALIZE` devolve 0 antes do
/// primeiro frame, e o tamanho pode mudar). `buf` fica com exatamente esse
/// comprimento, então um restore nunca vê cauda de um save anterior.
fn save_rewind(c: &mut DesktopCore, buf: &mut Vec<u8>, what: &str) {
    let size = c.rewind_serialize_size();
    assert!(
        size > 0,
        "{what}: o core não dá tamanho de savestate de rewind"
    );
    buf.clear();
    buf.resize(size, 0);
    assert!(c.serialize_rewind_into(buf), "{what}: salvar falhou");
}

/// O que `play_twin` fez de fato.
struct TwinRun {
    /// Rollbacks executados.
    rollbacks: usize,
    /// `HASH` que saíram de frames re-simulados (dentro de uma janela de
    /// rollback, o último ao vivo inclusive).
    resim_hashes: usize,
    /// `written` (A publicou o estado), `loaded` (B partiu dele) ou `none`.
    handoff: &'static str,
}

/// Roda a partida de um gêmeo; só imprime o `HASH` de um frame quando ele fica
/// final. Sem `plan` (gêmeo A), tudo ao vivo. Em cada `(k, d)` do plano (gêmeo
/// B), o que o motor faz quando a previsão erra: salva o estado depois do frame
/// `k`, roda `k+1..=k+d` ao vivo repetindo o último input real de cada porta
/// (a previsão; nada impresso), restaura, re-simula `k+1..k+d` em headless com
/// o input real e roda `k+d` ao vivo. Como o motor, salva o estado antes de
/// cada frame re-simulado e antes do ao vivo. Depois do primeiro frame, faz a
/// passagem de estado pedida (`handoff`): A escreve, B carrega.
fn play_twin(
    c: &mut DesktopCore,
    inputs: &[Inputs],
    plan: &[(usize, usize)],
    handoff: Option<&Handoff>,
) -> TwinRun {
    let (mut saved, mut scratch) = (Vec::new(), Vec::new());
    let mut run = TwinRun {
        rollbacks: 0,
        resim_hashes: 0,
        handoff: "none",
    };
    let mut plan = plan.iter().copied().peekable();
    let mut done = 0usize; // frames finais
    while done < inputs.len() {
        let Some((k, d)) = plan.next_if(|&(k, _)| k == done) else {
            step(c, inputs[done]);
            done += 1;
            emit_hash(c, done);
            if done == 1 {
                if let Some(h) = handoff {
                    run.handoff = do_handoff(c, h);
                }
            }
            continue;
        };
        save_rewind(c, &mut saved, &format!("rollback depois do frame {k}"));
        let predicted = inputs[k - 1];
        for _ in 0..d {
            step(c, predicted);
        }
        assert!(
            c.restore_rewind_state(&saved),
            "rollback depois do frame {k}: restaurar falhou"
        );
        for (i, input) in inputs[k..k + d].iter().enumerate() {
            let frame = k + i + 1;
            save_rewind(c, &mut scratch, &format!("re-simulação do frame {frame}"));
            if frame < k + d {
                step_headless(c, *input);
            } else {
                step(c, *input);
            }
            if emit_hash(c, frame) {
                run.resim_hashes += 1;
            }
        }
        run.rollbacks += 1;
        done = k + d;
    }
    run
}

/// Quantos `HASH` caem em frames re-simulados do plano (frames `k+1..=k+d`).
fn resim_hash_count(plan: &[(usize, usize)]) -> usize {
    plan.iter()
        .map(|&(k, d)| {
            (k + 1..=k + d)
                .filter(|f| (*f as u32).is_multiple_of(HASH_EVERY))
                .count()
        })
        .sum()
}

/// Frames re-simulados em headless pelo plano (`d - 1` por rollback).
fn resim_headless_count(plan: &[(usize, usize)]) -> usize {
    plan.iter().map(|&(_, d)| d - 1).sum()
}

/// Saída de um filho: as linhas `HASH` em ordem, e o `DONE` com os frames
/// rodados, os rollbacks executados, os frames headless contados pelo core
/// falso e os `HASH` de frames re-simulados.
struct TwinOutput {
    hashes: Vec<(u32, String)>,
    done: Option<u32>,
    rollbacks: u32,
    /// Frames headless que o core falso contou na SRAM (`headless=-` nos
    /// outros cores).
    headless: Option<u32>,
    resim_hashes: u32,
    /// `written`, `loaded` ou `none` (ver `Handoff`).
    handoff: Option<String>,
}

/// O que vem depois da última ocorrência de `tag` na linha.
fn after_tag<'a>(line: &'a str, tag: &str) -> Option<&'a str> {
    line.rfind(tag).map(|i| line[i + tag.len()..].trim())
}

/// O stdout do filho é dividido com o core, que também imprime (o snes9x, por
/// exemplo); o stdio do C, em pipe, sai em blocos, e um bloco sem quebra de
/// linha gruda na frente da nossa linha. Por isso `HASH ` e `DONE ` valem em
/// qualquer posição da linha: a nossa sempre a termina.
fn parse_twin_output(stdout: &str) -> TwinOutput {
    let mut out = TwinOutput {
        hashes: Vec::new(),
        done: None,
        rollbacks: 0,
        headless: None,
        resim_hashes: 0,
        handoff: None,
    };
    for line in stdout.lines() {
        if let Some(rest) = after_tag(line, "HASH ") {
            let mut f = rest.split_whitespace();
            if let (Some(frame), Some(hash)) = (f.next(), f.next()) {
                if let Ok(frame) = frame.parse() {
                    out.hashes.push((frame, hash.to_string()));
                }
            }
        } else if let Some(rest) = after_tag(line, "DONE ") {
            let mut f = rest.split_whitespace();
            out.done = f.next().and_then(|v| v.parse().ok());
            out.rollbacks = f.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            out.headless = f
                .next()
                .and_then(|v| v.strip_prefix("headless="))
                .and_then(|v| v.parse().ok());
            out.resim_hashes = f
                .next()
                .and_then(|v| v.strip_prefix("resim_hashes="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            out.handoff = f
                .next()
                .and_then(|v| v.strip_prefix("handoff="))
                .map(str::to_string);
        }
    }
    out
}

/// Papel de um gêmeo: A roda tudo ao vivo e pode publicar o estado depois do
/// primeiro frame; B faz rollback e pode partir do estado do A.
enum TwinRole<'a> {
    A { state_out: Option<&'a Path> },
    B { state_in: Option<&'a Path> },
}

/// Relança este binário de teste no papel `twin_child`, no papel `role`.
fn spawn_twin(
    core: &Path,
    rom: &Path,
    system: Option<&Path>,
    frames: u32,
    seed: u64,
    buttons: u16,
    role: TwinRole<'_>,
) -> Child {
    let exe = std::env::current_exe().expect("caminho do binário de teste");
    let mut cmd = Command::new(exe);
    cmd.args(["--exact", "twin_child", "--ignored", "--nocapture"])
        .env("REEMU_NETPLAY_TWIN_CORE", core)
        .env("REEMU_NETPLAY_TWIN_ROM", rom)
        .env("REEMU_NETPLAY_TWIN_FRAMES", frames.to_string())
        .env("REEMU_NETPLAY_TWIN_SEED", seed.to_string())
        .env("REEMU_NETPLAY_TWIN_BUTTONS", format!("0x{buttons:04x}"));
    match role {
        TwinRole::A { state_out } => {
            cmd.env("REEMU_NETPLAY_TWIN_ROLLBACK", "0");
            if let Some(p) = state_out {
                cmd.env("REEMU_NETPLAY_TWIN_STATE_OUT", p);
            }
        }
        TwinRole::B { state_in } => {
            cmd.env("REEMU_NETPLAY_TWIN_ROLLBACK", "1");
            if let Some(p) = state_in {
                cmd.env("REEMU_NETPLAY_TWIN_STATE_IN", p);
            }
        }
    }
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

/// O gêmeo A (tudo ao vivo) e, 1,5 s depois, o gêmeo B (com rollbacks), com
/// as mesmas entradas; B parte do estado que A publicou depois do primeiro
/// frame (D204); compara o que cada um imprimiu e devolve a linha `TWINS`.
fn run_twins(
    core: &Path,
    rom: &Path,
    system: Option<&Path>,
    frames: u32,
    seed: u64,
    buttons: u16,
) -> String {
    let state = tmp_dir().join(format!("twin-handoff-{}-{seed}.state", stem_of(core)));
    let _ = std::fs::remove_file(&state);
    let a = spawn_twin(
        core,
        rom,
        system,
        frames,
        seed,
        buttons,
        TwinRole::A {
            state_out: Some(&state),
        },
    );
    let delay = env_or(
        "REEMU_NETPLAY_TWIN_DELAY_MS",
        TWIN_B_DELAY.as_millis() as u64,
        |v| v.parse().ok(),
    );
    std::thread::sleep(Duration::from_millis(delay));
    let b = spawn_twin(
        core,
        rom,
        system,
        frames,
        seed,
        buttons,
        TwinRole::B {
            state_in: Some(&state),
        },
    );
    let (a, b) = (twin_output("A", a), twin_output("B", b));
    let _ = std::fs::remove_file(&state);
    if let Err(e) = compare_twins(&a, &b, frames) {
        panic!("{e}");
    }
    assert_eq!(
        a.handoff.as_deref(),
        Some("written"),
        "o gêmeo A publica o estado depois do primeiro frame"
    );
    assert_eq!(
        b.handoff.as_deref(),
        Some("loaded"),
        "o gêmeo B parte do estado do A"
    );
    let plan = rollback_plan(seed, frames);
    assert_eq!(a.rollbacks, 0, "o gêmeo A roda tudo ao vivo");
    assert_eq!(
        b.rollbacks as usize,
        plan.len(),
        "o gêmeo B executou menos rollbacks que o plano"
    );
    assert_eq!(a.resim_hashes, 0, "o gêmeo A não re-simula frame nenhum");
    assert_eq!(
        b.resim_hashes as usize,
        resim_hash_count(&plan),
        "HASH de frames re-simulados do gêmeo B"
    );
    if testcore_path() == core.to_string_lossy() {
        assert_eq!(a.headless, Some(0), "o gêmeo A nunca roda headless");
        assert_eq!(
            b.headless.map(|n| n as usize),
            Some(resim_headless_count(&plan)),
            "o gêmeo B re-simula em headless: o core falso contou outro número"
        );
    }
    format!(
        "TWINS core={} frames={frames} buttons=0x{:04x} ports={PORTS} rollbacks={} hashes={} resim_hashes={} handoff=1 ok",
        stem_of(core),
        ALLOWED & buttons,
        b.rollbacks,
        a.hashes.len(),
        b.resim_hashes
    )
}

// ---------------------------------------------------------------------------
// Fidelidade do savestate
// ---------------------------------------------------------------------------

/// Resultado da fidelidade: linha impressa, tamanho do estado de rewind e
/// quirks de serialização que o core declarou.
struct Fidelity {
    line: String,
    state_bytes: usize,
    quirks: u64,
}

/// Roda sobre um core já carregado: libretro é uma instância por processo,
/// então quem chama carrega uma vez e reusa a instância (ver `verify_core`).
fn run_fidelity(c: &mut DesktopCore, name: &str, frames: u32, seed: u64, buttons: u16) -> Fidelity {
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
        let frame = cursor;
        assert!(
            c.serialize_rewind_into(&mut buf),
            "ponto {k} (frame {frame}): salvar falhou"
        );
        advance(c, &mut cursor, FIDELITY_ADVANCE);
        let a = ram_hash(c);
        assert!(
            c.restore_rewind_state(&buf),
            "ponto {k} (frame {frame}): restaurar falhou"
        );
        resimulate(c, &inputs[frame..cursor]);
        let b = ram_hash(c);
        assert_eq!(a, b, "ponto {k} (frame {frame})");
    }

    // contexto normal de savestate, uma vez
    advance(c, &mut cursor, stride);
    let frame = cursor;
    let state = c.serialize_state().expect("serialize_state");
    advance(c, &mut cursor, FIDELITY_ADVANCE);
    let a = ram_hash(c);
    assert!(c.restore_state(&state), "restore_state falhou");
    resimulate(c, &inputs[frame..cursor]);
    let b = ram_hash(c);
    assert_eq!(a, b, "contexto normal de savestate (frame {frame})");

    Fidelity {
        line: format!(
            "FIDELITY core={name} points={FIDELITY_POINTS} advance={FIDELITY_ADVANCE} \
             state_bytes={size} quirks=0x{quirks:x} ok"
        ),
        state_bytes: size,
        quirks,
    }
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

/// Custo de um rollback de 4 frames, como o motor executa: restaura, salva e
/// roda em headless cada um dos 4 frames, salva e roda o frame ao vivo.
fn rollback4_us(serialize: u128, restore: u128, headless: u128, live: u128) -> u128 {
    restore + 4 * (serialize + headless) + serialize + live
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
    let (ms, mr, mh, ml) = (max(&ser), max(&res), max(&head), max(&live));
    let total_us = rollback4_us(s, r, h, l);
    let worst_us = rollback4_us(ms, mr, mh, ml);
    let line = format!(
        "BUDGET core={name} fps={fps:.2} serialize={s} restore={r} headless={h} live={l} \
         total4={total_us} budget={budget_us} worst4={worst_us} \
         (max serialize={ms} restore={mr} headless={mh} live={ml})"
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

/// Sem `REEMU_NETPLAY_CORE` nem `REEMU_NETPLAY_ROM`, avisa e devolve `None`
/// (o teste passa sem fazer nada). Configuração pela metade ou inválida é
/// `panic!`: um erro de digitação não pode virar "ok" nem o valor padrão.
fn real_env() -> Option<RealEnv> {
    let (core, rom) = match (
        std::env::var_os("REEMU_NETPLAY_CORE"),
        std::env::var_os("REEMU_NETPLAY_ROM"),
    ) {
        (Some(core), Some(rom)) => (core, rom),
        (None, None) => {
            eprintln!("defina REEMU_NETPLAY_CORE e REEMU_NETPLAY_ROM");
            return None;
        }
        (Some(_), None) => panic!("REEMU_NETPLAY_CORE definida sem REEMU_NETPLAY_ROM"),
        (None, Some(_)) => panic!("REEMU_NETPLAY_ROM definida sem REEMU_NETPLAY_CORE"),
    };
    Some(RealEnv {
        core: PathBuf::from(core),
        rom: PathBuf::from(rom),
        system: std::env::var_os("REEMU_NETPLAY_SYSTEM").map(PathBuf::from),
        frames: env_or("REEMU_NETPLAY_FRAMES", DEFAULT_FRAMES, parse_frames),
        seed: env_or("REEMU_NETPLAY_SEED", DEFAULT_SEED, |v| v.parse().ok()),
        buttons: env_or("REEMU_NETPLAY_BUTTONS", 0xffff, parse_buttons),
    })
}

/// Variável opcional: ausente, o padrão; presente e inválida, `panic!`.
fn env_or<T>(name: &str, default: T, parse: impl Fn(&str) -> Option<T>) -> T {
    match std::env::var(name) {
        Ok(v) => parse(v.trim()).unwrap_or_else(|| panic!("{name}={v:?} é inválido")),
        Err(std::env::VarError::NotPresent) => default,
        Err(e) => panic!("{name}: {e}"),
    }
}

/// Variável que o pai sempre passa ao filho.
fn env_required<T>(name: &str, parse: impl Fn(&str) -> Option<T>) -> T {
    let v = std::env::var(name).unwrap_or_else(|e| panic!("{name}: {e}"));
    parse(v.trim()).unwrap_or_else(|| panic!("{name}={v:?} é inválido"))
}

/// Número de frames, maior que zero.
fn parse_frames(v: &str) -> Option<u32> {
    v.parse().ok().filter(|&f| f > 0)
}

/// Máscara de botões do retropad: hex com `0x` ou `0X`, ou decimal. `None`
/// para qualquer outra coisa, inclusive valor acima de 16 bits.
fn parse_buttons(v: &str) -> Option<u16> {
    let (digits, radix) = match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(hex) => (hex, 16),
        None => (v, 10),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    u16::from_str_radix(digits, radix).ok()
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
    let _tmp = scratch();
    let rom = tmp_dir().join("twin.rom");
    std::fs::write(&rom, b"NETPLAY!").expect("escreve a ROM");
    // semente 20: dois múltiplos de 60 caem dentro de janelas re-simuladas
    // (com a 7, nenhum caía, e um input errado na re-simulação passava)
    let plan = rollback_plan(20, 600);
    let rollbacks = plan.len();
    assert!(rollbacks > 0, "a semente 20 dá rollbacks em 600 frames");
    assert!(
        resim_hash_count(&plan) > 0,
        "a semente 20 tem HASH em frame re-simulado"
    );
    assert!(
        resim_headless_count(&plan) > 0,
        "a semente 20 re-simula frames em headless"
    );
    // `run_twins` confere, com o core falso, headless > 0 em B, == 0 em A e
    // igual à soma dos frames re-simulados do plano
    let summary = run_twins(Path::new(testcore_path()), &rom, None, 600, 20, 0xffff);
    assert!(summary.contains("hashes=10"), "{summary}");
    assert!(
        summary.contains(&format!("rollbacks={rollbacks} ")),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("resim_hashes={} ", resim_hash_count(&plan))),
        "{summary}"
    );
}

/// Controle negativo: o core falso espelha o frame e o input na WRAM, então
/// filhos com sementes diferentes divergem, e a comparação acusa.
#[test]
fn twins_with_different_inputs_diverge() {
    let _tmp = scratch();
    let rom = tmp_dir().join("twin-diverge.rom");
    std::fs::write(&rom, b"NETPLAY!").expect("escreve a ROM");
    let core = Path::new(testcore_path());
    let a = spawn_twin(
        core,
        &rom,
        None,
        600,
        7,
        0xffff,
        TwinRole::A { state_out: None },
    );
    let b = spawn_twin(
        core,
        &rom,
        None,
        600,
        8,
        0xffff,
        TwinRole::A { state_out: None },
    );
    let (a, b) = (twin_output("A", a), twin_output("B", b));
    let err = compare_twins(&a, &b, 600).expect_err("sementes diferentes têm de divergir");
    assert!(err.contains("divergem"), "{err}");
}

#[test]
fn compare_twins_catches_each_kind_of_failure() {
    let out = |hashes: &[(u32, &str)], done| TwinOutput {
        hashes: hashes.iter().map(|(f, h)| (*f, h.to_string())).collect(),
        done,
        rollbacks: 0,
        headless: None,
        resim_hashes: 0,
        handoff: None,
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
    let _tmp = scratch();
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
    let _tmp = scratch();
    let mut c = open_at(&e.core, &e.rom, e.system.as_deref());
    println!(
        "{}",
        run_fidelity(&mut c, &stem_of(&e.core), e.frames, e.seed, e.buttons).line
    );
}

#[test]
#[ignore = "precisa de core e ROM reais (REEMU_NETPLAY_CORE/ROM)"]
fn rollback_fits_the_frame_budget() {
    let Some(e) = real_env() else { return };
    let _g = serial();
    let _tmp = scratch();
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
    let _tmp = scratch();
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
    let fidelity = run_fidelity(&mut c, &stem, e.frames, e.seed, e.buttons);
    println!("{}", fidelity.line);
    let budget = run_budget(&mut c, &stem, e.seed, e.buttons);
    println!("{}", budget.line);

    let dir = e.core.parent().unwrap_or_else(|| Path::new("."));
    let version = core_version(dir, &stem).unwrap_or_else(|| "unknown".to_string());
    println!(
        "VERIFIED core_id={stem} library_version={} tested_on={} machine={}-{} \
         buttons=0x{:04x} ports={PORTS} quirks=0x{:x} state_bytes={} rollback_us={} budget_us={}",
        field(&version),
        field(&today()),
        std::env::consts::OS,
        std::env::consts::ARCH,
        ALLOWED & e.buttons,
        fidelity.quirks,
        fidelity.state_bytes,
        budget.total_us,
        budget.budget_us,
    );
}

/// Valor de campo da linha `VERIFIED`: entre aspas (com escape, como literal
/// Rust) quando tem espaço, aspas ou está vazio; puro nos outros casos.
fn field(v: &str) -> String {
    if v.is_empty() || v.chars().any(|c| c.is_whitespace() || c == '"') {
        format!("{v:?}")
    } else {
        v.to_string()
    }
}

#[test]
fn ram_hash_falls_back_to_the_state() {
    let _g = serial();
    let _tmp = scratch();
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

#[test]
fn rollback_plan_spreads_short_rollbacks_over_the_match() {
    let plan = rollback_plan(1, 10_000);
    // um a cada ~120 frames: entre 60 e 180 de intervalo, mais o próprio rollback
    assert!((50..=170).contains(&plan.len()), "{} rollbacks", plan.len());
    let mut end = 0;
    for &(k, d) in &plan {
        assert!(k >= end + 60, "intervalo curto em {k}");
        assert!((1..=MAX_ROLLBACK).contains(&d), "d={d}");
        end = k + d;
    }
    assert!(end <= 10_000);
    assert_eq!(plan, rollback_plan(1, 10_000));
    assert!(rollback_plan(1, 59).is_empty());
}

#[test]
fn rollback_cost_counts_a_save_per_frame() {
    // restore 10 + 4 × (save 1 + headless 100) + save 1 + ao vivo 200
    assert_eq!(rollback4_us(1, 10, 100, 200), 615);
}

#[test]
fn twin_output_survives_core_text_glued_to_the_line() {
    let out = parse_twin_output(
        "\nMap_LoROMMapHASH 60 0000abcd\nHASH 120 1111ffff\nsem quebraDONE 600 4\n",
    );
    assert_eq!(
        out.hashes,
        vec![(60, "0000abcd".to_string()), (120, "1111ffff".to_string())]
    );
    assert_eq!(out.done, Some(600));
    assert_eq!(out.rollbacks, 4);
}

#[test]
fn parse_buttons_takes_hex_or_decimal_and_nothing_else() {
    assert_eq!(parse_buttons("0x01fd"), Some(0x01fd));
    assert_eq!(parse_buttons("0X01FD"), Some(0x01fd));
    assert_eq!(parse_buttons("0xffff"), Some(0xffff));
    assert_eq!(parse_buttons("509"), Some(509));
    for bad in [
        "01fd", "0x10000", "65536", "", "0x", "0x+1", "+5", "-1", "0x01fd ",
    ] {
        assert_eq!(parse_buttons(bad), None, "{bad:?}");
    }
}

#[test]
fn parse_frames_refuses_zero_and_garbage() {
    assert_eq!(parse_frames("10000"), Some(10_000));
    assert_eq!(parse_frames("0"), None);
    assert_eq!(parse_frames("10_000"), None);
}

#[test]
fn verified_fields_with_spaces_are_quoted() {
    assert_eq!(field("0.9.9"), "0.9.9");
    assert_eq!(field("1.63 204ea1c"), "\"1.63 204ea1c\"");
    assert_eq!(field("(SVN) fb919fb"), "\"(SVN) fb919fb\"");
    assert_eq!(field(""), "\"\"");
}

#[test]
fn generator_never_presses_buttons_outside_the_allowed_mask() {
    let inputs = seeded_inputs(1, 10_000, 0xffff);
    assert!(inputs.iter().all(|i| i.iter().all(|m| m & !ALLOWED == 0)));
    // nunca Start com Select
    assert!(inputs
        .iter()
        .all(|i| i.iter().all(|m| m & 0b1100 != 0b1100)));
    let gb = seeded_inputs(1, 10_000, 0x01fd);
    assert!(gb.iter().all(|i| i.iter().all(|m| m & !0x01fd == 0)));
}

// ---------------------------------------------------------------------------
// Fase 1b: rodada de relógio de cartucho (RTC, D225)
// ---------------------------------------------------------------------------

/// `chave=valor;chave2=valor2` para `REEMU_NETPLAY_OPTIONS`. Vazio devolve mapa
/// vazio; entrada sem `=` ou com chave vazia devolve `None`.
fn parse_options(raw: &str) -> Option<std::collections::HashMap<String, String>> {
    let mut map = std::collections::HashMap::new();
    for part in raw.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (k, v) = part.split_once('=')?;
        let k = k.trim();
        let v = v.trim();
        if k.is_empty() || v.is_empty() {
            return None;
        }
        map.insert(k.to_string(), v.to_string());
    }
    Some(map)
}

/// ROM sintética de Game Boy (32 KiB, sem marca/logo de terceiros) com tipo
/// `0x10` (`MBC3+TIMER+RAM+BATTERY`). Habilita o RTC do MBC3, faz o latch
/// (`0 -> $6000`, `1 -> $6000`) e copia os cinco registradores (`$08..=$0C`:
/// segundos, minutos, horas, dias baixo e alto) para a WRAM `$C001..=$C005` a
/// cada volta, além das duas linhas do joypad (`$C006`, `$C007`) e de um
/// contador de voltas (`$C008`). `$C000` recebe `0xA5` para o teste confirmar
/// que o código rodou e que os segundos avançaram na RAM hasheada.
fn gb_rtc_rom() -> Vec<u8> {
    let mut rom = vec![0u8; 32 * 1024];
    rom[0x0100..0x0104].copy_from_slice(&[0x00, 0xC3, 0x50, 0x01]); // NOP; JP $0150
    rom[0x0134..0x013F].copy_from_slice(b"REEMURTCGB\0");
    rom[0x0143] = 0x00; // DMG
    rom[0x0147] = 0x10; // MBC3+TIMER+RAM+BATTERY
    rom[0x0148] = 0x00; // 32 KiB
    rom[0x0149] = 0x02; // 8 KiB SRAM
    let chk = rom[0x0134..=0x014C]
        .iter()
        .fold(0u8, |x, &b| x.wrapping_sub(b).wrapping_sub(1));
    rom[0x014D] = chk;
    #[rustfmt::skip]
    let code: &[u8] = &[
        0xF3,             // $0150 DI
        0x31, 0xFE, 0xFF, //       LD SP, $FFFE
        0x3E, 0xA5,       //       LD A, $A5
        0xEA, 0x00, 0xC0, //       LD ($C000), A
        0x3E, 0x0A,       //       LD A, $0A
        0xEA, 0x00, 0x00, //       LD ($0000), A  ; habilita RAM/RTC
        // laço ($015E):
        0xAF,             //       XOR A
        0xEA, 0x00, 0x60, //       LD ($6000), A
        0x3C,             //       INC A
        0xEA, 0x00, 0x60, //       LD ($6000), A  ; latch do RTC
        0x21, 0x01, 0xC0, //       LD HL, $C001
        0x06, 0x08,       //       LD B, $08
        // laço_rtc ($016B):
        0x78,             //       LD A, B
        0xEA, 0x00, 0x40, //       LD ($4000), A
        0xFA, 0x00, 0xA0, //       LD A, ($A000)
        0x22,             //       LD (HL+), A
        0x04,             //       INC B
        0x78,             //       LD A, B
        0xFE, 0x0D,       //       CP $0D
        0x20, 0xF2,       //       JR NZ, $016B
        // joypad + contador:
        0x3E, 0x20,       //       LD A, $20
        0xE0, 0x00,       //       LDH ($00), A
        0xF0, 0x00,       //       LDH A, ($00)
        0xF0, 0x00,       //       LDH A, ($00)
        0x22,             //       LD (HL+), A    ; $C006
        0x3E, 0x10,       //       LD A, $10
        0xE0, 0x00,       //       LDH ($00), A
        0xF0, 0x00,       //       LDH A, ($00)
        0xF0, 0x00,       //       LDH A, ($00)
        0x22,             //       LD (HL+), A    ; $C007
        0x34,             //       INC (HL)       ; $C008
        0xC3, 0x5E, 0x01, //       JP $015E
    ];
    rom[0x0150..0x0150 + code.len()].copy_from_slice(code);
    rom
}

/// ROM sintética de GBA (ARM32, sem marca/logo de terceiros) com código `AXVE`
/// para o core ligar o chip S-3511A no GPIO (`$080000C4..$080000C8`). Salta
/// para `$0100` (fora da janela do GPIO), envia o comando `0x65` (leitura de
/// data/hora, 7 bytes BCD: ano, mês, dia, dia da semana, hora, minuto, segundo)
/// em MSB-first e lê a resposta em LSB-first para a EWRAM `$02000001..=$02000007`
/// (`RETRO_MEMORY_SYSTEM_RAM` no VBA-M), mais `KEYINPUT` em `$02000008` e um
/// contador de voltas em `$0200000C`.
fn gba_rtc_rom() -> Vec<u8> {
    let mut rom = vec![0u8; 1024];
    rom[0x00..0x04].copy_from_slice(&0xEA00_003Eu32.to_le_bytes()); // B $0100
    rom[0xA0..0xAC].copy_from_slice(b"REEMURTCGBA\0");
    rom[0xAC..0xB2].copy_from_slice(b"AXVE00");
    rom[0xB2] = 0x96;
    let chk = rom[0xA0..=0xBC]
        .iter()
        .fold(0u8, |a, &b| a.wrapping_sub(b))
        .wrapping_sub(0x19);
    rom[0xBD] = chk;

    // Monta o programa ARM32 em $0100 e calcula os desvios dos 4 ramos pelo
    // índice da instrução, sem conta manual de deslocamento.
    let mut words: Vec<u32> = vec![
        0xE3A0_4302, // 0:  MOV  r4, #0x08000000
        0xE384_40C4, // 1:  ORR  r4, r4, #0xC4        ; GPIO_DATA
        0xE3A0_5402, // 2:  MOV  r5, #0x02000000      ; EWRAM (system_ram)
        0xE3A0_6404, // 3:  MOV  r6, #0x04000000
        0xE386_6F4C, // 4:  ORR  r6, r6, #0x130       ; KEYINPUT
        0xE3A0_0405, // 5:  MOV  r0, #0x05000000      ; paleta
        0xE3A0_101F, // 6:  MOV  r1, #0x1F
        0xE1C0_10B0, // 7:  STRH r1, [r0]
        0xE3A0_0404, // 8:  MOV  r0, #0x04000000      ; DISPCNT
        0xE3A0_1000, // 9:  MOV  r1, #0
        0xE1C0_10B0, // 10: STRH r1, [r0]
        0xE3A0_00A5, // 11: MOV  r0, #0xA5
        0xE5C5_0000, // 12: STRB r0, [r5, #0]         ; marcador
        0xE3A0_0001, // 13: MOV  r0, #1
        0xE1C4_00B4, // 14: STRH r0, [r4, #4]         ; GPIO_CTRL = 1
    ];
    let l_outer = words.len();
    words.extend_from_slice(&[
        0xE3A0_0007, // MOV  r0, #7
        0xE1C4_00B2, // STRH r0, [r4, #2]             ; GPIO_DIR = 7
        0xE3A0_0001, // MOV  r0, #1
        0xE1C4_00B0, // STRH r0, [r4, #0]             ; CS=0, SCK=1
        0xE3A0_0005, // MOV  r0, #5
        0xE1C4_00B0, // STRH r0, [r4, #0]             ; CS=1, SCK=1
        0xE3A0_1065, // MOV  r1, #0x65                ; leitura data/hora
        0xE3A0_2080, // MOV  r2, #0x80
    ]);
    let l_cmd = words.len();
    words.extend_from_slice(&[
        0xE111_0002, // TST   r1, r2
        0xE3A0_0004, // MOV   r0, #4
        0x1380_0002, // ORRNE r0, r0, #2
        0xE1C4_00B0, // STRH  r0, [r4, #0]
        0xE380_0001, // ORR   r0, r0, #1
        0xE1C4_00B0, // STRH  r0, [r4, #0]
        0xE1B0_20A2, // MOVS  r2, r2, LSR #1
    ]);
    let bne_cmd =
        0x1A00_0000 | (((l_cmd as isize - (words.len() as isize + 2)) as u32) & 0x00FF_FFFF);
    words.push(bne_cmd);

    words.extend_from_slice(&[
        0xE3A0_0005, // MOV  r0, #5
        0xE1C4_00B2, // STRH r0, [r4, #2]             ; SIO como entrada
        0xE3A0_3001, // MOV  r3, #1
    ]);
    let l_byte = words.len();
    words.extend_from_slice(&[
        0xE3A0_7000, // MOV  r7, #0
        0xE3A0_2001, // MOV  r2, #1
    ]);
    let l_bit = words.len();
    words.extend_from_slice(&[
        0xE3A0_0004, // MOV   r0, #4
        0xE1C4_00B0, // STRH  r0, [r4, #0]
        0xE3A0_0005, // MOV   r0, #5
        0xE1C4_00B0, // STRH  r0, [r4, #0]
        0xE1D4_00B0, // LDRH  r0, [r4, #0]
        0xE310_0002, // TST   r0, #2
        0x1187_7002, // ORRNE r7, r7, r2
        0xE1A0_2082, // MOV   r2, r2, LSL #1
        0xE312_0F40, // TST   r2, #0x100
    ]);
    let beq_bit =
        0x0A00_0000 | (((l_bit as isize - (words.len() as isize + 2)) as u32) & 0x00FF_FFFF);
    words.push(beq_bit);

    words.extend_from_slice(&[
        0xE7C5_7003, // STRB r7, [r5, r3]
        0xE283_3001, // ADD  r3, r3, #1
        0xE353_0008, // CMP  r3, #8
    ]);
    let bne_byte =
        0x1A00_0000 | (((l_byte as isize - (words.len() as isize + 2)) as u32) & 0x00FF_FFFF);
    words.push(bne_byte);

    words.extend_from_slice(&[
        0xE3A0_0007, // MOV  r0, #7
        0xE1C4_00B2, // STRH r0, [r4, #2]
        0xE3A0_0001, // MOV  r0, #1
        0xE1C4_00B0, // STRH r0, [r4, #0]             ; CS=0, SCK=1
        0xE1D6_00B0, // LDRH r0, [r6, #0]             ; KEYINPUT
        0xE1C5_00B8, // STRH r0, [r5, #8]
        0xE595_000C, // LDR  r0, [r5, #12]
        0xE280_0001, // ADD  r0, r0, #1
        0xE585_000C, // STR  r0, [r5, #12]
    ]);
    let b_outer =
        0xEA00_0000 | (((l_outer as isize - (words.len() as isize + 2)) as u32) & 0x00FF_FFFF);
    words.push(b_outer);

    for (i, w) in words.iter().enumerate() {
        let at = 0x100 + i * 4;
        rom[at..at + 4].copy_from_slice(&w.to_le_bytes());
    }
    rom
}

/// Rodada de relógio de cartucho (Fase 1b, D225): gera a ROM sintética com RTC
/// (`REEMU_NETPLAY_RTC=gb` ou `gba`), confirma num controle positivo que o core
/// ligou o RTC e que o registrador de segundos copiado para a RAM do sistema
/// avança de fato ao longo de ~3 s, e então roda os gêmeos com rollback (com
/// atraso padrão de 2,5 s entre A e B para o relógio do sistema não coincidir)
/// e a fidelidade de 50 pontos.
///
/// ```text
/// REEMU_NETPLAY_CORE=<dll/so> REEMU_NETPLAY_RTC=gb \
///   [REEMU_NETPLAY_BUTTONS=0x0fff] [REEMU_NETPLAY_OPTIONS="sameboy_rtc=sync to system clock"] \
///   cargo test -p core-loader-desktop --features test-fixtures \
///     --test netplay_harness -- --ignored --nocapture verify_rtc_core
/// ```
#[test]
#[ignore = "precisa de core real (REEMU_NETPLAY_CORE e REEMU_NETPLAY_RTC=gb|gba)"]
fn verify_rtc_core() {
    let (core, kind) = match (
        std::env::var_os("REEMU_NETPLAY_CORE"),
        std::env::var("REEMU_NETPLAY_RTC").ok(),
    ) {
        (Some(c), Some(k)) => (PathBuf::from(c), k),
        (None, None) => {
            eprintln!("defina REEMU_NETPLAY_CORE e REEMU_NETPLAY_RTC=gb|gba");
            return;
        }
        (Some(_), None) => panic!("REEMU_NETPLAY_CORE definida sem REEMU_NETPLAY_RTC"),
        (None, Some(_)) => panic!("REEMU_NETPLAY_RTC definida sem REEMU_NETPLAY_CORE"),
    };
    let (ext, rom_bytes, sec_idx, default_buttons) = match kind.trim() {
        "gb" => ("gb", gb_rtc_rom(), 1usize, 0x0fff_u16),
        "gba" => ("gba", gba_rtc_rom(), 7usize, 0x0dfd_u16),
        other => panic!("REEMU_NETPLAY_RTC={other:?}: esperado gb ou gba"),
    };
    let system = std::env::var_os("REEMU_NETPLAY_SYSTEM").map(PathBuf::from);
    let frames = env_or("REEMU_NETPLAY_FRAMES", 1_800, parse_frames);
    let seed = env_or("REEMU_NETPLAY_SEED", DEFAULT_SEED, |v| v.parse().ok());
    let buttons = env_or("REEMU_NETPLAY_BUTTONS", default_buttons, parse_buttons);

    let rom = tmp_dir().join(format!("rtc-probe.{ext}"));
    std::fs::write(&rom, &rom_bytes).expect("escreve a ROM de RTC");

    // 1. Controle positivo + fidelidade neste processo: o código da ROM tem de
    // rodar (`ram[0] == 0xA5`), os segundos do RTC têm de mudar na RAM em ~3 s
    // (180 frames) e a fidelidade de 50 pontos tem de bater.
    let stem = stem_of(&core);
    let fidelity = {
        let _g = serial();
        let mut c = open_at(&core, &rom, system.as_deref());
        let rtc_opts: Vec<String> = core_options()
            .into_iter()
            .filter(|o| {
                let k = o.option_key.to_ascii_lowercase();
                let d = o.display_name.to_ascii_lowercase();
                k.contains("rtc") || d.contains("rtc") || d.contains("clock")
            })
            .map(|o| format!("{}={:?} {:?}", o.option_key, o.default_value, o.option_type))
            .collect();
        println!("RTC_OPTIONS core={stem} opts=[{}]", rtc_opts.join("; "));

        let mut seen_seconds = Vec::new();
        // Aquecimento de WARMUP_FRAMES (sai da boot ROM interna do SameBoy) +
        // ~3,5 s (210 frames) amostrando os segundos do RTC na RAM do sistema.
        for f in 0..(WARMUP_FRAMES + 210) {
            step(&mut c, [0, 0]);
            if f >= WARMUP_FRAMES && (f - WARMUP_FRAMES).is_multiple_of(30) {
                let ram = c.system_ram().expect("o core expõe system_ram");
                assert_eq!(
                    ram[0], 0xA5,
                    "a ROM sintética de RTC ({ext}) não executou até a gravação na RAM (head={:02x?})",
                    &ram[..16.min(ram.len())]
                );
                if !seen_seconds.contains(&ram[sec_idx]) {
                    seen_seconds.push(ram[sec_idx]);
                }
                if f == WARMUP_FRAMES || f == WARMUP_FRAMES + 180 {
                    println!(
                        "RTC_SAMPLE core={stem} frame={f} ram_head={:02x?}",
                        &ram[..16.min(ram.len())]
                    );
                }
            }
        }
        // Core cujo RTC segue `time(NULL)` do SO roda 210 frames em < 1 s sem
        // freio e pode cair dentro do mesmo segundo civil: espera 1,1 s de
        // relógio real e roda mais alguns frames para confirmar que o segundo
        // muda na RAM.
        if seen_seconds.len() < 2 {
            std::thread::sleep(Duration::from_millis(1_100));
            for _ in 0..4 {
                step(&mut c, [0, 0]);
            }
            let ram = c.system_ram().expect("o core expõe system_ram");
            if !seen_seconds.contains(&ram[sec_idx]) {
                seen_seconds.push(ram[sec_idx]);
            }
            println!(
                "RTC_SAMPLE_WALL core={stem} ram_head={:02x?}",
                &ram[..16.min(ram.len())]
            );
        }
        assert!(
            seen_seconds.len() >= 2,
            "o registrador de segundos do RTC (ram[{sec_idx}]) não avançou após o boot: {seen_seconds:02x?}"
        );
        run_fidelity(&mut c, &stem, frames, seed, buttons)
    };
    println!("{}", fidelity.line);

    // 2. Gêmeos com rollback e relógio do sistema defasado (padrão 2,5 s se
    // REEMU_NETPLAY_TWIN_DELAY_MS não foi passada).
    if std::env::var_os("REEMU_NETPLAY_TWIN_DELAY_MS").is_none() {
        std::env::set_var("REEMU_NETPLAY_TWIN_DELAY_MS", "2500");
    }
    let twins = run_twins(&core, &rom, system.as_deref(), frames, seed, buttons);
    println!("{twins}");
    println!(
        "RTC_VERIFIED core={stem} kind={ext} frames={frames} buttons=0x{:04x} ok",
        ALLOWED & buttons
    );
}

#[test]
fn synthetic_rtc_roms_carry_valid_headers_and_checksums() {
    let gb = gb_rtc_rom();
    assert_eq!(gb.len(), 32 * 1024);
    assert_eq!(gb[0x0147], 0x10);
    let gb_chk = gb[0x0134..=0x014C]
        .iter()
        .fold(0u8, |x, &b| x.wrapping_sub(b).wrapping_sub(1));
    assert_eq!(gb[0x014D], gb_chk);

    let gba = gba_rtc_rom();
    assert_eq!(&gba[0x00AC..0x00B0], b"AXVE");
    assert_eq!(gba[0x00B2], 0x96);
    let gba_sum = gba[0x00A0..=0x00BD]
        .iter()
        .fold(0u8, |a, &b| a.wrapping_add(b));
    assert_eq!(gba_sum.wrapping_add(0x19), 0);

    assert_eq!(
        parse_options("sameboy_rtc=accurate; foo=bar")
            .unwrap()
            .get("sameboy_rtc")
            .map(String::as_str),
        Some("accurate")
    );
    assert!(parse_options("sem_igual").is_none());
}
