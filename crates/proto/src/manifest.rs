//! Signed release manifest: which builds of the agent are official, which are revoked, and until when this list may be
//! trusted. It is signed offline with the project's Ed25519 release key; the matching public key is compiled into the
//! agent. This replaces a commercial code-signing certificate as the project's own chain of trust (the operating
//! system does not know the key, so it still shows its own download warnings).
//!
//! The agent's own check is a courtesy and a defence in depth: a patched agent can skip it. The server must make the
//! same decision from the hash the agent reports (see docs/SECURITY.md).
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub os: String,
    pub arch: String,
    /// Lower-case hex SHA-256 of the executable.
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Milliseconds since the epoch. The list must be re-signed before `expires_at`, which bounds replay of an old list.
    pub issued_at: u64,
    pub expires_at: u64,
    /// Builds older than this are refused even if listed.
    pub min_version: String,
    pub releases: Vec<Release>,
    /// Hashes of builds that must no longer run, whatever `releases` says.
    #[serde(default)]
    pub revoked: Vec<String>,
}

/// What is stored and served: the exact manifest text that was signed, and the signature over those bytes.
#[derive(Debug, Serialize, Deserialize)]
pub struct Signed {
    pub manifest: String,
    /// Base64 Ed25519 signature of `manifest`'s UTF-8 bytes.
    pub signature: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildStatus {
    /// Signed list, not expired, this build is listed and not revoked.
    Verified,
    /// This build has no release key compiled in (a fork or development build): nothing to check against.
    Unpinned,
    /// The list could not be fetched. Not a verdict: the server decides from the hash alone.
    Unavailable,
    BadSignature,
    Expired,
    Revoked,
    /// Signed list does not contain this build's hash.
    UnknownBuild,
    /// Listed, but older than the list's minimum version.
    Outdated,
}

impl BuildStatus {
    /// Statuses that stop an exam which enforces restrictions. `Unpinned` and `Unavailable` do not: the first cannot be
    /// judged and the second must not lock students out because of a network fault. `Expired` does not either: a
    /// forgotten re-signing must not cancel every exam, and the server checks the hash against its own copy of the list.
    /// All of them are still reported, and the server decides.
    pub fn blocks(self) -> bool {
        !matches!(self, Self::Verified | Self::Unpinned | Self::Unavailable | Self::Expired)
    }
}

/// The running build, as measured at start-up.
pub struct Build<'a> {
    pub version: &'a str,
    pub os: &'a str,
    pub arch: &'a str,
    pub sha256: &'a str,
}

/// Public key as 64 hex characters (the format of `release/release-key.pub`); anything else means "no key pinned".
pub fn parse_pubkey(hex: &str) -> Option<[u8; 32]> {
    let hex = hex.trim();
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

#[derive(Debug, PartialEq, Eq)]
pub enum ManifestError {
    Malformed,
    BadSignature,
}

/// Checks the signature first and parses the manifest only if it holds.
pub fn verify(signed_json: &str, key: &[u8; 32]) -> Result<Manifest, ManifestError> {
    let signed: Signed = serde_json::from_str(signed_json).map_err(|_| ManifestError::Malformed)?;
    let key = VerifyingKey::from_bytes(key).map_err(|_| ManifestError::BadSignature)?;
    let raw = B64.decode(signed.signature.trim()).map_err(|_| ManifestError::Malformed)?;
    let raw: [u8; 64] = raw.try_into().map_err(|_| ManifestError::Malformed)?;
    key.verify(signed.manifest.as_bytes(), &Signature::from_bytes(&raw)).map_err(|_| ManifestError::BadSignature)?;
    serde_json::from_str(&signed.manifest).map_err(|_| ManifestError::Malformed)
}

/// Dotted numbers compared piecewise ("0.10.0" > "0.9.0"); anything non-numeric counts as 0.
fn version_lt(a: &str, b: &str) -> bool {
    let parse = |s: &str| s.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (mut x, mut y) = (parse(a), parse(b));
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    x < y
}

/// The single decision: what the fetched list (if any) says about this build.
pub fn evaluate(pinned: Option<&[u8; 32]>, fetched: Option<&str>, build: &Build, now_ms: u64) -> BuildStatus {
    let Some(key) = pinned else { return BuildStatus::Unpinned };
    let Some(text) = fetched else { return BuildStatus::Unavailable };
    let m = match verify(text, key) {
        Ok(m) => m,
        Err(_) => return BuildStatus::BadSignature,
    };
    if now_ms > m.expires_at {
        return BuildStatus::Expired;
    }
    let hash = build.sha256.to_ascii_lowercase();
    if m.revoked.iter().any(|r| r.eq_ignore_ascii_case(&hash)) {
        return BuildStatus::Revoked;
    }
    let listed = m.releases.iter().any(|r| r.sha256.eq_ignore_ascii_case(&hash) && r.os == build.os && r.arch == build.arch);
    if !listed {
        return BuildStatus::UnknownBuild;
    }
    if version_lt(build.version, &m.min_version) {
        return BuildStatus::Outdated;
    }
    BuildStatus::Verified
}

/// Signs a manifest text; used by the release tool and by tests.
pub fn sign(manifest_text: &str, key: &ed25519_dalek::SigningKey) -> String {
    use ed25519_dalek::Signer;
    let sig = key.sign(manifest_text.as_bytes());
    serde_json::to_string_pretty(&Signed { manifest: manifest_text.to_owned(), signature: B64.encode(sig.to_bytes()) }).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }
    fn manifest(hash: &str) -> Manifest {
        Manifest {
            issued_at: 1_000,
            expires_at: 10_000,
            min_version: "0.2.0".into(),
            releases: vec![Release { version: "0.2.1".into(), os: "windows".into(), arch: "x86_64".into(), sha256: hash.into() }],
            revoked: vec![],
        }
    }
    fn signed(m: &Manifest) -> String {
        sign(&serde_json::to_string(m).unwrap(), &key())
    }
    fn build(hash: &str) -> Build<'_> {
        Build { version: "0.2.1", os: "windows", arch: "x86_64", sha256: hash }
    }
    fn pubkey() -> [u8; 32] {
        key().verifying_key().to_bytes()
    }

    #[test]
    fn listed_build_is_verified() {
        let t = signed(&manifest("aa"));
        assert_eq!(evaluate(Some(&pubkey()), Some(&t), &build("AA"), 5_000), BuildStatus::Verified);
    }

    #[test]
    fn without_key_or_list_there_is_no_verdict() {
        let t = signed(&manifest("aa"));
        assert_eq!(evaluate(None, Some(&t), &build("aa"), 5_000), BuildStatus::Unpinned);
        assert_eq!(evaluate(Some(&pubkey()), None, &build("aa"), 5_000), BuildStatus::Unavailable);
        assert!(!BuildStatus::Unavailable.blocks() && !BuildStatus::Unpinned.blocks());
    }

    #[test]
    fn tampered_list_or_wrong_key_is_rejected() {
        let t = signed(&manifest("aa")).replace("aa", "bb");
        assert_eq!(evaluate(Some(&pubkey()), Some(&t), &build("bb"), 5_000), BuildStatus::BadSignature);
        let other = SigningKey::from_bytes(&[9u8; 32]).verifying_key().to_bytes();
        let t = signed(&manifest("aa"));
        assert_eq!(evaluate(Some(&other), Some(&t), &build("aa"), 5_000), BuildStatus::BadSignature);
        assert_eq!(evaluate(Some(&pubkey()), Some("not json"), &build("aa"), 5_000), BuildStatus::BadSignature);
    }

    #[test]
    fn expired_revoked_unknown_and_old_builds_are_refused() {
        let t = signed(&manifest("aa"));
        assert_eq!(evaluate(Some(&pubkey()), Some(&t), &build("aa"), 10_001), BuildStatus::Expired);
        assert_eq!(evaluate(Some(&pubkey()), Some(&t), &build("zz"), 5_000), BuildStatus::UnknownBuild);
        let mut m = manifest("aa");
        m.revoked = vec!["AA".into()];
        assert_eq!(evaluate(Some(&pubkey()), Some(&signed(&m)), &build("aa"), 5_000), BuildStatus::Revoked);
        let mut m = manifest("aa");
        m.min_version = "0.10.0".into();
        assert_eq!(evaluate(Some(&pubkey()), Some(&signed(&m)), &build("aa"), 5_000), BuildStatus::Outdated);
        // A listed hash for another platform does not vouch for this one.
        let mut b = build("aa");
        b.os = "linux";
        assert_eq!(evaluate(Some(&pubkey()), Some(&t), &b, 5_000), BuildStatus::UnknownBuild);
        assert!(BuildStatus::Revoked.blocks() && !BuildStatus::Expired.blocks() && !BuildStatus::Verified.blocks());
    }

    #[test]
    fn pubkey_hex_parses_strictly() {
        assert_eq!(parse_pubkey(&"07".repeat(32)), Some([7u8; 32]));
        assert_eq!(parse_pubkey("UNSET"), None);
        assert_eq!(parse_pubkey(&"zz".repeat(32)), None);
    }

    #[test]
    fn version_order_is_numeric() {
        assert!(version_lt("0.9.0", "0.10.0"));
        assert!(!version_lt("1.0", "1.0.0"));
    }
}
