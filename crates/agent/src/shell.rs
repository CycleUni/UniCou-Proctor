//! The exam window as the session sees it. The real one (wry + tao) is in `window.rs`.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// Nothing to show over the exam page.
    None,
    /// The environment check failed; each line says what to fix. Replaces the page until it passes.
    Preflight(Vec<String>),
    /// The server locked this session; the teacher must unlock it. The page stays underneath so drafts are kept.
    Locked,
    /// The connection is failing; the exam locks when the grace period ends.
    LinkWarning,
}

pub trait Shell {
    /// Load the exam page.
    fn open(&self, url: &str);
    /// Whether the exam window currently has the keyboard focus.
    fn focused(&self) -> bool;
    fn notice(&self, n: Notice);
    /// True once the student or the system closed the window.
    fn closed(&self) -> bool;
    /// Hide the window contents from screenshots, recordings and screen sharing where the OS allows it.
    fn protect_capture(&self, on: bool);
    /// Other programs are permitted: stop keeping the exam window on top of everything.
    fn allow_other_apps(&self, on: bool);
    /// Pull the exam window back to the front (used when a program that is not allowed has focus).
    fn refocus(&self);
}
