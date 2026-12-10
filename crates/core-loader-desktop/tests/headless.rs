//! Frame headless do loader: `GET_AUDIO_VIDEO_ENABLE` e `run_headless_frame`,
//! contra o core falso. Libretro é um-core-por-processo, então os testes
//! deste arquivo rodam em série (trava global).
//!
//! O core falso obedece ao ambiente 47 por padrão e não chama vídeo nem áudio
//! no frame headless. Com a opção `testcore_av=ignora` ele chama os dois em
//! todo frame, como os cores que ignoram o ambiente 47: aí só os filtros do
//! frontend (`ffi_state.headless`) seguram o frame, e os testes `*_ignores_*`
//! provam isso. O vídeo se prova pelo buffer reciclado
//! (`recycle_frame_buffer`): um frame headless que copiasse o quadro gastaria
//! esse buffer, e o quadro ao vivo seguinte sairia em outro.
//!
//! Cada teste segura a pasta temporária (`reemu-headless-<pid>`) por um guard
//! que a apaga no fim, também em pânico.

#![cfg(feature = "test-fixtures")]

use core_loader_desktop::{set_core_option, testcore_path, DesktopCore, DesktopCoreLoader};
use domain::core_loader::CoreId;
use domain::frame_source::{Frame, FrameOrigin, FrameSource};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Pasta temporária do processo; `Drop` a apaga quando o teste termina.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scratch() -> Scratch {
    let dir = std::env::temp_dir().join(format!("reemu-headless-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("cria pasta temporária");
    Scratch(dir)
}

/// Abre o core falso com a ROM dada, dentro da pasta do guard. O guard vem
/// antes do core na pilha do teste, então o core fecha antes de a pasta sumir.
fn open_fake(dir: &Scratch, rom_bytes: &[u8]) -> DesktopCore {
    let dir = &dir.0;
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
    let dir = scratch();
    let mut c = open_fake(&dir, b"NETPLAY!");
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
    let dir = scratch();
    let mut c = open_fake(&dir, b"NETPLAY!");
    let before = c.serialize_state().unwrap()[..4].to_vec(); // frame_n do core falso
    assert!(c.run_headless_frame());
    let after = c.serialize_state().unwrap()[..4].to_vec();
    assert_ne!(before, after);
}

#[test]
fn set_headless_sticks_until_cleared() {
    let _g = serial();
    let dir = scratch();
    let mut c = open_fake(&dir, b"NETPLAY!");
    assert!(c.set_headless(true));
    assert!(c.next_frame().is_none());
    assert!(c.drain_audio().is_empty());
    assert!(c.set_headless(false));
    assert!(c.next_frame().is_some());
}

/// Buffer de um quadro de software (o core falso só entrega esses).
fn software_buffer(f: Frame) -> Vec<u8> {
    match f.origin {
        FrameOrigin::SoftwareRawBuffer { data, .. } => data,
        _ => panic!("o core falso entrega quadro de software"),
    }
}

/// Core falso no modo `ignora`, já com um quadro ao vivo rodado e o buffer
/// dele devolvido; devolve o endereço desse buffer.
fn open_ignoring_core_with_recycled_buffer(dir: &Scratch) -> (DesktopCore, usize) {
    let mut c = open_fake(dir, b"NETPLAY!");
    assert!(set_core_option("testcore_av", "ignora"));
    let buf = software_buffer(c.next_frame().expect("quadro ao vivo"));
    let recycled = buf.as_ptr() as usize;
    c.recycle_frame_buffer(buf);
    let _ = c.drain_audio();
    (c, recycled)
}

#[test]
fn headless_frame_holds_video_and_audio_of_a_core_that_ignores_av_enable() {
    let _g = serial();
    let dir = scratch();
    let (mut c, recycled) = open_ignoring_core_with_recycled_buffer(&dir);
    assert!(c.run_headless_frame());
    assert_eq!(av_seen(&c), 3); // o core não soube do headless: chamou vídeo e áudio
    assert!(c.drain_audio().is_empty()); // filtros de `audio_sample` e `audio_sample_batch`
    let buf = software_buffer(c.next_frame().expect("quadro ao vivo"));
    // filtro de vídeo: o frame headless não copiou nada, o buffer ficou para este
    assert_eq!(buf.as_ptr() as usize, recycled);
    assert_eq!(c.drain_audio().len(), 34); // 16 frames em lote + 1 avulso, estéreo
}

#[test]
fn set_headless_holds_video_and_audio_of_a_core_that_ignores_av_enable() {
    let _g = serial();
    let dir = scratch();
    let (mut c, recycled) = open_ignoring_core_with_recycled_buffer(&dir);
    assert!(c.set_headless(true));
    assert!(c.next_frame().is_none());
    assert!(c.next_frame().is_none());
    assert_eq!(av_seen(&c), 3);
    assert!(c.drain_audio().is_empty());
    assert!(c.set_headless(false));
    let buf = software_buffer(c.next_frame().expect("quadro ao vivo"));
    assert_eq!(buf.as_ptr() as usize, recycled);
}
