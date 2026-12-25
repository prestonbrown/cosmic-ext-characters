#!/usr/bin/env bash
# Builds the .deb on Ubuntu 24.04 and leaves it in dist/. The release workflow and a container
# check run this, so a package built on a developer machine (newer glibc) is never what ships.
# Needs root or sudo, and a Rust toolchain new enough for edition 2024 on PATH.
# `tools/build-deb.sh deps` installs only the packages the build and the tests need.
set -euo pipefail
cd "$(dirname "$0")/.."

SUDO=""
[ "$(id -u)" = 0 ] || SUDO="sudo"

# debian/control lists rust-all, which on Ubuntu 24.04 is too old for edition 2024.
# The rustup toolchain stands in for it, so the other Build-Depends are installed by name
# and dpkg-buildpackage runs with -d. The tests need the emoji font and fontconfig.
$SUDO apt-get update
$SUDO env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    build-essential ca-certificates debhelper dpkg-dev fakeroot fontconfig \
    fonts-noto-color-emoji git just libwayland-dev libxkbcommon-dev pkg-config

[ "${1:-}" != deps ] || exit 0

cargo --version
rm -rf dist
mkdir dist
# The vendored sources would redirect every later cargo build in this checkout.
trap 'rm -rf .cargo .cargo-vendor' EXIT
dpkg-buildpackage -us -uc -b -d
mv ../cosmic-ext-characters_*.deb dist/
ls -l dist
