# UniCou Proctor

Exam-room agent for [UniCou](../UniCou). The web page launches it with `unicou-proctor://start?token=…&api=…`; it
exchanges the one-time token, checks the machine, then shows the exam in a locked-down full-screen window and reports
heartbeats and events. Server contract (draft): `UniCou/docs/05-proctor-api.md`. Design notes: `docs/DESIGN.md`.

| crate | |
| --- | --- |
| `crates/proto` | Pure logic, tested on any OS: deep link parsing, config, preflight rules, VM detection, key blocking rules, focus/blur events, heartbeat state, wire types |
| `crates/agent` | The executable: `Platform` (OS facts), `Api` (HTTPS), `Shell` (WebView window), `session` (the flow, tested with fakes) |

## Platforms

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Exam window | WebView2 | WKWebView | WebKitGTK |
| Scheme registration | MSI (`scripts/build-msi.ps1`, registers in HKLM) or `--install` | `scripts/package-macos.sh` → `.app` | `--install` (.desktop + xdg-mime) |
| Task-switch keys | swallowed (low-level hook; not Ctrl+Alt+Del) | kiosk presentation options (no Cmd+Tab/Force Quit/Dock) | not blocked; focus loss is detected and reported |
| Which program is in front | yes | yes (`lsappinfo`) | X11 only (`xdotool`); on Wayland only window focus is known |
| Monitors / VM / process list | Win32 / CPUID+BIOS / ToolHelp | `system_profiler` / `sysctl` / `ps` | DRM / DMI / `/proc` |
| Trust store for HTTPS | system (schannel) | system keychain | system OpenSSL |

The honest limit: Windows and macOS restrict switching; Linux only detects and reports it, so use `record` mode there
unless the room is otherwise locked down. The MSI needs the WebView2 runtime (built into Windows 11; install the
Evergreen runtime on the lab image for Windows 10).

## Allowed programs (programming exams)

The exam names programs (`allowed_apps`, by id or executable); the lab decides what that means with `apps.json`
(see `installer/apps.example.json`): `%ProgramData%\UniCou Proctor\apps.json` on Windows,
`/Library/Application Support/UniCou Proctor/apps.json` on macOS, `/etc/unicou-proctor/apps.json` on Linux
(`UNICOU_PROCTOR_APPS` overrides it for development). Only entries in that file with a `path` are ever started.
While a whitelist is active, Alt+Tab / Cmd+Tab work, the exam window is not forced on top, and a program that is not
allowed is reported and the exam window is pulled back.

Security coverage, limits and what the server still has to add: [`docs/SECURITY.md`](docs/SECURITY.md).
Release trust chain and signing: [`docs/RELEASING.md`](docs/RELEASING.md). Locked-down lab machines: [`docs/MANAGED-LABS.md`](docs/MANAGED-LABS.md).

## Develop

```bash
cargo test                       # proto + agent logic, any OS
cargo check --target x86_64-pc-windows-msvc   # after: rustup target add x86_64-pc-windows-msvc
./scripts/repro-check.sh         # builds twice from different directories, compares hashes
cargo run -p unicou-proctor -- --dev "unicou-proctor://start?token=…&api=http://localhost:8787"
```

Linux needs `libwebkit2gtk-4.1-dev libgtk-3-dev libssl-dev pkg-config` to build.

Not verified on this machine: Linux build and the MSI (CI only), the Windows TPM key and Windows/Linux reproducibility (CI only), and everything that touches a real Windows desktop or macOS kiosk mode at runtime.
Assumed, not yet in the server spec: endpoints live under `/api/v1/proctor/*`, and events are sent as `{"events":[…]}`.
