#!/usr/bin/env bash
# tests.sh all         every test that needs no other system
# tests.sh simulation  what can differ between systems: numbers, physics, scripts, snapshots
set -euo pipefail
cd "$(dirname "$0")/../.."
case "${1:-all}" in
  all)
    cargo test --no-fail-fast \
      -p mote-core -p mote-physics -p mote-crowd -p mote-land -p mote-collapse -p mote-shroud -p mote-text -p mote-ui -p mote-model -p mote-kit -p mote-packs -p mote-link -p mote-update -p mote-import -p mote-render -p mote-audio -p mote-steam \
      -p mote-script -p mote-runtime -p mote-agent -p mote-player \
      -p mote-cli
    scripts/ci/server.sh
    python3 scripts/licenses.py --check
    ;;
  simulation)
    # In release mode, because the sample games need most of it compiled that way anyway.
    cargo test --release --no-fail-fast -p mote-core -p mote-physics -p mote-crowd -p mote-land -p mote-script -p mote-runtime
    ;;
  *) echo "usage: tests.sh all|simulation" >&2; exit 2 ;;
esac
