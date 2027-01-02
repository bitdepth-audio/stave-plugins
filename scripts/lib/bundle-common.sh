# Shared by the bundle/install scripts — source, don't run.
#
#   STAVE_BUNDLE_VENDOR   reverse-DNS prefix for CFBundleIdentifier
#                         (default audio.bitdepth)
#   STAVE_BUNDLE_VERSION  CFBundleVersion (default 0.0.1)
#   CARGO_TARGET_DIR      honoured when locating the built dylib

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
STAVE_BUNDLE_VENDOR="${STAVE_BUNDLE_VENDOR:-audio.bitdepth}"
STAVE_BUNDLE_VERSION="${STAVE_BUNDLE_VERSION:-0.0.1}"
USER_VST3_DIR="${HOME}/Library/Audio/Plug-Ins/VST3"
USER_CLAP_DIR="${HOME}/Library/Audio/Plug-Ins/CLAP"
# The VST3 preset root: presets go in <vendor>/<plugin>/ under it, where
# VST3 hosts and the plugins' CLAP preset discovery look.
USER_PRESET_DIR="${HOME}/Library/Audio/Presets"

# cargo's flag for a profile name: release → --release, debug → (none).
profile_args() {
  case "$1" in
    release) echo "--release" ;;
    debug) ;;
    *) echo "--profile $1" ;;
  esac
}

# Crate name → CamelCase bundle name under the public brand:
# stave-multiband-comp-vst3 → BitdepthMultibandComp (Stave is the internal
# framework name; Bitdepth Audio is the brand a DAW shows).
bundle_name() {
  local base="${1%-vst3}"
  echo "bitdepth-${base#stave-}" | awk -F- '{for(i=1;i<=NF;i++) printf "%s%s", toupper(substr($i,1,1)), substr($i,2)}'
}

# The built dylib for <crate> <profile>; fails with the build command if absent.
dylib_path() {
  local path="${CARGO_TARGET_DIR:-${REPO_ROOT}/target}/$2/lib${1//-/_}.dylib"
  if [[ ! -f "$path" ]]; then
    echo "error: $path not found — run: cargo build --$2 -p $1" >&2
    return 1
  fi
  echo "$path"
}

# make_bundle <crate> <profile> <out-dir> <vst3|clap> — prints the bundle path.
make_bundle() {
  local crate=$1 profile=$2 out=$3 ext=$4 dylib name trimmed id path
  dylib=$(dylib_path "$crate" "$profile") || return 1
  name=$(bundle_name "$crate")
  trimmed="${crate%-vst3}"
  id="${STAVE_BUNDLE_VENDOR}.${trimmed#stave-}.${ext}"
  case "$out" in /*) ;; *) out="${REPO_ROOT}/${out}" ;; esac
  path="${out}/${name}.${ext}"

  rm -rf "$path"
  mkdir -p "$path/Contents/MacOS" "$path/Contents/Resources"
  cp "$dylib" "$path/Contents/MacOS/${name}"
  # Strip local symbols with the system strip (Cargo.toml says why not
  # rustc's), before the bundle is signed below.
  strip -x "$path/Contents/MacOS/${name}"
  echo "BNDL????" > "$path/Contents/PkgInfo"
  cat > "$path/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>English</string>
  <key>CFBundleExecutable</key><string>${name}</string>
  <key>CFBundleIdentifier</key><string>${id}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>${name}</string>
  <key>CFBundlePackageType</key><string>BNDL</string>
  <key>CFBundleShortVersionString</key><string>${STAVE_BUNDLE_VERSION}</string>
  <key>CFBundleSignature</key><string>????</string>
  <key>CFBundleVersion</key><string>${STAVE_BUNDLE_VERSION}</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
  # VST3 hosts read the plugin's name, vendor and kind (instrument or
  # effect) from moduleinfo.json without loading it; written from the
  # class the factory declares, so it cannot drift from the code.
  if [[ "$ext" == vst3 ]]; then
    cargo build --release -q -p stave-moduleinfo >&2 || return 1
    "${CARGO_TARGET_DIR:-${REPO_ROOT}/target}/release/stave-moduleinfo" "$path" "$STAVE_BUNDLE_VERSION" >&2 || return 1
  fi
  # Ad-hoc sign the bundle: the linker signs the dylib, but an unsigned
  # (or stale-signed) bundle is rejected by strict scanners such as
  # Live's ("code has no resources but signature indicates they must be
  # present").
  codesign --sign - --force --deep --timestamp=none "$path" >/dev/null 2>&1 || true
  echo "$path"
}

# fresh_install <bundle> <dest-dir>: remove, then copy. Never cp -R over
# an installed bundle — a running host that has it mapped gets its vnode
# poisoned and macOS SIGKILLs every later loader (exit 137).
fresh_install() {
  mkdir -p "$2"
  rm -rf "$2/$(basename "$1")"
  cp -R "$1" "$2/"
}

# The framework's CLI (`stave`), which exports a built VST3's factory
# presets: $STAVE_CLI, else built once from the linked checkout
# (scripts/link-framework.sh) or the rev Cargo.toml pins, into
# target/framework-cli/<rev>.
stave_cli() {
  if [[ -n ${STAVE_CLI:-} ]]; then echo "$STAVE_CLI"; return; fi
  local linked rev root
  linked=$(sed -n 's#^stave = { path = "\(.*\)/crates/stave" }#\1#p' "$REPO_ROOT/Cargo.toml" | head -1)
  if [[ -n $linked ]]; then
    root="${REPO_ROOT}/target/framework-cli/linked"
    cargo install -q --locked --root "$root" --path "$linked/tools/stave-cli" >&2 || return 1
  else
    rev=$(sed -n -E 's#^stave = \{ git = "[^"]+", (tag|rev) = "([^"]+)" \}#\2#p' "$REPO_ROOT/Cargo.toml" | head -1)
    root="${REPO_ROOT}/target/framework-cli/${rev}"
    if [[ ! -x "$root/bin/stave" ]]; then
      cargo install -q --locked --root "$root" --git https://github.com/stave-dsp/stave --rev "$rev" stave-cli >&2 || return 1
    fi
  fi
  echo "$root/bin/stave"
}

# export_presets <vst3 bundle> <preset root>: its factory presets as
# .vstpreset files, the bytes its own getState returns.
export_presets() {
  local cli
  cli=$(stave_cli) || return 1
  "$cli" presets export "$1" "$2" >/dev/null
}

# Every plugin crate in the workspace.
plugin_crates() {
  local toml
  for toml in "${REPO_ROOT}"/plugins/*/Cargo.toml; do
    grep -m1 '^name' "$toml" | cut -d'"' -f2
  done
}

# The Steinberg validator: $VALIDATOR, else the SDK build under target/vst3sdk.
vst3_validator() {
  echo "${VALIDATOR:-$(ls "${REPO_ROOT}"/target/vst3sdk/build/bin/*/validator 2>/dev/null | head -1)}"
}
