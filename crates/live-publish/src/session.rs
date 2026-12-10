//! A sessão WebRTC sem E/S própria.
//!
//! `Session` envolve um `Rtc` do `str0m` em modo RTP e não tem soquete nem relógio: a hora e
//! cada datagrama chegam como parâmetros, e `poll` devolve o que enviar e o que aconteceu. Quem
//! a usa liga a sessão à rede e ao tempo (o publicador); os testes a ligam a um segundo `Rtc`
//! com relógio simulado.
//!
//! O `str0m` exige que cada mutação do `Rtc` (entrada de rede, hora, escrita de RTP, SDP) seja
//! seguida de `poll_output` até sair um `Output::Timeout`, antes da mutação seguinte ("Run loop"
//! na documentação da crate, <https://docs.rs/str0m/0.26.0/str0m/#run-loop>). Por isso cada
//! método que muda o `Rtc` esgota a saída numa fila interna, e `poll` entrega dessa fila; só
//! com a fila vazia ele entrega a hora ao `Rtc` (`Input::Timeout`) e esgota de novo.
//!
//! O SDP leva as credenciais do ICE: nada deste módulo o escreve em log, erro ou `Debug`, e
//! `Session` não deriva `Debug`.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use str0m::change::{SdpAnswer, SdpPendingOffer};
use str0m::format::Codec;
use str0m::media::{Direction, MediaKind, Mid, Pt};
use str0m::net::{Protocol, Receive};
use str0m::rtp::RtpWrite;
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};

use crate::clock::{media_stamp, AUDIO_CLOCK_RATE, VIDEO_CLOCK_RATE};
use crate::negotiate::{pick_h264, H264Answered};
use crate::rtp::{parse_rtp, SeqExtender, MAX_RTP_PACKET};
use crate::{FailReason, PublishError, PublishStats, PublisherEvent, Track};

/// O próximo passo que a sessão pede a quem a conduz.
pub(crate) enum Step {
    /// Enviar `data` a `to` pelo soquete de rede.
    Transmit { to: SocketAddr, data: Vec<u8> },
    /// Algo que aconteceu com a publicação.
    Event(PublisherEvent),
    /// Nada a fazer até `until`, ou até chegar um datagrama ou um pacote RTP.
    Idle { until: Instant },
}

/// A origem (SSRC) de uma trilha nesta sessão: a do primeiro pacote enviado depois da
/// conexão.
///
/// O número de sequência de cada pacote segue para a biblioteca como veio. Um só datagrama de
/// outra origem com a sequência muito à frente faria o receptor descartar os legítimos seguintes
/// por até 32.767 pacotes, sem aviso; por isso, travada a origem, pacotes de outra são
/// descartados e contados. A trava é da sessão: uma sessão nova trava no que chegar primeiro a
/// ela.
#[derive(Default)]
struct SourceLock {
    ssrc: Option<u32>,
    /// Já saiu o `warn` de pacote de outra origem nesta trilha.
    warned: bool,
}

impl SourceLock {
    /// Se um pacote de `ssrc` pode seguir: não há trava ainda, ou ela é desta origem.
    fn admits(&self, ssrc: u32) -> bool {
        self.ssrc.is_none_or(|locked| locked == ssrc)
    }
}

/// Uma publicação WebRTC, do SDP ao RTP cifrado, sem E/S própria.
pub(crate) struct Session {
    rtc: Rtc,
    local: SocketAddr,
    video_mid: Mid,
    audio_mid: Mid,
    pending: Option<SdpPendingOffer>,
    video_pt: Option<Pt>,
    audio_pt: Option<Pt>,
    video_seq: SeqExtender,
    audio_seq: SeqExtender,
    video_source: SourceLock,
    audio_source: SourceLock,
    /// A hora de relógio do tempo de mídia zero, a mesma das duas trilhas. Vazia até alguém
    /// defini-la: então cada pacote leva a hora da chegada.
    media_origin: Arc<OnceLock<Instant>>,
    /// Saída do `Rtc` já esgotada e ainda não entregue por `poll`.
    out: VecDeque<Step>,
    /// O último `Output::Timeout` do `Rtc`.
    wake_at: Instant,
    /// Houve um `Event::Connected`: daqui em diante o RTP local é enviado.
    connected: bool,
    /// Saiu um `Disconnected` e ainda não saiu o `Connected` da volta.
    lost: bool,
    /// `close()` foi chamado.
    closing: bool,
    /// Saiu (ou está na fila) um `Failed`.
    failed: bool,
    stats_interval: Duration,
    /// Começo do intervalo de estatísticas corrente. `accept_answer` não recebe a hora, então o
    /// primeiro intervalo começa no primeiro `poll` depois da resposta aceita.
    stats_since: Option<Instant>,
    answered: bool,
    interval_bytes: u64,
    totals: PublishStats,
}

impl Session {
    /// Cria a sessão e a oferta. `local` é o endereço do soquete de rede (o candidato).
    ///
    /// Um `stats_interval` zero desliga os eventos `Stats`.
    pub(crate) fn offer(
        local: SocketAddr,
        stats_interval: Duration,
        now: Instant,
    ) -> Result<(Session, String), PublishError> {
        let mut rtc = Rtc::builder()
            .set_rtp_mode(true)
            .clear_codecs()
            .enable_h264(true)
            .enable_opus(true, false)
            .build(now);
        let candidate = Candidate::host(local, "udp").map_err(|_| PublishError::Offer)?;
        if rtc.add_local_candidate(candidate).is_none() {
            return Err(PublishError::Offer);
        }
        let mut api = rtc.sdp_api();
        let video_mid = api.add_media(MediaKind::Video, Direction::SendOnly, None, None, None);
        let audio_mid = api.add_media(MediaKind::Audio, Direction::SendOnly, None, None, None);
        let (offer, pending) = api.apply().ok_or(PublishError::Offer)?;
        let mut session = Session {
            rtc,
            local,
            video_mid,
            audio_mid,
            pending: Some(pending),
            video_pt: None,
            audio_pt: None,
            video_seq: SeqExtender::default(),
            audio_seq: SeqExtender::default(),
            video_source: SourceLock::default(),
            audio_source: SourceLock::default(),
            media_origin: Arc::new(OnceLock::new()),
            out: VecDeque::new(),
            wake_at: now,
            connected: false,
            lost: false,
            closing: false,
            failed: false,
            stats_interval,
            stats_since: None,
            answered: false,
            interval_bytes: 0,
            totals: PublishStats::default(),
        };
        session.drain();
        Ok((session, offer.to_sdp_string()))
    }

    /// Aplica a resposta do servidor e escolhe os tipos de payload a partir dela.
    pub(crate) fn accept_answer(&mut self, answer_sdp: &str) -> Result<(), PublishError> {
        // O erro da biblioteca pode citar o SDP: ele é descartado aqui, sem log.
        let answer =
            SdpAnswer::from_sdp_string(answer_sdp).map_err(|_| PublishError::AnswerRejected)?;
        let pending = self.pending.take().ok_or(PublishError::AnswerRejected)?;
        let applied = self.rtc.sdp_api().accept_answer(pending, answer);
        self.drain();
        applied.map_err(|_| PublishError::AnswerRejected)?;

        let video = self.answered(self.video_mid, Codec::H264);
        let video_pt = pick_h264(&video).ok_or(PublishError::NoH264)?;
        let audio = self.answered(self.audio_mid, Codec::Opus);
        let audio_pt = audio.first().map(|a| a.pt).ok_or(PublishError::NoOpus)?;

        self.video_pt = Some(Pt::from(video_pt));
        self.audio_pt = Some(Pt::from(audio_pt));
        self.answered = true;
        log::debug!("sessão: resposta aceita, vídeo pt {video_pt}, áudio pt {audio_pt}");
        Ok(())
    }

    /// Os tipos de payload de `codec` que a resposta deixou na mídia `mid`, na ordem da
    /// resposta. Para o Opus só o `pt` interessa.
    ///
    /// Uma mídia que a resposta recusou (porta 0 com o `mid` fora do `a=group:BUNDLE`) não deixa
    /// nenhum: a biblioteca a marca como desativada. Porta 0 com o `mid` dentro do grupo, para
    /// a biblioteca, é mídia agrupada no transporte da primeira, não recusa.
    fn answered(&self, mid: Mid, codec: Codec) -> Vec<H264Answered> {
        let Some(media) = self.rtc.media(mid).filter(|m| !m.disabled()) else {
            return Vec::new();
        };
        let params = self.rtc.codec_config().params();
        media
            .remote_pts()
            .iter()
            .filter_map(|pt| {
                let spec = params.iter().find(|p| p.pt() == *pt)?.spec();
                (spec.codec == codec).then_some(H264Answered {
                    pt: **pt,
                    profile_level_id: spec.format.profile_level_id,
                    packetization_mode: spec.format.packetization_mode,
                })
            })
            .collect()
    }

    pub(crate) fn video_pt(&self) -> Option<u8> {
        self.video_pt.map(|pt| *pt)
    }

    pub(crate) fn audio_pt(&self) -> Option<u8> {
        self.audio_pt.map(|pt| *pt)
    }

    /// Datagrama vindo da rede (ICE, DTLS, SRTP, RTCP).
    ///
    /// Antes da resposta aceita nada da rede chega à biblioteca. Depois, só chega o que ela
    /// mesma reconhece como desta sessão (`Rtc::accepts`): STUN com as credenciais da sessão;
    /// qualquer outro tráfego, só de um endereço que o ICE já validou. No `str0m` 0.26, um
    /// ClientHello forjado que chegasse antes do aperto de mão travaria a conexão sem evento
    /// nenhum. O que fica de fora não conta em `dropped`, que é sobre a mídia local, e não vai
    /// para o log. `accepts` só lê o `Rtc`: não é uma mutação, e a regra de esgotar a saída
    /// depois de cada mutação continua valendo.
    pub(crate) fn handle_net(&mut self, now: Instant, from: SocketAddr, data: &[u8]) {
        // Sozinho, `accepts` deixaria passar antes da resposta um STUN com as credenciais da
        // oferta.
        if !self.answered {
            return;
        }
        // O que não é STUN, DTLS, RTP nem RTCP não é nosso: fica de fora sem encerrar nada.
        let Ok(datagram) = Receive::new(Protocol::Udp, from, self.local, data) else {
            return;
        };
        let input = Input::Receive(now, datagram);
        if !self.rtc.accepts(&input) {
            return;
        }
        if self.rtc.handle_input(input).is_err() {
            self.fail_engine();
            return;
        }
        self.drain();
    }

    /// Passa a ler a origem do tempo de mídia de `origin`, a do `RtpIntake` que alimenta a sessão.
    pub(crate) fn use_media_origin(&mut self, origin: Arc<OnceLock<Instant>>) {
        self.media_origin = origin;
    }

    /// A hora de relógio que o pacote da trilha `track`, com `ticks` ticks de mídia desde o
    /// primeiro dela, leva ao `str0m`: pelo tempo de mídia quando há origem, senão `now`.
    #[cfg(test)]
    pub(crate) fn wallclock_for(&self, track: Track, ticks: u64, now: Instant) -> Instant {
        self.stamp_for(track, ticks, now).0
    }

    /// Como `wallclock_for`, e diz se o carimbo foi a hora da chegada (sem origem, ou o teto de
    /// `now` aplicado) em vez do tempo de mídia.
    fn stamp_for(&self, track: Track, ticks: u64, now: Instant) -> (Instant, bool) {
        let rate = match track {
            Track::Video => VIDEO_CLOCK_RATE,
            Track::Audio => AUDIO_CLOCK_RATE,
        };
        media_stamp(self.media_origin.get().copied(), ticks, rate, now)
    }

    /// Pacote RTP vindo do encoder local, com os `ticks` do relógio RTP da trilha desde o
    /// primeiro pacote dela (o timestamp do pacote segue como veio).
    ///
    /// Um pacote de mais de `MAX_RTP_PACKET` bytes é descartado e contado em `dropped`: ele
    /// nunca chega à biblioteca, que entra em pânico com payloads perto de 2000 bytes. O mesmo
    /// vale para um pacote de outra origem que a travada na trilha (`SourceLock`).
    pub(crate) fn push_rtp(&mut self, now: Instant, track: Track, packet: &[u8], ticks: u64) {
        if !self.connected || self.closing || self.failed || packet.len() > MAX_RTP_PACKET {
            self.totals.dropped += 1;
            return;
        }
        let Some(rtp) = parse_rtp(packet) else {
            self.totals.dropped += 1;
            return;
        };
        let (wallclock, by_arrival) = self.stamp_for(track, ticks, now);
        let (mid, pt, seq, source) = match track {
            Track::Video => (
                self.video_mid,
                self.video_pt,
                &mut self.video_seq,
                &mut self.video_source,
            ),
            Track::Audio => (
                self.audio_mid,
                self.audio_pt,
                &mut self.audio_seq,
                &mut self.audio_source,
            ),
        };
        let Some(pt) = pt else {
            self.totals.dropped += 1;
            return;
        };
        if !source.admits(rtp.ssrc) {
            self.totals.dropped += 1;
            if !source.warned {
                source.warned = true;
                log::warn!(
                    "sessão: pacote de outra origem na trilha {track:?}, descartado; \
                     só uma origem por trilha em cada sessão"
                );
            }
            return;
        }
        let seq_no = seq.extend(rtp.sequence);
        let mut api = self.rtc.direct_api();
        let Some(stream) = api.stream_tx_by_mid(mid, None) else {
            self.totals.dropped += 1;
            return;
        };
        let write = RtpWrite::new(pt, seq_no.into(), rtp.timestamp, wallclock, rtp.payload)
            .marker(rtp.marker)
            .nackable(track == Track::Video);
        stream.write_rtp(write);
        source.ssrc = Some(rtp.ssrc);

        let bytes = rtp.payload.len() as u64;
        match track {
            Track::Video => self.totals.video_packets += 1,
            Track::Audio => self.totals.audio_packets += 1,
        }
        self.totals.bytes += bytes;
        self.interval_bytes += bytes;
        if by_arrival {
            self.totals.arrival_stamped += 1;
        }
        self.drain();
    }

    /// Avisa a hora à biblioteca e devolve o próximo passo. Chamar até vir `Idle`.
    pub(crate) fn poll(&mut self, now: Instant) -> Step {
        if self.answered && self.stats_since.is_none() {
            self.stats_since = Some(now);
        }
        if let Some(step) = self.out.pop_front() {
            return step;
        }
        if self.rtc.handle_input(Input::Timeout(now)).is_err() {
            self.fail_engine();
        } else {
            self.drain();
        }
        if !self.rtc.is_alive() && !self.closing {
            self.fail(FailReason::Closed);
        }
        self.emit_stats_if_due(now);
        match self.out.pop_front() {
            Some(step) => step,
            None => Step::Idle {
                until: self.idle_until(),
            },
        }
    }

    /// Encerra por vontade nossa. Não gera `Failed`, e `is_finished()` fica verdadeiro em
    /// poucos `poll` sem depender da rede.
    pub(crate) fn close(&mut self) {
        if self.closing || self.failed {
            return;
        }
        self.closing = true;
        log::debug!("sessão: encerrada por nós");
        if !self.connected {
            // Antes do primeiro `Connected` não há associação DTLS a encerrar. E o `str0m` 0.26
            // só entrega datagramas de DTLS depois que o ICE escolhe um endereço
            // (`do_poll_output`), enquanto `Dtls::is_closed` espera essa fila vazia: com um
            // ClientHello na fila (resposta `a=setup:passive`), o `Rtc` ficaria fechando para
            // sempre. O fim aqui é seco.
            self.rtc.disconnect();
        } else if self.rtc.close().is_err() {
            // Sem o fechamento educado, o fim é seco: o servidor percebe pelo silêncio.
            self.rtc.disconnect();
        }
        self.drain();
    }

    /// A biblioteca parou e tudo o que ela produziu (o `Failed`, os avisos de fechamento) já
    /// saiu por `poll`.
    pub(crate) fn is_finished(&self) -> bool {
        !self.rtc.is_alive() && self.out.is_empty()
    }

    pub(crate) fn stats(&self) -> PublishStats {
        self.totals
    }

    /// Soma ao `dropped` `count` pacotes descartados fora da sessão (pelo `RtpIntake`: fila
    /// cheia ou pacote grande demais).
    pub(crate) fn note_dropped(&mut self, count: u64) {
        self.totals.dropped += count;
    }

    /// Soma ao `missing` `count` pacotes que faltaram na entrada (os buracos na sequência RTP
    /// que o `RtpIntake` contou).
    pub(crate) fn note_missing(&mut self, count: u64) {
        self.totals.missing += count;
    }

    /// Conta em `send_failures` um datagrama que o sistema recusou enviar. Só soma com a
    /// sessão conectada (de um `Connected` até o `Disconnected` seguinte): antes, o ICE sonda
    /// candidatos que podem não se alcançar, e a recusa desses envios é normal.
    pub(crate) fn note_send_failure(&mut self) {
        if self.connected && !self.lost {
            self.totals.send_failures += 1;
        }
    }

    /// Esgota a saída do `Rtc` na fila, até o `Output::Timeout`.
    fn drain(&mut self) {
        loop {
            match self.rtc.poll_output() {
                Ok(Output::Timeout(at)) => {
                    self.wake_at = at;
                    return;
                }
                Ok(Output::Transmit(t)) => self.out.push_back(Step::Transmit {
                    to: t.destination,
                    data: t.contents.to_vec(),
                }),
                Ok(Output::Event(event)) => self.on_event(event),
                Err(_) => {
                    self.fail_engine();
                    return;
                }
            }
        }
    }

    fn on_event(&mut self, event: Event) {
        if self.failed || self.closing {
            return;
        }
        match event {
            Event::Connected => self.link_up(),
            Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                if self.connected && !self.lost {
                    self.lost = true;
                    log::debug!("sessão: ICE desconectado");
                    self.emit(PublisherEvent::Disconnected);
                }
            }
            Event::IceConnectionStateChange(
                IceConnectionState::Connected | IceConnectionState::Completed,
            ) => {
                if self.lost {
                    self.link_up();
                }
            }
            Event::KeyframeRequest(_) => self.totals.keyframe_requests += 1,
            Event::Closed => self.fail(FailReason::Closed),
            _ => {}
        }
    }

    /// A primeira conexão, ou a volta depois de um `Disconnected`.
    fn link_up(&mut self) {
        if self.connected && !self.lost {
            return;
        }
        self.connected = true;
        self.lost = false;
        log::debug!("sessão: conectada");
        self.emit(PublisherEvent::Connected);
    }

    fn emit(&mut self, event: PublisherEvent) {
        self.out.push_back(Step::Event(event));
    }

    /// A sessão acabou sem `close()` nosso: um `Failed` só, depois do que já está na fila.
    fn fail(&mut self, reason: FailReason) {
        if self.failed {
            return;
        }
        self.failed = true;
        log::debug!("sessão: falhou ({reason:?})");
        self.emit(PublisherEvent::Failed(reason));
    }

    /// Erro da biblioteca: o `Rtc` para de vez, em qualquer estado. Se a sessão ainda estava de
    /// pé, o próximo `poll` devolve `Failed(Engine)`. Depois de um `close()` nosso ou de um
    /// `Failed`, nenhum evento novo sai e o que já está na fila continua saindo. O texto do erro
    /// não sai daqui.
    fn fail_engine(&mut self) {
        self.rtc.disconnect();
        // Parado, o `Rtc` só devolve o `Timeout` de nunca: a hora de acordar deixa de ser a que
        // um esgotamento interrompido pelo erro deixou para trás.
        if let Ok(Output::Timeout(at)) = self.rtc.poll_output() {
            self.wake_at = at;
        }
        if self.failed || self.closing {
            return;
        }
        self.out.clear();
        self.fail(FailReason::Engine);
    }

    fn emit_stats_if_due(&mut self, now: Instant) {
        if self.failed || self.closing || self.stats_interval.is_zero() {
            return;
        }
        let Some(since) = self.stats_since else {
            return;
        };
        let elapsed = now.saturating_duration_since(since);
        if elapsed < self.stats_interval {
            return;
        }
        // kbps = bytes × 8 ÷ segundos ÷ 1000 = bytes × 8_000_000 ÷ nanossegundos.
        let kbps = u128::from(self.interval_bytes) * 8_000_000 / elapsed.as_nanos();
        self.totals.kbps = u32::try_from(kbps).unwrap_or(u32::MAX);
        self.interval_bytes = 0;
        self.stats_since = Some(now);
        self.emit(PublisherEvent::Stats(self.totals));
    }

    /// O `Timeout` da biblioteca ou a hora do próximo `Stats`, o que vier antes. Um intervalo
    /// tão grande que a hora do próximo `Stats` não cabe no relógio quer dizer que ele nunca sai.
    fn idle_until(&self) -> Instant {
        if self.failed || self.closing || self.stats_interval.is_zero() {
            return self.wake_at;
        }
        match self
            .stats_since
            .and_then(|since| since.checked_add(self.stats_interval))
        {
            Some(due) => self.wake_at.min(due),
            None => self.wake_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::{Arc, OnceLock};
    use std::time::{Duration, Instant};

    use super::{Session, Step};
    use crate::testkit::{remap_mids, rtp_packet, Link, LOCAL, STEP};
    use crate::{FailReason, PublishError, PublishStats, PublisherEvent, Track};

    const FIXTURE: &str = include_str!("testdata/mediamtx-1.21.4-answer.sdp");
    const SECOND: Duration = Duration::from_secs(1);

    fn offer() -> (Session, String) {
        crate::ensure_crypto();
        Session::offer(LOCAL, SECOND, Instant::now()).unwrap()
    }

    fn video(i: u8) -> Vec<u8> {
        let sequence = 65530u16.wrapping_add(u16::from(i));
        let timestamp = 90_000 + 3000 * u32::from(i);
        rtp_packet(96, i.is_multiple_of(3), sequence, timestamp, &[0x65, i])
    }

    fn audio(i: u8) -> Vec<u8> {
        let timestamp = 48_000 + 960 * u32::from(i);
        rtp_packet(97, false, 10 + u16::from(i), timestamp, &[0xfc, i])
    }

    fn close_to(actual: Instant, expected: Instant) -> bool {
        let gap = if actual > expected {
            actual - expected
        } else {
            expected - actual
        };
        gap <= Duration::from_micros(1)
    }

    #[test]
    fn the_session_stamps_by_media_time() {
        let (mut session, _) = offer();
        let now = Instant::now();
        assert_eq!(session.wallclock_for(Track::Video, 6000, now), now);

        let origin = Arc::new(OnceLock::new());
        origin.set(now).unwrap();
        session.use_media_origin(origin);
        let later = now + Duration::from_millis(250);
        let video = session.wallclock_for(Track::Video, 6000, later);
        assert!(close_to(video, now + Duration::from_micros(66_666)));
        let audio = session.wallclock_for(Track::Audio, 4800, later);
        assert!(close_to(audio, now + Duration::from_millis(100)));
    }

    /// Entrega `count` pacotes de vídeo e de áudio a uma sessão conectada e devolve os
    /// contadores. Com `with_origin`, a origem do tempo de mídia fica 250 ms antes da hora do
    /// arnês, e os ticks dos pacotes (no máximo 133 ms) cabem dentro dela.
    fn stats_after_forwarding(with_origin: bool, count: u8) -> PublishStats {
        let mut link = Link::new(SECOND);
        link.connect();
        if with_origin {
            let origin = Arc::new(OnceLock::new());
            origin.set(link.now - Duration::from_millis(250)).unwrap();
            link.session.use_media_origin(origin);
        }
        for i in 0..count {
            let ticks = 3000 * u64::from(i);
            link.session
                .push_rtp(link.now, Track::Video, &video(i), ticks);
            link.session
                .push_rtp(link.now, Track::Audio, &audio(i), 960 * u64::from(i));
        }
        link.session.stats()
    }

    #[test]
    fn the_session_counts_arrival_stamps_in_its_stats() {
        let stamped = stats_after_forwarding(true, 5);
        assert_eq!(stamped.video_packets, 5);
        assert_eq!(stamped.audio_packets, 5);
        assert_eq!(stamped.arrival_stamped, 0);

        let unstamped = stats_after_forwarding(false, 5);
        assert_eq!(unstamped.video_packets, 5);
        assert_eq!(unstamped.audio_packets, 5);
        assert_eq!(unstamped.arrival_stamped, 10);
    }

    #[test]
    fn offer_has_two_sendonly_media_and_the_local_candidate() {
        crate::ensure_crypto();
        let local: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        let (_session, sdp) = Session::offer(local, SECOND, Instant::now()).unwrap();

        assert!(sdp.contains("m=video"));
        assert!(sdp.contains("m=audio"));
        assert!(sdp.contains("a=fingerprint:sha-256"));
        assert_eq!(sdp.lines().filter(|l| l.trim() == "a=sendonly").count(), 2);
        let candidates: Vec<&str> = sdp
            .lines()
            .filter(|l| l.starts_with("a=candidate"))
            .collect();
        assert!(!candidates.is_empty());
        assert!(candidates
            .iter()
            .all(|l| l.contains("127.0.0.1 5000 typ host")));
    }

    #[test]
    fn fixture_answer_picks_constrained_baseline() {
        let (mut session, offer) = offer();
        assert_eq!(session.accept_answer(&remap_mids(FIXTURE, &offer)), Ok(()));
        assert_eq!(session.video_pt(), Some(108));
        assert_eq!(session.audio_pt(), Some(111));
    }

    #[test]
    fn answer_that_is_not_sdp_is_refused() {
        let (mut session, _) = offer();
        let err = session.accept_answer("isto não é sdp a=ice-pwd:segredo");
        assert_eq!(err, Err(PublishError::AnswerRejected));
        assert!(!err.unwrap_err().to_string().contains("segredo"));
    }

    #[test]
    fn answer_for_another_offer_is_refused() {
        let (mut session, _) = offer();
        assert_eq!(
            session.accept_answer(FIXTURE),
            Err(PublishError::AnswerRejected)
        );
    }

    /// A resposta guardada, para a oferta dada, com a mídia `kind` recusada: porta 0 e o `mid`
    /// fora do `a=group:BUNDLE`. Os formatos da linha ficam, como numa recusa de verdade.
    fn refusing(kind: &str, offer: &str) -> String {
        let answer = remap_mids(FIXTURE, offer);
        let m_line = format!("m={kind} 9 ");
        let mut inside = false;
        let mut refused = None;
        for line in answer.lines() {
            if line.starts_with("m=") {
                inside = line.starts_with(&m_line);
            }
            if let Some(mid) = line.strip_prefix("a=mid:").filter(|_| inside) {
                refused = Some(mid.to_owned());
            }
        }
        let refused = refused.unwrap();
        let mut out = String::new();
        for line in answer.lines() {
            if line.starts_with(&m_line) {
                out.push_str(&line.replacen(" 9 ", " 0 ", 1));
            } else if let Some(mids) = line.strip_prefix("a=group:BUNDLE ") {
                let kept: Vec<&str> = mids.split(' ').filter(|m| *m != refused).collect();
                out.push_str("a=group:BUNDLE ");
                out.push_str(&kept.join(" "));
            } else {
                out.push_str(line);
            }
            out.push_str("\r\n");
        }
        out
    }

    #[test]
    fn an_answer_that_refuses_video_is_no_h264() {
        let (mut session, offer) = offer();
        assert_eq!(
            session.accept_answer(&refusing("video", &offer)),
            Err(PublishError::NoH264)
        );
    }

    #[test]
    fn an_answer_that_refuses_audio_is_no_opus() {
        let (mut session, offer) = offer();
        assert_eq!(
            session.accept_answer(&refusing("audio", &offer)),
            Err(PublishError::NoOpus)
        );
    }

    #[test]
    fn media_reaches_the_peer_with_negotiated_payload_types() {
        let mut link = Link::new(SECOND);
        link.connect();
        let video_pt = link.session.video_pt().unwrap();
        let audio_pt = link.session.audio_pt().unwrap();
        assert_ne!(video_pt, 96);
        assert_ne!(audio_pt, 97);

        for i in 0..80 {
            link.push(Track::Video, &video(i));
            link.push(Track::Audio, &audio(i));
            link.step();
        }
        link.run(100);

        let received = &link.peer.received;
        let videos: Vec<_> = received.iter().filter(|r| r.payload[0] == 0x65).collect();
        let audios: Vec<_> = received.iter().filter(|r| r.payload[0] == 0xfc).collect();
        assert_eq!(videos.len() + audios.len(), received.len());
        assert!(videos.len() >= 50, "vídeo recebido: {}", videos.len());
        assert!(audios.len() >= 50, "som recebido: {}", audios.len());

        for r in &videos {
            let packet = video(r.payload[1]);
            let sent = crate::rtp::parse_rtp(&packet).unwrap();
            assert_eq!(r.pt, video_pt);
            assert_eq!(r.sequence, sent.sequence);
            assert_eq!(r.timestamp, sent.timestamp);
            assert_eq!(r.marker, sent.marker);
        }
        for r in &audios {
            let packet = audio(r.payload[1]);
            let sent = crate::rtp::parse_rtp(&packet).unwrap();
            assert_eq!(r.pt, audio_pt);
            assert_eq!(r.sequence, sent.sequence);
            assert_eq!(r.timestamp, sent.timestamp);
            assert_eq!(r.marker, sent.marker);
        }
        assert!(videos.windows(2).all(|w| w[0].payload[1] < w[1].payload[1]));
        assert!(audios.windows(2).all(|w| w[0].payload[1] < w[1].payload[1]));
        assert!(videos.windows(2).all(|w| w[0].seq_no < w[1].seq_no));
        assert!(videos
            .windows(2)
            .any(|w| w[0].seq_no == 65535 && w[1].seq_no == 65536));
    }

    #[test]
    fn flood_from_the_first_step_still_connects() {
        let mut link = Link::new(SECOND);
        let mut sequence = 0u16;
        while link.count(&PublisherEvent::Connected) == 0 && link.steps < 400 {
            for _ in 0..20 {
                let ts = 3000 * u32::from(sequence);
                link.push(
                    Track::Video,
                    &rtp_packet(96, true, sequence, ts, &[0x65, 0]),
                );
                sequence = sequence.wrapping_add(1);
            }
            link.step();
        }
        assert_eq!(link.count(&PublisherEvent::Connected), 1);
        assert!(link.session.stats().dropped > 0);
    }

    #[test]
    fn garbage_on_the_media_port_is_counted_not_sent() {
        let mut link = Link::new(SECOND);
        link.connect();
        link.run(20);
        let dropped = link.session.stats().dropped;
        let received = link.peer.received.len();

        let sender_report = rtp_packet(72, true, 1, 2, &[0; 20]);
        assert_eq!(sender_report[1], 0xC8);
        let mut version_zero = rtp_packet(96, false, 1, 2, &[0x65, 0]);
        version_zero[0] &= 0x3f;
        link.push(Track::Video, &[0x80, 0x60, 0x00, 0x01]);
        link.push(Track::Video, &sender_report);
        link.push(Track::Audio, &version_zero);
        link.run(50);

        assert_eq!(link.session.stats().dropped, dropped + 3);
        assert_eq!(link.peer.received.len(), received);
        assert_eq!(link.session.stats().video_packets, 0);
        assert_eq!(link.session.stats().audio_packets, 0);
    }

    /// Um pacote de mídia da origem `ssrc`, com `tag` e o contador `i` no payload.
    fn from_source(ssrc: u32, sequence: u16, tag: u8, i: u16) -> Vec<u8> {
        let [hi, lo] = i.to_be_bytes();
        let timestamp = 960 * u32::from(i);
        let mut packet = rtp_packet(96, false, sequence, timestamp, &[0x65, tag, hi, lo]);
        packet[8..12].copy_from_slice(&ssrc.to_be_bytes());
        packet
    }

    /// Quantos pacotes com a marca `tag` o `Peer` recebeu.
    fn tagged(link: &Link, tag: u8) -> usize {
        link.peer
            .received
            .iter()
            .filter(|r| r.payload[1] == tag)
            .count()
    }

    #[test]
    fn a_stray_source_does_not_black_out_the_track() {
        const LEGIT: u32 = 0x1111_1111;
        const STRAY: u32 = 0x2222_2222;
        let mut link = Link::new(SECOND);
        link.connect();
        link.run(10);

        let mut sequence = 1000u16;
        for i in 0..200 {
            link.push(Track::Audio, &from_source(LEGIT, sequence, 1, i));
            sequence = sequence.wrapping_add(1);
            link.step();
        }
        let dropped = link.session.stats().dropped;
        // Um datagrama de outra origem, 20.000 números de sequência à frente.
        let stray = from_source(STRAY, sequence.wrapping_add(20_000), 9, 0);
        link.push(Track::Audio, &stray);
        link.step();
        for i in 0..600 {
            link.push(Track::Audio, &from_source(LEGIT, sequence, 2, i));
            sequence = sequence.wrapping_add(1);
            link.step();
        }
        link.run(50);

        assert_eq!(tagged(&link, 2), 600, "legítimos depois do perdido");
        assert_eq!(tagged(&link, 9), 0);
        assert_eq!(link.session.stats().dropped, dropped + 1);
        assert_eq!(link.failures(), 0);
    }

    #[test]
    fn each_track_locks_its_own_source() {
        const VIDEO: u32 = 0x1111_1111;
        const AUDIO: u32 = 0x2222_2222;
        let mut link = Link::new(SECOND);
        link.connect();

        for i in 0..20 {
            link.push(Track::Video, &from_source(VIDEO, i, 1, i));
            link.push(Track::Audio, &from_source(AUDIO, i, 2, i));
            link.step();
        }
        let dropped = link.session.stats().dropped;
        // A origem de uma trilha não vale na outra.
        link.push(Track::Video, &from_source(AUDIO, 20, 3, 20));
        link.push(Track::Audio, &from_source(VIDEO, 20, 4, 20));
        link.step();
        for i in 21..40 {
            link.push(Track::Video, &from_source(VIDEO, i, 1, i));
            link.push(Track::Audio, &from_source(AUDIO, i, 2, i));
            link.step();
        }
        link.run(50);

        assert_eq!(link.session.stats().dropped, dropped + 2);
        assert_eq!((tagged(&link, 3), tagged(&link, 4)), (0, 0));
        assert_eq!((tagged(&link, 1), tagged(&link, 2)), (39, 39));
    }

    #[test]
    fn a_new_session_locks_onto_what_arrives_first() {
        const OLD: u32 = 0x1111_1111;
        const NEW: u32 = 0x2222_2222;
        let mut first = Link::new(SECOND);
        first.connect();
        for i in 0..20 {
            first.push(Track::Video, &from_source(OLD, i, 1, i));
            first.step();
        }
        first.run(20);
        assert_eq!(tagged(&first, 1), 20);

        // A sessão seguinte (um codificador reiniciado, outra origem) trava na que chegar
        // primeiro a ela, não na da sessão anterior.
        let mut second = Link::new(SECOND);
        second.connect();
        for i in 0..20 {
            second.push(Track::Video, &from_source(NEW, i, 2, i));
            second.step();
        }
        let dropped = second.session.stats().dropped;
        for i in 20..30 {
            second.push(Track::Video, &from_source(OLD, i, 1, i));
            second.step();
        }
        second.run(20);

        assert_eq!(tagged(&second, 2), 20);
        assert_eq!(tagged(&second, 1), 0);
        assert_eq!(second.session.stats().dropped, dropped + 10);
    }

    /// Um pacote de vídeo com `len` bytes no total (cabeçalho de 12 incluído), marcado com
    /// `tag` no segundo byte do payload.
    fn video_of_len(tag: u8, len: usize) -> Vec<u8> {
        let mut payload = vec![0x65; len - 12];
        payload[1] = tag;
        let sequence = 100 + u16::from(tag);
        rtp_packet(96, true, sequence, 3000 * u32::from(tag), &payload)
    }

    #[test]
    fn oversized_packets_are_dropped_and_counted() {
        let mut link = Link::new(SECOND);
        link.connect();
        link.run(5);
        let dropped = link.session.stats().dropped;

        // (marca, tamanho): 1501 e 2042 passam do limite; 1500 é o limite exato.
        let sizes = [
            (0, 200),
            (1, 1501),
            (2, 200),
            (3, 2042),
            (4, 200),
            (5, 1500),
            (6, 200),
        ];
        for (tag, len) in sizes {
            let packet = video_of_len(tag, len);
            assert_eq!(packet.len(), len);
            link.push(Track::Video, &packet);
            link.step();
        }
        link.run(50);

        assert_eq!(link.session.stats().dropped, dropped + 2);
        assert_eq!(link.session.stats().video_packets, 5);
        let mut tags: Vec<u8> = link.peer.received.iter().map(|r| r.payload[1]).collect();
        tags.sort_unstable();
        assert_eq!(tags, [0, 2, 4, 5, 6]);
        let whole = link
            .peer
            .received
            .iter()
            .find(|r| r.payload[1] == 5)
            .unwrap();
        assert_eq!(whole.payload.len(), 1500 - 12);
        assert_eq!(link.failures(), 0);
    }

    #[test]
    fn stats_are_emitted_on_the_interval() {
        let mut link = Link::new(SECOND);
        link.connect();
        let mut pushed = 0u64;
        for step in 0..600u32 {
            // Um pacote a cada 10 ms: 100 × 1000 bytes × 8 por segundo = 800 kbit/s.
            if step.is_multiple_of(2) {
                let sequence = pushed as u16;
                let packet = rtp_packet(96, true, sequence, 1500 * step, &[0x65; 1000]);
                link.push(Track::Video, &packet);
                pushed += 1;
            }
            link.step();
        }

        let stats: Vec<PublishStats> = link
            .events
            .iter()
            .filter_map(|(_, e)| match e {
                PublisherEvent::Stats(s) => Some(*s),
                _ => None,
            })
            .collect();
        assert!(stats.len() >= 2, "estatísticas: {}", stats.len());
        assert!(
            stats.iter().any(|s| (700..=900).contains(&s.kbps)),
            "{stats:?}"
        );
        assert_eq!(link.session.stats().video_packets, pushed);
    }

    fn stats_events(link: &Link) -> Vec<PublishStats> {
        link.events
            .iter()
            .filter_map(|(_, e)| match e {
                PublisherEvent::Stats(s) => Some(*s),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_interval_too_large_for_the_clock_means_no_stats() {
        let mut link = Link::new(Duration::MAX);
        link.connect();
        link.run(400);

        assert!(stats_events(&link).is_empty());
        assert!(link.last_idle.is_some_and(|until| until > link.now));
    }

    #[test]
    fn idle_never_waits_past_the_next_stats() {
        // Um intervalo menor que o passo: a hora de acordar da biblioteca quase sempre fica
        // depois do próximo `Stats`, e só o `Stats` pode trazer o `until` para antes dela.
        let interval = Duration::from_millis(1);
        let mut link = Link::new(interval);
        for _ in 0..400 {
            link.step();
            let due = link.session.stats_since.unwrap() + interval;
            let until = link.last_idle.unwrap();
            assert!(until <= due, "passo {}: Idle além do Stats", link.steps);
        }
        assert_eq!(link.count(&PublisherEvent::Connected), 1);
        // Um por passo, menos o primeiro, que abre o intervalo.
        assert_eq!(stats_events(&link).len(), 399);
    }

    #[test]
    fn stats_polled_off_the_grid_use_the_time_that_really_passed() {
        let mut link = Link::new(SECOND);
        link.connect();
        // Até um `Stats`: o intervalo seguinte começa na hora do passo em que ele saiu.
        let before = stats_events(&link).len();
        let limit = link.steps + 400;
        while stats_events(&link).len() == before && link.steps < limit {
            link.step();
        }
        assert_eq!(stats_events(&link).len(), before + 1);
        let since = link.session.stats_since.unwrap();
        assert_eq!(since, link.now);

        let sent = link.session.stats().video_packets;
        for i in 0..15u16 {
            let packet = rtp_packet(96, true, i, 3000 * u32::from(i), &[0x65; 1000]);
            link.push(Track::Video, &packet);
        }
        assert_eq!(link.session.stats().video_packets, sent + 15);

        // Ninguém chamou `poll` em 1 s: o `Stats` sai no `poll` de 1,5 s, fora da grade.
        let at = since + SECOND + SECOND / 2;
        let mut stats = Vec::new();
        loop {
            match link.session.poll(at) {
                Step::Event(PublisherEvent::Stats(s)) => stats.push(s),
                Step::Idle { .. } => break,
                _ => {}
            }
        }
        // 15 × 1000 bytes × 8 em 1,5 s = 80 kbit/s; contado sobre o intervalo nominal seria 120.
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].kbps, 80);
    }

    #[test]
    fn keyframe_requests_are_counted() {
        let mut link = Link::new(SECOND);
        link.connect();
        let mut i = 0u8;
        while link.peer.received.is_empty() && i < 100 {
            link.push(Track::Video, &video(i));
            link.step();
            i += 1;
        }
        assert!(link.peer.request_keyframe());

        let asked = link.steps;
        while link.session.stats().keyframe_requests == 0 && link.steps - asked < 200 {
            link.step();
        }
        assert!(link.session.stats().keyframe_requests >= 1);
    }

    #[test]
    fn losing_the_peer_reports_disconnected_and_coming_back_reports_connected() {
        let mut link = Link::with_patient_peer(SECOND);
        link.connect();

        link.up = false;
        let cut = link.steps;
        while link.count(&PublisherEvent::Disconnected) == 0 && link.steps - cut < 6000 {
            link.step();
        }
        assert_eq!(link.count(&PublisherEvent::Disconnected), 1);
        assert_eq!(link.count(&PublisherEvent::Connected), 1);

        link.up = true;
        let back = link.steps;
        while link.count(&PublisherEvent::Connected) < 2 && link.steps - back < 1000 {
            link.step();
        }
        assert_eq!(link.count(&PublisherEvent::Connected), 2);
        assert_eq!(link.count(&PublisherEvent::Disconnected), 1);
        assert_eq!(link.failures(), 0);
    }

    #[test]
    fn peer_closing_reports_failed_closed() {
        let mut link = Link::new(SECOND);
        link.connect();
        link.peer.close();
        link.run(50);

        assert_eq!(link.count(&PublisherEvent::Failed(FailReason::Closed)), 1);
        assert_eq!(link.failures(), 1);
        assert!(link.session.is_finished());
        assert!(matches!(link.session.poll(link.now), Step::Idle { until } if until > link.now));
    }

    #[test]
    fn closing_ourselves_is_not_a_failure() {
        let mut link = Link::new(SECOND);
        link.connect();
        link.session.close();
        // O aviso de fechamento ainda não saiu: a sessão não acabou para quem a conduz.
        assert!(!link.session.is_finished());
        link.run(50);

        assert_eq!(link.failures(), 0);
        assert!(link.session.is_finished());
        assert!(link.peer.closed);
        assert!(matches!(link.session.poll(link.now), Step::Idle { until } if until > link.now));
    }

    #[test]
    fn engine_failure_is_reported_once_and_ends_the_session() {
        let mut link = Link::new(SECOND);
        link.connect();
        let before_failure = link.events.len();
        link.session.fail_engine();

        // O `Failed` ainda está na fila: a sessão não acabou para quem a conduz.
        assert!(!link.session.is_finished());
        assert!(matches!(
            link.session.poll(link.now),
            Step::Event(PublisherEvent::Failed(FailReason::Engine))
        ));
        assert!(link.session.is_finished());
        link.run(50);
        // Nada sai depois do `Failed`: nem outro `Failed`, nem `Stats`.
        assert_eq!(link.events.len(), before_failure);
        assert!(matches!(link.session.poll(link.now), Step::Idle { until } if until > link.now));

        let before = link.session.stats();
        link.push(Track::Video, &video(0));
        let after = link.session.stats();
        assert_eq!(after.dropped, before.dropped + 1);
        assert_eq!(
            PublishStats {
                dropped: before.dropped,
                ..after
            },
            before
        );

        link.session.close();
        link.run(10);
        assert_eq!(link.events.len(), before_failure);
        assert!(link.session.is_finished());
    }

    #[test]
    fn engine_failure_after_close_is_not_reported() {
        let mut link = Link::new(SECOND);
        link.connect();
        let before_close = link.events.len();
        link.session.close();
        link.session.fail_engine();
        // A biblioteca parou e a hora de acordar não ficou para trás.
        assert!(!link.session.rtc.is_alive());
        assert!(link.session.wake_at > link.now);

        link.run(10);
        assert_eq!(link.events.len(), before_close);
        assert!(link.session.is_finished());
        assert!(matches!(link.session.poll(link.now), Step::Idle { until } if until > link.now));
    }

    #[test]
    fn engine_failure_after_the_peer_closed_is_not_reported_twice() {
        let mut link = Link::new(SECOND);
        link.connect();
        link.peer.close();
        // Para no passo em que o fechamento do `Peer` chegou: o `Failed(Closed)` está na fila
        // e ainda não saiu por `poll`.
        while !link.session.failed && link.steps < 500 {
            link.step();
        }
        assert!(link.session.failed);
        assert_eq!(link.failures(), 0);

        link.session.fail_engine();
        assert!(!link.session.rtc.is_alive());
        assert!(link.session.wake_at > link.now);

        link.run(10);
        assert_eq!(link.failures(), 1);
        assert_eq!(link.count(&PublisherEvent::Failed(FailReason::Closed)), 1);
        assert!(link.session.is_finished());
        assert!(matches!(link.session.poll(link.now), Step::Idle { until } if until > link.now));
    }

    /// Um passo só da sessão: a hora anda `STEP`, o que ela pede para enviar se perde e nada
    /// chega da rede. Devolve os eventos do passo.
    fn step_alone(session: &mut Session, now: &mut Instant) -> Vec<PublisherEvent> {
        *now += STEP;
        let mut events = Vec::new();
        loop {
            match session.poll(*now) {
                Step::Transmit { .. } => {}
                Step::Event(e) => events.push(e),
                Step::Idle { .. } => return events,
            }
        }
    }

    /// Fecha e dá até 10 passos sem rede: a sessão tem de acabar sem `Failed` e depois ficar
    /// em `Idle` com `until` no futuro. `events` traz o que já saiu antes do `close()`.
    fn close_and_expect_finish(
        label: &str,
        session: &mut Session,
        mut now: Instant,
        mut events: Vec<PublisherEvent>,
    ) {
        session.close();
        let mut steps = 0;
        while !session.is_finished() && steps < 10 {
            events.extend(step_alone(session, &mut now));
            steps += 1;
        }
        assert!(session.is_finished(), "{label}: não acabou em 10 passos");
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, PublisherEvent::Failed(_))),
            "{label}: {events:?}"
        );
        assert!(
            matches!(session.poll(now), Step::Idle { until } if until > now),
            "{label}: Idle sem `until` no futuro"
        );
    }

    #[test]
    fn closing_always_finishes_without_the_network() {
        // (linha, `a=setup` da resposta, ou `None` sem resposta, passos antes do `close()`)
        let (active, passive) = (Some("a=setup:active"), Some("a=setup:passive"));
        let rows = [
            ("1. oferta sem resposta", None, 0),
            ("2. setup:active, fechada na hora", active, 0),
            ("3. setup:passive, fechada na hora", passive, 0),
            ("4. setup:passive, fechada após 20 passos", passive, 20),
        ];
        for (label, setup, before) in rows {
            crate::ensure_crypto();
            let mut now = Instant::now();
            let (mut session, offer) = Session::offer(LOCAL, SECOND, now).unwrap();
            if let Some(setup) = setup {
                let answer = remap_mids(FIXTURE, &offer).replace("a=setup:active", setup);
                assert_eq!(session.accept_answer(&answer), Ok(()), "{label}");
            }
            let mut events = Vec::new();
            for _ in 0..before {
                events.extend(step_alone(&mut session, &mut now));
            }
            close_and_expect_finish(label, &mut session, now, events);
        }

        // 5. Conectada a um `Peer`; a rede para de levar datagramas; só então o `close()`.
        let mut link = Link::new(SECOND);
        link.connect();
        link.up = false;
        link.run(20);
        let events = link.events.iter().map(|(_, e)| e.clone()).collect();
        let label = "5. conectada, rede parada";
        close_and_expect_finish(label, &mut link.session, link.now, events);

        // 6. Como a 5, mas fechada depois que o ICE já deu a ligação por perdida.
        let mut link = Link::new(SECOND);
        link.connect();
        link.up = false;
        let cut = link.steps;
        while link.count(&PublisherEvent::Disconnected) == 0 && link.steps - cut < 6000 {
            link.step();
        }
        assert_eq!(link.count(&PublisherEvent::Disconnected), 1);
        let events = link.events.iter().map(|(_, e)| e.clone()).collect();
        let label = "6. conectada, ICE perdido";
        close_and_expect_finish(label, &mut link.session, link.now, events);
    }

    #[test]
    fn stray_datagrams_from_the_network_are_ignored() {
        let mut link = Link::new(SECOND);
        // Mesmo IP do `Peer`, outra porta; e um IP que a resposta não anunciou. Nenhum dos dois
        // é um endereço que o ICE validou.
        let peer_ip_other_port: SocketAddr = "127.0.0.1:6000".parse().unwrap();
        let stranger: SocketAddr = "192.0.2.1:6000".parse().unwrap();
        let strays = |link: &mut Link| {
            let (now, peer) = (link.now, link.peer.addr());
            link.session.handle_net(now, peer, &[]);
            link.session.handle_net(now, peer, &[0xff; 20]);
            link.session
                .handle_net(now, peer_ip_other_port, &[0x80, 0x60, 0x00]);
            link.session.handle_net(now, stranger, &[0x80, 0x60, 0x00]);
        };

        strays(&mut link);
        link.connect();
        strays(&mut link);
        for i in 0..40 {
            link.push(Track::Video, &video(i));
            link.step();
        }

        assert_eq!(link.failures(), 0);
        assert!(
            link.peer.received.len() >= 20,
            "recebido: {}",
            link.peer.received.len()
        );
    }

    /// Um ClientHello de DTLS bem formado com versão não suportada (1.0), copiado de
    /// `tests/dtls-error-readiness.rs` do `str0m` 0.26.
    fn unsupported_client_hello() -> Vec<u8> {
        let mut body = vec![0xfe, 0xff];
        body.extend_from_slice(&[0; 32]);
        body.extend_from_slice(&[0, 0]);
        body.extend_from_slice(&[0, 2, 0xc0, 0x2b]);
        body.extend_from_slice(&[1, 0]);
        body.extend_from_slice(&[0, 0]);
        let len = body.len() as u8;
        let mut handshake = vec![1, 0, 0, len, 0, 0, 0, 0, 0, 0, 0, len];
        handshake.extend_from_slice(&body);
        let mut packet = vec![22, 0xfe, 0xfd, 0, 0, 0, 0, 0, 0, 0, 0];
        packet.extend_from_slice(&(handshake.len() as u16).to_be_bytes());
        packet.extend_from_slice(&handshake);
        packet
    }

    #[test]
    fn a_forged_hello_from_a_stranger_does_not_stall_the_session() {
        let mut link = Link::new(SECOND);
        let stranger: SocketAddr = "192.0.2.1:5002".parse().unwrap();
        link.session
            .handle_net(link.now, stranger, &unsupported_client_hello());

        link.connect();
        for i in 0..40 {
            link.push(Track::Video, &video(i));
            link.step();
        }
        assert_eq!(link.failures(), 0);
        assert!(
            link.peer.received.len() >= 20,
            "recebido: {}",
            link.peer.received.len()
        );
    }

    #[test]
    fn nothing_from_the_network_is_accepted_before_the_answer() {
        let (mut link, answer) = Link::unanswered(SECOND);
        // O `Peer` já tem a oferta: as verificações dele chegam com as credenciais da sessão.
        link.run(40);
        assert!(
            link.delivered > 0,
            "o Peer não mandou nada: o teste estaria cego"
        );
        assert_eq!(
            link.sent, 0,
            "a sessão respondeu antes de aceitar a resposta"
        );

        link.session.accept_answer(&answer).unwrap();
        link.connect();
    }

    #[test]
    fn a_forged_hello_from_the_servers_ip_on_another_port_does_not_stall_the_session() {
        let mut link = Link::new(SECOND);
        // O IP do `Peer` (o que a resposta anuncia), outra porta.
        let forger: SocketAddr = "127.0.0.1:6000".parse().unwrap();
        assert_eq!(forger.ip(), link.peer.addr().ip());
        assert_ne!(forger, link.peer.addr());
        link.session
            .handle_net(link.now, forger, &unsupported_client_hello());

        link.connect();
        for i in 0..40 {
            link.push(Track::Video, &video(i));
            link.step();
        }
        assert_eq!(link.failures(), 0);
        assert!(
            link.peer.received.len() >= 20,
            "recebido: {}",
            link.peer.received.len()
        );
    }

    #[test]
    fn note_dropped_adds_to_the_counter() {
        let (mut session, _) = offer();
        session.note_dropped(5);
        session.note_dropped(2);
        assert_eq!(session.stats().dropped, 7);
    }

    #[test]
    fn note_missing_adds_to_the_counter() {
        let (mut session, _) = offer();
        session.note_missing(3);
        session.note_missing(4);
        assert_eq!(session.stats().missing, 7);
    }

    #[test]
    fn note_send_failure_adds_only_while_connected() {
        // Só a oferta: nada conta.
        let (mut session, _) = offer();
        session.note_send_failure();
        assert_eq!(session.stats().send_failures, 0);

        // Resposta aceita, ainda sem `Connected`: as verificações do ICE não contam.
        let mut link = Link::with_patient_peer(SECOND);
        link.session.note_send_failure();
        assert_eq!(link.session.stats().send_failures, 0);

        link.connect();
        link.session.note_send_failure();
        assert_eq!(link.session.stats().send_failures, 1);

        // Depois de um `Disconnected`, até o `Connected` da volta, não conta.
        link.up = false;
        let cut = link.steps;
        while link.count(&PublisherEvent::Disconnected) == 0 && link.steps - cut < 6000 {
            link.step();
        }
        assert_eq!(link.count(&PublisherEvent::Disconnected), 1);
        link.session.note_send_failure();
        assert_eq!(link.session.stats().send_failures, 1);

        link.up = true;
        let back = link.steps;
        while link.count(&PublisherEvent::Connected) < 2 && link.steps - back < 1000 {
            link.step();
        }
        assert_eq!(link.count(&PublisherEvent::Connected), 2);
        link.session.note_send_failure();
        assert_eq!(link.session.stats().send_failures, 2);
    }
}
