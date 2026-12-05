# Security model and coverage

Goal: the level of control that lockdown exam tools (Safe Exam Browser, Respondus-style lockdown browsers, test-centre
clients) give, for lab-room exams. This lists what the agent does, what it cannot do from user mode, and what the server
must provide. "Done" means implemented and covered by tests or a compile check on the platform named; nothing here has
yet been run on a real lab machine.

## Controls

| Area | Control | Windows | macOS | Linux |
| --- | --- | --- | --- | --- |
| **Environment** | One screen only | done | done | done |
| | No virtual machine (CPUID + BIOS identity; Hyper-V host is not a VM) | done | done (`kern.hv_vmm_present`) | done (DMI) |
| | Built-in blocklist (remote control, capture, messaging, AI assistants, VMs) + teacher's list; teacher can allow | done | done | done |
| | No remote-desktop session | done (`SM_REMOTESESSION`) | SSH only | SSH only |
| | No debugger attached | done | — | done (`TracerPid`) |
| | Server decides pass/fail; agent only reports | done | done | done |
| **Lock-down** (enforce mode only) | Swallow Win key, Ctrl+Esc, Alt+F4, Alt+Tab, Alt+Esc | done (low-level hook) | kiosk presentation options | not possible |
| | Task Manager, Lock, Sign out, Shut down, Change password removed; restored on exit **and repaired after a crash** | done (per-user policies) | covered by kiosk options | — |
| | Window hidden from screenshots, recording, screen sharing | done | done | not possible |
| | Clipboard emptied at start and every 3 s | done | done (`pbcopy`) | best effort (`wl-copy`/`xclip`/`xsel`) |
| | No context menu, print, save, view-source, devtools, downloads, drag-and-drop; browser shortcuts off | done | partly (page script) | partly (page script) |
| | Navigation limited to the exam site's origin; pop-ups denied | done | done | done |
| | Fresh private profile, no extensions | done | done | done |
| | Window ignores close requests | done | done | done |
| **Whitelist** | Allowed programs (e.g. IDE for a programming exam): switching kept open, window not forced on top, stray programs pulled back and reported | done | done | focus only |
| | Programs started from the lab's own `apps.json`, never from a path the server sends | done | done | done |
| **Monitoring** | Focus loss > 5 s (D-07), program switches, new blocked programs, second monitor, remote session | done | done | partly (X11) |
| | Always-on-top windows from other programs (AI overlays) | done | — | — |
| | Device clock moved during the exam (drift against the server's clock) | done | done | done |
| | Heartbeat every 3 s; connection warning before the server's grace period ends | done | done | done |
| **Integrity** | One agent per machine | done | done | done |
| | Agent SHA-256 sent with every check (server can allow-list released builds) | done | done | done |
| | One-time launch token, credential kept in memory only | done | done | done |
| | Official-build check against a **signed release list** (project key, offline; revocation and expiry) | done | done | done |
| | Every request signed with a per-session device key, with a server nonce and timestamp (no replay, stolen credential is useless) | done | done | done |
| | Device key held by the TPM (non-exportable, never stored) | done, **untested on hardware** | — (software key) | — (software key) |
| | Reproducible build (same source gives the same executable from any directory) | CI, informational | **verified locally** | CI, required |

## What no user-mode agent can do
* Block Ctrl+Alt+Del's own screen; run below the OS (kernel drivers are out of scope).
* Stop a second device (phone, tablet) or an HDMI capture card. Only a human invigilator in the room covers this.
* Defeat a determined user with administrator rights who patches the agent: it could send the right hash and clean
  reports, and sign requests with its own key. The release list and the hash allow-list stop honest mistakes, old
  builds and casual tampering; **proving which binary is running needs enforcement by the machine itself**, which is
  what the `managed` level does (see below and `docs/MANAGED-LABS.md`).
* Detect every VM. A hardened VM can hide its identity.

## Trust chain without a code-signing certificate
The project does not buy a certificate from a public CA. Trust comes from keys the project controls, plus anyone's ability
to rebuild and compare:

1. **Reproducible build.** `scripts/build-release.sh` pins the toolchain (`rust-toolchain.toml`), `Cargo.lock`
   (`--locked`) and strips build paths. `scripts/repro-check.sh` builds twice from different directories and compares
   hashes. Anyone can rebuild a tagged release and compare its hash with the manifest.
2. **Build provenance.** The release workflow attaches a GitHub build-provenance attestation to each file (verifiable
   with `gh attestation verify`), proving it came from this repository's workflow rather than a laptop.
3. **Signed release manifest** (`release-manifest.json`): per-platform hashes of official builds, a minimum version, a
   revocation list and an expiry (default 180 days; see `docs/RELEASING.md`). Signed with an Ed25519 key kept **offline** by the
   maintainers; the public half is `release/release-key.pub`, compiled into every agent. `crates/release-tool` makes
   the keys, drafts and signs the manifest (`docs/RELEASING.md`).
4. **The agent checks itself** at start: fetches the manifest from the URL in `release/manifest-url.txt` (a GitHub release
   asset by default; else `/api/v1/proctor/release-manifest` on the exam server), verifies the signature, expiry,
   revocation, minimum version and its own hash. In an enforcing exam, `revoked`, `outdated`, `bad_signature` and
   `unknown_build` stop the exam; `unpinned` (a fork with no key), `unavailable` (list could not be fetched) and `expired`
   (a forgotten re-signing) do not, and are reported as `build_status` so the **server decides**.
5. **The server enforces the same list** from the hash the agent sends. This is the real check; the agent's own is
   courtesy and defence in depth, because a patched agent can skip it.
6. **Per-session device key.** The agent makes a fresh key when it starts (a TPM key on Windows when available, otherwise
   software) and sends the public half with the launch-token exchange. Later requests carry `X-Proctor-Ts`,
   `X-Proctor-Nonce` and `X-Proctor-Sig` over `UNICOU-PROCTOR-REQ-V1 \n ts \n METHOD \n path \n nonce \n sha256(body)`
   (`proto/src/attest.rs`). The server answers each request with `X-Proctor-Challenge`, which the next request must echo.

What this costs: Windows SmartScreen and macOS Gatekeeper warn on first run of a download, because the OS does not know the
project's key. Lab machines deployed by GPO, Intune or MDM do not show these warnings.

What it does **not** give: when a student's own computer is untrusted, `exe_sha256`, `build_status`, `storage: "tpm"` and the
signed requests all come from the very process under suspicion. A patched agent can send correct values, and the key
it signs with is its own. Closing that gap needs either the OS to refuse unapproved code (managed labs) or TPM remote
attestation of boot state and key (not built: needs per-vendor certificate chains and a server-side verifier).

## Assurance levels
| Level | Requirement | For |
| --- | --- | --- |
| `standard` | Official build per the release list, device-key signed requests | ordinary classroom quizzes, student laptops |
| `managed` | `standard` plus a lab image enforcing the agent with the OS (Secure Boot, WDAC, kiosk shell): `docs/MANAGED-LABS.md` | certification and programming exams |

The server picks the level per exam. A level above `standard` is only as strong as the server's way of knowing the machine is
managed: today that is a lab-side secret or machine identity, to be designed with the server (not in this repo).

## Choices made on purpose
* No webcam, microphone, screen recording or room scan: privacy and cost. Process scans report only names that match
  the blocklist; the full process list never leaves the machine.
* Restrictions apply in `enforce` mode only. `record` mode observes and reports without locking anything.
* Allowed programs are a risk in themselves (an IDE can open a browser or carry an AI extension). The lab image should
  install them with extensions off (see `installer/apps.example.json`); a stray browser is reported and pulled back.

## What the server must add (not done; the main project was left untouched)
The agent already sends or expects the following, beyond `UniCou/docs/05-proctor-api.md`:
* Preflight request: `remote_session`, `debugger`, `exe_sha256`, `os`.
* Event kinds: `overlay`, `remote`; `tamper` with detail `debugger` or `clock_drift_ms=<n>`.
* Config: `block_clipboard`, `protect_capture` (default true), `allowed_apps` may name catalog ids (e.g. `vscode`).
* Heartbeat response `server_time` must be the real server clock in ms (used for clock-drift detection).
* Events are posted as `{"events":[…]}`; endpoints live under `/api/v1/proctor/*`.
* The manifest needs no server endpoint if `release/manifest-url.txt` points at a public URL such as a GitHub release asset.
  The server still needs its own copy of the list to check `exe_sha256`. Otherwise `GET /api/v1/proctor/release-manifest`
  serves the signed file unchanged.
* Exchange request adds `device_key: {alg: "ed25519"|"ecdsa-p256", public: <base64>, storage: "software"|"tpm"}`
  (ECDSA keys: 64-byte `X||Y`, signatures raw `r||s` over SHA-256 of the message).
* Every authenticated request: check `X-Proctor-Sig` against the session's device key, `X-Proctor-Ts` within about 30 s, and
  `X-Proctor-Nonce` equal to the last `X-Proctor-Challenge` issued for that session; reply with a fresh
  `X-Proctor-Challenge` (random, single use). Treat an invalid signature as a `tamper` event and refuse the request.
* Preflight request adds `build_status` (`verified`, `unpinned`, `unavailable`, `bad_signature`, `expired`, `revoked`,
  `unknown_build`, `outdated`). Rule of thumb: refuse anything but `verified` for enforce exams that demand official builds, and
  always check `exe_sha256` against the same release list yourself.
* Exam setting for the assurance level (`standard` / `managed`) and how a managed machine proves itself.
* Rejecting an `exe_sha256` that is not a released build, and counting repeated `tamper` events, are server decisions.
