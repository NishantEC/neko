//! The scenes of a cat an agent suggested (docs/knowledge/cats.md, "Suggested by an agent"; design.md, "A Cattain"): the thread whose
//! agent suggested yuzu, with the card (Make cat, Not now) and the same suggestion in Needs you; after Make cat, the quiet line and the
//! toast with Undo; yuzu's own thread before anyone wrote in it; Settings ▸ Cats with yuzu; and the agent refused at sixteen.
//! Placeholder data only.

use neko_protocol::cats::{self, CattainFile};
use neko_protocol::{Cat, PartBody, RunStatus, Task, TaskId, TaskStatus, ToolState};

use super::{Script, run, start, task, with_workspaces, ws};
use crate::state::{App, Book};

const ASKED: &str = "Make a cat for the iOS work in acme-ios. It should own the beta builds and the release notes.";

fn ios(s: &mut App) {
    with_workspaces(s);
    s.workspaces.push(ws("ws_ios", "acme-ios", Some("/Users/example/acme-ios"), 3));
}

/// The thread that asked, in acme-ios.
fn asking(s: &mut App) -> Task {
    let mut t = task(70, ASKED, 6);
    t.title = "Make a cat for the iOS work".into();
    t.workspace = "ws_ios".into();
    t.folder = Some("/Users/example/acme-ios".into());
    t.status = TaskStatus::Done;
    s.tasks.push(t.clone());
    t
}

/// yuzu, as the agent made it: the first pool name, the first free face, the asking thread's project.
fn yuzu(made_in: &TaskId, created_ms: i64) -> Cat {
    Cat {
        id: "cat_yuzu".into(),
        name: "yuzu".into(),
        face: "tabby".into(),
        purpose: Some("iOS work".into()),
        workspace: Some("ws_ios".into()),
        thread: None,
        model: None,
        access: None,
        created_ms,
        retired_ms: None,
        made_in: Some(made_in.clone()),
        away: None,
        may_start_in: Vec::new(),
    }
}

const SUGGESTED: &str = "Suggested a cat: yuzu (iOS work) in the project acme-ios. Neko made nothing: the person was asked, and sees a card in this thread with Make cat and Not now. Do not wait for the answer: carry on, and Neko tells you how they answered. Tell the person you suggested yuzu and what it would be for.";

const HOUSE: &str = "The person has no cats yet. Only the person makes a cat: if one would help, suggest it with make_cattain and carry on.";

const RULES: &str = "Own the beta builds and the release notes.";

/// The card as the agent wrote it, in the state the person left it.
fn card(state: cats::SuggestState) -> PartBody {
    PartBody::CatSuggestion {
        name: "yuzu".into(),
        purpose: "iOS work".into(),
        project: Some("ws_ios".into()),
        project_name: Some("acme-ios".into()),
        rules: Some(RULES.into()),
        brief: Some(BRIEF.into()),
        state,
        told: false,
    }
}

/// The thread whose agent looked at the house and suggested yuzu: the card stands between its steps and its words, and nothing is made.
fn suggest_thread(s: &mut App, state: cats::SuggestState) -> TaskId {
    ios(s);
    let t = asking(s);
    let at = start(s) + 41 * 60_000;
    let mut sc = Script::new(&t, "run_made", at);
    sc.tool("mcp__neko__list_cattains", "", "{}", HOUSE, ToolState::Done, 1);
    sc.tool("mcp__neko__make_cattain", "iOS work", "{\n  \"purpose\": \"iOS work\",\n  \"project\": \"acme-ios\",\n  \"rules\": \"Own the beta builds and the release notes.\"\n}", SUGGESTED, ToolState::Done, 1);
    sc.part(card(state), 0, true);
    sc.say("I suggested **yuzu**, a cat for the iOS work in acme-ios. Its rules say it owns the beta builds and the release notes.\n\nPress Make cat on the card if you want it; until then nothing is made.", true);
    let mut r = run("run_made", &t, RunStatus::Done, at, 9);
    r.changes = None;
    r.branch = None;
    r.workdir = "/Users/example/acme-ios".into();
    s.books.insert(t.id.clone(), Book { runs: vec![r], loaded: true, parts: sc.parts, ..Book::default() });
    s.open = Some(t.id.clone());
    t.id
}

/// The card waiting for the person: Make cat and Not now. There is no cat.
pub fn suggested(s: &mut App) {
    suggest_thread(s, cats::SuggestState::Waiting);
}

/// The same suggestion in Needs you, the last row, with the same two answers.
pub fn suggested_needs(s: &mut App) {
    let id = suggest_thread(s, cats::SuggestState::Waiting);
    let t = s.tasks.iter().find(|t| t.id == id).cloned().expect("the asking thread");
    s.needs = vec![neko_protocol::NeedsItem {
        id: "suggest:part_suggest".into(),
        task: t.id.clone(),
        workspace: t.workspace.clone(),
        title: t.title.clone(),
        cat: String::new(),
        cat_name: String::new(),
        since_ms: s.now_ms - 12 * 60_000,
        need: neko_protocol::Need::CatSuggestion { part: neko_protocol::PartId("part_suggest".into()), name: "yuzu".into(), purpose: "iOS work".into() },
        subagent: None,
    }];
    s.open = None;
    s.open_needs();
}

/// After Not now: the card says so, and still nothing is made.
pub fn not_now(s: &mut App) {
    suggest_thread(s, cats::SuggestState::NotNow);
}

/// After Make cat: the card is one quiet line, "Made yuzu · iOS work · Open", and yuzu is there.
fn made(s: &mut App) -> TaskId {
    let id = suggest_thread(s, cats::SuggestState::Made { cat: "cat_yuzu".into() });
    let at = start(s) + 41 * 60_000;
    s.cats.push(yuzu(&id, at + 3000));
    id
}

/// The quiet line in the thread that asked.
pub fn note(s: &mut App) {
    made(s);
}

/// The same, a moment after: the toast with Undo (sticky here, so a picture can be taken).
pub fn toast(s: &mut App) {
    made(s);
    // As `App::cattain_made_toast` words it; the scene's stays, the app's goes after five seconds.
    s.toasts.push(crate::ui::toast::ToastSpec::new("Made yuzu").description("A cat for iOS work").action("Undo", "unmake:cat_yuzu").sticky());
}

/// yuzu's own thread, opened from the note: it opens on who it is.
pub fn first_thread(s: &mut App) {
    made(s);
    let own = super::cattains::own_thread(s, "cat_yuzu");
    if let Some(t) = s.tasks.iter_mut().find(|t| t.id == own) {
        t.status = TaskStatus::New;
        t.workspace = "ws_ios".into();
    }
    s.books.insert(own.clone(), Book { loaded: true, ..Book::default() });
    let rules = format!("{RULES}\n");
    for &name in cats::FILES {
        let text = if name == cats::RULES { rules.as_str() } else { "" };
        let f = CattainFile { cat: "cat_yuzu".into(), name: name.into(), text: text.into(), cut: false, previous: false, proposed: None, changed_ms: (name == cats::RULES).then_some(s.now_ms - 60_000), path: format!("/Users/example/Library/Application Support/neko/cattains/cat_yuzu/{name}"), editable: cats::editable(name) };
        s.take_cattain_file(f);
    }
    s.open = Some(own.clone());
    s.pane.choice = Some(true);
    s.pane.sheet = true;
    s.pane.tab.insert(own, crate::pane::Tab::Overview);
}

/// What the agent that made yuzu handed it to start on.
pub const BRIEF: &str = "Own the iOS beta builds. First: the TestFlight build from Friday failed to upload; find out why and tell me what it needs.";

/// yuzu's own thread when the agent that made it left a brief: who it is, the brief from that thread, and Start. Nothing has run.
pub fn briefed(s: &mut App) {
    first_thread(s);
    let own = s.open.clone().unwrap_or(TaskId(String::new()));
    let asked = s.tasks.iter().find(|t| t.title == "Make a cat for the iOS work").map(|t| t.id.clone()).unwrap_or(TaskId(String::new()));
    let at = s.now_ms - 60_000;
    let part = neko_protocol::Part { id: neko_protocol::PartId("part_brief".into()), task: own.clone(), run: None, seq: 1, at_ms: at, ended_ms: Some(at), body: PartBody::Brief { from: asked, thread: "Make a cat for the iOS work".into(), text: BRIEF.into() } };
    s.books.insert(own, Book { loaded: true, parts: vec![part], ..Book::default() });
    s.pane.choice = Some(false);
    s.pane.sheet = false;
}

/// Settings ▸ Cats with yuzu, made from that thread's suggestion. There is no switch for agents.
pub fn settings(s: &mut App) {
    made(s);
    s.open = None;
    s.settings_open = true;
    s.settings_page = crate::settings_view::Page::Cattains;
    s.runtimes = Some(super::agents(true, neko_protocol::PermissionMode::Follow));
}

/// At sixteen: the agent is refused with the house listed, and says so to the person. No note, no new Cattain.
pub fn limit(s: &mut App) {
    ios(s);
    let names = ["yuzu", "kuro", "sesame", "azuki", "kinako", "nori", "ume", "sumi", "hana", "momo", "sora", "mikan", "shiro"];
    for (i, n) in names.iter().enumerate() {
        let mut c = yuzu(&TaskId("task_old".into()), 10 + i as i64);
        c.id = format!("cat_{n}");
        c.name = (*n).into();
        c.face = cats::FACES[(i + 3) % cats::FACES.len()].into();
        c.purpose = Some(format!("Work {}", i + 1));
        c.made_in = None;
        s.cats.push(c);
    }
    let t = asking(s);
    let at = start(s) + 41 * 60_000;
    let refused = "Neko keeps at most 16 cats at work, and 16 are:\n- miso\n- mochi (Writes and tidies the docs.)\n- tofu (Runs the tests and fixes what breaks.)\n- yuzu (Work 1)\n- kuro (Work 2)\n- sesame (Work 3)\n…\nNo cat was suggested.\nAsk the person whether one of these should take the work,\nor whether they will retire one in Settings ▸ Cats.";
    let mut sc = Script::new(&t, "run_limit", at);
    sc.tool_end("mcp__neko__make_cattain", "iOS work", "{\n  \"purpose\": \"iOS work\",\n  \"project\": \"acme-ios\"\n}", refused, ToolState::Failed, None, 1);
    sc.say("I could not suggest a new cat: Neko keeps at most 16 at work, and you have 16.\n\nShould one of them take the iOS work, or will you retire one in Settings ▸ Cats? Then I'll suggest it again.", true);
    let mut r = run("run_limit", &t, RunStatus::Done, at, 7);
    r.changes = None;
    r.branch = None;
    r.workdir = "/Users/example/acme-ios".into();
    s.books.insert(t.id.clone(), Book { runs: vec![r], loaded: true, parts: sc.parts, ..Book::default() });
    s.open = Some(t.id.clone());
    s.flip("worked-run_limit");
    s.flip("part-1");
}
