//! Cores verificados para jogar online (netplay rollback).
//!
//! A lista é dado, não código: cada entrada sai de uma rodada do harness, e
//! o registro é o que passou ali, não uma exigência. Cores são casados por
//! `core_id` (decisão D219): uma `library_version` diferente só gera aviso,
//! nunca bloqueia o netplay.

/// Um core que passou no harness de netplay. `library_version` é a versão
/// testada, não uma exigência; `machine` é `std::env::consts::{OS, ARCH}`
/// (ex: `windows-x86_64`).
pub struct NetplayVerified {
    /// Igual a [`CatalogEntry::id`](crate::CatalogEntry::id).
    pub core_id: &'static str,
    /// Versão do core que passou (ex: `1.63 fae2fea`).
    pub library_version: &'static str,
    /// Data do teste, AAAA-MM-DD.
    pub tested_on: &'static str,
    /// Máquina do teste, `SO-arquitetura`.
    pub machine: &'static str,
    /// Máscara do retropad (ids libretro, bit `1 << id`) com que o core passou;
    /// `0xffff` é todos. Abaixo disso, o netplay só entrega esses botões ao core.
    pub buttons: u16,
    /// Vazio, ou a ressalva (ex: "só mesmo SO e arquitetura (PLATFORM_DEPENDENT)").
    pub notes: &'static str,
}

/// Cores verificados. Cada entrada é a linha `VERIFIED` de uma rodada real do
/// harness (`core-loader-desktop/tests/netplay_harness.rs`, teste `verify_core`),
/// nunca escrita à mão. O genesis_plus_gx ficou fora em 2026-12-04: o estado do
/// gamepad (contador TH, timeout, latência) não entra no savestate do core, e a
/// fidelidade falha desde o primeiro ponto mesmo sem botão apertado.
pub const NETPLAY_VERIFIED: &[NetplayVerified] = &[
    NetplayVerified {
        core_id: "fceumm_libretro",
        library_version: "(SVN) fb919fb",
        tested_on: "2026-12-04",
        machine: "windows-x86_64",
        buttons: 0xffff,
        notes: "",
    },
    NetplayVerified {
        core_id: "mesen_libretro",
        library_version: "0.9.9",
        tested_on: "2026-12-04",
        machine: "windows-x86_64",
        buttons: 0xffff,
        notes: "",
    },
    NetplayVerified {
        core_id: "snes9x_libretro",
        library_version: "1.63 204ea1c",
        tested_on: "2026-12-04",
        machine: "windows-x86_64",
        buttons: 0xffff,
        notes: "",
    },
    NetplayVerified {
        core_id: "gambatte_libretro",
        library_version: "v0.5.0-netlink b14881d",
        tested_on: "2026-12-04",
        machine: "windows-x86_64",
        buttons: 0x01fd,
        notes: "só B, A, Select, Start e direcional: turbo em X/Y e troca de paleta em L/R são contadores do glue libretro fora do savestate",
    },
    NetplayVerified {
        core_id: "mgba_libretro",
        library_version: "0.11-205-1cf9aba",
        tested_on: "2026-12-04",
        machine: "windows-x86_64",
        buttons: 0xffff,
        notes: "",
    },
];

/// Procura o `core_id` exato na tabela informada.
pub fn find_in<'a>(table: &'a [NetplayVerified], core_id: &str) -> Option<&'a NetplayVerified> {
    table.iter().find(|v| v.core_id == core_id)
}

/// Procura o core na tabela de verificados.
pub fn netplay_verified(core_id: &str) -> Option<&'static NetplayVerified> {
    find_in(NETPLAY_VERIFIED, core_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_in_matches_the_core_id_exactly() {
        let table = [NetplayVerified {
            core_id: "snes9x_libretro",
            library_version: "1.63 fae2fea",
            tested_on: "2026-12-03",
            machine: "windows-x86_64",
            buttons: 0xffff,
            notes: "",
        }];
        assert_eq!(
            find_in(&table, "snes9x_libretro").map(|v| v.library_version),
            Some("1.63 fae2fea")
        );
        assert!(find_in(&table, "snes9x").is_none());
    }
    #[test]
    fn unknown_core_is_not_verified() {
        assert!(netplay_verified("nao_existe_libretro").is_none());
    }
    #[test]
    fn every_verified_core_is_in_the_catalog() {
        for v in NETPLAY_VERIFIED {
            assert!(
                crate::CATALOG.iter().any(|c| c.id == v.core_id),
                "{}",
                v.core_id
            );
        }
    }
    #[test]
    fn verified_buttons_are_never_empty() {
        for v in NETPLAY_VERIFIED {
            assert_ne!(v.buttons, 0, "{}", v.core_id);
        }
    }
    #[test]
    fn verified_dates_are_iso() {
        for v in NETPLAY_VERIFIED {
            assert!(
                v.tested_on.len() == 10 && v.tested_on.as_bytes()[4] == b'-',
                "{}",
                v.tested_on
            );
        }
    }
}
