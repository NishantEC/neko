# The composer while the agent works (2026-11-27)

Words typed while a run goes can reach the agent three ways, and what has not yet gone waits in the drawer on top of the box (the box, the tray and the drawer, last section). Protocol 16, store 12; the chips, protocol 30;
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
words. ⌘Return sends at rest, as Return does; while the agent works it does the job it was given in Settings (Steer by default, so it matches Return). The words for the jobs and keys live once, in `keymap.rs` (`role_name`, `role_verb`, `ROLES_MEANING`, `SEND_AT_REST`), and a test keeps every page on them; ⌥Return at
rest stays a new line, as it is in every text field, so it never sends by surprise.

Settings ▸ Shortcuts ▸ "Send keys while Claude works" gives Return, ⌥Return and ⌘Return each a job, in any order (steer, queue or
interrupt), with a preview line; today's order is the default. Interrupt is also always ⇧⌘Return (it was ⌘Return until roast batch 5,
which made ⌘Return "send now" in every composer, and ⌘Return still steers by default). The roles are in the app's prefs with the other
keys (`app-shell.md`, "Shortcuts"; `composer::mode_of` reads `App::send_keys()`); an install that had chosen "Return queues" in the old
General choice (`Settings.queue_first`, still in the protocol, which only the screen reads) starts with Return and ⌥Return swapped.
With no mode named, `follow_up` steers, as it always did.

The Send button is Stop while the box is empty and Send once there are words. A chip beside it (`send-mode`) names what Return does
and opens a menu with the three ways and their keys; choosing one sends in that mode. What each key does ("Return steers · ⌥Return
queues · ⌘Return steers · ⇧⌘Return interrupts") is that chip's tooltip: nothing is drawn under or inside the box for it (a line
there was drawn over the chips, 2026-11-30). **Layout:** the box is the text, then one footer row: the `+` (attach, where it works, the Workflow before a first run, Access), the
model chip (and the context ring and the send mode once there is something to say), then Send or Stop at the right. No two of these
may overlap, in idle, typing, working and waiting, at 1280, 1100 and the 760 minimum (`tests/composer_layout.rs`). The placeholder says
"Steer the agent (⌥↩ to queue)". Escape stops the agent only from an empty box; with words typed it stops nothing (⌘. stops from
anywhere, `app-shell.md`, "Keyboard safety"). It never answers a request.

## What waits on the person

The drawer on the box holds the one ask of everything the thread waits on the person for (`needs-you.md`, "The drawer"):
requests, questions, a plan, a draft, checks. Nothing is drawn above the box for them. While a request waits the composer does not send (Return keeps the
words) and Escape never stops the run; the card's keys are ⌘↩ (the primary answer), ⌘⌫ (deny a request), digits (pick a numbered
answer) and ⇧⌘. (the next ask). The composer's tooltip says which ("Answer the request above the box. ⌘↩ allows it once, ⌘⌫ denies
it." / "Answer the question above the box: a number picks, ⌘↩ submits."). **Typing is never hijacked:** ⌘ chords never type, so they
answer from the box as before; a digit picks only when the composer has no words (an empty box, focused or not) and no box on the
card has the keyboard. A draft's keys do nothing, in any state.

## What waits in the drawer

The drawer joins the box's top edge (`pill_composer.rs`, "The box and the drawer" below). Its queued rows are one block with a hairline between rows, each one line, in the order the messages were sent:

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

One thin line (32 pt) above the box (the drawer already says "Working"), shown only while something besides the run itself goes: a kitten of this thread that works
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

## The chips: model and access (S15a, protocol 30, store 23)

The box carries the `+` and one chip for the model: **✳ Sonnet High ◔** (the provider's mark, the model, the effort when one is chosen,
quietly, and a small ring of the week the thread's account has used when Claude Code has said; "Default" when no model is chosen). It is
ghost words with a small mark and a chevron, the outline while its menu is open. **The effort is not a chip of its own any more
(2026-12-18, the owner's pick "X3 + D2"): it is the slider inside the Model menu.** The workflow and the access are in the tray behind the
box (next section). The `+` attaches files or pictures, straight to the Mac's file panel. ⌘⇧M opens the Model menu, **⌘⇧E opens the same
menu with its effort slider in focus** (pressed on the open menu it moves to the slider; pressed again on the slider, or ⌘⇧M on the menu, it closes), ⌘⇧R
Workflow, ⌘⇧A Access, ⌘U attaches (commands of the key table, `keymap.rs`, which a test holds apart from every menu's and the system's;
the person can change them in Settings ▸ Shortcuts). The code is `apps/neko/src/chips.rs` (the choices, the rows' data), `model_menu.rs`
(the chip and the menu), `effort_slider.rs` (the slider) and `pill_composer.rs` (the chips, the tray's menus and the `+`); the daemon's is
`crates/neko-daemon/src/choices.rs`. Each chip's accessible label says its field and value ("Model: Sonnet, effort High, account Work,
week 86% used", "Access: Ask before risky steps"); the account only with more than one, the week only when known.

### The Model menu (2026-12-18)

One popover above the chip, 370 points wide, built to the owner's pick (X3's tabs and rail with D2's slider and rings). Top to bottom:

- **Provider tabs**: Claude, Codex, Gemini, each with its mark (`assets/providers/*.svg`). The tab shown is the thread's runtime until the
  person looks at another (`composer.model_tab`, reset each time the menu opens). A tab whose CLI is not installed (or not supported by
  this Neko) says "Codex is not installed" and the line that installs it, in place of models; one that is installed and not signed in says
  "… is not signed in" with a **Sign in…** button, which opens Settings ▸ Accounts with the sign-in terminal for that provider's account
  (the same `start_sign_in` the page uses). No rail, no effort and no Compare there.
- **The account rail** (52 points): this provider's accounts as letters in circles (a runtime's own account reads "Default"), the one the
  thread runs on filled with ink (on a tab the thread is not on, the first signed-in account: what a choice there would run on), a faint
  one that is not signed in, and a **+** that opens Settings ▸ Accounts' Add account form for that provider. Around each circle a **ring of
  the week used** (`seven_day` from `s.limits`, only windows that have not reset): the House teal, amber from 80%, red from 95%, no ring
  when nothing is known. Pressing a circle is the Account chip's old choice, the same request (`choose_account`: `set_account` on a thread, the
  first message's choice on New thread), and closes the menu.
- **Beside the rail**: "Default account", and one line "◔ Session 12% · 17:05  ◔ Week 34% · Mon" (five-hour and seven-day windows, small
  rings, the figure turns amber and red with the ring; the reset as a time today or "tomorrow 09:00" from `accounts::until_words`, for the
  week the weekday; a window that is not known is left out, none at all no line). Then the models **one line each** exactly as before: the
  check at the left, the name, your own average cost a run quietly at the right (`model_cost_short`), the sentence and the whole figure on
  hover and to VoiceOver; Default first. On a tab the thread is not on, no row is ticked and choosing one first puts the thread on that
  provider's account (then the model). On a thread that has started, "Switching here goes on from a summary of the thread." under them.
- **Effort**, under a hairline, only where the CLI has the effort flag: "EFFORT", then the level in semibold and its sentence ("High  Thinks
  longest; uses your limit faster."; "Low  Quick answers, light thinking."; "Medium  Thinks before bigger changes."; "Auto  Claude Code decides
  for each message."), then the **pill-and-dots slider**: a 28 point pill, the unfilled part a well and the filled part ink up to a 22 point
  white thumb at the chosen stop, a dot at every other stop, the stops' names under it (Auto, Low, Medium, High; the chosen one ink). A press
  jumps to the stop, a drag follows the pointer, ←/→ move a stop (Home and End the ends) when it has focus, a stop's name is a mouse
  shortcut; to assistive technology it is a slider with the level as its value. It changes the thread's effort as it moves (a stop is sent
  once, `choose_effort`) and the menu stays open. **It is Neko's own control** (`effort_slider.rs`, built from Rune's primitives): rune-ui's
  `slider` 0.5.0 is a 6 point track with a 16 point thumb and no stops, so it is not a style of that one.
- **Compare in Usage**, in the footer, Claude's tab only (Codex and Gemini report no cost); its hover is the cost footnote.

Everything the menu did stays: the rows' keys (`chip-model-<id>`, `chip-model-compare`, `chip-account-<id>`), one line a row, the costs and the
rule that a row's figure is only what was measured, the runtime-switching words, the account rules (a thread that has started goes on from a
summary), and the access limit of a cat's clowder (that is the Access menu's). Keys inside: the menu is one focus group (arrows), Escape or Tab
closes it with focus back on the chip. Scenes `chips-model-open`, `chips-model-near-limit`, `chips-model-codex`,
`chips-model-gemini-missing`, `chips-effort-open`; tests `tests/model_menu.rs`, `effort_slider.rs`'s unit tests.

- **A choice sticks to its thread** (`Task.choices`, `set_choices {task, model?, effort?, access?}`, columns `tasks.model`, `effort`,
  `access`) and reaches its next run: `--model NAME`, `--effort LEVEL`, and the access through the existing route (`permissions.md`).
  A thread that chose nothing has Settings' access and the CLI's own model and effort. A **new thread starts from those defaults**:
  Settings ▸ Permissions sets the default access ("the default for new threads"), Settings ▸ Agents & models says the model is the
  one Claude Code is set to. A cat's own thread shows its cat's model and access as its defaults.
- **Effort is shown (in the Model menu) only where the installed Claude Code has the flag.** The daemon's detection reads `claude --help` and looks for
  `--effort` (`RuntimeInfo.effort`, measured present on 2.1.331). The fake CLI answers `--help` with one (`NEKO_FAKE_NO_EFFORT=1`: without).
- **Never broader than who started it.** A kitten has at most its thread's access, and a thread in a cat's clowder at most its
  cat's (the cat's Profile, else Settings'). A wider choice, from the chip or from `start_subagent`'s `access`, is refused with
  `escalation_denied`: "This thread runs with “Ask before risky steps”, so the kitten it started cannot have “Full access”." In the
  Access menu the wider rows are faint and say whose limit it is. A kitten told to have less than its thread runs with that.
- **`/plan <message>`** sends that one message with `--permission-mode plan` in place of the thread's mode (the Ask hook stays); the
  CLI gets the message without the command, the transcript keeps what was typed, and the next message is back to the thread's
  access. `/plan` with nothing after it, and every other `/command`, reach the CLI as typed. Steered into a working agent, `/plan`
  is words like any other: the flag belongs to a run's start.
- **Checking a chip took effect:** the Overview's Usage line names the model the CLI reported for the last run (transcript.md,
  "The model line"), so choose Sonnet, send, and read it. Headless: the `composer-chips` scenario does this with the fake CLI, which
  reports the `--model` it was given. Real: `real-model-chip` chooses Sonnet (real QA runs default to Haiku) and asserts the line
  reads Sonnet; it has not been run, its spend (about $0.06) needs the owner's OK.
- **On New thread (protocol 38):** the same chip and `+` sit in New thread's composer, with the same keys (⌘⇧M, ⌘⇧E, ⌘⇧A) and the
  same menus. What is chosen is kept by the screen (`NewThread.choices`, like the place) and goes in `create_task`'s `choices`; the daemon
  stores it with the thread before the first run starts, so that run's `--model`, `--effort` and `--permission-mode` are the chosen ones.
  Nothing chosen: Settings' access and the CLI's own model and effort, as before. A thread started in a cat's clowder is held to the
  cat's access exactly as a thread's chip is: the wider rows are faint, the screen narrows a stale choice when it sends, and the daemon
  refuses a wider one (`escalation_denied`) before any thread is made. Where the thread will work is the context line under the box
  (project · "Its own copy" or "Your folder" · branch, quiet words that still open their menus); where there is no place picker the
  same line says it: "acme-calc · in your folder" (a plain folder) or "No project · a scratch folder of its own".
  Tests: `tests/new_thread_chips.rs`, `tests/new_thread.rs` (the first run's argv), `crates/neko-daemon/tests/choices.rs`; scenes
  `new-thread-chips`, `new-thread-chips-access-open`, `new-thread-crew-capped`; rig scenario `new-thread-chips`.
- **The Workflow (protocol 52, store 36):** its own chip and menu (⌘⇧R), on New thread and in a thread before its first run: Just build, Build, then review, Plan, build, review, each with a sentence. It is `Choices.recipe`, sent like the others. `recipes.md`.
- **What each model has cost (protocol 53, no store change).** A model's row in the Model menu shows, quietly at its right, your own
  average cost per run with that model over the last 30 days ("$0.04"), and its hover says the sentence and the whole of it: "Strong at
  most work, and quick. About $0.04 a run · 23 runs, last 30 days". Fewer than three runs (or fewer than three that reported a cost)
  show no figure and say "Not enough runs to say yet" on hover, for a model with none too. The figure is only what Claude Code reported
  (`usage.cost_usd`, grouped by the model it reported, by family: `claude-sonnet-…` is Sonnet); never a list price and never an
  estimate, and a test holds the menu's text free of "per 1M" and "$/MTok". "Compare in Usage" (⌘5) ends the menu; its hover is the
  footnote: "Costs are what Claude Code reported, API-equivalent; a subscription isn't charged per run." It opens the page on 30 days,
  whose Tokens card has a By model split (`usage.md`). No favourites: there are three models. The menu asks `get_model_costs {from_ms}`
  (reply `model_costs`) each time it opens. Code: `model_parts`, `model_cost_line`, `model_cost_short` in `chips.rs` (the rows' data; `model_menu.rs` draws them);
  `Store::model_costs`. Tests: `chips.rs` unit tests, `tests/model_costs.rs`, `neko-core/tests/usage.rs`; scene `model-menu`; rig
  scenario `model-costs`.

A busy provider's card (`transcript.md`, "When the provider is busy") sends "Try again." as a follow-up, and with another model sets the model chip first.

## Attachments, @ and / (2026-12-06, protocol 49)

Behaviour from Capy and Pogon (closed products: behaviour only). The app's side is `apps/neko/src/attach.rs` (state, menus, keys) and
`attach_view.rs` (chips, menu, transcript pictures); the daemon's is `crates/neko-daemon/src/attach.rs`, the lists are
`crates/neko-core/src/mentions.rs`. rune-ui's prompt input is not edited: it has one flat list that inserts nothing for a command, so
the two menus are Neko's own, drawn over the composer, and the text field still does the typing, the tokens and Backspace.

**Adding.** The `+` at the left of the toolbar and ⌘U (the table's `attach-files`, Composer group, works while typing; ⌘V's paste and the menus' keys are listed there as fixed keys, `keymap.rs`) (⌘/ may belong to the shortcuts sheet) open the Mac's file panel. Drop a file or
a picture anywhere on the window. ⌘V of a picture (or files) with no text on the clipboard attaches it (read with `tx.read_clipboard`
beside the box's own paste: Rune's field reads only text, so a plain ⌘V of text is untouched). Each becomes a chip above the box:
pictures `Image #1`, `Image #2` (numbered in order, renumbered when one is removed; typing "Image #1" in the words refers to it) with
a small picture, other files by name; ✕ removes. A larger picture shows while the pointer is on a chip. Names for assistive
technology: the chip "Image 1, screenshot.png", its ✕ "Image 1, screenshot.png, remove".

**Limits, in words.** A picture over 5 MB ("Claude takes pictures up to 5 MB"), any other file over 20 MB, a folder, a file that is
gone, more than 10 in a message: refused with a notice under the box, no chip (the app checks, and the daemon checks again).

**What is sent.** `follow_up_attached {task, words, mode?, attachments: [{name, path | data}]}` (a picked or dropped file goes by path,
a pasted picture as base64; the frame limit is why a 20 MB file never travels as text). The daemon copies each into the thread's folder
under `.neko/attachments/<id>/<name>` (the folder is made again if it was tidied away), writes `.neko/.gitignore` holding `*` (so
`.neko/` ignores itself: `git status`, Commit…, checkpoints and Review never see it) and ends the words with one line each:
`[Image #1: /path/.neko/attachments/3f9a1c20/screenshot.png]`, `[File: /path/...]` (`neko_protocol::attach`). Then it sends as
`follow_up` does, so steering, queueing, interrupts, restarts and `--resume` all carry the pictures: the words are the whole truth and
there is no side table. Nothing is written when one is refused.

**The image block (proven from the Agent SDK's types).** `--input-format stream-json` takes `SDKUserMessage {type: "user", message:
MessageParam}`, and a `MessageParam`'s `content` is `string | ContentBlockParam[]`, whose image block is `ImageBlockParam {type:
"image", source: Base64ImageSource {type: "base64", media_type: "image/png" | "image/jpeg" | "image/gif" | "image/webp", data}}`.
`claude::user_content` (`neko-core/src/claude/mod.rs`) builds `[image blocks..., {type: "text", text: words}]`: each `Image` line whose
file is a real picture of at most 5 MB inside **the run's own** `.neko/attachments/` (a typed lookalike pointing elsewhere is only
words). The text keeps the lines, so the agent can also name the files. The fake CLI records the line (`NEKO_FAKE_RECORD`) and has
`[fake:see]`, which answers "I see N picture(s): Image #1 is image/png, N bytes. You said: ...". **Not yet proven on the real CLI**
(no paid calls here); a real run with a picture is the first thing to try (`real-*` scenario to come).

**In the transcript.** A person part's trailing attachment lines are not read as words: the message draws its pictures (a small
thumbnail made from the file, 64 kept) and file chips under its words. The words and Copy are the clean words.

### New thread

New thread's box (Home) has the same `+`, ⌘U, drop, ⌘V, chips, `@` and `/` (`attach::preview` is the one place both composers' key and paste
handling starts; the attachments of an unsent first message are kept under an empty id). The first message goes as
`create_task_attached` (`create_task` plus `attachments`): the daemon makes the thread, prepares its folder as the first run would
(`attach::first_words`: the worktree or scratch folder, `set_place`), copies the files in, and starts the first run with the words and
their lines. One attachment refused refuses the whole start and no thread is left behind. With no words at all the thread starts on
"Look at the attached." The `@` menu there reads files and skills from the project chosen in the box (`get_mentions {workspace}`), and
**No project** says "Add a project…" as in a thread. A refusal puts the words, the tokens and the chips back in the box.

### `@`

Typing `@` (at the start or after a space) opens a listbox over the box with the sections **Files** (the project's, fuzzy, six),
**Threads** (other threads by title, newest first, four; the thread in view is left out), **Skills** (the project's and the person's,
three). Picking inserts a token (a Rune pill) that Backspace removes whole. With **No project** the Files and Skills sections are one
line, "Add a project to mention its files and skills", and Threads still work.

- **Files** come from `get_mentions {task, query}`: `git ls-files --cached --others --exclude-standard` in the thread's folder (so
  gitignored files never show, and a file not yet added does), a plain walk without hidden or build folders outside a repository,
  kept for 8 seconds per folder, scored as letters in order (the file's own name first, word starts, runs). **Measured, 20,000 files
  in a debug build:** first listing 79 ms, cached 4 µs, slowest search 31 ms (`crates/neko-core/tests/mentions_speed.rs`).
- **At send** each token is said in words the agent reads: a file stays `@src/composer.rs`; a thread becomes `@Fix login (thread
  task_1a2b: read it with the read_thread tool)`; a skill becomes "the `deploy` skill".
- **`read_thread {id, messages?}`** is a tool of Neko's own MCP server (`subagents.md`): the thread's title, state, last messages
  (default 6, at most 20) and the files it changed. It reads the store and the folder and never wakes, starts or writes to the thread.

### `/`

A `/` at the very start opens the commands: Neko's own (`/plan`), the project's and the person's `.claude/commands/**/*.md` (a file in
a folder is `folder:name`) and their skills (`.claude/skills/*/SKILL.md`), each with its one line (front matter `description:`, else
the first line). Picking types `/review ` in the box (plain words). An unknown `/word` has no menu (nothing matches), so Return sends
it as typed; `/plan` and every other command reach the CLI as typed, as before.

### Keys

↑ and ↓ move, Return or Tab picks, Escape closes the menu and never clears the text (and does not stop the agent). They are taken only
while a menu is open **with a row to pick**; closed, or with only the No project line, or with no match, every key is the box's own and
the send keys of this page are unchanged ("Answer the request above" still holds; typing and attaching stay possible then). The menus
are `listbox`es of `option`s (a row's name is its words and its line); a chip is a named group.

### Side questions and quotes (protocol 51)

`/side question` (it is in the `/` menu) and ⌥⌘S ask a quick question in a read-only fork of the thread's conversation, in a panel, and send
nothing to the thread; "Add to thread" puts the question and answer in the box as a quote (not sent). Words selected in a message offer
Comment (⌥⌘C), which puts them in the box as a quote with the caret after it. `side-and-fork.md`.

## Editing a message you sent (2026-12-06, protocol 55, no store change)

Edit the person's **last** message; the thread goes on from the edit and the old version is kept. Behaviour taken from what other tools do
(a pencil beside the message, an editor in its place, "‹ 2 of 2 ›"); Neko's own words and code (`neko_protocol::edits`, `crates/neko-daemon/src/edit.rs`,
`apps/neko/src/edit.rs`, `edit_view.rs`).

- **Which message.** Only the person's most recent message, and only once the run it started has ended (done, failed, stopped or interrupted) and
  nothing ran after it. Every other message has the pencil dimmed, its tooltip "Only your last message can be edited"; while the run works it says
  "Wait for this run to end, or stop it, to edit this message". A kitten's messages are its parent's: no Edit. A thread a schedule or a cat started has no
  words of the person's to edit. In a cat's own thread the same rules hold. A message steered into a run started no run: it is never the one.
- **The editor.** The pencil (shown with Copy while the pointer is on the message, in the Tab order always) turns the bubble into an editor holding the
  words, one chip with a ✕ for each attachment it has, Save (⌘Return) and Cancel (Escape). Taking an attachment off removes it from this message
  only. Pictures and files are kept: the chips' lines go back to the end of the words as they were (`attach::line`, images numbered again); the
  files stay in the thread's `.neko/attachments/`. When the folder was tidied away since (a run that changed nothing leaves none) Save says which
  attachment is gone and changes nothing.
- **Save** (`edit_message {task, run, words, attachments}`):
  1. refuses in words, changing nothing, unless the rules above hold (`busy` while the thread works);
  2. undoes the run's files with the one Undo there is (`undo.md`), back to the run's start checkpoint. When Undo cannot (a commit after the run, a
     landing or open pull request, files changed since: the files are named, a run that committed: its own Undo asks first) it is refused with the
     reason and "The message was not edited";
  3. starts a new run in **a fork of the session before the edited run** (`--resume <session of the newest earlier run> --fork-session`; the older
     versions' sessions are never counted), or a **fresh session** when it was the thread's first message, and sends the edited words as its turn. The
     agent is not told the files were undone: it never saw the edited run;
  4. records `PartBody::Edited { from_run, to_run }` beside the new run's own parts.
  No Claude Code feature is used beyond `--resume` and `--fork-session`: the CLI cannot rewind a session to just before a message
  (`side-and-fork.md`), so the fork starts at the end of the run before.
- **Versions.** The older message and its run stay. A message that was edited shows "‹ 2 of 2 ›" under it (a group named "Version 2 of 2"); stepping
  shows the earlier message with its run, read-only, with the line "An earlier version. Read only: the conversation continues from the newest", no
  Edit and no fork, its run card with no Undo. Stepping changes what is read: never files or sessions. The newest version is shown again after
  every Save. A second edit makes a chain of three. Follow-ups, side questions and forks all continue the newest version's session.
- **Checked.** `crates/neko-protocol/src/edits.rs` (the rules and the chain), `crates/neko-daemon/tests/edit_message.rs` (which message, files put back,
  refusals, the fork's arguments and a fresh session for the first message, the versions, attachments), `apps/neko/tests/edit_message.rs` (the
  pencil, the editor, Escape and Cancel, the refusal under it, the switcher), and the QA scenario `edit-message`.

## Not here yet

- Thumbnails are made for PNG and JPEG only (a GIF or WebP chip shows a picture icon); the picture itself still goes to the CLI.
- `@` finds threads by title only (⌘K's search of what was said could back it), and Pull requests and People (Capy's `+` menu) are not here.
- The CLI's own `/` commands that it reports in its start message are not read; only the folders are.

## Not here yet

- Send now as an interrupt (it steers), and an `interrupt` of a kitten from the activity bar (× stops).

## Still not sure: check with the real CLI

1. That the `interrupt` control request ends the turn and the process stays resumable (the fake models it: an error result, the
   process then ends when stdin closes). If the real CLI answers differently the watcher stops it after five seconds and the words
   still run, so the worst case is a five second wait.
2. ~~Whether a steered `user` line gets a `result` of its own.~~ **Put away on Claude Code 2.1.331: often it does not.** The CLI folds
   a steer into the turn already running, reads it at its next step and ends with ONE `result` for both. Counting results (the
   first S5 build closed stdin after one `result` per message) left such a run at "Working" until the five-minute silence limit
   failed it, although the steer had been obeyed. Neko now passes `--replay-user-messages` and counts the messages the CLI
   *consumed*: at a `result` the run ends when every message sent has been consumed (or the turn was interrupted); a message still
   unconsumed gets a turn of its own, so stdin stays open for that turn's `result`. Details and the probe: `runtimes.md`, "When a run
   ends". The fake folds by default and has `work:SECS:separate` for a CLI that does not.
3. That a `message_start` follows a step the CLI took after reading a steered message (the "read" guess above).

## Pointing at an element (protocol 54, no store change)

Pointing at an element in the Browser tab (`browser.md`) leaves a chip above the box, **Element: button.save**, beside any picture or file chips:
the pointer mark, the short name, a ✕, and on hover a small crop of the page around the element (cut from the same picture the pointing was
done on). Pointing at the same element of the same page twice adds one chip. It is a `Src::Element` draft (`attach.rs`): not an attachment, and
nothing is copied to the thread's folder. On send the words are followed by a quoted block for each element, written by `attach::with_elements`:

```text
> Element: button.save
> Page: https://example.com/docs
> Selector: `form > button.save` (browser_click and browser_type take it)
> Text: Save
> Role: button, name "Save"
> Box: x 28, y 206.5, 88 × 30 (CSS pixels, in the visible part of the page)
```

so the agent can act on the selector with `browser_click` and `browser_type`. A chip alone (no words) sends. The chip counts toward the ten a
message may carry. In a narrow window the pane is a sheet; it closes when the element is picked so the chip shows.

## The box, the tray and the drawer (2026-12-18)

One composer everywhere (`apps/neko/src/pill_composer.rs`, a child of `chips`; the pieces are `pill_box`, `tray`, `drawer_band`, `compose`,
`new_page`). The owner chose the drawer from real renders of five directions, then the tray and the tinted drawer from HTML pictures
of the real build. It is Neko's own box, not rune-ui's `PromptInput` (see "Upstream asks").

- **The pill and the box.** One shape, radius 24 on every corner, in the house's raised material. While the words are one line (no new
  line, no more characters than fit a line, nothing attached) it is a single row at least 48 high: the `+`, the words (centred), the
  chips (model, effort), the send mode while words wait for a working agent ("Queue", "Steer"), the context ring in a thread over half
  full, and a round Send (Stop while the agent works and the box is empty; the arrow is ink). A new line, more words than a line, or an
  attachment turns it into a box with the same radius: the words on top with the whole width, the same controls in a footer row. The
  words keep the same place in the tree in both, so the caret stays when the shape changes. Return steers, ⌥Return queues, ⌘Return
  interrupts as set, "Queue for Codex" and "Queue for Gemini" where the agent takes no steer.
- **Long prompts.** The box grows with the words to about 40% of the window's height (about ten lines at 800 high, five at 560) and
  then scrolls inside, fading under its top edge. The drawer stays behind it. Scenes `long-prompt-{1,3,20}-{new,working}`;
  `tests/pill_composer.rs`.
- **The tray** is tucked behind the box's bottom edge: inset 8 from its sides, 58 high, of which the bottom 34 show, a faint ink wash
  (4.5%) with rounded bottom corners and no border or shadow. It is pinned out of flow to the bottom of the wrapper
  (`composer-wrap`, 34 of bottom padding), and the box is raised one paint layer (`paint_order`) so it covers the tray's top while the
  tree stays in reading order (the box, then the tray). At its left, where the thread works: in a thread a branch glyph and its branch
  (else its folder's name; nothing without either), on New thread the project, where it works and the branch pickers with their own
  menus, joined by "·" (the line that used to sit under the box); both truncate. Then the **Workflow** chip (an arrow and "Build",
  "Build+review", "Plan+review", only where `recipe_chip_shown`: New thread, and a thread before its first run) and, at the right,
  the **Access** chip (a dot, then "Ask first", "Own rules" or "Full access"; the dot is the House teal for Ask, quiet ink for Follow and
  the warning colour for Full, and the words are the warning colour too when the access is Full). A tray chip is 26 high with
  quiet words that go to full ink on hover or while open. Keys and labels are as before (`chip-recipe`, `chip-access`, ⌘⇧R, ⌘⇧A).
- **The two menus** open above their chip, floating, radius 12: Workflow (300 wide, left edge on its chip) has a head, the three
  recipes with their sentences drawn under the names, and a note ("Chosen before the first message. A project's default is on its
  page."); Access (340 wide, right edge on its chip) has a head, "As in Settings" with the words that apply and the mode at the right, a
  rule, then the three modes with their dots and sentences. A thread in a cat's clowder cannot have more than its cat: the wider rows are
  faint, say "miso has “Ask before risky steps”" and "miso's limit" at the right, and press nothing. Escape, Tab, a press outside, and
  choosing a row close them; the arrow keys move; the chosen row has the check and takes focus on open.
- **The drawer** is tucked behind the box's top edge in a thread, inset 8, with rounded top corners, no border, no shadow and no divider
  (the box covers its last 24 points). It is the agent's live state: **Working · what it does · step N** with Stop; or, when
  anything waits for the person, **the ask on show** (`needs-you.md`, "The drawer": a head line with the kind and the pager, the
  title, numbered answers, a quiet row for the person's own words), with the working line left out; and the **queued messages as
  rows** (Send now, Edit, Discard; more than two fold behind "3 queued"), under the ask after a one point line. Its tint says what is
  going on: the tray's grey (4.5% ink) while the agent works or only messages wait, amber (the warning colour at 9%) for any ask, red
  (the danger colour at 8%) for a request that cannot be undone. The tray shows "Waiting for you" (an amber dot, role `status`) left
  of the access chip while anything waits. The activity bar (kittens, long commands, timers) stays above the drawer: it is
  information the drawer does not carry. `drawer_tint`, `drawer_band`; tests in `tests/pager.rs` and `tests/pill_composer.rs`.
- **New thread** is a larger centred headline ("What should we build in acme-api?") on the plain page (no glow), the box with its tray
  (the project, where it works and the branch; "No project · a scratch folder of its own"), and the cats as "Ask miso" chips (pressing
  one sends the thread to its clowder). Return starts the thread; ⌥⌘Return starts it in the background.
- **A chip's words are values:** "Sonnet", "High", "Just build", "Ask first", never a field name.

**Upstream asks (rune-ui, Rune).** `PromptInput` cannot place its footer on the text line and drop it below when the words wrap, nor
take a round send of its own size, so the box is Neko's own (to be
replaced when `PromptInput` can: a `footer` placement, `corners`, `submit_icon`, a stop tone). The box has no `@` and `/` menus yet
(the attach menus in `attach_view.rs` are built for `PromptInput`). Rune cannot say at build time how many lines a text wraps to, so
the top fade goes by an estimate of characters a line, and the choice of the one-line pill by the width the pill had in the frame before (`rune::memo::layout_size` of the box and of what shares its row, over the width of an average letter of the reading size: 7.6 points at 15); the first frame uses the estimate (72 on New thread, 48 in a thread). The fade shows only when the estimate passes the cap (the scroll position is not readable). The window's height reaches the cap through a thread-local
(`sidebar_lab::HEIGHT`) because a view does not know its window. A text field cannot yet scroll to the caret inside a fixed box with
its own fade: `auto_grow` and a clip stand in.
