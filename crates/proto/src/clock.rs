//! Detects the device clock being moved during an exam (to stretch the timer or fake timestamps). The server's clock is
//! the reference: the offset to it is learned at exchange, and every later server time must keep that offset.

pub const MAX_DRIFT_MS: i64 = 10_000;

pub struct ClockWatch {
    offset: i64,
}

impl ClockWatch {
    pub fn new(server_ms: u64, local_ms: u64) -> Self {
        Self { offset: server_ms as i64 - local_ms as i64 }
    }

    /// Drift in ms when it exceeds the allowed amount (positive: the server moved ahead of the device).
    pub fn check(&self, server_ms: u64, local_ms: u64) -> Option<i64> {
        let drift = (server_ms as i64 - local_ms as i64) - self.offset;
        (drift.abs() > MAX_DRIFT_MS).then_some(drift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_clock_is_fine_even_with_a_fixed_offset() {
        let w = ClockWatch::new(1_000_000, 900_000); // device 100 s behind: not an alarm by itself
        assert_eq!(w.check(1_030_000, 930_500), None);
    }

    #[test]
    fn jumping_the_device_clock_is_reported() {
        let w = ClockWatch::new(1_000_000, 1_000_000);
        assert_eq!(w.check(1_030_000, 1_330_000), Some(-300_000));
        assert_eq!(w.check(1_030_000, 1_000_000), Some(30_000));
    }
}
