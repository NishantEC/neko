//! The Model menu (docs/knowledge/composer.md, "The Model menu"): provider tabs, the account rail with each account's week ring, the
//! account's session and week in one line, the models one line each, the effort as a pill-and-dots slider inside the menu, and the chip
//! with the effort word and a small ring. Drawn from scenes: no daemon.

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

fn label_of(rt: &Runtime<App>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label).unwrap_or_default()
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

#[test]
fn the_menu_is_tabs_a_rail_the_models_the_effort_and_compare_and_the_chip_says_model_effort_and_a_ring() {
    for dark in [false, true] {
        let rt = runtime((1200.0, 800.0), dark, scene("chips-model-open"));
        for k in ["chip-tab-claude", "chip-tab-codex", "chip-tab-gemini"] {
            assert!(has_key(&rt, k), "{k}");
        }
        // The rail: this provider's accounts, the chosen one first and filled, and a + that adds one.
        for k in ["chip-account-default", "chip-account-acct_work", "chip-account-acct_side", "chip-account-add"] {
            assert!(has_key(&rt, k), "{k}");
        }
        assert!(!has_key(&rt, "chip-account-codex-default"), "Codex's account is on Codex's tab");
        assert_eq!(label_of(&rt, "chip-account-acct_work"), "Work account, 71% of the week used");
        assert_eq!(label_of(&rt, "chip-account-acct_side"), "Side account, not signed in", "no ring where nothing is known");
        let t = texts(&rt);
        assert!(t.iter().any(|x| x == "Default account"), "{t:?}");
        for w in ["Session", "Week", "12%", "34%"] {
            assert!(t.iter().any(|x| x == w), "{w} in the usage line: {t:?}");
        }
        assert!(t.iter().any(|x| x == "EFFORT") && t.iter().any(|x| x == "Thinks longest; uses your limit faster."), "{t:?}");
        for stop in ["Auto", "Low", "Medium", "High"] {
            assert!(t.iter().any(|x| x == stop), "{stop} under the slider: {t:?}");
        }
        assert!(has_key(&rt, "chip-model-compare") && has_key(&rt, "chip-model-sonnet") && has_key(&rt, "chip-effort-slider"));
        assert_eq!(label_of(&rt, "chip-model"), "Model: Sonnet, effort High, account Claude, week 34% used");
    }
}

#[test]
fn a_window_that_is_not_known_is_left_out_of_the_line_and_an_account_with_no_limit_has_no_ring() {
    let mut rt = runtime((1200.0, 800.0), false, scene("chips-model-open"));
    rt.update(|s, _| s.limits.retain(|w| !(w.account == "default" && w.kind == "five_hour")));
    settle(&mut rt);
    let t = texts(&rt);
    assert!(!t.iter().any(|x| x == "Session") && t.iter().any(|x| x == "Week"), "{t:?}");
    rt.update(|s, _| s.limits.clear());
    settle(&mut rt);
    assert!(!has_key(&rt, "chip-model-usage"), "with nothing known there is no line");
    assert_eq!(label_of(&rt, "chip-model"), "Model: Sonnet, effort High, account Claude", "and no ring on the chip (beside Codex, the default account is Claude's and says so)");
    assert_eq!(label_of(&rt, "chip-account-default"), "Default account");
}

#[test]
fn near_the_limit_the_words_and_the_ring_say_so_and_the_label_has_the_figure() {
    let rt = runtime((1200.0, 800.0), false, scene("chips-model-near-limit"));
    assert_eq!(label_of(&rt, "chip-account-acct_work"), "Work account, 86% of the week used");
    assert_eq!(label_of(&rt, "chip-account-acct_side"), "Side account, 97% of the week used");
    assert_eq!(label_of(&rt, "chip-model"), "Model: Sonnet, effort High, account Work, week 86% used");
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == "Work account") && t.iter().any(|x| x == "88%") && t.iter().any(|x| x == "86%"), "{t:?}");
}

#[test]
fn choosing_an_account_on_the_rail_is_what_the_account_chip_did() {
    let mut rt = runtime((1200.0, 800.0), false, scene("new-thread-chips"));
    rt.update(|s, _| {
        s.accounts.list = vec![
            neko_protocol::accounts::Account { id: "default".into(), name: "Default".into(), runtime: "claude".into(), folder: None, signed_in: Some(true), login: None, threads: 0, out_until_ms: None, created_ms: 0, projects: vec![], cats: vec![] },
            neko_protocol::accounts::Account { id: "acct_work".into(), name: "Work".into(), runtime: "claude".into(), folder: Some("/Users/example/.work".into()), signed_in: Some(true), login: None, threads: 0, out_until_ms: None, created_ms: 1, projects: vec![], cats: vec![] },
        ];
        s.composer.chip_open = Some(neko_app::chips::Chip::Model);
    });
    settle(&mut rt);
    click(&mut rt, "chip-account-acct_work");
    settle(&mut rt);
    assert_eq!(rt.state.new_thread.choices.account.as_deref(), Some("acct_work"), "New thread keeps it for the first message");
    assert!(rt.state.composer.chip_open.is_none(), "and the menu closes, as the Account menu did");
}

#[test]
fn another_tab_shows_its_own_models_ticks_none_and_choosing_one_goes_to_that_provider() {
    let mut rt = runtime((1200.0, 800.0), false, scene("chips-model-open"));
    click(&mut rt, "chip-tab-codex");
    settle(&mut rt);
    assert!(has_key(&rt, "chip-account-codex-default") && !has_key(&rt, "chip-account-default"), "the rail is the tab's");
    assert!(!has_key(&rt, "chip-model-compare"), "Usage's comparison is Claude's");
    assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("chip-model-") && k != "chip-model-default" && !k.starts_with("chip-model-menu"))), "Codex's models are listed");
    rt.update(|s, _| assert!(s.composer.chip_open.is_some() && s.composer.model_tab.as_deref() == Some("codex")));
    // The thread is on Claude: nothing on Codex's tab is ticked.
    assert!(!nodes(&rt.accessibility_json()).iter().any(|(_, n)| str_of(n, "role") == "menu-item-check-box" && has(n, "states", "checked")), "no tick on a provider the thread is not on");
}

#[test]
fn a_tab_whose_cli_is_missing_or_not_signed_in_says_so_in_place_of_models() {
    let rt = runtime((1200.0, 800.0), false, scene("chips-model-gemini-missing"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == "Gemini is not installed"), "{t:?}");
    assert!(t.iter().any(|x| x.contains("npm install -g @google/gemini-cli")), "{t:?}");
    assert!(!has_key(&rt, "chip-effort-slider") && !has_key(&rt, "chip-account-add"), "no rail, no effort where there are no models");
    let mut rt = runtime((1200.0, 800.0), false, scene("chips-model-codex"));
    rt.update(|s, _| {
        for a in s.accounts.list.iter_mut().filter(|a| a.runtime == "codex") {
            a.signed_in = Some(false);
        }
    });
    settle(&mut rt);
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == "Codex is not signed in") && t.iter().any(|x| x == "Sign in\u{2026}"), "{t:?}");
    assert!(!has_key(&rt, "chip-model-compare"));
    click(&mut rt, "chip-signin-codex");
    settle(&mut rt);
    rt.update(|s, _| {
        assert!(s.settings_open, "Sign in… opens Settings on Accounts");
        assert_eq!(s.accounts.signin.as_ref().map(|x| x.account.as_str()), Some("codex-default"), "with the sign-in for that provider's account");
    });
}

#[test]
fn a_model_with_no_effort_has_no_effort_part() {
    let mut rt = runtime((1200.0, 800.0), false, scene("chips-model-open"));
    assert!(has_key(&rt, "chip-effort-slider"));
    rt.update(|s, _| {
        if let Some((list, _)) = s.runtimes.as_mut() {
            list.iter_mut().for_each(|r| r.effort = false);
        }
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "chip-effort-slider") && !has_key(&rt, "chip-effort-block"), "the whole Effort part is not drawn");
    let t = texts(&rt);
    assert!(!t.iter().any(|x| x == "EFFORT"), "{t:?}");
}

#[test]
fn the_slider_is_a_slider_with_the_level_as_its_value_and_a_press_a_drag_and_the_arrows_choose_a_stop() {
    let mut rt = runtime((1200.0, 800.0), false, scene("chips-effort-open"));
    // ⌘⇧E's scene: the slider has the keyboard and Medium is chosen.
    let slider = nodes(&rt.accessibility_json()).into_iter().find(|(_, n)| str_of(n, "role") == "slider" && str_of(n, "name") == "Effort").expect("an Effort slider").1;
    assert_eq!(str_of(&slider, "description"), "Medium");
    assert_eq!(slider["range"][0].as_f64(), Some(2.0), "the value is the stop: {slider}");
    assert_eq!((slider["range"][1].as_f64(), slider["range"][2].as_f64()), (Some(0.0), Some(3.0)), "{slider}");
    press(&mut rt, Key::Left, Mods::default());
    settle(&mut rt);
    rt.update(|s, _| assert_eq!(s.composer.effort_sent, Some(Some(neko_protocol::Effort::Low)), "← moves a stop"));
    press(&mut rt, Key::Left, Mods::default());
    press(&mut rt, Key::Left, Mods::default());
    settle(&mut rt);
    rt.update(|s, _| assert_eq!(s.composer.effort_sent, Some(None), "Auto is the first stop and ← stops there"));
    press(&mut rt, Key::End, Mods::default());
    settle(&mut rt);
    rt.update(|s, _| assert_eq!(s.composer.effort_sent, Some(Some(neko_protocol::Effort::High)), "End goes to High"));
    // A press on the pill itself jumps to the stop under it (its middle is halfway between Low and Medium, which goes up).
    click(&mut rt, "chip-effort-slider");
    settle(&mut rt);
    rt.update(|s, _| assert_eq!(s.composer.effort_sent, Some(Some(neko_protocol::Effort::Medium)), "a press jumps to the stop under it"));
    // A press on a stop's name chooses it, and the menu stays open.
    click(&mut rt, "chip-effort-slider-label-1");
    settle(&mut rt);
    rt.update(|s, _| {
        assert_eq!(s.composer.effort_sent, Some(Some(neko_protocol::Effort::Low)));
        assert!(s.model_menu_open(), "choosing an effort keeps the menu open");
    });
}

#[test]
fn the_effort_keys_open_the_model_menu_on_its_slider_and_close_it_again() {
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-idle"));
    let cmd_shift = Mods { cmd: true, shift: true, ..Mods::default() };
    press(&mut rt, Key::Command('e'), cmd_shift);
    settle(&mut rt);
    assert!(has_key(&rt, "chip-effort-slider") && has_key(&rt, "chip-model-default"), "one menu: the models and the effort");
    assert_eq!(rt.state.composer.chip_open, Some(neko_app::chips::Chip::Effort));
    press(&mut rt, Key::Command('m'), cmd_shift);
    settle(&mut rt);
    assert!(!has_key(&rt, "chip-effort-slider"), "⌘⇧M on the open menu closes it");
    press(&mut rt, Key::Command('m'), cmd_shift);
    settle(&mut rt);
    assert_eq!(rt.state.composer.chip_open, Some(neko_app::chips::Chip::Model));
    press(&mut rt, Key::Command('e'), cmd_shift);
    settle(&mut rt);
    assert_eq!(rt.state.composer.chip_open, Some(neko_app::chips::Chip::Effort), "⌘⇧E on the open menu moves to the slider");
}
