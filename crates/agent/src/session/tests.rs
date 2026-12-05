use super::*;
use crate::api::{Api, ApiError};
use std::cell::{Cell, RefCell};
use unicou_proctor_proto::{
    config::Mode,
    events::Event,
    wire::{ExchangeResp, HeartbeatResp, PreflightReq, PreflightResp},
};

struct FakePlatform {
    monitors: Cell<u32>,
    exes: RefCell<Vec<String>>,
    fg: RefCell<Option<String>>,
    keys: Cell<bool>,
}
impl FakePlatform {
    fn new() -> Self {
        Self {
            monitors: Cell::new(1),
            exes: RefCell::new(vec![]),
            fg: RefCell::new(Some("unicou-proctor.exe".into())),
            keys: Cell::new(false),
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
        self.keys.set(on)
    }
}

struct FakeShell {
    focused: Cell<bool>,
    closed: Cell<bool>,
    notices: RefCell<Vec<Notice>>,
    opened: RefCell<Option<String>>,
}
impl FakeShell {
    fn new() -> Self {
        Self { focused: Cell::new(true), closed: Cell::new(false), notices: Default::default(), opened: Default::default() }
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
        Ok(HeartbeatResp { state: "active".into(), locked: self.locked.get(), server_time: 0 })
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
        heartbeat_grace_s: 15,
    }
}
fn kinds(api: &FakeApi) -> Vec<Kind> {
    api.sent.borrow().iter().map(|e| e.kind).collect()
}

#[test]
fn bad_token_is_unauthorized() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    assert_eq!(run(&api, &p, &sh, "bad", &|| 0, &|_| {}), Outcome::Unauthorized);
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
    assert_eq!(run(&api, &p, &sh, "good", &now, &closer), Outcome::Ended);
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
    let _ = run(&api, &p, &sh, "good", &|| 0, &|_| {});
    match &sh.notices.borrow()[0] {
        Notice::Preflight(lines) => assert_eq!(lines.len(), 2),
        n => panic!("{n:?}"),
    }
}

#[test]
fn reports_window_switch_once_per_departure() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0);
    *p.fg.borrow_mut() = Some("C:\\Program Files\\Google\\chrome.exe".into());
    m.tick(3_000).unwrap();
    m.tick(6_000).unwrap();
    *p.fg.borrow_mut() = Some("Code.exe".into()); // allowed
    m.tick(9_000).unwrap();
    assert_eq!(kinds(&api), vec![Kind::WindowSwitch]);
    assert_eq!(api.sent.borrow()[0].detail.as_deref(), Some("chrome.exe"));
}

#[test]
fn long_blur_and_new_blocked_process_are_reported_once() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0);
    sh.focused.set(false);
    for t in 1..=4 {
        m.tick(t * 3_000).unwrap();
    }
    p.exes.borrow_mut().push("LINE.EXE".into());
    sh.focused.set(true);
    for t in 5..=12 {
        m.tick(t * 3_000).unwrap();
    }
    let k = kinds(&api);
    assert_eq!(k.iter().filter(|k| **k == Kind::Blur).count(), 1);
    assert_eq!(k.iter().filter(|k| **k == Kind::BlockedProcess).count(), 1);
}

#[test]
fn lock_shows_notice_and_unlock_clears_it() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0);
    api.locked.set(true);
    m.tick(3_000).unwrap();
    api.locked.set(false);
    m.tick(6_000).unwrap();
    assert_eq!(*sh.notices.borrow(), vec![Notice::Locked, Notice::None]);
}

#[test]
fn offline_warns_and_keeps_events_for_retry() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0);
    api.offline.set(true);
    *p.fg.borrow_mut() = Some("chrome.exe".into());
    m.tick(3_000).unwrap();
    m.tick(9_000).unwrap();
    assert!(sh.notices.borrow().contains(&Notice::LinkWarning));
    assert_eq!(m.pending_events().len(), 1);
    api.offline.set(false);
    m.tick(12_000).unwrap();
    assert!(m.pending_events().is_empty());
    assert_eq!(kinds(&api), vec![Kind::WindowSwitch]);
    assert_eq!(*sh.notices.borrow().last().unwrap(), Notice::None);
}

#[test]
fn second_monitor_is_reported_once() {
    let (api, p, sh) = (FakeApi::default(), FakePlatform::new(), FakeShell::new());
    let mut m = Monitor::new(&api, &p, &sh, cfg(), 0);
    p.monitors.set(2);
    for t in 1..=5 {
        m.tick(t * 3_000).unwrap();
    }
    assert_eq!(kinds(&api), vec![Kind::MultiMonitor]);
}
