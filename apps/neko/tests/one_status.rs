//! One status function on every surface (docs/knowledge/threads.md, "The status"): a thread's word and reason are the same on the
//! sidebar's row, the band, the Needs you card, the Briefing and the notification. One fixture thread that failed (not signed in),
//! one that stopped unexpectedly and one that wants to run a command go through all five; each string is the one
//! `neko_protocol::status` makes, and no older wording ("could not go on", "did not finish") is left anywhere.

mod support;
use neko_app::notify::{Here, Notifier, Recorder, Sent, Whose};
use neko_app::state::App;
use neko_protocol::briefing::{Briefing, BriefingTask, BriefingTotals, FinishedEnd};
use neko_protocol::status::{describe, need_leader, need_reason};
use neko_protocol::undo::Offer;
use neko_protocol::{FailureKind, Need, NeedsItem, RunId, Task, TaskId};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn texts(rt: &rune::Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn names(rt: &rune::Runtime<App>) -> Vec<String> {
    nodes(&rt.accessibility_json()).iter().map(|(_, n)| str_of(n, "name").to_owned()).collect()
}

fn id_of(rt: &rune::Runtime<App>, title: &str) -> TaskId {
    rt.state.tasks.iter().find(|t| t.title.starts_with(title)).map(|t| t.id.clone()).unwrap_or_else(|| panic!("no thread {title}"))
}

fn task_of(rt: &rune::Runtime<App>, id: &TaskId) -> Task {
    rt.state.tasks.iter().find(|t| &t.id == id).cloned().unwrap()
}

fn stalled(rt: &mut rune::Runtime<App>) -> TaskId {
    let id = TaskId("task_00000000000000000000000077".into());
    let item_id = id.clone();
    rt.update(move |s, _| {
        let mut t = s.tasks.iter().find(|t| t.title.starts_with("Sync the changelog")).cloned().unwrap();
        t.id = item_id.clone();
        t.title = "Fix the nightly build".into();
        t.failure_line = "Claude Code stopped unexpectedly.".into();
        t.needs_you = true;
        s.needs.push(NeedsItem {
            id: "failure:part_77".into(),
            task: item_id.clone(),
            workspace: t.workspace.clone(),
            title: t.title.clone(),
            cat: String::new(),
            cat_name: String::new(),
            since_ms: s.now_ms - 60_000,
            need: Need::Failure { failure: FailureKind::Stalled, text: "Claude Code stopped unexpectedly.".into(), next: None, command: None },
            subagent: None,
        });
        s.tasks.push(t);
    });
    settle(rt);
    id
}

/// A briefing with the failed thread among the finished and every waiting item.
fn briefing_of(s: &App, failed: &Task) -> Briefing {
    Briefing {
        from_ms: s.now_ms - 3_600_000,
        to_ms: s.now_ms,
        first: false,
        read_ms: None,
        next_morning_ms: None,
        needs: s.needs.clone(),
        finished: vec![BriefingTask {
            task: failed.id.clone(),
            workspace: failed.workspace.clone(),
            title: failed.title.clone(),
            cat: String::new(),
            cat_name: String::new(),
            ended_ms: s.now_ms - 600_000,
            end: FinishedEnd::Failed,
            answer: Some(failed.failure_line.clone()),
            changes: None,
            branch: None,
            run: RunId("run_1".into()),
            offer: Offer::default(),
        }],
        rounds: Vec::new(),
        rounds_ran: 0,
        rounds_not_run: 0,
        working: Vec::new(),
        totals: BriefingTotals { finished: 1, ..BriefingTotals::default() },
        cattains: Vec::new(),
        new_cattains: Vec::new(),
    }
}

#[test]
fn a_thread_has_one_word_and_one_reason_on_every_surface() {
    let mut rt = runtime((1200.0, 800.0), false, |s| { scene("sparse-status")(s); s.pane.choice = Some(false); });
    let stall = stalled(&mut rt);
    let fail = id_of(&rt, "Sync the changelog");
    let perm = id_of(&rt, "Find out why the nightly build is slow");
    // The request in the fixture runs a short command, so the card says it whole.
    rt.update(|s, _| {
        for i in &mut s.needs {
            if let Need::Permission { permission } = &mut i.need {
                permission.detail = "cargo test".into();
            }
        }
        let failed = s.tasks.iter().find(|t| t.title.starts_with("Sync the changelog")).cloned().unwrap();
        s.briefing = Some(briefing_of(s, &failed));
    });
    settle(&mut rt);

    let item_of = |rt: &rune::Runtime<App>, id: &TaskId| rt.state.needs.iter().find(|i| &i.task == id).cloned();
    let fixtures = [(fail.clone(), None), (stall.clone(), item_of(&rt, &stall)), (perm.clone(), item_of(&rt, &perm))];
    assert!(fixtures[1].1.is_some() && fixtures[2].1.is_some());
    let expected: Vec<String> = fixtures.iter().map(|(id, item)| describe(&task_of(&rt, id), item.as_ref(), None).line()).collect();
    assert_eq!(expected[0], "Failed \u{b7} Claude Code is not signed in.");
    assert_eq!(expected[1], "Waiting for you \u{b7} Stopped unexpectedly");
    assert_eq!(expected[2], "Waiting for you \u{b7} Run cargo test");

    // 1. The sidebar's row: its state word on its second line, and the word and its reason in what it says for assistive technology.
    let on_screen = texts(&rt);
    for word in ["Failed", "Waiting for you"] {
        assert!(on_screen.iter().any(|t| t == word), "the sidebar's second line says {word:?}: {on_screen:?}");
    }
    let rows = names(&rt);
    let _ = rows;
    let all = nodes(&rt.accessibility_json());
    for ((id, _), line) in fixtures.iter().zip(&expected) {
        let title = task_of(&rt, id).title;
        let row = all.iter().find(|(_, n)| str_of(n, "role") == "list-box-option" && str_of(n, "name").starts_with(&title[..12])).map(|(_, n)| str_of(n, "description").to_owned()).unwrap_or_else(|| panic!("no row for {title}"));
        assert!(row.contains(line.as_str()), "the row's description says {line:?}: {row}");
    }

    // 2. The band.
    for ((id, _), line) in fixtures.iter().zip(&expected) {
        let id = id.clone();
        rt.update(move |s, _| s.open_task_id(&id));
        settle(&mut rt);
        let band = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("band-state")).unwrap_or_else(|| panic!("no state in the band for {line}"));
        assert_eq!(band.text.as_deref(), Some(line.as_str()), "the band");
    }

    // 3. The Needs you card: its lead is the leader, and the row's reason is the short form of the same item.
    rt.update(|s, _| s.open_needs());
    settle(&mut rt);
    let on_screen = texts(&rt);
    for (_, item) in fixtures.iter().filter(|(_, i)| i.is_some()) {
        let item = item.as_ref().unwrap();
        let lead = need_leader(item);
        assert!(on_screen.contains(&lead), "the card leads with {lead:?} in {on_screen:?}");
        assert!(expected.iter().any(|l| l.ends_with(&need_reason(item))), "the row's reason is {:?}", need_reason(item));
    }

    // 4. The Briefing: the failed thread's row says the same word and cause; the waiting cards lead the same.
    rt.update(|s, _| s.open_briefing());
    settle(&mut rt);
    let n = names(&rt);
    assert!(n.iter().any(|x| x.starts_with(&expected[0])), "the Catch up's row says {:?}: {n:?}", expected[0]);
    let on_screen = texts(&rt);
    for (_, item) in fixtures.iter().filter(|(_, i)| i.is_some()) {
        assert!(on_screen.contains(&need_leader(item.as_ref().unwrap())), "{on_screen:?}");
    }

    // 5. The notification: the same leader after "Needs you:". A failed thread with nothing waiting posts none.
    let rec = Recorder::default();
    let mut notifier = Notifier::new(Box::new(rec.clone()));
    let away = Here { front: false, task: None, needs_view: false, briefing_view: false };
    notifier.needs(&[], &away);
    let items: Vec<NeedsItem> = fixtures.iter().filter_map(|(_, i)| i.clone()).collect();
    notifier.needs(&items, &away);
    let bodies: Vec<String> = rec.take().into_iter().filter_map(|s| if let Sent::Post(n) = s { Some(n.body) } else { None }).collect();
    assert_eq!(bodies.len(), 2, "{bodies:?}");
    for item in &items {
        let want = format!("Inbox: {}", need_leader(item));
        assert!(bodies.iter().any(|b| b.starts_with(&want)), "{want:?} in {bodies:?}");
        let _ = neko_app::notify::note_for(item, &Whose::Thread);
    }
}

#[test]
fn the_older_words_are_gone_from_every_surface() {
    for name in ["sparse-status", "briefing", "task-failed", "task-stopped", "task-interrupted"] {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        let all = format!("{:?} {:?}", texts(&rt), names(&rt));
        for old in ["the last run did not finish", "could not go on", "Could not finish", "It did not finish"] {
            assert!(!all.to_lowercase().contains(&old.to_lowercase()), "{old:?} on {name}");
        }
    }
}
