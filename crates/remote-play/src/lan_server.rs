//! Servidor HTTP + WebSocket na LAN (`47990`) para:
//! - Clientes Google TV / LG webOS TV / Android TV / navegador (`/tv`);
//! - Google Cast Custom Web Receiver (`/receiver`);
//! - Controle Wi-Fi / ponte Bluetooth de celular (`/gamepad`);
//! - API REST da biblioteca, capas em miniatura cacheada, hero/logo e sessão;
//! - Stream MJPEG direto (`/stream/video.mjpg`) para fallback Cast Default Receiver;
//! - Canais WebSocket de mídia com controle de fluxo por crédito (`/ws/media`),
//!   gamepad binário baixa latência (`/ws/input`) e sinalização WebRTC (`/ws/signal`).

use crate::config::{ClientKind, PairedClient};
use crate::web_assets::{CAST_RECEIVER_HTML, TV_CLIENT_HTML, WIFI_GAMEPAD_HTML};
use crate::{RemoteGamepadFrame, SharedCore};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

pub async fn run_lan_server(core: Arc<SharedCore>, mut stop_rx: watch::Receiver<bool>) {
    let port = core
        .config
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .lan_port;
    let Ok(listener) = TcpListener::bind(("0.0.0.0", port)).await else {
        log::warn!("remote-play: porta LAN HTTP {port} indisponível");
        return;
    };
    log::info!("remote-play: servidor LAN escutando em 0.0.0.0:{port}");

    loop {
        tokio::select! {
            _ = stop_rx.changed() => break,
            res = listener.accept() => {
                if let Ok((stream, peer)) = res {
                    let _ = stream.set_nodelay(true);
                    let c = Arc::clone(&core);
                    tokio::spawn(async move {
                        let _ = handle_connection(stream, peer.ip().to_string(), c).await;
                    });
                }
            }
        }
    }
}

struct RawHttpRequest {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

async fn read_http_request(
    stream: &mut TcpStream,
    leftover: &mut Vec<u8>,
) -> std::io::Result<Option<RawHttpRequest>> {
    let mut buf = std::mem::take(leftover);
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_subsequence(&buf, b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > 64 * 1024 {
            return Ok(None);
        }
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
    };

    let head_str = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head_str.lines();
    let Some(req_line) = lines.next() else {
        return Ok(None);
    };
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let target = parts.next().unwrap_or("/");
    let (raw_path, qs) = target.split_once('?').unwrap_or((target, ""));
    let path = percent_decode(raw_path);
    let mut query = HashMap::new();
    for pair in qs.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            query.insert(percent_decode(k), percent_decode(v));
        }
    }

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0)
        .min(512 * 1024);

    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    if body.len() > content_len {
        *leftover = body.split_off(content_len);
    }

    Ok(Some(RawHttpRequest {
        method,
        path,
        query,
        headers,
        body,
    }))
}

async fn handle_connection(
    mut stream: TcpStream,
    peer_ip: String,
    core: Arc<SharedCore>,
) -> std::io::Result<()> {
    // HTTP/1.1 Keep-Alive: reutiliza o mesmo socket TCP para dezenas de capas
    // e chamadas da biblioteca, eliminando o atraso de handshakes repetidos na TV.
    let mut leftover = Vec::new();
    loop {
        let req_opt = match tokio::time::timeout(
            std::time::Duration::from_secs(15),
            read_http_request(&mut stream, &mut leftover),
        )
        .await
        {
            Ok(Ok(r)) => r,
            _ => return Ok(()),
        };
        let Some(req) = req_opt else {
            return Ok(());
        };
        let keep_alive = !req
            .headers
            .get("connection")
            .is_some_and(|v| v.to_ascii_lowercase().contains("close"));

        // Upgrade WebSocket?
        let is_ws = req
            .headers
            .get("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
        if is_ws {
            let token = extract_token(&req);
            if !core.verify_token(token.as_deref()) {
                write_response(
                    &mut stream,
                    401,
                    "text/plain",
                    b"unauthorized",
                    false,
                    false,
                )
                .await?;
                return Ok(());
            }
            let Some(ws_key) = req.headers.get("sec-websocket-key") else {
                write_response(
                    &mut stream,
                    400,
                    "text/plain",
                    b"missing ws key",
                    false,
                    false,
                )
                .await?;
                return Ok(());
            };
            let accept = derive_accept_key(ws_key.as_bytes());
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            stream.write_all(resp.as_bytes()).await?;
            stream.flush().await?;
            let ws = WebSocketStream::from_raw_socket(stream, Role::Server, None).await;
            match req.path.as_str() {
                "/ws/media" => {
                    let kind = match req.query.get("kind").map(String::as_str) {
                        Some("webos_tv") => ClientKind::WebosTv,
                        Some("chromecast") => ClientKind::Chromecast,
                        _ => ClientKind::GoogleTv,
                    };
                    let codec_q = req.query.get("codec").map(String::as_str);
                    if codec_q == Some("audio") {
                        handle_ws_audio_only(ws, core).await;
                    } else if codec_q == Some("h264") && core.h264.is_available() {
                        handle_ws_media_h264(ws, core, peer_ip, kind).await;
                    } else {
                        handle_ws_media(ws, core, peer_ip, kind).await;
                    }
                }
                "/ws/input" => {
                    let name = req
                        .query
                        .get("name")
                        .cloned()
                        .unwrap_or_else(|| format!("Controle ({peer_ip})"));
                    handle_ws_input(ws, core, peer_ip, name).await;
                }
                "/ws/signal" => handle_ws_signal(ws).await,
                _ => {}
            }
            return Ok(());
        }

        // CORS preflight para apps webOS (`file://`) e Custom Web Receiver
        if req.method == "OPTIONS" {
            let conn = if keep_alive { "keep-alive" } else { "close" };
            let resp = format!(
                "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nContent-Length: 0\r\nConnection: {conn}\r\n\r\n"
            );
            stream.write_all(resp.as_bytes()).await?;
            stream.flush().await?;
            if !keep_alive {
                return Ok(());
            }
            continue;
        }

        // Páginas públicas e ping de descoberta
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/") | ("GET", "/tv") => {
                write_response(
                    &mut stream,
                    200,
                    "text/html; charset=utf-8",
                    TV_CLIENT_HTML.as_bytes(),
                    keep_alive,
                    false,
                )
                .await?;
                if !keep_alive {
                    return Ok(());
                }
                continue;
            }
            ("GET", "/receiver") => {
                write_response(
                    &mut stream,
                    200,
                    "text/html; charset=utf-8",
                    CAST_RECEIVER_HTML.as_bytes(),
                    keep_alive,
                    false,
                )
                .await?;
                if !keep_alive {
                    return Ok(());
                }
                continue;
            }
            ("GET", "/gamepad") => {
                write_response(
                    &mut stream,
                    200,
                    "text/html; charset=utf-8",
                    WIFI_GAMEPAD_HTML.as_bytes(),
                    keep_alive,
                    false,
                )
                .await?;
                if !keep_alive {
                    return Ok(());
                }
                continue;
            }
            ("GET", "/api/v1/ping") => {
                let (host_name, lan_port) = {
                    let cfg = core.config.lock().unwrap_or_else(|p| p.into_inner());
                    (cfg.host_name.clone(), cfg.lan_port)
                };
                let body = serde_json::json!({
                    "app": "reemu",
                    "version": env!("CARGO_PKG_VERSION"),
                    "hostName": host_name,
                    "lanPort": lan_port,
                })
                .to_string();
                write_response(
                    &mut stream,
                    200,
                    "application/json",
                    body.as_bytes(),
                    keep_alive,
                    false,
                )
                .await?;
                if !keep_alive {
                    return Ok(());
                }
                continue;
            }
            ("POST", "/api/v1/pair") => {
                handle_api_pair(&mut stream, &req.body, &core, keep_alive).await?;
                if !keep_alive {
                    return Ok(());
                }
                continue;
            }
            _ => {}
        }

        // Endpoints protegidos por token
        let token = extract_token(&req);
        if !core.verify_token(token.as_deref()) {
            write_response(
                &mut stream,
                401,
                "application/json",
                br#"{"error":"unauthorized"}"#,
                keep_alive,
                false,
            )
            .await?;
            if !keep_alive {
                return Ok(());
            }
            continue;
        }

        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/v1/info") => {
                let host_name = core
                    .config
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .host_name
                    .clone();
                let active_rom_id = core.library.as_ref().and_then(|l| l.active_rom_id());
                let json = serde_json::json!({
                    "hostName": host_name,
                    "activeRomId": active_rom_id,
                    "viewers": core.media.viewer_count(),
                })
                .to_string();
                write_response(
                    &mut stream,
                    200,
                    "application/json",
                    json.as_bytes(),
                    keep_alive,
                    false,
                )
                .await?;
            }
            ("GET", "/api/v1/library") => {
                let games = core
                    .library
                    .as_ref()
                    .map(|l| l.list_games())
                    .unwrap_or_default();
                let json = serde_json::json!({ "games": games }).to_string();
                write_response(
                    &mut stream,
                    200,
                    "application/json",
                    json.as_bytes(),
                    keep_alive,
                    false,
                )
                .await?;
            }
            ("GET", p) if p.starts_with("/api/v1/covers/") => {
                let rom_id = &p["/api/v1/covers/".len()..];
                let width = req.query.get("w").and_then(|s| s.parse::<u32>().ok());
                if let Some((ct, bytes)) = core.get_cover_asset(rom_id, width) {
                    write_response(&mut stream, 200, ct, &bytes, keep_alive, true).await?;
                } else {
                    write_response(
                        &mut stream,
                        404,
                        "text/plain",
                        b"no cover",
                        keep_alive,
                        false,
                    )
                    .await?;
                }
            }
            ("GET", p) if p.starts_with("/api/v1/media/") => {
                let rest = &p["/api/v1/media/".len()..];
                let bytes_opt = rest.split_once('/').and_then(|(uuid, kind)| {
                    core.library.as_ref().and_then(|l| l.read_media(uuid, kind))
                });
                if let Some(bytes) = bytes_opt {
                    let ct = if bytes.starts_with(b"\x89PNG") {
                        "image/png"
                    } else if bytes.starts_with(b"RIFF") {
                        "image/webp"
                    } else {
                        "image/jpeg"
                    };
                    write_response(&mut stream, 200, ct, &bytes, keep_alive, true).await?;
                } else {
                    write_response(
                        &mut stream,
                        404,
                        "text/plain",
                        b"no media",
                        keep_alive,
                        false,
                    )
                    .await?;
                }
            }
            ("POST", "/api/v1/session/launch") => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct LaunchBody {
                    rom_id: String,
                    core_id: Option<String>,
                }
                let Ok(payload) = serde_json::from_slice::<LaunchBody>(&req.body) else {
                    write_response(
                        &mut stream,
                        400,
                        "application/json",
                        br#"{"error":"bad json"}"#,
                        keep_alive,
                        false,
                    )
                    .await?;
                    if !keep_alive {
                        return Ok(());
                    }
                    continue;
                };
                let res = core
                    .session_ctrl
                    .as_ref()
                    .ok_or_else(|| "sessão indisponível".to_owned())
                    .and_then(|c| c.launch_game(&payload.rom_id, payload.core_id.as_deref()));
                match res {
                    Ok(()) => {
                        write_response(
                            &mut stream,
                            200,
                            "application/json",
                            br#"{"ok":true}"#,
                            keep_alive,
                            false,
                        )
                        .await?
                    }
                    Err(e) => {
                        let body = serde_json::json!({ "error": e }).to_string();
                        write_response(
                            &mut stream,
                            500,
                            "application/json",
                            body.as_bytes(),
                            keep_alive,
                            false,
                        )
                        .await?;
                    }
                }
            }
            ("POST", "/api/v1/session/stop") => {
                if let Some(ctrl) = core.session_ctrl.as_ref() {
                    let _ = ctrl.stop_game();
                }
                write_response(
                    &mut stream,
                    200,
                    "application/json",
                    br#"{"ok":true}"#,
                    keep_alive,
                    false,
                )
                .await?;
            }
            ("POST", "/api/v1/session/pause") => {
                if let Some(ctrl) = core.session_ctrl.as_ref() {
                    let _ = ctrl.toggle_pause();
                }
                write_response(
                    &mut stream,
                    200,
                    "application/json",
                    br#"{"ok":true}"#,
                    keep_alive,
                    false,
                )
                .await?;
            }
            ("POST", "/api/v1/session/savestate") => {
                if let Some(ctrl) = core.session_ctrl.as_ref() {
                    let _ = ctrl.quick_save();
                }
                write_response(
                    &mut stream,
                    200,
                    "application/json",
                    br#"{"ok":true}"#,
                    keep_alive,
                    false,
                )
                .await?;
            }
            ("POST", "/api/v1/session/loadstate") => {
                if let Some(ctrl) = core.session_ctrl.as_ref() {
                    let _ = ctrl.quick_load();
                }
                write_response(
                    &mut stream,
                    200,
                    "application/json",
                    br#"{"ok":true}"#,
                    keep_alive,
                    false,
                )
                .await?;
            }
            ("POST", "/api/v1/webrtc/offer") => {
                #[derive(Deserialize)]
                struct OfferBody {
                    sdp: String,
                    kind: Option<String>,
                }
                let Ok(payload) = serde_json::from_slice::<OfferBody>(&req.body) else {
                    write_response(
                        &mut stream,
                        400,
                        "application/json",
                        br#"{"error":"invalid sdp offer"}"#,
                        keep_alive,
                        false,
                    )
                    .await?;
                    continue;
                };
                let kind = match payload.kind.as_deref() {
                    Some("webos_tv") => ClientKind::WebosTv,
                    Some("chromecast") => ClientKind::Chromecast,
                    _ => ClientKind::GoogleTv,
                };
                match crate::webrtc_stream::accept_webrtc_offer(
                    Arc::clone(&core),
                    payload.sdp,
                    peer_ip.clone(),
                    kind,
                )
                .await
                {
                    Ok(answer_sdp) => {
                        let body = serde_json::json!({
                            "type": "answer",
                            "sdp": answer_sdp,
                        })
                        .to_string();
                        write_response(
                            &mut stream,
                            200,
                            "application/json",
                            body.as_bytes(),
                            keep_alive,
                            false,
                        )
                        .await?;
                    }
                    Err(e) => {
                        let body = serde_json::json!({ "error": e }).to_string();
                        write_response(
                            &mut stream,
                            503,
                            "application/json",
                            body.as_bytes(),
                            keep_alive,
                            false,
                        )
                        .await?;
                    }
                }
            }
            ("GET", "/stream/video.mjpg") => {
                handle_mjpeg_stream(stream, core, peer_ip).await?;
                return Ok(());
            }
            _ => {
                write_response(
                    &mut stream,
                    404,
                    "application/json",
                    br#"{"error":"not found"}"#,
                    keep_alive,
                    false,
                )
                .await?;
            }
        }

        if !keep_alive {
            return Ok(());
        }
    }
}

async fn handle_api_pair(
    stream: &mut TcpStream,
    body: &[u8],
    core: &Arc<SharedCore>,
    keep_alive: bool,
) -> std::io::Result<()> {
    #[derive(Deserialize)]
    struct PairReq {
        pin: String,
        name: Option<String>,
        kind: Option<ClientKind>,
    }
    let Ok(req) = serde_json::from_slice::<PairReq>(body) else {
        write_response(
            stream,
            400,
            "application/json",
            br#"{"error":"invalid body"}"#,
            keep_alive,
            false,
        )
        .await?;
        return Ok(());
    };
    if !core.accept_lan_pin(&req.pin) {
        write_response(
            stream,
            403,
            "application/json",
            br#"{"error":"PIN incorreto ou expirado"}"#,
            keep_alive,
            false,
        )
        .await?;
        return Ok(());
    }
    let token = crate::config::generate_token();
    let client = PairedClient {
        id: uuid::Uuid::new_v4().to_string(),
        name: req.name.unwrap_or_else(|| "Cliente TV / Wi-Fi".to_owned()),
        kind: req.kind.unwrap_or(ClientKind::GoogleTv),
        secret_hash: crate::config::hash_secret(&token),
        paired_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    };
    core.register_paired_client(client);
    let resp = serde_json::json!({ "token": token }).to_string();
    write_response(
        stream,
        200,
        "application/json",
        resp.as_bytes(),
        keep_alive,
        false,
    )
    .await
}

async fn handle_mjpeg_stream(
    mut stream: TcpStream,
    core: Arc<SharedCore>,
    peer_ip: String,
) -> std::io::Result<()> {
    let _viewer = core.media.add_viewer();
    let _sess = core.register_active_session(format!("MJPEG ({peer_ip})"), ClientKind::Chromecast);
    let mut rx = core.media.subscribe_video();

    let hdr = "HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=reemuframe\r\nCache-Control: no-cache\r\nAccess-Control-Allow-Origin: *\r\n\r\n";
    stream.write_all(hdr.as_bytes()).await?;

    if let Some(first) = core.media.latest_video() {
        write_mjpeg_part(&mut stream, &first.jpeg).await?;
    }

    loop {
        if rx.changed().await.is_err() {
            break;
        }
        let maybe_frame = rx.borrow_and_update().clone();
        if let Some(frame) = maybe_frame {
            if write_mjpeg_part(&mut stream, &frame.jpeg).await.is_err() {
                break;
            }
        }
    }
    Ok(())
}

async fn write_mjpeg_part(stream: &mut TcpStream, jpeg: &[u8]) -> std::io::Result<()> {
    let part_hdr = format!(
        "--reemuframe\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
        jpeg.len()
    );
    stream.write_all(part_hdr.as_bytes()).await?;
    stream.write_all(jpeg).await?;
    stream.write_all(b"\r\n").await?;
    stream.flush().await
}

async fn handle_ws_audio_only(ws: WebSocketStream<TcpStream>, core: Arc<SharedCore>) {
    let _audio_viewer = core.media.add_h264_viewer();
    let (mut sink, mut source) = ws.split();
    let mut rx_a = core.media.subscribe_audio();

    loop {
        tokio::select! {
            biased;
            msg = source.next() => {
                match msg {
                    Some(Ok(Message::Ping(p))) => { let _ = sink.send(Message::Pong(p)).await; }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            af = rx_a.recv() => {
                if let Ok(chunk) = af {
                    if sink.send(Message::Binary(chunk.packet.as_ref().clone().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    }
}

async fn handle_ws_media_h264(
    ws: WebSocketStream<TcpStream>,
    core: Arc<SharedCore>,
    peer_ip: String,
    kind: ClientKind,
) {
    let h264_guard = match core.h264.add_viewer() {
        Ok(g) => g,
        Err(e) => {
            log::warn!("remote-play: H.264 indisponível ({e}), caindo para JPEG");
            handle_ws_media(ws, core, peer_ip, kind).await;
            return;
        }
    };
    let _audio_viewer = core.media.add_h264_viewer();
    let label = match kind {
        ClientKind::WebosTv => format!("LG webOS TV H.264 ({peer_ip})"),
        ClientKind::Chromecast => format!("Chromecast H.264 ({peer_ip})"),
        _ => format!("TV H.264 ({peer_ip})"),
    };
    let _sess = core.register_active_session(label, kind);

    // Aguarda até 3 s pelo segmento inicial `ftyp+moov` do FFmpeg (geralmente < 150 ms).
    let init = {
        let mut found = core.h264.init_segment();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
        while found.is_none() && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            found = core.h264.init_segment();
        }
        found
    };
    let Some(init_seg) = init else {
        drop(h264_guard);
        drop(_audio_viewer);
        drop(_sess);
        log::warn!("remote-play: timeout aguardando ftyp+moov do FFmpeg, caindo para JPEG");
        handle_ws_media(ws, core, peer_ip, kind).await;
        return;
    };

    let (mut sink, mut source) = ws.split();
    let meta_json = serde_json::json!({
        "type": "h264_init",
        "codec": init_seg.codec,
        "width": init_seg.width,
        "height": init_seg.height,
    })
    .to_string();
    if sink.send(Message::Text(meta_json.into())).await.is_err() {
        return;
    }
    if sink
        .send(Message::Binary(init_seg.packet.as_ref().clone().into()))
        .await
        .is_err()
    {
        return;
    }

    let mut rx_f = core.h264.subscribe();
    let mut rx_a = core.media.subscribe_audio();
    let mut synced_keyframe = false;

    loop {
        tokio::select! {
            biased;
            msg = source.next() => {
                match msg {
                    Some(Ok(Message::Ping(p))) => { let _ = sink.send(Message::Pong(p)).await; }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            af = rx_a.recv() => {
                if let Ok(chunk) = af {
                    if sink.send(Message::Binary(chunk.packet.as_ref().clone().into())).await.is_err() {
                        break;
                    }
                }
            }
            ff = rx_f.recv() => {
                match ff {
                    Ok(frag) => {
                        if !synced_keyframe {
                            if !frag.is_keyframe {
                                continue;
                            }
                            synced_keyframe = true;
                        }
                        if sink.send(Message::Binary(frag.packet.as_ref().clone().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        // Aguarda próximo keyframe (~0,5s) para retomar limpo sem artefatos
                        synced_keyframe = false;
                    }
                    Err(_) => break,
                }
            }
        }
    }
    drop(h264_guard);
}

async fn handle_ws_media(
    ws: WebSocketStream<TcpStream>,
    core: Arc<SharedCore>,
    peer_ip: String,
    kind: ClientKind,
) {
    let _viewer = core.media.add_viewer();
    let label = match kind {
        ClientKind::WebosTv => format!("LG webOS TV ({peer_ip})"),
        ClientKind::Chromecast => format!("Chromecast ({peer_ip})"),
        _ => format!("TV ({peer_ip})"),
    };
    let _sess = core.register_active_session(label, kind);
    let (mut sink, mut source) = ws.split();
    let mut rx_v = core.media.subscribe_video();
    let mut rx_a = core.media.subscribe_audio();

    if let Some(first) = core.media.latest_video() {
        let _ = sink
            .send(Message::Binary(first.jpeg.as_ref().clone().into()))
            .await;
    }

    // Controle de fluxo por crédito (ACK `[0x06]`): mantém no máximo 2 quadros
    // em voo no TCP/Wi-Fi, evitando bufferbloat e reduzindo input lag visual.
    let mut credits: u8 = 2;
    let mut dirty_video = false;
    let mut last_send = tokio::time::Instant::now();
    let mut replenish = tokio::time::interval(std::time::Duration::from_millis(85));

    loop {
        if dirty_video && credits > 0 {
            dirty_video = false;
            let maybe_frame = rx_v.borrow_and_update().clone();
            if let Some(frame) = maybe_frame {
                if sink
                    .send(Message::Binary(frame.jpeg.as_ref().clone().into()))
                    .await
                    .is_err()
                {
                    break;
                }
                credits = credits.saturating_sub(1);
                last_send = tokio::time::Instant::now();
            }
        }

        tokio::select! {
            biased;
            msg = source.next() => {
                match msg {
                    Some(Ok(Message::Binary(b))) if b.first() == Some(&0x06) => {
                        credits = (credits + 1).min(2);
                    }
                    Some(Ok(Message::Ping(p))) => { let _ = sink.send(Message::Pong(p)).await; }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            af = rx_a.recv() => {
                if let Ok(chunk) = af {
                    if sink.send(Message::Binary(chunk.packet.as_ref().clone().into())).await.is_err() {
                        break;
                    }
                }
            }
            changed = rx_v.changed(), if !dirty_video => {
                if changed.is_err() {
                    break;
                }
                dirty_video = true;
            }
            _ = replenish.tick() => {
                if credits == 0 && last_send.elapsed() >= std::time::Duration::from_millis(160) {
                    credits = 1;
                }
            }
        }
    }
}

async fn handle_ws_input(
    ws: WebSocketStream<TcpStream>,
    core: Arc<SharedCore>,
    peer_ip: String,
    name: String,
) {
    let conn_id = uuid::Uuid::new_v4().to_string();
    let _pad_guard =
        core.register_remote_input_connection(conn_id.clone(), name.clone(), peer_ip.clone());
    let (_, mut source) = ws.split();

    while let Some(Ok(msg)) = source.next().await {
        match msg {
            Message::Binary(bytes) if bytes.len() >= 18 && bytes[0] == 1 => {
                let raw_slot = bytes[1];
                let (sub_slot, explicit_port) = if raw_slot == 0xFF {
                    (0usize, None)
                } else if (raw_slot & 0x80) != 0 {
                    (0usize, Some(usize::from(raw_slot & 0x03)))
                } else {
                    (usize::from(raw_slot).min(3), None)
                };
                let mask = u16::from_le_bytes([bytes[2], bytes[3]]);
                let lx = i16::from_le_bytes([bytes[4], bytes[5]]);
                let ly = i16::from_le_bytes([bytes[6], bytes[7]]);
                let rx = i16::from_le_bytes([bytes[8], bytes[9]]);
                let ry = i16::from_le_bytes([bytes[10], bytes[11]]);
                let l2 = u16::from_le_bytes([bytes[12], bytes[13]]);
                let r2 = u16::from_le_bytes([bytes[14], bytes[15]]);
                let menu = u16::from_le_bytes([bytes[16], bytes[17]]) != 0;

                core.submit_remote_gamepad_frame(
                    &conn_id,
                    &name,
                    &peer_ip,
                    sub_slot,
                    explicit_port,
                    RemoteGamepadFrame {
                        port: sub_slot,
                        buttons_mask: mask,
                        left_stick: (lx, ly),
                        right_stick: (rx, ry),
                        triggers: (l2, r2),
                        menu_pressed: menu,
                    },
                );
            }
            Message::Text(txt) => {
                if let Ok(frame) = serde_json::from_str::<RemoteGamepadFrame>(&txt) {
                    let sub_slot = frame.port.min(3);
                    core.submit_remote_gamepad_frame(
                        &conn_id, &name, &peer_ip, sub_slot, None, frame,
                    );
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
}

async fn handle_ws_signal(ws: WebSocketStream<TcpStream>) {
    let (mut sink, mut source) = ws.split();
    while let Some(Ok(msg)) = source.next().await {
        if let Message::Text(txt) = msg {
            let reply = serde_json::json!({
                "type": "capabilities",
                "mode": "ws_media_fallback",
                "note": "WebRTC ICE/DTLS em evolução na Fase 3; use /ws/media para vídeo+áudio ao vivo.",
                "echo": txt.as_str(),
            })
            .to_string();
            if sink.send(Message::Text(reply.into())).await.is_err() {
                break;
            }
        }
    }
}

fn extract_token(req: &RawHttpRequest) -> Option<String> {
    if let Some(auth) = req.headers.get("authorization") {
        if let Some(tok) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
        {
            return Some(tok.trim().to_owned());
        }
    }
    req.query.get("token").cloned()
}

async fn write_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    keep_alive: bool,
    cacheable: bool,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Internal Server Error",
    };
    let conn = if keep_alive { "keep-alive" } else { "close" };
    let cache = if cacheable {
        "public, max-age=86400, immutable"
    } else {
        "no-store"
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: {cache}\r\nConnection: {conn}\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={s}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_else(|| s.to_owned())
}
