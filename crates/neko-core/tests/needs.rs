//! "Needs you", derived from the store: each kind of item, each way it ends, the order, and a restart.

#[path = "../../../tests/support/scratch.rs"]
mod scratch;

use neko_core::conductor::{RunBook, Who};
use neko_core::needs::{self, derive};
use neko_core::runtime::{Action, AgentEvent, Failure, Outcome};
use neko_core::{Core, FixedClock, Place, SequentialIds};
use neko_protocol::{Decision, FailureKind, Need, NeedsItem, PermissionMode, Pricing, TaskId, TaskStatus};

struct Gone(std::path::PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        scratch::remove(&self.0);
    }
}

fn dir() -> Gone {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("neko-needs-test-{}-{n}", std::process::id()));
    std::fs::create_dir_all(d.join("w")).unwrap();
    Gone(d)
}

fn open(d: &Gone) -> Core {
    { let path = d.0.join("neko.sqlite3"); neko_core::Store::open(&path).unwrap().seed_starter_cats(1_764_000_000_000).unwrap(); Core::open(&path, Box::new(FixedClock::new(1_764_000_000_000, 1000)), Box::new(SequentialIds::default())).unwrap() }
}

fn who() -> Who {
    Who { id: "claude".into(), name: "Claude Code".into(), sign_in: "claude auth login".into(), install: "curl -fsSL https://claude.ai/install.sh | bash".into(), pricing: Pricing::ApiEquivalent }
}

fn begin(core: &mut Core, d: &Gone, task: &TaskId) -> RunBook {
    let place = Place { workdir: d.0.join("w").to_string_lossy().into_owned(), branch: None, base_commit: None, repo: None, plain: false };
    RunBook::begin(core, task, who(), place, PermissionMode::Follow, None, None, None).unwrap().0
}

fn say(core: &mut Core, b: &mut RunBook, words: &str) {
    let now = core.now();
    b.on(core, AgentEvent::TextDelta(words.into()), now).unwrap();
    let now = core.now();
    b.on(core, AgentEvent::TextDone, now).unwrap();
}

fn finish(core: &mut Core, b: &mut RunBook, o: Outcome) {
    let now = core.now();
    b.finish(core, o, None, now, false).unwrap();
}

fn ask(core: &mut Core, b: &mut RunBook, id: &str) {
    let now = core.now();
    b.on(core, AgentEvent::PermissionAsked { id: id.into(), tool: "Bash".into(), action: Action::Command { command: "cargo test".into() }, tool_use: None }, now).unwrap();
}

fn status(core: &Core, t: &TaskId) -> TaskStatus {
    core.store.get_task(t).unwrap().unwrap().status
}

#[test]
fn a_pending_request_needs_the_person_until_it_is_answered_or_its_run_ends() {
    let d = dir();
    let mut core = open(&d);
    let (task, _) = core.create_task("Run the tests").unwrap();
    let mut b = begin(&mut core, &d, &task.id);
    assert!(derive(&core.store).unwrap().is_empty(), "working is not needing the person");
    ask(&mut core, &mut b, "cli-1");
    let items = derive(&core.store).unwrap();
    assert_eq!(items.len(), 1);
    let Need::Permission { permission } = &items[0].need else { panic!("{items:?}") };
    assert_eq!((items[0].id.as_str(), items[0].title.as_str(), items[0].since_ms), (format!("perm:{}", permission.id.0).as_str(), "Run the tests", permission.asked_ms));
    let now = core.now();
    b.answer(&mut core, &permission.id, Decision::AllowOnce, now).unwrap();
    assert!(derive(&core.store).unwrap().is_empty(), "answered: gone at once");
    // A second request, and the run ends before anyone answers: it expires, and the task needs nothing.
    ask(&mut core, &mut b, "cli-2");
    assert_eq!(derive(&core.store).unwrap().len(), 1);
    say(&mut core, &mut b, "The tests pass.");
    finish(&mut core, &mut b, Outcome::Done);
    assert_eq!(status(&core, &task.id), TaskStatus::Done);
    assert!(derive(&core.store).unwrap().is_empty(), "an expired request and a done task need nothing");
}

#[test]
fn a_question_waits_until_a_follow_up_starts_a_new_run() {
    let d = dir();
    let mut core = open(&d);
    let (task, _) = core.create_task("Rename the button").unwrap();
    let mut b = begin(&mut core, &d, &task.id);
    say(&mut core, &mut b, "I found four places.\n\nShould I rename **all four**, or keep `Settings`?");
    finish(&mut core, &mut b, Outcome::Done);
    let items = derive(&core.store).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].need, Need::Question { run: b.run.id.clone(), question: "Should I rename all four, or keep Settings?".into(), kitten: None, via: vec![], unanswered: false, options: vec![] });
    assert_eq!(items[0].since_ms, b.run.ended_ms.unwrap(), "it has waited since the run ended");
    // The answer is a follow-up: a new run, working, then done.
    let mut next = begin(&mut core, &d, &task.id);
    assert!(derive(&core.store).unwrap().is_empty(), "answered: gone at once");
    say(&mut core, &mut next, "Renamed all four.");
    finish(&mut core, &mut next, Outcome::Done);
    assert!(derive(&core.store).unwrap().is_empty(), "a task that is done needs nothing");
}

#[test]
fn only_a_failure_the_person_can_act_on_needs_them() {
    let d = dir();
    let mut core = open(&d);
    let mut fail = |words: &str, f: Failure| {
        let (task, _) = core.create_task(words).unwrap();
        let mut b = begin(&mut core, &d, &task.id);
        finish(&mut core, &mut b, Outcome::Failed(f));
        task.id
    };
    let signin = fail("Sign in", Failure::NotSignedIn);
    let limit = fail("Limit", Failure::UsageLimit { resets: Some("at 17:00".into()) });
    let gone = fail("Gone", Failure::FolderGone);
    let missing = fail("Missing", Failure::NotInstalled);
    for f in [Failure::Crashed { code: Some(3), words: "fatal".into() }, Failure::Reported("no".into()), Failure::TimedOut, Failure::Stalled, Failure::HookMissing, Failure::Unchecked { step: None }] {
        fail("Other", f);
    }
    let (stopped, _) = core.create_task("Stopped").unwrap();
    let mut b = begin(&mut core, &d, &stopped.id);
    finish(&mut core, &mut b, Outcome::Stopped);
    let items = derive(&core.store).unwrap();
    // Signing in, installing and the usage limit are the account's: one item each for Neko, with no thread (version 28).
    let account: Vec<(&str, FailureKind, Option<String>)> = items
        .iter()
        .filter_map(|i| match &i.need {
            Need::Account { failure, command, .. } => Some((i.id.as_str(), *failure, command.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        account,
        vec![
            ("account:signed_out", FailureKind::NotSignedIn, Some("claude auth login".into())),
            ("account:usage_limit", FailureKind::UsageLimit, None),
            ("account:not_installed", FailureKind::NotInstalled, Some("curl -fsSL https://claude.ai/install.sh | bash".into())),
        ]
    );
    assert!(items.iter().all(|i| ![&signin, &limit, &missing].contains(&&i.task)), "not each thread's: {items:?}");
    let Some(Need::Account { text, next, resets, .. }) = items.iter().find(|i| i.id == "account:usage_limit").map(|i| &i.need) else { unreachable!() };
    assert_eq!((text.as_str(), next.as_deref(), resets.as_deref()), ("Claude Code has reached its usage limit.", Some("It resets at 17:00. Send a follow-up then to carry on."), Some("at 17:00")));
    // Each thread's own: its folder gone, and every run that stopped unexpectedly (a crash, a reported failure, a stall, the time
    // limit), to retry. A missing hook, an unchecked step and a stop need nothing.
    let threads: Vec<FailureKind> = items
        .iter()
        .filter_map(|i| match &i.need {
            Need::Failure { failure, .. } => Some(*failure),
            Need::Account { .. } => None,
            n => panic!("only failures here: {n:?}"),
        })
        .collect();
    let mut sorted = threads.clone();
    sorted.sort_by_key(|k| format!("{k:?}"));
    assert_eq!(sorted, [FailureKind::Crashed, FailureKind::Crashed, FailureKind::FolderMissing, FailureKind::Stalled, FailureKind::TimedOut]);
    assert!(items.iter().any(|i| i.task == gone));
    // A follow-up that starts a run ends it; one that fails again for a crash is a thread's own, to retry.
    let mut b = begin(&mut core, &d, &limit);
    assert!(derive(&core.store).unwrap().iter().all(|i| i.id != "account:usage_limit"), "the limit's only thread is working again");
    finish(&mut core, &mut b, Outcome::Failed(Failure::Crashed { code: None, words: String::new() }));
    let items = derive(&core.store).unwrap();
    assert!(items.iter().any(|i| i.task == limit && matches!(i.need, Need::Failure { failure: FailureKind::Crashed, .. })), "{items:?}");
}

#[test]
fn a_stalled_last_run_needs_the_person_once_and_an_older_one_under_a_newer_done_does_not() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Fix the build").unwrap();
    let mut b = begin(&mut core, &d, &t.id);
    finish(&mut core, &mut b, Outcome::Failed(Failure::Stalled));
    let items = derive(&core.store).unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    assert!(matches!(items[0].need, Need::Failure { failure: FailureKind::Stalled, .. }));
    assert_eq!(neko_protocol::status::need_leader(&items[0]), "Stopped unexpectedly");
    // Retried, and done: the stall is history.
    let mut b = begin(&mut core, &d, &t.id);
    say(&mut core, &mut b, "Fixed it.");
    finish(&mut core, &mut b, Outcome::Done);
    assert!(derive(&core.store).unwrap().is_empty());
}

#[test]
fn kittens_written_down_as_drafts_are_one_item_for_their_thread() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Split the work").unwrap();
    let draft = neko_core::subagents::NewSubagent { draft: true, ..Default::default() };
    core.create_subagent(&t.id, "One", "Do one.", draft.clone()).unwrap();
    core.create_subagent(&t.id, "Two", "Do two.", draft).unwrap();
    let items = derive(&core.store).unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!((items[0].id.clone(), items[0].task.clone(), items[0].need.clone()), (format!("drafts:{}", t.id.0), t.id.clone(), Need::Drafts { count: 2 }));
    assert_eq!(neko_protocol::status::need_leader(&items[0]), "2 kittens ready to start");
    assert!(core.store.get_task(&t.id).unwrap().unwrap().needs_you, "the thread is marked");
}

fn item(id: &str, ws: &str, since: i64) -> NeedsItem {
    NeedsItem { id: id.into(), task: TaskId(format!("task_{id}")), workspace: ws.into(), title: id.into(), cat: "cat_miso".into(), cat_name: "miso".into(), since_ms: since, need: Need::Question { run: neko_protocol::RunId("r".into()), question: "?".into(), kitten: None, via: vec![], unanswered: false, options: vec![] }, subagent: None }
}

#[test]
fn the_list_is_oldest_first_grouped_by_workspace() {
    let got = needs::order(vec![item("a", "ws_web", 30), item("b", "default", 20), item("c", "ws_web", 10), item("d", "default", 40), item("e", "ws_api", 25)]);
    let ids: Vec<&str> = got.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["c", "a", "b", "d", "e"], "the workspace waiting longest first, its items in order");
}

#[test]
fn a_suggestion_is_the_lowest_priority_after_every_request_in_every_workspace() {
    let mut low = item("s", "default", 5);
    low.need = Need::CatSuggestion { part: neko_protocol::PartId("part_s".into()), name: "yuzu".into(), purpose: "iOS work".into() };
    assert!(low.is_low() && !item("a", "default", 1).is_low());
    let got = needs::order(vec![low, item("a", "ws_web", 30), item("b", "default", 20), item("c", "ws_web", 10)]);
    let ids: Vec<&str> = got.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["c", "a", "b", "s"], "the oldest suggestion still comes last");
}

#[test]
fn a_waiting_suggestion_is_an_item_until_it_is_answered_and_marks_nothing() {
    let d = dir();
    let mut core = open(&d);
    let (task, _) = core.create_task("Make a cat for the iOS work").unwrap();
    let mut b = begin(&mut core, &d, &task.id);
    let now = core.now();
    let body = |state| neko_protocol::PartBody::CatSuggestion { name: "yuzu".into(), purpose: "iOS work".into(), project: None, project_name: None, rules: None, brief: None, state, told: false };
    let (part, _) = b.cat_suggestion(&mut core, body(neko_protocol::cats::SuggestState::Waiting), now).unwrap();
    finish(&mut core, &mut b, Outcome::Done);
    let items = derive(&core.store).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, format!("suggest:{}", part.id.0));
    assert_eq!(items[0].need, Need::CatSuggestion { part: part.id.clone(), name: "yuzu".into(), purpose: "iOS work".into() });
    assert_eq!(neko_protocol::status::need_leader(&items[0]), "Claude suggests a cat: yuzu");
    assert!(!core.store.get_task(&task.id).unwrap().unwrap().needs_you, "a suggestion does not make the thread need the person");
    // Not now, or Make cat: the card changes in place and the item goes.
    let mut closed = part.clone();
    closed.body = body(neko_protocol::cats::SuggestState::NotNow);
    core.store.update_part(&closed, now).unwrap();
    assert!(derive(&core.store).unwrap().is_empty());
}

#[test]
fn items_in_two_workspaces_are_grouped_and_survive_a_restart() {
    let d = dir();
    let folder = d.0.join("acme-api");
    std::fs::create_dir_all(&folder).unwrap();
    let mut core = open(&d);
    let ws = core.add_workspace(&folder.to_string_lossy()).unwrap().workspace.id;
    let (first, _) = core.create_task("First in General").unwrap();
    let (second, _) = core.create_task_in("Second in acme-api", Some(&ws)).unwrap();
    let (third, _) = core.create_task("Third in General").unwrap();
    let (waiting, _) = core.create_task("Waiting on a request").unwrap();
    for (t, words) in [(&first, "Which one?"), (&second, "Shall I push it?"), (&third, "Keep it?")] {
        let mut b = begin(&mut core, &d, &t.id);
        say(&mut core, &mut b, words);
        finish(&mut core, &mut b, Outcome::Done);
    }
    let mut w = begin(&mut core, &d, &waiting.id);
    ask(&mut core, &mut w, "cli-9");
    let titles = |items: &[NeedsItem]| items.iter().map(|i| i.title.clone()).collect::<Vec<_>>();
    let before = derive(&core.store).unwrap();
    assert_eq!(titles(&before), ["First in General", "Third in General", "Waiting on a request", "Second in acme-api"]);
    assert_eq!(before[3].workspace, ws);
    drop(w);
    drop(core);
    // A restart: the daemon marks the run that was waiting interrupted, and its request expires. The rest is as it was.
    let mut core = open(&d);
    let now = core.now();
    core.store.interrupt_leftovers(now).unwrap();
    let after = derive(&core.store).unwrap();
    assert_eq!(titles(&after), ["First in General", "Third in General", "Second in acme-api"]);
    assert_eq!(after, before.into_iter().filter(|i| i.task != waiting.id).collect::<Vec<_>>(), "the same items, the same order");
    assert_eq!(status(&core, &waiting.id), TaskStatus::Interrupted, "an interrupted task needs nothing: a follow-up carries on");
}
