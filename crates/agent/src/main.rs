//! unicou-proctor.exe
//!   unicou-proctor "unicou-proctor://start?token=…&api=https://…"   start an exam session (what the browser launches)
//!   unicou-proctor --install | --uninstall                          register / remove the protocol (run by the lab-image installer)
//!   --dev                                                           allow http://localhost API (development only)
mod api;
mod devkey;
mod install;
mod platform;
mod session;
mod shell;
mod window;

use platform::{Native, Platform};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use unicou_proctor_proto::deeplink;

/// The lab's allowed-programs catalog: UNICOU_PROCTOR_APPS (development), else the machine-wide file written by IT.
fn load_catalog() -> unicou_proctor_proto::catalog::Catalog {
    let path = std::env::var_os("UNICOU_PROCTOR_APPS").map(std::path::PathBuf::from).unwrap_or_else(|| {
        if cfg!(windows) {
            std::path::Path::new(&std::env::var_os("ProgramData").unwrap_or_default()).join("UniCou Proctor").join("apps.json")
        } else if cfg!(target_os = "macos") {
            "/Library/Application Support/UniCou Proctor/apps.json".into()
        } else {
            "/etc/unicou-proctor/apps.json".into()
        }
    });
    match std::fs::read_to_string(&path) {
        Ok(text) => unicou_proctor_proto::catalog::Catalog::parse(&text).unwrap_or_else(|e| {
            eprintln!("ignoring {}: {e}", path.display());
            Default::default()
        }),
        Err(_) => Default::default(), // no catalog: allowed programs can be recognised but not started
    }
}

/// SHA-256 of this executable, sent with preflight so the server can allow-list released builds.
fn exe_sha256() -> String {
    use sha2::{Digest, Sha256};
    std::env::current_exe()
        .and_then(std::fs::read)
        .map(|b| Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect())
        .unwrap_or_default()
}

/// Only one exam agent per machine: a second copy could be used to hold a clean session while cheating in another.
/// The lock lives as long as the process (the file is deliberately leaked).
fn single_instance() -> bool {
    let path = std::env::temp_dir().join("unicou-proctor.lock");
    let Ok(file) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path) else { return true };
    if file.try_lock().is_err() {
        return false;
    }
    Box::leak(Box::new(file));
    true
}

/// Release public key compiled in (`release/release-key.pub`); anything but 64 hex characters means "none pinned".
const RELEASE_KEY: &str = include_str!("../../../release/release-key.pub");

/// Where the signed release list is published (`release/manifest-url.txt`), e.g. a GitHub release asset. Anything that is
/// not an https URL means "next to the API". Plain http is never used for it.
const MANIFEST_URL: &str = include_str!("../../../release/manifest-url.txt");

fn manifest_url() -> Option<url::Url> {
    url::Url::parse(MANIFEST_URL.trim()).ok().filter(|u| u.scheme() == "https")
}

/// What the signed release list says about this very executable.
fn build_status(api: &api::HttpApi, hash: &str) -> unicou_proctor_proto::manifest::BuildStatus {
    use unicou_proctor_proto::manifest;
    let pinned = manifest::parse_pubkey(RELEASE_KEY);
    // Only fetch when there is a key to check it against.
    let fetched = pinned.and_then(|_| api.release_manifest(manifest_url().as_ref()));
    let build = manifest::Build { version: session::VERSION, os: std::env::consts::OS, arch: std::env::consts::ARCH, sha256: hash };
    manifest::evaluate(pinned.as_ref(), fetched.as_deref(), &build, now_ms())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dev = args.iter().any(|a| a == "--dev");
    match args.first().map(String::as_str) {
        Some("--install") => {
            match install::install() {
                Ok(scope) => println!("registered unicou-proctor:// ({scope}-wide)"),
                Err(e) => {
                    eprintln!("install failed: {e}");
                    std::process::exit(1);
                }
            }
            return;
        }
        Some("--uninstall") => {
            install::uninstall();
            return;
        }
        _ => {}
    }
    if !single_instance() {
        eprintln!("UniCou Proctor is already running");
        std::process::exit(3);
    }
    // A previous run may have crashed with OS restrictions applied; put them back before anything else.
    Native.harden_os(false);
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    // Windows/Linux pass the link as an argument; macOS delivers it later as an event (see window.rs).
    if let Some(link) = args.iter().find(|a| !a.starts_with("--")) {
        let _ = tx.send(link.clone());
    } else if !cfg!(target_os = "macos") {
        eprintln!("usage: unicou-proctor <unicou-proctor://start?token=…&api=…> | --install | --uninstall");
        std::process::exit(2);
    }
    window::run(tx, move |shell| {
        let Ok(link) = rx.recv() else { return };
        let req = match deeplink::parse(&link, dev) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("invalid launch link: {e:?}");
                return;
            }
        };
        let Some(key) = devkey::new_key() else {
            eprintln!("no secure random source; cannot start");
            return;
        };
        let api = api::HttpApi::new(req.api, key);
        let hash = exe_sha256();
        let build_status = build_status(&api, &hash);
        let outcome = session::run(
            &api,
            &Native,
            &shell,
            &req.token,
            &session::Env { exe_sha256: &hash, build_status, catalog: &load_catalog() },
            &now_ms,
            &|ms| std::thread::sleep(Duration::from_millis(ms)),
        );
        if outcome == session::Outcome::Unauthorized {
            eprintln!("session refused by server");
        }
    })
}
