# Permissions, asked in the task (S1, 2026-11-26; the gate hardened 2026-11-28, protocol 27, store 21; approvals in words, protocol 44, store 33)

Every step Claude Code would ask about comes to Neko as a `can_use_tool` request (`--permission-prompt-tool stdio`), and under
"Ask before risky steps" every tool call reaches Neko's hook first. Neko's policy (`crates/neko-core/src/policy.rs`) decides, or asks
the person in the task. Under "Follow Claude Code's own rules" what the person's own settings allow runs without Neko seeing it, and
under "Full access" everything goes ahead: neither is a sandbox.

## Why there are three modes

The first real run showed that `--permission-mode default` was not enough. Claude Code asks only about a step its own rules do not
already allow. The person's own settings allowed `Bash`, `Edit` and `Write` outright and set the default mode to `auto`, so the CLI
never asked anyone, and Neko's screen said "Ask before risky steps". Now each mode does what its name says.

## The three modes (Settings)

- **Follow Claude Code's own rules** (the default, and what a data folder with no stored mode reads as). Neko adds nothing: no
  `--permission-mode`, no settings. What the person's Claude Code settings allow runs without asking, as in Terminal. Anything
  Claude Code would ask about arrives as `can_use_tool` and is asked in the task. Settings shows one line read from the CLI's
  settings files (managed, the newest task's folder's `.claude/settings.local.json` and `.claude/settings.json`, then
  `~/.claude/settings.json`), for example "Your Claude Code settings allow Bash, Edit and Write without asking." Neko only reads
  them (`claude/rules.rs`).
- **Ask before risky steps**. Enforced by Neko whatever the person's settings say. Go ahead: reading inside the task's folder, and
  editing there when the folder is the task's own (a scratch folder or a git worktree). Ask: every shell command, reading or
  writing outside the folder, the network, a tool Neko does not know, and the first edit in a chosen folder that is not a
  repository.
- **Full access**. Everything goes ahead, including the runs Neko starts by itself while the person is away (below). Settings says so
  plainly. Neko still uses the same route; it just answers yes.

Claude Code's own bookkeeping tools are left to Claude Code in every mode. It is an exact list (`stream::INTERNAL_TOOLS`): its to-do
list, its own kittens (`Task`, `Agent` and their tools), a shell's output, `ToolSearch`, `EnterPlanMode` and reading MCP resources.
`Skill` and `SlashCommand` are not on it: their words tell the agent what to do, so each asks, and "Always" is that one skill or
command (`tool:Skill review`). `AskUserQuestion` and `ExitPlanMode` put something to the person: they are `Action::Person` and ask on a card of their own (protocol 31,
`Permission.person`): the plan with **Approve** and **Keep planning…** (a note, sent as the deny message), or each question with a button
per answer and **Other…** (the answers go back through `can_use_tool` in `updatedInput.answers`; through the hook, which can only allow
or deny, they travel in the reason). Never "Always": each is the person's to answer every time.

## Per thread (S15a, protocol 30)

Settings' mode is **the default for new threads**. A thread's Access chip (`composer.md`, "The chips") changes that thread alone: a
thread's choice, else (a cat's own thread) the cat's Profile, else Settings'. A kitten has at most its thread's access, and a thread
in a cat's clowder at most its cat's; a wider one is refused with `escalation_denied`, whether the person asked on a chip or an agent
asked with `start_subagent`'s `access` (`ask`, `follow`, `full`). A thread's choice also stands for the runs Neko starts by itself in
it (its kittens and wakes): Full access on the thread lets them go ahead, as Settings' Full access does. `/plan` replaces the mode with
plan mode for one message.

## Runs Neko starts by itself

A run no person started just now (a schedule's thread, including Run now; a clowder thread its cat started, and the cat's words to
it; a wake of any thread, by its kittens, its clowder, a timer, a watch or a standing schedule; every kitten's run) runs in the cat's
**"Runs while you are away"** mode (`Cat.away`, the Profile's Away row; `runs::started_by_neko`, `cats::away_mode`):

- None (the default): **Ask before risky steps**, whatever Settings say, except that Settings' **Full access** covers these runs too.
  Why: under "Follow Claude Code's own rules" a person whose own settings allow Bash, Edit and Write would have schedules, clowders and
  kittens run commands at 7am with nobody asked.
- The person may set it to Ask, Follow or Full on the cat's Profile, which shows the mode that results ("Schedules, clowder threads,
  wakes and kittens of miso's run as Ask before risky steps while you are away.").
- It is never wider than the mode the same thread runs in when the person writes to it (a clowder thread never has more than its
  cat). A thread with no cat, and its kittens and wakes, use the default.
- A person's own follow-up in any thread runs in the thread's ordinary mode.

Paths are resolved against the folder, with `..` and links followed, so a link that points out of the folder is outside.

## Checks never ask (2026-12-06)

The commands of a project's **checks** (`checks.md`) run as **Neko's own processes** after a run, not through the agent, so they pass
no hook and ask no permission, in every mode. That is allowed because the person chose the commands: they are written on the Project
page, or read from the project's own files (package.json scripts, Cargo, a Makefile, pytest's config) and shown there with a switch
each, and the project's checks are **off until the person turns them on**. They run in the thread's folder or its own copy, under
the run guard (killed on Stop, on the time limit and when the daemon dies), with no more than the person's own account has. What
they print goes back to the agent as words only. A check that fails does not widen anything: the follow-up runs in the thread's
ordinary mode.

## How "Ask before risky steps" is enforced: the hook

For a run in this mode only, Neko passes `--permission-mode default` and this `--settings` JSON (never written to a file):

```json
{"hooks":{"PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":"<neko-daemon>","args":["--hook"],"timeout":86400,"onFailure":"block"}]}]}}
```

- Claude Code runs `neko-daemon --hook` before every tool call, in exec form (no shell). Hooks from `--settings` are added to the
  person's own hooks, which still run.
- The child gets `NEKO_HOOK_PORT` and `NEKO_HOOK_SECRET` in its environment: the daemon's loopback port and a secret made for that
  run (32 random bytes). Hooks inherit Claude Code's environment.
- The helper reads the hook's JSON on stdin and posts it to `POST /v1/hook` with the run's secret as its bearer. A wrong or old
  secret is refused (the install token is not accepted either), and the helper prints a deny.
- The daemon applies the policy. A safe step: allowed at once. A risky step: the same stored request the Task view shows; the
  helper waits for the answer, then prints
  `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow"|"deny","permissionDecisionReason":"…"}}` and
  exits 0. A deny's reason is what the agent reads.
- Claude Code fails open: a hook that gives no verdict lets the call run (measured, `runtimes.md`). So the helper prints a verdict
  on every path, a deny on any error; a run in this mode does not start when the helper is missing (`NEKO_HOOK_HELPER` in tests);
  and when the stream says `hook_no_verdict` the daemon stops the run at once: "Neko could not check a step, so it stopped the
  run.", naming the step that ran unchecked.
- A step the person denied (or no one answered) shows as "Denied", not failed.
- The request expires, and the step is denied, after a day less a minute (`NEKO_HOOK_EXPIRE_MS` in tests), when the run ends, or
  when Claude Code hangs up on the helper. `onFailure: "block"` blocks the call if the helper crashes or times out.
- When the person's ask rules make Claude Code ask too after the hook said yes, Neko answers that `can_use_tool` yes for the same
  tool call (by its `tool_use_id`), so nobody is asked twice.
- The hook secret is in the environment of every command the agent runs (hooks inherit Claude Code's environment, and the hook needs
  it). With it a command can put a request to the person, never answer one. Neko's own MCP secret is not there (`subagents.md`).

## A plugin's tools

A plugin (`plugins.md`) is an MCP server Claude Code starts for the run. Its tools are `mcp__<plugin>__<tool>` and take the same route as
every other tool; nothing about a plugin lets a step through that another tool would ask about.

- Following Claude Code's own rules: Claude Code asks (unless the person's own rules allow the tool), and Neko asks in the task and in
  "Inbox". Ask before risky steps: the hook sees the call and the policy asks. Full access: it goes ahead.
- The request names the plugin: "Use search from acme-docs", why: "acme-docs is a plugin you approved in Neko. Its tools can reach
  whatever the plugin can."; a server that is not one of the run's plugins (from the person's own Claude Code settings) says so instead.
  The detail is the call's input, compact JSON, shortened. It is never destructive: Neko cannot tell what a plugin's tool does.
- "Always allow" is the same tool of the same server for the rest of the task (`tool:mcp__acme-docs__search`); another tool of the
  plugin asks again. Whether a cat has the plugin at all is its own matter (`plugins.md`: which cats).
- Tested with the fake CLI and the real daemon in every mode (`crates/neko-daemon/tests/plugins.rs`).

## Neko's own tools

Neko's tools for the agent (`subagents.md`) are matched by their exact names (`subagents::TOOL_NAMES`, tested against what the server
serves), never by the `mcp__neko__` prefix: a server of the person's that is also called `neko` with any other tool asks as any MCP
tool does. They record work in Neko's state and start runs that ask like any other, so `stream::action` makes them
`Action::Internal` and they go ahead in every mode (a `can_use_tool` for one is allowed at once; the hook says nothing). What they
can start is bounded by Neko, not the model: a cat's clowder threads only in its own project and the ones its Profile lists under
"May start work in" (`cats.md`), kittens only at the depth and counts in `subagents.md`. What a kitten then does is asked about like anything else. A parent's answer to a kitten's question
(`message_subagent`, `subagents.md` "Questions go up") is words, not a decision: it approves no step, and no tool of the agent's answers a
request.

One is not internal: `watch_command` (`waits.md`) runs a command later, unattended, again and again, so `stream::action` makes it
`Action::Watch` and the policy asks as for a command ("Run a check again and again", the exact command; "Always" scoped to `watch:<program>`,
apart from Bash's `command:<program>`). Full access lets it go ahead. Under "Follow Claude Code's own rules" the real CLI allows Neko's
tools up front (`--allowedTools mcp__neko__*`), so it is not asked there.

A **kitten never has more permission than its thread**: the mode is the one setting every run reads (as a run Neko starts by
itself, above). Its "Always allow" answers are its thread's: the thread and all its kittens read the same answers, and an answer given
on a kitten holds for the thread and every other kitten of it, never wider (another thread still asks). A kitten that works in its thread's own folder (placement shared) is read-only and asks before every shell command whatever was answered (`subagents.md`). Its requests are stored under
its own task, answered in its view or in Inbox ("Kitten 1 asks", under its thread's title), and a stop of the thread expires
them.

## A request

A stored row (`permissions`): what it wants (title), why Neko asks, the exact command or path, whether it is destructive, its
state, when it was asked and answered. It is also a part of the transcript, so it shows where it happened.

States: `pending` → `allowed`, `always_allowed`, `denied`, or `expired`. Only a pending request can be answered; the store refuses
a second answer (`already_answered`). When a run ends, its pending requests expire. When the CLI takes a request back, it
expires.

## Always allow

Scoped to the thread (its kittens share it), never wider: the same programs for a command line, the same folder outside the task's,
the same host on the network, the same unknown tool, the same skill, edits in the same plain folder. The card says what it covers
("Always allow covers cargo and git commands in Fix login, nothing wider."), from `Permission.always` (`policy::rule_words`); a
request with no such words has no "Always" button, in the task, in Inbox and on the notification.

A command line is read the way a shell reads it (`crates/neko-core/src/shell.rs`, hand-written, no dependency): quotes, backslashes,
`;` `&&` `||` `|` `|&` `&` and new lines, `$( )`, backticks, `<( )`, redirects, subshells and groups, comments, `NAME=value` before a
program. **Every** simple command must be covered: the rule an answer stores has one line for each simple command (`command:git status`
and `command:cargo test`, apart by a new line; see "Rules by verb" below for what a line names), and a line goes ahead only when all
of them were answered "Always" in the thread. `cd`, `pushd`
and `popd` are not programs of their own. A program named with its folder (`./x.sh`, `/tmp/x/cargo`) is its own rule, apart from the
bare name. No "always" can cover, and so every time asks:

- a line Neko cannot see all of: `$( )`, backticks, `<( )`, a redirect into or out of a file (a stream, `2>&1`, and `/dev/null` are
  fine), a here-document, a subshell or a group, a quote left open;
- a `NAME=value` before a program (`RUSTC_WRAPPER=sh cargo build`);
- a program that runs whatever it is handed: `sh`, `bash`, `zsh` and the other shells, `env`, `xargs`, `npx`, `uvx`, `bunx`, `pnpx`,
  `python`, `node`, `deno`, `ruby`, `perl`, `php`, `lua`, `make`, `osascript`, `eval`, `exec`, `source`, `sudo`, `command`, `nohup`,
  `time`, `nice`, `timeout`, `watch`, `open` and a few more (`policy::NEVER_ALWAYS`); and `git -c …`, `find -exec`, `npm exec`, and
  `awk` calling `system()`.

A destructive step has no default answer and no "Always" button; an "always" answer to one counts once. Every simple command of the
line, and what `$( )` and backticks hold, is read by its program and arguments: `rm`, `rmdir`, `sudo`, `dd`, `kill`, `chmod -R`,
`find -delete` or `-exec rm`, `mv … /dev/null`, `rsync --delete`, `git push --force` (or `-f`, `+ref`, `--delete`), `git reset --hard`,
`git clean` (not `-n`), `git branch -D` or `-d`, `git checkout -- …`, `git restore`, `git stash drop`, `git worktree remove --force`,
`gh repo delete`, `terraform destroy`, and SQL that drops, truncates or deletes. It **fails closed**: a shell or interpreter told what
to run (`bash -c`, `python -c`, `perl -e`, `node -e`) or reading what is piped in (`curl x | sh`), `env` running a program, `xargs`,
`eval` and wrappers Neko does not read through count as destructive; `time`, `nohup`, `nice`, `timeout` and `command` are read
through. A redirect into a protected file (below) is destructive. `grep -r rm src` is not `rm`.

## Protected paths

An edit of these always asks, in the destructive form (no "Always", no default), in every mode but Full access: `.claude/` (Claude
Code's settings, hooks, commands and skills), `CLAUDE.md`, `.mcp.json`, `.git/` and a worktree's `.git` file, `.husky/`, `.envrc`,
`.github/workflows/`, `.vscode/tasks.json`; the person's shell start files (`~/.zshrc`, `~/.bashrc`, `~/.profile` and the like),
`~/Library/LaunchAgents`, `~/.ssh` and git's own settings; and Neko's own data folder outside the run's own folder (a cat's thread
works in its folder there). Why: one edit of `.claude/settings.local.json` adds a hook that runs before any check on the next turn.
Inside a run's folder only the path below it counts, so a project kept under a folder called `.claude` is not protected whole.
Reading Neko's data folder outside the run's folder asks every time too, with no "Always": it holds the token.

A Glob whose pattern starts outside the folder (`/Users/example/**`, `~/x/*`, `../*`) is checked as the path before its first
wildcard; a Grep is checked by its `path` (its pattern is a regular expression, not a path).

## In the app

A pending request is a card in rune-ui's Confirmation looks (Allow once in ink, first; Always allow; Deny), with a quiet line under
it saying why Neko asks. Its answers are named by their target ("Allow cargo test once"); ⌘↩ allows once and ⌘⌫ denies from anywhere
in the thread (caps on the buttons say so; the request is a page of the one ask in the drawer on the composer, `needs-you.md`), Escape denies only on the card itself, and a request that appears while words are typed
leaves them the keyboard (`app-shell.md`, "Keyboard safety"). Always has no key. A destructive one is the same Confirmation in its destructive form: Allow once in the danger material, Deny, no "Always", no default answer and no key that allows it (⌘⌫ still denies). Once
answered it becomes one quiet line. The task's sidebar row shows a warning mark while it waits, and the window announces it.

## An approval says what it allows (protocol 44, store 33)

- **The button names the rule.** "Always allow git status" (visible), "Always allow git status and cargo test in this thread" (its
  accessible name, always in full). The words are `Permission.always`, made by `policy::rule_words_in` from the very rule an
  "Always" answer stores (`Ask.rule`), never from the step. A list too long for a button reads "Always allow these", and the line
  under the buttons and the name say it all. An edit in the thread's own folder reads "edits in this folder", elsewhere "edits in
  <folder as the thread shows it>". The line under the buttons says "Always allow means ... in this thread and its kittens, nothing
  wider. Remove it any time in Overview."
- **No button, and why.** A step no rule can cover shows no Always, and a line in its place from `Permission.never`
  (`policy::never_words`): "Neko cannot see everything this command does, so it asks every time." (a line Neko cannot read, a program
  that runs whatever it is handed), "This sends something out of your Mac (a push, a post, a publish), so Neko asks every time."
  (the list under "Never always for what sends something out"), "An answer to this counts once, so Neko asks every time." (destructive), "This file sets how your
  tools or your Mac run, so Neko asks every time." (protected paths), "Neko's own data holds the key to Neko, so Neko asks every
  time." A question, a plan and a draft have cards of their own and no such line. Both fields are kept on the row as asked
  (`always_words`, `never`), so an old row still reads from its rule.
- **The ledger is the thread's own quiet line** where the card was: "Allowed cargo test once", "Always allowing cargo test in
  this thread", "Denied rm -rf x", "Expired cargo build you stopped the run" (Stop expires what waits), and "Rule removed cargo
  test in this thread" after a removal. Kittens' cards, in Inbox and in a kitten's tab, use the same words.
- **Rules in this thread** (Overview, right pane; `get_rules` replies `rules`): each standing rule of the thread and its kittens, with
  when it was answered and **Remove** (`remove_rule`). Removing sets `rule_removed_ms` on the answer's row; `Store::always_rules`
  skips it, so the very next request asks again (daemon test `always_says_what_it_covers_lists_as_a_rule_and_a_removed_rule_asks_again`,
  QA scenario `approval-words`). Every screen hears the answer again with `removed`. Only the person's own connection can remove one.
  Two answers that made the same rule (the same lines, in any order) are one row in the list, and Remove takes every answer of that
  rule in the thread (`Store::remove_rule`; core test `rules.rs`).

## Rules by verb

A rule for a program that has verbs is the program **and** its verb, so `git status` never covers `git push`. The list is one
constant, `policy::SUBCOMMAND_PROGRAMS`: git, gh, npm, pnpm, yarn, cargo, docker, kubectl, brew, pip, pip3, uv and go. `gh`, `docker`
(compose, container, image, volume, network, system, buildx...) and `npm`, `pnpm`, `yarn` (`run <script>`) take a second word
(`gh pr view`, `npm run lint`: `policy::TWO_WORDS`). `cargo +nightly fmt` is `cargo fmt`. A program of the list with no verb, or an
option before the verb (`git -C x status`), has no rule: it asks every time. Plain tools (`ls`, `cat`, `rg`, `sed`) stay one rule for the
program. `make` is on `NEVER_ALWAYS`, not on the list: it runs whatever its Makefile says, whatever the target. `docker run|exec|cp|debug`,
`kubectl run|exec|cp|debug` and `uv|go run` run what their arguments name, so they never get a rule.

## Never always for what sends something out

Whatever the program, a command that sends, posts, publishes or pays has no "Always" (`policy::goes_out`): it still asks, Allow once is
still offered, and the card says why ("This sends something out of your Mac (a push, a post, a publish), so Neko asks every time."). The
list: `git push` and `git send-email`; `gh` `pr|issue` create, merge, close, reopen, comment, review, ready, edit, delete; `gh release`,
`gist`, `label`, `secret`, `variable` (anything but view, list, download); `gh repo` create, fork, edit, archive, rename, sync, delete;
`gh workflow|run` run, enable, disable, rerun, cancel; `gh api` with `-X` or `--method` other than GET, or any field flag; `npm|pnpm|yarn`
publish, unpublish, deprecate, dist-tag, login, access, owner; `cargo` publish, yank, login, owner; `docker` push, login; `twine upload`;
`curl` that posts (`-X` not GET or HEAD, `-d`, `--data*`, `-F`, `--form`, `-T`, `--upload-file`, `--json`); `wget --post-*`; and the mail
programs. `git reset --hard` and `git clean` (not `-n`) are destructive already (once only, no default). A rule written by hand for such a
command does not let it through either: the check is on the command, before the rules. The Outbox (`outbox.md`) holds the same kind of
step for a plugin's tools; this is its shell side, so a step a person would call "send" never has a standing yes by either door. It
does not make the push safe: Full access still lets it go ahead, as it does every command.

Neko's own **Open pull request…** and **Push** (`pull-requests.md`) are not an agent's step: they are the person's own press on a sheet that says
exactly what happens (like Commit…), run by Neko, so they ask nothing more and no Outbox card. An agent that runs `gh pr create` or `git push`
itself still asks every time, in every mode that asks. A pull request's news wakes a thread with GitHub's words marked as data; the woken run
is a run Neko starts by itself and uses the away mode above. A project may set "Push fixes to this pull request automatically" (off by
default); that is the person's standing choice for Neko's own plain `git push` of the thread's branch, never an "Always" for the agent's.

## Rules saved before verbs

A rule saved for a whole program of the list (`command:git`) would let `git push` through, so Neko **retires it on load**, not
narrows it (narrowing would guess what the person meant): `Permission` rows read from the store give it `removed`, it is dropped from
`always_rules` and from the thread's list, and its line in the thread reads "Rule removed git commands in this thread" with the reason
("This rule covered every command of the program, a push included, so Neko retired it. Answer Always again for a narrower one."). The
next such request asks, and an "Always" then makes the narrow rule. Nothing is rewritten in the store, so the row shows the same way
every time (`policy::is_legacy_rule`, core test `rules.rs`). A rule for a plain tool (`command:ls`) is kept.

## The banner

A notification's buttons (Allow once, Always allow, Deny) have fixed titles: rune-notify registers a category's actions once with
`&'static str` titles, and macOS reads an action's title from its category, so the rule's words cannot ride on the button. The banner's
body says it instead: "Inbox: ... · Always allow means git status".

## Test overrides

The tests and the QA rig point a **debug** daemon at a fake CLI, a helper of their own or shorter waits: `NEKO_CLAUDE_BIN`,
`NEKO_HOOK_HELPER`, `NEKO_MCP_HELPER`, `NEKO_HOOK_EXPIRE_MS`, `NEKO_MAX_RUNS`, `NEKO_RUN_LIMIT_MS`, `NEKO_RUN_STALL_MS`,
`NEKO_WAKE_BATCH_MS`, `NEKO_CREW_BATCH_MS`, `NEKO_CREW_WAKES_PER_HOUR`, `NEKO_INTERRUPT_GRACE_MS`, `NEKO_PLUGIN_CHECK_MS`,
`NEKO_UNDO_*`, `NEKO_RUN_END_GRACE_MS`, `NEKO_STOP_GRACE_MS`, `NEKO_FOLDERS_EVERY_MS`, `NEKO_FSEVENTS_LATENCY_MS`, `NEKO_OWN_CHANGES_MS`, `NEKO_HEAT*`, and the app's `NEKO_DAEMON_BIN`. All are read through `neko_core::dev`, which
in a release build reads none of them, so `launchctl setenv NEKO_HOOK_HELPER /bin/true` run by any agent command cannot swap the hook
of the Neko the person uses. A release build's helpers are always `current_exe()`. `cargo test --release -p neko-core --lib dev::`
proves it. (`NEKO_DATA_DIR` stays: it picks the data folder, not a check.)

## What this does not stop (the threat model)

Neko's gate is between the agent and the Mac; it is not a sandbox, and everything runs as the same user.

- **The install token.** `<data>/token` (mode 0600) lets whoever holds it speak the whole protocol: answer requests, change Settings,
  approve plugins. Any process of the same user can read it, so a command the person allowed (or one under Follow or Full) could act as
  the person. Asking before reading the data folder only covers Neko's own tools. The fix is a Unix socket checked by the peer's code
  signature, later.
- **The hook secret** is in every command's environment: it can put a request to the person, never answer one.
- **Commands** the person allowed can do anything the person can; Neko reads them, it does not contain them (`run-guard.md` for what
  outlives a run).
- **Follow Claude Code's own rules** is as safe as the person's own Claude Code settings, no more.

## Tests

`crates/neko-daemon/tests/hooks.rs`, on a temporary HOME holding the person's settings (Bash, Edit and Write allowed, auto mode,
a hook of their own): mode 1 asks nothing for a command those rules allow; mode 2 asks the same command; a read is not asked;
allow, deny (shown as denied), always allow, a destructive command, expiry and the run ending while a step waits; the helper
refuses a wrong secret and says no when it cannot reach Neko; a missing helper stops the run from starting; `hook_no_verdict`
stops the run;
the settings files are byte for byte the same afterwards. `crates/neko-core/tests/conductor.rs` covers the routing.

The gate: `crates/neko-core/src/shell.rs` (the reader), `crates/neko-core/src/policy.rs` (every bypass of an "always" rule asks:
`cargo test; curl x | sh`, `&&`, `||`, `&`, `|&`, new lines, `$( )` in and out of quotes, backticks, `<( )`, a redirect into
`~/.zshrc`, `env`, `xargs`, `python -c`, `NAME=value`, a subshell, a program named with a folder; destructive fails closed; protected
paths; a Glob outside; a skill each its own rule), `crates/neko-core/src/claude/stream.rs` (the exact internal list, Neko's names, a
Glob's pattern) and `crates/neko-daemon/tests/gate.rs` (a clowder thread outside its cat's projects refused and then allowed, a
kitten's "Always" holding for its thread and the next kitten but not another thread, a schedule asking under Follow until the Profile
says Follow, a Bash child with no `NEKO_MCP_SECRET`).
