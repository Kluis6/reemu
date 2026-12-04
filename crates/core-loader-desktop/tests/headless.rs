//! Frame headless do loader: `GET_AUDIO_VIDEO_ENABLE` e `run_headless_frame`,
//! contra o core falso. Libretro é um-core-por-processo, então os testes
//! deste arquivo rodam em série (trava global).

#![cfg(feature = "test-fixtures")]

use core_loader_desktop::{testcore_path, DesktopCore, DesktopCoreLoader};
use domain::core_loader::CoreId;
use domain::frame_source::FrameSource;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn open_fake(rom_bytes: &[u8]) -> DesktopCore {
    let dir: PathBuf = std::env::temp_dir().join(format!("reemu-headless-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("cria pasta temporária");
    let rom = dir.join("game.rom");
    std::fs::write(&rom, rom_bytes).expect("escreve a ROM");
    let loader = DesktopCoreLoader::new(dir.clone(), dir.clone(), dir.clone());
    loader
        .open_core(&CoreId(testcore_path().to_string()), rom.to_str().unwrap())
        .expect("abre o core falso")
}

/// Resposta do ambiente 47 que o core falso viu no último frame (SRAM[7]).
fn av_seen(c: &DesktopCore) -> u8 {
    c.save_ram().expect("o core falso tem SRAM")[7]
}

#[test]
fn headless_frame_produces_no_video_or_audio() {
    let _g = serial();
    let mut c = open_fake(b"NETPLAY!");
    let _ = c.drain_audio(); // descarta o que o load acumulou
    assert!(c.next_frame().is_some());
    assert_eq!(c.drain_audio().len(), 32); // 16 frames estéreo do core falso
    assert_eq!(av_seen(&c), 3); // ambiente 47 respondeu vídeo + áudio
    assert!(c.run_headless_frame());
    assert!(c.drain_audio().is_empty());
    assert_eq!(av_seen(&c), 0); // o core falso viu "nada ligado"
    assert!(c.next_frame().is_some()); // o flag voltou sozinho
    assert_eq!(av_seen(&c), 3);
}

#[test]
fn headless_frame_advances_the_core() {
    let _g = serial();
    let mut c = open_fake(b"NETPLAY!");
    let before = c.serialize_state().unwrap()[..4].to_vec(); // frame_n do core falso
    assert!(c.run_headless_frame());
    let after = c.serialize_state().unwrap()[..4].to_vec();
    assert_ne!(before, after);
}

#[test]
fn set_headless_sticks_until_cleared() {
    let _g = serial();
    let mut c = open_fake(b"NETPLAY!");
    assert!(c.set_headless(true));
    assert!(c.next_frame().is_none());
    assert!(c.drain_audio().is_empty());
    assert!(c.set_headless(false));
    assert!(c.next_frame().is_some());
}
