//! Pipeline de vídeo H.264 fragmentado (fMP4 / ISO BMFF) em tempo real a 60 fps
//! via FFmpeg (hardware `h264_amf` / `h264_nvenc` / `h264_qsv` / `h264_vaapi`
//! com fallback automático para `libx264 -preset ultrafast -tune zerolatency`).
//!
//! Projetado para decodificação por hardware via MSE (`<video>` + `MediaSource`)
//! na TV LG webOS e navegadores Google TV:
//! - Resolução de saída fixa (ex.: 1280×720) com letterbox/pillarbox interno:
//!   trocas de resolução interna do jogo (PS1/N64/PS2) nunca derrubam o stream;
//! - `-movflags empty_moov+default_base_moof+frag_every_frame -bf 0`: cada
//!   quadro gera um fragmento `moof+mdat` imediato (~2–8 KB, 16,6 ms);
//! - Sobe o processo FFmpeg sob demanda quando há ao menos 1 viewer H.264 e
//!   encerra automaticamente quando o último desconecta (0% CPU/GPU ocioso).

use crate::config::{EncoderPreference, VideoResolution};
use crate::media::detect_h264_encoder;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

#[derive(Debug, Clone)]
pub struct Fmp4Init {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    /// `[b"FMP4"][0x00][ftyp + moov]`
    pub packet: Arc<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct Fmp4Fragment {
    pub seq: u64,
    pub is_keyframe: bool,
    pub fps: u32,
    /// `[b"FMP4"][0x01][moof + mdat]` (para MSE)
    pub packet: Arc<Vec<u8>>,
    /// Quadro H.264 em formato Annex-B (`00 00 00 01 NALU...`), já prefixado com
    /// SPS+PPS em keyframes: pronto para envio direto via RTP/WebRTC (< 35 ms).
    pub annex_b: Arc<Vec<u8>>,
}

struct LatestRgb {
    w: u32,
    h: u32,
    aspect: f32,
    rgba: Vec<u8>,
}

struct RunningPipeline {
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

pub struct H264StreamHub {
    ffmpeg_bin: Mutex<Option<PathBuf>>,
    encoder_pref: Mutex<EncoderPreference>,
    resolution: Mutex<VideoResolution>,
    target_fps: Mutex<u32>,
    bitrate_kbps: Mutex<u32>,
    viewers: AtomicUsize,
    latest_frame: Arc<Mutex<Option<LatestRgb>>>,
    frame_wake: Arc<Condvar>,
    init_segment: Arc<Mutex<Option<Fmp4Init>>>,
    frag_tx: broadcast::Sender<Fmp4Fragment>,
    running: Mutex<Option<RunningPipeline>>,
}

impl H264StreamHub {
    pub fn new(
        resolution: VideoResolution,
        target_fps: u32,
        bitrate_kbps: u32,
        encoder_pref: EncoderPreference,
    ) -> Self {
        let (frag_tx, _) = broadcast::channel(96);
        Self {
            ffmpeg_bin: Mutex::new(discover_ffmpeg_default()),
            encoder_pref: Mutex::new(encoder_pref),
            resolution: Mutex::new(resolution),
            target_fps: Mutex::new(target_fps.clamp(30, 60)),
            bitrate_kbps: Mutex::new(bitrate_kbps.clamp(2_000, 30_000)),
            viewers: AtomicUsize::new(0),
            latest_frame: Arc::new(Mutex::new(None)),
            frame_wake: Arc::new(Condvar::new()),
            init_segment: Arc::new(Mutex::new(None)),
            frag_tx,
            running: Mutex::new(None),
        }
    }

    pub fn set_ffmpeg_bin(&self, path: Option<PathBuf>) {
        *self.ffmpeg_bin.lock().unwrap_or_else(|p| p.into_inner()) = path;
    }

    pub fn is_available(&self) -> bool {
        self.ffmpeg_bin
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
    }

    pub fn update_settings(
        &self,
        resolution: VideoResolution,
        target_fps: u32,
        bitrate_kbps: u32,
        encoder_pref: EncoderPreference,
    ) {
        *self.resolution.lock().unwrap_or_else(|p| p.into_inner()) = resolution;
        *self.target_fps.lock().unwrap_or_else(|p| p.into_inner()) = target_fps.clamp(30, 60);
        *self.bitrate_kbps.lock().unwrap_or_else(|p| p.into_inner()) =
            bitrate_kbps.clamp(2_000, 30_000);
        *self.encoder_pref.lock().unwrap_or_else(|p| p.into_inner()) = encoder_pref;
    }

    #[inline]
    pub fn has_viewers(&self) -> bool {
        self.viewers.load(Ordering::Acquire) > 0
    }

    pub fn push_rgba_frame(&self, w: u32, h: u32, aspect: f32, rgba: Vec<u8>) {
        if !self.has_viewers() || w == 0 || h == 0 {
            return;
        }
        if let Ok(mut slot) = self.latest_frame.try_lock() {
            *slot = Some(LatestRgb { w, h, aspect, rgba });
            self.frame_wake.notify_one();
        }
    }

    pub fn init_segment(&self) -> Option<Fmp4Init> {
        self.init_segment
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Fmp4Fragment> {
        self.frag_tx.subscribe()
    }

    pub fn add_viewer(self: &Arc<Self>) -> Result<H264ViewerGuard, String> {
        let prev = self.viewers.fetch_add(1, Ordering::AcqRel);
        if prev == 0 {
            if let Err(e) = self.ensure_started() {
                self.viewers.fetch_sub(1, Ordering::AcqRel);
                return Err(e);
            }
        }
        Ok(H264ViewerGuard {
            hub: Arc::clone(self),
        })
    }

    fn ensure_started(&self) -> Result<(), String> {
        let mut guard = self.running.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_some() {
            return Ok(());
        }
        let ffmpeg_bin = self
            .ffmpeg_bin
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .ok_or_else(|| "ffmpeg não encontrado para streaming H.264".to_owned())?;

        let (mut out_w, mut out_h) = self
            .resolution
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .max_dimensions();
        let fps = *self.target_fps.lock().unwrap_or_else(|p| p.into_inner());
        let mut bitrate = *self.bitrate_kbps.lock().unwrap_or_else(|p| p.into_inner());
        let pref = *self.encoder_pref.lock().unwrap_or_else(|p| p.into_inner());
        let encoder = detect_h264_encoder(&ffmpeg_bin, pref);

        // Proteção para PCs modestos sem encoder em hardware: quando cai para
        // `libx264` em software, limita a 720p / 6 Mbps para não competir com
        // a CPU do emulador (PCSX2 / Dolphin / etc.).
        if encoder == "libx264" && out_w > 1280 {
            out_w = 1280;
            out_h = 720;
            bitrate = bitrate.min(6_000);
        }
        // Dimensões pares obrigatórias para YUV420p
        out_w &= !1;
        out_h &= !1;

        *self.init_segment.lock().unwrap_or_else(|p| p.into_inner()) = None;

        let mut child = spawn_ffmpeg_encoder(&ffmpeg_bin, &encoder, out_w, out_h, fps, bitrate)
            .or_else(|e| {
                log::warn!("remote-play: encoder '{encoder}' falhou ({e}), tentando libx264");
                spawn_ffmpeg_encoder(&ffmpeg_bin, "libx264", out_w, out_h, fps, bitrate)
            })?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "ffmpeg sem stdin".to_owned())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "ffmpeg sem stdout".to_owned())?;

        let stop = Arc::new(AtomicBool::new(false));
        let child_arc = Arc::new(Mutex::new(Some(child)));

        // Thread 1: alimenta o stdin do FFmpeg travado 1:1 com cada frame real do
        // emulador via Condvar (elimina judder/stutter em scrolling horizontal 60 Hz),
        // com heartbeat de 30 Hz enquanto o jogo estiver pausado ou carregando.
        let feed_stop = Arc::clone(&stop);
        let feed_latest = Arc::clone(&self.latest_frame);
        let feed_wake = Arc::clone(&self.frame_wake);
        let _ = std::thread::Builder::new()
            .name("reemu-h264-feed".into())
            .spawn(move || {
                run_stdin_feeder(stdin, feed_latest, feed_wake, out_w, out_h, fps, feed_stop);
            });

        // Thread 2: lê caixas ISO BMFF (`ftyp`, `moov`, `moof`, `mdat`) do
        // stdout do FFmpeg e publica no broadcast.
        let read_stop = Arc::clone(&stop);
        let init_slot = Arc::clone(&self.init_segment);
        let tx = self.frag_tx.clone();
        let _ = std::thread::Builder::new()
            .name("reemu-h264-mux".into())
            .spawn(move || {
                run_fmp4_reader(stdout, init_slot, tx, out_w, out_h, fps, read_stop);
            });

        log::info!(
            "remote-play: pipeline H.264 fMP4 iniciado ({encoder}, {out_w}x{out_h} @ {fps} fps, {bitrate} kbps)"
        );

        *guard = Some(RunningPipeline {
            stop,
            child: child_arc,
        });
        Ok(())
    }

    fn stop_if_idle(&self) {
        if self.viewers.load(Ordering::Acquire) > 0 {
            return;
        }
        let mut guard = self.running.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(p) = guard.take() {
            p.stop.store(true, Ordering::Release);
            self.frame_wake.notify_all();
            if let Some(mut child) = p.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            *self.init_segment.lock().unwrap_or_else(|e| e.into_inner()) = None;
            log::info!("remote-play: pipeline H.264 fMP4 encerrado (sem espectadores)");
        }
    }
}

pub struct H264ViewerGuard {
    hub: Arc<H264StreamHub>,
}

impl Drop for H264ViewerGuard {
    fn drop(&mut self) {
        let prev = self.hub.viewers.fetch_sub(1, Ordering::AcqRel);
        if prev <= 1 {
            self.hub.stop_if_idle();
        }
    }
}

fn spawn_ffmpeg_encoder(
    ffmpeg_bin: &Path,
    encoder: &str,
    w: u32,
    h: u32,
    fps: u32,
    bitrate_kbps: u32,
) -> Result<Child, String> {
    let mut cmd = Command::new(ffmpeg_bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let size = format!("{w}x{h}");
    let fps_s = fps.to_string();
    // GOP de 2 s (quadro 0 sempre é IDR -> 0 ms no início, mas reduz em 4× os
    // picos de bitrate periódicos que causam micro-stutter no Wi-Fi).
    let gop = (fps * 2).max(60).to_string();
    let br = format!("{bitrate_kbps}k");
    let bufsize = format!("{}k", (bitrate_kbps / 4).max(1_500));

    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-fflags",
        "nobuffer",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "yuv420p",
        "-s",
        &size,
        "-r",
        &fps_s,
        "-i",
        "pipe:0",
        "-an",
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
                "-rc",
                "cbr",
                "-b:v",
                &br,
                "-g",
                &gop,
                "-bf",
                "0",
            ]);
        }
        "h264_nvenc" => {
            cmd.args([
                "-preset",
                "p1",
                "-tune",
                "ull",
                "-profile:v",
                "baseline",
                "-rc",
                "cbr",
                "-b:v",
                &br,
                "-maxrate",
                &br,
                "-bufsize",
                &bufsize,
                "-g",
                &gop,
                "-bf",
                "0",
                "-zerolatency",
                "1",
                "-delay",
                "0",
                "-rc-lookahead",
                "0",
            ]);
        }
        "h264_qsv" => {
            cmd.args([
                "-preset",
                "veryfast",
                "-profile:v",
                "baseline",
                "-async_depth",
                "1",
                "-b:v",
                &br,
                "-maxrate",
                &br,
                "-bufsize",
                &br,
                "-g",
                &gop,
                "-bf",
                "0",
            ]);
        }
        _ => {
            cmd.args([
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-profile:v",
                "baseline",
                "-threads",
                "4",
                "-b:v",
                &br,
                "-maxrate",
                &br,
                "-bufsize",
                &br,
                "-g",
                &gop,
                "-bf",
                "0",
            ]);
        }
    }

    cmd.args([
        "-f",
        "mp4",
        "-movflags",
        "empty_moov+default_base_moof+frag_every_frame",
        "-flush_packets",
        "1",
        "pipe:1",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());

    cmd.spawn()
        .map_err(|e| format!("spawn ffmpeg ({encoder}): {e}"))
}

fn run_stdin_feeder(
    mut stdin: std::process::ChildStdin,
    latest: Arc<Mutex<Option<LatestRgb>>>,
    wake: Arc<Condvar>,
    out_w: u32,
    out_h: u32,
    fps: u32,
    stop: Arc<AtomicBool>,
) {
    let y_len = (out_w as usize) * (out_h as usize);
    let uv_len = y_len / 4;
    let mut canvas = vec![0u8; y_len + uv_len * 2];
    fill_yuv420p_black(&mut canvas, y_len);

    // Envia 2 quadros pretos imediatos para o FFmpeg emitir `ftyp+moov` em < 60 ms
    // mesmo antes da ROM carregar, e depois trava 1:1 com a cadência real do core.
    for _ in 0..2 {
        if stdin.write_all(&canvas).is_err() {
            return;
        }
    }

    let min_interval = Duration::from_nanos(1_000_000_000 / u64::from(fps.max(30) + 6));
    let idle_heartbeat = Duration::from_millis(33);
    let mut last_sent = Instant::now();

    while !stop.load(Ordering::Acquire) {
        let frame = {
            let mut guard = latest.lock().unwrap_or_else(|p| p.into_inner());
            if guard.is_none() && !stop.load(Ordering::Acquire) {
                let (g, _) = wake
                    .wait_timeout(guard, idle_heartbeat)
                    .unwrap_or_else(|p| p.into_inner());
                guard = g;
            }
            guard.take()
        };
        if stop.load(Ordering::Acquire) {
            break;
        }

        if let Some(f) = frame {
            // Protege contra bursts (ex.: fast-forward > 66 fps) sem criar beat com 60,1 Hz do NES
            let since = last_sent.elapsed();
            if since < min_interval {
                continue;
            }
            blit_centered_rgba_to_yuv420p(&f, out_w, out_h, &mut canvas);
        }

        if stdin.write_all(&canvas).is_err() {
            break;
        }
        last_sent = Instant::now();
    }
}

#[inline]
fn fill_yuv420p_black(dst: &mut [u8], y_len: usize) {
    // Preto em BT.601 limited range: Y=16, U=128, V=128 (0,0,0 seria verde!)
    dst[..y_len].fill(16);
    dst[y_len..].fill(128);
}

/// Converte e centraliza RGBA8 direto para o plano YUV420p (I420) em inteiro puro,
/// cortando pela metade o tráfego de pipe até o FFmpeg e eliminando o `swscale` em CPU.
fn blit_centered_rgba_to_yuv420p(src: &LatestRgb, out_w: u32, out_h: u32, dst: &mut [u8]) {
    let sw = src.w;
    let sh = src.h;
    let y_len = (out_w as usize) * (out_h as usize);
    let uv_len = y_len / 4;
    if sw == 0
        || sh == 0
        || src.rgba.len() < (sw as usize) * (sh as usize) * 4
        || dst.len() < y_len + uv_len * 2
    {
        return;
    }

    let eff_aspect = if src.aspect > 0.2 && src.aspect < 4.0 {
        src.aspect as f64
    } else {
        sw as f64 / sh as f64
    };
    let out_aspect = out_w as f64 / out_h as f64;
    let (mut dw, mut dh) = if eff_aspect > out_aspect {
        let w = out_w;
        let h = ((w as f64 / eff_aspect).round() as u32).clamp(2, out_h);
        (w, h)
    } else {
        let h = out_h;
        let w = ((h as f64 * eff_aspect).round() as u32).clamp(2, out_w);
        (w, h)
    };
    dw = (dw & !1).max(2);
    dh = (dh & !1).max(2);
    let ox = ((out_w - dw) / 2) & !1;
    let oy = ((out_h - dh) / 2) & !1;

    if ox > 0 || oy > 0 || dw < out_w || dh < out_h {
        fill_yuv420p_black(dst, y_len);
    }

    let (y_plane, uv_planes) = dst.split_at_mut(y_len);
    let (u_plane, v_plane) = uv_planes.split_at_mut(uv_len);

    let ow = out_w as usize;
    let uv_w = ow / 2;
    let src_stride = (sw as usize) * 4;
    let ox_u = ox as usize;
    let oy_u = oy as usize;

    // Pré-calcula tabela de coordenadas X (evita divisão 64-bit por pixel no loop interno)
    let mut sx_lut = vec![0usize; dw as usize];
    for (x, slot) in sx_lut.iter_mut().enumerate() {
        *slot = (((x as u64 * sw as u64) / dw as u64).min(sw as u64 - 1) as usize) * 4;
    }

    for y in 0..dh as usize {
        let sy = ((y as u64 * sh as u64) / dh as u64).min(sh as u64 - 1) as usize;
        let src_row = &src.rgba[sy * src_stride..(sy + 1) * src_stride];
        let y_row = &mut y_plane[(oy_u + y) * ow + ox_u..(oy_u + y) * ow + ox_u + dw as usize];

        if (y & 1) == 0 {
            let uv_off = ((oy_u + y) / 2) * uv_w + ox_u / 2;
            let u_row = &mut u_plane[uv_off..uv_off + (dw as usize) / 2];
            let v_row = &mut v_plane[uv_off..uv_off + (dw as usize) / 2];
            for (x, &si) in sx_lut.iter().enumerate() {
                let r = i32::from(src_row[si]);
                let g = i32::from(src_row[si + 1]);
                let b = i32::from(src_row[si + 2]);
                y_row[x] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
                if (x & 1) == 0 {
                    let hx = x >> 1;
                    u_row[hx] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128) as u8;
                    v_row[hx] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128) as u8;
                }
            }
        } else {
            for (x, &si) in sx_lut.iter().enumerate() {
                let r = i32::from(src_row[si]);
                let g = i32::from(src_row[si + 1]);
                let b = i32::from(src_row[si + 2]);
                y_row[x] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
            }
        }
    }
}

fn run_fmp4_reader(
    mut stdout: std::process::ChildStdout,
    init_slot: Arc<Mutex<Option<Fmp4Init>>>,
    tx: broadcast::Sender<Fmp4Fragment>,
    out_w: u32,
    out_h: u32,
    fps: u32,
    stop: Arc<AtomicBool>,
) {
    let mut ftyp_box: Option<Vec<u8>> = None;
    let mut pending_moof: Option<Vec<u8>> = None;
    let mut sps_pps_annex_b: Vec<u8> = Vec::new();
    let mut seq = 0u64;

    while !stop.load(Ordering::Acquire) {
        let mut hdr = [0u8; 8];
        if stdout.read_exact(&mut hdr).is_err() {
            break;
        }
        let size = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
        let kind = &hdr[4..8];
        if !(8..=8 * 1024 * 1024).contains(&size) {
            break;
        }
        let mut box_bytes = vec![0u8; size];
        box_bytes[..8].copy_from_slice(&hdr);
        if stdout.read_exact(&mut box_bytes[8..]).is_err() {
            break;
        }

        match kind {
            b"ftyp" => {
                ftyp_box = Some(box_bytes);
            }
            b"moov" => {
                let codec =
                    extract_avc1_codec(&box_bytes).unwrap_or_else(|| "avc1.42E01F".to_owned());
                sps_pps_annex_b = extract_avcc_sps_pps_annex_b(&box_bytes);
                let mut pkt =
                    Vec::with_capacity(5 + ftyp_box.as_ref().map_or(0, Vec::len) + box_bytes.len());
                pkt.extend_from_slice(b"FMP4");
                pkt.push(0x00); // tipo 0 = init segment (ftyp + moov)
                if let Some(ftyp) = ftyp_box.as_ref() {
                    pkt.extend_from_slice(ftyp);
                }
                pkt.extend_from_slice(&box_bytes);
                *init_slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(Fmp4Init {
                    codec,
                    width: out_w,
                    height: out_h,
                    packet: Arc::new(pkt),
                });
            }
            b"moof" => {
                pending_moof = Some(box_bytes);
            }
            b"mdat" => {
                if let Some(moof) = pending_moof.take() {
                    let is_keyframe =
                        mdat_contains_idr(&box_bytes) || is_sync_sample_moof(&moof) || seq == 0;
                    let annex_b = mdat_avcc_to_annex_b(
                        &box_bytes,
                        if is_keyframe { &sps_pps_annex_b } else { &[] },
                    );
                    let mut pkt = Vec::with_capacity(5 + moof.len() + box_bytes.len());
                    pkt.extend_from_slice(b"FMP4");
                    pkt.push(0x01); // tipo 1 = media fragment (moof + mdat)
                    pkt.extend_from_slice(&moof);
                    pkt.extend_from_slice(&box_bytes);
                    seq += 1;
                    let _ = tx.send(Fmp4Fragment {
                        seq,
                        is_keyframe,
                        fps: fps.max(30),
                        packet: Arc::new(pkt),
                        annex_b: Arc::new(annex_b),
                    });
                }
            }
            _ => {}
        }
    }
}

/// Extrai `avc1.PPCCLL` da caixa `avcC` dentro do `moov` para garantir
/// compatibilidade exata no `MediaSource.addSourceBuffer` da TV LG webOS.
pub fn extract_avc1_codec(moov: &[u8]) -> Option<String> {
    let pos = moov.windows(4).position(|w| w == b"avcC")?;
    let body = moov.get(pos + 4..pos + 8)?;
    Some(format!(
        "avc1.{:02x}{:02x}{:02x}",
        body[1], body[2], body[3]
    ))
}

/// Extrai SPS e PPS da caixa `avcC` em formato Annex-B (`00 00 00 01 <NALU>`)
/// para prefixar keyframes enviados via WebRTC RTP (RFC 6184).
pub fn extract_avcc_sps_pps_annex_b(moov: &[u8]) -> Vec<u8> {
    let Some(pos) = moov.windows(4).position(|w| w == b"avcC") else {
        return Vec::new();
    };
    let mut off = pos + 4;
    // AVCDecoderConfigurationRecord:
    // [0] version, [1] profile, [2] compat, [3] level, [4] lengthSizeMinusOne, [5] numSPS (&0x1F)
    if off + 6 > moov.len() {
        return Vec::new();
    }
    let num_sps = (moov[off + 5] & 0x1F) as usize;
    off += 6;
    let mut out = Vec::new();
    for _ in 0..num_sps {
        if off + 2 > moov.len() {
            return out;
        }
        let len = u16::from_be_bytes([moov[off], moov[off + 1]]) as usize;
        off += 2;
        if off + len > moov.len() {
            return out;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&moov[off..off + len]);
        off += len;
    }
    if off >= moov.len() {
        return out;
    }
    let num_pps = moov[off] as usize;
    off += 1;
    for _ in 0..num_pps {
        if off + 2 > moov.len() {
            return out;
        }
        let len = u16::from_be_bytes([moov[off], moov[off + 1]]) as usize;
        off += 2;
        if off + len > moov.len() {
            return out;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&moov[off..off + len]);
        off += len;
    }
    out
}

/// Converte as NALUs length-prefixed (AVCC) dentro de `mdat` para Annex-B
/// (`00 00 00 01 <NALU>`), opcionalmente prefixando SPS+PPS (para keyframes).
pub fn mdat_avcc_to_annex_b(mdat: &[u8], sps_pps_prefix: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(sps_pps_prefix.len() + mdat.len());
    out.extend_from_slice(sps_pps_prefix);
    let mut off = 8usize;
    while off + 5 <= mdat.len() {
        let nal_len =
            u32::from_be_bytes([mdat[off], mdat[off + 1], mdat[off + 2], mdat[off + 3]]) as usize;
        if nal_len == 0 || off + 4 + nal_len > mdat.len() {
            break;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&mdat[off + 4..off + 4 + nal_len]);
        off += 4 + nal_len;
    }
    out
}

/// Percorre as NALUs em formato AVCC (tamanho big-endian de 4 bytes + payload)
/// dentro de uma caixa `mdat` e retorna `true` se houver uma fatia IDR (tipo 5).
/// Garante detecção confiável de keyframes em qualquer encoder (`h264_amf`,
/// `h264_nvenc`, `h264_qsv`, `libx264`), mesmo quando `trun`/`tfhd` omitem flags.
fn mdat_contains_idr(mdat: &[u8]) -> bool {
    let mut off = 8usize;
    while off + 5 <= mdat.len() {
        let nal_len =
            u32::from_be_bytes([mdat[off], mdat[off + 1], mdat[off + 2], mdat[off + 3]]) as usize;
        if nal_len == 0 || off + 4 + nal_len > mdat.len() {
            break;
        }
        let nal_type = mdat[off + 4] & 0x1F;
        if nal_type == 5 {
            return true;
        }
        off += 4 + nal_len;
    }
    false
}

/// Verifica se o fragmento `moof` inicia com um quadro IDR (keyframe) olhando
/// `first_sample_flags` no `trun` ou `default_sample_flags` no `tfhd`.
/// Na especificação ISO BMFF (14496-12): `sample_is_non_sync_sample` é o bit 16
/// (`0x0001_0000`) de `sample_flags` (0 significa keyframe / sync sample)!
fn is_sync_sample_moof(moof: &[u8]) -> bool {
    // Procura `trun`: flags nos bytes 1..4; se bit 0x000004 (`first-sample-flags-present`)
    // estiver ativo, first_sample_flags fica logo após sample_count (+ data_offset se 0x01).
    if let Some(pos) = moof.windows(4).position(|w| w == b"trun") {
        let base = pos + 4;
        if let Some(hdr) = moof.get(base..base + 12) {
            let tr_flags = u32::from_be_bytes([0, hdr[1], hdr[2], hdr[3]]);
            if (tr_flags & 0x000004) != 0 {
                let offset = base + 8 + if (tr_flags & 0x000001) != 0 { 4 } else { 0 };
                if let Some(f) = moof.get(offset..offset + 4) {
                    let sf = u32::from_be_bytes([f[0], f[1], f[2], f[3]]);
                    return (sf & 0x0001_0000) == 0;
                }
            }
        }
    }
    // Fallback via `tfhd` default_sample_flags (bit 0x000020)
    if let Some(pos) = moof.windows(4).position(|w| w == b"tfhd") {
        let base = pos + 4;
        if let Some(hdr) = moof.get(base..base + 8) {
            let tf_flags = u32::from_be_bytes([0, hdr[1], hdr[2], hdr[3]]);
            if (tf_flags & 0x000020) != 0 {
                let mut off = base + 8; // version+flags (4) + track_id (4)
                if (tf_flags & 0x000001) != 0 {
                    off += 8;
                }
                if (tf_flags & 0x000002) != 0 {
                    off += 4;
                }
                if (tf_flags & 0x000008) != 0 {
                    off += 4;
                }
                if (tf_flags & 0x000010) != 0 {
                    off += 4;
                }
                if let Some(f) = moof.get(off..off + 4) {
                    let sf = u32::from_be_bytes([f[0], f[1], f[2], f[3]]);
                    return (sf & 0x0001_0000) == 0;
                }
            }
        }
    }
    false
}

fn probe_ffmpeg(candidate: &Path) -> bool {
    let mut cmd = Command::new(candidate);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn discover_ffmpeg_default() -> Option<PathBuf> {
    if let Some(env_bin) = std::env::var_os("FFMPEG_BIN") {
        let p = PathBuf::from(env_bin);
        if probe_ffmpeg(&p) {
            return Some(p);
        }
    }
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let p = PathBuf::from(name);
    if probe_ffmpeg(&p) {
        return Some(p);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_avc1_codec_from_moov_bytes() {
        let sample = [
            0x00, 0x00, 0x00, 0x10, b'a', b'v', b'c', b'C', 0x01, 0x42, 0x40, 0x2a,
        ];
        assert_eq!(extract_avc1_codec(&sample).as_deref(), Some("avc1.42402a"));
    }

    #[test]
    fn detects_idr_nal_inside_avcc_mdat() {
        // mdat contendo SEI (tipo 6) seguido de IDR (tipo 5)
        let idr_mdat = [
            0x00, 0x00, 0x00, 0x16, b'm', b'd', b'a', b't', 0x00, 0x00, 0x00, 0x02, 0x06, 0xaa,
            0x00, 0x00, 0x00, 0x04, 0x65, 0x88, 0x84, 0x00,
        ];
        assert!(mdat_contains_idr(&idr_mdat));

        // mdat contendo apenas P-frame (tipo 1)
        let p_mdat = [
            0x00, 0x00, 0x00, 0x10, b'm', b'd', b'a', b't', 0x00, 0x00, 0x00, 0x04, 0x41, 0x9a,
            0x00, 0x01,
        ];
        assert!(!mdat_contains_idr(&p_mdat));
    }

    #[test]
    fn converts_avcc_sps_pps_and_mdat_to_annex_b() {
        let moov = [
            0x00, 0x00, 0x00, 0x1b, b'a', b'v', b'c', b'C', 0x01, 0x42, 0xc0, 0x2a, 0xff, 0xe1,
            0x00, 0x03, 0x67, 0x42, 0xc0, // 1 SPS (3 bytes)
            0x01, 0x00, 0x02, 0x68, 0xce, // 1 PPS (2 bytes)
        ];
        let sps_pps = extract_avcc_sps_pps_annex_b(&moov);
        assert_eq!(
            sps_pps,
            vec![0, 0, 0, 1, 0x67, 0x42, 0xc0, 0, 0, 0, 1, 0x68, 0xce]
        );
        let mdat = [
            0x00, 0x00, 0x00, 0x0f, b'm', b'd', b'a', b't', 0x00, 0x00, 0x00, 0x03, 0x65, 0x88,
            0x84,
        ];
        let annex = mdat_avcc_to_annex_b(&mdat, &sps_pps);
        assert_eq!(
            annex,
            vec![
                0, 0, 0, 1, 0x67, 0x42, 0xc0, 0, 0, 0, 1, 0x68, 0xce, 0, 0, 0, 1, 0x65, 0x88, 0x84
            ]
        );
    }

    #[test]
    fn blits_centered_rgba_to_yuv420p_with_black_letterbox() {
        // Quadro branco 4:3 (4x4 com aspect 4/3) em saída 16:9 (16x8) -> pillarbox preto nas bordas
        let src = LatestRgb {
            w: 4,
            h: 4,
            aspect: 4.0 / 3.0,
            rgba: vec![255u8; 4 * 4 * 4],
        };
        let mut dst = vec![0u8; 16 * 8 * 3 / 2];
        blit_centered_rgba_to_yuv420p(&src, 16, 8, &mut dst);
        let y_len = 16 * 8;
        let uv_len = y_len / 4;
        // Borda esquerda (x=0, y=0) deve ser preto BT.601 (Y=16, U=128, V=128)
        assert_eq!(dst[0], 16);
        assert_eq!(dst[y_len], 128);
        assert_eq!(dst[y_len + uv_len], 128);
        // Centro (x=8, y=4) deve ser branco BT.601 (Y=235, U=128, V=128)
        assert_eq!(dst[4 * 16 + 8], 235);
        assert_eq!(dst[y_len + 2 * 8 + 4], 128);
        assert_eq!(dst[y_len + uv_len + 2 * 8 + 4], 128);
    }
}
