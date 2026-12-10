//! Cores verificados para jogar online (netplay rollback).
//!
//! A lista é dado, não código: cada entrada sai de uma rodada do harness, e
//! o registro é o que passou ali, não uma exigência. Cores são casados por
//! `core_id` (decisão D219): uma `library_version` diferente só gera aviso,
//! nunca bloqueia o netplay.

/// Um core que passou no harness de netplay. Todo campo, menos `notes`, é
/// transcrito da linha `VERIFIED` da rodada (`verify_core`); `notes` é a única
/// coisa escrita à mão, para uma ressalva. `library_version` é a versão
/// testada, não uma exigência.
pub struct NetplayVerified {
    /// Igual a [`CatalogEntry::id`](crate::CatalogEntry::id).
    pub core_id: &'static str,
    /// Versão do core que passou (ex: `1.63 fae2fea`).
    pub library_version: &'static str,
    /// Data do teste, AAAA-MM-DD.
    pub tested_on: &'static str,
    /// Máquina do teste, `std::env::consts::{OS, ARCH}` (ex: `windows-x86_64`).
    /// Informativo: hoje não restringe com quem o core joga.
    pub machine: &'static str,
    /// Máscara do retropad (ids libretro, bit `1 << id`) que o harness apertou
    /// de fato: no máximo os ids 0 a 11 (`0x0fff`; L2, R2, L3 e R3 nunca). Bit
    /// ausente nunca chegou ao core no harness, e o netplay nunca o entrega ao
    /// core. Start com Select juntos nunca foi exercitado: o gerador do harness
    /// não aperta os dois no mesmo frame.
    pub buttons: u16,
    /// Quirks de serialização que o core declarou
    /// (`domain::core_loader::serialization_quirk`); 0 = nenhum.
    pub quirks: u64,
    /// Tamanho do estado de rewind, em bytes.
    pub state_bytes: u32,
    /// Custo médio de um rollback de 4 frames, em µs, como o motor executa:
    /// `restore + 4 × (serialize + headless) + serialize + ao vivo`.
    pub rollback_us: u32,
    /// Tempo de um frame do core, em µs (`1e6 / fps`).
    pub budget_us: u32,
    /// Vazio, ou a ressalva escrita à mão.
    pub notes: &'static str,
}

/// Cores verificados. Cada entrada é a linha `VERIFIED` de uma rodada real do
/// harness (`core-loader-desktop/tests/netplay_harness.rs`, teste
/// `verify_core`), mais `notes`.
///
/// Fora da lista nas rodadas de 2026-12-04 (fontes e commits em
/// `docs/historico.md`):
///
/// - gambatte e mgba passam nos gêmeos sem rollback e na fidelidade de 8
///   frames, mas divergem nos gêmeos com rollback: salvar e restaurar o
///   estado, mesmo sem previsão errada nem frame headless, muda a partida
///   centenas de frames depois. No gambatte, só com botão apertado; o glue do
///   core zera no `retro_unserialize` os contadores de ritmo de frame
///   (`libretro_samples_count`, `libretro_frames_count`), que decidem quando
///   um `retro_run` repete o quadro sem emular (causa provável, lida no fonte).
///   No mgba, mesmo sem botão apertado; causa não identificada (a hipótese do idle loop, `mgba_idle_optimization`, não muda o resultado).
/// - genesis_plus_gx falha cedo e em toda variação (fidelidade no ponto 0 com
///   uma ROM e no ponto 10 com outra, no ponto 4 com o harness atual; duas
///   sementes; os dois contextos de savestate; também sem nenhum botão
///   apertado): o estado do gamepad (contador TH, timeout, latência) não entra
///   no savestate do core.
/// - picodrive (segunda rodada de Mega Drive) segue o padrão de gambatte e
///   mgba: passa sem rollback e na fidelidade, diverge nos gêmeos com rollback
///   depois de um único restore, até sem botão apertado. blastem passou
///   inteiro com uma ROM e divergiu com outra no frame 6.180, também com
///   rollback: um core cujo veredito depende da ROM não entra.
///
/// Fora da lista nas rodadas de 2026-12-10:
///
/// - snes9x2005 passa nos gêmeos com rollback, mas falha na fidelidade de 8
///   frames (hash de RAM diverge após salvar, restaurar e re-simular); a
///   variante snes9x2005_plus passa nos gêmeos, na fidelidade e no orçamento
///   em múltiplas ROMs.
/// - mednafen_supafaust, smsplus e fuse divergem nos gêmeos com rollback.
pub const NETPLAY_VERIFIED: &[NetplayVerified] = &[
    NetplayVerified {
        core_id: "clownmdemu_libretro",
        library_version: "v1.6.13.1 a4e557c",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x60,
        state_bytes: 1_132_072,
        rollback_us: 3_759,
        budget_us: 16_683,
        notes: "Validado em duas ROMs distintas de Mega Drive (Streets of Rage 2 e Sonic & \
                Knuckles). Declara quirks 0x60 (CORE_VARIABLE_SIZE e PLATFORM_DEPENDENT).",
    },
    NetplayVerified {
        core_id: "fceumm_libretro",
        library_version: "(SVN) fb919fb",
        tested_on: "2026-12-04",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 13776,
        rollback_us: 1013,
        budget_us: 16639,
        notes: "",
    },
    NetplayVerified {
        core_id: "gearsystem_libretro",
        library_version: "3.9.27-14-g82c7ed2",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 169_134,
        rollback_us: 983,
        budget_us: 16_688,
        notes: "",
    },
    NetplayVerified {
        core_id: "gpsp_libretro",
        library_version: "v1.1.0-5819380",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0dfd,
        quirks: 0x0,
        state_bytes: 425_984,
        rollback_us: 130,
        budget_us: 16_743,
        notes: "Sem X e Y, que o GBA não tem (0x0dfd). Sistema portátil de uma porta local \
                (revezamento por troca de controle ou assistir junto).",
    },
    NetplayVerified {
        core_id: "mesen_libretro",
        library_version: "0.9.9",
        tested_on: "2026-12-04",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 19456,
        rollback_us: 6136,
        budget_us: 16639,
        notes: "",
    },
    NetplayVerified {
        core_id: "nestopia_libretro",
        library_version: "2.0.0 42058b8",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 5_448,
        rollback_us: 3_278,
        budget_us: 16_639,
        notes: "",
    },
    NetplayVerified {
        core_id: "quicknes_libretro",
        library_version: "1.0-WIP 26bb785",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 12_807,
        rollback_us: 129,
        budget_us: 16_667,
        notes: "",
    },
    NetplayVerified {
        core_id: "sameboy_libretro",
        library_version: "1.0.5 90e2899",
        tested_on: "2026-12-04",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 252682,
        rollback_us: 6736,
        budget_us: 16743,
        notes: "O boot sorteia RAM e registradores por processo: os gêmeos só batem com B \
                partindo do estado de A depois do primeiro frame, como o convidado parte \
                do estado do host. Com cartucho MBC3+TIMER, precisa de sameboy_rtc=accurate \
                para o RTC contar por ciclos emulados: no padrão (sync to system clock) o \
                core lê time(NULL) ao vivo e diverge até na fidelidade de 8 frames quando \
                vira o segundo.",
    },
    NetplayVerified {
        core_id: "snes9x_libretro",
        library_version: "1.63 204ea1c",
        tested_on: "2026-12-04",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 823407,
        rollback_us: 1541,
        budget_us: 16639,
        notes: "",
    },
    NetplayVerified {
        core_id: "snes9x2005_plus_libretro",
        library_version: "v1.36 a79dfe9",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 564_520,
        rollback_us: 1_103,
        budget_us: 16_688,
        notes: "",
    },
    NetplayVerified {
        core_id: "snes9x2010_libretro",
        library_version: "1.52.4 82904a9",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 827_918,
        rollback_us: 4_099,
        budget_us: 16_639,
        notes: "",
    },
    NetplayVerified {
        core_id: "stella2014_libretro",
        library_version: "3.9.3 7d1361e",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 549,
        rollback_us: 853,
        budget_us: 16_689,
        notes: "",
    },
    NetplayVerified {
        core_id: "vba_next_libretro",
        library_version: "v1.0.2",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0dfd,
        quirks: 0x0,
        state_bytes: 569_336,
        rollback_us: 3_639,
        budget_us: 16_743,
        notes: "Sem X e Y, que o GBA não tem (0x0dfd). Sistema portátil de uma porta local \
                (revezamento por troca de controle ou assistir junto).",
    },
    NetplayVerified {
        core_id: "vbam_libretro",
        library_version: "2.1.3 115defb",
        tested_on: "2026-12-04",
        machine: "windows-x86_64",
        buttons: 0x0dfd,
        quirks: 0x0,
        state_bytes: 723452,
        rollback_us: 3901,
        budget_us: 16743,
        notes: "Sem X e Y, que o GBA não tem: no glue do core movem estado fora do \
                savestate e os gêmeos com rollback divergem com eles. O orçamento variou \
                com a carga da máquina: 3,9 ms nesta rodada, 8,6 a 23,5 ms em medições \
                isoladas na mesma noite. Com cartucho de RTC no GPIO (S-3511A), o core não \
                tem opção para desacoplar de localtime(time(NULL)): a fidelidade de 8 \
                frames passa dentro do mesmo segundo civil, mas dois processos defasados \
                leem horas diferentes e dependem da ressincronização de estado.",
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

/// Sistema portátil de uma porta só (sem segunda porta local sem cabo link,
/// D224): no netplay o convidado entra na porta 1, que o core ignora, então a
/// partida serve para revezamento ou assistir junto.
pub fn is_single_port_system(system_id: &str) -> bool {
    matches!(
        system_id,
        "gb" | "gbc"
            | "gba"
            | "gamegear"
            | "lynx"
            | "ngp"
            | "wonderswan"
            | "pokemini"
            | "supervision"
            | "megaduck"
            | "vb"
            | "nds"
            | "psp"
            | "pocketstation"
            | "tamagotchi"
            | "handheld_electronic"
            | "arduboy"
    )
}

/// Pelo catálogo (`D224`), diz se o core só atende sistemas de uma porta local
/// (excluindo cores que emulam cabo link entre dois aparelhos).
pub fn core_is_single_port(core_id: &str) -> bool {
    if matches!(core_id, "DoubleCherryGB_libretro" | "tgbdual_libretro") {
        return false;
    }
    let ids = crate::system_ids(core_id);
    !ids.is_empty() && ids.iter().all(|s| is_single_port_system(s))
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
            buttons: 0x0fff,
            quirks: 0,
            state_bytes: 823_407,
            rollback_us: 2_000,
            budget_us: 16_639,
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
    /// O frame headless da re-simulação só existe para core de software.
    #[test]
    fn every_verified_core_is_software() {
        for v in NETPLAY_VERIFIED {
            let entry = crate::CATALOG
                .iter()
                .find(|c| c.id == v.core_id)
                .unwrap_or_else(|| panic!("{} fora do catálogo", v.core_id));
            assert!(
                entry.hw == crate::CoreHw::Software && entry.renderers().is_empty(),
                "{} renderiza por GPU",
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
    /// O harness nunca aperta L2, R2, L3 nem R3 (ids 12 a 15).
    #[test]
    fn verified_buttons_were_all_pressed_by_the_harness() {
        for v in NETPLAY_VERIFIED {
            assert_eq!(v.buttons & !0x0fff, 0, "{}", v.core_id);
        }
    }
    #[test]
    fn verified_rollback_fits_the_frame() {
        for v in NETPLAY_VERIFIED {
            assert!(v.rollback_us <= v.budget_us, "{}", v.core_id);
        }
    }
    #[test]
    fn verified_dates_are_iso() {
        for v in NETPLAY_VERIFIED {
            let b = v.tested_on.as_bytes();
            let ok = b.len() == 10
                && b.iter().enumerate().all(|(i, c)| match i {
                    4 | 7 => *c == b'-',
                    _ => c.is_ascii_digit(),
                });
            assert!(ok, "{}", v.tested_on);
        }
    }
    #[test]
    fn single_port_classification_matches_handheld_cores() {
        assert!(core_is_single_port("sameboy_libretro"));
        assert!(core_is_single_port("vbam_libretro"));
        assert!(core_is_single_port("vba_next_libretro"));
        assert!(core_is_single_port("gpsp_libretro"));
        assert!(!core_is_single_port("snes9x_libretro"));
        assert!(!core_is_single_port("snes9x2005_plus_libretro"));
        assert!(!core_is_single_port("snes9x2010_libretro"));
        assert!(!core_is_single_port("fceumm_libretro"));
        assert!(!core_is_single_port("mesen_libretro"));
        assert!(!core_is_single_port("nestopia_libretro"));
        assert!(!core_is_single_port("quicknes_libretro"));
        assert!(!core_is_single_port("clownmdemu_libretro"));
        assert!(!core_is_single_port("gearsystem_libretro"));
        assert!(!core_is_single_port("stella2014_libretro"));
        assert!(!core_is_single_port("DoubleCherryGB_libretro"));
        assert!(is_single_port_system("gb"));
        assert!(is_single_port_system("gbc"));
        assert!(is_single_port_system("gba"));
        assert!(is_single_port_system("gamegear"));
        assert!(!is_single_port_system("mastersystem"));
        assert!(!is_single_port_system("megadrive"));
        assert!(!is_single_port_system("atari2600"));
        assert!(!is_single_port_system("snes"));
        assert!(!is_single_port_system("nes"));
    }
}
