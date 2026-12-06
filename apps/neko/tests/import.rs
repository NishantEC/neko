//! Import from Claude Code in the app (docs/knowledge/import.md): the sheet's ticks and counts, the quiet offer and its dismissal, the
//! imported thread's mark and the run cards' words, and the two other ways in (File menu, ⌘K). No daemon: what is pressed is the
//! window's own state; the daemon's side is `crates/neko-daemon/tests/import.rs`.

mod support;
use neko_app::state::App;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text.clone()).collect()
}

fn keyed(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label.clone())
}

#[test]
fn the_sheet_ticks_the_last_seven_days_and_counts_what_is_ticked() {
    for (size, dark) in [((1200.0, 800.0), false), ((1200.0, 800.0), true), ((760.0, 560.0), false)] {
        let mut rt = runtime(size, dark, scene("import-sheet"));
        let t = texts(&rt);
        assert!(t.iter().any(|x| x == "3 of 5 selected"), "{t:?}");
        assert!(t.iter().any(|x| x == "Import 3 sessions"), "{t:?}");
        // Three from this week are ticked, the older ones and the one already in Neko are not.
        let ticked: Vec<bool> = ["0a1", "0a2", "0a3", "0a4", "0a5", "0a6"].iter().map(|id| rt.state.import.as_ref().unwrap().ticked.contains(*id)).collect();
        assert_eq!(ticked, [true, true, false, true, false, false]);
        assert!(label_of(&rt, "import-session-0a3").unwrap().contains("Already imported"));

        // At the smallest size the older rows are scrolled out of the body: the presses are tried where they are in view.
        if size.1 < 800.0 {
            continue;
        }
        // A press ticks an older one; the count follows.
        click(&mut rt, "import-session-0a5");
        settle(&mut rt);
        assert!(texts(&rt).iter().any(|x| x == "Import 4 sessions"));
        // The one already imported cannot be ticked.
        click(&mut rt, "import-session-0a3");
        settle(&mut rt);
        assert!(texts(&rt).iter().any(|x| x == "Import 4 sessions"));
        // None, then Select all (only what can still come in).
        click(&mut rt, "import-none-btn");
        settle(&mut rt);
        assert!(texts(&rt).iter().any(|x| x == "0 of 5 selected"));
        click(&mut rt, "import-all");
        settle(&mut rt);
        assert!(texts(&rt).iter().any(|x| x == "5 of 5 selected"), "{:?}", texts(&rt));
        assert!(texts(&rt).iter().any(|x| x == "Import 5 sessions"));
    }
}

#[test]
fn the_sheet_says_what_it_reads_and_what_it_will_not() {
    let rt = runtime((1200.0, 800.0), false, scene("import-sheet"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x.contains("only from its folder") && x.contains("never changes them") && x.contains("Nothing leaves your Mac")), "{t:?}");
    assert!(t.iter().any(|x| x == "Reading ~/acme-api"), "{t:?}");
    assert!(keyed(&rt, "import-other-folder"), "a folder can be picked by the person");

    let rt = runtime((1200.0, 800.0), false, scene("import-sheet-other-folder"));
    assert!(keyed(&rt, "import-own-folder"), "and the project's own folder comes back with one press");
    let rt = runtime((1200.0, 800.0), false, scene("import-sheet-empty"));
    assert!(texts(&rt).iter().any(|x| x.starts_with("Claude Code kept no sessions for this project's folder")));
    let rt = runtime((1200.0, 800.0), false, scene("import-sheet-no-project"));
    assert!(texts(&rt).iter().any(|x| x.starts_with("Add the project's folder to Neko first")));
    assert!(keyed(&rt, "import-add-project"));
}

#[test]
fn the_offer_shows_in_an_empty_neko_and_an_empty_project_and_is_gone_for_good_once_dismissed() {
    let mut rt = runtime((1200.0, 800.0), false, scene("new-thread"));
    assert!(texts(&rt).iter().any(|x| x == "Bring in your Claude Code sessions"), "an empty Neko: {:?}", texts(&rt));
    let rt2 = runtime((1200.0, 800.0), false, scene("import-offer-new-thread"));
    assert!(texts(&rt2).iter().any(|x| x == "Bring in your Claude Code sessions for this project"));
    let rt3 = runtime((1200.0, 800.0), false, scene("import-offer-project"));
    assert!(texts(&rt3).iter().any(|x| x == "Bring in your Claude Code sessions for this project"), "a project with no threads");

    // A project that has threads is not offered it.
    let busy = runtime((1200.0, 800.0), false, scene("tasks-home"));
    assert!(!keyed(&busy, "import-offer"));

    click(&mut rt, "import-offer-dismiss");
    settle(&mut rt);
    assert!(!keyed(&rt, "import-offer"), "dismissed");
    assert!(rt.state.import_offer_dismissed);
    // Not on the project page either, nor after the sheet is opened and closed.
    rt.update(|s, _| {
        s.open_import();
        s.close_import();
        s.project_open = Some("ws_acme".into());
    });
    settle(&mut rt);
    assert!(!rt.state.import_offer_here() && !rt.state.import_offer_in("ws_acme"));
}

#[test]
fn the_offer_opens_the_sheet_and_nothing_is_asked_before_it() {
    let mut rt = runtime((1200.0, 800.0), false, scene("import-offer-new-thread"));
    assert!(rt.state.import.is_none(), "no sheet, so no request: nothing is read at start");
    click(&mut rt, "import-offer-open");
    settle(&mut rt);
    assert!(rt.state.import.is_some());
    assert!(keyed(&rt, "import-go"));
    assert!(!keyed(&rt, "import-offer"), "the offer steps aside while the sheet is open");
}

#[test]
fn an_imported_thread_wears_its_mark_and_its_run_cards_say_there_is_no_undo() {
    let rt = runtime((1200.0, 800.0), false, scene("import-thread"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x.starts_with("Imported from Claude Code \u{b7} ")), "{t:?}");
    let undo: Vec<&String> = t.iter().filter(|x| x.starts_with("Undo is not available for this run: it was run in Claude Code")).collect();
    assert_eq!(undo.len(), 1, "the thread says it once, under its first run, not under every run: {t:?}");
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.contains("undo-button"))), "and offers no Undo");
}

#[test]
fn the_file_menu_and_search_both_offer_it() {
    let items = neko_app::menu::model(&neko_app::keymap::Keymap::default(), true, false, false, false);
    let item = items.iter().find(|i| i.id == "neko-import").expect("a File item");
    assert_eq!((item.menu, item.title, item.key.clone()), (Some("File"), "Import from Claude Code\u{2026}", None));
    let a = neko_app::search::ACTIONS.iter().find(|a| a.id == "import").expect("an action");
    assert_eq!(a.menu, Some("neko-import"));
    assert!(a.label.contains("Claude Code"));
    // Choosing it opens the sheet and closes the palette.
    let mut rt = runtime((1200.0, 800.0), false, scene("new-thread"));
    rt.update(|s, _| {
        s.toggle_palette();
        s.palette_choose("action:import", false);
    });
    settle(&mut rt);
    assert!(rt.state.import.is_some() && !rt.state.palette.open);
}
