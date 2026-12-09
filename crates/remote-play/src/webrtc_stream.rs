//! Streaming de vídeo H.264 por WebRTC (UDP RTP / RFC 6184) com latência ultrabaixa
//! (< 40 ms glass-to-glass) para LG webOS TV, Google TV e navegadores modernos.
//!
//! Ao contrário de MSE (`<video>` + `MediaSource`), que no LG webOS Starfish força
//! um buffer de pré-carregamento de ~900 ms voltado a VOD, o pipeline WebRTC entrega
//! NALUs H.264 Annex-B direto no decodificador em hardware em tempo real da TV.

use crate::config::ClientKind;
use crate::SharedCore;
use bytes::Bytes;
use rand::RngExt;
use rtc::media::Sample;
use rtc::media_stream::MediaStreamTrack;
use rtc::peer_connection::configuration::media_engine::MIME_TYPE_H264;
use rtc::rtp_transceiver::rtp_sender::{
    RTCRtpCodec, RTCRtpCodecParameters, RTCRtpCodingParameters, RTCRtpEncodingParameters,
    RtpCodecKind,
};
use rtc::rtp_transceiver::{PayloadType, SSRC};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use webrtc::media_stream::track_local::static_sample::TrackLocalStaticSample;
use webrtc::media_stream::track_local::TrackLocal;
use webrtc::peer_connection::{
    register_default_interceptors, MediaEngine, PeerConnection, PeerConnectionBuilder,
    PeerConnectionEventHandler, RTCConfigurationBuilder, RTCIceGatheringState,
    RTCPeerConnectionState, RTCSessionDescription, Registry,
};

struct WebRtcEvents {
    gather_done: Arc<Notify>,
    connected: Arc<Notify>,
    stop: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    peer_ip: String,
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for WebRtcEvents {
    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            self.gather_done.notify_waiters();
        }
    }

    async fn on_connection_state_change(&self, state: RTCPeerConnectionState) {
        log::info!("remote-play: WebRTC ({}) estado = {state}", self.peer_ip);
        match state {
            RTCPeerConnectionState::Connected => {
                self.connected.notify_one();
            }
            RTCPeerConnectionState::Disconnected
            | RTCPeerConnectionState::Failed
            | RTCPeerConnectionState::Closed => {
                self.stop.store(true, Ordering::Release);
                self.stop_notify.notify_waiters();
            }
            _ => {}
        }
    }
}

struct PreparedAnswer {
    pc: Arc<dyn PeerConnection>,
    video_track: Arc<TrackLocalStaticSample>,
    ssrc: SSRC,
    payload_type: PayloadType,
    answer_sdp: String,
    connected: Arc<Notify>,
    stop: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
}

fn h264_codec_params(payload_type: PayloadType, profile_level_id: &str) -> RTCRtpCodecParameters {
    RTCRtpCodecParameters {
        rtp_codec: RTCRtpCodec {
            mime_type: MIME_TYPE_H264.to_owned(),
            clock_rate: 90_000,
            channels: 0,
            sdp_fmtp_line: format!(
                "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id={profile_level_id}"
            ),
            rtcp_feedback: vec![],
        },
        payload_type,
    }
}

async fn negotiate_h264_answer(
    offer_sdp: String,
    peer_ip: String,
) -> Result<PreparedAnswer, String> {
    // Registra H.264 Constrained Baseline (42e01f / 42001f) compatível com
    // o decodificador em hardware do LG webOS Chromium 87, Google TV e navegadores.
    let codec_cb = h264_codec_params(102, "42e01f");
    let codec_b = h264_codec_params(104, "42001f");

    let mut media_engine = MediaEngine::default();
    media_engine
        .register_codec(codec_cb.clone(), RtpCodecKind::Video)
        .map_err(|e| format!("register H264 42e01f: {e}"))?;
    media_engine
        .register_codec(codec_b.clone(), RtpCodecKind::Video)
        .map_err(|e| format!("register H264 42001f: {e}"))?;

    let registry = register_default_interceptors(Registry::new(), &mut media_engine)
        .map_err(|e| format!("register interceptors: {e}"))?;

    let gather_done = Arc::new(Notify::new());
    let connected = Arc::new(Notify::new());
    let stop = Arc::new(AtomicBool::new(false));
    let stop_notify = Arc::new(Notify::new());

    let handler = Arc::new(WebRtcEvents {
        gather_done: Arc::clone(&gather_done),
        connected: Arc::clone(&connected),
        stop: Arc::clone(&stop),
        stop_notify: Arc::clone(&stop_notify),
        peer_ip,
    });

    let pc: Arc<dyn PeerConnection> = Arc::new(
        PeerConnectionBuilder::new()
            .with_configuration(RTCConfigurationBuilder::new().build())
            .with_media_engine(media_engine)
            .with_interceptor_registry(registry)
            .with_handler(handler)
            .with_udp_addrs(vec!["0.0.0.0:0".to_owned(), "127.0.0.1:0".to_owned()])
            .build()
            .await
            .map_err(|e| format!("new_peer_connection: {e}"))?,
    );

    let (ssrc_cb, ssrc_b) = {
        let mut rng = rand::rng();
        let cb: SSRC = rng.random::<u32>().max(1);
        let mut b: SSRC = rng.random::<u32>().max(1);
        if b == cb {
            b = cb.wrapping_add(1).max(1);
        }
        (cb, b)
    };

    let video_track = Arc::new(
        TrackLocalStaticSample::new(
            Instant::now(),
            MediaStreamTrack::new(
                "reemu-stream".to_owned(),
                "reemu-video".to_owned(),
                "ReEmu Video".to_owned(),
                RtpCodecKind::Video,
                vec![
                    RTCRtpEncodingParameters {
                        rtp_coding_parameters: RTCRtpCodingParameters {
                            ssrc: Some(ssrc_cb),
                            ..Default::default()
                        },
                        codec: codec_cb.rtp_codec,
                        ..Default::default()
                    },
                    RTCRtpEncodingParameters {
                        rtp_coding_parameters: RTCRtpCodingParameters {
                            ssrc: Some(ssrc_b),
                            ..Default::default()
                        },
                        codec: codec_b.rtp_codec,
                        ..Default::default()
                    },
                ],
            ),
        )
        .map_err(|e| format!("TrackLocalStaticSample: {e}"))?,
    );

    let rtp_sender = pc
        .add_track(Arc::clone(&video_track) as Arc<dyn TrackLocal>)
        .await
        .map_err(|e| format!("add_track: {e}"))?;

    // Drena eventos RTCP recebidos (Receiver Reports / PLI) para não acumular na fila
    let track_rtcp = Arc::clone(&video_track);
    tokio::spawn(async move { while track_rtcp.poll().await.is_some() {} });

    let offer =
        RTCSessionDescription::offer(offer_sdp).map_err(|e| format!("parse SDP offer: {e}"))?;
    pc.set_remote_description(offer)
        .await
        .map_err(|e| format!("set_remote_description: {e}"))?;

    let answer = pc
        .create_answer(None)
        .await
        .map_err(|e| format!("create_answer: {e}"))?;

    let gather_wait = gather_done.notified();
    pc.set_local_description(answer)
        .await
        .map_err(|e| format!("set_local_description: {e}"))?;

    // Na LAN a coleta de candidatos ICE locais leva < 40 ms
    let _ = tokio::time::timeout(Duration::from_secs(2), gather_wait).await;

    let answer_sdp = pc
        .local_description()
        .await
        .map(|d| d.sdp)
        .ok_or_else(|| "local_description ausente".to_owned())?;

    let send_params = rtp_sender
        .get_parameters()
        .await
        .map_err(|e| format!("get_parameters: {e}"))?;
    let payload_type = send_params
        .rtp_parameters
        .codecs
        .first()
        .map(|c| c.payload_type)
        .ok_or_else(|| "nenhum codec H.264 compatível no SDP Offer".to_owned())?;
    let ssrc = send_params
        .encodings
        .first()
        .and_then(|e| e.rtp_coding_parameters.ssrc)
        .unwrap_or(ssrc_cb);

    Ok(PreparedAnswer {
        pc,
        video_track,
        ssrc,
        payload_type,
        answer_sdp,
        connected,
        stop,
        stop_notify,
    })
}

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
    let prepared = negotiate_h264_answer(offer_sdp, peer_ip.clone()).await?;
    let answer_sdp = prepared.answer_sdp.clone();

    // Tarefa assíncrona que bombeia NALUs H.264 Annex-B em tempo real enquanto
    // o peer estiver conectado; ao encerrar, solta `h264_guard` (desliga o FFmpeg).
    let core_task = Arc::clone(&core);
    tokio::spawn(async move {
        let _guard = h264_guard;
        let PreparedAnswer {
            pc,
            video_track,
            ssrc,
            payload_type,
            connected,
            stop,
            stop_notify,
            ..
        } = prepared;

        let label = match kind {
            ClientKind::WebosTv => format!("LG webOS TV WebRTC ({peer_ip})"),
            ClientKind::Chromecast => format!("Chromecast WebRTC ({peer_ip})"),
            ClientKind::GoogleTv => format!("Google TV WebRTC ({peer_ip})"),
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
            let _ = pc.close().await;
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
                timestamp: now,
                duration: dur,
                ..Sample::new(now)
            };
            if video_track
                .sample_writer(ssrc, payload_type)
                .write_sample(&sample)
                .await
                .is_err()
            {
                break;
            }
        }

        let _ = pc.close().await;
        log::info!("remote-play: sessão WebRTC ({peer_ip}) encerrada");
    });

    Ok(answer_sdp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtc::rtp_transceiver::{RTCRtpTransceiverDirection, RTCRtpTransceiverInit};

    struct NoopHandler {
        gather_done: Arc<Notify>,
    }

    #[async_trait::async_trait]
    impl PeerConnectionEventHandler for NoopHandler {
        async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
            if state == RTCIceGatheringState::Complete {
                self.gather_done.notify_waiters();
            }
        }
    }

    #[tokio::test]
    async fn negotiates_h264_sdp_offer_answer_for_42001f_and_42e01f() {
        for (offer_pt, profile) in [(98u8, "42001f"), (106u8, "42e01f")] {
            let mut engine = MediaEngine::default();
            engine
                .register_codec(h264_codec_params(offer_pt, profile), RtpCodecKind::Video)
                .unwrap();
            let gather_done = Arc::new(Notify::new());
            let client_pc = PeerConnectionBuilder::new()
                .with_configuration(RTCConfigurationBuilder::new().build())
                .with_media_engine(engine)
                .with_handler(Arc::new(NoopHandler {
                    gather_done: Arc::clone(&gather_done),
                }))
                .with_udp_addrs(vec!["127.0.0.1:0".to_owned()])
                .build()
                .await
                .unwrap();

            client_pc
                .add_transceiver_from_kind(
                    RtpCodecKind::Video,
                    Some(RTCRtpTransceiverInit {
                        direction: RTCRtpTransceiverDirection::Recvonly,
                        streams: vec![],
                        send_encodings: vec![],
                    }),
                )
                .await
                .unwrap();

            let offer = client_pc.create_offer(None).await.unwrap();
            let wait = gather_done.notified();
            client_pc.set_local_description(offer).await.unwrap();
            let _ = tokio::time::timeout(Duration::from_secs(2), wait).await;
            let offer_sdp = client_pc.local_description().await.unwrap().sdp;

            let prepared = negotiate_h264_answer(offer_sdp, "127.0.0.1".to_owned())
                .await
                .unwrap();
            assert!(
                prepared.answer_sdp.contains("H264/90000"),
                "SDP Answer precisa negociar H.264: {}",
                prepared.answer_sdp
            );
            assert!(
                prepared.answer_sdp.contains("a=sendonly"),
                "SDP Answer precisa responder em modo sendonly: {}",
                prepared.answer_sdp
            );
            assert!(
                prepared.answer_sdp.contains("a=candidate:"),
                "SDP Answer precisa embutir candidatos ICE locais: {}",
                prepared.answer_sdp
            );
            assert_eq!(prepared.payload_type, offer_pt);

            client_pc
                .set_remote_description(RTCSessionDescription::answer(prepared.answer_sdp).unwrap())
                .await
                .unwrap();

            let _ = prepared.pc.close().await;
            let _ = client_pc.close().await;
        }
    }
}
