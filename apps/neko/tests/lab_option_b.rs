//! Option B of the Sidebar lab ("Project cards", `sidebar_lab/option_b.rs`): every state draws, the folds fold, a row selects in the
//! lab only, section headers start at the icons' x (Filipiuk's rule), the presets hold up, and nothing reaches the daemon.

mod support;
use neko_app::sidebar_lab::option_b::{self, CARD_ROWS, ICON_X, RECENT_ROWS};
use neko_app::sidebar_lab::{Lab, Preset, ThreadState};
use neko_app::state::App;
use rune::Runtime;
use support::runtime;

thread_local!(static NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) });

/// A few frames a quarter of a second apart, so a card that comes in or goes has finished moving before the next press.
fn settle(rt: &mut Runtime<App>) {
    for _ in 0..5 {
        let t = NOW.with(|n| {
            n.set(n.get() + 0.25);
            n.get()
        });
        rt.frame(t);
    }
}

fn click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn has(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

fn lab(rt: &Runtime<App>) -> &Lab {
    rt.state.lab.as_deref().expect("the lab is open")
}

fn is_row(k: &str) -> bool {
    k.strip_prefix("lab-t-").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// The thread rows drawn in a card or Recent (keyed `lab-t-<n>`).
fn rows(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key.filter(|k| is_row(k))).collect()
}

/// The rows drawn in one project's card.
fn card_rows(rt: &Runtime<App>, project: &str) -> usize {
    let list = format!("lab-project:{project}-list");
    rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(is_row) && e.path.contains(&list)).count()
}

fn power(dark: bool, size: (f32, f32)) -> Runtime<App> {
    runtime(size, dark, |s| option_b::scene(s, Preset::Power))
}

/// What the real sidebar draws from: the daemon's records.
fn real(s: &App) -> String {
    format!("{:?}|{:?}|{:?}|{:?}", s.tasks, s.workspaces, s.cats, s.open)
}

#[test]
fn every_state_draws_in_light_and_dark() {
    for dark in [false, true] {
        let rt = power(dark, (1280.0, 800.0));
        let l = lab(&rt);
        for key in ["lab-b-home", "lab-b-needs-you", "lab-b-needs-you-dot", "lab-b-briefing", "lab-b-briefing-dot", "lab-b-filter", "lab-b-new", "lab-b-cats-strip", "lab-b-cards", "lab-b-quiet", "lab-b-snoozed", "lab-b-settled", "lab-b-recent", "lab-b-workspace"] {
            assert!(has(&rt, key), "{key} draws (dark={dark})");
        }
        // A face for every cat, each in its state.
        for c in &l.data.cats {
            assert!(has(&rt, &format!("lab-b-cat-{}", c.id)), "{} has a face", c.name);
        }
        let drawn = rows(&rt);
        let by_id = |k: &str| l.data.threads.iter().find(|t| format!("lab-{}", t.id) == k).unwrap();
        let shown: Vec<_> = drawn.iter().map(|k| by_id(k)).collect();
        for st in [ThreadState::NeedsYou, ThreadState::Failed, ThreadState::Working, ThreadState::Done] {
            assert!(shown.iter().any(|t| t.state == st), "a {st:?} row draws (dark={dark})");
        }
        assert!(shown.iter().any(|t| t.unread) && drawn.iter().any(|k| has(&rt, &format!("{k}-unread"))), "an unread dot draws");
        assert!(shown.iter().any(|t| t.pr.is_some()), "a row with a pull request draws");
        assert!(shown.iter().any(|t| t.kittens > 0), "a row with kittens draws");
        // Snoozed and settled threads are out of the cards and Recent, counted in the quiet line.
        assert!(shown.iter().all(|t| Lab::active(t)), "no snoozed or settled thread is a row");
        let words = |k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).and_then(|e| e.label).unwrap_or_default();
        assert_eq!(words("lab-b-snoozed"), format!("{} snoozed", l.counts.snoozed));
        assert_eq!(words("lab-b-settled"), format!("{} settled", l.counts.settled));
        // A card shows three rows; Recent six, none of them already in a card.
        for p in &l.data.projects {
            let card = card_rows(&rt, &p.id);
            assert!(card <= CARD_ROWS, "{} shows at most {CARD_ROWS} rows", p.name);
        }
        let mut uniq = drawn.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), drawn.len(), "a thread is one row");
        assert!(drawn.len() <= l.data.projects.len() * CARD_ROWS + RECENT_ROWS);
        assert!(has(&rt, "lab-project:acme-api") && has(&rt, "lab-b-more-acme-api"), "a card has its header and its 'and N more'");
    }
}

#[test]
fn section_headers_start_at_the_icons_x() {
    for size in [(1280.0, 800.0), (760.0, 560.0)] {
        let mut rt = runtime((size.0, 2400.0), false, |s| option_b::scene(s, Preset::Power));
        settle(&mut rt);
        let card = rect(&rt, "sidebar")[0];
        let x = card + ICON_X;
        let at = |k: &str| rect(&rt, k)[0];
        let ring = neko_app::faces::ringed(28.0);
        let first_cat = lab(&rt).data.cats[0].id.clone();
        let first_row = rows(&rt)[0].clone();
        for (what, got) in [
            ("Home", at("lab-b-home")),
            ("a card's folder", at("lab-project:acme-api-icon")),
            ("a row's lead", at(&format!("{first_row}-lead"))),
            ("the quiet line's icon", at("lab-b-snoozed-icon")),
            ("Recent", at("lab-b-recent-heading")),
            ("the foot's mark", at("lab-b-mark")),
            ("the first face", at(&format!("lab-b-cat-{first_cat}")) + (ring - 28.0) / 2.0),
        ] {
            assert!((got - x).abs() < 0.5, "{what} starts at {got}, the icons at {x} (window {size:?})");
        }
        // The washes reach past the icons: a row's left edge is 8 points further left.
        let row_x = rect(&rt, &first_row)[0];
        assert!((x - row_x - 8.0).abs() < 0.5, "the row's wash starts 8 points before the icons ({row_x} vs {x})");
    }
}

#[test]
fn cards_fold_and_open_more_and_recent_folds() {
    let mut rt = power(false, (1280.0, 2400.0));
    let before = rows(&rt).len();
    click(&mut rt, "lab-project:acme-api");
    assert!(lab(&rt).is_folded("project:acme-api", false), "pressing the header folds the card");
    assert!(!has(&rt, "lab-project:acme-api-list"), "a folded card shows no rows");
    click(&mut rt, "lab-project:acme-api");
    assert!(has(&rt, "lab-project:acme-api-list"), "and opens again");
    // "and N more" opens the rest of the card; Show fewer puts it back.
    let active = lab(&rt).threads_in(0).filter(|t| Lab::active(t)).count();
    click(&mut rt, "lab-b-more-acme-api");
    let n = card_rows(&rt, "acme-api");
    assert_eq!(n, active.min(25), "the card shows all its active threads");
    click(&mut rt, "lab-b-more-acme-api");
    assert_eq!(rows(&rt).len(), before, "Show fewer brings back three");
    click(&mut rt, "lab-b-recent-head");
    assert!(!has(&rt, "lab-b-recent-list"), "Recent folds");
    click(&mut rt, "lab-b-recent-head");
    assert!(has(&rt, "lab-b-recent-list"));
    // A face opens its cat's clowder as a card; its × puts it away.
    let cat = lab(&rt).data.cats[0].id.clone();
    click(&mut rt, &format!("lab-b-cat-{cat}"));
    assert!(has(&rt, &format!("lab-b-clowder-{cat}")), "the clowder opens");
    assert_eq!(lab(&rt).selected.as_deref(), Some(format!("cat:{cat}").as_str()));
    click(&mut rt, &format!("lab-b-clowder-{cat}-close"));
    assert!(!has(&rt, &format!("lab-b-clowder-{cat}")), "and closes");
    // The filter keeps only what needs a look.
    click(&mut rt, "lab-b-filter");
    assert!(has(&rt, "lab-b-filter-line"));
    let l = lab(&rt);
    for k in rows(&rt) {
        let t = l.data.threads.iter().find(|t| format!("lab-{}", t.id) == k).unwrap();
        assert!(matches!(t.state, ThreadState::NeedsYou | ThreadState::Failed | ThreadState::Working), "{k} is {:?} under the filter", t.state);
    }
    click(&mut rt, "lab-b-filter-clear");
    assert!(!has(&rt, "lab-b-filter-line"));
}

#[test]
fn a_row_selects_in_the_lab_only_and_nothing_is_sent() {
    let mut rt = power(true, (1280.0, 2400.0));
    let records = real(&rt.state);
    let sent = rt.state.sends_tried.get();
    let first = rows(&rt)[1].clone();
    click(&mut rt, &first);
    assert_eq!(lab(&rt).selected.as_deref(), Some(&first[4..]), "the row is selected in the lab");
    let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(first.as_str())).unwrap();
    assert!(row.focusable && row.role == "option", "a row is an option the keys reach");
    for key in ["lab-b-needs-you", "lab-b-briefing", "lab-b-new", "lab-b-workspace", "lab-b-snoozed", "lab-b-settled", "lab-b-filter", "lab-b-filter-clear", "lab-project:docs", "lab-b-recent-head"] {
        click(&mut rt, key);
    }
    assert_eq!(lab(&rt).selected.as_deref(), Some("settled"));
    assert_eq!(rt.state.sends_tried.get(), sent, "the lab sent nothing to the daemon");
    assert_eq!(real(&rt.state), records, "the daemon's records are untouched");
    assert!(rt.state.open.is_none() && rt.state.asked.is_empty() && rt.state.effects.is_empty(), "no real thread opened, no request, no effect");
}

#[test]
fn headers_and_buttons_are_keyboard_reachable() {
    let rt = power(false, (1280.0, 800.0));
    for key in ["lab-project:acme-api", "lab-b-more-acme-api", "lab-b-needs-you", "lab-b-filter", "lab-b-new", "lab-b-workspace"] {
        let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
        assert!(e.focusable, "{key} takes the keyboard");
    }
}

#[test]
fn the_presets_hold_up() {
    // Empty: one helpful tile and the foot; no cards, no cats, no Recent.
    let rt = runtime((760.0, 560.0), false, |s| option_b::scene(s, Preset::Empty));
    assert!(has(&rt, "lab-b-empty") && has(&rt, "lab-b-add-project") && has(&rt, "lab-b-workspace"));
    assert!(!has(&rt, "lab-b-cards") && !has(&rt, "lab-b-cats-strip") && !has(&rt, "lab-b-recent") && !has(&rt, "lab-b-needs-you-dot"));
    // New: one card, both its threads, no cats strip and no Recent (nothing outside the card).
    let rt = runtime((1280.0, 800.0), true, |s| option_b::scene(s, Preset::NewUser));
    assert_eq!(rows(&rt).len(), 2);
    assert!(!has(&rt, "lab-b-cats-strip") && !has(&rt, "lab-b-recent"));
    // Extreme: 20 cards of three rows at most, the cats strip scrolls sideways.
    let started = std::time::Instant::now();
    let rt = runtime((1280.0, 800.0), false, |s| option_b::scene(s, Preset::Extreme));
    let l = lab(&rt);
    assert_eq!(l.data.threads.len(), 500);
    assert!(rows(&rt).len() <= 20 * CARD_ROWS + RECENT_ROWS, "Extreme draws at most {} rows, not 500", 20 * CARD_ROWS + RECENT_ROWS);
    let strip = rect(&rt, "lab-b-cats-strip");
    let cats = rect(&rt, "lab-b-cats");
    assert!(cats[2] > strip[2], "eight faces are wider than the strip, which scrolls ({} > {})", cats[2], strip[2]);
    assert!(started.elapsed().as_secs_f32() < 20.0, "Extreme lays out quickly");
}
