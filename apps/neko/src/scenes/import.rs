//! The import scenes (docs/knowledge/import.md): the sheet with the last seven days ticked, the same with a folder picked, with nothing to
//! bring in, with no project; the quiet offer in an empty project; and an imported thread with its mark and run cards. Placeholder
//! data only.

use std::collections::BTreeSet;

use neko_protocol::{ClaudeSession, ClaudeSessions, Pricing, RunStatus, RunUndo, SessionState, TaskId, TaskStatus, ToolState, UndoState, Usage};

use super::{Script, open_with, run, sample_tasks, start, with_workspaces};
use crate::import::{ImportSheet, Phase};
use crate::state::App;

const DAY: i64 = 24 * 3_600_000;

fn session(id: &str, folder: &str, first: &str, days_ago: i64, turns: u32, branch: Option<&str>, now: i64, state: SessionState) -> ClaudeSession {
    ClaudeSession {
        id: id.into(),
        folder: folder.into(),
        first: first.into(),
        started_ms: now - days_ago * DAY - 40 * 60_000,
        ended_ms: now - days_ago * DAY,
        turns,
        branch: branch.map(str::to_owned),
        cwd: Some(folder.into()),
        bytes: 48_000,
        unreadable: 0,
        state,
    }
}

/// The sessions of acme-api as Claude Code kept them: three this week, two older, one already in Neko.
fn acme_sessions(now: i64) -> Vec<ClaudeSession> {
    let f = "/Users/example/acme-api";
    vec![
        session("0a1", f, "Why is the nightly build of acme-api so slow?", 0, 14, Some("main"), now - 3 * 3_600_000, SessionState::New),
        session("0a2", f, "Rename the Settings button to Preferences and keep ⌘,", 2, 6, Some("feature/preferences"), now, SessionState::New),
        session("0a3", f, "Add a retry limit to the upload client", 5, 31, Some("main"), now, SessionState::Imported { task: TaskId("task_known".into()) }),
        session("0a4", f, "Write the release notes for 0.2 and send them to Lee", 6, 3, None, now, SessionState::New),
        session("0a5", f, "Tidy the failing tests in the checkout flow", 19, 22, Some("fix/checkout"), now, SessionState::New),
        session("0a6", f, "Which version of Node does the Dockerfile pin?", 41, 2, Some("main"), now, SessionState::New),
    ]
}

fn listed(s: &mut App, folder: Option<&str>, sessions: Vec<ClaudeSession>) {
    let list = ClaudeSessions { workspace: "ws_acme".into(), folders: vec![folder.unwrap_or("/Users/example/acme-api").into()], sessions };
    let ticked: BTreeSet<String> = list.sessions.iter().filter(|x| x.state == SessionState::New && s.now_ms - x.ended_ms <= crate::import::RECENT_MS).map(|x| x.id.clone()).collect();
    s.import = Some(ImportSheet { workspace: Some("ws_acme".into()), folder: folder.map(str::to_owned), phase: Phase::Listed(list), ticked, projects_open: false });
}

/// The sheet: three sessions from this week ticked, an older two not, one already in Neko.
pub fn sheet(s: &mut App) {
    with_workspaces(s);
    let now = s.now_ms;
    listed(s, None, acme_sessions(now));
}

/// The project list open.
pub fn sheet_projects(s: &mut App) {
    sheet(s);
    if let Some(i) = s.import.as_mut() {
        i.projects_open = true;
    }
}

/// A folder the person picked.
pub fn sheet_other_folder(s: &mut App) {
    with_workspaces(s);
    let now = s.now_ms;
    let f = "/Users/example/Projects/acme-api-old";
    let sessions = vec![session("1b1", f, "Move the billing job to the new queue", 12, 9, Some("main"), now, SessionState::New), session("1b2", f, "Fix the flaky invoice test", 30, 5, Some("main"), now, SessionState::New)];
    listed(s, Some(f), sessions);
}

/// Claude Code kept nothing for the folder.
pub fn sheet_empty(s: &mut App) {
    with_workspaces(s);
    listed(s, None, Vec::new());
}

/// Still reading the folder.
pub fn sheet_loading(s: &mut App) {
    with_workspaces(s);
    s.import = Some(ImportSheet { workspace: Some("ws_acme".into()), folder: None, phase: Phase::Loading, ticked: BTreeSet::new(), projects_open: false });
}

/// No project is added: the sheet says so.
pub fn sheet_no_project(s: &mut App) {
    s.import = Some(ImportSheet { workspace: None, folder: None, phase: Phase::NoProject, ticked: BTreeSet::new(), projects_open: false });
}

/// The offer on the empty project's page.
pub fn offer_project(s: &mut App) {
    super::projects::project_page_empty(s);
}

/// The offer in a project with nothing yet, on the new-thread screen.
pub fn offer_new_thread(s: &mut App) {
    with_workspaces(s);
    s.tasks.retain(|t| t.workspace != "ws_acme");
    s.workspace = "ws_acme".into();
}

/// An imported thread: the mark, the person's words, the agent's steps, and run cards that say there is no Undo.
pub fn thread(s: &mut App) {
    let task = &sample_tasks()[1];
    let mut sc = Script::new(task, "run_1", start(s) - 3 * DAY);
    sc.part(neko_protocol::PartBody::Notice { tone: neko_protocol::Tone::Info, text: "Imported from Claude Code · session of 3 Dec".into(), next: Some("Brought into Neko on 6 Dec 2026".into()), failure: None, busy: None }, 1, true);
    sc.tool("Grep", "retry", "{\n  \"pattern\": \"retry\"\n}", "src/upload.rs:41\nsrc/queue.rs:12", ToolState::Done, 1);
    sc.tool("Bash", "cargo build --timings", "cargo build --timings", "Finished dev profile in 6m 12s", ToolState::Done, 4);
    sc.say("The build spends four of its six minutes compiling the `image` crate without optimisation. Setting `opt-level = 2` for it in the dev profile brings the build down to about ninety seconds.", true);
    sc.person("Do that, and say what changed.");
    sc.tool("Edit", "Cargo.toml", "{\n  \"file_path\": \"Cargo.toml\"\n}", "The file was edited.", ToolState::Done, 2);
    sc.say("Done: `Cargo.toml` now has `[profile.dev.package.image] opt-level = 2`. A clean build takes 1m 41s.", true);
    let mut r1 = run("run_1", task, RunStatus::Done, start(s) - 3 * DAY, 120);
    let mut r2 = run("run_2", task, RunStatus::Done, start(s) - 3 * DAY + 5 * 60_000, 90);
    for r in [&mut r1, &mut r2] {
        r.workdir = "/Users/example/acme-api".into();
        r.branch = None;
        r.changes = None;
        r.undo = Some(RunUndo { state: UndoState::Unavailable, why: Some("it was run in Claude Code, before Neko kept checkpoints".into()), changes: None, committed: false, commits: 0, head: None });
        r.usage = Some(Usage { input_tokens: 9_400, output_tokens: 2_100, cached_tokens: 61_000, cost_usd: None, model: Some("claude-sonnet-5-5".into()), pricing: Pricing::Unknown, reported_by: "Claude Code (imported)".into(), context_tokens: Some(31_000), context_window: None, cache_write_tokens: Some(4_000) });
    }
    // The words of the person and the mark belong to no run, as in a thread Neko ran; the later steps are the second run's.
    for p in &mut sc.parts {
        if matches!(p.body, neko_protocol::PartBody::Person { .. } | neko_protocol::PartBody::Notice { .. }) {
            p.run = None;
        } else if p.seq >= 6 {
            p.run = Some(neko_protocol::RunId("run_2".into()));
        }
    }
    open_with(s, TaskStatus::Done, vec![r1, r2], vec![sc]);
    s.tasks[1].title = "Why is the nightly build of acme-api so slow?".into();
    s.tasks[1].words = s.tasks[1].title.clone();
}
