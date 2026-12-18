#!/bin/bash
# The gate: nothing reaches main or /Applications unless this passes.
#
#   scripts/check.sh          clippy's always-a-defect lints and every test, in both workspaces, and the privacy check
#                             (tests run with cargo-nextest, many at once; `cargo test` where it is not installed)
#   scripts/check.sh --quick  compile only, both workspaces (the pre-commit hook)
#
# Two Cargo workspaces: the daemon's (repository root) and the app's (apps/neko, its own because of Rune's patch table).
# Build output goes to $NEKO_TARGET/core and $NEKO_TARGET/app (default ~/Library/Caches/neko/target).
# Each run's step logs go in a folder of its own, $TMPDIR/neko-check.XXXXXX/<step>.log (gates run side by side never share one):
# removed when every step passes, kept and named when one fails. No formatter runs here on purpose.
# Every full run adds a line to ~/Library/Application Support/neko-qa/gate-times.tsv (scripts/gate-times.sh shows the last ten) and
# names the ten slowest tests (docs/knowledge/qa.md, "Gate timings").
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
mode=full
for option in "$@"; do
  case "$option" in
    --quick) mode=quick ;;
    --help) sed -n '2,12p' "$0"; exit 0 ;;
    *) printf 'Unknown option: %s\n' "$option" >&2; exit 2 ;;
  esac
done

# Keep the machine cool: where the shared check exists, wait (up to ten minutes) only while it says WAIT. WARM builds; the owner
# asked that work not stall on a warm Mac (2026-12-13).
if [[ -x "$HOME/.agents/bin/machine-ok" ]]; then
  waited=0
  until verdict="$("$HOME/.agents/bin/machine-ok" 2>/dev/null | head -n 1)"; [[ "$verdict" != WAIT* ]]; do
    if (( waited >= 600 )); then printf 'The machine is still busy (%s); building anyway.\n' "$verdict"; break; fi
    (( waited == 0 )) && printf 'Waiting for the machine to cool (%s)…\n' "$verdict"
    sleep 30; waited=$((waited + 30))
  done
fi

target="${NEKO_TARGET:-$HOME/Library/Caches/neko/target}"
logs="$(mktemp -d "${TMPDIR:-/tmp}/neko-check.XXXXXX")" || { printf 'Could not make a folder for the logs\n' >&2; exit 2; }
failed=()
# Tests that failed and then passed when run again alone, one at a time. Kept outside the repository, so flaky tests stay visible
# until they are fixed (docs/knowledge/qa.md, "Flaky tests").
flakes="${NEKO_FLAKES:-$HOME/Library/Application Support/neko-qa/flakes.log}"
gate_started=$SECONDS
step_names=(); step_secs=()
step() {
  local name="$1"; shift
  local started=$SECONDS took
  if "$@" >"$logs/$name.log" 2>&1; then
    took=$((SECONDS - started))
    printf '  ok    %-14s %3ss\n' "$name" "$took"
  elif [[ "$name" == *-test ]] && retried=$(retry_alone "$name"); then
    took=$((SECONDS - started))
    printf '  ok    %-14s %3ss  (flaky, passed when run again alone: %s)\n' "$name" "$took" "$retried"
    mkdir -p "$(dirname "$flakes")" && printf '%s %s %s\n' "$(date -u +%FT%TZ)" "$(git -C "$root" rev-parse --short HEAD 2>/dev/null)" "$retried" >>"$flakes"
  else
    took=$((SECONDS - started))
    printf '  FAIL  %-14s %3ss  (%s)\n' "$name" "$took" "$logs/$name.log"
    tail -n 25 "$logs/$name.log" | sed 's/^/        /'
    failed+=("$name")
  fi
  step_names+=("$name"); step_secs+=("$took")
}

# Runs each test that failed in a test step's log once more, alone and on one thread. Prints their names and succeeds only if every
# one passed; a test that fails twice, or a failure that names no test (a build error), fails the step.
retry_alone() {
  local name="$1" runner pairs line bin test ok=1 names=()
  case "$name" in core-test) runner=core ;; app-test) runner=app ;; *) return 1 ;; esac
  if (( nextest )); then
    pairs=$(python3 "$root/scripts/failed-tests.py" --nextest "$logs/$name.log")
  else
    pairs=$(python3 "$root/scripts/failed-tests.py" "$logs/$name.log")
  fi
  [[ -n "$pairs" ]] || return 1
  while IFS=$'\t' read -r bin test; do
    if (( nextest )); then
      # `bin` is nextest's binary id (neko-daemon::sends); the filter names exactly this test of exactly that binary.
      if "$runner" nextest run --no-fail-fast --config-file "$nextest_config" -j 1 -E "binary_id(=$bin) & test(=$test)" >>"$logs/$name.retry.log" 2>&1; then names+=("$test"); else ok=0; fi
    # shellcheck disable=SC2086
    elif "$runner" test --quiet $bin -- "$test" --exact --test-threads=1 >>"$logs/$name.retry.log" 2>&1; then names+=("$test"); else ok=0; fi
  done <<<"$pairs"
  (( ok )) || return 1
  printf '%s' "${names[*]}"
}

# The ten slowest tests of this run, from nextest's own status lines ("PASS [  12.345s] ( 7/1056) crate::binary test_name").
slowest() {
  (( nextest )) || return 0
  python3 "$root/scripts/failed-tests.py" --slowest "$logs"/core-test.log "$logs"/app-test.log 2>/dev/null | sed -n '1,10{/./s/^/  slowest: /p;}'
}

# One line for this run in the gate's timing file: time, commit, every step's seconds, the total and the result.
record_times() {
  local result="$1" file="${NEKO_GATE_TIMES:-$HOME/Library/Application Support/neko-qa/gate-times.tsv}" all=(core-clippy core-test daemon-build app-clippy app-test privacy stray-daemons) row i n
  mkdir -p "$(dirname "$file")" || return 0
  [[ -s "$file" ]] || { printf 'time\tsha\t%s\ttotal\tresult\n' "$(IFS=$'\t'; echo "${all[*]}")" >"$file"; }
  row="$(date -u +%FT%TZ)\t$(git -C "$root" rev-parse --short HEAD 2>/dev/null)"
  for n in "${all[@]}"; do
    secs="-"
    for i in "${!step_names[@]}"; do [[ "${step_names[$i]}" == "$n" ]] && secs="${step_secs[$i]}"; done
    row+="\t$secs"
  done
  printf '%b\t%s\t%s\n' "$row" "$((SECONDS - gate_started))" "$result" >>"$file"
}

# Lints that are always a defect in committed code. The wider clippy set is advice, shown but never blocking.
lints=(-D unused_must_use -D clippy::correctness -D clippy::suspicious -D clippy::dbg_macro -D clippy::todo -D clippy::unimplemented)

core() { CARGO_TARGET_DIR="$target/core" cargo "$@"; }
# The app's tests start a daemon; it runs the fake CLI as `claude`, never the real one (no test spends anything).
app() { (cd "$root/apps/neko" && CARGO_TARGET_DIR="$target/app" NEKO_DAEMON_BIN="$target/core/debug/neko-daemon" NEKO_CLAUDE_BIN="$target/core/debug/neko-fake-claude" cargo "$@"); }

# Tests run with cargo-nextest (many tests at once, each in its own process, a time limit on each: .config/nextest.toml), a developer
# tool and not a dependency. Without it they run as before, with cargo test.
nextest=0
nextest_config="$root/.config/nextest.toml"
if cargo nextest --version >/dev/null 2>&1; then nextest=1; fi
core_tests() { if (( nextest )); then core nextest run --workspace --no-fail-fast --config-file "$nextest_config"; else core test --workspace --quiet; fi; }
app_tests() { if (( nextest )); then app nextest run --no-fail-fast --config-file "$nextest_config"; else app test --quiet; fi; }

printf 'neko check (%s)\n' "$mode"
if [[ "$mode" == full ]] && (( ! nextest )); then
  printf '  (cargo-nextest is not installed: tests run one binary at a time with cargo test; cargo install cargo-nextest --locked)\n'
fi
if [[ "$mode" == quick ]]; then
  step core-check core check --workspace --all-targets --quiet
  step app-check app check --all-targets --quiet
else
  step core-clippy core clippy --workspace --all-targets --quiet -- "${lints[@]}"
  step core-test core_tests
  # The app's end-to-end test starts these: the daemon, and the fake CLI it runs instead of `claude`.
  step daemon-build core build --quiet -p neko-daemon -p neko-core --bins
  step app-clippy app clippy --all-targets --quiet -- "${lints[@]}"
  step app-test app_tests
  step privacy bash "$root/scripts/privacy-check.sh"
  # Nothing a test started may outlive it (docs/knowledge/run-guard.md, "Test daemons").
  step stray-daemons bash "$root/scripts/stray-daemons.sh"
fi

if [[ "$mode" == full ]]; then
  slowest
  record_times "$( (( ${#failed[@]} )) && echo fail || echo pass )"
fi
if (( ${#failed[@]} )); then
  printf 'Failed: %s (logs: %s)\n' "${failed[*]}" "$logs"
  exit 1
fi
rm -rf "$logs"
printf 'All checks passed.\n'
