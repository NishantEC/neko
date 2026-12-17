# The terminal and the dev server (2026-12-06; protocol 47)

A shell in the thread's own folder, and one dev server per thread, as tabs of the right pane. Behaviour from the owner's Pogon plan, item
11; nothing of Pogon's is copied. Code: `crates/neko-daemon/src/terminals.rs` (the processes and the screen), `crates/neko-core/src/terminal.rs`
(detection, no process), `crates/neko-protocol/src/terminal.rs` (the wire), `apps/neko/src/terminal.rs` and `terminal_view.rs` (the window).

## A real terminal, not a command runner

The daemon opens a pseudo-terminal (`openpty`), starts `$SHELL -l` on it as the leader of a session of its own, and parses what it prints
with **vt100** (MIT; with vte, utf8parse, unicode-width and arrayvec, all MIT or Apache-2.0: `THIRD_PARTY_LICENSES/crates.md`, `NOTICE`). So vim,
less and top work (the alternate screen), colours (16, 256 and true colour), the scrollback (2000 lines), bracketed paste and application
cursor keys. Not done: answers to a program's questions of the terminal (cursor position reports), the mouse for programs that ask for it,
and Kitty or Sixel graphics. "Open in Terminal.app" is on every shell tab for what this does not do.

Why not a simpler runner: the PTY is the same size of work as a pipe in the daemon (one `openpty`, one reader thread), the parser is a
published crate, and the window already draws mono text with colour spans (`rune::Span`), so the only new part is a row of spans per line.
Measured: a 22 row screen is 22 `text` elements; a run of 24 frames of the pane with a changing screen stays well under 16 ms of layout in
the headless runtime (the first frame of a picture is slow because it loads fonts). Rows that did not change are the same text and are not
shaped again.

## What happens

- **⌘J** opens a shell for the thread in view (the pane opens too): the first press makes one, a thread that has shells shows the first, and
  a terminal already shown shuts the pane (the shells run on). Several shells per thread (6 at most, 24 across Neko); New on a shell's bar
  adds one. The folder is the thread's own copy, else the project's folder; a thread with neither yet says its folder is made at its first
  message.
- **They survive switching threads** and the pane being shut: the daemon holds them. They end when the person closes the tab (×, or ⌘W on
  it), when the thread is removed (before its folder goes), when the window that opened them goes away (the app quit, by connection), and
  when the daemon stops. A restart of the daemon ends them all (the window forgets them on `Lost`).
- **Keys** go to the process as the bytes a terminal sends (`terminal::encode_key`): ⌘ chords stay the app's, Control letters are control
  characters, Option with the arrows moves by a word, ⇧Page Up, ⇧Page Down, ⇧Home and ⇧End and the wheel scroll the history (a full-screen
  program gets arrow keys from the wheel instead). Typing returns to the live screen. Paste ends lines in returns and uses brackets when the
  program asked.
- **Never the agent.** Nothing typed or run here reaches a run, and a terminal never asks for permission: it is the person's own shell
  (`permissions.md`). The thread's transcript has no part for it (`crates/neko-daemon/tests/terminal.rs`).
- **Send to Claude** (the bar): what is selected in the grid, else the last 40 lines (`terminal_text`), goes into the thread's message box as
  a fenced block under "Output from the terminal", after a blank line when words are there. A toast says nothing was sent; the person adds
  words and presses Send.

## The dev server

- **Found without a model**: the person's own command for the project (Project page ▸ Dev server, a settings row `dev:<project>`, no store
  change), else package.json's `dev` script, else `start` (run through the folder's package manager, the lock file picks it: the same reading
  as checks, `terminal::package_runner`). Reading never runs anything. Nothing found: Start says so and points at the Project page.
- **⌥⌘R** starts it (Pogon's ⌥⌘D is macOS's own Hide Dock, so it never reaches an app); it runs as `$SHELL -l -c <command>` in a terminal of its
  own, shown as the "Dev server" tab. **⌥⇧⌘O** shows its output, **⌥⇧⌘W** opens its address in the person's browser (`open`, their default).
- **The address** is the first localhost, 127.0.0.1, 0.0.0.0 (written localhost) or [::1] address with a port that the screen shows
  (`first_url`), so Vite's bold port is found. Another host is never taken. The tab has it as Open in browser.
- **One per thread.** A second Start while one runs asks ("Stop it and start" or "Keep it") before anything changes. Restart and Stop are on
  the tab; Stop keeps the output, and Start runs it again. Closing the tab ends it.
- **Heat and sleep.** These are the person's own, so heat never holds them back (`subagents.md`, "Limits and heat" holds only what Neko starts by
  itself); they are counted instead: at most 6 per thread and 24 in all, and a full Neko says so. They do not keep the Mac awake: the
  run guard's sleep rule is for runs and schedules (`run-guard.md`), and a dev server is not one.

## Processes, by pid

Same rule as a run: nothing a terminal starts outlives it, and only processes Neko started are touched, by pid.

1. The watcher records the shell's descendants every 200 ms with their start times (`guard::Descendants`).
2. An end sends a hang-up (a terminate for a dev server) to the shell's group and to the recorded processes, waits 1.2 s, then SIGKILL to the
   group, the recorded processes still the same, and **every process of the shell's session** (`getsid`), which finds a job the shell put in a
   group of its own that was not recorded yet. At most 4 s.
3. When the shell exits by itself, the same sweep runs at once: `sleep 300 &` then `exit` leaves nothing.
4. A pid reused by someone else is never touched (identity is pid and start time; the session sweep needs the session id to be the shell's).

Known gap: a daemon killed with SIGKILL cannot sweep; the kernel hangs up each shell's terminal as the master closes, which ends shells
and most servers, not a process that ignores SIGHUP and left the session.

## Tests

`crates/neko-daemon/tests/terminal.rs` (real `/bin/sh` on real PTYs: output seen, close, exit with a job, thread removal, the window going
away, daemon stop, nothing reaches the agent, caps, detection, the address, one dev server asks first, stop leaves nothing),
`crates/neko-core/src/terminal.rs` (detection, addresses), `apps/neko/tests/terminal.rs` and `src/terminal*.rs` (keys, colours, the cursor,
the tabs, Send to Claude, the question before a second Start), the scenes `terminal-*` (`scripts/snap.sh`), and the rig scenario
`terminal-dev-server` (the Project page's command, ⌘J, `echo hello`, a fake dev server printing Vite's lines, its link, Stop, and `sh`
checks that the server and its `sleep` are gone).

## Not here yet

A terminal's own scroll bar, the mouse for full-screen programs, a choice of
shell or font size in Settings, and answering a program's terminal queries. The real window run of `terminal-dev-server` (`--window`) fails
at its first step on the known stale accessibility tree (`qa.md`), as `checks-fix` does; the headless run passes.
