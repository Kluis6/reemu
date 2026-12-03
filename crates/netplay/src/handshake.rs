//! Mensagens do handshake da sessão e as regras de compatibilidade entre
//! host e convidado: o que precisa bater para a partida rodar em lockstep.

use crate::session::Role;
use serde::{Deserialize, Serialize};

/// Cópias dos bits de `domain::core_loader::serialization_quirk` (a crate não
/// depende de `domain`); um teste de deriva em plano posterior os compara.
pub const INCOMPLETE: u64 = 1 << 0;
pub const MUST_INITIALIZE: u64 = 1 << 1;
pub const CORE_VARIABLE_SIZE: u64 = 1 << 2;
pub const SINGLE_SESSION: u64 = 1 << 4;
pub const ENDIAN_DEPENDENT: u64 = 1 << 5;
pub const PLATFORM_DEPENDENT: u64 = 1 << 6;

/// Aviso quando só a versão da biblioteca do core difere.
pub const VERSION_WARNING: &str =
    "versões diferentes do core; se o jogo divergir, a partida ressincroniza";

/// Tolerância absoluta para comparar fps e taxa de áudio.
const TIMING_EPSILON: f64 = 1e-6;

/// Primeira mensagem de cada lado: identifica o ambiente e o core.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Hello {
    pub protocol_version: u8,
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub core_id: String,
    pub library_version: String,
    pub serialization_quirks: u64,
    pub state_size: u32,
    pub fps: f64,
    pub sample_rate: f64,
    pub role: Role,
}

/// Descrição do conteúdo (ROM e BIOS) que o host vai rodar.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Manifest {
    pub system: String,
    pub rom_size: u64,
    pub crc32: u32,
    pub md5: String,
    pub sha1: Option<String>,
    /// Pares (nome, md5) de cada BIOS exigida.
    pub bios: Vec<(String, String)>,
    pub rom_offer: bool,
}

/// Resultado de um handshake compatível.
#[derive(Debug, PartialEq)]
pub struct Compat {
    pub version_warning: Option<String>,
}

/// Motivo da recusa.
#[derive(Debug, PartialEq, thiserror::Error)]
pub enum Incompatible {
    #[error("protocolo {remote} (local {local}): atualize o ReEmu")]
    Protocol { local: u8, remote: u8 },
    #[error("core diferente: {0}")]
    Core(String),
    #[error("savestate do core não serve para netplay")]
    Quirks,
    #[error("sistemas diferentes: {0}")]
    Platform(String),
    #[error("fps ou taxa de áudio diferentes")]
    Timing,
    #[error("ROM diferente")]
    Content,
    #[error("BIOS diferente: {0}")]
    Bios(String),
}

/// Confere os dois `Hello`, na ordem: protocolo, core, quirks, sistema,
/// arquitetura, timing; versão da biblioteca diferente só avisa.
pub fn check_hello(local: &Hello, remote: &Hello) -> Result<Compat, Incompatible> {
    if local.protocol_version != remote.protocol_version {
        return Err(Incompatible::Protocol {
            local: local.protocol_version,
            remote: remote.protocol_version,
        });
    }
    if local.core_id != remote.core_id {
        return Err(Incompatible::Core(format!(
            "{} / {}",
            local.core_id, remote.core_id
        )));
    }
    let quirks = local.serialization_quirks | remote.serialization_quirks;
    if quirks & (INCOMPLETE | SINGLE_SESSION) != 0 {
        return Err(Incompatible::Quirks);
    }
    if local.os != remote.os {
        return Err(Incompatible::Platform(format!(
            "{} / {}",
            local.os, remote.os
        )));
    }
    if quirks & (PLATFORM_DEPENDENT | ENDIAN_DEPENDENT) != 0 && local.arch != remote.arch {
        return Err(Incompatible::Platform(format!(
            "{} / {}",
            local.arch, remote.arch
        )));
    }
    if (local.fps - remote.fps).abs() > TIMING_EPSILON
        || (local.sample_rate - remote.sample_rate).abs() > TIMING_EPSILON
    {
        return Err(Incompatible::Timing);
    }
    if local.library_version != remote.library_version {
        return Ok(Compat {
            version_warning: Some(VERSION_WARNING.into()),
        });
    }
    Ok(Compat {
        version_warning: None,
    })
}

/// `found` é o que o convidado achou no índice dele para o manifesto do host;
/// `None` = não tem a ROM.
pub fn check_manifest(host: &Manifest, found: Option<&Manifest>) -> Result<(), Incompatible> {
    let Some(found) = found else {
        return Err(Incompatible::Content);
    };
    if host.md5 != found.md5 {
        return Err(Incompatible::Content);
    }
    if let (Some(a), Some(b)) = (&host.sha1, &found.sha1) {
        if a != b {
            return Err(Incompatible::Content);
        }
    }
    // BIOS como conjunto de (nome, md5): a ordem não importa; o primeiro
    // item divergente, com o lado do host na frente, dá o nome.
    let missing = host
        .bios
        .iter()
        .find(|e| !found.bios.contains(e))
        .or_else(|| found.bios.iter().find(|e| !host.bios.contains(e)));
    if let Some((name, _)) = missing {
        return Err(Incompatible::Bios(name.clone()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(role: Role) -> Hello {
        Hello {
            protocol_version: 1,
            app_version: "1.0.0".into(),
            os: "windows".into(),
            arch: "x86_64".into(),
            core_id: "snes9x".into(),
            library_version: "1.62".into(),
            serialization_quirks: 0,
            state_size: 1024,
            fps: 60.0988,
            sample_rate: 32040.0,
            role,
        }
    }

    fn pair() -> (Hello, Hello) {
        (hello(Role::Host), hello(Role::Guest))
    }

    fn manifest() -> Manifest {
        Manifest {
            system: "snes".into(),
            rom_size: 524_288,
            crc32: 0xDEAD_BEEF,
            md5: "aaaa".into(),
            sha1: Some("bbbb".into()),
            bios: vec![("a.bin".into(), "1".into()), ("b.bin".into(), "2".into())],
            rom_offer: false,
        }
    }

    #[test]
    fn protocol_mismatch_is_refused() {
        let (a, mut b) = pair();
        b.protocol_version = 2;
        assert_eq!(
            check_hello(&a, &b),
            Err(Incompatible::Protocol {
                local: 1,
                remote: 2
            })
        );
    }

    #[test]
    fn different_core_is_refused() {
        let (a, mut b) = pair();
        b.core_id = "bsnes".into();
        assert!(matches!(check_hello(&a, &b), Err(Incompatible::Core(_))));
    }

    #[test]
    fn incomplete_or_single_session_quirks_refuse() {
        for bit in [INCOMPLETE, SINGLE_SESSION] {
            let (mut a, b) = pair();
            a.serialization_quirks = bit;
            assert_eq!(check_hello(&a, &b), Err(Incompatible::Quirks));
            let (a, mut b) = pair();
            b.serialization_quirks = bit;
            assert_eq!(check_hello(&a, &b), Err(Incompatible::Quirks));
        }
        let (mut a, b) = pair();
        a.serialization_quirks = MUST_INITIALIZE | CORE_VARIABLE_SIZE;
        assert!(check_hello(&a, &b).is_ok());
    }

    #[test]
    fn different_os_is_refused_in_v1() {
        let (a, mut b) = pair();
        b.os = "linux".into();
        assert!(matches!(
            check_hello(&a, &b),
            Err(Incompatible::Platform(_))
        ));
    }

    #[test]
    fn different_arch_is_refused_only_with_platform_quirks() {
        let (a, mut b) = pair();
        b.arch = "aarch64".into();
        assert!(check_hello(&a, &b).is_ok());
        for bit in [PLATFORM_DEPENDENT, ENDIAN_DEPENDENT] {
            let (mut a, mut b) = pair();
            b.arch = "aarch64".into();
            a.serialization_quirks = bit;
            assert!(matches!(
                check_hello(&a, &b),
                Err(Incompatible::Platform(_))
            ));
            a.serialization_quirks = 0;
            b.serialization_quirks = bit;
            assert!(matches!(
                check_hello(&a, &b),
                Err(Incompatible::Platform(_))
            ));
        }
    }

    #[test]
    fn different_timing_is_refused() {
        let (a, mut b) = pair();
        b.fps = 50.0;
        assert_eq!(check_hello(&a, &b), Err(Incompatible::Timing));
        let (a, mut b) = pair();
        b.sample_rate = 44100.0;
        assert_eq!(check_hello(&a, &b), Err(Incompatible::Timing));
        let (a, mut b) = pair();
        b.fps += 1e-9;
        assert!(check_hello(&a, &b).is_ok());
    }

    #[test]
    fn different_library_version_only_warns() {
        let (a, mut b) = pair();
        b.library_version = "1.63".into();
        assert_eq!(
            check_hello(&a, &b),
            Ok(Compat {
                version_warning: Some(VERSION_WARNING.into())
            })
        );
    }

    #[test]
    fn identical_hellos_are_compatible_without_warning() {
        let (a, b) = pair();
        assert_eq!(
            check_hello(&a, &b),
            Ok(Compat {
                version_warning: None
            })
        );
    }

    #[test]
    fn missing_rom_is_content_mismatch() {
        assert_eq!(
            check_manifest(&manifest(), None),
            Err(Incompatible::Content)
        );
    }

    #[test]
    fn md5_decides_the_content() {
        let host = manifest();
        let mut other = manifest();
        other.crc32 = 1;
        other.rom_size = 1;
        assert_eq!(check_manifest(&host, Some(&other)), Ok(()));
        other.sha1 = None;
        assert_eq!(check_manifest(&host, Some(&other)), Ok(()));
        other.sha1 = Some("cccc".into());
        assert_eq!(
            check_manifest(&host, Some(&other)),
            Err(Incompatible::Content)
        );
        other.sha1 = host.sha1.clone();
        other.md5 = "zzzz".into();
        assert_eq!(
            check_manifest(&host, Some(&other)),
            Err(Incompatible::Content)
        );
    }

    #[test]
    fn bios_lists_compare_as_sets() {
        let host = manifest();
        let mut other = manifest();
        other.bios.reverse();
        assert_eq!(check_manifest(&host, Some(&other)), Ok(()));
        other.bios[0].1 = "9".into();
        assert!(matches!(
            check_manifest(&host, Some(&other)),
            Err(Incompatible::Bios(_))
        ));
        let mut missing = manifest();
        missing.bios.pop();
        assert_eq!(
            check_manifest(&host, Some(&missing)),
            Err(Incompatible::Bios("b.bin".into()))
        );
    }
}
