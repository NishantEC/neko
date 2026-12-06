# Import from Claude Code (2026-12-06; protocol 49, no store change)

The person can bring past Claude Code sessions into Neko as threads, **only when they press Import**, choosing which sessions and for
which project. `crates/neko-core/src/import.rs` (reading), `bring.rs` (making a thread), `crates/neko-daemon/src/import.rs` (the two
requests), `apps/neko/src/import.rs` and `import_view.rs` (the sheet and the offer).

## What is read, and when

- **Never in the background.** No scan at start, no timer, no watch on Claude Code's folder. Nothing is read until the person opens
  the sheet (File ▸ Import from Claude Code…, ⌘K "Import from Claude Code", or the offer's button). The daemon has no code path that
  reads a session except the two requests below. `crates/neko-daemon/tests/import.rs` runs the daemon for a while with fixtures in
  place and checks no file was touched, and runs it under a sandbox that kills it on any read of another project's sessions.
- **One project's folder.** Claude Code keeps sessions as `<config>/projects/<folder>/<session id>.jsonl`, where `<folder>` is the
  working folder with every character that is not a letter or a digit turned into `-`. `<config>` is `CLAUDE_CONFIG_DIR`, else
  `~/.claude`. Neko **names** the one folder that matches the project's path (and, when git lists them, the project's worktrees that
  are Neko's own copies under its data folder). It never lists `projects/`, never reads another project's folder, never looks in `$HOME`.
- **A folder the person picks.** "Show sessions from another folder…" opens the Mac's folder panel; the person's choice is the one
  folder read instead. Neko does not suggest folders.
- Files are only read, one line at a time (a big session is never held as one string), never moved, changed or locked. Nothing is
  sent anywhere: Neko has no server, and an import makes no network call.

### Why it is so narrow

Another agent app scans `$HOME` to depth six for repositories, reads Claude Code's own history file for the names of the projects the
person has worked on, and sends those names to its server. That is what a person did not ask for. Neko asks for a project, opens that
project's one folder, and says so in the sheet ("Neko reads this project's Claude Code sessions only now, only from its folder, and
never changes them. Nothing leaves your Mac.").

## The format (checked against Claude Code 2.1 and its SDK's `getSessionMessages`)

One JSON record a line. Each has `type`, `timestamp` (ISO 8601), `uuid`, `parentUuid`, `sessionId`, `cwd`, `gitBranch`, `isSidechain`.

- `user`: `message.content` is a string (the person's words) or blocks. A block `tool_result` (`tool_use_id`, `content`, `is_error`)
  answers a tool call; it is not a message of the person's. `isMeta` and `isCompactSummary` lines are Claude Code's own and are skipped.
  Slash-command wrappers (`<command-…>`, `<local-command-…>`), "Caveat: …" and "[Request interrupted…" are not the person's words.
- `assistant`: `message.id`, `message.model`, `message.usage`, and `message.content` blocks (`text`, `thinking`, `tool_use`). A model
  message is written **once per block**, each line with the whole message's usage: usage is counted once per `message.id`.
- `summary`, `system`, `file-history-snapshot` and anything else with a `type`: bookkeeping, skipped, not counted as unreadable.
- `isSidechain: true` lines are a kitten's own (Claude Code's subagent) and are not brought in. A `uuid` seen twice (a resumed
  session repeats the earlier lines) is read once.
- A line that is not JSON, not an object, or has no `type` is **unreadable**: counted, skipped. "3 lines could not be read" is said in
  the sheet's list, in the toast after the import and in the result. A line that is not UTF-8 costs only that line.

## The sheet

A dialog: **Into project** (the projects added to Neko that have a folder; the one in view to begin with), "Reading <folder>" with
"Show sessions from another folder…", then the sessions newest first. A row: a tick, the first message in one line, and its date,
turns and branch. **The last seven days are ticked** (by the session's last line); older ones are not. Select all and None act on
the sessions that can still come in. A session that is in Neko already says "Already imported" and cannot be ticked. With no project
added the sheet says to add one first. Import N sessions is the one primary button.

The daemon's list is `list_claude_sessions { workspace, folder? }` → `claude_sessions`. The listing reads each file in the folder
once (no steps kept), so a long list stays quick; a file with no message of the person's is not offered.

## What an import makes

`import_claude_sessions { workspace, sessions: [{ folder, session }] }` → `claude_imported` (one line for each pick). Each session
becomes a thread in the project, in one transaction (a failure leaves nothing half made):

- The first message is the thread's own words (as in any thread); each later message is the person's words. The thread sits where
  it happened: created at the session's first line, last activity at its last. It is **read**, `done`, and not news.
- One **run** for each message, `done`, with the agent's words, its **steps** (a tool call, its short input and output, its exit
  code, `failed` when the tool could not run, `denied` when the person had refused it) as Neko's own runs write them, and **usage**
  as the records kept it (tokens in, out, cached; no cost, none is made up; "Claude Code (imported)").
- A quiet notice at the top: **"Imported from Claude Code · session of 3 Dec"** (the day the session began, with the year when it is not this year). The day it was brought in is the line's tooltip and accessible description ("Brought into Neko on 6 Dec 2026").
- **No checkpoints.** Each run's undo says "Undo is not available for this run: it was run in Claude Code, before Neko kept
  checkpoints." There is no Undo, Redo or Review for imported runs.
- Words are in search like any thread's (the store's triggers index the parts).
- Thinking is not stored (Neko stores none); a tool call with no recorded result shows as cut off.

### Continuing it

Each run carries the session id. A message sent in the thread starts the agent with **`--resume <session-id>`**, in the project's
own folder (the thread works in the folder itself, `in_folder`, not in a new own copy: the session's working folder was that folder,
and Claude Code finds a session by the folder it is run in). For a session taken from a folder the person picked, the thread works in
that folder for the same reason. If Claude Code cannot find the session any more, the usual "Started a new Claude Code session"
path runs, told what was said before (`runtimes.md`, "A lost session").

### Never twice

The session id is kept (`settings` row `imported:<id>` pointing at the thread); a session a run of Neko's own used (any `runs.session`)
counts too. Asking again answers with the existing thread and "Already imported"; the sheet shows those rows greyed. Remove the thread
and the session can be imported again.

## The offer

One quiet line, "Bring in your Claude Code sessions for this project" (or without "for this project" when no project is chosen), with
Choose sessions… and Dismiss: on the new-thread screen when the project the next thread goes to has no threads (or Neko has none at
all), and on a project's page with no threads. **Dismiss is for good** (an app preference, `import-offer-dismissed`); opening the
sheet does not dismiss it.

## Limits and what is not here

- Claude Code's own session files only; Codex sessions are not read.
- The listing reads a folder's files as they are; a session Claude Code is writing right now is read as far as it has got.
- A session with branches (a rewound conversation) is read in file order, minus repeated lines, not as a tree.
- Every part, run and the thread itself keep the session's own times; the thread sorts by its last real activity, never by the import moment. A thread brought in is read, so it is not news.

## Tests

`crates/neko-core/tests/import.rs`: each kind of line, malformed lines, usage counted once, tool states, the thread made, no Undo,
search, known sessions. `crates/neko-daemon/tests/import.rs`: nothing read until asked, only the chosen folder (under a sandbox),
idempotence, the first follow-up's `--resume`, bad lines counted, a six-thousand-line session (listed in about 0.1 s, imported in
about 0.3 s in a debug build), the files unchanged. `apps/neko/tests/import.rs`: the sheet's ticks, the offer and its dismissal, the
mark and run cards, the menu item and the ⌘K action. The QA scenario `import-claude-sessions` (headless and in a window) writes two
placeholder sessions into the run's own HOME and walks the journey with the fake CLI, which records `--resume`.
