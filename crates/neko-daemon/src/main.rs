//! `neko-daemon [--data-dir DIR] [--port N]`: owns one data folder and serves the protocol to screens on this machine.
//!
//! One daemon per folder (an exclusive lock on `daemon.lock`); loopback only; every request carries the per-install token from the
//! folder's `token` file (mode 0600). SIGTERM, SIGINT or SIGHUP shut it down cleanly: connections are closed, the store is
//! checkpointed and `daemon.json` is removed. See docs/architecture.md.

mod account;
mod accounts;
mod attach;
mod briefing;
mod browser;
mod channels;
mod checks;
mod recipes;
mod commit;
mod email;
mod cattains;
mod choices;
mod crew;
mod files;
mod folders;
mod fsevents;
mod gitlock;
mod heat;
mod side;
mod edit;
mod fork;
mod hook;
mod import;
mod http;
mod land;
mod mcp_server;
mod outbox;
mod plugins;
mod projects;
mod power;
mod pr;
mod queue;
mod removal;
mod restart;
mod rounds;
mod rules;
mod runs;
mod search;
mod server;
mod subagents;
mod terminals;
mod undo;
mod usage;
mod waits;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: neko-daemon [--data-dir DIR] [--port N] [--version]\n\
  --data-dir DIR  the data folder (default: $NEKO_DATA_DIR, else ~/Library/Application Support/neko)\n\
  --port N        the loopback port to listen on (default: any free one, written to daemon.json)";

/// Exit code when another daemon already owns the folder.
const EXIT_IN_USE: u8 = 3;

fn default_data_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("NEKO_DATA_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/neko"))
}

fn main() -> ExitCode {
    // As a run's guardian (`--neko-run-guard`), this binary only guards: it never opens the store or the network.
    neko_core::guard::run_if_requested();
    // As a run's `PreToolUse` hook (`--hook`), it asks the daemon about one step and prints the decision.
    if std::env::args().nth(1).as_deref() == Some("--hook") {
        return hook::helper();
    }
    // As a run's own MCP server (`--mcp`), it is Neko's tools for the agent: subagents (docs/knowledge/subagents.md).
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        return mcp_server::serve();
    }
    let mut data_dir = None;
    let mut port = 0u16;
    let mut make_store_at: Option<i64> = None;
    let mut seed_starter_cats = false;
    let mut exit_with: Option<i32> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--data-dir" => data_dir = args.next().map(PathBuf::from),
            "--port" => match args.next().and_then(|p| p.parse().ok()) {
                Some(p) => port = p,
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            // Debug builds only: make the data folder's store as an older Neko left it (migrated no further than N) and stop. The QA rig
            // uses it to try a migration end to end (docs/knowledge/qa.md, `cattain-migrate`); a release build refuses it.
            "--make-store-at" if cfg!(debug_assertions) => make_store_at = args.next().and_then(|n| n.parse().ok()),
            // Debug builds only: put miso, mochi and tofu in the data folder's store as an older Neko had them, and stop. A new store has
            // no cats (store 37); the QA scenarios about what cats do say `"starter_cats": true` and start from this.
            "--seed-starter-cats" if cfg!(debug_assertions) => seed_starter_cats = true,
            // Debug builds only, for a daemon a test or the QA rig started: stop (as on SIGTERM) once process N is gone, so a test
            // that died without stopping it leaves nothing behind (docs/knowledge/run-guard.md, "Test daemons"). A release build
            // refuses it: the installed daemon outlives the app on purpose.
            "--exit-with-parent" if cfg!(debug_assertions) => match args.next().and_then(|p| p.parse::<i32>().ok()) {
                Some(p) => exit_with = Some(p),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            "--version" => {
                println!("neko-daemon {} (protocol {})", env!("CARGO_PKG_VERSION"), neko_protocol::PROTOCOL_VERSION);
                return ExitCode::SUCCESS;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("neko-daemon: unknown argument {other}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(data_dir) = data_dir.or_else(default_data_dir) else {
        eprintln!("neko-daemon: no data folder (pass --data-dir)");
        return ExitCode::from(2);
    };
    if seed_starter_cats {
        let _ = std::fs::create_dir_all(&data_dir);
        return match neko_core::Store::open(&data_dir.join(neko_protocol::files::STORE)).and_then(|mut s| s.seed_starter_cats(neko_core::Clock::now_ms(&neko_core::SystemClock))) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("neko-daemon: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if let Some(n) = make_store_at {
        let _ = std::fs::create_dir_all(&data_dir);
        return match neko_core::Store::open_at(&data_dir.join(neko_protocol::files::STORE), n) {
            Ok(_) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("neko-daemon: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if let Some(p) = exit_with {
        let _ = server::EXIT_WITH_PARENT.set(p);
    }
    match server::run(&data_dir, port) {
        Ok(()) => ExitCode::SUCCESS,
        Err(server::StartError::InUse) => {
            eprintln!("neko-daemon: another neko-daemon is running for {}", data_dir.display());
            ExitCode::from(EXIT_IN_USE)
        }
        Err(server::StartError::Other(e)) => {
            eprintln!("neko-daemon: {e}");
            ExitCode::FAILURE
        }
    }
}
