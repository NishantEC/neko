//! Scene invariants: what the app counts in one place it counts the same in every other, in every scene (placeholder data, as
//! `scripts/snap.sh` renders them). A count that is right on its own can still disagree with the list it counts.

mod support;
use neko_app::state::App;
use rune::Runtime;
use support::*;

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

fn number_in(words: &str) -> Option<usize> {
    words.split_whitespace().next().and_then(|w| w.parse().ok())
}

#[test]
fn needs_you_counts_the_same_in_the_sidebar_the_list_and_its_heading() {
    let mut checked = 0;
    let mut wrong = Vec::new();
    for &(name, scene) in scenes() {
        let mut rt = runtime((1200.0, 800.0), false, scene);
        let pill = text_of(&rt, "needs-you-count").and_then(|t| number_in(&t)).unwrap_or(0);
        let state = rt.state.visible_needs().len();
        if pill != state {
            wrong.push(format!("{name}: the sidebar's pill says {pill}, the app holds {state} waiting"));
        }
        if state == 0 {
            continue;
        }
        rt.update(|s, _| s.open_needs());
        settle(&mut rt);
        let items = rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("need-")) && e.role == "listitem").count();
        let heading = text_of(&rt, "needs-count").and_then(|t| number_in(&t));
        if items != pill || heading != Some(pill) {
            wrong.push(format!("{name}: the sidebar says {pill} waiting, Needs you lists {items} and its heading says {heading:?}"));
        }
        checked += 1;
    }
    assert!(checked >= 1, "at least one scene has something waiting");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_changes_tab_badge_counts_the_files_the_card_and_overview_count() {
    let mut checked = 0;
    let mut wrong = Vec::new();
    for &(name, scene) in scenes() {
        let rt = runtime((1200.0, 800.0), false, scene);
        // Overview's figures say "N files" in their label; the tab says "Changes N" (generated files are in neither).
        let figures = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("pane-changes-figures")).and_then(|e| e.label).and_then(|l| number_in(&l));
        let Some(figures) = figures else { continue };
        let badge = rt.state.pane_root().and_then(|root| neko_app::pane_view::changes_count(&rt.state, &root));
        if badge != Some(figures) {
            wrong.push(format!("{name}: Overview counts {figures} files, the tab says {badge:?}"));
        }
        checked += 1;
    }
    assert!(checked >= 3, "scenes with Overview figures were checked ({checked})");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
