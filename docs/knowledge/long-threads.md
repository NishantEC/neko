# Long threads (2026-12-05)

A thread draws only the turns near the viewport. Before, the whole conversation was built, laid out and painted every frame, off screen
or not: a release build took about 46 ms a frame for 500 runs and 270 ms for 2,000, against the 16 ms of a frame at sixty to the second.

## Measured (release, headless, this Mac, `tests/book_frame.rs`)

| Thread | Before | After |
| --- | --- | --- |
| 100 runs, one frame | 6.4 ms | 1.5 ms |
| 500 runs, one frame | 45 ms | 1.4 ms |
| 2,000 runs, one frame | 270 ms | 4.7 ms |
| 2,000 runs, 600 frames of a scroll | not measured | median 0.9 ms, 99th 1.6 ms, slowest 6 ms |
| Layout nodes for 500 / 2,000 runs | 24,658 / 98,158 | 952 / 952 |

Where the time went before (500 runs): building the elements 11 ms (a quarter), the rest, about 34 ms, was Rune laying out 24,658 nodes
and building the scene; text shaping was already cached (0 shaped in a steady frame). It grew faster than the runs (6x the time for 4x the
runs at 2,000). What is left at 2,000 runs is Neko's plan, one cheap pass over the book each time the view runs (grouping parts into
turns, what each run's card offers, a key for each row): about 3 ms, linear.

## How

- rune-ui `conversation` 0.11.0 (branch `feat/conversation-rows`, not tagged) has `Conversation::rows(count, estimate, key, build)`,
  which uses Rune's own `virtual_rows` (measured heights kept by key, the reader's row kept in place when a row above changes height,
  `stick_bottom` still following the end, `Tx::scroll_into_view(key)` reaching any row), and `grouped(rows)`, the same rows all built. No
  Rune change was needed.
- `task_view.rs`: `plan_of` turns the book into rows (the head: the task's own words; one row for each block: a person's part standing
  alone, a note, a run with its parts; the tail: what the thread waits on) by index, building nothing but the head and the tail.
  `build_row` builds one. A thread of more than `WINDOWED_FROM` (40) blocks uses `rows`; a shorter one uses `grouped`. Both lay the
  rows out the same way (half a turn gap above and below each row, none of its own between them), which is how the conversation looked
  before, so a thread that grows across 40 blocks changes nothing on screen (`long_thread.rs`).
- Row keys are `row-head`, `row-part-<seq>`, `row-run-<run id>`, `row-tail`. Elements inside keep the keys they had (`turn-<run>`,
  `part-<seq>-words`, `worked-<run>-trigger`) but exist only while their row is built.
- `view::theme_now()` keeps the theme of the last view for rows built later than it (the theme file is parsed once, not per row).
- The right pane's kitten conversation still builds everything (`items_of`); kitten threads are short.

## What stays

- Opening a thread shows its newest turns at once; it follows its end while words stream in; Jump to latest still works.
- Search (⌘K) jumps to a message anywhere: `reveal_key` maps `part-<seq>-words|answer` and `task-words` to the message's row, which
  `tx.scroll_into_view` reaches though it is not built. A short thread keeps the element keys.
- Opening a run's steps far up leaves the page where it is (Rune keeps the key in view while heights change).
- Copy buttons, expanding steps, unread markers and request cards are inside the rows and work as before while their row is built. A
  request card for the newest run is in the newest row, which is always built.

## Accessibility and the keyboard

Only built rows are in the accessibility tree (Rune builds no element for the rest). Each row is a group with `position_in_set` (n of
the rows) and the rows' parent says how many there are, so a screen reader hears "turn 3,971 of 4,002" and can move on; as it moves, the
area is scrolled by Rune's own scroll action on the rows (`scroll-into-view` is offered on each) and the next rows are built; not proven with a real screen reader. Reaching a far turn at once is ⌘K, or Page Up and the End key (Rune's own scroll keys, `scroll_page`). Tab goes through the built controls (the window is about five screens). A short thread (40 blocks or fewer) is entirely in the tree as before. VoiceOver itself has not been tried on a long
thread: the real tree goes stale in Rune (`voiceover.md`).

## Tests

- `tests/long_thread.rs` counts work, not time: elements and layout nodes for 500 and 2,000 runs are the same small number; every frame
  of a scroll from the end to the first words stays under a bound; a run's steps open far up with the fold not moving; a message is
  reached from `reveal_key`; the rows say where they stand; growing across the 40-block point keeps the end; words streaming into the
  newest turn keep the end.
- `tests/book_frame.rs` times a frame (16 ms in release; ten times the measure in debug).
- The rig's `long-thread`: 600 runs written with sqlite3; opens at the end; scrolls top to bottom and back; ⌘K to a message said far up;
  opens a run's steps there; Jump to latest. The driver gained a `scroll` step and `"on_screen": true` in a selector.

## Not here yet

- The plan is rebuilt each time the view runs (every frame while words stream). At 2,000 runs that is about 3 ms; a cache keyed on a
  revision of the book would remove it.
- VoiceOver on a long thread, with a real screen reader.
