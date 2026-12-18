# Usage at a glance

What the runs used and how close the plan's limits are, readable in a few seconds. `crates/neko-protocol/src/usage.rs` (types and the
pace maths), `crates/neko-core/src/usage.rs` (adding up, keeping limits), `crates/neko-daemon/src/usage.rs`, and in the app
`usage.rs` (words), `usage_view.rs` (the page and the meter). Nothing is estimated: every figure is something Claude Code reported in
a run's own stream, and a figure it did not report is not drawn. There is no price table.

## What Claude Code really tells us

Read from the installed 2.1.333's own SDK types (`strings` on the binary), as `transcript.md` does for a busy provider. No paid call was
made, no OAuth token was read, and Anthropic's API was never called.

**Proven in the types**
- `rate_limit_event.rate_limit_info`: `status` (`allowed`, `allowed_warning`, `rejected`), `resetsAt` (Unix seconds), `rateLimitType`
  (`five_hour`, `seven_day`, `seven_day_opus`, `seven_day_sonnet`, `seven_day_overage_included`, `overage`), `utilization` (the share of
  the window used, usually 0 to 1, above 1 when use ran past the cap), `surpassedThreshold`, `isUsingOverage`, and
  `unifiedWindows.{five_hour, seven_day, seven_day_overage_included}` each with `utilization`, `resetsAt`, `status`,
  `surpassedThreshold`. The top level describes the window now limiting; `unifiedWindows` tracks every window on every observation
  (the types call it internal). Window lengths are the CLI's own constants: 18 000 s and 604 800 s.
- A run's `result.usage`: `input_tokens`, `output_tokens`, `cache_read_input_tokens`, `cache_creation_input_tokens`; `total_cost_usd`;
  `modelUsage` per model.
- A control request `get_usage` returns "Structured /usage data" (plan utilization windows from the claude.ai usage endpoint). It needs a
  live session and is the CLI calling Anthropic with the person's own login. Neko does **not** use it.
- `/usage` itself is interactive; no non-interactive print of it was found.

**Assumed (never seen from a real account, which would cost a call)**
- That a normal run's stream actually carries `utilization` and `unifiedWindows` (the types allow it; older versions sent only
  `status`). When it does not, the page says what is known: "Close to the limit", "Limited until 17:00", no percentage.
- That `resetsAt` is in seconds (the existing code already treats it so).
- That one event per change is sent, not one per request.

## What is kept (store version 34, protocol 46)

- `usage.cache_write_tokens` (NULL for a run recorded before). `usage.input_tokens` still counts the write, as it always did, so
  nothing older changed; the page's fresh input is `input_tokens - cache_write_tokens`, and an older run counts all of it as input.
- `limits`: the newest report of each window (`kind`, `utilization?`, `status`, `resets_at_ms?`, `seen_ms`). A repeat changes nothing and
  pushes nothing. What an event leaves out keeps its earlier value unless the reset time moved (a new window forgets the old share). A
  bare "allowed" naming no window, and an "allowed" with no share and no reset for a window nobody knows, is not kept.
- Requests `get_usage {from_ms}` (reply `usage`), `get_thread_usage {task}` (reply `thread_usage`), `get_limits` (reply `limits`) and
  the push `limits_changed` (stored, so a screen that connects later asks).

## Per account (store 39, protocol 57)

`limits` is kept by `(account, kind)` and `LimitWindow.account` says whose window it is (`default` when none is named, so an older daemon's
words read the same). Claude Code reports a limit for the login a run used, so each run's windows are stored for the account that run was
started on (`accounts.md`). The page draws each account's bars under its name when there is more than one account; with one it is as it
was. A thread whose account hits a rejected window becomes a card with Continue on another account (`accounts.md`). The small meter
still shows the most used window across accounts. The Model menu shows the same windows for each account, small: a ring of the week used
around each account on its rail (teal, amber from 80%, red from 95%, none when unknown), "Session 12% · 17:05  Week 34% · Mon" under the
account's name, and a ring on the Model chip for the thread's account (`composer.md`, "The Model menu"); it reads `s.limits` through
`usage::live`, so a window that has reset is not shown.

## The page (⌘5, View ▸ Usage, ⌘K "Usage")

⌘⇧U is Mark as Unread, so Usage is ⌘5, after Home, Inbox, Schedules and Catch up. Today, 7 days and 30 days (the last 7 or 30 days from
now; Today from local midnight).

1. **Limits**: a bar for each window Claude Code reported that has not reset since, short window first. The bar fills to the share, a
   thin tick marks the share of the window that has passed (where steady use would be by now), and one sentence says where it is heading:
   "At this pace the five-hour limit runs out in 1 h 20 m." / "On pace, resets at 17:00." / "Limited until 17:00." / "Close to the
   five-hour limit. Resets at 17:00." A limit that only gave a status draws no percentage: a reached limit shows a full bar and no
   number, a warning shows an empty bar. Too early in a window (under 2 % of it) nothing is forecast. A window whose reset time has
   passed is not drawn; with none, the page says Claude Code has not reported a limit (yet, or since the reset).
2. **Tokens**: the total, the **cache-hit rate** (cache read over everything that went in: fresh input + cache write + cache read), four
   kinds (cached, cache write, input, output) as a bar and a list, the **cost as Claude Code reports it** (the sum of reported costs;
   none shown when no run reported one; marked API-equivalent, not charged, on a subscription) and "Of which kittens".
   Inside the card, **By model**: each model's tokens, runs and reported cost for the range, biggest first (`UsageReport.by_model`,
   protocol 53; the family `Sonnet`, `Opus`, `Haiku`, else the name as reported, "Unnamed" for a run that named none). The rows add up to
   the total less side questions, which have no model. The Model chip's menu draws its averages from the same split
   (`composer.md`, "What each model has cost"; "Compare in Usage" opens this page on 30 days).
3. **By project and thread**: biggest first, a thread's row shows tokens, cache hit and cost; with kittens it adds the thread's own runs
   ("Itself") and each kitten under it (a grandkitten stays under the thread). Eight threads a project, then "and N more". A kitten that
   ran in the range while its thread did not still appears under its thread. Runs of a removed thread are not counted (the rows went
   with it).

## The meter

One quiet line at the foot of the sidebar's card: "Five-hour 62%" with a thin bar, opening the page (the rail's Usage tile, ⌘5,
opens it too). It shows only when a window is past half used,
or reported close or reached, and has not reset (`neko_protocol::usage::meter_worthy`); the most used one wins, a reached one first.
Nothing known, no meter. Its accessible name is the whole sentence.

## A thread's Overview

Under Usage: "In all: 1.2M tokens · 91% cache hit · $0.42 · kittens 5k" (the thread and its kittens, whatever their age), asked when
the Overview shows and again after a run ends.

## Not here yet

Auto-pause and resume at a reset (run-guard.md has the pause), a per-model split of side questions, a history of the limit shares, forecasting from more
than the one reading, and the `get_usage` control request.

Tests: `crates/neko-protocol/src/usage.rs` (pace, tick, forecast, meter, hit rate, with fixed clocks and a reset passing),
`crates/neko-core/tests/usage.rs`, `crates/neko-daemon/tests/usage.rs`, `apps/neko/tests/usage.rs`, `apps/neko/src/usage.rs`; QA
scenario `usage`; scenes `usage`, `usage-limited`, `usage-empty`, `usage-today`, `usage-meter`, `usage-meter-limited`,
`pane-overview-usage`. The fake CLI's `usage:KEY=N,...` script reports usage and `unifiedWindows`.

The pace idea (a tick for steady use, a forecast from the current rate) also appears in Synara (MIT) and Pogon (closed); this was
written fresh from the SDK's own window lengths, and no code was taken, so no licence text or NOTICE line is needed.

## Side questions (protocol 51, store 35)

A side question (`side-and-fork.md`) has no run of its own, so what it used, as Claude Code reported it, is kept in `side_usage` under the thread it was
asked in. It counts in every total (the page's, the thread's "In all"), and is shown apart so the totals stay true: "Of which side questions" under the
kittens' line, a row under its thread, and "side questions N tokens" in the thread's Overview line.
