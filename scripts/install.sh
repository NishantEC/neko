#!/bin/bash
# Runs the gate, builds Neko.app and puts it in /Applications. Nothing here updates itself.
#
#   scripts/install.sh                 real QA's verdict, the gate, then wait until no run works, then build and install
#   scripts/install.sh --skip-checks   build and install without the gate (say why when you use it)
#   scripts/install.sh --now           do not wait for runs that work (a restart interrupts them)
#   scripts/install.sh --allow-red     install although real QA is red for this commit (say why when you use it)
#
# First scripts/qa/real-gate.sh: while the newest real-CLI verdict (scripts/qa/all.sh --real) for this commit, or the nearest one
# before it, is red, this stops with "real QA is red for <sha>" (docs/knowledge/qa.md, "The real-CLI gate").
#
# An installed Neko that is running is not stopped: quit it first, then run this again. Its daemon may still be working on a run after
# the app quit: the install waits for it ("1 run active; waiting"), so nothing is cut off (docs/knowledge/run-guard.md, "A restart").
# Once installed, that previous daemon is stopped cleanly, so the new app starts a daemon of its own version.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
checks=true
now=()
allow=()
for option in "$@"; do
  case "$option" in
    --skip-checks) checks=false ;;
    --now) now=(--now) ;;
    --allow-red) allow=(--allow-red) ;;
    --help|-h) sed -n '2,13p' "$0"; exit 0 ;;
    *) printf 'Unknown option: %s\n' "$option" >&2; exit 2 ;;
  esac
done
"$root/scripts/qa/real-gate.sh" ${allow[@]+"${allow[@]}"}
if $checks; then
  "$root/scripts/check.sh"
fi
if pgrep -f '/Applications/Neko.app/Contents/MacOS/neko$' >/dev/null; then
  echo "Neko is running. Quit it (Neko ▸ Quit Neko) and run this again." >&2
  exit 1
fi
app="$("$root/scripts/build-app.sh" | tail -n 1)"
"$root/scripts/wait-idle.sh" "$HOME/Library/Application Support/neko" ${now[@]+"${now[@]}"}
rm -rf /Applications/Neko.app
ditto "$app" /Applications/Neko.app
# The old daemon outlives its app (it keeps rounds and waits going) and would refuse the new app at hello when the protocol
# changed. wait-idle has just seen no run working, so stop it cleanly (SIGTERM: run-guard.md); the new app starts the new daemon.
for pid in $(pgrep -f '^/Applications/Neko.app/Contents/MacOS/neko-daemon ' || true); do
  kill -TERM "$pid" 2>/dev/null && echo "Stopped the previous daemon (pid $pid); the new Neko starts its own."
done
echo "Installed /Applications/Neko.app. Open it from Launchpad, Spotlight or: open -a Neko"
