# The QA rig (2026-11-26)

Scripted runs of the real app against a real daemon, each recorded (video, step pictures, accessibility trees) with a written
verdict. It does not replace the tests: it walks whole journeys the way a person would and keeps the evidence.

## Commands

```text
scripts/qa/run.sh first-task                  one scenario, fake CLI, headless
scripts/qa/run.sh first-task --window         the same in a real window
scripts/qa/run.sh real-smoke --cli real       the installed claude, your own login: real model calls
scripts/qa/all.sh [--window]                  every fake-CLI scenario; one summary.md; non-zero exit on any failure
scripts/qa/all.sh --real [--yes] [--only A,B] every real-CLI scenario (real-*.json); the spend first; a verdict for the commit
scripts/qa/real-gate.sh [--allow-red]         is real QA red for this commit? (install.sh and show.sh run it first)
scripts/qa/fixture.py STREAM NAME             a real run's stream, cleaned, as a replay fixture
NEKO_QA_DROP_SEND=1 scripts/qa/run.sh NAME    the rig's own test: every send is dropped, so its fate check must fail
```

Import scenario: `import-claude-sessions` (two placeholder Claude Code sessions are written into the run's own HOME by the scenario's `setup.claude_sessions`; nothing reads them until the sheet opens; Select all, Import, open one, its mark and run cards, a follow-up's `--resume` with the session's id in the fake CLI's record, Already imported on the second look; headless and in a window; `import.md`).
Pull request scenario: `pr-ci-fix` (the fake `gh` as `$fake_gh` with `NEKO_GH_BIN`, a local folder behind `url.….insteadOf` as the GitHub remote: open, CI fails, the thread wakes and fixes, Push, CI passes, merged elsewhere; `pull-requests.md`).

Own copy scenario: `copy-ready-to-run` (a placeholder JS project, acme-web, with a gitignored `node_modules` and `.env`: the thread's own copy has them cloned, the Overview says so, `node -e "require('tiny')"` works inside the copy, nothing cloned is among its changes; `workspaces.md`, "Ready to run").

`usage` plays the fake CLI's `usage:` script (limit windows and cache figures as Claude Code reports them, and a kitten): the rail's Usage tile (the page, its tile lit; the sidebar's foot meter is gone), the Usage page's bars, tokens, cache-hit rate, cost and the kitten under its thread (`usage.md`).

`recipes` (the Workflow chip, its menu with the three workflows, Build, then review chosen, a task that edits files, then the review run: the Review pass note and "Reviewed: nothing to fix"; `recipes.md`).
`model-costs` runs a thread seven times (default, three on Sonnet, three on Opus), opens the Model menu to read each model's own average and the footnote, and follows Compare to Usage's By model split (`composer.md`).

`busy-provider` plays the fake CLI's `busy` script: the retrying line, the card, Inbox, and Try again ending in a finished run.

Card scenarios (`needs-you.md`, "The drawer"): `pager-keys` (the fake CLI's `askmany` asks three things at once, two questions of Claude Code's own and a request; they are one ask in the drawer, "1 of 3", answered with keys only: digits, ⇧⌘., ⌘↩ twice; the agent's last words say what each answer was) and `pager-next-thread` (⇧⌘. from one thread to the next that needs the person, a plan approved with ⌘↩, a question answered with a digit).

Approvals scenario: `approval-words` (Always allow names its rule, each answer leaves a line, Overview lists Rules in this thread and Remove makes the next request ask again).

Plugins page scenarios: `plugins-list` (the compact list, the Add… menu, the Catalog with no network, a row's own switch, search opening a card), `plugins-remove-leaves-nothing` (Remove names what goes; the secrets file, the kept copies and the removal mark hold nothing after), `plugins-safe-mode` (the app menu's Start Without Plugins through the rig's `menu` step: banner, rows Off, switch inert, leaving) and `plugins-go-back`. The `menu` step runs a menu item's action by its id (`neko_app::menu::action`), since the headless window has no native menu.

The words check, `apps/neko/tests/words.rs`, is a test and not a scenario: it fails when any scene's visible or accessible text says Cattain, captain, crew, subagent, or a raw `task_…` id.

Set `NEKO_TARGET` to your own build cache. Results go to `$NEKO_QA_OUT` (default `/tmp/neko-qa`)
`/<UTC time>-<scenario>[-window][-real]/`: `video.mp4`, `steps/NN-name.png`, `tree/NN-name.json`, `log.txt` (driver, daemon,
app, ffmpeg; home shown as `~`), `result.json` and `report.md`. The scripts refuse an output folder inside the repository. Each
run waits for `~/.agents/bin/machine-ok` to say OK, makes a temporary folder (data, a HOME of its own for the fake, the scenario's
folders), starts a real `neko-daemon` there, and afterwards checks that every process it started is gone (by the PIDs it recorded,
and anything still running from its folder) and removes the folder. Anything left is stopped by PID and fails the run.
## Checks of words: honest by construction

A check never passes by being loosened. On 2026-11-28 `real-crew` was committed with `"has": "rew checked"` after a failed run
(the agent had written "Crew checked"), and no run followed. Now:

- A check of words (`sh`, `file`) takes `has` (exactly, case and all), `has_i` (ignoring case, said outright), `is` (the whole
  output), `matches` (a pattern) and `lacks` (must not hold). Every key given must hold, and the reason names each one that does not
  (`apps/neko/examples/qa/text.rs`).
- Selectors take `text_i` and `name_i` (ignoring case) and `matches` (a pattern on the text, label or description) besides `text`,
  `label`, `label_is` and `name`.
- `matches` is a small pattern language written for the rig (`qa/pattern.rs`, no new dependency): `.`, `[a-z]`, `[^…]`, `\d \w
  \s`, `* + ? {n} {n,} {n,m}`, `^ $`, `( … )` and `a|b`, `(?i)` at the start for any case. A pattern is found anywhere unless anchored.
- `all` tries every sub-check and reports each that fails ("2 of 3 checks fail:" and one line each), in a window run too. The
  report has a **What failed** section with every failing step and each failing sub-check on a line of its own; `all.sh`'s summary
  lists every failure of a run, not the first.
- `apps/neko/tests/qa_rig.rs` (in the gate) reads every scenario the way the rig does and refuses: a key the rig does not read in an
  `sh` or `file` check (it would pass unchecked), a pattern that does not compile, a real-CLI scenario not named `real-…`, and a
  check whose words are cut out of the middle of words the scenario typed (`"rew checked"` for "crew checked": say `has_i`, or
  check the whole words). It found four more cut checks (`cats`, `cattain-files` twice, `cat-rules-cannot-skip-checks`); they now
  check the whole line. Loosening a check is a change like any other: rerun the scenario and keep the run.

## Every send has a fate

The two `real-make-cattain` failures sat for 240 seconds with no run and no queued row before the step timed out. Now every send in
a headless journey must end visibly **within 5 seconds**, or the step fails with "no run or queued row 5 s after send". A send is
Return (or ⌘/⌥Return, not ⇧Return) with a composer focused (`composer-input`, `reply-input`), a click on a composer's Send button
(not Stop), or a folder sent to at once (`choose-folder` with `send`). Its fate, read from the daemon and the app:

- **answered**: a thread was started with the words (`list_tasks`), or a run has them as the person's part (`get_transcript`);
- **queued or steered**: they wait above the composer (`queued`, either kind);
- **refused with words**: the app shows a refusal, or a new line under the composer, or holds them until the daemon is up.

The words are compared with white space folded. `"fate": false` (with a `why`) says a step's Return is not a send to check;
`"fate_within": N` gives a slow one longer. `NEKO_QA_DROP_SEND=1` makes the rig drop every send on purpose (the key never reaches
the app): `first-task` then fails at its send 5.8 s later with "no run or queued row 5 s after send" (measured 2026-11-29). Window
runs replay a script on the wall clock and are not checked this way yet; the headless form of every journey is.

## The real-CLI gate

The fake CLI is Neko's own, so a green fake run proves only that Neko agrees with itself. Three shipped flows were red on the real
Claude Code (2026-11-28: `real-crew`, `real-make-cattain` twice, `real-kittens-own-copy` twice) and nothing stopped a publish.

- `scripts/qa/all.sh --real` runs every `real-*.json` on the cheapest model (`NEKO_QA_MODEL`, default `haiku`). It first prints
  each scenario's estimate (its `"spend": {"usd", "minutes"}`, else $0.05 and 5 minutes; measured runs cost $0.005 to $0.05) and
  the total, and runs only with `--yes` or `NEKO_QA_SPEND_OK=1` (or a `y` at a terminal): **the spend needs the owner's OK**.
  `--only real-crew,real-make-cattain` reruns some.
- It warns when `claude --version` differs from the version Neko's stream mapping was last measured on
  (`tests/fixtures/real/claude-version.txt`, 2.1.331), and keeps every run's stream-json (below).
- It writes the verdict for the commit to `$NEKO_QA_VERDICTS/<UTC time>-<commit>/` (default
  `~/Library/Application Support/neko-qa/verdicts`): `verdict.json` (commit, each scenario's result and failures, cost, model,
  drift, whether it was complete) and `summary.md`. A tree with changes not committed writes `…-dirty`, which is not counted.
- `scripts/qa/real-gate.sh` decides: each scenario's result from the nearest commit that ran it, walking back from HEAD to the
  last complete run. Any red one stops it with **"real QA is red for <sha>"** and the failing steps, exit 1. A red verdict so stays
  red for every later commit until a run is green again. No verdict at all is a warning, not a stop.
- `scripts/install.sh` and `scripts/show.sh` run the gate first and stop on red; `--allow-red` goes on and says so (say why when
  you use it). Whatever else a publish does, it goes through one of them.
- The first full real run, and every later one, needs the owner's OK for the spend.

### The real scenarios

| Scenario | What only the real CLI can show | Proves |
| --- | --- | --- |
| `real-smoke` | one tiny thread in Ask, a file written, a follow-up | the basic loop |
| `real-steer` | a steer read mid-turn | the composer |
| `real-core-loop` | ask, steer, approve each step, review, undo, redo, commit, land (Squash), in a temp copy of a small repo | the whole core loop (audit 2026-11-30) |
| `real-questions`, `real-timer`, `real-kittens`, `real-kittens-own-copy`, `real-cattain`, `real-make-cattain`, `real-crew` | Neko's MCP tools used as told | S9 to S13 |
| `real-ask-mode` | a Bash and an edit of `.claude/settings.json` in Ask: 2 request cards, each Allow once, and at each card the step has not happened yet (0 silent edits) | roast batch 2: protected paths ask |
| `real-hook-deny` | a denied command never runs, shows Denied, the run ends with words, nothing else tried | the hook's deny |
| `real-nested-task` | a Claude Code Task subagent working 5.5 minutes (sleep 330, Bash timeout 600000): Done, not stopped for silence | roast batch 1: nested lines are alive |
| `real-long-bash` | `sleep 400` with timeout 600000: done, not stalled; then Stop ends a run quickly and a follow-up resumes | roast batch 1: an open tool is never stalled |
| `real-permissions` | in Ask, a hook script in `.claude/hooks/` asks in the destructive form with no Always and is denied; a kitten's `env` holds no `NEKO_MCP_SECRET` | roast batch 2: protected paths, the MCP secret |
| `real-model-chip` | Haiku chosen on the Model chip; the second run reports haiku. Written, not yet run (the spend needs the owner's OK) | S15a: the chip reaches the real CLI |
| `real-plan-mode` | ExitPlanMode reaches the person as a request, counted in Inbox, nothing written before it is allowed | roast batch 2: ExitPlanMode is not internal |
| `real-project-mcp` | a temp project with a `.mcp.json` (the fake MCP server); its card allowed; a real thread in the project names the MCP servers it was given and the reply has the project's server, so the real CLI's init listed it with `--strict-mcp-config` on. Written, not yet run (real model calls) | project MCP servers |
| `real-email` | a real Gmail account with an app password: Check, a read, a send that waits for Send, Remove. Written for the owner (`cli: manual`), not run | Lane B2: Email |
| `real-browser` | the installed Chrome started on a profile of its own and driven over CDP by a real agent; the tab shows the real page. Written, not yet run (real Chrome, real model calls) | Lane D: the browser plugin |
| `real-resume-missing` | the CLI's record of the conversation removed (this run's session file only); the follow-up is answered in a fresh session | roast batch 3: a lost session starts fresh |

`real-long-bash` and `real-permissions` were written and run by the coordinator with roast batches 1 and 2. The other five new ones
(`real-ask-mode`, `real-hook-deny`, `real-nested-task`, `real-plan-mode`, `real-resume-missing`, 2026-11-29) are written and checked
by `qa_rig.rs`, **not yet run**: they wait for the batches they prove and for the owner's OK to spend. Their selectors follow the
fake scenarios of the same screens (`ask-mode`, `needs-you`).

## Replay fixtures

`all.sh --real` sets `NEKO_QA_RECORD=1`: the daemon's `claude` is then `scripts/qa/claude-record.sh`, which runs the real CLI as
the same process (exec) with every argument and keeps a copy of its stdout in the run's folder (`streams/`). Nothing else changes.

`scripts/qa/fixture.py <stream> <name>` cleans one into `tests/fixtures/real/<name>.jsonl`: this Mac's home, user name and
temporary folders become placeholders, e-mail addresses `asha@example.com`, and the init line's lists of the person's own commands,
agents, skills, plugins and MCP servers are emptied. `NEKO_BLESS=1 cargo test -p neko-core --test replay` writes `<name>.said`,
what the stream mapper makes of it; read both before committing. `crates/neko-core/tests/replay.rs` (in the gate) replays every
fixture through the mapper and compares, and holds every stream to facts any real stream has (all lines JSON, no noise, one turn
end per `result`, a session id from the init line), and holds the fixtures to the placeholders. **None is recorded yet**: the first
`all.sh --real` run gives them (the acceptance is at least three).

## Temporary folders

Tests and the rig remove what they make, pass or fail. `tests/support/scratch.rs`, shared by the three test suites, removes every
folder made or named through it when the test binary ends; guards remove theirs on drop; a failing test's folders are kept and
their paths printed ("kept the test folder …"); `NEKO_KEEP_TEST_DIRS=1` keeps them all. On 2026-11-28 the user temporary folder
held 1,308 `neko*` folders (5.7 GB): a fake HOME per core test binary, daemon test folders kept for a second daemon and never
removed, and the startup tests' shared HOME. The rig's work folder is removed by `run.sh`, which fails a run that leaves anything.

Processes follow the same rule (`run-guard.md`, "Test daemons"). `run.sh` runs the driver in the background and waits, with a trap on
EXIT, INT and TERM: the driver gets SIGTERM (SIGKILL after ten seconds), then every PID in `.pids` and anything still running from
the work folder is stopped and reported ("LEFT BEHIND"). The rig starts its daemon with `--exit-with-parent <rig pid>`, so even a
rig killed by SIGKILL leaves none, and a window run's app passes its own PID to the daemon it starts. `all.sh` ends by running
`scripts/stray-daemons.sh`, which fails the run naming any test daemon left with no parent.

`checks-fix` (checks, `checks.md`): acme-api's page lists `make test` read from its Makefile with checks off and why; the person turns them on; a thread's check fails (card "1 of 1 failed"), Neko sends the failure back (a note, never as the person's words), the agent fixes it and the second card says "Check passed · Try 2 of 3".

## The schedules scenarios

`rounds` makes a schedule from the Schedules page (mochi, acme-api, Run now only), runs it now, checks the task is mochi's in acme-api and
says where it came from, opens the history, switches the schedule off and removes it (the task stays). `rounds-due` starts the daemon
with `NEKO_DEBUG_CLOCK=1` and moves the scheduler's clock with the `clock` step (`{"do": "clock", "minutes": 361}`, which sends
`debug_clock`): the schedule starts by itself and its step waits in Inbox (ask mode); the next time is skipped with its reason;
pause all holds the third; after the request is denied a later time makes a second task. The step works only against a debug
daemon started with that variable; a release daemon refuses it (`rounds.md`).

## The catch up scenarios

`briefing` makes a schedule (every day, a minute from now, so the daemon is started with `TZ=UTC` and the step's words say `{{utc+1}}`, the UTC time N minutes from now), a task that finishes and one that waits on a request (ask mode), waits for the schedule to start by itself, opens the Catch up (⌘4) and checks its sections and the first sentence of each answer, answers the request from the page, marks it read with ⌘↩, checks "You're caught up" and that New thread's Catch up line is gone, then finishes a new task and checks the line comes back. `briefing-morning` sets the morning time three hours ahead in Settings ▸ Catch up, moves the scheduler's clock past it (`clock`) and checks one notification, "Your catch up: 1 finished, 1 waiting for you", in the notification log, none more when the clock moves on the same day, and the same counts on the page. Headless runs have no system to post to: the driver gives the app a poster that writes to the run's `notify.jsonl` in the form the window runs' log has, so `notified`, `withdrawn` and `posts` (`{max, titled}`: only the posts whose title starts so) are checked the same way in both.

`briefing-digest` (S14, headless, 1300 × 860): miso and mochi each write their DIGEST.md in their own threads (the fake CLI's `write`
step; `\n` in its text is a new line); the Catch up's cats section has both blocks, each led by its face, quotes miso's Inbox
and New lines, leaves mochi's "Nothing." out, and has no finished row for either cat's turn. After Mark as read only miso writes
again: the Catch up shows miso's block alone, with its new lines, and nothing of mochi's.

`notify-words` (S14, headless, with `NEKO_FAKE_ON_CREW` set to an `ask_person` step): miso starts one clowder thread, which finishes; miso
hears it, rewrites its digest and tags the person. The notification log has exactly one post, "miso asks" with "Merge acme#12?" and a
reply field, and none titled "Fix login": a clowder thread finishing posts nothing, and miso's own turns post no Done.

## The sidebar scenarios

The driver has no window to focus, so Neko is never "in front" there; it sets `App::read_unfronted` so the thread in view is read as its words arrive, as it is in a real window that is in front. A real window behind another app leaves what arrives unread (`tests/threads.rs`). The driver also reads the saved grouping, as the real window does.

Headless only (they use the driver's `order` check: the named elements are on screen from top to bottom in that order).

The sidebar is option E (`app-shell.md`, "The sidebar"): a thread is a row in Home's Threads (`top-<id>`, in `side-threads-list`) and
in its project's card (`thread-<id>`, in `ws-<id>-list`, the card a `group` named for the project), so a selector that means one list
says `in`. A row's description says its state with a capital ("Unread", "Inbox: …", "Working", "Waiting · …", "Pinned"). A thread
in a project is started from the card's name (`Open <project>`, the Project page) and its New thread in this project; a thread's menu
and a project's menu open with the driver's `right-click` step. Snoozed, put away and archived threads are counted in Home's quiet line
under the cards (`side-rest`, "1 snoozed · 1 put away"), which a press opens (`rest-<id>` rows); Search's "Show archived threads" opens
it too. The driver's `add-workspace` presses the sidebar's Add project… while Home shows it (no project yet), else asks for the folder
panel as Settings ▸ Projects' Add project… does, without opening Settings; `right-click` is a secondary press at the element's centre.

`sidebar-threads` adds two projects, makes a thread that ends with a question and a newer one in acme-api and a slow one in mochi-notes,
opens the first while the slow one streams, and checks Home's Threads order (the thread that needs the person, then the working one,
then the finished one though it is newer), each thread in its project's card (acme-api before mochi-notes, no card for No project while
nothing is open in it), that the streaming thread is unread (its row says so) and working, and that opening it reads it and it stays read
while it streams. `sidebar-status` switches Settings to ask mode and makes, in acme-api, a finished thread, a thread that crashes (marked
unread from its menu, a right-click, while another thread is open, so it needs the person: Stopped unexpectedly), one that waits on a
request and one that works; it checks each row's words, Home's order (what needs the person, the working thread, the rest), that a
thread that finishes while another works does not move the working row in its card even after the working thread streams on, and that
opening the failed thread clears Failed. `sidebar-home-threads` (it was `sidebar-group-none`, View ▸ Group by None, gone with the list
sidebar) checks Home's Threads is one list across projects, newest activity first, each row naming its project, each thread also in its
project's card, the same after a quit and relaunch.

## The plugin scenarios

Both start the daemon (a debug build) with `NEKO_FAKE_RECORD` (what the fake CLI was given, including each `--mcp-config` file's content,
read at start because Neko removes the file when the run ends) and `NEKO_SECRETS_FILE` (a file store for plugin secrets, so no run touches
the login keychain; a release daemon ignores it). A scenario names the fake MCP server as `$fake_mcp`; the `add-plugin-folder` step sends
`add_plugin_folder` to the daemon (the app's folder panel is covered by the app's own tests).

`plugins` pastes an `mcpServers` block with the fake server and a secret into Settings ▸ Plugins (⌘, then the Plugins page), checks the
plugin waits and shows in Inbox (⌘2) as a plug with exactly what will run and the names it is handed, no value on screen, approves it,
Tests it (Connected: 3 tools), changes the secret (the new value reaches the test store and is never shown), runs a task whose fake CLI
calls `mcp__acme-docs__search` (the request in Inbox names the plugin; Allow; the step reads "acme-docs · search"), and checks the
recorded config had the server with the secret in `env`, that Claude Code was given `--mcp-config`, that no file is left in
`plugins-run/` after the run, and that no secret is anywhere in the data folder.

`project-page` makes a schedule of mochi's in acme-api and a thread that works there; the project's name in the sidebar opens its page, and the working thread and the napping cat (until the schedule's next time) are under Working; when the run finishes the thread leaves Working and stays under Threads. `project-brings` opens the page from ⌘K and reads Skills: 2 (from .claude/skills), CLAUDE.md: yes, MCP servers: 1 (0 approved, 1 waiting), then approves the server in Settings and the page says 1 (1 approved). `project-mcp-approve` adds two folders as projects, one with a `.mcp.json` (the fake MCP server, handed `GH_TOKEN` and `REGION`): one card for the project shows the exact command and the variable names and not the value, Allow all approves, a thread in that project gets the server and a thread in the other project does not. `project-mcp-changed` edits the entry by hand: the next thread does not get the server, Inbox asks again with what changed, Allow all brings it back. `plugins-card` adds a format 2 plugin folder and reads its card in Inbox (what it can touch, do, spend and send, its files, what Neko cannot promise). `plugins-file-changed` edits only a listed file of an approved format 2 plugin: Inbox asks again naming the file, the next thread does not get the server, approving brings it back.

`plugins-changed` adds a plugin folder and approves it, runs a task that gets the server, then edits the folder's `neko-plugin.json` by hand
(`run` step): Inbox asks again showing the change, the next task does not get the server (its tool fails at once and nothing asks),
approving the new manifest brings it back and the third task's server has the changed argument.

## The Email scenarios

All four start the daemon (a debug build) with `NEKO_EMAIL_FAKE=1`: a fake IMAP and SMTP server in the daemon stands in for every mail
server (`email.md`), the log is `data/email-fake.log` and each delivered message is `data/email-fake-sent/NNN.eml`. `email-off-by-default`:
Email is Off, nothing connected, no password; the switch shows Gmail's servers and asks for an address. `email-check-login`: a wrong
password says the login was not accepted, the right one says both logins work, and the password is in the secrets file and no other
file. `email-search-read`: mochi is ticked in the card, her thread searches and reads (the attachment is listed) and the fake saw no
write attempt. `email-send-is-a-draft`: a send waits as a card with To, Cc, Subject and Text, Send after an edit delivers exactly the
edited words, Skip delivers nothing and the ledger has one line. `real-email` is written for the owner and not run.

## The browser scenarios

All three start the daemon (a debug build) with `NEKO_BROWSER_FAKE=1`, so a fake CDP server stands in for Chrome and no real browser is
started (`browser.md`); the launch log is `data/browser-fake.log`. `browser-off-by-default`: Settings > Plugins lists the Browser as Off,
nothing is launched and no profile folder exists; the switch turns it on and the card names Fake Chrome, still nothing launched.
`browser-take-over`: with the plugin on and Full access, the fake CLI opens example.com and reads it; the thread's Browser tab shows the
title and a picture; Take over logs `launch headed` and the tab says You have it with I'm done; I'm done logs `stop headed`, Take over
is offered again and the profile's sign-in file is still there. `browser-remove`: after a run made one profile, Remove names "the
profile of 1 cat", and Remove and delete leaves no `data/browser` and the plugin Off. `browser-pick` (pointing: the frozen page, arrow keys to the Sign in link, Return makes the chip `Element: a#signin`, Escape adds none, the sent message shows the quoted block). `scripts/qa/browser-real.sh` is **not a scenario and not in the gate**: it runs `browser_real.rs` against the machine's shared headless Chrome (a debug daemon with `NEKO_BROWSER_CDP_URL`, a placeholder server by PID, the lease released after; `browser.md`, "Proved against a real Chrome"). `real-browser` (real CLI and real Chrome, written,
not run, waits for the owner's OK) opens example.com for real and checks the tab and a profile folder.

## The Telegram scenarios

They start the daemon (a debug build) with `NEKO_TELEGRAM_FAKE=1`, a fixed pairing code and the secrets file in the run's folder, so a fake Bot
API in the daemon stands in for Telegram (`channels.md`); a `run` step reaches it with curl (`data/telegram-fake.addr`) and every call
the bot made is in `data/telegram-fake.log`. `telegram-off-by-default`: the card is Off, nothing started and no token kept; the switch asks
for a token. `telegram-pair`: a typed token, the code, the token in the secrets file and in no file of the data folder, the code from a
chat pairs it. `telegram-allow-from-chat`: a request reaches the chat with Allow once and Deny, and the press there clears it in the app's
Inbox and edits the chat's message. `telegram-stranger-dropped`: another chat is counted and never answered. `telegram-outbox-draft`: with a sending plugin approved, a draft card reaches the chat only as "Open Neko to answer this", with no button and none of its words or address; a press and a reply do nothing, nothing is sent and the draft still waits in the app. `real-telegram` (cli
`manual`) is the owner's written check with a phone and a real bot; no script runs it.

## The kitten scenarios

All four start the daemon with `NEKO_FAKE_RECORD` and use the fake CLI's `[fake:delegate]` script: the steps after the tag, one line apart by ` ; `, are played through Neko's real MCP server (`start_subagent`, `poll N`), and each kitten's own words pick its script (`[fake:long:4]` streams four seconds, `[fake:slow]` runs until stopped).

`subagents-wake`: a thread starts two kittens and ends its turn. Two cards appear; the thread's row says two kittens work and that it is waiting; the conversation ends on "Waiting on Kitten 1 and Kitten 2" with a link each; the sidebar has one row. Both reports wake the thread once: two notes ("Woken by Kitten N · done"), final words reading both, the thread Done, no waiting line left. The record has exactly one `--resume` start and one message holding two `<neko-wake>` reports.

`subagents-stop`: two kittens that run until stopped. The composer of the waiting thread offers Stop; one press ends both kittens and the thread within seconds, nothing is waited on, an opened kitten says it stopped and has no Stop, and no resumed run was started. The rig's end check proves no process is left.

`subagents-restart`: one kitten that runs until stopped; the app quits, the daemon stops, both start again. The kitten reads Interrupted with its words kept, the thread is woken by "Woken by Kitten 1 · interrupted", ends Done, and the record's wake message says `status="interrupted"`.

`subagents-own-copy`: in a git project the thread starts two kittens with `placement: own_copy`; each card reads "Own copy · branch neko/…"; both write a file and commit, the thread is woken, merges both branches (the fake runs `NEKO_FAKE_WAKE_SH`, a squash merge for each branch a report names) and ends. Both branches and both copies exist, each branch has its own file, the merge is the thread's own run's change ("Changed 2 files"), the person's checkout is untouched (`git_same`), and Undo on the thread's run leaves every kitten branch's commit and both copies alone. `subagents-stacked`: Kitten 2 `after` 1, both in a copy of their own, Kitten 1 busy a few seconds; Kitten 2's card says Queued and "After Kitten 1" while Kitten 1 works, then it runs from Kitten 1's branch (it is a descendant, it holds `a.txt`). `subagents-drafts`: a draft's card has its prompt, Start and Discard and the thread does not wait; the prompt is replaced (click in the box, ⌘A, type), Start runs it, and the record shows the kitten read the edited words and never the original. `subagents-limits`: five kittens; three Working and two Queued, the row and the activity bar say "3 kittens working, 2 waiting their turn", then all five run and report. `subagents-depth`: three levels (1, 1.1, 1.1.1) nest in Overview; the record of what each run was offered (`tools LABEL` steps) shows `start_subagent` at depths 0 to 2 and not at 3, where the attempt fails with "No such tool available". The fake CLI's new steps (`write`, `sh`, `tools LABEL`, the `steps` tag, `NEKO_FAKE_WAKE_SH`) are in its header. Fake daemons in the rig start with `NEKO_HEAT=ok`.

`question-answered-by-parent`: Kitten 1 asks its parent with `ask_parent`; the thread is woken ("Kitten 1 has a question"), the fake parent answers with `message_subagent` (`NEKO_FAKE_ON_QUESTION=1=answer:…`), "Claude answered Kitten 1" shows, the kitten resumes and reports, the thread never needs the person; the record has one `kind="question"` wake and the kitten read the answer once. `question-to-person`: the fake parent passes the question up (`1=up`, `ask_person` naming the kitten); the thread needs the person and ends on "Kitten 1 asks (via Claude)", the card says "Asks you (via Claude): …", Inbox leads with the same words; the answer typed in Inbox resumes the thread, which passes it down, and the kitten reads it. `subagent-request`: asking before risky steps, Kitten 1's command goes straight to Inbox as "Kitten 1 asks" in the thread's title; the thread's tools (`tools d0`) hold nothing that answers a request; Allow once there lets the kitten go on and its report wakes the thread. The fake's `NEKO_FAKE_ON_QUESTION` is in its header.

`subagents-poll`: one kitten that runs until stopped, then twenty calls of the `subagents` tool. The record has twenty MCP calls, each under a second, so the tool never blocks; the thread ends its turn at once and waits; Stop ends it.

The band of a kitten is a row (key `band-title`, its name the whole breadcrumb), so selectors for it use `label` or `name`, not `text`; the thread's final words are matched on "I read 2" because Markdown isolates the "(s)".

## The composer scenarios

Headless, with `NEKO_FAKE_RECORD`; they use the fake CLI's `work` script (`work:SECS:step=MS`: a step per message, a user message that
arrives is folded into the running turn and read at the next step, as the real CLI does, so one result ends the run; an interrupt ends the turn) and check what reached the CLI by counting lines of the record
(`"stdin":{"message"` is a user message; `"subtype":"interrupt"` the interrupt; `resume` a resumed start).

`steer`: Return while the thread works. The row "Steered, waiting to be read: …" has no actions, goes when the next step reads it, the
agent's words say it read the message, and the record has two user messages and one start (one process took both). The fake folds the
steer into the running turn (one result for both), so the thread must end by itself, shortly after the work, and the record shows the CLI
was started with `--replay-user-messages`: a run waiting for a second result would sit at Working and fail the scenario's last wait.
`queue`: ⌥Return twice. Two Queued rows with Send now, Edit and Discard; the record still has only the first words; Discard drops the
second; when the turn ends the first starts a resumed run ("You said: Second message"), nothing waits, the discarded one never ran
(two user messages, one resume). `interrupt`: ⇧⌘Return with new words. The CLI's interrupt request is in the record (once), the first
run folds as "Interrupted after 2s", the new words run at once and the thread ends done in the same conversation (one resume), long before
the job's 120 seconds. Typing the words first shows the mode chip and the key hints (`07-typed.png`).

The same three are checked without the app, against the real daemon, in `crates/neko-daemon/tests/composer.rs` (steer, queue order and
Discard, interrupt, a CLI that does not hear the interrupt, a second interrupt, Stop holding the queue, Send now, a restart, every mode
at rest).

## The New thread scenarios

Headless. Two driver steps serve them. `daemon` sends a request (JSON) straight to the daemon; `save_as` keeps a schedule or task id
usable later as `$name`, and `expect_error` expects the refusal. `choose-folder` with `"send": true` presses Return at once, before a
frame has heard the daemon, which is the folder race (`threads.md`).

`new-thread`: the start screen (headline, composer, Project chip), choosing a folder, a thread started in that project, then the
folder-race step: Add folder… and Return at once must start the thread in the new project, not in No project. `new-thread-background`:
⌥⌘Return twice; the screen stays, the box is empty with the keyboard in it, "Started <title>" shows, and both threads run.
`new-thread-in-folder`: a git project shows the chips; In the folder makes no worktree and no `neko/` branch and leaves the checkout
unchanged. `no-cat`: a thread's recorded arguments have no `<neko-cat>` block (the kitten paragraph is still appended, so the
check is "no neko-cat", not "no `--append-system-prompt`").

Changed to the new truth: `cats.json` is cut to the cats' own lifecycle (rules saved, New cat…, Retire asks, Bring back);
`cat-rules-cannot-skip-checks` gets its miso task from a schedule run now, since nothing assigns a cat; `real-smoke` lost its cat steps
(never run it unasked: it spends money).

## The put away scenarios (S8)

Headless, in No project, threads made with the `daemon` step (`create_task`, kept with `save_as`). A thread that has said its words is not
yet a thread at rest (its run is still ending), so each scenario waits for "Worked for" or for the row to stop saying "working" before it
puts away or archives: a thread that works is refused, correctly.

`settle-undo`: two finished threads; ⌘⇧S puts away the open one: a toast (a polite `status` named Put away) with Undo, the thread out of the
lists and still open, Home's quiet line saying 1 put away; ⌘Z takes it back (no quiet line, no toast, newest above the older);
put away again the toast goes by itself after the kit's 8 seconds and the quiet line stays; pressing it lists the thread as a row; ⌘⇧S brings
the thread back with no toast. `auto-settle` starts the daemon with `NEKO_DEBUG_CLOCK=1`: an idle thread, a pinned one and one that ends with a
question; the clock moves on eight days (`clock`, 11520 minutes): the idle one is put away (1 put away), the pinned one stays pinned and leads
its card, the asking one stays listed and is still waiting for you. `snooze-settle-unread` (debug clock): Alpha is snoozed until later today (a `snooze_task` request), leaves the lists and the quiet line says 1 snoozed; 200 minutes on it is back, first, "Back from snooze", no quiet line; Beta is opened and put away with ⇧⌘S (1 put away); ⌥⇧⌘↓ opens Alpha, then Gamma, then says Nothing unread. `shortcuts-change`: Settings ▸ Shortcuts is narrowed to "next unread", Edit on Next unread waits ("Press the new key"), ⌃⌘J becomes its key (the row is marked changed, with Reset); ⌥⇧⌘↓ then opens nothing and ⌃⌘J opens an unread thread; back in Settings, Reset clears the mark, ⌃⌘J does nothing and ⌥⇧⌘↓ opens an unread thread again. `archive-wake`: Archive from a row's menu (a right-click; toast, the row leaves, nothing counts it);
Search's "Show archived threads" opens Home's quiet line with "1 archived" and the thread as a row; opening it and sending a message runs it
again (a second "Worked for"), the quiet line goes and the thread is a row of its card. Two driver facts: a checked menu item has the role `menuitemcheckbox`, and a
`create_task` thread's title includes its `[fake:…]` tag.

`pane-overview` waits, in its step 6, for Overview to say "5 files changed" with five files, not only for the run card's buttons: the card's
Review and Undo appear when the run's end checkpoint is written, a moment before Overview has asked again and been answered, and the old
`assert` straight after could see Overview as it was while the run was still writing (it failed once with 2 files, passed on rerun). The app
now asks for the overview again at that moment (`App::pane_run_changed`, when a run's undo is ready, not only when its status is done). The
check is the same, only waited for; 14 reruns, 8 of them with the machine loaded, passed. The race was not seen again, so the cause is the
one described, not one reproduced.

## The timers and watches scenarios (S13)

Headless, the daemon started with `NEKO_DEBUG_CLOCK=1`, `NEKO_FAKE_RECORD` and `NEKO_WAKE_BATCH_MS=300`; the thread is made with the
`daemon` step and its words call Neko's tools through the fake's `[fake:mcp]` script. Runs are counted with `grep -o '"argv"' | wc -l`
(two processes can write one line of the record each at nearly the same moment), and the wake run is waited for by its answer ("I read
1"), not by its note, which appears when the run begins, before its process writes anything.

`timer-wake`: `wake_me` after 2 hours; the row and the waiting line say "Napping until …", one quiet line with Stop the timer stands above
the composer; an hour on nothing runs; 121 minutes on the thread is woken once (one `--resume`, one `<neko-wake kind="timer">` with its
note) and "Woken by its timer" stands before the run. `watch-file`: `watch_files` on `build.log`; a `run` step touches the file in the
thread's folder (read from the store) after the agent's own run; one wake (`kind="watch"`), "Woken by a change to build.log", and the
thread rests on the watch again; Stop watching ends it, a second change wakes nothing and the store says `stopped`. `pause-automatic`:
a timer for 30 minutes on, Pause automatic work on the Schedules page (the band names schedules, timers and watches), the clock past it: no run,
the store has it `skipped` with `wait_skipped`, the thread says "Not woken at …: automatic work was paused.", and resuming starts nothing.
`round-standing`: the New schedule panel starts with No cat; choosing miso offers Post in miso's own thread, which hides the project; the
card says "miso · in its own thread"; Run now and Open miso's thread show the words "From the schedule Morning check" and miso's run reading
them in a `<neko-wake kind="round">`; no thread of the schedule's own is made.

Changed to the new truth: `rounds-due` and the other schedule scenarios choose mochi in the cat picker as before (the panel now starts on No
cat, which they never relied on).

## How it drives and records

- **Headless (default).** `apps/neko/examples/neko-qa.rs` builds the real app (`neko_app::app()`: its view, state, keys, `poll`
  and link) in Rune's headless runtime, the same one the end-to-end test uses, connected to the daemon. Rune's own `--script`
  replays on a virtual clock and cannot wait for a daemon or a CLI, so the driver steps the scenario itself: each frame advances on
  the wall clock; a wait polls its condition every frame up to its deadline. Every frame is rendered on the GPU
  (`Renderer::render_runtime_to_offscreen`) and streamed into ffmpeg at 8 fps; pictures are 2x PNGs; trees are
  `Runtime::accessibility_json`. Clicks land on the centre of the element's visible part after it stops moving; keys go through
  `Runtime::key`. The prefs live in the run's folder (`RUNE_DIRS_ROOT`), so a quit and relaunch keeps folds and choices.
- **The folder panel.** It cannot open headless. Rune's headless runtime holds the app's own request for it and
  `Runtime::resolve_file_dialog` answers it, so "Add workspace…" and the Project chip's "Add folder…" run the app's own code with the path
  (`add-workspace`, `choose-folder`). In a window the panel would take focus, so those folders are added before launch with the
  daemon's `add_workspace` request, and a chosen one is written as the composer's last choice in the run's prefs.
- **`--window`.** `run.sh` builds a development bundle with `scripts/build-app.sh --dev "$NEKO_TARGET/qa-bundle"` (never the
  owner's `bundle-dev`) and renames it `Neko QA.app`, so its Dock item reads "Neko QA" and is found by that label (the owner's
  copies read "Neko" or "Neko Dev"). Only a bundle gets notifications, the Dock badge, the link and a proper Dock item. It is
  started with `open -n` and `--env` for `RUNE_DIRS_ROOT`, `NEKO_DATA_DIR` and `NEKO_NOTIFY_LOG` in the run's folder; its PID is
  found by the exact path of its executable and it is stopped by that PID. Only scenarios that need it (`"bundle": true`:
  notifications, the badge, links) use the bundle; `NEKO_QA_ALL_BUNDLE=1` forces it for every window run. The others run the bare
  binary, hard-linked as `neko-qa-win` (its own Dock item), because under a window script the bundle's accessibility tree read
  empty through System Events even with the window active (2026-11-26, cause not found). The owner's copy and data are never
  touched.
- **Active, not inactive.** Window runs open the window active (it takes focus while the run lasts), because that is how a person,
  and VoiceOver, uses it: an inactive window's accessibility tree does not follow its changes (below). Only a scenario that needs
  Neko not in front (`"inactive": true`, the notifications scenario) opens it with `RUNE_OPEN_INACTIVE` and `open -g`, and checks
  it took no focus; that scenario answers by keyboard, never by reading the tree. The
  scenario becomes a `--window-script` that Rune replays on the wall clock (typing, keys, taps on fixed keys). Waits become pauses.
  Script marks tell the driver to capture the window (`screencapture -l`, that window only, even behind others), to check an
  expectation by what the window says to assistive technology (`scripts/qa/ax-texts.js`), or to press a control whose key is made
  at run time by its accessible name (`scripts/qa/ax-press.js`, AXPress: no pointer, no focus). The video is the window's captures
  at 2 fps, never a screen rectangle. At the end the Dock menu is read once (`dock-menu.applescript`) and must have Quit and not
  "Application Not Responding"; the launch time and Rune's first-frame time go in the report.
- **CLI.** `--cli fake` runs `neko-fake-claude` with a HOME of the run's own and a short PATH, free and deterministic. `--cli real`
  runs the installed `claude` with the person's environment minus `CLAUDE*`, `NEKO_*` and `ANTHROPIC_API_KEY`, and
  `NEKO_CLAUDE_MODEL` (`NEKO_QA_MODEL`, default `haiku`) so it asks for the cheapest model; tokens and the reported cost go in
  `result.json`. Real runs may touch only the scenario's temporary folder. Claude Code still keeps its own session files under the
  person's `~/.claude`, as any run does.

- **Notifications and the badge.** With `NEKO_NOTIFY_LOG` set, the app appends one JSON line per notification it posts or takes
  back (title, body, buttons, whether the system took it) and per Dock badge count (`notify::log_event`). Window checks `notified`,
  `badge`, `withdrawn` and `posts` read that file; the system's notifications are never read. A post the system refused while it
  asks the person for permission is marked "needs the person once", not a failure. `open-link` opens `neko://task/<id>` with
  `open -a <the QA bundle>`, so no other Neko on the Mac takes it (this brings Neko QA to the front); `cold-link` quits the app and
  starts it from the link. The `notifications` scenario is window-only (`"headless": false`) and posts at most four.
- **Inbox.** `stale-answer` sends a second answer to an answered question straight to the daemon (`follow_up` naming the run)
  and expects it refused.

## Pictures wait until the app has put away

A picture is never taken while something moves. Every `snap` step, the picture a `wait` or `assert` with `"snap": true` takes, the
`-FAILED` picture and the closing `-end` picture all wait first (`Headless::settle` in `neko-qa.rs`): the rig pumps frames until
no element is `moving`, `revealing`, `scrolling` or inside a growing row (Rune's own flags) and the rendered frame has been
byte-identical for two frames in a row. The cap is 2 s (`SETTLE_CAP`). If the cap is hit the picture is still taken and the
report says "Picture NN-name was taken while still moving" under its notes (also in `result.json` `info`); it never fails a run
and is never hidden. Read those lines: a blinking caret or a looping spinner on screen can cause one, and so can a real
animation that never ends.

A `click` also acts as a person would (`Headless::reveal`): an element clipped away by a scroll area is scrolled into view
(Rune's `scroll_into_view`, by key), the area puts away, and then it is pressed. If it is still not visible the step fails with "not
visible on screen" instead of clicking nothing (the Project page's Checks switch sat below the fold once the import offer was added).

So a scenario does not `sleep` to let a transition finish. A `sleep` stays only where it waits for something else (a run's
events from the daemon, a timer, a negative check that nothing happens); give it a reason in the step's `why` when it is not obvious.

In a window (`--window`) the same rule uses screen captures (`capture_settled` in `qa/window.rs`): after the first capture it
captures again every 150 ms until two in a row are the same bytes, at most five more times, inside the 2 s the window script gives a
snap (the script's own clock runs on, so it cannot wait longer). A window that never puts away is reported the same way.

A window that is not frontmost stops presenting frames (grey traffic lights): `screencapture -l` returns the last composited image, so pictures freeze while the window's words (and the tree) move on (git-worktree steps 03, 07, 11 were byte-identical, 2026-12-06). Other apps take focus during a long run. Before each snap and each check, a window run that is not `inactive` asks System Events whether Neko is frontmost, activates it if not (the log says so) and waits 0.6 s; the log also names the window id, title, bounds and frontmost state at each snap.

## Scenarios

`apps/neko/qa/*.json`, one per journey: `name`, `title`, `about`, `cli`, `window`, `size`, `setup` (folders, optionally git; the
fake's Claude Code settings; daemon environment) and `steps`. A step is an action (`click` on a selector, `type`, `key`
(`cmd+n`, `shift+tab`), `sleep`, `snap`, `choose-folder`, `add-workspace`, `tab-to` (Tab until a control has focus, checking a
focus ring at every stop), `allow-until` (presses Allow once on each request, in a thread or in Inbox, until its condition holds), `quit-app`, `start-app`, `stop-daemon`, `start-daemon`, `remove`, `git-record`, `run` (a command in the run's folder: an edit by hand), `stale-answer`, `clock`, `daemon`) or a
check (`wait` with a deadline, `assert`). A step with `expect` is an expectation in the report; `soft` records a failure and goes
on; `window: false` leaves a step to headless; `fate` and `fate_within` are about a send (above); `gap` is the pause after each
of a key's `times` in a window. A real scenario may give its `spend`. Selectors match an element's `key` (with `*`), `text`, `label`, `label_is`, `name`
(text, label or description), `text_i` and `name_i` (any case), `matches` (a pattern), `role`, `focused`, `in` (an ancestor). Checks: `see`, `gone`, `count`, `order`, `focus` (with a drawn ring
unless `ring: false`), `title`, `daemon`, `file`, `no_file`, `sh`, `git_same`, `all`, `any`.

## House (the app's design)

The scenarios run unchanged on House except one expectation: the run card is no longer titled "Changes", it reads "Changed 2
files" (`git-worktree`, "The run card shows the changes"). The band still has the workspace's name (`task-workspace`) and the
folder line, which is quieter and drops its branch under 900 points. The rig found one crash House had introduced (the old cat
picker's stack underflowed with no cats yet); the picker is gone now.

Defect 10 (opening Review cross-faded the conversation and Review, both drawn at once) is checked by `apps/neko/tests/page_swap.rs`,
which takes frames while the swap moves, not by a rig step: the rig's pictures are taken after things put away (above), so they cannot see it.

## What it cannot do (and why)

- Rune's `--script` and `--window-script` replay on a clock: they cannot wait for an event. Headless runs use the driver; window
  runs use pauses, so a window run is slower and its checks happen when the pause ends.
- A real window does not expose element keys. Window checks use the words the window gives to assistive technology; a check that
  names only keys is recorded as "picture only". The row descriptions (a task's state words) are not visible this way.
- Video of a real window is made from window captures at 2 fps, not a screen recording, so nothing around the window is filmed.
- The folder panel is never shown (see above). Real-window clicks on fixed keys go through Rune's script input, not the system's
  pointer: the system's event path is not exercised.
- Reading the window's accessibility tree takes seconds, so window runs leave long pauses after presses and checks.
- A real window run cannot click the system's notification permission prompt: it records it and needs the person once.

## Finding: the real window's accessibility tree goes stale (Rune at 53f6d36)

Measured on 2026-11-26 with the bare binary, a temporary data folder, a window script that types a task at about 10 s, and
`RUNE_A11Y_LOG=1` (Rune logs each activation and each tree update it sends):

| Window | Assistive client first asks | What happened |
| --- | --- | --- |
| inactive (`RUNE_OPEN_INACTIVE`, behind the frontmost app) | at 6 s, after the app connected | Rune sent 1 to 3 nodes every frame and never the task opening (dozens of nodes); the tree stayed on Home while the window drew the task |
| inactive | at 3 s, before the app connected | the window stopped advancing: still "Starting Neko…", the script's typing not shown |
| active | at 3 s | after one task opened the tree followed: the task's controls were there |
| inactive | at 12 s, nothing changed after | the tree was right (it was built at activation) |

And in the full window runs with the window **active** (2026-11-26 17:00 UTC): first-task, git-worktree and context passed, but
ask-mode (the second request's buttons, after the conversation had scrolled), workspaces (the sidebar still said "No tasks yet"
after three tasks) and workspace-picker (an open menu's items) read a stale tree too. So it is not only inactive windows: after a
while, structural changes stop reaching the tree in an active window as well.

Neko's code is not involved as far as we can tell: it never touches the tree root, and the same build behaves differently by window
state and by how much has changed. In Rune, updates go out only from `a11y_turn` at the end of a turn;
`RuntimeCore::a11y_update` returns nothing while `paint.drawn.len() != tree.nodes.len()`, and takes a "scrolled only" shortcut
when its stamp says only scroll offsets and text fills moved. An inactive window that commits without painting every node (Rune's
covered path, `covered_frame`, lands frames without painting and marks live content not visible) never sends its structural
changes; content that grows inside a scroll view pinned to its bottom may be taken for a scroll. Those are the likely causes; we did
not patch Rune to prove them.

**Real VoiceOver users** are likely affected: in an active window, after enough change (a long conversation, more tasks), VoiceOver
would read controls that are gone and miss new ones (a permission request's answers, new sidebar rows, menu items). This is not
fixed: it needs Rune.

**The rig** opens window runs active (above), which is how people use the window, and keeps the failures it sees as evidence.
**Upstream report (not filed):** "rune 53f6d36, macOS (AccessKit SubclassingAdapter): once an assistive client has activated the
adapter, structural changes to the view stop being sent. With a window opened inactive (`RUNE_OPEN_INACTIVE`) behind another app,
`RUNE_A11Y_LOG` shows only 1-3 node updates per frame and the tree never shows the new screen; if activation happens before the
app's first data arrives, the window stops advancing until it is activated. In an active window it happens later: new rows in a list,
a permission card added to a conversation that sticks to its bottom, an open dropdown menu's items, are missing from the tree while
drawn. Expected: the tree follows the view in every window state. Suspected: `a11y_update`'s early return when `paint.drawn` and
`tree.nodes` differ (frames that commit without painting), and the `scrolled_only` shortcut taking growth in a stick-to-bottom
scroll view for a scroll." Narrowest workaround for Neko: none in the app at this rev (no public way to force a full tree).

**The report, ready to file** (roast batch 5): `voiceover.md` holds it whole, with steps and the narrowest ask. It is **not filed**:
it goes out under the owner's account, so the owner files it and puts the link there and here. **The gate on the real tree:**
`scripts/qa/run.sh ax-request --window` checks that a request card's answers ("Allow cargo test once", "Deny cargo test", and the
second card's after the conversation grew) are in the real NSAccessibility tree (`ax-texts.js`) and fails when a drawn one is
missing; the verdict is recorded either way. Headless, `ax-request` checks Rune's own tree and the ⌘↩ and ⌘⌫ answers (in `all.sh`).

## The right pane scenarios (S3)

Headless, 1280 by 800 (the pane open) unless said. `pane-overview` makes a run change 5 files in a git project and checks Overview's
Changes (figures, five files, folder, branch, usage), the one change line and no receipt card or band folder line, then Review: the
Changes tab with This run selected, All runs, Uncommitted, and back to Overview. `pane-undo` is `review-undo`'s undo, redo and
follow-up checks with the buttons in Overview. `pane-subagent-tab` runs a kitten that asks for a command in ask mode: Overview lists
it and its request, Open puts it in a tab with its Stop and its request, the request is answered there, its report comes first and wakes the thread,
and Open in main view reaches the breadcrumb. `pane-narrow` runs at 1000 by 700: the pane is shut with its button in the band, the button opens the sheet,
Escape closes it, and the band keeps the title's 140 points throughout. `review-undo`, `undo-plain-folder`, `git-worktree`,
`subagents-restart` and `subagents-stop` moved to the Changes tab and the tab (the old checks are unchanged). The driver learned two
selectors for these: `"selected": true` (a chosen item: `focus_selected`) and `"min_w": 140` (at least this wide).

## The search scenarios (S9)

Headless, against the real daemon. The palette's rows have the role `option` to the driver (`list-box-option` in the accessibility tree), and the
selector `"in": {"key": "palette"}` keeps a check to the palette's own rows (the sidebar has rows of the same names).

`search-words`: two threads finish (the fake `plain` script says "Hello from the fake Claude Code. Nothing was changed."). ⌘K lists both under
Recent with the actions after; typing "nothing" (a word only the agent said) lists exactly the two, each row showing the words around the match;
Down and Return open the older one and close the palette; ⌘K and "garden" find one by its title and leave the other out; Escape closes.
`search-filters`: a thread finishes in acme-api, one in mochi-notes ends with a question; `status:needs`, `project:acme`, `project:mochi
status:needs` keep what they say, and `status:sleepy` says it is not a status. `search-new-thread`: with a project added, "tidy the garden shed
[fake:plain] project:acme" and Tab: the palette closes, New thread says "in acme-api" and its composer holds the words without the filter;
Return starts the thread and it runs in acme-api. Not checked by the rig: the scroll to a found message in a long conversation (a thread
the fake makes is one screen; `apps/neko/tests/search.rs` checks that the reveal is asked for and waits for the transcript).

## The cat scenarios (S10)

Headless, 1300 × 860 so the pane is docked and open, with `NEKO_FAKE_RECORD` (the fake CLI records its arguments, the folder it started in
and stdin).

`cattain-thread`: Settings ▸ Cats opens miso's own thread, which opens on who it is and is not a row under Threads. RULES.md is written
in the Files tab (from the Overview's file chip) and saved, and is on disk in `$data/cattains/cat_miso/`. A message to miso
(`[fake:cattain-notes]`, which writes NOTES.md and DIGEST.md) runs in miso's folder, its system text holds RULES.md in a `<neko-cat>`
block, its turn is led by miso's face, and the Digest tab shows what it wrote.

`cattain-files`: mochi's RULES.md and CLOWDER.md are saved; New thread in mochi's clowder (Overview) opens New thread with the clowder chip; the
thread's band says "In mochi's clowder"; its system text holds CLOWDER.md in a `<neko-clowder>` block and nothing of RULES.md; its turns have no face.

`cattain-migrate`: the app quits and the daemon stops; `run` replaces the store with one as Neko left it before cats (`$daemon --data-dir
$data --make-store-at 16`, a debug-only flag that makes the store migrated no further and stops; then three cats with rules and two old
threads written with `/usr/bin/sqlite3`); both start again. The old threads are untouched and no thread was made for a cat nobody
opened; mochi's RULES.md and CLOWDER.md hold its old rules, miso's RULES.md is on disk and keeps its previous version in the store; Settings ▸
cats lists all three; the old thread that had mochi is in mochi's clowder. A scenario names the daemon as `$daemon`.

Changed to the new truth: `cats` makes and retires cats in Settings ▸ Cats and the Profile, and writes RULES.md in the Files tab;
`cat-rules-cannot-skip-checks` writes miso's CLOWDER.md (a schedule's thread is in miso's clowder); `no-cat` saves miso's files with
`save_cattain_file` and checks no cat's block reaches a thread with no cat.

## A cat runs its clowder (S12)

Headless, 1300 × 860, with `NEKO_FAKE_RECORD` and a short clowder batch (`NEKO_CREW_BATCH_MS`). The fake CLI's `[fake:mcp]` script calls
`start_crew_thread` and `message_crew` through Neko's real MCP server; a fake woken with `<neko-wake kind="clowder">` calls `crew` and
rewrites DIGEST.md and NOTES.md in its folder (the record keeps `{"digest": …}`).

`crew-three`: in miso's own thread the person asks for three flaky tests, one thread each; the fake starts three clowder threads
(`[fake:work:6]` to `:8`). Three rows nest under miso in the sidebar's Cats place (`clowder-task_*`), three list in its Overview, and miso's thread
ends on "Waiting on its clowder"; the store has three tasks with `started_by = 'cat_miso'`. As they end, three "Woken by Fix test …" notes
appear, DIGEST.md says "Fix test three: done", the record has at most two clowder wake messages, and the Digest tab shows the digest with its
age.

`crew-needs-you`: in "Ask before risky steps" miso starts two clowder threads, the second `[fake:hook-shell]`; miso's script stays in its turn
(`stay 8`) so the request's news is steered into it. miso's row on Home says Inbox with its amber dot (`cat-cat_miso-dot`), its Overview has
Inbox above Clowder, the note "Run the tests is waiting for you" appears, the record has exactly one `needs_you` clowder wake and the permission is
still pending; the person's Allow once in Inbox (⌘2) lets the clowder thread finish, the dot goes, and miso hears that turn end too.

`crew-merge-only-when-asked`: miso starts one clowder thread, which ends; miso is woken and rewrites its digest, and the record has no
`<neko-from>` message yet. The person writes "Merge it" in miso's thread and the fake passes it on with `message_crew` (by the thread's
title); by the record's order miso's `<neko-from>` words reach the clowder thread only after the person's message. The clowder thread shows
"Started by miso" and both miso's brief and miso's message led by "From miso".

## A cat an agent suggests (S11, protocol 56)

Headless, 1300 × 860, with `NEKO_FAKE_RECORD`. The fake CLI's `[fake:mcp]` script calls `list_cattains` and `make_cattain` through Neko's
real MCP server, as it does the kitten tools; the record holds each call's answer (`mcp_call`, with `error`).

**A new store has no cats.** Scenarios about a new Neko (`first-task`, `no-cats-new-store`, `make-cattain`, `make-cattain-limit`) start
bare. A scenario about what cats do says `"setup": {"starter_cats": true}`: the rig first runs the debug daemon with `--seed-starter-cats`,
which puts miso, mochi and tofu in the store as an older Neko had them, and then starts the daemon (`cats`, `cattain-*`, `crew-*`,
`rounds*`, `briefing*`, `email-*`, `notify-words`, `project-page`, `settings-search`, `no-cat`, `cat-rules-cannot-skip-checks`, `real-cattain`,
`real-crew`). The scenario's own words say which it is.

`no-cats-new-store`: the sidebar has one quiet "New cat…" row (`new-cat`) with "an assistant that keeps an area going" under it, no list of cats, nothing in
the store and no folder under `$data/cattains`. The row opens the naming dialog; Cancel closes it with no cat. Settings ▸ Cats has New cat… and no cat.

`make-cattain`: the person asks a new thread for a cat for the iOS work. The card "Claude suggests a cat: yuzu" (a `group`) with Make cat and Not
now appears; **no cat is made** (the store has none, `$data/cattains` is empty) and the record has "The person has no cats yet" (the house), "Suggested a
cat: yuzu (iOS work)" and "Neko made nothing: the person was asked". Make cat makes yuzu: the quiet line "Made yuzu · iOS work" (a `note`) with Open and
the toast "Made yuzu" (a `status`) with Undo appear; exactly one RULES.md under `$data/cattains/` holds the seeded line. Open
(`cat-suggestion-*-open`) opens yuzu's own thread on who it is (its name in the band, "iOS work" as the band's purpose, the intro). Settings ▸ Cats shows
"made in" on yuzu's line and has no "Threads may make cats" switch.

`make-cattain-undo`: after Make cat, the toast's Undo retires yuzu: the line reads "… · retired", the toast is gone, the store has yuzu retired
(`/usr/bin/sqlite3`), and Settings ▸ Cats offers Bring back.

`make-cattain-limit`: sixteen `create_cat` requests (the `daemon` step) make sixteen at work. The agent's `make_cattain` is refused: the
step reads "Could not suggest a cat · iOS work" once the fold is open, there is no card and no toast, the record has the error with "at
most 16 cats at work, and 16 are", and the store still has sixteen active.

`real-make-cattain` (real model calls): the real agent suggests a cat with the tool, the card shows, and asked again it says the person was asked already.

## The Settings scenarios (S16)

Headless, against the real daemon. Settings' page rows are options of the listbox keyed `settings-page`, so a step can choose a page by
its key (`settings-page-permissions`) or by name inside the list (`"name": "Cats", "in": {"key": "settings-page"}`, which the
cat scenarios already used and still do). The chosen row is `"selected": true`.

`settings-search`: ⌘, opens Settings on General with eleven pages. Typing "undo" in the search field leaves two pages (Storage, and
Shortcuts for ⌘Z), shows Storage with its row selected, says "Undo history" on its row and marks it on the page (`settings-undo-found`).
Two more letters say `No results for “undozz”` and keep Storage; Escape empties the field and the eleven come back; "miso" shows the
cats page with miso's card marked. `settings-deeplink`: Settings is left on General, a plugin folder is added and waits in Inbox;
Open in Settings on its card opens Settings on Plugins (its row selected) with the plugin's card and the keyboard on its Approve.

Changed to the new truth (Settings now opens on General, not on the page that had the permission modes): `ask-mode`, `briefing`,
`cat-rules-cannot-skip-checks`, `crew-needs-you`, `destructive`, `needs-you`, `needs-you-restart`, `notifications`, `pane-subagent-tab`,
`rounds-due`, `sidebar-status`, `subagent-request`, `follow-rules` and the real-CLI `real-smoke` and `real-kittens-own-copy` choose
Permissions before a mode (or before the rules line); `briefing-morning` sets the morning time on Schedules & wakes (`settings-page-rounds`,
was `settings-page-4`); `plugins` and `plugins-changed` choose Plugins by its name (`settings-page-plugins`, was `settings-page-5`).
Nothing they check was loosened.

## Every scenario

Generated from `apps/neko/qa/*.json` (the docs lint, `crates/neko-core/tests/docs.rs`, fails when one is missing here).

| Scenario | Title | Runs with |
| --- | --- | --- |
| `archive-wake` | Archive takes a thread out of the lists; a message wakes it and it runs and is back in its group | fake CLI |
| `snooze-settle-unread` | A snoozed thread leaves the list and comes back unread; a done thread is put away; one key walks the unread threads | fake CLI |
| `shortcuts-change` | Settings ▸ Shortcuts: Next unread is given another key, the new key works and the old one does not, Reset brings it back | fake CLI, headless and window |
| `ask-mode` | Ask before risky steps | fake CLI, headless and window |
| `auto-settle` | A week idle puts away a thread by itself, never a pinned one or one that needs the person | fake CLI |
| `briefing-digest` | The Catch up reads the digests: only the one that changed since it was read | fake CLI |
| `briefing-morning` | Catch up: the morning notification comes once, with the right counts | fake CLI |
| `briefing` | Catch up: what happened while the person was away, answered in place, marked read | fake CLI |
| `cat-rules-cannot-skip-checks` | A Cattain's CREW.md cannot skip a permission check | fake CLI |
| `cats` | Cattains: made, changed and retired in Settings and their Profile | fake CLI |
| `cattain-files` | A thread in a Cattain's crew reads CREW.md | fake CLI |
| `cattain-migrate` | Cats with rules become Cattains, and their old threads are left alone | fake CLI |
| `cattain-thread` | A Cattain has its own thread | fake CLI |
| `changes-after-commit` | One truth after a commit: the commit-only run's own card line, Overview's committed and not committed, one Undo | fake CLI |
| `changes-generated` | Generated files (`__pycache__/*.pyc`) are counted apart, listed last, folded into one line, and undone with the rest | fake CLI |
| `context` | The context ring and its popover | fake CLI, headless and window |
| `crew-merge-only-when-asked` | A Cattain passes on a merge only after the person asked for it | fake CLI |
| `crew-needs-you` | A crew thread's request is the person's: the amber count on its Cattain | fake CLI |
| `crew-three` | A Cattain starts three crew threads, rests on them, and keeps its digest | fake CLI |
| `destructive` | A destructive command asks with no default | fake CLI |
| `errors` | Calm notices when the CLI cannot run | fake CLI |
| `gemini-switch` | Gemini found through the fake CLI (`$fake_gemini` in `daemon_env`, signed in by a login file in the scenario's home); a new thread picks Gemini on the Provider chip and runs through ACP (one `session/new`), then moves to Claude from the same chip: one quiet line "Continued on Claude", a session of its own with no `--resume` | fake CLI, headless |
| `codex-switch` | Codex found through the fake CLI (`$fake_codex` in `daemon_env`); a new thread picks Codex on the Provider chip and runs through the app-server (one `thread/start`), then moves to Claude from the same chip: one quiet line "Continued on Claude", a session of its own with no `--resume` | fake CLI, headless |
| `accounts-limit` | Add an account and sign it in through the fake `auth login`; a run hits `[fake:limit]`, the card offers Continue on Personal and Wait, Continue goes on in the same thread: a transcript line "Continued on Personal", and a run with `CLAUDE_CONFIG_DIR` set and no `--resume` (asserted in `NEKO_FAKE_RECORD`) | fake CLI, headless |
| `composer-chips` | A model (pointer) and an access (⌘⇧A) chosen on the chips reach the next run's arguments; a new thread starts from the defaults and passes neither | fake CLI |
| `plan-mode-once` | `/plan` passes `--permission-mode plan` once, the CLI never sees `/plan`, the next message does not; `/compact` goes through as typed | fake CLI |
| `access-narrow` | a thread in Ask asks for a kitten at Full access: the answer says `escalation_denied`, the thread says so in plain words, no kitten is made | fake CLI |
| `first-task` | A first thread from New thread | fake CLI, headless and window |
| `follow-rules` | Following Claude Code's own rules | fake CLI |
| `follow-up` | A follow-up continues the same conversation | fake CLI |
| `git-worktree` | A thread in a git repository works in its own worktree | fake CLI, headless and window |
| `interrupt` | Command-Return interrupts: the new words run at once, resumable | fake CLI |
| `keyboard` | The first-thread journey by keyboard only | fake CLI |
| `keys-real` | The keyboard in the launched app: Escape while typing, a request mid-typing, ⌃2 from the composer, a doubled Return in Inbox | fake CLI, window only |
| `make-cattain-limit` | At sixteen Cattains the agent is refused with the house listed | fake CLI |
| `make-cattain-undo` | Undo on the toast retires a Cattain an agent just made | fake CLI |
| `make-cattain` | A thread's agent makes a Cattain by asking | fake CLI |
| `narrow` | The first thread in the smallest window | fake CLI |
| `needs-you-restart` | Inbox survives a restart | fake CLI |
| `needs-you` | Inbox: one list of what waits for the person | fake CLI |
| `new-thread-background` | New thread: ⌘Return starts a thread and keeps the screen open | fake CLI |
| `new-thread-in-folder` | New thread in a repository: In the folder makes no worktree | fake CLI |
| `new-thread` | New thread: one question, the composer, and a thread in the project chosen | fake CLI |
| `no-cat` | A thread has no cat: no cat block reaches the agent | fake CLI |
| `notifications` | Notifications, the Dock badge and links, from a real bundle | fake CLI, window only |
| `notify-words` | Notifications name no cat but a Cattain's own question; a crew thread finishing posts nothing | fake CLI |
| `pane-narrow` | The right pane as a sheet in a 1000 point window | fake CLI |
| `terminal-dev-server` | ⌘J opens a shell (echo seen); the Project page's dev command; ⌥⌘R runs a fake dev server, its link, Stop leaves no process | fake CLI |
| `pane-overview` | The right pane: Overview, Changes, and the change line | fake CLI |
| `pane-subagent-tab` | A kitten's tab in the right pane: live, answerable, then its report | fake CLI |
| `pane-undo` | Undo and Redo from the right pane's Overview | fake CLI |
| `pause-automatic` | Pause automatic work holds a timer: no run, the skip recorded, and the thread says so | fake CLI |
| `plugins-changed` | Plugins: a changed manifest is left out of runs and asks again | fake CLI |
| `plugins` | Plugins: paste a server, approve it, test it, set a secret, let a cat use it | fake CLI |
| `question-answered-by-parent` | A kitten asks the agent, the agent answers, and the kitten goes on; nothing reaches Inbox | fake CLI |
| `question-to-person` | The agent passes a kitten's question to the person; their answer goes back down | fake CLI |
| `edit-message` | the first message's run edits files; Edit, then Save puts them back (OLD.md and the guide return, the retry module goes) and a new run in a fresh session makes its own; "‹ 2 of 2 ›", version 1 read-only, and back; the person's checkout never changes | fake CLI, headless and window |
| `side-and-fork` | a side question answered in a read-only fork of the thread's session (the thread unchanged, closing asks once), Fork into a new thread whose own copy has the run's files and that continues a fork of the conversation; the overlays' checks are headless only | fake CLI, headless and window |
| `attach-mention` | + attaches a screenshot (Image #1 chip), @ mentions a file and a thread, the CLI gets an image block, the echo names all three; then a new thread starts with a screenshot (the picker step, the second thread and New thread are headless only) | fake CLI, headless and window |
| `real-attach` | A red square with the word ACME is attached with +; the real CLI is asked which word Image #1 shows and must say ACME (the image block shape on the real CLI) | real CLI, headless (about $0.01, needs the owner's OK) |
| `queue` | Option-Return queues; both run in order after the turn; Discard drops one | fake CLI |
| `real-ask-mode` | A real run in Ask before risky steps asks before a command and before an edit of .claude/settings.json | real CLI |
| `real-cattain` | A real run in a Cattain's own thread follows its RULES.md and keeps its digest | real CLI |
| `real-crew` | A real Cattain starts a crew thread, rests, is woken by it and updates its digest | real CLI |
| `real-hook-deny` | A real run in Ask before risky steps is denied a command, does not run it, and carries on | real CLI |
| `real-kittens-own-copy` | A real thread starts two writing kittens in their own copies; Neko's merge card merges their work | real CLI |
| `real-kittens` | A real thread starts two kittens, rests, and is woken by their reports | real CLI |
| `real-long-bash` | A real run with a silent command longer than five minutes ends done, not stalled; then Stop ends a run quickly | real CLI |
| `real-make-cattain` | A real thread makes a Cattain when asked, and not when it is not asked | real CLI |
| `real-nested-task` | A real run whose Task subagent works for more than 5 minutes ends Done, not stalled | real CLI |
| `real-permissions` | Real runs under Ask: a protected path asks with no Always, and a kitten cannot read Neko's MCP secret | real CLI |
| `real-plan-mode` | A real run's ExitPlanMode waits for the person in Inbox, and nothing is written before | real CLI |
| `real-questions` | A real kitten asks its parent something only the person knows; the question reaches the person and the answer comes back down | real CLI |
| `real-resume-missing` | A real follow-up whose Claude Code conversation is gone starts afresh and is answered | real CLI |
| `real-smoke` | One tiny real thread through the installed Claude Code | real CLI |
| `real-steer` | A real run is steered mid-turn and reads the steer | real CLI |
| `real-timer` | A real thread asks to be woken in two minutes, rests, and is woken by its timer | real CLI |
| `restart` | Quit mid-conversation and start again | fake CLI |
| `review-small-diffs-open` | A small review opens with its lines showing; a big one stays folded | fake CLI |
| `review-undo` | Review, Undo and Redo of a run in a git project | fake CLI |
| `round-standing` | A standing schedule posts its words into its Cattain's own thread | fake CLI |
| `rounds-due` | Schedules: a time comes while the app is open, the next is skipped while a request waits, pause all holds it | fake CLI |
| `rounds` | Schedules: make one, run it now, see where its thread came from, switch it off, remove it | fake CLI |
| `search-filters` | Search (⌘K) filters: status:needs, project: and a filter that cannot be read | fake CLI |
| `search-new-thread` | Search (⌘K): Tab turns the typed text into a new thread, in the project a filter names | fake CLI |
| `search-settings` | Search (⌘K): a setting found by name, → switches category (Threads, then on to Settings), Return opens its page with the row marked | fake CLI |
| `search-words` | Search (⌘K) finds a thread by a word only the agent said, shows the words around it, and opens it | fake CLI |
| `settings-deeplink` | Settings: a plugin's Open in Settings lands on it | fake CLI |
| `settings-search` | Settings: the search narrows the page list and marks what it found | fake CLI |
| `settle-undo` | Put away takes a thread out of the lists into Home's quiet line (1 put away) with an Undo toast; Undo and the toast's timing; putting away again by key | fake CLI |
| `sidebar-home-threads` | Home's Threads: one list across projects by last activity, each row naming its project, each thread also in its card (was `sidebar-group-none`) | fake CLI |
| `sidebar-status` | Thread status in the sidebar: working, failed, waiting for you | fake CLI |
| `sidebar-threads` | Threads in the sidebar: groups, order, unread | fake CLI |
| `steer` | Return while the agent works steers it | fake CLI |
| `stop` | Stop ends a run at once, by the button and by Escape | fake CLI |
| `subagent-request` | A kitten's risky step asks the person, never its parent | fake CLI |
| `subagents-depth` | Kittens start kittens three deep; the last level has no tool to start more | fake CLI |
| `subagents-drafts` | A draft kitten's prompt is edited and started | fake CLI |
| `subagents-limits` | Five kittens asked: three work and two wait their turn | fake CLI |
| `subagents-own-copy` | Two kittens write in a copy of their own and the thread merges them | fake CLI |
| `kittens-merge` | Neko merges two finished kittens into the thread's branch, and Undo merge | fake CLI |
| `land-squash` | Land a thread's branch in main as one squashed commit | fake CLI |
| `new-thread-chips` | New thread has Model, Effort and Access, says where the thread will work, and the first run uses the choices | fake CLI |
| `row-after-land` | The sidebar row says "Landed in main" once Neko has landed the thread | fake CLI |
| `commit-sheet` | Neko commits itself: Commit…, a suggested message, exactly the files listed, Undo | fake CLI |
| `land-shown` | Landing is visible: a line in the thread and "Landed in main" in the Overview | fake CLI |
| `land-real-clone` | Landing on a clone of a bare origin with history: a stopped run, Commit (a message written from the files, never a capitalised path), Squash; the line has Undo, the Overview says "Landed in main", the sidebar row says it and not "Stopped" | fake CLI |
| `stop-while-asking` | Stop while a request waits: its card reads "Expired · you stopped the run" at once, no buttons, no Inbox in the band | fake CLI |
| `review-long-lines` | Review wraps a line of over two hundred characters in rows of its own, each continuation led by a mark in the gutter | fake CLI |
| `land-undo` | Undo a landing: main goes back after a question naming main | fake CLI |
| `undo-committed` | Undo a run that committed twice on the thread's own branch, then Redo | fake CLI |
| `subagents-poll` | The subagents tool never blocks | fake CLI |
| `subagents-restart` | The app and the daemon restart while a subagent works: the thread is woken with an interrupted report | fake CLI |
| `subagents-stacked` | A stacked kitten starts only after the one before it, from its branch | fake CLI |
| `subagents-stop` | Stop on a waiting thread stops its subagents too | fake CLI |
| `subagents-wake` | A thread starts two subagents, rests, and one wake reads both reports | fake CLI |
| `telegram-allow-from-chat` | A request answered with a button in the paired chat is the same record as in the app | fake CLI |
| `telegram-off-by-default` | Telegram is off until switched on, and asks for a token | fake CLI |
| `telegram-outbox-draft` | An Outbox draft reaches the chat only as Open Neko to answer this, never answerable there | fake CLI |
| `telegram-pair` | A token goes to the Keychain only; one code pairs one chat | fake CLI |
| `telegram-stranger-dropped` | Any other chat is dropped, counted and never answered | fake CLI |
| `tidy` | Finished threads leave nothing behind | fake CLI |
| `timer-wake` | A thread sets a timer, rests as Waiting until then, and is woken once when its time comes | fake CLI |
| `undo-changed-since` | Undo when a file changed by hand since the run | fake CLI |
| `undo-plain-folder` | Undo in a plain folder, and a run that commits | fake CLI |
| `watch-file` | A watched file wakes the thread once, and Stop watching ends the watch | fake CLI |
| `workspace-missing` | A project whose folder is gone | fake CLI |
| `workspace-picker` | The composer's project picker | fake CLI, headless and window |
| `workspace-remove` | Removing a project | fake CLI |
| `workspaces` | Projects as sidebar sections | fake CLI, headless and window |

## The Outbox's scenarios

`outbox-draft-send`, `outbox-edit`, `outbox-full-access` and `outbox-refused-for-cats` run the fixture plugin `acme-outbox` (format 2,
`send_tools: ["send_message"]`, the fake MCP server recording what it was called with in `$work/sent.jsonl`) with the fake CLI. They check
that nothing is sent while a card waits, that no key sends, that Full access still shows the card, that an edit reaches the tool exactly, and
that the agent's tries to answer are refused. `real-outbox` is written for the real CLI (an edited draft reaching a real MCP tool) and has
not been run (`outbox.md`).

## Flaky tests

`scripts/check.sh` runs each test step once. When a test step fails, it runs every test that failed once more, alone and on one
thread (`scripts/failed-tests.py` reads their names from the log: nextest's `FAIL` lines, or `cargo test`'s `failures:` block). If each passes, the step reads `ok (flaky, passed when run
again alone: …)` and the names are added to `~/Library/Application Support/neko-qa/flakes.log` with the time and commit; a test that
fails twice, or a failure that names no test (a build error), fails the gate. No test, limit or budget is loosened: a test that is
slow every time still fails. Most flakes are time limits missed while other builds load the machine (Stop within 1 s, the first
frame within 1 s, search within 50 ms); a flake whose assertion is about behaviour, not time, is a race to fix, never to accept.
Read the flake log before each schedule of fixes.

A worktree that shares a build folder with the main checkout (the same `NEKO_TARGET`) can leave a test binary that carries the
worktree's `CARGO_MANIFEST_DIR`: cargo does not rebuild a workspace member whose sources did not change when only its folder did.
Once the worktree is removed, a test that reads a file by that path (the plugin cards' golden text) reads nothing and fails in
the main checkout, every time, also alone. Touch the test's source (or give each worktree its own build folder) and run it again.

## How the gate runs its tests

`core-test` and `app-test` run with `cargo nextest run --no-fail-fast` when `cargo nextest` is installed (`cargo install
cargo-nextest --locked`): every test is its own process and they run side by side on all cores, where `cargo test` ran one test
binary after the other. nextest is a developer tool and not a dependency, so nothing is shipped and no licence file is needed.
Without it `check.sh` says so in one line and runs `cargo test` as before. The settings are in `.config/nextest.toml`
(the app's workspace gets the same file through `--config-file`): no fail-fast, no retries of its own (a retry would run beside the
other tests, and the flaky rule is a run alone), and a test is called slow after 30 s and ended after 300 s, so a test that waits for
nothing cannot hold the gate for ever. nextest does not run doc tests; neither workspace has any that run (the daemon's workspace
reports 0 for `cargo test --doc --workspace`, the app's blocks are `ignore`, `text` or `json`), so there is no doc-test step; add
one if a doc test is ever written. `--quick` is unchanged.

Tests do not wait for nothing. A wait that a test could shorten is a knob the debug daemon reads (`permissions.md`, "Test
overrides"; `NEKO_FOLDERS_EVERY_MS`, `NEKO_FSEVENTS_LATENCY_MS` and `NEKO_OWN_CHANGES_MS` came with this), a poll that looks again
soon (a command Neko waits for is looked at after 1 ms, then 2, 4 … never more than 20 ms apart, not every 20 ms), or a condition
a test polls for. A test that proves something does *not* happen still has to wait; it waits a small multiple of the knob it
shortened. The daemon's tests give their daemon the developer tools' own `git` before `/usr/bin/git` (a shim that looks the real one
up on every call, 10 to 15 ms each, and a run's checkpoints are some thirty calls).

Time budgets (search over ten thousand threads, the core lock's longest hold, 5,000 files in a checkpoint) are not loosened and not
helped: they are CPU work and measure the same thing. With many tests side by side on a loaded Mac one can miss its budget; the
flaky rule then runs it alone, and it is logged.

## Gate timings

Every full `scripts/check.sh` run adds one line to `~/Library/Application Support/neko-qa/gate-times.tsv` (time, commit, seconds
for each step, total, pass or fail) and ends by printing the ten slowest tests as `slowest: 12.3s crate::binary test`.
`scripts/gate-times.sh` shows the last ten lines as a table. Read it before saying the gate got slower or faster.

| What | Core tests | App tests | Gate |
| --- | --- | --- | --- |
| Baseline, 2026-12-18, main 204545c, `cargo test`, one binary at a time | 579 to 690 s | 804 to 829 s | about 24 min |
| nextest with no other change, same day | 235 s (one test took 153 s) | 316 s | |

Later rows go in the TSV, not here; this table keeps the baseline the later numbers are read against.

## The changes scenarios (core loop, deep slice 2)

`changes-generated` runs the fake's `[fake:pycache]` script (two source files and two `.pyc` files nothing ignores, and a new binary `logo.png`): the run card and Overview say 3 files (the logo is a normal file) and a quiet "2 generated files", Review lists the source first and folds the compiled files into one line until it is opened, and Undo removes all four. `review-small-diffs-open` (`[fake:small]`): both short diffs show their lines without a click; after a 50-file run the review stays folded. `changes-after-commit` (`[fake:small]`, then `[fake:commit-all]`, which commits what is there and writes no file): the second run has its own "Committed a1b2c3d · Add multiply" line, Overview says "Committed on neko/…" and nothing about what is not committed, and Overview's Undo asks the same commit question as the card. The rig cannot yet select a disabled button, so which card's Undo is enabled is proved by `neko_protocol::undo` (`after_a_commit_only_run_…`) and the daemon test, not by the scenario.

## The long-thread scenario

`long-thread` writes a thread of 600 runs into the store with sqlite3 while the daemon is stopped (as `cattain-migrate` does), then opens
it: the newest turn is on screen at once and fewer than 60 rows are built; the `scroll` step (the wheel over an element, `by` points,
`times`, `pause`; the log names the slowest frame, in a debug build) takes it to the first words and back; ⌘K finds "walnut", said in
run 120, Return jumps to it; the run's steps open there with the answer still in view; Jump to latest returns. A selector may say
`"on_screen": true` to require that some of the element is in view, not only built.

## Mock data

A scenario that wants fake data says `"setup": {"mock": "power"}` (empty, new, power or extreme): the rig runs `neko-mock-store`
into the data folder, then starts the real daemon on it as always. Live states come from normal `daemon` steps (`create_task` with
a fake-CLI script in the words). `mock-power`: the pill says 2 (the failed threads), two `[fake:permission]` threads make it 4. To
look at it by hand, `scripts/mock.sh` (`mocking.md`).

## Load

A big store and the measurements over it, all ignored by default (no model is called; the fake CLI is `claude`):

```text
NEKO_LOAD_OUT=/tmp/neko-load cargo test -p neko-core --test load -- --ignored --nocapture       the store: 50 projects, 2,000 threads,
                                                                                                20 cats (16 at work), 200 kittens, a thread of 5,000 parts
NEKO_LOAD_DIR=/tmp/neko-load cargo test -p neko-daemon --test load -- --ignored --nocapture     the daemon on a copy: what each screen asks, timed
NEKO_LOAD_DIR=/tmp/neko-load NEKO_DAEMON_BIN=… cargo test --release --test load -- --ignored --nocapture   (in apps/neko) the app headless:
                                                                                                first frame, a whole rebuild, scrolling, ⌘K, pages, memory
NEKO_DISK_DIR=/Volumes/<small image>/data cargo test -p neko-daemon --test disk_full -- --ignored --nocapture   a full disk
```

`NEKO_LOAD_MINUTES=N` samples memory each minute; `NEKO_LOAD_SPIN=N` (the app's) rebuilds for N seconds for `sample <pid> 5`. In the
gate: `apps/neko/tests/sidebar_load.rs` (a whole build with 2,000 threads stays cheap), `apps/neko/tests/stress_ui.rs` (the Sidebar
lab flipped as fast as frames go and closed mid-press; resizing 760 to 1600 and dark toggling every frame) and
`crates/neko-daemon/tests/abuse.rs` (the CLI killed mid-stream, the daemon killed mid-run then Undo and Redo, words sent while a
request waits, a tidied worktree never made again by looking). Measured 2026-12-13, release app: a whole rebuild 11 ms, ⌘K 36 ms a
key, the long thread opened in 370 ms; debug daemon: the Catch up 0.2 s (4.9 s before store 38), search under 20 ms, memory flat over
ten minutes (app 209 MB debug, daemon 41 MB).
