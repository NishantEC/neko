# The app shell (S0, 2026-11-26)

`apps/neko`: the desktop app on Rune. A thin client: the state in `state.rs` is what the daemon last said plus what is on screen
(open task, draft, sidebar). Everything else is the daemon's.

## Files

| File | What it does |
| --- | --- |
| `lib.rs` | `run()`: headless runs return first; then the menu prep, the saved frame, the Dock registration, `rune::run_windows`. `poll` drains the link, follows the width, sets the title, keeps the frame, replaces the menu (again when a key changed: `Keymap::rev`). `on_key`: the key table's `Via::Window` commands, then Escape; `key_preview`/`global_keys` (the root's preview, before a field types): the key table's `Via::Typing` commands (⌃1 … ⌃9, ⌘., ⌥⌘Z, ⌥⇧⌘↑↓ by default), a request's ⌘↩ and ⌘⌫. |
| `keymap.rs` | The key table: every command's id, name, group, when it works and default key; the person's changes (prefs); matching a key event; conflicts and reserved keys; recording a new key; running a command by id. |
| `keyboard.rs`, `announce.rs`, `controls.rs` | Keyboard safety: what Stop and a waiting request act on, a request's names and words; the announcement queue; a button named by its target (until rune-ui's Button 0.9). |
| `state.rs` | `App` and what each event changes. No drawing, no I/O. |
| `view.rs` | The window: its ground and its one card, the theme and its type scale, the content band, the panels that ask (rename, remove, retire, undo anyway, new cat). |
| `sidebar/` | The sidebar (see "The sidebar" below): `model.rs` the view model both the app and the Sidebar lab map onto, `draw.rs` the one drawing (the rail of places and the panel beside it), `real.rs` the app's records as that model and what a press does, `mod.rs` the ground it sits on, the width it takes and the thread's and project's right-click menus. |
| `sidebar_lab/` | The Sidebar lab (⌥⌘⇧L): the sidebar's own drawing on fake data, and the overlay that sets every state (`sidebar-lab.md`). |
| `threads.rs`, `status_mark.rs` | The words and the order of the threads (age, second line, groups, the hold that keeps a working row in its place) and the status mark (`threads.md`). |
| `new_thread_view.rs`, `new_thread.rs` | New thread, the screen the app opens on: the headline, the composer, the chips (Project, Its own copy / Your folder, branch); its state (the place, the branch, the held send, the quiet "Started" line) (`threads.md`). |
| `task_view.rs`, `turn.rs` | The task view: the conversation, turns with no head, steps on a rail, requests led by a small dot, the receipt, the composer and its context ring. |
| `faces.rs` | The cats' portraits: a drawn face per face id on its own ground, the working ring and state dots (`design.md`). |
| `cattain.rs`, `cattain_view.rs` | A cat (`cats.md`): opening its own thread, its files and the words being edited in them, its Profile's changes; its band lead, the head of its turns, its intro, and the pane's Overview, Digest, Files and Profile. |
| `terminal.rs`, `terminal_view.rs` | A thread's terminals and dev server: what the daemon last said, keys as a terminal's bytes, scrolling, Send to Claude, the polling; the grid of mono rows with colour spans, the bar, Overview's Terminal section and the Project page's Dev server (`terminal.md`). |
| `pane.rs`, `pane_view.rs`, `review_view.rs` | The right pane: its state and words (open or shut, width, the tabs, each thread's overview), its drawing (header with tabs, Overview, a kitten's tab, the sheet), and the Changes tab (the files as rune-ui's Diff, the source switch, Undo, Redo, Copy diff). |
| `settings_view/` | Settings (⌘,): the page list and its search (`mod.rs`: `Page`, the search's entries, `Found`, the marks), the group and row kit every page is built from (`look.rs`) and one file per page (`general.rs`, `appearance.rs` … `storage.rs`; Plugins' page is `plugins_view::page`, Accounts' `accounts_view::page`). |
| `appearance.rs`, `themes.rs` | The view preferences of Settings ▸ Appearance (mode, theme, text size, conversation width): their keys in the app's prefs, `App::set_mode` and friends, and the column and measure a thread reads (`column()`, `measure()`). |
| `rounds.rs`, `rounds_view.rs` | Schedules (⌘3): the words for schedules and times, the New schedule / Edit panel's form; the page of cards and the panel (`rounds.md`). |
| `briefing.rs`, `briefing_view.rs` | The Catch up (⌘4): the words for a window, a schedule line and the totals, the state it keeps; the page (`briefing.md`). |
| `plugins.rs`, `plugins_view.rs` | Plugins: the words for a state, a check and an ask; the Add sheet's state, read live with the daemon's own `parse_mcp_json`; Settings ▸ Plugins, the Add sheet, the approval block Inbox shares, a cat's plugins (`plugins.md`). |
| `subagents.rs`, `subagents_view.rs` | Kittens: which tasks are one, what a thread's row says, the card, the wake note, the waiting line, the read-only foot, the breadcrumb ("Kittens in the app"). |
| `needs_view.rs` | Inbox (⌘2): one list of what waits for the person, answered in place (`needs-you.md`). |
| `notify.rs`, `deeplink.rs` | The notification model and its poster (a recorder outside the real window); `neko://task/<id>`. |
| `link.rs` | The supervisor thread: find or start the daemon, connect, reconnect, an inbox the window drains. |
| `window_place.rs` | Where the window was: frame from placement, restore onto the displays there are now, write once still. |
| `menu.rs`, `about.rs`, `dock.rs` | The menu bar, the About panel, the Dock registration. |
| `scenes.rs` | Placeholder data for headless pictures. |
| `ui/` | rune-ui's copies. Never edited here. |

## The window

- **One band.** 52 points across the sidebar and the content (`Titlebar::new(52)`). Rune centres the 14 point traffic lights in it
  (top-left 16, 19), so the band's centre line is y = 26. Everything in the band sits on that line (`tests/structure.rs`).
- **Dragging.** Both halves of the band are `.window_drag()`; controls in it keep their presses. Double-click zooms (AppKit's own).
- **The lights' room** is `Cx::titlebar_inset()`: where the lights end, 0 in full screen.
- **Folding.** Under 1000 points wide the sidebar (the rail and its panel) folds. ⌃⌘S hides or shows it; while it is hidden the
  content's band has Show sidebar. That choice lasts until the window crosses 1000 again. The minimum window is 760 × 560.
- **Where it was.** The normal frame is written to `~/Library/Application Support/dev.neko.app/prefs.json` (Rune's prefs, apart from
  the daemon's data) once it has been still for half a second, and at close and quit. The next launch puts it back, clamped to the
  displays present. Full screen, zoomed and minimised frames are never saved. First launch: 1200 × 800, centred.
- **Title.** The open task's title and its workspace's name ("Fix the build — acme-api"), else "Neko". A title is one short line: the first line of the person's words, cut at a word
  before 60 characters (`neko_protocol::title`, used by the daemon when it stores a task and by the app when a task arrives, so
  the sidebar, the band and the window's title always agree).
- **Closing.** ⌘W closes the window and the app keeps running (`keep_running`); the Dock icon brings it back. ⌘Q quits.

## The sidebar (option E, 2026-12-13; one card, 2026-12-16)

The owner chose option E of the Sidebar lab (`sidebar-lab.md`); it replaced the list sidebar. A 56 point **rail** of places stands
on the window's ground under the traffic lights. Everything to its right sits in **one grey rounded card** (`sidebar::card`: the old
panel card's colour, `sidebar::panel_bg`, its 14 point corner, hairline edge and soft shadow), inset 8 points from the rail and from
the window's right and bottom edges, and starting under the lights (`draw::card_top`, 44, the old panel's top). Inside the card,
where the place has one, the **panel** shows the place the rail selects, then the main area (the content, and a thread's right pane).
The panel, the content and the pane have no fill of their own: they share the card's grey. One 1 point hairline in House's `line`
token divides the panel from the main area, from the card's top to its foot (`sidebar-line`); it is the only divider, with no line
between the rail and the card (the owner, 2026-12-16: "that gray background ... the rounded thing, but for everything on the right
side"). The content's band and the pane's tab band stand above the card on the traffic lights' line (they rise out of their columns
by the card's top, so the pane's hairline, too, runs only inside the card). The drawing
is `sidebar/draw.rs`; the real app maps its records onto `sidebar::model::Side` in `sidebar/real.rs`, and the lab maps its fake data
onto the same model, so the two never differ. Design: `design.md`, "Sidebar".

**The rail.** Home ⌘1, Inbox ⌘2 (the amber count: what waits, as on the Dock), Cats, Schedules ⌘3, Catch up ⌘4, Usage ⌘5; Help
and Settings ⌘, at the foot. Every tile says its name and key in a tooltip. The lit tile is the page open in the main area, else
the panel's place (`real::lit`).

- **A panel only where a place needs one.** One rule decides it, `Place::has_panel()` (tested): Home (and its Threads page) and Cats
  show the panel (`App::side_place`, not remembered). Pressing one while a page of the rail (Inbox, Schedules, Catch up, Usage,
  Settings) is open gives the main area back to New thread; otherwise the open thread stays.
- **Inbox, Schedules, Catch up, Usage, Settings** open their page in the main area (the menu's own actions, so the rail's Inbox is
  ⌘2's page) and hide the panel: the card holds only the main area, with no hairline, and the main area takes the panel's width. The rail lights the page;
  the panel's place is kept for when Home or Cats is chosen again. A hidden panel is not drawn, so neither Tab nor VoiceOver reaches
  anything of it. **Help** opens Neko Help, as Help ▸ Neko Help does (no page, so nothing in the window changes).
- **Widths.** With the panel the main area starts 321 points in (56 + the card's 8 + 256 + the hairline), without it 64
  (`App::sidebar_width`); the card's 8 at the right makes the window's frame 329 and 72 (`App::frame_width`, which the pane, Review's
  width, the band and the composer's chips read; 16 while the sidebar is hidden, the card then inset 8 from both edges). The right
  pane belongs to a thread, and a thread is always read beside the panel, so its rules count the panel: docked and open from 1150
  points (329 + the conversation's 440 + the pane's 380 and its hairline), a sheet below (`pane::OPEN_FROM`, `pane::SHEET_BELOW`; it
  was 1134 with no card). Where the panel is hidden the rail is narrower than the traffic lights, so the content's band starts after
  them, as it does with the sidebar hidden.

**Home** (the default): "Home" with Search (⌘K) and New thread (⌘N) at the right, then:

- **Cats:** one horizontal row of the active cats, the busy ones first (waiting for you, then could not go on, then working), then the most
  recent: each its illustrated face (28 points, its ring turning while it works, a small amber or red status dot when it is waiting for you or
  its thread failed) with its name under it. A face is an option that opens the cat's page (`App::open_cattain`); it says the cat's
  name, and its state and what it is doing as its description; Left and Right move along the row as Up and Down do. "+ New cat" sits
  at the end of the row and opens the naming panel (only the person makes cats). The row has five cells (`draw::CELLS`): up to four
  cats and "+ New cat"; with more cats than that it shows the first three of the top six, "+ New cat", and ends in "All ›", which
  opens the Cats place (`draw::row_cats`). On an empty Neko the row is just "+ New cat", one compact line.
- **Threads:** the top six threads across projects: what is waiting for you, then what works, pinned first in each, then the newest
  (`App::sort_ms`, so a working row does not move). A press opens the thread. "All ›" opens every thread (a page of Home, with a back
  chevron), thirty at first.
- **Projects:** a card each (the person's projects in their order, a removed one that still has threads, No project while it has
  threads open): the folder on the project's tint, the name (it opens the Project page), the chevron that folds the card (remembered,
  `App::folded`), an amber count when something waits; its three latest threads, then "and N more" that opens the card in place.
  With no project of the person's, "Add project…". A project whose folder is not found says so on its card, in amber, with Locate…
  and Remove; a removed project that still has threads says "Earlier, removed project". Under the cards one quiet line counts what is
  snoozed and put away; a press lists them. Archived threads are out (Search finds them). A finished thread says "Done", unless Neko
  acted on it since ("Landed in main"): then its line says what Neko did.
- A thread is drawn at most twice on Home (in Threads and in its card). A kitten never has a row; a cat's own thread is the cat's row.

**Cats:** "Cats" with New cat at the right; every active cat as a two-line row (face, name, state; its purpose), its clowder threads
nested under it (folded for a napping cat), the busy ones under "At work", napping ones last under "Napping". With no cat, the
"New cat… · an assistant that keeps an area going" row.

**Menus.** A right-click on a thread's row opens its menu; on a project's card, the project's menu (see "Keyboard"). Nothing is shown
for them at rest.

**What else is drawn:** a quiet line at the panel's foot while the daemon is not there ("Starting Neko…", "Reconnecting to Neko…",
"Neko has not started"), and "Loading…" under Threads until the daemon's list arrives. The old sidebar's View menu (Group by, Show
put away, Show archived), its Pinned, Snoozed and Archived folds and its usage meter are gone with it; the put away and snoozed are in
Home's quiet line, the rest is in Search, the Thread menu and the Usage page.

Tests: `tests/sidebar.rs` (the real app's Home, Cats, Inbox, the empty state, every press, the pages and the keys, the narrow
window, the right-click menu, no button inside an option; and the drawing on the lab's data), `tests/sidebar_rhythm.rs` (the rhythm).

## Menus

Neko (About Neko with version and commit, Services, Hide, Hide Others, Show All, Quit), File (New Thread ⌘N, Search… ⌘K, Close Window ⌘W),
Edit (Rune's standard items; AppKit adds Start Dictation and Emoji & Symbols), View (New Thread ⌘1, Needs You ⌘2, Schedules ⌘3, Catch up ⌘4, Usage ⌘5, Hide/Show Sidebar ⌃⌘S, Enter/Exit Full
Screen ⌃⌘F), Thread (Stop ⌘., Pin ⇧⌘P, Put away ⇧⌘S, Archive ⌃⌘A, Mark as Unread ⇧⌘U, Snooze… ⌥⌘Z, Previous Thread ⌘[, Next Thread ⌘], Next Unread Thread ⌥⇧⌘↓, Previous Unread Thread ⌥⇧⌘↑; the
thread in view), Window (Minimize, Zoom, Bring All to Front), Help (Neko Help, registered as the help menu). Where Rune places
Thread among the top-level menus is seen only in a launched app (`menu.rs` gives it after View). Raw AppKit does three
things Rune does not: register the Help menu, remove Rune's Window ▸ Close (File has it), keep AppKit's own Enter Full Screen out.
The model is pure and tested (`menu.rs`): every key in it is the key table's (`keymap.rs`), so no key is taken twice.

## Keyboard

- Tab goes once schedule every control in reading order: the rail's places (one stop; the arrows move between them), Help and Settings
  (one stop), the panel's Search and New thread, then the panel's lists (Home: the cats' faces (one stop), + New cat, All › when
  shown, the threads, All ›, the project cards' names and chevrons and their threads, "and N more", the snoozed and put away line;
  nothing of the panel where it is hidden), the composer on New thread, then its chips in
  order (Project, Its own copy / Your folder, the branch). In a task: copy buttons, fold lines, request answers, then the composer and
  its context ring.
  `App::tab_visits_controls(true)` makes this so whatever the Mac's Keyboard Navigation setting is.
- In each of the sidebar's lists the arrow keys move through its rows (`focus_group`), a typed name goes to it, Return opens a row.
  On a project card's name or chevron Left and Right fold and open the card, and ⌥⌘↑ and ⌥⌘↓ move the project (`workspaces.md`); on
  a cat in the Cats place Left and Right fold and open its clowder; on Home's row of cats Left and Right move between the faces.
- In the composer Return sends, Shift+Return makes a new line. ⌘Return sends everywhere: in a thread it does its Settings job while the agent works (Steer by default), on New thread it starts the thread and opens it as Return does. ⇧⌘Return interrupts a working agent;
  ⌥⌘Return on New thread starts the thread without opening it (`threads.md`). Escape gives focus back.
- ⌘1 is Home (New thread in the main area, Home in the sidebar's panel), ⌘2 the Inbox page (`needs-you.md`), ⌘3 Schedules
  (`rounds.md`), ⌘4 the Catch up (`briefing.md`; ⌘↩ marks it read), ⌘5 Usage. The rail lights the page that is open.
- ⌘⇧M, ⌘⇧E and ⌘⇧A open the open thread's Model, Effort and Access chips (`composer.md`, "The chips"); they are window keys, not menu items.
- ⌘U opens the file panel to attach to the message in the thread in view (`composer.md`, "Attachments, @ and /"). 
- ⌘⇧P pins and ⌘⇧S puts away the thread in view, ⌃⌘A archives it, ⇧⌘U marks it unread, ⌘Z takes back what the newest toast offers
  to undo, ⌃1 to ⌃9 open the nth thread of the sidebar and ⌘[ and ⌘] (or ⌘⌥↑ and ⌘⌥↓) the one before and after (`threads.md`,
  "Pin, put away, archive"). ⌃digit is read by the window's preview before a focused field could type anything (⌥digit types a
  character on a Mac, so it opens nothing now). On a group's header ⌥⌘↑ and ⌥⌘↓ still move the group.
- Right-clicking a thread's row opens its menu (Pin, Put away, Mark as unread, Archive, Snooze…, Remove thread…), anchored once at
  the row's right; it does not open the thread. Right-clicking a project's card opens the project's menu (Open project, Rename…,
  Reveal in Finder, Locate…, Move up and down, Remove project…).
- ⌘K opens Search, the palette (`search.md`); with it open ← → switch category (only where they would do nothing in the field), ↑ ↓ move, ↩ opens, ⌘↩ opens beside, Tab makes a new thread of the text, Esc closes. The panel's header on Home has Search (⌘K) and New thread (⌘N).
- ⌘N goes to New thread with the keyboard in the composer, in the project of the thread in view. ⌘1 does the same. ⌘, opens
  Settings (Neko ▸ Settings…).

### Keyboard safety (roast batch 5)

No key that comes by reflex loses work or answers for the person (`keyboard.rs`, `lib.rs`; tested in `tests/keys.rs`):

- **Escape closes, goes back or gives focus back.** It never answers a request, except on the request's own card (the card or one
  of its answers has the keyboard), and never stops a run, except from the thread's composer when it has the keyboard and is empty
  (as in Claude Code). With words typed, Escape stops nothing and the words stay. A kitten opened in the main view goes back.
- **⌘. stops** the thread in view from anywhere (Thread ▸ Stop, as in Terminal and Xcode), a field with words included. A stop that
  would end kittens too asks first: "Stop the agent and 2 kittens?" (Cancel, Stop; ⌘. again is Cancel). The composer's Stop and an
  empty composer's Escape ask the same way. A kitten in view stops by itself.
- **A request never takes the keyboard from words being typed.** When one appears while the composer has the keyboard and words,
  the keyboard and the draft stay, the card's edge turns full amber, and the request is announced (assertive: "The agent asks to run
  cargo test in Fix login. Command Return allows once, Command Delete denies."). Otherwise the keyboard moves to the card, with its
  ring; Return there presses nothing.
- **⌘↩ allows once and ⌘⌫ denies** the request waiting in the thread in view, from anywhere in the window; the caps on Allow once
  and Deny say so. A destructive request has no key that allows it (⌘↩ says so aloud); ⌘⌫ still denies it.
- **The answers are named by what they act on**: "Allow cargo test once", "Always allow cargo test", "Deny cargo test"; the card is
  "The agent asks to run cargo test".
- **Thread menu** (`menu.rs`): Stop ⌘., Pin ⇧⌘P, Put away ⇧⌘S, Archive ⌃⌘A, Mark as Unread ⇧⌘U, Snooze… ⌥⌘Z, Previous Thread ⌘[, Next Thread ⌘], Next Unread Thread ⌥⇧⌘↓, Previous Unread Thread ⌥⇧⌘↑ (`threads.md`, "Snooze"). With a row's menu open its letters act: P S U A Z.
  `menu.rs`'s test fails on any chord taken twice among the menu bar and the system's items, and proves it does by binding ⇧⌘G a
  second time; `keymap.rs`'s fails on two commands that share a default where both can apply.
- Settings ▸ Shortcuts (`settings_view/shortcuts.rs`) lists all of these and changes them: see "Shortcuts" below.

## Accessibility

`tests/a11y.rs` reads the AccessKit tree of every scene at both window shapes: every focusable thing has a name, list rows have
their position and selected state, lists and fields are labelled, each page has one level-1 heading, `main` and `navigation`
landmarks exist. It holds the structure too (`structure`): nothing the keyboard reaches sits inside a control (a button inside a
button reads as one control); a control's name has no "…" inside it (a cut name; a trailing "…", a command that asks for more, is
the Mac's); a `none` role carries no name or state; a checkbox, switch or toggle says on or off; no two controls in one region (a
landmark, dialog, group or list item) share a name; and Stop, Allow once, Always allow, Deny, Approve and Decline appear at most once
in the window unless each names its target ("Stop Kitten 1"). rune-ui's Button names its face and wraps it in a hit area of role
`none`, so a name or state added after `build` landed on the wrapper: `controls.rs` draws the same face with the name and state on
it until rune-ui's Button 0.9 (`.name`, `.toggle`) is released (`rune-ui-in-neko.md`). A tool step is named with its whole phrase
and drawn cut to a line.

**Announcements are a queue** (`announce.rs`): every line said in a frame waits its turn; what needs the person goes first and
assertively, several of them become one line ("2 threads need you: Fix login, Rename the button"), polite lines follow in order.
Before, one slot held the next words and the last change of a frame overwrote it. The band has no run counter any more (it
was a polite live region that spoke at every step); nothing but the conversation is a live region while a run works (tested); the thread in view says its answer's first line once when its run is done ("Fix login is done: The tests pass."). The
conversation is still a `log` (a polite live region) while it streams: rune-ui's Conversation has no way to turn that off at this
release (`.live(false)` is on the upstream branch; `rune-ui-in-neko.md`). Toasts stay the kit's 8 seconds (paused under the pointer
or focus), not 5. Reduce Motion goes to rune-ui's theme (`Theme::with_reduced_motion`); the system's light/dark is read every frame
(`tests/structure.rs` switches it live).

In a real window, Rune at 53f6d36 stops sending structural changes to the tree once an assistive client is attached: at once in
an inactive window behind another app, and after enough change in an active one (new list rows, a request card in a long
conversation, an open menu's items). See "Finding" in `docs/knowledge/qa.md`. Not fixed: it needs Rune. The report is written,
ready to file, in `voiceover.md` (not filed yet: it goes out under the owner's name), and the rig's `ax-request` window scenario
checks the real tree for a request card's answers.

## The link

The supervisor thread reads `daemon.json` and `token`, opens a `Link`, and pushes `Connected`, each message, then `Lost` into the
inbox. When no daemon answers it starts `neko-daemon` (from `NEKO_DAEMON_BIN`, else beside the app), at most every 3 s (Retry
starts it at once), in its own process group, output appended to `<data>/daemon.log`, with a thread waiting on it. Retries back off
to 2 s. On `Connected` the window asks `subscribe`, `list_tasks` and `list_runtimes`.

## Startup order

1. `main`: the menu prep, the saved frame (one small prefs read), the Dock registration, `rune::run_windows`. Nothing here or in
   `init` touches the daemon.
2. The first frame: the shell, the sidebar ("Starting Neko…" at its foot, "Loading…" where the tasks go), New thread with a usable
   composer.
3. `on_ready` (after the first frame): `start_link` starts the link thread and returns at once. Finding or starting the daemon, the
   hello and the first lists happen on that thread; the window drains what arrives.
4. Return before the daemon answers keeps the words in the composer (`App::queued`) with a quiet line; they are sent on
   `Connected`. After 6 s without an answer (`SLOW_AFTER`) a calm line says Neko has not started, with Retry.

`tests/startup.rs` holds this: with a daemon that takes 5 s, the first frame is drawn in under a second (measured about 75 ms),
`begin_link` returns in microseconds, every frame stays quick, and a task typed meanwhile is sent and opens. A daemon that never
comes up gets the line and Retry. `lib.rs`'s own test fails if `run` or `init` reaches the link before `on_ready`.

The 2.8 s "setup in `main`" Rune once reported was macOS checking a freshly built 150 MB debug binary on its first exec (about 2 s
before `main` runs, measured with `--list-scenes` on a fresh copy), not the daemon. A second launch of the same binary does not pay it.

### Launch speed (2026-11-30)

`NEKO_TRACE_START=1` makes every start mark print a line to stderr (`trace.rs`; without the variable a mark is one load).
`scripts/trace-start.sh BINARY` launches a build in a folder and HOME of its own and prints the marks. A release build on this Mac,
warm (five launches):

| Mark | ms since `main` |
| --- | --- |
| menu prepared, saved frame read, app built (fonts registered) | 3 to 7 |
| Dock registered (must be on the main thread before Rune starts) | 36 to 51 |
| `run_windows`: displays known, then `init` (prefs read: 0.3 ms) | 54 to 76 |
| first view built (the window is made; fonts are parsed) | 88 to 134 |
| `on_ready`: the first frame is drawn and the window is up | **152 to 250, usually 155** |

The spawn to `main` is 7 to 10 ms for a binary that has run before. The target (first frame under 300 ms in release) is met, and
nothing the app does blocks it: no daemon, no network, no prefs beyond one small read. The over-a-second launches are the system's
check of a **freshly written binary** (measured: 730 to 930 ms before `main` on the first launch of a new copy of the 41 MB release
binary, 7 ms on the second), so only the first launch after an install or a build pays it, and the app cannot move it. Rune's own
part (the window and its fonts, about 110 ms of the 155) was not changed; a lazier font load would be an upstream ask, not needed now.
In the debug test the first frame is 30 to 60 ms (the window built after 28 ms), also with 28 busy loops or a release build running
beside it; `startup.rs` prints the split and the thread's CPU time, so a flake over the 1 s budget says whether the app worked or the
machine waited. The flake in `flakes.log` has not been reproduced in about twenty runs, alone and loaded.

## Signing and macOS permissions

macOS remembers what the person allowed (Documents, Desktop and Downloads access, notifications) by the app's designated
requirement. Signed ad hoc, that requirement is the exact hash of the build, so every build or install is a new app and macOS asks
for folder access again at each start. `scripts/build-app.sh` therefore signs with a stable codesigning identity when one is given
(`NEKO_SIGN_IDENTITY`, or the first line of `~/.config/neko/sign-identity`, outside the repository); the requirement becomes the
bundle id plus the certificate, and answers survive rebuilds. The first start after switching asks once more. Neko and Neko Dev have
different bundle ids, so each is asked once. With no identity, or one missing from the keychain, it signs ad hoc and says so.

## Data folder

`NEKO_DATA_DIR`, else `~/Library/Application Support/neko`. Headless runs and tests never touch it, nor the prefs, nor the Dock.

## The Task view (S1, revised after the first real run)

- **One reading column.** Every block (the person's words aside, at the right) shares one left edge and one width: steps, words,
  the answer, requests, the card, the composer. Surfaces (fold lines' hover, the card, a request, the composer) start on the edge;
  an open "Worked for" shows its steps after it on the same edge, not indented (tested at both window shapes).
- **The conversation** is rune-ui's Conversation: pinned to the newest content until the person scrolls up, then a "Jump to
  latest" pill. The person's words are a soft well at the right (`turn::person`); its copy button shows on hover or focus and takes no room while hidden. The agent's
  words (a turn has no head: no portrait, name or "done" row) are Markdown on the page, no bubble, selectable; only a run's final answer has a copy button.
- **Steps** are quiet single lines that fold, built on rune-ui's FoldLine, hung on a hairline rail in the margin with neutral marks (a tick in the third ink, a dash for denied). A shell step is its command, on one line, cut in its
  middle past 72 characters (the whole command is in the fold); other tools read as phrases ("Read src/app.rs", "Edited
  ~/notes.md", "Searched for “Settings”"). Paths inside the task's folder are relative (also when the CLI names it through `/private`: `/tmp` and `/private/tmp` are one folder); under home they start `~/`. The same rule words the step's expanded input, the request card, Inbox and notifications (`neko_protocol::paths`). A duration
  under a second is not shown. A command that exited non-zero keeps the finished mark with "exit 1" beside it; the red mark is
  only for a tool that could not run; a denied step says "Denied".
- **Thinking**: a thought with no words shows nothing. While the agent thinks and nothing else arrives, one live line says
  "Thinking…" beside the turning mark a running step has (still under Reduce Motion); while it waits on something else, "Working…", with the step it is on. The line shows no cat. A thought with words
  folds as "Thought for 12s" ("Thought" under a second).
- **Finished runs fold** behind one "Worked for 29s" line (or "Stopped after", "Interrupted after"), in every run of a task; its
  final answer and any notice stay open. The person can open it; the choice lasts for that run while the app is open. A run with
  nothing to fold shows the same line without a chevron. The live run is always open.
- **The change line** (`turn::change_line`) ends a run's fold when it changed files or failed: `Changed 3 files · +19 −7 · Review · Undo`
  in the small step, the second ink, with the figures in green and red and Review and Undo (or Redo) as ghost buttons (keys `run-<id>`,
  `-facts`, `-review`, `-undo`, `-redo`). A failed run starts with "Could not finish" in red, a stopped or interrupted one says how far
  it got, an undone one says "now undone" and offers Redo; the one quiet sentence undo sometimes has (`Offer::line`) is under it. A
  kitten's line has no buttons. It replaced the receipt card (the files, the branch, Reveal and Copy branch moved to Overview); no
  duration (the fold line has it) and no money.
- **The context ring** sits in the composer's footer: rune-ui's Context with its ring face, named "Context 31% used, 61.4k of 200k
  tokens", reached by Tab, opened by Return, Space or a press. Its popover is the kit's: context used and window, tokens in, out
  and cached, the cost when reported, and "API-equivalent, as Claude Code reports it. Not charged on a subscription." only for a
  subscription login. Escape closes it and focus goes back to the ring. Nothing else in the app shows money.
- **Permission requests**: see `permissions.md`.
- **Settings**: the line saying what the person's Claude Code rules allow sits right under the Permissions heading, in sight
  without scrolling in the default window (tested).
- **The composer** (`reply`): Return sends a follow-up; while it works Send is Stop, ⌘. stops from anywhere and Escape stops only
  from the empty composer ("Keyboard safety" above; with the context panel open, Escape closes it first). While a request waits in
  the task the composer shows Send (not Stop) and says "Answer the request above"; its tooltip says "⌘↩ allows it once, ⌘⌫ denies it"
  (only ⌘⌫ for a destructive one) until the request is answered; a request that appears while words are typed leaves them the keyboard. In the Inbox list Escape goes back,
  whatever the task behind it is doing.
- After a thread is started from New thread with Return the keyboard is in its composer. After the last Inbox item is answered it is on the
  sidebar's Inbox row.
- **The band** keeps the task's title: in a content area under 700 points (the smallest window with the sidebar shown) the folder
  line is left out and the workspace's name shortens first; the title keeps at least 140 points.
- A sidebar row leads with a status mark, not a cat's face (`threads.md`): a turning ring while it works, an amber dot when it needs
  the person (a request waits, or the run ended with a question), a red dot when it failed and has not been opened since. The title
  is bold while there is activity the person has not seen; opening the thread (and anything that arrives while it is in view and Neko
  is in front) reads it. Under the title: the thread's state as `describe` says it (`Needs you · …`, `Failed · …`, `Stopped · …`, `Waiting · …`), else the agent's last line. The band says the same after the title for a state that needs saying. The row's description says the state,
  the line and the age in words. When the run ended with a question the composer says "Answer the question. Claude is waiting for your answer", ahead of anything it rests on.
- **The task's folder** is in the pane's Overview, not in the band. A thread working in its own copy reads "acme-calc · its own copy"
  (the project, never the copy's temporary path), with the branch row below; Reveal in Finder opens the folder the work is in. A
  thread in the person's own folder shows that folder, shortened with `~` and cut in its middle. Before the copy exists (the first
  run is under way, a request waits) and outside home, it reads just the project's name ("acme-calc"): never a raw temp path
  (scene `pane-overview-working`). Copy branch beside the branch.
- **Copy** is in one place for every message, the person's, the agent's and a cat's: its top right corner, hanging over the top edge,
  shown while the pointer is on the message or the keyboard is in it, out of the flow so it moves nothing (`turn::hover_copy`).
- **A request card that arrives by itself** takes the keyboard with no focus ring; Tab, the arrows or ⌘2 show one. The window title follows the task. Finishing, failing and
  needing you are announced (`Tx::announce`).
- **New thread's Project chip** is a pop-up menu in the chip row under the composer, with the other chips: No project, the projects, "Add folder…" (the Mac's open
  panel, Rune's `native-file-dialog`, rfd). The choice is kept in the prefs (`last-workspace`). See `workspaces.md`.
- **The task's band** leads with the title (a task a cat was given shows the cat's name as quiet text, `task-cat`, that opens its page) (18 points, semibold: it leads
  and gets the room first), the run counter ("Step 4", or "5 steps · 2m 14s"), the workspace's name, a
  menu with All changes (the Changes tab on All runs) and Remove thread…, and the pane button (below) while the pane is shut. The
  band has no folder or branch line any more.
- **Page changes are cuts, then a fade in.** A page that replaces another (New thread, a task's conversation, Review, a cat's page, Needs
  you, Settings) is gone in that frame and the new one fades in on a clean page (`view::page_swap`). Rune fades a removed element
  out over a quarter second by default, so the conversation and Review were drawn one over the other when Review opened
  (QA defect 10); `tests/page_swap.rs` takes frames while the swap moves and fails if both are drawn. The pane's tab bodies swap the
  same way (`page_swap` on the body that is replaced, not on a container that stays), and the same test holds them.
- **The Changes tab's files** are rune-ui's Diff (0.10): `.stats` for a folded file's counts, `.hide_zero(true)` (a file that only gained
  lines shows no "−0"), `.selectable(true)` and `.foot(..)` for the note, Show all, Copy diff, Copy path and Reveal.
- **Settings** is a page list, as the Mac's System Settings has it (S16, below). "Open in Settings" on a plugin's Inbox card and a plugin's name on a cat's page open it on Plugins at that plugin, with the keyboard on its first control, whatever page Settings was last on.

## Plugins (app side)

- **Settings ▸ Plugins** is a compact list (one row per plugin, the Add… menu in the heading, a Catalog; `plugins.md`, "In the app") and a row opens the plugin's detail, which is a card: a plug tile, the name (and its version when it has one), where it came from, its state in words (a badge: amber where the person is needed, red for "Can't be read", green only for On), the switch once approved. While a plugin is not approved the card holds the approval block (exactly what will run, then Approve and Decline). Then its declared settings as fields (text: input and Save; secret: masked field and Set, then "Set" with Change and Remove; yes/no: a switch; choice: segmented up to three, else a select; folder: a path with Choose…), who may use it ("Every cat" or "Only some cats" with a switch per cat; none chosen sends nothing, the last cat cannot be turned off), and Test with its result and Remove… (asks first).
- **The Add sheet** (`Add MCP server…`) reads the paste while it is typed with the daemon's own code. Add stays off until it reads. A single server without a name offers a Name field. Values in `env` and `headers` are never drawn, only names; the paste lives only in the sheet's text area and is dropped when the sheet closes. `Add plugin folder…` uses the Mac's folder panel exactly as Add workspace… does (`tx.open_folder`, so the QA driver answers it with `resolve_file_dialog`).
- **Pending** is per plugin: `Ui.testing` ("Testing…", up to ten seconds, cleared if the link is lost) and `Ui.busy` (a change out). A refusal is a line on the card; one from the Inbox list brings the card back with the words.
- **A secret** is held only while it is typed, sent once and dropped; Change is its own state (`Ui.changing`), so a stray edit event never turns a set secret back into a field. Tested: the value is in no accessibility name, text or description.
- **Inbox** gives a plugin the plug tile (with the amber dot) in place of a cat's portrait, groups it under "Plugins", has no Open task (it has Open in Settings), and Approve and Decline answer nothing on Return (Space presses), as on a destructive request. Its notification has no buttons, is made only while Neko is not in front, and a click opens the list at the card.
- **A tool step** of a plugin reads "acme-docs · search", never `mcp__acme-docs__search`.

## Kittens in the app

**Questions (S7, `subagents.md` "Questions go up").** A kitten waiting on an answer: its card's second line is "Asks Claude: …" (quiet ink, the still ring: it waits on an agent), "Passed up: …", or "Asks you (via Claude): …" (amber, once it reached the person). Its wake note reads "Kitten 1 has a question" with "The question" folded under it; `message_subagent` leaves "Claude answered Kitten 1" (or "wrote to") with "The answer" folded, outside the run's fold. A thread that asked the person ends on a block led by a small amber mark: "Kitten 1 asks (via Claude)" (or "Claude asks"), the question, and "Claude did not answer it, so Neko passed it to you." when Neko passed it up; the composer says "Answer the question". A kitten's tab ends on "Kitten 1 asks the agent", the question and who has it, has no Report while it waits, and shows its parent's words in a well headed "From Claude". Scenes: `question-card`, `question-answered`, `question-answered-open`, `question-to-person`, `question-needs`, `question-kitten-tab`, `question-kitten-answered`.

A kitten (the app's word for a kitten: a helper a thread starts, numbered, with no name and no face) is a task (`Task.subagent`: its parent, its number, the thread at the top) and never a thread. `subagents.rs` holds the words and the state, `subagents_view.rs` the drawing.

- **Not listed.** The sidebar (`tasks_in`, the cats), a cat's clowder and counts, and every notification skip tasks with `subagent`; a kitten finishing says nothing (its thread's end does), but its permission request reaches Inbox like any other. When a kitten is open its thread's row is the chosen one.
- **The thread's row** (`threads::second_line`, `status_mark.rs`) says what it waits on as its second line, after Inbox and Failed and before the agent's last words: "Waiting on Kitten 1" (one live kitten and the thread waiting), "Kitten 1 working", "N kittens working", "1 kitten working, 1 waiting its turn" (a queued kitten is never counted as working: `subagents::crowd_words`), "2 draft kittens" (nothing else live), or "Reading the reports" (waiting, none live). Its mark is the working ring held still in the second ink (`Mark::Waiting`), the right side its age, and its description says "waiting". A kitten's request turns the thread's mark amber and the line reads "Inbox: Run a command · Kitten 1". Waiting is not active, so the thread is not in the cats.
- **The card** stands where `PartBody::Subagent` is: one raised card, a row (`subagent-card-<number>`) per kitten, `Kitten 1`, its title, its state at the right (Queued, Working, Inbox, Waiting, Done, Failed, Stopped, Interrupted, Has a question), where it works ("Shared folder", or "Own copy · branch neko/4f2a-1") then "· After Kitten 1" while a stacked kitten has not started, and its last line (the newest agent words' first line, else the newest step, from the transcript parts this window has of it; a thread's transcript asks once for the transcripts of its kittens it has not read, `ask_subagent_lines`), and Open (`subagent-open-<number>`, name "Open Kitten 1"). Kitten parts with only Neko's own tool steps between them are one card. In a finished run the cards are outside the "Worked for" fold, after it.
- **A draft card** (`subagent-card-<number>`, no Open): `Kitten 3`, its title, "Draft" at the right, where it works, then the prompt in a text box (`draft-prompt-<number>`, an editable Textarea; its field is `…-input`) and Discard (`draft-discard-<number>`) and Start (`draft-start-<number>`, names "Discard Kitten 3", "Start Kitten 3"). A draft is not a live kitten: it is not on the waiting line, the activity bar or the counts. A discarded draft reads "Discarded" with nothing to open. The text is kept in `App.draft_edits` and saved with `edit_draft` about 0.8 s after a change (`save_drafts`, from `poll`) and with Start.
- **Neko's own tool steps** read as words ("Started Kitten 1 · Check links"; `subagents.md`).
- **Overview** lists the kittens as a tree (12 points a level) with the place and the order before the model ("Own copy · neko/4f2a-1-2 · After Kitten 1.1"); a draft reads Draft. **Settings ▸ Kittens** has the switch `settings-ask-first-kitten` ("Ask before a thread's first kitten", off) and one line of the limits (3 at once in a thread, 8 across Neko, 3 deep, a warm Mac waits).
- **The wake note** (`PartBody::Wake`) stands before the run it started, outside its fold: "Woken by Kitten 1 · done" with a hairline each side, then a closed fold "Report from Kitten 1" (key `wake-report-<seq>`, its button `…-trigger`) holding the summary, the files and the branch.
- **The waiting line** (`waiting-line`) is the last line of a waiting thread: "Waiting on Kitten 1 and Kitten 2" with each name a link (`waiting-link-<number>`) to that kitten; "Reading the reports" when none is live. The composer of a waiting thread offers Stop, and Stop (or Escape) stops the thread and its kittens.
- **A kitten opened** has no composer: a quiet line (`subagent-readonly`) "This is Kitten 1's own conversation, to read. Say what you want changed in Fix login.", Back (`subagent-back`, to its thread; to its parent for a deeper one) and, while it works, Stop (`subagent-stop`, "Stop Kitten 1"). Its turns have no head and its requests read "Kitten 1 asks" with no portrait, answered in place. Escape goes back to the thread (it denies a waiting request first) and never stops the kitten.
- **The band** reads `Fix login / Kitten 1` (deeper, `Fix login / Kitten 1 / Kitten 1.2`): `band-title` is the heading (its name the whole breadcrumb), `crumb-thread` a button to the thread, `crumb-subagent` plain words; there is no cat and no task menu (a kitten leaves with its thread). The window's title is the same breadcrumb.
- **Inbox** reads "Kitten 1 asks" led by the number on a quiet tile, "in Fix login" as its second line and "Open Kitten 1"; the notification's body starts "Kitten 1 asks:".
- **Settings ▸ Plugins** ends its list with the switch `own-mcp`, "Also give runs my own Claude Code MCP servers", off by default, which sends `SetSettings` with `own_mcp` toggled and the other fields kept, and one line saying what on and off mean.

Scenes: `kittens-placement`, `kittens-drafts`, `kittens-limits`, `pane-kittens-deep`, `subagents-cards`, `subagents-wake`, `subagents-wake-open`, `subagents-waiting`, `subagent-view`, `subagent-asks`, `needs-subagent` (`tests/subagents.rs` holds them).

## Not done yet

- No app icon yet.

## Check in the real app (headless cannot)

The lights on the band's line, dragging by the band, double-click zoom, full screen with the sidebar folded, quit and relaunch on
one display and after unplugging a second, the Dock menu, Help's search field, one Close item (in File), About's commit.

## The composer

- **Spell check is on** (`PromptInput::spellcheck(true)`, rune-ui 0.8.1). The system's checker marks a word about a second after
  typing stops.
- **Send with nothing to send** is a raised button at rest with a faint arrow: off, but still a button. With words it is ink.
- **While the agent works** (S5, `composer.md`, `composer.rs`): the PromptInput knows one way to send, so the keys that choose a mode
  are read by `reply-block`, the column schedule it, with `on_key_preview` (before the text field sees them): Return and ⌥Return send
  as steer and queue (Settings can swap them), ⌘Return steers, ⇧⌘Return interrupts, ↑ and ↓ recall, Escape in an empty
  box stops. The button is Stop for an empty box and Send for words (the
  composer's phase follows the words). Above the box, in this order: `waiting` (the messages waiting, keys `waiting-N`, `waiting-N-send`,
  `-edit`, `-discard`, `waiting-fold`), then `activity-bar` (and `activity-list` when open: `activity-run`, `activity-kitten-N` with
  `-stop`, `activity-command-N`); the toolbar has the `send-mode` chip and its menu; under the box `reply-hints`. The keyboard stays in the
  box after a send. A message the person steered into a run is stored with no run, at a time the run was going; the conversation
  draws it after that run's block (one run is one block, with one fold and one key), not inside it.
- **Settings ▸ General** has "While Claude works", a line and a link to Settings ▸ Shortcuts, where Return, ⌥Return and ⌘Return are given their jobs.

## The right pane (S3, 2026-11-27)

A thread's own pane, `pane.rs` (state, words) and `pane_view.rs` (drawing). It belongs to the thread in view (a kitten opened in the main
view shows its thread's pane) and to no other page: New thread, Settings, Inbox, Schedules and the Catch up have none (a cat's own thread has its own tabs: `cats.md`).

- **Where it sits.** Docked, it is the right region of rune-ui's Split (`window-right`): 380 points at first, 320 to 560 and at most half
  the window, dragged by its edge (a hairline; double-click goes back to 380, the arrow keys move it), collapsing when dragged past the
  least. The conversation keeps at least 440. The pane lies in the window's card with no fill of its own, the split's hairline at its edge running from the card's top to its foot; its tab band stands above the card on the band's line. It is
  open from a window 1150 points wide until the person closes it (329 for the rail, the card's insets, the panel and its hairline, 440 for the conversation and 381 for the pane make 1150; it was 1134 with no card, 1150 with the panel's own inset card, 1100 with the list sidebar, and 1240 until 2026-12-07, which left the default 1200 window without it). The choice
  (`pane-open`) and the width (`pane-width`) are in the prefs. Under 1150 points it is a rune-ui Sheet ("Details") over the conversation's
  right edge, shut until the band's button opens it, closed by Escape, its close button or a press outside; it never opens by itself. While it is shut the thread keeps Land (the overview is read for it) above the box, as Commit… stays on the newest card, so neither is only in the pane; at 1024 the three columns cannot fit. Crossing 1150
  shuts the sheet.
- **The header** is on the band's 52 point line: rune-ui's Tabs in the Pane variant (the chosen tab semibold with a 2 point underline;
  tabs that do not fit fold into "More tabs", the chosen one staying), then the pane button (`pane-hide`, ⌥⌘B). While the pane is shut
  the same button (`pane-show`) is the band's last control, after the thread's menu.
- **Tabs, in this order:** Overview (always first), Changes (with its file count), the Browser tab when that plugin is on, a tab for each terminal of the thread (its shells, and its "Dev server": ⌘J, ⌥⌘R, `terminal.md`; each has its ×, and ⌘W on it ends the process), then a tab for each kitten opened, in the order they were
  opened (`pane-tabs-0`, `-1`, `-2` …). Overview and Changes cannot be closed; a kitten's tab has its ×, and ⌘W on a focused tab closes it
  (the tab's own key, which the File menu's Close Window ⌘W lets through first: the window closes only when no tab has focus). The
  tab shown is kept per thread while the app is open. ⌘⌥1 … ⌘⌥9 choose a tab by its place (and open the pane), ⌘⇧G and ⌘D the Changes tab, ⌘⌥B shows or hides the pane
  (View ▸ Show/Hide Pane, View ▸ Changes carry the first and the third).
- **It opens by itself** once per thread (this session) when the first kitten starts or the first changes land in the thread being
  looked at, unless the person shut it (`App::pane_proactive`); not as a sheet.
- **Overview** (`pane-overview`) reads top to bottom in five seconds, a section only when it has something: **Inbox** (an amber dot,
  what is asked, how long ago; under the pointer or focus the age gives way to Allow once and Deny for a permission, the
  kitten's asks included; a press goes to the kitten's tab), **Kittens** (the tree, 12 points a step: the status mark, "Kitten 1.1", its title, the model and "Shared folder",
  the state word and its age at the right; under the pointer a live one offers Stop; a press opens its tab), **Changes** (`+19 −7 · 3 files`, the first five files each
  with its figures and "Show all N" for the rest, Review, and Undo last run or Redo, with undo's one quiet line), **Folder and branch**
  (`~/…` cut in the middle, Reveal in Finder, Copy branch), **Waiting on** (the kittens the thread rests on), **Usage** (the context
  ring's numbers in a line; the cost stays in the ring's popover, the only place that shows money). Nothing to show: one quiet line.
  The data is the daemon's `get_overview` (the folder, the branch, the files all runs changed), asked when Overview shows and again
  when a run of the thread or of one of its kittens ends (`RunChanged`); Inbox, the tree and Usage come from what the window has.
- **Changes** (`changes-tab`): a segmented switch **This run**, **All runs**, **Uncommitted** (`changes-source-0..2`), the summary, the
  files as Diff, and under them Undo, Redo and Copy diff (`changes-foot`). Review on a run's change line opens it on that run; ⌘⇧G
  opens it on the newest run that changed something, else on all runs. Uncommitted for a folder that is not a repository says what the
  daemon says. Copy diff copies every file's lines (it asks for the ones not opened and copies when the last arrives).
- **A kitten's tab** (`pane-kitten`): the kitten's title and state, Stop while it lives and "Open in main view", the brief folded
  (`pane-kitten-brief`), and, once it is done, its report first (`pane-kitten-report`), then its conversation read-only (the same blocks as the main view, `task_view::kitten_items`, with the
  keys of whatever depends on a part's place prefixed `pane-` so no two elements of the window share one; its first words, the brief, are not said twice). Its
  requests are answered in the tab. There is no composer: steer it through the thread.
- **Open on a kitten's card** and the names in the waiting line open its tab; Command-click on Open, or "Open in main view", takes the
  kitten into the main view (breadcrumb, read-only) and takes its tab away.
- The Changes tab's badge, Overview's sections and the tab strip are checked by `tests/pane.rs`; the daemon's side by
  `crates/neko-daemon/tests/undo.rs`; the journeys by the rig's `pane-overview`, `pane-undo`, `pane-subagent-tab` and `pane-narrow`.

## Toasts (S8, 2026-11-27)

rune-ui's Toast is installed (`src/ui/toast.rs`). `App::toasts` is a `ToastHost`; `poll` in `lib.rs` calls `toasts.poll(clock, tx)` each
frame, which starts a toast's timer and asks for the wake that ends it; `view::view` mounts `Toasts` last in the overlay layer, bottom centre,
with `on_action` sending the toast's tag to `App::toast_action`. A handler without a `Tx` uses `ToastHost::push`; its timer starts at the
next `poll`. Each toast is a polite `status` live region, so it is read out without moving focus; Escape on a focused toast dismisses it.
While a composer is on screen (a thread's `reply-area`, New thread's `composer-block`) the toasts are mounted in a layer that ends at the
composer's top (`toasts-above-composer`, read from the last layout), so a toast never covers the box being typed in (S11: "Made yuzu" with
Undo arrives while the person is in that thread; `tests/structure.rs` holds that no two controls overlap). Elsewhere they sit at the
window's bottom as before. The tags: `unsettle:`, `unarchive:`, `repin:` (`shelf.rs`) and `unmake:<cat>` (`cattain.rs`, `cats.md`).

## Search (S9, 2026-11-28)

The palette is a modal over the window (`search_view::palette`, mounted by `view::view` after the dialogs and before the toasts): rune-ui's
Command in the floating material, a soft scrim, 600 points wide, its top edge a function of the window's height. It is built from
`Command::build` with Neko's own `on_key_preview` for Tab and the same scrim and layer Command's `dialog` makes (so the sheet is modal:
focus trapped, Escape and a press outside close it). State is `App::palette`; `search.md` has the rest. `poll` calls `palette_poll`
each frame (it sends the request, never the view), and `Effect::ScrollTo(key)` carries a found message's scroll to `poll`, where the
`Tx` is.

## A cat's thread (S10, 2026-11-28)

`cats.md` has what a cat is; this is where the app keeps it.

- **Opening one** (`App::open_cattain`, `open_cattain_on(cat, tab)`) opens its own thread when the app has it, else asks the daemon
  (`open_cattain`, `Asked::OpenCattain`) and opens the thread it answers, with the pane on the tab asked for (Profile after New
  cat…, Files from a file chip). The sidebar's cats row, Search, Settings ▸ Cats and a clowder thread's band all open it.
  `page_cat`, `open_cat` and the cat page are gone; nothing else replaces the content.
- **The band** (`view::content_band`) leads with `cattain_view::band_lead` for a cat's own thread and has no project name or
  thread menu (Retire is in its Profile). A clowder thread's band has a quiet "miso's clowder" (`task-cat`) with its 14 point face.
- **The conversation** (`task_view::items_of`, `run_block`): a cat's thread has no first words, so it opens on
  `cattain_view::intro` until anything is said; each turn has a header with its face and name (`turn-<run>-who`); runs have no change
  line. The composer's placeholder is "Message miso".
- **The pane** (`pane::tabs_of`): Overview, Digest, Files, Profile (and kitten tabs) for a cat's thread; `pane_sync` asks for the
  files the tab shows (all four on Overview, DIGEST.md on Digest, the chosen one on Files), once each until answered
  (`Cattains::asked`). `cattain_file_changed` replaces a file; the editor follows it unless the person has unsaved words there.
- **New thread in a clowder** (`App::new_crew_thread`): `NewThread::crew` and the clowder chip; the cat's project is chosen when it has
  one; `create_task` is sent with `crew`, which is cleared when the thread opens.
- Threads lists no cat's own thread (`Task::listed`); `a11y.rs` checks the cat's row is the chosen one while its thread is open
  and the cat is listed.

## Settings (S16, 2026-11-28)

Settings (⌘,, Neko ▸ Settings…) takes the content area: "Settings" is the band's title (level 1, `settings-title`), and under the band
a list of pages down the left (200 points and its inset, `settings-nav`) with the page beside it, one page at a time, as System Settings
and well-made Mac apps do. The segmented control is gone.

- **The pages**, in order, in three groups a group gap apart (what Neko does; the work; Neko itself). Each row is a `SidebarItem`
  (`settings-page-<slug>`, an option in the listbox `settings-page`, "Settings pages": one Tab stop, ↑ ↓ move, Return opens).

  | Page (`slug`) | On it |
  | --- | --- |
  | General (`general`) | While Claude works (a link to Shortcuts); Threads in the sidebar: Group threads (By project, One list), Show put away threads, Show archived threads (the View menu's choices, kept in step); the auto-settle week said as a fact |
  | Appearance (`appearance`) | Mode (System, Light, Dark, a small picture of Neko each); Text size (Small, Default, Large, Larger: 90, 100, 115, 130 percent) with a live sample line; Conversation width (Comfortable, Wide, Full); From macOS: Increase contrast and Reduce motion as the Mac reports them, read-only (see "Appearance" below) |
  | Agents & models (`agents`) | The agent CLIs found, with install and sign-in lines; New threads use; Model (Neko chooses none: the CLI's own applies) |
  | Permissions (`permissions`) | The three modes, the line on what the person's Claude Code rules allow (in Follow), the full-access warning; Kittens: never more access than their thread (said, not a switch) |
  | Projects (`projects`) | Each project with its folder and thread count, Rename…, Reveal in Finder or Locate…, Remove…; Add project…; Worktree branches (`neko/…`) |
  | Cats (`cattains`) | What a cat is and how many of 16 are active; New cat…; each cat with Open or Bring back (agents only suggest cats; no switch) |
  | Kittens (`kittens`) | What a kitten is; Ask before a thread's first kitten; how many work at once |
  | Schedules & wakes (`rounds`) | Automatic work: Pause automatic work (the Schedules page's brake: schedules, timers and watches); Morning Catch up: what it shows, its switch and time (moved from the old Catch up page); Timers and watches: their limits, said (`waits.md`) |
  | Notifications (`notifications`) | As before: the system's permission in words, three switches, Send a test notification |
  | Plugins (`plugins`) | As before (below) |
  | Shortcuts (`shortcuts`) | Every command with its key and when it works, a filter, Edit and Reset on each row, Reset all, and the send keys' jobs (see "Shortcuts") |
  | Storage (`storage`) | Undo history with Clear undo history… (moved from Workspaces); Worktrees (what is kept and tidied); Archived threads (how many, where to find them) |

- **The page** (`settings-scroll`, `settings-<slug>-page`) is one column at most 600 points wide, centred, and starts with its name (level 2,
  15 points semibold, `settings-page-title`, on the box's text inset); then its groups, 20 points apart. A group (`look::Group`) is a
  section name (level 3, 12 points semibold, the faint ink, 6 points above the box), the box (role group, labelled with the name:
  radius 10, the ink at 4.5 percent, no ring, no shadow) and an optional footnote (12 points, faint, 6 points under, on the 12 point
  inset). A row (`look::Row`) is at least 44 tall, 8 and 12 of padding, 10 between: a 24 point icon tile (radius 6, the box's own tint,
  a 15 point glyph in the second ink), the name (13 points) over a description (12 points, faint, wrapping), and the control at the
  right, 14 points from the text. A hairline sits between rows, from the text edge (46) to 12 from the right, never above the first
  row. A row that needs room (a list, a card, a form) is "stacked": its content stands under its text at the text's inset. Controls:
  the small switch (`look::switch`, 28 by 17, the identity colour on; rune-ui's is 36 by 22, so a compact size is an upstream ask),
  a small segmented control for two to four short choices, "Name ›" for a row that opens another page, a faint value for a read-only
  fact. Each control carries its row's name and description to assistive technology, and the row's own words are then hidden from
  it. A page another replaces is gone in that frame (`view::page_swap`). A page another replaces is gone in that frame (`view::page_swap`). Settings opens on the page it was last
  on (General the first time), with the search empty.
- **Search** (`settings-search`, rune-ui's `Input::search`, at the top of the list; ⌘F goes to it) matches every word typed against each
  page's name and words and each option's name and words (`settings_view::OPTIONS`, and the names of agents, projects, cats, plugins
  and every shortcut). The list keeps only the pages that have a match, each row's second line naming what matched ("Undo history"); the
  options found are marked on the page (`<key>-found`: the identity colour's quiet tint, spread a few points past a group's edges or laid
  over a row inside its box, so nothing moves). When the page in view is not in the list any more, the page that fits best takes its place (a page's own name or words
  first, then an option's name, then its other words; the list's order on a tie), so "undo" shows Storage though ⌘Z on Shortcuts also says
  undo. Return opens the best page. With no match the list says `No results for “…”` (`settings-no-results`) and the page stays. Escape
  in the field empties it first.
- **Search (⌘K)** has a Settings tab built from this same index (`settings_view::entries`): every page and option; choosing one opens the
  page and marks the option (`App::settings_mark`, `search.md`).
- **Appearance** (`settings_view/appearance.rs`, `appearance.rs`). These are this Mac's own view preferences, kept in the app's prefs
  (`appearance-mode`, `appearance-theme`, `appearance-text-size`, `appearance-conversation-width`) like the sidebar's grouping, never in the
  daemon. Defaults: System, House, Default, Comfortable. **Mode**: three tiles (`settings-mode-system|light|dark`, a radio group), each a drawn
  picture of Neko in that mode (System is split from top to bottom, light left, dark right), a 2 point identity ring on the chosen one.
  Light and Dark force the window's appearance through the same path the Sidebar lab uses (`LabFx::Scheme`, then `tx.set_color_scheme`),
  and the view takes that mode for its theme (the lab's choice first while it is open); System lets the Mac decide again. **Theme**: a
  gallery of colour families under Mode, three tiles to a row (`settings-theme-house|catppuccin|gruvbox|rose-pine|solarized|tokyo-night|nord|neutral`,
  a radio group), each a picture split light | dark in the family's colours, the chosen one in a 2 point accent ring; choosing one
  sets `App::theme_family` (`set_theme_family`, kept in the prefs) and the next frame builds every view from that family's file
  (`view::theme_in`), its light variant in Light and its dark one in Dark, so the window, sidebar, composer, menus and Settings follow at
  once with no restart; the Mode pictures are drawn in the chosen family too. The files, the contrast rules and what is not a theme
  colour are in `design.md`, "Themes". Search finds "Theme" and each family by name. **Text size**
  scales every step of the theme's type ramp in the theme file before it is read (`view::theme_scaled`: sizes to half points, line
  heights to whole points, tracking in proportion), so the kit's menus and key caps follow; control heights are not in the ramp and keep
  theirs. **Conversation width**: Comfortable is `view::COLUMN` (680) and `MEASURE` (528), Wide is 1.3 times each, Full has no end (the
  pane's width less its padding); the thread, its right pane's transcript and the composer's column read `appearance::column()` and
  `measure()`. **From macOS** shows Increase Contrast (`cx.system_increased_contrast()`) and Reduce Motion (`cx.is_reduced_motion()`)
  as On or Off, each with an arrow that opens System Settings ▸ Accessibility ▸ Display; Neko does not change either. Not yet: Neko's
  colours do not change under Increase contrast.
- **Not yet:** the auto-settle week as a choice, the right pane's default and Open at login need settings the daemon does not keep, so
  General says the week as a fact and has neither of the others; remapping a key.

## Shortcuts

One table is the source of every key (`keymap.rs`): each command has an id, a name, a group, a plain "when" ("Anywhere", "A thread is
open", "Settings is open"), a context that decides what can share a key, and a default chord. The menu bar (`menu::model(&Keymap, …)`),
⌘K's key hints (`menu::key_of(&Keymap, id)`), the window's own key handling (`keymap::dispatch`) and Settings ▸ Shortcuts all read it,
so changing a key changes it everywhere at once; the menu bar is rebuilt when `Keymap::rev` moves. A menu item's command id is its menu
id (`neko-pin`); the window-only ones have words of their own (`step-up`, `thread-3`, `pane-tab-2`, `chip-model`). A test
(`menu::tests::no_chord_is_written_outside_the_table`) fails when a source file writes a chord of its own.

* **What is kept.** Only the person's changes: a map from a command id to a chord ("" is None), and the roles of the send keys when
  they differ from today's. They are in the app's prefs (`prefs.json`, key `keymap`, with the window frame and the notification
  switches), not in the daemon's store: nothing in the protocol or the store changed. A chord that is the default again is no change.
  What is read back is dropped when it names a command that is gone, a fixed one, or a chord that does not parse.
* **The page.** A filter, Reset all (asks first), "Send keys while Claude works", then a list per group (Threads, Navigation, Composer,
  Panes, Window, Fixed keys), each row Command | Key | When with Edit (and Reset on a changed row). Under 1000 points wide the "when"
  moves under the name. A changed row has a dot and says "Changed" to VoiceOver.
* **Edit** takes the next chord pressed (`App::record_key`, before anything else sees a key, in the window's preview and in `on_key`).
  Escape cancels; Backspace clears to None; a chord with no ⌘ or ⌃ is refused (a bare key or ⌥ or ⇧ would be taken from typing; F-keys
  are fine). A chord the system or the app's own menus keep (⌘Q, ⌘H, ⌘Tab, ⌘Space, ⌘C, ⌘V, the screenshots…) cannot be taken: the row
  says whose it is and goes on waiting. A chord a **fixed** command has (Escape, ⌘↩ and ⌘⌫ on a request, Send, New line…) is refused the
  same way. A chord another editable command has where both can apply (`Ctx::overlaps`: Anywhere meets everything, a thread meets its
  composer, the other contexts meet only themselves) says "Also used by Next thread." under the row with Replace (the other command is
  left with no key) or Cancel.
* **Fixed keys** are listed in their own group, with a "Fixed" in place of Edit, so the page tells the whole truth and conflicts see
  them: Escape's jobs, ⌘↩ and ⌘⌫ on a waiting request, ⌘Z after a toast, Send, New line, ↑ in an empty composer, ⌥⌘↩ on New thread,
  Inbox's and the Catch up's ⌘↩, the digits that pick an answer on the card above the composer, a thread menu's letters. ⇧⌘. (Next that is waiting for you) is an ordinary command of the table.
* **Send keys.** Return, ⌥Return and ⌘Return each have a job while Claude works: steer, queue or interrupt (a segmented control each,
  with a preview line). Today's order is the default (Return steers, ⌥Return queues, ⌘Return steers); ⇧⌘Return always
  interrupts, and ⇧Return is always a new line. At rest ⌘Return sends and nothing else changes. They replace Settings' old "Return
  steers or queues" choice (`Settings.queue_first` stays in the protocol, and an install that had chosen "queues" starts with Return
  and ⌥Return swapped until the person changes them here). `composer::mode_of` reads `App::send_keys()`.
* **Search.** Settings' search and ⌘K's Settings tab find the page and each command by its name, group, when, key and other words
  (`settings_view::entries`).
* **Checking.** `tests/shortcuts.rs` (the page, Edit, Escape and Backspace, conflict with Replace and Cancel, reserved and fixed keys,
  Reset and Reset all, the changed key working at once in the window, in the menu model and in ⌘K, the send keys), the unit tests in
  `keymap.rs` and `menu.rs`, and the QA scenario `shortcuts-change` (`scripts/qa/run.sh shortcuts-change --window`). The keyboard
  checklist (`keyboard-checklist.md`) says what to try in a real window.
* **A terminal tab with the keyboard** (`App::term.focused`) gets every key a shell can use. A command whose chord has no ⌘ (⌃1 … ⌃9, any ⌃ or ⌥ chord the person gives one) is skipped there (`keymap::dispatch`), and its "when" says so ("not in a terminal"). A chord with ⌘ is never sent to a shell, so every ⌘ command still works inside a terminal: ⌘J (show or hide it), ⌥⌘R, ⌥⇧⌘O and ⌥⇧⌘W (the dev server), ⌘K, ⌘N, ⌘., the panes, the pages. The terminal's keys are in their own group, Terminal (`terminal.md`).

## An inactive window keeps updating (checked 2026-12-06, Rune 53f6d36)

Question: does the window freeze while Neko is not the active app? **No.** Measured on a debug build with a throwaway data folder
and the fake CLI streaming (`[fake:long:40]`), capturing only Neko's own window by id (`screencapture -l`), one second apart:

- **Active:** 4 captures, 4 different pictures.
- **Inactive but visible** (another app frontmost, grey traffic lights, window beside it): 6 captures, 6 different pictures, the
  words advancing (word226 to word341 in five seconds). Nothing needs a click.
- **Fully covered** by another app's window: 4 identical captures (the window pauses, which is macOS's normal power saving).
  0.4 s after uncovering, the first capture already showed the current words.

Where Rune decides: only occlusion. `window_occluded` / `surface_occluded` (`crates/rune/src/platform/macos/surface.rs`) read
`NSWindow.occlusionState` and wgpu declines a drawable for an occluded window; `covered_step` (`window.rs`) runs updates and timers
without painting and puts away on uncovering. Focus and `isActive` are not consulted, so there is no setting to change and Neko needs no
workaround. The earlier stale pictures of an "inactive" window most likely came from a window that was covered or from the
accessibility tree (the finding in `qa.md`), not from the picture. Re-check after a Rune bump with the same steps.
