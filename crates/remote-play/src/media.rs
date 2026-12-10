//! Hub de mídia em tempo real (vídeo + áudio PCM) com fast-path atômico
//! (`AtomicBool`) — custo zero quando nenhum cliente TV/Cast está conectado.
//!
//! - Vídeo: `push_rgba_frame` apenas deposita o quadro RGBA mais recente numa
//!   caixa de 1 vaga (`latest-wins`) e retorna em < 0,1 ms, sem travar o
//!   `reemu-video-pump`. Uma thread dedicada (`reemu-remote-encode`) faz o
//!   downscale + codificação JPEG em segundo plano e publica num
//!   `tokio::sync::watch` (o cliente na TV recebe sempre o quadro mais novo,
//!   sem acumular fila de frames antigos quando o Wi-Fi oscila).
//! - Áudio: recebe blocos PCM estéreo `i16` do `audio-desktop::tap` e publica
//!   em pacotes binários `[magic "RAUD"][sample_rate u32 LE][pcm i16 LE...]`
//!   para reprodução em tempo real via Web Audio API no receptor da TV.

use crate::config::{EncoderPreference, VideoResolution};
use jpeg_encoder::{ColorType, Encoder};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, watch};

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

struct RawFrame {
    w: u32,
    h: u32,
    aspect: f32,
    rgba: Vec<u8>,
}

struct EncodeMailbox {
    pending: Mutex<Option<RawFrame>>,
    wake: Condvar,
    stop: AtomicBool,
}

pub struct MediaHub {
    active_viewers: AtomicUsize,
    jpeg_viewers: AtomicUsize,
    streaming_enabled: AtomicBool,
    target_interval_ms: AtomicU64,
    last_frame_ms: AtomicU64,
    max_width: Arc<AtomicU32>,
    max_height: Arc<AtomicU32>,
    jpeg_quality: Arc<AtomicU32>,
    mailbox: Arc<EncodeMailbox>,
    video_tx: watch::Sender<Option<EncodedVideoFrame>>,
    audio_tx: broadcast::Sender<AudioChunk>,
}

impl MediaHub {
    pub fn new(resolution: VideoResolution, target_fps: u32, jpeg_quality: u8) -> Self {
        let (max_w, max_h) = resolution.max_dimensions();
        let fps = target_fps.clamp(15, 60);
        let (video_tx, _) = watch::channel(None);
        let (audio_tx, _) = broadcast::channel(24);

        let max_width = Arc::new(AtomicU32::new(max_w));
        let max_height = Arc::new(AtomicU32::new(max_h));
        let quality_atom = Arc::new(AtomicU32::new(u32::from(jpeg_quality.clamp(40, 95))));
        let mailbox = Arc::new(EncodeMailbox {
            pending: Mutex::new(None),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });

        let w_mbox = Arc::clone(&mailbox);
        let w_max_w = Arc::clone(&max_width);
        let w_max_h = Arc::clone(&max_height);
        let w_qual = Arc::clone(&quality_atom);
        let w_tx = video_tx.clone();
        let _ = std::thread::Builder::new()
            .name("reemu-remote-encode".into())
            .spawn(move || {
                let mut seq = 0u64;
                let mut rgb_scratch: Vec<u8> = Vec::new();
                loop {
                    let raw = {
                        let mut guard = w_mbox.pending.lock().unwrap_or_else(|p| p.into_inner());
                        while guard.is_none() && !w_mbox.stop.load(Ordering::Acquire) {
                            guard = w_mbox.wake.wait(guard).unwrap_or_else(|p| p.into_inner());
                        }
                        if w_mbox.stop.load(Ordering::Acquire) {
                            break;
                        }
                        guard.take()
                    };
                    let Some(frame) = raw else {
                        continue;
                    };
                    let mw = w_max_w.load(Ordering::Relaxed).max(320);
                    let mh = w_max_h.load(Ordering::Relaxed).max(240);
                    let q = w_qual.load(Ordering::Relaxed).clamp(40, 95) as u8;
                    let (tw, th) = scale_rgba_to_rgb_into(
                        frame.w,
                        frame.h,
                        frame.aspect,
                        &frame.rgba,
                        mw,
                        mh,
                        &mut rgb_scratch,
                    );
                    let mut jpeg = Vec::with_capacity((tw as usize * th as usize) / 8);
                    let encoder = Encoder::new(&mut jpeg, q);
                    if encoder
                        .encode(&rgb_scratch, tw as u16, th as u16, ColorType::Rgb)
                        .is_ok()
                    {
                        seq += 1;
                        let _ = w_tx.send(Some(EncodedVideoFrame {
                            seq,
                            width: tw,
                            height: th,
                            jpeg: Arc::new(jpeg),
                        }));
                    }
                }
            });

        Self {
            active_viewers: AtomicUsize::new(0),
            jpeg_viewers: AtomicUsize::new(0),
            streaming_enabled: AtomicBool::new(false),
            target_interval_ms: AtomicU64::new((1000 / u64::from(fps)).max(16)),
            last_frame_ms: AtomicU64::new(0),
            max_width,
            max_height,
            jpeg_quality: quality_atom,
            mailbox,
            video_tx,
            audio_tx,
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
        self.jpeg_viewers.fetch_add(1, Ordering::AcqRel);
        ViewerGuard {
            hub: self,
            counts_jpeg: true,
        }
    }

    /// Viewer H.264: mantém captura de vídeo e áudio PCM ativos, sem desperdiçar
    /// CPU codificando JPEG quando não há clientes MJPEG/JPEG conectados.
    pub fn add_h264_viewer(&self) -> ViewerGuard<'_> {
        self.active_viewers.fetch_add(1, Ordering::AcqRel);
        ViewerGuard {
            hub: self,
            counts_jpeg: false,
        }
    }

    pub fn viewer_count(&self) -> usize {
        self.active_viewers.load(Ordering::Acquire)
    }

    pub fn jpeg_viewer_count(&self) -> usize {
        self.jpeg_viewers.load(Ordering::Acquire)
    }

    pub fn subscribe_video(&self) -> watch::Receiver<Option<EncodedVideoFrame>> {
        self.video_tx.subscribe()
    }

    pub fn subscribe_audio(&self) -> broadcast::Receiver<AudioChunk> {
        self.audio_tx.subscribe()
    }

    pub fn latest_video(&self) -> Option<EncodedVideoFrame> {
        self.video_tx.borrow().clone()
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

    /// Enfileira o quadro RGBA8 mais recente para codificação assíncrona (sem
    /// travar a thread de vídeo do emulador).
    pub fn push_rgba_frame(&self, w: u32, h: u32, rgba: Vec<u8>) {
        self.push_rgba_frame_with_aspect(w, h, 0.0, rgba);
    }

    /// Igual a `push_rgba_frame`, mas aceita a proporção de exibição do core
    /// (ex.: `4/3` em consoles 256×240) para manter a imagem nítida e correta.
    pub fn push_rgba_frame_with_aspect(&self, w: u32, h: u32, aspect: f32, rgba: Vec<u8>) {
        if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
            return;
        }
        if let Ok(mut guard) = self.mailbox.pending.try_lock() {
            *guard = Some(RawFrame { w, h, aspect, rgba });
            self.mailbox.wake.notify_one();
        }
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

impl Drop for MediaHub {
    fn drop(&mut self) {
        self.mailbox.stop.store(true, Ordering::Release);
        self.mailbox.wake.notify_all();
    }
}

pub struct ViewerGuard<'a> {
    hub: &'a MediaHub,
    counts_jpeg: bool,
}

impl Drop for ViewerGuard<'_> {
    fn drop(&mut self) {
        self.hub.active_viewers.fetch_sub(1, Ordering::AcqRel);
        if self.counts_jpeg {
            self.hub.jpeg_viewers.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Converte RGBA8 para RGB8 reutilizando `dst`. Aplica downscale se exceder
/// `(max_w, max_h)` e corrige proporção pixel-crisp em resoluções retrô baixas
/// (ex.: 256×224 com aspect 4:3 → 640×480 nítido, leve e rápido).
fn scale_rgba_to_rgb_into(
    w: u32,
    h: u32,
    aspect: f32,
    rgba: &[u8],
    max_w: u32,
    max_h: u32,
    dst: &mut Vec<u8>,
) -> (u32, u32) {
    dst.clear();

    // Alvo de exibição considerando aspect_ratio do core quando informado.
    let (mut target_w, mut target_h) = if aspect > 0.2 && aspect < 4.0 {
        let base_h = if h < 320 { (h * 2).min(max_h) } else { h };
        let base_w = (base_h as f32 * aspect).round() as u32;
        (base_w.max(2), base_h.max(2))
    } else {
        (w, h)
    };

    if target_w > max_w || target_h > max_h {
        let scale = (max_w as f64 / target_w as f64).min(max_h as f64 / target_h as f64);
        target_w = ((target_w as f64 * scale).round() as u32).clamp(2, max_w);
        target_h = ((target_h as f64 * scale).round() as u32).clamp(2, max_h);
    }
    target_w &= !1;
    target_h &= !1;

    if target_w == w && target_h == h {
        let pixels = (w as usize) * (h as usize);
        dst.reserve(pixels * 3);
        for chunk in rgba[..pixels * 4].chunks_exact(4) {
            dst.push(chunk[0]);
            dst.push(chunk[1]);
            dst.push(chunk[2]);
        }
        return (w, h);
    }

    dst.reserve((target_w as usize) * (target_h as usize) * 3);
    for y in 0..target_h {
        let sy = ((y as u64 * h as u64) / target_h as u64).min(h as u64 - 1) as usize;
        let row_base = sy * (w as usize) * 4;
        for x in 0..target_w {
            let sx = ((x as u64 * w as u64) / target_w as u64).min(w as u64 - 1) as usize;
            let idx = row_base + sx * 4;
            dst.push(rgba[idx]);
            dst.push(rgba[idx + 1]);
            dst.push(rgba[idx + 2]);
        }
    }
    (target_w, target_h)
}

/// Decodifica um PNG de capa e gera miniatura JPEG redimensionada (~15–25 KB)
/// para carregamento quase instantâneo na grade da TV.
pub fn transcode_png_to_jpeg_thumb(
    png_bytes: &[u8],
    max_width: u32,
    quality: u8,
) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let w = info.width;
    let h = info.height;
    if w == 0 || h == 0 {
        return None;
    }

    let bytes = &buf[..info.buffer_size()];
    let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(bytes),
        png::ColorType::Rgb => {
            for c in bytes.chunks_exact(3) {
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for c in bytes.chunks_exact(2) {
                rgba.extend_from_slice(&[c[0], c[0], c[0], c[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in bytes {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        _ => return None,
    }

    let tw = w.min(max_width.max(120));
    let th = ((h as u64 * tw as u64) / w as u64).max(1) as u32;
    let mut rgb = Vec::with_capacity((tw as usize) * (th as usize) * 3);
    for y in 0..th {
        let sy = ((y as u64 * h as u64) / th as u64).min(h as u64 - 1) as usize;
        let row_base = sy * (w as usize) * 4;
        for x in 0..tw {
            let sx = ((x as u64 * w as u64) / tw as u64).min(w as u64 - 1) as usize;
            let i = row_base + sx * 4;
            let a = u16::from(rgba[i + 3]);
            // Compõe sobre fundo escuro (#12151e) para capas PNG com transparência
            let r = ((u16::from(rgba[i]) * a + 18 * (255 - a)) / 255) as u8;
            let g = ((u16::from(rgba[i + 1]) * a + 21 * (255 - a)) / 255) as u8;
            let b = ((u16::from(rgba[i + 2]) * a + 30 * (255 - a)) / 255) as u8;
            rgb.push(r);
            rgb.push(g);
            rgb.push(b);
        }
    }

    let mut jpeg = Vec::with_capacity((tw as usize * th as usize) / 6);
    Encoder::new(&mut jpeg, quality.clamp(50, 92))
        .encode(&rgb, tw as u16, th as u16, ColorType::Rgb)
        .ok()?;
    Some(jpeg)
}

/// Detecta o melhor encoder H.264 realmente funcional no hardware local.
///
/// Diferente de apenas listar `ffmpeg -encoders` (que mostra `h264_nvenc` mesmo
/// em PCs sem GPU NVIDIA), faz um teste rápido de 1 quadro em memória (cacheado
/// por processo) para garantir que PCs AMD (AMF), Intel N100/iGPU (QuickSync),
/// NVIDIA (NVENC) e máquinas só com CPU (`libx264`) escolham sempre um encoder
/// que funciona de verdade.
pub fn detect_h264_encoder(ffmpeg_bin: &Path, pref: EncoderPreference) -> String {
    static CACHE: OnceLock<Mutex<HashMap<(PathBuf, EncoderPreference), String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (ffmpeg_bin.to_path_buf(), pref);
    if let Some(hit) = cache
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&key)
        .cloned()
    {
        return hit;
    }

    let candidates: Vec<&'static str> = match pref {
        EncoderPreference::Software => vec!["libx264"],
        EncoderPreference::Nvenc => vec!["h264_nvenc", "h264_amf", "h264_qsv", "libx264"],
        EncoderPreference::Amf => vec!["h264_amf", "h264_nvenc", "h264_qsv", "libx264"],
        EncoderPreference::Qsv => vec!["h264_qsv", "h264_nvenc", "h264_amf", "libx264"],
        EncoderPreference::Vaapi => vec!["h264_vaapi", "h264_nvenc", "h264_qsv", "libx264"],
        EncoderPreference::Auto => {
            if cfg!(target_os = "windows") {
                vec!["h264_nvenc", "h264_amf", "h264_qsv", "libx264"]
            } else {
                vec!["h264_nvenc", "h264_vaapi", "h264_qsv", "libx264"]
            }
        }
    };

    let listed = list_ffmpeg_encoders(ffmpeg_bin);
    let mut chosen = "libx264".to_owned();
    for cand in candidates {
        if !listed.is_empty() && !listed.contains(cand) {
            continue;
        }
        if cand == "libx264" || probe_h264_encoder(ffmpeg_bin, cand) {
            chosen = cand.to_owned();
            break;
        }
        log::debug!("remote-play: encoder '{cand}' listado no FFmpeg mas sem hardware ativo");
    }

    log::info!("remote-play: encoder H.264 selecionado após probe real = {chosen}");
    cache
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(key, chosen.clone());
    chosen
}

fn list_ffmpeg_encoders(ffmpeg_bin: &Path) -> String {
    let mut cmd = Command::new(ffmpeg_bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.args(["-hide_banner", "-encoders"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Testa de fato se o encoder consegue inicializar a GPU/driver codificando
/// 1 único quadro preto 256×256 para `-f null -` (~60–120 ms, rodado só 1×).
fn probe_h264_encoder(ffmpeg_bin: &Path, encoder: &str) -> bool {
    let mut cmd = Command::new(ffmpeg_bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=black:s=256x256:r=30",
        "-frames:v",
        "1",
        "-pix_fmt",
        "yuv420p",
        "-c:v",
        encoder,
    ]);
    match encoder {
        "h264_amf" => {
            cmd.args([
                "-usage",
                "ultralowlatency",
                "-profile:v",
                "constrained_baseline",
            ]);
        }
        "h264_nvenc" => {
            cmd.args(["-preset", "p1", "-tune", "ull", "-profile:v", "baseline"]);
        }
        "h264_qsv" => {
            cmd.args(["-preset", "veryfast", "-async_depth", "1"]);
        }
        _ => {}
    }
    cmd.args(["-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn encodes_video_and_audio_when_viewer_active() {
        let hub = MediaHub::new(VideoResolution::P720, 60, 75);
        hub.set_enabled(true);
        assert!(!hub.should_sample_video());

        let _guard = hub.add_viewer();
        assert!(hub.should_sample_video());
        assert!(hub.wants_audio());

        let mut rx_v = hub.subscribe_video();
        let mut rx_a = hub.subscribe_audio();

        let rgba = vec![128u8; 64 * 48 * 4];
        hub.push_rgba_frame(64, 48, rgba);
        tokio::time::timeout(std::time::Duration::from_secs(2), rx_v.changed())
            .await
            .unwrap()
            .unwrap();
        let vf = rx_v.borrow().clone().unwrap();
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
