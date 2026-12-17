# The Sidebar lab (2026-12-13)

The owner chose option E of the lab (a rail of places, Home with cats, threads and project cards) and it became the real sidebar
(app-shell.md, "The sidebar"). The other options (A refined list, B project cards, C rail and panel, D inbox by state, F Home with
Now) were deleted; their renders are in the private design folder's `sidebar-study/archive/`.

What is left is E's state tool: the real sidebar's own drawing, fed by fake data, with an overlay that sets every state, so the
owner can look at any shape of data in the installed app. It is a development tool that ships in the release build, hidden in Help.
Only the options' drawings, their tests and their scenes were deleted: the lab's whole mock data model stays (every preset, field,
count, state and helper, Shuffle, and the deleted options' own state, `rail`, `compact` and `filter`), because the owner will use it
again.

## The mock data is for more than the sidebar

`sidebar_lab::generate`, the presets (Empty, New user, Power user, Extreme), `Counts` and the types (`Data`, `LabProject`,
`LabThread`, `LabCat`) are a seeded, placeholder-only model of a person's Neko: projects, threads in every state (waiting for you,
working, failed, done, idle; unread, snoozed, put away; pull requests, kittens; where each works) and cats with their clowders. None
of it is the sidebar's: another screen's lab or scene can take the same data and map it onto its own view model, as
`Lab::view_data` maps it onto the sidebar's.

## Opening and closing

- **Help ▸ Sidebar Lab…** or **⌥⌘⇧L** (`neko-sidebar-lab` in `keymap.rs`, changeable in Settings ▸ Shortcuts) opens it on the
  power-user preset. The same key, the overlay's ×, or Escape while the overlay has the keyboard closes it.
- While it is open the lab's sidebar stands where the real one does, at every window width (`App::sidebar_shown`), and the content
  beside it is the real app. Closing it brings back the real sidebar with the real data, untouched, the system's appearance and the
  window's size from before the lab changed them.

## One drawing

The lab draws with `sidebar::draw`, the real sidebar's code. Both the app (`sidebar::real`) and the lab (`Lab::view_data`, then
`Lab::side`) map their data onto one view model, `sidebar::model::Side`: the places, the threads, the projects, the cats and the folds. A
press names an `Act` (open a thread, a cat, a project, a place; fold; New thread…), and the `Side`'s source decides who does it:
`sidebar::real::act` in the app, `sidebar_lab::act` in the lab. So the lab can never drift from what the app shows.

In the lab a press changes only the lab: a place with a panel (Home, Threads, Cats: `Place::has_panel`) shows in the panel
(`Lab::rail`); Inbox, Schedules, Catch up, Usage, Help and Settings light their tile and hide the panel, as their pages do in the app
(`Lab::page`; `Lab::rail` is kept for when a place with a panel comes back, and `sidebar-lab-needs` shows the rail and the card
holding only the main area); a row or a button is
selected (`Lab::selected`); a fold flips. There are no menus in the lab.

## What it never does

The lab never sends anything to the daemon and never touches the store. Its data is made in memory from a seed
(`sidebar_lab::generate`); a press in it changes only `App::lab`, plus the window's own size and appearance (`LabFx`, done by
`poll`). Tested in `tests/sidebar_lab.rs`: every control and every kind of press in the sidebar is made and `App::sends_tried`
(counted in `App::send`) stays where it was, the daemon's records are unchanged, no real thread, page, Search or panel opens, and
the lab's source and the shared drawing (`sidebar/draw.rs`, `sidebar/model.rs`) have no way to a request.

## The overlay

A floating card pinned bottom-right (House's floating surface, a hairline, an overlay's shadow), draggable by its header, folding to
a pill (`Lab · fake data`). Controls: the data preset (Empty; New: 1 project, 2 threads; Power: 8 projects, 120 threads, 6 cats;
Extreme: 20 projects, 500 threads, 8 cats, long titles), steppers for projects, threads per project and cats, a stepper for each
state's count (waiting for you, working, failed, unread, PRs, kittens, snoozed, put away; the data holds exactly these), long titles, light /
dark / system, the window's width (760, 1024, 1280), Fold all, Open all and Shuffle (new data, same preset). Every change applies at
once. The panel scrolls inside when the window is short. There is no option switch: there is one design.

## Code

`apps/neko/src/sidebar_lab/`: `mod.rs` (the state, the presets, the mock data and its generator, `Lab::view_data` and `Lab::side`,
`act`, the scenes) and `overlay.rs`. Scenes: `sidebar-lab-home`, `-cats`, `-threads`, `-needs`, `-states` (a selected row, a folded card, a
card's "and N more" and the snoozed and put away list open), `-empty`, `-empty-cats`, `-new`, `-extreme`, `-extreme-cats`, `-pill`.
Tests: `tests/sidebar.rs` (the drawing on the lab's data, and the real app's sidebar) and `tests/sidebar_lab.rs` (the lab itself).
