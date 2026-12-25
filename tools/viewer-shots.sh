#!/bin/bash
# Screenshots of the character viewer and of symbol search in the popup, dark and light, in a
# headless vdesk desktop. Never touches the live desktop: own XDG folders, no real config.
#
#   tools/viewer-shots.sh [OUTDIR]     default target/shots
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/runtime-dir.sh
. "$here/runtime-dir.sh"
bin=$here/../target/release/cosmic-ext-characters
out=${1:-$here/../target/shots}
[ -x "$bin" ] || { echo "viewer-shots: no binary at $bin (cargo build --release)" >&2; exit 2; }
command -v vdesk > /dev/null || { echo "viewer-shots: vdesk not installed" >&2; exit 2; }
mkdir -p "$out"
export VDESK_NAME=characters-vshots-$$
work=$(mktemp -d "${TMPDIR:-/tmp}/characters-vshots.XXXXXX")
vin=
stop_vinput() { [ -z "$vin" ] || kill "$vin" 2> /dev/null || true; vin=; }
trap 'stop_vinput; vdesk stop > /dev/null 2>&1 || true; rm -rf "$work"' EXIT
sock=$work/sock
env_run() { vdesk sh env HOME="$work/home" CHARACTERS_SOCKET="$sock" CHARACTERS_NO_START=1 \
  "${own_env[@]}" \
  XDG_CONFIG_HOME="$work/config" XDG_STATE_HOME="$work/state" XDG_DATA_HOME="$work/data" "$@"; }
for theme in ${THEMES:-dark light}; do
  # A fresh desktop per theme: keyboard focus after a closed window is not reliable.
  vdesk stop > /dev/null 2>&1 || true
  vdesk start 1100x720 > /dev/null
  own_runtime "$work"
  refuse_live env_run
  rm -rf "$work/home" "$work/config" "$work/state" "$work/data" "$sock" "$work/vin.sock"
  mkdir -p "$work/home" "$work/state" "$work/data" "$work/config/cosmic/com.system76.CosmicTheme.Mode/v1"
  echo "$([ "$theme" = dark ] && echo true || echo false)" > "$work/config/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark"
  vdesk sh swaymsg output '*' bg "$([ "$theme" = dark ] && echo '#6a6a6a' || echo '#e4e4e4')" solid_color > /dev/null
  outer=$XDG_RUNTIME_DIR/$(sed -n 's/^WAYLAND_DISPLAY=//p' "$XDG_RUNTIME_DIR/vdesk-$VDESK_NAME/env")
  setsid python3 -I "$here/vinput.py" "$outer" 1100 720 --listen "$work/vin.sock" > "$work/vin.log" 2>&1 < /dev/null &
  vin=$!
  for _ in $(seq 50); do [ -S "$work/vin.sock" ] && break; sleep 0.1; done
  shot() { sleep 1.2; vdesk shot "$out/$1-$theme.png"; echo "$out/$1-$theme.png"; }
  # The popup: symbols follow the emoji results.
  env_run bash -c "'$bin' serve > '$work/log' 2>&1 & echo \$! > '$work/serve.pid'"
  sleep 0.3
  confirm_runtime "$(cat "$work/serve.pid")" "$work/run"
  for _ in $(seq 100); do [ -S "$sock" ] && break; sleep 0.05; done
  env_run "$bin" show
  for _ in $(seq 100); do grep -q "first frame" "$work/log" && break; sleep 0.05; done
  sleep 0.8
  vdesk type heart; shot popup-symbols
  for _ in 1 2 3 4 5 6 7 8 9; do vdesk key Down; done; shot popup-symbols-scrolled
  vdesk key Escape; sleep 0.3
  env_run "$bin" quit
  # The viewer, on its first set; then a name search with a result selected.
  env_run bash -c "'$bin' viewer > '$work/viewer.log' 2>&1 & echo \$! > '$work/viewer.pid'"
  sleep 0.3
  confirm_runtime "$(cat "$work/viewer.pid")" "$work/run"
  shot viewer
  vdesk type "e acute"; sleep 2; shot viewer-search
  vdesk key Down; vdesk key Down; shot viewer-search-selected
  # Two favorites and a copy, then the Favorites and Recent entries (the top of the sidebar).
  vdesk sh wtype -M ctrl d -m ctrl; vdesk key Down; vdesk sh wtype -M ctrl d -m ctrl; vdesk key Return
  shot viewer-favorite
  kill "$(cat "$work/viewer.pid")" 2> /dev/null || true; sleep 0.5
  env_run bash -c "'$bin' viewer > '$work/viewer.log' 2>&1 & echo \$! > '$work/viewer.pid'"
  sleep 0.3
  confirm_runtime "$(cat "$work/viewer.pid")" "$work/run"
  sleep 1.5
  # The Favorites entry is the second in the sidebar.
  python3 -I "$here/vclick.py" "$work/vin.sock" "move 100 116" "wait 0.3" "move 101 116" "down" "wait 0.08" "up" "wait 0.5"
  shot viewer-favorites
  vdesk sh wtype -M ctrl , -m ctrl; shot viewer-settings
  kill "$(cat "$work/viewer.pid")" 2> /dev/null || true; sleep 0.5
  stop_vinput
done
