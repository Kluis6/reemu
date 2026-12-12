//! Motor de voz contra um `livekit-server --dev` local.
//!
//! Sobe com `REEMU_VOICE_TEST_URL=ws://127.0.0.1:7880` (chave `devkey`, segredo
//! `secret`, os do modo dev). Sem a variavel, cada teste escreve PULADO no stderr
//! (fora da captura do libtest, aparece na saida normal do `cargo test`) e passa.
//! O audio entra e sai pela costura `test_io` (feature `test-io`): uma fonte e
//! um destino em memoria no lugar do `cpal`, com o mesmo caminho de
//! processamento do aplicativo.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use voice_chat::test_io::{self, song, talk, TestInput, TestIo, TestOutput};
use voice_chat::{EngineEvent, VoiceSession, FRAME, RATE};

const SECRET_KEY: &str = "devkey";
const SECRET: &str = "secret";

fn server_url(test: &str) -> Option<String> {
    match std::env::var("REEMU_VOICE_TEST_URL") {
        Ok(url) if !url.trim().is_empty() => Some(url),
        _ => {
            // Direto no stderr do processo: o libtest so captura `print!` e
            // `eprint!`, entao o aviso aparece mesmo com o teste passando (sem
            // ele, `cargo test` mostraria "ok" sem ter rodado nada).
            use std::io::Write;
            let _ = writeln!(
                std::io::stderr(),
                "{test}: PULADO, sem REEMU_VOICE_TEST_URL (ex.: ws://127.0.0.1:7880 com livekit-server --dev)"
            );
            None
        }
    }
}

/// Entrada como a do servidor do Alvanista: so publica a fonte microfone.
fn token(room: &str, identity: &str) -> String {
    use livekit_api::access_token::{AccessToken, VideoGrants};
    AccessToken::with_api_key(SECRET_KEY, SECRET)
        .with_identity(identity)
        .with_name(identity)
        .with_grants(VideoGrants {
            room_join: true,
            room: room.to_owned(),
            can_publish: Some(true),
            can_subscribe: Some(true),
            can_publish_sources: vec!["microphone".to_owned()],
            ..Default::default()
        })
        .to_jwt()
        .expect("assinar a entrada")
}

fn room_name(test: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("reemu-voice-{test}-{nanos}")
}

struct Peer {
    session: VoiceSession,
    input: TestInput,
    output: TestOutput,
    events: UnboundedReceiver<EngineEvent>,
}

async fn join(url: &str, room: &str, identity: &str, game_hook: bool) -> Peer {
    let (io, input, output) = test_io::devices(game_hook);
    join_io(url, room, identity, io, input, output).await
}

async fn join_io(
    url: &str,
    room: &str,
    identity: &str,
    io: TestIo,
    input: TestInput,
    output: TestOutput,
) -> Peer {
    let (tx, events) = unbounded_channel();
    let session = tokio::time::timeout(
        Duration::from_secs(20),
        VoiceSession::connect_test_io(url, &token(room, identity), io, tx),
    )
    .await
    .expect("conectar dentro de 20 s")
    .expect("conectar");
    Peer {
        session,
        input,
        output,
        events,
    }
}

/// Empurra 10 ms por vez em tempo real, como um microfone. `mic(k)` devolve o
/// quadro `k`; `each(k)` roda antes de cada quadro (o eco usa para tocar o jogo).
struct Feeder {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Feeder {
    fn start(
        input: TestInput,
        mut mic: impl FnMut(usize) -> [i16; FRAME] + Send + 'static,
        mut each: impl FnMut(usize) + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            let start = Instant::now();
            let mut k = 0usize;
            while !s.load(Ordering::Relaxed) {
                each(k);
                input.push(&mic(k));
                k += 1;
                let due = start + Duration::from_millis(10 * k as u64);
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                }
            }
            drop(input);
        });
        Self {
            stop,
            handle: Some(handle),
        }
    }

    fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            h.join().unwrap();
        }
    }
}

fn tone_frame(freq: f32, amp: f32, k: usize) -> [i16; FRAME] {
    let mut f = [0i16; FRAME];
    for (i, s) in f.iter_mut().enumerate() {
        let n = (k * FRAME + i) as f32;
        *s = ((2.0 * std::f32::consts::PI * freq * n / RATE as f32).sin() * amp * 32767.0) as i16;
    }
    f
}

fn rms(s: &[i16]) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    (s.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / s.len() as f64).sqrt()
}

/// Amplitude da componente em `freq` (Goertzel), na mesma escala das amostras.
fn tone_amplitude(s: &[i16], freq: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * freq / f64::from(RATE);
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &x in s {
        let s0 = f64::from(x) + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
    2.0 * power.max(0.0).sqrt() / s.len().max(1) as f64
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.max(1e-9).log10()
}

/// Descarta o que o destino ja tocou e devolve os proximos `ms` milissegundos.
async fn listen(output: &TestOutput, ms: u64) -> Vec<i16> {
    output.take();
    tokio::time::sleep(Duration::from_millis(ms)).await;
    output.take()
}

/// Espera ate `limit` o destino tocar o tom de 1 kHz acima de -30 dBFS.
async fn wait_for_tone(output: &TestOutput, limit: Duration) -> Option<f64> {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        let heard = listen(output, 300).await;
        let amp = tone_amplitude(&heard, 1000.0);
        if amp > 1000.0 {
            return Some(amp);
        }
    }
    None
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tone_spoken_by_one_is_heard_by_the_other() {
    let Some(url) = server_url("a_tone_spoken_by_one_is_heard_by_the_other") else {
        return;
    };
    let room = room_name("tone");
    let b = join(&url, &room, "gamer-b", false).await;
    let a = join(&url, &room, "gamer-a", false).await;
    let feeder = Feeder::start(a.input, |k| tone_frame(1000.0, 0.3, k), |_| {});

    let amp = wait_for_tone(&b.output, Duration::from_secs(10)).await;
    let heard = listen(&b.output, 1000).await;
    feeder.stop();
    let amp = amp.expect("B devia ouvir o tom de 1 kHz de A");
    let total = rms(&heard) * std::f64::consts::SQRT_2;
    let tone = tone_amplitude(&heard, 1000.0);
    eprintln!(
        "tom: amplitude em 1 kHz {tone:.0} (pico de deteccao {amp:.0}), rms*sqrt2 {total:.0}, enviado {:.0}",
        0.3 * 32767.0
    );
    // O tom domina o que chega: a energia em 1 kHz e a maior parte do sinal.
    assert!(tone > 1000.0, "energia em 1 kHz baixa demais: {tone:.0}");
    assert!(
        tone > 0.7 * total,
        "1 kHz nao domina: {tone:.0} de {total:.0}"
    );

    a.session.leave().await;
    b.session.leave().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mic_off_sends_silence_and_mic_on_resumes() {
    let Some(url) = server_url("mic_off_sends_silence_and_mic_on_resumes") else {
        return;
    };
    let room = room_name("mute");
    let b = join(&url, &room, "gamer-b", false).await;
    let a = join(&url, &room, "gamer-a", false).await;
    let feeder = Feeder::start(a.input, |k| tone_frame(1000.0, 0.3, k), |_| {});

    assert!(
        wait_for_tone(&b.output, Duration::from_secs(10))
            .await
            .is_some(),
        "B devia ouvir A antes do mute"
    );

    a.session.set_mic(false);
    tokio::time::sleep(Duration::from_millis(700)).await;
    let muted = listen(&b.output, 1500).await;
    let muted_rms = rms(&muted);
    eprintln!(
        "mute: rms {muted_rms:.1} ({:.1} dBFS)",
        db(muted_rms / 32767.0)
    );
    assert!(
        muted_rms < 100.0,
        "com o microfone desligado B devia ouvir silencio, rms {muted_rms:.1}"
    );

    a.session.set_mic(true);
    let back = wait_for_tone(&b.output, Duration::from_secs(5)).await;
    feeder.stop();
    assert!(back.is_some(), "B devia voltar a ouvir A depois de religar");

    a.session.leave().await;
    b.session.leave().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn game_audio_fed_as_reference_is_removed_from_the_captured_signal() {
    let Some(url) = server_url("game_audio_fed_as_reference_is_removed_from_the_captured_signal")
    else {
        return;
    };
    // Os dois caminhos ate a caixa de A: a voz recebida sai 40 ms depois de
    // misturada (a fila da reproducao), o jogo 165 ms depois de entregue ao
    // gancho (a fila do sumidouro do jogo, 125 ms a mais). O microfone de A
    // ouve os dois ao mesmo tempo, cada um pelo seu caminho, 6 dB abaixo.
    const VOICE_PATH_MS: u32 = 40;
    const GAME_PATH_MS: u32 = 165;
    const ECHO_GAIN: f32 = 0.5;
    let room = room_name("echo");
    let b = join(&url, &room, "gamer-b", false).await;
    let (io, input, output) = test_io::devices(true);
    let a = join_io(
        &url,
        &room,
        "gamer-a",
        io.with_output_latency_ms(VOICE_PATH_MS),
        input,
        output,
    )
    .await;

    // B fala o tempo todo; A toca a voz de B.
    let b_feeder = Feeder::start(
        b.input,
        |k| {
            let mut f = [0i16; FRAME];
            for (i, s) in f.iter_mut().enumerate() {
                *s = (talk((k * FRAME + i) as i64) * 32767.0) as i16;
            }
            f
        },
        |_| {},
    );

    // A nao fala: o microfone so ouve a caixa. O jogo so entra na referencia
    // (pelo gancho, com a latencia do sumidouro) quando `game_on`; a caixa
    // toca a musica sempre. O eco de cada componente e medido enquanto
    // `measuring`, para comparar com o que chega em B.
    let game_on = Arc::new(AtomicBool::new(false));
    let measuring = Arc::new(AtomicBool::new(false));
    let energy = Arc::new(Mutex::new((0.0f64, 0.0f64, 0usize)));
    let speaker = a.output.clone();
    let (measure, sums) = (Arc::clone(&measuring), Arc::clone(&energy));
    let mut voice_line: VecDeque<i16> = vec![0; VOICE_PATH_MS as usize * 48].into();
    let on = Arc::clone(&game_on);
    let a_feeder = Feeder::start(
        a.input,
        move |k| {
            voice_line.extend(speaker.take());
            let mut f = [0i16; FRAME];
            let (mut eg, mut ev) = (0.0f64, 0.0f64);
            for (i, s) in f.iter_mut().enumerate() {
                let n = (k * FRAME + i) as i64 - i64::from(GAME_PATH_MS) * 48;
                let g = song(n) * ECHO_GAIN * 32767.0;
                let v = f32::from(voice_line.pop_front().unwrap_or(0)) * ECHO_GAIN;
                eg += f64::from(g).powi(2);
                ev += f64::from(v).powi(2);
                *s = (g + v).clamp(-32768.0, 32767.0) as i16;
            }
            if measure.load(Ordering::Relaxed) {
                let mut e = sums.lock().unwrap();
                e.0 += eg;
                e.1 += ev;
                e.2 += FRAME;
            }
            f
        },
        move |k| {
            if on.load(Ordering::Relaxed) {
                let mut stereo = [0i16; FRAME * 2];
                for i in 0..FRAME {
                    let v = (song((k * FRAME + i) as i64) * 32767.0) as i16;
                    stereo[2 * i] = v;
                    stereo[2 * i + 1] = v;
                }
                test_io::play_game(&stereo, RATE, GAME_PATH_MS);
            }
        },
    );

    // Controle: sem a referencia do jogo, a musica que entra no microfone
    // chega a B.
    assert!(
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if rms(&listen(&b.output, 300).await) > 300.0 {
                    break;
                }
            }
        })
        .await
        .is_ok(),
        "B devia ouvir a musica sem a referencia"
    );
    let without = rms(&listen(&b.output, 2000).await);

    // Com o jogo na referencia, jogo e voz ecoando juntos: espera o
    // cancelamento convergir e mede.
    game_on.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(6)).await;
    measuring.store(true, Ordering::Relaxed);
    let with = rms(&listen(&b.output, 3000).await);
    measuring.store(false, Ordering::Relaxed);
    let (game_echo, voice_echo) = {
        let e = energy.lock().unwrap();
        let n = e.2.max(1) as f64;
        ((e.0 / n).sqrt(), (e.1 / n).sqrt())
    };

    // Prova de que foi a referencia: sem ela de novo, a musica volta a passar.
    game_on.store(false, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let again = rms(&listen(&b.output, 1500).await);
    a_feeder.stop();
    b_feeder.stop();
    test_io::stop_game();

    // O residuo em B soma os dois componentes; ficar 15 dB abaixo do eco de
    // cada um garante pelo menos 15 dB em cada.
    let vs_control = db(without / with.max(1e-9));
    let game_db = db(game_echo / with.max(1e-9));
    let voice_db = db(voice_echo / with.max(1e-9));
    eprintln!(
        "eco: jogo no microfone rms {game_echo:.0}, voz no microfone rms {voice_echo:.0}; \
         B sem referencia {without:.0}, B com referencia {with:.1}, B depois de tirar a \
         referencia {again:.0}; residuo {game_db:.1} dB abaixo do eco do jogo, {voice_db:.1} dB \
         abaixo do eco da voz, {vs_control:.1} dB contra o controle"
    );
    assert!(
        voice_echo > 500.0,
        "A devia tocar a voz de B (eco da voz rms {voice_echo:.0})"
    );
    assert!(
        game_db >= 15.0,
        "com a voz ecoando junto, o eco do jogo devia cair 15 dB; caiu {game_db:.1} dB"
    );
    assert!(
        voice_db >= 15.0,
        "com o jogo ecoando junto, o eco da voz devia cair 15 dB; caiu {voice_db:.1} dB"
    );
    assert!(
        again > without / 4.0,
        "sem a referencia a musica devia voltar (rms {again:.0}, controle {without:.0})"
    );

    a.session.leave().await;
    b.session.leave().await;
}

/// Espera o observador ver a faixa de microfone de `identity` mudar para
/// `muted` (evento `TrackMuted` ou `TrackUnmuted` vindo do servidor).
async fn wait_for_mute(
    seen: &mut UnboundedReceiver<livekit::RoomEvent>,
    identity: &str,
    muted: bool,
    limit: Duration,
) -> bool {
    tokio::time::timeout(limit, async {
        while let Some(ev) = seen.recv().await {
            let (participant, is_muted) = match ev {
                livekit::RoomEvent::TrackMuted { participant, .. } => (participant, true),
                livekit::RoomEvent::TrackUnmuted { participant, .. } => (participant, false),
                _ => continue,
            };
            if participant.identity().as_str() == identity && is_muted == muted {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false)
}

/// Espera o observador ver `identity` publicar uma faixa.
async fn wait_for_publication(
    seen: &mut UnboundedReceiver<livekit::RoomEvent>,
    identity: &str,
    limit: Duration,
) -> bool {
    tokio::time::timeout(limit, async {
        while let Some(ev) = seen.recv().await {
            if let livekit::RoomEvent::TrackPublished { participant, .. } = ev {
                if participant.identity().as_str() == identity {
                    return true;
                }
            }
        }
        false
    })
    .await
    .unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn set_mic_mutes_the_published_track_even_after_a_full_reconnect() {
    let Some(url) = server_url("set_mic_mutes_the_published_track_even_after_a_full_reconnect")
    else {
        return;
    };
    let room = room_name("republish");
    // Observador cru do SDK: ve o mute da faixa de A como a sala ve.
    let (observer, mut seen) = livekit::Room::connect(
        &url,
        &token(&room, "observer"),
        livekit::RoomOptions::default(),
    )
    .await
    .expect("observador conecta");
    let mut a = join(&url, &room, "gamer-a", false).await;
    assert!(
        wait_for_publication(&mut seen, "gamer-a", Duration::from_secs(10)).await,
        "o observador devia ver a faixa de A"
    );

    // Antes da reconexao: prova que o observador enxerga o mute.
    a.session.set_mic(false);
    assert!(
        wait_for_mute(&mut seen, "gamer-a", true, Duration::from_secs(5)).await,
        "antes da reconexao a sala devia ver a faixa silenciada"
    );
    a.session.set_mic(true);
    assert!(
        wait_for_mute(&mut seen, "gamer-a", false, Duration::from_secs(5)).await,
        "antes da reconexao a sala devia ver a faixa religada"
    );

    // Reconexao completa: o SDK republica a mesma faixa com outro sid.
    a.session
        .simulate_full_reconnect()
        .await
        .expect("simular reconexao completa");
    let back = tokio::time::timeout(Duration::from_secs(20), async {
        let mut reconnecting = false;
        while let Some(ev) = a.events.recv().await {
            match ev {
                EngineEvent::Reconnecting => reconnecting = true,
                EngineEvent::Connected if reconnecting => return true,
                _ => {}
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    assert!(back, "A devia anunciar Reconnecting e depois Connected");
    assert!(
        wait_for_publication(&mut seen, "gamer-a", Duration::from_secs(10)).await,
        "o observador devia ver a faixa republicada"
    );

    a.session.set_mic(false);
    assert!(
        wait_for_mute(&mut seen, "gamer-a", true, Duration::from_secs(5)).await,
        "depois da reconexao completa a sala devia ver a faixa silenciada"
    );
    a.session.set_mic(true);
    assert!(
        wait_for_mute(&mut seen, "gamer-a", false, Duration::from_secs(5)).await,
        "depois da reconexao completa a sala devia ver a faixa religada"
    );

    a.session.leave().await;
    let _ = observer.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn speakers_event_names_the_identity_that_talks() {
    let Some(url) = server_url("speakers_event_names_the_identity_that_talks") else {
        return;
    };
    let room = room_name("speakers");
    let mut b = join(&url, &room, "gamer-b", false).await;
    let a = join(&url, &room, "gamer-a", false).await;
    let feeder = Feeder::start(a.input, |k| tone_frame(440.0, 0.3, k), |_| {});

    let named = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(ev) = b.events.recv().await {
            if let EngineEvent::Speakers(ids) = ev {
                if ids.iter().any(|id| id == "gamer-a") {
                    return ids;
                }
            }
        }
        Vec::new()
    })
    .await;
    feeder.stop();
    let ids = named.expect("B devia receber um Speakers com gamer-a em 10 s");
    assert!(ids.contains(&"gamer-a".to_owned()));
    assert!(
        !ids.contains(&"gamer-b".to_owned()),
        "B nao falou e nao devia aparecer: {ids:?}"
    );

    a.session.leave().await;
    b.session.leave().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn leave_disconnects_and_releases_the_devices() {
    let Some(url) = server_url("leave_disconnects_and_releases_the_devices") else {
        return;
    };
    let room = room_name("leave");
    let b = join(&url, &room, "gamer-b", false).await;
    let mut a = join(&url, &room, "gamer-a", false).await;

    let got_connected = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(ev) = a.events.recv().await {
            if matches!(ev, EngineEvent::Connected) {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    assert!(got_connected, "A devia anunciar Connected");
    assert!(a.input.is_open(), "o microfone abre ao conectar");
    assert!(a.output.is_open(), "a saida abre ao conectar");

    let input = a.input;
    let output = a.output;
    let feeder_input = input.clone();
    let feeder = Feeder::start(feeder_input, |k| tone_frame(1000.0, 0.3, k), |_| {});
    assert!(
        wait_for_tone(&b.output, Duration::from_secs(10))
            .await
            .is_some(),
        "B devia ouvir A antes de A sair"
    );

    tokio::time::timeout(Duration::from_secs(10), a.session.leave())
        .await
        .expect("leave termina em 10 s");
    feeder.stop();

    assert!(!input.is_open(), "leave devia soltar o microfone");
    assert!(!output.is_open(), "leave devia soltar a saida");

    let mut reason = None;
    while let Ok(ev) = a.events.try_recv() {
        if let EngineEvent::Disconnected { reason: r } = ev {
            reason = Some(r);
        }
    }
    let reason = reason.expect("leave devia anunciar Disconnected");
    eprintln!("leave: motivo {reason}");
    assert_eq!(reason, "CLIENT_INITIATED");

    // B deixa de ouvir A.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let after = rms(&listen(&b.output, 1000).await);
    assert!(
        after < 100.0,
        "B ainda ouve A depois do leave: rms {after:.1}"
    );

    b.session.leave().await;
}
