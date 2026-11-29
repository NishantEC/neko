# The plugin manifest, format 2

A plugin is a folder with `neko-plugin.json`. This page lists every field. The same text is read by Neko and by anything that
builds a plugin for it; the example is the whole of a small working plugin's manifest. Names and data are placeholders.

```json
{
  "neko_plugin": 2,
  "name": "acme-mail",
  "version": "0.3.0",
  "description": "Read mail and draft replies.",
  "limitations": "Cannot send. Drafts only. Reads the folders you choose.",
  "api": "^1",
  "tier": "mcp",
  "contributes": {
    "mcp": { "command": "node", "args": ["${plugin.dir}/server.js"], "env": { "MAIL_PASS": "${settings.pass}" } },
    "settings": [ { "key": "pass", "kind": "secret", "label": "App password", "required": true } ]
  },
  "grants": {
    "net": ["imap.example.com"],
    "exec": ["node"],
    "secrets": ["pass"],
    "effects": { "read": "on", "draft": "on", "send": "outbox" }
  },
  "budget": { "usd_per_month": 0, "calls_per_day": 500 },
  "files": ["server.js"],
  "tests": "tests/"
}
```

An unknown key anywhere is an error. The file is at most 64 KB.

| Field | Required | Meaning |
| --- | --- | --- |
| `neko_plugin` | yes | `2`. (`1` is the older layout, `kind` and `mcp` at the top; it reads, says nothing about grants, and cannot list files.) |
| `name` | yes | 1 to 40 of `A-Z a-z 0-9 - _`, no `__`. It is the server's name in Claude Code: tools are `mcp__<name>__<tool>`. |
| `version` | no | One short line. Default `0`. |
| `description` | no | One line, at most 200 characters. |
| `limitations` | no | One line, at most 300 characters, shown on the approval card as the plugin's own words: what it cannot do. |
| `api` | no | `^1`, the only plugin API. |
| `tier` | yes | `mcp`. (`data`, `script` and `bundled` are named and refused for now.) `bundled` is never accepted from a folder. |
| `contributes.mcp` | yes for `mcp` | `command`, `args`, `env` for a program, or `url`, `headers`, `transport` (`http` or `sse`) for a web server; not both. `${settings.<key>}` and `${plugin.dir}` are filled in when a run starts. |
| `contributes.settings` | no | Up to 20 fields: `key`, `kind` (`text`, `secret`, `yes_no`, `choice`, `folder`), `label`, `help`, `default`, `choices`, `required`. A secret goes to the Keychain. |
| `contributes.commands`, `views`, `rounds`, `triggers`, `channels`, `runtimes`, `tools` | no | In the closed list of contribution points; not built yet, refused with words. |
| `grants` | no | What the plugin says it may touch (below). Unsaid is nothing. |
| `budget` | no | What it asks to spend: `usd_per_month` (whole dollars, 0 says free) and `calls_per_day`. |
| `files` | no | Paths inside the folder that the plugin ships. Their content is part of the digest. |
| `tests` | no | A folder of the plugin's own tests, for the check. |

## Grants

| Key | Values |
| --- | --- |
| `net` | Host names it reaches, or `"*"` for any address (the card says so loudly). |
| `fs` | Folders: a full path, `~/…`, `${plugin.dir}/…`, or `"*"`. No `..`. |
| `exec` | Program file names it starts, such as `node`. |
| `secrets` | Keys of its secret settings, exactly those it declares. |
| `notify`, `needs_you`, `thread_say`, `runs_start` | `true`: may show a Mac notification, add to Needs you, write into a thread, start runs itself. |
| `send_tools` | Under `grants`: the tools that send, post, message or pay, by name (letters, digits, `_`, `-`; at most 50). Each is a draft card in the Outbox. Left out, every tool of the plugin is held. Only with `effects.send: outbox`. |
| `effects` | `read`, `write`, `draft`, `spend`, `delete`: `on`, `ask` or `off`. `send`: `outbox` or `off`. There is no `on` for `send`. |

The grants must agree with the rest of the manifest, so the card cannot say less than it does:

- a `command`'s program is listed in `exec`;
- a `url`'s host is listed in `net`;
- `secrets` is the set of declared `secret` settings, no more, no fewer;
- spend is on or ask exactly when `usd_per_month` is above 0;
- every `${plugin.dir}/<path>` the command runs is listed in `files`.

## Files and the digest

The person approves the digest of the manifest and of every listed file's path and SHA-256. If one file changes, the plugin is
`changed`, stops, and asks again. List every file the plugin runs or reads: a file not listed can change unseen. Paths are relative,
`/` separated, with no `..`, at most 200, each at most 8 MB, and a link that leads out of the folder is refused.

## Honest limits today

An `mcp` plugin runs as the person, started by Claude Code. Neko cannot hold it to its grants yet; the approval card says so.
The grants are what it declares and the person approves.
