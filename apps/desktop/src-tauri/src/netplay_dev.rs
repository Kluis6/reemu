//! Modo de desenvolvimento do netplay: cinco comandos Tauri para dois ReEmus
//! trocarem um código de conexão colado à mão e jogarem uma partida, sem
//! interface nem sinalização (o transporte entre máquinas é o PR 4). Só para
//! quem desenvolve.
//!
//! Os comandos estão sempre registrados, mas recusam tudo, a menos que o app
//! tenha subido com `REEMU_NETPLAY_DEV=1` (lido uma vez em [`init`]). O
//! RetroAchievements em hardcore não é desligado pela partida neste PR: use o
//! modo com o hardcore desligado.
//!
//! # Roteiro com dois apps ReEmu no mesmo PC
//!
//! O filho anuncia só `127.0.0.1` como candidato, então a partida funciona
//! apenas entre dois processos na mesma máquina. Dois PCs NÃO funcionam até o
//! PR 4 (candidatos nas interfaces reais). Subir um segundo app ao lado do
//! `tauri dev` na mesma máquina não foi tentado ao escrever este módulo: o
//! roteiro abaixo continua pendente de execução manual.
//!
//! 1. Nos dois apps, subir com `REEMU_NETPLAY_DEV=1`, abrir o mesmo jogo, do
//!    mesmo core, e ter o hardcore do RetroAchievements desligado.
//! 2. App A (host), no console da janela:
//!    `await __TAURI__.core.invoke('netplay_dev_host', { system: 'snes', buttons: 4095 })`
//!    devolve `reemu-np1:...`. Copiar só o código.
//! 3. App B (convidado):
//!    `await __TAURI__.core.invoke('netplay_dev_join', { code: '<código do A>', system: 'snes', buttons: 4095 })`
//!    devolve o código do convidado.
//! 4. App A: `netplay_dev_join` com o código do B (devolve `null`).
//! 5. Nos dois: `await __TAURI__.core.invoke('netplay_dev_start')`. O motor
//!    segura a partida até o início local dos dois lados.
//! 6. Acompanhar com `__TAURI__.event.listen('netplay-status', e => console.log(e.payload))`
//!    ou `netplay_dev_state` (os últimos 50 eventos, do mais antigo ao mais novo).
//! 7. Para sair, `netplay_dev_leave` em qualquer um dos lados.

use crate::commands::AppState;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use emu_session::{EmuSession, NetplayPrepareArgs, NetplaySink};
use netplay::Role;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, State};

const CODE_PREFIX: &str = "reemu-np1:";
const EVENT_NAME: &str = "netplay-status";
const MAX_EVENTS: usize = 50;
/// Teto do código decodificado: barra lixo que declararia um vetor gigante.
const MAX_CODE_BYTES: usize = 8192;
const DISABLED: &str = "modo de desenvolvimento do netplay desligado (REEMU_NETPLAY_DEV=1)";

/// O que um lado cola no outro: a sessão, a impressão digital do certificado
/// e os endereços onde ele ouve.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct ConnectionCode {
    session_id: String,
    fingerprint: String,
    candidates: Vec<String>,
}

fn encode_code(code: &ConnectionCode) -> Result<String, String> {
    let bytes = bincode::serde::encode_to_vec(code, bincode::config::standard())
        .map_err(|e| format!("não consegui montar o código: {e}"))?;
    Ok(format!("{CODE_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes)))
}

fn decode_code(text: &str) -> Result<ConnectionCode, String> {
    let token = text.split_whitespace().next().unwrap_or("");
    let body = token
        .strip_prefix(CODE_PREFIX)
        .ok_or_else(|| format!("código sem o prefixo {CODE_PREFIX}"))?;
    let bytes = URL_SAFE_NO_PAD
        .decode(body)
        .map_err(|e| format!("código corrompido (base64): {e}"))?;
    if bytes.len() > MAX_CODE_BYTES {
        return Err("código grande demais".into());
    }
    let config = bincode::config::standard().with_limit::<MAX_CODE_BYTES>();
    let (code, used): (ConnectionCode, usize) =
        bincode::serde::decode_from_slice(&bytes, config)
            .map_err(|e| format!("código corrompido (conteúdo): {e}"))?;
    if used != bytes.len() {
        return Err("código com bytes sobrando".into());
    }
    Ok(code)
}

/// Decide os botões da partida. `verified` é a máscara da ficha do core no
/// catálogo (`None` se o core não está na lista). Devolve a máscara a usar e,
/// se houver o que avisar, o aviso. O modo dev nunca bloqueia.
fn resolve_buttons(verified: Option<u16>, requested: u16) -> (u16, Option<String>) {
    match verified {
        Some(mask) if mask == requested => (mask, None),
        Some(mask) => (
            mask,
            Some(format!(
                "aviso: usei a máscara do catálogo ({mask:#06x}), não a pedida ({requested:#06x})"
            )),
        ),
        None => (
            requested,
            Some("aviso: core fora da lista de netplay verificado".into()),
        ),
    }
}

/// Estado do modo dev, gerenciado pelo Tauri.
pub struct NetplayDevState {
    enabled: bool,
    events: Mutex<VecDeque<String>>,
    /// Papel escolhido por host/join e a sessão em andamento.
    role: Mutex<Option<(Role, String)>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl NetplayDevState {
    fn new(enabled: bool) -> Self {
        Self {
            enabled,
            events: Mutex::new(VecDeque::new()),
            role: Mutex::new(None),
        }
    }

    fn push_event(&self, line: String) {
        let mut q = lock(&self.events);
        q.push_back(line);
        while q.len() > MAX_EVENTS {
            q.pop_front();
        }
    }

    fn ensure_enabled(&self) -> Result<(), String> {
        if self.enabled {
            Ok(())
        } else {
            Err(DISABLED.into())
        }
    }
}

/// Lê a flag uma vez, guarda o estado e, só com a flag ligada, instala o sink
/// dos eventos do netplay na sessão.
pub fn init(app: &AppHandle) {
    let enabled = crate::env_flag("REEMU_NETPLAY_DEV", false);
    app.manage(NetplayDevState::new(enabled));
    if !enabled {
        return;
    }
    let handle = app.clone();
    let sink: NetplaySink = Arc::new(move |ev| {
        let line = format!("{ev:?}");
        handle.state::<NetplayDevState>().push_event(line.clone());
        let _ = handle.emit(EVENT_NAME, line);
    });
    app.state::<AppState>().session.set_netplay_sink(sink);
    log::info!("netplay-dev: modo de desenvolvimento ligado");
}

/// Roda uma chamada bloqueante da sessão fora da thread da interface (o
/// preparo espera até 30 s pelo filho).
async fn blocking<T, F>(session: &Arc<EmuSession>, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&EmuSession) -> Result<T, emu_session::SessionError> + Send + 'static,
{
    let session = Arc::clone(session);
    tauri::async_runtime::spawn_blocking(move || f(&session))
        .await
        .map_err(|e| format!("tarefa interrompida: {e}"))?
        .map_err(|e| e.to_string())
}

/// Prepara o filho e devolve o código para o outro lado, com o aviso dos
/// botões (se houver) numa segunda linha.
async fn prepare(
    session: &Arc<EmuSession>,
    role: Role,
    session_id: String,
    system: String,
    buttons: u16,
) -> Result<String, String> {
    let core_id = session.loaded_core().ok_or("nenhum jogo carregado")?;
    let verified = core_catalog::netplay::netplay_verified(&core_id).map(|v| v.buttons);
    let (mask, warning) = resolve_buttons(verified, buttons);
    let args = NetplayPrepareArgs {
        session_id: session_id.clone(),
        role,
        system,
        buttons: mask,
        stun_servers: Vec::new(),
        relay: None,
        rom_offer: false,
        relay_only: false,
    };
    let (fingerprint, candidates) = blocking(session, move |s| s.netplay_prepare(args)).await?;
    let code = encode_code(&ConnectionCode {
        session_id,
        fingerprint,
        candidates,
    })?;
    Ok(match warning {
        Some(w) => format!("{code}\n{w}"),
        None => code,
    })
}

/// Host: prepara e devolve o código de conexão para colar no outro lado.
#[tauri::command]
pub async fn netplay_dev_host(
    state: State<'_, AppState>,
    dev: State<'_, NetplayDevState>,
    system: String,
    buttons: u16,
) -> Result<String, String> {
    dev.ensure_enabled()?;
    if lock(&dev.role).is_some() {
        return Err("já há uma partida preparada: chame netplay_dev_leave antes".into());
    }
    let session_id = uuid::Uuid::new_v4().to_string();
    let out = prepare(
        &state.session,
        Role::Host,
        session_id.clone(),
        system,
        buttons,
    )
    .await?;
    *lock(&dev.role) = Some((Role::Host, session_id));
    log::info!("netplay-dev: host preparado");
    Ok(out)
}

/// Qualquer lado: cola o código do outro. No convidado também prepara (papel
/// `Guest`) e devolve o próprio código; no host só liga o convidado e devolve
/// `None`.
#[tauri::command]
pub async fn netplay_dev_join(
    state: State<'_, AppState>,
    dev: State<'_, NetplayDevState>,
    code: String,
    system: String,
    buttons: u16,
) -> Result<Option<String>, String> {
    dev.ensure_enabled()?;
    let theirs = decode_code(&code)?;
    let current = lock(&dev.role).clone();
    match current {
        None => {
            let out = prepare(
                &state.session,
                Role::Guest,
                theirs.session_id.clone(),
                system,
                buttons,
            )
            .await?;
            *lock(&dev.role) = Some((Role::Guest, theirs.session_id.clone()));
            blocking(&state.session, move |s| {
                s.netplay_peer(theirs.fingerprint, theirs.candidates)
            })
            .await?;
            log::info!("netplay-dev: convidado preparado e ligado ao host");
            Ok(Some(out))
        }
        Some((Role::Host, id)) => {
            if id != theirs.session_id {
                return Err("o código do convidado é de outra sessão".into());
            }
            blocking(&state.session, move |s| {
                s.netplay_peer(theirs.fingerprint, theirs.candidates)
            })
            .await?;
            log::info!("netplay-dev: host ligado ao convidado");
            Ok(None)
        }
        Some((Role::Guest, _)) => Err(
            "este lado já colou o código do host: chame netplay_dev_start (ou netplay_dev_leave)"
                .into(),
        ),
    }
}

/// Começa a partida; os dois lados chamam (host na porta 0, convidado na 1).
#[tauri::command]
pub async fn netplay_dev_start(
    state: State<'_, AppState>,
    dev: State<'_, NetplayDevState>,
) -> Result<(), String> {
    dev.ensure_enabled()?;
    let role = lock(&dev.role).as_ref().map(|(r, _)| *r);
    let port = match role {
        Some(Role::Host) => 0,
        Some(Role::Guest) => 1,
        None => return Err("nada preparado: chame netplay_dev_host ou netplay_dev_join".into()),
    };
    blocking(&state.session, move |s| s.netplay_start(None, port)).await?;
    log::info!("netplay-dev: início pedido");
    Ok(())
}

/// Os últimos 50 eventos do netplay, do mais antigo ao mais novo.
#[tauri::command]
pub fn netplay_dev_state(dev: State<'_, NetplayDevState>) -> Result<Vec<String>, String> {
    dev.ensure_enabled()?;
    Ok(lock(&dev.events).iter().cloned().collect())
}

/// Sai da partida e esquece o papel; o histórico de eventos fica.
#[tauri::command]
pub async fn netplay_dev_leave(
    state: State<'_, AppState>,
    dev: State<'_, NetplayDevState>,
) -> Result<(), String> {
    dev.ensure_enabled()?;
    // O papel sai antes: um filho morto não deixa o modo dev preso a ele.
    *lock(&dev.role) = None;
    blocking(&state.session, |s| s.netplay_stop()).await?;
    log::info!("netplay-dev: partida encerrada");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ConnectionCode {
        ConnectionCode {
            session_id: "abc-123".into(),
            fingerprint: "ff00ee".into(),
            candidates: vec!["192.168.0.10:5000".into(), "[fe80::1]:5001".into()],
        }
    }

    #[test]
    fn code_round_trips() {
        let text = encode_code(&sample()).unwrap();
        assert!(text.starts_with(CODE_PREFIX));
        assert!(!text.contains('='));
        assert_eq!(decode_code(&text).unwrap(), sample());
    }

    #[test]
    fn code_survives_a_trailing_warning_line() {
        let text = format!("{}\naviso: algo", encode_code(&sample()).unwrap());
        assert_eq!(decode_code(&text).unwrap(), sample());
    }

    #[test]
    fn wrong_prefix_is_an_error() {
        let text = encode_code(&sample()).unwrap().replace("np1", "np2");
        assert!(decode_code(&text).is_err());
        assert!(decode_code("").is_err());
    }

    #[test]
    fn garbage_base64_is_an_error() {
        assert!(decode_code("reemu-np1:@@@ não é base64").is_err());
    }

    #[test]
    fn truncated_bincode_is_an_error() {
        let text = encode_code(&sample()).unwrap();
        let body = text.strip_prefix(CODE_PREFIX).unwrap();
        let bytes = URL_SAFE_NO_PAD.decode(body).unwrap();
        let cut = format!(
            "{CODE_PREFIX}{}",
            URL_SAFE_NO_PAD.encode(&bytes[..bytes.len() / 2])
        );
        assert!(decode_code(&cut).is_err());
    }

    #[test]
    fn huge_declared_length_is_an_error_not_an_allocation() {
        // 0xfd e u64::MAX em little-endian: o marcador de varint u64 do
        // bincode no formato padrão, declarando um comprimento gigante
        let mut bytes = vec![0xfd];
        bytes.extend_from_slice(&u64::MAX.to_le_bytes());
        let text = format!("{CODE_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes));
        assert!(decode_code(&text).is_err());
    }

    #[test]
    fn listed_core_uses_the_catalogue_mask() {
        assert_eq!(resolve_buttons(Some(0x0dfd), 0x0dfd), (0x0dfd, None));
        let (mask, warning) = resolve_buttons(Some(0x0dfd), 0x0fff);
        assert_eq!(mask, 0x0dfd);
        assert!(warning.unwrap().contains("catálogo"));
    }

    #[test]
    fn unlisted_core_uses_the_callers_mask_and_warns() {
        let (mask, warning) = resolve_buttons(None, 0x0fff);
        assert_eq!(mask, 0x0fff);
        assert!(warning.unwrap().contains("fora da lista"));
    }

    #[test]
    fn event_queue_keeps_the_last_fifty() {
        let dev = NetplayDevState::new(true);
        for i in 0..60 {
            dev.push_event(format!("e{i}"));
        }
        let q = lock(&dev.events);
        assert_eq!(q.len(), MAX_EVENTS);
        assert_eq!(q.front().map(String::as_str), Some("e10"));
        assert_eq!(q.back().map(String::as_str), Some("e59"));
    }

    #[test]
    fn disabled_state_refuses() {
        let err = NetplayDevState::new(false).ensure_enabled().unwrap_err();
        assert!(err.contains("REEMU_NETPLAY_DEV=1"));
    }
}
