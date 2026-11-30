//! Hub de mídia em tempo real (vídeo + áudio PCM) com fast-path atômico
//! (`AtomicBool`) — custo zero quando nenhum cliente TV/Cast está conectado.
//!
//! - Vídeo: recebe quadros RGBA8 do `reemu-video-pump` / `poll_frame`, faz
//!   downscale leve se exceder a resolução configurada, codifica JPEG rápido
//!   em memória e publica num `tokio::sync::broadcast` consumido por:
//!   - `/ws/media` (clientes Google TV / Cast Web Receiver / navegador LAN);
//!   - `/stream/video.mjpg` (Default Media Receiver / fallback HTTP).
//! - Áudio: recebe blocos PCM estéreo `i16` do `audio-desktop::tap` e publica
//!   em pacotes binários `[magic "RAUD"][sample_rate u32 LE][pcm i16 LE...]`
//!   para reprodução em tempo real via Web Audio API no receptor da TV.

use crate::config::{EncoderPreference, VideoResolution};
use jpeg_encoder::{ColorType, Encoder};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

#[derive(Debug, Clone)]
pub struct EncodedVideoFrame {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub jpeg: Arc<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct AudioChunk {
    pub sample_rate: u32,
    /// Bytes prontos para envio binário no WebSocket:
    /// `[0x52, 0x41, 0x55, 0x44 ("RAUD")][sample_rate u32 LE][pcm i16 LE...]`
    pub packet: Arc<Vec<u8>>,
}

pub struct MediaHub {
    active_viewers: AtomicUsize,
    streaming_enabled: AtomicBool,
    target_interval_ms: AtomicU64,
    last_frame_ms: AtomicU64,
    max_width: AtomicU32,
    max_height: AtomicU32,
    jpeg_quality: AtomicU32,
    frame_seq: AtomicU64,
    video_tx: broadcast::Sender<EncodedVideoFrame>,
    audio_tx: broadcast::Sender<AudioChunk>,
    latest_video: Mutex<Option<EncodedVideoFrame>>,
}

impl MediaHub {
    pub fn new(resolution: VideoResolution, target_fps: u32, jpeg_quality: u8) -> Self {
        let (max_w, max_h) = resolution.max_dimensions();
        let fps = target_fps.clamp(15, 60);
        let (video_tx, _) = broadcast::channel(8);
        let (audio_tx, _) = broadcast::channel(32);
        Self {
            active_viewers: AtomicUsize::new(0),
            streaming_enabled: AtomicBool::new(false),
            target_interval_ms: AtomicU64::new((1000 / u64::from(fps)).max(16)),
            last_frame_ms: AtomicU64::new(0),
            max_width: AtomicU32::new(max_w),
            max_height: AtomicU32::new(max_h),
            jpeg_quality: AtomicU32::new(u32::from(jpeg_quality.clamp(40, 95))),
            frame_seq: AtomicU64::new(0),
            video_tx,
            audio_tx,
            latest_video: Mutex::new(None),
        }
    }

    pub fn update_quality(&self, resolution: VideoResolution, target_fps: u32, jpeg_quality: u8) {
        let (max_w, max_h) = resolution.max_dimensions();
        let fps = target_fps.clamp(15, 60);
        self.max_width.store(max_w, Ordering::Relaxed);
        self.max_height.store(max_h, Ordering::Relaxed);
        self.target_interval_ms
            .store((1000 / u64::from(fps)).max(16), Ordering::Relaxed);
        self.jpeg_quality
            .store(u32::from(jpeg_quality.clamp(40, 95)), Ordering::Relaxed);
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.streaming_enabled.store(enabled, Ordering::Release);
    }

    pub fn add_viewer(&self) -> ViewerGuard<'_> {
        self.active_viewers.fetch_add(1, Ordering::AcqRel);
        ViewerGuard { hub: self }
    }

    pub fn viewer_count(&self) -> usize {
        self.active_viewers.load(Ordering::Acquire)
    }

    pub fn subscribe_video(&self) -> broadcast::Receiver<EncodedVideoFrame> {
        self.video_tx.subscribe()
    }

    pub fn subscribe_audio(&self) -> broadcast::Receiver<AudioChunk> {
        self.audio_tx.subscribe()
    }

    pub fn latest_video(&self) -> Option<EncodedVideoFrame> {
        self.latest_video
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Fast-path chamado no `reemu-video-pump` / `poll_frame`.
    #[inline]
    pub fn should_sample_video(&self) -> bool {
        if !self.streaming_enabled.load(Ordering::Relaxed)
            || self.active_viewers.load(Ordering::Relaxed) == 0
        {
            return false;
        }
        let now = now_epoch_ms();
        let prev = self.last_frame_ms.load(Ordering::Relaxed);
        let interval = self.target_interval_ms.load(Ordering::Relaxed);
        if now.saturating_sub(prev) < interval {
            return false;
        }
        self.last_frame_ms
            .compare_exchange(prev, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    }

    /// Fast-path chamado no `audio-desktop::tap`.
    #[inline]
    pub fn wants_audio(&self) -> bool {
        self.streaming_enabled.load(Ordering::Relaxed)
            && self.active_viewers.load(Ordering::Relaxed) > 0
    }

    /// Codifica e publica um quadro RGBA8 para todos os espectadores ativos.
    pub fn push_rgba_frame(&self, w: u32, h: u32, rgba: &[u8]) {
        if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
            return;
        }
        let max_w = self.max_width.load(Ordering::Relaxed).max(320);
        let max_h = self.max_height.load(Ordering::Relaxed).max(240);
        let quality = self.jpeg_quality.load(Ordering::Relaxed).clamp(40, 95) as u8;

        let (tw, th, rgb) = downscale_rgba_to_rgb(w, h, rgba, max_w, max_h);
        let mut jpeg = Vec::with_capacity((tw as usize * th as usize) / 6);
        let encoder = Encoder::new(&mut jpeg, quality);
        if encoder
            .encode(&rgb, tw as u16, th as u16, ColorType::Rgb)
            .is_err()
        {
            return;
        }

        let seq = self.frame_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let frame = EncodedVideoFrame {
            seq,
            width: tw,
            height: th,
            jpeg: Arc::new(jpeg),
        };
        *self.latest_video.lock().unwrap_or_else(|p| p.into_inner()) = Some(frame.clone());
        let _ = self.video_tx.send(frame);
    }

    /// Publica amostras PCM estéreo `i16` para clientes de mídia na LAN.
    pub fn push_pcm_audio(&self, samples: &[i16], sample_rate: u32) {
        if !self.wants_audio() || samples.is_empty() {
            return;
        }
        let usable = samples.len() & !1;
        if usable == 0 {
            return;
        }
        let mut pkt = Vec::with_capacity(8 + usable * 2);
        pkt.extend_from_slice(b"RAUD");
        pkt.extend_from_slice(&sample_rate.max(8_000).to_le_bytes());
        for &s in &samples[..usable] {
            pkt.extend_from_slice(&s.to_le_bytes());
        }
        let _ = self.audio_tx.send(AudioChunk {
            sample_rate: sample_rate.max(8_000),
            packet: Arc::new(pkt),
        });
    }
}

pub struct ViewerGuard<'a> {
    hub: &'a MediaHub,
}

impl Drop for ViewerGuard<'_> {
    fn drop(&mut self) {
        self.hub.active_viewers.fetch_sub(1, Ordering::AcqRel);
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Converte RGBA8 para RGB8, aplicando downscale nearest rápido se exceder
/// `(max_w, max_h)` para manter 60 fps estáveis na LAN.
fn downscale_rgba_to_rgb(
    w: u32,
    h: u32,
    rgba: &[u8],
    max_w: u32,
    max_h: u32,
) -> (u32, u32, Vec<u8>) {
    if w <= max_w && h <= max_h {
        let pixels = (w as usize) * (h as usize);
        let mut rgb = Vec::with_capacity(pixels * 3);
        for chunk in rgba[..pixels * 4].chunks_exact(4) {
            rgb.push(chunk[0]);
            rgb.push(chunk[1]);
            rgb.push(chunk[2]);
        }
        return (w, h, rgb);
    }

    let scale_w = max_w as f64 / w as f64;
    let scale_h = max_h as f64 / h as f64;
    let scale = scale_w.min(scale_h);
    let tw = ((w as f64 * scale).round() as u32).clamp(2, max_w) & !1;
    let th = ((h as f64 * scale).round() as u32).clamp(2, max_h) & !1;
    let mut rgb = Vec::with_capacity((tw as usize) * (th as usize) * 3);
    for y in 0..th {
        let sy = ((y as u64 * h as u64) / th as u64).min(h as u64 - 1) as usize;
        let row_base = sy * (w as usize) * 4;
        for x in 0..tw {
            let sx = ((x as u64 * w as u64) / tw as u64).min(w as u64 - 1) as usize;
            let idx = row_base + sx * 4;
            rgb.push(rgba[idx]);
            rgb.push(rgba[idx + 1]);
            rgb.push(rgba[idx + 2]);
        }
    }
    (tw, th, rgb)
}

/// Detecta o melhor encoder H.264 disponível no FFmpeg local (para streaming
/// RTSP/Moonlight de baixa latência).
pub fn detect_h264_encoder(ffmpeg_bin: &Path, pref: EncoderPreference) -> String {
    let preferred = match pref {
        EncoderPreference::Nvenc => return "h264_nvenc".to_owned(),
        EncoderPreference::Amf => return "h264_amf".to_owned(),
        EncoderPreference::Qsv => return "h264_qsv".to_owned(),
        EncoderPreference::Vaapi => return "h264_vaapi".to_owned(),
        EncoderPreference::Software => return "libx264".to_owned(),
        EncoderPreference::Auto => {
            if cfg!(target_os = "windows") {
                vec!["h264_nvenc", "h264_amf", "h264_qsv", "libx264"]
            } else {
                vec!["h264_nvenc", "h264_vaapi", "h264_qsv", "libx264"]
            }
        }
    };

    let mut cmd = Command::new(ffmpeg_bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(out) = cmd
        .args(["-hide_banner", "-encoders"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return "libx264".to_owned();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    for cand in preferred {
        if text.contains(cand) {
            return cand.to_owned();
        }
    }
    "libx264".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_video_and_audio_when_viewer_active() {
        let hub = MediaHub::new(VideoResolution::P720, 60, 75);
        hub.set_enabled(true);
        assert!(!hub.should_sample_video());

        let _guard = hub.add_viewer();
        assert!(hub.should_sample_video());
        assert!(hub.wants_audio());

        let mut rx_v = hub.subscribe_video();
        let mut rx_a = hub.subscribe_audio();

        let rgba = vec![128u8; 64 * 48 * 4];
        hub.push_rgba_frame(64, 48, &rgba);
        let vf = rx_v.try_recv().unwrap();
        assert_eq!((vf.width, vf.height), (64, 48));
        assert!(vf.jpeg.len() > 100);

        hub.push_pcm_audio(&[1000, -1000, 500, -500], 48_000);
        let ac = rx_a.try_recv().unwrap();
        assert_eq!(&ac.packet[0..4], b"RAUD");
        assert_eq!(
            u32::from_le_bytes(ac.packet[4..8].try_into().unwrap()),
            48_000
        );
    }
}
