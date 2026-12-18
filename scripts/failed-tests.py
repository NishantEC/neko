"""Reads a test step's log for scripts/check.sh.

  failed-tests.py LOG             the tests that failed in a `cargo test` log, one per line as "<cargo args to rerun>\\t<test name>"
  failed-tests.py --nextest LOG   the same for a `cargo nextest run` log, as "<binary id>\\t<test name>" (neko-daemon::sends, test)
  failed-tests.py --slowest LOG…  the ten slowest tests of nextest logs, as "12.3s crate::binary test_name", slowest first
"""
import re
import sys


def cargo_test(path):
    pending, out, block = [], [], False
    for line in open(path, errors="replace"):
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
    return out


# nextest's status lines: "        FAIL [   0.123s] (12/1056) neko-daemon::sends some_test" (also TIMEOUT and the signals; a
# test that fails is named again in the summary at the end, so the names are de-duplicated).
LINE = re.compile(r"^\s*([A-Z][A-Z-]*)(?: \d+/\d+)?\s+\[\s*([0-9.]+)s\]\s+\(\s*[^)]*\)\s+(\S+)\s+(\S+)\s*$")
BAD = re.compile(r"^(FAIL|TIMEOUT|ABORT|SIG[A-Z0-9]+|EXECFAIL|LEAK-FAIL)$")


def nextest(path):
    seen = {}
    for line in open(path, errors="replace"):
        m = LINE.match(line)
        if m and BAD.match(m.group(1)):
            seen[(m.group(3), m.group(4))] = None
    return [f"{b}\t{t}" for b, t in seen]


def slowest(paths):
    best = {}
    for path in paths:
        try:
            lines = open(path, errors="replace")
        except OSError:
            continue
        for line in lines:
            m = LINE.match(line)
            if m and m.group(1) == "PASS":
                key = (m.group(3), m.group(4))
                best[key] = max(best.get(key, 0.0), float(m.group(2)))
    top = sorted(best.items(), key=lambda kv: -kv[1])[:10]
    return [f"{secs:.1f}s {b} {t}" for (b, t), secs in top]


args = sys.argv[1:]
if args[:1] == ["--nextest"]:
    lines = nextest(args[1])
elif args[:1] == ["--slowest"]:
    lines = slowest(args[1:])
else:
    lines = cargo_test(args[0])
print("\n".join(lines))
