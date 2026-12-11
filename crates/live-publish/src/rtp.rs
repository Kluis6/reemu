//! Leitura do cabeçalho RTP e contador de sequência de 64 bits.
//!
//! O cabeçalho fixo segue a RFC 3550, seção 5.1; a extensão de cabeçalho, a seção 5.3.1. O
//! tipo de payload de 64 a 95 é reservado ao RTCP quando RTP e RTCP dividem a porta
//! (RFC 5761, seção 4), então não é mídia.

/// O maior pacote RTP local, em bytes com o cabeçalho, que a crate aceita do codificador.
///
/// O `str0m` 0.26 monta cada datagrama num buffer de 2000 bytes (`DATAGRAM_MAX_PACKET_SIZE`,
/// `src/io/mod.rs`) e entra em pânico com um payload de 1973 bytes ou mais
/// (`src/streams/send.rs`). 1500 fica acima de tudo o que o alimentador manda (pacotes de 1200)
/// e bem abaixo desse ponto; o que passar disso é descartado e contado em `dropped`.
pub(crate) const MAX_RTP_PACKET: usize = 1500;

/// O que importa de um pacote RTP de mídia, emprestando o payload do pacote original.
pub(crate) struct RtpView<'a> {
    pub marker: bool,
    pub sequence: u16,
    pub timestamp: u32,
    /// A origem do pacote (o SSRC do cabeçalho).
    pub ssrc: u32,
    pub payload: &'a [u8],
}

/// `None` para o que não é um pacote RTP de mídia utilizável.
pub(crate) fn parse_rtp(packet: &[u8]) -> Option<RtpView<'_>> {
    const FIXED: usize = 12;
    if packet.len() < FIXED {
        return None;
    }
    let b0 = packet[0];
    let b1 = packet[1];
    if b0 >> 6 != 2 {
        return None;
    }
    if (64..=95).contains(&(b1 & 0x7f)) {
        return None;
    }
    let mut start = FIXED + 4 * usize::from(b0 & 0x0f);
    if b0 & 0x10 != 0 {
        let words = packet.get(start + 2..start + 4)?;
        let words = usize::from(u16::from_be_bytes([words[0], words[1]]));
        start += 4 + 4 * words;
    }
    let mut end = packet.len();
    if b0 & 0x20 != 0 {
        let pad = usize::from(*packet.last()?);
        if pad == 0 {
            return None;
        }
        end = end.checked_sub(pad)?;
    }
    if start >= end {
        return None;
    }
    Some(RtpView {
        marker: b1 & 0x80 != 0,
        sequence: u16::from_be_bytes([packet[2], packet[3]]),
        timestamp: u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]),
        ssrc: u32::from_be_bytes([packet[8], packet[9], packet[10], packet[11]]),
        payload: &packet[start..end],
    })
}

/// Transforma o número de sequência de 16 bits em um contador que não dá a volta.
#[derive(Default)]
pub(crate) struct SeqExtender(Option<u64>);

impl SeqExtender {
    /// O número de 16 bits como um contador que não dá a volta.
    pub(crate) fn extend(&mut self, sequence: u16) -> u64 {
        let value = match self.0 {
            None => u64::from(sequence),
            Some(prev) => {
                let mut candidate = (prev & !0xffff) | u64::from(sequence);
                if candidate + 0x8000 < prev {
                    candidate += 0x1_0000;
                } else if candidate > prev + 0x8000 && candidate >= 0x1_0000 {
                    candidate -= 0x1_0000;
                }
                candidate
            }
        };
        if self.0.is_none_or(|prev| value > prev) {
            self.0 = Some(value);
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(b0: u8, b1: u8, seq: u16, ts: u32, rest: &[u8]) -> Vec<u8> {
        let mut p = vec![b0, b1];
        p.extend_from_slice(&seq.to_be_bytes());
        p.extend_from_slice(&ts.to_be_bytes());
        p.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        p.extend_from_slice(rest);
        p
    }

    #[test]
    fn reads_a_plain_packet() {
        let p = packet(0x80, 0xE0, 0x1234, 1000, &[0xAA, 0xBB]);
        let v = parse_rtp(&p).unwrap();
        assert!(v.marker);
        assert_eq!(v.sequence, 0x1234);
        assert_eq!(v.timestamp, 1000);
        assert_eq!(v.ssrc, 0xDEAD_BEEF);
        assert_eq!(v.payload, &[0xAA, 0xBB]);
    }

    #[test]
    fn skips_csrcs() {
        let mut rest = vec![0u8; 8];
        rest.extend_from_slice(&[1, 2, 3]);
        let p = packet(0x82, 0x60, 1, 2, &rest);
        assert_eq!(parse_rtp(&p).unwrap().payload, &[1, 2, 3]);
    }

    #[test]
    fn skips_the_header_extension() {
        let p = packet(
            0x90,
            0x60,
            1,
            2,
            &[0xBE, 0xDE, 0x00, 0x01, 9, 9, 9, 9, 7, 8],
        );
        assert_eq!(parse_rtp(&p).unwrap().payload, &[7, 8]);
    }

    #[test]
    fn strips_padding() {
        let p = packet(0xA0, 0x60, 1, 2, &[5, 6, 0, 0, 3]);
        assert_eq!(parse_rtp(&p).unwrap().payload, &[5, 6]);
    }

    #[test]
    fn refuses_what_is_not_media() {
        assert!(parse_rtp(&[0x80; 11]).is_none());
        assert!(parse_rtp(&packet(0x40, 0x60, 1, 2, &[1])).is_none());
        assert!(parse_rtp(&packet(0x90, 0x60, 1, 2, &[0xBE, 0xDE, 0x00, 0x09, 1, 2])).is_none());
        assert!(parse_rtp(&packet(0xA0, 0x60, 1, 2, &[5, 6, 0])).is_none());
        assert!(parse_rtp(&packet(0xA0, 0x60, 1, 2, &[5, 6, 9])).is_none());
        assert!(parse_rtp(&packet(0x80, 0x60, 1, 2, &[])).is_none());
        assert!(parse_rtp(&packet(0x80, 0xC8, 1, 2, &[1, 2])).is_none());
        assert!(parse_rtp(&packet(0x80, 0x48, 1, 2, &[1, 2])).is_none());
    }

    fn extended(input: &[u16]) -> Vec<u64> {
        let mut e = SeqExtender::default();
        input.iter().map(|&s| e.extend(s)).collect()
    }

    #[test]
    fn wraps_forward() {
        assert_eq!(
            extended(&[65534, 65535, 0, 1]),
            [65534, 65535, 65536, 65537]
        );
    }

    #[test]
    fn keeps_reordered_packets_in_place() {
        assert_eq!(extended(&[10, 12, 11, 13]), [10, 12, 11, 13]);
    }

    #[test]
    fn reorders_across_the_wrap() {
        assert_eq!(extended(&[65535, 1, 0, 2]), [65535, 65537, 65536, 65538]);
    }

    #[test]
    fn jumps_forward_without_wrapping() {
        assert_eq!(extended(&[100, 40000]), [100, 40000]);
    }
}
