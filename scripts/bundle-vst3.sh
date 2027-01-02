#!/usr/bin/env bash
# Bundle a stave cdylib into a macOS .vst3 bundle (does not build it;
# scripts/install.sh builds, bundles, validates and installs).
#
# Usage: scripts/bundle-vst3.sh <crate-name> [release|debug] [out-dir]
#
# Produces <out-dir>/<Name>.vst3/Contents/{Info.plist,PkgInfo,MacOS/<Name>,Resources/},
# and its factory presets as <out-dir>/Presets/<Vendor>/<Plugin>/*.vstpreset.
set -euo pipefail
source "$(dirname "$0")/lib/bundle-common.sh"
CRATE="${1:?usage: bundle-vst3.sh <crate-name> [release|debug] [out-dir]}"
BUNDLE=$(make_bundle "$CRATE" "${2:-release}" "${3:-build}" vst3)
export_presets "$BUNDLE" "$(dirname "$BUNDLE")/Presets"
echo "built: $BUNDLE"
