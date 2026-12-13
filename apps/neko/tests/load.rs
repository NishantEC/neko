//! Load, in the app (docs/knowledge/qa.md, "Load"): the real app state and views, headless, against a real daemon on a copy of a big
//! store (`crates/neko-core/tests/load.rs` makes one). It times what the person waits for: the first frame with every thread, a frame
//! of the sidebar, scrolling it, ⌘K's answer, Needs you, the Briefing, Usage (⌘5) and the long thread; and the memory it holds.
//! Ignored by default:
//!
//! ```text
//! NEKO_LOAD_DIR=/tmp/neko-load NEKO_DAEMON_BIN=… cargo test --test load -- --ignored --nocapture
//! ```

mod support;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use neko_app::state::{App, Daemon};
use rune::{Key, Mods, Runtime};
use support::*;

fn rss_mb() -> f64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().unwrap_or(0.0) / 1024.0
}

fn until(rt: &mut Runtime<App>, what: &str, ok: impl Fn(&Runtime<App>) -> bool) -> f64 {
    let t = Instant::now();
    while !ok(rt) {
        assert!(t.elapsed() < Duration::from_secs(60), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(0.016);
    }
    rt.frame(0.016);
    t.elapsed().as_secs_f64() * 1000.0
}

/// The worst and the middle of `n` frames, each after `step` changes the state.
fn frames(rt: &mut Runtime<App>, n: usize, mut step: impl FnMut(&mut Runtime<App>, usize)) -> (f64, f64) {
    let mut all = Vec::new();
    for i in 0..n {
        step(rt, i);
        let t = Instant::now();
        rt.frame(0.016);
        all.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    all.sort_by(f64::total_cmp);
    (all[all.len() - 1], all[all.len() / 2])
}

#[test]
#[ignore = "a measurement on a big store: NEKO_LOAD_DIR"]
fn the_app_on_a_big_store() {
    let bin = PathBuf::from(std::env::var("NEKO_DAEMON_BIN").expect("NEKO_DAEMON_BIN"));
    let fake = bin.with_file_name("neko-fake-claude");
    let from = PathBuf::from(std::env::var("NEKO_LOAD_DIR").expect("NEKO_LOAD_DIR"));
    let dir = std::env::temp_dir().join(format!("neko-load-app-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("home/.claude")).unwrap();
    for f in ["neko.sqlite3", "neko.sqlite3-wal", "neko.sqlite3-shm"] {
        let _ = std::fs::copy(from.join(f), dir.join(f));
    }
    // SAFETY: before any thread of this test reads the environment. Never the real `claude`.
    unsafe {
        std::env::set_var("NEKO_CLAUDE_BIN", &fake);
        std::env::set_var("HOME", dir.join("home"));
    }
    let rss0 = rss_mb();
    let mut rt = runtime((1440.0, 900.0), false, |_| {});
    let conn = neko_app::link::Conn::start(dir.clone(), Some(bin), || {});
    rt.update(move |s, _| {
        s.daemon = Daemon::Starting;
        s.conn = Some(conn);
    });
    let ms = until(&mut rt, "connected with every thread", |rt| rt.state.daemon == Daemon::Connected && rt.state.needs_loaded && rt.state.tasks.len() > 2000);
    println!("connect, start the daemon, load {} threads: {ms:.0} ms", rt.state.tasks.len());
    let pid = neko_protocol::client::find(&dir).ok().map(|(i, _)| i.pid as i32);
    let t = Instant::now();
    rt.frame(0.016);
    println!("first frame with every thread: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    let (worst, mid) = frames(&mut rt, 30, |_, _| {});
    println!("sidebar at rest, 30 frames: worst {worst:.1} ms, median {mid:.1} ms");
    let (worst, mid) = frames(&mut rt, 60, |rt, i| {
        let (x, y) = (140.0, 500.0);
        rt.wheel(x, y, if i < 40 { -240.0 } else { 240.0 });
    });
    println!("scrolling the sidebar, 60 frames: worst {worst:.1} ms, median {mid:.1} ms");
    // Unfold every project, then scroll again.
    rt.update(|s, _| s.folded.clear());
    let (worst, mid) = frames(&mut rt, 30, |rt, _| rt.wheel(140.0, 500.0, -400.0));
    println!("every project open, scrolling, 30 frames: worst {worst:.1} ms, median {mid:.1} ms");
    // A frame that builds the whole window again (any change does: a word streamed, a key typed).
    let (worst, mid) = frames(&mut rt, 30, |rt, i| rt.update(move |s, _| s.now_ms += i as i64));
    println!("a whole rebuild, 30 frames: worst {worst:.1} ms, median {mid:.1} ms");
    // NEKO_LOAD_SPIN=N: rebuild for N seconds, for a profiler to sample (`sample <pid> 5`).
    let spin: u64 = std::env::var("NEKO_LOAD_SPIN").ok().and_then(|m| m.parse().ok()).unwrap_or(0);
    if spin > 0 {
        println!("spinning {spin} s in pid {}", std::process::id());
        let t = Instant::now();
        let mut i = 0i64;
        while t.elapsed() < Duration::from_secs(spin) {
            i += 1;
            rt.update(move |s, _| s.now_ms += i);
            rt.frame(0.016);
        }
    }

    // ⌘K: typing "login" a letter at a time, to the answer for the whole word.
    rt.update(|s, _| s.open_palette());
    rt.frame(0.016);
    let t = Instant::now();
    for ch in "login".chars() {
        rt.key(rune::KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
        rt.frame(0.016);
    }
    let typed = t.elapsed().as_secs_f64() * 1000.0;
    let ms = until(&mut rt, "⌘K's answer", |rt| !rt.state.palette_loading());
    println!("⌘K: five letters typed in {typed:.0} ms, the answer {ms:.0} ms after the last");
    rt.update(|s, _| s.close_palette());
    rt.frame(0.016);

    for (name, open) in [("Needs you", App::open_needs as fn(&mut App)), ("the Briefing", App::open_briefing), ("Usage (⌘5)", App::open_usage)] {
        let t = Instant::now();
        rt.update(move |s, _| open(s));
        rt.frame(0.016);
        let first = t.elapsed().as_secs_f64() * 1000.0;
        // Until the page has its data (its loading stops changing the tree): eight frames apart, the same count.
        let mut last = 0usize;
        let mut same = 0;
        let t2 = Instant::now();
        while same < 8 && t2.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
            rt.frame(0.016);
            let n = rt.elements().len();
            if n == last { same += 1 } else { same = 0; last = n }
        }
        let (worst, mid) = frames(&mut rt, 20, |_, _| {});
        println!("{name}: first frame {first:.0} ms, settled after {:.0} ms, then frames worst {worst:.1} ms, median {mid:.1} ms", t2.elapsed().as_secs_f64() * 1000.0);
    }

    // The long thread.
    let long = rt.state.tasks.iter().find(|t| t.title.starts_with("The long thread")).map(|t| t.id.clone()).expect("the long thread");
    let t = Instant::now();
    let id = long.clone();
    rt.update(move |s, _| s.open_task_id(&id));
    let ms = until(&mut rt, "the long thread loaded", |rt| rt.state.books.get(&long).is_some_and(|b| b.loaded));
    println!("the long thread (5,000 parts): loaded and drawn in {ms:.0} ms (from the press, {:.0} ms)", t.elapsed().as_secs_f64() * 1000.0);
    let (worst, mid) = frames(&mut rt, 60, |rt, i| rt.wheel(900.0, 450.0, if i < 45 { 600.0 } else { -600.0 }));
    println!("scrolling the long thread up, 60 frames: worst {worst:.1} ms, median {mid:.1} ms");

    let minutes: u64 = std::env::var("NEKO_LOAD_MINUTES").ok().and_then(|m| m.parse().ok()).unwrap_or(0);
    println!("app (test process) resident: {rss0:.0} MB before, {:.0} MB now", rss_mb());
    for m in 0..minutes {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(60) {
            rt.frame(0.016);
            std::thread::sleep(Duration::from_millis(16));
        }
        println!("  after {} min: {:.0} MB", m + 1, rss_mb());
    }

    rt.update(|s, _| s.conn = None);
    if let Some(pid) = pid {
        // SAFETY: the daemon this test's app started, by the PID it wrote.
        unsafe { libc::kill(pid, libc::SIGTERM) };
        let end = Instant::now() + Duration::from_secs(10);
        // SAFETY: signal 0 only asks whether it exists.
        while unsafe { libc::kill(pid, 0) } == 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
