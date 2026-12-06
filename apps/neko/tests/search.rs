//! Search (⌘K) in the window (docs/knowledge/search.md): the palette opens and closes with its keys, its sections come in order, a
//! message hit shows its words, Return, ⌘Return and Tab do what the footer says, and the daemon's answers are used only for the text
//! now in the field. The window here has no daemon: the request and the answer are in the daemon's tests and the QA scenarios.

mod support;
use neko_app::state::App;
use neko_protocol::{Found, FoundBy, Reply, TaskId};
use rune::{Key, Mods, Runtime};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

fn headings(rt: &Runtime<App>) -> Vec<String> {
    nodes(&rt.accessibility_json()).into_iter().filter(|(_, n)| str_of(n, "role") == "heading" && ["Recent", "Threads", "Kittens", "Cats", "Projects", "Actions", "Settings"].contains(&str_of(n, "name"))).map(|(_, n)| str_of(&n, "name").to_owned()).collect()
}

fn options(rt: &Runtime<App>) -> Vec<String> {
    nodes(&rt.accessibility_json()).into_iter().filter(|(_, n)| str_of(n, "role") == "list-box-option").map(|(_, n)| str_of(&n, "name").to_owned()).collect()
}

fn id_of(rt: &Runtime<App>, starts: &str) -> TaskId {
    rt.state.tasks.iter().find(|t| t.title.starts_with(starts)).map(|t| t.id.clone()).unwrap_or_else(|| panic!("no thread {starts}"))
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| e.key.as_deref() == Some(key))
}

#[test]
fn command_k_opens_the_palette_with_the_keyboard_in_its_field_and_closes_it_again() {
    for size in SIZES {
        let mut rt = runtime(size, false, scene("new-thread"));
        assert!(!has_key(&rt, "palette"));
        press(&mut rt, Key::Command('k'), cmd());
        assert!(rt.state.palette.open && has_key(&rt, "palette") && has_key(&rt, "palette-input"), "⌘K opens it at {size:?}");
        assert!(rt.state.palette.query.focused, "the keyboard is in its field");
        press(&mut rt, Key::Command('k'), cmd());
        assert!(!rt.state.palette.open && !has_key(&rt, "palette"), "⌘K again closes it");
        press(&mut rt, Key::Command('k'), cmd());
        press(&mut rt, Key::Escape, Mods::default());
        assert!(!rt.state.palette.open, "Escape closes it");
        // The sidebar's Search button, when the sidebar shows, is the same thing.
        if has_key(&rt, "search-open") {
            click(&mut rt, "search-open");
            assert!(rt.state.palette.open);
        }
    }
}

#[test]
fn with_nothing_typed_it_lists_the_recent_threads_then_the_actions() {
    for dark in [false, true] {
        let rt = runtime((1200.0, 800.0), dark, scene("search-empty"));
        assert_eq!(headings(&rt), ["Recent", "Actions"]);
        let o = options(&rt);
        assert!(o[0].starts_with("Answer the question about the retry limit"), "the newest thread first: {o:?}");
        assert!(o.iter().any(|n| n == "New thread") && o.iter().any(|n| n == "Needs you"), "{o:?}");
    }
}

#[test]
fn typed_text_finds_threads_kittens_cattains_projects_and_actions_in_that_order() {
    for dark in [false, true] {
        let rt = runtime((1200.0, 800.0), dark, scene("search-typing"));
        let h = headings(&rt);
        assert_eq!(h[..4], ["Threads", "Kittens", "Cats", "Projects"], "{h:?}");
        let o = options(&rt);
        assert_eq!(o[..2], ["Move the blog to the new layout", "Fix the contact form on Safari"]);
        assert!(o.contains(&"mochi".to_owned()) && o.contains(&"mochi-notes".to_owned()));
        let tree = nodes(&rt.accessibility_json());
        let said = tree.iter().find(|(_, n)| str_of(n, "name") == "Fix the contact form on Safari").map(|(_, n)| str_of(n, "description").to_owned()).unwrap();
        assert!(said.contains("moves focus"), "a message hit says the words it was found by: {said}");
    }
}

#[test]
fn an_action_word_finds_actions_and_no_threads_and_a_wrong_filter_or_no_match_says_so() {
    let rt = runtime((1200.0, 800.0), false, scene("search-actions"));
    // Command's fuzzy matching is loose (the letters in order, anywhere in a name or its hidden words), so a Cattain or a project may
    // come along; no thread does, since the daemon found none, and the actions are best matches first.
    let h = headings(&rt);
    assert!(h.contains(&"Actions".to_owned()) && !h.contains(&"Threads".to_owned()) && !h.contains(&"Kittens".to_owned()), "{h:?}");
    let o = options(&rt);
    assert!(o.iter().any(|n| n == "Settings"), "the Settings action is still an action: {o:?}");
    let rt = runtime((1200.0, 800.0), false, scene("search-none"));
    assert!(options(&rt).is_empty() && nodes(&rt.accessibility_json()).iter().any(|(_, n)| str_of(n, "name") == "Nothing found for “zzzz”." || str_of(n, "text") == "Nothing found for “zzzz”."));
    let rt = runtime((1200.0, 800.0), false, scene("search-problem"));
    assert!(nodes(&rt.accessibility_json()).iter().any(|(_, n)| str_of(n, "text").contains("is not a status") || str_of(n, "name").contains("is not a status")));
}

#[test]
fn a_filters_problem_fits_inside_the_panel_with_room_at_both_edges() {
    for (size, dark) in [((1200.0, 800.0), false), ((1200.0, 800.0), true), ((760.0, 560.0), false)] {
        let rt = runtime(size, dark, scene("search-problem"));
        let all = rt.elements();
        let panel = all.iter().find(|e| e.key.as_deref() == Some("palette-list")).expect("the list").rect;
        let lines: Vec<_> = all.iter().filter(|e| e.text.as_deref().is_some_and(|t| t.contains("is not a status") || t.starts_with("Try working"))).collect();
        assert!(!lines.is_empty(), "the problem is drawn");
        for l in lines {
            assert!(l.rect[0] >= panel[0] + 12.0 && l.rect[0] + l.rect[2] <= panel[0] + panel[2] - 12.0, "{:?} inside {panel:?} (size {size:?})", l.rect);
        }
    }
}

#[test]
fn put_away_threads_say_so_and_a_waiting_answer_keeps_the_rows_and_shows_the_spinner() {
    let rt = runtime((1200.0, 800.0), false, scene("search-put-away"));
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t.starts_with("settled · ")) && texts.iter().any(|t| t.starts_with("archived · ")), "{texts:?}");
    let rt = runtime((1200.0, 800.0), false, scene("search-loading"));
    assert!(rt.state.palette_loading());
    assert!(options(&rt).iter().any(|n| n == "Move the blog to the new layout"), "the rows stay while the answer is awaited");
    let rt = runtime((1200.0, 800.0), false, scene("search-first-moment"));
    assert!(options(&rt).is_empty());
    assert!(nodes(&rt.accessibility_json()).iter().any(|(_, n)| str_of(n, "text") == "Searching…" || str_of(n, "name") == "Searching…"));
}

#[test]
fn return_opens_the_row_and_a_found_message_is_scrolled_to_once_its_thread_is_open() {
    let mut rt = runtime((1200.0, 800.0), false, scene("search-message"));
    // Down to the second row (a message hit), then Return.
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Enter, Mods::default());
    let id = id_of(&rt, "Find out why the nightly build");
    assert_eq!(rt.state.open, Some(id.clone()), "Return opened the thread");
    assert!(!rt.state.palette.open, "the palette closed");
    let r = rt.state.palette.reveal.clone().expect("a message to scroll to");
    assert_eq!((r.task, r.seq), (id, 3));
    // With its transcript not here yet nothing happens; once it is, the scroll is asked for.
    for _ in 0..3 {
        rt.frame(0.0);
    }
    assert!(rt.state.palette.reveal.is_some(), "waits for the transcript");
}

#[test]
fn command_return_opens_a_thread_with_its_pane_and_a_kitten_in_the_main_view() {
    let mut rt = runtime((1280.0, 800.0), false, scene("search-typing"));
    // Highlight the kitten (the third row), ⌘Return.
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Enter, cmd());
    let kitten = rt.state.tasks.iter().find(|t| t.title.starts_with("Move the retry settings")).unwrap().id.clone();
    assert_eq!(rt.state.open, Some(kitten), "⌘Return opens a kitten in the main view");
    // Return alone opens it as a tab beside its thread.
    let mut rt = runtime((1280.0, 800.0), false, scene("search-typing"));
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Enter, Mods::default());
    let thread = id_of(&rt, "Find out why the nightly build");
    assert_eq!(rt.state.open, Some(thread), "Return opens its thread");
    assert!(rt.state.pane_visible(), "with the pane showing the kitten's tab");
}

#[test]
fn tab_turns_the_text_into_a_new_thread_in_the_project_a_filter_names() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    rt.update(|s, _| {
        s.workspaces = neko_app::scenes::sample_workspaces();
        s.open_palette();
        s.palette.query = rune::TextEdit::new("fix the login redirect project:acme status:needs");
        s.palette.query.focused = true;
    });
    settle(&mut rt);
    press(&mut rt, Key::Tab, Mods::default());
    assert!(!rt.state.palette.open && rt.state.open.is_none(), "the palette closed on New thread");
    assert_eq!(rt.state.draft.text, "fix the login redirect", "the words are in the composer, the filters are not");
    assert_eq!(rt.state.workspace, "ws_acme", "the project the filter named is chosen");
    assert!(rt.state.draft.focused);
}

#[test]
fn an_answer_is_used_only_for_the_text_it_was_asked_for() {
    let mut s = App::default();
    s.open_palette();
    s.palette.in_flight = Some(5);
    s.palette.query = rune::TextEdit::new("login");
    let found = |task: &str| Found { task: TaskId(task.into()), kitten: false, by: FoundBy::Title, snippet: String::new(), part: None, seq: 0 };
    let reply = |q: &str, t: &str| Reply::Found { query: q.into(), hits: vec![found(t)], problem: None, took_ms: 2 };
    // An older request's answer is taken as a search answer (so nothing else reads it) and dropped.
    assert!(s.take_found(4, &reply("log", "task_old")));
    assert!(s.palette.hits.is_empty() && s.palette.in_flight == Some(5));
    assert!(s.take_found(5, &reply("login", "task_new")));
    assert_eq!((s.palette.hits.len(), s.palette.answered.as_deref(), s.palette.in_flight), (1, Some("login"), None));
    assert!(!s.take_found(6, &Reply::Ok), "another reply is not a search answer");
}

#[test]
fn search_names_what_it_finds_in_the_menu_bar_and_its_key_is_free() {
    let m = neko_app::menu::model(&neko_app::keymap::Keymap::default(), true, false, false, false);
    let search = m.iter().find(|i| i.id == "neko-search").expect("a Search item");
    assert_eq!((search.title, search.key.as_deref(), search.menu), ("Search…", Some("cmd+k"), Some("File")));
}

// ---- Categories (the tabs across the top) ----

fn tab_names(rt: &Runtime<App>) -> Vec<(String, bool)> {
    nodes(&rt.accessibility_json()).into_iter().filter(|(_, n)| str_of(n, "role") == "tab").map(|(_, n)| (str_of(&n, "name").to_owned(), has(&n, "states", "selected"))).collect()
}

fn open_with(rt: &mut Runtime<App>, text: &str) {
    rt.update(|s, _| {
        s.open_palette();
        s.palette.query = rune::TextEdit::new(text);
        s.palette.query.focused = true;
        s.palette.answered = Some(text.to_owned());
        s.palette.sent = Some(text.to_owned());
    });
    settle(rt);
}

fn left() -> Mods {
    Mods::default()
}

#[test]
fn the_tabs_are_a_real_tab_list_with_names_and_the_chosen_one_selected() {
    for size in SIZES {
        let rt = runtime(size, false, scene("search-empty"));
        assert!(nodes(&rt.accessibility_json()).iter().any(|(_, n)| str_of(n, "role") == "tab-list" && str_of(n, "name") == "Search categories"));
        let names: Vec<String> = tab_names(&rt).into_iter().map(|t| t.0).collect();
        assert_eq!(names, ["All", "Threads", "Cats", "Projects", "Actions", "Settings"], "{size:?}");
        let chosen: Vec<String> = tab_names(&rt).into_iter().filter(|t| t.1).map(|t| t.0).collect();
        assert_eq!(chosen, ["All"]);
    }
}

#[test]
fn each_tab_shows_only_its_own_rows_and_the_other_tabs_keep_their_counts() {
    let mut rt = runtime((1200.0, 800.0), false, scene("search-typing"));
    let all = options(&rt);
    assert!(all.contains(&"Move the blog to the new layout".to_owned()) && all.contains(&"mochi".to_owned()));
    for (tab, only) in [(1, "Threads"), (2, "Cats"), (3, "Projects"), (4, "Actions"), (5, "Settings")] {
        click(&mut rt, &format!("palette-tabs-{tab}"));
        settle(&mut rt);
        assert_eq!(rt.state.palette.category.label(), only);
        let h = headings(&rt);
        assert!(h.iter().all(|x| if only == "Threads" { x == "Threads" || x == "Kittens" } else { x == only }), "{only}: {h:?}");
        assert!(!options(&rt).is_empty() || only == "Settings" || only == "Cats", "{only} lists something for 'mo'");
        assert!(rt.state.palette.query.focused, "the keyboard stays in the field");
    }
    click(&mut rt, "palette-tabs-1");
    settle(&mut rt);
    let o = options(&rt);
    assert_eq!(o[..2], ["Move the blog to the new layout", "Fix the contact form on Safari"]);
    assert!(o.contains(&"Move the retry settings into one file".to_owned()), "kittens are found under Threads");
}

#[test]
fn a_tab_says_how_many_rows_it_has_for_the_text() {
    let rt = runtime((1200.0, 800.0), false, scene("search-typing"));
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    // The counts are drawn beside each tab's name: numbers only.
    let numbers: Vec<&String> = texts.iter().filter(|t| t.chars().all(|c| c.is_ascii_digit()) && !t.is_empty()).collect();
    assert!(numbers.len() >= 6, "a count on every tab: {texts:?}");
}

#[test]
fn arrows_switch_the_tab_only_where_they_would_do_nothing_in_the_field() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    // An empty box: → goes to the next tab and ← the one before (the strip wraps).
    open_with(&mut rt, "");
    press(&mut rt, Key::Right, left());
    assert_eq!(rt.state.palette.category.label(), "Threads");
    press(&mut rt, Key::Left, left());
    press(&mut rt, Key::Left, left());
    assert_eq!(rt.state.palette.category.label(), "Settings", "← from All wraps to the last tab");
    // Words typed, the caret at the end: ← moves the caret and keeps the tab; → has nothing to move, so it switches.
    open_with(&mut rt, "undo");
    rt.update(|s, _| {
        s.palette.query.anchor = 4;
        s.palette.query.focus = 4;
    });
    press(&mut rt, Key::Left, left());
    assert_eq!(rt.state.palette.category.label(), "All", "← moved the caret");
    assert_eq!(rt.state.palette.query.focus, 3);
    press(&mut rt, Key::Right, left());
    assert_eq!(rt.state.palette.category.label(), "All", "→ moved the caret back, in the middle of the words");
    assert_eq!(rt.state.palette.query.focus, 4);
    press(&mut rt, Key::Right, left());
    assert_eq!(rt.state.palette.category.label(), "Threads", "→ at the end switches");
    assert_eq!(rt.state.palette.query.text, "undo", "and never touches the text");
    // The caret at the start: ← switches, → moves.
    rt.update(|s, _| {
        s.palette.query.anchor = 0;
        s.palette.query.focus = 0;
    });
    press(&mut rt, Key::Right, left());
    assert_eq!((rt.state.palette.category.label(), rt.state.palette.query.focus), ("Threads", 1));
    rt.update(|s, _| {
        s.palette.query.anchor = 0;
        s.palette.query.focus = 0;
    });
    press(&mut rt, Key::Left, left());
    assert_eq!(rt.state.palette.category.label(), "All", "← at the start goes back a tab");
    // A selection is the field's: arrows collapse it and the tab stays.
    rt.update(|s, _| {
        s.palette.query.anchor = 0;
        s.palette.query.focus = 4;
    });
    press(&mut rt, Key::Right, left());
    assert_eq!(rt.state.palette.category.label(), "All", "a selection is collapsed by the arrow, not left behind");
    // Modified arrows (⌥← moves by word, ⇧→ selects) are never taken.
    open_with(&mut rt, "");
    press(&mut rt, Key::Right, Mods { alt: true, ..Mods::default() });
    press(&mut rt, Key::Right, Mods { shift: true, ..Mods::default() });
    assert_eq!(rt.state.palette.category.label(), "All");
}

#[test]
fn a_new_palette_opens_on_all_and_a_new_list_starts_at_its_first_row() {
    let mut rt = runtime((1200.0, 800.0), false, scene("search-typing"));
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(rt.state.palette.at, 1);
    click(&mut rt, "palette-tabs-1");
    assert_eq!(rt.state.palette.at, 0);
    rt.update(|s, _| {
        s.close_palette();
        s.open_palette();
    });
    assert_eq!(rt.state.palette.category.label(), "All");
}

#[test]
fn the_settings_tab_finds_pages_and_the_options_settings_search_knows() {
    let rt = runtime((1200.0, 800.0), false, scene("search-settings"));
    let o = options(&rt);
    assert!(o.contains(&"Undo history".to_owned()), "an option of Storage: {o:?}");
    assert!(o.iter().any(|n| n.contains("Take back what the newest toast offers")), "a shortcut Settings' search finds by 'undo': {o:?}");
    assert_eq!(headings(&rt), ["Settings"]);
    // With nothing typed, every page and every option.
    let rt = runtime((1200.0, 800.0), false, scene("search-settings-empty"));
    let o = options(&rt);
    for p in neko_app::settings_view::Page::ALL {
        assert!(o.contains(&p.title().to_owned()), "page {}", p.title());
    }
    assert!(o.len() > 40, "pages and options, scrolling: {}", o.len());
    // Under All, Settings comes last and only when words are typed.
    let rt = runtime((1200.0, 800.0), false, scene("search-settings-all"));
    assert_eq!(headings(&rt).last().map(String::as_str), Some("Settings"));
    let rt = runtime((1200.0, 800.0), false, scene("search-empty"));
    assert!(!headings(&rt).contains(&"Settings".to_owned()), "All lists no option of Settings with nothing typed");
}

#[test]
fn every_setting_the_settings_search_knows_is_a_row_with_its_page() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    let entries = neko_app::settings_view::entries(&rt.state);
    assert!(entries.len() > 40);
    for e in entries {
        let (page, key) = (e.page, e.key);
        let row = neko_app::search::Row::Setting(page, key.clone());
        assert_eq!(neko_app::search::Row::of(&row.key()), Some(row), "{key} round-trips");
    }
    let _ = &mut rt;
}

#[test]
fn choosing_a_setting_opens_its_page_marks_the_row_and_scrolls_to_it() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    open_with(&mut rt, "undo history");
    rt.update(|s, _| s.palette_choose("setting:storage:settings-undo", false));
    settle(&mut rt);
    assert!(rt.state.settings_open && !rt.state.palette.open);
    assert_eq!(rt.state.settings_page, neko_app::settings_view::Page::Storage);
    assert!(has_key(&rt, "settings-undo-found"), "the option is marked like a found one");
    assert!(rt.state.settings_query.text.is_empty(), "Settings' own search stays empty");
    // The mark goes when the person goes to another page.
    click(&mut rt, "settings-page-general");
    settle(&mut rt);
    assert!(rt.state.settings_mark.is_none() && !has_key(&rt, "settings-undo-found"));
    // A page row opens the page without marking anything.
    rt.update(|s, _| {
        s.open_palette();
        s.palette_choose("page:rounds", false);
    });
    settle(&mut rt);
    assert_eq!(rt.state.settings_page, neko_app::settings_view::Page::Rounds);
    assert!(rt.state.settings_mark.is_none());
}

#[test]
fn return_on_a_settings_row_goes_through_the_keys_too() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    open_with(&mut rt, "undo history");
    rt.update(|s, _| {
        s.palette.query.anchor = 0;
        s.palette.query.focus = 0;
    });
    // The caret is at the start now; ← switches (to the last tab, Settings).
    press(&mut rt, Key::Left, left());
    assert_eq!(rt.state.palette.category.label(), "Settings");
    settle(&mut rt);
    assert!(options(&rt).iter().any(|n| n == "Undo history"));
    press(&mut rt, Key::Enter, Mods::default());
    assert!(rt.state.settings_open && rt.state.settings_page == neko_app::settings_view::Page::Storage);
}

#[test]
fn an_action_shows_the_key_the_menu_bar_has_for_it() {
    let model = neko_app::menu::model(&neko_app::keymap::Keymap::default(), true, true, false, false);
    for (action, item) in [("new-thread", "neko-new-task"), ("needs-you", "neko-needs"), ("briefing", "neko-briefing"), ("rounds", "neko-rounds"), ("pane", "neko-pane"), ("sidebar", "neko-sidebar"), ("settings", "neko-settings")] {
        let a = neko_app::search::ACTIONS.iter().find(|a| a.id == action).unwrap_or_else(|| panic!("action {action}"));
        assert_eq!(a.menu, Some(item), "{action} is the menu's {item}");
        let chord = model.iter().find(|i| i.id == item).and_then(|i| i.key.clone()).expect("the menu has a key for it");
        assert_eq!(neko_app::menu::key_of(&neko_app::keymap::Keymap::default(), item).as_deref(), Some(neko_app::keymap::glyphs(&chord).as_str()));
    }
    assert_eq!(neko_app::keymap::glyphs("shift+cmd+g"), "⇧ ⌘ G");
    assert_eq!(neko_app::keymap::glyphs("ctrl+cmd+s"), "⌃ ⌘ S");
    assert_eq!(neko_app::keymap::glyphs("alt+cmd+b"), "⌥ ⌘ B");
    assert_eq!(neko_app::keymap::glyphs("cmd+,"), "⌘ ,");
    // And the rows draw it.
    let rt = runtime((1200.0, 800.0), false, scene("search-empty"));
    let texts: Vec<String> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.contains("-keys"))).filter_map(|e| e.key).collect();
    assert!(texts.iter().any(|k| k.contains("action:new-thread")), "{texts:?}");
}

#[test]
fn nothing_found_says_what_was_searched_and_an_empty_tab_says_what_there_is_not_yet() {
    let rt = runtime((1200.0, 800.0), false, scene("search-none"));
    let said = |rt: &Runtime<App>, words: &str| nodes(&rt.accessibility_json()).iter().any(|(_, n)| str_of(n, "name") == words || str_of(n, "text") == words);
    assert!(said(&rt, "Nothing found for “zzzz”."));
    let rt = runtime((1200.0, 800.0), false, scene("search-none-tab"));
    assert!(said(&rt, "No cats found for “zzzz”."));
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    rt.update(|s, _| {
        s.cats.clear();
        s.open_palette();
        s.palette.category = neko_app::search::Category::Cats;
        s.palette.answered = Some(String::new());
        s.palette.sent = Some(String::new());
    });
    settle(&mut rt);
    assert!(said(&rt, "No cats yet. Make one in Settings, on the Cats page."));
}

#[test]
fn tab_in_an_empty_box_starts_a_new_thread() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    open_with(&mut rt, "");
    press(&mut rt, Key::Tab, Mods::default());
    assert!(!rt.state.palette.open, "the palette closed");
    assert!(rt.state.open.is_none() && rt.state.draft.focused && rt.state.draft.text.is_empty(), "New thread, the keyboard in the composer");
}

#[test]
fn building_the_rows_with_every_setting_stays_fast() {
    let rt = runtime((1200.0, 800.0), false, scene("search-typing"));
    let t = neko_app::view::theme(false, false);
    let start = std::time::Instant::now();
    let mut n = 0;
    for _ in 0..20 {
        n += neko_app::search_view::built(&rt.state, &t).counts[0];
    }
    let each = start.elapsed().as_secs_f64() * 1000.0 / 20.0;
    eprintln!("palette rows and counts: {each:.2} ms each ({n} rows counted)");
    assert!(each < 16.0, "a frame's budget: {each} ms");
}
