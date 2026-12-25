#!/bin/bash
# Pointer checks for symbols and the character viewer, in a headless vdesk desktop with a virtual
# pointer (tools/vinput.py): a symbol cell in the popup copies, the expand button starts the viewer
# with the query, and in the viewer a set, a cell, a double-click and the copy buttons work.
# Results are read from the clipboard, the service log and the process list. Never touches the
# live desktop.
#
#   tools/viewer-click-check.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/runtime-dir.sh
. "$here/runtime-dir.sh"
bin=$here/../target/release/cosmic-ext-characters
[ -x "$bin" ] || { echo "viewer-click-check: no binary at $bin (cargo build --release)" >&2; exit 2; }
command -v vdesk > /dev/null || { echo "viewer-click-check: vdesk not installed" >&2; exit 2; }
command -v wl-paste > /dev/null || { echo "viewer-click-check: wl-paste not installed" >&2; exit 2; }

export VDESK_NAME=characters-vclick-$$
W=1100 H=720
work=$(mktemp -d "${TMPDIR:-/tmp}/characters-vclick.XXXXXX")
sock=$work/sock log=$work/sock.log
pids=()
cleanup() {
  for p in "${pids[@]}"; do kill "$p" 2> /dev/null || true; done
  vdesk stop > /dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT
mkdir -p "$work/home" "$work/config" "$work/state" "$work/data"
# A pick is set to only copy; how it reaches an app is tools/insert-check.sh's.
mkdir -p "$work/config/cosmic/io.github.prestonbrown.cosmic-ext-characters/v1"
echo true > "$work/config/cosmic/io.github.prestonbrown.cosmic-ext-characters/v1/copy_only"
vdesk start ${W}x${H} > /dev/null
own_runtime "$work"
outer=$XDG_RUNTIME_DIR/$(sed -n 's/^WAYLAND_DISPLAY=//p' "$XDG_RUNTIME_DIR/vdesk-$VDESK_NAME/env")
setsid python3 -I "$here/vinput.py" "$outer" $W $H --listen "$work/vin.sock" > "$work/vin.log" 2>&1 < /dev/null &
pids+=($!)
for _ in $(seq 50); do [ -S "$work/vin.sock" ] && break; sleep 0.1; done
[ -S "$work/vin.sock" ] || { echo "viewer-click-check: vinput did not start: $(cat "$work/vin.log")" >&2; exit 2; }

env_run() { vdesk sh env HOME="$work/home" CHARACTERS_SOCKET="$sock" CHARACTERS_NO_START=1 \
  "${own_env[@]}" \
  XDG_CONFIG_HOME="$work/config" XDG_STATE_HOME="$work/state" XDG_DATA_HOME="$work/data" "$@"; }
refuse_live env_run
ctl() { env_run "$bin" "$@"; }
pointer() { python3 -I "$here/vclick.py" "$work/vin.sock" "$@"; }
click() { pointer "move $1 $2" "wait 0.25" "move $(($1 + 1)) $2" "wait 0.1" "down" "wait 0.08" "up" "wait 0.45"; }
dclick() { pointer "move $1 $2" "wait 0.25" "move $(($1 + 1)) $2" "wait 0.1" "down" "wait 0.05" "up" "wait 0.08" "down" "wait 0.05" "up" "wait 0.45"; }
fail=0
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected '$2', got '$3'"; fail=1; fi; }
paste() { env_run wl-paste -n 2> /dev/null || true; }

# The popup: a symbol found by its code is the only cell, and a click on it copies it.
env_run bash -c "'$bin' serve > '$log' 2>&1 & echo \$! > '$work/serve.pid'"
sleep 0.3
confirm_runtime "$(cat "$work/serve.pid")" "$work/run"
for _ in $(seq 100); do [ -S "$sock" ] && break; sleep 0.05; done
[ -S "$sock" ] || { echo "viewer-click-check: service did not start" >&2; exit 2; }
ctl show; sleep 1.2
vdesk type "U+2192"; sleep 0.5
click 397 248
check "a click on a symbol copies it" "→" "$(paste)"

# The expand button starts the viewer with the query.
ctl show; sleep 1.2
vdesk type "zebraq"; sleep 0.4
click 710 558
sleep 1.5
check "the expand button starts the viewer" "1" "$(grep -c 'viewer started' "$log" || true)"
viewer_pid=$(pgrep -f -- "cosmic-ext-characters viewer --search zebraq" | head -n 1 || true)
[ -n "$viewer_pid" ] && echo "ok   the viewer runs with the query (pid $viewer_pid)" || { echo "FAIL the viewer did not start with the query"; fail=1; }
# An ignored SIGCHLD survives exec and would make fc-list fail inside the viewer.
ign=$(awk '/SigIgn/ {print $2}' "/proc/${viewer_pid:-0}/status" 2> /dev/null || echo 0)
check "the viewer started by the service does not ignore SIGCHLD" "0" "$(( 0x${ign:-0} & 0x10000 ? 1 : 0 ))"
check "the popup closed when the viewer opened" "2" "$(grep -c '^\[[0-9]*\] hide$' "$log" || true)"
[ -n "$viewer_pid" ] && kill "$viewer_pid" 2> /dev/null || true
sleep 0.5
ctl quit > /dev/null

# The viewer: sets, cells, double-click and the copy buttons.
env_run bash -c "'$bin' viewer > '$work/viewer.log' 2>&1 & echo \$! > '$work/viewer.pid'"
sleep 0.3
confirm_runtime "$(cat "$work/viewer.pid")" "$work/run"
for _ in $(seq 100); do
  [ -s "$work/viewer.pid" ] && vdesk sh swaymsg -t get_tree 2> /dev/null | grep -q cosmic_ext_characters && break
  sleep 0.1
done
sleep 1
pids+=("$(cat "$work/viewer.pid")")
click 97 510
dclick 277 107
check "a double-click copies the cell of the chosen set (Greek)" "Ͱ" "$(paste)"
click 325 107
vdesk key Return; sleep 0.4
check "a click selects and Enter copies" "ͱ" "$(paste)"
click 860 633
check "Copy U+ code copies the code" "U+0371" "$(paste)"
click 983 633
check "Copy HTML copies the entity" "&#x371;" "$(paste)"
click 95 269
dclick 277 107
check "the Currency set starts with the dollar sign" "\$" "$(paste)"

# A second start hands over to the open viewer: no second window, and the query reaches it.
windows() { vdesk sh swaymsg -t get_tree 2> /dev/null | grep -c '"app_id": "[^"]*characters' || true; }
before=$(windows)
check "the viewer window is found in the window tree" "1" "$([ "$before" -ge 1 ] && echo 1 || echo 0)"
env_run "$bin" viewer --search "U+2192"
sleep 0.8
check "a second viewer start opens no second window" "$before" "$(windows)"
check "a second viewer start leaves one viewer process" "1" "$(pgrep -fc -- "cosmic-ext-characters viewer" || true)"
vdesk key Return; sleep 0.4
check "the open viewer searched for the new query" "→" "$(paste)"
vdesk shot "$work/after.png" > /dev/null

# The settings page: the switch is saved at once, for the popup's next opening.
at_cursor() { cat "$work/config/cosmic/io.github.prestonbrown.cosmic-ext-characters/v1/at_cursor" 2> /dev/null || true; }
check "opening at the text cursor is off until it is chosen" "" "$(at_cursor | sed 's/false//')"
vdesk sh wtype -M ctrl , -m ctrl; sleep 0.8
click 1012 280
check "the switch on the settings page turns it on" "true" "$(at_cursor)"
click 1012 280
check "and off" "false" "$(at_cursor)"
copy_only() { cat "$work/config/cosmic/io.github.prestonbrown.cosmic-ext-characters/v1/copy_only" 2> /dev/null || true; }
click 1012 181
check "Insert into the app, switched on, is saved" "false" "$(copy_only)"
click 1012 181
check "and off again" "true" "$(copy_only)"
vdesk key Escape; sleep 0.4

# Each drawer page starts with the keyboard on the drawer: Enter closes it, where it would
# otherwise copy the selected character.
drawer() { printf '%s' "$1" | env_run wl-copy; vdesk sh wtype -M ctrl $2 -m ctrl; sleep 0.8; vdesk key Return; sleep 0.6; }
drawer unchanged ,
check "Enter on the opened settings copies nothing" "unchanged" "$(paste)"
drawer unchanged '?'
check "Enter on the opened shortcuts copies nothing" "unchanged" "$(paste)"
vdesk key Return; sleep 0.4
check "and the drawer is gone: Enter copies again" "→" "$(paste)"

check "the viewer logged no error" "0" "$(grep -c 'error' "$work/viewer.log" || true)"

# The copy outlives the viewer, and only the latest copy keeps a holder process.
check "one clipboard holder is left, for the latest copy" "1" "$(pgrep -fc -- "cosmic-ext-characters hold-clipboard" || true)"
kill "$(cat "$work/viewer.pid")" 2> /dev/null || true
sleep 0.8
check "the viewer is gone" "0" "$(pgrep -fc -- "cosmic-ext-characters viewer" || true)"
check "a copy made in the viewer survives closing it" "→" "$(paste)"
exit $fail
