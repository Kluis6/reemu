//! Netplay pela `EmuSession`, de ponta a ponta: dois `reemu-core-host` de
//! verdade, cada um na sua sessão, ligados pelo `LoopbackLink` (UDP em
//! 127.0.0.1, escolhido por `REEMU_NETPLAY_LINK=loopback`), com o core falso,
//! que espelha frame e input na RAM (um rollback errado vira `Desync`). Os
//! eventos chegam pelo sink e ficam guardados com a hora de chegada
//! ([`Events`]). A suíte prova que:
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
//! - o convidado sem a ROM recebe a cópia temporária oferecida pelo host,
//!   abre o jogo em modo efêmero sem gravar `.srm` e joga a partida até o fim;
//! - à mão (`#[ignore]`), um core real joga por minutos sem desync, pelo
//!   transporte de verdade (QUIC), não pelo loopback.
//!
//! Os ajudantes `lock`, `rom`, `session` e `load` vêm de `common`, os mesmos
//! de `session.rs`; os de netplay (eventos, lados, conexão, input sintético)
//! vêm de `common::netplay`, os mesmos de `netplay_quic.rs`. O `lock()`
//! serializa os testes que sobem filho, e isso deixa seguras as variáveis de
//! teste do filho: elas são do processo, e só o filho subido enquanto existem
//! as herda (`session.rs` do `emu-session` sobe o filho com o ambiente do
//! pai). Os testes de loopback pegam o `lock()` por [`LoopbackLock`], que
//! põe o `REEMU_NETPLAY_LINK=loopback`; o de core real pega o `lock()` puro.
//! O teste sem jogo não sobe filho e não pega o `lock()`.
//!
//! Orçamento: uns 80 s somados no `cargo test -p emu-session`. A partida
//! básica leva ~5 s; o `.srm`, ~16 s (segura a partida por mais que o flush de
//! 10 s); o par que some (na partida e no handshake) e o link morto, ~20 s
//! cada (os 15 s de silêncio do motor, `DISCONNECT_AFTER_US`).

pub mod common;

use common::netplay::{
    connect, prepare_args, start_match, Events, InputScript, Rules, Side, BUTTONS, FAKE, POLL,
};
use common::{load, lock, rom, session};
use core_ipc::NetplayEvent;
use emu_session::{srm_path, EmuSession, SessionConfig, SessionError, SessionState};
use netplay::{EndReason, Role, UNSTABLE_AFTER_US};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

/// Um período do core falso (60 fps).
const FRAME: Duration = Duration::from_micros(16_667);
/// Variável só de teste que o filho lê no `NetplayPeer` (`netplay.rs` do
/// `core-host-desktop`): corta o link depois do frame ao vivo dado.
const DROP_AFTER: &str = "REEMU_NETPLAY_TEST_DROP_AFTER";
/// Variável só de teste que o filho lê no `NetplayPrepare` (`netplay_loop.rs`
/// do `core-host-desktop`): `loopback` escolhe o `LoopbackLink` no lugar do
/// transporte de verdade.
const LINK: &str = "REEMU_NETPLAY_LINK";

/// O [`lock`] dos testes de loopback, com `REEMU_NETPLAY_LINK=loopback` no
/// processo enquanto vive: todo filho subido nesse meio-tempo herda a variável
/// e liga pelo `LoopbackLink`. No `drop`, inclusive se o teste falhar no meio,
/// a variável sai antes de o `lock` ser solto (o `drop` do tipo roda antes do
/// dos campos), e o próximo teste a pegar o `lock` não a vê.
struct LoopbackLock {
    /// Só segurado: solto depois do `drop` do tipo.
    _lock: MutexGuard<'static, ()>,
}

impl LoopbackLock {
    fn hold() -> Self {
        let guard = lock();
        std::env::set_var(LINK, "loopback");
        Self { _lock: guard }
    }
}

impl Drop for LoopbackLock {
    fn drop(&mut self) {
        std::env::remove_var(LINK);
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
    let _g = LoopbackLock::hold();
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
    let _g = LoopbackLock::hold();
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
    let _g = LoopbackLock::hold();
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
    let _g = LoopbackLock::hold();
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
    let _g = LoopbackLock::hold();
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

/// D199: quando o host oferece a ROM (`rom_offer = true`) e o convidado entra
/// sem jogo aberto, o filho pré-jogo do convidado baixa os bytes pelo canal
/// confiável, valida os hashes contra o manifesto, entrega `NeedsLoad` com
/// `rom_bytes`, carrega o core no mesmo processo sem `.srm`, retoma o
/// handshake em `netplay_attach_loaded` e joga sem divergência nem `.srm` no
/// disco após o `unload`.
#[test]
fn guest_without_rom_receives_offered_rom_loads_ephemeral_and_plays() {
    const OFFERED: &[u8] = b"NETPLAY_OFFERED_ROM_777";
    let _g = LoopbackLock::hold();

    let host_rom = rom();
    std::fs::write(&host_rom, OFFERED).unwrap();
    let host = Side::fake(host_rom);

    let guest_s = session();
    let guest_events = Events::attach(&guest_s);

    let mut host_args = prepare_args(Role::Host);
    host_args.rom_offer = true;
    let (fp_h, cand_h) = host.s.netplay_prepare(host_args).expect("preparo do host");

    let mut guest_args = prepare_args(Role::Guest);
    guest_args.rom_offer = true;
    let (fp_g, cand_g) = guest_s
        .netplay_prepare(guest_args)
        .expect("preparo do convidado sem jogo");

    let deadline = Instant::now() + Duration::from_secs(10);
    host.s.netplay_peer(fp_g, cand_g).unwrap();
    guest_s.netplay_peer(fp_h, cand_h).unwrap();

    let (needs_i, _) = guest_events.wait_for(0, deadline, "NeedsLoad do convidado", |e| {
        matches!(e, NetplayEvent::NeedsLoad { .. })
    });
    let (options, manifest, rom_bytes) = match guest_events.get(needs_i) {
        NetplayEvent::NeedsLoad {
            options,
            manifest,
            rom_bytes,
        } => (
            options,
            manifest,
            rom_bytes.expect("bytes da ROM oferecida"),
        ),
        other => panic!("esperava NeedsLoad, veio {other:?}"),
    };
    assert_eq!(rom_bytes, OFFERED);
    assert!(manifest.rom_offer);
    assert_eq!(manifest.rom_size, OFFERED.len() as u64);
    assert!(
        guest_events
            .find(0, |e| matches!(
                e,
                NetplayEvent::TransferProgress {
                    what: core_ipc::TransferWhat::Rom,
                    received,
                    total,
                } if *received == OFFERED.len() as u64 && *total == OFFERED.len() as u64
            ))
            .is_some(),
        "progresso da ROM ausente: {}",
        guest_events.summary()
    );

    let ephemeral_rom =
        std::env::temp_dir().join(format!("reemu-ephemeral-rom-{}.bin", std::process::id()));
    let ephemeral_srm = srm_path(&std::env::temp_dir(), ephemeral_rom.to_str().unwrap());
    let _ = std::fs::remove_file(&ephemeral_srm);
    std::fs::write(&ephemeral_rom, &rom_bytes).unwrap();

    let initial_opts: HashMap<String, String> = options.into_iter().collect();
    guest_s
        .load_for_netplay_guest(
            core_loader_desktop::testcore_path(),
            ephemeral_rom.to_str().unwrap(),
            initial_opts,
        )
        .expect("load efêmero do convidado");
    guest_s
        .netplay_attach_loaded()
        .expect("anexar jogo carregado ao netplay");

    let conn_deadline = Instant::now() + Duration::from_secs(10);
    host.events
        .wait_for(0, conn_deadline, "Connected do host", |e| {
            matches!(e, NetplayEvent::Connected)
        });
    guest_events.wait_for(0, conn_deadline, "Connected do convidado", |e| {
        matches!(e, NetplayEvent::Connected)
    });

    host.s.netplay_start(None, 0).unwrap();
    guest_s.netplay_start(None, 1).unwrap();
    let run_deadline = Instant::now() + Duration::from_secs(10);
    host.events
        .wait_for(0, run_deadline, "Running do host", |e| {
            matches!(e, NetplayEvent::Running { .. })
        });
    let (_, running) = guest_events.wait_for(0, run_deadline, "Running do convidado", |e| {
        matches!(e, NetplayEvent::Running { .. })
    });

    let mut script = InputScript::new(400, BUTTONS, 60.0);
    let play_deadline = running + Duration::from_secs(8);
    loop {
        script.push(&host.s, &guest_s);
        let h = host.events.last_stats().map_or(0, |s| s.frame);
        let g = guest_events.last_stats().map_or(0, |s| s.frame);
        if h > 120 && g > 120 {
            break;
        }
        assert!(
            Instant::now() < play_deadline,
            "frames {h} e {g}; host {}; convidado {}",
            host.events.summary(),
            guest_events.summary()
        );
        sleep(POLL);
    }
    host.events.assert_clean("host");
    guest_events.assert_clean("convidado");

    host.s.netplay_stop().unwrap();
    let end_deadline = Instant::now() + Duration::from_secs(5);
    guest_events.wait_for(0, end_deadline, "Ended do convidado", |e| {
        matches!(
            e,
            NetplayEvent::Ended {
                reason: EndReason::PeerLeft
            }
        )
    });
    guest_s.unload().unwrap();
    let _ = std::fs::remove_file(&ephemeral_rom);
    assert!(
        !ephemeral_srm.exists(),
        "sessão efêmera não pode criar .srm no disco"
    );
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
/// Vai pelo transporte de verdade, não pelo loopback: sem
/// `REEMU_NETPLAY_LINK`, os dois filhos se encontram pelos endereços roteados
/// desta máquina, como em `netplay_quic.rs`.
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
