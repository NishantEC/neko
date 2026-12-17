# Threads (the sidebar, 2026-11-27)

A **thread** is one conversation with one agent. It was called a task; the stored record, the protocol and the code still say
`task`, and the older pages in this folder do too. Only what the person reads changed.

## The words

| Before | Now | Where it shows |
| --- | --- | --- |
| task | **thread** | every view, menu, dialog, notification, Settings page, accessibility label and the daemon's messages |
| workspace | **project** | the same places; a project is a folder the person added |
| General | **No project** | a thread with no folder works in a scratch folder of its own |
| Remove task… | **Remove thread…** | confirmation asks first, as before |

**Words renamed 2026-12-17** (owner's decision; only what people read changed: code names, protocol fields, store columns, doc file
names, `neko://briefing` and env vars stay). Do not bring the old words back in the app, its notifications or Telegram:

| Before | Now | Where it shows |
| --- | --- | --- |
| Needs you (the place) | **Inbox** | the rail, ⌘2's page title, the window title, ⌘K, menus, notification titles ("Inbox: Wants to run cargo test"), Telegram |
| Needs you (a thread's status) | **Waiting for you** | a row's status line ("Waiting for you · Run cargo test"), a cat's state, a kitten card |
| Rounds / a round | **Schedules / a schedule** | the rail, ⌘3, "Schedules here", "New schedule…", Settings ▸ Schedules & wakes |
| Briefing | **Catch up** | the rail, ⌘4, its notification ("Catch up: 3 finished, 1 waiting for you"); "While you were away" stays |
| Settle / Settled / "1 settled" | **Put away** / "1 put away" | the thread menu, ⇧⌘S, the fold "Put away (n)", Home's quiet line, the toast, Settings |
| "Nothing open here" | (gone) | a project with no open thread shows just its name |
| Running now (Project page) | **Working** | |
| What it brings (Project page) | **Setup** | |
| Recipe | **Workflow** | the Workflow chip (⌘⇧R), "Workflow for new threads" |

Why "Put away" and not "Done": a thread whose run finished already has the status **Done**; a second "Done" for a thread the person
filed would read as the same thing. "Put away" was already the word of the Overview's section. Left as they were: the search filter
words (`status:settled`, `needs`), the DIGEST.md section heading `## Needs you` (a file format cats already write; the reader also
accepts `## Inbox`), and rune-ui's own copies (`src/ui/agent.rs`, `confirmation.rs`, `portrait.rs`), which say "Needs you" until
upstream changes.

What did not change, on purpose: the protocol's field and message names (`task`, `workspace`, `create_task`, …), the store's table
names, the `neko://task/<id>` link (it is a contract with notifications already posted), Rune keys such as `task-more`, and the
daemon's own name for the built-in project (`General`, id `default`); the app shows it as No project
(`App::upsert_workspace`). New thread (below) replaced Home, so those words are gone.

## What the daemon works out (protocol 12, store 9; pin, put away and archive come below)

All of it is derived in `crates/neko-core/src/thread.rs`, from what the store holds, so every screen sees the same after a restart.
The Inbox list uses the same predicate (`needs::failure_of`), so a thread's flag and the list agree.

- `last_read_ms`: when the person last opened the thread. A thread the person makes is read at birth; a thread a schedule makes is
  unread until opened. Opening a thread sends `mark_read`, and so does anything that arrives in the thread in view while Neko is in front; Neko behind another app leaves it unread. Mark as unread (a row's menu, not offered for the thread in view) sends `mark_unread`.
- `activity_ms`: when something happened that the person did not do themselves: the agent's words, a run's end, a request, an
  interruption. A run starting and a stop are the person's own, so neither counts. **Unread** is `activity_ms > last_read_ms`
  (`Task::unread`); the app shows it as a semibold title.
- `latest_line`: the last line with words in it of the newest agent words (Markdown's marks dropped), cut to 120 characters. It
  is written with the part, in the same transaction, and the task is pushed (`task_updated`) when it changes, which is at most as
  often as the words are written to disk (every 3 s). What **Neko itself** did last is written to the same field when it happens
  (`Store::set_note_line`, `undo::note_line`): "Committed a1cfcc7" after a commit, "Landed in main" after a landing, "Undone" or
  "Redone" after Undo or Redo, "Reverted" after a revert. The agent's next words replace it, so the line is always the newest of the
  two; the row, the band and Inbox all read this one field (`threads::second_line`). Rig scenario `row-after-land`.
- `failure_line`: why the last run failed, while the thread is `Failed`.
- `thread_status`: **Working** (a run is going, also while it waits on a request), **Waiting** (no run, and the thread waits on its
  kittens, its clowder, a timer or a watch: `subagents.md`, `cats.md`, `waits.md`), **Failed** (the last run failed and the person has not opened the thread since) or **Idle**. It is
  `thread::thread_status`, and the task's own `status` is `waiting` then.
- `needs_you`: a flag beside the status, true for a request, a question, and a failure the person can act on, and (version 13) for a
  request one of the thread's kittens has waiting: the thread's run has ended, so its own status cannot say it.

Migration 9 reads every existing task as read as of its last activity and fills `latest_line` from its newest agent words.

## What a row shows

T3 Code's thread row (2026-12-17; the measurements and the drawing are in `design.md`, "Sidebar" and "Provider marks"): three
lines, and where the list crosses projects the first names the project.

- **The top line:** the project's badge (its monogram in its hue) and its name; at the right the status, where T3 puts "Done" or
  "Waiting 18s". **The status mark** (`status_mark.rs`), 12 points, and its word: a small turning ring in the identity teal and
  "Working" (still under Reduce Motion), an amber dot and "Waiting for you", a red dot and "Failed"; "Done" when the last run finished;
  else the age (`now`, `2m`, `3h`, `Mon`, `Oct 3`), with the blue unread dot before it while unread. Colours are taken toward their
  strong ink until they reach 3:1 (dots) and 4.5:1 (ring) against the panel. A face means a cat. In a project's card the top line
  goes (the card names the project) and the status stands at the title's right.
- **The title** (semibold while unread).
- **The third line**, the first that applies: "Snoozed until tomorrow 9:00", "Put away" or "Archived"; else **the branch** it works on (`App::branch_of`: the Overview's
  branch once read; else its own copy's `neko/<last eight of its id>` when a run of it worked there, or when its project is a
  repository and it did not choose the folder itself; else, in the folder itself, the branch that checkout is on); else, for a
  thread that needs the person or failed, its word ("Waiting for you" in amber, "Failed" in red), and the top line keeps only the mark
  and the age, so the word is said once (`draw::word_below`). Never the question itself: the thread's card says it, once on screen
  (`tests/pager.rs`, "the question is on screen once"). Else its state
  as `describe` says it (`Stopped · You stopped it.`, `Waiting · On Kitten 1`), what its kittens do ("2 kittens working";
  `App::thread_line`) or the agent's latest line ("Not started" for one that has said nothing). Then the PR and the kittens' paw.
  At the right edge **the provider's mark**: Claude, Codex or Gemini, the runtime of its newest run (`App::provider_of`).
- **Whether a project is a repository** comes from `list_branches`, asked once for every project when the projects arrive
  (`App::ask_every_branch`; no model, nothing written). A thread's own branch is not on the wire yet: a `branch` on `Task` from
  the daemon would let every row say it at once (a next slice).

## The status

`neko_protocol::status::describe(task, need, waiting)` is the one place a thread's state gets its words. It answers a word and, when
there is one, a reason; `.line()` joins them with " · ". The sidebar's row (`threads::second_line`, `state_words`), the band
(`band-state`, shown only for a state that needs saying), the Catch up's rows, the transcript's failure footer and the notifications all
call it or the helpers beside it, so one thing never goes by two names (`tests/one_status.rs` follows three threads through every
surface). Waiting's reason is the app's own words for what it rests on (`waits.rs`, `subagents.rs`).

Three failure words, each with its own meaning:

- **Failed**: an error ended the run. It always has its cause ("Claude Code is not signed in."); a run that left none says "Claude
  Code stopped before it finished."
- **Stopped**: the person stopped it. "You stopped it."
- **Neko's own action wins** (`Task.neko_acted`, a column added by the newest store migration): when the newest thing in a thread is Neko's own commit, landing or undo ("Committed a1cfcc7", "Landed in main", "Undone"), the row says that, even if the latest run was Stopped, Failed or Interrupted. A run's status change or new agent words clear it. Waiting for you and Working still come first.
- **Interrupted**: Neko closed while it ran. "Neko closed while this was running. Its work so far is kept."

What waits for the person leads with a verb phrase in sentence case, `need_leader`: "Wants to run cargo test", "Has a question",
"Kitten 1 wants to edit a file", "Stopped unexpectedly", "2 kittens ready to start". The Inbox cards lead with it and the
notifications say "Inbox: " and it. A row says the short form, `need_reason`, after "Waiting for you · ". With no item to name, a thread
that needs the person says "Inbox" and no reason. A crash, a stall or a time limit waits in Inbox as "Stopped unexpectedly";
that is the thread's word on every surface, not "Failed". Counts agree with their noun (`neko_protocol::words::plural`).
- **Order inside a group:** threads that need the person first, then by last activity, newest first. A thread that works keeps the
  place it had when it began (`App::sort_hold`), so a row does not move under the pointer as its words stream; it moves when the work
  ends. Opening a thread does not reorder anything.
- **Groups:** one per project in the person's order (⌥⌘↑/↓ as before), removed ones that still have threads, No project last. View
  (the three lines at the Threads header's right) groups by Project (default) or None (one list; each row names its project at the
  right of line 2). The choice is kept in the prefs (`thread-grouping`). Show more appears after 8 rows in a group.
- **With no thread at all** the section says "Threads you start appear here" and No project is not listed; a project shows only its
  name. While the daemon's list is on its way the section says "Loading…" once and nothing else. "No threads yet" is only for a
  project with none when other projects have some.
- **A thread's title** is made when it starts, with no model call, by `neko_protocol::title::short_title`: the first line's first
  clause (cut at `,` `;` `.` `?`, "then", "because", "where"… and a second job after "and"), leading politeness ("Can you", "Please")
  dropped, the imperative verb kept, at most seven words, brackets and backticks kept whole (`multiply(a, b)`), no dangling "to" or
  "the", no trailing punctuation. The words stay whole in the transcript. A title cut by the older rule (ending in "…") is made again
  from the words in the app. There is no rename yet; when there is, the person's name wins.

Kittens are not threads: no row, no group. Not here yet (later slices): drag a row onto a cat. A bare `u` or `a` in the list was left out: it jumps to a typed name. The letters work while a row's menu is open (below).

## New thread (protocol 14, store 11)

The app opens on **New thread** (⌘N and ⌘1; the View menu's "New Thread"), not on a list. A thread has no cat: the daemon assigns
none (`cats.md`). The screen is `new_thread_view.rs`, its state `new_thread.rs`.

- **The screen:** the headline "What should we work on?" ("... in <project>?" once a project is chosen), the composer ("Describe
  the work"), then one row of chips. Under it, when they apply: the notice line, the daemon-slow line, the Catch up's line.
- **Chips:** Project (No project, the projects, Add folder…). Only for a project that is a git repository with a commit: **Its own copy**
  or **Your folder**, and, for a worktree, the branch it starts from. Its own copy is the default every time, and it
  is reset to it when the project changes; the choice is for the session only.
- **Return** (or **⌘Return**, "send now" everywhere) starts the thread and opens it. **⌥⌘Return** starts it without opening: the screen stays, the box is empty with the
  keyboard in it, and one quiet line says "Started <title>". A background start that is refused puts the words back.
- **The folder race.** Choosing Add folder… and sending at once used to start the thread in No project, because the project became
  the composer's choice only when the daemon answered. Now the folder is recorded at once (`App::begin_adding`) and the chip names it
  ("Project: <name>, adding"). A send meanwhile is held (`new_thread.held`: the composer is disabled and the words stay in the box);
  when the daemon answers `folder_added` chooses the project and sends. A refused folder or a lost link releases the hold
  (`folder_failed`) and keeps the words.
- **What the daemon takes:** `create_task {words, workspace?, in_folder?, from_branch?}`. `in_folder` works in the project's own
  folder, even a repository, with no worktree: the place is "plain", the first edit asks, and Undo uses the shadow repository as for
  any plain folder (`undo.md`). `from_branch` starts the worktree at that local branch's tip, not at the commit the checkout is on;
  it is checked by `workplace::branch_name_ok` (a name that is not plausible is `refused`) and a branch that does not exist fails
  the run's folder step with words. Both are kept on the task. `list_branches {workspace}` answers `branches` (the checkout's
  branch first; `git` is false for a folder that is not a repository with a commit, and for No project) and is answered on its own
  thread so the chip never waits. Code: `workplace::{Placement, Branches, branches, branch_name_ok}`, `Core::create_task_placed`.
- **Turns have no head.** The portrait, name and "done" row are gone: the words are the agent's. A parent that rests while its
  kittens work no longer reads "done"; the newest run's fold line carries "· Waiting on Kitten 1 and Kitten 2" (or "Reading the
  reports"), `subagents_view::waiting_words`.
- **Tests:** `apps/neko/tests/new_thread.rs` (end to end against a real daemon, the folder race included), core
  `a_thread_can_start_from_a_chosen_branch_or_work_in_the_folder_itself`, the daemon's `a_new_thread_says_where_it_can_start_from_…`.
  QA scenarios are in `qa.md`.

## Pin, put away, archive (protocol 17, store 13; S8, 2026-11-27)

Three ways to put a thread where the person wants it, and one way Neko puts one away. The rules are in one place,
`crates/neko-core/src/shelf.rs`; the stored times are `tasks.pinned_ms`, `settled_ms` and `archived_ms`, and the task carries them as the
booleans `pinned`, `settled`, `archived` (none is written until it is true).

- **Pinned** threads sit at the top of Threads in a group of their own, from any project, and are never put away by themselves.
- **Put away** threads wait in a folded **Put away (n)** line at the end of their group. New activity brings one back: the agent's words,
  the end of a run, a request, a run starting (the person's message, a wake, a schedule). A stop is the person's own doing and does not.
  Pinning a put away thread brings it back; putting away a pinned thread unpins it (Undo puts the pin back too).
- **Archived** threads sleep: out of every list, out of Inbox (its flag and its request items go while it sleeps and come back when
  it is restored), kept as they were. The person's next message in one starts a run and wakes it; Restore (the row's menu) brings it back
  without a run. Archiving keeps a thread's pin, so Restore puts it back exactly. Timers and watches do not exist yet; when they do
  (S13) archiving ends them.
- **Refusals,** in words, never silent: a thread that works cannot be put away or archived ("It is working. Put away it when it stops."),
  and one that waits on its kittens cannot be archived. A kitten is not a thread: it cannot be any of the three. Taking one off, and
  asking for what already is, are always fine.
- **Auto-settle** is the daemon's housekeeping, in the schedules scheduler's loop (`rounds.rs`): a thread nothing has happened in for
  **7 days** (the newest of its creation, its activity and its runs) is put away when it is idle. It skips pinned, archived and put away
  threads, threads that work or wait on their kittens, threads that need the person, and threads with a report waiting to wake them. It
  looks when a thread's week is up and at least every 6 hours while any thread could still be put away; with none it asks for no timer.
  Its clock is the scheduler's, so the QA rig's debug clock moves it (`qa.md`, `auto-settle`). Settings ▸ General says the week as a fact; a choice of it needs a setting the daemon keeps, and is not here yet.
- **Requests:** `pin_task {task, pinned}`, `settle_task {task, settled}`, `archive_task {task, archived}`; each answers `task` and every
  screen hears `task_updated`.

What the person sees (`sidebar/`, `shelf.rs`; the sidebar is option E since 2026-12-13, `app-shell.md`, "The sidebar"):

- **Pinned** threads lead their rank on Home's Threads and their project's card, and say "Pinned" to VoiceOver. There is no Pinned
  group any more.
- **Put away and snoozed** threads are out of the lists. One quiet line under Home's project cards counts them ("3 snoozed · 12
  put away"); pressing it lists them as ordinary rows. Search's "Show put away threads" opens that line.
- **Archived threads** are in no list. Search (⌘K, `search.md`) finds them, marked "archived"; Search's "Show archived threads" adds
  them to the quiet line ("2 archived"), as rows.
- **The row's menu** (a right-click on the row; it shows no key hints, see below): Pin to top or Unpin, Put away (off while the thread
  works) or Bring back, Mark as unread or read, Archive or Restore, Snooze… or Unsnooze, Remove thread…. The band's menu has Pin,
  Put away, Archive, then All changes and Remove thread….
- **Keys:** ⌘⇧P and ⌘⇧S pin and put away **the thread in view** (whatever has focus: when a row leaves the list the focus moves, and the
  key must not act on a row the person did not choose); ⌃⌘A archives it and ⇧⌘U marks it unread (Thread menu); ⌃1 to ⌃9 open the
  nth thread in the threads' order (`App::thread_order`: pinned, then each project that is not folded, newest first, what needs the
  person first), read before a focused field types anything; ⌘[ and ⌘] (or ⌘⌥↑ and ⌘⌥↓) step to the thread before and after, wrapping.
  A right-click on a row opens its menu. (⌥1 … ⌥9 were the keys until roast batch 5: Option types a character on a Mac, and a field
  with the keyboard typed it before the window saw the key.) The menus do not print the keys beside Pin and Put away: rune-ui's menu row sets its shortcut text in Inter, which the font rule (`tests/structure.rs`) refuses, so this is an upstream ask (`rune-ui-in-neko.md`); the keys are in this page and in app-shell.md. A bare `a` for Archive was left out for the reason `u` was: the list jumps to a typed name.
- **Toasts** (rune-ui's Toast, bottom centre, polite): Put away, Archived and Unpinned each say what happened, name the thread and offer
  Undo for the kit's 8 seconds (long enough to hear it read and reach Undo); the timer holds while the pointer is over the toast or focus is in it. ⌘Z takes back the newest toast that has an Undo (the toast goes
  with it). Pinning shows no toast (the row jumps to Pinned: that is the news). A refusal shows a warning toast with the daemon's words
  and no Undo. A text field keeps its own ⌘Z. `App::undo_toast`, `App::toast_action`.
- Opening a put away or archived thread works as for any thread; it stays open when it is put away or archived under the person's eyes.

A row's right side is 38 points wide (it was 30): a date such as "Nov 17", which an archived or old thread shows, overflowed the old slot and touched
the title.

Tests: `crates/neko-core/tests/shelf.rs` (flags, refusals, what brings a thread back, the housekeeping), `crates/neko-daemon/tests/shelf.rs`
(requests, pushes, a message waking an archived thread, Inbox, the week with the debug clock), `apps/neko/tests/shelf.rs` (groups,
folds, menus, keys, toasts, order and rhythm). QA scenarios `settle-undo`, `auto-settle`, `archive-wake` (`qa.md`).

## Snooze, put away a day after done, next unread (protocol 43, store 32)

**Snooze** sends a thread away until a time. **Put away** (above) and **Archive** stay as they were; snooze is the third, and the words are
kept apart on purpose: *Put away* is "done, put it on the shelf" (comes back at any activity), *Archive* is "asleep until I write to it"
(kept out of Inbox and search's default), *Snooze* is "hide it until a time" (comes back by itself). Nothing was renamed or
migrated for them; Archive and Put away data work as before.

- **Choices** (`neko_protocol::snooze::SnoozeUntil`, resolved by the daemon with the scheduler's clock and the Mac's zone, so a test
  moves the clock): *Later today* is 3 real hours; *Tomorrow morning* is 09:00 local on the next calendar day; *Next week* is 09:00 on
  the next Monday (a week away when today is Monday); *Pick a time…* is a day (today, tomorrow, the next three) and a time `HH:MM`.
  Daylight saving is handled as schedules do (`schedule::local_to_utc`): a 09:00 that does not exist shifts forward by the gap, one that
  happens twice is the first; "Later today" is plain elapsed time. A time that has passed, or is not a time, is `invalid_words`.
- **Request:** `snooze_task {task, until?}`; `until` left out ends the snooze (no mark). Refused: a kitten, a cat's own thread, an
  archived thread, and a thread that works unless its work waits on the person (a request: putting that off is the point). Replies
  `task`; every screen hears `task_updated`. Store: `tasks.snoozed_until_ms`, `tasks.snooze_back`.
- **While snoozed:** out of every project group, Pinned and the order the keys walk; out of Inbox (its flag, its request items and a
  kitten's request); a put away thread that is snoozed leaves the Put away fold; a pin stays. A **Snoozed (n)** fold at the end of the
  list, there while any thread is snoozed, closed until pressed, soonest first; each row says `Snoozed until tomorrow 9:00`.
- **Coming back:** at its time the housekeeping (the schedules scheduler's loop; it sleeps until the next snooze, never polls) clears the
  snooze, sets `snooze_back`, and makes the thread unread and newest (`activity_ms`), so it is first in its group. Its row says
  `Back from snooze · <latest line>` in the quiet ink and VoiceOver says "back from snooze" and "unread"; opening the thread clears the mark.
- **Early wake:** the same, at once, when something new happens in it: the agent's words, a run's end, a request, a question, a
  failure, a run starting (the person's message), and a status change of one of its kittens (a report, a question, a request). Written in
  the transaction of that change (`neko_core::snooze::wake_early`).
- **Ways in:** the row menu (Snooze… Z, or Unsnooze Z: one row, because the kit's menu is 320 points high at most and scrolls beyond, and Remove thread… must stay in view), the band's menu (Snooze…),
  Thread ▸ Snooze… and ⌥⌘Z on the thread in view (opens the panel with the four choices, or ends its snooze), the Overview's Put away
  section. A toast says `Snoozed until <when>` and offers Undo (also ⌘Z). Search finds a snoozed thread by its words.
- **The panel** (`snooze.rs`): three quick buttons, then a day choice and a time field; Snooze is off until the time reads as a time.

**Put away** from more places: the row menu (S), Thread ▸ Put away (⇧⌘S), and the Overview's **Put away** section, which has Put away for a
thread that is done (Bring back when it is put away) and Snooze…. The Put away fold is a real disclosure (a button that says collapsed
or expanded, "Put away", "3 threads"); one fold at the end of each project's group, or of the one list when threads are not grouped.

**Put away threads a day after they're done** (Settings ▸ General; off by default; `Settings.settle_after_done`). It puts away a thread
only when all of these hold: the thread is *done* (status Done; not Failed, Stopped, Interrupted, Asked, Working or Waiting); a day has
passed since the newest of its creation, activity and runs; it is not pinned, archived, put away or snoozed; nothing needs the person (no
request, question or failure to act on, none from a kitten, no draft kittens waiting for Start); nothing is unread; no timer, watch or
report is waiting to wake it; and no copy of its own holds work that has not landed (`land::has_unlanded_work`: commits its base lacks,
or changes not committed in its worktree; a copy tidied away holds nothing, and a thread in the person's own folder has none). A
thread held back is looked at again every 6 hours. The older rule (7 days idle, `auto_settle`) still runs and is not a setting.

**Next unread:** ⌥⇧⌘↓ and ⌥⇧⌘↑ (Thread ▸ Next Unread Thread, Previous Unread Thread) open the next and previous unread thread in
list order (Pinned, then each project; folds and "Show more" do not hide one: the jump opens a folded project), after the thread in
view, wrapping. With none unread a quiet toast and announcement say "Nothing unread" and nothing moves. Snoozed, put away and archived
threads are not counted. Mark as unread was already in the row menu.

**Letters on the row menu:** with a thread's row menu open, P pin, S put away, U unread (or read), A archive, Z snooze (or unsnooze). They are shown at the right of each row and act (`App::thread_menu_key`, before the menu's own typeahead, which would
only move the highlight). A bare letter with no menu open is still not ours: the list jumps to a typed name.

Tests: `crates/neko-protocol/src/snooze.rs` (the four times, DST both ways, a skipped morning), `crates/neko-core/tests/snooze.rs`
(wake time, unread and on top, Inbox, every early wake, refusals, put away and pinned, the day-after rule, migration),
`crates/neko-daemon/tests/snooze.rs` (the requests, the debug clock, an early wake by a message, Inbox, the setting),
`apps/neko/tests/snooze.rs` (fold, mark, menu and letters, panel, keys, disclosure, Overview). QA scenario `snooze-settle-unread`.

## Forked threads (protocol 51, store 39)

A thread forked from a run (`side-and-fork.md`) is an ordinary thread in the same project, titled "Fork of <title>", with no run until the
person writes. It opens on a quiet line, "Forked from <thread> · <time>", with Open; the source gets "Forked into <thread>". Neither line is a
message, a run or unread activity.

## Sidebar width

The panel is fixed at 256 points, at the left of the window's card, 8 points from the 56 point rail, with one hairline after it (the
main area starts 321 points in); where a place has no panel (Inbox, Schedules, Catch up, Usage, Settings) the main area starts after
the rail and the card's inset, 64 (`app-shell.md`, "The sidebar"). A resizable split (drag the edge between 208 and 360) is an upstream ask to rune-ui, listed in
`rune-ui-in-neko.md`.

## A cat's thread and its clowder (S10, protocol 21, store 17)

A cat's own thread (`Task.cattain`) is not a row under Threads: the cat is listed by itself (`Task::listed`, `cats.md`), it
is not in Search's threads, and it cannot be put away, archived or removed. A thread in a cat's clowder (`Task::crew_of`: a schedule's,
an older thread with a cat, or one started with `create_task {crew}`) is an ordinary row in its project; its band names the clowder.
New thread can start a thread in a clowder (the clowder chip, from the cat's Overview).
