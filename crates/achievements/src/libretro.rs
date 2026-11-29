//! Regras oficiais de compatibilidade Hardcore para frontends Libretro
//! (`vendor/rcheevos/src/rc_libretro.{c,h}`).
//!
//! Cobre:
//! - pares `(library_name, console_id)` bloqueados pelo `rcheevos`
//!   (`rc_libretro_is_system_allowed`, ex.: `Mesen-S` em Game Boy / Color);
//! - opcoes de core proibidas no modo Hardcore (`rc_libretro_get_disallowed_settings`,
//!   `rc_libretro_get_disallowed_settings_for_system` e `rc_libretro_is_setting_allowed`),
//!   como regioes PAL, cheats nativos do core, underclock de CPU ou ocultacao de camadas;
//! - selecao automatica de um valor compativel quando o schema do core oferece alternativa.

use crate::ffi;
use std::ffi::CString;

/// Confere se `library_name` (`retro_system_info.library_name`) pode rodar `console_id`
/// (`RC_CONSOLE_*`) em modo Hardcore segundo `rc_libretro_is_system_allowed`.
pub fn is_system_allowed_for_core(library_name: &str, console_id: u32) -> bool {
    let trimmed = library_name.trim();
    if trimmed.is_empty() || console_id == 0 {
        return true;
    }
    let Ok(c_lib) = CString::new(trimmed) else {
        return true;
    };
    unsafe { ffi::rc_libretro_is_system_allowed(c_lib.as_ptr(), console_id) != 0 }
}

/// Confere se `(key, value)` e permitido em modo Hardcore para `library_name`
/// (e opcionalmente `console_id`, cobrindo regras por sistema como `melonDS` em modo DSi).
pub fn is_setting_allowed_for_core(
    library_name: &str,
    console_id: Option<u32>,
    key: &str,
    value: &str,
) -> bool {
    let trimmed = library_name.trim();
    if trimmed.is_empty() || key.is_empty() {
        return true;
    }
    let (Ok(c_lib), Ok(c_key), Ok(c_val)) = (
        CString::new(trimmed),
        CString::new(key),
        CString::new(value),
    ) else {
        return true;
    };

    unsafe {
        let global_rules = ffi::rc_libretro_get_disallowed_settings(c_lib.as_ptr());
        if !global_rules.is_null()
            && ffi::rc_libretro_is_setting_allowed(global_rules, c_key.as_ptr(), c_val.as_ptr())
                == 0
        {
            return false;
        }

        if let Some(cid) = console_id.filter(|&c| c != 0) {
            let sys_rules =
                ffi::rc_libretro_get_disallowed_settings_for_system(c_lib.as_ptr(), cid);
            if !sys_rules.is_null()
                && ffi::rc_libretro_is_setting_allowed(sys_rules, c_key.as_ptr(), c_val.as_ptr())
                    == 0
            {
                return false;
            }
        }
    }

    true
}

/// Escolhe um valor permitido em modo Hardcore para `key` dentre `default_value`
/// e `choices`. Prioriza `default_value` quando ele proprio e permitido; caso
/// contrario devolve a primeira escolha permitida da lista.
pub fn pick_allowed_option_value<'a>(
    library_name: &str,
    console_id: Option<u32>,
    key: &str,
    default_value: &'a str,
    choices: &'a [String],
) -> Option<&'a str> {
    if !default_value.is_empty()
        && is_setting_allowed_for_core(library_name, console_id, key, default_value)
    {
        return Some(default_value);
    }
    choices
        .iter()
        .map(String::as_str)
        .find(|candidate| is_setting_allowed_for_core(library_name, console_id, key, candidate))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::{
        RC_CONSOLE_GAMEBOY, RC_CONSOLE_GAMEBOY_COLOR, RC_CONSOLE_NINTENDO_DS,
        RC_CONSOLE_SUPER_NINTENDO,
    };

    #[test]
    fn validates_allowed_and_disallowed_core_systems() {
        assert!(!is_system_allowed_for_core("Mesen-S", RC_CONSOLE_GAMEBOY));
        assert!(!is_system_allowed_for_core(
            "Mesen-S",
            RC_CONSOLE_GAMEBOY_COLOR
        ));
        assert!(is_system_allowed_for_core(
            "Mesen-S",
            RC_CONSOLE_SUPER_NINTENDO
        ));
        assert!(is_system_allowed_for_core(
            "Snes9x",
            RC_CONSOLE_SUPER_NINTENDO
        ));
        assert!(is_system_allowed_for_core("SameBoy", RC_CONSOLE_GAMEBOY));
    }

    #[test]
    fn enforces_global_and_per_system_disallowed_core_settings() {
        // Regras globais por core (`rc_libretro_get_disallowed_settings`)
        assert!(!is_setting_allowed_for_core(
            "Snes9x",
            Some(RC_CONSOLE_SUPER_NINTENDO),
            "snes9x_region",
            "pal"
        ));
        assert!(is_setting_allowed_for_core(
            "Snes9x",
            Some(RC_CONSOLE_SUPER_NINTENDO),
            "snes9x_region",
            "auto"
        ));
        assert!(!is_setting_allowed_for_core(
            "Snes9x",
            Some(RC_CONSOLE_SUPER_NINTENDO),
            "snes9x_layer_1",
            "disabled"
        ));
        assert!(!is_setting_allowed_for_core(
            "dolphin-emu",
            None,
            "dolphin_cheats_enabled",
            "enabled"
        ));
        assert!(!is_setting_allowed_for_core(
            "PPSSPP",
            None,
            "ppsspp_cheats",
            "enabled"
        ));
        assert!(!is_setting_allowed_for_core(
            "SwanStation",
            None,
            "swanstation_CPU_Overclock",
            "80"
        ));
        assert!(is_setting_allowed_for_core(
            "SwanStation",
            None,
            "swanstation_CPU_Overclock",
            "100"
        ));

        // Regra especifica por sistema (`rc_libretro_get_disallowed_settings_for_system`)
        assert!(!is_setting_allowed_for_core(
            "melonDS",
            Some(RC_CONSOLE_NINTENDO_DS),
            "melonds_console_mode",
            "dsi"
        ));
        assert!(is_setting_allowed_for_core(
            "melonDS",
            Some(RC_CONSOLE_NINTENDO_DS),
            "melonds_console_mode",
            "ds"
        ));
    }

    #[test]
    fn picks_compliant_fallback_value_from_schema() {
        let choices = vec!["pal".to_string(), "auto".to_string(), "ntsc".to_string()];
        assert_eq!(
            pick_allowed_option_value(
                "Snes9x",
                Some(RC_CONSOLE_SUPER_NINTENDO),
                "snes9x_region",
                "auto",
                &choices
            ),
            Some("auto")
        );
        // Se o proprio default fosse proibido (ex.: vice_autostart = disabled), escolhe a 1a permitida.
        let vice_choices = vec!["disabled".to_string(), "enabled".to_string()];
        assert_eq!(
            pick_allowed_option_value(
                "VICE x64",
                None,
                "vice_autostart",
                "disabled",
                &vice_choices
            ),
            Some("enabled")
        );
    }
}
