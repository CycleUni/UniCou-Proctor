//! The per-session device key (see `unicou_proctor_proto::attest`). It exists only in memory for the life of the
//! process; nothing is written to disk, so there is no key file to copy.
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signer, SigningKey};
use unicou_proctor_proto::attest::{Alg, DeviceKeyInfo, Storage};

pub trait DeviceKey: Send + Sync {
    fn info(&self) -> DeviceKeyInfo;
    /// Base64 signature the server can check with the public key from `info()`.
    fn sign(&self, msg: &[u8]) -> Option<String>;
}

pub struct SoftKey(SigningKey);

impl SoftKey {
    pub fn generate() -> Option<Self> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).ok()?;
        Some(Self(SigningKey::from_bytes(&seed)))
    }
}

impl DeviceKey for SoftKey {
    fn info(&self) -> DeviceKeyInfo {
        DeviceKeyInfo { alg: Alg::Ed25519, public: B64.encode(self.0.verifying_key().to_bytes()), storage: Storage::Software }
    }
    fn sign(&self, msg: &[u8]) -> Option<String> {
        Some(B64.encode(self.0.sign(msg).to_bytes()))
    }
}

/// Best key the machine offers: TPM-backed where the platform provides one, otherwise software.
pub fn new_key() -> Option<Box<dyn DeviceKey>> {
    if let Some(k) = crate::platform::tpm_key() {
        return Some(k);
    }
    SoftKey::generate().map(|k| Box::new(k) as Box<dyn DeviceKey>)
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicou_proctor_proto::attest;

    #[test]
    fn soft_key_signs_what_the_server_can_verify() {
        let k = SoftKey::generate().unwrap();
        let msg = attest::message(5, "POST", "/x", "n", b"body");
        assert!(attest::verify_ed25519(&k.info().public, &msg, &k.sign(&msg).unwrap()));
    }

    #[test]
    fn every_session_gets_a_new_key() {
        assert_ne!(SoftKey::generate().unwrap().info().public, SoftKey::generate().unwrap().info().public);
    }
}
