# The keyboard in a real window: a checklist (2026-11-29)

Headless tests send keys straight into the app's state. A real window adds the Mac's own key handling, focus, menus and
VoiceOver, and the roast found no real-window keyboard run since 2026-11-26. So every slice that changes the keyboard ends with this
list in the launched development app, and with `scripts/qa/run.sh keys-real --window` (the fake CLI; Ask before risky steps; real
key events; the window captured twice a second for the clip, `video.mp4`, and a verdict, `report.md`).

`keys-real` is written for roast batch 5 ("Escape never destroys", "A request never takes the keyboard", "Return opens and never
approves", "⌃2 switches threads") and passes only once that lands: run it after.

## Every keyboard slice

| # | Do | Then | In `keys-real` |
| --- | --- | --- | --- |
| 1 | Type `abc` in a thread's reply box while a request waits; press Escape | The request still waits; `abc` is still in the box; the run was not stopped | steps 12 to 17 |
| 2 | Start a thread with ⌘Return and keep typing while its request arrives | Every keystroke is in the box; no request was answered; both requests wait | steps 18 to 25 |
| 3 | With the composer focused, press ⌃2 | The second thread opens; the draft is as it was when you come back (⌘N) | steps 26 to 31 |
| 4 | In Needs you (⌘2), press Return twice quickly | The item opens; nothing is approved; both still wait | steps 32 to 37 |
| 5 | ⌘. with focus anywhere while a run works | The run stops | not yet |
| 6 | Tab through the window | A focus ring at every stop, in reading order, and no stop on something hidden | `keyboard` (headless) |
| 7 | VoiceOver on (⌘F5): move to a request card | Its buttons read "Allow `<command>` once" and "Deny `<command>`" | `ax-request` (batch 5) |
| 8 | A thread with three asks waiting (the fake CLI's `[fake:askmany]`): press 2, 1, 3, then ⇧⌘. , 2, ⇧⌘. , ⌘↩, ⌘↩ | One card, "1 of 3" to "3 of 3"; the request is allowed by the first ⌘↩ and both questions go back together by the second | `pager-keys` |
| 9 | Type `abc` in the reply box while a question waits; press 1 | The box says `abc1`; nothing was picked | `pager` tests |
| 10 | With two threads waiting, press ⇧⌘. | The other thread opens on its first ask; pressing it again comes back | `pager-next-thread` |
| 11 | Settings ▸ Shortcuts: Edit on Next unread, press ⌃⌘J; use it; press the old key; Reset | The row shows ⌃⌘J and "Changed"; ⌃⌘J opens the next unread thread, the old key does nothing; Reset brings the old key back; the Thread menu showed ⌃⌘J while it was changed | `shortcuts-change` |
| 12 | Edit on any row, press ⌘Q; then ⌘N; then Escape | ⌘Q is refused ("kept for Neko ▸ Quit Neko"), ⌘N says "Also used by New thread" with Replace and Cancel, Escape cancels; Neko did not quit and no thread opened | by hand (⌘Q would quit the rig) |

## How to run it

1. `export NEKO_TARGET=…` (a build cache of your own) and wait for `~/.agents/bin/machine-ok` to say OK.
2. `scripts/qa/run.sh keys-real --window`. It opens "Neko QA" (its own bundle and data, never the owner's) and takes focus while it
   runs, about a minute. Do not type meanwhile.
3. Read `report.md` in the run's folder, and watch `video.mp4`: the checks read what the window says to assistive technology, so a
   stale tree (qa.md, "Finding: the real window's accessibility tree goes stale") can make a check wrong; the clip shows what
   happened.
4. Items 5 to 7 by hand, in the same window, until they have journeys of their own. Write down what you saw in the slice's notes,
   whatever it was.

A slice that **adds a key** adds it to the key table (`keymap.rs`) and nowhere else: a command with an id, a name, a "when", a context and a
default chord, and a handler in `keymap::run` (or a menu item with the same id). Then the table's tests, the Shortcuts page and the menu
bar all know it, and the person can change it. A key that must never move (it means one thing by where the keyboard is) goes in as a
fixed command, so conflicts see it.
