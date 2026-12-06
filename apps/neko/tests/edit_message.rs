//! Editing a message you sent on scenes (docs/knowledge/composer.md, "Editing a message you sent"): Edit only on the person's last message,
//! the editor with its attachments, Escape and Cancel, the daemon's refusal said under it, and the "‹ 2 of 2 ›" switcher with its read-only
//! earlier version. What the daemon does on Save is in `crates/neko-daemon/tests/edit_message.rs`.

mod support;
use neko_app::state::App;
use neko_protocol::PartBody;
use rune::{Key, Mods, Runtime};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn node(rt: &Runtime<App>, key: &str) -> Option<serde_json::Value> {
    nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "key") == key)
}

fn present(rt: &Runtime<App>, key: &str) -> bool {
    node(rt, key).is_some() || rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn later(rt: &mut Runtime<App>) {
    for i in 1..20 {
        rt.frame(i as f64 * 0.1);
    }
}

/// The key of the person's message that started `run`.
fn message_key(rt: &Runtime<App>, run: &str) -> String {
    let seq = rt.state.book().unwrap().parts.iter().find(|p| matches!(p.body, PartBody::Person { .. }) && p.run.as_ref().is_some_and(|r| r.0 == run)).map(|p| p.seq).unwrap();
    format!("part-{seq}")
}

#[test]
fn only_the_last_message_has_an_edit_and_an_earlier_one_says_why() {
    let rt = runtime((1200.0, 800.0), false, scene("edit-message-closed"));
    let last = message_key(&rt, "run_2");
    let pencil = node(&rt, &format!("{last}-edit")).expect("the last message has an Edit");
    assert!(!pencil.to_string().contains("\"disabled\""), "{pencil}");
    assert_eq!(str_of(&pencil, "name"), "Edit message");
    // The thread's first message is not the last: its pencil is dimmed and says why.
    let first = node(&rt, "task-message-edit").expect("the first message shows the pencil, dimmed");
    assert!(first.to_string().contains("Only your last message can be edited"), "{first}");
    assert!(first.to_string().contains("\"disabled\""), "{first}");
}

#[test]
fn a_run_that_still_works_has_no_edit_yet_and_a_kitten_has_none_at_all() {
    let mut rt = runtime((1200.0, 800.0), false, scene("edit-message-closed"));
    let id = rt.state.open.clone().unwrap();
    let book = rt.state.books.get_mut(&id).unwrap();
    book.runs[1].status = neko_protocol::RunStatus::Running;
    book.runs[1].ended_ms = None;
    let (task, book) = (rt.state.open_task().cloned().unwrap(), rt.state.book().unwrap());
    assert_eq!(rt.state.edit_rule(&task, book, &neko_protocol::RunId("run_2".into())), neko_protocol::edits::Edit::Wait(neko_protocol::edits::WAIT), "its tooltip: Wait for this run to end");
    // A kitten's messages are its parent's: the rule says so.
    let book = rt.state.book().unwrap();
    let (parts, runs) = (&book.parts, &book.runs);
    assert_eq!(neko_protocol::edits::can_edit(parts, runs, &neko_protocol::RunId("run_2".into()), true), neko_protocol::edits::Edit::No(neko_protocol::edits::KITTEN));
}

#[test]
fn the_editor_holds_the_words_and_the_attachment_and_cancel_and_escape_leave_the_message_alone() {
    let mut rt = runtime((1200.0, 800.0), false, scene("edit-message"));
    assert!(present(&rt, "edit-message") && present(&rt, "edit-input") && present(&rt, "edit-save") && present(&rt, "edit-cancel"));
    assert_eq!(rt.state.editing().map(|e| e.input.text.clone()).as_deref(), Some("Also rename it in the help pages."));
    assert_eq!(rt.state.editing().map(|e| e.kept.len()), Some(1), "the attachment is in the editor");
    assert!(present(&rt, "edit-attachment-0") && present(&rt, "edit-attachment-0-remove"));
    // Removing the attachment takes it off this message only; Save still has words.
    click(&mut rt, "edit-attachment-0-remove");
    later(&mut rt);
    assert_eq!(rt.state.editing().map(|e| e.kept.len()), Some(0));
    assert!(rt.state.edit_can_save());
    click(&mut rt, "edit-cancel");
    later(&mut rt);
    assert!(rt.state.editing().is_none() && !present(&rt, "edit-message"), "Cancel closes it");
    // Escape closes it too.
    let mut rt = runtime((1200.0, 800.0), false, scene("edit-message"));
    press(&mut rt, Key::Escape, Mods::default());
    later(&mut rt);
    assert!(rt.state.editing().is_none(), "Escape cancels");
    // Nothing to save with no words and no attachment.
    let mut rt = runtime((1200.0, 800.0), false, scene("edit-message"));
    rt.state.edit_input_mut().text.clear();
    rt.state.edit_drop_attachment(0);
    assert!(!rt.state.edit_can_save());
}

#[test]
fn a_refusal_is_said_under_the_editor_in_the_daemons_words() {
    let rt = runtime((1200.0, 800.0), false, scene("edit-message-refused"));
    let said = node(&rt, "edit-error").expect("the reason is on screen").to_string();
    assert!(said.contains("new commits since this run") && said.contains("The message was not edited"), "{said}");
    assert!(rt.state.editing().is_some(), "the editor stays so nothing typed is lost");
}

#[test]
fn an_edited_message_shows_its_newest_version_with_a_switcher_and_the_old_one_read_only() {
    let mut rt = runtime((1200.0, 800.0), false, scene("edit-versions"));
    let new = message_key(&rt, "run_3");
    let count = node(&rt, &format!("{new}-versions")).expect("the switcher is under the message");
    assert!(count.to_string().contains("Version 2 of 2"), "{count}");
    assert!(node(&rt, &format!("{new}-edit")).is_some_and(|n| !n.to_string().contains("\"disabled\"")), "the newest version is live: it has Edit");
    assert!(node(&rt, &format!("{new}-next")).is_some_and(|n| n.to_string().contains("\"disabled\"")), "nothing later");
    // Only the newest message and its run are drawn: the old message is out of view.
    let old = message_key(&rt, "run_2");
    assert!(!present(&rt, &format!("{old}-words")) && !present(&rt, "turn-run_2"), "the earlier version is folded away");
    // Step back: version 1 and its run, read-only; nothing about files or the session changes.
    let runs_before = rt.state.book().unwrap().runs.clone();
    click(&mut rt, &format!("{new}-prev"));
    later(&mut rt);
    assert!(present(&rt, &format!("{old}-words")) && !present(&rt, &format!("{new}-words")), "the earlier message is shown instead");
    assert!(present(&rt, &format!("{old}-old")), "it says it is an earlier version");
    assert!(node(&rt, &format!("{old}-edit")).is_none() && node(&rt, &format!("fork-{old}")).is_none(), "an earlier version has no Edit and no fork");
    assert!(node(&rt, &format!("{old}-versions")).is_some_and(|n| n.to_string().contains("Version 1 of 2")));
    assert_eq!(rt.state.book().unwrap().runs, runs_before, "stepping only changes what is read");
    // And back.
    click(&mut rt, &format!("{old}-next"));
    later(&mut rt);
    assert!(present(&rt, &format!("{new}-words")) && !present(&rt, &format!("{old}-words")));
}

#[test]
fn the_switcher_is_a_group_and_its_buttons_have_names() {
    let rt = runtime((1200.0, 800.0), false, scene("edit-versions"));
    let new = message_key(&rt, "run_3");
    assert_eq!(str_of(&node(&rt, &format!("{new}-versions")).unwrap(), "role"), "group");
    assert_eq!(str_of(&node(&rt, &format!("{new}-prev")).unwrap(), "name"), "Earlier version");
}
