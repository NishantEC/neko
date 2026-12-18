#!/bin/bash
# Prints the last ten gate runs from ~/Library/Application Support/neko-qa/gate-times.tsv (scripts/check.sh adds a line to it at the
# end of every full run): when, commit, each step's seconds, the total and the result. `-` is a step that did not run.
# docs/knowledge/qa.md, "Gate timings".
set -uo pipefail
file="${NEKO_GATE_TIMES:-$HOME/Library/Application Support/neko-qa/gate-times.tsv}"
if [[ ! -s "$file" ]]; then
  printf 'No gate runs recorded yet (%s). scripts/check.sh writes a line at the end of every full run.\n' "$file"
  exit 0
fi
{ head -n 1 "$file"; tail -n +2 "$file" | tail -n 10; } | column -t -s "$(printf '\t')"
