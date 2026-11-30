#!/bin/bash
# Where the time goes from process start to the first frame (docs/knowledge/app-shell.md, "Launch speed").
#
#   scripts/trace-start.sh BINARY [SECONDS]     one launch of BINARY with NEKO_TRACE_START=1, in a data folder and HOME of its own
#
# Prints the app's start marks (milliseconds since main, and since the mark before) and how long the system took from the spawn to
# main (the first launch of a freshly written binary is slow: the system checks it before it runs). The window is stopped by its PID,
# and so is any daemon it started (by the PID it wrote). Nothing of the real data folder is touched.
set -uo pipefail
bin="${1:?usage: scripts/trace-start.sh BINARY [SECONDS]}"
data="$(mktemp -d "${TMPDIR:-/tmp}/neko-trace-data.XXXXXX")"
home="$(mktemp -d "${TMPDIR:-/tmp}/neko-trace-home.XXXXXX")"
err="$(mktemp "${TMPDIR:-/tmp}/neko-trace-err.XXXXXX")"
mkdir -p "$home/.claude"
t0="$(python3 -I -c 'import time;print(int(time.time()*1000))')"
NEKO_TRACE_START=1 NEKO_DATA_DIR="$data" HOME="$home" "$bin" 2>"$err" &
pid=$!
sleep "${2:-4}"
kill "$pid" 2>/dev/null
wait "$pid" 2>/dev/null
dpid="$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["pid"])' "$data/daemon.json" 2>/dev/null)"
[[ -n "$dpid" ]] && kill "$dpid" 2>/dev/null
main_epoch="$(sed -n 's/.*  main  \[epoch \([0-9]*\)\].*/\1/p' "$err" | head -n 1)"
[[ -n "$main_epoch" ]] && printf 'spawn to main: %s ms\n' "$((main_epoch - t0))"
grep -c start-trace "$err" >/dev/null && sed -n 's/^start-trace \(.*\)  \[epoch .*$/\1/p' "$err"
rm -rf "$data" "$home" "$err"
