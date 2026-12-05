# Releasing

The release key never leaves a maintainer's own machine and never goes into CI. Whoever holds it decides which builds
the agents and the server accept.

## One time: make the key
```bash
cargo run --release -p unicou-release-tool -- keygen ~/unicou-keys
cp ~/unicou-keys/release-key.pub release/release-key.pub   # commit this; it is compiled into the agent
```
Back up `release-key.secret` offline (a second maintainer's safe, a hardware-encrypted drive). Losing it means every agent
in the field must be replaced; leaking it means anyone can approve their own build. Until `release/release-key.pub` holds
a real key, builds report `build_status: "unpinned"`.

## Each release
1. Tag `vX.Y.Z` and push the tag. The `release` workflow builds Linux, macOS (Apple silicon) and Windows with
   `scripts/build-release.sh`, attaches provenance attestations, and opens a **draft** GitHub release with the files and
   their hashes.
2. Download the three executables. For the macOS app, build with `scripts/package-macos.sh` from the same tag and use the
   executable inside the `.app` (it is the same file).
3. Check that a rebuild matches (any maintainer, any directory): `./scripts/build-release.sh` and compare the printed hash.
4. Draft and sign the manifest on your own machine:
```bash
T=target/debug/unicou-release-tool   # or cargo run -p unicou-release-tool --
$T draft --version 0.2.0 --days 180 \
   --asset unicou-proctor-linux-x86_64:linux:x86_64 \
   --asset unicou-proctor-macos-aarch64:macos:aarch64 \
   --asset unicou-proctor-windows-x86_64.exe:windows:x86_64 > manifest.json
$T sign manifest.json --key ~/unicou-keys/release-key.secret > release-manifest.json
$T verify release-manifest.json --pub release/release-key.pub
```
5. Attach `release-manifest.json` to the draft release and publish it. Agents read it from
   `https://github.com/<owner>/<repo>/releases/latest/download/release-manifest.json`: put that URL in
   `release/manifest-url.txt` (https only) and rebuild. If the file does not hold a URL, agents fall back to
   `/api/v1/proctor/release-manifest` on the exam server, which then has to serve the same file.

## Revoking a build, re-signing
* Revoke: draft a new manifest with `--revoke <sha256>` (repeat for several) and a higher `--min-version` if needed, sign, publish.
* Re-sign before it expires (default 180 days; set a calendar reminder). An expired list does not stop exams: agents report
  `build_status: "expired"` and the server decides. Expiry only limits how long someone can replay an old list to hide a revocation.
* A manifest is only as fresh as its `issued_at`; keep the last few so a rollback is possible.

## Automatic renewal
`release-tool resign release-manifest.json --key <secret> --days 30 > new.json` keeps the content and sets fresh dates; it
refuses a manifest that this key did not sign. Run it from a monthly scheduled job and replace the served file with `new.json`.
That job needs the secret key, so the key then lives on the machine that runs it; keep it as a secret there (never in the
repo or in logs) and accept that whoever controls that machine can sign any manifest. Without a job, re-sign by hand.

## Anyone can verify a download
```bash
gh attestation verify unicou-proctor-windows-x86_64.exe --repo <owner>/<repo>
sha256sum unicou-proctor-windows-x86_64.exe     # compare with release-manifest.json
```
