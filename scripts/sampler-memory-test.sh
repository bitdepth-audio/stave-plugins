#!/usr/bin/env bash
# The streaming memory bound on a 10 GiB library (docs/sampler/design.md §4,
# crates/samplecore/tests/memory.rs), for the shared build host:
#
#   * waits until the 1-minute load average is under 8 (it is a heavy job
#     on a machine other builds share), then runs each pass once;
#   * writes the library under ~/work (checking 15 GiB free first) and
#     deletes it when done, pass or fail;
#   * builds through ~/bin/cargo-capped (one cargo at a time), then runs the
#     test binary itself under nice 10, so the long storm holds no cargo lock;
#   * two passes: with the page cache bypassed (F_NOCACHE: every read hits the
#     disk), then with it.
#
# Usage: scripts/sampler-memory-test.sh [storm seconds, default 600]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SECONDS_STORM="${1:-600}"
LIB="$HOME/work/sampler-10g-library"
CARGO="${CARGO_CAPPED:-$HOME/bin/cargo-capped}"

load1() { sysctl -n vm.loadavg 2>/dev/null | awk '{print $2}' || uptime | sed 's/.*averages*: *//' | cut -d' ' -f1; }
wait_quiet() {
  local tries=0
  while awk -v l="$(load1)" 'BEGIN { exit !(l >= 8) }'; do
    tries=$((tries + 1))
    if [ "$tries" -gt 360 ]; then echo "load stayed at 8 or more for an hour: not running" >&2; exit 1; fi
    echo "load $(load1): waiting for it to fall under 8"
    sleep 10
  done
}

free_gib=$(df -g "$HOME/work" | awk 'NR==2 {print $4}')
if [ "$free_gib" -lt 15 ]; then echo "only ${free_gib} GiB free under ~/work: need 15" >&2; exit 1; fi
trap 'rm -rf "$LIB"' EXIT

cd "$ROOT"
"$CARGO" build -q --release -p samplecore --example synth_library
BIN=$("$CARGO" test --release -p samplecore --test memory --no-run 2>&1 | sed -n 's/.*Executable .*(\(.*\))$/\1/p' | tail -1)
[ -x "$BIN" ] || { echo "no memory test binary" >&2; exit 1; }
wait_quiet
nice -n 10 "$ROOT/target/release/examples/synth_library" "$LIB"

for pass in nocache cached; do
  wait_quiet
  echo "== pass: $pass"
  if [ "$pass" = nocache ]; then export SAMPLECORE_NOCACHE=1; else unset SAMPLECORE_NOCACHE; fi
  SAMPLECORE_LIBRARY="$LIB" SAMPLECORE_STORM_S="$SECONDS_STORM" \
    nice -n 10 "$BIN" --ignored --nocapture
done
