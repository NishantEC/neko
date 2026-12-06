# Checks: the project's own commands, run after a run (2026-12-06, protocol 45)

After a run that changed files ends well, Neko can run the project's own checks (typecheck, lint, test), send what failed back to the
agent, and end the run with a **Proof** card that says honestly which checks ran and how each ended. Behaviour from Pogon's "Fix failing
checks" and Capy's project commands; no code from either (both closed). Off until the person turns it on for a project.

## Which commands

Neko works them out **without a model and without running anything**, from files it can read (`neko_core::checks::detect`). The first
source to name a check keeps it (names are unique), in this order:

| Source | Checks |
| --- | --- |
| package.json | the scripts `typecheck`, `lint`, `test`, run with the project's own runner (`pnpm run`, `yarn run`, `bun run`, else `npm run`, by its lock file); npm's placeholder "no test specified" is not a check |
| Cargo.toml | `cargo check`; and `cargo test` when there is a `tests/` folder or `#[test]` / `#[cfg(test)]` code (at most 400 files looked at) |
| a Makefile | `make check` and `make test`, when the target exists |
| pytest | `pytest`, when pytest.ini, `[tool.pytest` in pyproject.toml, `[tool:pytest]` in setup.cfg or `[pytest]` in tox.ini exist |
| the person's own list | **always wins**: once the person adds, edits or removes a command, the list is theirs (it starts from what was read, with their switches) and reading the folder no longer changes it. "Use what Neko reads" puts detection back |

At most 12 checks. The Project page's **Checks** section shows them (name, command, where it came from, a switch each), **Add command…**,
**Edit**, **Remove**, a master switch and the time limit. Reading the folder never runs anything.

## Off by default, and why

A project's checks are **off** until the person turns them on, once per project. Checks run a command the person did not write this
minute (a `package.json` script can do anything), and "no surprises" says Neko does not start such things unasked. Two ways on: the
master switch on the Project page, or the **one quiet offer**: the first time a run ends in a project that has detectable checks and
changed files, its transcript gets a small card ("Neko can run this project's checks after each run: lint, test", **Turn on** and **Not
now**). The offer is made once per project (`offered` in its settings), whatever the answer. A kitten's copy never offers.

## When they run

In `crates/neko-daemon/src/checks.rs`, called from the end of `runs::run` (the `finish` closure):

- **Only after a run that ended well** (`Outcome::Done`, no question asked, no Stop) **and changed files** (its tree now differs from its
  start checkpoint's; with no start checkpoint, the branch's own changes decide). A run that changed nothing, failed, was stopped or was
  interrupted is not checked, and no card says so. The run that follows a failed check is checked whatever it changed: a fix that
  changed nothing must not leave the failed card as the last word.
- **In the run's own slot**: the thread is still "working" while they run, so Stop is the ordinary Stop, the run counts as one running
  thread for the limits (`subagents.md`: 8 runs), and nothing else starts in the thread. The checks hold no new slot and are not delayed
  by heat: they add work to a run that already has one.
- **In the thread's folder or its own copy** (`place.workdir`), one after another, each by `/bin/sh -c` with `CI=1 NO_COLOR=1 TERM=dumb`,
  stdin closed, both streams kept (the last 150 lines, at most 24 KB), under the **run guard** (`run-guard.md`): its own process group,
  every descendant recorded, the whole tree killed when the check ends, on Stop, on the time limit, and when the daemon dies, even by
  SIGKILL.
- **With a time limit each**: 10 minutes by default, per project (`set_checks_timeout`, 5 seconds to 4 hours; the Project page shows it
  and steps it in 5 minutes). Past it the check is ended politely (SIGTERM, then SIGKILL two seconds later) and the card says it timed
  out. Tests use `NEKO_CHECK_TIMEOUT_MS` (debug builds only).
- **Before the end checkpoint** (below).
- **A kitten with a copy of its own** is checked in its copy before its report goes up (`subagents::ended` runs after). A kitten in the
  shared folder (read-only) is never checked. Not covered by a test of its own yet.

## Failures go back

If a check failed (a code other than 0, a timeout, or a command that could not start), Neko sends the agent a follow-up in the same
thread: its words (`neko_protocol::checks::failure_message`) say Neko ran the checks, then give each failing command, its exit code (or
"ran past its time limit") and the last ~150 lines of its output. It is started as a run that the transcript already shows by its card
(`runs::start_shown`: no person part, so it is never shown as the person's words), in the thread's ordinary access mode, after words the
person had queued (those end the chain). A quiet note says "Checks failed. Sending what they said back to Claude (try 2 of 3)."

**At most 3 tries in a row**: try 1 is the checks after the person's run, try 2 after the agent's first fix, try 3 after its
second. A queued message that starts a run, a Stop, a pass or the third failure ends the chain. The count is kept in the store (a settings row `checks_chain:<thread>`), so a restart does not begin it again: a thread owed its follow-up when the daemon stopped gets it at the next start, and a run cut off by a restart stays in its chain, so the next message counts toward the same three. While the
follow-up is owed the thread rests as Waiting (so it never says Done, no "done" notification, and a round is not settled).

After the **third failure** the thread ends **Failed** and Needs you shows "Checks still failing after 3 tries" with the failing names and
the end of the output (`FailureKind::ChecksFailing`), and two buttons:

- **Try again** (`answer_checks` `try_again`): the same failures go back to the agent, with a fresh count of three.
- **Leave it** (`answer_checks` `leave`): the thread goes back to Done, a quiet note says it was left, and nothing runs again.

### Rounds

A round's run follows the same rule. Its line closes only when the thread's status is final, and a thread owed a follow-up is Waiting,
so a round whose checks fail twice and then pass counts as one success, and one whose third round fails counts as **one** failure toward
"Turned itself off after 3 failed runs in a row" (`rounds.md`), never as three. (Argued from the status rules; no test plays a round
through all three check tries yet.)

## The Proof card

`PartBody::Checks { proof }` is a part of the run, shown in the transcript where the run ended:

- **Running:** "Running checks · lint (2 of 3)" with Stop (the live "Working…" row gives way to it once the agent's turn is over, and nothing live follows the card); each check's mark (waiting, running with its seconds, passed, failed).
- **Done:** "Checks passed" (or "Check passed") or "1 of 3 failed"; each check's name, mark and duration; its output behind a fold;
  "lint changed 3 files" when a check wrote files; "Try 2 of 3" after the first round.
- **Stopped:** "Checks stopped · 1 of 3 ran".
- **Honest:** with no card, no check ran, and nothing says it passed. A run whose checks are off, a run that changed nothing and a run
  that failed have no card. `Proof::headline` says it all in one place for the app, the tests and the rig.

## Undo and Commit

Checks never change files on purpose. A formatter may. Because the checks run **before** the run's end checkpoint (and before its
changes are counted), whatever a check wrote is part of the run: Review shows it, the run's "changed N files" counts it, and Undo takes it
away with the agent's edits (`undo.md`). The card says "lint changed 3 files" (`CheckResult.changed`: files that differ between the
folder's tree before the check and after it). Commit (`commit.md`) lists the files as it always does, so they are offered with the rest.

## Protocol 45, no store change

`get_checks`, `set_checks_on`, `set_check_enabled`, `save_check`, `remove_check`, `reset_checks`, `set_checks_timeout` (reply `checks`),
`answer_checks`; the part `checks`; `FailureKind::checks_failing`. A request's field is `check`, never `id`: the message's own `id`
would collide with it. A project's switch, list and limit are one JSON row in the settings table (`checks:<workspace>`), so the store is
unchanged.

## Not here yet

An exact entry for the time limit on the Project page, running checks on demand ("Run checks now"), a kitten test of its own, forgetting
a removed project's settings row, and any check beyond the shell.

## Tests

`crates/neko-core/src/checks.rs` (detection in every ecosystem, the person's list winning), `crates/neko-protocol/src/checks.rs` (the
card's words, the output cut, the follow-up), `crates/neko-daemon/tests/checks.rs` (the real daemon, the fake CLI and real commands: off
and the one offer, fail then fix then pass, three tries then Needs you and Try again and Leave it, the time limit, Stop killing the
check, no card, a formatter's files in the run's checkpoint, editing the list), `apps/neko/tests/checks.rs` (the card, the Project
page's section, Needs you), and the QA scenario `checks-fix` (`scripts/qa/run.sh checks-fix`).
