//! Partida em rede (rollback netplay) do lado do processo pai: recebe os
//! quadros `netplay_*` do Alvanista, instala o único `NetplaySink` da sessão
//! (com fan-out ao modo dev) e expõe os comandos Tauri para a interface.

pub mod alvanista;
pub mod dto;
pub mod flow;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use core_catalog::netplay::{
    core_is_single_port, is_netplay_system_supported, is_single_port_system, netplay_verified,
    NetplayVerified,
};
use domain::library::{Rom, RomRepository as _};
use emu_session::{NetplayEvent, NetplayPrepareArgs, NetplaySink};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::commands::AppState;
use crate::realtime::PartnerSseFrame;
use crate::system::SystemState;

use self::alvanista::{Accepted, AlvanistaSignaling, BoxFuture, CreateBody, Created, Signaling};
use self::dto::{NetplayInviteDto, NetplayPhase, NetplayStatusDto, NetplayVerifiedDto};
use self::flow::{Effect, Match, Peer, Role, ToastKind};

const EVENT_STATUS: &str = "netplay-status";
const EVENT_INVITE: &str = "netplay-invite";
const EVENT_TOAST: &str = "netplay-toast";
const HOST_INVITE_TTL: Duration = Duration::from_secs(120);
const MAX_INVITE_TTL: Duration = Duration::from_secs(125);
const ROM_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(95);

static EPHEMERAL_NONCE: AtomicU64 = AtomicU64::new(0);

/// Pasta temporária exclusiva de uma partida online recebida via `rom_offer`.
/// Ao ser descartada (`Drop`), remove a pasta e a ROM temporária do disco.
pub(crate) struct EphemeralRomDir(PathBuf);

impl EphemeralRomDir {
    #[cfg(test)]
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for EphemeralRomDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

enum PendingRomDownload {
    Ready {
        options: Vec<(String, String)>,
        rom_bytes: Vec<u8>,
    },
    Aborted(String),
}

struct NoAccountSignaling;

impl Signaling for NoAccountSignaling {
    fn create<'a>(&'a self, _body: &'a CreateBody) -> BoxFuture<'a, Result<Created, String>> {
        Box::pin(async { Err("no_account".to_owned()) })
    }
    fn publish<'a>(
        &'a self,
        _session_id: &'a str,
        _fingerprint: &'a str,
        _candidates: &'a [String],
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".to_owned()) })
    }
    fn invite<'a>(
        &'a self,
        _session_id: &'a str,
        _alva_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".to_owned()) })
    }
    fn accept<'a>(
        &'a self,
        _session_id: &'a str,
        _fingerprint: &'a str,
        _candidates: &'a [String],
        _has_content: bool,
    ) -> BoxFuture<'a, Result<Accepted, String>> {
        Box::pin(async { Err("no_account".to_owned()) })
    }
    fn decline<'a>(&'a self, _session_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".to_owned()) })
    }
    fn connected<'a>(
        &'a self,
        _session_id: &'a str,
        _path: &'a str,
        _rtt_ms: u32,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".to_owned()) })
    }
    fn end<'a>(
        &'a self,
        _session_id: &'a str,
        _reason: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Err("no_account".to_owned()) })
    }
}

/// Estado da partida em rede, registrado no `AppHandle`.
pub struct NetplayState {
    m: Mutex<Match>,
    invite: Mutex<Option<NetplayInviteDto>>,
    ephemeral_rom: Mutex<Option<EphemeralRomDir>>,
    rom_waiter: Mutex<Option<(String, tokio::sync::oneshot::Sender<PendingRomDownload>)>>,
    op_lock: tokio::sync::Mutex<()>,
    signaling: Arc<dyn Signaling>,
}

impl NetplayState {
    #[allow(dead_code)]
    pub fn with_signaling(signaling: Arc<dyn Signaling>) -> Self {
        Self {
            m: Mutex::new(Match::default()),
            invite: Mutex::new(None),
            ephemeral_rom: Mutex::new(None),
            rom_waiter: Mutex::new(None),
            op_lock: tokio::sync::Mutex::new(()),
            signaling,
        }
    }

    fn lock_match(&self) -> MutexGuard<'_, Match> {
        self.m.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn lock_invite(&self) -> MutexGuard<'_, Option<NetplayInviteDto>> {
        self.invite.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn clear_ephemeral(&self) {
        let _ = self
            .ephemeral_rom
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
    }

    fn set_ephemeral(&self, dir: EphemeralRomDir) {
        *self.ephemeral_rom.lock().unwrap_or_else(|p| p.into_inner()) = Some(dir);
    }

    fn set_rom_waiter(
        &self,
        session_id: String,
        tx: tokio::sync::oneshot::Sender<PendingRomDownload>,
    ) {
        *self.rom_waiter.lock().unwrap_or_else(|p| p.into_inner()) = Some((session_id, tx));
    }

    fn abort_rom_waiter(&self, reason: &str) {
        if let Some((_, tx)) = self
            .rom_waiter
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            let _ = tx.send(PendingRomDownload::Aborted(reason.to_owned()));
        }
    }

    fn deliver_rom_download(
        &self,
        session_id: Option<&str>,
        options: Vec<(String, String)>,
        rom_bytes: Vec<u8>,
    ) {
        let mut slot = self.rom_waiter.lock().unwrap_or_else(|p| p.into_inner());
        let matches_sid = slot
            .as_ref()
            .is_some_and(|(sid, _)| Some(sid.as_str()) == session_id);
        if matches_sid {
            if let Some((_, tx)) = slot.take() {
                let _ = tx.send(PendingRomDownload::Ready { options, rom_bytes });
            }
        }
    }

    /// Recebe um quadro `netplay_*` do fluxo SSE. Nunca grava o corpo em log.
    pub(crate) async fn on_frame(&self, app: &AppHandle, frame: &PartnerSseFrame) {
        log::debug!("netplay: quadro {}", frame.event_type);
        if frame.event_type == "netplay_invite" {
            if !self.is_idle_or_ended() {
                self.decline_incoming_in_background(&frame.data);
                return;
            }
            let content_md5 = frame
                .data
                .get("game")
                .and_then(|g| g.get("content_md5"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let found = if !content_md5.is_empty() {
                match app.state::<AppState>().db.clone() {
                    Some(pool) => db::RomsRepo::new(pool)
                        .find_by_md5(content_md5)
                        .await
                        .ok()
                        .flatten(),
                    None => None,
                }
            } else {
                None
            };
            let (has_content, rom_id) = match found {
                Some(r) => (true, Some(r.id)),
                None => (false, None),
            };
            let (fx, timer) = {
                let mut m = self.lock_match();
                if !matches!(m.phase, NetplayPhase::Idle | NetplayPhase::Ended) {
                    drop(m);
                    self.decline_incoming_in_background(&frame.data);
                    return;
                }
                let fx = m.on_frame(&frame.event_type, &frame.data, has_content, rom_id);
                let timer = (m.phase == NetplayPhase::Invited)
                    .then(|| (m.generation, delay_until(m.expires_at.as_deref())));
                (fx, timer)
            };
            for ef in &fx {
                if let Effect::EmitInvite(inv) = ef {
                    *self.lock_invite() = Some((**inv).clone());
                }
            }
            if let Some((generation, delay)) = timer {
                spawn_expiry_timer(app.clone(), generation, delay);
            }
            run_effects(app, fx);
            return;
        }

        let (fx, clear_invite, abort_reason) = {
            let mut m = self.lock_match();
            let fx = m.on_frame(&frame.event_type, &frame.data, false, None);
            let clear = m.phase != NetplayPhase::Invited;
            let abort = (!matches!(m.phase, NetplayPhase::Accepting | NetplayPhase::Connecting))
                .then(|| {
                    m.end_reason
                        .clone()
                        .unwrap_or_else(|| "prepare_failed".to_owned())
                });
            (fx, clear, abort)
        };
        if clear_invite {
            *self.lock_invite() = None;
        }
        if let Some(reason) = abort_reason {
            self.abort_rom_waiter(&reason);
        }
        run_effects(app, fx);
    }

    fn is_idle_or_ended(&self) -> bool {
        matches!(
            self.lock_match().phase,
            NetplayPhase::Idle | NetplayPhase::Ended
        )
    }

    fn decline_incoming_in_background(&self, data: &Value) {
        let Some(sid) = data
            .get("session_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
        else {
            return;
        };
        let sig = Arc::clone(&self.signaling);
        tauri::async_runtime::spawn(async move {
            let _ = sig.decline(&sid).await;
        });
    }
}

/// Registra o [`NetplayState`] e instala o único [`NetplaySink`] da sessão, com
/// fan-out ao modo de desenvolvimento quando ele está habilitado.
pub fn init(app: &AppHandle) {
    let signaling: Arc<dyn Signaling> = match app.try_state::<crate::alvanista::Alvanista>() {
        Some(alva) => Arc::new(AlvanistaSignaling::new(alva.client())),
        None => Arc::new(NoAccountSignaling),
    };
    app.manage(NetplayState::with_signaling(signaling));

    let handle = app.clone();
    let sink: NetplaySink = Arc::new(move |ev| {
        crate::netplay_dev::on_event(&handle, &ev);
        on_child_event(&handle, ev);
    });
    app.state::<AppState>().session.set_netplay_sink(sink);
}

/// Sessão de netplay ativa para vincular o check-in no Meu Log (`/play-sessions/sync`).
pub(crate) fn active_session_id<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let np = app.try_state::<NetplayState>()?;
    let m = np.lock_match();
    matches!(
        m.phase,
        NetplayPhase::Hosting
            | NetplayPhase::Accepting
            | NetplayPhase::Connecting
            | NetplayPhase::Running
    )
    .then(|| m.session_id.clone())
    .flatten()
}

/// Devolve o `game_id` canônico enviado pelo host quando o convidado está abrindo
/// a ROM local para aceitar o convite (ou já conectado na partida), alinhando os
/// check-ins dos dois jogadores à mesma ficha do catálogo.
pub(crate) fn invited_guest_game_id<R: Runtime>(
    app: &AppHandle<R>,
    rom_id: Option<&str>,
) -> Option<String> {
    let np = app.try_state::<NetplayState>()?;
    let host_gid = {
        let m = np.lock_match();
        if m.role != Some(Role::Guest)
            || !matches!(
                m.phase,
                NetplayPhase::Invited
                    | NetplayPhase::Accepting
                    | NetplayPhase::Connecting
                    | NetplayPhase::Running
            )
        {
            return None;
        }
        let gid = m.invite_game.as_ref().and_then(|g| g.game_id.clone())?;
        if m.phase != NetplayPhase::Invited {
            return Some(gid);
        }
        gid
    };
    let rid = rom_id?;
    let matches_invite = np
        .lock_invite()
        .as_ref()
        .and_then(|i| i.rom_id.as_deref())
        .is_some_and(|inv_rom| inv_rom == rid);
    matches_invite.then_some(host_gid)
}

/// Remove imediatamente qualquer pasta temporária de ROM recebida no netplay.
pub(crate) fn clear_ephemeral_rom(app: &AppHandle) {
    if let Some(np) = app.try_state::<NetplayState>() {
        np.clear_ephemeral();
    }
}

/// Chamado ao descarregar ou trocar de jogo. Antes de `Connected`, o filho não
/// emite `Ended` ao encerrar, então limpamos a sessão aqui.
pub(crate) fn on_game_unloaded(app: &AppHandle) {
    let Some(np) = app.try_state::<NetplayState>() else {
        return;
    };
    let child_active = app
        .try_state::<AppState>()
        .is_some_and(|st| st.session.netplay_active());
    if child_active {
        return;
    }
    np.abort_rom_waiter("guest_left");
    let cleanup = {
        let mut m = np.lock_match();
        if !matches!(
            m.phase,
            NetplayPhase::Hosting | NetplayPhase::Accepting | NetplayPhase::Connecting
        ) {
            None
        } else {
            let reason = match m.role.unwrap_or(Role::Host) {
                Role::Host => "host_left",
                Role::Guest => "guest_left",
            };
            let post_sid = (!m.posted_end).then(|| m.session_id.clone()).flatten();
            *m = Match {
                generation: m.generation.wrapping_add(1),
                ..Match::default()
            };
            Some((post_sid, reason, m.status()))
        }
    };
    if let Some((post_sid, reason, status)) = cleanup {
        *np.lock_invite() = None;
        if let Some(sid) = post_sid {
            let sig = Arc::clone(&np.signaling);
            tauri::async_runtime::spawn(async move {
                let _ = sig.end(&sid, reason).await;
            });
        }
        let _ = app.emit(EVENT_STATUS, status);
    }
}

pub(crate) fn on_child_event(app: &AppHandle, ev: NetplayEvent) {
    let Some(np) = app.try_state::<NetplayState>() else {
        return;
    };
    let (fx, clear_invite, ready_rom, abort_reason) = {
        let mut m = np.lock_match();
        let ready = match &ev {
            NetplayEvent::NeedsLoad {
                options,
                rom_bytes: Some(bytes),
                ..
            } if m.role == Some(Role::Guest)
                && matches!(m.phase, NetplayPhase::Accepting | NetplayPhase::Connecting) =>
            {
                Some((m.session_id.clone(), options.clone(), bytes.clone()))
            }
            _ => None,
        };
        let fx = m.on_child(&ev);
        let clear = m.phase != NetplayPhase::Invited;
        let abort =
            (!matches!(m.phase, NetplayPhase::Accepting | NetplayPhase::Connecting)).then(|| {
                m.end_reason
                    .clone()
                    .unwrap_or_else(|| "prepare_failed".to_owned())
            });
        (fx, clear, ready, abort)
    };
    if clear_invite {
        *np.lock_invite() = None;
    }
    if let Some((sid, options, rom_bytes)) = ready_rom {
        np.deliver_rom_download(sid.as_deref(), options, rom_bytes);
    } else if let Some(reason) = abort_reason {
        np.abort_rom_waiter(&reason);
    }
    run_effects(app, fx);
}

fn toast_wire(kind: &ToastKind) -> &'static str {
    match kind {
        ToastKind::Connected => "connected",
        ToastKind::PeerPaused => "peer_paused",
        ToastKind::PeerResumed => "peer_resumed",
        ToastKind::PeerLeft => "peer_left",
        ToastKind::Desync => "desync",
        ToastKind::Softcore => "softcore",
        ToastKind::HardcoreBack => "hardcore_back",
        ToastKind::InviteDeclined => "invite_declined",
        ToastKind::InviteExpired => "invite_expired",
        ToastKind::SidesSwappedP1 => "sides_swapped_p1",
        ToastKind::SidesSwappedP2 => "sides_swapped_p2",
        ToastKind::Ended(reason) if reason == "desync" => "desync",
        ToastKind::Ended(_) => "ended",
    }
}

fn run_effects(app: &AppHandle, fx: Vec<Effect>) {
    if fx.is_empty() {
        return;
    }
    let has_post_connected = fx.iter().any(|e| matches!(e, Effect::PostConnected { .. }));
    for ef in fx {
        match ef {
            Effect::StartMatch {
                input_delay,
                local_port,
            } => {
                let session = Arc::clone(&app.state::<AppState>().session);
                tauri::async_runtime::spawn(async move {
                    let _ = crate::netplay_dev::blocking(&session, move |s| {
                        s.netplay_start(input_delay, local_port)
                    })
                    .await;
                });
            }
            Effect::PostConnected {
                session_id,
                path,
                rtt_ms,
            } => {
                let sig = Arc::clone(&app.state::<NetplayState>().signaling);
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = sig.connected(&session_id, &path, rtt_ms).await;
                    crate::gamelog::notify_netplay_connected(&handle);
                });
            }
            Effect::PostEnd { session_id, reason } => {
                let sig = Arc::clone(&app.state::<NetplayState>().signaling);
                tauri::async_runtime::spawn(async move {
                    let _ = sig.end(&session_id, &reason).await;
                });
            }
            Effect::PeerAgain {
                fingerprint,
                candidates,
            } => {
                let session = Arc::clone(&app.state::<AppState>().session);
                tauri::async_runtime::spawn(async move {
                    let _ = crate::netplay_dev::blocking(&session, move |s| {
                        s.netplay_peer(fingerprint, candidates)
                    })
                    .await;
                });
            }
            Effect::StopChild => {
                let session = Arc::clone(&app.state::<AppState>().session);
                tauri::async_runtime::spawn(async move {
                    let _ = crate::netplay_dev::blocking(&session, |s| s.netplay_stop()).await;
                });
            }
            Effect::RestoreAchievements { hardcore } => {
                let _ = crate::ra::rearm_achievements(app, hardcore);
            }
            Effect::Toast(kind) => {
                if matches!(kind, ToastKind::Connected) && !has_post_connected {
                    crate::gamelog::notify_netplay_connected(app);
                }
                let _ = app.emit(EVENT_TOAST, toast_wire(&kind));
            }
            Effect::EmitStatus => {
                let status = app.state::<NetplayState>().lock_match().status();
                let _ = app.emit(EVENT_STATUS, status);
            }
            Effect::EmitInvite(inv) => {
                let _ = app.emit(EVENT_INVITE, inv);
            }
        }
    }
}

fn delay_until(expires_at: Option<&str>) -> Duration {
    let Some(raw) = expires_at else {
        return HOST_INVITE_TTL;
    };
    let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) else {
        return HOST_INVITE_TTL;
    };
    let diff = dt.with_timezone(&chrono::Utc) - chrono::Utc::now();
    let ms = diff.num_milliseconds();
    if ms <= 0 {
        Duration::ZERO
    } else {
        Duration::from_millis(ms as u64).min(MAX_INVITE_TTL)
    }
}

fn is_expired_rfc3339(expires_at: Option<&str>) -> bool {
    expires_at
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .is_some_and(|dt| dt.with_timezone(&chrono::Utc) <= chrono::Utc::now())
}

fn spawn_expiry_timer(app: AppHandle, generation: u64, delay: Duration) {
    tauri::async_runtime::spawn(async move {
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        let Some(np) = app.try_state::<NetplayState>() else {
            return;
        };
        let (fx, clear_invite) = {
            let mut m = np.lock_match();
            let fx = m.on_local_expiry(generation);
            let clear = m.phase != NetplayPhase::Invited;
            (fx, clear)
        };
        if clear_invite {
            *np.lock_invite() = None;
        }
        run_effects(&app, fx);
    });
}

/// Versão instalada do core `core_id` (`retro_system_info.library_version`),
/// lida por `emu_session::core_version`, que abre só o arquivo pedido. `None`
/// quando o core não está instalado ou não declara versão.
pub(crate) fn installed_core_version(app: &AppHandle, core_id: &str) -> Option<String> {
    emu_session::core_version(&app.state::<AppState>().cores_dir, core_id)
}

/// Monta o corpo de criação da sessão a partir da ROM carregada, do `game_id`
/// mapeado na biblioteca do host e do jogo RA ativo.
#[allow(clippy::too_many_arguments)]
pub(crate) fn create_body_for(
    core_id: &str,
    core_version: &str,
    rom: &Rom,
    game_id: Option<String>,
    resolved_title: Option<String>,
    ra_game_id: Option<u32>,
    rom_offer: bool,
    party_id: Option<String>,
) -> CreateBody {
    let game_title = resolved_title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| crate::commands::rom_title(rom));
    CreateBody {
        game_id,
        ra_game_id: ra_game_id.unwrap_or(0),
        game_title,
        system: rom.system_id.clone(),
        core_id: core_id.to_owned(),
        core_version: core_version.to_owned(),
        content_md5: rom.md5.clone(),
        rom_offer,
        party_id,
    }
}

/// Extensão segura para gravar a ROM temporária do convidado, nunca derivada de
/// nome enviado pelo outro jogador.
pub(crate) fn ephemeral_rom_ext(system: &str, bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"NES\x1a") {
        return "nes";
    }
    if bytes.starts_with(b"LNX\x00") {
        return "lnx";
    }
    match system.trim().to_ascii_lowercase().as_str() {
        "nes" => "nes",
        "snes" => "sfc",
        "megadrive" | "genesis" | "md" => "md",
        "mastersystem" | "sms" => "sms",
        "gamegear" | "gg" => "gg",
        "sg1000" => "sg",
        "atari2600" => "a26",
        "pcengine" | "pce" => "pce",
        "supergrafx" => "sgx",
        "gb" => "gb",
        "gbc" => "gbc",
        "gba" => "gba",
        "lynx" => "lnx",
        "wonderswan" => "wsc",
        "ngp" => "ngc",
        "supervision" => "sv",
        "megaduck" => "duck",
        "arduboy" => {
            if bytes.starts_with(b":") {
                "hex"
            } else {
                "arduboy"
            }
        }
        "gametank" => "gtr",
        "uzebox" => "uze",
        _ => "bin",
    }
}

/// Grava `bytes` em uma pasta temporária exclusiva da sessão e devolve o guard
/// [`EphemeralRomDir`] junto com o caminho do arquivo.
pub(crate) fn write_ephemeral_rom_file(
    base_temp: &Path,
    session_id: &str,
    system: &str,
    bytes: &[u8],
) -> Result<(EphemeralRomDir, PathBuf), String> {
    if bytes.is_empty() || (bytes.len() as u64) > netplay::MAX_ROM_OFFER_BYTES {
        return Err("rom_too_large".into());
    }
    let safe_sid: String = session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(48)
        .collect();
    let nonce = EPHEMERAL_NONCE.fetch_add(1, Ordering::Relaxed);
    let folder = format!(
        "reemu-netplay-rom-{}-{nonce}-{}",
        std::process::id(),
        if safe_sid.is_empty() {
            "sessao"
        } else {
            &safe_sid
        }
    );
    let dir_path = base_temp.join(folder);
    std::fs::create_dir_all(&dir_path).map_err(|_| "prepare_failed".to_owned())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir_path, std::fs::Permissions::from_mode(0o700));
    }
    let guard = EphemeralRomDir(dir_path.clone());
    let file_path = dir_path.join(format!("rom.{}", ephemeral_rom_ext(system, bytes)));
    std::fs::write(&file_path, bytes).map_err(|_| "prepare_failed".to_owned())?;
    Ok((guard, file_path))
}

/// Valida que a ROM do host existe, é um cartucho/arquivo único transferível e
/// cabe em [`netplay::MAX_ROM_OFFER_BYTES`] (descomprimida, caso esteja em
/// `.zip` ou `.7z`). Romsets de arcade (que exigem o nome do driver e sets-pai
/// ou BIOS de placa) e planilhas multi-arquivo (`.cue`, `.m3u`, `.ccd`, `.gdi`)
/// não podem ser servidos como arquivo temporário único (`rom.ext`).
pub(crate) fn offered_rom_size_ok(path: &Path, system_id: &str) -> Result<(), String> {
    if !path.is_file() {
        return Err("rom_missing".into());
    }
    let sys = system_id.trim().to_ascii_lowercase();
    if matches!(sys.as_str(), "arcade" | "naomi" | "atomiswave") {
        return Err("rom_too_large".into());
    }
    let ext_lower = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if matches!(ext_lower.as_str(), "cue" | "m3u" | "ccd" | "gdi") {
        return Err("rom_too_large".into());
    }
    let is_archive = !ext_lower.is_empty() && library_scan::is_supported_archive(&ext_lower);
    if is_archive {
        let Some(arch) = library_scan::peek_archive(path, Some(system_id)) else {
            return Err("rom_too_large".into());
        };
        let cap = (netplay::MAX_ROM_OFFER_BYTES as usize).saturating_add(1);
        let bytes = library_scan::read_archive_entry_capped(path, &arch.entry, cap)
            .map_err(|_| "rom_missing".to_owned())?;
        if bytes.is_empty() {
            return Err("rom_missing".into());
        }
        if (bytes.len() as u64) > netplay::MAX_ROM_OFFER_BYTES {
            return Err("rom_too_large".into());
        }
        return Ok(());
    }
    let len = std::fs::metadata(path)
        .map_err(|_| "rom_missing".to_owned())?
        .len();
    if len == 0 {
        return Err("rom_missing".into());
    }
    if len > netplay::MAX_ROM_OFFER_BYTES {
        return Err("rom_too_large".into());
    }
    Ok(())
}

/// Valida que há um core aberto e que ele consta em [`core_catalog::netplay::NETPLAY_VERIFIED`].
pub(crate) fn verify_core(core_id: Option<&str>) -> Result<&'static NetplayVerified, String> {
    let id = core_id.ok_or_else(|| "no_game".to_owned())?;
    netplay_verified(id).ok_or_else(|| "unverified_core".to_owned())
}

async fn abort_host_setup(app: &AppHandle, session_id: &str, was_hardcore: bool) {
    let app_state = app.state::<AppState>();
    let _ = crate::netplay_dev::blocking(&app_state.session, |s| s.netplay_stop()).await;
    if was_hardcore {
        let _ = crate::ra::rearm_achievements(app, true);
    }
    let sig = Arc::clone(&app.state::<NetplayState>().signaling);
    let sid = session_id.to_owned();
    tauri::async_runtime::spawn(async move {
        let _ = sig.end(&sid, "host_left").await;
    });
}

#[tauri::command]
pub async fn netplay_invite(
    app: AppHandle,
    alva_id: String,
    rom_id: String,
    rom_offer: Option<bool>,
    party_id: Option<String>,
) -> Result<NetplayStatusDto, String> {
    let np = app.state::<NetplayState>();
    let _op = np.op_lock.lock().await;

    let app_state = app.state::<AppState>();
    let core_id = app_state.session.loaded_core();
    let verified = verify_core(core_id.as_deref())?;
    let core_id = verified.core_id;

    {
        let m = np.lock_match();
        if !matches!(m.phase, NetplayPhase::Idle | NetplayPhase::Ended) {
            return Err("invalid_state".into());
        }
    }

    let pool = app_state
        .db
        .clone()
        .ok_or_else(|| "rom_missing".to_owned())?;
    let rom = db::RomsRepo::new(pool.clone())
        .get(&rom_id)
        .await
        .map_err(|_| "failed".to_owned())?
        .ok_or_else(|| "rom_missing".to_owned())?;
    if !is_netplay_system_supported(core_id, &rom.system_id) {
        return Err("unverified_core".into());
    }
    let (mapped_game_id, mapped_title, _) =
        crate::gamelog::resolve_rom_mapping(&pool, &rom_id).await;

    let core_version = installed_core_version(&app, core_id).unwrap_or_default();
    let ra_game_id = app.state::<crate::ra::RaState>().active_game_id();
    let prefs = app.state::<SystemState>().prefs();
    let offer = rom_offer.unwrap_or(prefs.netplay_rom_offer_default);
    if offer {
        let rom_path = PathBuf::from(&rom.file_path);
        let rom_sys = rom.system_id.clone();
        tokio::task::spawn_blocking(move || offered_rom_size_ok(&rom_path, &rom_sys))
            .await
            .map_err(|_| "failed".to_owned())??;
    }
    let requested_delay = {
        let m = np.lock_match();
        if m.input_delay <= 4 && m.input_delay != 0 {
            m.input_delay
        } else {
            prefs.netplay_input_delay.min(4)
        }
    };

    let body = create_body_for(
        core_id,
        &core_version,
        &rom,
        mapped_game_id,
        mapped_title,
        ra_game_id,
        offer,
        party_id.clone(),
    );
    let created = np.signaling.create(&body).await?;

    let was_hardcore = crate::ra::rearm_achievements(&app, false);
    let stun =
        crate::netplay_dev::stun_servers(std::env::var("REEMU_NETPLAY_STUN").ok().as_deref());
    let args = NetplayPrepareArgs {
        session_id: created.session_id.clone(),
        role: Role::Host,
        system: rom.system_id.clone(),
        buttons: verified.buttons,
        forced_options: verified
            .forced_options
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        stun_servers: stun,
        relay: created.relay.clone(),
        rom_offer: offer,
        relay_only: prefs.netplay_relay_only,
    };

    let (fingerprint, candidates) =
        match crate::netplay_dev::blocking(&app_state.session, move |s| s.netplay_prepare(args))
            .await
        {
            Ok(pair) => pair,
            Err(_) => {
                abort_host_setup(&app, &created.session_id, was_hardcore).await;
                return Err("prepare_failed".into());
            }
        };

    if let Err(e) = np
        .signaling
        .publish(&created.session_id, &fingerprint, &candidates)
        .await
    {
        abort_host_setup(&app, &created.session_id, was_hardcore).await;
        return Err(e);
    }

    if let Err(e) = np.signaling.invite(&created.session_id, &alva_id).await {
        abort_host_setup(&app, &created.session_id, was_hardcore).await;
        return Err(e);
    }

    let (status, generation) = {
        let mut m = np.lock_match();
        let next_gen = m.generation.wrapping_add(1);
        *m = Match {
            phase: NetplayPhase::Hosting,
            generation: next_gen,
            session_id: Some(created.session_id),
            role: Some(Role::Host),
            peer: Some(Peer {
                alva_id: alva_id.clone(),
                username: alva_id,
                avatar_url: None,
                fingerprint: None,
                candidates: Vec::new(),
            }),
            relay: created.relay,
            expires_at: Some(created.expires_at),
            game_id_known: Some(created.game_id_known),
            input_delay: requested_delay,
            was_hardcore,
            party_id,
            ..Match::default()
        };
        (m.status(), next_gen)
    };
    *np.lock_invite() = None;

    if was_hardcore {
        let _ = app.emit(EVENT_TOAST, toast_wire(&ToastKind::Softcore));
    }
    let _ = app.emit(EVENT_STATUS, &status);
    spawn_expiry_timer(app.clone(), generation, HOST_INVITE_TTL);
    Ok(status)
}

#[tauri::command]
pub async fn netplay_cancel(app: AppHandle) -> Result<(), String> {
    let np = app.state::<NetplayState>();
    let _op = np.op_lock.lock().await;

    let cancelled = {
        let mut m = np.lock_match();
        if m.phase != NetplayPhase::Hosting {
            return Ok(());
        }
        let sid = (!m.posted_end).then(|| m.session_id.clone()).flatten();
        let was_hardcore = m.was_hardcore;
        *m = Match {
            generation: m.generation.wrapping_add(1),
            ..Match::default()
        };
        (sid, was_hardcore, m.status())
    };

    let (sid, was_hardcore, status) = cancelled;
    let _ =
        crate::netplay_dev::blocking(&app.state::<AppState>().session, |s| s.netplay_stop()).await;
    if was_hardcore {
        let _ = crate::ra::rearm_achievements(&app, true);
        let _ = app.emit(EVENT_TOAST, toast_wire(&ToastKind::HardcoreBack));
    }
    if let Some(session_id) = sid {
        let _ = np.signaling.end(&session_id, "host_left").await;
    }
    let _ = app.emit(EVENT_STATUS, status);
    Ok(())
}

fn check_auto_installable_netplay_core(core_id: &str) -> Result<(), &'static str> {
    if netplay_verified(core_id).is_none() {
        return Err("unverified_core");
    }
    if core_catalog::find(core_id).is_none() {
        return Err("core_missing");
    }
    Ok(())
}

#[tauri::command]
pub async fn netplay_accept(
    app: AppHandle,
    session_id: String,
) -> Result<NetplayStatusDto, String> {
    let np = app.state::<NetplayState>();
    let op = np.op_lock.lock().await;

    let inv = np.lock_invite().clone();
    let (relay, invite_meta) = {
        let mut m = np.lock_match();
        if m.phase != NetplayPhase::Invited {
            if m.end_reason.as_deref() == Some("expired") {
                return Err("expired".into());
            }
            return Err("invalid_state".into());
        }
        if m.session_id.as_deref() != Some(session_id.as_str()) {
            return Err("invalid_state".into());
        }
        if is_expired_rfc3339(m.expires_at.as_deref()) {
            *m = Match {
                generation: m.generation.wrapping_add(1),
                end_reason: Some("expired".into()),
                ..Match::default()
            };
            let st = m.status();
            drop(m);
            *np.lock_invite() = None;
            let _ = app.emit(EVENT_STATUS, st);
            return Err("expired".into());
        }
        (m.relay.clone(), m.invite_game.clone())
    };

    let inv = inv.ok_or_else(|| "invalid_state".to_owned())?;
    if inv.session_id != session_id {
        return Err("invalid_state".into());
    }
    let receive_offered_rom = !inv.has_content && inv.rom_offer;
    if !inv.has_content && !inv.rom_offer {
        return Err("rom_missing".into());
    }
    let app_state = app.state::<AppState>();
    if !emu_session::installed_core_ids(&app_state.cores_dir)
        .iter()
        .any(|id| id == &inv.core_id)
    {
        check_auto_installable_netplay_core(&inv.core_id).map_err(str::to_owned)?;
        crate::commands::install_core_by_id(&app_state, &inv.core_id)
            .await
            .map_err(|e| {
                log::warn!("netplay: falha ao instalar core {}: {e}", inv.core_id);
                "core_install_failed".to_owned()
            })?;
    }

    let verified = if receive_offered_rom {
        netplay_verified(&inv.core_id).ok_or_else(|| "unverified_core".to_owned())?
    } else {
        let loaded_core = app_state.session.loaded_core();
        verify_core(loaded_core.as_deref())?
    };
    let prefs = app.state::<SystemState>().prefs();

    if receive_offered_rom {
        // Garante que não haja jogo anterior aberto antes de subir o filho pré-jogo.
        if !matches!(app_state.session.state(), emu_session::SessionState::Idle) {
            let _ = crate::commands::unload_game(app.clone()).await;
        }
        np.clear_ephemeral();
    }

    {
        let mut m = np.lock_match();
        if m.phase != NetplayPhase::Invited || m.session_id.as_deref() != Some(session_id.as_str())
        {
            if m.end_reason.as_deref() == Some("expired") {
                return Err("expired".into());
            }
            return Err("invalid_state".into());
        }
        if is_expired_rfc3339(m.expires_at.as_deref()) {
            *m = Match {
                generation: m.generation.wrapping_add(1),
                end_reason: Some("expired".into()),
                ..Match::default()
            };
            let st = m.status();
            drop(m);
            *np.lock_invite() = None;
            let _ = app.emit(EVENT_STATUS, st);
            return Err("expired".into());
        }
        m.phase = NetplayPhase::Accepting;
        m.input_delay = prefs.netplay_input_delay.min(4);
        let st = m.status();
        drop(m);
        let _ = app.emit(EVENT_STATUS, st);
    }

    let was_hardcore = crate::ra::rearm_achievements(&app, false);
    let stun =
        crate::netplay_dev::stun_servers(std::env::var("REEMU_NETPLAY_STUN").ok().as_deref());
    let args = NetplayPrepareArgs {
        session_id: session_id.clone(),
        role: Role::Guest,
        system: inv.system.clone(),
        buttons: verified.buttons,
        forced_options: verified
            .forced_options
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        stun_servers: stun,
        relay,
        rom_offer: receive_offered_rom,
        relay_only: prefs.netplay_relay_only,
    };

    let reset_on_error = |app: &AppHandle, was_hardcore: bool| {
        if was_hardcore {
            let _ = crate::ra::rearm_achievements(app, true);
        }
        let np = app.state::<NetplayState>();
        np.clear_ephemeral();
        np.abort_rom_waiter("prepare_failed");
        let st = {
            let mut m = np.lock_match();
            *m = Match {
                generation: m.generation.wrapping_add(1),
                ..Match::default()
            };
            m.status()
        };
        *np.lock_invite() = None;
        let _ = app.emit(EVENT_STATUS, st);
    };

    let (fingerprint, candidates) =
        match crate::netplay_dev::blocking(&app_state.session, move |s| s.netplay_prepare(args))
            .await
        {
            Ok(pair) => pair,
            Err(_) => {
                let _ =
                    crate::netplay_dev::blocking(&app_state.session, |s| s.netplay_stop()).await;
                reset_on_error(&app, was_hardcore);
                return Err("prepare_failed".into());
            }
        };

    let accepted = match np
        .signaling
        .accept(&session_id, &fingerprint, &candidates, inv.has_content)
        .await
    {
        Ok(acc) => acc,
        Err(e) => {
            let _ = crate::netplay_dev::blocking(&app_state.session, |s| s.netplay_stop()).await;
            reset_on_error(&app, was_hardcore);
            return Err(e);
        }
    };

    let rom_rx = if receive_offered_rom {
        let (tx, rx) = tokio::sync::oneshot::channel();
        np.set_rom_waiter(session_id.clone(), tx);
        Some(rx)
    } else {
        None
    };

    let host_fp = accepted.host_fingerprint.clone();
    let host_cands = accepted.host_candidates.clone();

    let status = {
        let mut m = np.lock_match();
        m.phase = NetplayPhase::Connecting;
        m.was_hardcore = was_hardcore;
        if accepted.relay.is_some() {
            m.relay = accepted.relay;
        }
        m.peer = Some(Peer {
            alva_id: accepted.host.alva_id,
            username: accepted.host.username,
            avatar_url: accepted.host.avatar_url,
            fingerprint: Some(accepted.host_fingerprint),
            candidates: accepted.host_candidates,
        });
        m.status()
    };
    *np.lock_invite() = None;
    let _ = app.emit(EVENT_STATUS, &status);

    if crate::netplay_dev::blocking(&app_state.session, move |s| {
        s.netplay_peer(host_fp, host_cands)
    })
    .await
    .is_err()
    {
        let _ = crate::netplay_dev::blocking(&app_state.session, |s| s.netplay_stop()).await;
        reset_on_error(&app, was_hardcore);
        let sig = Arc::clone(&np.signaling);
        let sid = session_id.clone();
        tauri::async_runtime::spawn(async move {
            let _ = sig.end(&sid, "guest_left").await;
        });
        return Err("prepare_failed".into());
    }

    if let Some(rx) = rom_rx {
        // Libera `op_lock` durante o download para permitir cancelamento imediato
        // (`netplay_leave`) enquanto os bytes chegam pelo canal QUIC/TURN.
        drop(op);
        let downloaded = match tokio::time::timeout(ROM_DOWNLOAD_TIMEOUT, rx).await {
            Ok(Ok(PendingRomDownload::Ready { options, rom_bytes })) => (options, rom_bytes),
            Ok(Ok(PendingRomDownload::Aborted(reason))) => {
                let _ =
                    crate::netplay_dev::blocking(&app_state.session, |s| s.netplay_stop()).await;
                reset_on_error(&app, was_hardcore);
                return Err(reason);
            }
            _ => {
                let _ =
                    crate::netplay_dev::blocking(&app_state.session, |s| s.netplay_stop()).await;
                reset_on_error(&app, was_hardcore);
                let sig = Arc::clone(&np.signaling);
                let sid = session_id.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = sig.end(&sid, "disconnected").await;
                });
                return Err("prepare_failed".into());
            }
        };

        let _op_resume = np.op_lock.lock().await;
        {
            let m = np.lock_match();
            if m.session_id.as_deref() != Some(session_id.as_str())
                || !matches!(m.phase, NetplayPhase::Accepting | NetplayPhase::Connecting)
            {
                return Err("invalid_state".into());
            }
        }

        let (host_options, rom_bytes) = downloaded;
        let sys_for_file = inv.system.clone();
        let sid_for_file = session_id.clone();
        let (dir_guard, rom_path) = tokio::task::spawn_blocking(move || {
            write_ephemeral_rom_file(
                &std::env::temp_dir(),
                &sid_for_file,
                &sys_for_file,
                &rom_bytes,
            )
        })
        .await
        .map_err(|_| "prepare_failed".to_owned())??;

        let rom_path_str = rom_path
            .to_str()
            .ok_or_else(|| "prepare_failed".to_owned())?
            .to_owned();
        np.set_ephemeral(dir_guard);

        let meta = crate::commands::EphemeralNetplayGameMeta {
            game_id: invite_meta.as_ref().and_then(|g| g.game_id.clone()),
            ra_game_id: invite_meta.as_ref().map_or(0, |g| g.ra_game_id),
            game_title: invite_meta
                .as_ref()
                .map_or_else(|| inv.game_title.clone(), |g| g.game_title.clone()),
            system_id: inv.system.clone(),
        };

        if crate::commands::load_ephemeral_netplay_game(
            &app,
            &inv.core_id,
            &rom_path_str,
            &host_options,
            meta,
        )
        .await
        .is_err()
        {
            let _ = crate::commands::unload_game(app.clone()).await;
            reset_on_error(&app, was_hardcore);
            let sig = Arc::clone(&np.signaling);
            let sid = session_id.clone();
            tauri::async_runtime::spawn(async move {
                let _ = sig.end(&sid, "error").await;
            });
            return Err("prepare_failed".into());
        }

        if crate::netplay_dev::blocking(&app_state.session, |s| s.netplay_attach_loaded())
            .await
            .is_err()
        {
            let _ = crate::commands::unload_game(app.clone()).await;
            reset_on_error(&app, was_hardcore);
            let sig = Arc::clone(&np.signaling);
            let sid = session_id.clone();
            tauri::async_runtime::spawn(async move {
                let _ = sig.end(&sid, "error").await;
            });
            return Err("prepare_failed".into());
        }

        if was_hardcore {
            let _ = app.emit(EVENT_TOAST, toast_wire(&ToastKind::Softcore));
        }
        let latest = np.lock_match().status();
        let _ = app.emit(EVENT_STATUS, &latest);
        return Ok(latest);
    }

    if was_hardcore {
        let _ = app.emit(EVENT_TOAST, toast_wire(&ToastKind::Softcore));
    }
    Ok(status)
}

#[tauri::command]
pub async fn netplay_decline(app: AppHandle, session_id: String) -> Result<(), String> {
    let np = app.state::<NetplayState>();
    let _op = np.op_lock.lock().await;

    let status = {
        let mut m = np.lock_match();
        if m.phase == NetplayPhase::Invited && m.session_id.as_deref() == Some(session_id.as_str())
        {
            *m = Match {
                generation: m.generation.wrapping_add(1),
                ..Match::default()
            };
            Some(m.status())
        } else {
            None
        }
    };
    if status.is_some() {
        *np.lock_invite() = None;
    }
    if let Some(st) = status {
        let _ = app.emit(EVENT_STATUS, st);
    }
    match np.signaling.decline(&session_id).await {
        Ok(()) => Ok(()),
        Err(e) if e == "expired" || e == "netplay_not_found" => Ok(()),
        Err(e) => Err(e),
    }
}

#[tauri::command]
pub async fn netplay_leave(app: AppHandle) -> Result<(), String> {
    let np = app.state::<NetplayState>();
    let _op = np.op_lock.lock().await;

    let app_state = app.state::<AppState>();
    let child_connected = app_state.session.netplay_active();
    np.abort_rom_waiter("guest_left");
    let _ = crate::netplay_dev::blocking(&app_state.session, |s| s.netplay_stop()).await;

    if !child_connected {
        let cleanup = {
            let mut m = np.lock_match();
            if matches!(
                m.phase,
                NetplayPhase::Hosting
                    | NetplayPhase::Accepting
                    | NetplayPhase::Connecting
                    | NetplayPhase::Running
            ) {
                let reason = match m.role.unwrap_or(Role::Host) {
                    Role::Host => "host_left",
                    Role::Guest => "guest_left",
                };
                let sid = (!m.posted_end).then(|| m.session_id.clone()).flatten();
                let was_hardcore = m.was_hardcore;
                *m = Match {
                    generation: m.generation.wrapping_add(1),
                    ..Match::default()
                };
                Some((sid, reason, was_hardcore, m.status()))
            } else {
                None
            }
        };
        *np.lock_invite() = None;
        if let Some((sid, reason, was_hardcore, status)) = cleanup {
            if was_hardcore {
                let _ = crate::ra::rearm_achievements(&app, true);
                let _ = app.emit(EVENT_TOAST, toast_wire(&ToastKind::HardcoreBack));
            }
            if let Some(session_id) = sid {
                let sig = Arc::clone(&np.signaling);
                tauri::async_runtime::spawn(async move {
                    let _ = sig.end(&session_id, reason).await;
                });
            }
            let _ = app.emit(EVENT_STATUS, status);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn netplay_set_input_delay(app: AppHandle, frames: u8) -> Result<(), String> {
    if frames > 4 {
        return Err("invalid_request".into());
    }
    let np = app.state::<NetplayState>();
    let (running, status) = {
        let mut m = np.lock_match();
        m.input_delay = frames;
        let running = m.phase == NetplayPhase::Running;
        (running, m.status())
    };
    if running {
        crate::netplay_dev::blocking(&app.state::<AppState>().session, move |s| {
            s.netplay_set_input_delay(frames)
        })
        .await
        .map_err(|_| "failed".to_owned())?;
        let _ = app.emit(EVENT_STATUS, status);
    }
    Ok(())
}

#[tauri::command]
pub async fn netplay_swap_sides(app: AppHandle) -> Result<(), String> {
    let running = app.state::<NetplayState>().lock_match().phase == NetplayPhase::Running;
    if !running {
        return Err("not_running".into());
    }
    crate::netplay_dev::blocking(&app.state::<AppState>().session, |s| s.netplay_swap_sides())
        .await
        .map_err(|_| "failed".to_owned())
}

#[tauri::command]
pub fn netplay_state(app: AppHandle) -> NetplayStatusDto {
    app.state::<NetplayState>().lock_match().status()
}

fn verified_dto(v: &NetplayVerified, rom: Option<&Rom>) -> NetplayVerifiedDto {
    let single_port =
        core_is_single_port(v.core_id) || rom.is_some_and(|r| is_single_port_system(&r.system_id));
    let has_rtc = rom.is_some_and(|r| {
        library_scan::cartridge_has_rtc(std::path::Path::new(&r.file_path), &r.system_id)
    });
    NetplayVerifiedDto {
        core_id: v.core_id.to_owned(),
        library_version: v.library_version.to_owned(),
        tested_on: v.tested_on.to_owned(),
        notes: v.notes.to_owned(),
        single_port,
        has_rtc,
    }
}

#[tauri::command]
pub async fn netplay_core_verified(
    app: AppHandle,
    core_id: String,
    rom_id: Option<String>,
) -> Option<NetplayVerifiedDto> {
    let v = netplay_verified(&core_id)?;
    let rom = match (
        rom_id.as_deref().filter(|s| !s.is_empty()),
        app.state::<AppState>().db.clone(),
    ) {
        (Some(id), Some(pool)) => db::RomsRepo::new(pool).get(id).await.ok().flatten(),
        _ => None,
    };
    if let Some(r) = rom.as_ref() {
        if !is_netplay_system_supported(&core_id, &r.system_id) {
            return None;
        }
    }
    tokio::task::spawn_blocking(move || verified_dto(v, rom.as_ref()))
        .await
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_catalog::netplay::NETPLAY_VERIFIED;

    fn sample_rom() -> Rom {
        Rom {
            id: "rom-1".into(),
            file_path: "/jogos/super_metroid.sfc".into(),
            crc32: "12345678".into(),
            md5: "0123456789abcdef0123456789abcdef".into(),
            system_id: "snes".into(),
            added_at: 1_700_000_000,
            user_title: Some("Super Metroid".into()),
            ..Rom::default()
        }
    }

    fn rom_without_md5() -> Rom {
        Rom {
            md5: String::new(),
            user_title: None,
            ..sample_rom()
        }
    }

    #[test]
    fn verify_core_rejects_missing_and_unverified() {
        assert_eq!(verify_core(None).err(), Some("no_game".into()));
        assert_eq!(
            verify_core(Some("core_que_nao_existe")).err(),
            Some("unverified_core".into())
        );
        assert!(verify_core(Some(NETPLAY_VERIFIED.first().unwrap().core_id)).is_ok());
    }

    #[test]
    fn create_body_takes_md5_title_and_system_from_the_rom() {
        let rom = sample_rom();
        let b = create_body_for(
            "snes9x_libretro",
            "1.63",
            &rom,
            Some("020b5499-ccb5-48d6-b5c7-eb7fff60c502".into()),
            Some("Super Mario Kart".into()),
            Some(232),
            true,
            Some("p1".into()),
        );
        assert_eq!(b.party_id.as_deref(), Some("p1"));
        assert_eq!(
            (
                b.game_id.as_deref(),
                b.ra_game_id,
                b.system.as_str(),
                b.content_md5.as_str(),
                b.core_version.as_str(),
                b.game_title.as_str(),
                b.rom_offer,
            ),
            (
                Some("020b5499-ccb5-48d6-b5c7-eb7fff60c502"),
                232,
                "snes",
                "0123456789abcdef0123456789abcdef",
                "1.63",
                "Super Mario Kart",
                true,
            )
        );
        let b2 = create_body_for(
            "snes9x_libretro",
            "1.63",
            &rom_without_md5(),
            None,
            None,
            None,
            false,
            None,
        );
        assert_eq!(b2.game_id, None);
        assert_eq!(b2.content_md5, "");
        assert_eq!(b2.ra_game_id, 0);
        assert_eq!(b2.game_title, "super_metroid");
        assert!(!b2.rom_offer);
    }

    #[test]
    fn ephemeral_rom_file_sanitizes_session_id_and_removes_dir_on_drop() {
        let tmp = tempfile::tempdir().unwrap();
        let nes_bytes = b"NES\x1a\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00ROM";
        let (guard, rom_path) =
            write_ephemeral_rom_file(tmp.path(), "../sessao/42", "snes", nes_bytes).unwrap();
        let dir_path = guard.path().to_path_buf();
        assert!(rom_path.is_file());
        assert_eq!(
            rom_path.extension().and_then(|e| e.to_str()),
            Some("nes"),
            "cabeçalho iNES escolhe .nes"
        );
        assert_eq!(std::fs::read(&rom_path).unwrap(), nes_bytes);
        drop(guard);
        assert!(
            !dir_path.exists(),
            "Drop de EphemeralRomDir deve apagar a pasta temporária"
        );
    }

    #[test]
    fn offered_rom_size_check_accepts_cartridge_and_rejects_empty_or_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("missing.sfc");
        assert_eq!(
            offered_rom_size_ok(&missing, "snes").err(),
            Some("rom_missing".into())
        );

        let empty = tmp.path().join("empty.sfc");
        std::fs::write(&empty, b"").unwrap();
        assert_eq!(
            offered_rom_size_ok(&empty, "snes").err(),
            Some("rom_missing".into())
        );

        let ok_rom = tmp.path().join("ok.sfc");
        std::fs::write(&ok_rom, vec![0xAA; 4096]).unwrap();
        assert!(offered_rom_size_ok(&ok_rom, "snes").is_ok());

        let arcade_zip = tmp.path().join("robby.zip");
        std::fs::write(&arcade_zip, vec![0x50; 1024]).unwrap();
        assert_eq!(
            offered_rom_size_ok(&arcade_zip, "arcade").err(),
            Some("rom_too_large".into())
        );

        let cue_sheet = tmp.path().join("game.cue");
        std::fs::write(&cue_sheet, b"FILE \"game.bin\" BINARY\n").unwrap();
        assert_eq!(
            offered_rom_size_ok(&cue_sheet, "psx").err(),
            Some("rom_too_large".into())
        );

        assert_eq!(ephemeral_rom_ext("pcengine", b"ROM"), "pce");
        assert_eq!(ephemeral_rom_ext("supergrafx", b"ROM"), "sgx");
        assert_eq!(ephemeral_rom_ext("lynx", b"ROM"), "lnx");
        assert_eq!(ephemeral_rom_ext("wonderswan", b"ROM"), "wsc");
        assert_eq!(ephemeral_rom_ext("ngp", b"ROM"), "ngc");
        assert_eq!(ephemeral_rom_ext("supervision", b"ROM"), "sv");
        assert_eq!(ephemeral_rom_ext("arduboy", b":10000000"), "hex");
        assert_eq!(ephemeral_rom_ext("arduboy", b"PK\x03\x04"), "arduboy");
    }

    #[test]
    fn toast_wire_maps_every_kind_to_snake_case() {
        assert_eq!(toast_wire(&ToastKind::Connected), "connected");
        assert_eq!(toast_wire(&ToastKind::PeerPaused), "peer_paused");
        assert_eq!(toast_wire(&ToastKind::PeerResumed), "peer_resumed");
        assert_eq!(toast_wire(&ToastKind::PeerLeft), "peer_left");
        assert_eq!(toast_wire(&ToastKind::Desync), "desync");
        assert_eq!(toast_wire(&ToastKind::Ended("desync".into())), "desync");
        assert_eq!(toast_wire(&ToastKind::Ended("host_left".into())), "ended");
        assert_eq!(toast_wire(&ToastKind::Softcore), "softcore");
        assert_eq!(toast_wire(&ToastKind::HardcoreBack), "hardcore_back");
        assert_eq!(toast_wire(&ToastKind::InviteDeclined), "invite_declined");
        assert_eq!(toast_wire(&ToastKind::InviteExpired), "invite_expired");
    }

    #[test]
    fn delay_until_clamps_and_falls_back_cleanly() {
        assert_eq!(delay_until(None), HOST_INVITE_TTL);
        assert_eq!(delay_until(Some("invalido")), HOST_INVITE_TTL);
        assert_eq!(delay_until(Some("2020-01-01T00:00:00Z")), Duration::ZERO);
    }

    #[test]
    fn verified_dto_marks_single_port_and_cartridge_rtc_only_when_applicable() {
        let snes = netplay_verified("snes9x_libretro").expect("snes9x verificado");
        let dto_snes = verified_dto(snes, Some(&sample_rom()));
        assert!(!dto_snes.single_port);
        assert!(!dto_snes.has_rtc);

        let dir = tempfile::tempdir().unwrap();
        let crystal_path = dir.path().join("crystal.gbc");
        let mut gb_header = vec![0u8; 0x0150];
        gb_header[0x0147] = 0x10;
        std::fs::write(&crystal_path, gb_header).unwrap();
        let crystal = Rom {
            file_path: crystal_path.to_string_lossy().into_owned(),
            system_id: "gbc".into(),
            ..sample_rom()
        };

        let sameboy = netplay_verified("sameboy_libretro").expect("sameboy verificado");
        let dto_crystal = verified_dto(sameboy, Some(&crystal));
        assert!(dto_crystal.single_port);
        assert!(dto_crystal.has_rtc);

        let dto_no_rom = verified_dto(sameboy, None);
        assert!(dto_no_rom.single_port);
        assert!(!dto_no_rom.has_rtc);
    }

    #[test]
    fn auto_installable_netplay_core_accepts_verified_catalog_cores_and_rejects_others() {
        assert_eq!(
            check_auto_installable_netplay_core("snes9x_libretro"),
            Ok(())
        );
        assert_eq!(
            check_auto_installable_netplay_core("snes9x2005_plus_libretro"),
            Ok(())
        );
        assert_eq!(
            check_auto_installable_netplay_core("pcsx2_libretro"),
            Err("unverified_core")
        );
        assert_eq!(
            check_auto_installable_netplay_core("../evil_libretro"),
            Err("unverified_core")
        );
        assert_eq!(
            check_auto_installable_netplay_core(""),
            Err("unverified_core")
        );

        for verified in core_catalog::netplay::NETPLAY_VERIFIED {
            assert_eq!(
                check_auto_installable_netplay_core(verified.core_id),
                Ok(()),
                "core verificado {} deveria constar no catálogo para auto-instalação",
                verified.core_id
            );
        }
    }
}
