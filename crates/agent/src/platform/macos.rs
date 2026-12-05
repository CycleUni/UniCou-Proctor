//! macOS. Program names come from `ps`/`lsappinfo` (no extra permissions needed). Keys are not swallowed (that needs
//! Accessibility permission); instead `lock_keys` turns on the system's kiosk presentation options, which hide the Dock
//! and menu bar and disable Cmd+Tab, Force Quit, Hide and logout. Cmd+Q is not covered, but the window ignores close
//! requests and the session reports it if the app disappears.
use super::{Platform, unix_common as u};

pub struct MacPlatform;

static ALLOW_SWITCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
    fn clear_clipboard(&self) {
        u::clear_clipboard_with(&[("pbcopy", &[])]);
    }
    fn remote_session(&self) -> bool {
        u::ssh_session()
    }
    fn set_switch_allowed(&self, allowed: bool) {
        ALLOW_SWITCH.store(allowed, std::sync::atomic::Ordering::Relaxed);
    }
    fn lock_keys(&self, on: bool) {
        let allow = ALLOW_SWITCH.load(std::sync::atomic::Ordering::Relaxed);
        // AppKit only accepts this from the main thread; the session runs on a worker thread.
        dispatch2::DispatchQueue::main().exec_async(move || kiosk(on, allow));
    }
}

fn kiosk(on: bool, allow_switch: bool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationPresentationOptions as O};
    let Some(mtm) = MainThreadMarker::new() else { return };
    let opts = if on {
        // Dock and menu bar must be hidden together, or AppKit raises an exception for the combination.
        let base = O::HideDock | O::HideMenuBar | O::DisableForceQuit | O::DisableSessionTermination | O::DisableHideApplication;
        // With a whitelist, Cmd+Tab must still reach the allowed programs.
        if allow_switch { base } else { base | O::DisableProcessSwitching }
    } else {
        O::Default
    };
    NSApplication::sharedApplication(mtm).setPresentationOptions(opts);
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
