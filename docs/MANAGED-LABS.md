# Managed labs (assurance level `managed`)

Software on a student's own computer cannot prove it has not been changed. On machines the school controls, the operating
system can refuse to run anything that is not approved, and that is the strongest protection this project can offer without
kernel code. This guide lists what a lab image should enforce. **None of it has been run on real lab machines yet**; treat
each step as a checklist to validate on one test machine first.

## Windows
1. **Firmware:** Secure Boot on, firmware password set, boot order locked (no USB boot), TPM 2.0 enabled.
2. **Disk:** BitLocker with TPM protector, so the image cannot be edited offline.
3. **Accounts:** exam sessions run as a standard user with no administrator rights; the administrator password is not known to students.
4. **Application control (WDAC):** deploy a policy that allows only Windows, the agent, and the programs in `apps.json`.
   Start with an audit-mode policy built from the golden image (`New-CIPolicy -Level FilePublisher -FileName …`, then
   `ConvertFrom-CIPolicyXml`/`ConvertFrom-CIPolicy`), review what it would block, then enforce. Allow the agent by its file
   hash (taken from the signed release manifest) so no certificate is needed, and re-issue the policy on each release.
   The same policy keeps students from installing or running a modified agent or any other program.
5. **Kiosk:** use Assigned Access or Shell Launcher so the exam account's shell is the agent; with that, Task Manager and
   other escape routes are removed by the OS, not just by the agent's per-user policies.
6. **Install:** deploy `unicou-proctor-*.msi` (see `scripts/build-msi.ps1`) by GPO or Intune. Deployed packages do not get the
   "downloaded from the internet" mark, so SmartScreen does not warn.
7. **Apps:** write `%ProgramData%\UniCou Proctor\apps.json` (`installer/apps.example.json`) as administrator, readable but not
   writable by students; install allowed programs with extensions and AI features off.
8. **Network:** allow only the exam server, the host of the release manifest (GitHub by default; without it agents report `unavailable` and the server decides) and the package/update sources IT chooses from the lab VLAN; this also removes a
   whole class of cheating that no program on the machine can see.

## macOS
Manage the machines with MDM: deploy the `.app` as a managed package (no Gatekeeper prompt for managed installs), restrict
installs to approved software, enable FileVault and a firmware password, keep System Integrity Protection on, and use a
kiosk or single-app mode profile where available. `apps.json` goes in `/Library/Application Support/UniCou Proctor/`.

## Linux
Boot a read-only, signed image: Secure Boot with a custom or distribution-signed chain, a dm-verity root file system, a
kiosk session that starts only the agent and the programs in `/etc/unicou-proctor/apps.json`, no local administrator login
for students. X11 is needed for foreground-program detection.

## Telling the server a machine is managed
The agent cannot prove this about itself. Options to settle with the server team: a per-lab secret installed with the
image and sent as a signed claim, a machine certificate from the school's own CA, or TPM attestation. Until then,
`managed` is a policy the teacher chooses to apply to a room, not something the server can verify.
