# Commit and landing: Neko does both itself (core loop, deep slice 3; protocol 37)

Committing meant asking Claude in words: a run, a model call, nine seconds. Now Neko offers **Commit…** itself, and a landing in main stays visible in the thread. No model is asked for either.

## Commit…

After a run leaves changes that are not committed, the newest run's card ("Changed 2 files · +13 −7 · Review · Undo · Commit…") and the Overview offer Commit…. It is offered only at rest, never for a kitten or a Cattain's own thread.

- `get_commit` replies `commit_plan` (`CommitPlan`): the branch, whether it is Neko's own (`neko/*`), the suggested message, exactly the files that go in (as Changes counts them: files git ignores never appear, new generated files such as `__pycache__` stay out and are counted in "2 generated files stay out") or `None` when nothing is waiting. The app asks again whenever a run, a commit or a landing line of the thread changes (`ship.rs`).
- **The message** is written with no model by `neko_protocol::commit::suggest_message`: the thread's short title when it reads as an instruction (politeness such as "Please" or "Could you" dropped, cut at a clause or a word to 60 characters, never ending on "and" or "the", first letter capital), else what the files say ("Update calc.py and test_calc.py", "Add scripts/notes.md" (one file is named with its folder), "Remove OLD.md", "Update a, b and 3 more files"). A title that begins with a path or a file name, or says what is wrong rather than what to do ("… has no tests", "… is broken", "… fails", "doesn't …", a question), is not used: the files write it, and a path is never capitalised ("Scripts/failed-tests.py has no tests" was the audit's bug). The sheet says "1 file goes in", "2 files go in". It is editable in the sheet (a single line: the first line of the message).
- **The sheet** (`ship_view::commit_sheet`): the message, "2 files go in" with each file's lines, the generated-files note, Cancel and Commit. No toggle for a file in this slice. On a branch that is not Neko's own (a thread working in the person's own folder) the sheet says "Commit on main?" and the button "Commit on main": that is the confirm, and the request must name the branch (`commit.branch`), else the daemon refuses with the question.
- **`commit`** (`daemon/src/commit.rs`): validates (a message, files that are all in the plan, no merge or rebase under way, no index lock), takes the run's start checkpoint, then `git add -- <files>` and `git commit -m <message> -- <files>` in the thread's own copy, with `GIT_LITERAL_PATHSPECS=1` (a name with `*` in it is a name). The `--` file list commits only those files, whatever else is staged. **Never `--no-verify`**: the project's hooks run, and a hook that fails is shown in the sheet with what it printed ("git did not commit. It said: …"), nothing is recorded and the files are still waiting. The author is the person's git identity from the project's config; Neko's own name only when their git has none. Never pushed.
- **The commit is a run of its own** (runtime `neko`, no agent, no session, no model): it has start and end checkpoints, so its line reads "Committed a1cfcc7 · Add multiply · Review · Undo", sits in order between the runs, and Undo is the existing committed-run Undo ("Undo this run's 1 commit?", the branch goes back, the files stay). Because it is a run, `neko_protocol::undo::offers` decides which Undo is live for the card and the Overview alike: the older card says "Undo the newer run first", the commit's own Undo and the Overview's "Undo last run" press the same run. A commit Claude made inside a run is the same line, "Committed a1cfcc7 · …", on that run's card.

## Landing is visible

Merge into main and Squash write a part, `PartBody::Landed { how, branch, base, before, after, state }` (the base's full tips around the landing), so the thread shows "Squashed into main as 3f2c1ab" or "Merged into main as 3f2c1ab" in order, with:

- **Undo** when the base has not moved since (`LandUndoKind::Reset`): after "Move main back to before this landing?" (naming main), `git reset --keep <before>` in the checkout where main is open (never `--hard`: git refuses rather than lose a change), or `git update-ref refs/heads/main <before> <after>` (old value given) when main is open nowhere. The `neko/*` branch is kept. The line then reads "… · undone, main is back at 9d0e4aa".
- **Revert on main** when main has new commits (`Revert`): after "Revert this landing on main?", one new commit (`git revert --no-edit`, with `-m 1` for a merge) in main's checkout, signed by the person's git identity; a conflict runs `git revert --abort` and changes nothing. Needs main open in a folder; else the line says so. "… · reverted on main as 77aa1bc".
- **Nothing** while main's checkout has changes that are not committed, a merge or rebase is under way, main is gone or no longer holds the landing: the line says why. Only the newest landing line has a button.

`get_landed` (reply `landings`) looks at main every time it is asked; `undo_land` carries the kind the person confirmed and the daemon refuses when main is no longer as that needs ("look at the line again"). Nothing is ever forced and nothing is pushed.

The Overview shows "Landed in main · Squashed as 3f2c1ab" (`Overview.landed`) while no Land row is showing. The Land row (`workspaces.md`) reappears only when the branch has commits main lacks: new work after a landing, or after the landing was undone.

## After landing: one newest action

- Neko's own commit is not Claude's work: its run has no "Worked for" and no step count, only its line (and the Briefing does not count it as a finished run).
- Right after a landing (or any change to the thread's runs or lines) the daemon's offers take a second or two on a real repository. Until they arrive the landing line's Undo and the Overview's are off and the reason line says "Checking…" (`ship::landed_pending`, `ship_view::CHECKING`, scene `landed-checking`); never a silent grey button. Offers that arrived and say "none" show no button, or their own reason. The reads of git state (`get_overview`, `get_commit`, `get_land`, `get_landed`) are answered on threads of their own (`land::spawn_git_read`): asked together they used to queue behind the Overview on the one connection, and "Checking…" outlasted the audit's picture (test `what_a_landing_line_can_do_is_not_queued_behind_other_git_reads`).
- A standing landing is newer than the runs it took into the base, so those runs' Undo and Revert wait with "Undo the landing first." (`neko_protocol::undo::offers_after`, the daemon refuses the same way). The Overview's Undo is then the landing's, with the same words ("Undo", or "Revert on main") and the same question, key `overview-undo-land`.
- The Overview heads its Changes block with "Landed in main · Squashed as 3f2c1ab", then "Committed on neko/…" with what the landing took in (`land::committed_landed`) and "Not committed" only when something is loose, never the loose figures of an uncommitted change.

## Tests

`crates/neko-protocol/src/commit.rs` (the message rule on twenty titles and the file fallbacks), `crates/neko-daemon/tests/commit.rs` (the plan, exactly the chosen files with the person's identity, generated files out, a failing hook shown, a branch that is not Neko's own, Undo agreeing with the run before), `crates/neko-daemon/tests/land.rs` (land then undo when main is unchanged, in a checkout and by plumbing; revert when main moved; refused with uncommitted changes), `apps/neko/tests/ship.rs` (the lines and agreeing Undo buttons), scenarios `commit-sheet`, `land-shown`, `land-undo`, and the real-CLI `real-core-loop` (presses Commit…, keeps Land, expects the landed line).

## Not here yet

A toggle per file in the sheet, a multi-line message body, Commit for a kitten, pushing (Push and Open pull request… are `pull-requests.md`: the person's own press, never part of Commit…).
