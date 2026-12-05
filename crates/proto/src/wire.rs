//! Request/response shapes of the Proctor endpoints, per UniCou `docs/05-proctor-api.md` §4.
use crate::{attest::DeviceKeyInfo, config::ProctorConfig, events::Event, preflight::PreflightReport};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct ExchangeReq<'a> {
    pub token: &'a str,
    pub machine_name: &'a str,
    pub agent_version: &'a str,
    pub os: &'a str,
    /// Public half of this session's device key; later requests are signed with the private half.
    pub device_key: &'a DeviceKeyInfo,
}

#[derive(Debug, Deserialize)]
pub struct ExchangeResp {
    pub session_id: String,
    pub credential: String,
    pub activity_id: String,
    pub config: ProctorConfig,
    pub app_url: String,
    pub server_time: u64,
}

#[derive(Debug, Deserialize)]
pub struct PreflightResp {
    pub ok: bool,
    #[serde(default)]
    pub violations: Vec<String>,
}

#[derive(Serialize)]
pub struct HeartbeatReq<'a> {
    pub seq: u64,
    pub focused: bool,
    pub foreground_app: Option<&'a str>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct HeartbeatResp {
    pub state: String,
    pub locked: bool,
    pub server_time: u64,
}

#[derive(Serialize)]
pub struct EventsReq<'a> {
    pub events: &'a [Event],
}

pub type PreflightReq = PreflightReport;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exchange_response_parses() {
        let r: ExchangeResp = serde_json::from_str(
            r#"{"session_id":"s","credential":"c","activity_id":"a","config":{"mode":"enforce"},"app_url":"https://x.edu/exam","server_time":1}"#,
        )
        .unwrap();
        assert_eq!(r.config.heartbeat_grace_s, 15);
    }

    #[test]
    fn heartbeat_request_serializes() {
        let j = serde_json::to_string(&HeartbeatReq { seq: 1, focused: true, foreground_app: None }).unwrap();
        assert_eq!(j, r#"{"seq":1,"focused":true,"foreground_app":null}"#);
    }
}
