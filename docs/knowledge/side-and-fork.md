# Side questions, forks and comments (2026-12-06; protocol 51, store 35)

Three ways to use a conversation without derailing it. Behaviour taken from what other tools offer (a quick question that stays out of the
thread, a new thread from any point, a comment on selected words); Neko's own words and code.

## What Claude Code really supports (proven)

- `claude --help` (2.1.333): `--fork-session  When resuming, create a new session ID instead of reusing the original (use with --resume or
  --continue)`. So `--resume <session> --fork-session` starts a new conversation that begins as the old one was; the old session is never
  written. The fake CLI does the same (`fake-fork-…` in its init) and says so in its answer. `neko_core::claude::fork_session` adds the flag
  only where `--resume ID` is, and its unit test pins that.
- **Resuming at a point** is not used. The binary has a hidden `--resume-session-at <message id>` (and `--resume-drops-turn`); it is not in
  `--help` or the documented types, and Neko does not record the message ids it would need. So a fork carries the **whole** conversation.
  From the newest run that is exact. From an earlier run Neko says so, in the thread's line ("Carries the whole conversation: it goes on past
  that run. The files are as that run left them.") and to the agent (`<neko-fork-note>` before the first words). Nothing pretends to cut.
- A run that resumes a session does not always report a session of its own (a resumed run's `session` can stay empty), so a fork takes the
  newest session at or before the chosen run.

## Side question (⌥⌘S, `/side`, Side question on a selection)

A card over the composer, a named region ("Side question"). `Request::AskSide { task, side, question }` replies `ok` and streams
`Change::SideAnswer` (the whole answer so far, a state) to the screens watching the thread. `crates/neko-daemon/src/side.rs`.

- **Isolation.** It runs `--resume <the thread's newest session> --fork-session`. The answer is kept nowhere: not in the transcript, not in
  `runs`, not in the thread's session. Tests compare the thread's parts, runs, sessions and status before and after.
- **Read only, four layers.** Claude Code's plan mode (`--permission-mode plan`, never the thread's own mode, so never broader); `--disallowedTools`
  Edit, Write, MultiEdit, NotebookEdit, Bash, BashOutput, KillShell, Task, Agent (what the person's own settings allow cannot reach them);
  no MCP server at all (strict, empty); and anything the CLI still asks about is answered by the daemon: a read is allowed, everything else is
  denied. A test sends a side question that tries to edit and checks the files are as they were.
- **Concurrency and heat.** A side question counts as a run: `side::running` (threads' runs plus side questions) is what the limit
  (`NEKO_MAX_RUNS`), the Mac-awake assertion and the kittens' scheduler count; heat `WAIT` refuses it. It never waits for the thread's own run: it
  reads, so it runs beside one that writes. One at a time for a thread (a new question ends the one still being answered).
- **Panel.** Ask, Stop while it thinks, "Add to thread" (the question and answer go into the composer as a quote, not sent, and the panel
  closes), the ✕ and Escape. Closing a panel that holds an answer asks once, in one line ("Discard this answer?", Keep or Discard); one without
  an answer closes at once. Closing stops the run (`close_side`); the daemon quitting kills it.
- **Usage.** What it used, as Claude Code reported it, is kept (`side_usage`) and counts in Usage's totals, shown "Of which side questions" under the thread (like kittens). A kitten is not asked (ask its thread).

## Fork from here (⌥⌘F, Fork on a message, Fork from here on a selection)

`Request::ForkThread { task, run, summary }` (`crates/neko-daemon/src/fork.rs`), from a run that has finished.

- **Its files** are its own copy: a worktree on a branch of its own started from that run's **end checkpoint** (`undo.md`), so the code is
  what the conversation had then (a test makes a later change in the source and forks from the earlier run: the copy does not have it). The fork's changes, Review and Land count from that checkpoint (the fork point): `land.rs` counts `fork point..branch`, so a fork with no new edits shows "No changes" and no Land row, and one that commits a file shows that file alone. Landing a fork still merges its branch, which sits on the snapshot commit, so it brings the source's work at that run too.
- **Fork** continues a fork of the conversation: nothing runs until the person writes; its first run is `--resume <source session>
  --fork-session`, the next ones resume the fork's own session.
- **Fork with a summary** starts a fresh session whose first message is a summary Neko writes with no model (`neko_core::forks::summary`:
  the title, the person's asks with the newest kept when there are many, the files changed, the last answer), then the person's words.
- **The lines.** The new thread says "Forked from <thread> · <time>" and the source says "Forked into <thread>" (`PartBody::Forked`), each with
  Open. Titles are the other thread's as they are now.
- **Refused in words:** a kitten ("fork its thread"), a thread of a cat, a thread that works in the project's own folder or has no folder
  (General): they have no checkpoint in a repository to copy from. A run still working, a run with no snapshot (the undo size guard).
- Store 35 holds a `forks` row (the source, the run, the session, the context put before the first words) until the thread is removed.

## Comment on selected text (⌥⌘C)

The conversation is one selection group (`on_selection_change`): words selected in any message show a small bar over the composer with
Comment, Side question and Fork from here; a press leaves the selection as it is. Comment puts the selection in the composer as a quote
(`> …`) with the caret after it. Side question opens the panel about those words; Fork from here forks at the run the words are in (a text's
key is `part-N-…`, N names its part). The bar is a toolbar; its three actions have keys in the table, so the keyboard reaches all of them.

## Keys

Capy's ⇧⌘S and ⇧⌘M are Neko's Put away and Choose the model, so these are ⌥⌘S (Side question…), ⌥⌘F (Fork from Here…) and ⌥⌘C (Comment on
Selection); all in the Thread menu and in Settings ▸ Shortcuts. Escape closes the fork menu, then the panel (a Keep/Discard line first).

## Editing a message uses the same fork (protocol 55)

`edit_message` (`composer.md`, "Editing a message you sent") starts its new run as `--resume <session before the edited run> --fork-session`, from the
run before the edited message: the whole conversation up to the run before it, exactly what the agent saw before that message, so nothing needs cutting.
When the edited message was the thread's first, there is nothing before it and the new run starts a fresh session (no `--resume`). Sessions of runs an edit
replaced are skipped by every later reader of "the thread's newest session" (a follow-up, a side question, Fork from here: `edits::newest_session`).

## Checked

`crates/neko-daemon/tests/side_fork.rs` (the arguments, isolation, read only, concurrency and heat, close, fork full and summary, the copy's
checkpoint, the links, refusals, kittens), `apps/neko/tests/side_fork.rs` (the bar, Comment, the panel, Add to thread, closing, the menu, the lines,
keys), `neko-core` (`forks`, `fork_session`), the protocol shapes, and the QA scenario `side-and-fork` (headless and `--window`; the overlays'
checks are headless only, the real accessibility tree being stale, `voiceover.md`). The rig cannot drag a selection, so Comment is checked in the app's tests.
