#!/bin/bash
# Refuses a publish while real QA is red (docs/knowledge/qa.md, "The real-CLI gate").
#
#   scripts/qa/real-gate.sh [--allow-red]
#
# Reads the verdicts `scripts/qa/all.sh --real` keeps in $NEKO_QA_VERDICTS (default ~/Library/Application Support/neko-qa/verdicts).
# The commit that counts is HEAD, or else the nearest commit before it that has a verdict: a red verdict stays red for every later
# commit until a run is green again. For that commit each scenario's newest result counts (a rerun of the red ones with --only can
# turn it green). Verdicts made with changes not committed are not counted.
#
# Exit 0: green, or no verdict yet (said, as a warning). Exit 1: red ("real QA is red for <sha>"), unless --allow-red, which says
# so and goes on. Called first by scripts/install.sh and scripts/show.sh.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
allow=0
for a in "$@"; do
  case "$a" in
    --allow-red) allow=1 ;;
    --help|-h) sed -n '2,13p' "$0"; exit 0 ;;
    *) printf 'Unknown argument: %s\n' "$a" >&2; exit 2 ;;
  esac
done
verdicts="${NEKO_QA_VERDICTS:-$HOME/Library/Application Support/neko-qa/verdicts}"
commits="$(git -C "$root" rev-list --max-count=1000 HEAD 2>/dev/null)" || { printf 'real-gate: not a git checkout\n' >&2; exit 2; }
python3 - "$verdicts" "$allow" <<PY
import json, os, sys
folder, allow = sys.argv[1], sys.argv[2] == "1"
commits = """$commits""".split()
found = {}
if os.path.isdir(folder):
    for name in sorted(os.listdir(folder)):
        path = os.path.join(folder, name, "verdict.json")
        try:
            v = json.load(open(path))
        except Exception:
            continue
        if v.get("dirty"):
            continue
        found.setdefault(v.get("commit", ""), []).append((name, v))
head = commits[0] if commits else ""
# Each scenario's result from the nearest commit that ran it, walking back from HEAD until a complete run: a scenario a rerun left
# out keeps the result it had.
decided, complete_at = {}, None
for at, sha in enumerate(commits):
    if sha not in found:
        continue
    here = {}
    for name, v in found[sha]:
        for r in v.get("runs", []):
            here[r["scenario"]] = (r["passed"], sha, at, r)
    for s, x in here.items():
        decided.setdefault(s, x)
    if any(v.get("complete") for _, v in found[sha]):
        complete_at = at
        break
if decided:
    red = sorted(s for s, x in decided.items() if not x[0])
    def where(at):
        return "HEAD" if at == 0 else f"{at} commit(s) before HEAD"
    if red:
        sha, at = decided[red[0]][1], decided[red[0]][2]
        print(f"real QA is red for {sha[:7]} ({where(at)}): " + ", ".join(red))
        for s in red:
            for f in decided[s][3].get("failures", [])[:3]:
                print(f"  {s} ({decided[s][1][:7]}): {f}")
        print(f"  Verdicts: {folder}. Fix them and run scripts/qa/all.sh --real --only " + ",".join(red) + ", or pass --allow-red and say why.")
        if allow:
            print("--allow-red: going on although real QA is red.")
            sys.exit(0)
        sys.exit(1)
    print("real QA is green: " + ", ".join(f"{s} ({x[1][:7]})" for s, x in sorted(decided.items())))
    if complete_at is None:
        print("  (no complete run on this branch yet: only the scenarios above have a verdict)")
    sys.exit(0)
print(f"WARNING: no real QA verdict for {head[:7]} or any commit before it ({folder}). scripts/qa/all.sh --real makes one (it spends money: ask first).")
sys.exit(0)
PY
