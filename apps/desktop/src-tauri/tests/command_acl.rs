#[path = "../src/ipc_commands.rs"]
mod ipc_commands;

use std::collections::BTreeSet;
use tauri::utils::{
    acl::{get_capabilities, resolved::Resolved, ExecutionContext},
    platform::Target,
};

macro_rules! command_paths {
    ($($path:path),+ $(,)?) => { [$(stringify!($path)),+] };
}

// Verifica o que o Tauri resolveu a partir dos arquivos gerados pelo build.rs.
// Sem manifesto, o Tauri deixa de exigir permissão para comandos do app.
#[test]
fn app_commands_require_the_local_main_window() {
    let manifests = serde_json::from_str(include_str!(concat!(
        env!("OUT_DIR"),
        "/acl-manifests.json"
    )))
    .expect("manifestos de permissões do build");
    let files = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/capabilities.json")))
        .expect("capabilities do build");
    let config =
        serde_json::from_str(include_str!("../tauri.conf.json")).expect("configuração Tauri");
    let capabilities = get_capabilities(&config, files, None).expect("capabilities ativas");
    let acl = Resolved::resolve(&manifests, capabilities, Target::current()).expect("ACL do Tauri");

    assert!(acl.has_app_acl);
    let paths = ipc_commands::app_commands!(command_paths);
    let mut pending: BTreeSet<_> = paths
        .iter()
        .map(|path| path.rsplit("::").next().expect("nome do comando").trim())
        .collect();
    assert_eq!(pending.len(), paths.len(), "comando IPC duplicado");

    for (command, grants) in &acl.allowed_commands {
        if command.starts_with("plugin:") {
            continue;
        }
        assert!(
            pending.remove(command.as_str()),
            "permissão extra: {command}"
        );
        assert!(
            !acl.denied_commands.contains_key(command),
            "bloqueado: {command}"
        );
        assert_eq!(grants.len(), 1, "{command}");
        let grant = &grants[0];
        assert!(
            matches!(grant.context, ExecutionContext::Local),
            "{command}"
        );
        assert!(grant.webviews.is_empty(), "{command}");
        assert_eq!(grant.windows.len(), 1, "{command}");
        assert_eq!(grant.windows[0].as_str(), "main", "{command}");
    }
    assert!(pending.is_empty(), "comandos sem permissão: {pending:?}");
}
