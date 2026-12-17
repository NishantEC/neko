//! Claude accounts in the window (docs/knowledge/accounts.md): Settings ▸ Accounts, the Account chip (only with more than one account),
//! the out-of-limit card with one account and with two, and Usage's bars for each account. Placeholder data only.

mod support;
use neko_app::state::App;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn text_of(rt: &Runtime<App>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text).unwrap_or_default()
}

fn label_of(rt: &rune::Runtime<neko_app::state::App>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label).unwrap_or_default()
}

#[test]
fn settings_lists_the_accounts_with_what_the_cli_said_and_the_default_cannot_be_removed() {
    let rt = runtime((1200.0, 800.0), false, scene("accounts-two"));
    assert_eq!(text_of(&rt, "settings-page-title"), "Accounts");
    assert!(has_key(&rt, "account-default") && has_key(&rt, "account-acct_personal"));
    assert!(has_key(&rt, "account-default-rename-start"), "any account can be renamed");
    assert!(!has_key(&rt, "account-default-remove") && !has_key(&rt, "account-default-sign-in"), "the default is Claude Code's own: no Remove, no Sign in button");
    assert!(has_key(&rt, "account-acct_personal-sign-in") && has_key(&rt, "account-acct_personal-remove"));
    assert!(has_key(&rt, "accounts-project-ws_acme"), "which account each project uses, with more than one account");
}

#[test]
fn one_account_has_no_chip_and_no_which_account_list() {
    let rt = runtime((1200.0, 800.0), false, scene("accounts-one"));
    assert!(!has_key(&rt, "accounts-defaults") && has_key(&rt, "accounts-add"));
    let mut rt = runtime((1200.0, 800.0), false, scene("new-thread-chips"));
    rt.update(|s, _| {
        s.accounts.list = vec![neko_protocol::accounts::Account { id: "default".into(), name: "Default".into(), runtime: "claude".into(), folder: None, signed_in: Some(true), login: None, threads: 0, out_until_ms: None, created_ms: 0, projects: vec![], cats: vec![] }];
    });
    settle(&mut rt);
    assert!(!label_of(&rt, "chip-model").contains("account"), "no Account section with one account");
}

#[test]
fn the_account_chip_shows_with_two_accounts_and_is_changeable_once_a_thread_has_started() {
    let rt = runtime((1200.0, 800.0), false, scene("account-chip"));
    assert!(label_of(&rt, "chip-model").contains("account Default"), "the model chip's label names the account: {}", label_of(&rt, "chip-model"));
    assert!(has_key(&rt, "chip-account-default") && has_key(&rt, "chip-account-acct_personal"), "the account rows are the first section of its popover");
    let mut rt = runtime((1200.0, 800.0), false, scene("account-chip-started"));
    assert!(has_key(&rt, "chip-account-acct_personal"));
    settle(&mut rt);
    click(&mut rt, "chip-account-acct_personal");
    settle(&mut rt);
    assert!(rt.state.composer.chip_open.is_none(), "a started thread may change account: the row is pressed like any other and the menu closes");
}

#[test]
fn choosing_on_new_thread_keeps_the_account_for_the_first_message() {
    let mut rt = runtime((1200.0, 800.0), false, scene("account-chip"));
    click(&mut rt, "chip-account-acct_personal");
    settle(&mut rt);
    assert_eq!(rt.state.new_thread.choices.account.as_deref(), Some("acct_personal"));
}

#[test]
fn the_limit_card_offers_each_other_account_and_wait_and_with_one_account_add_account() {
    let rt = runtime((1200.0, 800.0), false, scene("limit-card-two"));
    assert_eq!(text_of(&rt, "waiting-limit-words"), "Default is out until 15:40. Continue on Personal?");
    assert!(has_key(&rt, "waiting-limit-continue-acct_personal") && has_key(&rt, "waiting-limit-wait"));
    assert!(!has_key(&rt, "waiting-limit-add"));
    let rt = runtime((1200.0, 800.0), false, scene("limit-card-one"));
    assert!(text_of(&rt, "waiting-limit-words").starts_with("Default is out until"), "{}", text_of(&rt, "waiting-limit-words"));
    assert!(!text_of(&rt, "waiting-limit-words").contains("Continue on"));
    assert!(has_key(&rt, "waiting-limit-add") && has_key(&rt, "waiting-limit-wait"));
}

#[test]
fn pressing_wait_asks_the_daemon_nothing() {
    let mut rt = runtime((1200.0, 800.0), false, scene("limit-card-two"));
    let before = rt.state.tasks.clone();
    click(&mut rt, "waiting-limit-wait");
    assert!(rt.state.needs_hidden.contains("limit:part_1"));
    assert_eq!(rt.state.tasks, before);
    assert_eq!(rt.state.accounts_waiting(), 0, "Wait sends nothing");
}

#[test]
fn continue_asks_the_daemon_only_when_pressed_and_wait_changes_nothing_but_hides_the_card() {
    let mut rt = runtime((1200.0, 800.0), false, scene("limit-card-two"));
    let before = rt.state.tasks.clone();
    rt.update(|s, _| s.wait_out_limit("limit:part_1"));
    settle(&mut rt);
    assert!(rt.state.needs_hidden.contains("limit:part_1"), "{:?}", rt.state.needs_hidden);
    assert_eq!(rt.state.tasks, before, "Wait changes no thread");
    assert!(rt.state.visible_needs().is_empty(), "visible: {:?}", rt.state.visible_needs().len());
    settle(&mut rt);
    let left: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with("waiting-limit")).collect();
    assert!(left.is_empty(), "the card is gone until something changes: {left:?}");
}

#[test]
fn needs_you_shows_the_card_in_the_list() {
    let rt = runtime((1200.0, 800.0), false, scene("limit-needs-two"));
    assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-continue-acct_personal"))));
    let rt = runtime((1200.0, 800.0), false, scene("limit-needs-one"));
    assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-add"))));
}

#[test]
fn usage_groups_the_limit_bars_by_account_when_there_are_two() {
    let rt = runtime((1200.0, 800.0), false, scene("usage-two-accounts"));
    assert!(has_key(&rt, "usage-account-default") && has_key(&rt, "usage-account-acct_personal"));
    assert!(has_key(&rt, "usage-limit-acct_personal-five_hour") && has_key(&rt, "usage-limit-default-five_hour"));
    let rt = runtime((1200.0, 800.0), false, scene("usage"));
    assert!(has_key(&rt, "usage-limit-five_hour") && !has_key(&rt, "usage-account-default"), "one account: the page is as it was");
}

#[test]
fn the_add_form_proposes_a_folder_from_the_name_and_the_sign_in_draws_its_terminal() {
    let rt = runtime((1200.0, 800.0), false, scene("accounts-add"));
    assert_eq!(rt.state.proposed_folder(), "~/.claude-work");
    assert!(has_key(&rt, "accounts-add-name") && has_key(&rt, "accounts-add-folder"));
    let rt = runtime((1200.0, 800.0), false, scene("accounts-signing-in"));
    assert!(has_key(&rt, "accounts-signin") && has_key(&rt, "accounts-signin-close"));
}
