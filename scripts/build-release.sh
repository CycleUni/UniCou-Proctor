#!/usr/bin/env bash
# Deterministic release build of the agent. Prints "<sha256>  <path>" for the executable.
# The same source, toolchain and Cargo.lock give the same hash on the same OS/arch, whatever directory it is built in,
# so anyone can rebuild a release and compare it with the hash in the signed release manifest.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$(pwd)"
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || echo 0)}"
# Build paths must not leak into the binary.
flags="--remap-path-prefix=${root}=/src --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$(rustc --print sysroot)=/rustc"
# MSVC embeds a timestamp unless told not to.
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) flags="$flags -C link-arg=/Brepro" ;; esac
export RUSTFLAGS="$flags"
cargo build --release --locked -p unicou-proctor
exe="target/release/unicou-proctor"
[ -f "$exe.exe" ] && exe="$exe.exe"
if [ "$(uname -s)" = Darwin ]; then
  # The macOS linker stamps a UUID that depends on temporary paths. Replace it with one derived from the contents, then
  # sign ad-hoc again (the signature covers the header). Without this two builds of the same source differ by 48 bytes.
  codesign --remove-signature "$exe"
  python3 "$(dirname "$0")/normalize-macho.py" "$exe"
  codesign --force --sign - --identifier tw.unicou.proctor "$exe"
fi
if command -v sha256sum >/dev/null; then sha256sum "$exe"; else shasum -a 256 "$exe"; fi
