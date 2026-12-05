//! Helpers shared by the macOS and Linux implementations. Parsers are pure so they are tested on any host.
use std::process::Command;

pub fn hostname() -> String {
    Command::new("hostname")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// Output of `ps -axo comm=`: one executable path or name per line.
pub fn parse_ps(out: &str) -> Vec<String> {
    out.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

/// Empty the clipboard through whichever command the system has (the first that works wins).
pub fn clear_clipboard_with(commands: &[(&str, &[&str])]) {
    use std::io::Write;
    for (cmd, args) in commands {
        if let Ok(mut child) = Command::new(cmd)
            .args(*args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(b"");
            }
            let _ = child.wait();
            return;
        }
    }
}

/// True when a remote shell session started the process (SSH sets these).
pub fn ssh_session() -> bool {
    std::env::var_os("SSH_CONNECTION").is_some() || std::env::var_os("SSH_TTY").is_some()
}

pub fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ps_lines() {
        let out = "/sbin/launchd\n  /Applications/LINE.app/Contents/MacOS/LINE \n\nbash\n";
        assert_eq!(parse_ps(out), vec!["/sbin/launchd", "/Applications/LINE.app/Contents/MacOS/LINE", "bash"]);
    }
}
