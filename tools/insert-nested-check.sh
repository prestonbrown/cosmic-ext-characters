#!/bin/bash
# The insert paths in the real cosmic-comp, nested inside a headless vdesk desktop. Unlike sway,
# cosmic-comp says which window is activated, so this covers where text must not go: a window below
# one that closed, before or after Enter, and no window at all. A local page in Chromium, as a
# Wayland program and as an X11 one, reports every event it gets: a pick is never a key press.
# Never touches the live desktop.
#
#   cargo build --release && cargo build --release -p text-insert --examples
#   tools/insert-nested-check.sh
#
# PRATTLE=/usr/bin/cosmic-ext-prattle adds the checks with Prattle connected as the input method.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/runtime-dir.sh
. "$here/runtime-dir.sh"
rel=$here/../target/release
bin=$rel/cosmic-ext-characters
holder=$rel/examples/hold-seat
field=$rel/examples/layer-field
comp=${COMP:-/usr/bin/cosmic-comp}
for f in "$bin" "$holder" "$field" "$rel/examples/insert" "$comp"; do
  [ -x "$f" ] || { echo "insert-nested-check: no $f" >&2; exit 2; }
done
for c in vdesk wl-copy wl-paste wtype; do
  command -v $c > /dev/null || { echo "insert-nested-check: $c not installed" >&2; exit 2; }
done

export VDESK_NAME=${VDESK_NAME:-characters-nest-$$}
work=$(mktemp -d "${TMPDIR:-/tmp}/characters-nest.XXXXXX")
mkdir -p "$work"/{run,config,state/cosmic-ext-characters,cache,data,home}
chmod 700 "$work/run"
declare -A pids=()
comp_pid=
stop() {
  local n
  for n in "$@"; do
    [ -n "${pids[$n]:-}" ] && kill -- "-${pids[$n]}" 2> /dev/null || true
    unset "pids[$n]"
  done
  sleep "${SETTLE:-0.8}"
}
cleanup() {
  stop chrome web serve holder prattle field a b
  [ -n "$comp_pid" ] && kill "$comp_pid" 2> /dev/null || true
  sleep 0.5
  vdesk stop > /dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

vdesk start 1400x900 > /dev/null
outer=$(vdesk sh sh -c 'echo $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY')
bus=$(vdesk sh sh -c 'echo $DBUS_SESSION_BUS_ADDRESS')
# Everything inside runs with this environment and nothing of the caller's.
base=(env -i HOME="$work/home" USER="$USER" PATH=/usr/bin:/bin LANG=en_US.UTF-8
  DBUS_SESSION_BUS_ADDRESS="$bus" DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/none"
  XDG_CONFIG_HOME="$work/config" XDG_STATE_HOME="$work/state" XDG_CACHE_HOME="$work/cache"
  XDG_DATA_HOME="$work/data")
"${base[@]}" XDG_RUNTIME_DIR="$work/run" WAYLAND_DISPLAY="$outer" COSMIC_BACKEND=winit \
  setsid "$comp" > "$work/comp.log" 2>&1 < /dev/null &
comp_pid=$!
wl=
for _ in $(seq 100); do
  for s in "$work"/run/wayland-[0-9]; do [ -S "$s" ] && wl=${s##*/}; done
  [ -n "$wl" ] && break
  sleep 0.1
done
[ -n "$wl" ] || { echo "insert-nested-check: cosmic-comp did not start" >&2; tail "$work/comp.log" >&2; exit 2; }
sleep 2
inner=("${base[@]}" XDG_RUNTIME_DIR="$work/run" WAYLAND_DISPLAY="$wl" GDK_BACKEND=wayland
  XDG_CURRENT_DESKTOP=COSMIC CHARACTERS_SOCKET="$work/sock" CHARACTERS_NO_START=1)
refuse_live "${inner[@]}"
# bg NAME CMD...: CMD in the nested desktop, in a process group of its own.
bg() {
  local n=$1
  shift
  "${inner[@]}" setsid "$@" > "$work/$n.log" 2>&1 < /dev/null &
  pids[$n]=$!
  sleep 0.3
}

flag=$(printf '\U0001F1FA\U0001F1F8')
cfg=$work/config/cosmic/io.github.prestonbrown.cosmic-ext-characters/v1
open() {
  printf '%s\t9\t%s\n' "$flag" "$(date +%s)" > "$work/state/cosmic-ext-characters/picks.tsv"
  "${inner[@]}" "$bin" show
  sleep 1.2
}
enter() { "${inner[@]}" wtype -k Return; sleep 3; }
f() { { tr -d '\n' < "$work/$1"; } 2> /dev/null || true; }
clip() { "${inner[@]}" timeout 3 wl-paste -n 2> /dev/null || true; }
reset() { rm -rf "$cfg"; "${inner[@]}" timeout 3 wl-copy unchanged > /dev/null 2>&1; }
target() { bg "$1" python3 -I "$here/insert-target.py" "$work/$1.text"; sleep 3; }
fail=0
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected '$2', got '$3'"; fail=1; fi; }

bg serve "$bin" serve
confirm_runtime "${pids[serve]}" "$work/run"
sleep 1

reset; target a
open; enter
check "insert into a GTK4 field" "$flag" "$(f a.text)"
check "the clipboard is untouched" "unchanged" "$(clip)"
open; enter
check "a second insert" "$flag$flag" "$(f a.text)"
stop a

# Two windows in the same place; the one under the popup closes while it is open.
reset; target b; target a
open; stop a; enter
check "closed meanwhile: nothing into the other window" "" "$(f b.text)"
check "closed meanwhile: copied" "$flag" "$(clip)"
stop b

# The window closes while the character is on its way: the field of the one below answers.
for after in 0.02 0.04 0.06; do
  reset; target b; target a
  open; "${inner[@]}" wtype -k Return; sleep "$after"; stop a; sleep 2.5
  check "closed $after s after Enter: nothing into the other window" "" "$(f b.text)"
  stop b
done

# The focus moved to another window just before the popup opened, which the compositor says late.
reset; target b; target a
SETTLE=0.1 stop a; open; enter
check "opened right after a focus change: inserted into the new window" "$flag" "$(f b.text)"
stop b

reset; open; enter
check "no window: copied" "$flag" "$(clip)"

reset; bg holder "$holder"; target a
open; enter
check "another input method: copied" "$flag" "$(clip)"
check "and nothing put in the field" "" "$(f a.text)"

stop holder a

# A launcher is a layer surface that holds the keyboard. COSMIC names no window for it, or goes on
# naming the one below.
launcher() { bg field "$field" "$work/field.text"; sleep 1.5; }
# over_launcher WITH: the launcher cases, WITH naming what else is running.
over_launcher() {
  reset; launcher
  open; enter
  check "launcher on an empty desktop$1: inserted into its field" "$flag" "$(f field.text)"
  check "and the clipboard is untouched" "unchanged" "$(clip)"
  stop field
  reset; target a; launcher
  open; enter
  check "launcher above a window$1: inserted into the launcher" "$flag" "$(f field.text)"
  check "and nothing into the window" "" "$(f a.text)"
  stop field a
  reset; launcher
  open; stop field; enter
  check "launcher closed meanwhile$1: copied" "$flag" "$(clip)"
  # A window that opens as the launcher goes did not have the keyboard before.
  reset; launcher
  open; stop field; target a; enter
  check "launcher gone and a window opened meanwhile$1: nothing into it" "" "$(f a.text)"
  check "and copied" "$flag" "$(clip)"
  stop a
}
over_launcher ""

# A page in Chromium, or in one of its kind, that reports its key and input events.
chrome=${CHROMIUM:-}
for c in chromium chromium-browser google-chrome brave-browser; do
  [ -n "$chrome" ] || chrome=$(command -v "$c" || true)
done
for c in "$HOME"/.cache/ms-playwright/chromium-*/chrome-linux64/chrome; do
  [ -n "$chrome" ] || { [ -x "$c" ] && chrome=$c; }
done
[ -n "$chrome" ] || echo "skip the page checks: no Chromium found (CHROMIUM=/path/to/it names one)"

keys=$work/keys.log
# page BACKEND [DISPLAY]: a new profile showing the page, once its text field has the focus.
page() {
  rm -rf "$work/profile" "$keys" "$work/port"
  bg web python3 -I "$here/key-page.py" "$keys" "$work/port"
  for _ in $(seq 100); do [ -s "$work/port" ] && break; sleep 0.1; done
  # Chromium overwrites its /proc environment; refuse_live has checked what it is given.
  bg chrome env ${2:+DISPLAY="$2"} "$chrome" --user-data-dir="$work/profile" --ozone-platform="$1" \
    --no-first-run --no-default-browser-check --password-store=basic --no-sandbox \
    --disable-background-networking --disable-component-update --disable-sync \
    "http://127.0.0.1:$(cat "$work/port")/"
  for _ in $(seq 200); do grep -qs '^ready' "$keys" && break; sleep 0.1; done
  grep -qs '^ready' "$keys" || { echo "insert-nested-check: the page did not open" >&2; cat "$work/chrome.log" >&2; exit 2; }
  sleep 1.5
}
page_closed() { stop chrome web; }
# A keypress without a keydown is how Chromium reports one committed character: no key.
presses() { grep -cE '^key(down|up)' "$keys" || true; }
# The field's content as code points, after the last input event.
value() { sed -n 's/^input .*value=\[\(.*\)\]$/\1/p' "$keys" | tail -n 1; }
# pick TEXT: opens the popup with TEXT first in "Frequently used" and presses Enter.
pick() {
  printf '%s\t9\t%s\n' "$1" "$(date +%s)" > "$work/state/cosmic-ext-characters/picks.tsv"
  "${inner[@]}" "$bin" show
  sleep 1.2
  enter
}
# The plain form; the default tone gives it its skin tone.
coder=$(printf '\U0001F469\u200D\U0001F4BB')
coder_toned=$(printf '\U0001F469\U0001F3FD\u200D\U0001F4BB')
flag_points="1f1fa 1f1f8"
coder_points="1f469 1f3fd 200d 1f4bb"
# page_takes WHERE: each pick arrives in the page whole, without a keydown.
page_takes() {
  reset; pick "$flag"
  check "page$1: the flag arrives" "$flag_points" "$(value)"
  mkdir -p "$cfg"; echo 3 > "$cfg/default_tone"
  pick "$coder"
  check "page$1: a toned, joined emoji arrives" "$flag_points $coder_points" "$(value)"
  "${inner[@]}" "$bin" show; sleep 1.2
  "${inner[@]}" wtype "rightwards arrow"; sleep 1; enter
  check "page$1: a symbol arrives" "$flag_points $coder_points 2192" "$(value)"
  check "page$1: no keydown or keyup" "0" "$(presses)"
}
# page_untouched WHERE: nothing reaches the page, and each pick is copied.
page_untouched() {
  local t
  reset; pick "$flag"
  check "page$1: the flag is copied" "$flag" "$(clip)"
  reset; mkdir -p "$cfg"; echo 3 > "$cfg/default_tone"; pick "$coder"
  check "page$1: the toned, joined emoji is copied" "$coder_toned" "$(clip)"
  check "page$1: no event at all" "0" "$(grep -vc '^ready' "$keys" || true)"
}
if [ -n "$chrome" ]; then
  page wayland
  page_takes ""
  page_closed
  bg holder "$holder"; page wayland
  page_untouched ", another input method"
  page_closed; stop holder
  xwayland=$(pgrep -P "$comp_pid" -x Xwayland | head -n 1 || true)
  display=$([ -z "$xwayland" ] || tr '\0' '\n' < "/proc/$xwayland/cmdline" | grep -m 1 '^:[0-9]' || true)
  [ -n "$display" ] || { echo "insert-nested-check: the nested compositor has no Xwayland" >&2; exit 2; }
  page x11 "$display"
  page_untouched ", X11"
  page_closed
fi

# Prattle is an input method that puts text into the field for others.
if [ -n "${PRATTLE:-}" ]; then
  # Prattle takes the input method only when dictation is switched on and its models are there, by size.
  mkdir -p "$work/config/cosmic/io.github.prestonbrown.cosmic_ext_prattle/v1" "$work/data/cosmic-ext-prattle/models"
  echo true > "$work/config/cosmic/io.github.prestonbrown.cosmic_ext_prattle/v1/enabled"
  truncate -s 751094240 "$work/data/cosmic-ext-prattle/models/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf"
  truncate -s 739508576 "$work/data/cosmic-ext-prattle/models/parakeet-tdt-0.6b-v3-Q8_0.gguf"
  reset; bg prattle "$PRATTLE" serve; sleep 2
  confirm_runtime "${pids[prattle]}" "$work/run"
  target a
  # Without this the checks below would pass with Prattle switched off.
  "${inner[@]}" "$rel/examples/insert" x | grep -q Unavailable || {
    echo "insert-nested-check: Prattle did not connect as the input method:" >&2
    cat "$work/prattle.log" >&2
    exit 2
  }
  open; enter
  check "Prattle running: inserted through it" "$flag" "$(f a.text)"
  check "and the clipboard is untouched" "unchanged" "$(clip)"
  open; enter
  check "a second insert through Prattle" "$flag$flag" "$(f a.text)"
  stop a; reset; target b; target a
  open; stop a; enter
  check "closed meanwhile: Prattle puts nothing into the other window" "" "$(f b.text)"
  stop b prattle; reset; target a
  open; enter
  check "Prattle gone: inserted directly" "$flag" "$(f a.text)"
  stop a
  bg prattle "$PRATTLE" serve; sleep 2
  confirm_runtime "${pids[prattle]}" "$work/run"
  "${inner[@]}" "$rel/examples/insert" x | grep -q Unavailable || {
    echo "insert-nested-check: Prattle did not connect again" >&2
    exit 2
  }
  over_launcher ", Prattle running"
  if [ -n "$chrome" ]; then
    page wayland
    "${inner[@]}" "$rel/examples/insert" x | grep -q Unavailable || {
      echo "insert-nested-check: Prattle did not connect for the page" >&2
      exit 2
    }
    page_takes ", Prattle running"
    page_closed
  fi
  stop prattle
fi

# The popup may not wait for the compositor to say where the focus is: the time from each show to
# that answer stays within the first frame's budget. sway has no such protocol, so only this sees it.
share=$(tr -d '\0' < "$work/sock.log" | awk '
  { t = substr($1, 2, length($1) - 2) }
  /show, sent at/ { asked = t }
  / focused window:/ && asked { ms = (t - asked) / 1000; if (ms > max) max = ms; asked = 0; n++ }
  END { if (n) printf "%.1f", max; else print "none" }')
if awk -v m="$share" 'BEGIN { exit !(m != "none" && m < 50) }'; then
  echo "ok   the window lookup adds at most $share ms to a show"
else
  echo "FAIL window lookup on a show: $share ms, budget 50 ms"; fail=1
fi

[ "$fail" = 0 ] || { echo "--- service log"; tail -n 40 "$work/sock.log"; }
exit $fail
