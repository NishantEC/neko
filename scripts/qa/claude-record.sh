#!/bin/bash
# Stands in for `claude` in a real QA run (`NEKO_QA_RECORD=1`, set by `scripts/qa/all.sh --real`): runs the real one
# ($NEKO_QA_REAL_CLAUDE) with every argument and the same stdin, as the same process (exec), and keeps a copy of what it writes on
# stdout (its stream-json) in $NEKO_QA_STREAMS/<UTC time>-<pid>.jsonl, for the replay fixtures (docs/knowledge/qa.md, "Replay
# fixtures"). Nothing else changes. The copy holds paths of this Mac and the names of the person's own commands: it stays in the
# run's folder, outside the repository, until scripts/qa/fixture.py cleans it.
set -uo pipefail
real="${NEKO_QA_REAL_CLAUDE:?NEKO_QA_REAL_CLAUDE names the real claude}"
dir="${NEKO_QA_STREAMS:?NEKO_QA_STREAMS names the folder for the streams}"
mkdir -p "$dir" || exec "$real" "$@"
out="$dir/$(date -u +%Y%m%dT%H%M%SZ)-$$.jsonl"
# tee ends when the CLI closes its stdout, which is when it ends.
exec > >(tee -a "$out")
exec "$real" "$@"
