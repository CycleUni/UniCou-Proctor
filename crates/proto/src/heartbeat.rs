//! Heartbeat bookkeeping on the agent side. The server alone decides locking (spec §4.5); the agent only needs to
//! know when sends fail so the window can warn the student before the server's grace period runs out.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Healthy,
    /// Sends are failing but the server's grace period has not yet passed.
    Degraded {
        silent_ms: u64,
    },
    /// Likely already locked server-side; stop treating this as recoverable by retrying silently.
    Lost,
}

pub struct LinkMonitor {
    last_ok: u64,
    grace_ms: u64,
}

impl LinkMonitor {
    pub fn new(now: u64, grace_s: u32) -> Self {
        Self { last_ok: now, grace_ms: u64::from(grace_s) * 1000 }
    }

    pub fn ok(&mut self, now: u64) {
        self.last_ok = now;
    }

    pub fn status(&self, now: u64) -> Link {
        let silent = now.saturating_sub(self.last_ok);
        if silent < 6_000 {
            Link::Healthy
        } else if silent < self.grace_ms {
            Link::Degraded { silent_ms: silent }
        } else {
            Link::Lost
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degrades_then_loses() {
        let mut m = LinkMonitor::new(0, 15);
        assert_eq!(m.status(3_000), Link::Healthy);
        assert_eq!(m.status(9_000), Link::Degraded { silent_ms: 9_000 });
        assert_eq!(m.status(15_000), Link::Lost);
        m.ok(16_000);
        assert_eq!(m.status(17_000), Link::Healthy);
    }
}
