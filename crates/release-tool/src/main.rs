//! Maintainer tool for the release trust chain. Run it on a machine you trust; the secret key never goes into CI.
//!
//!   release-tool keygen <dir>                         writes release-key.pub (commit it) and release-key.secret (keep offline)
//!   release-tool draft --version V [--min-version M] [--days N] [--revoke SHA]... --asset FILE:OS:ARCH ...
//!                                                     prints the manifest (hashes are computed from the files)
//!   release-tool sign <manifest.json> --key <release-key.secret>      prints the signed release-manifest.json
//!   release-tool resign <release-manifest.json> --key <release-key.secret> [--days N]
//!                                                     same content, fresh dates; for a scheduled job (checks the old signature first)
//!   release-tool verify <release-manifest.json> --pub <release-key.pub>
use sha2::{Digest, Sha256};
use std::{fs, process::exit};
use unicou_proctor_proto::manifest::{self, Manifest, Release};

fn die(msg: &str) -> ! {
    eprintln!("{msg}");
    exit(1)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Value following `--name`, every occurrence.
fn opts<'a>(args: &'a [String], name: &str) -> Vec<&'a str> {
    args.windows(2).filter(|w| w[0] == name).map(|w| w[1].as_str()).collect()
}

fn one<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    opts(args, name).into_iter().next()
}

fn read_secret(path: &str) -> ed25519_dalek::SigningKey {
    let text = fs::read_to_string(path).unwrap_or_else(|e| die(&format!("cannot read {path}: {e}")));
    let bytes = manifest::parse_pubkey(&text).unwrap_or_else(|| die("secret key file must hold 64 hex characters"));
    ed25519_dalek::SigningKey::from_bytes(&bytes)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("keygen") => {
            let dir = args.get(1).map(String::as_str).unwrap_or(".");
            let mut seed = [0u8; 32];
            getrandom::fill(&mut seed).unwrap_or_else(|e| die(&format!("no random source: {e}")));
            let key = ed25519_dalek::SigningKey::from_bytes(&seed);
            let secret = format!("{dir}/release-key.secret");
            if fs::exists(&secret).unwrap_or(false) {
                die(&format!("{secret} already exists; refusing to overwrite a release key"));
            }
            fs::write(format!("{dir}/release-key.pub"), format!("{}\n", hex(&key.verifying_key().to_bytes()))).unwrap();
            fs::write(&secret, format!("{}\n", hex(&seed))).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&secret, fs::Permissions::from_mode(0o600));
            }
            println!("wrote {dir}/release-key.pub (copy it to release/release-key.pub and rebuild the agent)");
            println!("wrote {secret}: keep it offline and back it up; whoever holds it can approve builds");
        }
        Some("draft") => {
            let version = one(&args, "--version").unwrap_or_else(|| die("--version is required"));
            let days: u64 = one(&args, "--days").map_or(180, |d| d.parse().unwrap_or_else(|_| die("--days must be a number")));
            let mut releases = vec![];
            for a in opts(&args, "--asset") {
                let parts: Vec<&str> = a.rsplitn(3, ':').collect();
                let [arch, os, file] = parts[..] else { die("--asset must be FILE:OS:ARCH, e.g. unicou-proctor.exe:windows:x86_64") };
                let data = fs::read(file).unwrap_or_else(|e| die(&format!("cannot read {file}: {e}")));
                releases.push(Release { version: version.into(), os: os.into(), arch: arch.into(), sha256: hex(&Sha256::digest(data)) });
            }
            if releases.is_empty() {
                die("at least one --asset is required");
            }
            let now = now_ms();
            let m = Manifest {
                issued_at: now,
                expires_at: now + days * 86_400_000,
                min_version: one(&args, "--min-version").unwrap_or(version).into(),
                releases,
                revoked: opts(&args, "--revoke").into_iter().map(|s| s.to_ascii_lowercase()).collect(),
            };
            println!("{}", serde_json::to_string_pretty(&m).unwrap());
        }
        Some("sign") => {
            let path = args.get(1).unwrap_or_else(|| die("usage: sign <manifest.json> --key <secret>"));
            let key = read_secret(one(&args, "--key").unwrap_or_else(|| die("--key is required")));
            let text = fs::read_to_string(path).unwrap_or_else(|e| die(&format!("cannot read {path}: {e}")));
            // Refuse to sign something the agent could not parse.
            if serde_json::from_str::<Manifest>(&text).is_err() {
                die("not a valid manifest");
            }
            println!("{}", manifest::sign(&text, &key));
        }
        Some("resign") => {
            let path = args.get(1).unwrap_or_else(|| die("usage: resign <release-manifest.json> --key <secret> [--days N]"));
            let key = read_secret(one(&args, "--key").unwrap_or_else(|| die("--key is required")));
            let days: u64 = one(&args, "--days").map_or(30, |d| d.parse().unwrap_or_else(|_| die("--days must be a number")));
            let text = fs::read_to_string(path).unwrap_or_else(|e| die(&format!("cannot read {path}: {e}")));
            // Only renew what this key signed: a file that was changed on the way is not signed again.
            let mut m = manifest::verify(&text, &key.verifying_key().to_bytes())
                .unwrap_or_else(|e| die(&format!("old manifest is not ours: {e:?}")));
            let now = now_ms();
            m.issued_at = now;
            m.expires_at = now + days * 86_400_000;
            println!("{}", manifest::sign(&serde_json::to_string_pretty(&m).unwrap(), &key));
        }
        Some("verify") => {
            let path = args.get(1).unwrap_or_else(|| die("usage: verify <release-manifest.json> --pub <file>"));
            let pubkey = fs::read_to_string(one(&args, "--pub").unwrap_or_else(|| die("--pub is required"))).unwrap_or_default();
            let key = manifest::parse_pubkey(&pubkey).unwrap_or_else(|| die("public key file must hold 64 hex characters"));
            let text = fs::read_to_string(path).unwrap_or_else(|e| die(&format!("cannot read {path}: {e}")));
            match manifest::verify(&text, &key) {
                Ok(m) => {
                    let left = m.expires_at.saturating_sub(now_ms()) / 86_400_000;
                    println!("signature valid; {} release(s), {} revoked, expires in {left} day(s)", m.releases.len(), m.revoked.len());
                    if now_ms() > m.expires_at {
                        die("but the manifest has expired");
                    }
                }
                Err(e) => die(&format!("INVALID: {e:?}")),
            }
        }
        _ => die("usage: release-tool keygen <dir> | draft … | sign <manifest.json> --key <secret> | verify <signed.json> --pub <file>"),
    }
}
