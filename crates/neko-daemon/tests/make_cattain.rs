//! A cat an agent suggests (docs/knowledge/cats.md, "Suggested by an agent"), in the real daemon with the fake CLI as `claude` and Neko's
//! own MCP server really started by it: a new store has no cats; a thread's agent calls `make_cattain` and no cat is made, the thread
//! gets a card and Needs you an item (last); Make cat makes the cat exactly as asked, Not now closes the card; the agent is told the
//! outcome at its next run, once; a brief waits for Start. A kitten is not offered the tool, and is refused if it calls it; at 16 the
//! agent is refused with the house listed. Every wait has a deadline.

mod support;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use neko_protocol::cats::SuggestState;
use neko_protocol::client::Client;
use neko_protocol::*;
use serde_json::{Value, json};
use support::*;

const T: Duration = Duration::from_secs(60);

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(40));
    }
}

struct Rig {
    d: Daemon,
    record: PathBuf,
}

fn rig(name: &str) -> Rig {
    let dir = temp_dir(name);
    let record = dir.join("record.jsonl");
    let r = record.to_string_lossy().into_owned();
    // A new store has no cats; every test here starts from one.
    Rig { d: Daemon::start_with(dir, &[("NEKO_FAKE_RECORD", &r), ("NEKO_WAKE_BATCH_MS", "300"), ("NEKO_TEST_NO_CATS", "1")]), record }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }

    fn recorded(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.record).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    fn mcp_calls(&self, tool: &str) -> Vec<Value> {
        self.recorded().iter().filter_map(|v| v.get("mcp_call").cloned()).filter(|m| m["tool"] == tool).collect()
    }

    /// The tools Neko's server offered, by the label of the `tools` step that read them.
    fn offered(&self, label: &str) -> Vec<String> {
        self.recorded().iter().find(|v| v["label"] == label).and_then(|v| v["neko_tools"].as_str().map(|n| n.split(',').map(str::to_owned).collect())).unwrap_or_default()
    }

    /// What the runs were handed as their system text, in order.
    fn appended(&self) -> Vec<String> {
        self.recorded()
            .iter()
            .filter_map(|v| v["argv"].as_array().cloned())
            .filter_map(|a| a.iter().position(|x| x == "--append-system-prompt").and_then(|i| a.get(i + 1)).and_then(Value::as_str).map(str::to_owned))
            .collect()
    }
}

fn create(c: &mut Client, words: &str) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn task(c: &mut Client, id: &TaskId) -> Task {
    match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("task: {r:?}"),
    }
}

fn transcript(c: &mut Client, id: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn cats(c: &mut Client) -> Vec<Cat> {
    match c.request(Request::ListCats).unwrap() {
        Reply::Cats { cats } => cats,
        r => panic!("cats: {r:?}"),
    }
}

fn done(c: &mut Client, id: &TaskId) {
    until("the thread to end", || {
        let t = task(c, id);
        t.status == TaskStatus::Done && t.thread_status == ThreadStatus::Idle
    });
}

/// The words of a thread whose fake agent plays `steps` through the real MCP hop, one per line.
fn script(steps: &[String]) -> String {
    let mut w = String::from("Make a Cattain for the iOS work [fake:mcp]");
    for s in steps {
        w.push('\n');
        w.push_str(s);
    }
    w
}

fn make(args: Value) -> String {
    format!("mcp neko make_cattain {args}")
}

/// The suggestion cards of a thread: (the card's part, name, purpose, state).
fn cards(t: &Transcript) -> Vec<(PartId, String, String, neko_protocol::cats::SuggestState)> {
    t.parts.iter().filter_map(|p| if let PartBody::CatSuggestion { name, purpose, state, .. } = &p.body { Some((p.id.clone(), name.clone(), purpose.clone(), state.clone())) } else { None }).collect()
}

fn needs(c: &mut Client) -> Vec<NeedsItem> {
    match c.request(Request::ListNeeds).unwrap() {
        Reply::Needs { items } => items,
        r => panic!("needs: {r:?}"),
    }
}

fn suggestion_items(c: &mut Client) -> Vec<NeedsItem> {
    needs(c).into_iter().filter(|i| matches!(i.need, Need::CatSuggestion { .. })).collect()
}

/// What each run of the fake CLI was told first, in order (the words of its first `user` message).
fn told(r: &Rig) -> Vec<String> {
    r.recorded().iter().filter(|v| v["stdin"]["type"] == "user").filter_map(|v| v["stdin"]["message"]["content"][0]["text"].as_str().map(str::to_owned)).collect()
}

fn answer(c: &mut Client, task: &TaskId, part: &PartId, make: bool) -> Reply {
    c.request(Request::AnswerCatSuggestion { task: task.clone(), part: part.clone(), make }).unwrap()
}

fn events(c: &mut Client) -> Vec<Change> {
    let mut got = Vec::new();
    while let Some(ServerMessage::Event { change, .. }) = c.next_event(Duration::from_millis(100)).unwrap() {
        got.push(change);
    }
    got
}

#[test]
fn a_new_store_has_no_cats() {
    let r = rig("make-cattain-new-store");
    let mut c = r.client();
    assert!(cats(&mut c).is_empty(), "no miso, mochi or tofu");
}

#[test]
fn a_threads_agent_only_suggests_a_cat_nothing_is_made_and_needs_you_lists_it_last() {
    let r = rig("make-cattain-suggest");
    let mut c = r.client();
    let mut watch = r.client();
    let t = create(&mut c, &script(&["tools d0".into(), "mcp neko list_cattains {}".into(), make(json!({"purpose": "iOS work"}))]));
    done(&mut c, &t.id);
    // The agent was offered both tools, read the (empty) house, and was told it only suggested.
    let offered = r.offered("d0");
    assert!(offered.iter().any(|n| n == "make_cattain") && offered.iter().any(|n| n == "list_cattains"), "{offered:?}");
    let listed = r.mcp_calls("list_cattains");
    assert!(listed[0]["text"].as_str().unwrap().starts_with("The person has no cats yet. Only the person makes a cat"), "{}", listed[0]["text"]);
    let made = r.mcp_calls("make_cattain");
    assert_eq!((made.len(), made[0]["error"].as_bool()), (1, Some(false)), "{made:?}");
    let said = made[0]["text"].as_str().unwrap();
    assert!(said.starts_with("Suggested a cat: yuzu (iOS work).") && said.contains("Neko made nothing: the person was asked") && said.contains("Do not wait for the answer"), "{said}");
    assert!(made[0]["ms"].as_u64().unwrap() < 2000, "it answers at once");
    // No cat was made, and no screen heard one.
    assert!(cats(&mut c).is_empty());
    let heard = events(&mut watch);
    assert!(!heard.iter().any(|ch| matches!(ch, Change::CatAdded { .. })), "no cat_added");
    // The thread has the card, waiting, once; Needs you has the item.
    let tr = transcript(&mut c, &t.id);
    let card = cards(&tr);
    assert_eq!(card.len(), 1);
    assert_eq!((card[0].1.as_str(), card[0].2.as_str(), &card[0].3), ("yuzu", "iOS work", &SuggestState::Waiting));
    assert!(heard.iter().any(|ch| matches!(ch, Change::PartChanged { part } if matches!(part.body, PartBody::CatSuggestion { .. }))), "every screen heard the card");
    assert!(tr.parts.iter().any(|p| matches!(&p.body, PartBody::Tool { name, summary, .. } if name == "mcp__neko__make_cattain" && summary == "iOS work")));
    until("the suggestion in Needs you", || !suggestion_items(&mut c).is_empty());
    let items = suggestion_items(&mut c);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, format!("suggest:{}", card[0].0 .0));
    assert!(items[0].is_low() && items[0].task == t.id);
    assert!(matches!(&items[0].need, Need::CatSuggestion { name, purpose, .. } if name == "yuzu" && purpose == "iOS work"));
    // Asked again in the same thread, it says where the suggestion stands and writes no second card.
    let f = Request::FollowUp { task: t.id.clone(), words: script(&[make(json!({"purpose": "ios work"}))]), answering: None, mode: None };
    assert!(matches!(c.request(f).unwrap(), Reply::Sent { .. }));
    until("the second run to end", || r.mcp_calls("make_cattain").len() == 2);
    done(&mut c, &t.id);
    let again = r.mcp_calls("make_cattain")[1]["text"].as_str().unwrap().to_owned();
    assert!(again.contains("The person was asked already and has not answered"), "{again}");
    assert_eq!(cards(&transcript(&mut c, &t.id)).len(), 1, "one card");
    // The thread's agent is told about cats; the words say only the person makes one.
    let told = r.appended();
    assert!(told[0].contains("Only the person makes a cat. You may suggest one with mcp__neko__make_cattain, only when the person asks for one"), "{}", told[0]);
}

#[test]
fn make_cat_makes_the_cat_exactly_as_asked_and_the_agent_hears_it_once_in_its_next_run() {
    let r = rig("make-cattain-make");
    let mut c = r.client();
    let mut watch = r.client();
    let t = create(&mut c, &script(&[make(json!({"purpose": "iOS work", "rules": "Own the beta builds."}))]));
    done(&mut c, &t.id);
    let (part, ..) = cards(&transcript(&mut c, &t.id)).remove(0);
    let _ = events(&mut watch);
    assert_eq!(answer(&mut c, &t.id, &part, true), Reply::Ok);
    // The cat, with the thread that asked, the first free face and RULES.md as the agent wrote it.
    let yuzu = cats(&mut c).into_iter().find(|x| x.name == "yuzu").expect("yuzu is in the house");
    assert_eq!((yuzu.face.as_str(), yuzu.purpose.as_deref(), yuzu.made_in.as_ref(), yuzu.thread.as_ref()), ("tabby", Some("iOS work"), Some(&t.id), None));
    let Reply::CattainFile { file } = c.request(Request::GetCattainFile { cat: yuzu.id.clone(), name: "RULES.md".into() }).unwrap() else { panic!("the file") };
    assert_eq!((file.text.as_str(), file.previous), ("Own the beta builds.", false));
    // Every screen heard the cat, its file and the card's new state; Needs you let the item go.
    let heard = events(&mut watch);
    assert!(heard.iter().any(|ch| matches!(ch, Change::CatAdded { cat } if cat.id == yuzu.id && cat.made_in.as_ref() == Some(&t.id))), "cat_added with made_in");
    assert!(heard.iter().any(|ch| matches!(ch, Change::CattainFileChanged { file } if file.cat == yuzu.id && file.name == "RULES.md")));
    assert!(heard.iter().any(|ch| matches!(ch, Change::PartChanged { part: p } if p.id == part && matches!(&p.body, PartBody::CatSuggestion { state: SuggestState::Made { cat }, .. } if *cat == yuzu.id))));
    assert_eq!(cards(&transcript(&mut c, &t.id))[0].3, SuggestState::Made { cat: yuzu.id.clone() });
    until("the item to leave Needs you", || suggestion_items(&mut c).is_empty());
    // Answered once.
    assert!(matches!(answer(&mut c, &t.id, &part, false), Reply::Error { code: ErrorCode::Refused, message } if message.contains("answered already")));
    assert_eq!(cats(&mut c).len(), 1);
    // The agent hears it in its next run, before the person's words, and only once.
    let first = told(&r).len();
    let f = |w: &str| Request::FollowUp { task: t.id.clone(), words: format!("{w} [fake:plain]"), answering: None, mode: None };
    assert!(matches!(c.request(f("Thanks")).unwrap(), Reply::Sent { .. }));
    until("the follow-up to be told", || told(&r).len() > first);
    done(&mut c, &t.id);
    let words = told(&r).remove(first);
    assert!(words.starts_with("Neko: the person made the cat you suggested, yuzu (iOS work)."), "{words}");
    assert!(words.contains("Thanks"), "{words}");
    assert!(matches!(c.request(f("Again")).unwrap(), Reply::Sent { .. }));
    until("the next follow-up to be told", || told(&r).len() > first + 1);
    assert!(!told(&r).remove(first + 1).contains("the person made the cat"), "told once");
}

#[test]
fn not_now_closes_the_card_makes_nothing_and_the_agent_hears_it() {
    let r = rig("make-cattain-not-now");
    let mut c = r.client();
    let t = create(&mut c, &script(&[make(json!({"purpose": "iOS work"}))]));
    done(&mut c, &t.id);
    let (part, ..) = cards(&transcript(&mut c, &t.id)).remove(0);
    until("the item", || !suggestion_items(&mut c).is_empty());
    assert_eq!(answer(&mut c, &t.id, &part, false), Reply::Ok);
    assert_eq!(cards(&transcript(&mut c, &t.id))[0].3, SuggestState::NotNow);
    until("the item to leave Needs you", || suggestion_items(&mut c).is_empty());
    assert!(cats(&mut c).is_empty(), "Not now makes nothing");
    let first = told(&r).len();
    assert!(matches!(c.request(Request::FollowUp { task: t.id.clone(), words: "Ok [fake:plain]".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    until("the follow-up to be told", || told(&r).len() > first);
    let words = told(&r).remove(first);
    assert!(words.starts_with("Neko: the person said Not now to the cat you suggested, yuzu (iOS work). Do not suggest it again unless they ask."), "{words}");
}

#[test]
fn make_cat_that_cannot_be_made_keeps_the_card_waiting_and_says_why() {
    let r = rig("make-cattain-taken");
    let mut c = r.client();
    let t = create(&mut c, &script(&[make(json!({"purpose": "iOS work", "name": "yuzu"}))]));
    done(&mut c, &t.id);
    let (part, ..) = cards(&transcript(&mut c, &t.id)).remove(0);
    // The person made a cat of that name by hand meanwhile.
    assert!(matches!(c.request(Request::CreateCat { name: "yuzu".into(), face: None, purpose: Some("Something else".into()), workspace: None }).unwrap(), Reply::Cat { .. }));
    assert!(matches!(answer(&mut c, &t.id, &part, true), Reply::Error { code: ErrorCode::InvalidName, message } if message.contains("already a cat called yuzu")));
    assert_eq!(cards(&transcript(&mut c, &t.id))[0].3, SuggestState::Waiting, "the card stays");
    assert_eq!(cats(&mut c).len(), 1);
    assert_eq!(answer(&mut c, &t.id, &part, false), Reply::Ok, "and Not now still works");
}

#[test]
fn a_kitten_is_not_offered_the_tool_and_is_refused_if_it_calls_it() {
    let r = rig("make-cattain-kitten");
    let mut c = r.client();
    let prompt = format!("[fake:steps]\ntools k1\n{}\nmcp neko list_cattains {{}}", make(json!({"purpose": "iOS work"})));
    let t = create(&mut c, &script(&[format!("mcp neko start_subagent {}", json!({"title": "Look", "prompt": prompt}))]));
    until("the kitten's report to wake the thread and the thread to end", || {
        let x = task(&mut c, &t.id);
        x.status == TaskStatus::Done && x.thread_status == ThreadStatus::Idle && r.recorded().iter().any(|v| v["label"] == "k1")
    });
    assert!(!r.offered("k1").iter().any(|n| n.contains("cattain")), "{:?}", r.offered("k1"));
    let calls: Vec<Value> = r.recorded().iter().filter_map(|v| v.get("mcp_call").cloned()).filter(|m| m["tool"].as_str().is_some_and(|n| n.contains("cattain"))).collect();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls.iter().all(|m| m["error"] == true && m["text"].as_str().unwrap().contains("No such tool available")), "{calls:?}");
    assert!(cats(&mut c).is_empty(), "nothing made");
    assert!(suggestion_items(&mut c).is_empty(), "nothing suggested");
    // A kitten is never told about cats.
    let told = r.appended();
    assert!(told.iter().any(|a| a.contains("You are Kitten 1") && !a.contains("make_cattain")));
}

#[test]
fn at_sixteen_the_agent_is_refused_with_the_house_listed_and_no_card_is_written() {
    let r = rig("make-cattain-limit");
    let mut c = r.client();
    for i in 0..16 {
        assert!(matches!(c.request(Request::CreateCat { name: format!("cat {i}"), face: None, purpose: Some(format!("Work {i}")), workspace: None }).unwrap(), Reply::Cat { .. }));
    }
    let t = create(&mut c, &script(&[make(json!({"purpose": "iOS work"}))]));
    done(&mut c, &t.id);
    let m = r.mcp_calls("make_cattain").remove(0);
    let said = m["text"].as_str().unwrap();
    assert_eq!(m["error"], true);
    assert!(said.starts_with("Neko keeps at most 16 cats at work, and 16 are:\n- cat 0 (Work 0)\n") && said.contains("No cat was suggested"), "{said}");
    assert_eq!(cats(&mut c).len(), 16);
    assert!(cards(&transcript(&mut c, &t.id)).is_empty());
}

/// Asked twice in one run (a real run called it again and then said "I didn't make a duplicate"), make_cattain writes one card and
/// answers the same both times. With a brief, Make cat opens the cat's own thread on it, from the asking thread, and nothing runs until
/// Start; Start runs it told the brief, and is refused once it has run.
#[test]
fn twice_in_one_run_it_writes_one_card_and_a_brief_waits_for_start_after_make_cat() {
    let r = rig("make-cattain-twice");
    let mut c = r.client();
    let yuzu = || make(json!({"purpose": "iOS work", "name": "yuzu"}));
    let t = create(&mut c, &script(&[yuzu(), yuzu()]));
    done(&mut c, &t.id);
    let made = r.mcp_calls("make_cattain");
    assert_eq!(made.len(), 2);
    assert_eq!((made[0]["text"].as_str(), made[0]["error"].as_bool()), (made[1]["text"].as_str(), Some(false)), "the same answer twice: {made:?}");
    assert!(made[0]["text"].as_str().unwrap().starts_with("Suggested a cat: yuzu (iOS work)."));
    assert!(cats(&mut c).is_empty(), "no cat");
    assert_eq!(cards(&transcript(&mut c, &t.id)).len(), 1, "one card");
    // A brief: nothing happens to any cat until the person presses Make cat.
    let brief = "Keep the docs current. Start with the README's install steps.";
    let b = create(&mut c, &script(&[make(json!({"purpose": "Docs upkeep", "name": "kuro", "brief": brief}))]));
    done(&mut c, &b.id);
    assert!(cats(&mut c).is_empty(), "the brief makes no thread of its own yet");
    let (part, ..) = cards(&transcript(&mut c, &b.id)).remove(0);
    assert_eq!(answer(&mut c, &b.id, &part, true), Reply::Ok);
    let kuro = cats(&mut c).into_iter().find(|x| x.name == "kuro").expect("kuro is in the house");
    let own = kuro.thread.clone().expect("its own thread was made for the brief");
    let tr = transcript(&mut c, &own);
    let briefs: Vec<&PartBody> = tr.parts.iter().map(|p| &p.body).filter(|b| matches!(b, PartBody::Brief { .. })).collect();
    assert_eq!(briefs.len(), 1, "{:?}", tr.parts);
    assert!(matches!(briefs[0], PartBody::Brief { from, text, .. } if *from == b.id && text == brief));
    assert!(tr.runs.is_empty(), "nothing runs until Start");
    std::thread::sleep(Duration::from_millis(500));
    assert!(transcript(&mut c, &own).runs.is_empty(), "still nothing");
    // Start.
    let Reply::Sent { fate: SendFate::Started { run } } = c.request(Request::StartBrief { task: own.clone() }).unwrap() else { panic!("start_brief") };
    until("kuro's first run to end", || {
        let tr = transcript(&mut c, &own);
        tr.runs.len() == 1 && tr.runs[0].status == RunStatus::Done
    });
    let tr = transcript(&mut c, &own);
    assert_eq!(tr.runs[0].id, run);
    assert!(!tr.parts.iter().any(|p| matches!(p.body, PartBody::Person { .. })), "the brief stands for the words: no person part");
    assert!(told(&r).iter().any(|w| w.contains(brief)), "the run was told the brief");
    assert!(matches!(c.request(Request::StartBrief { task: own }).unwrap(), Reply::Error { code: ErrorCode::Refused, .. }), "once only");
}

#[test]
fn undo_retires_a_cat_made_from_a_suggestion_while_it_has_no_work() {
    let r = rig("make-cattain-undo");
    let mut c = r.client();
    let t = create(&mut c, &script(&[make(json!({"purpose": "iOS work"}))]));
    done(&mut c, &t.id);
    let (part, ..) = cards(&transcript(&mut c, &t.id)).remove(0);
    assert_eq!(answer(&mut c, &t.id, &part, true), Reply::Ok);
    let yuzu = cats(&mut c).remove(0);
    let Reply::Cat { cat } = c.request(Request::UndoMakeCattain { cat: yuzu.id.clone() }).unwrap() else { panic!("undo") };
    assert!(!cat.is_active());
    // A cat the person made by hand cannot be undone.
    let Reply::Cat { cat: hand } = c.request(Request::CreateCat { name: "miso".into(), face: None, purpose: None, workspace: None }).unwrap() else { panic!("create") };
    assert!(matches!(c.request(Request::UndoMakeCattain { cat: hand.id }).unwrap(), Reply::Error { code: ErrorCode::Refused, message } if message.contains("made by hand")));
}

/// Many threads suggest a cat at once, none naming it (stress, 2026-12-13): each card names a different cat, so every one can be made.
/// The person answers them quickly in a mixed order (Make cat, Not now); each answer holds, Needs you lets each go, and nothing is
/// left waiting.
#[test]
fn many_threads_suggesting_at_once_each_get_a_cat_of_their_own_name_and_each_can_be_made() {
    let r = rig("make-cattain-many");
    let mut c = r.client();
    let purposes = ["iOS work", "Docs upkeep", "Release notes", "Billing", "Search", "Onboarding"];
    let threads: Vec<Task> = purposes.iter().map(|p| create(&mut c, &script(&[make(json!({"purpose": p}))]))).collect();
    for t in &threads {
        done(&mut c, &t.id);
    }
    let all: Vec<(TaskId, PartId, String)> = threads
        .iter()
        .map(|t| {
            let (part, name, ..) = cards(&transcript(&mut c, &t.id)).remove(0);
            (t.id.clone(), part, name)
        })
        .collect();
    let mut names: Vec<&str> = all.iter().map(|(.., n)| n.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), purposes.len(), "each card names a different cat: {all:?}");
    until("every suggestion in Needs you", || suggestion_items(&mut c).len() == purposes.len());
    let make_it = [true, false, true, true, false, true];
    for i in [0, 1, 5, 2, 4, 3] {
        let (task, part, name) = &all[i];
        assert_eq!(answer(&mut c, task, part, make_it[i]), Reply::Ok, "{name}: {}", if make_it[i] { "Make cat" } else { "Not now" });
    }
    let made: Vec<String> = cats(&mut c).into_iter().map(|x| x.name).collect();
    for (i, (.., name)) in all.iter().enumerate() {
        assert_eq!(made.contains(name), make_it[i], "{name} made {}: {made:?}", make_it[i]);
    }
    until("Needs you to let every suggestion go", || suggestion_items(&mut c).is_empty());
}
