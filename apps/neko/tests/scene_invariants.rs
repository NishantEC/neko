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

fn needs_you_counts_the_same_in_the_sidebar_the_list_and_its_heading(k: usize) {
    let mut checked = 0;
    let mut wrong = Vec::new();
    // The Sidebar lab's count is its fake data's, not the app's: its scenes are not the app's records.
    for &(name, scene) in shard(k).filter(|s| !s.0.starts_with("sidebar-lab")) {
        let mut rt = runtime((1200.0, 800.0), false, scene);
        let pill = text_of(&rt, "needs-you-count").and_then(|t| number_in(&t)).unwrap_or(0);
        // A suggestion (a cat an agent suggested) is listed and counted on the page, but not by the pill or the Dock: it is not a request.
        let state = rt.state.visible_needs().len();
        let urgent = rt.state.visible_needs().iter().filter(|i| !i.is_low()).count();
        if pill != urgent {
            wrong.push(format!("{name}: the sidebar's pill says {pill}, the app holds {urgent} waiting"));
        }
        if state == 0 {
            continue;
        }
        rt.update(|s, _| s.open_needs());
        settle(&mut rt);
        let items = rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("need-")) && e.role == "listitem").count();
        let heading = text_of(&rt, "needs-count").and_then(|t| number_in(&t));
        if items != state || heading != Some(state) {
            wrong.push(format!("{name}: the app holds {state} waiting, Inbox lists {items} and its heading says {heading:?}"));
        }
        checked += 1;
    }
    assert!(checked >= 1, "at least one scene has something waiting");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
scene_shards!(needs_you_counts_the_same_in_the_sidebar_the_list_and_its_heading);

fn the_changes_tab_badge_counts_the_files_the_card_and_overview_count(k: usize) {
    let mut checked = 0;
    let mut wrong = Vec::new();
    for &(name, scene) in shard(k) {
        let rt = runtime((1200.0, 800.0), false, scene);
        // Overview's figures say "N files" in their label; the tab says "Changes N" (generated files are in neither).
        let els = rt.elements();
        let files_of = |key: &str| els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).and_then(|e| e.label.clone()).and_then(|l| number_in(&l));
        // Once the branch holds commits the Overview splits "Committed" and "Not committed": together they are the thread's files.
        let figures = files_of("pane-changes-figures").or_else(|| files_of("pane-committed-figures").map(|c| c + files_of("pane-uncommitted-figures").unwrap_or(0)));
        let Some(figures) = figures else { continue };
        let badge = rt.state.pane_root().and_then(|root| neko_app::pane_view::changes_count(&rt.state, &root)).unwrap_or(0);
        if badge != figures {
            wrong.push(format!("{name}: Overview counts {figures} files, the tab says {badge:?}"));
        }
        checked += 1;
    }
    assert!(checked >= 3, "scenes with Overview figures were checked ({checked})");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
scene_shards!(the_changes_tab_badge_counts_the_files_the_card_and_overview_count);

/// "6 files changed, 13 lines added, 24 removed" (the Changes list's summary) as (files, added, removed).
fn list_figures(label: &str) -> Option<(usize, usize, usize)> {
    let mut parts = label.split(", ").map(number_in);
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// One scene's run card against its Changes list: `None` when the scene has no list and card to compare (nothing was checked), else
/// what disagrees.
fn run_card_against_the_changes_list(name: &str, scene: fn(&mut neko_app::state::App)) -> Option<Vec<String>> {
    let mut wrong = Vec::new();
    let rt = runtime((1200.0, 800.0), false, scene);
    let els = rt.elements();
    let label_of = |key: &str| els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).and_then(|e| e.label.clone());
    let list = label_of("changes-summary").and_then(|l| list_figures(&l))?;
    // The Uncommitted list is not what any run changed: it has no run card to agree with.
    if rt.state.review.as_ref().is_some_and(|r| r.source == neko_protocol::DiffSource::Uncommitted) {
        return None;
    }
    let wanted = rt.state.review.as_ref().and_then(|r| (r.source == neko_protocol::DiffSource::Run).then(|| r.run.clone()).flatten());
    // Run cards: `run-<id>` with the words "Changed N files" and `run-<id>-facts` with "A lines added, R removed".
    let cards: Vec<String> = els
        .iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key.as_deref())
        .filter(|k| k.starts_with("run-") && !k[4..].contains('-'))
        .filter(|k| label_of(k).is_some_and(|l| l.starts_with("Changed ")))
        .map(str::to_owned)
        .collect();
    let card = match &wanted {
        Some(run) => cards.iter().find(|k| **k == format!("run-{}", run.0)),
        None if cards.len() == 1 => cards.first(),
        None => None,
    }?;
    let files = label_of(card).and_then(|l| l.strip_prefix("Changed ").and_then(number_in));
    let facts = label_of(&format!("{card}-facts")).and_then(|l| {
        let mut p = l.split(", ").map(number_in);
        Some((p.next()??, p.next()??))
    });
    if files != Some(list.0) || facts != Some((list.1, list.2)) {
        wrong.push(format!("{name}: the run card says {files:?} files {facts:?}, the Changes list says {list:?}"));
    }
    Some(wrong)
}

fn the_run_card_counts_the_files_the_changes_list_shows(k: usize) {
    let wrong: Vec<String> = shard(k).filter_map(|&(name, scene)| run_card_against_the_changes_list(name, scene)).flatten().collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
scene_shards!(the_run_card_counts_the_files_the_changes_list_shows);

/// The sweep above must not pass by checking nothing: these scenes have a run card and a Changes list, so each is compared (the
/// sweep used to ask for two such scenes among all of them; a shard cannot see the others, so the scenes are named).
#[test]
fn the_run_card_sweep_compares_the_scenes_that_have_both() {
    for name in ["review", "review-open"] {
        let scene = scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1;
        let wrong = run_card_against_the_changes_list(name, scene);
        assert!(wrong.is_some(), "{name} has a run card and a Changes list and was checked");
    }
}

/// A suggestion (a cat an agent suggested) is not a request: it never makes its thread "Needs you" (the row keeps its own state and
/// mark) and never counts in its project's header (docs/knowledge/cats.md, "The card": never counted on the sidebar).
/// One scene's threads that hold a suggestion alone: how many there were (nothing checked when none), and what is wrong with them.
fn suggestions_alone(name: &str, scene: fn(&mut neko_app::state::App)) -> (usize, Vec<String>) {
    let (mut checked, mut wrong) = (0, Vec::new());
    let rt = runtime((1200.0, 800.0), false, scene);
    let needs = rt.state.visible_needs();
    for low in needs.iter().filter(|i| i.is_low()) {
        if needs.iter().any(|i| !i.is_low() && (i.task == low.task || i.workspace == low.workspace)) {
            continue;
        }
        let Some(task) = rt.state.tasks.iter().find(|t| t.id == low.task) else { continue };
        checked += 1;
        let d = rt.state.thread_described(task);
        if d.state == neko_protocol::status::State::NeedsYou {
            wrong.push(format!("{name}: the thread with only a suggestion says {:?}", d.line()));
        }
        let head = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(&format!("ws-{}", low.workspace)));
        if let Some(said) = head.and_then(|e| e.description).filter(|d| d.contains("need")) {
            wrong.push(format!("{name}: the project's header says {said:?} for a suggestion alone"));
        }
    }
    (checked, wrong)
}

fn a_suggestion_never_makes_a_thread_or_its_project_need_you(k: usize) {
    let wrong: Vec<String> = shard(k).flat_map(|&(name, scene)| suggestions_alone(name, scene).1).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
scene_shards!(a_suggestion_never_makes_a_thread_or_its_project_need_you);

/// The sweep above must not pass by checking nothing: this scene has a suggestion alone in its thread (the sweep used to ask for one
/// such scene among all of them; a shard cannot see the others, so the scene is named).
#[test]
fn the_suggestion_sweep_checks_the_scene_that_has_a_suggestion_alone() {
    let scene = scenes().iter().find(|s| s.0 == "cat-suggested-needs").expect("the cat-suggested-needs scene").1;
    let (checked, wrong) = suggestions_alone("cat-suggested-needs", scene);
    assert!(checked >= 1, "a scene with a suggestion alone was checked");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
