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
| Scheme registration | `--install` (registry, HKLM if admin) | `scripts/package-macos.sh` → `.app` | `--install` (.desktop + xdg-mime) |
| Task-switch keys swallowed | yes (low-level hook; not Ctrl+Alt+Del) | no — focus loss is detected and reported | no — same |
| Which program is in front | yes | yes (`lsappinfo`) | X11 only (`xdotool`); on Wayland only window focus is known |
| Monitors / VM / process list | Win32 / CPUID+BIOS / ToolHelp | `system_profiler` / `sysctl` / `ps` | DRM / DMI / `/proc` |
| Trust store for HTTPS | system (schannel) | system keychain | system OpenSSL |

The honest limit: only Windows can block switching keys. Elsewhere the exam relies on detection and the teacher's view,
so use `record` mode there unless the room is otherwise locked down.

## Develop

```bash
cargo test                       # proto + agent logic, any OS
cargo check --target x86_64-pc-windows-msvc   # after: rustup target add x86_64-pc-windows-msvc
cargo run -p unicou-proctor -- --dev "unicou-proctor://start?token=…&api=http://localhost:8787"
```

Linux needs `libwebkit2gtk-4.1-dev libgtk-3-dev libssl-dev pkg-config` to build.

Not verified on this machine: Linux build (CI only) and everything that touches a real Windows desktop.
Assumed, not yet in the server spec: endpoints live under `/api/v1/proctor/*`, and events are sent as `{"events":[…]}`.
