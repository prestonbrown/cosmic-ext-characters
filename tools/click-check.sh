#!/bin/bash
# Pointer checks in a headless vdesk desktop: a virtual pointer (tools/vinput.py, from Astrograph's
# input daemon) clicks a cell, the tone button and menu, a category, a cell's own tone popover, the
# panel's blank parts and the area outside it. Results are read from the service's log, its picks
# file, its config and the clipboard. Never touches the live desktop.
#
#   tools/click-check.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/runtime-dir.sh
. "$here/runtime-dir.sh"
bin=$here/../target/release/cosmic-ext-characters
[ -x "$bin" ] || { echo "click-check: no binary at $bin (cargo build --release)" >&2; exit 2; }
command -v vdesk > /dev/null || { echo "click-check: vdesk not installed" >&2; exit 2; }
command -v wl-paste > /dev/null || { echo "click-check: wl-paste not installed" >&2; exit 2; }

export VDESK_NAME=characters-click-$$
W=1100 H=720
work=$(mktemp -d "${TMPDIR:-/tmp}/characters-click.XXXXXX")
sock=$work/sock log=$work/sock.log
pids=()
cleanup() {
  for p in "${pids[@]}"; do kill "$p" 2> /dev/null || true; done
  vdesk stop > /dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT
mkdir -p "$work/home" "$work/config" "$work/state/cosmic-ext-characters" "$work/data"
vdesk start ${W}x${H} > /dev/null
own_runtime "$work"
outer=$XDG_RUNTIME_DIR/$(sed -n 's/^WAYLAND_DISPLAY=//p' "$XDG_RUNTIME_DIR/vdesk-$VDESK_NAME/env")
setsid python3 -I "$here/vinput.py" "$outer" $W $H --listen "$work/vin.sock" > "$work/vin.log" 2>&1 < /dev/null &
pids+=($!)
for _ in $(seq 50); do [ -S "$work/vin.sock" ] && break; sleep 0.1; done
[ -S "$work/vin.sock" ] || { echo "click-check: vinput did not start: $(cat "$work/vin.log")" >&2; exit 2; }

now=$(date +%s)
printf '👍\t9\t%s\n🙏\t7\t%s\n😂\t6\t%s\n' $now $now $now > "$work/state/cosmic-ext-characters/picks.tsv"
env_run() { vdesk sh env HOME="$work/home" CHARACTERS_SOCKET="$sock" CHARACTERS_NO_START=1 \
  "${own_env[@]}" \
  XDG_CONFIG_HOME="$work/config" XDG_STATE_HOME="$work/state" XDG_DATA_HOME="$work/data" "$@"; }
refuse_live env_run
ctl() { env_run "$bin" "$@"; }
# Picking is set to only copy here; how a pick reaches an app is tools/insert-check.sh's.
mkdir -p "$work/config/cosmic/io.github.prestonbrown.cosmic-ext-characters/v1"
echo true > "$work/config/cosmic/io.github.prestonbrown.cosmic-ext-characters/v1/copy_only"
env_run bash -c "'$bin' serve > /dev/null 2>&1 & echo \$! > '$work/serve.pid'"
sleep 0.3
confirm_runtime "$(cat "$work/serve.pid")" "$work/run"
for _ in $(seq 100); do [ -S "$sock" ] && break; sleep 0.05; done
[ -S "$sock" ] || { echo "click-check: service did not start" >&2; exit 2; }

pointer() { python3 -I "$here/vclick.py" "$work/vin.sock" "$@"; }
click() { pointer "move $1 $2" "wait 0.25" "move $(($1 + 1)) $2" "wait 0.1" "down" "wait 0.08" "up" "wait 0.35"; }
rclick() { pointer "move $1 $2" "wait 0.25" "move $(($1 + 1)) $2" "wait 0.1" "rightclick" "wait 0.35"; }
count() { grep -c -- "$1" "$log" || true; }
picks=$work/state/cosmic-ext-characters/picks.tsv
cfg=$work/config/cosmic/io.github.prestonbrown.cosmic-ext-characters/v1
fail=0
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected '$2', got '$3'"; fail=1; fi; }
open() { ctl show; sleep 0.8; }

# A cell: the first one in "Frequently used" is the thumbs up.
open
click 395 248
check "a cell click copies and closes" "1 1" "$(count 'copied') $(count 'hide')"
check "the pick is recorded" "10" "$(awk -F'\t' '$1 == "👍" { print $2 }' "$picks")"
types=$(env_run wl-paste -l | tr '\n' ' ')
case "$types" in *x-kde-passwordManagerHint*) echo "ok   the copy carries the clipboard-history hint";; *) echo "FAIL the copy lacks the hint: $types"; fail=1;; esac
check "the clipboard holds the emoji" "👍" "$(env_run wl-paste -n)"

# The tone button, then a tone in the menu.
open
click 705 172
click 622 248
check "a tone in the menu sets the default tone" "3" "$(cat "$cfg/default_tone")"
check "the popup stays open after a tone click" "1" "$(count 'hide')"

# A category, then Enter copies the selected cell: the first of the Flags group.
click 676 558
vdesk key Return; sleep 0.5
check "the Flags button selects the first flag" "🏁" "$(env_run wl-paste -n)"

# Right-click opens the emoji's tone popover; a click on a tone saves it and picks the emoji.
open
vdesk type "waving hand"; sleep 0.4
rclick 395 248
click 560 196
check "a tone in the popover is saved for that emoji" '"👋=4"' "$(grep -o '"[^"]*"' "$cfg/tone_overrides" | tr -d '\n')"
check "and the emoji is copied in that tone" "$(printf '\U0001F44B\U0001F3FE')" "$(env_run wl-paste -n)"

# Holding the button down opens the popover too, and picks nothing on release.
open
vdesk type "waving hand"; sleep 0.4
copies=$(count 'copied')
pointer "move 395 248" "wait 0.25" "move 396 248" "wait 0.1" "down" "wait 0.8" "up" "wait 0.35"
check "a long press picks nothing" "$copies" "$(count 'copied')"
click 434 196
check "a long press opens the popover" '"👋=1"' "$(grep -o '"[^"]*"' "$cfg/tone_overrides" | tr -d '\n')"
open
vdesk type "waving hand"; sleep 0.4
rclick 395 248
before=$(count 'hide')
click 60 60
check "a click outside closes only the popover" "$before" "$(count 'hide')"
ctl hide; sleep 0.4
open
vdesk type "waving hand"; sleep 0.4

# Clicks on blank parts of the panel keep it open; clicks around it close it.
before=$(count 'hide')
click 550 516
check "a click on the panel's blank part keeps it open" "$before" "$(count 'hide')"
click 60 60
check "a click outside closes it" "$((before + 1))" "$(count 'hide')"
check "the click outside is logged" "1" "$(count 'click outside')"
open
click 705 172
click 700 700
check "a click outside leaves the popup up with the tone menu open" "$((before + 1))" "$(count 'hide')"
click 700 700
check "and a second one closes it" "$((before + 2))" "$(count 'hide')"

exit $fail
