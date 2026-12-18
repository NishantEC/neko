# Gemini: the third runtime (2026-12-17, store 41, protocol 59)

Google's Gemini CLI runs beside Claude Code and Codex, through the same `Runtime` contract ([runtimes](runtimes.md)). A thread's runtime
is its account's runtime; Gemini's built-in account is `gemini-default`, and the Provider chip offers "Gemini, from Google".

## The interface: `gemini --acp`

Gemini's non-interactive modes give no stream with approvals, so Neko speaks the Agent Client Protocol (ACP, JSON-RPC over stdio) that
the CLI serves with `--acp` (older versions: `--experimental-acp`; Neko asks `--help` once and uses the one it lists). The run is:
`initialize`, then `session/new` (or `session/load` to resume), then `session/prompt`. `session/load` replays the old conversation as
`session/update`; Neko sends `session/set_mode` after it and drops every update until that answer comes back, so a resumed thread never
draws its past twice. `crates/neko-core/src/gemini/stream.rs` is the mapper, `mod.rs` the runtime.

## What is mapped

| Gemini says | Neko shows |
| --- | --- |
| `agent_message_chunk` (the `[MODE_UPDATE]` lines dropped) | the agent's text |
| `agent_thought_chunk` | thinking |
| `tool_call`, `tool_call_update` | a step, finished by its status |
| `session/request_permission` | a permission card; Allow sends `proceed_once`, Deny sends `cancel` |
| the `session/prompt` result `usage` | tokens in (cached included), out, cached and thought; never a cost |
| `usage_update` | the context used and the window |
| a quota or rate error | the out-of-limit card; the reset time is read from the error's words when it has one |
| Stop | the `session/cancel` notification, pending asks answered as cancelled, the run guard after the grace period |

## Modes: never broader than chosen

Follow sends no flag (Gemini's own settings decide). Ask is `--approval-mode default`. Full is `--approval-mode yolo`. A read-only run
(`/plan`, a read-only kitten) is `default`, and Neko refuses every edit, delete, move and execute request itself. Only "allow once" is
ever sent; Neko never answers "always".

## No steer

Gemini cannot take words in the middle of a turn. `takes_words()` is false, so the composer says "Queue for Gemini" and the words wait
for the next run (the keys line explains it). Standing instructions (house rules, a cat's rules) go as a `<neko-instructions>` block at
the start of a fresh session only.

## Accounts and `GEMINI_CLI_HOME`

An account's folder is a home for the CLI: runs get `GEMINI_CLI_HOME` (the CLI keeps its state in `.gemini` below it) and
`GEMINI_FORCE_FILE_STORAGE=true`, so a login lives in a file in that folder and never in the shared keychain item. The folder proposed
is `~/.gemini-<name>`; `~/.gemini` is refused (it is the default account's). Sign-in runs `gemini` in Neko's own terminal, with the
account's environment. `NO_BROWSER=true` is set on runs, so a run never opens a browser.

Detection has no status command to ask, so it reads evidence and spends nothing: key names in the environment (`GEMINI_API_KEY`,
`GOOGLE_API_KEY`, Vertex), `oauth_creds.json` or `gemini-credentials.json` in the account's `.gemini`, a `.env` that names a key (the
name only, never the value) and, for the default account, whether the keychain item `gemini-cli-oauth` exists (attributes only). No
evidence is "signed out", never "unknown", so a run never waits on a browser. A test with an overridden binary reads only its own HOME.

## Models

The CLI's own aliases, listed in the code because no free catalogue exists: `pro`, `flash`, `flash-lite`. No effort slider in the Model menu.

## Moving a thread between runtimes

The same path as Codex: the account implies the runtime, a different runtime starts a session of its own from the no-model summary,
with one quiet line "Continued on Gemini" and the model cleared. Claude to Gemini, Gemini to Codex and back all work this way. The
Usage line reads the newest run's own model and context, never an older runtime's (a run that reported none shows none).

## Kittens

`start_subagent` takes `runtime: "gemini"`: the kitten runs on Gemini's default account. Neko's own MCP server is handed to a Gemini run
(through ACP's `mcpServers`), so a Gemini thread can make kittens.

## What works on Gemini and what does not

Works: text, thinking and tool steps, permission cards, Stop, queued messages, resume, tokens, the out-of-limit card, the Model chip,
accounts, a switch either way, kittens, Neko's kitten tools, the transcript, Undo and checkpoints, forks and side questions.

Does not work, and says so in the thread where it matters: **steering** (words queue); **cost** (never reported); **limit bars** (no
snapshot); the effort slider; **plugins** (only Neko's own MCP server is handed over, with a Warning notice for the rest, so nothing can
send, post or pay from Gemini); image attachments; "always allow"; `ask_user` is only a plain Allow or Reject card; ACP's plan mode.

## Unsure, because only the real CLI could prove it

Nothing here ran the real `gemini` with a prompt (it costs money). Built from the protocol and checked against `neko-fake-gemini` only:

- the exact ACP shapes and the permission option ids (`proceed_once`, `cancel`, `proceed_always`);
- whether the barrier drops all of `session/load`'s replay;
- whether the process exits at stdin EOF (Neko ends it by pid anyway);
- the exact quota error text and code;
- whether MCP tools are usable in `default` mode;
- what an expired login does mid-run (a browser or stdin wait);
- `--acp` against `--experimental-acp` on other versions;
- whether `GEMINI_CLI_HOME` plus file storage isolates two real logins;
- the keychain existence probe;
- whether the model follows the `<neko-instructions>` block.

## Tests

`neko-fake-gemini` (`crates/neko-core/src/bin/`) speaks ACP over stdio through `NEKO_GEMINI_BIN`, with scripted replies (`[fake:plain]`,
`permission`, `edit`, `slow`, `work`, `limit`, `usage`, `signin`, `crash`, `stall`), a recorded environment (`NEKO_FAKE_RECORD`) and
`NEKO_FAKE_SCRIPT=no-session`. It replays an old conversation on `session/load`, as the real one does. A debug daemon with a fake Claude
and no `NEKO_GEMINI_BIN` looks for Gemini at a path that does not exist. The contract suite runs against it (`contract.rs`), the daemon
tests are `crates/neko-daemon/tests/gemini.rs` (modes, a denial, the switches with their notices, the limit card, signed out, a kitten,
an account and its sign-in, queued words), the app's are in `apps/neko/tests/composer.rs`, and the QA scenario is `gemini-switch`.
