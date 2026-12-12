# Neko's design: House (2026-11-26)

Neko's agents do the person's work; a cat is a named agent with standing rules, and a face means a cat (later a cat), so an
ordinary thread has no face: its turns have no head, and its requests and Needs you cards are led by a small dot. Warm paper on a warm window ground, large confident type, one identity colour.
This is the app's one design: there is no look switch.

## Slate (2026-12-13): the main window in T3 Code's language

The main window (sidebar, thread view, composer) is restyled in the design language of T3 Code, an MIT project; the rest of the app
follows after the owner approves. Neko keeps its own name, logo, illustrated cats and its teal, which takes the place of T3's blue (send
button, primary buttons, focus ring, links, selection). Design adapted from T3 Code's MIT source; not affiliated with T3 Tools (NOTICE).
Only numbers and shapes were taken, as rune-ui theme data and constants; no T3 source, art, icon or wordmark.

- **Theme:** `themes/slate.json` is rune-ui's `slate` theme (near-white `#fcfcfc` in light, pure black in dark, zinc neutrals, flat
  surfaces, hairlines, 14 and 12 point type in the system font, a base radius of 7, round corners). The warm paper palette, Figtree and
  the floating sidebar card are gone; `Surfaces` (hybrid, A, B) is gone with it.
- **Sidebar:** flush, 256 wide, split from the content by one hairline; light `#fafafa`, dark black. Nav rows are 32 high; a thread is a
  58 point two-line row (title 14 medium; under it the line 12 muted, the project and the age), its state at the right of the title as
  a mark and a word ("Working", "Needs you", "Failed"). The open row is the selected wash.
- **Thread:** a 736 lane. The person's words are a right-aligned bubble (the theme's `subtle` tint, corner 16, at most 80% of the
  lane); the agent's text is plain; steps are the quiet one-line rows; a code block has a hairline in light. The band reads
  `project / title` (14, the title medium). A request is a hairline card led by a shield and the amber label; only while words are
  typed elsewhere does its edge turn amber (2 points).
- **Composer:** the lane's width, corner 16, a hairline, the controls in the box's footer, a 32 point send in the teal (a flat disc at
  12% when there is nothing to send). Icons are Lucide at 16 points and a 1.75 stroke.
- **Not taken, on purpose:** T3's grain (Rune cannot draw it), the saturating backdrop blur, its pierre diff and Shiki themes, its
  provider glyphs. Still different from T3: the right pane's tabs and the Overview are Neko's own and wait for the owner's yes; the
  steps keep Neko's fold rows; the sidebar is grouped by project, where T3 lists threads flat with the project on each row.

The sections below describe House, the design Slate replaces for the main window; where they disagree (the paper colours, Figtree, the
sidebar card), Slate is right until the rest of the app follows.

## Where it lives

| File | What |
| --- | --- |
| `themes/slate.json` (was `neko.json`; see Slate above) | The colours (warm neutrals; the deep teal is the theme's `identity` ramp and role, `blue` is the kit's blue), the type steps (`type.<step>`), the scrim (`number.scrim`), radius 9.6, continuous corners, Figtree. |
| `view.rs` | `theme()` (the theme file as it is), `raised` and `well` surfaces, `state_ink`. |
| `faces.rs` | The drawn face per face id, its ground, the wash and the `NEKO_CAT_ART` override, given to rune-ui's `Portrait` (the tile, the working ring, the state dots). |
| `sidebar.rs`, `new_thread_view.rs`, `turn.rs`, `cattain_view.rs`, `review_view.rs` | The sidebar (the floating card), New thread, a turn's pieces and the receipt, a cat's thread and pane. |

## Type scale (Figtree)

| Step | Size / line | Weight | Tracking | Use |
| --- | --- | --- | --- | --- |
| xxl | 40 / 46 | 700 | −1.2 | (unused since the cat page went) |
| xl | 24 / 30 | 600 | −0.4 | Page titles, New thread's headline |
| lg | 17 / 22 | 600 | −0.2 | The section heading step: the task's title in the band, a cat's name on its tile, the Briefing's headline (400) |
| base (= md) | 15 / 22 | 400 | 0 | The agent's answers, the person's words, chrome. `md` is merged into `base` (same values): one 15 point step |
| sm | 13 / 18 | 400 | 0 | Sidebar row titles (semibold while unread), states, receipts |
| xs | 12 / 16 | 400 | 0 | A row's second line and its age (tabular) |

Nothing that matters is under 12 points. The steps are in the theme file (`type.<step>.{size, line-height, weight, tracking}`, rune-ui 0.10).

## Colour

One identity colour, the teal (the theme's `identity`; `ring` and `accent` use it): focus, the working ring, the word "working", the run counter. Amber says the
person is needed, red that something could not go on, green and red are the + and − of changes. Finished things carry no colour.
Contrast is measured from the theme by `tests/contrast.rs`: every ink on every surface at least 4.5:1, the rings and dots 3:1.

A run earns a change line only when it changed files or failed: `Changed 3 files · +19 −7 · Review · Undo`, one quiet line (the small step, the second ink, the figures green and red, Review and Undo ghost buttons; the dots between are the faint ink). A run that changed nothing gets no line (no "worked on a
branch", no branch name); what undo has to say about it is one quiet line under the answer. The files, the folder and the branch are in the right pane. The reply composer stands alone:
who answers is in the band and in its placeholder. Opening a page (Briefing, Needs you) puts the keyboard on its first item
without drawing the focus ring; the ring shows once a key moves focus, as in Mac apps.

**Surfaces: the owner's hybrid (roast batch 7, decided 2026-11-29).** The owner compared A (everything flush and flat) and B (the
inset card sidebar with texture everywhere) in real renders and chose: "I want to use B, but not everywhere. Some of these make sense
not to have a floating and texture; can be just plainer." The rule (`view::Surfaces::Hybrid`, the default):

- **The sidebar is the one thing that floats:** B's inset rounded card on its ground (8 points in, radius 14), with its texture (lit
  from above in dark, the ground lifted 8.8% toward white) and its soft shadow (`sidebar::panel`).
- **Everything else is plain:** the content area and the right pane are one flat ground, one colour per mode (`page.bg`; tested: ΔE
  under 1 in dark in `tests/sidebar_rhythm.rs`, the sidebar card may differ); no grain, no gradient fills (the theme's `raised-top`
  equals `raised-bottom`, `ink-top` equals `ink-bottom`, grain 0). Cards in the conversation and on pages (kitten cards, receipts and
  change lines, requests and questions, Needs you and Briefing cards, Settings sections) are their fill and one hairline, no shadow
  and no gradient (`view::raised`).
- **Controls keep their lit edge** (the textured send button stays); their contact shadow becomes a hairline rim (`view::flatten`).
- **Only true overlays cast a shadow:** menus, popovers, the palette, sheets, toasts.
- The open sidebar row is the selected wash. The theme's dark `surface.bg` is a step off the ground (`neutral.950`) for code blocks
  and slabs only.

A (flush sidebar) and B (texture everywhere) stay reachable in a development build for comparisons: `NEKO_SURFACES=flush` and
`NEKO_SURFACES=card`.

## New thread

The screen the app opens on (`new_thread_view.rs`; behaviour in `threads.md`). One column, centred, with the headline a little above
the middle of the content area: "What should we work on?" ("... in <project>?"), plain text in the xl step, semibold. Then the
composer, 640 points wide, four lines at rest and up to twelve as it grows, placeholder "Describe the work", and under it one row of
chips (Project; for a repository, Its own copy / Your folder and the branch a worktree starts from), each a quiet pop-up in the
chip step the composer's footer used. Under the chips, only when they apply, the notice line, the daemon-slow line and the
Briefing's line. Nothing else: no greeting, no date, no house of cats, no lists of threads (the sidebar has them). Keyboard
focus is in the composer but no focus ring is drawn until a key moves focus, as on the Briefing and Needs you. The scenes
are `new-thread`, `-typed`, `-folder`, `-in-folder`, `-place-menu`, `-branch-menu`, `-adding`, `-started`, `-busy` and `sparse-new-thread`.

## Turns, requests and cards

A turn has no head: the words are the agent's, with no portrait, name or "done" row. A request is led by a small amber dot (red if
destructive) and says "Claude asks" ("Kitten 1 asks" for a kitten); a Needs you card is led by the same dot (a plug for a
plugin). A cat's portrait appears only where a cat is the subject: its own thread (band, turns, intro, Profile), a round's card, the cats, Settings ▸ Cats and a clowder chip. A task a cat was given shows
the cat's name as quiet text in the band.

## Sidebar rhythm

One vertical rhythm for the whole sidebar, in steps of the theme's 4 point unit (`sidebar.rs`: `ROW_GAP_STEPS`, `SECTION_GAP_STEPS`,
`GROUP_GAP_STEPS`, `row_1`, `row_2`, `header`; measured from the laid-out tree by `tests/sidebar_rhythm.rs`):

| What | Value |
| --- | --- |
| A one-line row (New thread, Needs you, Briefing, Rounds, Add project…, Show more) | 36 (`metrics.row`) |
| A two-line row (a thread, a cat in Cats) | 52 (a row and one step either side) |
| A section or group header (Cats, Threads, a project) | 32 (`control.sm`: its buttons are this high) |
| Gap between any two stacked rows (a cat and its nested threads too), a header and its first row (the Threads header and its first project too), a list and Add project… | 2 (half a step) |
| Gap between project groups | 12 (3 steps) |
| Gap between sections (the nav, the cats when a cat is at work, Threads with Add project…) | 20 (5 steps) |

So a header sits 2 points over its own rows and 12 under the section above: it belongs to what is below it. Add project… is a row like the others, a row gap under the list. A section header is a label, not a row: it has no wash at rest, under
the pointer or when pressed (only the keyboard's focus ring), because a wash on a full-width pill reads as the selected row. The
earlier build gave headers the row material, so a header the pointer rested on after a click (to fold or open it) looked selected,
and its pill ran into the first thread row under it (a 1 point gap).

The sidebar is 256 points wide (`view::SIDEBAR`, fixed: a resizable split is an upstream ask).

## Threads

The section under the cats (`sidebar::threads_section`, `threads.md`). Header: "Threads", the same small semibold second-ink step as
"cats", with View (three lines of different lengths) and New thread (+) as ghost buttons at its right. Under it one group per
project: the project's name in the sm medium step in the second ink, a chevron, an amber count when something waits, and on hover
or focus its New thread and its menu; the group's header is a label, so it takes no wash. The header "Threads" and a project's name
differ in weight only, because a second weight of colour would add chrome: the owner asked for less.

A thread's row is 52 points, two lines, in the sidebar's own row material (hover, focus ring only for the keys, the open thread the
selected wash). It leads with the **status mark** (`status_mark.rs`): 12 points in a 16 point slot, an amber dot for Needs you, a red
dot for Failed, a small turning ring in the identity teal for Working, nothing for Idle. No cat's portrait leads a row any more: a
face means a cat. Line 1 is the title in the sm step (13/18; semibold while unread) with the row's whole width at rest: a 32
character title fits at 256 points (tested). Line 2 is the xs step (12/16): `Needs you: …` amber, `Failed: …` red, else the agent's
last line in the second ink, and at its right, always, the age in tabular xs in a 28 point slot. No "Working" word: the ring says
it. Under the pointer the thread's menu (three dots) lies over the title's right end on the row's own ground; it takes no width at
rest. Where the row is not under its project (the one list, Pinned, a cat's clowder) the project's name sits before the age in the
faint ink. The mark, the amber and the red are each taken toward their strong ink until they read against the panel (tested in both
looks). Nothing in a row is a portrait, a card or a badge.

### Pinned, Settled and toasts (S8)

**Pinned** is a group heading in the project headings' own step (sm medium, second ink) led by a pin glyph where a project has its chevron,
so the glyph and the chevrons share a column; it has no fold, no count and no wash. Its rows are the ordinary two-line rows. **Settled (n)**
is a fold line a control high in the faint ink (sm medium, the count tabular in xs at the right), set a row gap under its group's last row, so
a group ends in one quiet line and the next group is a section gap away. Pressing it opens ordinary rows under it; nothing is dimmed, because
a settled thread is put away, not disabled. Both keep the sidebar's one rhythm (`tests/shelf.rs`, `tests/sidebar_rhythm.rs`). The **toast** is
rune-ui's floating card at the bottom centre: a title ("Settled"), the thread's title under it in the second ink, Undo as a secondary small
button and a dismiss cross; it comes in from the bottom edge (not under Reduce Motion) and goes after the kit's 8 seconds. A refusal is the same card
with a warning icon and one line. Pictures: the scenes `threads-pinned`, `threads-settled`, `threads-settled-open`, `threads-archived`,
`threads-pinned-menu`, `threads-toast-settled` and `thread-band-menu`.

## The cats

The sidebar's section for the cats at work, under the nav and above Threads (`sidebar::cattains`). Header: "Cats", the small
semibold step in the second ink, a control high (32), no wash. A row is the 28 point portrait (ring while it works, amber dot when it
needs the person), the cat's name (base, medium; semibold while its page is open, raised pebble) and one line in the xs step: the
working task's title in the second ink, `needs you: Run a command` in amber, `working on 2` in the identity teal. A cat with several
tasks at work nests them under it as the ordinary task rows, stepped in 12 points (narrower, so the pebble and the hit area step in
too); they sit a row gap apart like every row. Napping cats are not listed and with none at work the section is absent: no header, no
empty line, and Threads rises to a group gap under the nav. The word is the owner's: cats. A cat's nested threads are the ordinary thread rows (status mark, no portrait), stepped in
so their mark starts where the cat's name does (`sidebar::nest_indent`). **A thread of a cat's clowder is in exactly one row:**
while it is nested under its cat it leaves its project's group and Pinned (`App::nested_crew`) and names its project on line 2, so
one thread is one row and the open one is the one selected row (tested). The open cat and one made this session stay in the
section even while they nap; their line is their purpose.

## Rounds

A round is a raised card (the same material and corner as a Needs you card) led by its cat's 44 point portrait; the switch, Run now and
the menu sit at the card's top right. "Next:" is the identity teal while the round will run, amber when something stops it ("Turned
itself off", "mochi is retired", "Folder missing"), the ink while it is only paused or off. One primary button at a time: New round…
is the page's, and while every round is paused Resume rounds is, with New round… stepping back to secondary. The icon is Neko's own
(`icons::ROUNDS`, two arrows chasing round); a thread a round made starts unread (its title is bold until it is opened).

## The Briefing

The page a person reads over coffee (`briefing.md`): the date in the small faint step, the window as the page title (xl, "Since
yesterday 18:00") and the headline under it at the lg step in the second ink. Then sections, each
headed at the base step with its count (amber for Needs you, the identity teal for Still working, faint otherwise):

- **Needs you** is the Needs you card itself: raised, led by a small amber or red dot.
- **Cats** (after Needs you) is a well like the lists below it: a block per cat whose digest changed, led by its 24 point
  face (the only faces on the page: a face means a cat), its name md semibold, "· wrote today 07:42" sm faint, and Open digest
  as a ghost button at the right. Under it, a small label at the xs step ("Needs you" in the warning ink, "New" in the second ink)
  over the digest's own lines at the base step, one per line and wrapped, never cut: the Needs you lines in the first ink, the New
  lines in the second, so what waits on the person reads first. "and 1 more in its digest" in sm faint. A cat made by asking is
  one row: its face, "New cat: yuzu (iOS work)" base medium, the time, Open thread; one that also wrote has "· New cat" in its
  block's head instead.
- **Finished** and **Rounds** and **Still working** are *wells* (the pressed-in surface), one per section, rows
  separated by a hairline: calmer than the cards, because nothing in them must be done. Every row is led by its thread's **status
  mark** (`status_mark.rs`: the red dot for a thread that could not finish and was not opened since, the working ring, nothing for
  one at rest), centred in a 24 point lead, the width of a cat's face, so the words of every list on the page start at one edge;
  a finished row's mark sits on its title's line. No row of a thread has a portrait or a cat's name; a clowder thread's who line ends
  "· miso's clowder" in the faint ink. How it ended ("Finished", "Could not finish", "Stopped", "Interrupted") is the sm step in the second ink with the time in tabular
  figures; the title is md semibold; the sentence base in the second ink; the files, branch and "Undone" in sm. "Open thread" is a ghost
  button at the right of the who line on every row, so every row has the same way in; Review and Undo are secondary buttons on the
  row's last line, only when the run offers them. Red is only for "could not finish" and a round that turned itself off.
- The totals are one quiet sm line, the cost note under it in xs; **Mark as read** is the one primary button, with its key in a
  keycap beside it (words, not symbols: the keycap's face has no ⌘ glyph and falls back to another font).
- Caught up is rune-ui's Empty (a check in a small well, "You're caught up"); with a request still waiting, its card follows under
  "Still waiting for you".

The Briefing's line on New thread is a well too, one row high, with the Briefing's own glyph (a sun rising over a line, `icons::BRIEFING`) and Open
briefing as a secondary button.

## Plugins

A plugin has no face: it is led by a plug (`icons::PLUGIN`, Neko's own, because rune-ui's set has none) on a quiet ground, the page's paper taken a small step toward the ink (`plugins_view::tile_ground`), so no cat's colour is borrowed and the glyph reads at 4.5:1 (tested). In a Needs you card the tile takes the room of a cat's 44 point portrait and carries its amber dot; in Settings it is 40 points. A card in Settings is the slab the agents' cards are; the approval block inside it is a well. The command line is mono, whole and wrapped (never cut), in its own well; names of what a plugin is handed are the sm step in the second ink. Check results are quiet: a check mark in the second ink for "Connected: 6 tools", red only for a failed test, the tool names in mono sm. The Add sheet is rune-ui's Dialog at 560 points: a text area, then what the paste will add (one well per server), notes, one quiet line; many servers scroll inside the sheet so Add stays on screen at 760 × 560.

## Kittens

A kitten has a number and no face, so nothing in its look borrows a cat's colour. **The card** is the receipt's material (raised, lit from above in dark) with one row of 56 points per kitten and a hairline between rows, so three kittens are one card, not three. Line 1 is `Kitten 1` (semibold, first ink), its title (second ink, cut at the end), and at the right its mark and word; line 2 is "Shared folder" in the second ink and, quieter, the live last line in the third; Open is a small secondary button. Marks are the kit's neutral ones: the turning ring (second ink) for Working, a hollow ring for Queued, a tick for Done, red only for Failed, amber for a request or a question. The word is the state's only colour: the identity colour for Working, amber, red, else the second ink. **The still ring** is the working ring held still in the second ink: it is what Waiting looks like (the thread's portrait in the sidebar and the cats, the waiting line, a cat's list), because a thread that rests is not busy and must not turn. **The wake note** is a centred line in the xs step, second ink, with a hairline each side, the quietest thing in the conversation: it says why the thread is running again, and the report under it is one fold like a step's (closed, a hollow dot, "Report from Kitten 1"), opening to the summary as Markdown in the second ink, the files in mono, one a line, and the branch. **The waiting line** is the conversation's last line: the still ring, "Waiting on", and each name in the identity ink as a link (no button padding, so the sentence reads as one). **The kitten's own view** is the ordinary conversation with its head left out (no portrait, no cat name), a quiet line where the composer was, and Back and Stop as small buttons; its band is `Fix login / Kitten 1`, the thread's title a ghost button and the kitten in the heading's own weight. A request there and in Needs you is led by the number on the plugin tile's quiet ground (4.5:1), never a cat.

## The composer while it works

Quiet, because the person is mid-thought. The messages that wait are **one block** above the box in the hover tint, radius `lg`, one line
per message (the control height plus four points), a hairline between lines, no border of its own: the kind in medium weight and ink
muted ("Steered", "Queued", "Interrupting"), the first line of the words in `sm` and ink faint, "waiting to be read" at the right of a
steered one, and for a queued one the ghost buttons Send now and Edit and a × (Discard). More than two queued fold behind "3 queued"
and a chevron. The **activity bar** is one line of the same height with no fill: the working ring, "2 kittens working · 1 command
running" in `sm` ink muted, a chevron; open, a line each (name in ink, the title faint, how long at the right, a × that stops it), under
the bar and above the box. The **send mode** is a chip in the toolbar ("Steer" and the up-down mark), and a faint hint line under the
box ("Return steers · ⌥Return queues · ⌘Return steers · ⇧⌘Return interrupts") shows only while words are typed and the agent works. Nothing else changes: at
rest the composer is what it was. Rendered round three of three (`composer-*` and `activity-*` scenes); the first round had a stripe per
message and a fill per row, which read as three small cards, so they became one block.

## Faces

The daemon gives each cat one of eight face ids (`neko_protocol::cats::FACES`); a new cat gets the first no active cat has, so a
person's own cats get faces from the same set. Each face is an illustration with shoulders, in `apps/neko/assets/cats/<face>.png`
(1024 by 1024, the cat in a hat or glasses on a flat colour). They are **AI-generated** (the owner made them with Figma's AI image
generator), are not MIT-licensed original work and are not covered by the MIT licence; `apps/neko/assets/cats/README.md` and
`NOTICE` say so. Each file is shipped untouched, because its embedded content credentials (a C2PA manifest in a `caBX` chunk that
names the generator and marks the image as AI-made) must stay and a resize would drop them. Neko scales at load time instead:
`faces::picture` decodes a file once, cuts it, scales it to twice the tile's size in pixels and keeps the result per size, so
nothing decodes per frame. Under 40 points the picture is cut to the head (`faces::head_crop`, a square per face chosen by eye so
the ear tips, the hat and the chin stay in); from 40 points up it is the whole picture, head and shoulders. It is never stretched.
Each face's ground colour is its picture's background, so the ring and the wash match the picture. The files are found in the app
bundle's `Resources/cats` (`scripts/build-app.sh` copies them), else in the repository (tests, `scripts/snap.sh`). If a file is
missing or unreadable, that face is drawn in vector as before (`faces::drawing`), so there is never a hole.

| Face id | Words | Picture | Ground |
| --- | --- | --- | --- |
| tabby | Tabby | red beanie | #57bdfc |
| ginger | Ginger | beret | #109290 |
| tuxedo | Tuxedo | monocle | #8ddda1 |
| calico | Calico | crown | #fdb0c0 |
| siamese | Siamese | bow tie | #c2aeed |
| void | Black | round glasses | #8caa7c |
| snow | White | chef hat | #fd6451 |
| smoke | Grey | deerstalker | #e6b41e |

A portrait in its state (`faces::portrait_in`, rune-ui's `Portrait` with `.ringed(true)` and `.state(..)`) takes the same room in
every state: a turning ring in the identity colour while the cat works (at least 2.5 points of stroke, a still arc under Reduce
Motion), an amber dot when it needs the person, a red dot when it could not go on. Ring and dot are taken toward their strong ink
until they reach 4.5:1 and 3:1 against the surface they sit on, so the amber dot is a little lighter on a light card than it was
when Neko chose it by hand.

A wash of a cat's ground (`faces::wash`; the cat page used it until S10, and `tests/contrast.rs` still holds it to its step, for when a cat needs it again). The ground is mixed into the page until the wash sits a fixed
step from the page (contrast 1.09:1 in light, 1.16:1 in dark), so the white cat's deep blue is no heavier than the grey cat's
yellow (a fixed share of the ground made the cool grounds heavy).

### The `NEKO_CAT_ART` override (development builds only)

`NEKO_CAT_ART=<folder>` holding `<face id>.png` files is looked at before the shipped illustrations, to try other art in the same
file names (a picture of another size is cropped in proportion). It is read only in a debug build (`cfg!(debug_assertions)`);
a release build never reads it.

## The harness's cyan rectangle

The thin cyan rectangle round the traffic lights in the renders is not in the app: `--chrome` (`scripts/snap.sh` passes it) tells
Rune to draw the macOS traffic-light positions and report overlapping elements, and the rectangle is that overlay. Renders
without `--chrome` have neither the lights nor the rectangle, and the delivery renders are taken without it. No element in the
band is focused at rest; the app lets Tab visit the window's own controls (`tab_visits_controls`), and a ring there is then the system's. It could not be checked in a real window here (no windows in this run).

## Motion

The working ring turns (2.4 s a turn); nothing else loops (the band's step pill and its breathing dot are gone); a receipt, a request and a Needs you card settle in (8 points
up and in); a tile's colours spring as its cat's state changes. Under Reduce Motion the ring and dot stand still and entrances fade.

## Upstream asks (rune-ui)

rune-ui 0.10.0 gave Neko the portrait, the turn header and well bubble, neutral marks, the diff's figures and foot, the theme's
identity ramp, type steps and scrim. What Neko still builds itself, and what would let it stop, is in
`docs/knowledge/rune-ui-in-neko.md`, "What rune-ui cannot do here".

## The right pane

Native and calm: a hairline at its edge (rune-ui's Split handle), the sidebar's panel material full height (not an inset card, so it reads as
part of the window's frame), no heavy cards inside it. Its header is the band's line: rune-ui's Tabs in the Pane variant (the words in
the second ink, the chosen one semibold with a 2 point underline), the pane button at the right. Sections are a small heading (sm,
semibold, the second ink) with a faint count, 24 points apart; rows are 32 to 44 points, hover on the row material, with the right slot swapping its quiet state word or age for
the row's actions under the pointer (as a thread's row does). Needs you leads with an amber dot, a kitten with its status mark and its number in semibold, the files in mono with
only the figures that say something. Overview has no card around anything. Tabs share one body that fades in when it replaces
another. The sheet under 1100 points is rune-ui's Sheet (the floating material, rounded on its free edges, a scrim) holding the same
tabs. Renders: `scripts/snap.sh` pictures `pane-overview*`, `review*`, `pane-changes-*` and `pane-kitten-*`.

## The search palette (S9)

The calmest way to get anywhere: one centred sheet in the floating material (rune-ui's Command), a bare field over a hairline, sections in
the second ink (Recent or Threads, Kittens, Cats, Projects, Actions), rows of one line with a lead (a thread's status mark in a 20 point
square, a cat's face, an icon), the title in the first ink with its matched letters semibold, and at the right the project and age in
the faint ink (a long project name is cut at 16 characters so the title keeps the room). A row found by what was said has a second line
of the words around the match, the match semibold. The highlighted row takes the selected wash. The footer names the four keys. The
sheet's top never moves; rows come and go beneath it; while an answer is awaited the rows stay and the field spins. Renders:
`scripts/snap.sh` pictures `search-*` (light, dark, 1200 by 800 and 760 by 560).

## A cat (S10)

Where a cat's character lives: its own thread. Everywhere else it is a small face or none.

- **The band:** its 28 point portrait in its state (the working ring, the amber dot), its name in the band title's step, then its
  purpose in the sm step, second ink, on the same line; the purpose gives way first when the room is short. No project name, no menu.
- **The intro** (a thread nobody wrote in): its 72 point portrait, its name in the xl step, one line in the third ink on what it
  reads and keeps. The band already says its purpose, so the intro does not repeat it.
- **Its turns** are led by a 20 point portrait and its name (sm, semibold), on the reading edge, a block gap above the first block:
  the one place a face leads turns. An ordinary thread's turns have no head.
- **The pane's Overview:** sections a 24 point gap apart, each with the small semibold heading in the second ink and its count; rows of
  a control and a bit high with the status mark in a 16 point slot (clowder) or an amber dot (needs you), a title in the sm step and a
  quiet xs line, the age at the right. "Done (n)" folds finished clowder. The files are chips in mono with their ages. New thread in its
  clowder is a secondary button; New round… is a ghost button.
- **Digest** is Markdown in the reading style, headings one step down, under a quiet "Updated 12 min ago".
- **Files:** the four files as one list (the file glyph, its name, what it is for in the second line, its age at the right); the chosen
  one below with its name in mono semibold and Reveal; RULES.md and CLOWDER.md in rune-ui's Textarea; NOTES.md and DIGEST.md in a well.
- **Profile:** a 48 point portrait with its name (lg) and state, Rename… at the right; the eight faces in one row of 30 point swatches,
  its own ringed; Purpose; Project, Model and Access as pop-up chips in a column of labels 64 points wide; its plugins; Retire… alone at
  the end.
- **Settings ▸ Cats:** each cat on the slab, its 40 point portrait (dimmed when retired), name, purpose, state and clowder count.
- **A clowder thread's band** has a quiet "miso's clowder" with its 14 point face; New thread's clowder chip has the same face and an ×.

- **Made by asking (S11):** no portrait anywhere: the character lives in its own thread. In the thread that asked, the note is the
  conversation's between-turns line (xs, second ink, a hairline each side, as a kitten's wake) with Open as a small link before the right
  hairline; it stands outside the run's fold, between the steps and the agent's words. The toast is the house toast ("Made yuzu", "A cat
  for iOS work" under it, Undo, ×), above the composer. Settings' line adds "made in “…”" to the faint facts; "Agents may make cats" is
  a switch with its help under New cat…. The refused step is an ordinary failed step whose error lists the house one per line.
  Renders: `cattain-made`, `cattain-made-toast`, `cattain-made-thread`, `cattain-made-settings`, `cattain-made-limit`.

## A cat's clowder (S12)

Calm on purpose: a clowder thread is the cat's news first, so the person sees only what is theirs and the digest.

- **The sidebar:** the cat's row is as before (portrait in its state, its line), its clowder threads at work nested under it stepped in
  12 points when two or more work, and at the right the house's amber count pill (as on Needs you and a group) when anything of its clowder
  or itself waits on the person; the row's spoken description adds "1 waiting".
- **A clowder thread its cat started:** above the conversation, where a round's thread says its round, one quiet line: the cat's 14
  point face, "Started by miso" (sm, second ink) and Open miso as a small link, on the page's ground with a hairline under it. Its brief
  and every later message of the cat's stand in the person's well at the right, so they read as messages, but each is led by the 14
  point face and "From miso" (xs, second ink) above the well: never read as the person's own words.
- **In the cat's thread:** each clowder wake is the conversation's between-turns line (xs, a hairline each side, as a kitten's wake),
  "Woken by Fix login · done" in the second ink, or "Fix login asks you" / "Fix login needs you" in amber, with Open as a small link;
  under it a fold (the hollow dot) with what it said, its question or what it waits for, and the files. The run that ended before the
  cat rested says "Waiting on its clowder (3)" on its line; the conversation ends on the still ring and "Waiting on its clowder:" with each
  title as a link (three named, then "and 2 more"). The composer says the cat waits on its clowder and that a message wakes it; it has
  Send, not Stop.
- **The Digest tab** follows DIGEST.md as the cat rewrites it, with "Updated just now".

Renders: `crew-at-work`, `crew-woken`, `crew-digest`, `crew-started-by`, `crew-sidebar` (`scripts/snap.sh`).

Renders: `cattain-thread`, `cattain-thread-new`, `cattain-digest`, `cattain-files`, `cattain-files-editing`, `cattain-files-notes`,
`cattain-profile`, `cattain-retire`, `crew-thread`, `new-thread-crew`, `sidebar-cattains-at-work`, `sidebar-cattains-quiet`,
`settings-cats`, `cat-new` (`scripts/snap.sh`).

## Settings (S16)

Calm and native, as System Settings: the page list in the content area on the page's paper (no second panel beside the sidebar's), its
rows rune-ui's `SidebarItem` in the sidebar's own rhythm (36 point rows two points apart, the selected wash and first ink, the 16 point
glyph in the second ink) with a group's gap (12) after Permissions and after Rounds & wakes. The search field (the small control, a
magnifier, a clear button once there is text) sits at the top of the list, its left edge on the band's title. While searching, a row
gains a second line in the faint ink naming what matched (52 points, a two-line row). Neko draws three glyphs of its own for the list:
a cat's head (cats), a paw (Kittens) and a drive (Storage); the rest are rune-ui's (gear, sparkle, shield, folder, bell, plug, ⌘)
and Neko's Rounds arrows.

The page: its name in the xl step, then sections a 32 point gap apart, each a md semibold heading, an optional line on what it is for
in the second ink, and its controls; facts under them in the small step and the faint ink. Cards (an agent CLI, a project, a cat)
keep their slab. A found option is marked with the identity colour's quiet tint, spread 8 points past its edges, rounded, so the page
does not move when the search changes. Renders: the `settings-*` scenes (`settings`, `-agents`, `-permissions`, `-ask`,
`-full-access`, `-signed-out`, `-workspaces`, `-cats`, `-kittens`, `-briefing`, `-notifications*`, `-shortcuts`, `-storage`, `-undo`,
`-search-undo`, `-search-notify`, `-search-miso`, `-search-none`) and `plugins*`, light and dark at 1200 by 800 and 760 by 560.

## One mark per state (roast batch 7)

Every thread's and kitten's state is drawn by `status_mark::glyph`, the same everywhere (the sidebar, the pane, a kitten's card, the
Briefing, Search, a cat's clowder, a step):

| State | Mark |
| --- | --- |
| Working | a small turning ring in the identity teal (still under Reduce Motion) |
| Waiting (on kittens, its clowder, the agents above it) | a pause glyph in the second ink (`icons::PAUSE`) |
| Queued (not started) | a dashed ring in the second ink (`icons::QUEUED`) |
| Needs you, a request, a question for the person | an amber filled dot |
| Failed | a red dot |
| Done | a tick in the second ink |
| Idle, stopped, interrupted | nothing (the words say it) |

A kitten whose question is with the agents above it waits on them, not on the person: the pause glyph, never amber. A line that folds
(a run's steps, a report, a brief) has no dot before it: its own chevron says it opens. No triangle marks a state; the band has no
step pill. The composer shows the context only over half full, in words ("62% context", rune-ui Context's words face), which opens
the breakdown and the cost. Tested in `tests/status_marks.rs`.

## The composer at rest (roast batch 7)

Placeholders are a few words, at most 24 characters: "Message Claude", "Steer Claude" (or "Queue for Claude"), "Message mochi",
"Answer the question", "Answer the request above". What the keys do is the box's tooltip. While the agent works the hints' row
under the box is kept, empty until words are typed, so the box never moves on the first key. A text field never draws a focus ring
(the caret says where typing goes); every other control rings only after Tab or an arrow key since the last pointer press. Tested in
`tests/composer.rs`.

## Buttons and requests that cannot be undone

Three tiers: primary (the ink, one per surface), secondary (raised, a hairline rim in A) and ghost. On a request that cannot be
undone, Allow once and Deny are both secondary, one weight, neither the default (Return answers nothing), with the red only in
Allow's words (`view::red_words`). Tested in `tests/keys.rs`.

## Reading measure and Review

Prose (the agent's answers, a report's summary) is set at `view::MEASURE`, 528 points: at most about 75 characters of 15 point
Figtree a line (tested in `tests/measure.rs`). Code, cards, steps and the composer keep the 680 point column (`view::COLUMN`).
Review (the pane's Changes tab) widens the pane to its maximum while it shows; Expand (⌥⌘↩, and the button by the source switch)
gives it the conversation's area so a 120 character diff line shows whole; lines that run past the edge fade (rune-ui Diff 0.11);
each file's actions are one "…" menu. The streaming caret sits at the end of the last line (rune-ui Response 0.10). The final
answer's Copy shows under the pointer or with focus. Toasts centre on the content column.
