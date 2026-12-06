# The transcript (S1, 2026-11-26)

What a task said and did, stored so a restart loses nothing. `crates/neko-core/src/records.rs` and `conductor.rs`.

## Rows (store version 2)

- `tasks` gains `folder` (chosen), `workdir`, `branch`, `base_commit`, `repo`, `plain`.
- `runs`: one start of an agent: runtime, model, status (`running`, `done`, `failed`, `stopped`, `interrupted`), start, end,
  the CLI's conversation id, folder, branch, reason, and changes (files, lines added, removed).
- `usage`: one line per run, as the CLI reported it: tokens in, out, cached, the cost if it gave one, the model, how to read the
  cost (`charged`, `api_equivalent`, `unknown`), who reported it, and (store version 3) the context the run's last model call held
  and the model's window when reported.
- `parts`: the transcript in order (`seq` per task). A part is the person's words, the agent's words, thinking, a tool call (its
  state, a short input and output, and a command's exit code when it ran and exited non-zero), a permission request, or a
  notice. The body is JSON in one column.
- A tool call's state: `running`, `done` (also a command that exited non-zero: it ran), `failed` (it could not run, was cut off or
  timed out), `denied` (the person said no, or no one answered).
- Thinking with no words (all Claude Code sends today) stores no part. Whether the agent is thinking reaches watching screens as
  `activity` events, never stored.
- `permissions`: see `permissions.md`.
- `settings`: key and value (the runtime new tasks use, the permission mode).

The task's own words are its first message; a follow-up is a person part. A run that finishes with words ending in a question
mark (nothing pending, no step after them) leaves its task `asked` rather than `done` (`conductor::ends_with_question`). Every change also appends an event row, as in S0.

A run's `undo` (store version 5) says where its checkpoints stand: being taken, not available and why, applied, undone, no
longer redoable, or removed; and what the run itself changed. The run card counts that, not the branch so far. An undone run's
steps stay readable, its "Worked for" line marked "undone". See `undo.md`.

## Writing words

Words reach the screens at once, as `part_delta` events to screens watching the task. They are written to disk at most every 3
seconds and when their part ends. A measured 5-minute fake run is in the S1 report.

## A restart

At start the daemon marks every run still `running` as `interrupted`, its task too, expires its pending requests, closes its open
parts (keeping every word written) and adds a notice: "Neko stopped unexpectedly while this was running. Its last few seconds of
words may be missing." (words reach the disk every few seconds, so a crash can lose the newest). A clean stop (SIGTERM, quitting)
loses nothing: every run's agent ends through its run guard, waiting requests are told no, every streamed word is written, and the
runs are marked interrupted at once with "Neko was quit while this was running. Everything it said is kept." The daemon exits
within a second (`tests/shutdown.rs`). It waits at most a second for each screen's connection to finish what it is doing: a
connection can be held by something that never ends (macOS holds a read of a file in a protected folder, such as Documents, until
the person answers its privacy prompt), and leaving the process ends it. A follow-up resumes the CLI's conversation with `--resume`.

## Cost

Only what the CLI reported, labelled with who reported it. Nothing about money is on screen until the person opens the context
ring in a task's composer: rune-ui's popover shows how full the context is (the newest run's, against the reported window or an
assumed 200K), the task's tokens in, out and cached, the cost when one was reported, and, for a subscription login only, "API-equivalent,
as Claude Code reports it. Not charged on a subscription." The run card and the sidebar show no money.

Two places now show money, both only as Claude Code reported it and marked API-equivalent on a subscription: the Usage page and a thread's Overview line (`usage.md`). The Model chip's menu shows one more, your own average per run (`composer.md`). The run card and the sidebar still show none.

## The model line

The right pane's Overview, under Usage, starts its one line with the model the CLI **reported** for the last finished run that
reported usage ("Sonnet 5.5 · 24% of context · 48.2k of 200k tokens"). It is `Usage.model`, from the CLI's own stream, never what
Neko asked for with `--model`: a chip that was not honoured shows the other name. `claude-sonnet-5-5`, `-haiku-5-5`, `-opus-5-5`
and `-fable-5-2` read Sonnet 5.5, Haiku 5.5, Opus 5.5 and Fable 5.2 (a trailing date or `[1m]` is dropped); any other id is shown
as given, and a run that reported no model shows no name. Each run's "Worked for" line also carries `Model: <id>` as its accessible
description (not visible text), so a scenario can read it per run. Which model names a run: Claude Code's result lists every model it
called (`modelUsage`), including a small one for side jobs, which on a one-word reply can write more than the main model did; so
the session's own model (from `init`) names the run whenever it is in that list, and only otherwise the model that wrote the most. The fake CLI reports the `--model` it was given (opus, sonnet
and haiku as the ids above, else `claude-fake-1`). Code: `friendly_model` in `apps/neko/src/pane_view.rs`.

## When the provider is busy (protocol 42, no store change)

Claude Code retries a busy or overloaded provider by itself. Neko says so while it does, and when the retries run out it ends the
run with a card instead of a generic failure.

**What Claude Code sends** (read from the installed 2.1.333's own SDK types, `strings` on the binary; not seen from a real overload,
which would cost a call and cannot be provoked on purpose):

- **Proven in the types:** `{"type":"system","subtype":"api_retry","attempt","max_retries","retry_delay_ms","error_status"|null,"error"}`
  for each retry, `error` one of `overloaded`, `rate_limit`, `server_error`, `unknown`, and so on; `error_status` is null for a dropped
  connection. When it gives up, the same turn ends with an `assistant` message that wraps the error (`is_api_error_message`,
  `api_error_status`, text such as "API Error: Repeated 529 Overloaded errors") and a `result` with `subtype: "success"` (sic),
  `is_error: true`, `result` the same words, and `api_error_status` and `api_error_type` (`overloaded_error`) on it.
- **Assumed:** that `attempt` counts retries from 1 (Neko says "3rd try" for `attempt` 3 and "tried N times" for the highest it saw,
  so it may be one low), and that a real 5xx ends the same way. `neko-fake-claude`'s `busy` script plays exactly the shape above.

**What Neko does.** `claude/stream.rs`: an `api_retry` line is `AgentEvent::Retrying`; a failed `result` whose `api_error_status` is 529
or a 5xx, or whose type is `overloaded_error` (or, for a CLI that sends neither, whose words start "API Error: 529" and so on) is
`Failure::Busy {tries, secs, model}`; a rate limit (`rate_limit_event` rejected, 429) is still the usage limit and wins, and a Stop is
still a Stop. The wrapped error message is not drawn as an answer. The daemon streams `Change::Retrying {task, retry}` to the screens
watching the thread (never stored; `None` when the retries end) and measures `secs` from the first retry to the end.

**The words.** While it retries the live line reads "Anthropic is busy · trying again (3rd try)". At the end the notice carries
`failure: busy` and `busy: {tries, secs?, model?}` and the thread draws a quiet card (`apps/neko/src/busy_card.rs`): "Anthropic is busy
right now", "Tried 6 times over 41 s.", and two buttons, **Try again** and **Try again with Sonnet** (Opus when the run was not Opus).
Nothing else is offered. Both send the same words the Retry in Needs you sends ("Try again.", a follow-up, so Claude Code resumes the
thread's own session); the second first sets the thread's model chip, as the chip's menu does (`set_choices`, so access and effort stay
as they were and a model name is checked like any other). Only the newest run's card has buttons; an older one says "Anthropic was busy".

**Elsewhere.** Needs you lists it as a failure ("Anthropic was busy", Try again; `needs-you.md`). A kitten that ends this way reports
`status="busy"` to its thread, with the words "start it again", not "failed" (`subagents.md`). A round's run that ends this way
neither adds to nor clears the three-failures count (`rounds.md`). The thread's status is still Failed, like any run that ended with a
problem; what is different is that the person is shown why, and given one press to go on.

Tests: `crates/neko-daemon/tests/busy.rs`, `apps/neko/tests/busy.rs`, `stream.rs`'s own, the kitten and round tests; QA scenario
`busy-provider`; scenes `task-busy` and `task-busy-retrying`.

## Long threads

A thread of more than 40 turns draws only those near the viewport; see `long-threads.md`.
