#!/usr/bin/env bash
# Rebuild Splinter's bundled one-shots from their sources. The WAVs are
# not in git (*.wav is ignored tree-wide; the repo has no large-asset
# store): what is committed is their provenance, plugins/splinter/samples/
# origins.csv (every source file, at a pinned commit, with its sha256) and
# manifest.csv (every one-shot, its license and its sha256). This fetches
# exactly the origin files, checks each sha256, and rebuilds the one-shots
# deterministically; build.rs then refuses any one-shot whose sha256 or
# license row does not match.
#
# Usage: scripts/splinter-samples.sh    (a no-op when every one-shot is present)
#
# Needs python3 (3.12, as the set was authored with) and network access to
# raw.githubusercontent.com. Scratch lives in $RUNNER_TEMP or target/.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SAMPLES="$ROOT/plugins/splinter/samples"
expected=$(($(wc -l < "$SAMPLES/manifest.csv") - 1))
present=$(find "$SAMPLES" -name '*.wav' | wc -l | tr -d ' ')
if [[ "$present" -eq "$expected" ]]; then
  echo "splinter samples: $present of $expected present"
  exit 0
fi
WORK="${RUNNER_TEMP:-$ROOT/target}/splinter-samples"
rm -rf "$WORK/out"
mkdir -p "$WORK"
# The venv: one per interpreter version and package pins, complete only
# once .complete is written last, so an interrupted or failed creation (no
# ensurepip, a failed pip) is rebuilt rather than reused half-made.
PACKAGES=(numpy==2.5.5 soundfile==0.14.0)
py=python3
command -v python3 >/dev/null && python3 -c '' 2>/dev/null || py=python
key=$("$py" -c 'import sys; print("py%d.%d" % sys.version_info[:2])')-$(printf '%s\n' "${PACKAGES[@]}" | cksum | cut -d' ' -f1)
VENV="$WORK/venv-$key"
# Its interpreter: bin/ on Unix, Scripts/ on Windows.
venv_python() {
  if [[ -x "$VENV/bin/python" ]]; then echo "$VENV/bin/python"; else echo "$VENV/Scripts/python.exe"; fi
}
if [[ ! -f "$VENV/.complete" ]]; then
  rm -rf "$VENV"
  "$py" -m venv "$VENV"
  "$(venv_python)" -m pip install --quiet "${PACKAGES[@]}"
  touch "$VENV/.complete"
fi
PY=$(venv_python)
"$PY" -I "$ROOT/plugins/splinter/tools/samples.py" fetch "$WORK/src" --origins "$SAMPLES/origins.csv"
"$PY" -I "$ROOT/plugins/splinter/tools/samples.py" build "$WORK/src" "$WORK/out"
(cd "$WORK/out" && find . -name '*.wav' -exec sh -c 'mkdir -p "$1/$(dirname "$2")" && cp "$2" "$1/$2"' _ "$SAMPLES" {} \;)
echo "splinter samples: rebuilt $(find "$SAMPLES" -name '*.wav' | wc -l | tr -d ' ') of $expected"
