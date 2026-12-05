//! HTTP client for the Proctor endpoints (UniCou `docs/05-proctor-api.md` §4). Blocking on purpose: the agent has
//! one session and a 3-second cadence, so no async runtime is needed. TLS uses the operating system's trust store, which
//! is where a school's own CA would be installed on the lab image.
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::time::Duration;
use unicou_proctor_proto::{events::Event, wire::*};
use url::Url;

/// The payloads are read through `Debug` in the log lines.
#[allow(dead_code)]
#[derive(Debug)]
pub enum ApiError {
    /// 401: token or credential no longer valid.
    Unauthorized,
    /// 423: the exam is locked for this session.
    Locked,
    /// Other HTTP status, with the server's error code if it sent one.
    Status(u16, Option<String>),
    /// No usable response (offline, timeout, bad body).
    Network(String),
}

pub trait Api {
    fn exchange(&self, token: &str, machine: &str, version: &str) -> Result<ExchangeResp, ApiError>;
    fn preflight(&self, r: &PreflightReq) -> Result<PreflightResp, ApiError>;
    fn heartbeat(&self, seq: u64, focused: bool, foreground: Option<&str>) -> Result<HeartbeatResp, ApiError>;
    fn events(&self, events: &[Event]) -> Result<(), ApiError>;
    fn end(&self) -> Result<(), ApiError>;
}

pub struct HttpApi {
    base: Url,
    agent: ureq::Agent,
    credential: std::sync::Mutex<Option<String>>,
}

impl HttpApi {
    pub fn new(base: Url) -> Self {
        let agent = ureq::Agent::config_builder()
            .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
            .timeout_global(Some(Duration::from_secs(8)))
            .http_status_as_error(false)
            .build()
            .into();
        Self { base, agent, credential: Default::default() }
    }

    fn post<B: Serialize, R: DeserializeOwned>(&self, path: &str, body: &B, auth: bool) -> Result<R, ApiError> {
        let url = self.base.join(path).map_err(|e| ApiError::Network(e.to_string()))?;
        let mut req = self.agent.post(url.as_str());
        if auth {
            let cred = self.credential.lock().unwrap().clone().ok_or(ApiError::Unauthorized)?;
            req = req.header("Authorization", &format!("Proctor {cred}"));
        }
        let mut resp = req.send_json(body).map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        match status {
            200..=299 => resp.body_mut().read_json().map_err(|e| ApiError::Network(e.to_string())),
            401 => Err(ApiError::Unauthorized),
            423 => Err(ApiError::Locked),
            _ => {
                let code =
                    resp.body_mut().read_json::<serde_json::Value>().ok().and_then(|v| v["error"]["code"].as_str().map(str::to_owned));
                Err(ApiError::Status(status, code))
            }
        }
    }
}

impl Api for HttpApi {
    fn exchange(&self, token: &str, machine: &str, version: &str) -> Result<ExchangeResp, ApiError> {
        let r: ExchangeResp = self.post(
            "/api/v1/proctor/exchange",
            &ExchangeReq { token, machine_name: machine, agent_version: version, os: "windows" },
            false,
        )?;
        *self.credential.lock().unwrap() = Some(r.credential.clone());
        Ok(r)
    }
    fn preflight(&self, r: &PreflightReq) -> Result<PreflightResp, ApiError> {
        self.post("/api/v1/proctor/preflight", r, true)
    }
    fn heartbeat(&self, seq: u64, focused: bool, foreground: Option<&str>) -> Result<HeartbeatResp, ApiError> {
        self.post("/api/v1/proctor/heartbeat", &HeartbeatReq { seq, focused, foreground_app: foreground }, true)
    }
    fn events(&self, events: &[Event]) -> Result<(), ApiError> {
        self.post::<_, serde_json::Value>("/api/v1/proctor/events", &EventsReq { events }, true).map(|_| ())
    }
    fn end(&self) -> Result<(), ApiError> {
        self.post::<_, serde_json::Value>("/api/v1/proctor/end", &serde_json::json!({}), true).map(|_| ())
    }
}
