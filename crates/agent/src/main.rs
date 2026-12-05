//! unicou-proctor.exe
//!   unicou-proctor "unicou-proctor://start?token=…&api=https://…"   start an exam session (what the browser launches)
//!   unicou-proctor --install | --uninstall                          register / remove the protocol (run by the lab-image installer)
//!   --dev                                                           allow http://localhost API (development only)
mod api;
mod install;
mod platform;
mod session;
mod shell;
mod window;

use platform::Native;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use unicou_proctor_proto::deeplink;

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
        let api = api::HttpApi::new(req.api);
        let outcome = session::run(&api, &Native, &shell, &req.token, &now_ms, &|ms| std::thread::sleep(Duration::from_millis(ms)));
        if outcome == session::Outcome::Unauthorized {
            eprintln!("session refused by server");
        }
    })
}
