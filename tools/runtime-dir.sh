# shellcheck shell=bash
# shellcheck disable=SC2016,SC2034  # quoted for the inner shell; own_env is for the caller
# Sourced by the checks that start Characters or Prattle in vdesk or a compositor nested in it.
# vdesk keeps the caller's XDG_RUNTIME_DIR, where the sockets of the real desktop's services are,
# so what a check starts gets a runtime folder of its own and is refused without one.

# own_runtime WORK: after `vdesk start`. Makes WORK/run, with a link to vdesk's Wayland socket,
# and sets `own_env` to the variables that put a program there. The offer to set up Super+; is
# kept away, as its line would move what the checks click.
own_runtime() {
  vdesk_socket=$(vdesk sh sh -c 'case $WAYLAND_DISPLAY in /*) echo "$WAYLAND_DISPLAY" ;; *) echo "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ;; esac')
  mkdir -p "$1/run" && chmod 700 "$1/run"
  ln -sfn "$vdesk_socket" "$1/run/wayland-vdesk"
  own_env=(XDG_RUNTIME_DIR="$1/run" WAYLAND_DISPLAY=wayland-vdesk CHARACTERS_NO_KEYS_OFFER=1)
}

# refuse_live RUN...: before the first key. RUN runs a command with the environment the programs
# get. Exits if a socket they would use is, or leads into, the real runtime folder: the caller's
# XDG_RUNTIME_DIR or /run/user/UID. vdesk's own Wayland socket is the one exception.
refuse_live() {
  local seen run own_sock path real live
  seen=$("$@" sh -c 'printf "%s\n%s\n" "$XDG_RUNTIME_DIR" "$CHARACTERS_SOCKET"') || seen=
  { read -r run; read -r own_sock; } <<< "$seen" || true
  if [ -z "$run" ]; then
    echo "refused: no XDG_RUNTIME_DIR of its own" >&2
    exit 2
  fi
  for path in "$run" "$run"/* "$run/cosmic-ext-prattle.sock" "$run/cosmic-ext-characters.sock" "${own_sock:-$run}"; do
    real=$(realpath -m -- "$path")
    [ "$real" = "${vdesk_socket:-}" ] && continue
    for live in "/run/user/$(id -u)" "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"; do
      case "$real/" in
        "$(realpath -m -- "$live")"/*)
          echo "refused: $path leads into the real runtime folder ($real)" >&2
          exit 2
          ;;
      esac
    done
  done
}

# confirm_runtime PID DIR: before the first key. Reads what the started program really has, and
# exits unless its runtime folder is DIR, is not the real one, and holds no Prattle or Characters
# socket that resolves into /run/user.
confirm_runtime() {
  local got name real
  got=$(tr '\0' '\n' < "/proc/$1/environ" | sed -n 's/^XDG_RUNTIME_DIR=//p')
  if [ -z "$got" ]; then
    echo "refused: process $1 has no XDG_RUNTIME_DIR" >&2
    exit 2
  fi
  if [ "$(realpath -m -- "$got")" = "/run/user/$(id -u)" ]; then
    echo "refused: process $1 has the real runtime folder, $got" >&2
    exit 2
  fi
  for name in cosmic-ext-prattle.sock cosmic-ext-characters.sock; do
    real=$(realpath -m -- "$got/$name")
    case "$real" in
      /run/user/*)
        echo "refused: $got/$name leads to $real" >&2
        exit 2
        ;;
    esac
  done
  if [ "$got" != "$2" ]; then
    echo "refused: process $1 has the runtime folder '$got', not '$2'" >&2
    exit 2
  fi
  echo "ok   process $1 has its own runtime folder, $got"
}
