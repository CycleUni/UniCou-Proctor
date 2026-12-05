//! Registers `unicou-proctor://` with the operating system.
//! * Windows: registry, machine-wide (HKLM) when run as administrator, per-user (HKCU) otherwise.
//! * Linux: a .desktop file for `x-scheme-handler/unicou-proctor` under the user's applications folder.
//! * macOS: not possible from a bare binary; the scheme is declared in the app bundle's Info.plist, built by
//!   `scripts/package-macos.sh`.

#[cfg(windows)]
pub fn install() -> Result<String, String> {
    use winreg::{RegKey, enums::*};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let command = format!("\"{}\" \"%1\"", exe.display());
    for (root, name) in [(HKEY_LOCAL_MACHINE, "machine"), (HKEY_CURRENT_USER, "user")] {
        if let Ok((k, _)) = RegKey::predef(root).create_subkey(r"Software\Classes\unicou-proctor") {
            k.set_value("", &"URL:UniCou Proctor").map_err(|e| e.to_string())?;
            k.set_value("URL Protocol", &"").map_err(|e| e.to_string())?;
            let (c, _) = k.create_subkey(r"shell\open\command").map_err(|e| e.to_string())?;
            c.set_value("", &command).map_err(|e| e.to_string())?;
            return Ok(name.into());
        }
    }
    Err("cannot write the registry".into())
}

#[cfg(windows)]
pub fn uninstall() {
    use winreg::{RegKey, enums::*};
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let _ = RegKey::predef(root).delete_subkey_all(r"Software\Classes\unicou-proctor");
    }
}

#[cfg(any(target_os = "linux", test))]
pub fn desktop_entry(exe: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=UniCou Proctor\nExec=\"{exe}\" %u\nNoDisplay=true\nMimeType=x-scheme-handler/unicou-proctor;\n"
    )
}

#[cfg(target_os = "linux")]
fn desktop_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".local/share")))?;
    Some(base.join("applications/unicou-proctor.desktop"))
}

#[cfg(target_os = "linux")]
pub fn install() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = desktop_path().ok_or("no HOME")?;
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&path, desktop_entry(&exe.to_string_lossy())).map_err(|e| e.to_string())?;
    let _ = std::process::Command::new("xdg-mime").args(["default", "unicou-proctor.desktop", "x-scheme-handler/unicou-proctor"]).status();
    Ok("user".into())
}

#[cfg(target_os = "linux")]
pub fn uninstall() {
    if let Some(p) = desktop_path() {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(target_os = "macos")]
pub fn install() -> Result<String, String> {
    Err("on macOS the scheme comes from the app bundle: run scripts/package-macos.sh".into())
}

#[cfg(target_os = "macos")]
pub fn uninstall() {}

#[cfg(test)]
mod tests {
    #[test]
    fn desktop_entry_declares_the_scheme_and_quotes_the_path() {
        let e = super::desktop_entry("/opt/unicou proctor/unicou-proctor");
        assert!(e.contains("MimeType=x-scheme-handler/unicou-proctor;"));
        assert!(e.contains("Exec=\"/opt/unicou proctor/unicou-proctor\" %u"));
    }
}
