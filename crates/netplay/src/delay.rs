//! Atraso de input automático a partir do RTT medido.

/// Atraso de input, em frames, a partir do RTT (`rtt_us`, em µs) e do período
/// de um frame (`frame_us`, em µs): `clamp(round((rtt / 2) / frame), 0, 3)`.
/// Período 0 dá 0.
pub fn input_delay_for(rtt_us: u32, frame_us: u32) -> u8 {
    if frame_us == 0 {
        return 0;
    }
    // Arredonda meio para cima em aritmética inteira; u64 evita overflow na soma.
    let one_way = u64::from(rtt_us / 2);
    let frames = (one_way + u64::from(frame_us / 2)) / u64::from(frame_us);
    frames.min(3) as u8
}

/// Quando o RTT médio (em µs) muda mais que um período de frame (em µs), o
/// atraso automático é reavaliado.
pub fn should_reevaluate(rtt_us_then: u32, rtt_us_now: u32, frame_us: u32) -> bool {
    rtt_us_then.abs_diff(rtt_us_now) > frame_us
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_is_zero_on_lan() {
        assert_eq!(input_delay_for(2_000, 16_667), 0);
    }

    #[test]
    fn delay_is_one_frame_at_33ms() {
        assert_eq!(input_delay_for(33_000, 16_667), 1);
    }

    #[test]
    fn delay_caps_at_three() {
        assert_eq!(input_delay_for(200_000, 16_667), 3);
    }

    #[test]
    fn delay_rounds_half_up() {
        assert_eq!(input_delay_for(48_000, 16_000), 2);
        assert_eq!(input_delay_for(47_998, 16_000), 1);
    }

    #[test]
    fn reevaluates_only_past_one_frame() {
        assert!(!should_reevaluate(40_000, 50_000, 16_667));
        assert!(should_reevaluate(40_000, 60_000, 16_667));
        assert!(!should_reevaluate(50_000, 40_000, 16_667));
        assert!(should_reevaluate(60_000, 40_000, 16_667));
    }
}
