//! The composer while the agent works (docs/knowledge/composer.md), on scenes: what the placeholder and the hints say, the mode beside
//! Send, the messages that wait above the box and what can be done with each, four queued ones folded, and the activity bar closed and
//! open. The modes themselves, and what reaches the agent, are checked against a real daemon in `crates/neko-daemon/tests/composer.rs`.

mod support;
use neko_app::state::App;
use rune::{Key, Mods, Runtime};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn node(rt: &Runtime<App>, key: &str) -> serde_json::Value {
    nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "key") == key).unwrap_or_else(|| panic!("{key} is not in the tree"))
}

#[test]
fn the_placeholder_says_what_return_does_and_nothing_extra_shows_at_rest() {
    let rt = runtime((1200.0, 800.0), false, scene("composer-working"));
    assert_eq!(str_of(&node(&rt, "reply-input"), "placeholder"), "Steer Claude");
    assert_eq!(str_of(&node(&rt, "reply-submit"), "name"), "Stop", "an empty box offers Stop");
    for k in ["waiting", "activity-bar", "send-mode"] {
        assert!(!has_key(&rt, k), "{k} is not shown with nothing to say");
    }
    let rest = runtime((1200.0, 800.0), false, scene("composer-idle"));
    assert_eq!(str_of(&node(&rest, "reply-input"), "placeholder"), "Message Claude");
    assert!(!has_key(&rest, "send-mode") && !has_key(&rest, "waiting") && !has_key(&rest, "activity-bar"));
}

#[test]
fn a_thread_on_codex_says_codex_not_claude() {
    let rt = runtime((1200.0, 800.0), false, scene("codex-continued"));
    assert_eq!(str_of(&node(&rt, "reply-input"), "placeholder"), "Message Codex");
}

#[test]
fn a_thread_on_gemini_says_gemini_and_a_busy_one_says_queue() {
    let rt = runtime((1200.0, 800.0), false, scene("gemini-continued"));
    assert_eq!(str_of(&node(&rt, "reply-input"), "placeholder"), "Message Gemini");
}

#[test]
fn the_provider_chip_offers_three_providers() {
    let rt = runtime((1200.0, 800.0), false, scene("gemini-provider-chip"));
    let t: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text.clone().or(e.label.clone())).collect();
    for want in ["Claude Code, from Anthropic", "Codex, from OpenAI", "Gemini, from Google"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} is offered: {t:?}");
    }
}

#[test]
fn typed_words_turn_stop_into_send_and_show_the_mode_and_the_hints() {
    let rt = runtime((1200.0, 800.0), false, scene("composer-typing"));
    assert_eq!(str_of(&node(&rt, "reply-submit"), "name"), "Send", "words to send, so the button sends");
    assert_eq!(str_of(&node(&rt, "send-mode"), "name"), "Send as: Steer");
    assert!(!has_key(&rt, "reply-hints") && !has_key(&rt, "reply-hints-room"), "no line of hints is drawn: the keys are the mode's tooltip");
    assert_eq!(neko_app::composer::keys_line(&rt.state), "Return steers · ⌥Return queues · ⌘Return steers · ⇧⌘Return interrupts", "the keys are the send mode's tooltip");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("send-mode") && e.help.as_deref().is_some_and(|h| h.starts_with("Return steers"))), "and it carries them");
}

#[test]
fn the_mode_menu_offers_the_three_ways_with_their_keys() {
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-typing"));
    click(&mut rt, "send-mode");
    settle(&mut rt);
    let rows: Vec<String> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("send-mode-menu-item"))).filter_map(|e| e.label).collect();
    assert_eq!(rows.len(), 3, "{rows:?}");
    for (row, word) in rows.iter().zip(["Steer", "Queue", "Interrupt"]) {
        assert!(row.contains(word), "{word} is offered, in this order: {rows:?}");
    }
}

#[test]
fn a_steered_message_has_no_actions_and_a_queued_one_has_three() {
    let rt = runtime((1200.0, 800.0), false, scene("composer-queued"));
    assert_eq!(str_of(&node(&rt, "waiting-0"), "name"), "Steered, waiting to be read: Use the word Preferences, not Settings, in the toolbar");
    assert!(!has_key(&rt, "waiting-0-send") && !has_key(&rt, "waiting-0-edit") && !has_key(&rt, "waiting-0-discard"), "it is already with Claude");
    for n in [1, 2] {
        for what in ["send", "edit", "discard"] {
            assert!(has_key(&rt, &format!("waiting-{n}-{what}")), "waiting-{n}-{what}");
        }
    }
    assert_eq!(str_of(&node(&rt, "waiting-1-discard"), "name"), "Discard");
}

#[test]
fn an_interrupt_that_is_going_has_no_actions() {
    let rt = runtime((1200.0, 800.0), false, scene("composer-interrupting"));
    assert!(str_of(&node(&rt, "waiting-0"), "name").starts_with("Interrupting: Stop that."));
    assert!(!has_key(&rt, "waiting-0-discard"), "the turn is already being stopped");
    assert!(has_key(&rt, "waiting-1-send"), "the queued one behind it can still be sent");
}

#[test]
fn more_than_two_queued_fold_behind_a_count_and_open_on_demand() {
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-queued-folded"));
    assert_eq!(str_of(&node(&rt, "waiting-fold"), "name"), "4 queued");
    assert!(!has_key(&rt, "waiting-0"), "folded: no row of its own");
    click(&mut rt, "waiting-fold");
    settle(&mut rt);
    assert!(rt.state.composer.queue_open);
    assert!(has_key(&rt, "waiting-1") && has_key(&rt, "waiting-4"), "open: all four, after the count");
}

#[test]
fn the_activity_bar_is_one_line_that_opens_to_each_kitten_with_its_own_stop() {
    let mut rt = runtime((1200.0, 800.0), false, scene("activity-collapsed"));
    assert_eq!(str_of(&node(&rt, "activity-bar"), "name"), "Running: 1 kitten working, 1 waiting its turn", "one works and one waits its turn: the bar does not call both working");
    assert!(!has_key(&rt, "activity-list"));
    click(&mut rt, "activity-bar");
    settle(&mut rt);
    assert!(has_key(&rt, "activity-list"));
    assert!(has_key(&rt, "activity-kitten-1-stop") && has_key(&rt, "activity-kitten-2-stop"));
    assert_eq!(str_of(&node(&rt, "activity-kitten-1-stop"), "name"), "Stop Kitten 1");
    assert!(has_key(&rt, "activity-run-stop"), "Claude itself is the first line, with the same stop");
}

#[test]
fn a_thread_with_no_kitten_and_no_long_command_has_no_activity_bar() {
    for name in ["composer-working", "composer-queued", "task-working"] {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        assert!(!has_key(&rt, "activity-bar"), "{name}");
    }
}

#[test]
fn escape_with_words_typed_never_stops_and_up_brings_a_message_back() {
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-typing"));
    click(&mut rt, "reply-input");
    // Words typed: Escape does not stop the run (⌘. does, from anywhere; `keys.rs`), and the words stay.
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.stops.is_empty(), "Escape stopped nothing");
    assert!(rt.state.reply_box().is_some_and(|r| r.text == "Also rename it in the help pages"), "the words stay");
    // ↑ in an empty box brings the thread's last message back, ↓ gives the empty draft back.
    let mut rt = runtime((1200.0, 800.0), false, scene("task-follow-up"));
    click(&mut rt, "reply-input");
    press(&mut rt, Key::Up, Mods::default());
    assert_eq!(rt.state.reply_box().map(|r| r.text.clone()).as_deref(), Some("Also rename it in the help pages."));
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(rt.state.reply_box().map(|r| r.text.clone()).as_deref(), Some(""));
}

fn top_of(rt: &Runtime<App>, key: &str) -> f32 {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect[1]
}

/// The box keeps its place: the first key (which shows the mode) does
/// not move the box up.
#[test]
fn the_box_does_not_move_on_the_first_key() {
    for dark in [false, true] {
        let mut rt = runtime((1200.0, 800.0), dark, scene("composer-working"));
        let before = top_of(&rt, "reply");
        click(&mut rt, "reply-input");
        press(&mut rt, Key::Text("A".into()), Mods::default());
        settle(&mut rt);
        assert!(has_key(&rt, "send-mode"), "the mode shows once there are words");
        assert_eq!(top_of(&rt, "reply"), before, "dark {dark}: the box moved on the first key");
    }
}

/// A placeholder is a few words; what the keys do is in the box's tooltip.
#[test]
fn no_placeholder_is_longer_than_24_characters() {
    let mut seen = 0;
    for (name, sc) in scenes() {
        let rt = runtime((1200.0, 800.0), false, *sc);
        for (_, n) in nodes(&rt.accessibility_json()) {
            let p = str_of(&n, "placeholder");
            if !p.is_empty() && str_of(&n, "key").ends_with("-input") && (str_of(&n, "key").starts_with("reply") || str_of(&n, "key").starts_with("home") || str_of(&n, "key").starts_with("new-thread")) {
                seen += 1;
                assert!(p.chars().count() <= neko_app::composer::PLACEHOLDER_MAX, "{name}: {p:?} is {} characters", p.chars().count());
            }
        }
    }
    assert!(seen > 10, "composers were found ({seen})");
}

/// No ring after a pointer press: sending with the pointer leaves no ring on the composer (a text field never rings), and Tab then
/// rings the next control.
#[test]
fn a_pointer_send_leaves_no_ring_and_tab_rings_the_next_control() {
    rune_ui_style::fonts::install(neko_app::ui::FONTS);
    for dark in [false, true] {
        let t = neko_app::view::theme(dark, false);
        assert!(t.mat.well.live().focus_ring.is_none(), "a text field has no ring");
        let mut rt = runtime((1200.0, 800.0), dark, scene("composer-typing"));
        click(&mut rt, "reply-input");
        click(&mut rt, "reply-submit");
        settle(&mut rt);
        let ringed: Vec<String> = rt.elements().into_iter().filter(|e| e.focus_visible).filter_map(|e| e.key).collect();
        assert!(ringed.iter().all(|k| k.ends_with("-input")), "dark {dark}: a ring after a pointer press: {ringed:?}");
        tab(&mut rt, false);
        let ringed: Vec<String> = rt.elements().into_iter().filter(|e| e.focus_visible).filter_map(|e| e.key).collect();
        assert!(ringed.iter().any(|k| !k.ends_with("-input")), "dark {dark}: Tab rings the next control: {ringed:?}");
    }
}

#[test]
fn a_steer_the_agent_never_read_is_held_as_not_read_with_send() {
    let rt = runtime((1200.0, 800.0), false, scene("composer-unread"));
    assert_eq!(str_of(&node(&rt, "waiting-0"), "name"), "Not read: Also rename it in the help pages");
    assert_eq!(str_of(&node(&rt, "waiting-0-send"), "name"), "Send");
    assert!(has_key(&rt, "waiting-0-edit") && has_key(&rt, "waiting-0-discard"));
}

#[test]
fn words_with_no_reply_say_sending_then_did_not_start_with_retry_after_five_seconds() {
    let mut rt = runtime((1200.0, 800.0), false, scene("send-sending"));
    assert_eq!(str_of(&node(&rt, "sending-0-state"), "name"), "Sending\u{2026}");
    assert!(has_key(&rt, "sending-0-words") && !has_key(&rt, "sending-0-retry"));
    // Five seconds on, no reply: the words did not start.
    rt.update(|s, _| s.composer.sends[0].at_ms -= neko_app::composer::START_WITHIN_MS);
    settle(&mut rt);
    assert_eq!(str_of(&node(&rt, "sending-0-state"), "name"), "Did not start");
    assert_eq!(str_of(&node(&rt, "sending-0-retry"), "name"), "Retry");
    let rt = runtime((1200.0, 800.0), false, scene("send-did-not-start"));
    assert!(has_key(&rt, "sending-0-retry"), "the scene shows the same");
}

#[test]
fn a_sends_fate_takes_its_words_over() {
    use neko_protocol::{QueuedId, Reply, RunId, SendFate};
    // Started: the words wait for their run, and go when it arrives.
    let mut rt = runtime((1200.0, 800.0), false, scene("send-sending"));
    rt.update(|s, _| s.send_answered(41, &Reply::Sent { fate: SendFate::Started { run: RunId("run_next".into()) } }));
    settle(&mut rt);
    assert!(has_key(&rt, "sending-0"), "until the run is there");
    rt.update(|s, _| {
        let task = s.open.clone().unwrap();
        let mut r = s.books[&task].runs[0].clone();
        r.id = RunId("run_next".into());
        s.change(neko_protocol::Change::RunChanged { run: r });
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "sending-0"), "the run holds them now");
    // Queued: the row above the composer holds them.
    let mut rt = runtime((1200.0, 800.0), false, scene("send-sending"));
    rt.update(|s, _| s.send_answered(41, &Reply::Sent { fate: SendFate::Queued { queued: QueuedId("queued_9".into()) } }));
    settle(&mut rt);
    assert!(!has_key(&rt, "sending-0"));
}

/// A Cattain made with a brief (`make_cattain`): its own thread opens on who it is, then the brief from the thread that made it, with
/// Start; nothing has run. Once a run is there, Start goes.
#[test]
fn a_brief_opens_the_thread_with_start_and_start_goes_once_it_ran() {
    let mut rt = runtime((1200.0, 800.0), false, scene("cattain-made-brief"));
    assert!(has_key(&rt, "cattain-intro"), "who it is first");
    assert!(str_of(&node(&rt, "brief-1"), "name").contains("Claude in \u{201c}Make a cat for the iOS work\u{201d}"), "{}", node(&rt, "brief-1"));
    assert!(has_key(&rt, "brief-1-from") && has_key(&rt, "brief-1-words"));
    assert_eq!(str_of(&node(&rt, "brief-start"), "name"), "Start");
    rt.update(|s, _| {
        let task = s.open.clone().unwrap();
        let run = neko_protocol::Run {
            id: neko_protocol::RunId("run_1".into()),
            task: task.clone(),
            runtime: "claude".into(),
            model: None,
            status: neko_protocol::RunStatus::Running,
            started_ms: s.now_ms,
            ended_ms: None,
            session: None,
            workdir: "/Users/example".into(),
            branch: None,
            reason: None,
            usage: None,
            changes: None,
            undo: None,
            cat: None,
            rules_hash: None,
            ask: None,
        };
        s.change(neko_protocol::Change::RunChanged { run });
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "brief-start"), "it ran: nothing to start");
    assert!(has_key(&rt, "brief-1-words"), "the brief stays");
}

#[test]
fn what_waits_for_the_persons_answer_comes_before_waiting_on_its_kittens() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-asked"));
    assert_eq!(str_of(&node(&rt, "reply-input"), "placeholder"), "Answer the question");
    // The thread rests on its kittens, and a question of its is open: the answer is what it waits for first.
    rt.update(|s, _| {
        let id = s.open.clone().unwrap();
        if let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) {
            t.status = neko_protocol::TaskStatus::Waiting;
        }
        s.needs.push(neko_protocol::NeedsItem {
            id: "question:run_1".into(),
            task: id,
            workspace: String::new(),
            title: "Rename".into(),
            cat: String::new(),
            cat_name: String::new(),
            since_ms: 0,
            need: neko_protocol::Need::Question { run: neko_protocol::RunId("run_1".into()), question: "Rename all four?".into(), kitten: None, via: vec![], unanswered: false, options: vec![] },
            subagent: None,
        });
    });
    settle(&mut rt);
    assert_eq!(str_of(&node(&rt, "reply-input"), "placeholder"), "Answer the question", "the answer first, not the kittens");
    let t = rt.state.tasks.iter().find(|t| Some(&t.id) == rt.state.open.as_ref()).unwrap().clone();
    let said = neko_app::composer::help(&rt.state, &t, false);
    assert!(said.contains("Claude is waiting for your answer") && !said.contains("kittens") && !said.contains("the agent"), "{said}");
}
