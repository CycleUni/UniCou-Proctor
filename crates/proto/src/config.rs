//! The exam's `proctor` settings as returned by `/proctor/exchange` (spec §3).
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    Record,
    Enforce,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProctorConfig {
    pub mode: Mode,
    #[serde(default = "yes")]
    pub single_monitor: bool,
    #[serde(default = "yes")]
    pub block_vm: bool,
    #[serde(default)]
    pub blocked_processes: Vec<String>,
    #[serde(default)]
    pub allowed_apps: Vec<String>,
    #[serde(default = "default_grace")]
    pub heartbeat_grace_s: u32,
}

fn yes() -> bool {
    true
}
fn default_grace() -> u32 {
    15
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_apply() {
        let c: ProctorConfig = serde_json::from_str(r#"{"mode":"enforce"}"#).unwrap();
        assert!(c.single_monitor && c.block_vm);
        assert_eq!(c.heartbeat_grace_s, 15);
        assert!(c.blocked_processes.is_empty());
    }

    #[test]
    fn unknown_mode_is_rejected() {
        assert!(serde_json::from_str::<ProctorConfig>(r#"{"mode":"lax"}"#).is_err());
    }
}
