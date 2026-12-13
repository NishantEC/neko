//! The sidebar with many threads (stress test, 2026-12-13): 50 projects, 2,000 threads and 16 cats at work. Every frame that builds the
//! window builds the sidebar (a word streamed, a key typed), so building it must stay cheap: it once asked each cat's state for each
//! project's group, a pass over every thread each time (18 ms a build in a release build, most of it there).

mod support;
use std::time::Instant;

use neko_app::state::App;
use neko_protocol::{Cat, Task, TaskId, TaskStatus, Workspace};
use support::{runtime, scenes};

fn big(s: &mut App) {
    let now = s.now_ms;
    s.workspaces = (0..50)
        .map(|p| Workspace { id: format!("ws_{p:02}"), name: format!("acme-{p:02}"), folder: Some(format!("/Users/example/acme-{p:02}")), created_ms: now - 1_000_000, removed_ms: None, position: p, missing: false })
        .collect();
    s.cats = (0..16)
        .map(|c| Cat {
            id: format!("cat_{c}"),
            name: format!("miso {c}"),
            face: "tabby".into(),
            purpose: Some(format!("Area {c}")),
            workspace: Some(format!("ws_{:02}", c % 50)),
            thread: None,
            model: None,
            access: None,
            created_ms: now - 1_000_000,
            retired_ms: None,
            made_in: None,
            away: None,
            may_start_in: Vec::new(),
        })
        .collect();
    s.tasks = (0..2000)
        .map(|i| {
            let cat = (i % 10 == 0).then(|| format!("cat_{}", i % 16));
            let mut t = Task::blank(TaskId(format!("task_{i:05}")), &format!("ws_{:02}", i % 50), &format!("Fix the login redirect in module {i}"), &format!("Fix module {i}"), now - 600_000 + i as i64, cat.as_deref());
            t.status = if i % 7 == 0 { TaskStatus::Working } else { TaskStatus::Done };
            t.activity_ms = now - 600_000 + i as i64;
            t
        })
        .collect();
    s.open = None;
}

#[test]
fn building_the_window_with_2000_threads_stays_cheap() {
    let base = scenes().iter().find(|s| s.0 == "threads-pinned").unwrap().1;
    let mut rt = runtime((1440.0, 900.0), false, base);
    rt.update(|s, _| big(s));
    rt.update(|s, _| s.folded.clear());
    for _ in 0..3 {
        rt.frame(0.016);
    }
    let mut all = Vec::new();
    for i in 0..15 {
        rt.update(move |s, _| s.now_ms += i);
        let t = Instant::now();
        rt.frame(0.016);
        all.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    all.sort_by(f64::total_cmp);
    // The fastest of fifteen: a busy machine slows some builds, not all of them.
    let (fastest, median) = (all[0], all[all.len() / 2]);
    println!("a whole build with 2,000 threads: fastest {fastest:.1} ms, median {median:.1} ms, worst {:.1} ms", all[all.len() - 1]);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("ws-ws_49")), "every project is drawn");
    // Measured 2026-12-13 in a debug build (the gate's): 165 ms before the fix, 90 ms after; in a release build 18 ms and 11 ms.
    let limit = if cfg!(debug_assertions) { 130.0 } else { 15.0 };
    assert!(fastest < limit, "a whole build takes {fastest:.1} ms at best (limit {limit} ms)");
}
