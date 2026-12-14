//! Porta `reemu://` e trava de instancia unica por pasta de dados (`REEMU_DATA_DIR`).
//!
//! Decisao D347 (secao 6.7 do spec):
//! - A trava de instancia unica e por pasta de dados (`data_dir`), nunca global na
//!   maquina, para permitir rodar dois ReEmus lado a lado no mesmo PC durante testes
//!   de netplay com `REEMU_DATA_DIR` distintos.
//! - Um segundo lancamento apontando para a mesma pasta de dados entrega o argumento
//!   `reemu://...` (ou um pedido de foco) para a instancia ja aberta por uma porta
//!   local autenticada em `127.0.0.1` e encerra imediatamente antes de abrir janela.
//! - Toda URL `reemu://` e tratada como entrada nao confiavel: apenas o formato
//!   `reemu://live/<live_id>/seat?mode=coop|takeover` com UUID valido passa, sem
//!   executar nenhuma acao antes da confirmacao da pessoa na interface.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rand::Rng;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

pub const DEEP_LINK_EVENT: &str = "reemu-deep-link";

const LOCK_FILE: &str = "instance.lock";
const ADDR_FILE: &str = "instance.addr";
const MAX_HANDOFF_BYTES: usize = 4096;
const HANDOFF_TIMEOUT: Duration = Duration::from_secs(2);

/// Acao validada vinda de um link `reemu://`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeepLinkAction {
    pub live_id: String,
    pub mode: String,
}

/// Valida estritamente um link `reemu://`.
///
/// Aceita somente `reemu://live/<uuid>/seat?mode=coop|takeover` sem credenciais
/// embutidas na URL e sem parametros desconhecidos obrigatorios.
pub fn parse_deep_link(raw: &str) -> Option<DeepLinkAction> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    if !parsed.scheme().eq_ignore_ascii_case("reemu") {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host_str()?;
    if !host.eq_ignore_ascii_case("live") {
        return None;
    }
    let segments: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
    if segments.len() != 2 || !segments[1].eq_ignore_ascii_case("seat") {
        return None;
    }
    let live_uuid = uuid::Uuid::parse_str(segments[0]).ok()?;
    let mut mode: Option<String> = None;
    for (k, v) in parsed.query_pairs() {
        if k == "mode" {
            let m = v.trim().to_ascii_lowercase();
            if m == "coop" || m == "takeover" {
                mode = Some(m);
            } else {
                return None;
            }
        } else {
            return None;
        }
    }
    Some(DeepLinkAction {
        live_id: live_uuid.to_string(),
        mode: mode.unwrap_or_else(|| "coop".to_owned()),
    })
}

/// Extrai o primeiro argumento `reemu://` valido de uma lista de argumentos CLI.
pub fn extract_arg_action(args: &[String]) -> Option<DeepLinkAction> {
    args.iter().skip(1).find_map(|arg| parse_deep_link(arg))
}

#[derive(Serialize, Deserialize)]
struct AddrRecord {
    port: u16,
    token: String,
}

#[derive(Serialize, Deserialize)]
struct HandoffWire {
    token: String,
    action: Option<DeepLinkAction>,
}

type HandoffCallback = Arc<Mutex<Option<Box<dyn Fn(Option<DeepLinkAction>) + Send + Sync>>>>;

/// Guarda da instancia primaria: segura o arquivo de trava aberto e o servidor
/// local de handoff enquanto o processo viver.
pub struct PrimaryInstanceGuard {
    _lock_file: Option<File>,
    addr_path: PathBuf,
    inbox: Arc<Mutex<Option<DeepLinkAction>>>,
    on_handoff: HandoffCallback,
}

impl Drop for PrimaryInstanceGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.addr_path);
    }
}

pub enum InstanceClaim {
    Primary(PrimaryInstanceGuard),
    ForwardedToRunning,
}

fn random_hex_token() -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(target_os = "windows")]
fn try_open_exclusive_lock(lock_path: &Path) -> Option<File> {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .share_mode(0)
        .open(lock_path)
        .ok()
}

#[cfg(not(target_os = "windows"))]
fn try_open_exclusive_lock(lock_path: &Path) -> Option<File> {
    OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(lock_path)
        .ok()
}

fn try_forward_to_existing(addr_path: &Path, action: Option<DeepLinkAction>) -> bool {
    let Ok(raw) = fs::read_to_string(addr_path) else {
        return false;
    };
    let Ok(rec) = serde_json::from_str::<AddrRecord>(&raw) else {
        return false;
    };
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], rec.port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, HANDOFF_TIMEOUT) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(HANDOFF_TIMEOUT));
    let _ = stream.set_read_timeout(Some(HANDOFF_TIMEOUT));
    let payload = HandoffWire {
        token: rec.token,
        action,
    };
    let Ok(bytes) = serde_json::to_vec(&payload) else {
        return false;
    };
    if stream.write_all(&bytes).is_err() {
        return false;
    }
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let mut ack = [0u8; 2];
    stream.read_exact(&mut ack).is_ok() && &ack == b"OK"
}

/// Reivindica a pasta de dados `data_dir` para esta instancia ou encaminha a
/// acao `reemu://` para a instancia que ja detem `data_dir`.
pub fn claim_or_forward(data_dir: &Path, args: &[String]) -> InstanceClaim {
    let _ = fs::create_dir_all(data_dir);
    let lock_path = data_dir.join(LOCK_FILE);
    let addr_path = data_dir.join(ADDR_FILE);
    let initial_action = extract_arg_action(args);

    #[cfg(target_os = "windows")]
    let lock_file = match try_open_exclusive_lock(&lock_path) {
        Some(f) => Some(f),
        None => {
            // Outra instancia ja segura `instance.lock` nesta pasta de dados.
            for _ in 0..5 {
                if try_forward_to_existing(&addr_path, initial_action.clone()) {
                    return InstanceClaim::ForwardedToRunning;
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            return InstanceClaim::ForwardedToRunning;
        }
    };

    #[cfg(not(target_os = "windows"))]
    let lock_file = {
        if try_forward_to_existing(&addr_path, initial_action.clone()) {
            return InstanceClaim::ForwardedToRunning;
        }
        try_open_exclusive_lock(&lock_path)
    };

    let inbox = Arc::new(Mutex::new(initial_action));
    let on_handoff: HandoffCallback = Arc::new(Mutex::new(None));

    if let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) {
        if let Ok(local) = listener.local_addr() {
            let token = random_hex_token();
            let rec = AddrRecord {
                port: local.port(),
                token: token.clone(),
            };
            if let Ok(json_bytes) = serde_json::to_vec(&rec) {
                let tmp = data_dir.join("instance.addr.tmp");
                if fs::write(&tmp, &json_bytes).is_ok() {
                    let _ = fs::rename(&tmp, &addr_path);
                }
            }
            let inbox_clone = Arc::clone(&inbox);
            let cb_clone = Arc::clone(&on_handoff);
            let _ = std::thread::Builder::new()
                .name("reemu-instance-handoff".into())
                .spawn(move || {
                    for incoming in listener.incoming().flatten() {
                        handle_incoming_handoff(incoming, &token, &inbox_clone, &cb_clone);
                    }
                });
        }
    }

    InstanceClaim::Primary(PrimaryInstanceGuard {
        _lock_file: lock_file,
        addr_path,
        inbox,
        on_handoff,
    })
}

fn handle_incoming_handoff(
    mut stream: TcpStream,
    expected_token: &str,
    inbox: &Arc<Mutex<Option<DeepLinkAction>>>,
    on_handoff: &HandoffCallback,
) {
    let _ = stream.set_read_timeout(Some(HANDOFF_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HANDOFF_TIMEOUT));
    let mut buf = Vec::with_capacity(512);
    if (&mut stream)
        .take(MAX_HANDOFF_BYTES as u64)
        .read_to_end(&mut buf)
        .is_err()
    {
        return;
    }
    let Ok(wire) = serde_json::from_slice::<HandoffWire>(&buf) else {
        return;
    };
    if wire.token != expected_token {
        return;
    }
    // A acao entra no `inbox` antes do "OK": quem encaminhou sai logo depois
    // do OK, e o `inbox` ja precisa ter a acao (o teste de instancia unica
    // falhou no CI do Linux com a ordem inversa, 2026-12-13).
    if let Some(ref act) = wire.action {
        *inbox.lock().unwrap_or_else(|p| p.into_inner()) = Some(act.clone());
    }
    let _ = stream.write_all(b"OK");
    if let Some(cb) = on_handoff
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
    {
        cb(wire.action);
    }
}

/// `path` relativo vira absoluto pela pasta atual (o `std::path::absolute` é
/// da 1.79, acima do MSRV do crate).
pub fn absolute_from_cwd(path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        return path;
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(&path))
        .unwrap_or(path)
}

/// Resolve a pasta de dados antes do Tauri iniciar, seguindo a mesma regra de
/// `data_dir` (`REEMU_DATA_DIR` tem precedencia; senao `%APPDATA%\com.reemu.desktop`
/// no Windows ou `$XDG_DATA_HOME/com.reemu.desktop` no Linux).
pub fn early_data_dir() -> PathBuf {
    if let Some(custom) = std::env::var_os("REEMU_DATA_DIR") {
        // Absoluto já aqui: o app troca a pasta atual no `setup`
        // (`crate::enter_core_cwd`), e o guarda guarda caminhos desta pasta.
        return absolute_from_cwd(PathBuf::from(custom));
    }
    #[cfg(target_os = "windows")]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("com.reemu.desktop");
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("com.reemu.desktop");
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(xdg).join("com.reemu.desktop");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("com.reemu.desktop");
        }
    }
    std::env::temp_dir().join("com.reemu.desktop")
}

/// Registra o esquema `reemu://` em `HKCU\Software\Classes\reemu` no Windows
/// sem exigir privilegios de administrador.
#[cfg(target_os = "windows")]
pub fn register_url_scheme_best_effort() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let exe_str = exe.to_string_lossy();
    let cmd_val = format!("\"{exe_str}\" \"%1\"");

    let _ = std::process::Command::new("reg")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "add",
            r"HKCU\Software\Classes\reemu",
            "/ve",
            "/d",
            "URL:ReEmu Protocol",
            "/f",
        ])
        .status();
    let _ = std::process::Command::new("reg")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "add",
            r"HKCU\Software\Classes\reemu",
            "/v",
            "URL Protocol",
            "/d",
            "",
            "/f",
        ])
        .status();
    let _ = std::process::Command::new("reg")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "add",
            r"HKCU\Software\Classes\reemu\shell\open\command",
            "/ve",
            "/d",
            &cmd_val,
            "/f",
        ])
        .status();
}

#[cfg(not(target_os = "windows"))]
pub fn register_url_scheme_best_effort() {}

pub struct DeepLinkState {
    guard: Mutex<PrimaryInstanceGuard>,
}

impl DeepLinkState {
    pub fn new(guard: PrimaryInstanceGuard) -> Self {
        Self {
            guard: Mutex::new(guard),
        }
    }

    pub fn take_pending(&self) -> Option<DeepLinkAction> {
        let g = self.guard.lock().unwrap_or_else(|p| p.into_inner());
        let mut inbox = g.inbox.lock().unwrap_or_else(|p| p.into_inner());
        inbox.take()
    }

    pub fn attach_app(&self, app: AppHandle) {
        let g = self.guard.lock().unwrap_or_else(|p| p.into_inner());
        let mut cb = g.on_handoff.lock().unwrap_or_else(|p| p.into_inner());
        *cb = Some(Box::new(move |maybe_action| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
            crate::presence::sync_from_main_window(&app);
            if let Some(action) = maybe_action {
                let _ = app.emit(DEEP_LINK_EVENT, &action);
            }
        }));
    }
}

#[tauri::command]
pub fn deep_link_take_pending(state: State<'_, DeepLinkState>) -> Option<DeepLinkAction> {
    state.take_pending()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_deep_link_accepts_only_valid_live_seat_urls() {
        let id = "0b9d6c1e-52a4-4d0e-8f3a-7c1e9a2b3d4f";
        assert_eq!(
            parse_deep_link(&format!("reemu://live/{id}/seat?mode=coop")),
            Some(DeepLinkAction {
                live_id: id.into(),
                mode: "coop".into(),
            })
        );
        assert_eq!(
            parse_deep_link(&format!("reemu://live/{id}/seat?mode=takeover")),
            Some(DeepLinkAction {
                live_id: id.into(),
                mode: "takeover".into(),
            })
        );
        // Sem query `mode`, padrao e `coop`.
        assert_eq!(
            parse_deep_link(&format!("reemu://live/{id}/seat")),
            Some(DeepLinkAction {
                live_id: id.into(),
                mode: "coop".into(),
            })
        );

        // Recusa outros esquemas, credenciais, UUID invalido, modo invalido ou query extra.
        assert_eq!(
            parse_deep_link(&format!("https://live/{id}/seat?mode=coop")),
            None
        );
        assert_eq!(
            parse_deep_link(&format!("reemu://user:secret@live/{id}/seat")),
            None
        );
        assert_eq!(
            parse_deep_link("reemu://live/not-a-uuid/seat?mode=coop"),
            None
        );
        assert_eq!(
            parse_deep_link(&format!("reemu://live/{id}/seat?mode=admin")),
            None
        );
        assert_eq!(
            parse_deep_link(&format!("reemu://live/{id}/seat?mode=coop&token=abc")),
            None
        );
    }

    #[test]
    fn single_instance_forwards_on_same_data_dir_and_allows_different_data_dirs() {
        let dir_a = tempfile::tempdir().expect("tempdir a");
        let dir_b = tempfile::tempdir().expect("tempdir b");
        let id = "0b9d6c1e-52a4-4d0e-8f3a-7c1e9a2b3d4f";

        let claim_a1 = claim_or_forward(dir_a.path(), &["reemu".into()]);
        let InstanceClaim::Primary(guard_a) = claim_a1 else {
            panic!("esperava instancia primaria para dir_a");
        };

        // Outra pasta de dados (`REEMU_DATA_DIR` diferente) sobe como primaria em paralelo.
        let claim_b1 = claim_or_forward(dir_b.path(), &["reemu".into()]);
        let InstanceClaim::Primary(_guard_b) = claim_b1 else {
            panic!("esperava instancia primaria independente para dir_b");
        };

        // Segundo lancamento na MESMA pasta `dir_a` encaminha a URL e sai.
        let url = format!("reemu://live/{id}/seat?mode=takeover");
        let claim_a2 = claim_or_forward(dir_a.path(), &["reemu".into(), url]);
        assert!(matches!(claim_a2, InstanceClaim::ForwardedToRunning));

        let received = guard_a
            .inbox
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        assert_eq!(
            received,
            Some(DeepLinkAction {
                live_id: id.into(),
                mode: "takeover".into(),
            })
        );
    }
}
