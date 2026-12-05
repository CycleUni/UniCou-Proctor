//! HTTP client for the Proctor endpoints (UniCou `docs/05-proctor-api.md` §4). Blocking on purpose: the agent has
//! one session and a 3-second cadence, so no async runtime is needed. TLS uses the operating system's trust store, which
//! is where a school's own CA would be installed on the lab image.
use crate::devkey::DeviceKey;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::time::Duration;
use unicou_proctor_proto::{attest, events::Event, wire::*};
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
    key: Box<dyn DeviceKey>,
    /// The server's latest challenge; the next signed request must echo it.
    nonce: std::sync::Mutex<String>,
}

impl HttpApi {
    pub fn new(base: Url, key: Box<dyn DeviceKey>) -> Self {
        let agent = ureq::Agent::config_builder()
            .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
            .timeout_global(Some(Duration::from_secs(8)))
            .http_status_as_error(false)
            .build()
            .into();
        Self { base, agent, credential: Default::default(), key, nonce: Default::default() }
    }

    fn post<B: Serialize, R: DeserializeOwned>(&self, path: &str, body: &B, auth: bool) -> Result<R, ApiError> {
        let url = self.base.join(path).map_err(|e| ApiError::Network(e.to_string()))?;
        let bytes = serde_json::to_vec(body).map_err(|e| ApiError::Network(e.to_string()))?;
        let mut req = self.agent.post(url.as_str()).header("Content-Type", "application/json");
        if auth {
            let cred = self.credential.lock().unwrap().clone().ok_or(ApiError::Unauthorized)?;
            let nonce = self.nonce.lock().unwrap().clone();
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
            let sig = self
                .key
                .sign(&attest::message(ts, "POST", url.path(), &nonce, &bytes))
                .ok_or_else(|| ApiError::Network("device key could not sign".into()))?;
            req = req
                .header("Authorization", &format!("Proctor {cred}"))
                .header(attest::H_TS, &ts.to_string())
                .header(attest::H_NONCE, &nonce)
                .header(attest::H_SIG, &sig);
        }
        let mut resp = req.send(&bytes[..]).map_err(|e| ApiError::Network(e.to_string()))?;
        if let Some(c) = resp.headers().get(attest::H_CHALLENGE).and_then(|v| v.to_str().ok()) {
            *self.nonce.lock().unwrap() = c.to_owned();
        }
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

impl HttpApi {
    /// The signed release list, from `from` or else from next to the API. `None` on any failure: the caller treats that as
    /// "unavailable". The signature, not the place it is fetched from, is what makes the content trustworthy.
    pub fn release_manifest(&self, from: Option<&Url>) -> Option<String> {
        let default = self.base.join("/api/v1/proctor/release-manifest").ok()?;
        let mut resp = self.agent.get(from.unwrap_or(&default).as_str()).call().ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.body_mut().with_config().limit(256 * 1024).read_to_string().ok()
    }
}

impl Api for HttpApi {
    fn exchange(&self, token: &str, machine: &str, version: &str) -> Result<ExchangeResp, ApiError> {
        let r: ExchangeResp = self.post(
            "/api/v1/proctor/exchange",
            &ExchangeReq { token, machine_name: machine, agent_version: version, os: std::env::consts::OS, device_key: &self.key.info() },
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devkey::SoftKey;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    type Received = Vec<(String, Vec<u8>)>;

    /// Answers `n` requests on a local port and returns what it received, header block and body of each.
    fn serve(n: usize) -> (Url, std::thread::JoinHandle<Received>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let h = std::thread::spawn(move || {
            let mut got = vec![];
            for i in 0..n {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = vec![];
                let mut chunk = [0u8; 4096];
                let (head, body) = loop {
                    let k = s.read(&mut chunk).unwrap();
                    buf.extend_from_slice(&chunk[..k]);
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..p]).to_string();
                        let len = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if buf.len() >= p + 4 + len {
                            break (head, buf[p + 4..p + 4 + len].to_vec());
                        }
                    }
                };
                got.push((head, body));
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Proctor-Challenge: next-{i}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                );
                s.write_all(resp.as_bytes()).unwrap();
            }
            got
        });
        (url, h)
    }

    fn header(head: &str, name: &str) -> String {
        head.lines()
            .find_map(|l| {
                l.to_ascii_lowercase().starts_with(&name.to_ascii_lowercase()).then(|| l.split_once(':').unwrap().1.trim().to_owned())
            })
            .unwrap_or_default()
    }

    #[test]
    fn requests_are_signed_and_the_challenge_is_echoed() {
        let (url, server) = serve(2);
        let key = SoftKey::generate().unwrap();
        let public = key.info().public;
        let api = HttpApi::new(url, Box::new(key));
        *api.credential.lock().unwrap() = Some("cred".into());
        api.events(&[]).unwrap();
        api.end().unwrap();
        let got = server.join().unwrap();
        for (i, (head, body)) in got.iter().enumerate() {
            assert_eq!(header(head, "authorization"), "Proctor cred");
            let nonce = header(head, "x-proctor-nonce");
            assert_eq!(nonce, if i == 0 { String::new() } else { "next-0".to_string() }, "nonce from the previous reply");
            let ts: u64 = header(head, "x-proctor-ts").parse().unwrap();
            let path = if i == 0 { "/api/v1/proctor/events" } else { "/api/v1/proctor/end" };
            let msg = attest::message(ts, "POST", path, &nonce, body);
            assert!(attest::verify_ed25519(&public, &msg, &header(head, "x-proctor-sig")), "request {i} signature");
        }
    }

    #[test]
    fn exchange_is_not_signed_but_carries_the_public_key() {
        let (url, server) = serve(1);
        let key = SoftKey::generate().unwrap();
        let public = key.info().public;
        let api = HttpApi::new(url, Box::new(key));
        let _ = api.exchange("tok", "pc", "0.1");
        let (head, body) = server.join().unwrap().remove(0);
        assert!(header(&head, "x-proctor-sig").is_empty());
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["device_key"]["public"], public);
        assert_eq!(v["device_key"]["alg"], "ed25519");
        assert_eq!(v["os"], std::env::consts::OS);
    }
}
