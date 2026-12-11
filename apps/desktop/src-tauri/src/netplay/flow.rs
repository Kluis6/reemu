//! A máquina de estados de uma partida em rede, do lado do pai, sem I/O: os
//! eventos do filho ([`NetplayEvent`]), os quadros `netplay_*` do Alvanista e
//! os timers locais entram por [`Match::on_child`], [`Match::on_frame`] e
//! [`Match::on_local_expiry`], e cada transição devolve, numa ordem fixa, os
//! [`Effect`] que o `mod.rs` executa (POST ao servidor, comando ao filho,
//! evento à tela). [`Match::status`] monta o DTO da tela, que nunca leva a
//! credencial do relay.
//!
//! Por partida saem no máximo um `PostConnected` (só o host, na entrada em
//! `Running`, e só se o filho informou o caminho) e um `PostEnd`, venha o fim
//! do filho, do servidor ou do timer. Quadros de outra sessão e eventos do
//! filho fora de uma partida deste módulo (a do modo dev, por exemplo) não
//! mudam nada.

use emu_session::{NetplayEvent, PathKind, RelayCredentials, TransferWhat};
use netplay::{EndReason, Stats};
use serde_json::Value;

use super::dto::{
    NetplayInviteDto, NetplayPeerDto, NetplayPhase, NetplayStatusDto, NetplayTransferDto,
};

pub use netplay::Role;

/// O texto exato do `NetplayEvent::Error` com que o filho responde a um
/// `netplay_peer` em que nenhum candidato do outro jogador serve
/// (`crates/core-host-desktop/src/netplay_loop.rs`). Só depois dele o
/// `netplay_peer` pode repetir.
pub(crate) const NO_USABLE_CANDIDATE: &str = "netplay: nenhum candidato do outro jogador serve";

/// O papel visto pelo pai: a porta do `netplay_start` e o nome no fio do
/// Alvanista.
pub trait RoleExt {
    /// Porta deste lado: o host joga na 0, o convidado na 1.
    fn local_port(self) -> u8;
    /// `"host"` ou `"guest"`.
    fn wire(self) -> &'static str;
}

impl RoleExt for Role {
    fn local_port(self) -> u8 {
        match self {
            Role::Host => 0,
            Role::Guest => 1,
        }
    }

    fn wire(self) -> &'static str {
        match self {
            Role::Host => "host",
            Role::Guest => "guest",
        }
    }
}

/// O outro jogador: quem é, para a tela, e como alcançá-lo, para o filho.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Peer {
    pub alva_id: String,
    pub username: String,
    pub avatar_url: Option<String>,
    /// Impressão digital do certificado dele (64 hex); `None` até o aceite.
    pub fingerprint: Option<String>,
    /// Candidatos dele no texto do filho (`d6:...`, `d4:...`, `relay:...`),
    /// os que o filho já recebeu.
    pub candidates: Vec<String>,
}

impl Peer {
    fn dto(&self) -> NetplayPeerDto {
        NetplayPeerDto {
            alva_id: self.alva_id.clone(),
            username: self.username.clone(),
            avatar_url: self.avatar_url.clone(),
        }
    }
}

/// Metadados do jogo recebidos no convite, usados quando o convidado abre a
/// cópia temporária sem registro em `RomsRepo`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InviteGameMeta {
    pub game_id: Option<String>,
    pub ra_game_id: u32,
    pub game_title: String,
    pub system: String,
}

/// O estado inteiro de uma partida. `Default` é `Idle`.
#[derive(Debug, Clone, Default)]
pub struct Match {
    pub phase: NetplayPhase,
    /// Época dos timers: um timer agendado com outro valor é de uma sessão
    /// anterior e não age. Sobe a cada convite recebido e a cada volta a
    /// `Idle`; o `mod.rs` sobe ao entrar em `Hosting`.
    pub generation: u64,
    pub session_id: Option<String>,
    pub role: Option<Role>,
    pub peer: Option<Peer>,
    /// Credencial TURN da sessão, só para o `netplay_prepare`; nunca vai ao DTO.
    pub relay: Option<RelayCredentials>,
    /// Em `Hosting` e `Invited`: quando o convite expira (RFC 3339 do servidor).
    pub expires_at: Option<String>,
    /// Em `Hosting`: o Alvanista identificou o jogo (D220).
    pub game_id_known: Option<bool>,
    /// Caminho e RTT do `PathSelected` do filho.
    pub path: Option<(PathKind, u32)>,
    /// Os números mais recentes do HUD.
    pub stats: Option<Stats>,
    pub stalled: bool,
    /// Transferência em curso: (tipo, recebido, total) em bytes.
    pub transfer: Option<(TransferWhat, u64, u64)>,
    /// Metadados do jogo do convite atual, preservados para o aceite efêmero.
    pub invite_game: Option<InviteGameMeta>,
    /// Atraso de input: até o `Running`, o pedido (0 é automático e vai como
    /// `None` no `StartMatch`); a partir dele, o efetivo que o filho informou.
    pub input_delay: u8,
    /// Porta local atual no motor (`0` = P1, `1` = P2) quando em partida.
    pub local_port: Option<u8>,
    /// Candidatos do outro lado que chegaram depois do `netplay_peer` e ainda
    /// não foram ao filho.
    pub pending_candidates: Vec<String>,
    /// O filho respondeu [`NO_USABLE_CANDIDATE`] e espera candidatos novos.
    pub probe_failed: bool,
    /// O `POST end` desta partida já saiu (ou não deve sair).
    pub posted_end: bool,
    /// O RA estava em hardcore antes do preparo; o fim o devolve.
    pub was_hardcore: bool,
    /// Motivo do fim, no fio do Alvanista, para a tela.
    pub end_reason: Option<String>,
    /// Partida marcada a que a sessão pertence (host: da criação; convidado: do convite).
    pub party_id: Option<String>,
}

/// O que o `mod.rs` executa depois de uma transição, na ordem da lista.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// `netplay_start` no filho.
    StartMatch {
        input_delay: Option<u8>,
        local_port: u8,
    },
    /// `POST /sessions/:id/connected`.
    PostConnected {
        session_id: String,
        path: String,
        rtt_ms: u32,
    },
    /// `POST /sessions/:id/end`.
    PostEnd { session_id: String, reason: String },
    /// `netplay_peer` no filho com a impressão digital e os candidatos do
    /// outro lado: no aceite e de novo depois de [`NO_USABLE_CANDIDATE`].
    PeerAgain {
        fingerprint: String,
        candidates: Vec<String>,
    },
    /// `netplay_stop` no filho.
    StopChild,
    /// Re-armar o RA com este hardcore.
    RestoreAchievements { hardcore: bool },
    /// Aviso na tela.
    Toast(ToastKind),
    /// Emitir `netplay-status` com [`Match::status`].
    EmitStatus,
    /// Emitir `netplay-invite`.
    EmitInvite(Box<NetplayInviteDto>),
}

/// Os avisos da partida; o front traduz por `netplay.toast.<kind>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastKind {
    Connected,
    PeerPaused,
    PeerResumed,
    PeerLeft,
    /// Fim da partida, com o motivo no fio do Alvanista.
    Ended(String),
    Desync,
    Softcore,
    HardcoreBack,
    InviteDeclined,
    InviteExpired,
    SidesSwappedP1,
    SidesSwappedP2,
}

impl Match {
    /// Um evento do filho. Fora de `Hosting`, `Accepting`, `Connecting` e
    /// `Running` o filho não está numa partida deste módulo (ou já saiu
    /// dela), e nada muda.
    pub fn on_child(&mut self, ev: &NetplayEvent) -> Vec<Effect> {
        if !self.child_in_match() {
            return Vec::new();
        }
        match ev {
            NetplayEvent::Probing
            | NetplayEvent::Desync { .. }
            | NetplayEvent::Resynced
            | NetplayEvent::PeerLeft => vec![Effect::EmitStatus],
            NetplayEvent::PathSelected { kind, rtt_ms } => {
                self.path = Some((*kind, *rtt_ms));
                vec![Effect::EmitStatus]
            }
            NetplayEvent::Connected => self.start(),
            // Com `rom_bytes` no convidado durante a conexão, o `mod.rs` grava a
            // ROM temporária e anexa o core; sem `rom_bytes`, falta conteúdo.
            NetplayEvent::NeedsLoad {
                rom_bytes: Some(_), ..
            } if self.role == Some(Role::Guest) && self.is_connecting() => {
                self.transfer = None;
                vec![Effect::EmitStatus]
            }
            NetplayEvent::NeedsLoad { .. } => self.fail(),
            NetplayEvent::TransferProgress {
                what,
                received,
                total,
            } => {
                self.transfer = (received < total).then_some((*what, *received, *total));
                vec![Effect::EmitStatus]
            }
            NetplayEvent::Running { input_delay } => self.enter_running(*input_delay),
            NetplayEvent::Stats(stats) => {
                self.stats = Some(*stats);
                vec![Effect::EmitStatus]
            }
            NetplayEvent::Stalled(on) => {
                self.stalled = *on;
                vec![Effect::EmitStatus]
            }
            NetplayEvent::PeerPaused(on) => {
                let kind = if *on {
                    ToastKind::PeerPaused
                } else {
                    ToastKind::PeerResumed
                };
                vec![Effect::Toast(kind), Effect::EmitStatus]
            }
            NetplayEvent::SidesSwapped { local_port } => {
                self.local_port = Some(*local_port);
                let kind = if *local_port == 0 {
                    ToastKind::SidesSwappedP1
                } else {
                    ToastKind::SidesSwappedP2
                };
                vec![Effect::Toast(kind), Effect::EmitStatus]
            }
            NetplayEvent::Ended { reason } => self.child_ended(reason),
            NetplayEvent::Error(msg)
                if is_no_usable_candidate_error(msg) && self.is_connecting() =>
            {
                self.retry_peer()
            }
            NetplayEvent::Error(_) => self.fail(),
        }
    }

    /// Um quadro `netplay_*` do servidor. `has_content` e `rom_id` só valem
    /// para `netplay_invite`: o `mod.rs` os acha pelo md5 antes de chamar.
    /// Quadros de outra sessão são ignorados; `netplay_connected` não muda
    /// nada (o caminho e o RTT da tela são os deste lado).
    pub fn on_frame(
        &mut self,
        typ: &str,
        data: &Value,
        has_content: bool,
        rom_id: Option<String>,
    ) -> Vec<Effect> {
        if typ == "netplay_invite" {
            return self.invited(data, has_content, rom_id);
        }
        if !self.is_current(data) {
            return Vec::new();
        }
        match typ {
            "netplay_accepted" => self.accepted(data),
            "netplay_declined" => self.declined(),
            "netplay_candidates" => self.late_candidates(data),
            "netplay_ended" => {
                let reason = text(data, "reason").unwrap_or_else(|| "error".to_owned());
                self.server_ended(reason)
            }
            _ => Vec::new(),
        }
    }

    /// O timer local de `generation`: os 120 s do host em `Hosting` ou o
    /// `expires_at` do convidado em `Invited`. Timer de outra época, ou de uma
    /// fase que já passou, não age.
    pub fn on_local_expiry(&mut self, generation: u64) -> Vec<Effect> {
        if generation != self.generation {
            return Vec::new();
        }
        match self.phase {
            NetplayPhase::Hosting => {
                let mut fx = Vec::new();
                self.post_end(end_reason_wire(&EndReason::LocalLeft, Role::Host), &mut fx);
                fx.push(Effect::StopChild);
                self.restore_achievements(&mut fx);
                fx.push(Effect::Toast(ToastKind::InviteExpired));
                fx.push(Effect::EmitStatus);
                self.go_idle(Some("expired".to_owned()));
                fx
            }
            // O convidado ainda não preparou nada: o diálogo só some.
            NetplayPhase::Invited => {
                self.go_idle(Some("expired".to_owned()));
                vec![Effect::EmitStatus]
            }
            _ => Vec::new(),
        }
    }

    /// O estado para a tela. O relay nunca entra.
    pub fn status(&self) -> NetplayStatusDto {
        let stats = self.stats;
        NetplayStatusDto {
            phase: self.phase,
            session_id: self.session_id.clone(),
            role: self.role.map(|r| r.wire().to_owned()),
            peer: self.peer.as_ref().map(Peer::dto),
            expires_at: self.expires_at.clone(),
            game_id_known: self.game_id_known,
            path: self
                .path
                .and_then(|(kind, _)| path_wire(kind))
                .map(str::to_owned),
            rtt_ms: stats
                .map(|s| s.rtt_us / 1000)
                .or(self.path.map(|(_, rtt)| rtt)),
            rollback_avg: stats.map(|s| s.rollback_frames_avg),
            rollback_max: stats.map(|s| s.rollback_max),
            stalls: stats.map(|s| s.stalls),
            resyncs: stats.map(|s| s.resyncs),
            input_delay: stats
                .map(|s| s.input_delay)
                .or((self.phase == NetplayPhase::Running).then_some(self.input_delay)),
            stalled: self.stalled,
            transfer: self
                .transfer
                .map(|(_, received, total)| NetplayTransferDto { received, total }),
            transfer_kind: self
                .transfer
                .map(|(what, _, _)| transfer_what_wire(what).to_owned()),
            end_reason: self.end_reason.clone(),
            party_id: self.party_id.clone(),
            local_port: matches!(self.phase, NetplayPhase::Connecting | NetplayPhase::Running)
                .then(|| {
                    self.local_port
                        .or_else(|| self.role.map(RoleExt::local_port))
                })
                .flatten(),
            swap_sides_supported: self.phase == NetplayPhase::Running,
        }
    }

    /// O filho está (ou pode estar) numa partida deste módulo.
    fn child_in_match(&self) -> bool {
        matches!(
            self.phase,
            NetplayPhase::Hosting
                | NetplayPhase::Accepting
                | NetplayPhase::Connecting
                | NetplayPhase::Running
        )
    }

    /// Os dois lados se conhecem e o filho ainda procura o caminho.
    fn is_connecting(&self) -> bool {
        matches!(
            self.phase,
            NetplayPhase::Accepting | NetplayPhase::Connecting
        )
    }

    /// O quadro é da sessão em curso.
    fn is_current(&self, data: &Value) -> bool {
        self.session_id.is_some()
            && data.get("session_id").and_then(Value::as_str) == self.session_id.as_deref()
    }

    fn start(&mut self) -> Vec<Effect> {
        let Some(role) = self.role.filter(|_| self.is_connecting()) else {
            return Vec::new();
        };
        let port = role.local_port();
        self.local_port = Some(port);
        vec![
            Effect::StartMatch {
                input_delay: (self.input_delay != 0).then_some(self.input_delay),
                local_port: port,
            },
            Effect::EmitStatus,
        ]
    }

    /// `Running` do filho. Só a primeira entrada posta `connected`, e só pelo
    /// host com o `PathSelected` guardado: sem ele não há caminho a informar.
    fn enter_running(&mut self, input_delay: u8) -> Vec<Effect> {
        if self.phase == NetplayPhase::Running {
            self.input_delay = input_delay;
            return vec![Effect::EmitStatus];
        }
        if !self.is_connecting() {
            return Vec::new();
        }
        if self.local_port.is_none() {
            self.local_port = self.role.map(RoleExt::local_port);
        }
        self.phase = NetplayPhase::Running;
        self.input_delay = input_delay;
        self.transfer = None;
        let mut fx = Vec::new();
        if self.role == Some(Role::Host) {
            let path = self
                .path
                .and_then(|(kind, rtt)| Some((path_wire(kind)?, rtt)));
            if let (Some(session_id), Some((path, rtt_ms))) = (&self.session_id, path) {
                fx.push(Effect::PostConnected {
                    session_id: session_id.clone(),
                    path: path.to_owned(),
                    rtt_ms,
                });
            }
        }
        fx.push(Effect::Toast(ToastKind::Connected));
        fx.push(Effect::EmitStatus);
        fx
    }

    /// `Ended` do filho: posta o fim (se ainda não saiu), devolve o RA e
    /// avisa uma vez, pelo motivo.
    fn child_ended(&mut self, reason: &EndReason) -> Vec<Effect> {
        let Some(role) = self.role else {
            return Vec::new();
        };
        let wire = end_reason_wire(reason, role);
        let mut fx = Vec::new();
        self.post_end(wire, &mut fx);
        self.restore_achievements(&mut fx);
        let toast = match reason {
            EndReason::PeerLeft => ToastKind::PeerLeft,
            EndReason::Desync => ToastKind::Desync,
            _ => ToastKind::Ended(wire.to_owned()),
        };
        fx.push(Effect::Toast(toast));
        fx.push(Effect::EmitStatus);
        self.enter_ended(wire);
        fx
    }

    /// Qualquer erro que não seja o de candidato: a partida acaba com `error`.
    fn fail(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.post_end("error", &mut fx);
        fx.push(Effect::StopChild);
        self.restore_achievements(&mut fx);
        fx.push(Effect::Toast(ToastKind::Ended("error".to_owned())));
        fx.push(Effect::EmitStatus);
        self.enter_ended("error");
        fx
    }

    /// Depois de [`NO_USABLE_CANDIDATE`], ou de candidatos novos com o filho
    /// esperando: `netplay_peer` de novo com a lista completa, se há o que
    /// mandar; senão o filho fica esperando o próximo `netplay_candidates`.
    fn retry_peer(&mut self) -> Vec<Effect> {
        let Some(fingerprint) = self.peer.as_ref().and_then(|p| p.fingerprint.clone()) else {
            return self.fail();
        };
        if self.pending_candidates.is_empty() {
            self.probe_failed = true;
            return Vec::new();
        }
        self.probe_failed = false;
        let mut candidates = self
            .peer
            .as_ref()
            .map(|p| p.candidates.clone())
            .unwrap_or_default();
        candidates.append(&mut self.pending_candidates);
        if let Some(peer) = self.peer.as_mut() {
            peer.candidates.clone_from(&candidates);
        }
        vec![Effect::PeerAgain {
            fingerprint,
            candidates,
        }]
    }

    /// `netplay_invite`: um convite novo vale em `Idle` ou depois de um fim;
    /// no meio de outra partida o quadro não muda nada (o `mod.rs` recusa).
    fn invited(&mut self, data: &Value, has_content: bool, rom_id: Option<String>) -> Vec<Effect> {
        if !matches!(self.phase, NetplayPhase::Idle | NetplayPhase::Ended) {
            return Vec::new();
        }
        let Some(invite) = parse_invite(data, has_content, rom_id) else {
            return Vec::new();
        };
        let invite_game = data.get("game").map(|game| InviteGameMeta {
            game_id: text(game, "game_id").filter(|s| !s.is_empty()),
            ra_game_id: game
                .get("ra_game_id")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0),
            game_title: invite.game_title.clone(),
            system: invite.system.clone(),
        });
        *self = Match {
            phase: NetplayPhase::Invited,
            generation: self.generation.wrapping_add(1),
            session_id: Some(invite.session_id.clone()),
            role: Some(Role::Guest),
            peer: Some(Peer {
                alva_id: invite.host.alva_id.clone(),
                username: invite.host.username.clone(),
                avatar_url: invite.host.avatar_url.clone(),
                fingerprint: None,
                candidates: Vec::new(),
            }),
            relay: data.get("relay").and_then(relay_from),
            expires_at: Some(invite.expires_at.clone()),
            invite_game,
            party_id: invite.party_id.clone(),
            ..Match::default()
        };
        vec![Effect::EmitInvite(Box::new(invite)), Effect::EmitStatus]
    }

    /// `netplay_accepted` no host: o filho recebe o convidado e a partida
    /// passa a `Connecting`.
    fn accepted(&mut self, data: &Value) -> Vec<Effect> {
        if self.phase != NetplayPhase::Hosting {
            return Vec::new();
        }
        let Some(guest) = data.get("guest") else {
            return Vec::new();
        };
        let (Some(alva_id), Some(fingerprint)) =
            (text(guest, "alva_id"), text(guest, "cert_fingerprint"))
        else {
            return Vec::new();
        };
        let candidates = texts(guest.get("candidates"));
        let known = self.peer.take().unwrap_or_default();
        self.peer = Some(Peer {
            alva_id,
            username: text(guest, "username").unwrap_or(known.username),
            avatar_url: text(guest, "avatar_url").or(known.avatar_url),
            fingerprint: Some(fingerprint.clone()),
            candidates: candidates.clone(),
        });
        self.phase = NetplayPhase::Connecting;
        vec![
            Effect::PeerAgain {
                fingerprint,
                candidates,
            },
            Effect::EmitStatus,
        ]
    }

    /// `netplay_declined` no host: o servidor já encerrou a sessão.
    fn declined(&mut self) -> Vec<Effect> {
        if self.phase != NetplayPhase::Hosting {
            return Vec::new();
        }
        let mut fx = vec![Effect::StopChild];
        self.restore_achievements(&mut fx);
        fx.push(Effect::Toast(ToastKind::InviteDeclined));
        fx.push(Effect::EmitStatus);
        self.go_idle(Some("declined".to_owned()));
        fx
    }

    /// `netplay_candidates` do outro lado: entram na lista de espera e só vão
    /// ao filho se ele já disse que nenhum candidato servia.
    fn late_candidates(&mut self, data: &Value) -> Vec<Effect> {
        if !self.is_connecting() || text(data, "from").as_deref() == self.role.map(Role::wire) {
            return Vec::new();
        }
        for candidate in texts(data.get("candidates")) {
            let sent = self
                .peer
                .as_ref()
                .is_some_and(|p| p.candidates.contains(&candidate));
            if !sent && !self.pending_candidates.contains(&candidate) {
                self.pending_candidates.push(candidate);
            }
        }
        if self.probe_failed {
            self.retry_peer()
        } else {
            Vec::new()
        }
    }

    /// `netplay_ended` do servidor. Depois de um fim que o filho já avisou, só
    /// fecha a fase; antes, para o filho, devolve o RA, avisa pelo motivo e
    /// volta a `Idle` sem postar: o servidor já sabe.
    fn server_ended(&mut self, reason: String) -> Vec<Effect> {
        match self.phase {
            NetplayPhase::Idle => Vec::new(),
            NetplayPhase::Ended => {
                let reason = self.end_reason.take();
                self.go_idle(reason);
                vec![Effect::EmitStatus]
            }
            phase => {
                let mut fx = Vec::new();
                // O convidado em `Invited` ainda não preparou o filho.
                if phase != NetplayPhase::Invited {
                    fx.push(Effect::StopChild);
                }
                self.restore_achievements(&mut fx);
                let toast = match (phase, reason.as_str()) {
                    (NetplayPhase::Hosting, "declined") => ToastKind::InviteDeclined,
                    (NetplayPhase::Hosting, "expired") => ToastKind::InviteExpired,
                    _ => ToastKind::Ended(reason.clone()),
                };
                fx.push(Effect::Toast(toast));
                fx.push(Effect::EmitStatus);
                self.go_idle(Some(reason));
                fx
            }
        }
    }

    fn post_end(&mut self, reason: &str, fx: &mut Vec<Effect>) {
        if self.posted_end {
            return;
        }
        self.posted_end = true;
        if let Some(session_id) = &self.session_id {
            fx.push(Effect::PostEnd {
                session_id: session_id.clone(),
                reason: reason.to_owned(),
            });
        }
    }

    /// Devolve o hardcore, uma vez, se ele foi tirado no preparo.
    fn restore_achievements(&mut self, fx: &mut Vec<Effect>) {
        if self.was_hardcore {
            self.was_hardcore = false;
            fx.push(Effect::RestoreAchievements { hardcore: true });
            fx.push(Effect::Toast(ToastKind::HardcoreBack));
        }
    }

    /// Fim avisado pelo filho: a fase mostra o motivo, e a sessão fica
    /// guardada para reconhecer o `netplay_ended` do servidor que vier depois.
    fn enter_ended(&mut self, reason: &str) {
        self.phase = NetplayPhase::Ended;
        self.end_reason = Some(reason.to_owned());
        self.stalled = false;
        self.transfer = None;
        self.pending_candidates.clear();
        self.probe_failed = false;
    }

    /// Volta a `Idle`: esquece a sessão, invalida os timers e guarda só o
    /// motivo do fim.
    fn go_idle(&mut self, end_reason: Option<String>) {
        *self = Match {
            generation: self.generation.wrapping_add(1),
            end_reason,
            ..Match::default()
        };
    }
}

/// O motivo do fim no fio do Alvanista (decisão 12): sair é `host_left` ou
/// `guest_left` pelo papel de quem saiu.
pub fn end_reason_wire(reason: &EndReason, me: Role) -> &'static str {
    match (reason, me) {
        (EndReason::LocalLeft, Role::Host) | (EndReason::PeerLeft, Role::Guest) => "host_left",
        (EndReason::LocalLeft, Role::Guest) | (EndReason::PeerLeft, Role::Host) => "guest_left",
        (EndReason::PeerLost, _) => "disconnected",
        (EndReason::Desync, _) => "desync",
        (EndReason::Incompatible(_) | EndReason::Error(_), _) => "error",
    }
}

/// O caminho no fio do Alvanista; o loopback do modo dev não tem nome lá.
pub fn path_wire(kind: PathKind) -> Option<&'static str> {
    match kind {
        PathKind::Direct6 => Some("direct6"),
        PathKind::Direct4 => Some("direct4"),
        PathKind::Relay => Some("relay"),
        PathKind::Loopback => None,
    }
}

pub fn transfer_what_wire(what: TransferWhat) -> &'static str {
    match what {
        TransferWhat::Rom => "rom",
        TransferWhat::InitialState => "state",
        TransferWhat::ResyncState => "resync",
    }
}

/// O erro é o [`NO_USABLE_CANDIDATE`] do filho. A comparação é exata: um
/// texto diferente encerra a partida com `error` em vez de esperar
/// candidatos, o lado seguro.
pub fn is_no_usable_candidate_error(msg: &str) -> bool {
    msg == NO_USABLE_CANDIDATE
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_owned)
}

fn texts(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|c| c.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// O relay do quadro (`{urls, username, credential, ttl}`); `null` ou sem
/// URL é nenhum.
fn relay_from(v: &Value) -> Option<RelayCredentials> {
    serde_json::from_value::<RelayCredentials>(v.clone())
        .ok()
        .filter(|r| !r.urls.is_empty())
}

/// O convite do quadro `netplay_invite`; `None` se falta um campo que o
/// diálogo ou o aceite precisam.
fn parse_invite(
    data: &Value,
    has_content: bool,
    rom_id: Option<String>,
) -> Option<NetplayInviteDto> {
    let host = data.get("host")?;
    let game = data.get("game")?;
    Some(NetplayInviteDto {
        session_id: text(data, "session_id")?,
        host: NetplayPeerDto {
            alva_id: text(host, "alva_id")?,
            username: text(host, "username")?,
            avatar_url: text(host, "avatar_url"),
        },
        game_title: text(game, "game_title")?,
        system: text(game, "system")?,
        core_id: text(game, "core_id")?,
        core_version: text(game, "core_version").unwrap_or_default(),
        has_content,
        rom_id,
        rom_offer: game
            .get("rom_offer")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        expires_at: text(data, "expires_at")?,
        party_id: text(data, "party_id").filter(|s| !s.is_empty()),
        party_member_status: text(data, "party_member_status").filter(|s| !s.is_empty()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use emu_session::TransferWhat;
    use serde_json::json;

    fn peer(alva_id: &str) -> Peer {
        Peer {
            alva_id: alva_id.to_owned(),
            username: alva_id.to_owned(),
            avatar_url: None,
            fingerprint: None,
            candidates: Vec::new(),
        }
    }

    fn peer_with(alva_id: &str, fingerprint: &str, candidates: Vec<&str>) -> Peer {
        Peer {
            fingerprint: Some(fingerprint.to_owned()),
            candidates: candidates.into_iter().map(str::to_owned).collect(),
            ..peer(alva_id)
        }
    }

    impl Match {
        /// O host que já recebeu o aceite: fase `Connecting`, com o atraso pedido.
        fn hosting(session_id: &str, role: Role, peer: Peer, input_delay: u8) -> Match {
            Match {
                input_delay,
                ..Match::connecting(session_id, role, peer)
            }
        }

        /// Fase `Connecting` com o outro jogador já conhecido, atraso automático.
        fn connecting(session_id: &str, role: Role, peer: Peer) -> Match {
            Match {
                phase: NetplayPhase::Connecting,
                session_id: Some(session_id.to_owned()),
                role: Some(role),
                peer: Some(peer),
                ..Match::default()
            }
        }

        /// Partida rodando, sem `POST end` ainda.
        fn running(session_id: &str, role: Role, was_hardcore: bool) -> Match {
            Match {
                phase: NetplayPhase::Running,
                was_hardcore,
                ..Match::connecting(session_id, role, peer("alva_outro"))
            }
        }

        /// Host em `Hosting`, convite enviado, esperando o aceite.
        fn hosting_waiting(session_id: &str, generation: u64, was_hardcore: bool) -> Match {
            Match {
                phase: NetplayPhase::Hosting,
                generation,
                session_id: Some(session_id.to_owned()),
                role: Some(Role::Host),
                peer: Some(peer("alva_g")),
                expires_at: Some("2026-12-07T12:02:00Z".to_owned()),
                game_id_known: Some(true),
                was_hardcore,
                ..Match::default()
            }
        }
    }

    #[test]
    fn end_reason_maps_by_role() {
        assert_eq!(
            end_reason_wire(&EndReason::LocalLeft, Role::Host),
            "host_left"
        );
        assert_eq!(
            end_reason_wire(&EndReason::LocalLeft, Role::Guest),
            "guest_left"
        );
        assert_eq!(
            end_reason_wire(&EndReason::PeerLeft, Role::Host),
            "guest_left"
        );
        assert_eq!(
            end_reason_wire(&EndReason::PeerLost, Role::Guest),
            "disconnected"
        );
        assert_eq!(end_reason_wire(&EndReason::Desync, Role::Host), "desync");
    }

    #[test]
    fn host_connected_then_running_starts_and_posts_connected_once() {
        let mut m = Match::hosting("s1", Role::Host, peer("alva_g"), 2);
        m.on_child(&NetplayEvent::PathSelected {
            kind: PathKind::Direct6,
            rtt_ms: 38,
        });
        let fx = m.on_child(&NetplayEvent::Connected);
        assert!(fx.contains(&Effect::StartMatch {
            input_delay: Some(2),
            local_port: 0
        }));
        let fx = m.on_child(&NetplayEvent::Running { input_delay: 2 });
        assert_eq!(m.phase, NetplayPhase::Running);
        assert!(fx.contains(&Effect::PostConnected {
            session_id: "s1".into(),
            path: "direct6".into(),
            rtt_ms: 38
        }));
        assert!(fx.contains(&Effect::Toast(ToastKind::Connected)));
        assert!(m
            .on_child(&NetplayEvent::Running { input_delay: 2 })
            .iter()
            .all(|e| !matches!(e, Effect::PostConnected { .. })));
    }

    #[test]
    fn running_without_path_selected_does_not_post_connected() {
        let mut m = Match::hosting("s1", Role::Host, peer("alva_g"), 0);
        let fx = m.on_child(&NetplayEvent::Connected);
        // atraso 0 é automático: vai como `None` ao filho
        assert!(fx.contains(&Effect::StartMatch {
            input_delay: None,
            local_port: 0
        }));
        let fx = m.on_child(&NetplayEvent::Running { input_delay: 3 });
        assert_eq!(m.phase, NetplayPhase::Running);
        assert!(fx
            .iter()
            .all(|e| !matches!(e, Effect::PostConnected { .. })));
        assert!(fx.contains(&Effect::Toast(ToastKind::Connected)));
        assert_eq!(m.status().input_delay, Some(3));
        assert_eq!(m.status().path, None);
    }

    #[test]
    fn ended_posts_end_once_and_restores_achievements() {
        let mut m = Match::running("s1", Role::Guest, true);
        let fx = m.on_child(&NetplayEvent::Ended {
            reason: EndReason::PeerLeft,
        });
        assert!(fx.contains(&Effect::PostEnd {
            session_id: "s1".into(),
            reason: "host_left".into()
        }));
        assert!(fx.contains(&Effect::RestoreAchievements { hardcore: true }));
        assert_eq!(m.phase, NetplayPhase::Ended);
        assert_eq!(m.end_reason.as_deref(), Some("host_left"));
        // o servidor avisa a mesma coisa depois: nada mais sai
        let fx = m.on_frame(
            "netplay_ended",
            &json!({"session_id": "s1", "reason": "host_left"}),
            false,
            None,
        );
        assert!(fx.iter().all(|e| !matches!(
            e,
            Effect::PostEnd { .. } | Effect::Toast(_) | Effect::RestoreAchievements { .. }
        )));
    }

    #[test]
    fn server_ended_first_stops_child_and_the_childs_ended_does_not_post() {
        let mut m = Match::running("s1", Role::Host, false);
        let fx = m.on_frame(
            "netplay_ended",
            &json!({"session_id": "s1", "reason": "guest_left"}),
            false,
            None,
        );
        assert!(
            fx.contains(&Effect::StopChild)
                && fx.contains(&Effect::Toast(ToastKind::Ended("guest_left".into())))
        );
        let fx = m.on_child(&NetplayEvent::Ended {
            reason: EndReason::LocalLeft,
        });
        assert!(fx.iter().all(|e| !matches!(e, Effect::PostEnd { .. })));
        assert_eq!(m.phase, NetplayPhase::Idle);
    }

    #[test]
    fn invited_reads_party_fields() {
        let mut m = Match::default();
        let data = json!({"session_id": "s1", "party_id": "p1", "party_member_status": "invited",
            "host": {"alva_id": "alva_h", "username": "toy", "avatar_url": null},
            "game": {"game_id": null, "game_title": "Zelda", "system": "snes", "core_id": "snes9x", "core_version": "1.63", "content_md5": "ab", "rom_offer": false},
            "relay": null, "expires_at": "2026-12-07T12:02:00Z"});
        let fx = m.on_frame("netplay_invite", &data, true, Some("rom-1".into()));
        assert!(
            matches!(&fx[..], [Effect::EmitInvite(inv), Effect::EmitStatus] if inv.party_id.as_deref() == Some("p1") && inv.party_member_status.as_deref() == Some("invited"))
        );
        assert_eq!(m.party_id.as_deref(), Some("p1"));
        assert_eq!(m.status().party_id.as_deref(), Some("p1"));
    }

    #[test]
    fn invite_frame_becomes_invited_with_has_content() {
        let mut m = Match::default();
        let data = json!({"session_id": "s1", "host": {"alva_id": "alva_h", "username": "toy", "avatar_url": null},
            "game": {"game_id": null, "game_title": "Zelda", "system": "snes", "core_id": "snes9x", "core_version": "1.63", "content_md5": "ab", "rom_offer": false},
            "relay": {"urls": ["turn:turn.cloudflare.com:3478?transport=udp"], "username": "u", "credential": "c", "ttl": 7200}, "expires_at": "2026-12-07T12:02:00Z"});
        let fx = m.on_frame("netplay_invite", &data, true, Some("rom-1".into()));
        assert_eq!(m.phase, NetplayPhase::Invited);
        assert!(m
            .relay
            .as_ref()
            .is_some_and(|r| r.username == "u" && r.urls.len() == 1));
        assert!(
            matches!(&fx[..], [Effect::EmitInvite(inv), Effect::EmitStatus] if inv.has_content && inv.rom_id.as_deref() == Some("rom-1") && inv.host.username == "toy")
        );
        // o DTO nunca carrega a credencial
        assert!(!format!("{:?}", m.status()).contains("\"u\""));
    }

    #[test]
    fn local_expiry_ignores_old_generation_and_clears_hosting() {
        let mut m = Match::hosting_waiting("s1", 7, true);
        assert!(m.on_local_expiry(6).is_empty());
        let fx = m.on_local_expiry(7);
        assert!(
            fx.contains(&Effect::PostEnd {
                session_id: "s1".into(),
                reason: "host_left".into()
            }) && fx.contains(&Effect::StopChild)
                && fx.contains(&Effect::RestoreAchievements { hardcore: true })
                && fx.contains(&Effect::Toast(ToastKind::InviteExpired))
        );
        assert_eq!(m.phase, NetplayPhase::Idle);
        assert!(m
            .on_frame(
                "netplay_ended",
                &json!({"session_id": "s1", "reason": "expired"}),
                false,
                None
            )
            .iter()
            .all(|e| !matches!(e, Effect::Toast(_))));
    }

    #[test]
    fn late_candidates_retry_peer_only_after_the_no_candidate_error() {
        let mut m = Match::connecting(
            "s1",
            Role::Host,
            peer_with("alva_g", "ff..", vec!["d4:1.1.1.1:1"]),
        );
        let fx = m.on_frame(
            "netplay_candidates",
            &json!({"session_id": "s1", "from": "guest", "candidates": ["relay:2.2.2.2:2"]}),
            false,
            None,
        );
        assert!(fx.iter().all(|e| !matches!(e, Effect::PeerAgain { .. })));
        let fx = m.on_child(&NetplayEvent::Error(NO_USABLE_CANDIDATE.to_owned()));
        assert!(
            matches!(&fx[..], [Effect::PeerAgain { candidates, .. }] if candidates == &vec!["d4:1.1.1.1:1".to_owned(), "relay:2.2.2.2:2".to_owned()])
        );
        let fx = m.on_child(&NetplayEvent::Error("qualquer outro".into()));
        assert!(fx.contains(&Effect::PostEnd {
            session_id: "s1".into(),
            reason: "error".into()
        }));
    }

    #[test]
    fn stats_and_stall_feed_the_status() {
        let mut m = Match::running("s1", Role::Host, false);
        let stats = Stats {
            frame: 600,
            rtt_us: 42_500,
            rollback_frames_avg: 1.5,
            rollback_max: 7,
            stalls: 2,
            resyncs: 1,
            input_delay: 3,
            drift_frames: 0.0,
            silent_us: 0,
            dropped_packets: 0,
        };
        assert_eq!(
            m.on_child(&NetplayEvent::Stats(stats)),
            vec![Effect::EmitStatus]
        );
        m.on_child(&NetplayEvent::Stalled(true));
        m.on_child(&NetplayEvent::TransferProgress {
            what: TransferWhat::ResyncState,
            received: 512,
            total: 2048,
        });
        let st = m.status();
        assert_eq!(
            (
                st.rtt_ms,
                st.rollback_avg,
                st.rollback_max,
                st.stalls,
                st.resyncs,
                st.input_delay
            ),
            (Some(42), Some(1.5), Some(7), Some(2), Some(1), Some(3))
        );
        assert!(st.stalled);
        assert_eq!(
            st.transfer,
            Some(NetplayTransferDto {
                received: 512,
                total: 2048
            })
        );
        assert_eq!(st.transfer_kind.as_deref(), Some("resync"));
        assert!(st.swap_sides_supported);
        assert_eq!(st.local_port, Some(0));

        let fx = m.on_child(&NetplayEvent::SidesSwapped { local_port: 1 });
        assert_eq!(
            fx,
            vec![Effect::Toast(ToastKind::SidesSwappedP2), Effect::EmitStatus]
        );
        assert_eq!(m.status().local_port, Some(1));

        m.on_child(&NetplayEvent::Stalled(false));
        m.on_child(&NetplayEvent::TransferProgress {
            what: TransferWhat::ResyncState,
            received: 2048,
            total: 2048,
        });
        let st = m.status();
        assert!(!st.stalled);
        assert_eq!(st.transfer, None);
        assert_eq!(st.transfer_kind, None);
        assert!(st.swap_sides_supported);
    }

    #[test]
    fn guest_rom_offer_invite_and_needs_load_keep_match_alive() {
        let mut m = Match::default();
        let data = json!({
            "session_id": "s-offer",
            "host": {"alva_id": "alva_h", "username": "toy", "avatar_url": null},
            "game": {
                "game_id": "22222222-2222-2222-2222-222222222222",
                "ra_game_id": 1446,
                "game_title": "Contra",
                "system": "nes",
                "core_id": "fceumm_libretro",
                "core_version": "1.0",
                "content_md5": "ab",
                "rom_offer": true
            },
            "relay": null,
            "expires_at": "2026-12-07T12:02:00Z"
        });
        let fx = m.on_frame("netplay_invite", &data, false, None);
        assert!(matches!(
            &fx[..],
            [Effect::EmitInvite(inv), Effect::EmitStatus]
                if !inv.has_content && inv.rom_offer && inv.rom_id.is_none()
        ));
        assert_eq!(
            m.invite_game,
            Some(InviteGameMeta {
                game_id: Some("22222222-2222-2222-2222-222222222222".into()),
                ra_game_id: 1446,
                game_title: "Contra".into(),
                system: "nes".into(),
            })
        );

        m.phase = NetplayPhase::Connecting;
        m.on_child(&NetplayEvent::TransferProgress {
            what: TransferWhat::Rom,
            received: 4096,
            total: 16384,
        });
        assert_eq!(m.status().transfer_kind.as_deref(), Some("rom"));

        let fx = m.on_child(&NetplayEvent::NeedsLoad {
            options: Vec::new(),
            manifest: Box::new(netplay::handshake::Manifest {
                system: "nes".into(),
                rom_size: 16384,
                crc32: 1,
                md5: "ab".into(),
                sha1: None,
                bios: Vec::new(),
                rom_offer: true,
            }),
            rom_bytes: Some(vec![1, 2, 3]),
        });
        assert_eq!(fx, vec![Effect::EmitStatus]);
        assert_eq!(m.phase, NetplayPhase::Connecting);
        assert_eq!(m.status().transfer, None);

        // Sem `rom_bytes`, `NeedsLoad` continua falhando.
        let fx = m.on_child(&NetplayEvent::NeedsLoad {
            options: Vec::new(),
            manifest: Box::new(netplay::handshake::Manifest {
                system: "nes".into(),
                rom_size: 0,
                crc32: 0,
                md5: String::new(),
                sha1: None,
                bios: Vec::new(),
                rom_offer: false,
            }),
            rom_bytes: None,
        });
        assert!(fx.contains(&Effect::StopChild));
        assert_eq!(m.phase, NetplayPhase::Ended);
    }
}
