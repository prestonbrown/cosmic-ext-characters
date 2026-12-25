#!/bin/bash
# Checks of how a picked character reaches the app below, in a headless vdesk desktop: into a GTK4
# text field as an input method, and to the clipboard where that does not work. A stand-in input
# method holds the seat for the latter. Results are read from the text field's file, the clipboard
# and the saved settings. Never touches the live desktop.
#
#   cargo build --release && cargo build --release -p text-insert --examples
#   tools/insert-check.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/runtime-dir.sh
. "$here/runtime-dir.sh"
rel=$here/../target/release
bin=$rel/cosmic-ext-characters
holder=$rel/examples/hold-seat
for f in "$bin" "$holder"; do
  [ -x "$f" ] || { echo "insert-check: no $f (see the head of this script)" >&2; exit 2; }
done
for c in vdesk wl-copy wl-paste; do
  command -v $c > /dev/null || { echo "insert-check: $c not installed" >&2; exit 2; }
done
python3 -I -c 'import gi; gi.require_version("Gtk", "4.0")' || { echo "insert-check: no GTK4 for python" >&2; exit 2; }

export VDESK_NAME=${VDESK_NAME:-characters-insert-$$}
work=$(mktemp -d "${TMPDIR:-/tmp}/characters-insert.XXXXXX")
sock=$work/sock log=$work/sock.log
cfg=$work/config/cosmic/io.github.prestonbrown.cosmic-ext-characters/v1
cleanup() {
  stop serve target holder 2> /dev/null || true
  vdesk stop > /dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT
mkdir -p "$work/home" "$work/config" "$work/state/cosmic-ext-characters" "$work/data"
vdesk start 1100x720 > /dev/null
own_runtime "$work"

env_run() { vdesk sh env -u DISPLAY HOME="$work/home" CHARACTERS_SOCKET="$sock" CHARACTERS_NO_START=1 \
  "${own_env[@]}" \
  GDK_BACKEND=wayland XDG_CONFIG_HOME="$work/config" XDG_STATE_HOME="$work/state" XDG_DATA_HOME="$work/data" "$@"; }
refuse_live env_run
# bg NAME CMD...: CMD in the desktop, in a process group of its own, its output in NAME.log.
bg() {
  local n=$1; shift
  env_run bash -c "setsid \"\$@\" > '$work/$n.log' 2>&1 < /dev/null & echo \$! > '$work/$n.pid'" _ "$@"
}
stop() {
  local n
  for n in "$@"; do
    [ -s "$work/$n.pid" ] && kill -- "-$(cat "$work/$n.pid")" 2> /dev/null || true
    rm -f "$work/$n.pid"
  done
  sleep 0.4
}
wait_for() { for _ in $(seq 100); do "$@" 2> /dev/null && return 0; sleep 0.05; done; echo "insert-check: gave up on: $*" >&2; exit 2; }
ctl() { env_run "$bin" "$@"; }

fail=0
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected '$2', got '$3'"; fail=1; fi; }
field() { cat "$work/field" 2> /dev/null || true; }
clip() { env_run wl-paste -n 2> /dev/null || true; }
saved() { { tr -d '"\n' < "$cfg/$1"; } 2> /dev/null || true; }

flag=$(printf '\U0001F1FA\U0001F1F8')
toned=$(printf '\U0001F44B\U0001F3FD')
now=$(date +%s)
printf '%s\t9\t%s\n' "$flag" "$now" > "$work/state/cosmic-ext-characters/picks.tsv"

bg serve "$bin" serve
wait_for test -S "$sock"
confirm_runtime "$(cat "$work/serve.pid")" "$work/run"

# fresh [TARGET-ARG]: new settings, a new target window and "unchanged" on the clipboard.
fresh() {
  stop target
  rm -rf "$cfg" "$work/field"
  env_run wl-copy unchanged > /dev/null 2>&1
  # The pick before each case leaves its own entry first in "Frequently used".
  printf '%s\t9\t%s\n' "$flag" "$now" > "$work/state/cosmic-ext-characters/picks.tsv"
  bg target python3 -I "$here/insert-target.py" "$work/field" ${1:-}
  wait_for test -f "$work/field"
  sleep 1.5
}
open() { ctl show; sleep 0.8; }
enter() { vdesk key Return; sleep "${1:-1.5}"; }
ctrl() { env_run wtype -M ctrl "$1" -m ctrl; sleep 0.4; }

fresh
open; enter
check "Enter inserts into the text field" "$flag" "$(field)"
check "the clipboard is untouched" "unchanged" "$(clip)"
open; vdesk type "family man woman girl"; sleep 0.4; enter
check "a joined family arrives whole" "$flag$(printf '\U0001F468\u200D\U0001F469\u200D\U0001F467')" "$(field)"
mkdir -p "$cfg"; echo 3 > "$cfg/default_tone"
open; vdesk type "waving hand"; sleep 0.4; enter
check "a skin tone arrives with it" "$flag$(printf '\U0001F468\u200D\U0001F469\u200D\U0001F467')$toned" "$(field)"

fresh
open; env_run wtype -M shift -k Return -m shift; sleep 1.5
check "Shift+Enter inserts" "$flag" "$(field)"
enter
check "and the popup is back for the next one" "$flag$flag" "$(field)"

fresh
open; ctrl c; sleep 0.5
check "Ctrl+C copies" "$flag" "$(clip)"
check "and inserts nothing" "" "$(field)"

fresh
open; ctrl t; vdesk key Down Return; sleep 0.4; vdesk key Escape; sleep 0.4; vdesk key Return; sleep 1.5
check "the menu switches to only copying" "true" "$(saved copy_only)"
check "then Enter copies" "$flag" "$(clip)"
check "and inserts nothing" "" "$(field)"

fresh
bg holder "$holder"; wait_for grep -q ready "$work/holder.log"
open; enter 2.5
check "another input method: copied" "$flag" "$(clip)"
check "and nothing put in the field" "" "$(field)"
stop holder

fresh none
open; enter 2.5
check "no text field: copied" "$flag" "$(clip)"

fresh password
printf '' > "$work/state/cosmic-ext-characters/picks.tsv"
open; vdesk type "united states"; sleep 0.4; enter
check "a password field gets the character" "$flag" "$(field)"
check "and the pick is not remembered" "" "$(cat "$work/state/cosmic-ext-characters/picks.tsv")"

check "nothing picked is logged" "0" "$(grep -c -e "$flag" -e "$toned" "$log" || true)"
[ "$fail" = 0 ] || { echo "--- service log"; tail -n 40 "$log"; }
exit $fail
