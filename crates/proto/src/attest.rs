//! Request signing with a per-session device key. The agent makes a fresh key pair when it starts (inside the TPM
//! where the platform offers one), sends the public half when it swaps the launch token for a credential, and signs
//! every later request. The server accepts a request only if it carries a valid signature, a recent timestamp and the
//! nonce from its previous reply, so a stolen credential alone is useless and recorded requests cannot be replayed.
//!
//! What this does not prove: that the key really sits in a TPM (`storage` is the agent's own claim until TPM key
//! attestation is added), or that the process holding it is the official build.
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const H_TS: &str = "X-Proctor-Ts";
pub const H_NONCE: &str = "X-Proctor-Nonce";
pub const H_SIG: &str = "X-Proctor-Sig";
/// Response header carrying the nonce the next request must echo.
pub const H_CHALLENGE: &str = "X-Proctor-Challenge";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Alg {
    /// Signature over the message bytes.
    #[serde(rename = "ed25519")]
    Ed25519,
    /// ECDSA over the SHA-256 of the message, raw `r || s` (64 bytes). Used for TPM-held keys.
    #[serde(rename = "ecdsa-p256")]
    EcdsaP256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Storage {
    Software,
    /// Created through the platform's TPM crypto provider. Self-reported.
    Tpm,
}

/// Sent once, in the exchange request.
#[derive(Debug, Clone, Serialize)]
pub struct DeviceKeyInfo {
    pub alg: Alg,
    /// Base64: raw 32 bytes (Ed25519) or the 64-byte `X || Y` point (P-256).
    pub public: String,
    pub storage: Storage,
}

/// Exactly the bytes that are signed.
pub fn message(ts_ms: u64, method: &str, path: &str, nonce: &str, body: &[u8]) -> Vec<u8> {
    let body_hash: String = Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect();
    format!("UNICOU-PROCTOR-REQ-V1\n{ts_ms}\n{}\n{path}\n{nonce}\n{body_hash}", method.to_ascii_uppercase()).into_bytes()
}

/// Reference check for Ed25519 keys (what the server does); also used by the tests.
pub fn verify_ed25519(public_b64: &str, msg: &[u8], sig_b64: &str) -> bool {
    let (Ok(pk), Ok(sig)) = (B64.decode(public_b64), B64.decode(sig_b64)) else { return false };
    let (Ok(pk), Ok(sig)) = (<[u8; 32]>::try_from(pk), <[u8; 64]>::try_from(sig)) else { return false };
    VerifyingKey::from_bytes(&pk).is_ok_and(|k| k.verify(msg, &Signature::from_bytes(&sig)).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn signature_covers_every_field() {
        let sk = SigningKey::from_bytes(&[3u8; 32]);
        let public = B64.encode(sk.verifying_key().to_bytes());
        let m = message(1000, "post", "/api/v1/proctor/heartbeat", "n1", b"{}");
        let sig = B64.encode(sk.sign(&m).to_bytes());
        assert!(verify_ed25519(&public, &m, &sig));
        for changed in [
            message(1001, "post", "/api/v1/proctor/heartbeat", "n1", b"{}"),
            message(1000, "post", "/api/v1/proctor/events", "n1", b"{}"),
            message(1000, "post", "/api/v1/proctor/heartbeat", "n2", b"{}"),
            message(1000, "post", "/api/v1/proctor/heartbeat", "n1", b"{ }"),
        ] {
            assert!(!verify_ed25519(&public, &changed, &sig));
        }
        assert!(!verify_ed25519(&public, &m, "AAAA"));
    }

    #[test]
    fn method_is_case_insensitive_in_the_message() {
        assert_eq!(message(1, "post", "/p", "", b""), message(1, "POST", "/p", "", b""));
    }
}
