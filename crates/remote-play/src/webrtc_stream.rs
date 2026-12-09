//! Streaming de vídeo H.264 por WebRTC (UDP RTP / RFC 6184) com latência ultrabaixa
//! (< 40 ms glass-to-glass) para LG webOS TV e navegadores modernos.
//!
//! Ao contrário de MSE (`<video>` + `MediaSource`), que no LG webOS Starfish força
//! um buffer de pré-carregamento de ~900 ms voltado a VOD, o pipeline WebRTC entrega
//! NALUs H.264 Annex-B direto no decodificador em hardware em tempo real da TV.

use crate::config::ClientKind;
use crate::SharedCore;
use bytes::Bytes;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use webrtc::api::interceptor_registry::register_default_interceptors;
use webrtc::api::media_engine::{MediaEngine, MIME_TYPE_H264};
use webrtc::api::APIBuilder;
use webrtc::interceptor::registry::Registry;
use webrtc::media::Sample;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::rtp_transceiver::rtp_codec::{
    RTCRtpCodecCapability, RTCRtpCodecParameters, RTPCodecType,
};
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;
use webrtc::track::track_local::TrackLocal;

/// Aceita um SDP Offer de vídeo H.264 (non-trickle / WHIP-style), negocia ICE
/// na LAN, inicia o bombeamento de quadros H.264 Annex-B vindos do `H264StreamHub`
/// e devolve o SDP Answer pronto com candidatos locais embutidos.
pub async fn accept_webrtc_offer(
    core: Arc<SharedCore>,
    offer_sdp: String,
    peer_ip: String,
    kind: ClientKind,
) -> Result<String, String> {
    if !core.h264.is_available() {
        return Err("ffmpeg indisponível para WebRTC H.264".to_owned());
    }

    let h264_guard = core.h264.add_viewer()?;

    // Registra apenas H.264 Constrained Baseline (42e01f / 42001f) compatível com
    // o decodificador em hardware do LG webOS Chromium 87 e navegadores modernos.
    let mut media_engine = MediaEngine::default();
    for (pt, fmtp) in [
        (
            102u8,
            "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f",
        ),
        (
            104u8,
            "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42001f",
        ),
    ] {
        media_engine
            .register_codec(
                RTCRtpCodecParameters {
                    capability: RTCRtpCodecCapability {
                        mime_type: MIME_TYPE_H264.to_owned(),
                        clock_rate: 90_000,
                        channels: 0,
                        sdp_fmtp_line: fmtp.to_owned(),
                        rtcp_feedback: vec![],
                    },
                    payload_type: pt,
                    ..Default::default()
                },
                RTPCodecType::Video,
            )
            .map_err(|e| format!("register H264 codec: {e}"))?;
    }

    let mut registry = Registry::new();
    registry = register_default_interceptors(registry, &mut media_engine)
        .map_err(|e| format!("register interceptors: {e}"))?;

    let api = APIBuilder::new()
        .with_media_engine(media_engine)
        .with_interceptor_registry(registry)
        .build();

    let pc = Arc::new(
        api.new_peer_connection(RTCConfiguration::default())
            .await
            .map_err(|e| format!("new_peer_connection: {e}"))?,
    );

    let video_track = Arc::new(TrackLocalStaticSample::new(
        RTCRtpCodecCapability {
            mime_type: MIME_TYPE_H264.to_owned(),
            ..Default::default()
        },
        "reemu-video".to_owned(),
        "reemu-stream".to_owned(),
    ));

    let rtp_sender = pc
        .add_track(Arc::clone(&video_track) as Arc<dyn TrackLocal + Send + Sync>)
        .await
        .map_err(|e| format!("add_track: {e}"))?;

    // Drena pacotes RTCP recebidos (obrigatório para o interceptor do webrtc-rs)
    tokio::spawn(async move {
        let mut rtcp_buf = vec![0u8; 1500];
        while rtp_sender.read(&mut rtcp_buf).await.is_ok() {}
    });

    let connected = Arc::new(Notify::new());
    let stop = Arc::new(AtomicBool::new(false));
    let stop_notify = Arc::new(Notify::new());

    {
        let connected_cb = Arc::clone(&connected);
        let stop_cb = Arc::clone(&stop);
        let stop_notify_cb = Arc::clone(&stop_notify);
        let peer_ip_cb = peer_ip.clone();
        pc.on_peer_connection_state_change(Box::new(move |s: RTCPeerConnectionState| {
            log::info!("remote-play: WebRTC ({peer_ip_cb}) estado = {s}");
            match s {
                RTCPeerConnectionState::Connected => {
                    connected_cb.notify_one();
                }
                RTCPeerConnectionState::Disconnected
                | RTCPeerConnectionState::Failed
                | RTCPeerConnectionState::Closed => {
                    stop_cb.store(true, Ordering::Release);
                    stop_notify_cb.notify_waiters();
                }
                _ => {}
            }
            Box::pin(async {})
        }));
    }

    let offer = RTCSessionDescription::offer(offer_sdp)
        .map_err(|e| format!("parse SDP offer: {e}"))?;
    pc.set_remote_description(offer)
        .await
        .map_err(|e| format!("set_remote_description: {e}"))?;

    let answer = pc
        .create_answer(None)
        .await
        .map_err(|e| format!("create_answer: {e}"))?;

    let mut gather_complete = pc.gathering_complete_promise().await;
    pc.set_local_description(answer)
        .await
        .map_err(|e| format!("set_local_description: {e}"))?;

    // Na LAN a coleta de candidatos ICE leva < 40 ms
    let _ = tokio::time::timeout(Duration::from_secs(2), gather_complete.recv()).await;

    let local_sdp = pc
        .local_description()
        .await
        .map(|d| d.sdp)
        .ok_or_else(|| "local_description ausente".to_owned())?;

    // Tarefa assíncrona que bombeia NALUs H.264 Annex-B em tempo real enquanto
    // o peer estiver conectado; ao encerrar, solta `h264_guard` (desliga o FFmpeg).
    let core_task = Arc::clone(&core);
    let pc_task = Arc::clone(&pc);
    tokio::spawn(async move {
        let _guard = h264_guard;
        let label = match kind {
            ClientKind::WebosTv => format!("LG webOS TV WebRTC ({peer_ip})"),
            ClientKind::Chromecast => format!("Chromecast WebRTC ({peer_ip})"),
            _ => format!("TV WebRTC ({peer_ip})"),
        };
        let _sess = core_task.register_active_session(label, kind);

        // Aguarda até 8 s pelo handshake ICE/DTLS da TV
        let ready = tokio::select! {
            _ = connected.notified() => true,
            _ = stop_notify.notified() => false,
            _ = tokio::time::sleep(Duration::from_secs(8)) => false,
        };
        if !ready || stop.load(Ordering::Acquire) {
            let _ = pc_task.close().await;
            return;
        }

        let mut rx = core_task.h264.subscribe();
        let mut synced_keyframe = false;
        let mut last_sample_at: Option<Instant> = None;

        loop {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let frag = tokio::select! {
                biased;
                _ = stop_notify.notified() => break,
                res = rx.recv() => match res {
                    Ok(f) => f,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        synced_keyframe = false;
                        last_sample_at = None;
                        continue;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            };

            if frag.annex_b.is_empty() {
                continue;
            }
            if !synced_keyframe {
                if !frag.is_keyframe {
                    continue;
                }
                synced_keyframe = true;
            }

            // Usa o delta real entre quadros do emulador (ex.: 60,0988 Hz no NES/SNES,
            // 59,94 Hz no GC/PS2, 50 Hz em PAL) para que o relógio RTP 90 kHz bata
            // exatamente com o scrolling horizontal sem drift nem duplicação de quadro.
            let now = Instant::now();
            let nominal = Duration::from_nanos(1_000_000_000 / u64::from(frag.fps.max(30)));
            let dur = match last_sample_at {
                Some(prev) => now
                    .saturating_duration_since(prev)
                    .clamp(Duration::from_millis(12), Duration::from_millis(45)),
                None => nominal,
            };
            last_sample_at = Some(now);

            let sample = Sample {
                data: Bytes::copy_from_slice(&frag.annex_b),
                duration: dur,
                ..Default::default()
            };
            if video_track.write_sample(&sample).await.is_err() {
                break;
            }
        }

        let _ = pc_task.close().await;
        log::info!("remote-play: sessão WebRTC ({peer_ip}) encerrada");
    });

    Ok(local_sdp)
}
