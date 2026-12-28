#[path = "src/ipc_commands.rs"]
mod ipc_commands;

// O handler usa o caminho completo (ex.: live::commands::live_state).
// O manifesto recebe o nome IPC, que é o último segmento (live_state).
macro_rules! command_names {
    (@name $module:ident :: $($rest:tt)+) => { command_names!(@name $($rest)+) };
    (@name $name:ident) => { stringify!($name) };
    ($($($part:ident)::+),+ $(,)?) => {
        &[$(command_names!(@name $($part)::+)),+]
    };
}

fn main() {
    let manifest =
        tauri_build::AppManifest::new().commands(ipc_commands::app_commands!(command_names));
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("falha ao gerar o manifesto de comandos do Tauri");
}
