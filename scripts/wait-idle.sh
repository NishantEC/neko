#!/bin/bash
# Waits until the daemon of a data folder has no run working, so a restart (an install, a new build) does not cut one off.
#
#   scripts/wait-idle.sh DATA_DIR          say how many runs work and wait until none does
#   scripts/wait-idle.sh DATA_DIR --now    do not wait
#
# The daemon writes how many runs work to DATA_DIR/runs-active (docs/knowledge/run-guard.md, "A restart"). No daemon running, or
# none that writes the file (an older Neko), means nothing to wait for. Nothing is signalled here.
set -euo pipefail
data="${1:?usage: wait-idle.sh DATA_DIR [--now]}"
if [[ "${2:-}" == "--now" ]]; then exit 0; fi

alive() { [[ -n "${1:-}" ]] && kill -0 "$1" 2>/dev/null; }

said=""
while :; do
  daemon=""
  if [[ -f "$data/daemon.json" ]]; then
    daemon="$(sed -E 's/.*"pid":([0-9]+).*/\1/' "$data/daemon.json" 2>/dev/null || true)"
  fi
  alive "$daemon" || exit 0
  n="$(cat "$data/runs-active" 2>/dev/null || true)"
  n="${n//[^0-9]/}"
  if [[ -z "$n" || "$n" == 0 ]]; then
    [[ -n "$said" ]] && echo "No run is working now."
    exit 0
  fi
  if [[ "$n" != "$said" ]]; then
    if [[ "$n" == 1 ]]; then echo "1 run active; waiting (--now to go ahead anyway)"; else echo "$n runs active; waiting (--now to go ahead anyway)"; fi
    said="$n"
  fi
  sleep 2
done
