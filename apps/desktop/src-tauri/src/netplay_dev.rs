//! Modo de desenvolvimento do netplay: cinco comandos Tauri para dois ReEmus
//! trocarem um código de conexão colado à mão e jogarem uma partida, sem
//! interface nem sinalização. Funciona no mesmo PC e entre dois PCs (STUN,
//! TURN e QUIC do `netplay-transport`). Só para quem desenvolve.
//!
//! Os comandos estão sempre registrados, mas recusam tudo, a menos que o app
//! tenha subido com `REEMU_NETPLAY_DEV=1` (lido uma vez em [`init`]). O
//! RetroAchievements em hardcore não é desligado pela partida: use o modo com
//! o hardcore desligado (e o RA para de rodar a partir do `Connected`).
//!
//! # Variáveis de ambiente (lidas a cada preparo)
//!
//! - `REEMU_NETPLAY_STUN`: servidores STUN, `host:porta` separados por
//!   vírgula. Padrão (também com a variável vazia):
//!   `stun.cloudflare.com:3478,stun.l.google.com:19302`.
//! - `REEMU_NETPLAY_TURN_URLS`, `REEMU_NETPLAY_TURN_USER` e
//!   `REEMU_NETPLAY_TURN_PASS`: o relay TURN (URLs separadas por vírgula, por
//!   exemplo `turn:turn.cloudflare.com:3478,turn:turn.cloudflare.com:443`; a
//!   credencial vem do painel da Cloudflare). O relay só entra com as três
//!   definidas e não vazias. A senha nunca vai para log nem para evento.
//! - `REEMU_NETPLAY_RELAY_ONLY=1`: só pelo relay, sem expor o IP. Sem as três
//!   `REEMU_NETPLAY_TURN_*` definidas e não vazias, o preparo recusa na hora e
//!   diz quais faltam (só os nomes, nunca os valores).
//! - `REEMU_NETPLAY_NO_V6=1`: lida pelo filho, só para teste; descarta o
//!   candidato IPv6.
//!
//! # Roteiro do teste de campo (Edward e Luis, Windows nos dois lados)
//!
//! Firewall padrão do Windows. Os dois apps sobem com `REEMU_NETPLAY_DEV=1`,
//! com o mesmo jogo aberto no mesmo core e o hardcore do RetroAchievements
//! desligado (no mesmo PC, cada app com o seu `REEMU_DATA_DIR`). Os comandos
//! vão no console da janela (F12 numa build de desenvolvimento) por
//! `__TAURI_INTERNALS__.invoke`: o app não liga `withGlobalTauri`, então
//! `__TAURI__` não existe. Host e convidado seguem esta ordem:
//!
//! 1. Host:
//!    `await __TAURI_INTERNALS__.invoke('netplay_dev_host', { system: 'snes', buttons: 4095 })`
//!    devolve `reemu-np1:...`. Mandar só o código pelo chat.
//! 2. Convidado: cola o código do host e já começa a sondar:
//!    `await __TAURI_INTERNALS__.invoke('netplay_dev_join', { code: '<código do host>', system: 'snes', buttons: 4095 })`
//!    devolve o código do convidado. Mandar pelo chat. Daqui até o host colar
//!    esse código e a conexão subir (ou até o `Error`), a imagem e o som do
//!    jogo do convidado param: é o processo do jogo esperando no `connect`,
//!    não um travamento.
//! 3. Host: `netplay_dev_join` com o código do convidado (devolve `null`). O
//!    host tem até 60 s para colar esse código; o convidado já está sondando
//!    desde o passo 2, então a ordem importa e a demora do host é a que conta.
//!    O jogo do host também para por uns segundos, pelo mesmo motivo.
//! 4. Nos dois: `await __TAURI_INTERNALS__.invoke('netplay_dev_start')`. No
//!    convidado, chamado antes do `Connected`, ele fica na fila até o
//!    `connect` voltar: não é erro.
//! 5. Nos dois, `netplay_dev_state` (os últimos 50 eventos) deve mostrar
//!    `PathSelected` e `Stats`. `netplay_dev_leave` sai.
//!
//! Se o `PathSelected` ou o `Connected` não chegar, o `netplay_dev_state`
//! mostra um `Error` uns 60 s depois do passo 2 no convidado e uns 70 s depois
//! do passo 3 no host. Quem já colou o código do outro espera o próprio
//! `Error`; aí os dois chamam `netplay_dev_leave` e refazem tudo a partir do
//! passo 1, com códigos NOVOS: o socket e o certificado dos códigos velhos já
//! se foram.
//!
//! Três cenários, cada um uma partida nova. Ordem recomendada: 2, 3 e 1,
//! porque o 1 depende da rede das casas: sem IPv6 global, ou atrás de CGNAT,
//! ele cai para `Direct4` ou falha, e `Direct4` no cenário 1 não é bug.
//!
//! 1. Os dois com IPv6, sem credencial: esperar `Direct6`.
//! 2. `REEMU_NETPLAY_NO_V6=1` nos dois e sem credencial: esperar `Direct4`.
//! 3. `REEMU_NETPLAY_RELAY_ONLY=1` com `REEMU_NETPLAY_TURN_*` nos dois:
//!    esperar `Relay`.
//!
//! Anotar, por cenário: `rtt_ms` (do `PathSelected`), `rollback_frames_avg`,
//! `rollback_max` e `stalls` (do `Stats`) e, no painel da Cloudflare, os GB do
//! relay. Se o Windows pedir permissão de firewall, anotar (a spec não
//! espera: os dois lados mandam primeiro).

use crate::commands::AppState;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use emu_session::{EmuSession, NetplayEvent, NetplayPrepareArgs, RelayCredentials};
use netplay::Role;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, State};

const CODE_PREFIX: &str = "reemu-np1:";
const EVENT_NAME: &str = "netplay-dev-log";
const MAX_EVENTS: usize = 50;
/// Teto do código decodificado: barra lixo que declararia um vetor gigante.
const MAX_CODE_BYTES: usize = 8192;
/// Servidores STUN do padrão da spec: o da Cloudflare primeiro, o do Google de reserva.
pub(crate) const DEFAULT_STUN: [&str; 2] = ["stun.cloudflare.com:3478", "stun.l.google.com:19302"];
const DISABLED: &str = "modo de desenvolvimento do netplay desligado (REEMU_NETPLAY_DEV=1)";
const TURN_URLS: &str = "REEMU_NETPLAY_TURN_URLS";
const TURN_USER: &str = "REEMU_NETPLAY_TURN_USER";
const TURN_PASS: &str = "REEMU_NETPLAY_TURN_PASS";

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

/// Separa uma lista por vírgulas, sem espaços nas pontas e sem entradas vazias.
fn parse_list(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A lista STUN: a de `REEMU_NETPLAY_STUN`, ou o padrão da spec quando a
/// variável falta ou não tem nenhuma entrada (lista vazia não vale no modo dev).
pub(crate) fn stun_servers(raw: Option<&str>) -> Vec<String> {
    let listed = raw.map(parse_list).unwrap_or_default();
    if listed.is_empty() {
        DEFAULT_STUN.iter().map(|s| (*s).to_owned()).collect()
    } else {
        listed
    }
}

/// O relay TURN, só quando as URLs, o usuário e a senha existem e não são vazios.
fn relay_from(
    urls: Option<&str>,
    user: Option<&str>,
    pass: Option<&str>,
) -> Option<RelayCredentials> {
    let urls = parse_list(urls?);
    let username = user?.trim().to_owned();
    let credential = pass?.trim().to_owned();
    if urls.is_empty() || username.is_empty() || credential.is_empty() {
        return None;
    }
    Some(RelayCredentials {
        urls,
        username,
        credential,
    })
}

/// O relay do preparo ([`relay_from`]). Só pelo relay (`relay_only`) e sem as
/// três variáveis do relay, recusa: o filho não teria candidato nenhum, e o
/// erro apareceria só na máquina do outro jogador. A recusa nomeia as três
/// variáveis e diz quais faltam, sem nenhum valor.
fn relay_for(
    relay_only: bool,
    urls: Option<&str>,
    user: Option<&str>,
    pass: Option<&str>,
) -> Result<Option<RelayCredentials>, String> {
    let relay = relay_from(urls, user, pass);
    if !relay_only || relay.is_some() {
        return Ok(relay);
    }
    let filled = |value: Option<&str>| value.is_some_and(|v| !v.trim().is_empty());
    let missing: Vec<&str> = [
        (TURN_URLS, urls.is_some_and(|v| !parse_list(v).is_empty())),
        (TURN_USER, filled(user)),
        (TURN_PASS, filled(pass)),
    ]
    .into_iter()
    .filter(|(_, set)| !set)
    .map(|(name, _)| name)
    .collect();
    Err(format!(
        "REEMU_NETPLAY_RELAY_ONLY pede o relay, que precisa de {TURN_URLS}, {TURN_USER} e \
         {TURN_PASS} definidas e não vazias; faltando: {}",
        missing.join(", ")
    ))
}

fn env_text(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

/// O evento como texto para o log e para o evento Tauri: o `Debug` do evento,
/// mas os bytes da ROM de um `NeedsLoad` viram só o tamanho. As credenciais do
/// relay nunca estão num evento.
fn describe_event(ev: &NetplayEvent) -> String {
    match ev {
        NetplayEvent::NeedsLoad {
            options,
            manifest,
            rom_bytes,
        } => format!(
            "NeedsLoad {{ options: {options:?}, manifest: {manifest:?}, rom_bytes: {} }}",
            rom_bytes
                .as_ref()
                .map_or("None".to_owned(), |b| format!("<{} bytes>", b.len()))
        ),
        other => format!("{other:?}"),
    }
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

/// Lê a flag uma vez e guarda o estado. Os eventos do filho chegam por fan-out
/// do sink único instalado por [`crate::netplay::init`].
pub fn init(app: &AppHandle) {
    let enabled = crate::env_flag("REEMU_NETPLAY_DEV", false);
    app.manage(NetplayDevState::new(enabled));
    if enabled {
        log::info!("netplay-dev: modo de desenvolvimento ligado");
    }
}

/// Recebe cada evento do filho pelo fan-out do sink único quando o modo dev
/// está ligado, guardando na fila e emitindo `netplay-dev-log`.
pub(crate) fn on_event(app: &AppHandle, ev: &NetplayEvent) {
    let Some(dev) = app.try_state::<NetplayDevState>() else {
        return;
    };
    if !dev.enabled {
        return;
    }
    let line = describe_event(ev);
    dev.push_event(line.clone());
    let _ = app.emit(EVENT_NAME, line);
}

/// Roda uma chamada bloqueante da sessão fora da thread da interface (o
/// preparo espera até 30 s pelo filho).
pub(crate) async fn blocking<T, F>(session: &Arc<EmuSession>, f: F) -> Result<T, String>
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
    let entry = core_catalog::netplay::netplay_verified(&core_id);
    let verified = entry.map(|v| v.buttons);
    let forced_options = entry
        .map(|v| {
            v.forced_options
                .iter()
                .map(|(k, val)| ((*k).to_owned(), (*val).to_owned()))
                .collect()
        })
        .unwrap_or_default();
    let (mask, warning) = resolve_buttons(verified, buttons);
    let relay_only = crate::env_flag("REEMU_NETPLAY_RELAY_ONLY", false);
    let relay = relay_for(
        relay_only,
        env_text(TURN_URLS).as_deref(),
        env_text(TURN_USER).as_deref(),
        env_text(TURN_PASS).as_deref(),
    )?;
    let args = NetplayPrepareArgs {
        session_id: session_id.clone(),
        role,
        system,
        buttons: mask,
        forced_options,
        stun_servers: stun_servers(env_text("REEMU_NETPLAY_STUN").as_deref()),
        relay,
        rom_offer: false,
        relay_only,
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
    fn lists_trim_spaces_and_drop_empty_entries() {
        assert_eq!(parse_list(" a:1 , ,b:2,, "), vec!["a:1", "b:2"]);
        assert!(parse_list(" , ").is_empty());
    }

    #[test]
    fn stun_defaults_when_unset_or_empty() {
        let default = vec![
            "stun.cloudflare.com:3478".to_owned(),
            "stun.l.google.com:19302".to_owned(),
        ];
        assert_eq!(stun_servers(None), default);
        assert_eq!(stun_servers(Some("")), default);
        assert_eq!(stun_servers(Some(" , ")), default);
        assert_eq!(stun_servers(Some(" x:1 , y:2 ")), vec!["x:1", "y:2"]);
    }

    #[test]
    fn relay_needs_urls_user_and_pass() {
        let ok = relay_from(Some("turn:a:1, turn:b:2"), Some(" u "), Some(" p ")).unwrap();
        assert_eq!(ok.urls, vec!["turn:a:1", "turn:b:2"]);
        assert_eq!((ok.username.as_str(), ok.credential.as_str()), ("u", "p"));
        assert!(relay_from(None, Some("u"), Some("p")).is_none());
        assert!(relay_from(Some("turn:a:1"), None, Some("p")).is_none());
        assert!(relay_from(Some("turn:a:1"), Some("u"), None).is_none());
        assert!(relay_from(Some(" , "), Some("u"), Some("p")).is_none());
        assert!(relay_from(Some("turn:a:1"), Some(" "), Some("p")).is_none());
        assert!(relay_from(Some("turn:a:1"), Some("u"), Some("")).is_none());
    }

    #[test]
    fn relay_only_without_the_relay_names_the_missing_variables_and_no_value() {
        let missing = |err: &str| err.split_once("faltando: ").unwrap().1.to_owned();
        let urls = "turn:relay.exemplo.test:3478";
        let user = "usuario-do-painel";
        let pass = "senha-do-painel";

        // Só a senha falta: a recusa nomeia as três e diz que falta a senha.
        let err = relay_for(true, Some(urls), Some(user), None).unwrap_err();
        for name in [TURN_URLS, TURN_USER, TURN_PASS] {
            assert!(err.contains(name), "{err}");
        }
        assert_eq!(missing(&err), TURN_PASS);
        assert!(!err.contains(urls) && !err.contains(user), "{err}");

        // URLs sem nenhuma entrada e usuário só com espaço contam como faltando.
        let err = relay_for(true, Some(" , "), Some("  "), Some(pass)).unwrap_err();
        assert_eq!(missing(&err), format!("{TURN_URLS}, {TURN_USER}"));
        assert!(!err.contains(pass), "{err}");

        let err = relay_for(true, None, None, None).unwrap_err();
        assert_eq!(
            missing(&err),
            format!("{TURN_URLS}, {TURN_USER}, {TURN_PASS}")
        );
    }

    #[test]
    fn relay_is_optional_unless_relay_only() {
        assert!(relay_for(false, None, None, None).unwrap().is_none());
        assert!(relay_for(false, Some("turn:a:1"), None, Some("p"))
            .unwrap()
            .is_none());
        let relay = relay_for(true, Some("turn:a:1"), Some("u"), Some("p"))
            .unwrap()
            .unwrap();
        assert_eq!(relay.urls, vec!["turn:a:1"]);
    }

    #[test]
    fn ordinary_events_keep_their_debug_text() {
        let ev = NetplayEvent::Running { input_delay: 1 };
        assert_eq!(describe_event(&ev), "Running { input_delay: 1 }");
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
