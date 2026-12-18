//! Questions go up (docs/knowledge/subagents.md, "Questions go up"; app-shell.md, "Kittens in the app"), on scenes: a kitten's card while
//! it asks the agent (quiet, never amber), the wake note and the note that the agent answered, the question a thread waits on with the
//! person, Needs you led by "Kitten 1 has a question" (and, under it, whose it is), the question cards (a button for each answer the
//! agent offered, Claude Code's own questions and plan) with a real daemon, and a kitten's tab with its question and the agent's answer.

mod support;
use rune::Runtime;
use support::*;

use neko_app::state::App;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| e.opacity > 0.0).filter_map(|e| e.text).collect()
}

fn node(rt: &Runtime<App>, key: &str) -> serde_json::Value {
    nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "key") == key).unwrap_or_else(|| panic!("{key} is not in the tree"))
}

const Q: &str = "Which database should the migration target: SQLite or Postgres? The project has drivers for both.";

#[test]
fn a_kittens_card_says_it_asks_the_agent() {
    let rt = runtime((1200.0, 800.0), false, scene("question-card"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == &format!("Asks Claude: {Q}")), "{t:?}");
    assert!(str_of(&node(&rt, "subagent-card-1"), "name").contains(&format!("Has a question. Asks Claude: {Q}")), "{}", str_of(&node(&rt, "subagent-card-1"), "name"));
    // Nothing waits for the person: the thread's row is not amber for it.
    assert!(!t.iter().any(|x| x.starts_with("Waiting for you \u{b7} Which database")), "{t:?}");
}

#[test]
fn the_conversation_says_the_kitten_asked_and_the_agent_answered() {
    let rt = runtime((1200.0, 800.0), false, scene("question-answered-open"));
    let t = texts(&rt);
    for want in ["Kitten 1 has a question", "Claude answered Kitten 1", "The question", "The answer", Q] {
        assert!(t.iter().any(|x| x == want), "{want} in {t:?}");
    }
    // The step reads as a person would say it, never as a tool name.
    assert!(!t.iter().any(|x| x.contains("message_subagent")), "{t:?}");
}

#[test]
fn a_thread_that_asked_the_person_ends_on_the_question_and_says_whose_it_is() {
    let rt = runtime((1200.0, 800.0), false, scene("question-to-person"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == "Kitten 1 has a question"), "{t:?}");
    assert!(t.iter().any(|x| x == "Kitten 1 asked, through Claude"), "whose it is, in a second line: {t:?}");
    assert!(has_key(&rt, "question-block"));
    assert!(t.iter().any(|x| x.starts_with("Asks you (via Claude): ")), "the card says the person has it: {t:?}");
    // The sidebar's row: "Needs you" on its second line, and whose it is in what it says ("Needs you · … · Kitten 1").
    assert!(t.iter().any(|x| x == "Inbox"), "the row's word: {t:?}");
    let said: Vec<String> = nodes(&rt.accessibility_json()).into_iter().filter(|(_, n)| str_of(n, "role") == "list-box-option").map(|(_, n)| str_of(&n, "description").to_owned()).collect();
    assert!(said.iter().any(|d| d.contains("Waiting for you \u{b7} ") && d.contains(" \u{b7} Kitten 1")), "the row says whose: {said:?}");
}

#[test]
fn needs_you_leads_a_passed_up_question_with_the_kitten_and_whom_it_came_through() {
    let rt = runtime((1200.0, 800.0), false, scene("question-needs"));
    let t = texts(&rt);
    for want in ["Kitten 1 has a question", "Kitten 1 asked, through Claude", "Kitten 1.2 has a question", "Kitten 1.2 asked, through Kitten 1 and Claude", "Claude did not answer it, so Neko passed it to you.", "Kitten 2 wants to run psql -c 'select count(*) from sessions'"] {
        assert!(t.iter().any(|x| x == want), "{want} in {t:?}");
    }
}

#[test]
fn a_kittens_tab_shows_its_question_and_then_the_agents_answer_as_the_agents() {
    let rt = runtime((1200.0, 800.0), false, scene("question-kitten-tab"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == "Kitten 1 asks Claude") && t.iter().any(|x| x == "Claude passed it to you in Inbox."), "{t:?}");
    assert!(!has_key(&rt, "pane-kitten-report"), "a kitten waiting on its answer has no report yet");
    let rt = runtime((1200.0, 800.0), false, scene("question-kitten-answered"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == "From Claude"), "the answer is Claude's, not the person's: {t:?}");
}

// ---- the question cards ----

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_app::state::{Daemon, need_key};
use neko_protocol::{Need, PersonAsk, TaskId, TaskStatus};
use rune::{Key, Mods};

const NOTES_Q: &str = "The notes cover the sidebar and the composer. Should I also mention the new keyboard shortcuts?";

fn name_of(rt: &Runtime<App>, key: &str) -> String {
    str_of(&node(rt, key), "name").to_owned()
}

#[test]
fn a_question_with_answers_has_a_button_for_each_and_other_and_says_the_question_once() {
    let mut rt = runtime((1200.0, 800.0), false, scene("needs-you-question-options"));
    let key = need_key("question:run_notes");
    for (i, words) in ["Yes, add them", "Keep them for 0.3", "Mention only the top two"].iter().enumerate() {
        assert_eq!(name_of(&rt, &format!("{key}-option-{i}")), *words);
    }
    assert_eq!(name_of(&rt, &format!("{key}-other")), "Other…");
    assert_eq!(texts(&rt).iter().filter(|x| x.as_str() == NOTES_Q).count(), 1, "the question is on screen once");
    assert!(!has_key(&rt, &format!("{key}-reply")), "the box waits behind Other…");
    // Other… shows the reply box; a question with no answers offered has just the box.
    click(&mut rt, &format!("{key}-other"));
    assert!(has_key(&rt, &format!("{key}-reply")) && has_key(&rt, &format!("{key}-send")));
    assert!(has_key(&rt, &format!("{}-reply", need_key("question:run_retry"))), "no answers offered: only the box");
    assert!(!has_key(&rt, &format!("{}-other", need_key("question:run_retry"))));
}

#[test]
fn a_plan_has_approve_and_keep_planning_with_a_note_and_never_always() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-plan-card"));
    let key = need_key("perm:perm_run_1_ExitPlanMode");
    assert_eq!(name_of(&rt, &format!("{key}-approve")), "Approve and build");
    assert_eq!(name_of(&rt, &format!("{key}-keep")), "Keep planning…");
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-always"))), "a plan is never approved always");
    assert!(texts(&rt).iter().any(|x| x == "Plan ready"), "the drawer's head says what it is");
    assert!(!has_key(&rt, &format!("{key}-note-reply")));
    click(&mut rt, &format!("{key}-keep"));
    assert!(has_key(&rt, &format!("{key}-note-reply")) && has_key(&rt, &format!("{key}-note-send")), "the note box and its Send");
}

#[test]
fn claude_codes_questions_have_a_pick_for_each_answer_other_and_send() {
    let rt = runtime((1200.0, 800.0), false, scene("task-askq-card"));
    let key = need_key("perm:perm_run_1_AskUserQuestion");
    for q in 0..2 {
        assert_eq!(name_of(&rt, &format!("{key}-q{q}-other")), "Other…");
    }
    assert_eq!(name_of(&rt, &format!("{key}-q0-option-2")), "A new branch");
    let t = texts(&rt);
    for want in ["Branch", "Which branch should the rename go on?", "Which checks should run before it is done?", "Finds the old label anywhere in the app.", "Claude asks"] {
        assert!(t.iter().any(|x| x == want), "{want} in {t:?}");
    }
    assert!(has_key(&rt, &format!("{key}-send")) && has_key(&rt, &format!("{key}-q1-other-reply")), "several questions need Send; Other… shows its box");
}

#[test]
fn stopped_drafts_and_account_cards_say_what_waits_and_what_to_press() {
    let rt = runtime((1200.0, 800.0), false, scene("needs-you-stopped"));
    let t = texts(&rt);
    assert_eq!(t.iter().filter(|x| x.as_str() == "Stopped unexpectedly").count(), 2, "{t:?}");
    for item in rt.state.needs.iter() {
        assert_eq!(name_of(&rt, &format!("{}-retry", need_key(&item.id))), "Retry");
        assert_eq!(name_of(&rt, &format!("{}-open", need_key(&item.id))), "Open thread");
    }
    let rt = runtime((1200.0, 800.0), false, scene("needs-you-drafts"));
    let key = need_key(&rt.state.needs[0].id);
    assert!(texts(&rt).iter().any(|x| x == "2 kittens ready to start"));
    assert_eq!(name_of(&rt, &format!("{key}-start")), "Start");
    assert!(neko_app::needs_view::default_of(&rt.state.needs[0]) == neko_app::needs_view::Default::Open, "Return opens the thread; Start is its own button");
    let rt = runtime((1200.0, 800.0), false, scene("needs-you-account"));
    let t = texts(&rt);
    for want in ["Claude Code is not signed in", "Claude Code reached its usage limit", "Resets at 17:00", "claude auth login", "Neko"] {
        assert!(t.iter().any(|x| x == want), "{want} in {t:?}");
    }
    let key = need_key("account:signed_out");
    assert_eq!(name_of(&rt, &format!("{key}-terminal")), "Open Terminal");
    assert!(has_key(&rt, &format!("{key}-command-copy")) && !has_key(&rt, &format!("{key}-open")), "Neko's own: Copy and Open Terminal, no thread to open");
}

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

fn start_thread(rt: &mut Runtime<App>, words: &'static str) -> TaskId {
    rt.update(move |s, _| {
        s.go_new_thread();
        s.draft = rune::TextEdit::new(words);
        s.submit();
    });
    until(rt, "the thread to be made", |rt| rt.state.creating.is_none() && rt.state.tasks.iter().any(|t| t.words == words));
    rt.state.tasks.iter().find(|t| t.words == words).unwrap().id.clone()
}

fn open_list(rt: &mut Runtime<App>) {
    press(rt, Key::Command('2'), Mods { cmd: true, ..Mods::default() });
}

#[test]
fn the_cards_answer_the_agent_against_a_real_daemon() {
    let bin = PathBuf::from(std::env::var("NEKO_DAEMON_BIN").expect("set NEKO_DAEMON_BIN to a built neko-daemon (scripts/check.sh does)"));
    let fake = bin.with_file_name("neko-fake-claude");
    assert!(fake.is_file(), "build the fake CLI first ({} is missing)", fake.display());
    // SAFETY: set before any thread of this test reads the environment; this is the one test in this binary that starts a daemon.
    unsafe { std::env::set_var("NEKO_CLAUDE_BIN", &fake) };
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let mut folder = Folder { dir: std::env::temp_dir().join(format!("neko-cards-e2e-{}-{nanos}", std::process::id())), pids: Vec::new() };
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

    // A question with three answers: a button each, and pressing one answers with exactly its words.
    let q = start_thread(&mut rt, "Merge? [fake:mcp]\nmcp neko ask_person {\"question\":\"Shall I merge the branch?\",\"options\":[\"Merge now\",\"Wait for review\",\"Close it\"]}");
    until(&mut rt, "the question", |rt| rt.state.needs.iter().any(|i| i.task == q && matches!(&i.need, Need::Question { options, .. } if options.len() == 3)));
    open_list(&mut rt);
    let item = rt.state.needs.iter().find(|i| i.task == q).unwrap().clone();
    let key = need_key(&item.id);
    assert_eq!(texts(&rt).iter().filter(|x| x.as_str() == "Shall I merge the branch?").count(), 1, "the question is on screen once");
    for i in 0..3 {
        assert!(has_key(&rt, &format!("{key}-option-{i}")));
    }
    click(&mut rt, &format!("{key}-option-1"));
    assert!(rt.state.visible_needs().iter().all(|i| i.task != q), "answered: gone at once");
    until(&mut rt, "the list to drop it", |rt| rt.state.needs.iter().all(|i| i.task != q));

    // Claude Code's own question: one question, one answer to pick: a click answers.
    let a = start_thread(&mut rt, "Pick a branch [fake:askq]");
    until(&mut rt, "the question card", |rt| rt.state.needs.iter().any(|i| i.task == a && matches!(&i.need, Need::Permission { permission } if matches!(permission.person, Some(PersonAsk::Questions { .. })))));
    open_list(&mut rt);
    let item = rt.state.needs.iter().find(|i| i.task == a).unwrap().clone();
    assert_eq!(neko_protocol::status::need_leader(&item), "Has a question");
    click(&mut rt, &format!("{}-q0-option-1", need_key(&item.id)));
    until(&mut rt, "the run to go on", |rt| rt.state.tasks.iter().any(|t| t.id == a && t.status == TaskStatus::Done));

    // A plan: Approve goes on.
    let p = start_thread(&mut rt, "Plan the rename [fake:plan]");
    until(&mut rt, "the plan card", |rt| rt.state.needs.iter().any(|i| i.task == p && matches!(&i.need, Need::Permission { permission } if matches!(permission.person, Some(PersonAsk::Plan { .. })))));
    open_list(&mut rt);
    let item = rt.state.needs.iter().find(|i| i.task == p).unwrap().clone();
    click(&mut rt, &format!("{}-approve", need_key(&item.id)));
    until(&mut rt, "the plan to be approved", |rt| rt.state.tasks.iter().any(|t| t.id == p && t.status == TaskStatus::Done));

    // A plan sent back: Keep planning, with the person's words.
    let k = start_thread(&mut rt, "Plan it again [fake:plan]");
    until(&mut rt, "the second plan card", |rt| rt.state.needs.iter().any(|i| i.task == k));
    open_list(&mut rt);
    let item = rt.state.needs.iter().find(|i| i.task == k).unwrap().clone();
    let key = need_key(&item.id);
    click(&mut rt, &format!("{key}-keep"));
    // Keep planning… gives its note box the keyboard.
    assert_eq!(rt.presented_focus_key(), Some(format!("{key}-note-reply-input").as_str()));
    press(&mut rt, Key::Text("Keep the old name in the docs.".into()), Mods::default());
    press(&mut rt, Key::Enter, Mods::default());
    until(&mut rt, "the plan to be sent back", |rt| rt.state.needs.iter().all(|i| i.task != k));
    let tk = k.clone();
    rt.update(move |s, _| s.open_task_id(&tk));
    until(&mut rt, "the agent to read the note", |rt| rt.state.books.get(&k).is_some_and(|b| b.parts.iter().any(|p| matches!(&p.body, neko_protocol::PartBody::Agent { text, .. } if text.contains("Keep the old name in the docs.")))));

    // The first question's thread got exactly the picked words, once.
    let tq = q.clone();
    rt.update(move |s, _| s.open_task_id(&tq));
    until(&mut rt, "its transcript", |rt| rt.state.books.get(&q).is_some_and(|b| b.loaded));
    let first = rt.state.tasks.iter().find(|t| t.id == q).unwrap().words.clone();
    let said: Vec<String> = rt.state.books.get(&q).unwrap().parts.iter().filter_map(|p| match &p.body {
        neko_protocol::PartBody::Person { text } if text != &first => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(said, ["Wait for review"], "pressing a button sends exactly that answer, once");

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
