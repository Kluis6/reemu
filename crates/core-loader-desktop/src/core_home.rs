//! Pasta pessoal própria para cores que gravam configuração e saves na pasta
//! do usuário em vez de nos diretórios que o libretro passa
//! (`GET_SAVE_DIRECTORY`, `GET_SYSTEM_DIRECTORY`).
//!
//! O processo filho que carrega o core parte com a variável que o core lê
//! para achar a pasta pessoal apontando para `<saves>/<id do core>`. Assim os
//! memory cards ficam com os outros saves do ReEmu, e nada é criado na pasta
//! do usuário.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Cores que leem a pasta pessoal do usuário em vez dos diretórios do libretro.
///
/// - `play_libretro` (Play!, revisão `c15873b`): `CAppConfig::GetBasePath()` é
///   `PathUtils::GetPersonalDataPath() / "Play Data Files"`
///   (`Source/app_shared/DefaultAppConfig.h`), com `config.xml`, `vfs/mc0`,
///   `vfs/mc1` e `states`. O `retro_init` já cria a pasta.
const OWN_HOME_CORES: &[&str] = &["play_libretro"];

/// A pasta pessoal própria do core, dentro da pasta de saves, ou `None` se o
/// core usa os diretórios do libretro.
pub fn core_home_dir(save_dir: &Path, core_id: &str) -> Option<PathBuf> {
    let base = core_id.rsplit(['/', '\\']).next().unwrap_or(core_id);
    let base = base
        .strip_suffix(".dll")
        .or_else(|| base.strip_suffix(".so"))
        .or_else(|| base.strip_suffix(".dylib"))
        .unwrap_or(base);
    OWN_HOME_CORES.contains(&base).then(|| save_dir.join(base))
}

/// A variável que o core lê para achar a pasta pessoal, com a pasta própria
/// dele (`core_home_dir`). `None` se o core não precisa ou se a plataforma não
/// tem como redirecionar.
///
/// - **Windows:** `USERPROFILE`. O Play! pede a pasta Documentos com
///   `SHGetFolderPathW(CSIDL_PERSONAL | CSIDL_FLAG_CREATE)`
///   (`Play--Framework/src/PathUtils.cpp`), que o Windows tira do valor
///   `Personal` de `User Shell Folders` (`%USERPROFILE%\Documents` por padrão).
///   Com o `USERPROFILE` do processo trocado, a função devolve e cria
///   `<pasta>\Documents`; conferido em teste no Windows 11, a Microsoft não
///   documenta a expansão pelo ambiente do processo. **Limite:** se o usuário
///   moveu Documentos para um caminho fixo (OneDrive, outra unidade), o valor
///   não usa `%USERPROFILE%` e o core volta a gravar lá.
/// - **Linux:** `XDG_CONFIG_HOME`, que o `PathUtils` do Play! lê antes de
///   `~/.local/share`.
pub fn core_home_env(save_dir: &Path, core_id: &str) -> Option<(&'static str, OsString)> {
    let dir = core_home_dir(save_dir, core_id)?;
    let var = if cfg!(windows) {
        "USERPROFILE"
    } else if cfg!(target_os = "linux") {
        "XDG_CONFIG_HOME"
    } else {
        return None;
    };
    Some((var, dir.into_os_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cores_that_ignore_the_libretro_dirs_get_their_own_home() {
        let saves = Path::new("saves");
        assert_eq!(
            core_home_dir(saves, "play_libretro"),
            Some(saves.join("play_libretro"))
        );
        assert_eq!(
            core_home_dir(saves, "C:/cores/play_libretro.dll"),
            Some(saves.join("play_libretro"))
        );
        assert_eq!(core_home_dir(saves, "pcsx2_libretro"), None);
        assert_eq!(core_home_env(saves, "snes9x_libretro"), None);
        let env = core_home_env(saves, "play_libretro");
        if cfg!(windows) {
            assert_eq!(
                env,
                Some(("USERPROFILE", saves.join("play_libretro").into_os_string()))
            );
        } else if cfg!(target_os = "linux") {
            assert_eq!(
                env,
                Some((
                    "XDG_CONFIG_HOME",
                    saves.join("play_libretro").into_os_string()
                ))
            );
        }
    }
}
