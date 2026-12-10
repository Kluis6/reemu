//! Padrão de clarão e apito para medir a sincronia de imagem e som da transmissão ao vivo.
//!
//! Uma fonte sintética, sem jogo e sem app: uma vez por segundo nascem, no mesmo instante, um
//! quadro branco (100 ms) e um tom de 1 kHz (100 ms). O padrão atravessa o caminho inteiro
//! (alimentador, FFmpeg, publicador, servidor de mídia). Quem assiste no navegador mede a
//! distância entre o clarão e o apito, e esse número é o desvio de imagem e som do caminho.
//!
//! Uso: `cargo run -p live-feed --example pattern -- <url WHIP http://...> <segundos>`.
//! O FFmpeg vem de `FFMPEG_BIN` ou, se a variável não existir, do `PATH`.
//!
//! A ordem é medida e não muda: o alimentador (com o FFmpeg rodando) sobe antes da troca WHIP,
//! porque o servidor encerra a sessão que fica sem mídia por cerca de 2 s.
//!
//! Este programa nunca imprime a URL do WHIP, a URL do recurso, a oferta nem a resposta SDP:
//! as mensagens de erro dizem só qual passo falhou.

use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use domain::frame_source::{Frame, FrameMetadata, FrameOrigin, SoftwarePixelFormat};
use live_feed::{AudioInput, FeedEvent, Feeder, FeederConfig, FrameTap};
use live_publish::{PendingPublisher, PublisherConfig, PublisherEvent, RtpIntake};

/// Prazo de conexão e de cada leitura ou escrita do cliente HTTP.
const HTTP_DEADLINE: Duration = Duration::from_secs(10);
/// Intervalo dos resumos de estatísticas.
const STATS_EVERY: Duration = Duration::from_secs(5);
/// Passos do padrão por segundo.
const STEPS_PER_SECOND: u64 = 60;
/// Passos de cada segundo em que o clarão e o apito estão ligados (100 ms).
const FLASH_STEPS: u64 = 6;
/// Quadros de som por passo (48000 Hz a 60 passos por segundo).
const SOUND_FRAMES_PER_STEP: u64 = 800;
const SOUND_RATE: u32 = 48_000;
const TONE_HZ: f64 = 1000.0;
const TONE_AMPLITUDE: f64 = 16000.0;
const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(url), Some(secs)) = (args.first(), args.get(1)) else {
        eprintln!("uso: pattern <url WHIP http://...> <segundos>");
        return ExitCode::FAILURE;
    };
    let Ok(secs) = secs.parse::<u64>() else {
        eprintln!("os segundos precisam ser um número inteiro");
        return ExitCode::FAILURE;
    };
    match run(url, Duration::from_secs(secs)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("erro: {msg}");
            ExitCode::FAILURE
        }
    }
}

/// Imprime uma linha de log com o tempo decorrido desde o começo do programa.
fn log(t0: Instant, msg: &str) {
    println!("[{:7.3}s] {msg}", t0.elapsed().as_secs_f64());
}

fn run(url: &str, duration: Duration) -> Result<(), String> {
    let t0 = Instant::now();
    let target = parse_url(url)?;

    let ffmpeg = std::env::var_os("FFMPEG_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("ffmpeg"));
    let intake = RtpIntake::bind().map_err(|e| format!("portas locais: {e}"))?;
    let tap = FrameTap::new();
    let mut config = FeederConfig::new(ffmpeg, intake.video_port(), intake.audio_port());
    config.stats_interval = STATS_EVERY;
    let feeder = Feeder::start(config, &tap).map_err(|e| format!("alimentador: {e}"))?;
    // O publicador carimba os pacotes pelo tempo de mídia, contado deste instante.
    intake.set_media_origin(feeder.time_zero());
    log(t0, "alimentador no ar (FFmpeg rodando)");

    let stop = Arc::new(AtomicBool::new(false));
    let source = {
        let stop = Arc::clone(&stop);
        let audio = feeder.audio_input();
        let tap = tap.clone();
        thread::spawn(move || pattern_source(&tap, &audio, &stop))
    };

    let mut resource: Option<String> = None;
    let outcome = exchange_and_watch(&target, &feeder, &intake, duration, t0, &mut resource);

    stop.store(true, Ordering::Relaxed);
    if source.join().is_err() {
        eprintln!("aviso: a thread do padrão terminou com pânico");
    }
    feeder.stop();
    log(t0, "alimentador parado");
    if let Some(location) = resource {
        match delete_resource(&target, &location) {
            Ok(()) => log(t0, "recurso removido do servidor"),
            Err(msg) => eprintln!("aviso: {msg}"),
        }
    }
    outcome
}

/// A troca WHIP e a espera. Guarda em `resource` o `Location` assim que o POST é aceito, para
/// que quem chama faça o DELETE por qualquer caminho de saída.
fn exchange_and_watch(
    target: &Target,
    feeder: &Feeder,
    intake: &RtpIntake,
    duration: Duration,
    t0: Instant,
    resource: &mut Option<String>,
) -> Result<(), String> {
    let mut pub_config = PublisherConfig::new(target.ip);
    pub_config.stats_interval = STATS_EVERY;
    let pending = PendingPublisher::new(pub_config).map_err(|e| format!("oferta: {e}"))?;
    let answer = http_request(target, "POST", &target.path, Some(pending.offer_sdp()))
        .map_err(|e| format!("o POST da oferta falhou: {e}"))?;
    if answer.status != 201 {
        return Err(format!("o POST da oferta falhou: HTTP {}", answer.status));
    }
    *resource = answer
        .location
        .as_deref()
        .and_then(|l| request_target(&target.path, l));
    log(t0, "oferta aceita pelo servidor");
    let publisher = pending
        .start(&answer.body, intake)
        .map_err(|e| format!("a publicação não iniciou: {e}"))?;

    let deadline = Instant::now() + duration;
    let mut result = Ok(());
    while Instant::now() < deadline {
        while let Ok(event) = feeder.events().try_recv() {
            match event {
                FeedEvent::Stats(s) => log(t0, &format!("alimentador: {s:?}")),
                FeedEvent::Ended(end) => {
                    log(t0, &format!("alimentador encerrou: {end:?}"));
                    result = Err("o alimentador encerrou antes do tempo".to_string());
                }
            }
        }
        if result.is_err() {
            break;
        }
        match publisher.events().recv_timeout(Duration::from_millis(50)) {
            Ok(PublisherEvent::Failed(reason)) => {
                log(t0, &format!("publicador falhou: {reason:?}"));
                result = Err("o publicador encerrou antes do tempo".to_string());
                break;
            }
            Ok(PublisherEvent::Stats(s)) => log(t0, &format!("publicador: {s:?}")),
            Ok(event) => log(t0, &format!("publicador: {event:?}")),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                result = Err("o publicador parou de enviar eventos".to_string());
                break;
            }
        }
    }
    publisher.stop();
    log(t0, "publicador parado");
    result
}

/// A fonte do padrão: um passo a cada 1/60 s, contado por posição desde o início (o passo `n`
/// é devido em `início + n/60 s`), para que clarão e apito não derivem ao longo da execução.
fn pattern_source(tap: &FrameTap, audio: &AudioInput, stop: &AtomicBool) {
    let pixels = (WIDTH * HEIGHT) as usize;
    let white = vec![0xFF_u8; pixels * 4];
    let mut dark = vec![0x20_u8; pixels * 4];
    for px in dark.chunks_exact_mut(4) {
        px[3] = 0xFF;
    }
    let metadata = FrameMetadata {
        native_width: WIDTH,
        native_height: HEIGHT,
        aspect_ratio: 4.0 / 3.0,
        rotation_degrees: 0,
    };
    let mut samples = vec![0_i16; (SOUND_FRAMES_PER_STEP * 2) as usize];

    let start = Instant::now();
    let mut n: u64 = 0;
    while !stop.load(Ordering::Relaxed) {
        let due = start + Duration::from_nanos(n * 1_000_000_000 / STEPS_PER_SECOND);
        wait_until(due, stop);
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let step = n % STEPS_PER_SECOND;
        let flash = step < FLASH_STEPS;

        let data = if flash { white.clone() } else { dark.clone() };
        tap.offer(&Frame {
            origin: FrameOrigin::SoftwareRawBuffer {
                data,
                pitch: WIDTH * 4,
                format: SoftwarePixelFormat::Xrgb8888,
            },
            metadata,
        });

        for (i, pair) in samples.chunks_exact_mut(2).enumerate() {
            let value = if flash {
                // A fase vem da posição dentro do segundo: o tom começa em zero com o clarão
                // e segue contínuo pelos passos do mesmo clarão.
                let j = step * SOUND_FRAMES_PER_STEP + i as u64;
                let phase = 2.0 * std::f64::consts::PI * TONE_HZ * j as f64 / SOUND_RATE as f64;
                (TONE_AMPLITUDE * phase.sin()) as i16
            } else {
                0
            };
            pair[0] = value;
            pair[1] = value;
        }
        audio.push(&samples, SOUND_RATE);
        n += 1;
    }
}

/// Espera até `due`: dorme o grosso e gira o resto, para não depender da granularidade do
/// relógio do sistema.
fn wait_until(due: Instant, stop: &AtomicBool) {
    loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let now = Instant::now();
        if now >= due {
            return;
        }
        let left = due - now;
        if left > Duration::from_millis(3) {
            thread::sleep(left - Duration::from_millis(2));
        } else {
            thread::yield_now();
        }
    }
}

/// O destino do WHIP, tirado da URL sem nunca devolvê-la em mensagem.
struct Target {
    addr: SocketAddr,
    ip: IpAddr,
    /// Valor do cabeçalho `Host`.
    authority: String,
    path: String,
}

fn parse_url(url: &str) -> Result<Target, String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or("a URL precisa começar com http://")?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/".to_string()),
    };
    if authority.is_empty() {
        return Err("a URL não tem servidor".to_string());
    }
    let with_port = if has_port(authority) {
        authority.to_string()
    } else {
        format!("{authority}:80")
    };
    let addrs: Vec<SocketAddr> = with_port
        .to_socket_addrs()
        .map_err(|_| "não foi possível resolver o servidor da URL".to_string())?
        .collect();
    let addr = addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or_else(|| addrs.first())
        .copied()
        .ok_or("o servidor da URL não tem endereço")?;
    Ok(Target {
        addr,
        ip: addr.ip(),
        authority: authority.to_string(),
        path,
    })
}

/// A autoridade já traz porta? Em IPv6 (`[::1]:8889`) a porta vem depois do `]`.
fn has_port(authority: &str) -> bool {
    match authority.rfind(':') {
        None => false,
        Some(i) => match authority.rfind(']') {
            Some(j) => i > j,
            None => !authority[..i].contains(':'),
        },
    }
}

struct HttpAnswer {
    status: u16,
    location: Option<String>,
    body: String,
}

/// Um pedido HTTP/1.1 com `Connection: close`, só para `http://`, com prazos de 10 s.
/// O erro nunca cita a URL nem o conteúdo.
fn http_request(
    target: &Target,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<HttpAnswer, String> {
    let mut stream = TcpStream::connect_timeout(&target.addr, HTTP_DEADLINE)
        .map_err(|e| format!("não foi possível conectar ao servidor ({:?})", e.kind()))?;
    stream
        .set_read_timeout(Some(HTTP_DEADLINE))
        .and_then(|()| stream.set_write_timeout(Some(HTTP_DEADLINE)))
        .map_err(|e| format!("socket ({:?})", e.kind()))?;

    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
        target.authority
    );
    match body {
        Some(b) => request.push_str(&format!(
            "Content-Type: application/sdp\r\nContent-Length: {}\r\n\r\n{b}",
            b.len()
        )),
        None => request.push_str("Content-Length: 0\r\n\r\n"),
    }
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("a escrita falhou ({:?})", e.kind()))?;

    let mut raw = Vec::new();
    if let Err(e) = stream.read_to_end(&mut raw) {
        if raw.is_empty() {
            return Err(match e.kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
                    "sem resposta do servidor".to_string()
                }
                kind => format!("a leitura falhou ({kind:?})"),
            });
        }
    }
    if raw.is_empty() {
        return Err("sem resposta do servidor".to_string());
    }
    parse_answer(&raw)
}

fn parse_answer(raw: &[u8]) -> Result<HttpAnswer, String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("resposta HTTP incompleta")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("linha de estado HTTP inválida")?;
    let mut location = None;
    let mut chunked = false;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim();
            if name.eq_ignore_ascii_case("location") {
                location = Some(value.to_string());
            } else if name.eq_ignore_ascii_case("transfer-encoding")
                && value.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
        }
    }
    let payload = &raw[split + 4..];
    let bytes = if chunked {
        decode_chunked(payload)?
    } else {
        payload.to_vec()
    };
    Ok(HttpAnswer {
        status,
        location,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let eol = data
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("corpo HTTP em pedaços incompleto")?;
        let size_text = String::from_utf8_lossy(&data[..eol]);
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| "tamanho de pedaço HTTP inválido".to_string())?;
        data = &data[eol + 2..];
        if size == 0 {
            return Ok(out);
        }
        if data.len() < size {
            return Err("corpo HTTP em pedaços incompleto".to_string());
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        data = data.strip_prefix(b"\r\n").unwrap_or(data);
    }
}

/// O DELETE no recurso criado. Um 404 conta como removido.
fn delete_resource(target: &Target, path: &str) -> Result<(), String> {
    let answer = http_request(target, "DELETE", path, None)
        .map_err(|e| format!("o DELETE do recurso falhou: {e}"))?;
    if (200..300).contains(&answer.status) || answer.status == 404 {
        Ok(())
    } else {
        Err(format!(
            "o DELETE do recurso falhou: HTTP {}",
            answer.status
        ))
    }
}

/// Do valor cru do `Location` ao alvo do pedido DELETE. `post_path` é o caminho do POST, contra
/// o qual um valor relativo é resolvido. Valor vazio ou em branco não é recurso: `None`.
fn request_target(post_path: &str, location: &str) -> Option<String> {
    let location = location.trim();
    if location.is_empty() {
        return None;
    }
    if let Some(rest) = location.strip_prefix("http://") {
        return Some(rest.find('/').map_or("/", |i| &rest[i..]).to_string());
    }
    if location.starts_with('/') {
        return Some(location.to_string());
    }
    let dir_end = post_path.rfind('/').map_or(0, |i| i + 1);
    Some(format!(
        "/{}{location}",
        post_path[..dir_end].trim_start_matches('/')
    ))
}

#[cfg(test)]
mod tests {
    use super::request_target;

    #[test]
    fn location_becomes_a_request_target() {
        let post = "/live/x/whip";
        let rows = [
            (
                "http://127.0.0.1:8889/live/x/whip/123",
                Some("/live/x/whip/123"),
            ),
            ("/live/x/whip/123", Some("/live/x/whip/123")),
            ("whip/123", Some("/live/x/whip/123")),
            ("", None),
            ("   ", None),
        ];
        for (location, want) in rows {
            assert_eq!(request_target(post, location).as_deref(), want);
        }
    }
}
