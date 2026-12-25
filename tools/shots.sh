#!/bin/bash
# Screenshots of the popup and the toast, dark and light, in a headless vdesk desktop.
# Never touches the live desktop: own socket, own XDG folders, no real config.
#
#   tools/shots.sh [OUTDIR]     default target/shots
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/runtime-dir.sh
. "$here/runtime-dir.sh"
bin=$here/../target/release/cosmic-ext-characters
out=${1:-$here/../target/shots}
[ -x "$bin" ] || { echo "shots: no binary at $bin (cargo build --release)" >&2; exit 2; }
command -v vdesk > /dev/null || { echo "shots: vdesk not installed" >&2; exit 2; }
mkdir -p "$out"
export VDESK_NAME=characters-shots-$$
work=$(mktemp -d "${TMPDIR:-/tmp}/characters-shots.XXXXXX")
trap 'vdesk stop > /dev/null 2>&1 || true; rm -rf "$work"' EXIT
sock=$work/sock
vdesk start 1100x720 > /dev/null
own_runtime "$work"
env_run() { vdesk sh env HOME="$work/home" CHARACTERS_SOCKET="$sock" CHARACTERS_NO_START=1 \
  "${own_env[@]}" \
  XDG_CONFIG_HOME="$work/config" XDG_STATE_HOME="$work/state" XDG_DATA_HOME="$work/data" "$@"; }
refuse_live env_run
ctl() { env_run "$bin" "$@"; }
now=$(date +%s)
for theme in ${THEMES:-dark light}; do
  rm -rf "$work/home" "$work/config" "$work/state" "$work/data" "$sock"
  mkdir -p "$work/home" "$work/state/cosmic-ext-characters" "$work/data" "$work/config/cosmic/com.system76.CosmicTheme.Mode/v1"
  [ "$theme" = dark ] && echo true || echo false
  echo "$([ "$theme" = dark ] && echo true || echo false)" > "$work/config/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark"
  # A few picks so "Frequently used" has something in it (made-up counts).
  printf '👍\t9\t%s\n🙏\t7\t%s\n😂\t6\t%s\n❤️\t5\t%s\n🎉\t4\t%s\n✅\t3\t%s\n👀\t3\t%s\n🔥\t2\t%s\n' \
    $now $now $now $now $now $now $now $now > "$work/state/cosmic-ext-characters/picks.tsv"
  # A backdrop the shadow shows against.
  vdesk sh swaymsg output '*' bg "$([ "$theme" = dark ] && echo '#6a6a6a' || echo '#e4e4e4')" solid_color > /dev/null
  env_run bash -c "'$bin' serve > '$work/log' 2>&1 & echo \$! > '$work/serve.pid'"
  sleep 0.3
  confirm_runtime "$(cat "$work/serve.pid")" "$work/run"
  for _ in $(seq 100); do [ -S "$sock" ] && break; sleep 0.05; done
  [ -S "$sock" ] || { echo "shots: service did not start; see $work/log" >&2; exit 2; }
  shot() { sleep 0.7; vdesk shot "$out/$1-$theme.png"; echo "$out/$1-$theme.png"; }
  ctl show; shot popup
  vdesk type heart; shot search
  ctl hide; sleep 0.3
  ctl show; sleep 0.4; for _ in $(seq 14); do vdesk key Down; done; shot scrolled
  vdesk key Escape; sleep 0.3
  ctl show; sleep 0.5
  vdesk sh wtype -M ctrl t -m ctrl; shot tone-menu
  vdesk key Escape; sleep 0.2
  # The tone popover of one emoji: the first cell of a search, then the right end of its row,
  # then a cell low in the grid.
  vdesk type "waving hand"; sleep 0.4; vdesk key Menu; vdesk key Right; vdesk key Right; shot tone-popover
  vdesk key Escape; vdesk key Escape; sleep 0.3
  ctl show; sleep 0.5; vdesk type hand; sleep 0.4
  for _ in $(seq 7); do vdesk key Right; done; vdesk key Menu; shot tone-popover-right
  vdesk key Escape; sleep 0.2
  for _ in $(seq 5); do vdesk key Down; done; vdesk key Menu; shot tone-popover-low
  vdesk key Escape; vdesk key Escape; sleep 0.3
  # Ctrl+C copies, closes and shows the toast.
  ctl show; sleep 0.5; vdesk sh wtype -M ctrl c -m ctrl; shot toast
  sleep 4.5
  ctl quit
done
