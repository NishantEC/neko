# The run guard (S1, 2026-11-26; runs that live, 2026-11-28)

Nothing an agent starts outlives its run, and a healthy run is never ended for being long, quiet or left alone. `crates/neko-core/src/guard.rs`,
the run loop in `crates/neko-daemon/src/runs.rs`.

## How

- The daemon starts the CLI through a guardian: its own binary with `--neko-run-guard <program> <args…>`. The guardian only
  guards: it never opens the store or the network.
- The guardian starts the CLI in a new process group, with the daemon's pipes as its stdio.
- The daemon keeps one end of a socket pair; the guardian has the other as fd 3. Closing the daemon's end ends the run at once. The
  daemon dying, even by SIGKILL, closes it too. One byte written on it (`Stopper::terminate`) asks for a polite end instead (below).
- Every 100 ms the guardian records each descendant with its process group and start time.
- When the CLI exits, is ended, or the daemon's end closes: one last look at the tree, then SIGKILL to the CLI's group four times
  15 ms apart, then SIGKILL to every recorded descendant that is still the same process (same start time) and to the groups they
  lead, again until none is left (at most 2 s). A pid reused by someone else is never touched.
- The guardian catches SIGTERM, SIGINT and SIGHUP and cleans up first.

## Why each piece

- Agent CLIs run each shell command in a process group of its own, so killing the CLI's group missed a test runner it started.
- A process forking at the instant its group is signalled can escape one signal, so the group is signalled more than once.
- A guardian that died on the default signal action left its child running.

## Stop

Stop is polite first, as other agent tools are (`Control::stop`):

1. The CLI's own interrupt (`{"type":"control_request","request":{"subtype":"interrupt"}}`): Claude Code ends its turn, keeps the
   conversation and answers with the turn's `result`; Neko closes stdin and the CLI exits. A CLI that hears it ends within a second.
2. A CLI still running two seconds later (`NEKO_STOP_GRACE_MS`): the guardian sends SIGTERM to the CLI's group and to every recorded
   descendant and the groups they lead, so a test runner or a `git commit` can clean up.
3. Whatever is still running two seconds after that (`guard::TERM_GRACE`) is ended with SIGKILL, as above.

A run already interrupted (⌘Return with new words, `composer.md`) skips step 1. SIGKILL comes at once (`Control::kill`) only when the
daemon is stopping, and when a step ran that Neko's hook could not check. The band says "Stopping…" from the press until the run ends.

**A request waiting when Stop is pressed expires at once** (`RunBook::expire_waiting`, called by `stop_tree` before the polite stop): its card reads "Expired · you stopped the run" with no buttons, Inbox drops it, a hook still waiting hears no, and the band shows only "Stopping…" until the run ends. The app does the same at the press (`App::stop_task`) so nothing can be answered in the gap. Tests: `crates/neko-daemon/tests/runs.rs` (`stop_expires_a_waiting_request_at_once_before_the_run_ends`), `apps/neko/tests/needs_you.rs`, scenario `stop-while-asking`.

**A stale git lock.** A `git commit` ended mid-way leaves the folder's `index.lock` behind, and git, the end checkpoint and Undo then
refuse to work there. When a run ends stopped (by the person or a limit), the daemon looks for the folder's lock
(`git rev-parse --git-path index.lock`) and removes it only when no live process holds it open (`lsof`; when `lsof` cannot say, it is
left). The thread then says "Neko removed a stale git lock (index.lock) that the stopped run left behind, so git works in this
folder again." (`crates/neko-daemon/src/gitlock.rs`). A lock someone else's git holds is left alone.

## Limits

A run may **work** four hours. Working time grows only while the run is not waiting for the person (a request in Inbox): an
answer given the next morning does not count against it. The Mac's sleep does not count either (the monotonic clock stands still).

A run that says nothing for five minutes is ended, except while it waits for the person. **Anything** on the CLI's stdout counts as
saying something (`AgentEvent::Alive`, sent at most four times a second): a kitten's own lines inside a `Task` call, which make no
event of their own, keep the run alive. While a shell command is open (at any depth, a kitten's too), silence is healthy for that
command's own limit and a minute more: its `timeout` (two minutes when it gives none, ten at most) plus 60 s, so `cargo test` with a
ten-minute timeout may be silent eleven minutes. A command sent to the background answers at once and gets nothing extra. The Mapper
tracks the open calls (it alone sees the nested ones and the input), and `Mapper::quiet_ms` rides on each `Alive`.

Both limits end the run as failed with the reason: "This worked for 4 hours, the longest one run may work, so Neko stopped it." and
"Claude Code said nothing for 5 minutes, so Neko stopped it." Tests shorten them with `NEKO_RUN_LIMIT_MS` and `NEKO_RUN_STALL_MS`.

A CLI still running ten seconds after the `result` that ended its run is ended the same way; that run is not failed, it ends as its
result said (`runtimes.md`, "When a run ends"; `NEKO_RUN_END_GRACE_MS`).

## Sleep

macOS puts an idle Mac to sleep, and a sleeping Mac runs nothing. While any run works, or a schedule is due within five minutes, the
daemon holds one power assertion, `PreventUserIdleSystemSleep` named "Neko is working" (what `caffeinate -i` holds: the display may
still sleep, closing the lid still sleeps the Mac), and releases it when nothing works: within two seconds of the last run ending, and
at once when the person turns "Keep the Mac awake while Neko works" off (Settings ▸ General, "While Neko works";
`Settings.mac_may_sleep`, on by default). `pmset -g assertions` lists it under the daemon's pid. A small binding of IOKit's two calls,
no new dependency (`crates/neko-daemon/src/power.rs`). With no run and no schedule soon, the thread that holds it sets no timer at all.

The account's usage-limit pause (`subagents.md`) ends at a wall-clock time (the CLI's `resetsAt` in ms, compared with the system
clock, as the schedules do), so a Mac that sleeps past the reset finds the pause over when it wakes. The hub that starts held-back work
sets its timer no further than five minutes ahead and sets it again on each pass, because a timer on the monotonic clock fires late by
the length of a sleep.

## Terminals and dev servers

The person's own shells and the thread's dev server follow the same rule (`terminal.md`): the daemon owns each by pid, records what it starts,
and ends it, and everything in its session, when the tab is closed, the thread removed, the window gone or the daemon stopped. They are not
runs: no limit of hours or silence, no stall, and no power assertion (a dev server does not keep the Mac awake; "Sleep" above is for runs and
schedules only).

## A restart

A restart (an install, a crash, a quit) interrupts every run that works; the thread says so and keeps every word. With "After Neko
restarts, continue interrupted threads" on (Settings ▸ General, `Settings.resume_after_restart`, off by default) the new daemon gives
each such thread a run that resumes its conversation (`--resume`) with the message "Neko restarted; continue." Which threads: those the
last daemon's clean stop interrupted (it lists them in `interrupted-at-quit` in the data folder as it stops; read and removed at the
next start) and those found cut off at start (the last daemon died). Only threads still interrupted and with a conversation to resume;
never a kitten (a kitten cut off leaves its report, and its thread is woken by it). `crates/neko-daemon/src/restart.rs`.

So a restart cuts off nothing it need not: the daemon writes how many runs work to `runs-active` in the data folder (when the number
changes; a file, so a script of any version reads a daemon of any version), and `scripts/wait-idle.sh DATA_DIR` prints "1 run active;
waiting" and waits until none works. `scripts/install.sh` and `scripts/show.sh` wait so before they replace or quit Neko; `--now`
skips the wait.

## Kittens

Each kitten is its own run with its own guardian and its own process group, so nothing above changes. Stop on a thread stops the run
it has and every kitten under it, at any depth (`subagents.md`): each one is stopped as above, so all of them are gone within a few
seconds. A thread that rests (no run, only Waiting) has no process at all, which is the point of waking by `--resume`. The tests count
the processes of the daemon's folder before and after a Stop of two working kittens and require none (`crates/neko-daemon/tests/subagents.rs`,
and the rig's own end check in the four kitten scenarios). Neko's own MCP server (`neko-daemon --mcp`) is a child of the CLI, so it is in
the CLI's tree and dies with it.

## A project's checks

The checks Neko runs after a run (`checks.md`) are guarded the way the agent is: each runs under its own guardian, so its whole process
tree ends with it on Stop, on its time limit (SIGTERM, then SIGKILL after the grace) and when the daemon dies, even by SIGKILL. They run
inside the run's slot, so Stop on the thread reaches them. The tests `stop_ends_the_check_and_the_agent_hears_nothing` and
`a_check_past_its_limit_is_ended_and_says_so` check that the command's own grandchild is gone.

## A watch's checks

A command watch (`waits.md`) runs its check outside any run: `/bin/sh -c` in the thread's folder, in a process group of its own, at most
one at a time per watch. It is given a minute, then its whole group is ended; when it ends by itself its group is ended too, so nothing it
started is left. At the daemon's stop every running check's group is ended. A files watch starts no process (FSEvents).

The limits that keep a thread from starting too much: 3 kittens of a thread running, 8 runs across the daemon, 24 unfinished per
thread, depth 3. The four hours of work and five minutes of silence above apply to each kitten's run on its own.

## Tests

`crates/neko-core/tests/guard.rs` (the run ends; the run is stopped; a child that hears SIGTERM ends by itself and is never SIGKILLed; one
that ignores it is SIGKILLed two seconds later) and `crates/neko-daemon/tests/runs.rs` (the daemon is killed): a grandchild in its own
process group, a real `sleep 600`, must die. `crates/neko-daemon/tests/liveness.rs`: a request answered after twice the wall limit
ends Done; a run busy past it ends TimedOut; `[fake:nested-task-6min]` and `[fake:silent-bash]` end Done on a one-second silence limit
while `[fake:stall]` ends Stalled; Stop of `[fake:git-stuck]` escalates to SIGKILL, removes its stale lock and Undo works; a lock a live
process holds is left; the assertion is listed by `pmset` while a run works and gone after; a restart continues a thread with the
setting on and leaves it with it off; `wait-idle.sh` waits while a run works. The fake's minutes are `NEKO_FAKE_MINUTE_MS`. Waits have
deadlines; no fixed sleeps but the ones a test is about.

## Test daemons

Nothing a test or the QA rig starts outlives it, the same rule as for a run. A daemon a test starts is stopped by its PID when the
test ends (a `Drop` guard, so a panic too), and a daemon whose owner died without doing that stops by itself: debug builds of
`neko-daemon` take `--exit-with-parent PID` and, every two seconds, check that process; once it is gone the daemon stops as on
SIGTERM (and exits after 15 s if that hangs). The daemon tests' `spawn_with`, the QA rig (`neko-qa`) and the app's link pass it, the
link only in a debug build with `NEKO_DAEMON_BIN` set (a test or the rig; the dev copy made by `show.sh` is left alone). A release
build refuses the flag: the installed daemon outlives the app on purpose, for schedules and waits. What leaked before (2026-12-07): a
daemon the app starts is detached on purpose (its own process group), so a test process that ended before its folder guard knew the
PID (a panic or timeout before connecting) or was killed left it running, for hours.
`crates/neko-daemon/tests/leaks.rs`: a test that panics leaves no daemon; a daemon stops when its owner is gone.
`scripts/stray-daemons.sh` (the last step of `scripts/check.sh` and of `scripts/qa/all.sh`) reports, and never stops, neko-daemon
processes with a `--data-dir` under /var/folders or /tmp whose parent is gone: "2 test daemons were left running (PIDs: ...)".

## On the real CLI: not sure yet

- That Claude Code prints nothing at all while a foreground `Bash` runs (Neko assumes silence and allows it), and that a kitten's
  lines carry `parent_tool_use_id` in `-p` stream-json.
- How quickly Claude Code ends its turn on the interrupt while a tool runs or a hook waits, and whether SIGTERM lets it save its
  transcript (a resumed run after a forced stop resumes cleanly: `runtimes.md`, item 12).

## Known gap

A descendant born and orphaned within one 100 ms look is never recorded, and survives if it left the CLI's group.
