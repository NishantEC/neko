//! Load (docs/knowledge/qa.md, "Load"): a real daemon on a copy of a big store (`crates/neko-core/tests/load.rs` makes one: 50
//! projects, 2,000 threads, 20 cats, 200 kittens, a thread of 5,000 parts), timing what the screens ask for. Ignored by default:
//!
//! ```text
//! NEKO_LOAD_DIR=/tmp/neko-load cargo test -p neko-daemon --test load -- --ignored --nocapture
//! ```
//!
//! The store is copied first; the copy is removed afterwards. The fake CLI is the daemon's `claude`; nothing calls a model.

mod support;
use std::time::{Duration, Instant};

use neko_protocol::*;
use support::*;

fn rss_kb(pid: u32) -> u64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid.to_string()]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0)
}

fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let r = f();
    println!("{what:<40} {:>8.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    r
}

#[test]
#[ignore = "a measurement on a big store: NEKO_LOAD_DIR"]
fn what_the_screens_ask_for_on_a_big_store() {
    let from = std::path::PathBuf::from(std::env::var("NEKO_LOAD_DIR").expect("NEKO_LOAD_DIR: a folder with a big store"));
    let dir = temp_dir("load");
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["neko.sqlite3", "neko.sqlite3-wal", "neko.sqlite3-shm"] {
        let _ = std::fs::copy(from.join(f), dir.join(f));
    }
    let started = Instant::now();
    let d = Daemon::start_in(dir);
    println!("{:<40} {:>8.1} ms", "daemon ready (open, migrate, recover)", started.elapsed().as_secs_f64() * 1000.0);
    let pid = d.child.id();
    let mut c = d.client();
    timed("subscribe", || c.request(Request::Subscribe).unwrap());
    let tasks = timed("list_tasks", || match c.request(Request::ListTasks).unwrap() {
        Reply::Tasks { tasks } => tasks,
        r => panic!("{r:?}"),
    });
    println!("  {} tasks", tasks.len());
    timed("list_workspaces", || c.request(Request::ListWorkspaces).unwrap());
    timed("list_cats", || c.request(Request::ListCats).unwrap());
    timed("list_needs", || c.request(Request::ListNeeds).unwrap());
    timed("get_briefing", || c.request(Request::GetBriefing { from_ms: None, to_ms: None }).unwrap());
    let week = neko_core::Clock::now_ms(&neko_core::SystemClock) - 7 * 86_400_000;
    timed("get_usage (7 days)", || c.request(Request::GetUsage { from_ms: week }).unwrap());
    timed("get_usage (90 days)", || c.request(Request::GetUsage { from_ms: week - 83 * 86_400_000 }).unwrap());
    for q in ["l", "login", "redirect module 1999", "refactor", "zzzz-nothing"] {
        timed(&format!("search {q:?}"), || c.request(Request::Search { query: q.into(), limit: Some(50) }).unwrap());
    }
    let long = tasks.iter().find(|t| t.title.starts_with("The long thread")).expect("the long thread");
    let parts = timed("get_transcript (the long thread)", || match c.request(Request::GetTranscript { task: long.id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript.parts.len(),
        r => panic!("{r:?}"),
    });
    println!("  {parts} parts");
    // A follow-up in the long thread, as the person would: the run's own work on a big store.
    let t = Instant::now();
    let Reply::Sent { fate: SendFate::Started { run } } = c.request(Request::FollowUp { task: long.id.clone(), words: "One more [fake:plain]".into(), answering: None, mode: None }).unwrap() else { panic!("sent") };
    loop {
        if let Reply::Transcript { transcript } = c.request(Request::GetTranscript { task: long.id.clone() }).unwrap()
            && transcript.runs.iter().any(|r| r.id == run && r.status == RunStatus::Done)
        {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(60), "the follow-up did not end");
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("{:<40} {:>8.1} ms", "a follow-up in the long thread, to Done", t.elapsed().as_secs_f64() * 1000.0);
    let minutes: u64 = std::env::var("NEKO_LOAD_MINUTES").ok().and_then(|m| m.parse().ok()).unwrap_or(0);
    let r0 = rss_kb(pid);
    println!("daemon resident {:.1} MB", r0 as f64 / 1024.0);
    for m in 0..minutes {
        // A screen asks again every minute, as the app's refreshes do.
        std::thread::sleep(Duration::from_secs(60));
        let _ = c.request(Request::ListNeeds).unwrap();
        let _ = c.request(Request::ListTasks).unwrap();
        println!("  after {} min: daemon resident {:.1} MB", m + 1, rss_kb(pid) as f64 / 1024.0);
    }
}
