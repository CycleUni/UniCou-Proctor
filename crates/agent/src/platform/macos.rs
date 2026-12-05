//! macOS. Program names come from `ps`/`lsappinfo` (no extra permissions needed). Keys cannot be swallowed from user
//! space without Accessibility permission, so `lock_keys` is a no-op; the window is full-screen and always on top and
//! switching away is detected and reported instead. Kiosk presentation options are a planned follow-up.
use super::{Platform, unix_common as u};

pub struct MacPlatform;

/// `lsappinfo info -only name <asn>` prints `"LSDisplayName"="Safari"`; take the quoted value after `=`.
pub fn parse_lsappinfo_name(out: &str) -> Option<String> {
    let v = out.split('=').nth(1)?.trim().trim_matches('"').to_owned();
    (!v.is_empty()).then_some(v)
}

impl Platform for MacPlatform {
    fn machine_name(&self) -> String {
        u::hostname()
    }
    fn monitor_count(&self) -> u32 {
        // One "Resolution:" line per attached display.
        u::run("system_profiler", &["SPDisplaysDataType"]).map(|o| o.matches("Resolution:").count() as u32).unwrap_or(1).max(1)
    }
    fn is_vm(&self) -> bool {
        // 1 inside a virtual machine on both Intel and Apple Silicon.
        u::run("sysctl", &["-n", "kern.hv_vmm_present"]).is_some_and(|o| o.trim() == "1")
    }
    fn running_exes(&self) -> Vec<String> {
        u::run("ps", &["-axo", "comm="]).map(|o| u::parse_ps(&o)).unwrap_or_default()
    }
    fn foreground_exe(&self) -> Option<String> {
        let asn = u::run("lsappinfo", &["front"])?;
        parse_lsappinfo_name(&u::run("lsappinfo", &["info", "-only", "name", asn.trim()])?)
    }
    fn lock_keys(&self, _on: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_front_app_name() {
        assert_eq!(parse_lsappinfo_name("\"LSDisplayName\"=\"Visual Studio Code\"\n").as_deref(), Some("Visual Studio Code"));
        assert_eq!(parse_lsappinfo_name("garbage"), None);
    }
}
