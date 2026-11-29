# Channels: Telegram (2026-11-29)

Telegram is the first chat channel, shipped as a bundled plugin (decision 0003): it is **off until the person turns it on**, gives it a
bot token and pairs one chat. Protocol 35, store 27. Lane B's Outbox takes 34 and 26; migration 26 here is a placeholder that does
nothing, so the numbers agree until the lanes meet.

## What the person does

1. Settings ▸ Plugins ▸ Telegram: switch it on.
2. In Telegram, message @BotFather, send `/newbot`, copy the token. Paste it in the masked field and press Connect. Neko checks it with
   `getMe`, keeps it in the Keychain and shows the bot's address and a one-time code.
3. Send the code to the bot from their own Telegram. That chat is now the only chat Neko listens to. The card says "Paired with Asha".

Unpair forgets the chat and its messages and keeps the token (pairing again takes a new code). Remove turns it off, forgets the chat,
every message and the settings row, and deletes the token from the Keychain; the bot itself stays in Telegram (the card says so).
Turning the switch off stops everything but keeps the token and the pairing.

## What reaches the chat

- A card for each **Needs you** item, once (`channel_messages` remembers which; a restart sends nothing twice). At most five a pass;
  the rest are one line, "N more things need you. Open Neko to see them."
- A permission request that is not destructive: Allow once and Deny. A plan: Approve and Keep planning (a reply is the note). One
  question with up to eight options: a button each (a reply is the answer). A run's question: its options as buttons, or a reply.
- **Never from a chat**: a destructive request ("This one deletes or overwrites. Open Neko to answer this."), an Outbox draft (the chat is told it waits, never what it would send), a plugin's approval, a
  cat's proposal, a failure, the account, kittens to start, several questions or a multi-select, and anything new
  falls here by default. Such a message says "Open Neko to answer this." and has no button. A press that means nothing for its item,
  even a made-up one, is refused. "Always allow" is never offered.
- The morning **Briefing** as one message ("Good morning. 2 finished, 1 needs you." with up to five lines of each), once a day at the
  Briefing's morning time and only when there is news. It has its own cursor: the app's notification waits for a screen, this one is
  for when the person is away. A morning the Mac slept through is passed over.
- **Reply** to any message about a thread and the words go into that thread: a plain follow-up, or the answer to its question. Words
  that are not a reply get a short help line. A card answered in the app is edited in the chat ("No longer waiting.", buttons gone);
  one answered in the chat ends "Allowed once. (from Telegram)".

A press or a reply is the same request the app sends (`server::call`), so it is the same record: the app's card updates through the
usual `needs_changed`, a second answer is refused as `already_answered`, and the chat is told "That was already answered."

## The owner rule

Only the paired chat counts (a private chat whose sender is the chat). Before a pairing, only the code does anything. Every other
message or press is **dropped, counted and logged** ("dropped a message from a chat that is not paired (N so far)", never its words or
its sender) and never answered, so a stranger learns nothing about the bot. The count shows on the card. The code works once, for ten
minutes and five wrong tries; then a new one is made. Changing the token clears the pairing (it may be another bot).

## The token

The Keychain (`dev.neko.plugins`, account `telegram/bot_token`, the plugins' secrets code); in a debug daemon `NEKO_SECRETS_FILE`
stands in. It is held in memory while the daemon runs, goes up once in `set_channel_token`, is checked by shape before use, and is
never in the store, an event, a reply or a log (tests grep the data folder). **curl gets its URL and body on standard input
(`--config -`)**, never on its command line, where any process of the same user could read the token in `ps`.

## The network

`getUpdates` long polling (25 s) from the daemon while the plugin is on and has a token: no public address, no webhook. The system
`/usr/bin/curl` over https (`proto =https`), so no TLS library and no new dependency: `crates/neko-plugin-telegram` is a crate only
because the rig and the tests need its fake Bot API as a binary and a library; the real client is 200 lines. A poll in flight is
ended by its curl's process id when the plugin is turned off or the daemon stops. A refused token (401/404) stops polling until a new
one is given; no network is a plain sentence on the card and a try again every five seconds. **While the Mac sleeps nothing is sent
and nothing is read** (the card says so); what waits goes when it wakes, and a sender pass runs at least every thirty seconds.

## Where it lives

`neko-core/src/channel.rs` (the store rows, the message and button words, the pairing code), `neko-daemon/src/channels/` (`mod.rs`
the switch, token, pairing and requests; `telegram.rs` the poller and the sender), `neko-plugin-telegram` (the client and the fake),
`apps/neko/src/telegram.rs` and `telegram_view.rs` (the card). Hooks in other lanes' files, each a line or two: `server.rs` (the
`channels` hub, `needs_snapshot`, `call`, a poke after a Needs you push, the request arms), `plugins.rs` (`keychain_*` made
`pub(crate)`), `plugins_view.rs` (the card under the Browser's), `settings_view/mod.rs` (a search entry), `icons.rs` (a paper plane).

## Tests and the rig

Never the real Telegram. `neko_plugin_telegram::fake` is a Bot API on 127.0.0.1 with the shapes of Telegram's public documentation
(`getMe`, `getUpdates` with `offset`, `sendMessage`, `editMessageText`, `answerCallbackQuery`, a 401 for a wrong token, a refusal past
4096 characters) and `/_fake/say`, `/_fake/press`, `/_fake/sent` for a rig step to reach with curl. Debug daemons only:
`NEKO_TELEGRAM_FAKE` (start it in the daemon; its address is `<data>/telegram-fake.addr`, every call in `telegram-fake.log`),
`NEKO_TELEGRAM_API`, `NEKO_TELEGRAM_POLL_SECS`, `NEKO_TELEGRAM_CODE`, `NEKO_TELEGRAM_MORNING_NOW`. Rig: `telegram-off-by-default`,
`telegram-pair`, `telegram-allow-from-chat`, `telegram-stranger-dropped`, `telegram-outbox-draft`. `real-telegram` (cli `manual`) is a written owner check,
not run.

## Not here yet

Answering Outbox drafts (anything that sends, pays or deletes for the person) from the chat; Always allow; photos and files; more than one chat; groups;
a second channel (the protocol's `channel` field is the name, so Slack or Discord reuse the requests); starting a new thread from the
chat.
