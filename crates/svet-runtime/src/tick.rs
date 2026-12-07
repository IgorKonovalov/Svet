//! A fixed-step tick: frame time in, whole ticks at a set rate out, so a game's simulation
//! (its server's tick, its movers) runs at its own rate whatever the frame rate.

/// An accumulator of frame time that yields whole ticks of `1_000_000 / rate_hz`
/// microseconds (the period, rounded down), the remainder carried to the next frame. A frame
/// yields at most `max_ticks`; time past that is dropped, whole periods only, so a long stall
/// does not make the next frames spiral.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedStep {
    period_us: u64,
    carry_us: u64,
    max_ticks: u32,
    dropped: u64,
}

impl FixedStep {
    /// Ticks at `rate_hz` (at least 1), at most `max_ticks` (at least 1) a frame.
    pub fn new(rate_hz: u32, max_ticks: u32) -> Self {
        Self {
            period_us: 1_000_000 / u64::from(rate_hz.max(1)),
            carry_us: 0,
            max_ticks: max_ticks.max(1),
            dropped: 0,
        }
    }

    /// The tick's period in microseconds.
    pub fn period_us(&self) -> u64 {
        self.period_us
    }

    /// The time carried to the next frame, under one period, in microseconds.
    pub fn carry_us(&self) -> u64 {
        self.carry_us
    }

    /// The ticks dropped by the cap so far.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Adds a frame of `frame_us` microseconds; returns the whole ticks it completes, at most
    /// the cap.
    pub fn advance(&mut self, frame_us: u64) -> u32 {
        let total = self.carry_us + frame_us;
        let ticks = total / self.period_us;
        self.carry_us = total % self.period_us;
        let max = u64::from(self.max_ticks);
        if ticks > max {
            self.dropped += ticks - max;
        }
        ticks.min(max) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 100 frames of 16 600 us at 60 Hz (a period of 16 666 us): 99 ticks, and the remainder,
    /// 1 660 000 - 99 x 16 666 = 10 066 us, carried exactly.
    #[test]
    fn a_pinned_sequence_carries_its_remainder_exactly() {
        let mut s = FixedStep::new(60, 4);
        assert_eq!(s.period_us(), 16_666);
        let ticks: u32 = (0..100).map(|_| s.advance(16_600)).sum();
        assert_eq!(ticks, 99);
        assert_eq!(s.carry_us(), 10_066);
        assert_eq!(s.dropped(), 0);
    }

    /// At 60 Hz: frames of 7 ms yield 0 or 1 tick, frames of 16 ms 0 or 1 (1 but for one frame
    /// in about 25, which the carry pays back), frames of 40 ms 2 or 3; over each run the ticks
    /// are the time over the period, rounded down.
    #[test]
    fn frames_short_and_long_yield_the_ticks_their_time_holds() {
        for (frame_us, allowed) in [(7_000, [0, 1]), (16_000, [0, 1]), (40_000, [2, 3])] {
            let mut s = FixedStep::new(60, 4);
            let mut sum = 0u64;
            for _ in 0..600 {
                let t = s.advance(frame_us);
                assert!(allowed.contains(&t), "{t} ticks from a {frame_us} us frame");
                sum += u64::from(t);
            }
            assert_eq!(sum, 600 * frame_us / 16_666, "{frame_us} us frames");
        }
    }

    /// A stall of a second at a cap of 4 yields 4 ticks and drops the other 56 whole periods,
    /// keeping the remainder.
    #[test]
    fn a_stall_is_capped_and_its_excess_dropped() {
        let mut s = FixedStep::new(60, 4);
        assert_eq!(s.advance(1_000_000), 4);
        assert_eq!(s.dropped(), 56);
        assert_eq!(s.carry_us(), 1_000_000 - 60 * 16_666);
        assert_eq!(s.advance(16_666), 1);
    }
}
