//! Escolha do tipo de payload H.264 a partir do que o servidor respondeu.
//!
//! Regra L4 (RFC 6184, seção 8.1): na ordem da resposta, vale o primeiro com
//! `packetization-mode=1`, `profile_idc` 0x42 (byte alto do `profile-level-id`) e o bit
//! `constraint_set1` (0x40 do byte do meio); sem esse, o primeiro com modo 1 e `profile_idc`
//! 0x42; sem esse, nenhum. Modo ausente vale como modo 0 (RFC 6184, seção 8.1) e é recusado.

/// Um tipo de payload de H.264 que a resposta do servidor deixou, na ordem da resposta.
pub(crate) struct H264Answered {
    pub pt: u8,
    pub profile_level_id: Option<u32>,
    pub packetization_mode: Option<u8>,
}

/// Escolhe o tipo de payload pela regra L4, ou `None` se nenhum serve.
pub(crate) fn pick_h264(answered: &[H264Answered]) -> Option<u8> {
    let baseline = |a: &&H264Answered| {
        a.packetization_mode == Some(1)
            && a.profile_level_id
                .is_some_and(|id| (id >> 16) & 0xff == 0x42)
    };
    let constrained =
        |a: &&H264Answered| a.profile_level_id.is_some_and(|id| (id >> 8) & 0x40 != 0);
    answered
        .iter()
        .filter(baseline)
        .find(constrained)
        .or_else(|| answered.iter().find(baseline))
        .map(|a| a.pt)
}

#[cfg(test)]
mod tests {
    use super::{pick_h264, H264Answered};

    fn a(pt: u8, profile_level_id: Option<u32>, mode: Option<u8>) -> H264Answered {
        H264Answered {
            pt,
            profile_level_id,
            packetization_mode: mode,
        }
    }

    #[test]
    fn prefers_constrained_baseline() {
        let list = [
            a(127, Some(0x42001f), Some(1)),
            a(108, Some(0x42e01f), Some(1)),
        ];
        assert_eq!(pick_h264(&list), Some(108));
    }

    #[test]
    fn falls_back_to_baseline() {
        assert_eq!(pick_h264(&[a(127, Some(0x42001f), Some(1))]), Some(127));
    }

    #[test]
    fn keeps_the_answer_order_among_equals() {
        let list = [
            a(108, Some(0x42e01f), Some(1)),
            a(102, Some(0x42c01f), Some(1)),
        ];
        assert_eq!(pick_h264(&list), Some(108));
    }

    #[test]
    fn refuses_mode_zero() {
        let list = [
            a(125, Some(0x42e01f), Some(0)),
            a(124, Some(0x42e01f), None),
        ];
        assert_eq!(pick_h264(&list), None);
    }

    #[test]
    fn refuses_other_profiles() {
        let list = [
            a(123, Some(0x4d001f), Some(1)),
            a(114, Some(0x64001f), Some(1)),
        ];
        assert_eq!(pick_h264(&list), None);
    }

    #[test]
    fn refuses_a_missing_profile() {
        assert_eq!(pick_h264(&[a(127, None, Some(1))]), None);
    }
}
