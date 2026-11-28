# VoiceOver and the real accessibility tree (roast batch 5, 2026-11-28)

What Neko gives a screen reader is tested headless on Rune's own tree (`apps/neko/tests/a11y.rs`, `app-shell.md`, "Accessibility").
That tree is right. What a real window sends to macOS is not always: Rune at `53f6d36` stops sending structural changes once an
assistive client is attached (measured in `qa.md`, "Finding: the real window's accessibility tree goes stale"). This page holds the
report for Rune, ready to file, and the rig step that checks the real tree.

## Status

- **Not filed.** It goes to Rune's tracker under the owner's account, so the owner files it (or says who does). Nobody files it from
  a build, a test or an agent. When it is filed, put its link under "Filed" below and in `qa.md`.
- **Gate:** `scripts/qa/run.sh ax-request --window` (below) fails while a drawn request card's answers are missing from the real
  tree. Headless, the same scenario checks Rune's own tree and passes.

## Filed

(nothing yet)

## The report, ready to file

**Title:** macOS: once an assistive client attaches, structural changes stop reaching the accessibility tree (stale AXChildren)

**Rune rev:** `53f6d36a96439d357a6f2a2560383d7b9e9ec9c2` (AccessKit macOS adapter from `vendor/accesskit_macos`, the
SubclassingAdapter path). macOS 26, Apple silicon. Reproduced with a real app (Neko, MIT; its repository link goes here when filed)
and its QA rig.

**What happens.** After an assistive client (VoiceOver, or anything that reads `AXChildren`, such as `osascript` through System
Events) has activated the adapter, the tree macOS sees stops following the view:

1. **An inactive window** (opened with `RUNE_OPEN_INACTIVE=1` behind another app): `RUNE_A11Y_LOG=1` shows 1 to 3 node updates per
   frame and never the new screen. After a task opens (dozens of new nodes), the tree still describes the previous screen.
2. **Activation before the first data arrives** (the client asks about 3 s after launch, before the app's first list): the window
   stops advancing until it is activated (the script's typing is not drawn).
3. **An active window, later:** after enough change, new rows in a list, a request card added at the end of a conversation that sticks
   to its bottom (`ScrollSpec { stick_bottom: true }`), and the items of an open dropdown menu are drawn but missing from the tree.

**Expected.** The tree follows the view in every window state: what is drawn and not `a11y_hidden` is in `AXChildren` within a frame
or two.

**Steps.**

1. Build any app with a scroll view pinned to its bottom (`stick_bottom: true`) that appends a focusable button after a few
   seconds, and a list that grows.
2. Launch it and read the tree from another process every second, for example
   `osascript -l JavaScript ax-texts.js <pid>` (a walk of `uiElements()` through System Events, printing role, name, description).
3. Watch the appended button: it is drawn, its node is in `Runtime::accessibility_json()` headless, and it is missing from the
   real tree. With `RUNE_A11Y_LOG=1` the frame that adds it sends no structural update.
4. Repeat with the window opened inactive (`RUNE_OPEN_INACTIVE=1`): it fails from the first change.

**Where we think it is.** Updates leave only from `a11y_turn` at the end of a turn.

- `RuntimeCore::a11y_update` returns nothing while `paint.drawn.len() != tree.nodes.len()`: a frame that commits without painting
  every node (an inactive window takes the covered path, `covered_frame`, which lands frames without painting and marks live content
  not visible) never sends its structural changes, and nothing sends them later.
- The `scrolled_only` shortcut: when the stamp says only scroll offsets and text fills moved, no tree update is sent. Content that
  grows inside a stick-to-bottom scroll view moves the offset too, and may be taken for a scroll.

We did not patch Rune to prove either.

**Impact.** A VoiceOver user hears controls that are gone and misses new ones: in an agent app that is a permission request's
Allow and Deny, new rows in the sidebar, and a menu's items. There is no public way in an app to force a full tree.

**Narrowest ask.** Send a full tree update when `a11y_update` skips a structural change (or when the covered path lands a frame),
and never take growth for a scroll; or give apps `Tx::a11y_full_update()` to call after a large change.

## The rig step: `ax-request`

`apps/neko/qa/ax-request.json`, in ask mode: a thread runs `cargo test` and then `cargo build --release`, each asking.

- After the first card appears it checks the tree for `Allow cargo test once`, `Deny cargo test` (buttons) and
  `The agent asks to run cargo test` (the card), allows it with ⌘↩, then checks the second card's `Allow cargo build --release
  once` and `Deny cargo build --release`, which arrive after the conversation grew (case 3 above), and denies it with ⌘⌫.
- **Headless** (`scripts/qa/run.sh ax-request`, in `all.sh`): the checks read Rune's own tree. This proves the names and the keys.
- **Window** (`scripts/qa/run.sh ax-request --window`): the checks read the real NSAccessibility tree through `scripts/qa/ax-texts.js`
  (`examples/qa/window.rs`); a drawn answer missing from it fails the run, and the verdict and the tree dump are kept in the run's
  folder either way. It needs a real window and Accessibility access for the terminal, so it is not part of the headless gate.

**Verdict on this build (roast batch 5):** headless passed. The window form was **not run** here: the batch is built headless only
(no real window). Run it on the owner's Mac and record the verdict below, pass or fail.

| Date | Build | `ax-request --window` | Notes |
| --- | --- | --- | --- |
| 2026-11-28 | roast batch 5 | not run (headless only) | expected to fail on the second card while Rune is at `53f6d36` |
