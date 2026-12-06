#!/bin/bash
# Runs QA scenarios for the current commit and writes one summary.md (docs/knowledge/qa.md).
#
#   scripts/qa/all.sh [--window]                      every fake-CLI scenario, headless (and in a window too, with --window)
#   scripts/qa/all.sh --real [--yes] [--only A,B]     every real-CLI scenario (real-*.json): real model calls, the cheapest model
#
#   --real    prints what it will spend first and runs only with --yes (or NEKO_QA_SPEND_OK=1): the spend needs the owner's OK.
#             Keeps each run's stream-json (scripts/qa/claude-record.sh) for the replay fixtures, warns when `claude --version`
#             differs from the one last measured (tests/fixtures/real/claude-version.txt), and archives the verdict for this commit
#             in $NEKO_QA_VERDICTS/<UTC time>-<commit>/ (default ~/Library/Application Support/neko-qa/verdicts). A red verdict
#             stops scripts/install.sh and scripts/show.sh (scripts/qa/real-gate.sh) until a later run is green.
#   --only    the real scenarios to run, by name (a rerun of the red ones); the verdict says it was partial.
#
# The summary goes to $NEKO_QA_OUT/<UTC time>-all[-real]/summary.md, with a link to each run's folder. Exit code non-zero on any
# failure.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
window=0 real=0 yes=0 only=""
while (( $# )); do
  case "$1" in
    --window) window=1 ;;
    --real) real=1 ;;
    --yes) yes=1 ;;
    --only) only="${2:-}"; shift ;;
    --only=*) only="${1#--only=}" ;;
    --help|-h) sed -n '2,17p' "$0"; exit 0 ;;
    *) printf 'Unknown argument: %s\n' "$1" >&2; exit 2 ;;
  esac
  shift
done
[[ "${NEKO_QA_SPEND_OK:-}" == 1 ]] && yes=1
if [[ -n "$only" ]] && (( ! real )); then printf -- '--only is for --real\n' >&2; exit 2; fi

# The scenarios to run, and for --real what they are expected to cost (each scenario's `spend`, or the default).
real_list=()
if (( real )); then
  while IFS= read -r f; do real_list+=("$f"); done < <(python3 - "$root/apps/neko/qa" "$only" <<'PY'
import json, os, sys
folder, only = sys.argv[1], [o for o in sys.argv[2].split(",") if o]
names = []
for f in sorted(os.listdir(folder)):
    if not (f.startswith("real-") and f.endswith(".json")):
        continue
    v = json.load(open(os.path.join(folder, f)))
    if "real" in v.get("cli", []) and (not only or v["name"] in only):
        names.append(os.path.join(folder, f))
missing = [o for o in only if not any(os.path.basename(n) == o + ".json" for n in names)]
if missing:
    sys.stderr.write("No real scenario named " + ", ".join(missing) + "\n")
    sys.exit(2)
print("\n".join(names))
PY
  ) || exit 2
  (( ${#real_list[@]} )) || { printf 'No real scenarios to run.\n' >&2; exit 2; }
  python3 - "${real_list[@]}" <<'PY'
import json, os, sys
# Measured on the cheapest model (haiku), 2026-11-28: $0.005 to $0.05 a scenario. A scenario may say more in `spend`.
total, minutes = 0.0, 0.0
print("These real scenarios make real model calls (model %s), on your own login:" % (os.environ.get("NEKO_QA_MODEL") or "haiku"))
for f in sys.argv[1:]:
    v = json.load(open(f))
    s = v.get("spend", {})
    usd, mins = float(s.get("usd", 0.05)), float(s.get("minutes", 5))
    total += usd
    minutes += mins
    print(f"  {v['name']:<28} about ${usd:.2f}, up to {mins:.0f} min")
print(f"Estimated spend: about ${total:.2f} in total, up to {minutes:.0f} minutes (an estimate: Claude Code reports the real cost).")
PY
  if (( ! yes )); then
    if [[ -t 0 ]]; then
      read -r -p "Spend it? [y/N] " answer
      [[ "$answer" == y || "$answer" == Y ]] || { printf 'Nothing was run.\n'; exit 2; }
    else
      printf 'Nothing was run: give --yes (or NEKO_QA_SPEND_OK=1) once the spend is agreed.\n' >&2
      exit 2
    fi
  fi
fi

out_root="${NEKO_QA_OUT:-/tmp/neko-qa}"
mkdir -p "$out_root" || exit 2
out_root="$(cd "$out_root" && pwd -P)"
export NEKO_QA_OUT="$out_root"
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
summary_dir="$out_root/$stamp-all$( (( real )) && echo -real)"
mkdir -p "$summary_dir" || exit 2
list="$summary_dir/runs.txt"
: > "$list"

# One build for all of them.
target="${NEKO_TARGET:-$HOME/Library/Caches/neko/target}"
CARGO_TARGET_DIR="$target/core" cargo build --quiet --manifest-path "$root/Cargo.toml" -p neko-daemon -p neko-core --bins || exit 2
(cd "$root/apps/neko" && CARGO_TARGET_DIR="$target/app" cargo build --quiet --bin neko --example neko-qa) || exit 2
# The window runs' bundle is made again from this build by the first of them.
(( window )) && rm -rf "$target/qa-bundle"

one() {
  local log
  log="$(mktemp /tmp/neko-qa-all.XXXXXX)"
  "$root/scripts/qa/run.sh" "$@" --no-build | tee "$log"
  sed -n 's/^Result: //p' "$log" >> "$list"
  rm -f "$log"
}

drift=""
if (( real )); then
  # The CLI these runs use, against the version Neko's stream mapping was last measured on.
  measured="$(tr -d '[:space:]' < "$root/tests/fixtures/real/claude-version.txt" 2>/dev/null || true)"
  found="$(command -v claude || true)"
  now=""
  [[ -n "$found" ]] && now="$("$found" --version 2>/dev/null | head -n 1 | grep -Eo '[0-9]+\.[0-9]+\.[0-9]+' | head -n 1 || true)"
  if [[ -z "$now" ]]; then
    drift="could not read \`claude --version\`"
  elif [[ "$now" != "$measured" ]]; then
    drift="Claude Code is $now; Neko's stream mapping was last measured on $measured (tests/fixtures/real/claude-version.txt)"
  fi
  [[ -n "$drift" ]] && printf 'WARNING: %s. Record its streams and check the replay tests (docs/knowledge/qa.md, "Replay fixtures").\n' "$drift"
  export NEKO_QA_RECORD=1
  for f in "${real_list[@]}"; do one "$f" --cli real; done
else
  for f in "$root"/apps/neko/qa/*.json; do
    clis="$(python3 -c 'import json,sys; print(" ".join(json.load(open(sys.argv[1])).get("cli", ["fake"])))' "$f")"
    has_window="$(python3 -c 'import json,sys; print(1 if json.load(open(sys.argv[1])).get("window") else 0)' "$f")"
    headless="$(python3 -c 'import json,sys; print(0 if json.load(open(sys.argv[1])).get("headless") is False else 1)' "$f")"
    if [[ " $clis " == *" fake "* ]]; then
      (( headless )) && one "$f"
      (( window && has_window )) && one "$f" --window
    fi
  done
fi

python3 - "$list" "$summary_dir/summary.md" <<'PY'
import json, os, sys
runs = [l.strip() for l in open(sys.argv[1]) if l.strip()]
rows, passed, failed, checks_ok, checks_all, cost = [], 0, 0, 0, 0, 0.0
commit = "unknown"
for d in runs:
    try:
        r = json.load(open(os.path.join(d, "result.json")))
    except Exception:
        rows.append(f"| {os.path.basename(d)} | ? | ? | **rig error** (no result.json) | | {d} |")
        failed += 1
        continue
    commit = r.get("commit", commit)
    ex = r.get("expectations", [])
    ok = sum(1 for e in ex if e["result"] == "pass")
    checks_ok += ok
    checks_all += len(ex)
    # Every failure, not only the first: each with its step and its reason's first line.
    fails = [e for e in ex if e["result"] == "fail"]
    why = "<br>".join(f"step {e['step']}: {e['expect']}: {(e.get('reason') or '').splitlines()[0] if e.get('reason') else ''}" for e in fails)
    if not why and r.get("notes"):
        why = "; ".join(r["notes"])
    u = r.get("usage") or {}
    if u.get("cost_usd"):
        cost += u["cost_usd"]
    if r["passed"]:
        passed += 1
    else:
        failed += 1
    rows.append(f"| {r['scenario']} | {r['mode']} | {r['cli']} | {'pass' if r['passed'] else '**FAIL**'} {ok}/{len(ex)} | {why.replace('|', '/')} | {d} |")
md = [f"# Neko QA, commit `{commit}`", "", f"{passed} passed, {failed} failed; {checks_ok} of {checks_all} expectations held."]
if cost:
    md.append(f"Real runs reported ${cost:.4f} in total (as Claude Code reports it).")
md += ["", "| Scenario | Mode | CLI | Result | Failures | Folder |", "| --- | --- | --- | --- | --- | --- |"] + rows + [""]
open(sys.argv[2], "w").write("\n".join(md))
print("\n".join(md))
sys.exit(1 if failed else 0)
PY
code=$?

if (( real )); then
  # The verdict for this commit, kept where scripts/qa/real-gate.sh reads it. A tree with changes not committed is not this commit:
  # its verdict is kept but marked dirty, and the gate does not count it.
  verdicts="${NEKO_QA_VERDICTS:-$HOME/Library/Application Support/neko-qa/verdicts}"
  sha="$(git -C "$root" rev-parse HEAD)"
  dirty=0
  [[ -n "$(git -C "$root" status --porcelain 2>/dev/null)" ]] && dirty=1
  vdir="$verdicts/$stamp-${sha:0:7}$( (( dirty )) && echo -dirty)"
  mkdir -p "$vdir" || exit 2
  cp "$summary_dir/summary.md" "$vdir/summary.md"
  python3 - "$list" "$vdir/verdict.json" "$sha" "$dirty" "${#real_list[@]}" "$only" "$drift" <<'PY'
import json, os, sys
runs_file, out, sha, dirty, n, only, drift = sys.argv[1:8]
runs = []
for d in [l.strip() for l in open(runs_file) if l.strip()]:
    try:
        r = json.load(open(os.path.join(d, "result.json")))
    except Exception:
        runs.append({"scenario": os.path.basename(d), "passed": False, "why": "rig error (no result.json)", "folder": d})
        continue
    fails = [f"step {e['step']}: {e['expect']}" for e in r.get("expectations", []) if e["result"] == "fail"]
    runs.append({"scenario": r["scenario"], "passed": r["passed"], "failures": fails, "notes": r.get("notes", []), "cost_usd": (r.get("usage") or {}).get("cost_usd"), "folder": d})
verdict = {
    "commit": sha,
    "dirty": dirty == "1",
    "complete": not only,
    "passed": len(runs) == int(n) and all(r["passed"] for r in runs),
    "model": os.environ.get("NEKO_QA_MODEL") or "haiku",
    "drift": drift or None,
    "runs": runs,
}
json.dump(verdict, open(out, "w"), indent=2)
print(("GREEN" if verdict["passed"] else "RED") + f": real QA for {sha[:7]}" + (" (changes not committed: the gate does not count it)" if verdict["dirty"] else "") + f" -> {out}")
PY
fi
printf 'Summary: %s\n' "$summary_dir/summary.md"
if ! bash "$root/scripts/stray-daemons.sh"; then code=1; fi
exit $code
