//! The card above the composer against a real daemon and the fake CLI (docs/knowledge/needs-you.md, "The card above the composer"):
//! three asks at once (`[fake:askmany]`: two `AskUserQuestion` calls and a request to run `cargo test`), answered with keys only, the
//! two questions kept and sent together by one ⌘↩, and the agent's last words proving what each answer was.

mod support;
use rune::{Key, Mods, Runtime};
use support::*;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_app::pager::Wait;
use neko_app::state::{App, Daemon};
use neko_protocol::{PartBody, TaskId, TaskStatus};

struct Folder {
    dir: PathBuf,
    pids: Vec<i32>,
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

impl Drop for Folder {
    fn drop(&mut self) {
        for &pid in &self.pids {
            if alive(pid) {
                // SAFETY: a daemon this test started, by the PID it wrote.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn until(rt: &mut Runtime<App>, what: &str, ok: impl Fn(&Runtime<App>) -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !ok(rt) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
        rt.frame(0.0);
    }
    rt.frame(0.0);
}

fn settled(rt: &mut Runtime<App>) {
    for _ in 0..8 {
        rt.frame(0.3);
    }
}

fn key(rt: &mut Runtime<App>, k: Key, mods: Mods) {
    press(rt, k, mods);
    settled(rt);
}

fn digit(rt: &mut Runtime<App>, n: char) {
    key(rt, Key::Text(n.to_string()), Mods::default());
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

/// The page of the open thread's card that holds `want`.
fn go_to(rt: &mut Runtime<App>, want: impl Fn(&Wait) -> bool) {
    let at = rt.state.waits().iter().position(want).expect("that ask waits");
    rt.update(move |s, _| s.wait_go(at));
    settled(rt);
}

#[test]
fn three_asks_at_once_are_answered_with_keys_only_and_the_questions_go_back_together() {
    let bin = PathBuf::from(std::env::var("NEKO_DAEMON_BIN").expect("set NEKO_DAEMON_BIN to a built neko-daemon (scripts/check.sh does)"));
    let fake = bin.with_file_name("neko-fake-claude");
    assert!(fake.is_file(), "build the fake CLI first ({} is missing)", fake.display());
    // SAFETY: set before any thread of this test reads the environment; this is the one test in this binary.
    unsafe { std::env::set_var("NEKO_CLAUDE_BIN", &fake) };
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let mut folder = Folder { dir: std::env::temp_dir().join(format!("neko-pager-e2e-{}-{nanos}", std::process::id())), pids: Vec::new() };
    let dir: &Path = &folder.dir.clone();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    // SAFETY: as above.
    unsafe { std::env::set_var("HOME", &home) };

    let mut rt = runtime((1200.0, 800.0), false, |_| {});
    let conn = neko_app::link::Conn::start(dir.to_path_buf(), Some(bin), || {});
    rt.update(move |s, _| {
        s.daemon = Daemon::Starting;
        s.conn = Some(conn);
    });
    until(&mut rt, "the app to connect", |rt| rt.state.daemon == Daemon::Connected && rt.state.needs_loaded);
    folder.pids.extend(neko_protocol::client::find(dir).ok().map(|(i, _)| i.pid as i32));

    let words = "Do three things [fake:askmany]";
    rt.update(move |s, _| {
        s.go_new_thread();
        s.draft = rune::TextEdit::new(words);
        s.submit();
    });
    until(&mut rt, "the thread to be made", |rt| rt.state.creating.is_none() && rt.state.tasks.iter().any(|t| t.words == words));
    let task: TaskId = rt.state.tasks.iter().find(|t| t.words == words).unwrap().id.clone();
    until(&mut rt, "the three asks", |rt| rt.state.open.as_ref() == Some(&task) && rt.state.waits().len() == 3);
    settled(&mut rt);

    // One card, a pager over three pages, two of them questions that go back together.
    assert_eq!(rt.state.together_count(), 2);
    let region = nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "key") == "waiting").expect("the card");
    assert_eq!(str_of(&region, "name"), "Waiting for you, 1 of 3");

    // The request, by key: ⌘↩ allows once. The card moves on to a question by itself.
    go_to(&mut rt, |w| matches!(w, Wait::Request(_)));
    key(&mut rt, Key::Enter, cmd());
    until(&mut rt, "the request to be answered", |rt| rt.state.waits().iter().all(|w| !matches!(w, Wait::Request(_))));
    settled(&mut rt);
    assert_eq!(rt.state.waits().len(), 2);

    // The first question (two of them, the second a multi-select): digits pick, nothing is sent yet.
    go_to(&mut rt, |w| matches!(w, Wait::Ask(p) if matches!(&p.person, Some(neko_protocol::PersonAsk::Questions { questions }) if questions.len() == 2)));
    digit(&mut rt, '2');
    digit(&mut rt, '1');
    digit(&mut rt, '3');
    assert_eq!(rt.state.waits().len(), 2, "nothing is sent by picking");
    // The second question asks one thing; picking Postgres completes it.
    go_to(&mut rt, |w| matches!(w, Wait::Ask(p) if matches!(&p.person, Some(neko_protocol::PersonAsk::Questions { questions }) if questions.len() == 1)));
    digit(&mut rt, '2');
    assert!(rt.state.together_ready());
    assert_eq!(rt.state.waits().len(), 2, "still nothing sent");
    // One ⌘↩ sends both.
    key(&mut rt, Key::Enter, cmd());
    until(&mut rt, "the agent to go on", |rt| rt.state.tasks.iter().any(|t| t.id == task && t.status == TaskStatus::Done));
    until(&mut rt, "its words", |rt| rt.state.books.get(&task).is_some_and(|b| b.parts.iter().any(|p| matches!(&p.body, PartBody::Agent { text, .. } if text.starts_with("Got ")))));
    let said: String = rt.state.books.get(&task).unwrap().parts.iter().find_map(|p| match &p.body {
        PartBody::Agent { text, .. } if text.starts_with("Got ") => Some(text.clone()),
        _ => None,
    }).unwrap();
    assert_eq!(said, "Got release + Unit tests, The label audit and Postgres; the tests were allowed.");
    // The thread keeps a line for each answer.
    let book = rt.state.books.get(&task).unwrap();
    assert_eq!(book.permissions.values().filter(|p| p.state != neko_protocol::PermissionState::Pending).count(), 3);

    // A plan: ⌘↩ approves it, from the card, with no click.
    let words = "Plan the rename [fake:plan]";
    rt.update(move |s, _| {
        s.go_new_thread();
        s.draft = rune::TextEdit::new(words);
        s.submit();
    });
    until(&mut rt, "the plan's thread", |rt| rt.state.creating.is_none() && rt.state.tasks.iter().any(|t| t.words == words));
    let plan: TaskId = rt.state.tasks.iter().find(|t| t.words == words).unwrap().id.clone();
    until(&mut rt, "the plan card", |rt| rt.state.open.as_ref() == Some(&plan) && matches!(rt.state.waits().as_slice(), [Wait::Ask(_)]));
    settled(&mut rt);
    key(&mut rt, Key::Enter, cmd());
    until(&mut rt, "the plan to be approved", |rt| rt.state.tasks.iter().any(|t| t.id == plan && t.status == TaskStatus::Done));

    rt.update(|s, _| s.conn = None);
    for &pid in &folder.pids {
        // SAFETY: the daemon this test started, by its PID.
        unsafe { libc::kill(pid, libc::SIGTERM) };
        let end = Instant::now() + Duration::from_secs(10);
        while alive(pid) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!alive(pid), "the daemon stopped cleanly");
    }
}
