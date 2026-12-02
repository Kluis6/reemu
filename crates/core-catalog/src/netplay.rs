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
    /// Vazio, ou a ressalva (ex: "só mesmo SO e arquitetura (PLATFORM_DEPENDENT)").
    pub notes: &'static str,
}

/// Cores verificados. Vazio até o harness rodar de verdade: as entradas
/// entram a partir de rodadas reais, nunca escritas à mão.
pub const NETPLAY_VERIFIED: &[NetplayVerified] = &[];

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
