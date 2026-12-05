use super::*;
use crate::api::{Api, ApiError};
use std::cell::{Cell, RefCell};
use unicou_proctor_proto::{
    catalog::Catalog,
    config::Mode,
    events::Event,
    manifest::BuildStatus,
    wire::{ExchangeResp, HeartbeatResp, PreflightReq, PreflightResp},
};

struct FakePlatform {
    monitors: Cell<u32>,
    exes: RefCell<Vec<String>>,
    fg: RefCell<Option<String>>,
    keys: Cell<bool>,
    hardened: Cell<bool>,
    ever_locked: Cell<bool>,
    remote: Cell<bool>,
    debugger: Cell<bool>,
    clipboard_clears: Cell<u32>,
    overlays: RefCell<Vec<String>>,
    switch_allowed: Cell<bool>,
    launched: RefCell<Vec<String>>,
}
impl FakePlatform {
    fn new() -> Self {
        Self {
            monitors: Cell::new(1),
            exes: RefCell::new(vec![]),
            fg: RefCell::new(Some("unicou-proctor.exe".into())),
            keys: Cell::new(false),
            hardened: Cell::new(false),
            ever_locked: Cell::new(false),
            remote: Cell::new(false),
            debugger: Cell::new(false),
            clipboard_clears: Cell::new(0),
            overlays: Default::default(),
            switch_allowed: Cell::new(false),
            launched: Default::default(),
        }
    }
}
impl Platform for FakePlatform {
    fn machine_name(&self) -> String {
        "PC-07".into()
    }
    fn monitor_count(&self) -> u32 {
        self.monitors.get()
    }
    fn is_vm(&self) -> bool {
        false
    }
    fn running_exes(&self) -> Vec<String> {
        self.exes.borrow().clone()
    }
    fn foreground_exe(&self) -> Option<String> {
        self.fg.borrow().clone()
    }
    fn own_exe(&self) -> String {
        "unicou-proctor.exe".into()
    }
    fn lock_keys(&self, on: bool) {
        self.keys.set(on);
        if on {
            self.ever_locked.set(true);
        }
    }
    fn set_switch_allowed(&self, a: bool) {
        self.switch_allowed.set(a)
    }
    fn launch(&self, path: &str, _: &[String]) -> bool {
        self.launched.borrow_mut().push(path.into());
        true
    }
    fn remote_session(&self) -> bool {
        self.remote.get()
    }
    fn debugger_attached(&self) -> bool {
        self.debugger.get()
    }
    fn clear_clipboard(&self) {
        self.clipboard_clears.set(self.clipboard_clears.get() + 1)
    }
    fn harden_os(&self, on: bool) {
        self.hardened.set(on)
    }
    fn overlay_windows(&self) -> Vec<String> {
        self.overlays.borrow().clone()
    }
}

struct FakeShell {
    focused: Cell<bool>,
    closed: Cell<bool>,
    notices: RefCell<Vec<Notice>>,
    opened: RefCell<Option<String>>,
    protected: Cell<bool>,
    ever_protected: Cell<bool>,
    others: Cell<bool>,
    refocused: Cell<u32>,
}
impl FakeShell {
    fn new() -> Self {
        Self {
            focused: Cell::new(true),
            closed: Cell::new(false),
            notices: Default::default(),
            opened: Default::default(),
            protected: Cell::new(false),
            ever_protected: Cell::new(false),
            others: Cell::new(false),
            refocused: Cell::new(0),
        }
    }
}
impl Shell for FakeShell {
    fn open(&self, url: &str) {
        *self.opened.borrow_mut() = Some(url.into())
    }
    fn focused(&self) -> bool {
        self.focused.get()
    }
    fn notice(&self, n: Notice) {
        self.notices.borrow_mut().push(n)
    }
    fn closed(&self) -> bool {
        self.closed.get()
    }
    fn allow_other_apps(&self, on: bool) {
        self.others.set(on)
    }
    fn refocus(&self) {
        self.refocused.set(self.refocused.get() + 1)
    }
    fn protect_capture(&self, on: bool) {
        self.protected.set(on);
        if on {
            self.ever_protected.set(true);
        }
    }
}
impl FakeShell {
    fn close(&self) {
        self.closed.set(true)
    }
}

#[derive(Default)]
struct FakeApi {
    locked: Cell<bool>,
    offline: Cell<bool>,
    preflight_ok: Cell<bool>,
    sent: RefCell<Vec<Event>>,
    ended: Cell<bool>,
    server_time: Cell<u64>,
}
impl Api for FakeApi {
    fn exchange(&self, token: &str, _: &str, _: &str) -> Result<ExchangeResp, ApiError> {
        if token != "good" {
            return Err(ApiError::Unauthorized);
        }
        Ok(ExchangeResp {
            session_id: "s".into(),
            credential: "c".into(),
            activity_id: "a".into(),
            config: cfg(),
            app_url: "https://x.edu/exam".into(),
            server_time: 0,
        })
    }
    fn preflight(&self, _: &PreflightReq) -> Result<PreflightResp, ApiError> {
        Ok(PreflightResp { ok: self.preflight_ok.get(), violations: vec![] })
    }
    fn heartbeat(&self, _: u64, _: bool, _: Option<&str>) -> Result<HeartbeatResp, ApiError> {
        if self.offline.get() {
            return Err(ApiError::Network("down".into()));
        }
        Ok(HeartbeatResp { state: "active".into(), locked: self.locked.get(), server_time: self.server_time.get() })
    }
    fn events(&self, e: &[Event]) -> Result<(), ApiError> {
        if self.offline.get() {
            return Err(ApiError::Network("down".into()));
        }
        self.sent.borrow_mut().extend_from_slice(e);
        Ok(())
    }
    fn end(&self) -> Result<(), ApiError> {
        self.ended.set(true);
        Ok(())
    }
}

fn cfg() -> ProctorConfig {
    ProctorConfig {
        mode: Mode::Enforce,
        single_monitor: true,
        block_vm: true,
        blocked_processes: vec!["line.exe".into()],
        allowed_apps: vec!["code.exe".into()],
        block_clipboard: true,
        protect_capture: true,
        heartbeat_grace_s: 15,
    }
}
/// Ticks with the fake server's clock in step with the device clock (the normal case).
fn tk(m: &mut Monitor, api: &FakeApi, t: u64) {
    api.server_time.set(t);
    m.tick(t).unwrap();
}
fn env() -> Env<'static> {
    static EMPTY: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();
    Env { exe_sha256: "h", build_status: BuildStatus::Verified, catalog: EMPTY.get_or_init(Catalog::default) }
}
fn kinds(api: &FakeApi) -> Vec<Kind> {
    api.sent.borrow().iter().map(|e| e.kind).collect()
}

#[test]
fn bad_token_is_unauthorized() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    assert_eq!(run(&api, &p, &sh, "bad", &env(), &|| 0, &|_| {}), Outcome::Unauthorized);
    assert!(sh.opened.borrow().is_none());
}

#[test]
fn window_opens_only_after_preflight_passes() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let tries = Cell::new(0);
    // Server rejects twice, then accepts; the student "fixes" things during the sleeps.
    let sleep = |_| {
        tries.set(tries.get() + 1);
        if tries.get() == 2 {
            api.preflight_ok.set(true);
        }
    };
    let ticks = Cell::new(0);
    let now = || {
        ticks.set(ticks.get() + 1);
        ticks.get() * 1000
    };
    // Close the window as soon as it opens so `run` ends.
    let closer = |_| {
        if sh.opened.borrow().is_some() {
            sh.close();
        }
        sleep(0)
    };
    assert_eq!(run(&api, &p, &sh, "good", &env(), &now, &closer), Outcome::Ended);
    assert_eq!(sh.opened.borrow().as_deref(), Some("https://x.edu/exam"));
    assert!(matches!(sh.notices.borrow()[0], Notice::Preflight(_)));
    assert!(!p.keys.get(), "keys released at the end");
    assert!(api.ended.get());
}

#[test]
fn preflight_lists_what_to_fix() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    p.monitors.set(2);
    p.exes.borrow_mut().push("C:\\Apps\\LINE.exe".into());
    sh.close();
    let _ = run(&api, &p, &sh, "good", &env(), &|| 0, &|_| {});
    match &sh.notices.borrow()[0] {
        Notice::Preflight(lines) => assert_eq!(lines.len(), 2),
        n => panic!("{n:?}"),
    }
}

#[test]
fn reports_window_switch_once_per_departure() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0, 0);
    *p.fg.borrow_mut() = Some("C:\\Program Files\\Google\\chrome.exe".into());
    tk(&mut m, &api, 3_000);
    tk(&mut m, &api, 6_000);
    *p.fg.borrow_mut() = Some("Code.exe".into()); // allowed
    tk(&mut m, &api, 9_000);
    assert_eq!(kinds(&api), vec![Kind::WindowSwitch]);
    assert_eq!(api.sent.borrow()[0].detail.as_deref(), Some("chrome.exe"));
}

#[test]
fn long_blur_and_new_blocked_process_are_reported_once() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0, 0);
    sh.focused.set(false);
    for t in 1..=4 {
        tk(&mut m, &api, t * 3_000);
    }
    p.exes.borrow_mut().push("LINE.EXE".into());
    sh.focused.set(true);
    for t in 5..=12 {
        tk(&mut m, &api, t * 3_000);
    }
    let k = kinds(&api);
    assert_eq!(k.iter().filter(|k| **k == Kind::Blur).count(), 1);
    assert_eq!(k.iter().filter(|k| **k == Kind::BlockedProcess).count(), 1);
}

#[test]
fn lock_shows_notice_and_unlock_clears_it() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0, 0);
    api.locked.set(true);
    tk(&mut m, &api, 3_000);
    api.locked.set(false);
    tk(&mut m, &api, 6_000);
    assert_eq!(*sh.notices.borrow(), vec![Notice::Locked, Notice::None]);
}

#[test]
fn offline_warns_and_keeps_events_for_retry() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0, 0);
    api.offline.set(true);
    *p.fg.borrow_mut() = Some("chrome.exe".into());
    tk(&mut m, &api, 3_000);
    tk(&mut m, &api, 9_000);
    assert!(sh.notices.borrow().contains(&Notice::LinkWarning));
    assert_eq!(m.pending_events().len(), 1);
    api.offline.set(false);
    tk(&mut m, &api, 12_000);
    assert!(m.pending_events().is_empty());
    assert_eq!(kinds(&api), vec![Kind::WindowSwitch]);
    assert_eq!(*sh.notices.borrow().last().unwrap(), Notice::None);
}

#[test]
fn second_monitor_is_reported_once() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0, 0);
    p.monitors.set(2);
    for t in 1..=5 {
        tk(&mut m, &api, t * 3_000);
    }
    assert_eq!(kinds(&api), vec![Kind::MultiMonitor]);
}

#[test]
fn baseline_blocklist_applies_without_teacher_list() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    p.exes.borrow_mut().push("C:\\Program Files\\AnyDesk\\AnyDesk.exe".into());
    sh.close();
    let _ = run(&api, &p, &sh, "good", &env(), &|| 0, &|_| {});
    match &sh.notices.borrow()[0] {
        Notice::Preflight(lines) => assert_eq!(lines, &vec!["請先關閉 anydesk.exe".to_string()]),
        n => panic!("{n:?}"),
    }
}

#[test]
fn teacher_can_allow_a_baseline_program() {
    let c = ProctorConfig { allowed_apps: vec!["AnyDesk.exe".into()], ..cfg() };
    let p = FakePlatform::new();
    p.exes.borrow_mut().push("anydesk.exe".into());
    assert!(gather_report(&p, &c, "h", BuildStatus::Verified).blocked_found.is_empty());
}

#[test]
fn enforce_locks_everything_and_releases_at_the_end() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    api.preflight_ok.set(true);
    let closer = |_| sh.close();
    let o = run(&api, &p, &sh, "good", &env(), &|| 0, &closer);
    assert_eq!(o, Outcome::Ended);
    assert!(p.ever_locked.get() && sh.ever_protected.get());
    assert!(p.clipboard_clears.get() >= 1);
    assert!(!p.keys.get() && !p.hardened.get() && !sh.protected.get(), "all released");
}

#[test]
fn a_revoked_build_is_stopped_before_preflight_in_enforce_mode() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    api.preflight_ok.set(true);
    let e = Env { exe_sha256: "h", build_status: BuildStatus::Revoked, catalog: &Catalog::default() };
    sh.close();
    assert_eq!(run(&api, &p, &sh, "good", &e, &|| 0, &|_| {}), Outcome::Ended);
    assert!(sh.opened.borrow().is_none(), "exam never opens");
    assert!(!p.ever_locked.get() && !p.hardened.get());
    assert!(matches!(&sh.notices.borrow()[0], Notice::Preflight(l) if l[0].contains("停用")));
}

#[test]
fn unjudged_builds_are_left_to_the_server() {
    for status in [BuildStatus::Unpinned, BuildStatus::Unavailable] {
        let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
        api.preflight_ok.set(true);
        let e = Env { exe_sha256: "h", build_status: status, catalog: &Catalog::default() };
        let closer = |_| sh.close();
        run(&api, &p, &sh, "good", &e, &|| 0, &closer);
        assert!(sh.opened.borrow().is_some(), "{status:?} must not lock students out");
    }
}

#[test]
fn record_mode_only_observes() {
    // A server that sends mode=record: nothing is locked, hooked or cleared.
    struct RecordApi(FakeApi);
    impl Api for RecordApi {
        fn exchange(&self, t: &str, m: &str, v: &str) -> Result<ExchangeResp, ApiError> {
            let mut r = self.0.exchange(t, m, v)?;
            r.config.mode = Mode::Record;
            Ok(r)
        }
        fn preflight(&self, r: &PreflightReq) -> Result<PreflightResp, ApiError> {
            self.0.preflight(r)
        }
        fn heartbeat(&self, a: u64, b: bool, c: Option<&str>) -> Result<HeartbeatResp, ApiError> {
            self.0.heartbeat(a, b, c)
        }
        fn events(&self, e: &[Event]) -> Result<(), ApiError> {
            self.0.events(e)
        }
        fn end(&self) -> Result<(), ApiError> {
            self.0.end()
        }
    }
    let (api, p, sh) = (RecordApi(FakeApi::default()), FakePlatform::new(), FakeShell::new());
    api.0.preflight_ok.set(true);
    let closer = |_| sh.close();
    run(&api, &p, &sh, "good", &env(), &|| 0, &closer);
    assert!(!p.ever_locked.get() && !sh.ever_protected.get());
    assert_eq!(p.clipboard_clears.get(), 0);
}

#[test]
fn remote_debugger_overlay_and_clock_events_are_reported_once() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0, 1_000_000);
    api.server_time.set(1_003_000);
    p.remote.set(true);
    p.debugger.set(true);
    p.overlays.borrow_mut().push("cluely.exe".into());
    for t in 1..=4 {
        m.tick(t * 3_000).unwrap();
    }
    // Device clock jumped forward 5 minutes while the server only advanced normally.
    api.server_time.set(1_015_000);
    for t in 5..=7 {
        m.tick(t * 3_000 + 300_000).unwrap();
    }
    let k = kinds(&api);
    assert_eq!(k.iter().filter(|k| **k == Kind::Remote).count(), 1);
    assert_eq!(k.iter().filter(|k| **k == Kind::Overlay).count(), 1);
    let tamper: Vec<_> = api.sent.borrow().iter().filter(|e| e.kind == Kind::Tamper).map(|e| e.detail.clone().unwrap()).collect();
    assert_eq!(tamper.len(), 2);
    assert!(tamper.contains(&"debugger".to_string()) && tamper.iter().any(|d| d.starts_with("clock_drift_ms=")));
}

#[test]
fn remote_session_blocks_preflight() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    p.remote.set(true);
    sh.close();
    let _ = run(&api, &p, &sh, "good", &env(), &|| 0, &|_| {});
    match &sh.notices.borrow()[0] {
        Notice::Preflight(lines) => assert!(lines[0].contains("遠端")),
        n => panic!("{n:?}"),
    }
}

fn catalog() -> Catalog {
    Catalog::parse(r#"{"apps":[{"id":"vscode","exe":"Code.exe","path":"C:\\Apps\\Code.exe"},{"id":"excel","exe":"EXCEL.EXE"}]}"#).unwrap()
}

/// Server config with a whitelist named by catalog id.
struct WhitelistApi(FakeApi, Vec<String>);
impl Api for WhitelistApi {
    fn exchange(&self, t: &str, m: &str, v: &str) -> Result<ExchangeResp, ApiError> {
        let mut r = self.0.exchange(t, m, v)?;
        r.config.allowed_apps = self.1.clone();
        Ok(r)
    }
    fn preflight(&self, r: &PreflightReq) -> Result<PreflightResp, ApiError> {
        self.0.preflight(r)
    }
    fn heartbeat(&self, a: u64, b: bool, c: Option<&str>) -> Result<HeartbeatResp, ApiError> {
        self.0.heartbeat(a, b, c)
    }
    fn events(&self, e: &[Event]) -> Result<(), ApiError> {
        self.0.events(e)
    }
    fn end(&self) -> Result<(), ApiError> {
        self.0.end()
    }
}

#[test]
fn whitelist_starts_catalog_apps_and_keeps_switching_open() {
    let api = WhitelistApi(FakeApi::default(), vec!["vscode".into(), "excel".into(), "../evil.exe".into()]);
    api.0.preflight_ok.set(true);
    let (p, sh) = (FakePlatform::new(), FakeShell::new());
    let cat = catalog();
    let env = Env { exe_sha256: "h", build_status: BuildStatus::Verified, catalog: &cat };
    let closer = |_| sh.close();
    run(&api, &p, &sh, "good", &env, &|| 0, &closer);
    // Only the catalog entry with a path is started; the unknown name from the server is never executed.
    assert_eq!(*p.launched.borrow(), vec!["C:\\Apps\\Code.exe".to_string()]);
    assert!(p.switch_allowed.get());
    assert!(sh.others.get(), "exam window no longer forced on top");
}

#[test]
fn stray_program_is_pulled_back_when_a_whitelist_is_active() {
    let c = ProctorConfig { allowed_apps: vec!["code.exe".into()], ..cfg() };
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, c, 0, 0);
    *p.fg.borrow_mut() = Some("chrome.exe".into());
    tk(&mut m, &api, 3_000);
    tk(&mut m, &api, 6_000);
    assert_eq!(sh.refocused.get(), 2, "pulled back on every tick while a stray program has focus");
    assert_eq!(kinds(&api), vec![Kind::WindowSwitch], "but reported once");
    *p.fg.borrow_mut() = Some("code.exe".into());
    tk(&mut m, &api, 9_000);
    assert_eq!(sh.refocused.get(), 2);
}

#[test]
fn without_a_whitelist_nothing_is_refocused_by_the_monitor() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let c = ProctorConfig { allowed_apps: vec![], ..cfg() };
    let mut m = Monitor::new(&api, &p, &sh, c, 0, 0);
    *p.fg.borrow_mut() = Some("chrome.exe".into());
    tk(&mut m, &api, 3_000);
    assert_eq!(sh.refocused.get(), 0);
}
