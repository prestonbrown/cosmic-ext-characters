#!/usr/bin/env bash
# Replaces the system's Noto Color Emoji with the release the emoji tables are made for, so
# crates/emoji-coverage checks the tables against it. For CI runners; it overwrites a system file.
set -euo pipefail
url=https://github.com/googlefonts/noto-emoji/raw/v2.051/fonts/NotoColorEmoji.ttf
sha=72a635cb3d2f3524c51620cdde406b217204e8a6a06c6a096ff8ed4b5fd6e27b
tmp=$(mktemp)
curl -sSfL --retry 3 -o "$tmp" "$url"
echo "$sha  $tmp" | sha256sum -c -
SUDO=""
[ "$(id -u)" = 0 ] || SUDO="sudo"
$SUDO install -m644 "$tmp" /usr/share/fonts/truetype/noto/NotoColorEmoji.ttf
rm "$tmp"
