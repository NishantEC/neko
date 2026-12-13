# Mocking: the real app and the real daemon, only the data fake

`scripts/mock.sh [empty|new|power|extreme]` opens the real Neko on fake data. Nothing in the app or the daemon knows it is a
mock: there is no mock mode, no mock request and no protocol change. Only the **data** is made up.

## What runs

1. **`neko-mock-store`** (`crates/neko-core/src/mock.rs`, a small binary) writes a real store into a temporary data folder
   before any daemon runs: projects (folders under `<data>/folders/`), threads, finished runs, kittens, a pull-request card, cats
   and rounds, with ages from minutes to days. It uses the same `Core` calls the daemon uses (`create_task_for`, `RunBook`, ...).
   It refuses a folder that already has a store. `--seed N` repeats a store; another seed is a shuffle; `--long-titles` makes
   titles long.
2. **The real debug daemon** opens that folder with the fake CLI as `claude` (`NEKO_CLAUDE_BIN`), `NEKO_DEBUG_CLOCK=1` and
   `--exit-with-parent`. Its start-up recovery marks any running run interrupted, so only states at rest can be stored.
3. **Neko Dev**, the real app (a development bundle with its own bundle id and preferences), opened on that folder.
4. **Neko Mock** (`apps/neko/examples/neko-mock.rs`), a small control window.

## Presets

| Preset | Projects x threads | Cats, rounds | Needs you | Working | Failed | Unread | PRs | Kittens | Snoozed | Settled |
|---|---|---|---|---|---|---|---|---|---|---|
| empty | 0 | 0, 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| new | 1 x 2 | 0, 0 | 0 | 1 | 0 | 1 | 0 | 0 | 0 | 0 |
| power | 8 x 15 = 120 | 6, 2 | 4 | 5 | 2 | 9 | 14 | 6 | 3 | 12 |
| extreme | 20 x 25 = 500 | 8, 4 | 12 | 14 | 6 | 40 | 60 | 20 | 15 | 80 |

Failed, unread, PRs, kittens, snoozed and settled are **stored**. Needs you and Working are **live**: a thread that waits on the
person or works is a running process, and a restarted daemon would mark it interrupted.

## Live states: real threads, the fake CLI

Neko Mock (`apps/neko/examples/mock/live.rs`) produces live states with the requests the app sends. "Needs you: 5" starts real
threads whose words carry a fake-CLI script (`[fake:permission]`, `[fake:askq]`, `[fake:plan]`) until five real requests wait;
"Working" starts threads with `[fake:work:3600:step=3000]`; "Failed" starts `[fake:crash]` ones. Fewer means `stop_task` or
`remove_task`. Snoozed, Settled and Unread are `snooze_task`, `settle_task`, `mark_unread` and `mark_read` on threads at rest.
The window brings a fresh store to the preset's Needs you and Working by itself.

## Time

Only the existing debug clock: Neko Mock's +15 min, +1 hour and +1 day send `debug_clock` (the rounds scheduler's clock). Ages in
the store are fixed when it is made.

## A new preset, a shuffle, long titles

These mean a new store. Neko Mock writes a request file; `scripts/mock.sh` stops the daemon (by PID), wipes the folder,
regenerates it and restarts the daemon. Neko Dev reconnects as after any restart.

## Tests and QA

- `crates/neko-core/tests/mock.rs`: each preset's stored counts, the live counts stated, a seed repeats, long titles, ages.
- `crates/neko-daemon/tests/mock.rs`: the real daemon serves a generated store as it is; live states come from real threads and
  the fake CLI and move up and down; an empty preset with long titles; a store is never made over another. The daemon ends with
  its parent.
- QA scenario `mock-power` (`scripts/qa/run.sh mock-power`, `"setup": {"mock": "power"}`): the real app on the Power store shows 2
  waiting (the failed threads); two real `create_task` requests make it 4.

## Not here

No model call ever (the fake CLI is `claude`; the daemon never sees a real one). It never touches `/Applications/Neko.app` or its
data. Live states disappear when the daemon restarts. Working threads run an hour at most.

## The Sidebar lab

The in-app Sidebar lab (`docs/knowledge/sidebar-lab.md`) is to be **retired** once this covers it: the real sidebar on real
(fake) data replaces its fake-data options. It is not removed yet.
