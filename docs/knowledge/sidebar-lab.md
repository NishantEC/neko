# The Sidebar lab (2026-12-13)

Four sidebar designs (A refined list, B project cards, C rail and panel, D inbox by state), drawn in the real window on fake data, so
the owner can compare them in the installed app and choose one. It is a development tool that ships in the release build, hidden in
Help.

## Opening and closing

- **Help ▸ Sidebar Lab…** or **⌥⌘⇧L** (`neko-sidebar-lab` in `keymap.rs`, changeable in Settings ▸ Shortcuts) opens it on the
  power-user preset. The same key, the overlay's ×, or Escape while the overlay has the keyboard closes it.
- While it is open the lab's sidebar stands where the real one does, at every window width (`App::sidebar_shown`), and the content
  beside it is the real app. Closing it brings back the real sidebar with the real data, untouched, the system's appearance and the
  window's size from before the lab changed them.

## What it never does

The lab never sends anything to the daemon and never touches the store. Its data is made in memory from a seed
(`sidebar_lab::generate`); a press in it changes only `App::lab`, plus the window's own size and appearance (`LabFx`, done by
`poll`). Tested in `tests/sidebar_lab.rs`: every control is pressed and `App::sends_tried` (counted in `App::send`) stays where it
was, the daemon's records are unchanged, and the lab's source has no way to a request.

## The overlay

A floating card pinned bottom-right (House's floating surface, a hairline, an overlay's shadow), draggable by its header, folding to
a pill (`Lab · A`). Controls: the option A–D (keys 1–4 while it has the keyboard), the data preset (Empty; New: 1 project, 2
threads; Power: 8 projects, 120 threads, 6 cats; Extreme: 20 projects, 500 threads, long titles), steppers for projects, threads
per project and cats, a stepper for each state's count (needs you, working, failed, unread, PRs, kittens, snoozed, settled; the data
holds exactly these), long titles, light / dark / system, the window's width (760, 1024, 1280), Fold all, Open all and Shuffle (new
data, same preset). Every change applies at once. The panel scrolls inside when the window is short.

## Code

`apps/neko/src/sidebar_lab/`: `mod.rs` (the state, the data types, the presets, the generator; its header documents the interface),
`overlay.rs`, and one file per option, `option_a.rs` … `option_d.rs`, each `pub fn view(s: &App, t: &Theme, lab: &Lab, lights: f32,
layer: &mut Vec<El>) -> El` returning the whole sidebar (the floating card from `sidebar::panel`, and C's rail beside it).
`placeholder.rs` is the plain list an option shows until it is built. Scenes: `sidebar-lab-a` … `-d` and `sidebar-lab-pill`.
