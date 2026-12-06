# The composer while the agent works (2026-11-27)

Words typed while a run goes can reach the agent three ways, and what has not yet gone waits above the composer. Protocol 16, store 12; the chips under the box, protocol 30;
every send's fate and unread steers, protocol 28.
The app's side is `apps/neko/src/composer.rs`; the daemon's is `crates/neko-daemon/src/queue.rs` and `crates/neko-core/src/queue.rs`.
The scenarios are `steer`, `queue` and `interrupt` (`qa.md`).

## The three modes

| Key (while a run goes) | Mode | What the daemon does | What reaches the CLI |
| --- | --- | --- | --- |
| Return | **Steer** | Writes the words into the running agent's open input. A row ("Steered") waits above the composer until the CLI's echo says it consumed them; then the words stand in the transcript where they were read. | One more `user` line on the same process's stdin. No run starts. |
| ⌥Return | **Queue** | Keeps the words in the thread's list. When the run ends well they start the next run, one message per run, in order. | Nothing now; later a new run (`--resume`) whose first `user` line is the words. |
| ⇧⌘Return | **Interrupt** | Marks the run as interrupted, sends the CLI's interrupt, and when the turn is over starts a new run with the words at once. | A `control_request` `{"subtype":"interrupt"}` on stdin; when the turn has ended, a new process (`--resume`) with the words. |

At rest (no run going, or a thread that only waits on its kittens) every mode just sends: a new run resumes the conversation with the
words. ⌘Return means "send now" everywhere: while the agent works it steers (whatever Return does), and it sends at rest; ⌥Return at
rest stays a new line, as it is in every text field, so it never sends by surprise.

Settings ▸ Shortcuts ▸ "Send keys while Claude works" gives Return, ⌥Return and ⌘Return each a job, in any order (steer, queue or
interrupt), with a preview line; today's order is the default. Interrupt is also always ⇧⌘Return (it was ⌘Return until roast batch 5,
which made ⌘Return "send now" in every composer, and ⌘Return still steers by default). The roles are in the app's prefs with the other
keys (`app-shell.md`, "Shortcuts"; `composer::mode_of` reads `App::send_keys()`); an install that had chosen "Return queues" in the old
General choice (`Settings.queue_first`, still in the protocol, which only the screen reads) starts with Return and ⌥Return swapped.
With no mode named, `follow_up` steers, as it always did.

The Send button is Stop while the box is empty and Send once there are words. A chip beside it (`send-mode`) names what Return does
and opens a menu with the three ways and their keys; choosing one sends in that mode. What each key does ("Return steers · ⌥Return
queues · ⌘Return sends now · ⇧⌘Return interrupts") is that chip's tooltip: nothing is drawn under or inside the box for it (a line
there was drawn over the chips, 2026-11-30). **Layout:** the box is the text, then one toolbar row: Model, Effort, Access (and the
context ring and the send mode once there is something to say), then Send or Stop at the right. No two of these may overlap, in
idle, typing, working and waiting, at 1280, 1100 and the 760 minimum (`tests/composer_layout.rs`). The placeholder says
"Steer the agent (⌥↩ to queue)". Escape stops the agent only from an empty box; with words typed it stops nothing (⌘. stops from
anywhere, `app-shell.md`, "Keyboard safety"). It never answers a request.

## The card for what waits on the person

Above the box, and above the lines below, sits the one card of everything the thread waits on the person for (`needs-you.md`, "The
card above the composer"): requests, questions, a plan, a draft. While a request waits the composer does not send (Return keeps the
words) and Escape never stops the run; the card's keys are ⌘↩ (the primary answer), ⌘⌫ (deny a request), digits (pick a numbered
answer) and ⇧⌘. (the next ask). The composer's tooltip says which ("Answer the request above the box. ⌘↩ allows it once, ⌘⌫ denies
it." / "Answer the question above the box: a number picks, ⌘↩ submits."). **Typing is never hijacked:** ⌘ chords never type, so they
answer from the box as before; a digit picks only when the composer has no words (an empty box, focused or not) and no box on the
card has the keyboard. A draft's keys do nothing, in any state.

## What waits above the composer

One block with a hairline between rows, each one line, in the order the messages were sent:

- **Steered** ("Steered · waiting to be read"): in the agent already. No actions: it cannot be taken back.
- **Not read** (`unread`, protocol 28): steered into a run that ended, stopped or failed before the agent read it. Send (as Send now),
  Edit and Discard. A steer left unread by a run that ended well is not held: it becomes a queued message and goes next.
- **Queued**: Send now (steers it into the running agent, or starts a run when none goes), Edit (the message leaves the list and its
  words come back into the composer, in front of what is there) and Discard (×).
- **Interrupting**: the turn is being stopped; no actions. A second ⌘Return while one is going waits as a Queued message.
- More than two queued fold behind one line, "3 queued", which opens on demand. (The spec says "two or more"; two rows are small
  enough to read, so the fold starts at three.)

The list is the daemon's (`queued` table, `Transcript.queued`, `queue_changed {task, queued}` with the whole list). It is stored, so
what was queued survives a restart. After a restart nothing is sent by itself: an interrupted run starts nothing, and an interrupt that
never went through becomes a queued message; a steered message whose echo never came may not have been read, so it is held as Not read.

↑ in an empty composer brings back the newest queued message to edit, else the last message sent; ↓ gives the (empty) draft back while
the words are unchanged.

## When a queued message is sent

When a run ends (`queue::after_run`, before anything else is decided about the thread):

- It ended **done**, or with a question, or **interrupted** by the person: the interrupting message first, else the oldest queued one
  starts a run (`runs::start`). The rest stay for the next end.
- It ended **stopped** or **failed**: nothing is sent. The list is held for the person (Send now, Edit, Discard still work). An
  interrupt that was cut short by Stop becomes a queued message. Nothing the person did not ask for runs after a Stop.
- Steered rows the agent did not read come back (`queue::put_back`, before the run lets go of its slot): queued after a run that ended
  done or interrupted, so they go next in the order they were sent; held as Not read after a stop or a failure.

A run that starts from the list skips `subagents::ended` for the run that just ended: the thread is not resting, and a kitten's
report is made when its last run ends.

## Words sent while a run is ending

A run's last `result` closes the CLI's input, and the run stays active until the process has exited (a second or so on the real CLI;
`runtimes.md`, "When a run ends"). The screen still shows the run as working then, so Return steers. **Words sent in that moment are
never refused:** whatever the mode (Steer, Queue or Interrupt), the daemon holds them as a queued message (`queue::for_next_run`), the
row shows above the composer, and the run that is ending starts the next one with them as soon as it is released (`after_run`, above).
A steer whose write fails because the input closed meanwhile is held the same way. If the run was released before it looked at the
list, `for_next_run` starts the run itself; the same goes for ⌥Return sent as a run is released. A CLI that does not exit is ended
through the run guard ten seconds after its result (the run is done), so the words never wait longer than that. If the run that
was ending turns out to have failed, the message is held for the person like any queued message (Send now starts it).

## Where steered words stand in the conversation

The agent reads steered words at its next step, so whatever it said in the rest of the step it was taking comes before them. The words
are written to the transcript when the CLI consumes them (`queue::consumed`, the moment the "Steered" row goes), as a person part at the
end, so its answer to them follows them. Until then the row above the composer shows them. (Before protocol 28 the part was written
when the words were sent and moved to the end later, `Store::move_part_to_end`; words the agent never read stayed in the transcript.)

The app draws them inside their run, at that point: the run's turn is cut there into pieces, the person's well between them. While it
works, the live steps and the live line follow the words. Once it ends, the run keeps its **one** "Worked for" fold, in the first piece;
words read during the folded work stand after the fold, before the answer they led to; words read inside the answer cut the answer there.
Steered words that came before the run said anything stand before its turn. The scenes `steered-done` and `steered-working`,
`apps/neko/tests/waits.rs` and `crates/neko-daemon/tests/composer.rs` check it.

## Interrupt, in detail

`queue::interrupt`: the first interrupt of a run sets `Active.interrupting`, adds an Interrupting row and calls `Control::interrupt`.
The Claude Code runtime writes the interrupt control request (`claude/mod.rs`) and treats the turn's `result` as the end whatever
message is still unconsumed (it closes stdin at once, so the process ends; the result's error text is not a failure). A CLI that does not end the turn within five seconds
(`NEKO_INTERRUPT_GRACE_MS` shortens it) is stopped through the run guard by a small watcher thread; the conversation is resumed all
the same, because `--resume` needs only the session id. The run ends **Interrupted**: the fold reads "Interrupted after 41s", the run's
reason says "You interrupted it with a new message", and the new run starts with the words. A Stop pressed meanwhile wins: the run is
Stopped and the words wait as a queued message.

## How a steered message is known to be read

From its echo alone. With `--replay-user-messages` the CLI echoes each `user` line on stdout when it consumes it
(`AgentEvent::Consumed {text}`). The run keeps the messages written to it in order (`Active.steers`, each the person's row or a set of
reports): the first echo is the run's own first message; each later one is the oldest steer not consumed yet, and with it any later
steer the same echo holds whole (a CLI may join messages that waited). A steer is registered before it is written, so its echo cannot
come first. What is left when the run ends was not read, and comes back (above). Model calls (`StepBegan`) no longer decide it: that
was a guess, and it marked as read words a run then ended without reading.

## Every send has a fate

`follow_up` replies `sent {fate}` (protocol 28), and the app shows the words until their fate is on screen:

| Fate | When | What the person sees |
| --- | --- | --- |
| `started {run}` | No run was going: the words start one (its id is chosen before the reply). | "Sending…" under the words at the thread's end, until the run is there (its person part opens it). |
| `queued {queued}` | Queue, Interrupt, a second Interrupt, or any mode while the run starts or ends (its input closed). | The row above the composer. |
| `steered {queued}` | Steer into a run whose input is open. | The "Steered" row, then the words where they were read. |
| an error, with words | Too many waiting, empty words, a kitten, a thread that is gone. | The words back in the box and the reason under it. |

Words with no reply, or a `started` whose run has not come, five seconds after they were sent (`START_WITHIN_MS`) say **Did not start**
with **Retry**, which sends them again. A run that cannot start (a folder that is gone, a runtime missing) still keeps the person's words
in the thread, with a notice that says why; that counts as their fate too. The daemon test `sends.rs` sends a follow-up within 50 ms of
a run finishing, 200 times, and each one is started or queued and leads to a run; the app's `tests/composer.rs` checks "Sending…",
"Did not start" and Retry, and the scenes `send-sending`, `send-did-not-start` and `composer-unread` draw them.

**The vanished follow-up** (`real-make-cattain`, 2026-11-28), reproduced with the fake: on the second run the follow-up was steered
into the running turn and answered there ("yuzu already owns…"), but the person's words were stored when sent and drawn after the run
block, so it looked lost; on the first, it was sent the instant the run's last words streamed and refused. Both had a fate the screen
did not show. A run's end also let go of its slot before it wrote its status, so words sent then could start a run whose Working the
old run's Done wrote over (`runtimes.md`, "When a run ends").

## What the activity bar is

One thin line (32 pt) above the composer, shown only while something besides the run itself goes: a kitten of this thread that works
or waits its turn, or a command that has run for more than five seconds (a Bash step of the running run). "2 kittens working · 1
command running" ("1 kitten working, 1 waiting its turn": a queued kitten is not called working), with a caret; it opens to one line each, with × on the agent (the same as Stop) and on each kitten (`stop_task` on
the kitten: it stops with its own kittens). A command has no × of its own: Neko cannot stop one step, only the run. Pressing a kitten
opens its tab in the right pane. The pane's Overview keeps the detail (titles, states, the tree); the bar is the quick way to see and
to stop, and is not shown for a run that only works, since the conversation already says so.

Not seen by Neko: a command the agent started in the background and left (`&`, a background shell). The CLI does not report it, and
the run guard ends it with the run.

**Timers and watches** (`waits.md`) list here too. A thread that rests on them alone shows them as quiet lines, one each, with nothing to
fold ("Until 18:00 · its note", "Watching build/deploy.log", "Checking gh pr checks 12 · every 5 minutes"), each with its × (Stop the
timer, Stop watching). Beside kittens or a long command they join the summary ("1 kitten working · until 18:00") and its open list.

## Writing to a kitten (`message_subagent`)

The agent's `message_subagent {id, text, mode?}` (`subagents.md`, "Questions go up") goes through the same `queue::send` with the
kitten's task: a kitten at rest (it asked, or it ended) starts again with the words (a resumed run, its conversation kept); one that
works has them steered in, queued for its next turn or sent as an interrupt, exactly as the person's words reach a thread. The
person still cannot write to a kitten (`follow_up` on one is refused): what they want changed goes to the thread.

## The chips: model, effort and access (S15a, protocol 30, store 23)

Under the box, left of Send, three quiet chips for the thread: **Model** ("Default model", Opus, Sonnet, Haiku), **Effort** ("Default
effort", Low, Medium, High) and **Access** (the three modes of `permissions.md`, in their words: "Ask before risky steps", "Follow
Claude Code's own rules", "Full access", and "As in Settings" to go back). Each is text and a small chevron, flat, no outline until its
menu is open (a hairline then), no focus ring until a key moves focus. ⌘⇧M, ⌘⇧E and ⌘⇧A open them (commands of the key table, `keymap.rs`, which a test holds apart
from every menu's and the system's; the person can change them in Settings ▸ Shortcuts). The code is `apps/neko/src/chips.rs`; the daemon's is
`crates/neko-daemon/src/choices.rs`.

- **A choice sticks to its thread** (`Task.choices`, `set_choices {task, model?, effort?, access?}`, columns `tasks.model`, `effort`,
  `access`) and reaches its next run: `--model NAME`, `--effort LEVEL`, and the access through the existing route (`permissions.md`).
  A thread that chose nothing has Settings' access and the CLI's own model and effort. A **new thread starts from those defaults**:
  Settings ▸ Permissions sets the default access ("the default for new threads"), Settings ▸ Agents & models says the model is the
  one Claude Code is set to. A cat's own thread shows its cat's model and access as its defaults.
- **Effort is shown only where the installed Claude Code has the flag.** The daemon's detection reads `claude --help` and looks for
  `--effort` (`RuntimeInfo.effort`, measured present on 2.1.331). The fake CLI answers `--help` with one (`NEKO_FAKE_NO_EFFORT=1`: without).
- **Never broader than who started it.** A kitten has at most its thread's access, and a thread in a cat's clowder at most its
  cat's (the cat's Profile, else Settings'). A wider choice, from the chip or from `start_subagent`'s `access`, is refused with
  `escalation_denied`: "This thread runs with “Ask before risky steps”, so the kitten it started cannot have “Full access”." In the
  chip's menu the wider rows are faint and say who has what. A kitten told to have less than its thread runs with that.
- **`/plan <message>`** sends that one message with `--permission-mode plan` in place of the thread's mode (the Ask hook stays); the
  CLI gets the message without the command, the transcript keeps what was typed, and the next message is back to the thread's
  access. `/plan` with nothing after it, and every other `/command`, reach the CLI as typed. Steered into a working agent, `/plan`
  is words like any other: the flag belongs to a run's start.
- **Checking a chip took effect:** the Overview's Usage line names the model the CLI reported for the last run (transcript.md,
  "The model line"), so choose Sonnet, send, and read it. Headless: the `composer-chips` scenario does this with the fake CLI, which
  reports the `--model` it was given. Real: `real-model-chip` chooses Sonnet (real QA runs default to Haiku) and asserts the line
  reads Sonnet; it has not been run, its spend (about $0.06) needs the owner's OK.
- **On New thread (protocol 38):** the same three chips sit in New thread's composer, with the same keys (⌘⇧M, ⌘⇧E, ⌘⇧A) and the
  same menus. What is chosen is kept by the screen (`NewThread.choices`, like the place) and goes in `create_task`'s `choices`; the daemon
  stores it with the thread before the first run starts, so that run's `--model`, `--effort` and `--permission-mode` are the chosen ones.
  Nothing chosen: Settings' access and the CLI's own model and effort, as before. A thread started in a cat's clowder is held to the
  cat's access exactly as a thread's chip is: the wider rows are faint, the screen narrows a stale choice when it sends, and the daemon
  refuses a wider one (`escalation_denied`) before any thread is made. Where the thread will work is said by the chips themselves in a
  repository (project · "Its own copy" or "Your folder" · branch); only where there is no place chip a quiet line under them says it:
  "acme-calc · in your folder" (a plain folder) or "No project · a scratch folder of its own".
  Tests: `tests/new_thread_chips.rs`, `tests/new_thread.rs` (the first run's argv), `crates/neko-daemon/tests/choices.rs`; scenes
  `new-thread-chips`, `new-thread-chips-access-open`, `new-thread-crew-capped`; rig scenario `new-thread-chips`.
- **Not here yet:** `+` attachments, and the `@` and `/` menus (S15b).

A busy provider's card (`transcript.md`, "When the provider is busy") sends "Try again." as a follow-up, and with another model sets the model chip first.

## Not here yet

- Send now as an interrupt (it steers), and an `interrupt` of a kitten from the activity bar (× stops).

## Still not sure: check with the real CLI

1. That the `interrupt` control request ends the turn and the process stays resumable (the fake models it: an error result, the
   process then ends when stdin closes). If the real CLI answers differently the watcher stops it after five seconds and the words
   still run, so the worst case is a five second wait.
2. ~~Whether a steered `user` line gets a `result` of its own.~~ **Settled on Claude Code 2.1.331: often it does not.** The CLI folds
   a steer into the turn already running, reads it at its next step and ends with ONE `result` for both. Counting results (the
   first S5 build closed stdin after one `result` per message) left such a run at "Working" until the five-minute silence limit
   failed it, although the steer had been obeyed. Neko now passes `--replay-user-messages` and counts the messages the CLI
   *consumed*: at a `result` the run ends when every message sent has been consumed (or the turn was interrupted); a message still
   unconsumed gets a turn of its own, so stdin stays open for that turn's `result`. Details and the probe: `runtimes.md`, "When a run
   ends". The fake folds by default and has `work:SECS:separate` for a CLI that does not.
3. That a `message_start` follows a step the CLI took after reading a steered message (the "read" guess above).
