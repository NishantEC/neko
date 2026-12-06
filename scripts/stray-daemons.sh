#!/bin/bash
# Reports test daemons nobody owns any more (docs/knowledge/run-guard.md, "Test daemons"): neko-daemon processes whose --data-dir is
# under /var/folders or /tmp and whose parent is gone (their PPID is 1). It only reports; it never stops anything.
# Exit code: 0 none, 1 some (the line names their PIDs).
set -uo pipefail
found=()
while read -r pid ppid cmd; do
  [[ "$ppid" == 1 ]] || continue
  [[ "${cmd%% *}" == */neko-daemon && "$cmd" == *" --data-dir "* ]] || continue
  [[ "$cmd" == /Applications/* || "$cmd" == "$HOME"/Applications/* ]] && continue
  dir="${cmd#*--data-dir }"; dir="${dir%% --*}"
  case "$dir" in
    /var/folders/*|/private/var/folders/*|/tmp/*|/private/tmp/*) found+=("$pid") ;;
  esac
done < <(ps -axo pid=,ppid=,command=)
if (( ${#found[@]} )); then
  printf '%d test daemon%s left running (PIDs: %s). Not stopped; stop each by PID once you are sure it is a test'"'"'s.\n' "${#found[@]}" "$( (( ${#found[@]} == 1 )) && echo " was" || echo "s were" )" "${found[*]}" >&2
  exit 1
fi
exit 0
