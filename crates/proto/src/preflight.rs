//! Pre-exam checks. The agent only *reports* these facts; the server decides (spec §4.3). The local verdict is for
//! showing the student what to fix before sending, and must agree with the server's rules.
use crate::config::ProctorConfig;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PreflightReport {
    pub monitors: u32,
    pub is_vm: bool,
    pub blocked_found: Vec<String>,
    pub agent_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    MultipleMonitors(u32),
    VirtualMachine,
    BlockedProcess(String),
}

/// Executable names compare case-insensitively and ignore any directory part.
pub fn exe_name(path_or_name: &str) -> String {
    let base = path_or_name.rsplit(['\\', '/']).next().unwrap_or(path_or_name);
    base.trim().to_ascii_lowercase()
}

/// Names from `running` that match the blocklist. Only matches are returned: the full list never leaves the machine.
pub fn find_blocked(running: &[String], blocked: &[String]) -> Vec<String> {
    let blocked: Vec<String> = blocked.iter().map(|b| exe_name(b)).collect();
    let mut hits: Vec<String> = running.iter().map(|r| exe_name(r)).filter(|r| blocked.contains(r)).collect();
    hits.sort();
    hits.dedup();
    hits
}

pub fn violations(cfg: &ProctorConfig, r: &PreflightReport) -> Vec<Violation> {
    let mut v = Vec::new();
    if cfg.single_monitor && r.monitors > 1 {
        v.push(Violation::MultipleMonitors(r.monitors));
    }
    if cfg.block_vm && r.is_vm {
        v.push(Violation::VirtualMachine);
    }
    v.extend(r.blocked_found.iter().cloned().map(Violation::BlockedProcess));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Mode;

    fn cfg() -> ProctorConfig {
        ProctorConfig {
            mode: Mode::Enforce,
            single_monitor: true,
            block_vm: true,
            blocked_processes: vec!["LINE.exe".into()],
            allowed_apps: vec![],
            heartbeat_grace_s: 15,
        }
    }

    #[test]
    fn matches_ignoring_case_and_path() {
        let running = vec!["C:\\Program Files\\LINE\\line.EXE".to_string(), "explorer.exe".to_string(), "line.exe".to_string()];
        assert_eq!(find_blocked(&running, &cfg().blocked_processes), vec!["line.exe"]);
    }

    #[test]
    fn reports_every_violation() {
        let r = PreflightReport { monitors: 2, is_vm: true, blocked_found: vec!["line.exe".into()], agent_version: "0".into() };
        assert_eq!(violations(&cfg(), &r).len(), 3);
        let ok = PreflightReport { monitors: 1, is_vm: false, blocked_found: vec![], agent_version: "0".into() };
        assert!(violations(&cfg(), &ok).is_empty());
    }

    #[test]
    fn disabled_checks_are_skipped() {
        let mut c = cfg();
        c.single_monitor = false;
        c.block_vm = false;
        let r = PreflightReport { monitors: 3, is_vm: true, blocked_found: vec![], agent_version: "0".into() };
        assert!(violations(&c, &r).is_empty());
    }
}
