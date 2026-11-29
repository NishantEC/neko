"""Lists the tests that failed in a `cargo test` log, one per line as "<cargo args to rerun>\t<test name>" (scripts/check.sh)."""
import re
import sys

pending, out, block = [], [], False
for line in open(sys.argv[1], errors="replace"):
    line = line.rstrip("\n")
    if line.strip() == "failures:":
        block = True
        continue
    if block:
        m = re.match(r"^    (\S+)$", line)
        if m:
            pending.append(m.group(1))
            continue
        if line.strip() and not line.startswith("---- "):
            block = False
    m = re.search(r"to rerun pass `([^`]+)`", line)
    if m:
        out += [m.group(1) + "\t" + t for t in dict.fromkeys(pending)]
        pending = []
print("\n".join(out))
