//! One exam session: exchange → preflight → exam window → monitoring loop. All side effects go through `Api`,
//! `Platform` and `Shell`, so the whole flow is covered by tests with fakes.
use crate::{
    api::{Api, ApiError},
    platform::Platform,
    shell::{Notice, Shell},
};
use unicou_proctor_proto::{
    baseline::effective_blocklist,
    catalog::Catalog,
    clock::ClockWatch,
    config::ProctorConfig,
    events::{BlurTracker, Event, Kind},
    focus::foreground_allowed,
    heartbeat::{Link, LinkMonitor},
    manifest::BuildStatus,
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
pub fn gather_report(p: &dyn Platform, cfg: &ProctorConfig, exe_sha256: &str, build_status: BuildStatus) -> PreflightReport {
    PreflightReport {
        monitors: p.monitor_count(),
        is_vm: p.is_vm(),
        blocked_found: preflight::find_blocked(&p.running_exes(), &blocklist(cfg)),
        agent_version: VERSION.into(),
        remote_session: p.remote_session(),
        debugger: p.debugger_attached(),
        exe_sha256: exe_sha256.into(),
        os: std::env::consts::OS.into(),
        build_status,
    }
}

/// Built-in list plus the teacher's, minus what the teacher allowed.
fn blocklist(cfg: &ProctorConfig) -> Vec<String> {
    effective_blocklist(&cfg.blocked_processes, &cfg.allowed_apps)
}

fn describe(v: &preflight::Violation) -> String {
    use preflight::Violation::*;
    match v {
        MultipleMonitors(n) => format!("偵測到 {n} 個螢幕，請拔除或關閉其他螢幕，只留一個"),
        VirtualMachine => "不可在虛擬機中考試".into(),
        BlockedProcess(n) => format!("請先關閉 {n}"),
        RemoteSession => "不可在遠端桌面連線中考試".into(),
        DebuggerAttached => "偵測到偵錯工具，請關閉後重新開始".into(),
    }
}

fn build_message(s: BuildStatus) -> &'static str {
    match s {
        BuildStatus::Revoked => "這個版本已被停用，請重新下載最新版的 UniCou Proctor",
        BuildStatus::Outdated => "這個版本太舊，請更新 UniCou Proctor",
        BuildStatus::BadSignature => "版本清單驗證失敗，請確認網路環境後重試",
        _ => "這不是官方發行的 UniCou Proctor，請從考試單位提供的位置重新下載",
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
    blocklist: Vec<String>,
    known_overlays: Vec<String>,
    clock: ClockWatch,
    clock_reported: bool,
    remote_reported: bool,
    debugger_reported: bool,
    locked: bool,
    warned: bool,
}

impl<'a> Monitor<'a> {
    pub fn new(api: &'a dyn Api, platform: &'a dyn Platform, shell: &'a dyn Shell, cfg: ProctorConfig, now: u64, server_time: u64) -> Self {
        let blocklist = blocklist(&cfg);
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
            blocklist,
            known_overlays: vec![],
            clock: ClockWatch::new(server_time, now),
            clock_reported: false,
            remote_reported: false,
            debugger_reported: false,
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
        // With a whitelist the window is not forced on top, so a stray program is pulled back instead.
        if !allowed && self.cfg.mode.restricts() && !self.cfg.allowed_apps.is_empty() {
            self.shell.refocus();
        }

        if self.tick_n.is_multiple_of(SCAN_EVERY) {
            let hits = preflight::find_blocked(&self.platform.running_exes(), &self.blocklist);
            let fresh: Vec<String> = hits.iter().filter(|h| !self.known_blocked.contains(h)).cloned().collect();
            for h in fresh {
                self.push(Kind::BlockedProcess, now, Some(h));
            }
            self.known_blocked = hits;
        }
        // Programs drawing always-on-top windows over the exam (AI overlays and the like), reported once each.
        if self.tick_n.is_multiple_of(2) {
            let overlays = self.platform.overlay_windows();
            let fresh: Vec<String> = overlays.iter().filter(|o| !self.known_overlays.contains(o)).cloned().collect();
            for o in fresh {
                self.push(Kind::Overlay, now, Some(o));
            }
            self.known_overlays = overlays;
        }
        let remote = self.platform.remote_session();
        if remote && !self.remote_reported {
            self.push(Kind::Remote, now, None);
        }
        self.remote_reported = remote;
        let debugger = self.platform.debugger_attached();
        if debugger && !self.debugger_reported {
            self.push(Kind::Tamper, now, Some("debugger".into()));
        }
        self.debugger_reported = debugger;
        if self.cfg.mode.restricts() && self.cfg.block_clipboard {
            self.platform.clear_clipboard();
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
                let drift = self.clock.check(r.server_time, now);
                if let Some(d) = drift.filter(|_| !self.clock_reported) {
                    self.push(Kind::Tamper, now, Some(format!("clock_drift_ms={d}")));
                }
                self.clock_reported = drift.is_some();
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
fn preflight_loop(
    api: &dyn Api,
    p: &dyn Platform,
    shell: &dyn Shell,
    cfg: &ProctorConfig,
    exe_sha256: &str,
    build_status: BuildStatus,
    sleep: &dyn Fn(u64),
) -> Result<bool, ApiError> {
    loop {
        let report = gather_report(p, cfg, exe_sha256, build_status);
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

/// What the machine brings to a session besides the OS: its own hash and the lab's allowed-programs catalog.
pub struct Env<'a> {
    pub exe_sha256: &'a str,
    pub build_status: BuildStatus,
    pub catalog: &'a Catalog,
}

/// Whole session. `now` is milliseconds, `sleep` takes milliseconds.
pub fn run(
    api: &dyn Api,
    p: &dyn Platform,
    shell: &dyn Shell,
    token: &str,
    env: &Env,
    now: &dyn Fn() -> u64,
    sleep: &dyn Fn(u64),
) -> Outcome {
    let mut ex: ExchangeResp = match api.exchange(token, &p.machine_name(), VERSION) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("exchange failed: {e:?}");
            return Outcome::Unauthorized;
        }
    };
    // Catalog ids become executable names; from here on `allowed_apps` always means executables.
    let named = std::mem::take(&mut ex.config.allowed_apps);
    ex.config.allowed_apps = env.catalog.allowed_exes(&named);
    let whitelist = !ex.config.allowed_apps.is_empty();
    if ex.config.mode.restricts() && env.build_status.blocks() {
        // The signed release list says this is not an official, current build. Say so and stay until the window closes.
        shell.notice(Notice::Preflight(vec![build_message(env.build_status).into()]));
        while !shell.closed() {
            sleep(TICK_MS);
        }
        return Outcome::Ended;
    }
    match preflight_loop(api, p, shell, &ex.config, env.exe_sha256, env.build_status, sleep) {
        Ok(true) => {}
        Ok(false) => return Outcome::Ended,
        Err(e) => {
            eprintln!("preflight failed: {e:?}");
            return Outcome::Unauthorized;
        }
    }
    shell.notice(Notice::None);
    shell.open(&ex.app_url);
    // Locking down happens only when the exam enforces; `record` mode just observes.
    let restrict = ex.config.mode.restricts();
    if restrict {
        p.set_switch_allowed(whitelist);
        p.lock_keys(true);
        p.harden_os(true);
        shell.allow_other_apps(whitelist);
        shell.protect_capture(ex.config.protect_capture);
        if ex.config.block_clipboard {
            p.clear_clipboard();
        }
    }
    for app in env.catalog.selected(&named).into_iter().filter(|a| a.autostart) {
        if let Some(path) = &app.path
            && !p.launch(path, &app.args)
        {
            eprintln!("could not start {}", app.id);
        }
    }
    let mut mon = Monitor::new(api, p, shell, ex.config, now(), ex.server_time);
    let outcome = loop {
        if shell.closed() {
            break Outcome::Ended;
        }
        if mon.tick(now()).is_err() {
            break Outcome::Unauthorized;
        }
        sleep(TICK_MS);
    };
    // Always release, even if nothing was applied: restoring is idempotent.
    p.lock_keys(false);
    p.harden_os(false);
    shell.protect_capture(false);
    let _ = api.end();
    outcome
}

#[cfg(test)]
mod tests;
