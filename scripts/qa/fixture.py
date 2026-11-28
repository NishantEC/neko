#!/usr/bin/env python3
"""Makes a replay fixture from a real run's stream (docs/knowledge/qa.md, "Replay fixtures").

    scripts/qa/fixture.py STREAM.jsonl NAME

STREAM is one of the files `scripts/qa/all.sh --real` keeps in a run's folder (streams/). It is cleaned and written to
tests/fixtures/real/NAME.jsonl: this Mac's home, user name and temporary folders become placeholders, e-mail addresses become
asha@example.com, and the init line's lists of the person's own commands, agents, skills, plugins and MCP servers are emptied (Neko's
own `neko` server stays). Lines that are not JSON are dropped. Then write its golden file and read it:

    NEKO_BLESS=1 cargo test -p neko-core --test replay

The privacy check still runs before the commit; read the fixture before committing it.
"""
import getpass
import json
import os
import re
import sys

if len(sys.argv) != 3 or not re.fullmatch(r"[a-z0-9-]+", sys.argv[2]):
    sys.stderr.write(__doc__)
    sys.exit(2)
source, name = sys.argv[1], sys.argv[2]
root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
home = os.path.expanduser("~")
user = getpass.getuser()
swaps = [
    (re.compile(r"/private/tmp/neko-qa-work\.[A-Za-z0-9]+"), "/tmp/neko-qa-work"),
    (re.compile(r"/tmp/neko-qa-work\.[A-Za-z0-9]+"), "/tmp/neko-qa-work"),
    (re.compile(r"/(private/)?var/folders/[^\"'\s]+"), "/tmp/example"),
    (re.compile(re.escape(home)), "/Users/example"),
    (re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}"), "asha@example.com"),
]
# Claude Code turns a folder into a project name by replacing every / and . with -: those spellings too.
dashed = home.replace("/", "-").replace(".", "-")
swaps.append((re.compile(re.escape(dashed)), "-Users-example"))
if user and len(user) > 2:
    swaps.append((re.compile(r"\b" + re.escape(user) + r"\b"), "example"))


def clean(v):
    if isinstance(v, str):
        for pat, to in swaps:
            v = pat.sub(to, v)
        return v
    if isinstance(v, list):
        return [clean(x) for x in v]
    if isinstance(v, dict):
        return {k: clean(x) for k, x in v.items()}
    return v


out = []
for line in open(source, encoding="utf-8"):
    line = line.strip()
    if not line:
        continue
    try:
        v = json.loads(line)
    except ValueError:
        continue
    if v.get("type") == "system" and v.get("subtype") == "init":
        for k in ("slash_commands", "agents", "skills", "plugins"):
            if k in v:
                v[k] = []
        if "mcp_servers" in v:
            v["mcp_servers"] = [s for s in v["mcp_servers"] if isinstance(s, dict) and s.get("name") == "neko"]
        if isinstance(v.get("tools"), list):
            v["tools"] = [t for t in v["tools"] if not (isinstance(t, str) and t.startswith("mcp__") and not t.startswith("mcp__neko__"))]
    out.append(json.dumps(clean(v), ensure_ascii=False, separators=(",", ":")))

dest = os.path.join(root, "tests", "fixtures", "real", name + ".jsonl")
os.makedirs(os.path.dirname(dest), exist_ok=True)
with open(dest, "w", encoding="utf-8") as f:
    f.write("\n".join(out) + "\n")
print(f"{dest}: {len(out)} lines. Next: NEKO_BLESS=1 cargo test -p neko-core --test replay, then read both files.")
