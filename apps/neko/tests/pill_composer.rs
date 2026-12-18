//! The composer (docs/knowledge/composer.md): a box with a footer of chips that grows with its words, with the agent's live state joined on top of it as a
//! drawer. What the person sees and can do in each state, and what a long prompt does.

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

#[test]
fn new_thread_is_a_headline_a_box_a_context_line_and_the_cats() {
    let rt = runtime((1200.0, 800.0), false, scene("new-thread-chips"));
    let chip = label_of(&rt, "chip-model").expect("the model chip");
    assert!(chip.starts_with("Model: "), "{chip}");
    assert!(!chip.contains("Default model"), "values, never a field name: {chip}");
    assert!(has_key(&rt, "composer-strip"), "the project, where it works and the branch as one context line under the bar");
    assert!(has_key(&rt, "workspace-picker"), "the project is still chosen there");
    let bar = rect_of(&rt, "composer");
    assert!(bar[3] < 110.0, "at rest one line of words and the footer, not a four-line box: {bar:?}");
    // Each choice is a chip in the box's footer, none tucked behind the `+`; the old chip row under the box is gone.
    for k in ["chip-model", "chip-effort", "chip-recipe", "chip-access"] {
        let r = rect_of(&rt, k);
        assert!(r[1] >= bar[1] && r[1] + r[3] <= bar[1] + bar[3] + 0.5, "{k} is inside the box: {r:?} {bar:?}");
    }
    assert!(!has_key(&rt, "new-thread-chips") && !has_key(&rt, "new-thread-glow"), "no chip row under the box, no glow behind it");
}

#[test]
fn a_thread_at_rest_is_the_box_with_the_plus_the_chips_and_send() {
    let rt = runtime((1200.0, 800.0), false, scene("task-done-open"));
    assert_eq!(label_of(&rt, "reply-attach").as_deref(), Some("Attach files or pictures"), "the `+` only attaches");
    assert!(label_of(&rt, "chip-model").is_some_and(|l| l.starts_with("Model: ")));
    assert!(label_of(&rt, "chip-access").is_some_and(|l| l.starts_with("Access: ")), "the access is a chip of its own");
    assert_eq!(label_of(&rt, "reply-submit").as_deref(), Some("Send"));
    assert!(!has_key(&rt, "composer-drawer"), "nothing to show: no drawer");
    assert!(!has_key(&rt, "composer-strip") && !has_key(&rt, "thread-choices"), "no strip under the bar, no chip row in it");
}

#[test]
fn while_the_agent_works_the_drawer_says_what_it_does_and_stops_it() {
    let rt = runtime((1200.0, 800.0), false, scene("task-working-live"));
    assert!(has_key(&rt, "composer-drawer") && has_key(&rt, "drawer-working") && has_key(&rt, "drawer-stop"), "Working · what it does, and Stop");
    let (drawer, bar) = (rect_of(&rt, "composer-drawer"), rect_of(&rt, "reply"));
    assert!(drawer[1] + drawer[3] <= bar[1] + 1.0, "the drawer sits on top of the box: {drawer:?} {bar:?}");
    assert_eq!(label_of(&rt, "reply-submit").as_deref(), Some("Stop"), "an empty box stops the agent");
}

#[test]
fn a_plain_permission_is_answered_in_the_drawer_with_its_reason_under_it() {
    let rt = runtime((1200.0, 800.0), false, scene("task-needs-you"));
    assert!(has_key(&rt, "composer-drawer") && has_key(&rt, "drawer-waiting"), "Waiting for you, in the drawer");
    let keys: Vec<String> = rt.elements().iter().filter_map(|e| e.key.clone()).filter(|k| k.starts_with("perm-")).collect();
    assert!(keys.iter().any(|k| k.ends_with("-allow")) && keys.iter().any(|k| k.ends_with("-deny")), "Allow once and Deny in the band: {keys:?}");
    assert!(keys.iter().any(|k| k.ends_with("-why")), "the reason is one line under it: {keys:?}");
    let (drawer, bar) = (rect_of(&rt, "composer-drawer"), rect_of(&rt, "reply"));
    assert!(drawer[1] + drawer[3] <= bar[1] + 1.0, "on top of the box");
    let region = rect_of(&rt, "waiting");
    assert!(region[1] >= drawer[1] && region[1] + region[3] <= drawer[1] + drawer[3] + 1.0, "its region is inside the drawer, not a card above the box: {region:?} {drawer:?}");
}

#[test]
fn a_step_that_cannot_be_undone_keeps_its_full_card_above_the_box() {
    let rt = runtime((1200.0, 800.0), false, scene("task-needs-you-destructive"));
    assert!(!has_key(&rt, "drawer-waiting"), "not answered in the drawer");
    assert!(has_key(&rt, "waiting"), "the card above the box, two equal buttons and no default");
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
        assert!(label_of(&rt, "chip-model").is_some_and(|l| l.starts_with("Model: ")) && label_of(&rt, "chip-effort").is_some_and(|l| l.contains("High")), "{name}: the chips say their values");
    }
    // The drawer stays on top of the box while it grows.
    let rt = runtime((1200.0, 800.0), false, scene("long-prompt-20-working"));
    assert!(has_key(&rt, "composer-drawer"));
    // One line is the box at rest: the words and the footer.
    let rt = runtime((1200.0, 800.0), false, scene("long-prompt-1-working"));
    assert!(rect_of(&rt, "reply")[3] < 110.0);
}
