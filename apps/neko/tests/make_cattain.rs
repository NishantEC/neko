//! A cat an agent suggested, from end to end, headless, against a real daemon on a temporary data folder with no cats and the fake CLI
//! (which calls Neko's `make_cattain` through the real MCP hop): a new Neko has one quiet "New cat…" row that opens the naming dialog;
//! the agent's call makes no cat, the thread shows the card and Needs you lists it last (no count on the Dock); Make cat makes yuzu
//! (the card becomes a quiet line, the toast says "Made yuzu" with Undo), Open takes the person to yuzu's own thread on who it is,
//! Settings ▸ Cats lists it with where it was made and no switch for agents, Undo (⌘Z) retires it; a second suggestion answered with
//! Not now from Needs you makes nothing.
//!
//! Needs the daemon binary: `NEKO_DAEMON_BIN` (scripts/check.sh builds it and sets it). The daemon started here is stopped by the
//! PID it wrote, pass or fail; the real data folder is never touched.

mod support;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use neko_app::state::{App, Daemon};
use neko_protocol::{Need, TaskStatus};
use rune::{Key, Mods, Runtime};
use support::*;

struct Folder {
    dir: PathBuf,
    pid: Option<i32>,
}

impl Drop for Folder {
    fn drop(&mut self) {
        if let Some(pid) = self.pid {
            // SAFETY: the daemon this test's app started, by the PID it wrote.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        support::scratch::remove(&self.dir);
    }
}

fn until(rt: &mut Runtime<App>, what: &str, ok: impl Fn(&Runtime<App>) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ok(rt) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
        rt.frame(0.0);
    }
    rt.frame(0.0);
}

fn has_key(rt: &Runtime<App>, f: impl Fn(&str) -> bool) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref().is_some_and(&f))
}

fn toast_titles(rt: &Runtime<App>) -> Vec<String> {
    rt.state.toasts.items().map(|(_, spec)| spec.title.clone()).collect()
}

#[test]
fn a_cat_an_agent_suggests_is_made_only_by_the_persons_press_and_not_now_makes_nothing() {
    let bin = PathBuf::from(std::env::var("NEKO_DAEMON_BIN").expect("set NEKO_DAEMON_BIN to a built neko-daemon (scripts/check.sh does)"));
    let fake = bin.with_file_name("neko-fake-claude");
    assert!(fake.is_file(), "build the fake CLI first ({} is missing)", fake.display());
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let mut folder = Folder { dir: std::env::temp_dir().join(format!("neko-make-cattain-e2e-{}-{nanos}", std::process::id())), pid: None };
    let dir = folder.dir.clone();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    // SAFETY: set before any thread of this test reads the environment; this binary runs one test. Never the real `claude`.
    unsafe {
        std::env::set_var("NEKO_CLAUDE_BIN", &fake);
        std::env::set_var("HOME", &home);
    }
    let mut rt = runtime((1300.0, 800.0), false, |_| {});
    let conn = neko_app::link::Conn::start(dir.clone(), Some(bin), || {});
    rt.update(move |s, _| {
        s.daemon = Daemon::Starting;
        s.conn = Some(conn);
    });
    until(&mut rt, "the app to connect", |rt| rt.state.daemon == Daemon::Connected && rt.state.needs_loaded);
    folder.pid = neko_protocol::client::find(&dir).ok().map(|(i, _)| i.pid as i32);

    // A new Neko has no cats: one quiet row in the sidebar, which opens the same naming dialog as Settings ▸ Cats ▸ New cat….
    assert!(rt.state.cats.is_empty(), "no starter cats");
    assert!(has_key(&rt, |k| k == "new-cat"), "the quiet row");
    click(&mut rt, "new-cat");
    assert!(rt.state.naming.as_ref().is_some_and(|(id, _)| id.is_none()), "the new-cat flow is open");
    rt.update(|s, _| s.naming = None);

    // The person asks a thread; its agent only suggests yuzu through Neko's own tool.
    rt.update(|s, _| s.go_new_thread());
    for _ in 0..4 {
        rt.frame(1.0);
    }
    click(&mut rt, "composer-input");
    press(&mut rt, Key::Text("Make a cat for the iOS work [fake:mcp] mcp neko list_cattains {} ; mcp neko make_cattain {\"purpose\":\"iOS work\"}".into()), Mods::default());
    press(&mut rt, Key::Enter, Mods::default());
    until(&mut rt, "the thread to finish", |rt| rt.state.open_task().is_some_and(|t| t.status == TaskStatus::Done));
    let thread = rt.state.open_task().unwrap().id.clone();
    until(&mut rt, "the card in the thread and the item in Needs you", |rt| has_key(rt, |k| k.starts_with("cat-suggestion-") && k.ends_with("-make")) && rt.state.needs.iter().any(|i| matches!(i.need, Need::CatSuggestion { .. })));
    assert!(rt.state.cats.is_empty(), "the agent made no cat");
    let card = rt.elements().into_iter().find(|e| e.role == "group" && e.label.as_deref().is_some_and(|l| l.starts_with("Claude suggests a cat"))).expect("the card");
    assert_eq!(card.label.as_deref(), Some("Claude suggests a cat: yuzu. iOS work"));
    assert!(has_key(&rt, |k| k.starts_with("cat-suggestion-") && k.ends_with("-not-now")), "both answers");
    assert!(toast_titles(&rt).is_empty(), "nothing was made, so no toast");
    // A suggestion waits in Needs you but is not counted: not the sidebar's pill, not the Dock's.
    assert_eq!(rt.state.badge_count(), 0);
    assert!(!has_key(&rt, |k| k == "needs-you-count"));

    // Make cat: yuzu is made as the agent asked; the card is one quiet line with Open; the toast says so, with Undo.
    let make = rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("cat-suggestion-") && k.ends_with("-make"))).unwrap().key.unwrap();
    // Pressed twice, quickly (before the answer is back): the second press does nothing, and no toast says it was answered already.
    let (x, y) = rt.find(&make).unwrap();
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    rt.frame(0.0);
    until(&mut rt, "yuzu made and the quiet line", |rt| rt.state.cats.iter().any(|c| c.name == "yuzu") && has_key(rt, |k| k.starts_with("cat-suggestion-") && k.ends_with("-open")));
    let yuzu = rt.state.cats.iter().find(|c| c.name == "yuzu").unwrap().clone();
    assert_eq!(yuzu.made_in.as_ref(), Some(&thread));
    let note = rt.elements().into_iter().find(|e| e.role == "note" && e.label.as_deref().is_some_and(|l| l.starts_with("Made yuzu"))).expect("the quiet line");
    assert_eq!(note.label.as_deref(), Some("Made yuzu \u{b7} iOS work"));
    until(&mut rt, "the toast", |rt| toast_titles(rt) == ["Made yuzu"]);
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(10));
        rt.frame(0.0);
    }
    assert_eq!(toast_titles(&rt), ["Made yuzu"], "one press made it; the second said nothing");
    until(&mut rt, "the item gone from Needs you", |rt| rt.state.needs.iter().all(|i| !matches!(i.need, Need::CatSuggestion { .. })));

    // Open: yuzu's own thread, on who it is.
    let open = rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("cat-suggestion-") && k.ends_with("-open"))).unwrap().key.unwrap();
    click(&mut rt, &open);
    until(&mut rt, "yuzu's own thread, on who it is", |rt| rt.state.open_cattain_cat().is_some_and(|c| c.name == "yuzu") && has_key(rt, |k| k == "cattain-intro") && rt.elements().iter().any(|e| e.key.as_deref() == Some("band-purpose") && e.text.as_deref() == Some("iOS work")));

    // Settings ▸ Cats lists it and says where it was made. There is no switch for agents.
    rt.update(|s, _| {
        s.settings_open = true;
        s.settings_page = neko_app::settings_view::Page::Cattains;
    });
    settle(&mut rt);
    let facts = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("settings-cat-{}-facts", yuzu.id))).expect("yuzu in Settings");
    assert!(facts.text.as_deref().is_some_and(|t| t.contains("made in \u{201c}Make a cat for the iOS work")), "{:?}", facts.text);
    assert!(!has_key(&rt, |k| k == "settings-agents-make-cattains"), "agents only suggest: no switch");
    rt.update(|s, _| s.settings_open = false);

    // Undo (⌘Z with the toast showing): retired, and the toast is gone.
    assert!(rt.state.undo_toast(), "the newest toast has Undo");
    let id = yuzu.id.clone();
    until(&mut rt, "yuzu retired", move |rt| rt.state.cat(&id).is_some_and(|c| !c.is_active()));
    assert!(toast_titles(&rt).is_empty());

    // A second suggestion, answered from Needs you with Not now: nothing is made.
    rt.update(|s, _| s.go_new_thread());
    for _ in 0..4 {
        rt.frame(1.0);
    }
    click(&mut rt, "composer-input");
    press(&mut rt, Key::Text("Make a cat for the Android work [fake:mcp] mcp neko make_cattain {\"purpose\":\"Android work\"}".into()), Mods::default());
    press(&mut rt, Key::Enter, Mods::default());
    until(&mut rt, "the second suggestion in Needs you", |rt| rt.state.needs.iter().any(|i| matches!(&i.need, Need::CatSuggestion { purpose, .. } if purpose == "Android work")));
    rt.update(|s, _| s.open_needs());
    settle(&mut rt);
    let not_now = rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("need-suggest:") && k.ends_with("-not-now"))).expect("Not now on the Needs you row").key.unwrap();
    click(&mut rt, &not_now);
    until(&mut rt, "the item gone", |rt| rt.state.needs.iter().all(|i| !matches!(i.need, Need::CatSuggestion { .. })));
    assert_eq!(rt.state.cats.len(), 1, "only yuzu (retired): Not now made nothing");

    rt.update(|s, _| s.conn = None);
    if let Some(pid) = folder.pid.take() {
        // SAFETY: as above.
        unsafe { libc::kill(pid, libc::SIGTERM) };
        let end = Instant::now() + Duration::from_secs(10);
        // SAFETY: signal 0 only asks whether it exists.
        while unsafe { libc::kill(pid, 0) } == 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
