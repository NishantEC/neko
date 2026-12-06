//! The scenes of side questions, forks and comments (docs/knowledge/side-and-fork.md): the side panel while it thinks, with its answer, and
//! asked about selected words; its "Discard this answer?" line; the fork menu on a message; the bar over a selection; a forked thread's
//! "Forked from" line and the source's "Forked into". Placeholder data only.

use neko_protocol::{PartBody, RunId, SideState};

use super::{Script, task_done};
use crate::side::{ForkMenu, Panel, Selection};
use crate::state::App;

const QUESTION: &str = "Which files did the rename touch?";
const ANSWER: &str = "Three files:\n\n- `src/toolbar.rs`, where the button is drawn\n- `src/menu.rs`, the menu item\n- `tests/labels.rs`, which checks the label\n\nNothing else mentions the old name.";

fn panel(question: Option<&str>, answer: &str, state: Option<SideState>) -> Panel {
    Panel { side: "side_1".into(), input: rune::TextEdit::default(), asked: question.map(str::to_owned), context: None, answer: answer.into(), state, note: None, confirm: false }
}

fn with_panel(s: &mut App, p: Panel) {
    task_done(s);
    if let Some(id) = s.open.clone() {
        s.side.panels.insert(id, p);
    }
}

/// Asked and being answered.
pub fn thinking(s: &mut App) {
    with_panel(s, panel(Some(QUESTION), "", Some(SideState::Working)));
}

/// Answered: Add to thread is on.
pub fn answered(s: &mut App) {
    with_panel(s, panel(Some(QUESTION), ANSWER, Some(SideState::Done)));
}

/// Closing an answered panel asks once, in one line.
pub fn confirm(s: &mut App) {
    let mut p = panel(Some(QUESTION), ANSWER, Some(SideState::Done));
    p.confirm = true;
    with_panel(s, p);
}

/// The agent could not answer (the machine is busy): the reason in the panel.
pub fn refused(s: &mut App) {
    let mut p = panel(Some(QUESTION), "", Some(SideState::Failed));
    p.note = Some("Neko is already running as many agents as it may at once. Try again when one has finished.".into());
    with_panel(s, p);
}

/// A side question about selected words.
pub fn about(s: &mut App) {
    let mut p = panel(Some("Is that the only place?"), "Yes. `rg Settings` finds nothing else in the source, only in the changelog, which should keep its history.", Some(SideState::Done));
    p.context = Some("The menu item reads Preferences…".into());
    with_panel(s, p);
}

/// Words selected in the conversation: the bar over them.
pub fn selection(s: &mut App) {
    task_done(s);
    if let Some(id) = s.open.clone() {
        s.side.selection = Some(Selection { task: id, text: "kept ⌘, as the shortcut".into(), run: Some(RunId("run_1".into())) });
    }
}

/// The fork menu on the answer's Fork button.
pub fn menu(s: &mut App) {
    task_done(s);
    if let Some(id) = s.open.clone() {
        s.side.fork_menu = Some(ForkMenu { task: id, run: Some(RunId("run_1".into())), anchor: "reply".into() });
    }
}

/// The fork menu where it says a kitten cannot be forked.
pub fn kitten_menu(s: &mut App) {
    task_done(s);
    if let Some(id) = s.open.clone() {
        s.side.fork_menu = Some(ForkMenu { task: id, run: None, anchor: "reply".into() });
    }
}

fn forked(s: &mut App, into: bool, summary: bool) {
    task_done(s);
    let Some(source) = s.open.clone() else { return };
    let (src_task, at) = (super::sample_tasks()[1].clone(), s.now_ms - 12 * 60_000);
    let carried = summary.then(|| "<neko-fork-summary>\nThis conversation starts from a summary of an earlier thread, \u{201c}Rename the Settings button to Preferences across the app\u{201d}.\n\nWhat the person asked:\n- Rename the Settings button to Preferences across the app\n\nFiles changed:\n- src/toolbar.rs\n- src/menu.rs\n</neko-fork-summary>".to_owned());
    let mut sc = Script::new(&src_task, "run_1", 0);
    sc.at = s.now_ms - 10 * 60_000;
    if into {
        // The source: "Forked into Fork of ...".
        let mut other = super::task(90, "Fork of Rename the Settings button", 10);
        other.workspace = src_task.workspace.clone();
        sc.seq = s.books.get(&source).map_or(0, |b| b.parts.iter().map(|p| p.seq).max().unwrap_or(0));
        sc.part(PartBody::Forked { into: true, thread: other.id.clone(), title: other.title.clone(), run: Some(RunId("run_1".into())), at_ms: at, summary, note: None, carried: None }, 0, true);
        let mut p = sc.parts.remove(0);
        p.run = None;
        if let Some(b) = s.books.get_mut(&source) {
            b.parts.push(p);
        }
        s.tasks.push(other);
    } else {
        // The new thread: no words of the person's, what it carries under a fold, then the line.
        let mut fork = super::task(90, "Fork of Rename the Settings button", 10);
        fork.title = "Fork of Rename the Settings button".into();
        fork.status = neko_protocol::TaskStatus::New;
        sc.task = fork.id.clone();
        sc.part(PartBody::Forked { into: false, thread: source.clone(), title: src_task.title.clone(), run: Some(RunId("run_1".into())), at_ms: at, summary, note: None, carried }, 0, true);
        let mut p = sc.parts.remove(0);
        p.run = None;
        s.books.insert(fork.id.clone(), crate::state::Book { loaded: true, parts: vec![p], ..crate::state::Book::default() });
        s.open = Some(fork.id.clone());
        s.tasks.push(fork);
    }
}

/// The new thread with the fold open: the source's turns up to the fork point, dimmed.
pub fn from_open(s: &mut App) {
    forked(s, false, false);
    s.open_folds.insert("carried".into());
}

/// The summary fork with the fold open.
pub fn from_summary_open(s: &mut App) {
    forked(s, false, true);
    s.open_folds.insert("carried".into());
}

/// The source: "Forked into Draft the release notes…".
pub fn into(s: &mut App) {
    forked(s, true, false);
}

/// The new thread: "Forked from … at …".
pub fn from(s: &mut App) {
    forked(s, false, false);
}

/// The new thread that began from a summary.
pub fn from_summary(s: &mut App) {
    forked(s, false, true);
}
