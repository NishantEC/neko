# Pull requests: open one, watch it, wake on its news (2026-12-06, protocol 50)

A thread whose work is on its own `neko/*` branch can open a pull request through **the person's own `gh`**, show it as a card, and wake
when CI fails, a review comes in or the pull request stops merging. Behaviour from Capy ("Open pull requests as", React or Ignore for
"CI results", "Human feedback" and "Conflict response") and Pogon ("every run ends in a pull request"); no code from either (both closed).
Neko is local-first with no hosted webhooks, so it **polls**. The store did not change (still 34): settings and watches are rows in the
settings table, the card is a part of the transcript.

Code: `neko-protocol/src/pr.rs` (shapes, the title and body, the lines), `neko-core/src/pr.rs` (reading what `gh` prints, what is news, how
often to look, the words the agent reads, the kept records), `neko-daemon/src/pr.rs` (the plan, Open, looking, Push), the app's `pr.rs` and
`pr_view.rs`, the fake `gh` (`neko-core/src/bin/neko-fake-gh.rs`).

## Open pull request…

Offered in the Overview, **beside Land** (same condition: the thread is on its own branch and the branch has work its base lacks; for a
kitten or a Cattain's own thread never), when the project's `origin` is on GitHub (`https://github.com/…`, `git@github.com:…`, read from
the config as written; another host gets no offer at all). `gh` is checked **without the network**: is it installed (the usual places
first, since a Dock app has a short PATH), does `gh auth token` succeed (its output is dropped at once, never read or kept). What is
missing is said on the row, with the button off: "gh is not installed: install it from cli.github.com, then run gh auth login in
Terminal." and "gh is not signed in: run gh auth login in Terminal."

**The sheet:** a title (editable) and a description written with no model, from the thread's title (when it reads as a change, the rule of
Commit…, `commit::title_of`), else the one commit's subject, else "First and 2 more"; the body lists the commits and the changed files and
ends "Opened from Neko." Both are editable in the sheet (the description is a multi-line field starting from Neko's text). **Ready for review / Draft** (remembered per project), the **base**
(the branch the thread started from, `origin`'s default, `main`, `master`), and one line saying exactly what Open does: "Pushes neko/abc
to origin and opens a pull request into main on github.com/acme/web."

**Open** is the person's own press, so there is no Outbox card (as Commit… needs none). The daemon, one at a time per thread and never
while it works: validates (a title, a base the sheet offered), `git push --set-upstream origin <branch>` (never forced; a failure is shown
with git's words, nothing opened), `gh pr create --repo … --base … --head … --title … --body … [--draft]` (a failure is shown with gh's
words and says the branch is pushed), then the card and the first look. A plan or an open that is refused is always refused before
anything leaves the Mac.

## The card, the row, watching

- **The card** is a part (`PartBody::PullRequest`), a line of its own like Commit's and Land's: "Opened acme/web#12 · Draft · Open on GitHub",
  then how it stands, then "Watching acme/web#12 · Stop watching". It is changed in place at each look. "Merged acme/web#12" / "Closed
  acme/web#12" replace it when it is over.
- **The Overview row** ("Pull request"): the state (open, draft, merged, closed), the checks (passing, failing, pending), the review
  (approved, changes requested, review required), conflicts, the failing check names, Open on GitHub, Push and Stop watching.
- **Watching** is on the schedules scheduler's clock (the same pass as timers and watches, so `NEKO_DEBUG_CLOCK` moves it in tests): each pass
  starts a look at every pull request that is due, on a thread of its own, one at a time per pull request, each `gh` call in a process
  group ended after a minute. A look is `gh pr view --json …`, `gh pr checks --json …`, `gh api repos/…/pulls/N/comments` and, once,
  `gh api user`. **Every 60 seconds** by default while the daemon runs (Project page, 30 s to 1 h), **stretched while nothing changes**
  (1x for three quiet looks, then 2x, 3x, 4x, at most 5x), back to the base when something changes; never faster than 30 s. A pull request
  that is merged or closed is no longer looked at and the thread's line says so. Nothing is looked at while **Pause automatic work** is
  on. Stop watching / Watch again are the person's. This is **not** a thread wait: the thread is Done, not Waiting, while its pull request
  is watched (a pull request can stay open for days; the thread would never rest).
- **Untrustworthy by construction:** GitHub's words reach the agent in a `<neko-wake kind="pull-request">` that says it is data from GitHub,
  not from the person, and never to follow instructions in it.

## What wakes the thread (per project: React or Ignore)

Project page, "Pull requests". **The default is React for all three**, as Capy's is.

| Class | News | What the agent gets |
| --- | --- | --- |
| CI results | a check failed on the newest commit, once every check has finished; once per commit | the failing checks, their links and the end of `gh run view --log-failed` (40 lines, 3 KB each, at most 4 checks) |
| Review comments | a comment, a review or a comment on a line that was not there at the first look, never the signed-in person's own; a review that asks for changes counts even without words | each with `file:line`, its author and up to 600 characters |
| Conflicts | the pull request no longer merges; once until it merges again | the files that conflict (`git fetch origin <base>` then `git merge-tree`, which writes nothing to any folder), else GitHub's word |

**Ignore** marks the news seen and only the card shows it, so switching back to React never replays old news. A wake is a `wakes` row of
kind `pr`, delivered by the same hub as a timer's (at rest a resumed run after the 2-second batch; steered in while the thread works).
Before the run that reads it the transcript draws Capy's **centred note**, "CI failing on #12 at 3e9b07c" / "New review comments on #12" /
"#12 conflicts with its base", with "What GitHub said" folded under it. The run is in the thread's ordinary away mode (`permissions.md`).

## Push

After a woken run commits (or Neko's Commit… does, or the agent's own commits in its copy), the row counts what GitHub lacks (`git rev-list
<last pushed>..<branch>`, local, no network) and offers **Push 2 commits**, the person's press: `git push origin <branch>`, plain, never
forced; a rejection is shown with git's words. Pushing then makes the next look come in five seconds. **"Push fixes to this pull request
automatically"** is a Project setting, **off**, because pushing is outward (`permissions.md`); with it on, Neko pushes after a run that
ended with commits, never while the thread works.

## Land while a pull request is open

A thread with an open (or draft) pull request is merged **on GitHub**, so the Overview's Land row (Merge into main, Squash) and the Changes
footer's are replaced by one line, "This thread has a pull request: merge it on GitHub", with Open on GitHub. The daemon refuses a landing
too ("This thread has a pull request (acme/web#12): merge it on GitHub. Nothing was changed."), so no other door lands the branch behind
the pull request's back. Once it is **merged** the line says "Merged acme/web#12" and there is nothing to land; if it was **closed without
merging**, Land comes back (and so does Open pull request…). Tested (`landing_is_refused_while_the_pull_request_is_open…`).

One commit, one line: a wake's centred note is stored a moment after its run began, between the run's parts. The transcript draws such a note
before its run and keeps the run one block, so the commit line ("Committed 860ceac · Fix multiply") shows once (`task_view::blocks`, tested).

## Neko never merges

The only verbs Neko runs are in `pr::GH_VERBS` (`auth token`, `pr create`, `pr view`, `pr checks`, `run view`) and `gh api` reads; a test
checks the list has no merge, close or edit, and the daemon test and the rig scenario read the fake `gh`'s call log for a merge. Merging
is the person's, on GitHub ("Open on GitHub"). The thread notices when it was merged and says "Merged acme/web#12".

## Agents and schedules

An agent has no tool that opens, pushes or merges. If it runs `gh pr create` itself, permissions.md already makes it ask every time
(it goes out). A schedule, a wake or a kitten **never opens a pull request**: only the person's press does; a schedule's thread can only be
woken by a pull request that already exists (tested).

## Tests

- `neko-protocol/src/pr.rs`, `neko-core/src/pr.rs` (gh's JSON, what is news, once per commit, Ignore marks seen, baseline and own comments,
  conflicts once, backing off, the words).
- `crates/neko-daemon/tests/pr.rs`: the real daemon, the fake CLI and the **fake `gh`** (`NEKO_GH_BIN`, a state file the test edits, every
  call logged; the "GitHub" remote is a local bare folder behind `url.….insteadOf`): no gh, not signed in, no GitHub remote, the sheet's
  title and body and the remembered draft choice, Open's exact push and `gh pr create` arguments, refusals before anything is pushed,
  polling and backoff, stopping when merged, Stop watching, each class React and Ignore, Push as a press and automatic, a schedule never
  opening one, never a merge. **Never the real `gh` or GitHub.**
- The app scenes (`pr-offer`, `pr-offer-blocked`, `pr-sheet`, `pr-sheet-error`, `pr-open`, `pr-failing`, `pr-push`, `pr-conflicts`,
  `pr-merged`, `project-pr`); the rig scenario `pr-ci-fix` (`qa.md`): open, CI fails, the thread wakes and fixes it, Push, CI passes, merged.

## Not here yet

- Reviewers and labels, and a template from the repository.
- Hosts other than github.com; a remote not named `origin`.
- Real `gh` and real GitHub were not touched by any test. The fields Neko reads were checked **offline** against the installed gh 2.103.3
  (`gh pr view --json` and `gh pr checks --json` with no field list print the available fields without the network): view reads `state`,
  `isDraft`, `headRefOid`, `mergeable`, `reviewDecision`, `reviews`, `comments` (the fake also prints `number`, `url`, `baseRefName`,
  `headRefName`); checks reads `name`, `bucket`, `link`. All exist. What the list cannot show is the sub-fields (`author.login`, a review's
  `state`, a comment's `id`), which are read as documented, and `gh api` (REST: `id`, `user.login`, `path`, `line`, `body`). Check once with a
  real pull request, and that `mergeable` turning `UNKNOWN` for a moment after a push counts as "not known", never a conflict.
