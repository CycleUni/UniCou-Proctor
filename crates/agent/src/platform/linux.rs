//! Linux. Processes come from /proc, monitors from DRM connector status, VM facts from DMI. Which program is in front
//! is only knowable on X11 (via `xdotool`); on Wayland it is not, so the session uses window focus events only.
//! Task-switching keys belong to the desktop environment and cannot be swallowed here.
use super::{Platform, unix_common as u};
use std::fs;
use unicou_proctor_proto::vm;

pub struct LinuxPlatform;

/// `/proc/self/status` has `TracerPid: <pid>`; non-zero means something is tracing (debugging) this process.
pub fn tracer_pid(status: &str) -> u32 {
    status.lines().find_map(|l| l.strip_prefix("TracerPid:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

fn dmi(name: &str) -> String {
    fs::read_to_string(format!("/sys/class/dmi/id/{name}")).map(|s| s.trim().to_owned()).unwrap_or_default()
}

/// Connectors whose `status` file says `connected`.
pub fn count_connected<'a>(statuses: impl IntoIterator<Item = &'a str>) -> u32 {
    statuses.into_iter().filter(|s| s.trim() == "connected").count() as u32
}

fn on_x11() -> bool {
    std::env::var_os("DISPLAY").is_some() && std::env::var("XDG_SESSION_TYPE").map(|t| t != "wayland").unwrap_or(true)
}

impl Platform for LinuxPlatform {
    fn machine_name(&self) -> String {
        fs::read_to_string("/etc/hostname").map(|s| s.trim().to_owned()).ok().filter(|s| !s.is_empty()).unwrap_or_else(u::hostname)
    }
    fn monitor_count(&self) -> u32 {
        let texts: Vec<String> = fs::read_dir("/sys/class/drm")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| fs::read_to_string(e.path().join("status")).ok())
            .collect();
        count_connected(texts.iter().map(String::as_str)).max(1)
    }
    fn is_vm(&self) -> bool {
        vm::is_vm(None, &dmi("sys_vendor"), &dmi("product_name"))
    }
    fn running_exes(&self) -> Vec<String> {
        // /proc/<pid>/comm holds the first 15 characters of the name; the full path is the exe symlink when readable.
        fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
            .filter_map(|e| {
                fs::read_link(e.path().join("exe"))
                    .ok()
                    .map(|p| p.to_string_lossy().into_owned())
                    .or_else(|| fs::read_to_string(e.path().join("comm")).ok().map(|s| s.trim().to_owned()))
            })
            .collect()
    }
    fn foreground_exe(&self) -> Option<String> {
        if !on_x11() {
            return None;
        }
        let pid = u::run("xdotool", &["getactivewindow", "getwindowpid"])?;
        fs::read_link(format!("/proc/{}/exe", pid.trim())).ok().map(|p| p.to_string_lossy().into_owned())
    }
    fn can_see_foreground(&self) -> bool {
        on_x11() && u::run("xdotool", &["version"]).is_some()
    }
    fn debugger_attached(&self) -> bool {
        fs::read_to_string("/proc/self/status").map(|s| tracer_pid(&s) != 0).unwrap_or(false)
    }
    fn remote_session(&self) -> bool {
        u::ssh_session()
    }
    fn clear_clipboard(&self) {
        // Wayland first, then the two common X11 tools; each only matters if installed.
        u::clear_clipboard_with(&[
            ("wl-copy", &["--clear"]),
            ("xclip", &["-selection", "clipboard", "-i", "/dev/null"]),
            ("xsel", &["-bc"]),
        ]);
    }
    fn lock_keys(&self, _on: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tracer_pid() {
        assert_eq!(tracer_pid("Name:\tx\nTracerPid:\t0\n"), 0);
        assert_eq!(tracer_pid("Name:\tx\nTracerPid:\t4242\n"), 4242);
        assert_eq!(tracer_pid("garbage"), 0);
    }

    #[test]
    fn counts_connected_connectors() {
        assert_eq!(count_connected(["connected\n", "disconnected\n", "connected\n", "unknown\n"]), 2);
    }
}
