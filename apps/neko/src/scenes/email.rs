//! Email's scenes (docs/knowledge/email.md): its card in Settings ▸ Plugins as the person meets it, from the switch off to a checked
//! login with a cat ticked, and the draft card a send becomes. Placeholder data only: Asha, Lee, asha@example.com, imap.example.com.

use neko_protocol::email::{EmailCheck, EmailInfo, GMAIL_IMAP, GMAIL_SMTP};
use neko_protocol::outbox::Draft;
use neko_protocol::{Permission, PermissionId, PermissionState, RunId, RunStatus, TaskStatus};

use super::{Script, open_with, run, start, steps, with_workspaces};
use crate::state::App;

fn info(on: bool) -> EmailInfo {
    EmailInfo { on, address: String::new(), imap_host: GMAIL_IMAP.to_owned(), smtp_host: GMAIL_SMTP.to_owned(), password_set: false, cats: Vec::new(), check: None }
}

fn settings(s: &mut App, i: EmailInfo) {
    with_workspaces(s);
    s.cats = super::sample_cats();
    // The boxes show what the daemon keeps, as they do the first time it says.
    s.email_changed(i);
    s.settings_open = true;
    s.settings_page = crate::plugins::SETTINGS_PAGE;
    s.plugin_ui.view = crate::plugins::View::Detail(crate::plugins::Which::Email);
    s.tasks_loaded = true;
    // Searching for it leaves only its card on the page, so the picture shows all of it.
    s.settings_query = rune::TextEdit::new("email");
    s.settings_follow_search();
    s.effects.push(crate::state::Effect::ScrollTo("email-card".into()));
}

fn ready() -> EmailInfo {
    let mut i = info(true);
    i.address = "asha@example.com".into();
    i.imap_host = "imap.gmail.com".into();
    i.password_set = true;
    i.check = Some(EmailCheck { ok: true, words: "Both logins work: reading at imap.gmail.com and sending at smtp.gmail.com.".into(), at_ms: 1 });
    i
}

/// As it ships: the switch is off.
pub fn settings_off(s: &mut App) {
    settings(s, info(false));
}

/// Switched on: Gmail's servers are filled in, and it asks for an address and an app password.
pub fn settings_setup(s: &mut App) {
    settings(s, info(true));
}

/// Set up and checked, but no cat ticked yet.
pub fn settings_no_cats(s: &mut App) {
    settings(s, ready());
}

/// Set up, checked, and mochi may use it.
pub fn settings_ready(s: &mut App) {
    let mut i = ready();
    i.cats = vec!["cat_mochi".into()];
    settings(s, i);
}

/// The check failed: what failed and what to look at, in words.
pub fn settings_check_failed(s: &mut App) {
    let mut i = ready();
    i.cats = vec!["cat_mochi".into()];
    i.check = Some(EmailCheck { ok: false, words: "imap.gmail.com did not accept the login (it said: Invalid credentials). Gmail needs an app password, not your usual password: Google Account, Security, 2-Step Verification, App passwords. IMAP must be turned on in Gmail's settings too.".into(), at_ms: 1 });
    settings(s, i);
}

/// Remove pressed: the card says what goes.
pub fn settings_remove(s: &mut App) {
    settings_ready(s);
    s.email.confirm_remove = true;
}

/// A send, held as a draft card: who wants to send it, To, Cc, Subject and the text, with Send, Edit and Skip.
pub fn task_email_draft(s: &mut App) {
    let task = super::sample_tasks()[1].clone();
    let mut sc = Script::new(&task, "run_1", start(s));
    steps(&mut sc);
    let input = serde_json::json!({
        "to": "Lee <lee@example.com>",
        "cc": "asha@example.com",
        "subject": "Lunch on Friday",
        "text": "Hi Lee, Friday at 12:30 works for me. The noodle place by the park is open, so let's meet there. I will book a table for three if Asha can come too.",
    });
    let d = Draft { plugin: "neko".into(), tool: "email_send".into(), input, expires_ms: None, behind: 0 };
    let p = Permission {
        id: PermissionId("perm_draft_1".into()),
        task: task.id.clone(),
        run: RunId("run_1".into()),
        tool: "mcp__neko__email_send".into(),
        title: neko_protocol::outbox::title("neko", "email_send"),
        why: neko_protocol::outbox::why("neko", "email_send"),
        detail: neko_protocol::outbox::lead(&d.input, 200),
        destructive: false,
        always: String::new(),
        never: String::new(),
        removed: false,
        state: PermissionState::Pending,
        asked_ms: start(s) + 60_000,
        answered_ms: None,
        person: None,
        draft: Some(d),
    };
    sc.perms.insert(p.id.clone(), p.clone());
    sc.part(neko_protocol::PartBody::Permission { permission: p.id.clone() }, 6, true);
    let r = run("run_1", &task, RunStatus::Running, start(s), 0);
    open_with(s, TaskStatus::NeedsYou, vec![r], vec![sc]);
}
