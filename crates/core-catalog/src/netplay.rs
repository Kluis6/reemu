//! Cores verificados para jogar online (netplay rollback).
//!
//! A lista é dado, não código: cada entrada sai de uma rodada do harness, e
//! o registro é o que passou ali, não uma exigência. Cores são casados por
//! `core_id` (decisão D219): uma `library_version` diferente só gera aviso,
//! nunca bloqueia o netplay.

/// Um core que passou no harness de netplay. Todo campo numérico e de versão é
/// transcrito da linha `VERIFIED` da rodada (`verify_core`); `forced_options`
/// lista opções aplicadas automaticamente na abertura da partida para garantir
/// determinismo (restauradas ao sair), e `notes` traz ressalvas escritas à mão.
/// `library_version` é a versão testada, não uma exigência.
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
    /// Opções `(chave, valor)` forçadas no host antes do handshake (e enviadas
    /// ao convidado em `ApplyOptions`), restauradas nos dois lados ao encerrar.
    pub forced_options: &'static [(&'static str, &'static str)],
    /// Vazio, ou a ressalva escrita à mão.
    pub notes: &'static str,
}

/// Cores verificados. Cada entrada é a linha `VERIFIED` de uma rodada real do
/// harness (`core-loader-desktop/tests/netplay_harness.rs`, teste
/// `verify_core`), mais `forced_options` e `notes`.
///
/// Fora da lista nas rodadas de 2026-12-04 (fontes e commits em
/// `docs/historico.md`):
///
/// - gambatte e mgba passam nos gêmeos sem rollback e na fidelidade de 8
///   frames, mas divergem nos gêmeos com rollback: salvar e restaurar o
///   estado, mesmo sem previsão errada nem frame headless, muda a partida
///   centenas de frames depois. No gambatte, até com a máscara nativa do GB
///   (`0x01fd`); o glue do core zera no `retro_unserialize` os contadores de
///   ritmo de frame (`libretro_samples_count`, `libretro_frames_count`), que
///   decidem quando um `retro_run` repete o quadro sem emular. No mgba, com
///   `0x0dfd` passa em Celeste Classic, mas diverge no frame 600 em Super Mario
///   Advance 4 (veredito dependente da ROM).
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
/// Fora da lista nas rodadas de 2026-12-10 e 2026-12-11:
///
/// - snes9x2005 passa nos gêmeos com rollback, mas falha na fidelidade de 8
///   frames (hash de RAM diverge após salvar, restaurar e re-simular); a
///   variante snes9x2005_plus passa nos gêmeos, na fidelidade e no orçamento
///   em múltiplas ROMs.
/// - mednafen_supafaust, smsplus e fuse divergem nos gêmeos com rollback.
/// - bsnes, bsnes-jg, bsnes_mercury_balanced, bsnes_mercury_accuracy,
///   bsnes2014_balanced, bsnes2014_accuracy, bsnes_cplusplus98, bsnes_hd_beta
///   e snes9x2002 divergem nos gêmeos com rollback; nside_sfc_balanced e
///   rustynes estouram o orçamento de rollback de 4 frames.
/// - gearboy, mednafen_vb, freeintv e o2em falham na fidelidade de 8 frames;
///   handy declara `SINGLE_SESSION` (`0x10`); holani falha ao serializar rewind;
///   irogb, skyemu, race, pokemini, prosystem, freechaf, amiarcadia, prboom,
///   tic80, jaxe, arduous, vaporspec, mame2003, melonds, noods, a5200, hatarib,
///   cap32, puae, puae2021, openmsx, rust_dos, yabause e a família vice_*
///   divergem nos gêmeos com rollback; desmume, desmume2015 e applewin estouram
///   o orçamento de 4 frames; dosbox_pure recusa frame headless.
pub const NETPLAY_VERIFIED: &[NetplayVerified] = &[
    NetplayVerified {
        core_id: "DoubleCherryGB_libretro",
        library_version: "v0.20.0 054a95b",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 121_056,
        rollback_us: 2_481,
        budget_us: 16_743,
        forced_options: &[("dcgb_rtc_use_system_clock", "Off")],
        notes: "Emula até dois Game Boys ligados por cabo Link (dcgb_emulated_gameboys=2 nas \
                opções do core) e desliga dcgb_rtc_use_system_clock durante a partida para \
                evitar leitura do relógio civil.",
    },
    NetplayVerified {
        core_id: "ardens_libretro",
        library_version: "v0.25.15",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 16_870_169,
        rollback_us: 1_575,
        budget_us: 16_667,
        forced_options: &[],
        notes: "Sistema portátil de uma porta local (revezamento por troca de controle ou \
                assistir junto).",
    },
    NetplayVerified {
        core_id: "bsnes2014_performance_libretro",
        library_version: "v094 (Performance) 3c1394e",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 322_989,
        rollback_us: 11_934,
        budget_us: 16_639,
        forced_options: &[],
        notes: "Validado em duas ROMs distintas de Super Nintendo.",
    },
    NetplayVerified {
        core_id: "bsnes_mercury_performance_libretro",
        library_version: "v094 (Performance) 79d7f9d",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 322_989,
        rollback_us: 11_006,
        budget_us: 16_639,
        forced_options: &[],
        notes: "Validado em duas ROMs distintas de Super Nintendo.",
    },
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
        forced_options: &[],
        notes: "Validado em duas ROMs distintas de Mega Drive (Streets of Rage 2 e Sonic & \
                Knuckles). Declara quirks 0x60 (CORE_VARIABLE_SIZE e PLATFORM_DEPENDENT).",
    },
    NetplayVerified {
        core_id: "fbneo_libretro",
        library_version: "v1.0.0.03 261210 GIT7d4e059",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x20,
        state_bytes: 139_558,
        rollback_us: 979,
        budget_us: 16_667,
        forced_options: &[],
        notes: "Validado em duas placas distintas de Arcade (Bally Midway Z80 e Videa M6809). \
                Declara quirk 0x20 (CORE_VARIABLE_SIZE); ambos os lados devem usar o mesmo \
                romset e BIOS quando exigida pela placa (ex.: Neo Geo).",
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
        forced_options: &[],
        notes: "",
    },
    NetplayVerified {
        core_id: "gametank_libretro",
        library_version: "1.0.3 b9d0436",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 659_635,
        rollback_us: 1_506,
        budget_us: 16_667,
        forced_options: &[],
        notes: "",
    },
    NetplayVerified {
        core_id: "geargrafx_libretro",
        library_version: "d86e625",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 173_346,
        rollback_us: 4_929,
        budget_us: 16_652,
        forced_options: &[],
        notes: "Validado em PC Engine e SuperGrafx.",
    },
    NetplayVerified {
        core_id: "gearlynx_libretro",
        library_version: "1.2.41-14-g04ce694",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 98_900,
        rollback_us: 90,
        budget_us: 16_695,
        forced_options: &[],
        notes: "Sistema portátil de uma porta local (revezamento por troca de controle ou \
                assistir junto).",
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
        forced_options: &[],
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
        forced_options: &[],
        notes: "Sem X e Y, que o GBA não tem (0x0dfd). Sistema portátil de uma porta local \
                (revezamento por troca de controle ou assistir junto).",
    },
    NetplayVerified {
        core_id: "mame2003_plus_libretro",
        library_version: " b1ea28e",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 176_063,
        rollback_us: 1_181,
        budget_us: 16_667,
        forced_options: &[],
        notes: "Validado em duas placas distintas de Arcade (Williams M6809 e Bally Midway Z80). \
                Ambos os lados devem usar o mesmo romset 0.78+.",
    },
    NetplayVerified {
        core_id: "mednafen_gba_libretro",
        library_version: "v0.9.36 b158166",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0dfd,
        quirks: 0x0,
        state_bytes: 571_450,
        rollback_us: 4_570,
        budget_us: 16_742,
        forced_options: &[],
        notes: "Sem X e Y, que o GBA não tem (0x0dfd). Validado em duas ROMs distintas de GBA. \
                Sistema portátil de uma porta local (revezamento por troca de controle ou \
                assistir junto).",
    },
    NetplayVerified {
        core_id: "mednafen_lynx_libretro",
        library_version: "v1.24.0 fcdefcf",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 138_099,
        rollback_us: 1_106,
        budget_us: 13_333,
        forced_options: &[],
        notes: "Sistema portátil de uma porta local (revezamento por troca de controle ou \
                assistir junto).",
    },
    NetplayVerified {
        core_id: "mednafen_ngp_libretro",
        library_version: "v1.29.0.0 a50d5ac",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 31_743,
        rollback_us: 2_599,
        budget_us: 16_598,
        forced_options: &[],
        notes: "Sistema portátil de uma porta local (revezamento por troca de controle ou \
                assistir junto).",
    },
    NetplayVerified {
        core_id: "mednafen_pce_fast_libretro",
        library_version: "v1.31.0.0",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 80_586,
        rollback_us: 1_389,
        budget_us: 16_717,
        forced_options: &[],
        notes: "Validado em duas ROMs distintas de PC Engine.",
    },
    NetplayVerified {
        core_id: "mednafen_pce_libretro",
        library_version: "v1.29.0 974fe08",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 83_523,
        rollback_us: 4_520,
        budget_us: 16_715,
        forced_options: &[],
        notes: "",
    },
    NetplayVerified {
        core_id: "mednafen_psx_libretro",
        library_version: "0.9.44.1 f7878da",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x4,
        state_bytes: 3_759_348,
        rollback_us: 13_044,
        budget_us: 16_683,
        forced_options: &[],
        notes: "Declara quirk 0x4 (MUST_INITIALIZE). Ambos os lados devem usar a mesma revisão \
                de BIOS de PlayStation; a transferência temporária de ROM respeita o limite de \
                64 MiB.",
    },
    NetplayVerified {
        core_id: "mednafen_supergrafx_libretro",
        library_version: "v1.29.0 9c11dcd",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 80_442,
        rollback_us: 1_691,
        budget_us: 16_717,
        forced_options: &[],
        notes: "",
    },
    NetplayVerified {
        core_id: "mednafen_wswan_libretro",
        library_version: "v0.9.35.1 4b01295",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 86_923,
        rollback_us: 1_656,
        budget_us: 16_563,
        forced_options: &[],
        notes: "Sistema portátil de uma porta local (revezamento por troca de controle ou \
                assistir junto).",
    },
    NetplayVerified {
        core_id: "mesen-s_libretro",
        library_version: "0.4.0",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 538_624,
        rollback_us: 13_595,
        budget_us: 16_639,
        forced_options: &[],
        notes: "Validado em Super Nintendo e Game Boy.",
    },
    NetplayVerified {
        core_id: "mesen2_libretro",
        library_version: "2.0.0",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 17_408,
        rollback_us: 9_689,
        budget_us: 16_639,
        forced_options: &[],
        notes: "Validado dentro do orçamento de 1 frame em sistemas de 8 bits (duas ROMs de \
                NES). Em jogos de SNES com emulação de ciclo completo, um rollback de 4 frames \
                pode ultrapassar 16,6 ms (prefira snes9x, mesen-s ou bsnes_mercury_performance \
                no SNES).",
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
        forced_options: &[],
        notes: "",
    },
    NetplayVerified {
        core_id: "meteor_libretro",
        library_version: "v1.4 9ea6c35",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0dfd,
        quirks: 0x0,
        state_bytes: 530_955,
        rollback_us: 6_823,
        budget_us: 16_743,
        forced_options: &[],
        notes: "Sem X e Y, que o GBA não tem (0x0dfd). Validado em duas ROMs distintas de GBA. \
                Sistema portátil de uma porta local (revezamento por troca de controle ou \
                assistir junto).",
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
        forced_options: &[],
        notes: "",
    },
    NetplayVerified {
        core_id: "pcsx_rearmed_libretro",
        library_version: "r26 7392607",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 4_456_448,
        rollback_us: 3_716,
        budget_us: 16_667,
        forced_options: &[],
        notes: "Ambos os lados devem usar a mesma BIOS de PlayStation (ou o HLE embutido); \
                a transferência temporária de ROM respeita o limite de 64 MiB.",
    },
    NetplayVerified {
        core_id: "potator_libretro",
        library_version: "1.0.5  227c5f6",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 24_822,
        rollback_us: 781,
        budget_us: 16_667,
        forced_options: &[],
        notes: "Sistema portátil de uma porta local (revezamento por troca de controle ou \
                assistir junto).",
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
        forced_options: &[],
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
        forced_options: &[("sameboy_rtc", "accurate")],
        notes: "O boot sorteia RAM e registradores por processo: os gêmeos só batem com B \
                partindo do estado de A depois do primeiro frame, como o convidado parte \
                do estado do host. A partida força sameboy_rtc=accurate para que cartuchos \
                MBC3+TIMER contem o RTC por ciclos emulados em vez de time(NULL).",
    },
    NetplayVerified {
        core_id: "sameduck_libretro",
        library_version: "0.13.6 040e19c",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 100_590,
        rollback_us: 4_373,
        budget_us: 16_743,
        forced_options: &[],
        notes: "Sistema portátil de uma porta local (revezamento por troca de controle ou \
                assistir junto).",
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
        forced_options: &[],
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
        forced_options: &[],
        notes: "",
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
        forced_options: &[],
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
        forced_options: &[],
        notes: "",
    },
    NetplayVerified {
        core_id: "tamalibretro_libretro",
        library_version: "git ea8dd61",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 4_150,
        rollback_us: 217,
        budget_us: 16_667,
        forced_options: &[],
        notes: "Sistema portátil de uma porta local (revezamento por troca de controle ou \
                assistir junto).",
    },
    NetplayVerified {
        core_id: "tgbdual_libretro",
        library_version: "v0.8.3 0392c9c",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 55_798,
        rollback_us: 1_632,
        budget_us: 16_743,
        forced_options: &[],
        notes: "Emula dois Game Boys ligados por cabo Link (tgbdual_gblink_enable=enabled \
                por padrão no ReEmu): P1 controla o Game Boy #1 e P2 controla o Game Boy #2.",
    },
    NetplayVerified {
        core_id: "tia_libretro",
        library_version: "20+6ae5bf9",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 68_442,
        rollback_us: 13_423,
        budget_us: 16_667,
        forced_options: &[],
        notes: "",
    },
    NetplayVerified {
        core_id: "uzem_libretro",
        library_version: "v2.0",
        tested_on: "2026-12-10",
        machine: "windows-x86_64",
        buttons: 0x0fff,
        quirks: 0x0,
        state_bytes: 4_432,
        rollback_us: 8_902,
        budget_us: 16_683,
        forced_options: &[],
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
        forced_options: &[],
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
        forced_options: &[],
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

/// Diz se a combinação `(core_id, system_id)` é certificada para jogar online.
///
/// Alguns cores multi-sistema em [`NETPLAY_VERIFIED`] também abrem mídias de
/// disco óptico que não passaram pelo harness `verify_core` (por exemplo
/// `clownmdemu_libretro` em `"segacd"`, `mesen2_libretro` e
/// `mednafen_pce_fast_libretro` em `"pcenginecd"`, `fbneo_libretro` em
/// `"neogeocd"`, ou o balde `"disc"` sem plataforma identificada). Entre os
/// sistemas de disco óptico, somente `"psx"` foi certificado nos cores
/// `pcsx_rearmed_libretro` e `mednafen_psx_libretro`.
pub fn is_netplay_system_supported(core_id: &str, system_id: &str) -> bool {
    if netplay_verified(core_id).is_none() {
        return false;
    }
    match system_id.trim().to_ascii_lowercase().as_str() {
        "segacd" | "pcenginecd" | "neogeocd" | "disc" | "saturn" | "dreamcast" | "3do" | "pcfx"
        | "cdi" | "ps2" | "gamecube" | "wii" => false,
        "psx" => matches!(core_id, "pcsx_rearmed_libretro" | "mednafen_psx_libretro"),
        _ => true,
    }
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
            forced_options: &[],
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
    fn verified_table_is_sorted_and_unique() {
        assert_eq!(NETPLAY_VERIFIED.len(), 41);
        for pair in NETPLAY_VERIFIED.windows(2) {
            assert!(
                pair[0].core_id < pair[1].core_id,
                "ordem inválida ou duplicata: {} vs {}",
                pair[0].core_id,
                pair[1].core_id
            );
        }
    }
    #[test]
    fn forced_options_are_well_formed() {
        for v in NETPLAY_VERIFIED {
            for (key, val) in v.forced_options {
                assert!(!key.is_empty(), "{}", v.core_id);
                assert!(!val.is_empty(), "{}", v.core_id);
            }
        }
        assert_eq!(
            netplay_verified("sameboy_libretro")
                .map(|v| v.forced_options)
                .unwrap_or_default(),
            &[("sameboy_rtc", "accurate")]
        );
        assert_eq!(
            netplay_verified("DoubleCherryGB_libretro")
                .map(|v| v.forced_options)
                .unwrap_or_default(),
            &[("dcgb_rtc_use_system_clock", "Off")]
        );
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
        for handheld in [
            "sameboy_libretro",
            "vbam_libretro",
            "vba_next_libretro",
            "gpsp_libretro",
            "mednafen_gba_libretro",
            "meteor_libretro",
            "mednafen_wswan_libretro",
            "mednafen_ngp_libretro",
            "mednafen_lynx_libretro",
            "gearlynx_libretro",
            "potator_libretro",
            "sameduck_libretro",
            "ardens_libretro",
            "tamalibretro_libretro",
        ] {
            assert!(core_is_single_port(handheld), "{handheld}");
        }
        for multi_port in [
            "snes9x_libretro",
            "snes9x2005_plus_libretro",
            "snes9x2010_libretro",
            "bsnes_mercury_performance_libretro",
            "bsnes2014_performance_libretro",
            "mesen-s_libretro",
            "mesen2_libretro",
            "fceumm_libretro",
            "mesen_libretro",
            "nestopia_libretro",
            "quicknes_libretro",
            "clownmdemu_libretro",
            "gearsystem_libretro",
            "stella2014_libretro",
            "tia_libretro",
            "DoubleCherryGB_libretro",
            "tgbdual_libretro",
            "fbneo_libretro",
            "mame2003_plus_libretro",
            "pcsx_rearmed_libretro",
            "mednafen_psx_libretro",
            "mednafen_pce_fast_libretro",
            "mednafen_pce_libretro",
            "mednafen_supergrafx_libretro",
            "geargrafx_libretro",
            "gametank_libretro",
            "uzem_libretro",
        ] {
            assert!(!core_is_single_port(multi_port), "{multi_port}");
        }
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

    #[test]
    fn system_gate_rejects_unverified_disc_systems_even_on_multi_system_cores() {
        assert!(is_netplay_system_supported(
            "clownmdemu_libretro",
            "megadrive"
        ));
        assert!(!is_netplay_system_supported(
            "clownmdemu_libretro",
            "segacd"
        ));
        assert!(!is_netplay_system_supported("clownmdemu_libretro", "disc"));

        assert!(is_netplay_system_supported("mesen2_libretro", "nes"));
        assert!(is_netplay_system_supported("mesen2_libretro", "pcengine"));
        assert!(!is_netplay_system_supported(
            "mesen2_libretro",
            "pcenginecd"
        ));

        assert!(is_netplay_system_supported(
            "mednafen_pce_fast_libretro",
            "pcengine"
        ));
        assert!(!is_netplay_system_supported(
            "mednafen_pce_fast_libretro",
            "pcenginecd"
        ));

        assert!(is_netplay_system_supported("fbneo_libretro", "arcade"));
        assert!(!is_netplay_system_supported("fbneo_libretro", "neogeocd"));

        assert!(is_netplay_system_supported("pcsx_rearmed_libretro", "psx"));
        assert!(is_netplay_system_supported("mednafen_psx_libretro", "psx"));
        assert!(!is_netplay_system_supported(
            "pcsx_rearmed_libretro",
            "disc"
        ));
        assert!(!is_netplay_system_supported("clownmdemu_libretro", "psx"));
        assert!(!is_netplay_system_supported("mgba_libretro", "gba"));
    }
}
