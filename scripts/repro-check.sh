#!/usr/bin/env bash
# Builds the agent twice from two different directories and fails if the executables differ.
set -euo pipefail
src="$(cd "$(dirname "$0")/.." && pwd)"
epoch="$(git -C "$src" log -1 --format=%ct 2>/dev/null || echo 0)"
hashes=()
for name in first-copy second-copy-with-a-longer-name; do
  dir="$(mktemp -d)/$name"
  mkdir -p "$dir"
  tar -C "$src" --exclude=./target --exclude=./.git -cf - . | tar -C "$dir" -xf -
  h="$(SOURCE_DATE_EPOCH=$epoch "$dir/scripts/build-release.sh" | tail -1 | cut -d' ' -f1)"
  echo "$name: $h"
  hashes+=("$h")
done
[ "${hashes[0]}" = "${hashes[1]}" ] && echo "reproducible" || { echo "NOT reproducible"; exit 1; }
