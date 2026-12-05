//! Platform-independent logic of UniCou Proctor: everything that can be tested without Windows.
//! The Windows-only parts (registry, WebView2, hooks, process/monitor enumeration) live in the agent crate
//! and feed the values defined here. Server contract: UniCou `docs/05-proctor-api.md`.

pub mod attest;
pub mod baseline;
pub mod catalog;
pub mod clock;
pub mod config;
pub mod deeplink;
pub mod events;
pub mod focus;
pub mod heartbeat;
pub mod keys;
pub mod manifest;
pub mod preflight;
pub mod vm;
pub mod wire;
