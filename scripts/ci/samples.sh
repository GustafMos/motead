#!/usr/bin/env bash
# samples.sh <out> <target>...   Export the sample games, play a recording in each release and
# compare it with the project. Leaves in <out>: the players, recordings with fingerprints for
# compare.py, and the last picture of each run.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=$1; shift
mkdir -p "$out/players"
cargo build --release -p mote-cli
bin=${CARGO_TARGET_DIR:-target}/release
for game in coins roll; do
  for target in "$@"; do
    "$bin/mote" export "crates/mote-player/tests/games/$game" "$target" --out "$out/$game/$target" \
      --verify --record "$out/$game-$target.json"
    rm -rf "${out:?}/$game/$target"
  done
done
for f in mote mote-game; do
  for ext in "" .exe; do
    if [ -f "$bin/$f$ext" ]; then cp "$bin/$f$ext" "$out/players/"; fi
  done
done
