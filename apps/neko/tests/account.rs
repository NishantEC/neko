//! The account band (docs/knowledge/needs-you.md, "The account"): while Claude Code is not signed in, one band above the composer on
//! every thread and on New thread, with Open Terminal and the line to copy. The usage limit has no band. And against a real daemon
//! whose fake CLI is signed out: a send is refused before any run, the words stay in the box, the daemon's message says why under
//! it, Needs you has exactly one account item, and nothing failed.

mod support;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_app::state::{App, Daemon};
use neko_protocol::{FailureKind, Need};
use rune::{Key, Mods, Runtime};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn text_of(rt: &Runtime<App>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text).unwrap_or_default()
}

#[test]
fn the_band_is_above_the_composer_of_every_thread_and_of_new_thread() {
    for name in ["task-account-band", "new-thread-account-band"] {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        assert!(has_key(&rt, "account-band"), "{name}");
        assert_eq!(text_of(&rt, "account-band-text"), "Claude Code is not signed in.");
        assert_eq!(text_of(&rt, "account-band-command"), "claude auth login");
        assert!(has_key(&rt, "account-band-terminal") && has_key(&rt, "account-band-copy"), "Open Terminal and Copy: {name}");
        let y = |k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).unwrap().rect[1];
        let composer = if name == "task-account-band" { "reply-input" } else { "composer-input" };
        assert!(y("account-band") < y(composer), "the band stands above the box: {name}");
    }
    // Ready, or at its usage limit: no band (the limit is the one item in Needs you).
    let rt = runtime((1200.0, 800.0), false, scene("task-open"));
    assert!(!has_key(&rt, "account-band"));
    let mut rt = runtime((1200.0, 800.0), false, scene("task-account-band"));
    rt.update(|s, _| {
        for i in &mut s.needs {
            if let Need::Account { failure, resets, .. } = &mut i.need {
                *failure = FailureKind::UsageLimit;
                *resets = Some("at 15:00".into());
            }
        }
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "account-band"), "a usage limit has no band");
}

#[test]
fn the_not_installed_card_says_it_once_and_has_room_at_every_width() {
    for width in [760.0, 1280.0] {
        let rt = runtime((width, 800.0), false, scene("new-thread-not-installed"));
        let find = |k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).unwrap_or_else(|| panic!("{k} at {width}"));
        // One title, one sentence that does not repeat the command, the command once, a Check again button.
        assert_eq!(text_of(&rt, "account-band-text"), "Claude Code is not installed on this Mac.");
        assert!(!text_of(&rt, "account-band-next").contains("curl"), "the sentence leaves the command to its own line");
        assert!(has_key(&rt, "account-band-check") && has_key(&rt, "account-band-copy"));
        assert!(!has_key(&rt, "notice"), "the refusal is not told a second time under the card at {width}");
        let card = find("account-band").rect;
        let title = find("account-band-text").rect;
        // The title is not squeezed into a narrow column beside the command: it has most of the card's width.
        assert!(title[2] > card[2] * 0.5, "title width {} of card {} at {width}", title[2], card[2]);
        assert!(title[1] + title[3] <= find("account-band-command").rect[1], "stacked, not side by side");
        assert!(find("account-band-command").rect[0] >= card[0] && find("account-band-check").rect[1] + find("account-band-check").rect[3] <= card[1] + card[3], "inside the card at {width}");
    }
}

#[test]
fn opening_terminal_is_an_effect_the_window_runs() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-account-band"));
    click(&mut rt, "account-band-terminal");
    // The headless window runs the effect and opens nothing; it was asked and taken.
    assert!(rt.state.effects.is_empty(), "the effect was taken: {:?}", rt.state.effects);
}

/// The data folder and every daemon that ran in it, stopped and removed on drop.
struct Folder {
    dir: PathBuf,
    pids: Vec<i32>,
}

impl Drop for Folder {
    fn drop(&mut self) {
        for &pid in &self.pids {
            // SAFETY: a daemon this test's app started, by the PID it wrote.
            if unsafe { libc::kill(pid, 0) } == 0 {
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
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

#[test]
fn a_send_while_signed_out_keeps_its_words_and_makes_no_failed_run() {
    let bin = PathBuf::from(std::env::var("NEKO_DAEMON_BIN").expect("set NEKO_DAEMON_BIN to a built neko-daemon (scripts/check.sh does)"));
    let fake = bin.with_file_name("neko-fake-claude");
    assert!(fake.is_file(), "build the fake CLI first: cargo build -p neko-core --bins");
    // SAFETY: set before any thread of this test reads the environment; this is the one test of this file that starts a daemon.
    unsafe {
        std::env::set_var("NEKO_CLAUDE_BIN", &fake);
        std::env::set_var("NEKO_FAKE_AUTH", "out");
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let mut folder = Folder { dir: std::env::temp_dir().join(format!("neko-account-{}-{nanos}", std::process::id())), pids: Vec::new() };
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
    until(&mut rt, "the daemon", |rt| rt.state.daemon == Daemon::Connected);
    folder.pids.extend(neko_protocol::client::find(&folder.dir).ok().map(|(i, _)| i.pid as i32));

    let words = "Tidy the Downloads folder";
    click(&mut rt, "composer-input");
    press(&mut rt, Key::Text(words.into()), Mods::default());
    press(&mut rt, Key::Enter, Mods::default());
    until(&mut rt, "the refusal", |rt| rt.state.notice.is_some());
    assert!(rt.state.notice.as_deref().is_some_and(|n| n.contains("not signed in") && n.contains("claude auth login")), "the daemon's words, inline: {:?}", rt.state.notice);
    assert_eq!(rt.state.draft.text, words, "the words stay in the box");
    assert!(rt.state.tasks.is_empty(), "no thread, so no failed run: {:?}", rt.state.tasks.iter().map(|t| &t.title).collect::<Vec<_>>());
    until(&mut rt, "the account item", |rt| rt.state.needs.iter().any(|i| matches!(i.need, Need::Account { .. })));
    let accounts = rt.state.needs.iter().filter(|i| matches!(i.need, Need::Account { .. })).count();
    assert_eq!(accounts, 1, "Needs you has exactly one account item");
    assert!(has_key(&rt, "account-band"), "and the band stays");
}
