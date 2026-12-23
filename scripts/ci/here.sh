#!/usr/bin/env bash
# here.sh [out]   What the workflow on GitHub does, on this Linux computer and without its costs:
# all tests, the Linux, web and Windows releases, and the parts of Windows that Wine can show.
# Goes on after a failure and writes <out>/report.md, ready for a pull request. Takes one to two hours
# the first time. scripts/ci/setup-linux.sh installs what it needs.
set -uo pipefail
cd "$(dirname "$0")/../.."
out=$(realpath -m "${1:-target/here}")
mkdir -p "$out"
rm -f "$out"/*.log "$out"/*.json "$out/report.md"
# CI: a missing tool is an error, not a skipped test. The rest keeps the build small.
export CI=1 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 WINEDEBUG=-all
commit=$(git rev-parse --short HEAD)
[ -z "$(git status --porcelain --ignore-submodules)" ] || commit="$commit with uncommitted changes"
rows=""
bad=0

step() { # <file name> <what> <command>...
  local log="$out/$1.log" what=$2 start=$SECONDS result count
  shift 2
  echo "$what ... ($log)"
  if "$@" > "$log" 2>&1; then result=passed; else result=FAILED; bad=1; fi
  count=$(awk '/^test result:/ { ok += $4; no += $6; off += $8 } END { if (ok + no) printf "%d passed, %d failed, %d left out", ok, no, off }' "$log")
  echo "  $result in $(((SECONDS - start + 59) / 60)) min. $count"
  rows+="| $what | $result | ${count:--} | $(((SECONDS - start + 59) / 60)) min |"$'\n'
  [ $result = passed ] || grep -hE '^test .* FAILED|^error|panicked at' "$log" | sort -u | head -20
}

wine_tests() {
  # Wine 9 crashes at its start when TMPDIR is set.
  env -u TMPDIR CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine cargo test --no-fail-fast --target x86_64-pc-windows-gnu -p mote-core -p mote-physics
}

step tests "All tests on Linux, with releases for Linux, web and Windows (Wine) played and compared" scripts/ci/tests.sh all
step samples "Sample games released for Linux and web" scripts/ci/samples.sh "$out" linux web
step compare "The same game state on Linux and web" python3 scripts/ci/compare.py "$out"
step wine "Tests of the simulation as Windows programs (Wine)" wine_tests
step tools "The tools compile for Windows" cargo check --target x86_64-pc-windows-gnu -p mote-cli

{
  echo "Checked on $(. /etc/os-release && echo "$PRETTY_NAME"), commit $commit, $(date -u +%F)."
  echo
  echo "| Check | Result | Tests | Time |"
  echo "|---|---|---|---|"
  printf '%s' "$rows"
  echo
  echo "Not covered: macOS; a real Windows (Wine ran a game without scripts and the tests of the simulation, the"
  echo "tools were only compiled, and C# scripts for Windows can only be built there); a real graphics card"
  echo "(pictures come from a software renderer); gamepads and sound cards."
} > "$out/report.md"
cat "$out/report.md"
exit $bad
