#!/usr/bin/env bash
# Everything a checkout needs before `cargo build` that is not in git.
# stave's CI ("plugins against this change") runs this too, so a new
# prerequisite goes here, not into stave's workflow.
#
# Today: Splinter's one-shots (scripts/splinter-samples.sh).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
"$ROOT/scripts/splinter-samples.sh"
