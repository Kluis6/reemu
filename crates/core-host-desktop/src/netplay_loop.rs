//! O laço da partida de netplay no filho: o que o laço de `main.rs` chama do
//! `NetplayPrepare` ao fim da partida (preparo, conexão, início, as trancas,
//! o período da partida e o fim). Saiu de `main.rs`.
//!
//! O link da partida é o transporte de verdade do `netplay-transport`: o
//! `NetplayPrepare` chama `link::prepare` (certificado, socket, candidatos) e
//! o `NetplayPeer` chama `link::connect` (sonda e QUIC pinado na impressão
//! digital do outro). Os dois bloqueiam o laço: o preparo por até 2 s, a
//! conexão até o outro jogador aparecer (no máximo 60 s) e mais uns segundos
//! de sonda e handshake.
//!
//! Só para teste e para o modo de desenvolvimento num PC só:
//! `REEMU_NETPLAY_LINK=loopback` no ambiente do filho troca o transporte pelo
//! `LoopbackLink` (UDP em 127.0.0.1, sem cifra), que é o que os testes de dois
//! filhos do `emu-session` usam; o `REEMU_NETPLAY_TEST_DROP_AFTER` só vale
//! com ele. Outro valor vira aviso ao pai e o transporte de verdade.
//! `REEMU_NETPLAY_NO_V6=1` (também variável de teste, para o teste de campo)
//! faz o preparo abrir o socket só em IPv4 e não publicar candidato IPv6;
//! qualquer outro valor deixa o IPv6 como está.

use crate::netplay::{
    empty_manifest, manifest_for, send_error_bye, verify_offered_rom, FrameOutcome, LinkCut,
    NetplayConfig, NetplayHost,
};
use crate::{
    forward_core_set_options, send_frame, FrameOut, MatchRequest, OpenGame, ParkedGuest,
    PinnedSram, Prepared,
};
use ::netplay::handshake::Manifest;
use ::netplay::proto::{
    decode as decode_dgram, decode_control, encode as encode_dgram, encode_control, Control,
    InputPacket, PacketType, NO_ACK,
};
use ::netplay::{EndReason, Role, PROTOCOL_VERSION};
use core_ipc::{Channel, NetplayEvent, ToChild, ToParent, TransferWhat};
use core_loader_desktop::{DesktopCore, Pacer, RateMatch, RewindController};
use domain::core_loader::LoadedCore;
use netplay_link::{BoundLoopback, Link, LoopbackLink};
use netplay_transport::candidates::{parse_candidates, Candidate, CandidateKind};
use netplay_transport::link::{self, CancelTrigger, CancelWatch, TransportError};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

/// Variável que escolhe o link de loopback no lugar do transporte de verdade.
const LINK_ENV: &str = "REEMU_NETPLAY_LINK";

/// Variável de teste que descarta o IPv6: `1` liga, qualquer outro valor desliga.
const NO_V6_ENV: &str = "REEMU_NETPLAY_NO_V6";

/// `REEMU_NETPLAY_NO_V6=1` no ambiente do filho (teste de campo).
fn no_v6_requested() -> bool {
    std::env::var(NO_V6_ENV).is_ok_and(|v| v.trim() == "1")
}

/// Resposta das trancas da partida.
const MATCH_LOCK: &str = "indisponível durante a partida online";

/// O preparo pelo transporte de verdade que não levantou nenhum candidato.
const NO_LOCAL_CANDIDATE: &str =
    "nenhum candidato local (sem rota, STUN mudo ou relay sem credencial)";

/// O link do `NetplayPrepare`, à espera do `NetplayPeer`.
pub(crate) enum PreparedLink {
    /// `REEMU_NETPLAY_LINK=loopback`: o socket do `LoopbackLink`.
    Loopback(BoundLoopback),
    /// O transporte de verdade: certificado, socket e candidatos.
    Quic(Box<link::Prepared>),
}

fn send_netplay_event(channel: &Channel, event: NetplayEvent) {
    let _ = channel.send(&ToParent::NetplayEvent(event), &[]);
}

pub(super) fn warn_netplay(channel: &Channel, what: &str) {
    let _ = channel.send(&ToParent::Warn(format!("netplay: {what}")), &[]);
}

/// Preparo assíncrono em andamento (`NetplayPrepare`): roda `prepare_link` e
/// `manifest_for` fora do laço de quadros e responde com `NetplayLocal`
/// amarrado ao `request_id` do pedido. Ao ser descartado, cancela a espera.
pub(crate) struct PendingPrepare {
    cancel: CancelTrigger,
    rx: Receiver<PrepareStep>,
}

impl Drop for PendingPrepare {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

enum PrepareStep {
    Warn(String),
    Ready {
        request_id: u64,
        link: PreparedLink,
        fingerprint: String,
        candidates: Vec<String>,
        cfg: Box<NetplayConfig>,
        manifest: Box<Manifest>,
    },
    GuestAwaitingRom {
        request_id: u64,
        link: PreparedLink,
        fingerprint: String,
        candidates: Vec<String>,
        ask: Box<MatchRequest>,
    },
    Error(String),
}

/// Conexão assíncrona em andamento (`NetplayPeer`): roda a sonda/QUIC (e, no
/// convidado sem ROM local, `fetch_offered_rom`) numa thread separada para não
/// bloquear pedidos do pai (`SetPaused`, `SaveState`, `GetSaveRam`,
/// `NetplayStop`). Ao ser descartada, aciona o [`CancelTrigger`] e interrompe a
/// sonda ou transferência imediatamente.
pub(crate) struct PendingConnect {
    cancel: CancelTrigger,
    rx: Receiver<ConnectStep>,
}

impl Drop for PendingConnect {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

enum ConnectStep {
    Warn(String),
    Event(NetplayEvent),
    ReadyConnected {
        connected: ConnectedLink,
        cfg: Box<NetplayConfig>,
        manifest: Box<Manifest>,
    },
    GuestFetchedRom {
        raw_link: Link,
        transfers: Option<Receiver<(u64, u64)>>,
        cut: Option<LinkCut>,
        ask: Box<MatchRequest>,
        fetched: Box<FetchedRom>,
    },
    PeerBye(EndReason),
    Error(String),
}

/// Inicia o `NetplayPrepare` sem bloquear o laço de quadros. Sem jogo aberto e
/// sem oferta de ROM, emite `NeedsLoad` vazio na hora; com jogo aberto, calcula
/// `manifest_for` (inclusive em sistemas de disco) e levanta os candidatos em
/// paralelo numa thread dedicada.
pub(super) fn start_netplay_prepare(
    channel: &Channel,
    core: Option<&DesktopCore>,
    game: Option<&OpenGame>,
    ask: MatchRequest,
) -> Option<PendingPrepare> {
    if let (Some(core), Some(game)) = (core, game) {
        let request_id = ask.request_id;
        let stun_servers = ask.stun_servers.clone();
        let relay = ask.relay.clone();
        let relay_only = ask.relay_only;
        let cfg = match_config(core, game, ask);
        let (cancel, watch) = link::cancel_pair();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("netplay-prepare".into())
            .spawn(move || {
                let (link_res, manifest_res) = std::thread::scope(|s| {
                    let m_handle = s.spawn(|| manifest_for(&cfg));
                    let l_res = prepare_link_worker(&stun_servers, relay.as_ref(), relay_only, &tx);
                    let m_res = m_handle.join().unwrap_or_else(|_| {
                        Err(std::io::Error::other("falha na thread de manifesto"))
                    });
                    (l_res, m_res)
                });
                if watch.is_cancelled() {
                    return;
                }
                let step = match (link_res, manifest_res) {
                    (Ok((link, fingerprint, candidates)), Ok(manifest)) => PrepareStep::Ready {
                        request_id,
                        link,
                        fingerprint,
                        candidates,
                        cfg: Box::new(cfg),
                        manifest: Box::new(manifest),
                    },
                    (Err(e), _) => PrepareStep::Error(format!("netplay: {e}")),
                    (_, Err(e)) => PrepareStep::Error(format!(
                        "netplay: não deu para ler a ROM ou a BIOS: {e}"
                    )),
                };
                let _ = tx.send(step);
            })
            .ok()?;
        return Some(PendingPrepare { cancel, rx });
    }
    if ask.role == Role::Guest && ask.rom_offer {
        let request_id = ask.request_id;
        let stun_servers = ask.stun_servers.clone();
        let relay = ask.relay.clone();
        let relay_only = ask.relay_only;
        let (cancel, watch) = link::cancel_pair();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("netplay-prepare".into())
            .spawn(move || {
                let res = prepare_link_worker(&stun_servers, relay.as_ref(), relay_only, &tx);
                if watch.is_cancelled() {
                    return;
                }
                let step = match res {
                    Ok((link, fingerprint, candidates)) => PrepareStep::GuestAwaitingRom {
                        request_id,
                        link,
                        fingerprint,
                        candidates,
                        ask: Box::new(ask),
                    },
                    Err(e) => PrepareStep::Error(format!("netplay: {e}")),
                };
                let _ = tx.send(step);
            })
            .ok()?;
        return Some(PendingPrepare { cancel, rx });
    }
    send_netplay_event(
        channel,
        NetplayEvent::NeedsLoad {
            options: Vec::new(),
            manifest: Box::new(empty_manifest()),
            rom_bytes: None,
        },
    );
    None
}

/// Drena o resultado do `PendingPrepare`, se já terminou.
pub(super) fn poll_pending_prepare(
    channel: &Channel,
    pending: &mut Option<PendingPrepare>,
    prepared: &mut Option<Prepared>,
) {
    let Some(active) = pending.as_ref() else {
        return;
    };
    loop {
        match active.rx.try_recv() {
            Ok(PrepareStep::Warn(w)) => warn_netplay(channel, &w),
            Ok(PrepareStep::Ready {
                request_id,
                link,
                fingerprint,
                candidates,
                cfg,
                manifest,
            }) => {
                *pending = None;
                let _ = channel.send(
                    &ToParent::NetplayLocal {
                        request_id,
                        fingerprint,
                        candidates,
                    },
                    &[],
                );
                *prepared = Some(Prepared::Ready {
                    link,
                    cfg: *cfg,
                    manifest: *manifest,
                });
                return;
            }
            Ok(PrepareStep::GuestAwaitingRom {
                request_id,
                link,
                fingerprint,
                candidates,
                ask,
            }) => {
                *pending = None;
                let _ = channel.send(
                    &ToParent::NetplayLocal {
                        request_id,
                        fingerprint,
                        candidates,
                    },
                    &[],
                );
                *prepared = Some(Prepared::GuestAwaitingRom { link, ask: *ask });
                return;
            }
            Ok(PrepareStep::Error(e)) => {
                *pending = None;
                send_netplay_event(channel, NetplayEvent::Error(e));
                return;
            }
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                *pending = None;
                return;
            }
        }
    }
}

/// O link pedido pelo ambiente ([`LINK_ENV`]), com a impressão digital e os
/// candidatos que vão ao pai. O transporte de verdade usa os servidores STUN,
/// o relay e o `relay_only` do pedido, e sem nenhum candidato devolve
/// [`NO_LOCAL_CANDIDATE`]; o loopback publica um candidato `d4:` em 127.0.0.1
/// e nenhuma impressão.
fn prepare_link_worker(
    stun_servers: &[String],
    relay: Option<&core_ipc::RelayCredentials>,
    relay_only: bool,
    tx: &Sender<PrepareStep>,
) -> Result<(PreparedLink, String, Vec<String>), String> {
    let wanted = std::env::var(LINK_ENV).unwrap_or_default();
    match wanted.trim() {
        "loopback" => {
            let (socket, addr) = LoopbackLink::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
                .map_err(|e| e.to_string())?;
            let candidate = Candidate {
                kind: CandidateKind::Direct4,
                addr,
            };
            let candidates = vec![candidate.to_string()];
            return Ok((PreparedLink::Loopback(socket), String::new(), candidates));
        }
        "" => {}
        other => {
            let _ = tx.send(PrepareStep::Warn(format!(
                "{LINK_ENV}={other:?} desconhecida; a partida vai pelo transporte de verdade"
            )));
        }
    }
    let options = link::PrepareOptions {
        relay_only,
        ipv4_only: no_v6_requested(),
    };
    let prepared = link::prepare(stun_servers, relay, options).map_err(|e| e.to_string())?;
    if prepared.candidates.is_empty() {
        return Err(NO_LOCAL_CANDIDATE.into());
    }
    let fingerprint = prepared.cert.fingerprint.clone();
    let candidates = prepared
        .candidates
        .iter()
        .map(ToString::to_string)
        .collect();
    Ok((
        PreparedLink::Quic(Box::new(prepared)),
        fingerprint,
        candidates,
    ))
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
        forced_options: ask.forced_options,
        core_id: game.core_id.clone(),
        library_version,
        rom_path,
        system_dir: game.system_dir.clone(),
        fps: timing.fps,
        sample_rate: timing.sample_rate,
        quirks: core_loader_desktop::serialization_quirks(),
        options: core_options_now(),
        rom_offer: ask.rom_offer,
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

/// `NetplayPeer`: valida os candidatos e dispara a conexão em background
/// ([`PendingConnect`]) sem bloquear o laço do filho. Só quando nenhum candidato
/// do outro jogador serve o preparo fica à espera de outro `NetplayPeer`.
pub(super) fn start_netplay_connect(
    channel: &Channel,
    core_present: bool,
    prepared: &mut Option<Prepared>,
    fingerprint: &str,
    candidates: &[String],
) -> Option<PendingConnect> {
    let peer = parse_candidates(candidates);
    if peer.is_empty() {
        send_netplay_event(
            channel,
            NetplayEvent::Error("netplay: nenhum candidato do outro jogador serve".into()),
        );
        return None;
    }
    let fp = fingerprint.to_owned();
    match prepared.take() {
        Some(Prepared::Ready {
            link,
            cfg,
            manifest,
        }) => {
            if !core_present {
                send_netplay_event(
                    channel,
                    NetplayEvent::Error("netplay: NetplayPeer sem core aberto".into()),
                );
                return None;
            }
            let (cancel, watch) = link::cancel_pair();
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("netplay-connect".into())
                .spawn(move || {
                    match connect_link_worker(
                        link,
                        cfg.role,
                        &cfg.session_id,
                        &fp,
                        &peer,
                        watch.clone(),
                        &tx,
                    ) {
                        Ok(connected) => {
                            if watch.is_cancelled() {
                                let _ = connected.0.ctrl_tx.send(encode_control(&Control::Bye {
                                    reason: EndReason::LocalLeft,
                                }));
                                return;
                            }
                            let _ = tx.send(ConnectStep::ReadyConnected {
                                connected,
                                cfg: Box::new(cfg),
                                manifest: Box::new(manifest),
                            });
                        }
                        Err(ConnectFailure::Cancelled) => {}
                        Err(ConnectFailure::Failed(e)) => {
                            let _ = tx.send(ConnectStep::Error(e));
                        }
                    }
                })
                .ok()?;
            Some(PendingConnect { cancel, rx })
        }
        Some(Prepared::GuestAwaitingRom { link, ask }) => {
            let (cancel, watch) = link::cancel_pair();
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("netplay-connect".into())
                .spawn(move || {
                    match connect_link_worker(
                        link,
                        ask.role,
                        &ask.session_id,
                        &fp,
                        &peer,
                        watch.clone(),
                        &tx,
                    ) {
                        Ok((mut raw_link, transfers, cut)) => {
                            match fetch_offered_rom(&mut raw_link, transfers.as_ref(), &watch, &tx)
                            {
                                Ok(RomFetchOutcome::Received(fetched)) => {
                                    if watch.is_cancelled() {
                                        let _ =
                                            raw_link.ctrl_tx.send(encode_control(&Control::Bye {
                                                reason: EndReason::LocalLeft,
                                            }));
                                        return;
                                    }
                                    let _ = tx.send(ConnectStep::GuestFetchedRom {
                                        raw_link,
                                        transfers,
                                        cut,
                                        ask: Box::new(ask),
                                        fetched,
                                    });
                                }
                                Ok(RomFetchOutcome::PeerBye(reason)) => {
                                    let _ = tx.send(ConnectStep::PeerBye(reason));
                                }
                                Ok(RomFetchOutcome::Cancelled) => {
                                    let _ = raw_link.ctrl_tx.send(encode_control(&Control::Bye {
                                        reason: EndReason::LocalLeft,
                                    }));
                                }
                                Err(e) => {
                                    send_error_bye(&raw_link);
                                    let _ = tx.send(ConnectStep::Error(e));
                                }
                            }
                        }
                        Err(ConnectFailure::Cancelled) => {}
                        Err(ConnectFailure::Failed(e)) => {
                            let _ = tx.send(ConnectStep::Error(e));
                        }
                    }
                })
                .ok()?;
            Some(PendingConnect { cancel, rx })
        }
        None => {
            send_netplay_event(
                channel,
                NetplayEvent::Error("netplay: NetplayPeer sem NetplayPrepare".into()),
            );
            None
        }
    }
}

/// Drena eventos e conclusão de `PendingConnect` na thread principal do filho.
pub(super) fn poll_pending_connect(
    channel: &Channel,
    mut core: Option<&mut DesktopCore>,
    pending: &mut Option<PendingConnect>,
    parked_guest: &mut Option<ParkedGuest>,
    netplay: &mut Option<NetplayHost>,
    pacer: &mut Pacer,
    rate: &RateMatch,
) {
    let Some(active) = pending.as_ref() else {
        return;
    };
    loop {
        match active.rx.try_recv() {
            Ok(ConnectStep::Warn(w)) => warn_netplay(channel, &w),
            Ok(ConnectStep::Event(ev)) => send_netplay_event(channel, ev),
            Ok(ConnectStep::ReadyConnected {
                connected: (raw_link, transfers, cut),
                mut cfg,
                manifest,
            }) => {
                *pending = None;
                let Some(core_ref) = core.as_deref_mut() else {
                    send_error_bye(&raw_link);
                    send_netplay_event(
                        channel,
                        NetplayEvent::Error("netplay: NetplayPeer sem core aberto".into()),
                    );
                    return;
                };
                cfg.options = core_options_now();
                match NetplayHost::new_with_manifest(*cfg, Some(*manifest), raw_link, cut, core_ref)
                {
                    Ok(mut host) => {
                        if let Some(t) = transfers {
                            host.watch_transfers(t);
                        }
                        send_netplay_event(channel, NetplayEvent::Connected);
                        *netplay = Some(host);
                        pacer.set_period(rate.core_budget());
                    }
                    Err(e) => {
                        send_netplay_event(channel, NetplayEvent::Error(e));
                    }
                }
                return;
            }
            Ok(ConnectStep::GuestFetchedRom {
                raw_link,
                transfers,
                cut,
                ask,
                fetched,
            }) => {
                *pending = None;
                let FetchedRom {
                    host_hello,
                    manifest,
                    options,
                    rom_bytes,
                } = *fetched;
                *parked_guest = Some(ParkedGuest {
                    link: raw_link,
                    transfers,
                    cut,
                    ask: *ask,
                    host_hello,
                });
                send_netplay_event(
                    channel,
                    NetplayEvent::NeedsLoad {
                        options,
                        manifest: Box::new(manifest),
                        rom_bytes: Some(rom_bytes),
                    },
                );
                return;
            }
            Ok(ConnectStep::PeerBye(reason)) => {
                *pending = None;
                send_netplay_event(channel, NetplayEvent::Ended { reason });
                return;
            }
            Ok(ConnectStep::Error(e)) => {
                *pending = None;
                send_netplay_event(channel, NetplayEvent::Error(e));
                return;
            }
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                *pending = None;
                return;
            }
        }
    }
}

type ConnectedLink = (Link, Option<Receiver<(u64, u64)>>, Option<LinkCut>);

enum ConnectFailure {
    Cancelled,
    Failed(String),
}

fn connect_link_worker(
    link: PreparedLink,
    role: Role,
    session_id: &str,
    fingerprint: &str,
    peer: &[Candidate],
    cancel: CancelWatch,
    tx: &Sender<ConnectStep>,
) -> Result<ConnectedLink, ConnectFailure> {
    if cancel.is_cancelled() {
        return Err(ConnectFailure::Cancelled);
    }
    match link {
        PreparedLink::Loopback(socket) => {
            let cut = LinkCut::from_env().unwrap_or_else(|why| {
                log::warn!("netplay: {why}");
                let _ = tx.send(ConnectStep::Warn(why));
                None
            });
            let switch = cut.as_ref().map(LinkCut::switch);
            let connected = socket
                .connect(peer[0].addr, None, switch)
                .map_err(|e| ConnectFailure::Failed(format!("netplay: {e}")))?;
            Ok((connected, None, cut))
        }
        PreparedLink::Quic(prepared) => {
            let _ = tx.send(ConnectStep::Event(NetplayEvent::Probing));
            let connected =
                link::connect_cancellable(*prepared, role, fingerprint, peer, session_id, cancel)
                    .map_err(|e| match e {
                    TransportError::Cancelled => ConnectFailure::Cancelled,
                    other => ConnectFailure::Failed(format!("netplay: {other}")),
                })?;
            log::info!(
                "netplay: {:?}, RTT da sonda {:?}, do QUIC {:?}",
                connected.path,
                connected.probe_rtt,
                connected.rtt
            );
            let rtt_ms = u32::try_from(connected.probe_rtt.as_millis()).unwrap_or(u32::MAX);
            let _ = tx.send(ConnectStep::Event(NetplayEvent::PathSelected {
                kind: connected.path,
                rtt_ms,
            }));
            Ok((connected.link, Some(connected.transfers), None))
        }
    }
}

struct FetchedRom {
    host_hello: ::netplay::handshake::Hello,
    manifest: ::netplay::handshake::Manifest,
    options: Vec<(String, String)>,
    rom_bytes: Vec<u8>,
}

enum RomFetchOutcome {
    Received(Box<FetchedRom>),
    PeerBye(EndReason),
    Cancelled,
}

pub(super) fn pump_ping_keepalive(link: &Link) -> bool {
    let mut heard = false;
    while let Ok(dgram) = link.dgram_rx.try_recv() {
        heard = true;
        if let Ok(pkt) = decode_dgram(&dgram) {
            if pkt.kind == PacketType::Ping {
                if let Some(sent) = pkt.ping_us {
                    let pong = InputPacket {
                        kind: PacketType::Pong,
                        current_frame: 0,
                        ack_frame: NO_ACK,
                        local_advantage: 0,
                        inputs: Vec::new(),
                        checksum: None,
                        analog: None,
                        ping_us: Some(sent),
                    };
                    let mut buf = Vec::with_capacity(24);
                    encode_dgram(&pong, &mut buf);
                    let _ = link.dgram_tx.send(buf);
                }
            }
        }
    }
    heard
}

/// Convidado sem a ROM local: envia `RequestRom` assim que o link abre (no QUIC
/// o `accept_bi` do host só acorda quando o convidado escreve o primeiro quadro
/// no stream bidirecional), recebe `Hello`, `Manifest`, `Options` e `Rom`,
/// acompanha o progresso em `TransferProgress { what: Rom }`, responde a `Ping`
/// com `Pong` e confere tamanho + hashes contra o `Manifest` antes de devolver
/// os bytes ao pai via `NeedsLoad`.
fn fetch_offered_rom(
    link: &mut Link,
    transfers: Option<&Receiver<(u64, u64)>>,
    cancel: &CancelWatch,
    tx: &Sender<ConnectStep>,
) -> Result<RomFetchOutcome, String> {
    const TOTAL_TIMEOUT: Duration = Duration::from_secs(90);
    const SILENCE_TIMEOUT: Duration = Duration::from_secs(15);

    link.ctrl_tx
        .send(encode_control(&Control::RequestRom))
        .map_err(|_| "netplay: o link com o host caiu".to_string())?;

    let started = Instant::now();
    let mut last_heard = started;
    let mut host_hello: Option<::netplay::handshake::Hello> = None;
    let mut manifest: Option<::netplay::handshake::Manifest> = None;
    let mut options: Vec<(String, String)> = Vec::new();
    let mut rom_bytes: Option<Vec<u8>> = None;

    while started.elapsed() < TOTAL_TIMEOUT {
        if cancel.is_cancelled() {
            return Ok(RomFetchOutcome::Cancelled);
        }
        if pump_ping_keepalive(link) {
            last_heard = Instant::now();
        }
        if let Some(rx) = transfers {
            if let Some((received, total)) = rx.try_iter().last() {
                last_heard = Instant::now();
                let _ = tx.send(ConnectStep::Event(NetplayEvent::TransferProgress {
                    what: TransferWhat::Rom,
                    received,
                    total,
                }));
            }
        }
        if let Ok(err) = link.errors.try_recv() {
            return Err(format!("netplay: link: {err}"));
        }
        loop {
            match link.ctrl_rx.try_recv() {
                Ok(bytes) => {
                    last_heard = Instant::now();
                    let msg =
                        decode_control(&bytes).map_err(|e| format!("netplay: controle: {e}"))?;
                    match msg {
                        Control::Hello(remote) => {
                            if remote.protocol_version != PROTOCOL_VERSION {
                                return Err(format!(
                                    "netplay: protocolo {} (local {PROTOCOL_VERSION})",
                                    remote.protocol_version
                                ));
                            }
                            if remote.role != Role::Host {
                                return Err("netplay: o outro lado não é o host".into());
                            }
                            if remote.os != std::env::consts::OS {
                                return Err(format!(
                                    "netplay: sistemas diferentes ({} / {})",
                                    std::env::consts::OS,
                                    remote.os
                                ));
                            }
                            if host_hello.is_none() {
                                host_hello = Some(remote);
                            }
                        }
                        Control::Manifest(m) => {
                            if !m.rom_offer {
                                return Err("netplay: o host não ofereceu a ROM".into());
                            }
                            manifest = Some(m);
                        }
                        Control::Options(opts) => {
                            options = opts;
                        }
                        Control::Rom { bytes } => {
                            rom_bytes = Some(bytes);
                        }
                        Control::Bye { reason } => {
                            return Ok(RomFetchOutcome::PeerBye(reason));
                        }
                        _ => {}
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    return Err("netplay: o link com o host fechou durante o envio da ROM".into());
                }
            }
        }

        if let (Some(hello), Some(m), Some(bytes)) =
            (host_hello.as_ref(), manifest.as_ref(), rom_bytes.as_ref())
        {
            verify_offered_rom(bytes, m).map_err(|e| format!("netplay: {e}"))?;
            let total = bytes.len() as u64;
            let _ = tx.send(ConnectStep::Event(NetplayEvent::TransferProgress {
                what: TransferWhat::Rom,
                received: total,
                total,
            }));
            return Ok(RomFetchOutcome::Received(Box::new(FetchedRom {
                host_hello: hello.clone(),
                manifest: m.clone(),
                options,
                rom_bytes: rom_bytes.unwrap_or_default(),
            })));
        }

        if last_heard.elapsed() >= SILENCE_TIMEOUT {
            return Err("netplay: o host ficou em silêncio durante a transferência da ROM".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err("netplay: tempo esgotado ao receber a ROM do host".into())
}

/// `NetplayAttachLoaded`: liga o core recém-aberto com a ROM temporária ao link
/// que já recebeu a ROM do host.
pub(super) fn netplay_attach_loaded(
    channel: &Channel,
    core: Option<&mut DesktopCore>,
    game: Option<&OpenGame>,
    parked_guest: &mut Option<ParkedGuest>,
) -> Option<NetplayHost> {
    let (Some(core), Some(game), Some(parked)) = (core, game, parked_guest.take()) else {
        send_netplay_event(
            channel,
            NetplayEvent::Error(
                "netplay: NetplayAttachLoaded sem core carregado ou sem link".into(),
            ),
        );
        return None;
    };
    let mut cfg = match_config(core, game, parked.ask);
    cfg.options = core_options_now();
    match NetplayHost::new(cfg, parked.link, parked.cut, core) {
        Ok(mut host) => {
            if let Some(t) = parked.transfers {
                host.watch_transfers(t);
            }
            host.accept_early_hello(parked.host_hello);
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
pub(super) fn netplay_start(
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
pub(super) fn handle_during_match(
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
        ToChild::SwitchDisk { .. } => {
            let _ = channel.send(&ToParent::Warn(MATCH_LOCK.into()), &[]);
            ToParent::SwitchDiskResult(Err(MATCH_LOCK.into()))
        }
        ToChild::SetControllerPortDevice { .. } => {
            let _ = channel.send(&ToParent::Warn(MATCH_LOCK.into()), &[]);
            ToParent::SetControllerPortDeviceResult(false)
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

/// Um período com a partida ativa, no lugar de
/// [`run_one_frame`](crate::run_one_frame): o motor
/// decide o que o core roda ([`NetplayHost::frame`]); o frame ao vivo vai ao
/// pai como no jogo normal e o `Pacer` anda no período do core, esticado pela
/// deriva (D216). Sem frame ao vivo (handshake, pausa, stall), só espera o
/// período. No fim, o laço volta ao jogo normal.
pub(super) fn run_netplay_frame(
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
pub(super) fn close_match(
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
