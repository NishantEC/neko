# Inbox (2026-11-28)

One place that lists what waits for the person, and a Mac notification when something starts waiting. Protocol 6.

## What counts

Four things (the fourth belongs to no task), and then one last kind that is not a request:

1. A permission request still pending.
2. A run that ended with a question: the task is `asked`. The question is the end of its last words, or what the agent put with
   `ask_person` (protocol 20). A kitten's question is **not** here: it goes to the agent that started it, and reaches the person only
   when that agent passes it up with `ask_person` (or, at the top, when the agent ended its turn without answering it: Neko passes it
   up then, so no question is left to sit). Such an item says whose it is: `kitten` (the kitten that first asked), `via` (the kittens
   it came through) and `unanswered`.
3. A run that failed for a reason the person can act on: not signed in, the usage limit, the task's folder missing, the agent CLI
   missing. The failure's notice carries its kind (`FailureKind`). A crash, a timeout or a stall is a notice in the task only.

4. A plugin waiting for the person to approve exactly what it will run (`waiting`), or to approve it again because its manifest changed
   (`changed`). A declined plugin is not asked about again until its manifest changes (`plugins.md`).

The last kind waits at the end of the list: **a suggestion** (protocol 56). When a thread's agent suggests a cat with
`make_cattain`, the item `suggest:<part id>` ("Claude suggests a cat: yuzu", its purpose, Make cat and Not now) waits under that thread
until the person answers; it is the card in the thread too (`cats.md`, "Suggested by an agent"). It is the **lowest priority**
(`NeedsItem::is_low`): listed after every request in every project, never a notification, never in the sidebar's count or the Dock
badge, never a message in a chat channel, and it does not make a cat "need you" in the sidebar. It is not a request: nothing is blocked
on it.

A finished task that needs nothing is done, not "Waiting for you". An interrupted task is not either: a follow-up carries on.

## Where it comes from

The daemon derives the list from what it stores (`crates/neko-core/src/needs.rs`): pending permissions, the newest run of each
`asked` task and its last words, the newest error notice of each `failed` task. Nothing is stored of its own, so the list is the
same after a restart (tested). A notice written before version 6 has no kind; its own words say which it was.

- `list_needs` answers with the list. `needs_changed` pushes it whole when it changes. A thread in the daemon looks again after a
  task's state changes, a request changes or a task is removed (a few at once are taken together), and pushes only a list that
  differs.
- It is derived on a connection of its own that only reads (`Store::open_reader`), off the core's lock, at most once a second (a change
  after a quiet second is looked at at once; changes within a second of a look are taken together). The Catch up is checked in the same
  pass. With thousands of threads that work takes long, and a run writing its words never waits for it (`tests/lock_hold.rs` holds the
  core's lock under 20 ms with ten thousand threads and four runs streaming). A working thread's newest line is a light change
  (`task_line`, protocol 31) that does not mark Inbox at all. Debug builds: `NEKO_NEEDS_DEBOUNCE_MS` shortens the second (the test
  harness sets 20) and `NEKO_LOCK_PROBE=<file>` writes the longest hold of the core's lock there.
- Order: oldest first, grouped by workspace. The workspace whose item waited longest comes first.
- Each item carries its task's cat and the cat's name (`cats.md`), empty strings for a thread with no cat (nearly every thread). The
  card is led by a small amber or red dot and a verb phrase, `neko_protocol::status::need_leader`: "Wants to run cargo test", "Has a
  question", "Has a plan for you to approve", "Stopped unexpectedly", "2 kittens ready to start", "Claude Code is not signed in",
  "Plugin wants approval" ("Kitten 1 wants to edit a file", "Kitten 1 has a question" for a kitten's). A kitten's question the agent
  passed up has a second short line, "Kitten 1 asked, through Claude" or "Kitten 1.2 asked, through Kitten 1 and Claude", and
  "Claude did not answer it, so Neko passed it to you." under one Neko passed up; a plug leads a plugin's. A rename of a cat pushes
  the list again.
- An item's id is stable while it waits: `perm:<id>`, `question:<run id>`, `failure:<part id>`, `plugin:<plugin id>`.
- A plugin's item (`Need::Plugin {ask}`) has no task, workspace or cat: its `task`, `workspace`, `cat` and `cat_name` are empty and its
  `title` is the plugin's name. They make a group of their own, ordered like any group by their oldest item. It says what will run: the
  command line or address, the names of what the plugin is handed (never values), its version, where it came from, and for a change
  the lines that differ from what was approved. It waits since the manifest became what it is now. Approve (`approve_plugin`) names the
  digest the card showed; a manifest that changed under the card is refused and the card shows the new one.
- A question is the last paragraph of the run's words, without Markdown's marks, cut to the sentences at its end that fit 200
  characters.
- A failure's line to copy is the first code span of what to do next (`claude auth login`).

The app holds no list of its own. It hides an item it answered at once, until the daemon's list drops it.

## Answering

- A plugin: `approve_plugin {plugin, digest}` or `decline_plugin {plugin}`. There is no default answer: Return does not approve, and a
  notification for a plugin never has an Approve button (it only opens the list).
- A request: `answer_permission`, the same request the task's own control sends. A second answer is refused (`already_answered`).
- A question: `follow_up` with `answering` set to the run. The daemon refuses it unless the task is still `asked` on that run and
  no run has started; so a second answer, or an answer to an older question, never reaches the agent.
- A refused answer says "That was already answered." in the list, or in a notification when Neko is not in front.

## The list (⌘2)

A plugin's card (`plugins.md`, `app-shell.md`) is led by a plug, in a group headed "Plugins", shows the exact command and what the plugin is handed, and has Allow, Deny and Open in Settings (the requests are still `approve_plugin` and `decline_plugin`); its notification has no buttons.

The rail's Inbox, with the amber count, shows the same items in the sidebar's panel (a press on one opens its thread on its
card); ⌘2 opens this page, and the rail lights Inbox while it is open. ⌘1 is New thread. View has both, with their keys.

- One column. A group per workspace, its name as a small heading. Each item: a mark, the task's title, how long it has waited,
  what is asked in a line or two, and its answers. The row's description says the workspace and the wait.
- A request: Allow once, Always allow, Deny, the words and looks of the task's Confirmation. The destructive form has no Always and
  no default. Confirmation itself is not used: Escape inside it denies, and here Escape goes back.
- A question: a button for each answer the agent offered and "Other…", which shows the reply box (placeholder "Your answer"); with no
  answers offered, only the box (placeholder "Answer the question") and Send. A button sends its words as the answer (the same
  `follow_up` with `answering` the box sends).
- Claude Code's own questions (`AskUserQuestion`): each question with its small header, a pick for each answer (its description beside
  it), "Other…" with a box for each question. One question with one answer to pick: a click answers. A multi-select, several questions,
  or words typed: pick, then Send (multi-select picks join with ", "). Sends `answer_permission` with `allow_once` and the answers.
- Claude Code's plan (`ExitPlanMode`): the plan as Markdown, Approve (the default, `allow_once`), and "Keep planning…", which shows a
  note box and Send (`deny` with the note; Send waits for words). Never "Always". Escape answers neither card: they are answered with words.
- Anthropic is busy right now (`FailureKind::Busy`, protocol 42): Try again, the same follow-up as Retry; the thread's own card also offers the other model (`transcript.md`, "When the provider is busy").
- Stopped unexpectedly: what happened and Retry (a follow-up, "Try again."). Kittens ready to start: Start sends `start_draft` for each of the
  thread's draft kittens. The account (Claude Code not installed, signed out, at its limit): one card for Neko in a group headed "Neko",
  with the line to copy, Check again (the daemon reads detection afresh on a Settings read while the account is in trouble), Open Terminal, and "Resets at 15:00" when it is known; no thread to open. A plugin's card says Allow and Deny.
- A failure: what happened, what to do next, and the sign-in or install line with Copy.
- The question and plan cards are drawn the same way in the composer's drawer (`ask_card.rs`, `drawer_ask.rs`, `pager.rs`), with the same keys, so what is
  picked or typed in one is there in the other. Their answers are numbered rows here too (the digits act only in the drawer).
- Open task, on every item, goes to the task, on that item's page of the drawer (`pager.rs`).
- Keys, as in a Mac list (roast batch 5): the oldest item has the keyboard when the list opens, with its ring (a key acts on it).
  Up and Down move between items, across groups, and stop at the ends. Return opens or expands an item and never answers it: a
  request opens its thread (it stays pending), a question its reply box, a failure its thread, a plugin its page in Settings.
  ⌘↩ gives a request Allow once (the cap on its Allow once says so), never a destructive one and never a plugin; it is ignored for
  400 ms after the keyboard moves to another item (an answer, Up or Down), so a doubled key cannot approve the next request unread.
  Return on Approve, Decline or a destructive Allow once presses nothing (Space does). Escape goes back to the task the person came
  from, or New thread. Tab reaches each item's own controls. After an answer, the next item takes the keyboard, with its ring.
- A request's row is named by who asks to do what, and where: "The agent asks to run cargo test in Fix login" (or "Kitten 1 asks
  to …"); its answers by their target: "Allow cargo test once", "Always allow cargo test", "Deny cargo test"; a plugin's "Approve
  acme-docs" and "Decline acme-docs".
- Empty: "Nothing in your inbox."
- The rows are `listitem`s with their place in a named `list`. When an item leaves the list, the live region says how many are
  left; a task that starts needing the person is announced as before.

## The drawer

Everything in a thread that waits for the person is **one ask in the drawer on the composer** (`apps/neko/src/pager.rs`,
`drawer_ask.rs`, `pill_composer.rs`; nothing is drawn above the box), in the order it arrived: permission requests, Claude Code's own
`AskUserQuestion` and `ExitPlanMode`, a question the agent asked with `ask_person` (a kitten's, passed up, included, with whose it is
in a quiet line under the title), the Outbox's drafts and checks that still fail. Nothing waiting is drawn in the transcript; once
answered, the thread keeps its quiet line for the answer (`permissions.md`), as it always did. The ask is built from the pieces
Inbox's rows use (`ask_card.rs`, `draft_card.rs`), so what is picked or typed in one is there in the other, and the list (⌘2) goes on
listing every item: **Open thread** on an item opens the thread on that item's page. Inbox's list and a kitten's own page (no
composer there) keep the raised card they had (`ask_card::Frame::Card`); `Frame::Drawer` is the drawer's drawing.

- **What it looks like.** No card, no border, no shadow: the drawer's tint is the ground. A head line: a 14 point glyph and the
  kind in a word (amber: "Run a command", "Claude asks", "Plan ready", "Draft to send", "Checks still fail"; red with an alert
  triangle for "Cannot be undone"), the pager at the right; under it the title in the medium size, semibold (the request's title, the
  question, the plan's first heading); then the answers. The tint is amber (the warning colour at 9%) for anything that waits, red (the
  danger colour at 8%) for a request that cannot be undone, and the tray's grey only when nothing waits. The working line is not
  drawn while something waits; queued words stay below the ask, after a one point line. The tray says "Waiting for you" (an amber dot,
  role `status`) just left of the access chip for as long as anything waits. A tall ask scrolls inside the drawer (the larger of 300
  points and 55% of the window, at most 460), so its answers stay in sight.
- **A request's rows.** Numbered rows at least 36 high, a number chip (the default answer's is ink, the others one step lighter than the
  tint), the words, a line under them where there is one, and the key at the right: 1 **Allow once** (⌘↩), 2 **Always allow …** ("In
  this thread, every time"; only where a rule can cover the step), last **Deny** (⌘⌫). A step that cannot be undone has two: 1 Allow
  once ("Neko asks every time for this", no key, no default), 2 Deny (its chip is ink). Under the rows a hairline and a quiet row: a
  pencil and "Or type in the box below" (pressing it puts the keyboard in the box) with a small **Deny** at the right. Words sent while
  a request waits are not sent (`send_words`: the box keeps them until it is answered), so the row says where to type and does not
  promise more; nothing in the protocol or the daemon was changed for this. The reason ("Claude asks because …"), what Always covers
  and why there is no Always are faint lines under that.
- **Questions and the plan.** Each answer is the same kind of row (chip, label, a line for its meaning, "Recommended" as a tag), with
  "Something else" as the quiet row (it opens the box; the digit after the last answer does too) and **Skip** (an answer of "no" to
  Claude Code's question) as the small button; one that needs Submit has it under the rows. A plan is its text in a box of its own
  height (150 points, scrolling) so the rows never scroll away, **Approve and build** (1, ⌘↩) and **Keep planning** (2), then "Or say
  what to change" and a small Keep planning, both opening the note box. A draft and checks keep their own buttons.
- **The pager.** With more than one ask the head line ends with ‹ "2 of 4" › (off at the ends) and the ⇧⌘. cap. One ask has no
  pager. The ask is a `region` named "Waiting for you, 2 of 4" ("Waiting for you" alone); a page change is announced ("2 of 4. Claude
  asks to run cargo test."). The page is kept for each thread by item, so a new ask arriving does not move the person; when the ask on
  show is answered, the card stays on the same place (the next one slides into it). `App::waits` collects the items from the thread's
  own transcript (pending permissions, and the last run's question while the thread is `asked`), sorted by when each arrived.
- **⇧⌘. (Thread ▸ Next That Needs You)** goes to the next ask; at the last one of the thread, to the next thread in Inbox's order
  (oldest group first, wrapping), on its first page. From Home, Settings or the list it opens the first thread that needs the
  person. With nothing waiting anywhere it says so.
- **Numbered answers.** A question's or request's answers are rows with a digit, the answer, and what it means in a line. "Other…" is
  the digit after the last answer of a question, and opens its box. Digits 1 to 9 pick (on a request, the row of that number); on a question with several parts the digit goes to the first part with no
  answer. A multi-select toggles with each digit (a second press takes it back; Tab to a row and Space toggles it too). **Recommended**:
  Claude Code has no field for it, but asks its model to end the label it recommends with "(Recommended)"; the card shows the label
  without it and a "Recommended" tag, and sends the label as it was asked. Neko's `ask_person` has no such field either, and the same
  ending is read there. Nothing else is invented.
- **Several questions are answered together.** One question that takes one answer (a lone single-choice) answers at once, as a click
  always did. Otherwise a pick is kept (in `ask_ui`, by item, so it is there in Inbox and when the person pages away and
  back), a pick that completes a question moves the card to the next question with no answer, and **one Submit** ("Submit 2
  answers", ⌘↩) sends every question's answers: Claude Code's questions through `answer_permission`, the agent's through
  `follow_up` with `answering`, one request each and none before all have their answer. ⌘↩ with a question still open does not
  send: the card goes to it and says so. A request is **not** held for the questions: Allow once sends at once, because the agent
  is waiting on it.
- **Keys** (`pager::keys`, read before a text field sees them): ⌘↩ is the primary answer (Allow once a request that can be undone, Approve a
  plan, Submit questions), ⌘⌫ denies a request (a plan and a question have no "no" in a key: Keep planning needs words), Escape on the
  card itself still denies a request, as it did; digits pick. **The rule: a chord with ⌘ never types, so it works whatever has the
  keyboard (as before); a bare key (a digit) acts only when no text field has the keyboard**: not the composer with words in it, not
  "Other…", a reply box, a note or a draft's field. An empty composer does not stop a digit from picking. A destructive request has no
  key that allows it: not ⌘↩, and not its digit 1 either (its digit 2 denies). A draft has no key at all (⌘↩, ⌘⌫, Escape and digits say so or do nothing): it is answered only by the
  person's own press on Send or Skip, in every mode (`outbox.md`), and it is in the card for that reason alone.
- **Checks.** Checks that still failed after three tries (`FailureKind::ChecksFailing`, `checks.md`) are a page of the card: what still
  fails, **Try again** (the primary, ⌘↩) and **Leave it** (a press of its own; ⌘⌫ is not its "no"). Same requests as Inbox's row.
- **Drafts are in the card, with no key.** A draft page shows its fields and its own Send, Edit and Skip buttons; ⌘↩, ⌘⌫, digits and
  Escape say so or do nothing there, and answering other pages or paging past a draft never sends it (`outbox.md`: a send is only the
  person's own press on that draft's Send). Tested.
- **The transcript's steps** for Claude Code's own tools read in Neko's words: "Asked you · Which database…" / "Asked you 2 questions"
  while waiting, "You answered: Postgres" (or "You answered") once answered, "Asked you to approve a plan" then "You approved the plan".
  A command still waiting for the person's yes is not counted in the activity row ("1 command running"): it has not started.
- **Not in the card (yet).** The busy-provider card (`transcript.md`), a kitten's merge conflict (`land_view`), Proposals and a
  plugin's approval keep their own places: the first two are cards in the transcript with their own buttons, the others are
  Settings pages. They are in Inbox's list as before.

## The account band

While Claude Code is not installed or not signed in, Inbox has its one account item and the app shows one band above the composer on
every thread and on New thread (`account_band.rs`): what is wrong, what to do, the line to copy (`claude auth login`) and **Open
Terminal** (`open -a Terminal`; the real window only). Sends stay possible. A send is refused before any run (`ErrorCode::Account`): no
failed run, the words stay in the box (the thread's composer, or New thread's), and the daemon's message stands under it. The usage limit
has no band: since store 39 it is its thread's own item (`limit:<part id>`, "Work is out until 17:05. Continue on Personal?", with a
button for each other signed-in account and Wait; with one account it says when the limit resets and offers Add account…), see
`accounts.md`. A crash, a stall or a time limit is an item
too ("Stopped unexpectedly", with Retry); kittens waiting for Start are one item per thread ("2 kittens ready to start"). The
Catch up says "You're caught up" only when none of these waits (`briefing.md`).

## The sidebar and the Dock

- Each thread row keeps its one mark. A project card's amber count is how many of its threads need the person (not what is working).
  The rail's count on Inbox is everything waiting, as the Dock's.
- The Dock badge is the number of items (`WindowHandle::set_taskbar`), cleared at zero, off with its switch. A suggestion is not counted.

## Notifications

`apps/neko/src/notify.rs` is the model as data; it decides, and a `Poster` posts. The real window hands in `System` (Rune's
`rune-notify`, `UNUserNotificationCenter`). Everything else, tests and pictures included, keeps a `Recorder`: nothing there reaches
the system.

When each is posted:

- An item the app has not seen before, while "When a task is waiting for you" is on, unless Neko is in front and the person is in that task
  or in the list. Title: the thread's title ("Fix login"; for a thread in a cat's clowder "Fix login (miso's clowder)"). Body: "Needs
  you: " and what is asked, at most 140 characters. **No cat is named**, with one exception: a cat asking in its own thread (its
  `ask_person`, a turn that ended asking, or its own request) is titled "miso asks", and what it asks is the whole body ("Merge
  acme#12?", "Run a command: cargo test"), with the same reply field or answers. A kitten's request in a cat's thread stays the
  thread's ("miso", "Inbox: Kitten 1 wants to …"). Why: a face and a name now mean a cat, and a cat tags the person only
  for what is theirs (`cats.md`), so its name on a banner says who wants the person.
  - A request: "Inbox: Wants to run cargo test" (a kitten's: "Inbox: Kitten 1 wants to …"; a long command follows after a colon), with Allow once (first), Always allow and Deny as actions. A destructive request has no
    actions: its notification only opens the task.
  - A question: "Inbox: " and the question, with a reply field ("Your answer", Send). A kitten's passed-up question: "Inbox:
    Kitten 1 asks (via Claude): …". The row's second line says "Waiting for you · " and the question's first words, "· Kitten 1".
  - A run that stopped unexpectedly, the account, kittens waiting for Start: "Inbox: " and the leader ("Stopped unexpectedly", "Claude
    Code is not signed in"). No actions. The words are `neko_protocol::status::need_leader` (`threads.md`, "The status").
- A run that finished done (status from working to done), while "When a task finishes" is on, unless Neko is in front on that task:
  title the thread's title, body "Done" or "Done: " and the first line of the answer. Not for a clowder thread whose cat hears it:
  that news is the cat's, and it keeps it in its digest (`cats.md`, "The clowder"); a clowder thread nobody hears (its cat has not
  run yet, or is retired) posts "Fix login (miso's clowder)", "Done". **Never for a cat's own thread**: nothing of a cat's
  notifies but its asking (a turn that starts clowder threads ends Done for a moment before it is Waiting, and posted "miso", "Done"
  before this). A clowder thread's request, question or failure still posts as above. A kitten finishing, a wake and a timer never post.
- A stale action or reply: "That was already answered."

Rules:

- One notification per task at a time (id `neko.task.<id>`); a newer one replaces it. Never more than one per item. What was
  waiting when the app started is not news.
- Taken back when its item leaves the list (answered anywhere), and when the person opens the task.
- An action or a reply sends the same request the list sends, so every rule above applies unchanged.
- A click on the notification opens Neko at the task, through the same route as the link below.
- No sound: `rune-notify` posts silently. Focus decides what shows; Neko does nothing about it.
- Neko asks for permission the first time it posts (the system asks, once), never at launch. It reads whether it may post with
  `getNotificationSettingsWithCompletionHandler:`, which shows the person nothing: at the first frame, when Settings ▸
  Notifications opens, after a test, and when Neko comes back to the front.

Settings ▸ Notifications: three switches (when a task is waiting for you, when a task finishes, the Dock count), all on by default, kept in
the app's prefs (`notifications`). The system's permission in words, with the one step when it is off (and a button that opens
System Settings at Notifications). Send a test notification.

## The link

`neko://task/<id>` opens Neko at the task (`apps/neko/src/deeplink.rs`). The bundle declares the scheme (`scripts/build-app.sh`,
`CFBundleURLTypes`); Rune hands each link to `on_open_url`, the one that launched the app too. It is read strictly: one scheme, the
`task/` path, an id of the daemon's shape. A link that comes before the task list waits for it; one for a task that is gone goes
to New thread with a quiet line.

`neko://briefing` opens the Catch up (`briefing.md`): that exact link, a trailing slash allowed. The Catch up's Inbox section is the very list and the same cards, answered the same way (and Escape goes back from it); the morning notification (`neko.briefing`, "Your catch up: 3 finished, 1 waiting for you") follows these rules: silent, the system's permission and Focus apply, nothing when Neko is in front on the Catch up, a click opens the link, taken back when the page opens.

## What `rune-notify` cannot do at this rev

- **No thread identifier**: notifications cannot be grouped by task in Notification Center. Neko keeps one per task instead.
- **No permission status**: it cannot say whether the person allowed notifications. Neko asks the system itself (above).
- **No destructive action style** and no foreground option on actions. Neko puts no destructive action on a notification.
- **Silent only**: no way to ask for the system's default sound. Neko posts none, which the rules allow.
- **Only a bundled app posts.** The development copy that `scripts/show.sh` starts is a bare binary: it posts nothing, gets no
  links, and Settings says it cannot send notifications. Only the installed app does.
- A click that launches a closed app arrives through the delegate Rune installs at launch; Neko installs its handler before the
  window starts, and an action that arrives before the daemon answers is done once it does. Only a real run can confirm this.

## Not here yet

The spec's "a thread has waited on a kitten for over a day" item (Stop, Keep waiting) and Later on a card (hidden until the next
morning) are not built: S7 built the questions.

## Not here, on purpose

Phone push, quiet hours, dismissing an item without answering it, per-workspace switches.

## Tests

- `crates/neko-core/tests/needs.rs`: each kind and each way it ends, the failures that count and those that do not, the order and
  the groups, a restart.
- `crates/neko-core/tests/plugins.rs` and `crates/neko-daemon/tests/plugins.rs`: a plugin's item, what it shows, when it leaves the list.
- `crates/neko-daemon/tests/needs.rs`: the list and its pushes, answering a request and a question once, a stale answer refused, a
  failure kept across a restart, a folder gone before the run.
- `apps/neko/src/notify.rs`: which notifications each change posts, their actions, withdrawal, the front and other-task rule, the
  switches, reading a click, the words ("miso asks" for a cat's own question and request only, "(miso's clowder)" for a clowder thread).
- `apps/neko/tests/briefing.rs`: no Done for a cat's own turn; a clowder thread finishing posts nothing while its cat hears it.
- QA `notify-words`: a clowder thread finishing posts nothing and miso's `ask_person` posts once, "miso asks" (`qa.md`).
- `apps/neko/tests/pager.rs` (scenes) and `pager_daemon.rs` (a real daemon, the fake CLI's `askmany`): the order and the one card, the
  pager, ⇧⌘. across threads, digits, a multi-select, Other…, answers kept and sent together, keys not acting while typing, a kitten's
  question, a plan approved with ⌘↩, and no key answering a draft. QA: `pager-keys` (three asks with keys only) and
  `pager-next-thread` (⇧⌘. into the second thread), headless and `--window`.
- `apps/neko/tests/needs_you.rs`: the list's keys and structure, the counts and the badge, the link, and the whole flow against a
  real daemon with the fake CLI, notifications recorded.
- `crates/neko-protocol/tests/round_trip.rs` pins the shapes.

## Snoozed threads

A snoozed thread (`threads.md`, "Snooze") is out of Inbox like an archived one: its flag, its request and question items and its kittens' requests go while it is snoozed, and come back when the snooze ends (its time, early news, or Unsnooze). The badge and Telegram follow the list.
