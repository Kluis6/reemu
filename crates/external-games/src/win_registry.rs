//! Leitura somente-leitura do Registro do Windows via Win32 (`RegGetValueW`,
//! `RegOpenKeyExW`, `RegEnumKeyExW`).
//!
//! Referência oficial (Microsoft Learn):
//! - `RegGetValueW`: https://learn.microsoft.com/en-us/windows/win32/api/winreg/nf-winreg-reggetvaluew
//! - `RegEnumKeyExW`: https://learn.microsoft.com/en-us/windows/win32/api/winreg/nf-winreg-regenumkeyexw

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UninstallEntry {
    pub key_name: String,
    pub display_name: String,
    pub publisher: Option<String>,
    pub install_location: std::path::PathBuf,
}

#[cfg(windows)]
mod imp {
    use super::UninstallEntry;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };

    fn to_wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn strip_verbatim(raw: &str) -> &str {
        raw.trim()
            .trim_matches('"')
            .strip_prefix(r"\\?\")
            .unwrap_or(raw.trim().trim_matches('"'))
    }

    fn reg_get_dword(root: HKEY, subkey: &str, value: &str) -> Option<u32> {
        let subkey_w = to_wide_null(subkey);
        let value_w = to_wide_null(value);
        let mut data: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        // SAFETY: `subkey_w` e `value_w` terminam em NUL; `data` e `size` são válidos.
        let status = unsafe {
            RegGetValueW(
                root,
                subkey_w.as_ptr(),
                value_w.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut data as *mut u32).cast(),
                &mut size,
            )
        };
        if status == ERROR_SUCCESS {
            Some(data)
        } else {
            None
        }
    }

    fn reg_get_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
        let subkey_w = to_wide_null(subkey);
        let value_w = to_wide_null(value);
        let mut bytes: u32 = 0;
        // SAFETY: consulta inicial de tamanho com `pvData = NULL`.
        let status = unsafe {
            RegGetValueW(
                root,
                subkey_w.as_ptr(),
                value_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut bytes,
            )
        };
        if status != ERROR_SUCCESS || bytes < 2 {
            return None;
        }
        let len_u16 = (bytes as usize).div_ceil(2);
        let mut buf: Vec<u16> = vec![0; len_u16];
        // SAFETY: `buf` tem pelo menos `bytes` bytes alocados.
        let status = unsafe {
            RegGetValueW(
                root,
                subkey_w.as_ptr(),
                value_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..nul]).trim().to_owned();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    fn reg_enum_subkeys(root: HKEY, base_subkey: &str) -> Vec<String> {
        let mut out = Vec::new();
        let base_w = to_wide_null(base_subkey);
        let mut hkey: HKEY = std::ptr::null_mut();
        // SAFETY: `base_w` termina em NUL e `hkey` é um ponteiro válido de saída.
        let status = unsafe { RegOpenKeyExW(root, base_w.as_ptr(), 0, KEY_READ, &mut hkey) };
        if status != ERROR_SUCCESS || hkey.is_null() {
            return out;
        }

        let mut index: u32 = 0;
        let mut name_buf = [0u16; 512];
        loop {
            let mut name_len: u32 = name_buf.len() as u32;
            // SAFETY: `hkey` está aberto; `name_buf` suporta `name_len` UTF-16 code units.
            let res = unsafe {
                RegEnumKeyExW(
                    hkey,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            index = index.saturating_add(1);
            if res == ERROR_NO_MORE_ITEMS {
                break;
            }
            if res != ERROR_SUCCESS {
                continue;
            }
            let sub = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if !sub.is_empty() {
                out.push(sub);
            }
        }

        // SAFETY: `hkey` foi aberto com sucesso por `RegOpenKeyExW`.
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        out
    }

    /// `HKCU\Software\Valve\Steam\RunningAppID` (`REG_DWORD`): maior que zero
    /// enquanto a Steam sinaliza um jogo ativo.
    pub fn steam_running_app_id() -> Option<u32> {
        reg_get_dword(HKEY_CURRENT_USER, r"Software\Valve\Steam", "RunningAppID")
            .filter(|&id| id > 0)
    }

    /// Diretório de instalação da Steam a partir do Registro do Windows.
    pub fn steam_install_root() -> Option<PathBuf> {
        let candidates = [
            (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Valve\Steam",
                "InstallPath",
            ),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Valve\Steam", "InstallPath"),
        ];
        for (root, subkey, val) in candidates {
            if let Some(raw) = reg_get_string(root, subkey, val) {
                let p = PathBuf::from(raw);
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
        None
    }

    /// `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\<id>` e `SOFTWARE\GOG.com\Games\<id>`.
    pub fn gog_installed_games() -> Vec<(String, String, PathBuf)> {
        let mut out = Vec::new();
        for base_subkey in [
            r"SOFTWARE\WOW6432Node\GOG.com\Games",
            r"SOFTWARE\GOG.com\Games",
        ] {
            for id in reg_enum_subkeys(HKEY_LOCAL_MACHINE, base_subkey) {
                let child = format!(r"{base_subkey}\{id}");
                let Some(title) = reg_get_string(HKEY_LOCAL_MACHINE, &child, "gameName") else {
                    continue;
                };
                let Some(path) = reg_get_string(HKEY_LOCAL_MACHINE, &child, "path") else {
                    continue;
                };
                let p = PathBuf::from(strip_verbatim(&path));
                if p.is_dir() {
                    out.push((id, title, p));
                }
            }
        }
        out
    }

    /// `HKLM\SOFTWARE\Microsoft\GamingServices\PackageRepository\Root\*\*`:
    /// devolve pares `(identity_name_lowercase, windows_apps_package_root)` para
    /// que processos executados via `WindowsApps\<Identity>_<ver>_...` casem com
    /// o jogo instalado em `<GamingRoot>\<Pasta>\Content`.
    pub fn xbox_package_roots() -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        let base = r"SOFTWARE\Microsoft\GamingServices\PackageRepository\Root";
        for bucket in reg_enum_subkeys(HKEY_LOCAL_MACHINE, base) {
            let bucket_key = format!(r"{base}\{bucket}");
            for child in reg_enum_subkeys(HKEY_LOCAL_MACHINE, &bucket_key) {
                let leaf = format!(r"{bucket_key}\{child}");
                let Some(root_raw) = reg_get_string(HKEY_LOCAL_MACHINE, &leaf, "Root") else {
                    continue;
                };
                let clean = strip_verbatim(&root_raw).trim_end_matches(['\\', '/']);
                if clean.is_empty() {
                    continue;
                }
                let path = PathBuf::from(clean);
                let Some(folder_name) = path.file_name().map(|n| n.to_string_lossy().into_owned())
                else {
                    continue;
                };
                let identity = folder_name
                    .split('_')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if !identity.is_empty() {
                    out.push((identity, path));
                }
            }
        }
        out
    }

    /// `HKLM\SOFTWARE\[WOW6432Node\]EA Games\*`: `(id, DisplayName, Install Dir)`.
    pub fn ea_installed_games() -> Vec<(String, String, PathBuf)> {
        let mut out = Vec::new();
        for base in [r"SOFTWARE\WOW6432Node\EA Games", r"SOFTWARE\EA Games"] {
            for sub in reg_enum_subkeys(HKEY_LOCAL_MACHINE, base) {
                let child = format!(r"{base}\{sub}");
                let Some(dir_raw) = reg_get_string(HKEY_LOCAL_MACHINE, &child, "Install Dir")
                else {
                    continue;
                };
                let dir = PathBuf::from(strip_verbatim(&dir_raw));
                if !dir.is_dir() {
                    continue;
                }
                let title = reg_get_string(HKEY_LOCAL_MACHINE, &child, "DisplayName")
                    .unwrap_or_else(|| sub.clone());
                out.push((sub, title, dir));
            }
        }
        out
    }

    /// `HKLM\SOFTWARE\[WOW6432Node\]Ubisoft\Launcher\Installs\<id>`: `InstallDir`
    /// combinado com `Uninstall\Uplay Install <id>` (`DisplayName`).
    pub fn ubisoft_installed_games() -> Vec<(String, String, PathBuf)> {
        let mut out = Vec::new();
        for base in [
            r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs",
            r"SOFTWARE\Ubisoft\Launcher\Installs",
        ] {
            for id in reg_enum_subkeys(HKEY_LOCAL_MACHINE, base) {
                let child = format!(r"{base}\{id}");
                let Some(dir_raw) = reg_get_string(HKEY_LOCAL_MACHINE, &child, "InstallDir") else {
                    continue;
                };
                let dir = PathBuf::from(strip_verbatim(&dir_raw));
                if !dir.is_dir() {
                    continue;
                }
                let uninstall_32 = format!(
                    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Uplay Install {id}"
                );
                let uninstall_64 = format!(
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Uplay Install {id}"
                );
                let title = reg_get_string(HKEY_LOCAL_MACHINE, &uninstall_32, "DisplayName")
                    .or_else(|| reg_get_string(HKEY_LOCAL_MACHINE, &uninstall_64, "DisplayName"))
                    .or_else(|| {
                        dir.file_name()
                            .map(|s| s.to_string_lossy().trim().to_owned())
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or_else(|| format!("Ubisoft {id}"));
                out.push((id, title, dir));
            }
        }
        out
    }

    /// Entradas de `Uninstall` do Windows com `DisplayName` e `InstallLocation` válidos.
    pub fn uninstall_registered_games() -> Vec<UninstallEntry> {
        let mut out = Vec::new();
        let hives = [
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
            (
                HKEY_CURRENT_USER,
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            ),
        ];
        for (hive, base) in hives {
            for key_name in reg_enum_subkeys(hive, base) {
                let child = format!(r"{base}\{key_name}");
                let Some(loc_raw) = reg_get_string(hive, &child, "InstallLocation") else {
                    continue;
                };
                let loc = PathBuf::from(strip_verbatim(&loc_raw));
                if !loc.is_dir() {
                    continue;
                }
                let Some(display_name) = reg_get_string(hive, &child, "DisplayName") else {
                    continue;
                };
                let publisher = reg_get_string(hive, &child, "Publisher");
                out.push(UninstallEntry {
                    key_name,
                    display_name,
                    publisher,
                    install_location: loc,
                });
            }
        }
        out
    }

    /// `HKCU\System\GameConfigStore\Children\*\MatchedExeFullPath`: cache nativo
    /// de executáveis DirectX/Vulkan/OpenGL mantido pelo subsistema Xbox Game Bar
    /// do Windows. Devolve apenas executáveis que continuam presentes no disco.
    pub fn game_config_store_exes() -> Vec<PathBuf> {
        let mut out = Vec::new();
        let base = r"System\GameConfigStore\Children";
        for guid in reg_enum_subkeys(HKEY_CURRENT_USER, base) {
            let child = format!(r"{base}\{guid}");
            let Some(exe_raw) = reg_get_string(HKEY_CURRENT_USER, &child, "MatchedExeFullPath")
            else {
                continue;
            };
            let p = PathBuf::from(strip_verbatim(&exe_raw));
            if p.is_file() {
                out.push(p);
            }
        }
        out
    }
}

#[cfg(not(windows))]
mod imp {
    use super::UninstallEntry;
    use std::path::PathBuf;

    pub fn steam_running_app_id() -> Option<u32> {
        None
    }

    pub fn steam_install_root() -> Option<PathBuf> {
        None
    }

    pub fn gog_installed_games() -> Vec<(String, String, PathBuf)> {
        Vec::new()
    }

    pub fn xbox_package_roots() -> Vec<(String, PathBuf)> {
        Vec::new()
    }

    pub fn ea_installed_games() -> Vec<(String, String, PathBuf)> {
        Vec::new()
    }

    pub fn ubisoft_installed_games() -> Vec<(String, String, PathBuf)> {
        Vec::new()
    }

    pub fn uninstall_registered_games() -> Vec<UninstallEntry> {
        Vec::new()
    }

    pub fn game_config_store_exes() -> Vec<PathBuf> {
        Vec::new()
    }
}

pub use imp::{
    ea_installed_games, game_config_store_exes, gog_installed_games, steam_install_root,
    steam_running_app_id, ubisoft_installed_games, uninstall_registered_games, xbox_package_roots,
};
