//! Ajudantes dos testes de integração da `EmuSession` que sobem o
//! `reemu-core-host` de verdade contra o core falso: `session.rs`,
//! `netplay_loopback.rs` e `netplay_quic.rs`. Os de netplay ficam em
//! [`netplay`]. Cada arquivo de teste é um crate e declara `pub mod common`:
//! um ajudante público que um deles não usa não vira código morto.

pub mod netplay;

use core_loader_desktop::testcore_path;
use emu_session::{EmuSession, SessionConfig};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());
static NONCE: AtomicU32 = AtomicU32::new(0);

/// Serializa os testes do crate (libretro é um core por processo, e cada
/// teste sobe e mata processos reais) e compila o filho uma vez.
pub fn lock() -> std::sync::MutexGuard<'static, ()> {
    // `cargo test -p emu-session` isolado NÃO recompila o binário irmão
    // `reemu-core-host` (crate separada) — sem isto os testes rodariam contra
    // uma versão velha do IPC. `cargo test --workspace` (CI) já compila tudo,
    // então lá isto é no-op rápido.
    static BUILT: std::sync::Once = std::sync::Once::new();
    BUILT.call_once(|| {
        // Na mesma pasta `target` deste teste (`<target>/debug/deps/<teste>`),
        // que é onde a sessão procura o binário. Sem `--target-dir`, o `cargo`
        // de dentro do teste compilava no `target/` padrão quando o teste rodava
        // com outro `CARGO_TARGET_DIR`; a sessão não achava o binário e caía no
        // ReEmu instalado em `/usr/lib/ReEmu`, com um IPC de outra versão.
        let exe = std::env::current_exe().expect("caminho do teste");
        let target_dir = exe
            .ancestors()
            .nth(3)
            .expect("teste fora de <target>/<perfil>/deps");
        let ok = std::process::Command::new(env!("CARGO"))
            .args([
                "build",
                "-p",
                "core-host-desktop",
                "--quiet",
                "--target-dir",
            ])
            .arg(target_dir)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(ok, "falha ao compilar reemu-core-host pros testes");
    });
    LOCK.lock().unwrap_or_else(|p| p.into_inner())
}

/// O core-fake tem `need_fullpath = false` → o loader lê o arquivo. Cria um.
pub fn rom() -> std::path::PathBuf {
    let n = NONCE.fetch_add(1, Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("reemu-sess-{}-{n}.bin", std::process::id()));
    std::fs::write(&p, b"content").unwrap();
    p
}

pub fn session() -> EmuSession {
    let tmp = std::env::temp_dir();
    EmuSession::spawn(SessionConfig::new(tmp.clone(), tmp.clone(), tmp))
}

/// `s.load(testcore_path(), <rom>)` sem opções — o caso comum dos testes.
pub fn load(
    s: &EmuSession,
    rom: &std::path::Path,
) -> Result<domain::core_loader::SystemAvInfo, emu_session::SessionError> {
    s.load(testcore_path(), rom.to_str().unwrap(), HashMap::new())
}
