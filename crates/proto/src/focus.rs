//! Whether the foreground program is allowed during the exam (spec: `allowed_apps`).
use crate::preflight::exe_name;

/// `own_exe` is the agent's own executable (its exam window). Anything unknown counts as not allowed.
pub fn foreground_allowed(foreground: Option<&str>, own_exe: &str, allowed: &[String]) -> bool {
    let Some(f) = foreground else { return false };
    let f = exe_name(f);
    f == exe_name(own_exe) || allowed.iter().any(|a| exe_name(a) == f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_window_and_allowed_apps_pass() {
        let allowed = vec!["Code.exe".to_string()];
        assert!(foreground_allowed(Some("C:\\x\\UNICOU-PROCTOR.EXE"), "unicou-proctor.exe", &allowed));
        assert!(foreground_allowed(Some("code.exe"), "unicou-proctor.exe", &allowed));
        assert!(!foreground_allowed(Some("chrome.exe"), "unicou-proctor.exe", &allowed));
        assert!(!foreground_allowed(None, "unicou-proctor.exe", &allowed));
    }
}
