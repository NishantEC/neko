//! Mocking, real with fake (docs/knowledge/mocking.md): a real store of fake data written before the daemon starts, the real daemon
//! (with the fake CLI as `claude`) opening it, and live states made by the normal requests the app sends. Nothing here is a special
//! mode of the daemon.
mod support;

#[path = "../../../apps/neko/examples/mock/live.rs"]
mod live;

use std::path::Path;
use std::process::Command;

use live::Live;
use neko_protocol::{Reply, Request, TaskStatus};
use support::*;

/// Writes `preset`'s store into `dir` with `neko-mock-store` (built beside the daemon: `cargo build -p neko-core --bins`).
fn make_store(dir: &Path, preset: &str, extra: &[&str]) {
    let bin = Path::new(env!("CARGO_BIN_EXE_neko-daemon")).with_file_name("neko-mock-store");
    assert!(bin.is_file(), "build the store maker first: cargo build -p neko-core --bins ({} is missing)", bin.display());
    let out = Command::new(bin).arg("--preset").arg(preset).arg("--out").arg(dir).args(extra).output().unwrap();
    assert!(out.status.success(), "neko-mock-store: {}", String::from_utf8_lossy(&out.stderr));
}

fn started(name: &str, preset: &str) -> Daemon {
    let dir = temp_dir(name);
    make_store(&dir, preset, &[]);
    Daemon::start_in(dir)
}

#[test]
fn the_real_daemon_serves_a_generated_store_as_it_is() {
    let d = started("mock-serves", "power");
    let mut c = d.client();
    let tasks = match c.request(Request::ListTasks).unwrap() {
        Reply::Tasks { tasks } => tasks,
        r => panic!("list_tasks: {r:?}"),
    };
    let threads: Vec<_> = tasks.iter().filter(|t| t.listed() && t.workspace != neko_protocol::GENERAL).collect();
    assert_eq!(threads.len(), 120, "8 projects of 15 threads");
    assert_eq!(threads.iter().filter(|t| t.status == TaskStatus::Failed).count(), 2);
    assert_eq!(threads.iter().filter(|t| t.snoozed()).count(), 3);
    assert_eq!(threads.iter().filter(|t| t.settled).count(), 12);
    assert_eq!(threads.iter().filter(|t| t.unread()).count(), 9);
    assert_eq!(tasks.iter().filter(|t| t.subagent.is_some()).count(), 6, "kittens");
    // Nothing runs: a store has no live run, so no thread works or waits on the person yet.
    assert_eq!(live::read(&mut c).unwrap().working + live::read(&mut c).unwrap().needs, 0);
    match c.request(Request::ListCats).unwrap() {
        Reply::Cats { cats } => assert_eq!(cats.len(), 6),
        r => panic!("list_cats: {r:?}"),
    }
    match c.request(Request::ListRounds).unwrap() {
        Reply::Rounds { rounds, .. } => assert_eq!(rounds.len(), 2),
        r => panic!("list_rounds: {r:?}"),
    }
}

#[test]
fn live_states_come_from_real_threads_the_fake_cli_runs() {
    let d = started("mock-live", "power");
    let mut c = d.client();
    let before = live::read(&mut c).unwrap();
    let want = Live { needs: 3, working: 2, failed: 1, unread: 4, snoozed: 2, settled: 12 };
    let got = live::apply(&mut c, want).unwrap();
    assert_eq!(got, want, "after the requests the daemon has what was asked (it had {before:?})");
    // The three that need the person are real requests and questions, answerable like any.
    let needs = match c.request(Request::ListNeeds).unwrap() {
        Reply::Needs { items } => items.len(),
        r => panic!("list_needs: {r:?}"),
    };
    assert!(needs >= 3, "Needs you lists the real requests ({needs})");
    // And back down: the same requests the other way.
    let down = Live { needs: 1, working: 0, failed: 1, unread: 0, snoozed: 2, settled: 12 };
    assert_eq!(live::apply(&mut c, down).unwrap(), down);
}

#[test]
fn an_empty_preset_is_an_empty_store_and_long_titles_are_long() {
    let d = started("mock-empty", "empty");
    let mut c = d.client();
    assert_eq!(live::read(&mut c).unwrap(), Live::default());
    let dir = temp_dir("mock-long");
    make_store(&dir, "new", &["--long-titles"]);
    let d = Daemon::start_in(dir);
    let mut c = d.client();
    let tasks = match c.request(Request::ListTasks).unwrap() {
        Reply::Tasks { tasks } => tasks,
        r => panic!("list_tasks: {r:?}"),
    };
    assert!(tasks.iter().any(|t| t.title.chars().count() > 70), "a title is long: {:?}", tasks.iter().map(|t| t.title.clone()).collect::<Vec<_>>());
}

#[test]
fn a_store_is_never_made_over_another() {
    let dir = temp_dir("mock-twice");
    make_store(&dir, "new", &[]);
    let bin = Path::new(env!("CARGO_BIN_EXE_neko-daemon")).with_file_name("neko-mock-store");
    let out = Command::new(bin).arg("--preset").arg("power").arg("--out").arg(&dir).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("has a store already"));
}
