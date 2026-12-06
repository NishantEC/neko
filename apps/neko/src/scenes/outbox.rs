//! The scenes of the Outbox (docs/knowledge/outbox.md): a draft card in the thread where the step waits, the same card with its fields
//! opened for editing, Needs you with a batch of drafts (one shows at a time per cat) and one that expires, and the list of what Neko
//! sent. Placeholder data only: Asha, Lee, miso, acme-outbox.

use neko_protocol::outbox::{Draft, SentEntry};
use neko_protocol::{Need, NeedsItem, Permission, PermissionId, PermissionState, RunId, RunStatus, Task, TaskStatus};
use rune::TextEdit;

use super::{Script, ago, cat_name, open_with, run, start, steps, with_workspaces};
use crate::state::App;

const MESSAGE: &str = "Hi Asha, the Tuesday review moved to 15:00. I put the notes from last week in the shared folder, so you can read them first. Say if the new time does not work and I will find another.";

fn input() -> serde_json::Value {
    serde_json::json!({"to": "asha@example.com", "subject": "Tuesday review moved", "text": MESSAGE})
}

fn draft(behind: u32, expires: Option<i64>) -> Draft {
    Draft { plugin: "acme-outbox".into(), tool: "send_message".into(), input: input(), expires_ms: expires, behind }
}

fn permission(task: &Task, id: &str, at: i64, d: Draft) -> Permission {
    Permission {
        id: PermissionId(id.into()),
        task: task.id.clone(),
        run: RunId("run_1".into()),
        tool: "mcp__acme-outbox__send_message".into(),
        title: neko_protocol::outbox::title("acme-outbox", "send_message"),
        why: neko_protocol::outbox::why("acme-outbox", "send_message"),
        detail: neko_protocol::outbox::lead(&d.input, 200),
        destructive: false,
        always: String::new(),
        never: String::new(),
        removed: false,
        state: PermissionState::Pending,
        asked_ms: at,
        answered_ms: None,
        person: None,
        draft: Some(d),
    }
}

/// The thread, open, at a draft.
fn open_drafting(s: &mut App, d: Draft) -> Permission {
    let task = super::sample_tasks()[1].clone();
    let mut sc = Script::new(&task, "run_1", start(s));
    steps(&mut sc);
    let p = permission(&task, "perm_draft_1", start(s) + 60_000, d);
    sc.perms.insert(p.id.clone(), p.clone());
    sc.part(neko_protocol::PartBody::Permission { permission: p.id.clone() }, 6, true);
    let r = run("run_1", &task, RunStatus::Running, start(s), 0);
    open_with(s, TaskStatus::NeedsYou, vec![r], vec![sc]);
    p
}

/// A draft in the thread where it waits: who wants to send it and with what, the exact fields, Send, Edit and Skip.
pub fn task_outbox_draft(s: &mut App) {
    open_drafting(s, draft(0, None));
}

/// The same card with its fields opened for editing, the words changed.
pub fn task_outbox_edit(s: &mut App) {
    let p = open_drafting(s, draft(2, None));
    let d = p.draft.clone().expect("a draft");
    let item = crate::ask_card::perm_item(&p.id);
    s.draft_toggle_edit(&item, &d);
    let ui = s.ask_ui.entry(item).or_default();
    ui.draft_fields.insert("text".into(), TextEdit::new("Hi Asha, the Tuesday review moved to 15:00. Last week's notes are in the shared folder."));
}

fn item(s: &App, t: &Task, p: Permission, minutes: i64) -> NeedsItem {
    NeedsItem { id: format!("perm:{}", p.id.0), task: t.id.clone(), workspace: t.workspace.clone(), title: t.title.clone(), cat: t.cat.clone().unwrap_or_default(), cat_name: cat_name(s, &t.cat), since_ms: ago(s, minutes), need: Need::Permission { permission: p }, subagent: None }
}

/// Needs you with a batch: miso has three drafts and shows one, with how many wait behind; another cat's draft, made by a round,
/// says when it expires.
pub fn needs_you_outbox(s: &mut App) {
    with_workspaces(s);
    let a = s.tasks.iter().find(|t| t.title.starts_with("Draft the release notes")).cloned().expect("the sample thread");
    let b = s.tasks.iter().find(|t| t.title.starts_with("Answer the question about the retry limit")).cloned().expect("the sample thread");
    let first = permission(&a, "perm_a1", ago(s, 6), draft(2, None));
    let mut second_input = input();
    second_input["to"] = serde_json::json!("lee@example.com");
    second_input["text"] = serde_json::json!("Lee, the nightly build passed. Nothing for you to do.");
    let mut by_round = permission(&b, "perm_b1", ago(s, 40), Draft { input: second_input, ..draft(0, Some(s.now_ms + 7 * 3_600_000)) });
    by_round.detail = neko_protocol::outbox::lead(&by_round.draft.as_ref().expect("a draft").input, 200);
    let mut miso = item(s, &a, first, 6);
    miso.cat = "cat_miso".into();
    miso.cat_name = "miso".into();
    s.needs = vec![item(s, &b, by_round, 40), miso];
    for t in &mut s.tasks {
        if t.id == a.id || t.id == b.id {
            t.status = TaskStatus::NeedsYou;
        }
    }
    s.open_needs();
}

/// The list of what Neko sent, open at the end of Needs you: one sent as drafted, one the person edited.
pub fn needs_you_sent(s: &mut App) {
    with_workspaces(s);
    let entry = |id: &str, minutes: i64, cat: &str, title: &str, what: &str, edited: bool| SentEntry {
        id: id.into(),
        at_ms: ago(s, minutes),
        task: neko_protocol::TaskId("task_1".into()),
        title: title.into(),
        cat_name: cat.into(),
        plugin: "acme-outbox".into(),
        tool: "send_message".into(),
        what: what.into(),
        input: serde_json::json!({"text": what}),
        edited,
        original: edited.then(|| serde_json::json!({"text": "Hi Asha, the review moved."})),
    };
    s.sent = vec![
        entry("sent_3", 12, "miso", "Draft the release notes", "Hi Asha, the Tuesday review moved to 15:00.", true),
        entry("sent_2", 190, "mochi", "Check the docs for broken links", "Lee, the nightly build passed. Nothing for you to do.", false),
        entry("sent_1", 60 * 27, "miso", "Draft the release notes", "Thanks Asha, I will send the notes tonight.", false),
    ];
    s.sent_open = true;
    s.needs = Vec::new();
    s.open_needs();
}
