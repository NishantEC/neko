//! The composer (docs/knowledge/composer.md): a pill that grows into a box with its words, a tray tucked behind its bottom edge (where
//! the thread works, the workflow, the access) and the agent's live state as a drawer tucked behind its top edge. What the person sees
//! and can do in each state, and what a long prompt does.

mod support;
use neko_app::state::App;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn label_of(rt: &rune::Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label)
}

fn has_key(rt: &rune::Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn rect_of(rt: &rune::Runtime<App>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap_or_else(|| panic!("no {key}"))
}

/// Where an element comes in the tree's order (the order Rune draws in).
fn order_of(rt: &rune::Runtime<App>, key: &str) -> usize {
    rt.elements().iter().position(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

#[test]
fn new_thread_is_a_headline_a_box_a_context_line_and_the_cats() {
    let rt = runtime((1200.0, 800.0), false, scene("new-thread-chips"));
    let chip = label_of(&rt, "chip-model").expect("the model chip");
    assert!(chip.starts_with("Model: "), "{chip}");
    assert!(!chip.contains("Default model"), "values, never a field name: {chip}");
    assert!(!has_key(&rt, "composer-strip"), "the context line under the box is gone: its words are in the tray");
    assert!(has_key(&rt, "workspace-picker"), "the project is still chosen there");
    let bar = rect_of(&rt, "composer");
    assert!(bar[3] <= 60.0, "at rest one line: the pill is 48 high, not a four-line box: {bar:?}");
    // The model (with the effort in its menu) is a chip in the box; the workflow and the access are in the tray under it.
    assert!(!has_key(&rt, "chip-effort"), "the effort is not a chip of its own: it is in the Model menu");
    for k in ["chip-model"] {
        let r = rect_of(&rt, k);
        assert!(r[1] >= bar[1] && r[1] + r[3] <= bar[1] + bar[3] + 0.5, "{k} is inside the box: {r:?} {bar:?}");
    }
    let tray = rect_of(&rt, "composer-tray");
    for k in ["chip-recipe", "chip-access", "workspace-picker"] {
        let r = rect_of(&rt, k);
        assert!(r[1] >= bar[1] + bar[3] - 0.5 && r[0] >= tray[0] - 0.5 && r[0] + r[2] <= tray[0] + tray[2] + 0.5 && r[1] + r[3] <= tray[1] + tray[3] + 0.5, "{k} is in the tray, under the box: {r:?} {tray:?} {bar:?}");
    }
    assert!(!has_key(&rt, "new-thread-chips") && !has_key(&rt, "new-thread-glow"), "no chip row under the box, no glow behind it");
}

#[test]
fn a_thread_at_rest_is_the_box_with_the_plus_the_chips_and_send() {
    let rt = runtime((1200.0, 800.0), false, scene("task-done-open"));
    assert_eq!(label_of(&rt, "reply-attach").as_deref(), Some("Attach files or pictures"), "the `+` only attaches");
    assert!(label_of(&rt, "chip-model").is_some_and(|l| l.starts_with("Model: ")));
    assert!(label_of(&rt, "chip-access").is_some_and(|l| l.starts_with("Access: ")), "the access is a chip of its own");
    let (bar, access) = (rect_of(&rt, "reply"), rect_of(&rt, "chip-access"));
    assert!(access[1] >= bar[1] + bar[3] - 0.5, "the access chip is in the tray, not in the box's footer: {access:?} {bar:?}");
    assert_eq!(label_of(&rt, "reply-submit").as_deref(), Some("Send"));
    assert!(!has_key(&rt, "composer-drawer"), "nothing to show: no drawer");
    assert!(!has_key(&rt, "composer-strip") && !has_key(&rt, "thread-choices"), "no strip under the bar, no chip row in it");
}

#[test]
fn while_the_agent_works_the_drawer_says_what_it_does_and_stops_it() {
    let rt = runtime((1200.0, 800.0), false, scene("task-working-live"));
    assert!(has_key(&rt, "composer-drawer") && has_key(&rt, "drawer-working") && has_key(&rt, "drawer-stop"), "Working · what it does, and Stop");
    let (drawer, bar) = (rect_of(&rt, "composer-drawer"), rect_of(&rt, "reply"));
    assert!(drawer[1] < bar[1] && (drawer[1] + drawer[3] - (bar[1] + 24.0)).abs() <= 1.0, "the drawer is tucked 24 under the box's top edge: {drawer:?} {bar:?}");
    assert_eq!(label_of(&rt, "reply-submit").as_deref(), Some("Stop"), "an empty box stops the agent");
}

#[test]
fn a_plain_permission_is_answered_in_the_drawer_with_its_reason_under_the_rows() {
    let rt = runtime((1200.0, 800.0), false, scene("task-needs-you"));
    assert!(has_key(&rt, "composer-drawer") && has_key(&rt, "waiting"), "the request is in the drawer");
    assert!(!has_key(&rt, "drawer-working"), "the working line is not drawn while something waits");
    let keys: Vec<String> = rt.elements().iter().filter_map(|e| e.key.clone()).filter(|k| k.starts_with("perm-")).collect();
    assert!(keys.iter().any(|k| k.ends_with("-allow")) && keys.iter().any(|k| k.ends_with("-deny")), "Allow once and Deny as rows: {keys:?}");
    assert!(keys.iter().any(|k| k.ends_with("-allow-digit")) && keys.iter().any(|k| k.ends_with("-deny-digit")), "numbered: {keys:?}");
    assert!(keys.iter().any(|k| k.ends_with("-why")), "the reason is a line under the rows: {keys:?}");
    let (drawer, bar) = (rect_of(&rt, "composer-drawer"), rect_of(&rt, "reply"));
    assert!(drawer[1] < bar[1] && (drawer[1] + drawer[3] - (bar[1] + 24.0)).abs() <= 1.0, "tucked behind the box's top edge");
    let region = rect_of(&rt, "waiting");
    assert!(region[1] >= drawer[1] && region[1] + region[3] <= drawer[1] + drawer[3] + 1.0, "its region is inside the drawer, not a card above the box: {region:?} {drawer:?}");
    // Every row is at least 36 high; the first key is on the first row's right.
    for k in keys.iter().filter(|k| k.ends_with("-allow") || k.ends_with("-deny")) {
        assert!(rect_of(&rt, k)[3] >= 36.0, "{k} is a row of at least 36");
    }
    assert!(has_key(&rt, "composer-waiting"), "the tray says it waits");
    let (words, quiet) = (rect_of(&rt, &keys.iter().find(|k| k.ends_with("-instead")).cloned().expect("the quiet row")), rect_of(&rt, &keys.iter().find(|k| k.ends_with("-deny-quiet")).cloned().expect("its Deny")));
    assert!(quiet[0] > words[0], "the small Deny is at the right of the quiet row");
}

#[test]
fn a_step_that_cannot_be_undone_is_in_the_drawer_in_red() {
    let rt = runtime((1200.0, 800.0), false, scene("task-needs-you-destructive"));
    assert!(has_key(&rt, "waiting") && !has_key(&rt, "drawer-waiting"));
    let region = rect_of(&rt, "waiting");
    let drawer = rect_of(&rt, "composer-drawer");
    assert!(region[1] >= drawer[1] && region[1] + region[3] <= drawer[1] + drawer[3] + 1.0, "in the drawer: two rows, no default");
    assert!(texts(&rt).iter().any(|t| t == "Cannot be undone"));
}

fn texts(rt: &rune::Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| e.opacity > 0.0).filter_map(|e| e.text).collect()
}

#[test]
fn the_trays_waiting_words_are_there_only_while_something_waits() {
    for (name, waits) in [("task-needs-you", true), ("task-plan-card", true), ("task-working-live", false), ("task-done-open", false), ("composer-queued", false)] {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        assert_eq!(has_key(&rt, "composer-waiting"), waits, "{name}");
    }
}

#[test]
fn queued_words_stay_below_an_ask_after_a_line() {
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-queued"));
    // The same thread with a request waiting too: the ask first, then a line, then what queued.
    rt.update(|s, _| {
        let id = s.open.clone().unwrap();
        let task = id.clone();
        let run = s.books.get(&id).and_then(|b| b.runs.last()).map(|r| r.id.clone()).expect("a run");
        let p = neko_protocol::Permission {
            id: neko_protocol::PermissionId("perm_q_bash".into()),
            run,
            task,
            tool: "Bash".into(),
            title: "Run a command".into(),
            detail: "cargo test".into(),
            why: String::new(),
            always: "cargo commands".into(),
            never: String::new(),
            destructive: false,
            person: None,
            draft: None,
            state: neko_protocol::PermissionState::Pending,
            removed: false,
            asked_ms: s.now_ms,
            answered_ms: None,
        };
        s.books.get_mut(&id).unwrap().permissions.insert(p.id.clone(), p);
    });
    settle(&mut rt);
    assert!(has_key(&rt, "waiting") && has_key(&rt, "waiting-queue"), "the ask and the queue are both in the drawer");
    let (ask, queue, drawer) = (rect_of(&rt, "waiting"), rect_of(&rt, "waiting-queue"), rect_of(&rt, "composer-drawer"));
    assert!(ask[1] + ask[3] <= queue[1] + 0.5 && queue[1] + queue[3] <= drawer[1] + drawer[3] + 1.0, "the queue is under the ask, inside the drawer: {ask:?} {queue:?} {drawer:?}");
    assert!(!has_key(&rt, "drawer-working"), "no working line beside an ask");
}

#[test]
fn queued_messages_are_rows_inside_the_drawer() {
    let rt = runtime((1200.0, 800.0), false, scene("composer-queued-folded-open"));
    assert!(has_key(&rt, "composer-drawer"));
    let (drawer, rows) = (rect_of(&rt, "composer-drawer"), rect_of(&rt, "waiting-1"));
    assert!(rows[1] >= drawer[1] && rows[1] + rows[3] <= drawer[1] + drawer[3] + 1.0, "the queued row is inside the drawer: {drawer:?} {rows:?}");
}

#[test]
fn a_long_prompt_grows_to_a_box_with_a_footer_and_stops_at_forty_percent() {
    for (name, input) in [("long-prompt-3-new", "composer"), ("long-prompt-20-new", "composer"), ("long-prompt-20-working", "reply"), ("long-prompt-3-working", "reply")] {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        let boxed = rect_of(&rt, input);
        let send = rect_of(&rt, &format!("{input}-submit"));
        assert!(send[1] + send[3] <= boxed[1] + boxed[3] + 1.0 && send[1] >= boxed[1] + boxed[3] - 70.0, "{name}: the send sits in a footer row at the bottom of the box: {boxed:?} {send:?}");
        assert!(boxed[3] <= 800.0 * 0.45, "{name}: the box stops growing at about 40% of the window: {boxed:?}");
        assert!(label_of(&rt, "chip-model").is_some_and(|l| l.starts_with("Model: ")) && label_of(&rt, "chip-model").is_some_and(|l| l.contains("effort High")), "{name}: the chips say their values");
    }
    // The drawer stays on top of the box while it grows.
    let rt = runtime((1200.0, 800.0), false, scene("long-prompt-20-working"));
    assert!(has_key(&rt, "composer-drawer"));
    // One line is the box at rest: the words and the footer.
    let rt = runtime((1200.0, 800.0), false, scene("long-prompt-1-working"));
    assert!(rect_of(&rt, "reply")[3] < 110.0);
}

// ---- the tray, the tucked drawer and the two shapes of the box ---------------------------------------------------------------------

fn full_access(s: &mut App) {
    (scene("composer-idle"))(s);
    let id = s.open.clone().unwrap();
    if let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) {
        t.choices.access = Some(neko_protocol::PermissionMode::Full);
    }
}

#[test]
fn the_tray_is_in_the_wrapper_tucked_under_the_pill_in_a_thread_and_on_new_thread() {
    for name in ["composer-idle", "new-thread-chips"] {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        let pill = rect_of(&rt, if name == "composer-idle" { "reply" } else { "composer" });
        let (wrap, tray) = (rect_of(&rt, "composer-wrap"), rect_of(&rt, "composer-tray"));
        assert!(order_of(&rt, "composer-wrap") < order_of(&rt, "composer-tray"), "{name}: the tray is inside the wrapper");
        let first = if name == "composer-idle" { "reply" } else { "composer" };
        assert!(order_of(&rt, first) < order_of(&rt, "composer-tray"), "{name}: the tray follows the pill in reading and Tab order (the pill is raised a paint layer over it)");
        assert!((tray[1] + tray[3] - (wrap[1] + wrap[3])).abs() <= 0.5, "{name}: the tray is pinned to the wrapper's bottom: {tray:?} {wrap:?}");
        assert!((tray[3] - 58.0).abs() <= 0.5, "{name}: 58 high, of which 34 show: {tray:?}");
        assert!((tray[1] + tray[3] - (pill[1] + pill[3]) - 34.0).abs() <= 1.0, "{name}: 34 points show under the pill: {tray:?} {pill:?}");
        assert!(tray[0] > pill[0] && tray[0] + tray[2] < pill[0] + pill[2], "{name}: it is inset from the pill's sides: {tray:?} {pill:?}");
        assert!(has_key(&rt, "composer-place"), "{name}: where the thread works is at its left");
    }
    let rt = runtime((1200.0, 800.0), false, scene("new-thread-chips"));
    assert!(!has_key(&rt, "composer-strip"), "the context line under the box is gone");
}

#[test]
fn the_access_chip_is_in_the_tray_and_not_in_the_pills_footer() {
    for name in ["composer-idle", "chips-chosen", "composer-working"] {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        let (pill, tray, access) = (rect_of(&rt, "reply"), rect_of(&rt, "composer-tray"), rect_of(&rt, "chip-access"));
        assert!(access[1] >= pill[1] + pill[3] - 0.5, "{name}: under the pill: {access:?} {pill:?}");
        assert!(access[0] + access[2] <= tray[0] + tray[2] && access[1] + access[3] <= tray[1] + tray[3], "{name}: in the tray: {access:?} {tray:?}");
        assert!(access[0] + access[2] > tray[0] + tray[2] - 20.0, "{name}: at its right end: {access:?} {tray:?}");
    }
}

#[test]
fn the_workflow_chip_shows_only_before_the_first_message() {
    let rt = runtime((1200.0, 800.0), false, scene("new-thread-chips"));
    assert!(has_key(&rt, "chip-recipe"), "New thread has the workflow");
    let tray = rect_of(&rt, "composer-tray");
    let r = rect_of(&rt, "chip-recipe");
    assert!(r[1] >= tray[1] && r[1] + r[3] <= tray[1] + tray[3], "in the tray: {r:?} {tray:?}");
    let rt = runtime((1200.0, 800.0), false, scene("composer-idle"));
    assert!(!has_key(&rt, "chip-recipe"), "a thread that has run, with no workflow: none");
}

#[test]
fn full_access_paints_the_chips_words_in_the_warning_colour_and_the_others_do_not() {
    for dark in [false, true] {
        let t = neko_app::view::theme(dark, false);
        let words = |rt: &rune::Runtime<App>| rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Full access") && e.key.is_none()).and_then(|e| e.text_color);
        let rt = runtime((1200.0, 800.0), dark, full_access);
        assert_eq!(words(&rt), Some(t.c.warning.fg), "dark {dark}: Full access is amber");
        let rt = runtime((1200.0, 800.0), dark, scene("chips-chosen"));
        let ask = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Ask first")).and_then(|e| e.text_color);
        assert_ne!(ask, Some(t.c.warning.fg), "dark {dark}: Ask first is not");
    }
}

#[test]
fn the_drawer_has_no_border_comes_before_the_pill_and_is_tinted_by_what_is_going_on() {
    let t = neko_app::view::theme(false, false);
    let drawer = |name: &str| {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        assert!(order_of(&rt, "composer-drawer") < order_of(&rt, "reply"), "{name}: the drawer comes before the pill");
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("composer-drawer")).expect("drawer");
        assert!(e.border_color.is_none(), "{name}: no border");
        assert!(!has_key(&rt, "drawer-rule") || name == "composer-queued", "{name}: no divider between the drawer and the pill");
        e.fill
    };
    assert_eq!(drawer("task-working-live"), t.ink().alpha(0.045), "working: the tray's grey");
    assert_eq!(drawer("composer-queued-folded-open"), t.ink().alpha(0.045), "queued words: the tray's grey");
    assert_eq!(drawer("task-needs-you"), t.c.warning.fg.alpha(0.09), "a request waiting: amber");
    assert_eq!(drawer("task-needs-you-destructive"), t.c.danger.fg.alpha(0.08), "a step that cannot be undone: red");
    for name in ["task-plan-card", "task-askq-card", "task-outbox-draft", "question-to-person"] {
        assert_eq!(drawer(name), t.c.warning.fg.alpha(0.09), "{name}: anything else that waits is amber");
    }
}

#[test]
fn one_line_is_a_single_row_and_a_new_line_is_the_column() {
    use rune::TextEdit;
    let say = |words: &'static str| {
        // With the pane folded away the composer has its full column; beside the pane it is narrower and a long line wraps in the row.
        let mut rt = runtime((1000.0, 800.0), false, scene("composer-idle"));
        rt.update(move |s, _| {
            let id = s.open.clone().unwrap();
            s.replies.insert(id, TextEdit::new(words));
        });
        settle(&mut rt);
        rt
    };
    let rt = say("Also rename it in the help pages");
    let (bar, input, send) = (rect_of(&rt, "reply"), rect_of(&rt, "reply-input"), rect_of(&rt, "reply-submit"));
    assert!((bar[3] - 48.0).abs() <= 1.0, "one line: 48 high: {bar:?}");
    assert!(!has_key(&rt, "reply-bar"), "no footer: one row");
    assert!(rect_of(&rt, "reply-text")[3] <= 48.0 + 1.0 + 12.0 && (rect_of(&rt, "reply-text")[3] - 48.0).abs() <= 12.0, "the row is the one line");
    assert!(input[1] >= bar[1] && input[1] + input[3] <= bar[1] + bar[3] && send[1] >= bar[1] && send[1] + send[3] <= bar[1] + bar[3], "the words and Send are in the row");
    let centre = |r: [f32; 4]| r[1] + r[3] / 2.0;
    assert!((centre(input) - centre(bar)).abs() <= 2.0, "the words are centred in it: {input:?} {bar:?}");
    let rt = say("Also rename it in the help pages\nand the changelog");
    let bar = rect_of(&rt, "reply");
    assert!(has_key(&rt, "reply-bar"), "a new line: the words on top, the controls in a footer");
    assert!(bar[3] > 80.0, "a column: {bar:?}");
    let rt = say("Also rename it in the help pages, then the toolbar, the menu, the docs and the changelog entry");
    assert!(has_key(&rt, "reply-bar"), "more than a line of words: the column");
}

#[test]
fn the_field_keeps_the_keyboard_when_the_pill_becomes_a_box() {
    let mut rt = runtime((1000.0, 800.0), false, scene("composer-idle"));
    click(&mut rt, "reply-input");
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("reply-input"), "the field has focus");
    press(&mut rt, rune::Key::Text("one".into()), rune::Mods::default());
    settle(&mut rt);
    assert!(!has_key(&rt, "reply-bar"), "one line: the pill");
    assert_eq!(rt.presented_focus_key(), Some("reply-input"), "typing keeps the focus");
    press(&mut rt, rune::Key::Text("\ntwo".into()), rune::Mods::default());
    settle(&mut rt);
    assert!(has_key(&rt, "reply-bar"), "now the column");
    assert_eq!(rt.presented_focus_key(), Some("reply-input"), "the shape changed under the caret, the focus stayed");
}

#[test]
fn the_pill_turns_into_the_box_by_the_width_the_field_really_has() {
    // The reply field's width in the last frame, not a guess: beside the open pane the pill is narrow and thirty-two characters no longer
    // fit its one line (twenty did before the effort left the pill for the Model menu); in a wide pill forty do.
    let high = |width: f32, chars: usize| {
        let mut rt = runtime((width, 800.0), false, scene("composer-idle"));
        let words: String = "abcdefg ".repeat(chars / 8 + 1).chars().take(chars).collect();
        rt.update(move |s, _| {
            let id = s.open.clone().unwrap();
            s.replies.insert(id, rune::TextEdit::new(&words));
        });
        for _ in 0..4 {
            rt.frame(0.1);
        }
        rect_of(&rt, "reply")[3]
    };
    assert!(high(1200.0, 32) > 60.0, "beside the pane (a 450 wide pill) thirty-two characters make the box");
    assert!(high(1600.0, 40) < 60.0, "in a wide pill forty characters stay one line");
    assert!(high(1600.0, 70) > 60.0, "and seventy do not");
    assert!(high(1000.0, 40) < 60.0 && high(1000.0, 60) > 60.0, "with the pane folded the pill has its whole column");
}
