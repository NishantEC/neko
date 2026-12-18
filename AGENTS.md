# Neko: rules for working here

This repository is public. Read this file first. Detailed knowledge goes in `docs/knowledge/`, one topic per file, indexed at the
bottom; keep this file small.

## Nothing private enters the repository

- No real names, employers, clients, handles, ticket keys, machine names or home folders, in files or in commit messages.
- Write placeholders instead: Asha, Lee, Acme, ENG-123, example.com, `/Users/example`, cats named miso, mochi and tofu.
- `scripts/privacy-check.sh` runs before every commit (`git config core.hooksPath .githooks`). Never skip the hook. The owner's
  private pattern file lives outside the repo and must never be committed.
- Renders and screenshots use placeholder data only. Captures of a real screen stay out of the repo.
- See `docs/knowledge/keeping-neko-public.md`.

## Other people's work

Code, prompts, text and assets from projects under **MIT, Apache-2.0 or ISC** may be copied or adapted (the owner's decision,
2026-11-28; ISC added 2026-12-13 for Lucide's icons), as long as their terms are kept: the licence text goes in `THIRD_PARTY_LICENSES/`, the project and what was taken go in
`NOTICE`, a copied or adapted file keeps the original copyright line and says it was changed, and an Apache-2.0 project's own
`NOTICE` is carried over. Nothing GPL, LGPL, AGPL, MPL, CC-BY-SA or unlicensed, and nothing from closed products (their
behaviour may inspire, never their code, text or art). Dependencies are MIT, Apache-2.0, ISC or OFL only.

## How work is done

- **Thin slices.** One user-visible slice at a time. A slice is done when it was tried in the real, launched app, its tests pass,
  nothing private is in it, licences are recorded and its doc is written.
- **No surprises.** Default to what well-made tools and Mac apps already do. Differ only with a stated reason.
- **Design in the app.** Screens are designed in the real Rune app and shown as real renders, not as mockups.
- **rune-ui.** Components are copied in by the `rune-ui` CLI and recorded in `rune-ui.lock`. Never hand-edit a copy: fix it
  upstream and run `rune-ui update`.
- **Report what is true.** If a check failed or a step was skipped, say so. Never weaken a test to make it pass.
- **Conventional commits:** `type(scope): summary`.

## Rules learned the hard way

- **Verify in a launched app.** Headless renders and tests miss whole classes of problems. After a change to the shell or a
  framework bump, launch the real app and check that its window is on screen and that its Dock menu is normal.
- **Register with the Dock on the main thread before Rune starts** (see the "Known Rune issue on macOS" section of rune-ui's
  README). Otherwise the Dock may show the app as "Application Not Responding".
- **Shell scripts under `pipefail` never pipe into `grep -q`.** It stops reading early, the writer dies of SIGPIPE and the check
  fails although it matched. Read all the input (`grep -c … >/dev/null`).
- **Stop only processes you started,** by PID. Never kill by name or pattern, and never quit, kill or reinstall an installed app
  from a build or test.
- **No paid model calls** from tests, builders or scripts. Anything that spends money asks first.
- **Keep the machine cool.** Before a heavy build, run `~/.agents/bin/machine-ok` where it exists and build only on `OK`.
- **Clean up.** Remove worktrees, build caches and temp files when a slice merges.

## Knowledge index

- [Keeping Neko public](docs/knowledge/keeping-neko-public.md) — what may not enter the repo, the placeholders, the check.
- [0001: Neko starts again](docs/decisions/0001-neko-starts-again.md) — why the repository was emptied and what the new one is built on.
- [Architecture](docs/architecture.md) — the crates, the daemon and the screens, the transport and token, the store.
- [The store](docs/knowledge/store.md) — SQLite rows per entity, the append-only event log, migrations, the clock and ids handed in.
- [The protocol](docs/knowledge/protocol.md) — requests, replies and events as JSON, versioned at hello, the WebSocket pump.
- [The app shell](docs/knowledge/app-shell.md) — the band, folding, the window's frame, menus, keyboard, accessibility, the link, Settings' pages and search.
- [rune-ui in Neko](docs/knowledge/rune-ui-in-neko.md) — installing with the CLI, never editing copies, the theme, licences, upstream asks.
- [Design: House](docs/knowledge/design.md) — the one design: type scale, colour and contrast, the colour themes (Settings ▸ Appearance ▸ Theme), the cats' faces, `NEKO_CAT_ART` (dev builds only), motion.
- [Runtimes](docs/knowledge/runtimes.md) — the agent contract, how Claude Code is found and run, the fake CLI, what is not sure yet.
- [Permissions](docs/knowledge/permissions.md) — what goes ahead, what asks, "always" covering every command of a line, protected paths, runs Neko starts by itself, test overrides, the threat model.
- [The run guard](docs/knowledge/run-guard.md) — nothing a run starts outlives it; Stop polite first; four hours of work and what counts as silence; the Mac kept awake; continuing after a restart; the known gap.
- [The transcript](docs/knowledge/transcript.md) — runs, parts, usage, write rate, interrupted runs, cost as reported.
- [Inbox](docs/knowledge/needs-you.md) — what waits for the person, the list (⌘2), notifications and their limits, the badge, `neko://`.
- [Undo](docs/knowledge/undo.md) — checkpoints at each run's start and end, the exact git commands, Review, Undo and Redo (a committed run on a neko/* branch too, Revert elsewhere), limits, housekeeping.
- [Long threads](docs/knowledge/long-threads.md) — a thread draws only the turns near the viewport (`Conversation::rows`, Rune's virtual rows): measured frames, row keys, search jumps, the accessibility tree, tests.
- [Threads](docs/knowledge/threads.md) — the words (thread, project, No project), unread, the status and its marks, a row's lines and order, View, what is not here yet.
- [Cats](docs/knowledge/cats.md) — the words (cat, clowder, kitten, napping) and the code names that stayed; a cat's own thread in its own folder, RULES.md, CLOWDER.md, NOTES.md, DIGEST.md, its clowder (`start_crew_thread`, `crew`, `message_crew`, woken at each clowder turn end, the digest, access never above the cat's), who makes a cat (only the person: New cat…, or Make cat on an agent's suggestion; a new Neko has none), what a cat can do (everything: clowder threads, browser, email, Outbox, schedules), kittens living inside threads and never shown as cats, `make_cattain` as a suggestion card, what a run is handed, the migrations (store 37 retires unused starters), what the files can never do.
- [Kittens](docs/knowledge/subagents.md) — a thread splits work into numbered kittens (subagents in code), rests with no process and is woken by their reports with `--resume`; Neko's own MCP server (`neko-daemon --mcp`), own copy (the default in git projects; shared kittens read-only), Neko's merge card, stacking, drafts, depth, the limits and heat, questions that go up (`ask_parent`, `ask_person`, `message_subagent`), `make_cattain` (a suggestion) and `list_cattains` for threads, Stop, a restart, `--strict-mcp-config`.
- [Codex](docs/knowledge/codex.md) — the second runtime through `codex app-server` (why, what is mapped, modes to approval policy and sandbox, `CODEX_HOME` accounts, moving a thread between runtimes from a summary, a kitten on Codex), what works on Codex and what does not yet, what only the real CLI can prove, `neko-fake-codex`.
- [Gemini](docs/knowledge/gemini.md) — the third runtime through `gemini --acp` (why ACP, what is mapped, modes, no steer so words queue, `GEMINI_CLI_HOME` accounts and detection by evidence, models, a kitten on Gemini, Neko's MCP server only), what works and what does not, what only the real CLI can prove, `neko-fake-gemini`.
- [Claude accounts](docs/knowledge/accounts.md) — more than one Claude login (a name and a `CLAUDE_CONFIG_DIR` folder each; Default is `~/.claude`), signed in or not from `claude auth status`, sign-in in Neko's own terminal, the thread's/cat's/project's account and the pin at the first run, each run's account, the Account chip (changeable any time), limit bars for each account, and "out of limit, one press": a card with Continue on another account (the same thread, a session of its own from a no-model summary, never automatic) or Wait.
- [Side questions and forks](docs/knowledge/side-and-fork.md) — a quick question in a read-only fork of the thread's session (⌥⌘S, `/side`), Fork from here into a new thread with its own copy from the run's end checkpoint (⌥⌘F; the whole conversation or a no-model summary), a comment on selected words (⌥⌘C); what `--fork-session` really does, what is not cut.
- [The composer while the agent works](docs/knowledge/composer.md) — Return steers, ⌥Return queues, ⌘Return interrupts; the box and its drawer (what the agent is doing, the messages that wait, a request's answers) in place of cards above the box; long prompts that grow and scroll; when a queued message is sent; the Model chip whose menu holds provider tabs, an account rail with week rings, the models and the effort slider (⌘⇧M, ⌘⇧E), then workflow and access chips (⌘⇧R, ⌘⇧A), `/plan`, never broader than who started it; what only the real CLI can prove.
- [The Catch up](docs/knowledge/briefing.md) — what happened while the person was away, built from records with no model: the window, the sections, the cats' digests, questions as cards, the morning notification and its limits, what is not here yet.
- [Workflows and house rules](docs/knowledge/recipes.md) — Just build / Build, then review / Plan, build, review: the Workflow chip (⌘⇧R), a review run after a run with changes, a project's default, schedules always just build; the house rules added to every run with `--append-system-prompt`, editable in Settings.
- [Commit and landing](docs/knowledge/commit.md) — Neko commits itself (Commit…, a message written with no model, exactly the chosen files, hooks respected, the commit is a run with its own Undo), and a landing stays a line in the thread with Undo or Revert on main.
- [Checks](docs/knowledge/checks.md) — the project's own typecheck, lint and test, read from its files, off until the person turns them on; run after a run that changed files, under the run guard; failures go back to the agent (3 schedules, then Inbox: Try again, Leave it); the Proof card; a formatter's files belong to the run's checkpoint.
- [The Project page](docs/knowledge/projects.md) — a project's name opens its page: Working, cats here, threads, schedules here, what it brings (skills, CLAUDE.md, MCP servers with approval), live from the app's own state.
- [Workspaces](docs/knowledge/workspaces.md) — folders the person added, General, removing, a missing folder, the tidy rule, Remove task, Landing (Merge or Squash into the base).
- [Schedules](docs/knowledge/rounds.md) — work that starts by itself, a cat's or nobody's, standing schedules in a cat's thread: schedules and daylight saving, missed times, overlap, the brakes (Pause automatic work), the scheduler, the test clock.
- [Timers and watches](docs/knowledge/waits.md) — `wake_me`, `watch_files`, `watch_command`: a thread rests as Waiting and is woken with `--resume`; the limits, FSEvents, checks, Stop watching, pausing.
- [The Outbox](docs/knowledge/outbox.md) — a plugin's send, post or pay is a draft card answered only by the person's own press, in every mode: the card, Edit, one at a time per cat, expiry, one banner a batch, who may answer, the sent ledger.
- [Plugins](docs/knowledge/plugins.md) — every feature as a plugin: tiers, contribution points, manifest format 2 (grants, spend, files in the digest), the plain-words approval card, MCP servers, pasting what people have, secrets in the Keychain, what a run is handed, the check, what is not here yet.
- [0002: Plugins start with MCP](docs/decisions/0002-plugins-start-with-mcp.md) — why MCP first, why the person approves digests, why no plugin is bundled.
- [0003: Every feature is a plugin](docs/decisions/0003-everything-is-a-plugin.md) — amends 0002: four tiers, contribution points, bundled-but-off plugins, the Outbox rule, three ways to add one.
- [The plugin manifest](docs/plugin-contract/manifest.md) — every field of format 2 for anyone building a plugin.
- [Channels: Telegram](docs/knowledge/channels.md) — a bundled plugin, off until the person gives a bot token and pairs one chat: Inbox as messages with buttons, the morning Catch up, replies into a thread, the owner rule, the token, the fake Bot API.
- [Usage](docs/knowledge/usage.md) — limit bars with a pace tick and a forecast, the small meter, tokens by kind with the cache-hit rate, cost as reported, a split by project, thread and kitten (⌘5); what Claude Code really reports.
- [Pull requests](docs/knowledge/pull-requests.md) — Open pull request… through the person's own `gh` (sheet, never merges), the card and Overview row, polling with backoff, React or Ignore for CI, review comments and conflicts (wakes with a centred note), Push (the person's press, or a setting), the fake `gh`.
- [Search](docs/knowledge/search.md) — ⌘K: threads by title and by what was said (FTS5), kittens, cats, projects, actions; filters, keys, the speed, the limits.
- [Email](docs/knowledge/email.md) — a bundled plugin, off until switched on: Gmail with an app password (or any IMAP/SMTP host), the password in the Keychain, a tick for each cat (none at first), read-only `email_*` tools, every send an Outbox draft card, the fake mail server, Remove.
- [The browser](docs/knowledge/browser.md) — a bundled plugin, off until switched on: a Chrome profile for each cat over CDP, `browser_*` tools, the Browser tab, Take over and I'm done, sites ask, no passwords typed by the model, Remove deletes the profiles, the fake CDP for tests.
- [The QA rig](docs/knowledge/qa.md) — `scripts/qa/run.sh`: scripted journeys of the real app on a real daemon, recorded, with a verdict; honest checks, every send's fate, the real-CLI gate (`all.sh --real`, `real-gate.sh`), replay fixtures, temporary folders.
- [The terminal and the dev server](docs/knowledge/terminal.md) — a real PTY shell in the thread's folder and one dev server per thread in the right pane (⌘J, ⌥⌘R): vt100 in the daemon, ended by pid with its session, found without a model, never the agent, Send to Claude.
- [Import from Claude Code](docs/knowledge/import.md) — past sessions as threads, only when Import is pressed: one project's folder named (never searched), the last seven days ticked, runs and steps with no Undo, `--resume` on the first follow-up, never twice, a line that cannot be read is counted, nothing leaves the Mac.
- [The Sidebar lab](docs/knowledge/sidebar-lab.md) — four sidebar designs on fake data in the real window (Help ▸ Sidebar Lab…, ⌥⌘⇧L): the overlay's controls, the option interface, never the daemon or the store.
- [Mocking](docs/knowledge/mocking.md) — `scripts/mock.sh [preset]`: the real app and the real daemon, only the data fake: `neko-mock-store` writes a real store first, live states are real threads run by the fake CLI, shuffle or a preset restarts the daemon, Neko Mock, the debug clock, no model calls, no mock mode or request; the in-app Sidebar lab is to be retired once this covers it.
- [The keyboard checklist](docs/knowledge/keyboard-checklist.md) — what every keyboard slice checks in a real window, and `keys-real`.
- [VoiceOver](docs/knowledge/voiceover.md) — the real accessibility tree goes stale in Rune: the report ready to file (not filed), and the `ax-request` window check.

## Showing a change

`scripts/show.sh` builds the current source as a development bundle (`build-app.sh --dev`: the debug build, named "Neko Dev",
its own bundle id), quits the development copy of Neko if it is open, and opens the new build with the same development data folder, so tasks made while trying one build are still there in the next. After a change is published, run
it so the person sees the latest build without doing anything. It never touches an installed Neko or its data.

## The gate

`scripts/check.sh` runs clippy's always-a-defect lints and every test in both workspaces (the app's end-to-end test starts a real
daemon; the tests run with `cargo nextest` where it is installed, a developer tool and no dependency, else with `cargo test`), then the privacy check; a test that fails is run once more alone and, if it passes, is shown and logged as flaky (`docs/knowledge/qa.md`, "Flaky tests"). Each full run names its ten slowest tests and adds a line to the gate's timing table (`scripts/gate-times.sh`, "Gate timings"). Every test runs the fake CLI as `claude` (`NEKO_CLAUDE_BIN`); none runs the real one. `--quick` compiles only; the pre-commit hook runs it. `scripts/snap.sh` renders every scene to
`/tmp/neko-s0/` (or the folder given): look at each picture before calling a change done.
