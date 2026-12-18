# Claude accounts, and out of limit in one press (store 39, protocol 57)

More than one Claude login on one Mac, and a way to carry on when one of them runs out. `crates/neko-protocol/src/accounts.rs` (types,
the folder a name proposes), `crates/neko-core/src/accounts.rs` (the rows, which account a thread uses), `crates/neko-daemon/src/accounts.rs`
(status from the CLI, sign-in, the card's options, `continue_on`, `handoff`), `crates/neko-daemon/src/runs.rs` (the run start that decides
whether a run resumes or starts a session of its own), and in the app `accounts.rs`,
`accounts_view.rs` (Settings ▸ Accounts, the card) and the Account chip in `chips.rs`. No code or text was taken from another project.

## What an account is

A name, the **runtime** it belongs to (`accounts.runtime`, `claude` for every account today; the wire omits it when it is `claude`, and
an older message without it reads as `claude`) and the runtime's own configuration location. The data model does not hard-code Claude:
the folder is "where that runtime keeps its login", the status and the sign-in command come from the runtime (`Runtime::account_status`,
`Runtime::sign_in_command`), and the out-of-limit card offers only accounts of the same runtime as the thread's, because a login and a
conversation do not cross runtimes (`continue_on` refuses a target of another runtime too, and the run start below tests the runtime the
same way it tests the account). Codex is the second runtime ([codex](codex.md)): its own runtime id and its two methods, the built-in
`codex-default` account (store 40) and accounts of its own, whose folder is a `CODEX_HOME`. Gemini is the third ([gemini](gemini.md)): `gemini-default` (store 41) and accounts whose folder is a `GEMINI_CLI_HOME` with file storage forced; its signed-in state is read from evidence, not a status command. Another runtime would add the same. For
Claude the location is the folder `CLAUDE_CONFIG_DIR` names.

For Claude: a configuration folder. Claude Code keeps a login and its conversations in one folder (`~/.claude`) and honours
`CLAUDE_CONFIG_DIR` to use another. The **Default** account is Claude Code's own folder: it has no folder row and no variable is set for
it, so a Neko with one account behaves exactly as before. Another account's runs get `CLAUDE_CONFIG_DIR=<folder>` in the environment of the
CLI and nothing else changes. `HOME` is never changed (a changed HOME would move Neko's own data, the Keychain and every tool's config).
`StartSpec.config_dir` carries it; the fake CLI records it (`config_dir`, `home`) in `NEKO_FAKE_RECORD`.

Up to 8 accounts; a name is 1 to 40 characters, unique without case. Removing an account forgets the row only: its folder and login stay,
and Neko never deletes or reads them. The default cannot be removed, and neither can an account threads are on.

## Signed in or not: what the CLI says

`claude auth status --json` with the account's `CLAUDE_CONFIG_DIR` (the same call Neko already makes to detect Claude Code; it spends
nothing and reads no credential). Neko keeps `loggedIn`, `authMethod` and `subscriptionType` ("Signed in with max"), never a name or an
address, cached for a minute (`ListAccounts{fresh:true}` asks again; Settings ▸ Accounts does when it opens). **Not proven on a real
account:** that `auth status` honours `CLAUDE_CONFIG_DIR`. It is what the variable is documented to do for every command, but it was not
run against a second real login (that would need one). When the CLI cannot say, the account shows "Unknown until its first run" and the
first run's own "not signed in" failure is the answer; nothing is guessed. A run on an account the CLI says is signed out is refused
before it starts ("Personal has no sign-in yet.") and no failed run is made.

## Adding and signing in

Settings ▸ Accounts ▸ **Add account…** asks for a name and proposes `~/.claude-<slug>` (editable). The daemon makes the folder empty with
mode 700, then **Add and sign in** asks `sign_in_account`: the daemon opens a terminal of its own (a PTY, as in `terminal.md`, kind
`sign_in`, belonging to no thread) that runs `claude auth login` with `CLAUDE_CONFIG_DIR` set, and the page draws it. The person finishes
in the browser; nothing typed in the terminal or shown in it is read, kept or sent. When the process ends the status is asked again. The
Default account is signed in as always, in Terminal (the card shows the command).

## Which account a run uses

The thread's own, else its cat's, else its project's, else Default. A cat's and a project's account are `settings` rows
(`account:cat:<id>`, `account:project:<id>`), set from Settings ▸ Accounts (a press cycles through the accounts). A kitten uses its
thread's account. The first run **pins** the answer to the thread (`tasks.account`), so a later change to a cat's or a project's account
does not move a thread that has begun. **Each run records the account it used** (`runs.account`; runs from before accounts count as
Default).

The **account rail** of the Model menu (it replaced the Account chip and the Provider rows, 2026-12-18; composer.md, "The Model menu") shows
each provider's accounts under that provider's tab, with a ring of the week used. On New thread its choice goes with the first
message; on an open thread it is sent as `set_account`, at any time, started or not. Choosing starts nothing.

## Continuing on another account: the same thread

A conversation lives in its account's folder, so `--resume` cannot cross accounts. A thread does not need a new one to change account:
its next run notices and starts over, told what was done.

The test is in the run start (`runs.rs`, `accounts::handoff`), not in any screen. When a run is about to resume a session, Neko reads
which account the run that made that session used (`Store::account_of_session`). If that is not the account this run is for:

1. the run starts a **fresh session** on the new account (no `--resume`, and no fork flag);
2. its prompt is prefixed with a no-model summary of the thread, the same builder a fork from a summary uses (`forks::summary`, here
   `forks::handoff`: the title, what the person asked, the files the runs changed, the last answer), in a `<neko-handoff>` block;
3. the transcript gets one quiet line where the switch happened, "Continued on Personal" (a notice, as "Started a new Claude Code
   session" is), written once, not on later runs;
4. the new run records its account and its own session, and later runs on that account resume it as always.

A run on the same account resumes as before. Because the test compares the account of the conversation with the account of the run, the
same path is the switch of **runtime** (Claude to Codex and back): an account implies its runtime, the check compares runtime and
account together (`accounts::handoff`), and a different runtime starts a session of its own the same way, with the quiet line "Continued
on Codex" and the model cleared. A kitten has its own account (and so its own runtime) through the same field: `start_subagent` takes
`runtime`. See [codex](codex.md) and [gemini](gemini.md) ("Continued on Gemini").

The person's press is the only thing that changes an account. Nothing here is ever started or switched by Neko itself.

## Out of limit, one press

Claude Code reports a usage limit as a `rate_limit_event` with `status: rejected`, `resetsAt` (seconds) and `rateLimitType`, and as a
final result whose text says "usage limit reached" with an epoch (`usage.md`, `runtimes.md`). The run ends as a failure of kind
`usage_limit`, and the limit window is stored for the account the run used (`limits` is kept by `(account, kind)`).

That failed thread is on Inbox as a card (`Need::Limit`, item `limit:<part id>`): "Work is out until 17:05. Continue on Personal?".

- One button for each **other** account of the same runtime that is signed in and not itself known to be out (`Account::can_take_over`),
  and **Wait**, which changes nothing (the card is only hidden here until something changes). The card also stands above the thread's
  composer.
- With no other account the card says when the limit resets and offers **Add account...** and Wait.
- A card goes by itself when the reset time has passed.
- **Continue on Personal** (`continue_on_account`, only ever from this press) sets the thread's account and starts a run in the **same
  thread** at once, with one line to carry on; the run start above does the rest: a session of its own on Personal, told by the summary,
  and "Continued on Personal" in the transcript. No new thread, and no rerun of earlier work with anyone else. It is the Account chip's
  choice plus a message, in one press. Refused: a kitten (continue its thread), the same account, an account not signed in or out itself,
  another runtime, a thread that is running, and a thread that has not run.
- The same switch without the card: change the chip on the thread and send the next message.

The fake CLI never replays a `[fake:...]` tag inside a summary.

Nothing is automatic. The existing hold on Neko's own automatic starts while any account reports a reached limit (`run-guard.md`,
schedules) is still global, not per account: it holds back only work Neko starts by itself. Not here yet: a per-account hold.

## Usage

Limit bars are drawn for each account under its name when there is more than one (`usage.md`). The small meter still shows the most used
window across accounts.

## Tests

`crates/neko-daemon/tests/accounts.rs` (the variable on a run and never HOME, sign-in through the fake's `auth login`, pinning, refusals,
the card's options, Continue in the same thread, a chip-driven switch on a started thread, same-account runs still resuming),
`apps/neko/tests/accounts.rs` (the page, the chip, the card), the QA scenario `accounts-limit`, and the
snap scenes `accounts-*`, `account-chip*`, `limit-card-*`, `limit-needs-*`, `usage-two-accounts`.
