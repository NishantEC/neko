# Neko's design: House (2026-11-26)

Neko's agents do the person's work; a cat is a named agent with standing rules, and a face means a cat (later a cat), so an
ordinary thread has no face: its turns have no head, and its requests and Inbox cards are led by a small dot. Warm paper on a warm window ground, large confident type, one identity colour.
This is the app's one design: there is no look switch.

## Where it lives

| File | What |
| --- | --- |
| `themes/neko.json` | The colours (warm neutrals; the deep teal is the theme's `identity` ramp and role, `blue` is the kit's blue), the type steps (`type.<step>`), the scrim (`number.scrim`), radius 9.6, continuous corners, Figtree. |
| `view.rs` | `theme()` (the theme file as it is), `raised` and `well` surfaces, `state_ink`. |
| `faces.rs` | The drawn face per face id, its ground, the wash and the `NEKO_CAT_ART` override, given to rune-ui's `Portrait` (the tile, the working ring, the state dots). |
| `sidebar/draw.rs`, `new_thread_view.rs`, `turn.rs`, `cattain_view.rs`, `review_view.rs` | The sidebar (the rail, and the panel beside it in the window's card), New thread, a turn's pieces and the receipt, a cat's thread and pane. |

## Type scale (Figtree)

| Step | Size / line | Weight | Tracking | Use |
| --- | --- | --- | --- | --- |
| xxl | 40 / 46 | 700 | −1.2 | (unused since the cat page went) |
| xl | 24 / 30 | 600 | −0.4 | Page titles, New thread's headline |
| lg | 17 / 22 | 600 | −0.2 | The section heading step: the task's title in the band, a cat's name on its tile, the Catch up's headline (400) |
| base (= md) | 15 / 22 | 400 | 0 | The agent's answers, the person's words, chrome. `md` is merged into `base` (same values): one 15 point step |
| sm | 13 / 18 | 400 | 0 | Sidebar row titles (semibold while unread), states, receipts |
| xs | 12 / 16 | 400 | 0 | A row's second line and its age (tabular) |

Nothing that matters is under 12 points. The steps are in the theme file (`type.<step>.{size, line-height, weight, tracking}`, rune-ui 0.10).

## Colour

One identity colour, the teal (the theme's `identity`; `ring` and `accent` use it): focus, the working ring, the word "working", the run counter. Amber says the
person is needed, red that something could not go on, green and red are the + and − of changes. Finished things carry no colour.
Contrast is measured from the theme by `tests/contrast.rs` (and for every family, `tests/themes.rs`, "Themes" below): every ink on every surface at least 4.5:1, the rings and dots 3:1.

A run earns a change line only when it changed files or failed: `Changed 3 files · +19 −7 · Review · Undo`, one quiet line (the small step, the second ink, the figures green and red, Review and Undo ghost buttons; the dots between are the faint ink). A run that changed nothing gets no line (no "worked on a
branch", no branch name); what undo has to say about it is one quiet line under the answer. The files, the folder and the branch are in the right pane. The reply composer stands alone:
who answers is in the band and in its placeholder. Opening a page (Catch up, Inbox) puts the keyboard on its first item
without drawing the focus ring; the ring shows once a key moves focus, as in Mac apps.

**Surfaces: the owner's hybrid (roast batch 7, decided 2026-11-29).** The owner compared A (everything flush and flat) and B (the
inset card sidebar with texture everywhere) in real renders and chose: "I want to use B, but not everywhere. Some of these make sense
not to have a floating and texture; can be just plainer." The rule (`view::Surfaces::Hybrid`, the default):

- **One card floats: everything right of the rail** (the owner, 2026-12-16). The old panel card (inset 8, radius 14, its colour lifted
  8.8% toward white from the dark ground and a warmer step than the paper in light, a hairline edge, a soft shadow, lit from above in
  dark: `sidebar::card`, `sidebar::panel_bg`) now holds the panel, the content and the right pane; the rail and the band's strip
  above the card stand on the window's ground (`view::ground`: the dark page colour, the warm `surface` in light). One hairline in the
  card divides the panel from the main area ("Sidebar", below). This holds in every look; A keeps the card the ground's colour in dark.
- **Everything else is plain:** the panel, the content and the right pane have no fill of their own, they are the card (tested in
  `tests/sidebar_rhythm.rs`: the card is `panel_bg`, off the ground, and nothing inside it has a fill of its own); a mark, dot or ring
  in it is measured against `panel_bg`. No grain, no gradient fills (the theme's `raised-top`
  equals `raised-bottom`, `ink-top` equals `ink-bottom`, grain 0). Cards in the conversation and on pages (kitten cards, receipts and
  change lines, requests and questions, Inbox and Catch up cards, Settings sections) are their fill and one hairline, no shadow
  and no gradient (`view::raised`). On the card a raised surface is the floating white in light and, in dark, a small step above the
  card (`view::raised_fill`, B's old step above its panel; the page colour they had on the page would read as holes in the grey).
  Code blocks keep `surface.bg`, darker than the card in both modes. Text on the card keeps 4.5:1 (`tests/contrast.rs`).
- **Controls keep their lit edge** (the textured send button stays); their contact shadow becomes a hairline rim (`view::flatten`).
- **Only true overlays cast a shadow:** menus, popovers, the palette, sheets, toasts.
- The open sidebar row is the selected wash. The theme's dark `surface.bg` is a step off the ground (`neutral.950`) for code blocks
  and slabs only.

A (flat controls, no lift in dark) and B (texture everywhere) stay reachable in a development build for comparisons:
`NEKO_SURFACES=flush` and `NEKO_SURFACES=card`; the card holds everything right of the rail in both.

## Themes (2026-12-18)

Settings ▸ Appearance ▸ Theme chooses a **family**: House (the default, `themes/neko.json`), Catppuccin (Latte, Mocha), Gruvbox (Light,
Dark), Rosé Pine (Dawn, Main), Solarized (Light, Dark), Tokyo Night (Day, Night), Nord (Snow Storm, Polar Night) and Neutral (Light, Dark).
A family is one theme file with a light variant and a dark variant, so Mode still decides which shows. The old app's Glass is not
brought back. `themes::Family` lists them; `view::theme_in(family, dark, reduced_motion, size)` builds the theme every view reads
(`view::theme` and `theme_scaled` are House's, for the tests). The choice is kept in the app's prefs (`appearance-theme`, a family's
key; an unknown word is House) and the next frame is the whole window in it, with no restart: the shell, the sidebar, the composer, the
menus and Settings are all drawn from the theme's roles.

**How a theme file is made.** Each file has House's own structure (`base`, the type ramp, the ramps, every role, state, component and
number); only the colours differ. `scripts/make-theme.py` writes them from each family's published palette (`--check` fails when a file
is not what the script makes), starting from `neko.json`. The two modes share one set of ramps, so a light variant's colours sit on the
steps a light House uses (paper on `neutral.25`, ground on 100, ink on 925, second and third ink on 700 and 600, the floating white on
0) and a dark variant's on a dark House's (ground 975, slab 950, floating 900, raised 850, ink 50, second and third ink 300 and 400); a
step no role reads is mixed between its neighbours. The `blue` ramp holds the family's blue (500 in light, 400 in dark: the unread
dot's colour, `themes::blue`), the `identity` ramp its signature colour (Catppuccin's mauve, Rosé Pine's iris, Nord's frost blue, and
so on; ring, accent and the working ring), and `info`, `success`, `warning` and `danger` are the family's blue, green, yellow and red.
Which palette colour fills which role is in the script's tables. Rosé Pine has no green, so its success is foam. Tokyo Night Day is the
project's published "Tokyo Night Light"; Neutral and House are Neko's own.

**Contrast.** The family files keep House's rules, held by `tests/themes.rs` (the same lists as `tests/contrast.rs`, for every family
and look, plus the words on each tone's solid colour): every ink at least 4.5:1 on every surface, the rings and dots 3:1, a cat's wash
the same step from the card. The generator moves a palette's shade only when a rule fails (to 4.55:1, with a darker or lighter wash
among its surfaces): a quiet ink is mixed toward the ink, a hue (the identity, warning, danger, success and info inks) is made
lighter or darker with its hue and saturation kept, and a solid colour moves until the words on it read. What moved, by variant
(Latte and Mocha, Gruvbox Light and Dark, and so on; the run prints each shade's old and new value):

- Catppuccin Latte: third ink; the identity, danger, success, warning and info inks (the green and the yellow the most). Mocha: none.
- Gruvbox Light: the success, warning and info inks. Dark: third ink; the identity, danger and info inks.
- Rosé Pine Dawn: both quiet inks (Dawn's muted and subtle are under 3:1 on its paper); every tone's ink; the identity solid. Main: both
  quiet inks; the danger and info inks; the info solid.
- Solarized Light: both quiet inks; every tone's ink; the identity solid. Dark: both quiet inks; every tone's ink; the identity solid.
- Tokyo Night Day: third ink; every tone's ink (a little). Night: both quiet inks; the identity, danger and info inks (a little).
- Nord Snow Storm: every tone's ink (the green and the yellow far darker); the identity solid. Polar Night: third ink; every
  tone's ink (the red the most: Nord's red is 3:1 on the lifted card, so its "failed" ink is a pale rose).
- Neutral Light: third ink; every tone's ink. Dark: both quiet inks; the identity, danger and info inks; the identity solid.

**The gallery** (`settings_view/appearance.rs`): under Mode, a Theme group of tiles, three to a row in the 600 point column, each a
small picture of Neko split light | dark in that family's own colours (the window's ground, a pane card with an accent dot and three
lines, a pill), its name under it, the chosen one in a 2 point ring of the accent (the Mode tiles' style). The Mode pictures are drawn
in the chosen family. Keys: `settings-theme-<family key>`; search finds "Theme" and each family by name (and a look's own name:
mocha, dawn, polar night).

**What is not a theme colour.** The cats' coats and grounds (`faces.rs`), the projects' identity tints (`sidebar/model.rs`, "HUES":
a project's own folder colour, taken toward the ink until it reads) and the provider marks (Claude's orange) stay as they are; they
are identities, not the window's look. The terminal's sixteen ANSI colours (`terminal_view.rs`) are one palette for light and one
for dark, read against the theme's ground; they do not follow the family yet. The one hard-coded colour that was the theme's, the
unread dot's blue (`sidebar/draw.rs`), now reads the family's `blue` ramp (House's values are the old ones).

## New thread

The screen the app opens on (`new_thread_view.rs`; behaviour in `threads.md`). One column, centred, with the headline a little above
the middle of the content area: "What should we build?" ("... in <project>?"), plain text in the xl step, semibold, centred, on the
plain page (the glow was removed on 2026-12-18: it muddied the page). Then the composer, 640 points wide: the raised box (`composer.md`,
"The box and the drawer"), one line of words and the footer of chips at rest, growing to about 40% of the window and then scrolling, placeholder "Describe the work",
and under it one context line (Project; for a repository, Its own copy / Your folder and the branch a worktree starts from), the
words in the xs step and the second ink, each still a pop-up. Under that the cats as "Ask miso" chips (their face and a name). Under them, only when they apply, the notice line, the daemon-slow line and the
Catch up's line. Nothing else: no greeting, no date, no house of cats, no lists of threads (the sidebar has them). Keyboard
focus is in the composer but no focus ring is drawn until a key moves focus, as on the Catch up and Inbox. The scenes
are `new-thread`, `-typed`, `-folder`, `-in-folder`, `-place-menu`, `-branch-menu`, `-adding`, `-started`, `-busy` and `sparse-new-thread`.

## Turns, requests and cards

A turn has no head: the words are the agent's, with no portrait, name or "done" row. A request is led by a small amber dot (red if
destructive) and says "Claude asks" ("Kitten 1 asks" for a kitten); a Inbox card is led by the same dot (a plug for a
plugin). A cat's portrait appears only where a cat is the subject: its own thread's intro and Profile, a schedule's card, the cats, and Settings ▸ Cats; never in the band or above a turn. A task a cat was given shows
the cat's name as quiet text in the band.

## Sidebar

Option E of the Sidebar lab, the owner's pick (2026-12-13; `app-shell.md`, "The sidebar"; drawn by `sidebar/draw.rs`, the same code
for the app and the lab). One card for everything right of the rail with one line inside it, a panel only where a place needs one,
and Home's cats as a row: the owner, 2026-12-16. Pictures: `scripts/snap.sh` (the scenes `sidebar-lab-*`, `sidebar-no-cats`, `tasks-home`, `sidebar-cattains`,
`sidebar-twelve-cats`, `sidebar-cats-place`, `usage`, `needs-you`, and every app scene).

**One card, one line.** The rail stands on the window's ground. Right of it, one grey rounded card (`sidebar::card`, keyed
`window-card`: `sidebar::panel_bg`, `sidebar::PANEL_RADIUS` 14, inset `sidebar::INSET` 8 from the rail and the window's right and
bottom edges, its top at `draw::card_top`, 44, under the traffic lights) holds the panel and the main area; neither has a fill of
its own. One 1 point hairline in the theme's `line` colour divides them, from the card's top to its foot (`sidebar-line`,
`sidebar::HAIRLINE`); nothing divides the rail from the card. Where the place has no panel the card holds only the main area, with
no hairline. The right pane is in the card too, behind the split's hairline.

**The rail.** 56 points of the window's ground, under the traffic lights. Places only, as 16 point icons on one stroke in 36 point
tiles 4 apart: Home, Inbox (inbox), Cats (a paw: the earlier cat's head read as a box at 16 points; there is no Lucide set in
rune-ui and new art was not wanted, so the clearest glyph Neko already had), Schedules, Catch up (a sun rising), Usage (a dial); Help
and Settings at the foot. The lit tile is House's raised pebble (`view::raised`, as the open row is); the others take the row
material's wash under the pointer. Inbox's count is the amber solid, 16 high, over the tile's top right corner, ringed in what it
sits on. The rail's first tile sits on the panel header's centre line.

**The panel.** 256 points wide, at the card's left, 8 from the rail, starting at the card's top (`draw::card_top`, 44; keyed `sidebar-card`).
Its header is 44 high: the place's name in the base step, semibold, then its ghost buttons. It shows only on Home (and its Threads
page) and Cats (`Place::has_panel`); Inbox, Schedules, Catch up, Usage, Help and Settings hide it and the main area takes its width.

**Filipiuk's rule.** "Home", every section's header, each row's lead (a face, a mark, a folder) and the quiet line's icon start at
one x, 18 points from the panel's left edge (`ICON_X`; T3 Code's 18, since 2026-12-17: a row's padding `ROW_PX` is 10), and so does
the first face of Home's cats; every title, name and line starts at another, 46 (`TEXT_X`). A thread's row is the exception, as in
T3: its badge, title and branch all start at `ICON_X`. The hover and selected pills reach 10 points left of the first. Ages end 18
points from the panel's right, mirrored (tested).

**Rhythm** (`draw.rs`; measured from the laid-out tree by `tests/sidebar_rhythm.rs`):

| What | Value |
| --- | --- |
| A section's header (Cats, Threads, Projects) | 28 |
| A cat on Home (a cell: the face over the name), 48 wide | 56 |
| "+ New cat" alone on an empty Neko (one compact line) | 32 |
| A thread's row where the list crosses projects (Home's Threads, All, the quiet line's list): 4 + 24 + 24 + 18 + 7 | 77 |
| A thread's row in its project's card (no project line): 4 + 24 + 18 + 7 | 53 |
| A two-line row (a cat in the Cats place) | 44 |
| A one-line row (a project card's header, a clowder thread, a quiet row) | 30 |
| Between thread rows (`THREAD_GAP`; T3's 83 point pitch) | 6 |
| Between other stacked rows, and a header and its first row | 2 |
| Between project cards | 8 |
| Between Home's sections | 20 |

A header sits 2 points over its rows and 20 under the section above: it belongs to what is below it. A section header is a label: no
wash. A project card's header is a label holding two buttons (the name, the chevron): a faint wash under the pointer, none pressed,
the focus ring for the keys.

**A thread's row** has T3 Code's anatomy (2026-12-17; measured from T3's own screenshot at 1440 x 900, and its
`SidebarThreadRow.tsx`), in House's colours and type. Three lines, 77 points with 6 between rows; no lead column:

1. **The top line** (24), where the list crosses projects: the project's badge (`draw::badge`, 16 points, a quarter-round corner,
   its monogram in the project's hue, bold, on a 14% wash of the hue; `draw::monogram` is T3's rule: "acme-api" is AA, "t3code" T3,
   "postplan" PN), 8 points, the project's name in xs and the second ink; at the right the status (`top_right`): Neko's status mark
   and its word while it works ("Working"), needs the person ("Waiting for you", amber) or failed ("Failed", red), "Done" once it
   finished, else its age in tabular xs and the third ink. The blue unread dot stands before an age.
2. **The title** (24), the sm step, semibold while unread, cut with an ellipsis (its whole title is its name and its tooltip).
3. **The third line** (18), xs: "Snoozed until…", "Put away" or "Archived"; else the branch (cut in the middle); else, needing the
   person or failed, its word in amber or red (the top line then shows the mark and the age, so the word is said once); else the
   agent's last line; then the pull request (its number, green while open)
   and the kittens (a paw and the count), apart by faint middle dots; at the right edge the provider's mark (below), 14 points.

Badge, title and branch share one left edge, `ICON_X`. In a project's card the top line goes (the card names the project) and the
status stands at the title's right: 53 points. The open row is House's raised pebble (the selected wash where everything is flat).

## Provider marks

Claude's mark (Claude's orange), OpenAI's for Codex (the ink: black in light, white in dark) and Gemini's spark (its own colours),
`.svg` files in `apps/neko/assets/providers/` (their source and licences: the README there, `NOTICE`), drawn by
`provider_mark.rs` wherever Neko names the agent that does the work, as T3 Code does:

- the composer's Model chip ("✳ Sonnet") and, with more than one provider, the Provider chip: 14 points before the words;
- each thread row's right edge, the provider of its newest run (`App::provider_of`: the newest run's runtime the window has, else
  its account's, else Settings' choice for new threads);
- each kitten's row in the transcript's card (before "Kitten 1"), and its line in the pane's Kittens (Neko's lineage): the mark in
  place of the status glyph, with a small dot at its lower right while it is live (the accent while it works, amber when it needs
  the person, red when it failed), ringed in the pane's ground, as T3's lineage;
- Settings ▸ Agent CLIs (before each CLI's name) and ▸ Accounts (before each account's name);
- the "Continued on Codex" line, in place of the info sign.

The marks are their owners' trademarks, used only to name the provider.

**A project's card** is a step lifted from the panel (`draw::tile_bg`), a hairline, radius 14 + 4: the folder in the project's tint
(eight hues, taken toward the ink until they read), the name in sm semibold with its chevron, the amber count when something waits;
its three latest threads; "and N more" in the second ink.

**Home's cats** are one horizontal row of cells, side by side, each 48 wide and 56 high (`draw::CELL`, `draw::ROW_FACES`): the 28
point illustrated face (its ring turning while it works; a small 8 point status dot at its lower right, ringed in what it sits on,
amber when it needs the person, red when it could not go on, none at rest), the name under it in xs, centred, cut where longer than
the cell. "+ New cat" ends the row as a cell of its own: a dashed ring with a plus, "New cat" under it in the second ink. With more
cats than fit (five cells: `draw::CELLS`), the first three of the top six are shown and "All ›" ends the row: a schedule mark in the
`line` colour with a chevron, "All" under it. With no cat the row is the compact "+ New cat…" line. The open cat's cell is the raised
pebble.

### Pinned, Put away and toasts (S8)

A pinned thread leads its project's card and its rank on Home, and says "Pinned" to VoiceOver; there is no Pinned group. Put away and
snoozed threads are out of the lists; one quiet line under the cards counts them ("3 snoozed · 12 put away", an archive box) and a
press lists them as ordinary rows. The **toast** is rune-ui's floating card at the bottom centre: a title ("Put away"), the thread's
title under it in the second ink, Undo as a secondary small button and a dismiss cross; it comes in from the bottom edge (not under
Reduce Motion) and goes after the kit's 8 seconds. A refusal is the same card with a warning icon and one line. Pictures: the scenes
`threads-pinned`, `threads-settled`, `threads-settled-open`, `threads-archived`, `threads-pinned-menu`, `threads-toast-settled` and
`thread-band-menu`.

## The cats

On Home, a row of faces with names under them, "+ New cat" at its end (see "Sidebar"); in the Cats place, every cat as a two-line row (the face, the name and its
state word, its purpose), its clowder threads nested under it as one-line rows (the mark, the title, the age; folded for a napping
cat, a chevron for the pointer that stays out of the accessibility tree, Left and Right for the keys), busy cats under "At work" and
napping ones under "Napping". The word is the owner's: cats. With no cat, one quiet row: a dashed ring with a plus, "New cat…", and
what a cat is.

## Schedules

A schedule is a raised card (the same material and corner as a Inbox card) led by its cat's 44 point portrait; the switch, Run now and
the menu sit at the card's top right. "Next:" is the identity teal while the schedule will run, amber when something stops it ("Turned
itself off", "mochi is retired", "Folder missing"), the ink while it is only paused or off. One primary button at a time: New schedule…
is the page's, and while every schedule is paused Resume schedules is, with New schedule… stepping back to secondary. The icon is Neko's own
(`icons::ROUNDS`, two arrows chasing schedule); a thread a schedule made starts unread (its title is bold until it is opened).

## The Catch up

The page a person reads over coffee (`briefing.md`): the date in the small faint step, the window as the page title (xl, "Since
yesterday 18:00") and the headline under it at the lg step in the second ink. Then sections, each
headed at the base step with its count (amber for Inbox, the identity teal for Still working, faint otherwise):

- **Inbox** is the Inbox card itself: raised, led by a small amber or red dot.
- **Cats** (after Inbox) is a well like the lists below it: a block per cat whose digest changed, led by its 24 point
  face (the only faces on the page: a face means a cat), its name md semibold, "· wrote today 07:42" sm faint, and Open digest
  as a ghost button at the right. Under it, a small label at the xs step ("Inbox" in the warning ink, "New" in the second ink)
  over the digest's own lines at the base step, one per line and wrapped, never cut: the Inbox lines in the first ink, the New
  lines in the second, so what waits on the person reads first. "and 1 more in its digest" in sm faint. A cat made by asking is
  one row: its face, "New cat: yuzu (iOS work)" base medium, the time, Open thread; one that also wrote has "· New cat" in its
  block's head instead.
- **Finished** and **Schedules** and **Still working** are *wells* (the pressed-in surface), one per section, rows
  separated by a hairline: calmer than the cards, because nothing in them must be done. Every row is led by its thread's **status
  mark** (`status_mark.rs`: the red dot for a thread that could not finish and was not opened since, the working ring, nothing for
  one at rest), centred in a 24 point lead, the width of a cat's face, so the words of every list on the page start at one edge;
  a finished row's mark sits on its title's line. No row of a thread has a portrait or a cat's name; a clowder thread's who line ends
  "· miso's clowder" in the faint ink. How it ended ("Finished", "Could not finish", "Stopped", "Interrupted") is the sm step in the second ink with the time in tabular
  figures; the title is md semibold; the sentence base in the second ink; the files, branch and "Undone" in sm. "Open thread" is a ghost
  button at the right of the who line on every row, so every row has the same way in; Review and Undo are secondary buttons on the
  row's last line, only when the run offers them. Red is only for "could not finish" and a schedule that turned itself off.
- The totals are one quiet sm line, the cost note under it in xs; **Mark as read** is the one primary button, with its key in a
  keycap beside it (words, not symbols: the keycap's face has no ⌘ glyph and falls back to another font).
- Caught up is rune-ui's Empty (a check in a small well, "You're caught up"); with a request still waiting, its card follows under
  "Still waiting for you".

The Catch up's line on New thread is a well too, one row high, with the Catch up's own glyph (a sun rising over a line, `icons::BRIEFING`) and Open
catch up as a secondary button.

## Plugins

A plugin has no face: it is led by a plug (`icons::PLUGIN`, Neko's own, because rune-ui's set has none) on a quiet ground, the page's paper taken a small step toward the ink (`plugins_view::tile_ground`), so no cat's colour is borrowed and the glyph reads at 4.5:1 (tested). In a Inbox card the tile takes the room of a cat's 44 point portrait and carries its amber dot; in Settings it is 40 points. A card in Settings is the slab the agents' cards are; the approval block inside it is a well. The command line is mono, whole and wrapped (never cut), in its own well; names of what a plugin is handed are the sm step in the second ink. Check results are quiet: a check mark in the second ink for "Connected: 6 tools", red only for a failed test, the tool names in mono sm. The Add sheet is rune-ui's Dialog at 560 points: a text area, then what the paste will add (one well per server), notes, one quiet line; many servers scroll inside the sheet so Add stays on screen at 760 × 560.

## Kittens

A kitten has a number and no face, so nothing in its look borrows a cat's colour. **The card** is the receipt's material (raised, lit from above in dark) with one row of 56 points per kitten and a hairline between rows, so three kittens are one card, not three. Line 1 is `Kitten 1` (semibold, first ink), its title (second ink, cut at the end), and at the right its mark and word; line 2 is "Shared folder" in the second ink and, quieter, the live last line in the third; Open is a small secondary button. Marks are the kit's neutral ones: the turning ring (second ink) for Working, a hollow ring for Queued, a tick for Done, red only for Failed, amber for a request or a question. The word is the state's only colour: the identity colour for Working, amber, red, else the second ink. **The still ring** is the working ring held still in the second ink: it is what Waiting looks like (the thread's portrait in the sidebar and the cats, the waiting line, a cat's list), because a thread that rests is not busy and must not turn. **The wake note** is a centred line in the xs step, second ink, with a hairline each side, the quietest thing in the conversation: it says why the thread is running again, and the report under it is one fold like a step's (closed, a hollow dot, "Report from Kitten 1"), opening to the summary as Markdown in the second ink, the files in mono, one a line, and the branch. **The waiting line** is the conversation's last line: the still ring, "Waiting on", and each name in the identity ink as a link (no button padding, so the sentence reads as one). **The kitten's own view** is the ordinary conversation with its head left out (no portrait, no cat name), a quiet line where the composer was, and Back and Stop as small buttons; its band is `Fix login / Kitten 1`, the thread's title a ghost button and the kitten in the heading's own weight. A request there and in Inbox is led by the number on the plugin tile's quiet ground (4.5:1), never a cat.

## The composer while it works

Quiet, because the person is mid-thought. What the agent is doing and what waits is the **drawer**, a band joined to the box's top edge in
the box's own material, its top corners as round as the box and its bottom square, a hairline between it and the box. Its lines are 40
points: the working ring, "Working · Edit src/menu.rs · step 3" in `sm` ink muted, and Stop in the danger ink at the right; or an amber
dot, "Waiting for you" in the warning ink, what it asks in ink muted, Allow in first ink and Deny in the danger ink, with the reason
under it in `xs` ink muted. The queued messages are rows under that, a hairline between lines (the control height plus four points): the
kind in medium weight and ink muted ("Steered", "Queued", "Interrupting"), the first line of the words in `sm` and ink faint, "waiting to
be read" at the right of a steered one, and for a queued one the ghost buttons Send now and Edit and a × (Discard). More than two queued
fold behind "3 queued" and a chevron. The **activity bar** is one line with no fill above the drawer: the working ring, "2 kittens working · 1 command
running" in `sm` ink muted, a chevron; open, a line each. The box is a raised rounded box (radius 20): the words on top, and a footer of `+`, the
ghost chips ("✳ Sonnet", "High", "Just build", "Ask first", each with a chevron) and a round ink Send at the right; the **send mode**
("Steer" and the up-down mark) stands before Send while words wait for a working agent. The chips' menus are one line a row, the
sentence on hover, a value quietly at the right. Nothing else changes: at rest the composer is the box and nothing above it. Scenes `composer-*`, `activity-*` and `long-prompt-*`.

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
| void | Black | schedule glasses | #8caa7c |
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

The thin cyan rectangle schedule the traffic lights in the renders is not in the app: `--chrome` (`scripts/snap.sh` passes it) tells
Rune to draw the macOS traffic-light positions and report overlapping elements, and the rectangle is that overlay. Renders
without `--chrome` have neither the lights nor the rectangle, and the delivery renders are taken without it. No element in the
band is focused at rest; the app lets Tab visit the window's own controls (`tab_visits_controls`), and a ring there is then the system's. It could not be checked in a real window here (no windows in this run).

## Motion

The working ring turns (2.4 s a turn); nothing else loops (the band's step pill and its breathing dot are gone); a receipt, a request and a Inbox card put away in (8 points
up and in); a tile's colours spring as its cat's state changes. Under Reduce Motion the ring and dot stand still and entrances fade.

## Upstream asks (rune-ui)

rune-ui 0.10.0 gave Neko the portrait, the turn header and well bubble, neutral marks, the diff's figures and foot, the theme's
identity ramp, type steps and scrim. What Neko still builds itself, and what would let it stop, is in
`docs/knowledge/rune-ui-in-neko.md`, "What rune-ui cannot do here".

**One left edge in the thread (rune-ui 0.13.1, 2026-12-17).** T3 Code starts "Worked for 20s ›", the answer under it and the
"Waiting on 4 subagents" line's mark at one x, and so does Neko now. rune-ui's `FoldLine` used to put a 16 point lead slot and
6 points of padding before its words, about 30 points right of the answer. `FoldLine::flush(true)` (agent 0.10.1, in v0.13.1) pulls
the face's padding out past the edge and draws no wrench for a missing lead. Neko sets it on the "Worked for" fold
(`task_view::run_block`, with no lead: its words stand on the edge) and on each step's line (`turn::step`, its mark on the edge);
the quiet "Worked for" line with no steps lost its blank lead and inset, and the live line (`turn::live_line`) and the waiting
line (`subagents_view::waiting_line`) lost their inset, so their marks stand on the edge too. So did the thought (`Reasoning::flush`,
rune-ui 0.13.2), the permission line, the rules-changed note and the clowder's and timers' waiting lines. Notices, the kitten card, the answer
and the change line already started there. The row's hover tint still reaches past the edge, as T3's does.

**A compact Switch (asked 2026-12-18, not yet made).** Settings' rows use a 28 by 17 switch (`settings_view::look::switch`, Neko's own
drawing); rune-ui's Switch is 36 by 22. A `Switch::compact()` in rune-ui would let Neko drop its own.

## The right pane

Native and calm: a hairline at its edge (rune-ui's Split handle), in the window's card with no fill of its own (so it reads as part
of the window's frame), its tab band above the card on the band's line, no heavy cards inside it. Its header is the band's line: rune-ui's Tabs in the Pane variant (the words in
the second ink, the chosen one semibold with a 2 point underline), the pane button at the right. Sections are a small heading (sm,
semibold, the second ink) with a faint count, 24 points apart; rows are 32 to 44 points, hover on the row material, with the right slot swapping its quiet state word or age for
the row's actions under the pointer (as a thread's row does). Inbox leads with an amber dot, a kitten with its status mark and its number in semibold, the files in mono with
only the figures that say something. Overview has no card around anything. Tabs share one body that fades in when it replaces
another. The sheet under 1150 points is rune-ui's Sheet (the floating material, rounded on its free edges, a scrim) holding the same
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

- **The band:** words only, as T3 Code's header (owner, 2026-12-17): its name in the band title's step, as any thread's title, then
  its purpose in the sm step, second ink, on the same line; the purpose gives way first when the room is short. Its state, when it
  needs saying, follows as on any thread. No portrait (the sidebar's Cats row already shows the face and its state), no project
  name, no menu. A clowder thread's chip is words too ("mochi's clowder"), no face.
- **The intro** (a thread nobody wrote in): its 72 point portrait, its name in the xl step, one line in the third ink on what it
  reads and keeps. The band already says its purpose, so the intro does not repeat it.
- **Its turns have no head,** as every thread's (owner, 2026-12-17: T3 Code puts no name or face above a reply). The composer's
  "Message mochi" says who answers.
- **The pane's Overview:** sections a 24 point gap apart, each with the small semibold heading in the second ink and its count; rows of
  a control and a bit high with the status mark in a 16 point slot (clowder) or an amber dot (waiting for you), a title in the sm step and a
  quiet xs line, the age at the right. "Done (n)" folds finished clowder. The files are chips in mono with their ages. New thread in its
  clowder is a secondary button; New schedule… is a ghost button.
- **Digest** is Markdown in the reading style, headings one step down, under a quiet "Updated 12 min ago".
- **Files:** the four files as one list (the file glyph, its name, what it is for in the second line, its age at the right); the chosen
  one below with its name in mono semibold and Reveal; RULES.md and CLOWDER.md in rune-ui's Textarea; NOTES.md and DIGEST.md in a well.
- **Profile:** a 48 point portrait with its name (lg) and state, Rename… at the right; the eight faces in one row of 30 point swatches,
  its own ringed; Purpose; Project, Model and Access as pop-up chips in a column of labels 64 points wide; its plugins; Retire… alone at
  the end.
- **Settings ▸ Cats:** each cat on the slab, its 40 point portrait (dimmed when retired), name, purpose, state and clowder count.
- **A clowder thread's band** has a quiet "miso's clowder" with its 14 point face; New thread's clowder chip has the same face and an ×.

- **Suggested by an agent (protocol 56; it was "Made by asking", S11):** no portrait anywhere: the character lives in its own thread. In
  the thread that asked, the card is a hairline-bordered group (title "Claude suggests a cat: yuzu", "iOS work · in acme-ios", up to three
  lines of the brief, Not now and Make cat at the right); once made it is the conversation's between-turns line (xs, second ink, a hairline each side, as a kitten's wake) with Open as a small link before the right
  hairline; it stands outside the run's fold, between the steps and the agent's words. The toast is the house toast ("Made yuzu", "A cat
  for iOS work" under it, Undo, ×), above the composer. Settings' line adds "made in “…”" to the faint facts. The refused step is an ordinary failed step whose error lists the house one per line.
  Renders: `cattain-made`, `cattain-made-toast`, `cattain-made-thread`, `cattain-made-settings`, `cattain-made-limit`.

## A cat's clowder (S12)

Calm on purpose: a clowder thread is the cat's news first, so the person sees only what is theirs and the digest.

- **The sidebar:** the cat's row is as before (portrait in its state, its line), its clowder threads at work nested under it stepped in
  12 points when two or more work, and at the right the house's amber count pill (as on Inbox and a group) when anything of its clowder
  or itself waits on the person; the row's spoken description adds "1 waiting".
- **A clowder thread its cat started:** above the conversation, where a schedule's thread says its schedule, one quiet line: the cat's 14
  point face, "Started by miso" (sm, second ink) and Open miso as a small link, on the page's ground with a hairline under it. Its brief
  and every later message of the cat's stand in the person's well at the right, so they read as messages, but each is led by the 14
  point face and "From miso" (xs, second ink) above the well: never read as the person's own words.
- **In the cat's thread:** each clowder wake is the conversation's between-turns line (xs, a hairline each side, as a kitten's wake),
  "Woken by Fix login · done" in the second ink, or "Fix login asks you" / "Fix login is waiting for you" in amber, with Open as a small link;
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
glyph in the second ink) with a group's gap (12) after Permissions and after Schedules & wakes. The search field (the small control, a
magnifier, a clear button once there is text) sits at the top of the list, its left edge on the band's title. While searching, a row
gains a second line in the faint ink naming what matched (52 points, a two-line row). Neko draws three glyphs of its own for the list:
a cat's head (cats), a paw (Kittens) and a drive (Storage); the rest are rune-ui's (gear, sparkle, shield, folder, bell, plug, ⌘)
and Neko's Schedules arrows.

The page ("Mac inset with icons", the owner's pick, 2026-12-18): one column at most 600 points wide, centred. Its name is a quiet
15 point semibold line on the box's text inset, 14 points above the first group. Tokens, all in `settings_view/look.rs`:

| Part | Value |
| --- | --- |
| Group gap | 20 |
| Section name | 12 point semibold, `ink_faint`, inset 12, 6 above the box |
| Box | radius 10 (continuous), fill `ink` at 0.045 alpha (it follows the theme, light and dark), no ring, no shadow |
| Footnote | 12 point (`xs`), `ink_faint`, inset 12, 6 under the box |
| Row | min height 44, padding 8 vertical and 12 horizontal, gap 10; stacked content at x = 46 |
| Icon tile | 24 square, radius 6, the box's own tint, a 15 point glyph in `ink_muted` |
| Name, description | 13 point (`sm`) in `ink`; 12 point (`xs`) in `ink_faint`, wrapping |
| Control | 14 from the text |
| Hairline | `t.c.line`, from x = 46 to 12 from the right, between rows only |
| Small switch | 28 by 17, 2 point padding, a white disc; the identity colour on, the ink at 0.16 (0.22 in dark) off |
| Link | the accent ink, 13 point, "Name ›" |

Cards (an agent CLI, a project, a cat, an account) are rows of a box, not slabs; a plugin's detail card is a box of its own. The
Appearance page's mode tiles are small drawings of Neko built from the theme's own surfaces in each mode (the window's ground, the
card, three lines, a pill), 98 points tall, a 1 point hairline round them and a 2 point identity ring on the chosen one. A found
option is marked with the identity colour's quiet tint (a group: 8 points past its edges; a row: over the row inside its box). Neko
draws four more glyphs for the page: palette, text size, width and contrast (and a motion, a sun and an arrow out). Renders: the
`settings-*` scenes (`settings`, `-appearance`, `-agents`, `-permissions`, `-ask`, `-full-access`, `-signed-out`, `-workspaces`,
`-cats`, `-kittens`, `-briefing`, `-notifications*`, `-shortcuts`, `-storage`, `-undo`, `-search-undo`, `-search-notify`,
`-search-miso`, `-search-none`) and `plugins*`, light and dark at 1200 by 800 and 760 by 560.

## One mark per state (roast batch 7)

Every thread's and kitten's state is drawn by `status_mark::glyph`, the same everywhere (the sidebar, the pane, a kitten's card, the
Catch up, Search, a cat's clowder, a step):

| State | Mark |
| --- | --- |
| Working | a small turning ring in the identity teal (still under Reduce Motion) |
| Waiting (on kittens, its clowder, the agents above it) | a pause glyph in the second ink (`icons::PAUSE`) |
| Queued (not started) | a dashed ring in the second ink (`icons::QUEUED`) |
| Inbox, a request, a question for the person | an amber filled dot |
| Failed | a red dot |
| Done | a tick in the second ink |
| Idle, stopped, interrupted | nothing (the words say it) |

A kitten whose question is with the agents above it waits on them, not on the person: the pause glyph, never amber. A line that folds
(a run's steps, a report, a brief) has no dot before it: its own chevron says it opens. No triangle marks a state; the band has no
step pill. The composer shows the context only over half full, in words ("62% context", rune-ui Context's words face), which opens
the breakdown and the cost. Tested in `tests/status_marks.rs`.

## The composer at rest (roast batch 7)

Placeholders are a few words, at most 24 characters: "Message Claude", "Steer Claude" (or "Queue for Claude"), "Message mochi",
"Answer the question", "Answer the request above". What the keys do is the box's tooltip. A text field never draws a focus ring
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
