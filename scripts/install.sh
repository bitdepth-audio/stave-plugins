#!/usr/bin/env bash
# Build → bundle → validate → fresh-inode install, with the factory
# presets as .vstpreset files in the VST3 preset folder, one command.
# Exists because of two footguns: bundling without building (a stale
# dylib once passed validation), and cp -R over a bundle a running host
# has mapped (see fresh_install in lib/bundle-common.sh).
#
# Usage: scripts/install.sh <crate-name> [release|debug]
#
# Validators run when available: VALIDATOR (or target/vst3sdk, see
# scripts/validate-formats.sh) for VST3, clap-validator on PATH for CLAP.
set -euo pipefail
source "$(dirname "$0")/lib/bundle-common.sh"
CRATE="${1:?usage: install.sh <crate-name> [release|debug]}"
PROFILE="${2:-release}"
cd "$REPO_ROOT"

# shellcheck disable=SC2046
cargo build $(profile_args "$PROFILE") -p "$CRATE"
VST3=$(make_bundle "$CRATE" "$PROFILE" build vst3)
CLAP=$(make_bundle "$CRATE" "$PROFILE" build clap)

validator=$(vst3_validator)
if [[ -x "$validator" ]]; then
  "$validator" "$VST3" 2>&1 | grep "Result:" || { echo "Steinberg validation FAILED" >&2; exit 1; }
else
  echo "note: Steinberg validator not found — set VALIDATOR (skipping)"
fi
if command -v clap-validator >/dev/null; then
  # Colour codes stripped (as validate-formats.sh does): the summary
  # line is coloured even through a pipe.
  clap-validator validate "$CLAP" 2>&1 | sed $'s/\x1b\[[0-9;]*m//g' | tail -1 | grep -q " 0 failed" || {
    echo "clap-validator FAILED" >&2; exit 1; }
else
  echo "note: clap-validator not on PATH (skipping)"
fi

fresh_install "$VST3" "$USER_VST3_DIR"
fresh_install "$CLAP" "$USER_CLAP_DIR"
export_presets "$VST3" "$USER_PRESET_DIR"
echo "installed $(basename "$VST3" .vst3) (VST3 + CLAP, fresh inodes; presets in $USER_PRESET_DIR)"
