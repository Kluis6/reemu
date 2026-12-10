//! O tempo de mídia de cada trilha e a hora de relógio que o publicador carimba nos pacotes.
//!
//! O FFmpeg entrega os pacotes em grupos, então a hora em que um pacote chega ao publicador
//! anda à frente e atrás do tempo que ele de fato representa. Os relatórios de remetente que a
//! biblioteca monta partem do par (último timestamp RTP, última hora de relógio): com a hora da
//! chegada, o par erra por até um grupo em cada trilha, e a distância entre imagem e som que o
//! espectador vê oscila. Aqui cada pacote é carimbado pelo tempo de mídia: a hora de relógio é
//! a origem (um instante só, comum às duas trilhas) mais os ticks da trilha divididos pela taxa
//! do relógio dela, nunca depois de agora.

use std::time::{Duration, Instant};

/// A taxa do relógio RTP do vídeo H.264.
pub(crate) const VIDEO_CLOCK_RATE: u32 = 90_000;
/// A taxa do relógio RTP do áudio Opus.
pub(crate) const AUDIO_CLOCK_RATE: u32 = 48_000;

/// Conta os ticks do timestamp RTP de uma trilha desde o primeiro pacote dela.
///
/// O timestamp tem 32 bits e dá a volta; a diferença para o pacote anterior é lida com sinal de
/// 32 bits, o que atravessa a volta do contador e não salta com um pacote fora de ordem (ele
/// recua a contagem, e o seguinte a leva de volta). A contagem guardada tem sinal e pode ficar
/// negativa (um pacote mais velho que o primeiro); só o valor devolvido nunca é negativo.
#[derive(Default)]
pub(crate) struct TrackClock {
    /// O timestamp do último pacote, ausente antes do primeiro.
    last: Option<u32>,
    ticks: i64,
}

impl TrackClock {
    /// Registra o timestamp `rtp_ts` do próximo pacote e devolve os ticks desde o primeiro.
    pub(crate) fn extend(&mut self, rtp_ts: u32) -> u64 {
        if let Some(last) = self.last {
            let delta = i64::from(rtp_ts.wrapping_sub(last) as i32);
            self.ticks = self.ticks.saturating_add(delta);
        }
        self.last = Some(rtp_ts);
        self.ticks.max(0) as u64
    }
}

/// A hora de relógio de um pacote com `ticks` ticks de mídia numa trilha de taxa `rate`: a
/// origem do tempo de mídia mais o tempo de mídia, e nunca depois de `now`. Sem origem, a hora
/// da chegada.
#[cfg(test)]
pub(crate) fn media_wallclock(
    origin: Option<Instant>,
    ticks: u64,
    rate: u32,
    now: Instant,
) -> Instant {
    media_stamp(origin, ticks, rate, now).0
}

/// Como `media_wallclock`, e diz se o resultado foi a hora da chegada (sem origem, ou o teto de
/// `now` aplicado) em vez do tempo de mídia.
pub(crate) fn media_stamp(
    origin: Option<Instant>,
    ticks: u64,
    rate: u32,
    now: Instant,
) -> (Instant, bool) {
    let Some(origin) = origin else {
        return (now, true);
    };
    let nanos = u128::from(ticks) * 1_000_000_000 / u128::from(rate.max(1));
    let elapsed = Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX));
    match origin.checked_add(elapsed) {
        Some(at) if at <= now => (at, false),
        _ => (now, true),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{media_stamp, media_wallclock, TrackClock, AUDIO_CLOCK_RATE, VIDEO_CLOCK_RATE};

    fn close_to(actual: Instant, expected: Instant) -> bool {
        let gap = if actual > expected {
            actual - expected
        } else {
            expected - actual
        };
        gap <= Duration::from_micros(1)
    }

    #[test]
    fn extend_counts_from_the_first_packet() {
        let mut clock = TrackClock::default();
        assert_eq!(clock.extend(1000), 0);
        assert_eq!(clock.extend(4000), 3000);
    }

    #[test]
    fn extend_survives_the_32_bit_wrap() {
        let mut clock = TrackClock::default();
        assert_eq!(clock.extend(0xFFFF_F000), 0);
        assert_eq!(clock.extend(0x0000_0800), 0x1800);
    }

    #[test]
    fn an_older_packet_does_not_jump_forward() {
        let mut clock = TrackClock::default();
        assert_eq!(clock.extend(1000), 0);
        assert_eq!(clock.extend(10_000), 9000);
        assert_eq!(clock.extend(7000), 6000);
    }

    #[test]
    fn wallclock_follows_media_time_not_arrival() {
        let origin = Instant::now();
        let now = origin + Duration::from_millis(500);
        let video = media_wallclock(Some(origin), 3000, VIDEO_CLOCK_RATE, now);
        assert!(close_to(video, origin + Duration::from_micros(33_333)));
        let audio = media_wallclock(Some(origin), 960, AUDIO_CLOCK_RATE, now);
        assert!(close_to(audio, origin + Duration::from_millis(20)));
    }

    #[test]
    fn a_packet_older_than_the_first_does_not_shift_the_count() {
        let mut clock = TrackClock::default();
        assert_eq!(clock.extend(1000), 0);
        assert_eq!(clock.extend(500), 0);
        assert_eq!(clock.extend(4000), 3000);
    }

    #[test]
    fn a_stamp_within_media_time_is_not_counted() {
        let origin = Instant::now();
        let now = origin + Duration::from_millis(250);
        let (at, arrival) = media_stamp(Some(origin), 6000, VIDEO_CLOCK_RATE, now);
        assert!(!arrival);
        assert!(close_to(at, origin + Duration::from_micros(66_666)));
    }

    #[test]
    fn a_stamp_without_an_origin_is_counted() {
        let now = Instant::now();
        assert_eq!(media_stamp(None, 6000, VIDEO_CLOCK_RATE, now), (now, true));
    }

    #[test]
    fn a_stamp_clamped_to_now_is_counted() {
        let origin = Instant::now();
        let now = origin + Duration::from_millis(400);
        assert_eq!(
            media_stamp(Some(origin), 90_000, VIDEO_CLOCK_RATE, now),
            (now, true)
        );
    }

    #[test]
    fn wallclock_never_passes_now() {
        let origin = Instant::now();
        let now = origin + Duration::from_millis(400);
        assert_eq!(
            media_wallclock(Some(origin), 90_000, VIDEO_CLOCK_RATE, now),
            now
        );
    }

    #[test]
    fn without_an_origin_the_arrival_time_is_used() {
        let now = Instant::now();
        assert_eq!(media_wallclock(None, 90_000, VIDEO_CLOCK_RATE, now), now);
    }
}
