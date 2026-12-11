//! Ajudantes do anfitrião de netplay que não tocam o core nem o link: o que
//! cruza o fio (o `Hello`, o manifesto, o estado empacotado) e as contas puras
//! da partida. Saíram de `netplay.rs`. Os candidatos de rede são do
//! `netplay-transport` (`candidates::parse_candidates`).

use super::NetplayConfig;
use core_ipc::NetplayEvent;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use library_scan::FileRomHasher;
use netplay::handshake::{Hello, Manifest};
use netplay::proto::Control;
use netplay::{Frame, Notice, Role, State, PROTOCOL_VERSION};
use netplay_link::MAX_CONTROL_BYTES;
use std::io::{self, Read, Write};
use std::path::Path;

/// Período de frame usado quando o fps da config não serve (60 fps).
const FALLBACK_FRAME_US: u32 = 16_667;

/// Custo de um controle guardado no portão: o tamanho dele no fio, nunca
/// menos que o lugar que ele ocupa na fila. Sem o piso, um `InputDelay` (3 B
/// no fio) contaria quase nada, e milhões deles passariam do teto em memória
/// sem passar do teto em bytes.
pub(super) fn held_cost(wire_len: usize) -> usize {
    wire_len.max(std::mem::size_of::<Control>())
}

/// O frame de `REEMU_NETPLAY_TEST_DROP_AFTER`; espaços em volta não contam.
pub(super) fn parse_drop_after(raw: &str) -> Option<Frame> {
    raw.trim().parse().ok()
}

/// Já passou do handshake e ainda não acabou.
pub(super) fn in_match(state: &State) -> bool {
    matches!(
        state,
        State::Running | State::Stalled | State::Paused | State::Resyncing
    )
}

/// D203: o host na porta 0 (a porta 1 do jogo), o convidado na 1.
pub(super) fn port_for(role: Role) -> usize {
    match role {
        Role::Host => 0,
        Role::Guest => 1,
    }
}

/// Período nominal do frame, em microssegundos.
pub(super) fn frame_us(fps: f64) -> u32 {
    if fps.is_finite() && fps > 0.0 {
        (1_000_000.0 / fps).round() as u32
    } else {
        FALLBACK_FRAME_US
    }
}

/// Aviso do motor → evento ao pai. `Unstable` e `Stable` não têm evento: o pai
/// lê `silent_us` nos `Stats`. `InputDelay` também não: o atraso vai nos
/// `Stats`. `VersionWarning` vai ao log (o lobby compara as versões antes).
pub(super) fn event_for(notice: Notice) -> Option<NetplayEvent> {
    match notice {
        Notice::Stalled => Some(NetplayEvent::Stalled(true)),
        Notice::Resumed => Some(NetplayEvent::Stalled(false)),
        Notice::Desync { frame } => Some(NetplayEvent::Desync { frame }),
        Notice::Resynced { .. } => Some(NetplayEvent::Resynced),
        Notice::PeerPaused { .. } => Some(NetplayEvent::PeerPaused(true)),
        Notice::PeerResumed => Some(NetplayEvent::PeerPaused(false)),
        Notice::SidesSwapped { local_port } => Some(NetplayEvent::SidesSwapped { local_port }),
        Notice::Unstable { silent_us } => {
            log::info!("netplay: {silent_us} µs sem pacote do outro jogador");
            None
        }
        Notice::Stable => None,
        Notice::InputDelay(frames) => {
            log::info!("netplay: atraso de input em {frames} frames");
            None
        }
        Notice::VersionWarning { local, remote } => {
            log::warn!("netplay: versões do core diferentes (local {local}, outro {remote})");
            None
        }
    }
}

/// O `Hello` deste lado: identidade do core e do app, timing e papel.
pub fn hello_for(cfg: &NetplayConfig, state_size: u32) -> Hello {
    Hello {
        protocol_version: PROTOCOL_VERSION,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        core_id: cfg.core_id.clone(),
        library_version: cfg.library_version.clone(),
        serialization_quirks: cfg.quirks,
        state_size,
        fps: cfg.fps,
        sample_rate: cfg.sample_rate,
        role: cfg.role,
    }
}

/// Manifesto do conteúdo aberto: hashes da ROM e as BIOS obrigatórias do
/// sistema (`bios_files_for_system`, só `required`) presentes em `system_dir`,
/// como (`[subpasta/]nome`, md5 do arquivo). BIOS obrigatória ausente fica de
/// fora: se o outro lado tiver, o handshake recusa pelo nome dela. Entrada
/// "qualquer um destes" vale pelo primeiro arquivo presente. Sem oferta de
/// ROM (D221, plano 4).
pub fn manifest_for(cfg: &NetplayConfig) -> io::Result<Manifest> {
    let rom = FileRomHasher::hash_file(&cfg.rom_path)?;
    let crc32 = u32::from_str_radix(&rom.crc32, 16)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut bios = Vec::new();
    for file in domain::bios::bios_files_for_system(&cfg.system) {
        if !file.required {
            continue;
        }
        let dir = file
            .subfolder
            .map_or_else(|| cfg.system_dir.clone(), |sub| cfg.system_dir.join(sub));
        let candidates: Vec<&str> = if file.any_of.is_empty() {
            vec![file.filename]
        } else {
            file.any_of.iter().map(|(name, _)| *name).collect()
        };
        let Some(name) = candidates.into_iter().find(|name| dir.join(name).is_file()) else {
            continue;
        };
        let label = file
            .subfolder
            .map_or_else(|| name.to_string(), |sub| format!("{sub}/{name}"));
        bios.push((label, md5_of(&dir.join(name))?));
    }
    let file_len = std::fs::metadata(&cfg.rom_path)
        .map(|m| m.len())
        .unwrap_or(u64::MAX);
    Ok(Manifest {
        system: cfg.system.clone(),
        rom_size: rom.size,
        crc32,
        md5: rom.md5,
        sha1: Some(rom.sha1),
        bios,
        rom_offer: cfg.rom_offer
            && rom.size > 0
            && rom.size <= netplay::MAX_ROM_OFFER_BYTES
            && file_len <= netplay::MAX_ROM_OFFER_BYTES,
    })
}

/// Lê os bytes brutos da ROM do host para envio ao convidado, respeitando
/// [`netplay::MAX_ROM_OFFER_BYTES`] e conferindo que os hashes batem com o
/// `manifest` anunciado.
pub fn read_offered_rom(path: &str, manifest: &Manifest) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("não deu para abrir a ROM: {e}"))?;
    let limit = netplay::MAX_ROM_OFFER_BYTES.saturating_add(1);
    let mut bytes = Vec::new();
    file.take(limit)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("não deu para ler a ROM: {e}"))?;
    verify_offered_rom(&bytes, manifest)?;
    Ok(bytes)
}

/// Confere tamanho bruto (<= 64 MiB) e os três hashes (`crc32`, `md5`, `sha1`,
/// mais `rom_size` sem cabeçalho iNES) de uma ROM recebida contra o `manifest`.
pub fn verify_offered_rom(bytes: &[u8], manifest: &Manifest) -> Result<(), String> {
    if bytes.is_empty() || bytes.len() as u64 > netplay::MAX_ROM_OFFER_BYTES {
        return Err("tamanho da ROM fora do limite de 64 MiB".into());
    }
    let hashes = FileRomHasher::hash_reader(io::Cursor::new(bytes), "rom")
        .map_err(|e| format!("falha ao calcular hash da ROM: {e}"))?;
    let crc32 =
        u32::from_str_radix(&hashes.crc32, 16).map_err(|e| format!("CRC32 inválido: {e}"))?;
    if hashes.size != manifest.rom_size
        || crc32 != manifest.crc32
        || !hashes.md5.eq_ignore_ascii_case(&manifest.md5)
    {
        return Err("a ROM recebida não confere com o manifesto do host".into());
    }
    if let Some(expected_sha1) = manifest.sha1.as_deref() {
        if !hashes.sha1.eq_ignore_ascii_case(expected_sha1) {
            return Err("o SHA-1 da ROM recebida não confere com o manifesto".into());
        }
    }
    Ok(())
}

/// Manifesto vazio do `NeedsLoad` que o filho manda quando o `NetplayPrepare`
/// chega sem jogo aberto. O fluxo com oferta de ROM (plano 4) preenche.
pub fn empty_manifest() -> Manifest {
    Manifest {
        system: String::new(),
        rom_size: 0,
        crc32: 0,
        md5: String::new(),
        sha1: None,
        bios: Vec::new(),
        rom_offer: false,
    }
}

fn md5_of(path: &Path) -> io::Result<String> {
    let path = path.to_str().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "caminho da BIOS não é UTF-8")
    })?;
    Ok(FileRomHasher::hash_file(path)?.md5)
}

/// `[u32 LE tamanho do estado][estado][SRAM]`, comprimido com Deflate (nível
/// padrão). Sem SRAM, o pacote termina no estado.
pub fn pack_initial(state: &[u8], sram: Option<&[u8]>) -> Vec<u8> {
    let sram = sram.unwrap_or_default();
    // Estado acima de 4 GiB não existe (o teto do controle é 64 MiB); se
    // existisse, o tamanho errado faria o outro lado recusar o pacote.
    let len = u32::try_from(state.len()).unwrap_or(u32::MAX);
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
    let packed = enc
        .write_all(&len.to_le_bytes())
        .and_then(|()| enc.write_all(state))
        .and_then(|()| enc.write_all(sram))
        .and_then(|()| enc.finish());
    match packed {
        Ok(bytes) => bytes,
        Err(e) => {
            // Escrever num `Vec` não falha; se falhasse, o pacote vazio seria
            // recusado do outro lado com erro, nunca carregado.
            log::error!("netplay: Deflate do estado falhou: {e}");
            Vec::new()
        }
    }
}

/// Desfaz [`pack_initial`]. Recusa o que infla além de [`MAX_CONTROL_BYTES`],
/// o Deflate corrompido ou cortado e o tamanho declarado maior que o que veio.
pub fn unpack_initial(bytes: &[u8]) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    unpack_capped(bytes, MAX_CONTROL_BYTES)
}

fn unpack_capped(bytes: &[u8], cap: usize) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    let mut raw = Vec::new();
    let limit = u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1);
    DeflateDecoder::new(bytes)
        .take(limit)
        .read_to_end(&mut raw)
        .map_err(|e| format!("Deflate inválido: {e}"))?;
    if raw.len() > cap {
        return Err(format!("o estado inflado passa de {cap} bytes"));
    }
    let Some(&[a, b, c, d]) = raw.get(..4) else {
        return Err("o estado não traz o tamanho".into());
    };
    let len = u32::from_le_bytes([a, b, c, d]) as usize;
    let end = 4usize
        .checked_add(len)
        .filter(|&end| end <= raw.len())
        .ok_or_else(|| format!("o estado declara {len} bytes e traz {}", raw.len() - 4))?;
    let sram = raw.split_off(end);
    raw.drain(..4);
    Ok((raw, (!sram.is_empty()).then_some(sram)))
}

/// Input local para o motor: só os botões verificados do core (R1), com os
/// bits 16 a 31 zerados (D203).
pub fn mask_input(mask: u16, buttons: u16) -> u32 {
    u32::from(mask & buttons)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netplay::tests::cfg;

    /// Deflate de bytes crus, para montar pacotes que o `pack_initial` não monta.
    fn deflate(raw: &[u8]) -> Vec<u8> {
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(raw).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn initial_state_packs_and_unpacks_with_and_without_sram() {
        let state: Vec<u8> = (0..1_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let sram: Vec<u8> = (0..32u8).map(|i| i ^ 0x5a).collect();

        let packed = pack_initial(&state, Some(&sram));
        assert_eq!(
            unpack_initial(&packed).unwrap(),
            (state.clone(), Some(sram.clone()))
        );
        let packed = pack_initial(&state, None);
        assert_eq!(unpack_initial(&packed).unwrap(), (state.clone(), None));

        // Corrompidos: lixo que não é Deflate, stream sem o último byte (a
        // SRAM sairia curta sem a checagem do fim do Deflate), tamanho
        // declarado maior que o que veio e menos de 4 bytes.
        assert!(unpack_initial(&[0xff; 32]).is_err());
        let packed = pack_initial(&state, Some(&sram));
        assert!(unpack_initial(&packed[..packed.len() - 1]).is_err());
        let mut lying = 5_000u32.to_le_bytes().to_vec();
        lying.extend_from_slice(&[1; 10]);
        assert!(unpack_initial(&deflate(&lying)).is_err());
        assert!(unpack_initial(&deflate(&[1, 2])).is_err());
        // Passa do teto ao inflar: recusado sem ler o resto.
        assert!(unpack_capped(&deflate(&[0; 4_096]), 1_024).is_err());
        assert!(unpack_capped(&deflate(&[0; 1_024]), 1_024).is_ok());
    }

    #[test]
    fn mask_input_drops_buttons_outside_the_verified_mask() {
        assert_eq!(mask_input(0xffff, 0x0dfd), 0x0dfd);
        assert_eq!(mask_input(0x0202, 0x0dfd), 0);
        assert_eq!(mask_input(0x0101, 0x0dfd), 0x0101);
    }

    #[test]
    fn hello_carries_the_core_identity_and_timing() {
        let cfg = cfg();
        let hello = hello_for(&cfg, 13_776);
        assert_eq!(hello.protocol_version, PROTOCOL_VERSION);
        assert_eq!(hello.core_id, "snes9x");
        assert_eq!(hello.library_version, "1.62.3");
        assert_eq!(hello.state_size, 13_776);
        assert_eq!(hello.fps, 60.098_8);
        assert_eq!(hello.sample_rate, 32_040.5);
        assert_eq!(
            hello.serialization_quirks,
            netplay::handshake::CORE_VARIABLE_SIZE
        );
        assert_eq!(hello.role, Role::Guest);
        assert_eq!(hello.app_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(hello.os, std::env::consts::OS);
        assert_eq!(hello.arch, std::env::consts::ARCH);
    }

    #[test]
    fn drop_after_reads_a_frame_number_or_nothing() {
        assert_eq!(parse_drop_after("300"), Some(300));
        assert_eq!(parse_drop_after(" 42\n"), Some(42));
        assert_eq!(parse_drop_after("0"), Some(0));
        for bad in ["", "x", "-1", "1.5", "99999999999"] {
            assert_eq!(parse_drop_after(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn offered_rom_verification_checks_hashes_and_ines_header_skip() {
        let mut nes = b"NES\x1a".to_vec();
        nes.resize(16 + 16_384, 0x42);
        let hashes = FileRomHasher::hash_reader(io::Cursor::new(&nes), "rom.nes").unwrap();
        let manifest = Manifest {
            system: "nes".into(),
            rom_size: hashes.size,
            crc32: u32::from_str_radix(&hashes.crc32, 16).unwrap(),
            md5: hashes.md5,
            sha1: Some(hashes.sha1),
            bios: Vec::new(),
            rom_offer: true,
        };
        assert_eq!(manifest.rom_size, 16_384);
        assert!(verify_offered_rom(&nes, &manifest).is_ok());

        let mut tampered = nes.clone();
        tampered[20] ^= 1;
        assert!(verify_offered_rom(&tampered, &manifest).is_err());
        assert!(verify_offered_rom(&[], &manifest).is_err());
    }
}
