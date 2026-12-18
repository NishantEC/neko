//! The drawer on the composer (docs/knowledge/needs-you.md, "The drawer"): everything in a thread that waits for the
//! person in one card, in the order it arrived, with a pager ("2 of 3", ‹ ›, ⇧⌘.), numbered answers picked with digits, a multi-select,
//! "Other…", answers kept and sent together with one Submit, the keys that never act while words are typed, a kitten's question, a
//! plan's approval and the Outbox's own rule (no key answers a draft), on scenes and against a real daemon with the fake CLI.

mod support;
use rune::{Key, Mods, Runtime};
use support::*;

use neko_app::state::App;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| e.opacity > 0.0).filter_map(|e| e.text).collect()
}

fn node(rt: &Runtime<App>, key: &str) -> serde_json::Value {
    nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "key") == key).unwrap_or_else(|| panic!("{key} is not in the tree"))
}

fn focus(rt: &Runtime<App>) -> Option<String> {
    rt.presented_focus_key().map(str::to_owned)
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

fn typed(rt: &Runtime<App>) -> String {
    rt.state.reply_box().map(|r| r.text.clone()).unwrap_or_default()
}

const REQUEST: &str = "perm:perm_run_1_bash";
const QUESTIONS: &str = "perm:perm_run_1_AskUserQuestion";
const PLAN: &str = "perm:perm_run_1_ExitPlanMode";

fn items(rt: &Runtime<App>) -> Vec<String> {
    rt.state.waits().iter().map(neko_app::pager::Wait::item).collect()
}

fn picks(rt: &Runtime<App>, item: &str, q: usize) -> Vec<usize> {
    rt.state.ask_ui.get(item).and_then(|u| u.picks.get(&q)).map(|p| p.iter().copied().collect()).unwrap_or_default()
}

fn digit(rt: &mut Runtime<App>, n: char) {
    press(rt, Key::Text(n.to_string()), Mods::default());
    settled(rt);
}

/// Lets the card that left finish fading out (a card that arrives or leaves settles over a moment).
fn settled(rt: &mut Runtime<App>) {
    for _ in 0..8 {
        rt.frame(0.3);
    }
}

fn page(rt: &mut Runtime<App>, key: &str) {
    click(rt, key);
    settled(rt);
}

#[test]
fn everything_waiting_in_a_thread_is_one_card_in_the_order_it_arrived() {
    let rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    assert_eq!(items(&rt), [REQUEST, QUESTIONS, PLAN], "a request, then the questions, then the plan");
    // One card, on its first page: the request. The others are not drawn, and nothing of them is in the transcript.
    assert!(has_key(&rt, "waiting") && has_key(&rt, "perm-perm_run_1_bash"));
    assert!(!has_key(&rt, "perm-perm_run_1_AskUserQuestion") && !has_key(&rt, "perm-perm_run_1_ExitPlanMode"));
    assert_eq!(texts(&rt).iter().filter(|t| t.as_str() == "1 of 3").count(), 1);
    let region = node(&rt, "waiting");
    assert_eq!((str_of(&region, "role"), str_of(&region, "name")), ("region", "Waiting for you, 1 of 3"));
    assert_eq!(texts(&rt).iter().filter(|t| t.contains("cargo test --package acme-app labels")).count(), 1, "what it asks is on screen once");
}

#[test]
fn one_ask_has_no_pager_and_is_still_a_named_region() {
    let rt = runtime((1200.0, 800.0), false, scene("task-needs-you"));
    assert_eq!(rt.state.waits().len(), 1);
    assert!(!has_key(&rt, "waiting-pager"));
    assert_eq!(str_of(&node(&rt, "waiting"), "name"), "Waiting for you");
}

#[test]
fn the_pager_pages_with_its_buttons_and_says_where_it_is() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    assert_eq!(str_of(&node(&rt, "waiting-prev"), "name"), "Previous ask");
    page(&mut rt, "waiting-next");
    assert!(texts(&rt).iter().any(|t| t == "2 of 3"));
    assert!(has_key(&rt, "perm-perm_run_1_AskUserQuestion") && !has_key(&rt, "perm-perm_run_1_bash"));
    assert_eq!(str_of(&node(&rt, "waiting"), "name"), "Waiting for you, 2 of 3");
    page(&mut rt, "waiting-next");
    assert!(has_key(&rt, "perm-perm_run_1_ExitPlanMode"));
    page(&mut rt, "waiting-prev");
    assert!(texts(&rt).iter().any(|t| t == "2 of 3"));
}

#[test]
fn shift_command_period_goes_to_the_next_ask_then_to_the_next_thread() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    let here = rt.state.open.clone().unwrap();
    let other = rt.state.tasks.iter().find(|t| t.id != here).unwrap().clone();
    let item = |id: &str, task: &neko_protocol::TaskId, title: &str, since: i64| neko_protocol::NeedsItem {
        id: id.into(),
        task: task.clone(),
        workspace: String::new(),
        title: title.into(),
        cat: String::new(),
        cat_name: String::new(),
        since_ms: since,
        need: neko_protocol::Need::Failure { failure: neko_protocol::FailureKind::Crashed, text: "Stopped.".into(), next: None, command: None },
        subagent: None,
    };
    let here_title = rt.state.open_task().unwrap().title.clone();
    rt.update(move |s, _| s.needs = vec![item("failure:a", &here, &here_title, 1), item("failure:b", &other.id, &other.title, 2)]);
    let chord = Mods { cmd: true, shift: true, ..Mods::default() };
    press(&mut rt, Key::Command('.'), chord);
    settled(&mut rt);
    assert!(texts(&rt).iter().any(|t| t == "2 of 3"), "the next ask in this thread first");
    press(&mut rt, Key::Command('.'), chord);
    settled(&mut rt);
    assert!(texts(&rt).iter().any(|t| t == "3 of 3"));
    let first = rt.state.open.clone().unwrap();
    press(&mut rt, Key::Command('.'), chord);
    settled(&mut rt);
    assert_ne!(rt.state.open.as_ref(), Some(&first), "this thread has no more: the next thread that needs the person opens");
    assert!(rt.state.open_task().is_some());
}

#[test]
fn digits_pick_the_numbered_answers_and_a_multi_select_toggles() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    page(&mut rt, "waiting-next");
    // Numbered rows: the digit is drawn, the answer is still named by its words.
    let key = format!("need-{QUESTIONS}");
    assert_eq!(str_of(&node(&rt, &format!("{key}-q0-option-2")), "name"), "A new branch");
    assert!(has_key(&rt, &format!("{key}-q0-option-2-digit")));
    assert_eq!(str_of(&node(&rt, &format!("{key}-q0-options")), "role"), "radio-group");
    assert_eq!(str_of(&node(&rt, &format!("{key}-q1-options")), "role"), "group", "a multi-select is a group of checkboxes");
    // The first question that has no answer takes the digit; then the second, which toggles.
    digit(&mut rt, '2');
    assert_eq!(picks(&rt, QUESTIONS, 0), [1]);
    digit(&mut rt, '1');
    digit(&mut rt, '3');
    assert_eq!(picks(&rt, QUESTIONS, 1), [0, 2]);
    digit(&mut rt, '1');
    assert_eq!(picks(&rt, QUESTIONS, 1), [2], "a second press takes the pick back");
    // Nothing was sent by picking: the card is still here, with Submit ready.
    assert!(has_key(&rt, "perm-perm_run_1_AskUserQuestion"));
    assert!(has_key(&rt, &format!("{key}-send")));
}

#[test]
fn the_digit_after_the_last_answer_opens_other_and_the_box_takes_the_next_keys() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    page(&mut rt, "waiting-next");
    let key = format!("need-{QUESTIONS}");
    assert!(!has_key(&rt, &format!("{key}-q0-other-reply")));
    digit(&mut rt, '4');
    assert!(has_key(&rt, &format!("{key}-q0-other-reply")), "Other… shows its box");
    // The box has the keyboard: a digit is typed into it, not taken as a pick.
    digit(&mut rt, '2');
    assert_eq!(picks(&rt, QUESTIONS, 0), Vec::<usize>::new());
}

#[test]
fn digits_are_not_taken_while_words_are_typed_in_the_composer() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    page(&mut rt, "waiting-next");
    click(&mut rt, "reply-input");
    press(&mut rt, Key::Text("abc".into()), Mods::default());
    digit(&mut rt, '1');
    assert_eq!(typed(&rt), "abc1", "the digit is typed");
    assert!(picks(&rt, QUESTIONS, 0).is_empty(), "and picks nothing");
    // With the composer empty (even focused) a digit picks.
    rt.update(|s, _| *s.reply_mut() = rune::TextEdit::default());
    digit(&mut rt, '1');
    assert_eq!(picks(&rt, QUESTIONS, 0), [0]);
    assert_eq!(typed(&rt), "");
}

#[test]
fn a_request_page_has_numbered_rows_and_a_digit_answers_like_its_row() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    // Allow once, Always allow, Deny: 1, 2, 3, each with its chip.
    for (i, end) in ["allow", "always", "deny"].iter().enumerate() {
        assert!(has_key(&rt, &format!("perm-perm_run_1_bash-{end}-digit")), "row {} has its number", i + 1);
    }
    digit(&mut rt, '2');
    assert_eq!(rt.state.answers.last().map(|a| (a.0 .0.as_str(), a.1)), Some(("perm_run_1_bash", neko_protocol::Decision::AlwaysAllow)), "2 is the second row");
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    digit(&mut rt, '1');
    assert_eq!(rt.state.answers.last().map(|a| (a.0 .0.as_str(), a.1)), Some(("perm_run_1_bash", neko_protocol::Decision::AllowOnce)), "1 allows once");
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    digit(&mut rt, '3');
    assert_eq!(rt.state.answers.last().map(|a| a.1), Some(neko_protocol::Decision::Deny), "3 denies");
    // The command chords act as they always did.
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    press(&mut rt, Key::Enter, cmd());
    assert_eq!(rt.state.answers.last().map(|a| (a.0 .0.as_str(), a.1)), Some(("perm_run_1_bash", neko_protocol::Decision::AllowOnce)));
}

#[test]
fn a_digit_is_typed_not_taken_while_the_composer_has_words_and_a_row_can_be_pressed() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    click(&mut rt, "reply-input");
    press(&mut rt, Key::Text("abc".into()), Mods::default());
    digit(&mut rt, '1');
    assert_eq!(typed(&rt), "abc1", "the digit is typed");
    assert!(rt.state.answers.is_empty(), "and answers nothing");
    // The row is pressed with the pointer all the same.
    click(&mut rt, "perm-perm_run_1_bash-deny");
    assert_eq!(rt.state.answers.last().map(|a| a.1), Some(neko_protocol::Decision::Deny));
}

#[test]
fn no_bare_key_and_no_command_return_allows_a_step_that_cannot_be_undone() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-needs-you-destructive"));
    let id = rt.state.pending_request().expect("a request waits");
    assert!(rt.state.book().unwrap().permissions[&id].destructive);
    digit(&mut rt, '1');
    assert!(rt.state.answers.is_empty(), "1 is Allow once: no bare key allows it");
    press(&mut rt, Key::Enter, cmd());
    assert!(rt.state.answers.is_empty(), "command Return never allows it");
    // Two rows: Allow once, Deny. The second digit denies; the row is named by what it denies.
    assert!(has_key(&rt, &format!("perm-{}-allow", id.0)) && has_key(&rt, &format!("perm-{}-deny", id.0)) && !has_key(&rt, &format!("perm-{}-always", id.0)));
    digit(&mut rt, '2');
    assert_eq!(rt.state.answers.last().map(|a| a.1), Some(neko_protocol::Decision::Deny));
}

/// Where an element is: inside the drawer on the box (its rect within the drawer's).
fn rect_of(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap_or_else(|| panic!("no {key}"))
}

fn in_drawer(rt: &Runtime<App>, key: &str) -> bool {
    let rect = |k: &str| rt.elements().iter().find(|e| e.key.as_deref() == Some(k)).map(|e| e.rect);
    match (rect("composer-drawer"), rect(key)) {
        (Some(d), Some(r)) => r[1] >= d[1] - 0.5 && r[1] + r[3] <= d[1] + d[3] + 0.5 && r[0] >= d[0] - 0.5 && r[0] + r[2] <= d[0] + d[2] + 0.5,
        _ => false,
    }
}

#[test]
fn every_kind_of_ask_is_drawn_in_the_drawer_and_none_above_the_box() {
    // A request, Claude Code's questions, a plan, a draft, the question an agent asked, and failing checks (the last page).
    for name in ["task-needs-you", "task-needs-you-destructive", "task-askq-card", "task-plan-card", "task-outbox-draft", "question-to-person"] {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        assert!(!rt.state.waits().is_empty(), "{name}: something waits");
        assert!(has_key(&rt, "composer-drawer") && in_drawer(&rt, "waiting"), "{name}: the ask is in the drawer");
        for e in rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("perm-") && !k.contains("-digit") && !k.contains("-keys"))) {
            let k = e.key.clone().unwrap();
            // A tall ask scrolls inside the drawer: its top and sides are the drawer's, its bottom may be scrolled out of sight.
            let (d, r) = (rect_of(&rt, "composer-drawer"), rect_of(&rt, &k));
            assert!(r[1] >= d[1] - 0.5 && r[0] >= d[0] - 0.5 && r[0] + r[2] <= d[0] + d[2] + 0.5, "{name}: {k} starts inside the drawer, not above the box: {r:?} {d:?}");
        }
    }
    let mut rt = runtime((1200.0, 800.0), false, scene("proof-giving-up"));
    let id = rt.state.tasks[1].id.clone();
    rt.update(move |s, _| s.open_task_id(&id));
    settled(&mut rt);
    assert!(has_key(&rt, "waiting-checks"), "failing checks are a page");
    let (d, r) = (rect_of(&rt, "composer-drawer"), rect_of(&rt, "waiting-checks"));
    assert!(r[1] >= d[1] - 0.5 && r[0] >= d[0] - 0.5 && r[0] + r[2] <= d[0] + d[2] + 0.5, "of the drawer: {r:?} {d:?}");
}

#[test]
fn the_drawer_pager_is_in_the_head_line_and_the_tray_says_it_waits() {
    let rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    let rect = |k: &str| rt.elements().iter().find(|e| e.key.as_deref() == Some(k)).map(|e| e.rect).unwrap_or_else(|| panic!("no {k}"));
    let (head, pager) = (rect("perm-perm_run_1_bash-ask-head"), rect("waiting-pager"));
    assert!(pager[1] >= head[1] - 0.5 && pager[1] + pager[3] <= head[1] + head[3] + 0.5 && pager[0] + pager[2] <= head[0] + head[2] + 0.5 && pager[0] > head[0] + head[2] / 2.0, "the pager is at the right of the head line: {pager:?} {head:?}");
    let tray = node(&rt, "composer-waiting");
    assert_eq!((str_of(&tray, "role"), str_of(&tray, "name")), ("status", "Waiting for you"));
    let (w, a, t) = (rect("composer-waiting"), rect("chip-access"), rect("composer-tray"));
    assert!(w[0] + w[2] <= a[0] + 0.5 && w[0] >= t[0], "just left of the access chip: {w:?} {a:?}");
}

#[test]
fn recommended_is_a_tag_beside_the_answer_and_the_answer_keeps_its_words() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager-together"));
    page(&mut rt, "waiting-prev");
    let key = format!("need-{}", "perm:perm_run_1_AskUserQuestion");
    assert_eq!(str_of(&node(&rt, &format!("{key}-q0-option-0")), "name"), "SQLite");
    assert!(texts(&rt).iter().any(|t| t == "Recommended"));
    assert!(!texts(&rt).iter().any(|t| t.contains("(Recommended)")));
}

#[test]
fn several_questions_keep_their_answers_and_one_submit_waits_for_all_of_them() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-pager-together"));
    assert_eq!(rt.state.together_count(), 2);
    assert!(texts(&rt).iter().any(|t| t == "Submit 2 answers"));
    assert!(!rt.state.together_ready(), "the second question's other part is not answered");
    // Paging away keeps what was picked.
    page(&mut rt, "waiting-prev");
    assert!(texts(&rt).iter().any(|t| t == "1 of 2"));
    page(&mut rt, "waiting-next");
    assert_eq!(picks(&rt, "perm:perm_run_1_AskUserQuestion_2", 0), [2]);
    // ⌘↩ with one question open does not send: it goes to the one that is not answered.
    page(&mut rt, "waiting-prev");
    press(&mut rt, Key::Enter, cmd());
    settled(&mut rt);
    assert!(texts(&rt).iter().any(|t| t == "2 of 2"), "it went to the question with no answer");
    assert_eq!(rt.state.waits().len(), 2, "nothing was answered");
    digit(&mut rt, '1');
    assert!(rt.state.together_ready());
}

#[test]
fn a_kittens_question_passed_up_is_in_the_card_once() {
    let rt = runtime((1200.0, 800.0), false, |s| { scene("question-to-person")(s); s.pane.choice = Some(false); });
    let waits = rt.state.waits();
    assert!(matches!(waits.as_slice(), [neko_app::pager::Wait::Question { .. }]), "{waits:?}");
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == "Kitten 1 has a question"), "{t:?}");
    assert_eq!(t.iter().filter(|x| x.starts_with("Which database should the migration target")).count(), 1, "the question is on screen once: {t:?}");
    assert_eq!(str_of(&node(&rt, "waiting"), "name"), "Waiting for you");
}

#[test]
fn a_draft_is_in_the_card_and_no_key_answers_it() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-outbox-draft"));
    let waits = rt.state.waits();
    assert!(matches!(waits.as_slice(), [neko_app::pager::Wait::Draft(_)]), "{waits:?}");
    let before = rt.state.answers.len();
    press(&mut rt, Key::Enter, cmd());
    press(&mut rt, Key::Backspace, cmd());
    digit(&mut rt, '1');
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.answers.len(), before, "the Outbox's rule: only the person's own press on Send or Skip answers it");
    assert_eq!(rt.state.waits().len(), 1);
    // What does answer it is the person's own press on its Send button, which is on the page.
    let send = rt.elements().iter().filter_map(|e| e.key.clone()).find(|k| k.ends_with("-send")).expect("Send is on the draft's page");
    assert!(send.starts_with("need-perm:"), "{send}");
    let _ = focus(&rt);
}

#[test]
fn checks_that_failed_three_times_are_a_page_with_try_again_as_the_primary_key() {
    let mut rt = runtime((1200.0, 800.0), false, scene("proof-giving-up"));
    let id = rt.state.tasks[1].id.clone();
    rt.update(move |s, _| s.open_task_id(&id));
    settled(&mut rt);
    let waits = rt.state.waits();
    assert!(matches!(waits.as_slice(), [neko_app::pager::Wait::Checks { .. }]), "{waits:?}");
    let key = "need-failure:checks";
    assert_eq!(str_of(&node(&rt, &format!("{key}-checks-again")), "name"), "Try again");
    assert_eq!(str_of(&node(&rt, &format!("{key}-checks-leave")), "name"), "Leave it");
    // ⌘⌫ is nobody's "no" here; ⌘↩ is taken (it sends Try again, which needs the daemon this scene has not).
    assert!(rt.state.answers.is_empty());
    assert!(has_key(&rt, "waiting-checks"));
}

#[test]
fn the_pagers_next_key_is_a_keycap_like_the_others() {
    let rt = runtime((1200.0, 800.0), false, scene("task-pager"));
    assert!(has_key(&rt, "waiting-keys"));
    assert!(texts(&rt).iter().any(|t| t == "."), "the period is a cap of its own");
}

#[test]
fn a_command_waiting_for_the_persons_yes_is_not_a_command_running_but_one_that_runs_is() {
    use neko_protocol::{Part, PartBody, PartId, ToolState};
    let mut rt = runtime((1200.0, 800.0), false, scene("task-needs-you"));
    let waiting = "cargo test --package acme-app labels";
    rt.update(move |s, _| {
        let id = s.open.clone().unwrap();
        let now = s.now_ms;
        let run = s.books.get(&id).unwrap().runs.last().unwrap().id.clone();
        let book = s.books.get_mut(&id).unwrap();
        let tool = |n: u64, summary: &str| Part {
            id: PartId(format!("part_tool_{n}")),
            task: id.clone(),
            run: Some(run.clone()),
            seq: 900 + n,
            at_ms: now - 60_000,
            ended_ms: None,
            body: PartBody::Tool { call: format!("call_{n}"), name: "Bash".into(), summary: summary.into(), input: "{}".into(), output: None, state: ToolState::Running, exit: None },
        };
        book.parts.push(tool(1, waiting));
        book.parts.push(tool(2, "npm run build"));
    });
    let running = rt.state.running_commands();
    assert_eq!(running.iter().map(|r| r.words.as_str()).collect::<Vec<_>>(), ["npm run build"], "the one waiting on a yes has not started");
}
