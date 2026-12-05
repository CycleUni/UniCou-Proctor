//! One exam session: exchange → preflight → exam window → monitoring loop. All side effects go through `Api`,
//! `Platform` and `Shell`, so the whole flow is covered by tests with fakes.
use crate::{
    api::{Api, ApiError},
    platform::Platform,
    shell::{Notice, Shell},
};
use unicou_proctor_proto::{
    config::ProctorConfig,
    events::{BlurTracker, Event, Kind},
    focus::foreground_allowed,
    heartbeat::{Link, LinkMonitor},
    preflight::{self, PreflightReport},
    wire::ExchangeResp,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const TICK_MS: u64 = 3_000;
/// Re-scan processes every N ticks (a scan is far heavier than a heartbeat).
const SCAN_EVERY: u64 = 4;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Student finished or closed the window normally.
    Ended,
    /// Launch token or credential refused.
    Unauthorized,
}

/// Facts gathered locally and checked against the server's rules.
pub fn gather_report(p: &dyn Platform, cfg: &ProctorConfig) -> PreflightReport {
    PreflightReport {
        monitors: p.monitor_count(),
        is_vm: p.is_vm(),
        blocked_found: preflight::find_blocked(&p.running_exes(), &cfg.blocked_processes),
        agent_version: VERSION.into(),
    }
}

fn describe(v: &preflight::Violation) -> String {
    use preflight::Violation::*;
    match v {
        MultipleMonitors(n) => format!("偵測到 {n} 個螢幕，請拔除或關閉其他螢幕，只留一個"),
        VirtualMachine => "不可在虛擬機中考試".into(),
        BlockedProcess(n) => format!("請先關閉 {n}"),
    }
}

pub struct Monitor<'a> {
    pub api: &'a dyn Api,
    pub platform: &'a dyn Platform,
    pub shell: &'a dyn Shell,
    cfg: ProctorConfig,
    blur: BlurTracker,
    link: LinkMonitor,
    pending: Vec<Event>,
    seq: u64,
    event_n: u64,
    tick_n: u64,
    off_app: bool,
    multi_reported: bool,
    known_blocked: Vec<String>,
    locked: bool,
    warned: bool,
}

impl<'a> Monitor<'a> {
    pub fn new(api: &'a dyn Api, platform: &'a dyn Platform, shell: &'a dyn Shell, cfg: ProctorConfig, now: u64) -> Self {
        let link = LinkMonitor::new(now, cfg.heartbeat_grace_s);
        Self {
            api,
            platform,
            shell,
            cfg,
            blur: BlurTracker::default(),
            link,
            pending: vec![],
            seq: 0,
            event_n: 0,
            tick_n: 0,
            off_app: false,
            multi_reported: false,
            known_blocked: vec![],
            locked: false,
            warned: false,
        }
    }

    fn push(&mut self, kind: Kind, at: u64, detail: Option<String>) {
        self.event_n += 1;
        // Stable within a run; the server drops repeats of a client_id when a send is retried.
        self.pending.push(Event { client_id: format!("{at}-{}", self.event_n), kind, at, detail });
    }

    /// One monitoring step. Returns `Err(Unauthorized)` when the server no longer accepts this session.
    pub fn tick(&mut self, now: u64) -> Result<(), ApiError> {
        self.tick_n += 1;
        let focused = self.shell.focused();
        let fg = self.platform.foreground_exe();

        if let Some(start) = self.blur.on_focus(focused, now).map(|d| now - d).or_else(|| self.blur.poll(now)) {
            self.push(Kind::Blur, start, None);
        }
        // Another program in front. Reported on each switch away, not on every tick.
        let allowed = foreground_allowed(fg.as_deref(), &self.platform.own_exe(), &self.cfg.allowed_apps);
        let allowed = allowed || !self.platform.can_see_foreground();
        if !allowed && !self.off_app {
            self.push(Kind::WindowSwitch, now, fg.as_deref().map(preflight::exe_name));
        }
        self.off_app = !allowed;

        if self.tick_n.is_multiple_of(SCAN_EVERY) {
            let hits = preflight::find_blocked(&self.platform.running_exes(), &self.cfg.blocked_processes);
            let fresh: Vec<String> = hits.iter().filter(|h| !self.known_blocked.contains(h)).cloned().collect();
            for h in fresh {
                self.push(Kind::BlockedProcess, now, Some(h));
            }
            self.known_blocked = hits;
        }
        let multi = self.cfg.single_monitor && self.platform.monitor_count() > 1;
        if multi && !self.multi_reported {
            self.push(Kind::MultiMonitor, now, None);
        }
        self.multi_reported = multi;

        self.seq += 1;
        let fg_name = fg.as_deref().map(preflight::exe_name);
        match self.api.heartbeat(self.seq, focused, fg_name.as_deref()) {
            Ok(r) => {
                self.link.ok(now);
                if r.locked != self.locked {
                    self.locked = r.locked;
                    self.shell.notice(if r.locked { Notice::Locked } else { Notice::None });
                }
            }
            Err(ApiError::Unauthorized) => return Err(ApiError::Unauthorized),
            Err(ApiError::Locked) => {
                self.locked = true;
                self.shell.notice(Notice::Locked);
            }
            Err(_) => {}
        }
        match self.link.status(now) {
            Link::Healthy if self.warned && !self.locked => {
                self.warned = false;
                self.shell.notice(Notice::None);
            }
            Link::Degraded { .. } | Link::Lost if !self.warned && !self.locked => {
                self.warned = true;
                self.shell.notice(Notice::LinkWarning);
            }
            _ => {}
        }

        if !self.pending.is_empty() {
            match self.api.events(&self.pending) {
                Ok(()) => self.pending.clear(),
                Err(ApiError::Unauthorized) => return Err(ApiError::Unauthorized),
                Err(_) => {} // keep and retry next tick
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn pending_events(&self) -> &[Event] {
        &self.pending
    }
}

/// Runs the environment check until the server accepts it or the window is closed. Returns false if closed first.
fn preflight_loop(api: &dyn Api, p: &dyn Platform, shell: &dyn Shell, cfg: &ProctorConfig, sleep: &dyn Fn(u64)) -> Result<bool, ApiError> {
    loop {
        let report = gather_report(p, cfg);
        let local: Vec<String> = preflight::violations(cfg, &report).iter().map(describe).collect();
        // Always ask the server: it is the authority, and the local list is only for showing what to fix.
        let resp = api.preflight(&report)?;
        if resp.ok && local.is_empty() {
            return Ok(true);
        }
        let lines = if local.is_empty() { resp.violations } else { local };
        shell.notice(Notice::Preflight(lines));
        if shell.closed() {
            return Ok(false);
        }
        sleep(TICK_MS);
        if shell.closed() {
            return Ok(false);
        }
    }
}

/// Whole session. `now` is milliseconds, `sleep` takes milliseconds.
pub fn run(api: &dyn Api, p: &dyn Platform, shell: &dyn Shell, token: &str, now: &dyn Fn() -> u64, sleep: &dyn Fn(u64)) -> Outcome {
    let ex: ExchangeResp = match api.exchange(token, &p.machine_name(), VERSION) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("exchange failed: {e:?}");
            return Outcome::Unauthorized;
        }
    };
    match preflight_loop(api, p, shell, &ex.config, sleep) {
        Ok(true) => {}
        Ok(false) => return Outcome::Ended,
        Err(e) => {
            eprintln!("preflight failed: {e:?}");
            return Outcome::Unauthorized;
        }
    }
    shell.notice(Notice::None);
    shell.open(&ex.app_url);
    p.lock_keys(true);
    let mut mon = Monitor::new(api, p, shell, ex.config, now());
    let outcome = loop {
        if shell.closed() {
            break Outcome::Ended;
        }
        if mon.tick(now()).is_err() {
            break Outcome::Unauthorized;
        }
        sleep(TICK_MS);
    };
    p.lock_keys(false);
    let _ = api.end();
    outcome
}

#[cfg(test)]
mod tests;
