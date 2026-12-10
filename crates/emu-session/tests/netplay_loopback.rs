//! Netplay pela `EmuSession`, de ponta a ponta: dois `reemu-core-host` de
//! verdade, cada um na sua sessão, ligados pelo `LoopbackLink` (UDP em
//! 127.0.0.1), com o core falso, que espelha frame e input na RAM (um
//! rollback errado vira `Desync`). Os eventos chegam pelo sink e ficam
//! guardados com a hora de chegada ([`Events`]). A suíte prova que:
//!
//! - a partida entra, anda com input dos dois lados sem divergir, pausa e
//!   retoma nos dois lados (o pai de cada um segue a pausa) e termina limpa
//!   dos dois lados quando o host sai;
//! - o `.srm` do convidado não é gravado na partida, nem com a SRAM do host
//!   depois dela (D214);
//! - um par que some (processo morto, sem `Bye`), no meio da partida ou ainda
//!   no handshake, encerra a partida do outro uma vez só, por `PeerLost`, e o
//!   jogo dele volta ao normal, com o save state de volta;
//! - um link morto (o corte de teste do filho) segura os frames a 8 de
//!   rollback, avisa o stall uma vez só, passa pela marca de instável e
//!   encerra uma vez só por `PeerLost` depois dos 15 s de silêncio;
//! - à mão (`#[ignore]`), um core real joga por minutos sem desync.
//!
//! Os ajudantes `lock`, `rom`, `session` e `load` vêm de `common`, os mesmos
//! de `session.rs`. O `lock()` serializa os testes que sobem filho, e isso
//! deixa seguro o `REEMU_NETPLAY_TEST_DROP_AFTER`: a variável é do processo,
//! e só o filho subido enquanto ela existe a herda. O teste sem jogo não sobe
//! filho e não pega o `lock()`.
//!
//! Orçamento: uns 80 s somados no `cargo test -p emu-session`. A partida
//! básica leva ~5 s; o `.srm`, ~16 s (segura a partida por mais que o flush de
//! 10 s); o par que some (na partida e no handshake) e o link morto, ~20 s
//! cada (os 15 s de silêncio do motor, `DISCONNECT_AFTER_US`).

mod common;

use common::{load, lock, rom, session};
use core_ipc::{NetplayEvent, PortInput};
use emu_session::{
    srm_path, EmuSession, NetplayPrepareArgs, SessionConfig, SessionError, SessionState,
};
use netplay::{EndReason, Role, Stats, UNSTABLE_AFTER_US};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

/// Prazo do `Connected` depois do `netplay_peer` e do `Running` depois do
/// `netplay_start`.
const CONNECT_WITHIN: Duration = Duration::from_secs(10);
/// Intervalo entre duas olhadas nos eventos.
const POLL: Duration = Duration::from_millis(50);
/// Um período do core falso (60 fps).
const FRAME: Duration = Duration::from_micros(16_667);
/// Botões da partida com o core falso: a máscara das fichas verificadas.
const BUTTONS: u16 = 0x0fff;
/// Semente do input sintético (a padrão do harness de determinismo).
const SEED: u64 = 1;
/// Variável só de teste que o filho lê no `NetplayPeer` (`netplay.rs` do
/// `core-host-desktop`): corta o link depois do frame ao vivo dado.
const DROP_AFTER: &str = "REEMU_NETPLAY_TEST_DROP_AFTER";

fn prepare_args(role: Role) -> NetplayPrepareArgs {
    NetplayPrepareArgs {
        session_id: "sessao-de-teste".into(),
        role,
        system: "nes".into(),
        buttons: BUTTONS,
        stun_servers: Vec::new(),
        relay: None,
        rom_offer: false,
        relay_only: false,
    }
}

/// O que muda de uma partida de teste para outra no preparo e no início.
#[derive(Clone, Copy)]
struct Rules {
    /// `system_id` do preparo.
    system: &'static str,
    /// Botões verificados do core (`NetplayVerified::buttons`).
    buttons: u16,
    /// O `input_delay` do `netplay_start` do host; o convidado segue o host.
    host_delay: Option<u8>,
}

/// O core falso, com o atraso escolhido pelo motor.
const FAKE: Rules = Rules {
    system: "nes",
    buttons: BUTTONS,
    host_delay: None,
};

/// Os eventos de netplay de um lado, cada um com a hora em que o sink o
/// recebeu.
#[derive(Clone, Default)]
struct Events(Arc<Mutex<Vec<(Instant, NetplayEvent)>>>);

impl Events {
    /// Liga um sink novo à sessão.
    fn attach(s: &EmuSession) -> Self {
        let events = Self::default();
        let seen = events.clone();
        s.set_netplay_sink(Arc::new(move |ev| {
            seen.0.lock().unwrap().push((Instant::now(), ev));
        }));
        events
    }

    fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    fn get(&self, i: usize) -> NetplayEvent {
        self.0.lock().unwrap()[i].1.clone()
    }

    /// A hora de chegada do evento `i`.
    fn at(&self, i: usize) -> Instant {
        self.0.lock().unwrap()[i].0
    }

    /// O primeiro evento a partir de `from` que casa com `pred`: índice e hora.
    fn find(&self, from: usize, pred: impl Fn(&NetplayEvent) -> bool) -> Option<(usize, Instant)> {
        let events = self.0.lock().unwrap();
        (from..events.len())
            .find(|&i| pred(&events[i].1))
            .map(|i| (i, events[i].0))
    }

    /// Quantos eventos a partir de `from` casam com `pred`.
    fn count(&self, from: usize, pred: impl Fn(&NetplayEvent) -> bool) -> usize {
        let events = self.0.lock().unwrap();
        events[from.min(events.len())..]
            .iter()
            .filter(|(_, e)| pred(e))
            .count()
    }

    /// Espera, olhando a cada [`POLL`], um evento a partir de `from` que case
    /// com `pred`; passado o `deadline`, falha com o que chegou.
    fn wait_for(
        &self,
        from: usize,
        deadline: Instant,
        what: &str,
        pred: impl Fn(&NetplayEvent) -> bool,
    ) -> (usize, Instant) {
        loop {
            if let Some(found) = self.find(from, &pred) {
                return found;
            }
            assert!(
                Instant::now() < deadline,
                "{what}: não chegou no prazo; chegou {}",
                self.summary()
            );
            sleep(POLL);
        }
    }

    /// Os `Stats` a partir de `from`, com a hora.
    fn stats(&self, from: usize) -> Vec<(Instant, Stats)> {
        let events = self.0.lock().unwrap();
        events[from.min(events.len())..]
            .iter()
            .filter_map(|(t, e)| match e {
                NetplayEvent::Stats(s) => Some((*t, *s)),
                _ => None,
            })
            .collect()
    }

    /// O último `Stats`.
    fn last_stats(&self) -> Option<Stats> {
        self.stats(0).last().map(|(_, s)| *s)
    }

    /// O `input_delay` do `Running`.
    fn running_delay(&self) -> Option<u8> {
        let events = self.0.lock().unwrap();
        events.iter().find_map(|(_, e)| match e {
            NetplayEvent::Running { input_delay } => Some(*input_delay),
            _ => None,
        })
    }

    /// Os eventos sem os `Stats`, mais o último `Stats`: o que a mensagem de
    /// falha mostra.
    fn summary(&self) -> String {
        let events = self.0.lock().unwrap();
        let mut out: Vec<String> = events
            .iter()
            .filter(|(_, e)| !matches!(e, NetplayEvent::Stats(_)))
            .map(|(_, e)| format!("{e:?}"))
            .collect();
        if let Some((_, last)) = events
            .iter()
            .rev()
            .find(|(_, e)| matches!(e, NetplayEvent::Stats(_)))
        {
            out.push(format!("último {last:?}"));
        }
        format!("[{}]", out.join(", "))
    }

    /// Nenhum `Desync` nem `Error` na partida inteira.
    fn assert_clean(&self, side: &str) {
        let bad = self.count(0, |e| {
            matches!(e, NetplayEvent::Desync { .. } | NetplayEvent::Error(_))
        });
        assert_eq!(bad, 0, "{side}: {}", self.summary());
    }
}

/// Um lado da partida: a sessão com o jogo aberto e o sink ligado. No `drop`
/// fecha o jogo e apaga o que o teste criou para ele (`scratch`).
struct Side {
    s: EmuSession,
    events: Events,
    /// Arquivos e pastas do teste, apagados no `drop`.
    scratch: Vec<PathBuf>,
}

impl Side {
    /// Sessão nova, com o sink ligado, e o core falso aberto em `rom`.
    fn fake(rom: PathBuf) -> Self {
        let s = session();
        let events = Events::attach(&s);
        load(&s, &rom).expect("load");
        let srm = srm_path(&std::env::temp_dir(), rom.to_str().unwrap());
        Self {
            s,
            events,
            scratch: vec![rom, srm],
        }
    }

    /// O mesmo, numa ROM nova.
    fn open() -> Self {
        Self::fake(rom())
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        // O `unload` grava o `.srm`; só depois os arquivos saem.
        let _ = self.s.unload();
        for path in &self.scratch {
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(path);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// Leva host e convidado do jogo aberto ao `Connected`, na ordem do app:
/// preparo dos dois e cada um recebe a impressão digital e os candidatos do
/// outro. Os dois têm de ver o `Connected` em até 10 s do `netplay_peer`.
/// Ninguém começou: o handshake corre até o portão do `netplay_start`.
fn connect(host: &Side, guest: &Side, rules: Rules) {
    let args = |role| NetplayPrepareArgs {
        system: rules.system.into(),
        buttons: rules.buttons,
        ..prepare_args(role)
    };
    let (from_h, from_g) = (host.events.len(), guest.events.len());
    let (fp_h, cand_h) = host
        .s
        .netplay_prepare(args(Role::Host))
        .expect("preparo do host");
    let (fp_g, cand_g) = guest
        .s
        .netplay_prepare(args(Role::Guest))
        .expect("preparo do convidado");

    let peered = Instant::now();
    host.s.netplay_peer(fp_g, cand_g).unwrap();
    guest.s.netplay_peer(fp_h, cand_h).unwrap();
    let connected = |e: &NetplayEvent| matches!(e, NetplayEvent::Connected);
    let deadline = peered + CONNECT_WITHIN;
    let (_, conn_h) = host
        .events
        .wait_for(from_h, deadline, "Connected do host", connected);
    let (_, conn_g) = guest
        .events
        .wait_for(from_g, deadline, "Connected do convidado", connected);
    assert!(host.s.netplay_active() && guest.s.netplay_active());
    println!(
        "Connected {:?}/{:?} depois do peer",
        conn_h - peered,
        conn_g - peered
    );
}

/// Leva host e convidado do jogo aberto à partida rodando: [`connect`], e os
/// dois começam (host na porta 0, convidado na 1). Os dois têm de ver o
/// `Running` em até 10 s do `netplay_start`. Devolve a hora do último dos dois
/// `Running`.
fn start_match(host: &Side, guest: &Side, rules: Rules) -> Instant {
    let (from_h, from_g) = (host.events.len(), guest.events.len());
    connect(host, guest, rules);

    let started = Instant::now();
    host.s.netplay_start(rules.host_delay, 0).unwrap();
    guest.s.netplay_start(None, 1).unwrap();
    let running = |e: &NetplayEvent| matches!(e, NetplayEvent::Running { .. });
    let deadline = started + CONNECT_WITHIN;
    let (_, run_h) = host
        .events
        .wait_for(from_h, deadline, "Running do host", running);
    let (_, run_g) = guest
        .events
        .wait_for(from_g, deadline, "Running do convidado", running);
    println!(
        "Running {:?}/{:?} depois do start",
        run_h - started,
        run_g - started
    );
    run_h.max(run_g)
}

/// Gerador xorshift64*: determinístico e sem dependência. Cópia do harness de
/// determinismo (`core-loader-desktop/tests/netplay_harness.rs`).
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

/// Máscaras do retropad de uma porta, uma por frame: a máscara muda a cada 8
/// a 40 frames; só os ids 0 a 11 (nunca L2, R2, L3 nem R3), nunca Start e
/// Select juntos, e só dentro de `buttons`. Cópia do harness.
fn seeded_masks(seed: u64, frames: u32, buttons: u16) -> Vec<u16> {
    const ALLOWED: u16 = 0x0fff;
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

/// Input sintético dos dois lados, um valor por frame, com o gerador do
/// harness: o host toca a sequência da porta 0 e o convidado a da porta 1
/// (sementes por porta como no `seeded_inputs` do harness), cada um na porta
/// 0 da própria sessão, que na partida é o input local nos dois papéis. O
/// frame da vez sai do relógio desde a criação, não do frame da partida: quem
/// leva o input de um lado ao outro é o motor.
struct InputScript {
    host: Vec<u16>,
    guest: Vec<u16>,
    fps: f64,
    start: Instant,
    pushed: Option<usize>,
}

impl InputScript {
    fn new(frames: u32, buttons: u16, fps: f64) -> Self {
        let port = |p: u64| {
            seeded_masks(
                SEED ^ p.wrapping_mul(0xD1B5_4A32_D192_ED03),
                frames.max(1),
                buttons,
            )
        };
        Self {
            host: port(0),
            guest: port(1),
            fps,
            start: Instant::now(),
            pushed: None,
        }
    }

    /// Manda às duas sessões o input do frame da vez, se o frame mudou desde a
    /// última chamada. Passado o fim do roteiro, segura o último valor.
    fn push(&mut self, host: &EmuSession, guest: &EmuSession) {
        let frame = (self.start.elapsed().as_secs_f64() * self.fps) as usize;
        let i = frame.min(self.host.len() - 1);
        if self.pushed == Some(i) {
            return;
        }
        self.pushed = Some(i);
        let pad = |mask| PortInput {
            joypad_mask: mask,
            ..PortInput::default()
        };
        host.push_test_input(0, pad(self.host[i]));
        guest.push_test_input(0, pad(self.guest[i]));
    }
}

/// `REEMU_NETPLAY_TEST_DROP_AFTER` neste processo enquanto o valor vive: só o
/// filho subido nesse meio-tempo herda o corte. Sai no `drop`, inclusive se o
/// teste falhar no meio, senão os filhos dos testes seguintes cortariam também.
struct CutLinkEnv;

impl CutLinkEnv {
    fn set(after_frame: u32) -> Self {
        std::env::set_var(DROP_AFTER, after_frame.to_string());
        Self
    }
}

impl Drop for CutLinkEnv {
    fn drop(&mut self) {
        std::env::remove_var(DROP_AFTER);
    }
}

/// Bytes e hora de modificação de um arquivo. O `.srm` é trocado por `rename`
/// de um `.tmp`; uma leitura que cruza a troca tenta de novo.
fn file_now(path: &Path) -> (Vec<u8>, SystemTime) {
    for _ in 0..50 {
        if let (Ok(bytes), Ok(Ok(modified))) = (
            std::fs::read(path),
            std::fs::metadata(path).map(|m| m.modified()),
        ) {
            return (bytes, modified);
        }
        sleep(Duration::from_millis(10));
    }
    panic!("{path:?} ilegível");
}

/// Um lado com o `.srm` de antes da partida já no disco. Grava um conhecido
/// (`first` no byte 0, `0xEE` no 63), abre o jogo por alguns frames e fecha:
/// o `unload` regrava o arquivo com a SRAM que o core falso tem de fato (ele
/// escreve a marca, a porta 0 e os bits de vídeo e áudio por cima). Então abre
/// de novo. Daí em diante, gravar a SRAM própria deste lado deixa o arquivo
/// igual byte a byte, e só gravar a de outro lado (a do host) o muda.
fn open_with_srm(first: u8) -> (Side, PathBuf) {
    let rom = rom();
    let srm = srm_path(&std::env::temp_dir(), rom.to_str().unwrap());
    let mut known = vec![0u8; 64];
    known[0] = first;
    known[63] = 0xEE;
    std::fs::write(&srm, &known).unwrap();
    let side = Side::fake(rom.clone());
    let deadline = Instant::now() + Duration::from_secs(5);
    while side.s.frame_seq() < 3 {
        assert!(Instant::now() < deadline, "o core falso não rodou 3 frames");
        sleep(Duration::from_millis(10));
    }
    side.s.unload().unwrap();
    load(&side.s, &rom).expect("load de novo");
    let (settled, _) = file_now(&srm);
    assert_eq!(
        (settled.len(), settled[0], settled[63]),
        (64, first, 0xEE),
        "o .srm conhecido voltou do core"
    );
    (side, srm)
}

/// Sem `load`, não há filho: o preparo falha na hora (não espera os 30 s do
/// `NetplayLocal`), os outros comandos também, o `netplay_stop` não é erro e
/// nenhum evento chega ao sink.
#[test]
fn netplay_commands_fail_cleanly_without_a_game() {
    let s = session();
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    s.set_netplay_sink(Arc::new(move |ev| seen.lock().unwrap().push(ev)));

    let t0 = Instant::now();
    for role in [Role::Host, Role::Guest] {
        let err = s
            .netplay_prepare(prepare_args(role))
            .expect_err("sem jogo, o preparo falha");
        assert!(matches!(err, SessionError::NoGame), "{err:?}");
    }
    assert!(
        t0.elapsed() < Duration::from_secs(2),
        "o preparo sem jogo devia falhar na hora, levou {:?}",
        t0.elapsed()
    );
    assert!(!s.netplay_active());

    let peer = s.netplay_peer(String::new(), vec!["127.0.0.1:9".into()]);
    assert!(matches!(peer, Err(SessionError::NoGame)), "{peer:?}");
    let start = s.netplay_start(None, 0);
    assert!(matches!(start, Err(SessionError::NoGame)), "{start:?}");
    let delay = s.netplay_set_input_delay(2);
    assert!(matches!(delay, Err(SessionError::NoGame)), "{delay:?}");
    let pause = s.netplay_pause(true);
    assert!(matches!(pause, Err(SessionError::NoGame)), "{pause:?}");
    s.netplay_stop().expect("sem filho, o stop não é erro");

    assert!(!s.netplay_active());
    assert!(events.lock().unwrap().is_empty(), "nenhum evento sem filho");
}

/// A partida inteira com o core falso: entra (`Connected` e `Running` dos dois
/// em até 10 s), anda com input sintético dos dois lados até os dois passarem
/// do frame 200 em até 8 s do `Running`, sem `Desync` nem `Error`, com o save
/// state trancado. O frame 200 roda ~3,3 s depois do `Running` (60 fps), mas o
/// pai só o vê no `Stats` seguinte, que sai a cada 1 s: ~4 s. O prazo de 8 s é
/// o dobro disso, para uma máquina carregada. Então o convidado pausa e
/// retoma (`netplay_pause`): o host vê cada `PeerPaused` em até 2 s, e as
/// duas sessões seguem a pausa (`Paused`, depois `Running`). Depois o host sai
/// e, em até 5 s, ele vê `Ended { LocalLeft }` e o convidado
/// `Ended { PeerLeft }`, uma vez cada; a partida deixa de estar ativa e o save
/// state do host volta.
#[test]
fn two_children_play_a_match_over_loopback() {
    let _g = lock();
    let host = Side::open();
    let guest = Side::open();
    let running = start_match(&host, &guest, FAKE);

    assert_eq!(
        host.s.save_state().unwrap(),
        None,
        "na partida o save state fica trancado"
    );

    let mut script = InputScript::new(600, BUTTONS, 60.0);
    let deadline = running + Duration::from_secs(8);
    loop {
        script.push(&host.s, &guest.s);
        let frame = |side: &Side| side.events.last_stats().map_or(0, |s| s.frame);
        let (h, g) = (frame(&host), frame(&guest));
        if h > 200 && g > 200 {
            println!(
                "frame 200 passado {:?} depois do Running",
                running.elapsed()
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "8 s depois do Running, frames {h} e {g}; host {}; convidado {}",
            host.events.summary(),
            guest.events.summary()
        );
        sleep(POLL);
    }
    host.events.assert_clean("host");
    guest.events.assert_clean("convidado");
    println!("host: {:?}", host.events.last_stats());
    println!("convidado: {:?}", guest.events.last_stats());

    // A pausa vale nos dois lados, e o pai de cada lado a segue: o convidado
    // pausa e retoma, o host vê o `PeerPaused` em até 2 s, e as duas sessões
    // ficam pausadas e depois rodando.
    for on in [true, false] {
        let want = if on {
            SessionState::Paused
        } else {
            SessionState::Running
        };
        let from = host.events.len();
        let asked = Instant::now();
        guest.s.netplay_pause(on).unwrap();
        let (_, seen) = host.events.wait_for(
            from,
            asked + Duration::from_secs(2),
            &format!("PeerPaused({on}) do host"),
            |e| matches!(e, NetplayEvent::PeerPaused(p) if *p == on),
        );
        println!("PeerPaused({on}) {:?} depois do pedido", seen - asked);
        assert_eq!(host.s.state(), want, "host depois do PeerPaused({on})");
        assert_eq!(
            guest.s.state(),
            want,
            "convidado depois do netplay_pause({on})"
        );
    }

    let stopped = Instant::now();
    host.s.netplay_stop().unwrap();
    let deadline = stopped + Duration::from_secs(5);
    let (_, end_h) = host.events.wait_for(0, deadline, "Ended do host", |e| {
        matches!(
            e,
            NetplayEvent::Ended {
                reason: EndReason::LocalLeft
            }
        )
    });
    let (_, end_g) = guest
        .events
        .wait_for(0, deadline, "Ended do convidado", |e| {
            matches!(
                e,
                NetplayEvent::Ended {
                    reason: EndReason::PeerLeft
                }
            )
        });
    println!(
        "fim: host {:?}, convidado {:?} depois do stop",
        end_h - stopped,
        end_g - stopped
    );
    let ended = |e: &NetplayEvent| matches!(e, NetplayEvent::Ended { .. });
    assert_eq!(host.events.count(0, ended), 1, "{}", host.events.summary());
    assert_eq!(
        guest.events.count(0, ended),
        1,
        "{}",
        guest.events.summary()
    );
    assert!(!host.s.netplay_active());
    assert!(!guest.s.netplay_active());
    assert!(
        host.s.save_state().unwrap().is_some(),
        "depois da partida o save state volta"
    );
    host.events.assert_clean("host");
    guest.events.assert_clean("convidado");
}

/// D214: o convidado joga com a SRAM do host e o `.srm` dele não é gravado.
/// A partida dura 12 s, mais que o flush periódico de 10 s do pai
/// (`SRM_FLUSH_INTERVAL`), então uma rodada de flush cai na janela: o `.srm`
/// do host é regravado (prova que a rodada houve) e o do convidado fica com os
/// mesmos bytes e a mesma hora. Depois do fim (o host sai), o save state do
/// convidado volta e, por mais 2 s, o arquivo segue com os bytes de antes.
/// Essa janela só pega uma gravação disparada pelo próprio fim: a rodada de
/// flush do convidado nos 10 s caiu na partida e foi pulada, o relógio
/// recomeçou, e a seguinte vem uns 20 s depois do `load`, fora dela. A guarda
/// de verdade é o `unload`: ele regrava o arquivo (hora nova) com os mesmos
/// bytes, então a SRAM própria voltou ao core, não a do host (byte 0
/// diferente).
#[test]
fn guest_save_file_is_never_written() {
    const HOLD: Duration = Duration::from_secs(12);
    const AFTER: Duration = Duration::from_secs(2);
    let _g = lock();
    let (host, host_srm) = open_with_srm(0x22);
    let (guest, guest_srm) = open_with_srm(0x11);
    let (before, before_at) = file_now(&guest_srm);
    let (_, host_before_at) = file_now(&host_srm);

    start_match(&host, &guest, FAKE);
    let held = Instant::now();
    let mut host_flushed = None;
    // A última olhada é depois dos 12 s.
    loop {
        let looked = held.elapsed();
        let (now, now_at) = file_now(&guest_srm);
        assert_eq!(
            now_at, before_at,
            "o .srm do convidado foi gravado em {looked:?} de partida"
        );
        assert_eq!(
            now, before,
            "o .srm do convidado mudou em {looked:?} de partida"
        );
        if host_flushed.is_none() && file_now(&host_srm).1 != host_before_at {
            host_flushed = Some(looked);
        }
        assert!(host.s.netplay_active() && guest.s.netplay_active());
        if looked >= HOLD {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    println!("flush do host {host_flushed:?} depois do início da janela de {HOLD:?}");
    assert!(
        host_flushed.is_some(),
        "nenhuma rodada de flush em {HOLD:?}: a janela não prova nada"
    );
    host.events.assert_clean("host");
    guest.events.assert_clean("convidado");

    let stopped = Instant::now();
    host.s.netplay_stop().unwrap();
    guest.events.wait_for(
        0,
        stopped + Duration::from_secs(5),
        "Ended do convidado",
        |e| matches!(e, NetplayEvent::Ended { .. }),
    );
    assert!(
        guest.s.save_state().unwrap().is_some(),
        "depois da partida o save state do convidado volta"
    );
    let ended = Instant::now();
    loop {
        let looked = ended.elapsed();
        assert_eq!(
            file_now(&guest_srm).0,
            before,
            "o .srm do convidado mudou {looked:?} depois do fim"
        );
        if looked >= AFTER {
            break;
        }
        sleep(Duration::from_millis(100));
    }

    guest.s.unload().unwrap();
    let (after, after_at) = file_now(&guest_srm);
    assert_ne!(after_at, before_at, "o unload grava o .srm");
    assert_eq!(after, before, "o unload grava a SRAM própria do convidado");
}

/// O convidado some no meio da partida: o processo dele morre sem `Shutdown`,
/// então nenhum `Bye` sai. O host vê exatamente um `Ended { PeerLost }` em até
/// 25 s do kill (os 15 s de silêncio do motor, `DISCONNECT_AFTER_US`, mais
/// folga para uma máquina carregada), nenhum `Stalled(true)` depois dele, e o
/// jogo dele volta ao normal (o save state volta e o `frame_seq` cresce). O
/// lado morto segue ativo até o `unload`, que entrega a ele um único
/// `Ended { LocalLeft }`.
#[test]
fn peer_vanishing_ends_the_match_once() {
    const OBSERVE: Duration = Duration::from_secs(2);
    let _g = lock();
    let host = Side::open();
    let guest = Side::open();
    let running = start_match(&host, &guest, FAKE);
    host.events.wait_for(
        0,
        running + Duration::from_secs(5),
        "partida andando",
        |e| matches!(e, NetplayEvent::Stats(s) if s.frame > 60),
    );

    let (from_h, from_g) = (host.events.len(), guest.events.len());
    guest.s.kill_child_for_test();
    let killed = Instant::now();
    assert!(
        guest.s.netplay_active(),
        "o lado morto segue ativo até o unload"
    );

    let ended = |e: &NetplayEvent| matches!(e, NetplayEvent::Ended { .. });
    let (end_i, end_at) = host.events.wait_for(
        from_h,
        killed + Duration::from_secs(25),
        "Ended do host",
        ended,
    );
    println!("PeerLost {:?} depois do kill", end_at - killed);
    assert!(
        matches!(
            host.events.get(end_i),
            NetplayEvent::Ended {
                reason: EndReason::PeerLost
            }
        ),
        "{}",
        host.events.summary()
    );
    assert!(!host.s.netplay_active());
    // O save state volta com o fim, seja qual for o motivo. O rewind também
    // volta e não precisa de conta aqui: o pai devolve ao filho a configuração
    // dele em todo `Ended`, sem olhar o motivo (`on_netplay_event` chama o
    // `restore_after_match`).
    assert!(
        host.s.save_state().unwrap().is_some(),
        "depois do PeerLost o save state volta"
    );

    // De volta ao jogo normal: os frames voltam a chegar ao pai. A mesma
    // janela de 2 s serve para ver que nada da partida chega depois do fim.
    let seq_at_end = host.s.frame_seq();
    sleep(OBSERVE);
    let grown = host.s.frame_seq() - seq_at_end;
    assert!(
        grown >= 30,
        "o host rodou {grown} frames em {OBSERVE:?} depois do fim"
    );
    assert_eq!(
        host.events.count(from_h, ended),
        1,
        "{}",
        host.events.summary()
    );
    assert_eq!(
        host.events
            .count(end_i, |e| matches!(e, NetplayEvent::Stalled(true))),
        0,
        "{}",
        host.events.summary()
    );
    host.events.assert_clean("host");

    guest.s.unload().unwrap();
    assert!(!guest.s.netplay_active());
    assert_eq!(
        guest.events.count(from_g, ended),
        1,
        "{}",
        guest.events.summary()
    );
    assert!(
        guest
            .events
            .find(from_g, |e| matches!(
                e,
                NetplayEvent::Ended {
                    reason: EndReason::LocalLeft
                }
            ))
            .is_some(),
        "{}",
        guest.events.summary()
    );
}

/// O convidado some no handshake: os dois lados viram o `Connected` (os dois
/// `netplay_peer` feitos) e ninguém chamou o `netplay_start`. O processo do
/// convidado morre e só então o host começa, e serve o estado inicial a um par
/// morto. O host nunca vê `Running` e vê exatamente um `Ended`, `PeerLost`, em
/// até 25 s do kill: o motor conta o silêncio também no handshake (15 s,
/// `DISCONNECT_AFTER_US`), e o resto é folga para uma máquina carregada.
/// Nenhum `Stalled(true)` depois dele, e o jogo do host volta ao normal: a
/// partida não está mais ativa, o save state volta e o `frame_seq` cresce. A
/// limpeza é a do teste anterior.
#[test]
fn peer_vanishing_during_handshake_ends_once() {
    const OBSERVE: Duration = Duration::from_secs(2);
    // Do `Connected` ao portão do `netplay_start`, o handshake (Hello,
    // manifesto, conteúdo confirmado) leva uns 100 ms. Esperar 1 s faz o kill
    // cair com o host já segurando o estado inicial, e o `netplay_start` dele
    // serve esse estado ao par morto. Sem a espera o teste segue valendo (o
    // host ainda está no handshake), só não passa pelo serviço do estado.
    const HANDSHAKE: Duration = Duration::from_secs(1);
    let _g = lock();
    let host = Side::open();
    let guest = Side::open();
    connect(&host, &guest, FAKE);
    sleep(HANDSHAKE);

    let from_g = guest.events.len();
    guest.s.kill_child_for_test();
    let killed = Instant::now();
    host.s.netplay_start(None, 0).unwrap();

    let ended = |e: &NetplayEvent| matches!(e, NetplayEvent::Ended { .. });
    let (end_i, end_at) =
        host.events
            .wait_for(0, killed + Duration::from_secs(25), "Ended do host", ended);
    println!(
        "PeerLost {:?} depois do kill, no handshake",
        end_at - killed
    );
    assert!(
        matches!(
            host.events.get(end_i),
            NetplayEvent::Ended {
                reason: EndReason::PeerLost
            }
        ),
        "{}",
        host.events.summary()
    );
    assert!(!host.s.netplay_active());
    // O save state volta com o fim, seja qual for o motivo. O rewind também
    // volta e não precisa de conta aqui: o pai devolve ao filho a configuração
    // dele em todo `Ended`, sem olhar o motivo (`on_netplay_event` chama o
    // `restore_after_match`).
    assert!(
        host.s.save_state().unwrap().is_some(),
        "depois do PeerLost o save state volta"
    );

    let seq_at_end = host.s.frame_seq();
    sleep(OBSERVE);
    let grown = host.s.frame_seq() - seq_at_end;
    assert!(
        grown >= 30,
        "o host rodou {grown} frames em {OBSERVE:?} depois do fim"
    );
    assert_eq!(host.events.count(0, ended), 1, "{}", host.events.summary());
    assert_eq!(
        host.events
            .count(0, |e| matches!(e, NetplayEvent::Running { .. })),
        0,
        "o host não podia entrar na partida; {}",
        host.events.summary()
    );
    assert_eq!(
        host.events
            .count(end_i, |e| matches!(e, NetplayEvent::Stalled(true))),
        0,
        "{}",
        host.events.summary()
    );
    host.events.assert_clean("host");

    guest.s.unload().unwrap();
    assert!(!guest.s.netplay_active());
    assert_eq!(
        guest.events.count(from_g, ended),
        1,
        "{}",
        guest.events.summary()
    );
    assert!(
        guest
            .events
            .find(from_g, |e| matches!(
                e,
                NetplayEvent::Ended {
                    reason: EndReason::LocalLeft
                }
            ))
            .is_some(),
        "{}",
        guest.events.summary()
    );
}

/// O link morre sem ninguém sair: o filho do convidado sobe com
/// `REEMU_NETPLAY_TEST_DROP_AFTER=120` e, passado o frame ao vivo 120, o link
/// dele descarta tudo nas duas direções. O corte é no convidado e a conta é no
/// host porque então a fronteira do host é exata: o último input do convidado
/// que chega é o de antes do corte (frame 119, com atraso 0, fixado no
/// `netplay_start` do host), e o host roda até o frame 127, com o `Stats.frame`
/// (o próximo a rodar) parado em no máximo 128 = N + 8 (`MAX_ROLLBACK`).
/// Cortado no host, a fronteira dele seria o frame em que o convidado estivesse
/// no corte, que pode passar de N.
///
/// O host emite `Stalled(true)` uma vez só, nenhum frame dele chega ao pai até
/// o fim, o `Stats.frame` para e não passa de N + 8, o silêncio passa da marca
/// de instável (5 s, `UNSTABLE_AFTER_US`, lido no `silent_us` dos `Stats`: o
/// instável não tem evento ao pai), e o `Ended { PeerLost }` chega uma vez só,
/// entre 15 e 25 s depois do corte; o convidado também encerra por `PeerLost`.
#[test]
fn a_dead_link_stalls_then_ends_without_running_frames() {
    const CUT_AFTER: u32 = 120;
    let _g = lock();
    let host = Side::open();
    let guest = {
        let _cut = CutLinkEnv::set(CUT_AFTER);
        Side::open()
    };
    let running = start_match(
        &host,
        &guest,
        Rules {
            host_delay: Some(0),
            ..FAKE
        },
    );
    assert_eq!(
        (host.events.running_delay(), guest.events.running_delay()),
        (Some(0), Some(0)),
        "atraso 0 dos dois lados"
    );

    // O corte cai ~2 s depois do `Running` (120 frames a 60 fps) e o fim, 15 s
    // depois dele; o prazo daqui é só a guarda, a janela vem depois. Enquanto
    // o `Ended` não aparece, guarda o `frame_seq` com a hora da leitura. A ordem
    // é a do canal: um frame do jogo normal só chega ao pai depois do `Ended`,
    // então toda leitura feita antes de ver o `Ended` é de dentro da partida.
    let mut seqs: Vec<(Instant, u64)> = Vec::new();
    let (end_i, end_at) = loop {
        let seq = (Instant::now(), host.s.frame_seq());
        if let Some(found) = host
            .events
            .find(0, |e| matches!(e, NetplayEvent::Ended { .. }))
        {
            break found;
        }
        seqs.push(seq);
        assert!(
            running.elapsed() < Duration::from_secs(40),
            "sem Ended do host; {}",
            host.events.summary()
        );
        sleep(POLL);
    };
    assert!(
        matches!(
            host.events.get(end_i),
            NetplayEvent::Ended {
                reason: EndReason::PeerLost
            }
        ),
        "{}",
        host.events.summary()
    );

    // O stall do corte é o primeiro `Stalled(true)` depois do último
    // `Stalled(false)` antes do fim: sem pacote, o motor não sai dele. Um stall
    // passageiro de antes do corte, numa máquina carregada, voltou e não conta.
    // Do stall do corte ao fim, o aviso sai uma vez só: um segundo
    // `Stalled(true)` no silêncio (na marca de 5 s, por exemplo) é duplicado.
    let is_stall = |i: usize| matches!(host.events.get(i), NetplayEvent::Stalled(true));
    let resumed = (0..end_i)
        .rev()
        .find(|&i| matches!(host.events.get(i), NetplayEvent::Stalled(false)));
    let stall_i = (resumed.map_or(0, |i| i + 1)..end_i)
        .find(|&i| is_stall(i))
        .unwrap_or_else(|| panic!("o host não parou; {}", host.events.summary()));
    assert_eq!(
        (stall_i..=end_i).filter(|&i| is_stall(i)).count(),
        1,
        "{}",
        host.events.summary()
    );
    assert_eq!(
        host.events
            .count(stall_i, |e| matches!(e, NetplayEvent::Stalled(false))),
        0,
        "{}",
        host.events.summary()
    );
    let stall_at = host.events.at(stall_i);
    println!(
        "stall {:?} depois do Running, fim {:?} depois do stall",
        stall_at - running,
        end_at - stall_at
    );

    // Parado, o host não manda frame ao pai: as leituras feitas depois de o
    // stall chegar ao sink são todas iguais (e são muitas: ~15 s a cada 50 ms).
    let during: Vec<u64> = seqs
        .iter()
        .filter(|(t, _)| *t >= stall_at)
        .map(|(_, seq)| *seq)
        .collect();
    assert!(during.len() >= 100, "{} leituras no stall", during.len());
    assert!(
        during.iter().all(|&seq| seq == during[0]),
        "frames chegaram ao pai no stall: de {} a {}",
        during[0],
        during[during.len() - 1]
    );

    // O frame do host: chegou ao corte, não passou de N + 8 e, depois do stall,
    // não andou mais.
    let stats = host.events.stats(0);
    let top = stats.iter().map(|(_, s)| s.frame).max().unwrap();
    println!("frame do host: até {top} (corte em {CUT_AFTER})");
    assert!(
        (CUT_AFTER..=CUT_AFTER + 8).contains(&top),
        "o host parou no frame {top}, corte em {CUT_AFTER}"
    );
    let after_stall = host.events.stats(stall_i);
    assert!(
        after_stall.iter().all(|(_, s)| s.frame == top),
        "o frame andou depois do stall: {after_stall:?}"
    );

    // O instável (5 s sem pacote) não tem evento ao pai: o pai lê o
    // `silent_us` dos `Stats`. Um `Stats` do stall com 5 s ou mais de silêncio
    // mostra a marca e mostra que o `tick` seguiu rodando com o host parado.
    let quietest = after_stall
        .iter()
        .map(|(_, s)| s.silent_us)
        .max()
        .unwrap_or(0);
    println!("silêncio no stall: até {quietest} µs");
    assert!(
        quietest >= UNSTABLE_AFTER_US,
        "nenhum Stats do stall chegou a {UNSTABLE_AFTER_US} µs de silêncio: {after_stall:?}"
    );

    // O corte visto pelo host é o último pacote do convidado, de onde o motor
    // conta os 15 s (`DISCONNECT_AFTER_US`): cada `Stats` depois dele traz o
    // silêncio (`silent_us`), e a hora de chegada menos o silêncio dá esse
    // instante, atrasado pela entrega do `Stats` ao sink (fica o menor dos
    // atrasos). O `Ended` chega com o atraso de entrega dele, que pode ser
    // menor: o piso aceita um período (16,7 ms) a menos por essa diferença.
    // O teto de 25 s é a folga para uma máquina carregada.
    let cut = stats
        .iter()
        .filter(|(_, s)| s.silent_us >= 1_000_000)
        .map(|(t, s)| *t - Duration::from_micros(s.silent_us))
        .min()
        .expect("nenhum Stats com o host em silêncio");
    let lost_after = end_at - cut;
    println!("PeerLost {lost_after:?} depois do corte");
    assert!(
        lost_after >= Duration::from_secs(15) - FRAME && lost_after <= Duration::from_secs(25),
        "PeerLost {lost_after:?} depois do corte"
    );
    guest.events.wait_for(
        0,
        cut + Duration::from_secs(25),
        "Ended do convidado",
        |e| {
            matches!(
                e,
                NetplayEvent::Ended {
                    reason: EndReason::PeerLost
                }
            )
        },
    );
    // Um `Ended` só no host: um segundo, atrasado, cairia nesta janela.
    sleep(Duration::from_secs(1));
    assert_eq!(
        host.events
            .count(0, |e| matches!(e, NetplayEvent::Ended { .. })),
        1,
        "{}",
        host.events.summary()
    );
    host.events.assert_clean("host");
    guest.events.assert_clean("convidado");
}

/// O core real do teste de minutos, das variáveis de ambiente.
struct RealCore {
    core: PathBuf,
    rom: PathBuf,
    /// Pasta de sistema (BIOS); sem ela, a pasta temporária.
    system: Option<PathBuf>,
    minutes: u64,
    /// Botões verificados do core (`REEMU_NETPLAY_BUTTONS`).
    buttons: u16,
}

impl RealCore {
    /// Sem `REEMU_NETPLAY_CORE` nem `REEMU_NETPLAY_ROM`, avisa em uma linha e
    /// devolve `None` (o teste passa sem fazer nada). Com só uma delas, ou com
    /// `REEMU_NETPLAY_MINUTES` ou `REEMU_NETPLAY_BUTTONS` inválidos, `panic!`:
    /// um erro de digitação não vira "ok" nem o valor padrão.
    fn from_env() -> Option<Self> {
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
        Some(Self {
            core: PathBuf::from(core),
            rom: PathBuf::from(rom),
            system: std::env::var_os("REEMU_NETPLAY_SYSTEM").map(PathBuf::from),
            minutes: env_or("REEMU_NETPLAY_MINUTES", 30, |v| {
                v.parse().ok().filter(|&m| m > 0)
            }),
            buttons: env_or("REEMU_NETPLAY_BUTTONS", 0x0fff, parse_buttons),
        })
    }

    /// Um lado: sessão com uma pasta de saves própria e descartável (o `.srm`
    /// do jogo não sai dela) e o jogo aberto. Devolve também o fps do core.
    fn open(&self, tag: &str) -> (Side, f64) {
        let saves =
            std::env::temp_dir().join(format!("reemu-netplay-real-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&saves).unwrap();
        let system = self.system.clone().unwrap_or_else(std::env::temp_dir);
        let cores = self
            .core
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let s = EmuSession::spawn(SessionConfig::new(cores, system, saves.clone()));
        let events = Events::attach(&s);
        let av = s
            .load(
                self.core.to_str().unwrap(),
                self.rom.to_str().unwrap(),
                HashMap::new(),
            )
            .unwrap_or_else(|e| panic!("o core não abriu o jogo: {e}"));
        let side = Side {
            s,
            events,
            scratch: vec![saves],
        };
        (side, av.timing.fps)
    }
}

/// Variável opcional: ausente, o padrão; presente e inválida, `panic!`.
fn env_or<T>(name: &str, default: T, parse: impl Fn(&str) -> Option<T>) -> T {
    match std::env::var(name) {
        Ok(v) => parse(v.trim()).unwrap_or_else(|| panic!("{name}={v:?} é inválido")),
        Err(std::env::VarError::NotPresent) => default,
        Err(e) => panic!("{name}: {e}"),
    }
}

/// Máscara de botões do retropad: hex com `0x` ou `0X`, ou decimal. Cópia do
/// harness.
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

/// Um core real joga `REEMU_NETPLAY_MINUTES` minutos (padrão 30) entre dois
/// filhos, com o input sintético do harness nos dois lados, mascarado pelos
/// botões verificados (`REEMU_NETPLAY_BUTTONS`, padrão `0x0fff`). Falha em
/// `Desync`, `Error` ou `Ended` antes do tempo, e se a partida andou menos de
/// 80% dos frames do relógio (um stall sem fim não passa por partida jogada).
/// Imprime os `Stats` do host a cada minuto e os finais dos dois. O
/// `system_id` vai vazio: o manifesto sai sem BIOS, igual nos dois lados, e o
/// handshake compara a ROM. Os `.srm` ficam numa pasta temporária por lado.
///
/// ```text
/// REEMU_NETPLAY_CORE=<dll/so do core> REEMU_NETPLAY_ROM=<rom> \
///   [REEMU_NETPLAY_SYSTEM=<pasta system/BIOS>] [REEMU_NETPLAY_MINUTES=30] \
///   [REEMU_NETPLAY_BUTTONS=0x0fff] \
///   cargo test -p emu-session --test netplay_loopback -- --ignored --nocapture real_core
/// ```
#[test]
#[ignore = "30 minutos com core real (REEMU_NETPLAY_CORE/ROM, REEMU_NETPLAY_MINUTES)"]
fn real_core_plays_for_minutes_without_desync() {
    let Some(real) = RealCore::from_env() else {
        return;
    };
    let _g = lock();
    let (host, fps) = real.open("host");
    let (guest, _) = real.open("convidado");
    let length = Duration::from_secs(real.minutes * 60);
    let frames = (length.as_secs_f64() * fps).ceil() as u32;
    let rules = Rules {
        system: "",
        buttons: real.buttons,
        host_delay: None,
    };
    let running = start_match(&host, &guest, rules);

    let mut script = InputScript::new(frames, real.buttons, fps);
    let stop = |e: &NetplayEvent| {
        matches!(
            e,
            NetplayEvent::Desync { .. } | NetplayEvent::Error(_) | NetplayEvent::Ended { .. }
        )
    };
    let mut report_at = running + Duration::from_secs(60);
    while running.elapsed() < length {
        script.push(&host.s, &guest.s);
        for (name, side) in [("host", &host), ("convidado", &guest)] {
            if let Some((i, _)) = side.events.find(0, stop) {
                panic!(
                    "{name}: {:?} em {:?} de partida; {}",
                    side.events.get(i),
                    running.elapsed(),
                    side.events.summary()
                );
            }
        }
        if Instant::now() >= report_at {
            report_at += Duration::from_secs(60);
            println!(
                "{:?}: host {:?}",
                running.elapsed(),
                host.events.last_stats()
            );
        }
        sleep(Duration::from_millis(5));
    }

    let host_stats = host.events.last_stats().expect("Stats do host");
    let guest_stats = guest.events.last_stats().expect("Stats do convidado");
    println!("Stats finais do host: {host_stats:?}");
    println!("Stats finais do convidado: {guest_stats:?}");
    let expected = f64::from(frames);
    for (name, stats) in [("host", host_stats), ("convidado", guest_stats)] {
        assert!(
            f64::from(stats.frame) >= 0.8 * expected,
            "{name}: {} frames em {length:?}, o relógio dá {expected}",
            stats.frame
        );
    }

    let stopped = Instant::now();
    host.s.netplay_stop().unwrap();
    for (name, side) in [("host", &host), ("convidado", &guest)] {
        side.events
            .wait_for(0, stopped + Duration::from_secs(5), name, |e| {
                matches!(e, NetplayEvent::Ended { .. })
            });
        side.events.assert_clean(name);
    }
}
