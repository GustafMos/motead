#!/usr/bin/env bash
# The server program, and the check that it plays like the full engine.
set -euo pipefail
cd "$(dirname "$0")/../.."

cargo build --release -p mote-server
if cargo tree -p mote-server -e normal | grep -E 'wgpu|winit|cpal|cosmic-text|mote-(ui|render|audio|text)'; then
  echo "The server must not contain picture, interface or sound." >&2
  exit 1
fi
MOTE_SERVER="${CARGO_TARGET_DIR:-$PWD/target}/release/mote-server" cargo test -p mote-runtime --test server -- --ignored
