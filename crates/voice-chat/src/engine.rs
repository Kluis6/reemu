//! A sessao de voz: sala do LiveKit, microfone publicado como microfone (com
//! DTX), voz recebida tocada e eventos para o app.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::HostTrait;
use futures_util::StreamExt;
use livekit::options::TrackPublishOptions;
use livekit::prelude::*;
use livekit::rtc_engine::EngineError;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use livekit_signaling::SignalError;
use ringbuf::traits::Split;
use ringbuf::HeapRb;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;

use crate::capture::{self, CaptureHandle, CaptureParts, InputSpec};
use crate::cues::{cue_pcm, Cue};
use crate::playout::{self, Mixer, OutputSpec, PlayoutHandle, PlayoutParts};
use crate::RATE;

/// Voz enviada a reproducao para a referencia: 200 ms.
const VOICE_REF_RING: usize = 200 * (RATE as usize / 1000);
/// Quanto `leave` espera a sala fechar e anunciar o fim antes de seguir.
const LEAVE_WAIT: Duration = Duration::from_secs(5);

/// Dispositivos escolhidos, pelo nome que o `cpal` mostra (o de
/// `list_devices`). `None` e o padrao do sistema.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Devices {
    pub input: Option<String>,
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineEvent {
    Connected,
    Reconnecting,
    /// `reason` e o nome do `DisconnectReason` do LiveKit (ex.:
    /// `CLIENT_INITIATED`, `DUPLICATE_IDENTITY`, `ROOM_DELETED`). Quando a
    /// sala cai sozinha o microfone continua aberto ate o app chamar `leave`.
    Disconnected {
        reason: String,
    },
    /// Identidades (AlvaID) falando agora, a propria inclusa.
    Speakers(Vec<String>),
}

#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    /// Falha ao entrar ou publicar. A mensagem nao traz token, URL nem corpo
    /// de resposta do servidor.
    #[error("falha ao conectar na voz: {0}")]
    Connect(String),
    #[error("nenhum microfone encontrado")]
    NoInput,
    #[error("nenhuma saida de audio encontrada")]
    NoOutput,
    #[error("falha no audio da voz: {0}")]
    Audio(String),
}

/// Nomes das entradas e das saidas, na forma que `Devices` espera.
pub fn list_devices() -> (Vec<String>, Vec<String>) {
    let host = cpal::default_host();
    let inputs = host
        .input_devices()
        .map(|it| it.map(|d| d.to_string()).collect())
        .unwrap_or_default();
    let outputs = host
        .output_devices()
        .map(|it| it.map(|d| d.to_string()).collect())
        .unwrap_or_default();
    (inputs, outputs)
}

/// Uma conexao de voz. Uma por vez no app (D385); quem garante e o chamador.
pub struct VoiceSession {
    room: Option<Room>,
    /// A faixa, nao a publicacao: numa reconexao completa o SDK republica a
    /// mesma faixa numa publicacao nova e liga o mute dela a essa publicacao; a
    /// publicacao antiga fica sem faixa e sem quem avise a sala.
    track: LocalAudioTrack,
    mic_on: Arc<AtomicBool>,
    mixer: Arc<Mutex<Mixer>>,
    capture: Option<CaptureHandle>,
    playout: Option<PlayoutHandle>,
    events_task: Option<JoinHandle<()>>,
    readers: Arc<Mutex<HashMap<String, JoinHandle<()>>>>,
    game_hook: bool,
    events: UnboundedSender<EngineEvent>,
    disconnected_sent: Arc<AtomicBool>,
    runtime: tokio::runtime::Handle,
}

/// Dispositivos ja abertos e o gancho ligado, antes da sala.
struct Audio {
    source: NativeAudioSource,
    mic_on: Arc<AtomicBool>,
    mixer: Arc<Mutex<Mixer>>,
    capture: CaptureHandle,
    playout: PlayoutHandle,
    game_hook: bool,
}

impl Audio {
    fn open(input: InputSpec, output: OutputSpec, game_hook: bool) -> Result<Self, VoiceError> {
        // Processamento desligado na fonte: o APM ja rodou na captura, com a
        // referencia certa. Fila 0: quadros de 10 ms entregues direto.
        let source = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 1, 0);
        let mic_on = Arc::new(AtomicBool::new(true));
        let mixer = Arc::new(Mutex::new(Mixer::new()));
        let out_latency_ms = Arc::new(AtomicU32::new(0));
        let (voice_prod, voice_cons) = HeapRb::<i16>::new(VOICE_REF_RING).split();

        let playout = playout::start(
            output,
            PlayoutParts {
                mixer: Arc::clone(&mixer),
                voice_ref: voice_prod,
                latency_ms: Arc::clone(&out_latency_ms),
            },
        )?;
        let (hook, game) = if game_hook {
            let (hook, tap) = capture::game_tap();
            (Some(hook), Some(tap))
        } else {
            (None, None)
        };
        let capture = match capture::start(
            input,
            CaptureParts {
                source: source.clone(),
                mic_on: Arc::clone(&mic_on),
                voice_ref: voice_cons,
                game,
                out_latency_ms,
            },
        ) {
            Ok(c) => c,
            Err(e) => {
                playout.stop();
                return Err(e);
            }
        };
        if let Some(hook) = hook {
            audio_desktop::tap::set_voice_audio_hook(Some(hook));
        }
        Ok(Self {
            source,
            mic_on,
            mixer,
            capture,
            playout,
            game_hook,
        })
    }

    /// Solta o gancho, o microfone e a saida, esperando as threads.
    fn close(self) {
        if self.game_hook {
            audio_desktop::tap::set_voice_audio_hook(None);
        }
        self.capture.stop();
        self.playout.stop();
    }
}

impl VoiceSession {
    /// Abre microfone e saida, entra na sala e publica o microfone. O
    /// microfone abre ligado (D373). Precisa de um runtime tokio.
    pub async fn connect(
        url: &str,
        token: &str,
        devices: Devices,
        events: UnboundedSender<EngineEvent>,
    ) -> Result<VoiceSession, VoiceError> {
        Self::connect_with(
            url,
            token,
            InputSpec::Cpal(devices.input),
            OutputSpec::Cpal(devices.output),
            true,
            events,
        )
        .await
    }

    /// Como `connect`, com a fonte e o destino em memoria da costura de teste.
    #[cfg(feature = "test-io")]
    pub async fn connect_test_io(
        url: &str,
        token: &str,
        io: crate::test_io::TestIo,
        events: UnboundedSender<EngineEvent>,
    ) -> Result<VoiceSession, VoiceError> {
        Self::connect_with(
            url,
            token,
            InputSpec::Test(io.input),
            OutputSpec::Test(io.output),
            io.game_hook,
            events,
        )
        .await
    }

    async fn connect_with(
        url: &str,
        token: &str,
        input: InputSpec,
        output: OutputSpec,
        game_hook: bool,
        events: UnboundedSender<EngineEvent>,
    ) -> Result<VoiceSession, VoiceError> {
        let runtime = tokio::runtime::Handle::current();
        log::info!("voice.connect");
        let audio = tokio::task::spawn_blocking(move || Audio::open(input, output, game_hook))
            .await
            .map_err(|_| VoiceError::Audio("abertura do audio interrompida".into()))??;

        let (room, room_events) = match Room::connect(url, token, RoomOptions::default()).await {
            Ok(r) => r,
            Err(e) => {
                let reason = describe(&e);
                log::warn!("voice.connect_failed {reason}");
                close_audio(audio).await;
                return Err(VoiceError::Connect(reason));
            }
        };

        let track = LocalAudioTrack::create_audio_track(
            "microphone",
            RtcAudioSource::Native(audio.source.clone()),
        );
        let options = TrackPublishOptions {
            source: TrackSource::Microphone,
            dtx: true,
            ..Default::default()
        };
        match room
            .local_participant()
            .publish_track(LocalTrack::Audio(track.clone()), options)
            .await
        {
            Ok(_) => {}
            Err(e) => {
                let reason = describe(&e);
                log::warn!("voice.publish_failed {reason}");
                let _ = room.close().await;
                close_audio(audio).await;
                return Err(VoiceError::Connect(reason));
            }
        }
        log::info!("voice.connected");

        let readers = Arc::new(Mutex::new(HashMap::new()));
        let disconnected_sent = Arc::new(AtomicBool::new(false));
        let events_task = tokio::spawn(forward_events(
            room_events,
            events.clone(),
            Arc::clone(&audio.mixer),
            Arc::clone(&readers),
            Arc::clone(&disconnected_sent),
        ));
        let _ = events.send(EngineEvent::Connected);

        Ok(VoiceSession {
            room: Some(room),
            track,
            mic_on: audio.mic_on,
            mixer: audio.mixer,
            capture: Some(audio.capture),
            playout: Some(audio.playout),
            events_task: Some(events_task),
            readers,
            game_hook: audio.game_hook,
            events,
            disconnected_sent,
            runtime,
        })
    }

    /// Forca uma reconexao completa da sala (o SDK republica a faixa com outro
    /// sid), como a que segue uma troca de rede. So para os testes.
    #[cfg(feature = "test-io")]
    pub async fn simulate_full_reconnect(&self) -> Result<(), VoiceError> {
        let room = self
            .room
            .as_ref()
            .ok_or_else(|| VoiceError::Connect("sala ja fechada".into()))?;
        room.simulate_scenario(livekit::SimulateScenario::FullReconnect)
            .await
            .map_err(|_| VoiceError::Connect("simulacao de reconexao recusada".into()))
    }

    /// Liga ou desliga o microfone sem despublicar: o SDK silencia a faixa e
    /// avisa a sala, e a captura passa a mandar silencio. Religar e imediato.
    pub fn set_mic(&self, on: bool) {
        self.mic_on.store(on, Ordering::Relaxed);
        // O SDK avisa o servidor numa tarefa tokio: entra no runtime da sessao
        // para funcionar chamado de qualquer thread.
        let _guard = self.runtime.enter();
        if on {
            self.track.unmute();
        } else {
            self.track.mute();
        }
        log::info!("voice.mic on={on}");
    }

    /// Toca um som curto so aqui (nao vai para a sala). Entra na referencia do
    /// eco como a voz recebida.
    pub fn play_cue(&self, cue: Cue) {
        self.mixer
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_cue(&cue_pcm(cue));
    }

    /// Sai da sala e solta microfone, saida e o gancho do jogo.
    pub async fn leave(mut self) {
        log::info!("voice.leave");
        if let Some(room) = self.room.take() {
            if tokio::time::timeout(LEAVE_WAIT, room.close())
                .await
                .is_err()
            {
                log::warn!("voice.leave_close_timeout");
            }
        }
        if let Some(task) = self.events_task.take() {
            let abort = task.abort_handle();
            if tokio::time::timeout(LEAVE_WAIT, task).await.is_err() {
                abort.abort();
            }
        }
        self.stop_readers();
        let capture = self.capture.take();
        let playout = self.playout.take();
        let game_hook = self.game_hook;
        let _ = tokio::task::spawn_blocking(move || {
            if game_hook {
                audio_desktop::tap::set_voice_audio_hook(None);
            }
            if let Some(c) = capture {
                c.stop();
            }
            if let Some(p) = playout {
                p.stop();
            }
        })
        .await;
        self.game_hook = false;
        if !self.disconnected_sent.swap(true, Ordering::AcqRel) {
            let _ = self.events.send(EngineEvent::Disconnected {
                reason: livekit::DisconnectReason::ClientInitiated
                    .as_str_name()
                    .to_owned(),
            });
        }
    }

    fn stop_readers(&self) {
        for (_, task) in self
            .readers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .drain()
        {
            task.abort();
        }
    }
}

impl Drop for VoiceSession {
    /// Sem `leave`: para tudo sem esperar e fecha a sala numa tarefa.
    fn drop(&mut self) {
        if let Some(task) = self.events_task.take() {
            task.abort();
        }
        self.stop_readers();
        if self.game_hook {
            audio_desktop::tap::set_voice_audio_hook(None);
        }
        // Os `Drop` dos handles so sinalizam; as threads saem sozinhas.
        drop(self.capture.take());
        drop(self.playout.take());
        if let Some(room) = self.room.take() {
            self.runtime.spawn(async move {
                let _ = room.close().await;
            });
        }
    }
}

async fn close_audio(audio: Audio) {
    let _ = tokio::task::spawn_blocking(move || audio.close()).await;
}

async fn forward_events(
    mut room_events: UnboundedReceiver<RoomEvent>,
    events: UnboundedSender<EngineEvent>,
    mixer: Arc<Mutex<Mixer>>,
    readers: Arc<Mutex<HashMap<String, JoinHandle<()>>>>,
    disconnected_sent: Arc<AtomicBool>,
) {
    while let Some(event) = room_events.recv().await {
        match event {
            RoomEvent::TrackSubscribed {
                track: RemoteTrack::Audio(track),
                publication,
                ..
            } => {
                let key = publication.sid().to_string();
                let task = tokio::spawn(read_track(track, key.clone(), Arc::clone(&mixer)));
                if let Some(old) = readers
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .insert(key, task)
                {
                    old.abort();
                }
                log::info!("voice.track_subscribed");
            }
            RoomEvent::TrackUnsubscribed { publication, .. } => {
                let key = publication.sid().to_string();
                if let Some(task) = readers
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&key)
                {
                    task.abort();
                }
                mixer
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove_track(&key);
                log::info!("voice.track_unsubscribed");
            }
            RoomEvent::ActiveSpeakersChanged { speakers } => {
                let ids = speakers
                    .iter()
                    .map(|p| p.identity().as_str().to_owned())
                    .collect();
                let _ = events.send(EngineEvent::Speakers(ids));
            }
            RoomEvent::Reconnecting => {
                log::info!("voice.reconnecting");
                let _ = events.send(EngineEvent::Reconnecting);
            }
            RoomEvent::Reconnected => {
                log::info!("voice.reconnected");
                let _ = events.send(EngineEvent::Connected);
            }
            RoomEvent::Disconnected { reason } => {
                let reason = reason.as_str_name().to_owned();
                log::info!("voice.disconnected reason={reason}");
                if !disconnected_sent.swap(true, Ordering::AcqRel) {
                    let _ = events.send(EngineEvent::Disconnected { reason });
                }
                break;
            }
            _ => {}
        }
    }
}

/// Le uma faixa remota como PCM mono 48 kHz (o SDK converte) e entrega a
/// mistura. Termina quando a faixa acaba ou a tarefa e abortada.
async fn read_track(track: RemoteAudioTrack, key: String, mixer: Arc<Mutex<Mixer>>) {
    let mut stream = NativeAudioStream::new(track.rtc_track(), RATE as i32, 1);
    while let Some(frame) = stream.next().await {
        if frame.num_channels != 1 || frame.sample_rate != RATE {
            continue;
        }
        mixer
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_track(&key, &frame.data);
    }
    mixer
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove_track(&key);
}

/// Motivo curto da falha, sem token, URL nem corpo de resposta: os erros de
/// sinalizacao do SDK carregam o corpo da resposta HTTP (`SignalError::Client`
/// e `Server`, `livekit-signaling` 0.4.1).
fn describe(e: &RoomError) -> String {
    match e {
        RoomError::Engine(EngineError::Signal(s)) => match s {
            SignalError::Client(status, _) => format!("sinalizacao recusada ({})", status.as_u16()),
            SignalError::Server(status, _) => {
                format!("erro do servidor de voz ({})", status.as_u16())
            }
            SignalError::Handshake { status } => {
                format!("handshake recusado ({})", status.as_u16())
            }
            SignalError::Timeout(_) => "tempo esgotado na sinalizacao".into(),
            SignalError::TokenFormat => "entrada com caracteres invalidos".into(),
            SignalError::UrlParse(_) => "endereco do servidor invalido".into(),
            _ => "falha de sinalizacao".into(),
        },
        RoomError::Engine(EngineError::Connection(_)) => "falha de conexao".into(),
        RoomError::Engine(_) => "falha do motor de rede".into(),
        RoomError::Rtc(_) => "falha do WebRTC".into(),
        RoomError::Request { reason, .. } => format!("pedido recusado ({reason:?})"),
        RoomError::TrackAlreadyPublished => "faixa ja publicada".into(),
        RoomError::AlreadyClosed => "sala ja fechada".into(),
        RoomError::Internal(_) => "falha interna da sala".into(),
    }
}
