//! Usage you can read at a glance in the real daemon, with the fake CLI as `claude` (docs/knowledge/usage.md): what runs reported is
//! kept by kind, the report splits it by range and project and thread, a thread's own totals come back, the limit windows a run's
//! stream names are kept and pushed and survive a restart, and a window that is only close does not hold work back. Every wait has a
//! deadline; no model is called.

mod support;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(30);

fn screen(d: &Daemon) -> Client {
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    c
}

fn create(c: &mut Client, words: &str, workspace: Option<String>) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn until_done(c: &mut Client, id: &TaskId) {
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "timed out waiting for the run to end");
        if let Some(ServerMessage::Event { change: Change::TaskUpdated { task }, .. }) = c.next_event(Duration::from_millis(200)).unwrap()
            && task.id == *id
            && task.status == TaskStatus::Done
        {
            return;
        }
    }
}

fn report(c: &mut Client, from_ms: i64) -> UsageReport {
    match c.request(Request::GetUsage { from_ms }).unwrap() {
        Reply::Usage { report } => report,
        r => panic!("usage: {r:?}"),
    }
}

fn limits(c: &mut Client) -> Vec<LimitWindow> {
    match c.request(Request::GetLimits).unwrap() {
        Reply::Limits { limits } => limits,
        r => panic!("limits: {r:?}"),
    }
}

#[test]
fn runs_are_kept_by_kind_and_split_by_project_and_thread() {
    let d = Daemon::start("usage-report");
    let mut c = screen(&d);
    let folder = temp_dir("usage-report-acme");
    let ws = match c.request(Request::AddWorkspace { folder: folder.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    };
    let a = create(&mut c, "Rework billing [fake:usage:in=1000,out=200,read=9000,write=500,cost=0.3]", Some(ws.id.clone()));
    until_done(&mut c, &a.id);
    let b = create(&mut c, "A quick question [fake:usage:in=100,out=50,read=0,write=100,cost=0.01]", None);
    until_done(&mut c, &b.id);
    let r = report(&mut c, 0);
    assert_eq!((r.total.runs, r.total.input_tokens, r.total.output_tokens, r.total.cache_read_tokens, r.total.cache_write_tokens), (2, 1100, 250, 9000, 600), "four kinds, with the write apart from the fresh input");
    assert_eq!(r.total.cost_usd, Some(0.31), "the sum of what was reported");
    assert!((r.total.cache_hit().unwrap() - 9000.0 / 10_700.0).abs() < 1e-9);
    assert_eq!(r.kittens.runs, 0);
    assert_eq!(r.projects.len(), 2);
    assert_eq!(r.projects[0].workspace, ws.id, "the busier project first");
    assert_eq!(r.projects[0].threads[0].task, a.id);
    assert_eq!(r.projects[0].threads[0].own.cache_read_tokens, 9000);
    let far_future = report(&mut c, i64::MAX / 4);
    assert!(far_future.total.is_empty() && far_future.projects.is_empty(), "a range that has not begun has nothing");
    let Reply::ThreadUsage { totals } = c.request(Request::GetThreadUsage { task: a.id.clone() }).unwrap() else { panic!("thread usage") };
    assert_eq!((totals.sum.runs, totals.sum.output_tokens, totals.kittens.runs), (1, 200, 0));
    // The transcript's own run says the same, with the write kept.
    let Reply::Transcript { transcript } = c.request(Request::GetTranscript { task: a.id.clone() }).unwrap() else { panic!("transcript") };
    let u = transcript.runs[0].usage.as_ref().unwrap();
    assert_eq!((u.input_tokens, u.cache_write_tokens), (1500, Some(500)), "input counts the write, as it always did; the write is named too");
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn the_windows_a_run_names_are_kept_pushed_and_remembered() {
    let mut d = Daemon::start("usage-limits");
    let mut c = screen(&d);
    assert!(limits(&mut c).is_empty(), "nothing is known until Claude Code says");
    let t = create(&mut c, "Heavy morning [fake:usage:five=62,week=30]", None);
    let end = Instant::now() + T;
    let pushed = loop {
        assert!(Instant::now() < end, "no limits_changed arrived");
        if let Some(ServerMessage::Event { change: Change::LimitsChanged { limits }, .. }) = c.next_event(Duration::from_millis(200)).unwrap() {
            break limits;
        }
    };
    let by: Vec<(&str, Option<f64>, &str)> = pushed.iter().map(|w| (w.kind.as_str(), w.utilization, w.status.as_str())).collect();
    assert_eq!(by, vec![("five_hour", Some(0.62), "allowed"), ("seven_day", Some(0.3), "allowed")]);
    assert!(pushed[0].resets_at_ms.is_some_and(|at| at > pushed[0].seen_ms), "the reset time is in the future");
    until_done(&mut c, &t.id);
    assert_eq!(limits(&mut c), pushed, "a screen that comes later asks and gets the same");
    // Close to the limit does not hold anything back: the next thread runs.
    let t2 = create(&mut c, "Another [fake:usage:five=80]", None);
    until_done(&mut c, &t2.id);
    let l = limits(&mut c);
    assert_eq!((l[0].utilization, l[0].status.as_str()), (Some(0.8), "allowed_warning"));
    assert_eq!(l[1].utilization, Some(0.3), "the weekly window the second run did not name stays as it was");
    // A restart forgets nothing.
    drop(c);
    d.keep_dir = true;
    let dir = d.dir.clone();
    d.stop();
    drop(d);
    let d2 = Daemon::start_in(dir);
    let mut c2 = screen(&d2);
    assert_eq!(limits(&mut c2), l);
    assert_eq!(report(&mut c2, 0).limits, l, "and the report carries them");
}
