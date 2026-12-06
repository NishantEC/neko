//! Committing and landing in the app (docs/knowledge/commit.md), on scenes: Commit… on the newest run's card and in the Overview, the
//! commit sheet (message, files, a hook's words), the commit as a card line of its own, every Undo button agreeing about which run is
//! newest, and the landing line with Undo or "Revert on main". The daemon's side is `crates/neko-daemon/tests/commit.rs` and `land.rs`.

mod support;
use neko_app::state::{App, Confirm};
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn on(name: &str) -> Runtime<App> {
    runtime((1280.0, 800.0), false, scene(name))
}

/// A frame later than a dialog's fade, so what it says can be read.
fn arrive(rt: &mut Runtime<App>) {
    rt.frame(0.3);
    settle(rt);
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| e.opacity > 0.0).filter_map(|e| e.text).collect()
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    texts(rt).iter().any(|t| t.contains(words))
}

#[test]
fn commit_is_offered_on_the_newest_card_and_in_the_overview_and_opens_the_sheet() {
    let mut rt = on("commit-offer");
    assert!(has_key(&rt, "run-run_1-commit") && has_key(&rt, "overview-commit"));
    assert!(!has_key(&rt, "commit-go"), "no sheet until it is asked for");
    click(&mut rt, "run-run_1-commit");
    arrive(&mut rt);
    assert!(has_key(&rt, "commit-message") && has_key(&rt, "commit-go") && has_key(&rt, "commit-files"));
    assert_eq!(rt.state.ship.sheet.as_ref().map(|s| s.edit.text.clone()).as_deref(), Some("Fix login"), "the suggested message, from the title");
    assert!(says(&rt, "2 files go in") && says(&rt, "src/auth.rs") && says(&rt, "2 generated files stay out."));
    assert!(!says(&rt, "Commit on"), "a branch Neko made needs no naming");
    click(&mut rt, "commit-cancel");
    assert!(rt.state.ship.sheet.is_none());
    arrive(&mut rt);
    // The Overview's button opens the same sheet.
    click(&mut rt, "overview-commit");
    arrive(&mut rt);
    assert!(has_key(&rt, "commit-go"));
}

#[test]
fn an_empty_message_cannot_be_committed_and_a_hooks_words_stay_in_the_sheet() {
    let mut rt = on("commit-sheet");
    rt.update(|s, _| {
        if let Some(sheet) = &mut s.ship.sheet {
            sheet.edit = rune::TextEdit::new("   ");
        }
    });
    settle(&mut rt);
    click(&mut rt, "commit-go");
    assert!(rt.state.ship.sheet.as_ref().is_some_and(|s| !s.busy), "nothing is sent for an empty message");
    let rt = on("commit-sheet-hook");
    assert!(has_key(&rt, "commit-error") && says(&rt, "lint: src/auth.rs has no docstring"), "git's and the hook's own words");
}

#[test]
fn on_the_persons_own_branch_the_sheet_names_it() {
    let rt = on("commit-sheet-own-branch");
    assert!(says(&rt, "Commit on main?") && says(&rt, "Commit on main"), "the question and the button name the branch");
    assert!(says(&rt, "your own branch"));
}

#[test]
fn after_a_commit_it_is_a_line_of_its_own_and_every_undo_names_the_same_run() {
    let mut rt = on("commit-done");
    assert!(says(&rt, "Committed a1cfcc7 \u{b7} Fix login"), "the commit's own line");
    assert!(!has_key(&rt, "run-run_1-commit") && !has_key(&rt, "run-run_2-commit") && !has_key(&rt, "overview-commit"), "nothing is left to commit");
    assert!(says(&rt, "Undo the newer run first"), "the first card says why its Undo waits");
    // The older card's Undo does nothing; the commit's own and the Overview's ask about the same run.
    click(&mut rt, "run-run_1-undo");
    assert!(rt.state.confirm.is_none() && rt.state.ship.sheet.is_none(), "the older run's Undo is off");
    click(&mut rt, "run-run_2-undo");
    let first = rt.state.confirm.clone();
    assert!(matches!(&first, Some(Confirm::UndoCommits { run, .. }) if run.0 == "run_2"), "{first:?}");
    rt.update(|s, _| s.confirm = None);
    settle(&mut rt);
    click(&mut rt, "overview-undo");
    assert_eq!(rt.state.confirm, first, "the Overview's Undo is the same press");
}

#[test]
fn a_landing_is_a_line_with_undo_and_the_overview_says_landed() {
    let mut rt = on("landed");
    assert!(says(&rt, "Squashed into main as 3f2c1ab"), "{:?}", texts(&rt));
    assert!(has_key(&rt, "overview-landed") && says(&rt, "Landed in main"));
    assert!(!has_key(&rt, "overview-land-squash"), "the Land row is gone until the branch has new commits");
    click(&mut rt, "landed-90-undo");
    let asked = rt.state.confirm.clone();
    assert!(matches!(&asked, Some(Confirm::UndoLand { kind: neko_protocol::land::LandUndoKind::Reset, base, .. }) if base == "main"), "{asked:?}");
    arrive(&mut rt);
    assert!(says(&rt, "Move main back to before this landing?"), "the question names main");
    let merged = on("landed-merged");
    assert!(says(&merged, "Merged into main as 3f2c1ab"));
}

/// A landing on a big repository: the Overview the pane holds is from before it and the new one is seconds away. The landing line
/// arriving is enough to stop offering the Land row and to say "Landed in main", with no round trip.
#[test]
fn a_landing_arriving_stops_the_stale_overview_offering_the_land_row_again() {
    let mut rt = on("landed");
    let (root, part) = {
        let root = rt.state.open.clone().expect("a thread");
        let part = rt.state.book().unwrap().parts.iter().find(|p| matches!(p.body, neko_protocol::PartBody::Landed { .. })).cloned().expect("the landing line");
        (root, part)
    };
    // Back to what the pane held before the landing: a Land row, nothing landed, and nothing known of what Undo can do.
    rt.update(|s, _| {
        let o = s.pane.overview.get_mut(&root).expect("an overview");
        o.landed = None;
        o.land = Some(neko_protocol::Land { task: root.clone(), branch: "neko/4f2a".into(), base: "main".into(), ahead: 1, conflicts: vec![], why: None });
    });
    arrive(&mut rt);
    assert!(has_key(&rt, "overview-land-squash"), "before the landing arrives the row is offered");
    rt.update(|s, _| s.change(neko_protocol::Change::PartChanged { part: part.clone() }));
    arrive(&mut rt);
    assert!(!has_key(&rt, "overview-land-squash") && has_key(&rt, "overview-landed") && says(&rt, "Landed in main"), "{:?}", texts(&rt));
    assert!(rt.state.pane.stale.contains(&root), "and the Overview is asked again");
}

#[test]
fn once_main_has_moved_the_button_says_revert_on_main_and_when_it_cannot_there_is_none() {
    let mut rt = on("landed-moved");
    assert!(says(&rt, "Revert on main"));
    click(&mut rt, "landed-90-undo");
    arrive(&mut rt);
    assert!(says(&rt, "Revert this landing on main?") && says(&rt, "adds one new commit on main"));
    let blocked = on("landed-blocked");
    assert!(!has_key(&blocked, "landed-90-undo"), "no button where it cannot be done safely");
    assert!(says(&blocked, "not committed in your checkout"), "and the line says why");
    for name in ["landed-undone", "landed-reverted"] {
        let rt = on(name);
        assert!(!has_key(&rt, "landed-90-undo"), "{name}: a line that was taken back has no Undo");
        assert!(!has_key(&rt, "overview-landed"), "{name}: not landed any more");
        assert!(has_key(&rt, "overview-land-squash"), "{name}: the Land row is back");
    }
    assert!(says(&on("landed-undone"), "undone, main is back at 9d0e4aa"));
    assert!(says(&on("landed-reverted"), "reverted on main as 77aa1bc"));
}

#[test]
fn in_the_landed_state_neko_s_commit_is_only_its_line_the_overview_splits_committed_and_the_landing_owns_undo() {
    let mut rt = on("landed");
    // 1. Neko's commit is not Claude's work: one "Worked for" (the first run), and the commit is its line alone.
    let worked = texts(&rt).iter().filter(|t| t.starts_with("Worked for")).count();
    assert_eq!(worked, 1, "{:?}", texts(&rt));
    assert!(says(&rt, "Committed a1cfcc7 \u{b7} Fix login"));
    // 2. Overview: Landed in main heads Committed on neko/…, not the loose figures of an uncommitted change.
    assert!(has_key(&rt, "overview-landed") && has_key(&rt, "pane-committed") && says(&rt, "Committed on neko/4f2a"));
    assert!(!has_key(&rt, "pane-changes-figures"), "the files are committed and in main, not loose");
    assert!(says(&rt, "Not committed") && says(&rt, "2 generated files"));
    // 3. The Overview's Undo is the landing's, with the same question; the commit's own is off and says why.
    assert!(!has_key(&rt, "overview-undo") && has_key(&rt, "overview-undo-land"));
    assert!(says(&rt, "Undo the landing first."));
    click(&mut rt, "run-run_2-undo");
    assert!(rt.state.confirm.is_none(), "the commit's Undo is off while it is landed");
    click(&mut rt, "overview-undo-land");
    let from_overview = rt.state.confirm.clone();
    assert!(matches!(&from_overview, Some(Confirm::UndoLand { .. })), "{from_overview:?}");
    rt.update(|s, _| s.confirm = None);
    settle(&mut rt);
    click(&mut rt, "landed-90-undo");
    assert_eq!(rt.state.confirm, from_overview, "the line's Undo and the Overview's are the same press");
}

#[test]
fn once_main_moved_the_overview_offers_revert_on_main_too() {
    let rt = on("landed-moved");
    assert!(says(&rt, "Revert on main") && has_key(&rt, "overview-undo-land") && !has_key(&rt, "overview-undo"));
    let undone = on("landed-undone");
    assert!(has_key(&undone, "overview-undo") && !has_key(&undone, "overview-undo-land"), "an undone landing hands Undo back to the commit");
}

fn is_off(rt: &Runtime<App>, key: &str) -> bool {
    nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "key") == key).unwrap_or_else(|| panic!("{key} is not in the tree")).get("states").and_then(|s| s.as_array()).is_some_and(|s| s.iter().any(|x| x == "disabled"))
}

/// Right after a landing the daemon's undo offers are seconds away: the Undo shows off with the reason "Checking…", never a silent
/// grey button; once the offers arrive it is Undo, on.
#[test]
fn an_undo_whose_offers_are_not_known_yet_says_checking_and_turns_on_when_they_arrive() {
    let mut rt = on("landed");
    let root = rt.state.open.clone().expect("a thread");
    let known = rt.state.ship.landed.get(&root).cloned().expect("offers in the scene");
    assert!(!is_off(&rt, "landed-90-undo") && !is_off(&rt, "overview-undo-land"));
    assert!(!says(&rt, "Checking\u{2026}"));
    rt.update(|s, _| {
        s.ship.landed.remove(&root);
        s.ship_changed(&root);
    });
    arrive(&mut rt);
    assert!(is_off(&rt, "landed-90-undo"), "the card's Undo is off while the offers are asked");
    assert!(is_off(&rt, "overview-undo-land"), "and so is the Overview's");
    assert!(says(&rt, "Checking\u{2026}"), "{:?}", texts(&rt));
    assert!(has_key(&rt, "pane-changes-checking") && has_key(&rt, "landed-90-why"));
    rt.update(|s, _| {
        s.ship.landed.insert(root.clone(), known);
    });
    arrive(&mut rt);
    assert!(!is_off(&rt, "landed-90-undo") && !is_off(&rt, "overview-undo-land"));
    assert!(!says(&rt, "Checking\u{2026}"));
}

/// The Overview tells one truth about what is committed: "Committed on …" and "Not committed" appear together only when both are so.
/// When everything is committed it says only that; when nothing is, it says no "Committed" at all; and it never says "nothing".
#[test]
fn the_overview_says_committed_and_not_committed_only_when_both_are_true() {
    let mut rt = on("landed");
    let root = rt.state.open.clone().expect("a thread");
    let loose = neko_protocol::Changes { files: 1, added: 3, removed: 1, generated: 0 };
    let files = |rt: &Runtime<App>| (has_key(rt, "pane-committed"), says(rt, "Not committed"), says(rt, "Committed on"));
    // Both: the branch holds commits and one file is still loose.
    rt.update(|s, _| {
        let o = s.pane.overview.get_mut(&root).expect("an overview");
        o.uncommitted = Some(loose);
    });
    arrive(&mut rt);
    assert_eq!(files(&rt), (true, true, true), "both: {:?}", texts(&rt));
    // Committed only: everything is committed, and the Overview says only that.
    rt.update(|s, _| {
        let o = s.pane.overview.get_mut(&root).expect("an overview");
        o.uncommitted = Some(neko_protocol::Changes::default());
        o.uncommitted_files.clear();
    });
    arrive(&mut rt);
    assert_eq!(files(&rt), (true, false, true), "committed only: {:?}", texts(&rt));
    assert!(!says(&rt, "nothing"), "{:?}", texts(&rt));
    // Uncommitted only (no commits on the branch): the loose figures, and no "Committed".
    rt.update(|s, _| {
        let o = s.pane.overview.get_mut(&root).expect("an overview");
        o.committed = None;
    });
    arrive(&mut rt);
    assert_eq!(files(&rt), (false, false, false), "uncommitted only: {:?}", texts(&rt));
    assert!(has_key(&rt, "pane-changes-figures"), "the loose figures are what it says: {:?}", texts(&rt));
    // No changes at all: neither line.
    rt.update(|s, _| {
        let o = s.pane.overview.get_mut(&root).expect("an overview");
        o.changes = None;
    });
    arrive(&mut rt);
    assert_eq!(files(&rt), (false, false, false), "no changes: {:?}", texts(&rt));
}
