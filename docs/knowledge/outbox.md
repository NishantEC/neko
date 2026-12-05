# The Outbox (slice F5, 2026-11-29; protocol 34, store 26)

Anything a plugin sends, posts, messages or pays for is not done by a model's say-so. Neko holds the step as a **draft card** and the
person's own press on **Send**, in Neko's own window, lets it run. This is ADR 0003's Outbox rule, built. (Protocol 33 and store 25 are
Lane D's browser slice, which this one follows.)

## What is held

A plugin declares it in its manifest (format 2): `grants.effects.send` is `outbox` (never `on`), and `grants.send_tools` names the tools
that send. Left out, **every** tool of that plugin is held: a plugin that does not say which tools send is held for all of them, never
for none. `neko_core::outbox::rule_of` makes the rule; `Rule::holds(server, tool)` decides. A tool the plugin did not name (a search)
is an ordinary tool. The same tool name on another server is not held.

Not held yet (a known gap, said on the approval card): a format 1 plugin or one pasted from `mcpServers` says nothing about sending, so
its tools are held like any tool of the person's own (`plugins.md`), and Neko's own tools never send. A plugin cannot be held to what it
does inside its own process (`mcp` tier): the Outbox holds the steps Claude Code asks Neko about.

## Every mode, Full access too

- **The hook.** "Ask before risky steps" already had `neko-daemon --hook` on every tool. Now any run that has a plugin with a rule gets
  the hook in **every** mode, with a `matcher` naming only the held tools (`mcp__acme-outbox__send_message|…`, or `mcp__acme-outbox__.*`).
  So in Follow and Full nothing else changes: no other step reaches the hook, and what the person's own rules allow still runs as
  before. A run with no sending plugin is byte-for-byte as it was (tested). The run does not start if the helper is missing.
- **The policy.** `policy::decide` asks for a held tool before it looks at the mode, with no "Always" (`rule` is empty) and whatever
  was answered before. In `RunBook::asked`, a held tool that arrives through Claude Code's own `can_use_tool` without having been sent
  is answered **no** in every mode: the second door is shut too.
- **The hook's answer.** A held call becomes `AgentEvent::DraftAsked`: a stored request (`permissions.draft`, JSON) with the exact
  input, shown in the thread (a part, as every request is) and in Needs you. Send replies `allow` with `updatedInput`, the draft as the
  person left it, so the tool receives exactly that; Skip replies `deny` and says nothing was sent and not to send it another way.

## The card

"miso wants to send this", "with acme-outbox · send_message", **Send**, **Edit**, **Skip** (above the fields, so they are never a
scroll away at 1200 by 800 or 760 wide), then every field as it will go, and three quiet lines: what waits behind, when it expires, why it is held.

- **Fields** (`neko_protocol::outbox::fields`): the recipient and the words first, then the rest; a text stays text, other values
  show as JSON. Long words scroll inside their field. Edit turns each field into a box (a short field one line, long words a few rows);
  pressed again, the edits are dropped. Send sends what the boxes hold: `rebuild` puts each changed field back into the drafted input.
  An edit changes what is there and cannot add a field the cat did not draft; a string stays a string, another kind is read as JSON
  when it parses.
- **No key sends it.** Not ⌘↩, not Return on the card, not Escape; ⌘↩ and ⌘⌫ say so in the thread. Needs you's ⌘↩ skips drafts. The
  Overview's quick buttons leave drafts out. A notification for a draft has no buttons and its click only opens the thread
  (`read_click` refuses an answer to anything marked `draft`).
- **One at a time per cat.** Drafts are queued per cat (a thread with no cat is its own queue; a kitten stands in its thread's). Needs
  you shows only the oldest, with "2 more drafts from miso wait behind this one", and `answer_draft` on any other is `refused`.
- **Expiry.** A draft from a run the person started waits for them until the run ends. A draft from a run Neko started by itself (a
  round, a wake, a kitten) expires after **12 hours** (`NEKO_OUTBOX_EXPIRE_MS` in tests) and is skipped; the card says the time:
  "Neko started this one by itself, so it expires at 21:05 if you do not answer. Nothing is sent then." An expired card cannot be sent late.
- **One notification per batch.** The banner for the first draft of a cat is the only one while that cat has drafts waiting ("miso has 3
  drafts to send" when more wait). It is taken back when that item is answered, and the batch ends when the cat has none left.
- Answered, the card is one quiet line: Sent, Skipped, or Expired, not sent.

## Who may answer: only the person's own screen

The answer is `Request::AnswerDraft { permission, send, input }`. It exists on the app's WebSocket and nowhere else. That socket needs
the install token, which no run holds. What a run does hold, and what each can do:

| Holder | What it has | What it can do with drafts |
| --- | --- | --- |
| A cat, a kitten, a round's thread | Neko's own tools (`neko-daemon --mcp`) | None of them answers a draft; a try (`answer_draft`, `send_draft`, …) is "No such tool available". `message_subagent` is words, not a decision. |
| Neko's MCP server | the run's `/v1/mcp` secret | Only `{tool, arguments}` calls to the closed list; any other name is "Neko has no tool called …". The secret is refused on the WebSocket. |
| A command or plugin of the run | the run's hook secret (in the environment) | Can put a step to the person; never answer one. Refused on the WebSocket and on `/v1/mcp`. |
| A webhook, any other program | nothing | No door: unknown paths are 404, a wrong token 401. |

`answer_permission` on a draft is `refused` too, so an "allow" from a stale button, key or banner never sends. Tested by trying each of
these against a real daemon (`crates/neko-daemon/tests/outbox.rs`, `nothing_but_the_persons_own_screen_can_answer_a_draft` and the
kitten's); a structural test pins that Neko's tool list has no draft, outbox, ledger, answer or send tool.

Later, a paired chat (Telegram) may answer too; it will be the owner's own chat id, and it will use this same request.

## The sent ledger

On Send, **Neko** writes a row in `sent` (store 26) before the tool is let go; the model never does: when, the thread and its cat, the
plugin and tool, a line saying what, the input exactly as sent, whether the person edited it and, if so, what the cat drafted.
Triggers refuse any change or delete. It is viewable at **Needs you ▸ Sent from Neko** (⌘2, at the end of the page; the heading is there only once something was sent: the page asks for the ledger when it opens): newest first,
"Edited by you" or "As drafted" on each row. `list_ledger` replies `ledger`. It is the record a cat can later read to avoid double
replies (that reading is not built).

## Tests

- `crates/neko-daemon/tests/outbox.rs` (real daemon, fake CLI, fake MCP server `neko-fake-mcp --record`): a draft in Ask, Follow and Full
  with the exact edited input reaching the tool; Skip; held tools only; a plugin naming none held for all; one at a time and Needs you's
  `behind`; expiry; the refusals above; no hook in a run without a sending plugin; the settings a sending plugin's run is given.
- `neko-fake-claude` runs `updatedInput` from a hook and reads a trailing `.*` in a matcher; `neko-fake-mcp` answers `tools/call` and refuses
  methods it does not know, as a real server does.
- Rig: `outbox-draft-send`, `outbox-edit`, `outbox-full-access`, `outbox-refused-for-cats` (fake CLI). `real-outbox` is written and **not run**:
  it needs the owner's approval, and is the one proof that the real CLI honours a hook's `updatedInput` for an MCP tool.

## Not here yet

X, Gmail and Telegram plugins (they will declare `send_tools`); a paired chat answering; pacing limits on DMs; the cat reading the
ledger; a Settings view of the ledger; the real CLI's `updatedInput` (unproven: if the CLI ignored it, an edited draft would run as drafted,
which is why `real-outbox` exists and why Send cannot be called proven until it has run).
