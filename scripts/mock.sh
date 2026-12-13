#!/bin/bash
# Opens the real Neko on fake data (docs/knowledge/mocking.md): the real daemon on a store the generator made, Neko Dev pointed at
# it, and the Neko Mock window that changes the data with real requests while Neko Dev watches. The fake CLI is `claude`, so
# nothing calls a model; /Applications/Neko.app and its data are never touched.
#
#   scripts/mock.sh [PRESET] [--no-build] [--no-window]
#
# PRESET is empty, new, power (the default) or extreme. Quit the Neko Mock window, or press Ctrl-C here, to end everything.
#
# What it starts, all by PID, all ended when it exits:
#   1. neko-mock-store writes a real store into a temporary folder, then the real debug daemon opens it (the fake CLI as claude,
#      the debug clock on, --exit-with-parent <this script's PID>); a new preset or a shuffle means a new store and a restart;
#   2. Neko Dev: a development bundle of its own, in the temporary folder, opened on that data folder with preferences of its own;
#   3. Neko Mock: the control window (apps/neko/examples/neko-mock.rs), a child of this script.
# The temporary folder is removed at the end. Only processes this script started are stopped.
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
target="${NEKO_TARGET:-$HOME/Library/Caches/neko/target}"
preset="power" build=1 window=1
for a in "$@"; do
  case "$a" in
    --no-build) build=0 ;;
    --no-window) window=0 ;;
    --help|-h) sed -n '2,14p' "$0"; exit 0 ;;
    empty|new|power|extreme) preset="$a" ;;
    *) printf 'Unknown argument: %s (a preset is empty, new, power or extreme)\n' "$a" >&2; exit 2 ;;
  esac
done

# Keep the machine cool: WAIT means do not start heavy work yet.
if [[ -x "$HOME/.agents/bin/machine-ok" ]] && (( build )); then
  waited=0
  until verdict="$("$HOME/.agents/bin/machine-ok" 2>/dev/null | head -n 1)"; [[ "$verdict" != WAIT* ]]; do
    if (( waited >= 600 )); then printf 'The machine is still busy (%s); building anyway.\n' "$verdict"; break; fi
    (( waited == 0 )) && printf 'Waiting for the machine to cool (%s)...\n' "$verdict"
    sleep 30; waited=$((waited + 30))
  done
fi

work="$(mktemp -d /tmp/neko-mock.XXXXXX)" || exit 2
work="$(cd "$work" && pwd -P)"  # /private/tmp/...: the path a process shows
data="$work/data"; control="$work/control"; mkdir -p "$data" "$control/prefs" "$work/home"
daemon_pid="" app_pid="" mock_pid="" cleaned=0

alive() { [[ -n "${1:-}" ]] && kill -0 "$1" 2>/dev/null; }
# The PID of the process whose executable is exactly $1 (read only).
pid_of() { /bin/ps -axo pid=,command= | awk -v exe="$1" '{ pid = $1; sub(/^ *[0-9]+ /, ""); if ($0 == exe || index($0, exe " ") == 1) print pid }' | tail -n 1; }
stop_pid() {
  local pid="$1"
  alive "$pid" || return 0
  kill -TERM "$pid" 2>/dev/null
  for _ in $(seq 1 50); do alive "$pid" || return 0; sleep 0.1; done
  kill -KILL "$pid" 2>/dev/null
}
finish() {
  (( cleaned )) && return
  cleaned=1
  trap - EXIT INT TERM
  stop_pid "$mock_pid"
  stop_pid "$app_pid"
  stop_pid "$daemon_pid"
  # Anything still running from the temporary folder (a copy of Neko Dev another press of "Open Neko" started).
  while read -r pid; do [[ -n "$pid" ]] && stop_pid "$pid"; done < <(/bin/ps -axo pid=,command= | awk -v w="$work/" 'index($0, w) && !/awk/ {print $1}')
  rm -rf "$work"
  printf 'Mock ended; nothing is left running.\n'
}
trap 'finish; exit 130' INT
trap 'finish; exit 143' TERM
trap 'finish' EXIT

if (( build )); then
  printf 'Building the debug daemon, the fake CLI, the generator, Neko Dev and Neko Mock...\n'
  CARGO_TARGET_DIR="$target/core" cargo build --quiet --manifest-path "$root/Cargo.toml" -p neko-daemon -p neko-core --bins || exit 2
  (cd "$root/apps/neko" && CARGO_TARGET_DIR="$target/app" cargo build --quiet --bin neko --example neko-mock) || exit 2
  NEKO_TARGET="$target" "$root/scripts/build-app.sh" --dev "$work/bundle" >/dev/null || exit 2
  mv "$work/bundle/Neko.app" "$work/bundle/Neko Dev.app" || exit 2
fi
bundle="$work/bundle/Neko Dev.app"
exe="$bundle/Contents/MacOS/neko"
daemon="$target/core/debug/neko-daemon"
fake="$target/core/debug/neko-fake-claude"
store="$target/core/debug/neko-mock-store"
mockwin="$target/app/debug/examples/neko-mock"
[[ -x "$daemon" && -x "$fake" && -x "$store" ]] || { printf 'Missing the debug daemon, the fake CLI or neko-mock-store (build first).\n' >&2; exit 2; }
[[ -x "$exe" ]] || { printf 'Missing the Neko Dev bundle (build first, without --no-build).\n' >&2; exit 2; }

# 1. A real store, then the real daemon on it. A seed and "long titles" belong to the store, so a shuffle is a new seed.
seed=1 long=0
make_store() { # preset seed long
  find "$data" -mindepth 1 -maxdepth 1 -exec rm -rf {} +
  local extra=()
  [[ "$3" == 1 ]] && extra=(--long-titles)
  "$store" --preset "$1" --out "$data" --seed "$2" ${extra[@]+"${extra[@]}"} >"$work/store.log" 2>&1 || { printf 'The generator failed:\n'; cat "$work/store.log"; return 1; }
}
start_daemon() {
  # The fake CLI is claude; the daemon ends by itself if this script is killed.
  env -i HOME="$work/home" PATH=/usr/bin:/bin:/usr/sbin:/sbin LANG=en_US.UTF-8 NEKO_HEAT=ok NEKO_CLAUDE_BIN="$fake" NEKO_DEBUG_CLOCK=1 \
    "$daemon" --data-dir "$data" --exit-with-parent "$$" >>"$work/daemon.log" 2>&1 &
  daemon_pid=$!
  for _ in $(seq 1 600); do
    [[ -f "$data/daemon.json" ]] && return 0
    alive "$daemon_pid" || { printf 'The daemon ended at start:\n'; cat "$work/daemon.log"; return 1; }
    sleep 0.1
  done
  printf 'The daemon did not start within 60 s:\n'; cat "$work/daemon.log"; return 1
}
make_store "$preset" "$seed" "$long" || exit 2
start_daemon || exit 2
printf 'Daemon %s: preset %s, data %s\n' "$daemon_pid" "$preset" "$data"

# 2. Neko Dev, on that folder, with preferences of its own (never the development copy's).
/usr/bin/open -n "$bundle" --env "NEKO_DATA_DIR=$data" --env "RUNE_PREFS_DIR=$control/prefs"
for _ in $(seq 1 100); do app_pid="$(pid_of "$exe")"; [[ -n "$app_pid" ]] && break; sleep 0.1; done
[[ -n "$app_pid" ]] || { printf 'Neko Dev did not start\n' >&2; exit 2; }
printf 'Neko Dev %s is open on the mock data.\n' "$app_pid"

# 3. The control window; this script serves its requests (a new preset, a shuffle, long titles) until it is quit.
if (( window )); then
  "$mockwin" --data-dir "$data" --control-dir "$control" --neko-app "$bundle" --preset "$preset" >"$work/mock.log" 2>&1 &
  mock_pid=$!
  printf 'Neko Mock %s is open. Quit it (or press Ctrl-C here) to end everything.\n' "$mock_pid"
else
  printf 'Press Ctrl-C to end everything.\n'
fi
while true; do
  if (( window )); then alive "$mock_pid" || break; else alive "$daemon_pid" || break; fi
  if [[ -f "$control/request" ]]; then
    req="$(cat "$control/request")"; rm -f "$control/request"
    for kv in $req; do
      case "$kv" in
        preset=*) preset="${kv#preset=}" ;;
        long=*) long="${kv#long=}" ;;
        seed=*) seed="${kv#seed=}" ;;
      esac
    done
    printf 'New store: preset %s, seed %s, long titles %s\n' "$preset" "$seed" "$long"
    stop_pid "$daemon_pid"
    make_store "$preset" "$seed" "$long" && start_daemon || break
  fi
  sleep 0.3
done
