# Codex: the second runtime (2026-12-17, store 40, protocol 58)

Codex (OpenAI's coding CLI) runs behind the same `Runtime` contract as Claude Code (`crates/neko-core/src/codex/`). Neko asks for no key:
it runs the `codex` on the Mac, signed in the way the person signed it in. A thread, a cat's thread or a kitten may use it; a started
thread can move between the two. Nothing was copied from the `openai/codex` repository, so `NOTICE` and `THIRD_PARTY_LICENSES/` are
unchanged: the message shapes were read from the CLI's own generated schema (`codex app-server generate-json-schema`) and written fresh.

## The interface: `codex app-server`

Codex has three ways to be driven. Neko uses **`codex app-server`**, JSON-RPC lines over stdio, because it is the only one with both a
stream and interactive approvals:

- `codex exec --json` streams events but cannot ask: an approval either never comes (a read-only run) or is decided up front. Neko's
  permission cards, "Ask" mode and Stop would all be lost.
- `codex mcp-server` exposes Codex as a tool: one reply per call, no deltas, no steering.
- `app-server` has `thread/start`, `thread/resume`, `turn/start`, `turn/steer`, `turn/interrupt`, streamed `item/*` notifications and
  server requests (`item/commandExecution/requestApproval` and the like) that Neko answers from the person's own press.

One app-server process is one run, as one `claude -p` process is. It is started with the run guard like Claude (`run-guard.md`), so it
cannot outlive its run.

## What is mapped

| Neko | Codex |
|---|---|
| Started, session id | `thread/start` answer's thread id (`thread/resume {threadId}` to resume, `thread/fork` for a fork) |
| text, thinking | `item/agentMessage/delta`, `item/reasoning/textDelta` |
| tool step | `commandExecution`, `fileChange`, `mcpToolCall`, `webSearch` items (started, completed) |
| permission card | the three `requestApproval` server requests, `mcpServer/elicitation/request`; the answer is `accept` or `decline` |
| questions (`ask_person`) | `item/tool/requestUserInput` |
| usage | `thread/tokenUsage/updated`: this run's share is the change in `total` (Codex counts the whole thread) |
| limits | `account/rateLimits/updated`, windows named by their length (up to 6 hours is `five_hour`, 6 days or more `seven_day`) |
| out of limit | `turn/completed` failed with `usageLimitExceeded`: the same card as Claude's, offering other signed-in accounts |
| Finished | `turn/completed` (`completed`, `interrupted`, `failed`) |
| Steer (Return while working) | `turn/steer`; Stop is `turn/interrupt`, then the guard ends the process after the grace |

## Permissions: never broader than chosen

Set in `thread/start` (`codex::policy`). Follow sends nothing, so Codex's own `config.toml` decides, as Claude's own rules do.

| Neko mode | approval policy | sandbox |
|---|---|---|
| Follow | not sent | not sent |
| Ask | `untrusted` | `workspace-write` |
| Full | `on-request` | `danger-full-access` |
| `/plan`, a read-only kitten | as above | `read-only` |

`never` is not used by any mode. The rest of `permissions.md` (kittens never above their thread, protected paths) applies in Neko's own
gate, before Codex sees anything.

## Accounts and `CODEX_HOME`

`accounts.runtime` (store 39) says which CLI an account belongs to. Store 40 adds the built-in `codex-default` account (name "Codex", no
folder: Codex's own `~/.codex`). A thread's runtime is its account's runtime; there is no second setting. A Codex account added with
Add account… (provider Codex) has a folder `~/.codex-<name>` that a run gets as `CODEX_HOME`, and signs in through Neko's terminal with
`CODEX_HOME=<folder> codex login`. Signed in or not is `codex login status` (free). Detection (`find.rs`) runs `--version`,
`login status` and `debug models`: Settings ▸ Agents & models shows found, version and signed in, and the Model menu lists the models
the CLI itself lists (never a hard-coded Codex list). The out-of-limit card offers only accounts of the same runtime.

## Moving a thread between runtimes

The Account chip is the Provider chip once Codex is found: Claude, Codex and any added accounts, each with its runtime named. Choosing
starts nothing and clears the thread's model (a Claude alias means nothing to Codex and the reverse). The next message takes the
account-switch path of `accounts.md`: a session of its own, primed with the no-model summary (`<neko-handoff>`), one quiet line
"Continued on Codex" (or "Continued on Claude", "Continued on Codex (Work)"), the same thread, no new one. The check compares runtime and
account together; a follow-up on the same runtime and account resumes as always. A lost Codex session ("No conversation found") takes the
same path as Claude's: a new session and a notice.

## Kittens

`start_subagent` takes optional `runtime` (`claude` or `codex`) and `model`. A kitten on the other runtime gets that runtime's default
account (`choices.account`), so its runs, session and limits are its own; the thread stays where it is. A runtime that is not installed
or not signed in is refused with a plain message, not started and then failed. Neko's own MCP server (the kitten tools) is handed to
Codex in `thread/start` `config.mcp_servers`, so a Codex thread can make kittens. See `subagents.md`.

## What works on Codex and what does not

Works: text, thinking and tool steps, permission cards, questions, Stop, steering, queued messages, resume, usage in tokens, limit bars
and the limit card, the Model chip and its menu (tabs, rail, effort), accounts, a mid-thread switch either way, kittens (on either runtime), Neko's kitten
tools, the transcript, Undo and checkpoints (they are git, not the CLI), forks and side questions (the thread is read from Neko's own
transcript).

Does not work yet, and says so in the thread (a Warning notice, never silent): **plugins** (their MCP servers, the browser, email and
the Outbox are left out of a Codex run, so nothing can send, post or pay from Codex); Claude's hook-based checks; extra folders
(`add_dirs`); `/plan` as a card (a read-only sandbox and an instruction instead); the Plan workflow's plan approval; a cat's Claude
model alias; **cost** (Codex reports tokens, never dollars, so cost shows as unknown).

## Unsure, because only the real CLI could prove it

Nothing here ran the real `codex` with a prompt (it costs money); only `--version`, `--help`, status commands and the generated schema were
read. Built from the schema and checked against `neko-fake-codex` only:

- the exact shape of `config` in `thread/start` for `mcp_servers` (the schema types it as a free object);
- the `_meta` names in MCP elicitation requests;
- the wording of `login status` for an API-key login;
- whether a `turn/steer` during a tool is folded into the turn or queued by Codex;
- whether the app-server exits on its own at stdin EOF (Neko ends it by pid anyway);
- how often rate limits are sent.

## Tests

`neko-fake-codex` (`crates/neko-core/src/bin/`) speaks the app-server over stdio, run through `NEKO_CODEX_BIN`, with scripted replies
(`[fake:plain]`, `permission`, `edit`, `askq`, `slow`, `work`, `limit`, `usage`, `busy`, `signin`, `crash`, `stall`), a recorded
environment (`NEKO_FAKE_RECORD`: argv, `CODEX_HOME`, every request, every answer) and `NEKO_FAKE_SCRIPT=no-session` for a lost
conversation. A debug daemon with a fake Claude and no `NEKO_CODEX_BIN` looks for Codex at a path that does not exist, so no test ever
reaches the real one. The contract suite runs against it (`contract.rs`), the daemon tests are `crates/neko-daemon/tests/codex.rs` (a
thread on Codex, modes, both switches with the handoff read from the fakes' recorded prompts, a limit, a kitten on Codex under a Claude
thread, detection and sign-in), and the QA scenario is `codex-switch`.
