#!/usr/bin/env bash
# What this repository's ctrl landing pipeline (ci/stave-plugins/land.yaml in
# stave-dsp/stave, the bitdepth-audio project's home) needs beyond ctrl's
# session image (Ubuntu noble, build-essential, pkg-config, python3, git,
# Rust 1.96.0, cargo-nextest; no root): ALSA's headers and library, which
# platforms.yml installs with apt (libasound2-dev).
#
#   ci/tools.sh install alsa      # into $CI_TOOLS, once per version
#   ci/tools.sh run COMMAND [ARG...]
#
# `run` executes COMMAND with ALSA found through pkg-config and loadable.
# CI_TOOLS is the tool directory, set by the pipeline: a directory in the
# instance's cache, so a warm instance installs nothing. The packages are
# the Ubuntu archive's at the image's snapshot, each checked against the
# SHA-256 of that snapshot's Packages index, unpacked (no root) into their
# own directory, atomically, and never modified afterwards.
set -euo pipefail

TOOLS="${CI_TOOLS:?CI_TOOLS names the tool directory}"
[[ "$(uname -sm)" == "Linux x86_64" ]] ||
  { echo "ci/tools.sh: pinned for x86_64 Linux, not $(uname -sm)" >&2; exit 2; }
MULTIARCH=x86_64-linux-gnu

UBUNTU=https://snapshot.ubuntu.com/ubuntu/20261117T000000Z/pool/main/a/alsa-lib
ALSA_VERSION=1.2.11-1ubuntu0.3
ALSA_DEBS=(
  "libasound2t64_${ALSA_VERSION}_amd64.deb 5d17bfb5683eb99f1be951fe48e1be5bf3c52391913b6b74a8aecf9b4f5e779f"
  "libasound2-dev_${ALSA_VERSION}_amd64.deb b83795b1ba0e40cfa8363359fd17a06260838d8ae0f315531771a62f7c7e215a"
  "libasound2-data_${ALSA_VERSION}_all.deb 0c26896193480d9dbb055e85e8ddfb9c9f34cf19afee340987cd6311e2886fc1"
)
ALSA="$TOOLS/alsa-$ALSA_VERSION"

fetch() { # url sha256 out
  curl -fsSL --retry 3 -o "$3" "$1"
  echo "$2  $3" | sha256sum -c --quiet -
}
# install DIR FUNCTION: run FUNCTION in a temp dir beside DIR, then move it into place.
install() {
  [[ -f "$1/.installed" ]] && return 0
  mkdir -p "$TOOLS"
  local tmp
  tmp=$(mktemp -d "$1.tmp.XXXXXX")
  (cd "$tmp" && "$2")
  touch "$tmp/.installed"
  rm -rf "$1"
  mv "$tmp" "$1"
}

alsa() {
  local deb name sha
  for deb in "${ALSA_DEBS[@]}"; do
    read -r name sha <<<"$deb"
    fetch "$UBUNTU/$name" "$sha" "$name"
    dpkg-deb -x "$name" . && rm "$name"
  done
  # The package's prefix is /usr: point its pkg-config file where it is installed.
  sed -i "s#^prefix=/usr\$#prefix=$ALSA/usr#" "usr/lib/$MULTIARCH/pkgconfig/alsa.pc"
  grep -qx "prefix=$ALSA/usr" "usr/lib/$MULTIARCH/pkgconfig/alsa.pc"
}

case "${1:-}" in
  install)
    shift
    for tool in "$@"; do
      case "$tool" in
        alsa) install "$ALSA" alsa ;;
        *) echo "ci/tools.sh: unknown tool $tool" >&2; exit 2 ;;
      esac
    done
    ;;
  run)
    shift
    export PKG_CONFIG_PATH="$ALSA/usr/lib/$MULTIARCH/pkgconfig"
    export LD_LIBRARY_PATH="$ALSA/usr/lib/$MULTIARCH"
    export ALSA_CONFIG_DIR="$ALSA/usr/share/alsa"
    exec "$@"
    ;;
  *) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//' >&2; exit 2 ;;
esac
