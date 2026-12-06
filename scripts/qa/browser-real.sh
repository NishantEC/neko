#!/bin/bash
# Proves the Browser plugin against a REAL Chrome: the machine's shared headless Chrome, never one of our own.
# NOT part of scripts/check.sh and not part of scripts/qa/all.sh (the gate must not need Chrome). docs/knowledge/qa.md, "browser-real".
#
#   scripts/qa/browser-real.sh [cargo test filter]
#
# What it does: asks machine-ok, acquires the shared Chrome (`shared-chrome acquire neko-browser-proof`), serves the placeholder pages
# of scripts/qa/browser-real/ from a temp folder on a local port with a tiny Python server (stopped by its PID), then runs the
# `#[ignore]`d tests of crates/neko-daemon/tests/browser_real.rs with NEKO_BROWSER_CDP_URL pointing at the shared Chrome: a debug daemon
# connects to it in a browser context of its own and closes only its own pages. Finally it releases the lease and stops the server.
# Pictures the tests keep go to $NEKO_PROOF_OUT (default: a temp folder, printed).
#
# The product's own path (a Chrome profile for each cat, ChromeLauncher) is not exercised by this script.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
lease=neko-browser-proof
chrome="$HOME/.agents/bin/shared-chrome"
[[ -x "$chrome" ]] || { printf 'No shared Chrome tooling at %s\n' "$chrome" >&2; exit 2; }
if [[ -x "$HOME/.agents/bin/machine-ok" ]]; then
  verdict="$("$HOME/.agents/bin/machine-ok" 2>/dev/null | head -n 1)"
  [[ "$verdict" == WAIT* ]] && { printf 'The machine says %s: not starting.\n' "$verdict" >&2; exit 2; }
fi
export NEKO_TARGET="${NEKO_TARGET:-$HOME/Library/Caches/neko/target}"
site="$(mktemp -d /tmp/neko-browser-proof.XXXXXX)"
out="${NEKO_PROOF_OUT:-$(mktemp -d /tmp/neko-browser-proof-out.XXXXXX)}"
mkdir -p "$out"
server_pid=""
cleanup() {
  [[ -n "$server_pid" ]] && kill "$server_pid" 2>/dev/null
  "$chrome" release "$lease" >/dev/null 2>&1
  rm -rf "$site"
}
trap cleanup EXIT

# A free port, then the placeholder pages with that port filled in.
port="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')"
for f in scripts/qa/browser-real/*.html; do sed "s/__PORT__/$port/g" "$f" > "$site/$(basename "$f")"; done
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$site" >/dev/null 2>&1 &
server_pid=$!
for _ in $(seq 1 50); do curl -fs "http://127.0.0.1:$port/index.html" >/dev/null 2>&1 && break; sleep 0.1; done
curl -fs "http://127.0.0.1:$port/index.html" >/dev/null || { printf 'The placeholder server did not start.\n' >&2; exit 1; }

endpoint="$("$chrome" acquire "$lease")" || { printf 'Could not acquire the shared Chrome.\n' >&2; exit 1; }
printf 'Shared Chrome: %s   placeholder pages: http://127.0.0.1:%s/   pictures: %s\n' "$endpoint" "$port" "$out"

CARGO_TARGET_DIR="$NEKO_TARGET/core" cargo build --quiet -p neko-daemon -p neko-core --bins || exit 1
NEKO_BROWSER_CDP_URL="$endpoint" NEKO_PROOF_URL="http://127.0.0.1:$port" NEKO_PROOF_OUT="$out" \
  CARGO_TARGET_DIR="$NEKO_TARGET/core" cargo test -p neko-daemon --test browser_real -- --ignored --nocapture --test-threads=1 "$@"
status=$?
printf 'browser-real: %s (pictures in %s)\n' "$([[ $status -eq 0 ]] && echo PASSED || echo FAILED)" "$out"
exit $status
