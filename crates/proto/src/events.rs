//! Event model sent to `POST /proctor/events` (spec §3 `monitor_events`).
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Blur,
    Focus,
    MultiMonitor,
    Vm,
    BlockedProcess,
    WindowSwitch,
    Overlay,
    Remote,
    Tamper,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Event {
    /// Client-generated id so the server can drop retried duplicates.
    pub client_id: String,
    pub kind: Kind,
    pub at: u64,
    pub detail: Option<String>,
}

/// D-07: leaving the exam window counts as suspicious only after this long; shorter blurs are not reported.
pub const BLUR_THRESHOLD_MS: u64 = 5_000;

/// Turns focus changes into events. Feed `on_focus(false/true, now_ms)`; `blur` is emitted when focus returns (with the duration) or on `poll` once the threshold passes.
#[derive(Default)]
pub struct BlurTracker {
    blurred_at: Option<u64>,
    reported: bool,
}

impl BlurTracker {
    pub fn on_focus(&mut self, focused: bool, now: u64) -> Option<u64> {
        match (focused, self.blurred_at) {
            (false, None) => {
                self.blurred_at = Some(now);
                self.reported = false;
                None
            }
            (true, Some(t)) => {
                self.blurred_at = None;
                let was_reported = self.reported;
                self.reported = false;
                // Report the final duration for a blur never reported while ongoing.
                (!was_reported && now - t >= BLUR_THRESHOLD_MS).then_some(now - t)
            }
            _ => None,
        }
    }

    /// Call periodically: returns the blur start once the blur has lasted past the threshold, exactly once.
    pub fn poll(&mut self, now: u64) -> Option<u64> {
        match self.blurred_at {
            Some(t) if !self.reported && now - t >= BLUR_THRESHOLD_MS => {
                self.reported = true;
                Some(t)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_blur_is_ignored() {
        let mut t = BlurTracker::default();
        assert_eq!(t.on_focus(false, 1_000), None);
        assert_eq!(t.poll(3_000), None);
        assert_eq!(t.on_focus(true, 4_000), None);
    }

    #[test]
    fn long_blur_reported_once_while_ongoing() {
        let mut t = BlurTracker::default();
        t.on_focus(false, 0);
        assert_eq!(t.poll(5_000), Some(0));
        assert_eq!(t.poll(9_000), None);
        assert_eq!(t.on_focus(true, 10_000), None);
    }

    #[test]
    fn long_blur_reported_on_return_if_not_polled() {
        let mut t = BlurTracker::default();
        t.on_focus(false, 0);
        assert_eq!(t.on_focus(true, 8_000), Some(8_000));
    }
}
