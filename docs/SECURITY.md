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

## What no user-mode agent can do
* Block Ctrl+Alt+Del's own screen; run below the OS (kernel drivers are out of scope).
* Stop a second device (phone, tablet) or an HDMI capture card. Only a human invigilator in the room covers this.
* Defeat a determined user with administrator rights who patches the agent: it could send the right hash and clean
  reports. Signing the executable and enrolling lab machines (WDAC/AppLocker allow-list of the signed binary) raises
  the bar; hardware attestation would be the next step.
* Detect every VM. A hardened VM can hide its identity.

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
* Rejecting an `exe_sha256` that is not a released build, and counting repeated `tamper` events, are server decisions.
