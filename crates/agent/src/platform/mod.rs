//! Everything that reads or changes the operating system. `Platform` is a trait so the exam logic can be tested with
//! a fake; the real implementation exists for Windows only, a stub covers development on other systems.

#[cfg(unix)]
mod unix_common;

#[cfg(windows)]
mod windows_impl;
#[cfg(windows)]
pub use windows_impl::WindowsPlatform as Native;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::MacPlatform as Native;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::LinuxPlatform as Native;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
compile_error!("UniCou Proctor supports Windows, macOS and Linux");

pub fn own_exe_name() -> String {
    std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default()
}

pub trait Platform {
    fn machine_name(&self) -> String;
    fn monitor_count(&self) -> u32;
    fn is_vm(&self) -> bool;
    /// Executable file names (or paths) of running processes. The caller must not send the whole list anywhere.
    fn running_exes(&self) -> Vec<String>;
    /// Executable of the window that currently has focus.
    fn foreground_exe(&self) -> Option<String>;
    /// False when the OS gives no way to see which program is in front (e.g. Wayland). The session then relies on the
    /// exam window's own focus events instead of reporting program switches.
    fn can_see_foreground(&self) -> bool {
        true
    }
    /// This agent's own executable file name.
    fn own_exe(&self) -> String {
        own_exe_name()
    }
    /// Start or stop swallowing task-switching keys (see `unicou_proctor_proto::keys`).
    fn lock_keys(&self, on: bool);
}
