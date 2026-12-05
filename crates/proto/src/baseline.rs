//! The built-in blocklist: programs that have no place in a closed-book exam. It applies in addition to the teacher's
//! list, so an exam is protected even if the server sends none. A program the teacher explicitly allows is removed.
//! Names are lower-case executable names; macOS/Linux names are matched the same way (file name only).
use crate::preflight::exe_name;

pub const BASELINE_BLOCKED: &[&str] = &[
    // remote control / desktop sharing
    "anydesk.exe",
    "teamviewer.exe",
    "teamviewer_service.exe",
    "rustdesk.exe",
    "parsecd.exe",
    "ultraviewer.exe",
    "vncviewer.exe",
    "tvnserver.exe",
    "winvnc.exe",
    "chromeremotedesktophost.exe",
    "screensharingd",
    "ardagent",
    "x11vnc",
    "vncserver",
    "xrdp",
    // screen / audio capture and streaming
    "obs64.exe",
    "obs32.exe",
    "obs",
    "bdcam.exe",
    "camtasia.exe",
    "snagit32.exe",
    "snagiteditor.exe",
    "sharex.exe",
    "screenrec.exe",
    "streamlabs obs.exe",
    "screencapture",
    "ffmpeg",
    "ffmpeg.exe",
    "kazam",
    "simplescreenrecorder",
    // messaging / meeting clients that can receive answers
    "line.exe",
    "discord.exe",
    "telegram.exe",
    "wechat.exe",
    "whatsapp.exe",
    "slack.exe",
    "signal.exe",
    "skype.exe",
    "zoom.exe",
    "discord",
    "telegram",
    "wechat",
    "whatsapp",
    "slack",
    "signal",
    // AI assistants and overlay-style cheating tools
    "chatgpt.exe",
    "claude.exe",
    "copilot.exe",
    "cluely.exe",
    "cluely",
    "perplexity.exe",
    "ollama.exe",
    "ollama",
    "lmstudio.exe",
    // virtualisation front-ends (a VM would escape the lockdown)
    "vmware.exe",
    "vmware-vmx.exe",
    "vmplayer.exe",
    "virtualbox.exe",
    "virtualboxvm.exe",
    "vboxheadless.exe",
    "qemu-system-x86_64.exe",
    "prl_client_app",
    "utm",
    "qemu-system-x86_64",
    "qemu-system-aarch64",
    // notes and snippet tools used to carry content in
    "clipclip.exe",
    "ditto.exe",
    "clipboardfusion.exe",
];

/// Baseline plus the teacher's list, minus anything the teacher allowed. Result is normalized with `exe_name`.
pub fn effective_blocklist(extra: &[String], allowed: &[String]) -> Vec<String> {
    let allowed: Vec<String> = allowed.iter().map(|a| exe_name(a)).collect();
    let mut all: Vec<String> = BASELINE_BLOCKED.iter().map(|s| exe_name(s)).chain(extra.iter().map(|s| exe_name(s))).collect();
    all.retain(|n| !allowed.contains(n));
    all.sort();
    all.dedup();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_applies_without_server_list() {
        let l = effective_blocklist(&[], &[]);
        assert!(l.contains(&"anydesk.exe".to_string()) && l.contains(&"cluely.exe".to_string()));
    }

    #[test]
    fn teacher_list_is_added_and_allowed_wins() {
        let l = effective_blocklist(&["MyChat.EXE".into()], &["Discord.exe".into()]);
        assert!(l.contains(&"mychat.exe".to_string()));
        assert!(!l.contains(&"discord.exe".to_string()));
    }

    #[test]
    fn names_are_unique_and_lowercase() {
        let l = effective_blocklist(&[], &[]);
        assert!(l.iter().all(|n| *n == n.to_ascii_lowercase()));
        let mut d = l.clone();
        d.dedup();
        assert_eq!(d.len(), l.len());
    }
}
