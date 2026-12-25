#!/bin/bash
# Memory gate: runs the release build in a headless vdesk desktop, reads the service's own
# /proc/PID/smaps_rollup while it is hidden, open, and hidden again after 80 open/close cycles
# (emoji and symbol searches, scrolling, a copy), and checks the budgets in docs/DESIGN.md:
#   hidden and never opened, 18 s after the start: anonymous < 6 MB and RSS < 16 MB, as the file
#   pages the start read are given back after 15 s
#   anonymous growth from cycle 20 to cycle 80: under 12 kB a cycle. The first openings fill caches;
#   what a later one still leaves behind is a leak, and libcosmic's own is 5 to 8 kB, a pick being up to three surfaces
#   first frame after the show request: p95 under 50 ms
#   hidden for 15 s: file pages are given back; RSS stays under 20 MB and the next first frame under 100 ms
# Never touches the live desktop: own socket, own XDG folders.
#
#   tools/memory-check.sh [BINARY]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/runtime-dir.sh
. "$here/runtime-dir.sh"
bin=${1:-$here/../target/release/cosmic-ext-characters}
[ -x "$bin" ] || { echo "memory-check: no binary at $bin (cargo build --release)" >&2; exit 2; }
command -v vdesk > /dev/null || { echo "memory-check: vdesk not installed" >&2; exit 2; }

export VDESK_NAME=characters-mem-$$
work=$(mktemp -d "${TMPDIR:-/tmp}/characters-mem.XXXXXX")
sock=$work/sock
log=$work/sock.log
trap 'vdesk stop > /dev/null 2>&1 || true; rm -rf "$work"' EXIT
mkdir -p "$work/home" "$work/config" "$work/state" "$work/data"
vdesk start 1920x1080 > /dev/null
own_runtime "$work"
env_run() { vdesk sh env HOME="$work/home" CHARACTERS_SOCKET="$sock" CHARACTERS_NO_START=1 \
  "${own_env[@]}" \
  XDG_CONFIG_HOME="$work/config" XDG_STATE_HOME="$work/state" XDG_DATA_HOME="$work/data" "$@"; }
refuse_live env_run
ctl() { env_run "$bin" "$@"; }
env_run bash -c "'$bin' serve > '$log' 2>&1 & echo \$! > '$work/pid'"
sleep 0.3
confirm_runtime "$(cat "$work/pid")" "$work/run"
for _ in $(seq 100); do [ -S "$sock" ] && break; sleep 0.05; done
[ -S "$sock" ] || { echo "memory-check: service did not start; see $log" >&2; exit 2; }
pid=$(cat "$work/pid")
sleep 18

# kB of one field of smaps_rollup.
field() { awk -v f="$1:" '$1 == f { print $2 }' "/proc/$pid/smaps_rollup"; }
# Anonymous memory in kB, resident or swapped out: a busy machine swaps, which would hide growth.
anon() { echo $(($(field Anonymous) + $(field Swap))); }
mb() { awk -v k="$1" 'BEGIN { printf "%.1f", k / 1024 }'; }
snapshot() {
  printf '%-34s RSS %5s MB  PSS %5s MB  anon %5s MB  swap %4s MB  threads %s\n' "$1" \
    "$(mb "$(field Rss)")" "$(mb "$(field Pss)")" "$(mb "$(field Anonymous)")" "$(mb "$(field Swap)")" \
    "$(ls "/proc/$pid/task" | wc -l)"
}

echo "memory-check: service pid $pid"
snapshot "hidden, never opened, idle"
hidden_anon=$(anon)
hidden_rss=$(field Rss)

ctl show; sleep 0.8
snapshot "open (first show)"
for k in $(seq 12); do vdesk key Down; done
snapshot "open, scrolled"
vdesk key Escape; sleep 0.8
snapshot "hidden after first close"

warm=20
cycles=${CYCLES:-80}
[ "$cycles" -gt "$warm" ] || { echo "memory-check: CYCLES must be more than $warm" >&2; exit 2; }
for i in $(seq $cycles); do
  ctl show; sleep 0.3
  vdesk type "face"; sleep 0.15
  for _ in 1 2 3 4 5 6; do vdesk key Down; done
  vdesk key BackSpace BackSpace BackSpace BackSpace
  # A symbol search reads the Unicode name tables.
  vdesk type "arrow"; sleep 0.15
  for _ in 1 2 3 4 5 6; do vdesk key Down; done
  vdesk key BackSpace BackSpace BackSpace BackSpace BackSpace
  for _ in $(seq 25); do vdesk key Down; done
  if [ $((i % 5)) -eq 0 ]; then vdesk key Return; else vdesk key Escape; fi
  sleep 0.45
  if [ "$i" -eq "$warm" ]; then snapshot "hidden after $i cycles"; warm_anon=$(anon); fi
  if [ -n "${VERBOSE:-}" ] && [ $((i % 10)) -eq 0 ]; then snapshot "hidden after $i cycles"; fi
done
snapshot "hidden after $cycles cycles"
final_anon=$(anon)
final_rss=$(field Rss)
warm_shows=$(grep -c 'first frame' "$log")
# The service gives back its file pages after 15 s hidden (IDLE_PAGE_OUT in src/app.rs).
sleep 18
snapshot "hidden, idle 18 s"
idle_rss=$(field Rss)
ctl show; sleep 0.8; snapshot "open after the idle"; vdesk key Escape; sleep 0.8

# First-frame times from the service log, in ms, one per show.
frames=$(grep -o 'first frame [0-9.]* ms' "$log" | head -n "$warm_shows" | awk '{ print $3 }' | sort -n)
cold=$(grep -o 'first frame [0-9.]* ms' "$log" | tail -n 1 | awk '{ print $3 }')
n=$(echo "$frames" | wc -l)
p95=$(echo "$frames" | awk -v n="$n" 'NR == int(n * 0.95 + 0.999) { print }')
echo "first frame after the idle (file pages read back in): $cold ms"
echo "first frame after show: n=$n min $(echo "$frames" | head -1) median $(echo "$frames" | awk -v n="$n" 'NR == int((n + 1) / 2)') p95 $p95 max $(echo "$frames" | tail -1) ms"

fail=0
check() { if awk -v v="$1" -v lim="$2" 'BEGIN { exit !(v < lim) }'; then echo "ok   $3"; else echo "FAIL $3"; fail=1; fi; }
check "$hidden_anon" $((6 * 1024)) "hidden anonymous $(mb "$hidden_anon") MB < 6 MB"
check "$hidden_rss" $((16 * 1024)) "hidden RSS, never opened $(mb "$hidden_rss") MB < 16 MB"
check "$idle_rss" $((20 * 1024)) "hidden RSS after the idle $(mb "$idle_rss") MB < 20 MB (after cycles, before the idle: $(mb "$final_rss") MB)"
check "$cold" 100 "first frame after the idle ${cold} ms < 100 ms"
grew=$((final_anon - warm_anon))
each=$(awk -v g="$grew" -v n="$((cycles - warm))" 'BEGIN { printf "%.1f", g / n }')
check "$each" 12 "anonymous grew $each kB a cycle from cycle $warm ($(mb "$warm_anon") MB) to $cycles ($(mb "$final_anon") MB) < 12 kB"
check "$p95" 50 "first frame p95 ${p95} ms < 50 ms"
[ "$n" -ge $((cycles + 1)) ] || { echo "FAIL only $n of $((cycles + 1)) warm shows were measured"; fail=1; }
exit $fail
