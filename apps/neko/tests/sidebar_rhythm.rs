//! The sidebar's one vertical rhythm (docs/knowledge/design.md, "Sidebar"), measured from the laid-out tree so it cannot drift: one
//! height for each kind of row, one row gap, a header that sits closer to its own rows than to the section above, one gap between
//! Home's sections and one between project cards; Home's cats one row of cells, side by side.

mod support;
use neko_app::sidebar::draw::{CARD_GAP, CELL, HEAD, ROW_1, ROW_2, ROW_CAT, ROW_FACES, ROW_GAP, SEC_HEAD, SECTION_GAP};
use support::*;

type Rects = std::collections::HashMap<String, [f32; 4]>;

/// The rect of every keyed element, by key (the leftmost, when a page reuses a key).
fn rects(rt: &rune::Runtime<neko_app::state::App>) -> Rects {
    let mut out = Rects::new();
    for e in rt.elements() {
        if let Some(k) = e.key.clone() {
            let keep = out.get(&k).is_none_or(|old| e.rect[0] < old[0]);
            if keep {
                out.insert(k, e.rect);
            }
        }
    }
    out
}

/// A row's own key: the prefix and an id, not a part of the row (its portrait, its arc).
fn is_row(k: &str, prefix: &str) -> bool {
    k.strip_prefix(prefix).is_some_and(|rest| !rest.contains('-'))
}

fn top(r: &Rects, k: &str) -> f32 {
    r.get(k).unwrap_or_else(|| panic!("no element keyed {k}"))[1]
}

fn bottom(r: &Rects, k: &str) -> f32 {
    let e = r.get(k).unwrap_or_else(|| panic!("no element keyed {k}"));
    e[1] + e[3]
}

fn height(r: &Rects, k: &str) -> f32 {
    r.get(k).unwrap_or_else(|| panic!("no element keyed {k}"))[3]
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.51, "{what}: {a} is not {b}");
}

/// Rows keyed `prefix<id>`, top to bottom: each `h` high and a row gap apart, the first a row gap under `head`.
fn run(r: &Rects, at: &str, prefix: &str, h: f32, head: Option<&str>) -> usize {
    let mut rows: Vec<(String, f32, f32)> = r.iter().filter(|(k, _)| is_row(k, prefix)).map(|(k, v)| (k.clone(), v[1], v[1] + v[3])).collect();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (k, y, b) in &rows {
        near(b - y, h, &format!("{at}: {k} height"));
    }
    if let (Some(head), Some(first)) = (head, rows.first()) {
        near(first.1 - bottom(r, head), ROW_GAP, &format!("{at}: {head} to its first row {}", first.0));
    }
    rows.len()
}

/// Rows in one list are a row gap apart.
fn apart(r: &Rects, at: &str, prefix: &str) {
    let mut rows: Vec<(String, f32, f32)> = r.iter().filter(|(k, _)| is_row(k, prefix)).map(|(k, v)| (k.clone(), v[1], v[1] + v[3])).collect();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    for w in rows.windows(2) {
        near(w[1].1 - w[0].2, ROW_GAP, &format!("{at}: gap between {} and {}", w[0].0, w[1].0));
    }
}

fn check(scene: &str, dark: bool) {
    assert_eq!((ROW_1, ROW_CAT, ROW_2, SEC_HEAD, HEAD), (30.0, 32.0, 44.0, 28.0, 44.0));
    assert_eq!((ROW_GAP, CARD_GAP, SECTION_GAP), (2.0, 8.0, 20.0));
    assert!(SECTION_GAP > CARD_GAP && CARD_GAP > ROW_GAP, "a header sits closer to its rows than sections are to each other");
    let sc = scenes().iter().find(|s| s.0 == scene).unwrap_or_else(|| panic!("no scene {scene}")).1;
    let rt = runtime((1200.0, 2400.0), dark, sc);
    let r = rects(&rt);
    let at = format!("{scene} {}", if dark { "dark" } else { "light" });
    near(height(&r, "side-head"), HEAD, &format!("{at}: the card's header"));
    for k in ["side-sec-cats", "side-sec-threads", "side-sec-projects"] {
        near(height(&r, k), SEC_HEAD, &format!("{at}: {k} height"));
    }
    // Home's three sections, a section gap apart.
    near(top(&r, "side-threads") - bottom(&r, "side-cats"), SECTION_GAP, &format!("{at}: Cats to Threads"));
    near(top(&r, "side-projects") - bottom(&r, "side-threads"), SECTION_GAP, &format!("{at}: Threads to Projects"));
    // Cats: one row of cells, a row gap under its header, side by side with "+ New cat" at its end (one compact line with none);
    // Threads: two-line rows, a row gap under their header and a row gap apart.
    if rt.state.active_cats().is_empty() {
        near(height(&r, "new-cat"), ROW_CAT, &format!("{at}: + New cat alone is one compact line"));
        near(top(&r, "new-cat") - bottom(&r, "side-sec-cats"), ROW_GAP, &format!("{at}: Cats' header to + New cat"));
    } else {
        let mut cells: Vec<(String, [f32; 4])> = r.iter().filter(|(k, _)| is_row(k, "cat-cat_")).map(|(k, v)| (k.clone(), *v)).collect();
        assert!(!cells.is_empty(), "{at}: cats");
        cells.push(("new-cat".to_owned(), r["new-cat"]));
        if let Some(all) = r.get("side-cats-all") {
            cells.push(("side-cats-all".to_owned(), *all));
        }
        cells.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        assert_eq!(cells.last().map(|c| c.0.as_str()), Some(if r.contains_key("side-cats-all") { "side-cats-all" } else { "new-cat" }), "{at}: the row's end");
        for (k, v) in &cells {
            near(v[3], ROW_FACES, &format!("{at}: {k} height"));
            near(v[2], CELL, &format!("{at}: {k} width"));
            near(v[1] - bottom(&r, "side-sec-cats"), ROW_GAP, &format!("{at}: Cats' header to {k}"));
        }
        for w in cells.windows(2) {
            near(w[1].1[0] - (w[0].1[0] + w[0].1[2]), 0.0, &format!("{at}: {} and {} side by side", w[0].0, w[1].0));
        }
    }
    if r.contains_key("side-threads-list") {
        assert!(run(&r, &at, "top-task_", ROW_2, Some("side-sec-threads")) > 0, "{at}: threads");
        apart(&r, &at, "top-task_");
    }
    // Project cards, a card gap apart; their headers one line high; their rows two lines high.
    let mut cards: Vec<(String, f32, f32)> = r.iter().filter(|(k, _)| k.starts_with("ws-") && k.ends_with("-card")).map(|(k, v)| (k.clone(), v[1], v[1] + v[3])).collect();
    cards.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert!(!cards.is_empty(), "{at}: the sidebar shows projects");
    for w in cards.windows(2) {
        near(w[1].1 - w[0].2, CARD_GAP, &format!("{at}: gap between {} and {}", w[0].0, w[1].0));
    }
    for (card, _, _) in &cards {
        let head = card.trim_end_matches("-card");
        near(height(&r, head), ROW_1, &format!("{at}: {head} height"));
    }
    run(&r, &at, "thread-task_", ROW_2, None);
}

#[test]
fn the_sidebar_keeps_one_rhythm() {
    for scene in ["sparse-new-thread", "sparse-working", "sparse-needs-you", "sparse-two-tasks", "workspaces", "workspaces-folded", "sidebar-cattains", "threads-pinned"] {
        for dark in [false, true] {
            check(scene, dark);
        }
    }
}

/// A project card's header is a label with two buttons (its name and its chevron): no fill at rest, and none after a click either.
#[test]
fn a_cards_header_has_no_fill_at_rest() {
    let sc = scenes().iter().find(|s| s.0 == "sparse-new-thread").expect("the scene").1;
    for dark in [false, true] {
        let mut rt = runtime((1200.0, 800.0), dark, sc);
        let fill = |rt: &rune::Runtime<neko_app::state::App>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("ws-ws_acme")).expect("the header").fill;
        assert_eq!(fill(&rt).a, 0.0, "at rest");
        click(&mut rt, "ws-ws_acme-fold");
        assert_eq!(fill(&rt).a, 0.0, "after a click");
    }
}

/// A row's title takes the row's width beside its lead and its age; a long title is cut, and the whole title is the row's name.
#[test]
fn a_long_title_is_cut_and_said_whole() {
    let sc = scenes().iter().find(|s| s.0 == "workspaces").expect("the scene").1;
    let title = "Rewrite the install page for 0.2 and keep the old one working";
    for dark in [false, true] {
        let mut rt = runtime((1200.0, 2400.0), dark, sc);
        let id = rt.state.tasks.iter().find(|t| t.listed() && !t.archived && !t.settled && !t.snoozed()).expect("a thread").id.clone();
        let key = id.0.clone();
        rt.update(move |s, _| s.tasks.iter_mut().find(|t| t.id == id).expect("it").title = title.to_owned());
        settle(&mut rt);
        let e = rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| (k.starts_with("thread-") || k.starts_with("top-")) && k.ends_with("-title")) && e.text.as_deref() == Some(title)).expect("the title");
        assert!(e.rect[2] >= 150.0, "dark {dark}: the title's box is {} points", e.rect[2]);
        let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("thread-{key}")) || e.key.as_deref() == Some(&format!("top-{key}"))).expect("its row");
        assert_eq!(row.label.as_deref(), Some(title), "the whole title is its name");
    }
}

/// A thread is drawn at most twice on Home (in Threads, and in its project's card), never as a kitten's or a cat's own row; and each
/// list selects one row at most: the open thread's.
#[test]
fn a_thread_is_in_at_most_two_rows_and_each_list_selects_one() {
    for scene in ["crew-thread", "crew-at-work", "sidebar-cattains", "task-open"] {
        let sc = scenes().iter().find(|s| s.0 == scene).unwrap_or_else(|| panic!("no scene {scene}")).1;
        for dark in [false, true] {
            let rt = runtime((1200.0, 2400.0), dark, sc);
            let at = format!("{scene} dark {dark}");
            let mut seen = std::collections::HashMap::<String, usize>::new();
            for e in rt.elements() {
                let Some(k) = e.key.as_deref() else { continue };
                let id = k.strip_prefix("top-").or_else(|| k.strip_prefix("thread-")).filter(|rest| rest.starts_with("task_") && !rest.contains('-'));
                if let Some(id) = id {
                    *seen.entry(id.to_owned()).or_default() += 1;
                }
            }
            assert!(!seen.is_empty(), "{at}: rows");
            for (id, n) in &seen {
                assert!(*n <= 2, "{at}: {id} is in {n} rows");
                let t = rt.state.tasks.iter().find(|t| &t.id.0 == id).expect("a thread");
                assert!(t.listed(), "{at}: {id} is a listed thread");
            }
            let all = nodes(&rt.accessibility_json());
            for (i, (_, list)) in all.iter().enumerate() {
                if str_of(list, "role") != "list-box" {
                    continue;
                }
                let chosen = all.iter().filter(|(p, n)| *p == Some(i) && str_of(n, "role") == "list-box-option" && has(n, "states", "selected")).count();
                assert!(chosen <= 1, "{at}: {chosen} selected rows in {}", str_of(list, "name"));
            }
        }
    }
}

/// One ground (ΔE under 1), light and dark, in every look: the rail, the sidebar's panel and the content all sit on the window's
/// ground, with no fill of their own; the right pane is that ground too in the hybrid (the default) and in A, and B lifts it.
#[test]
fn the_rail_the_panel_and_the_content_are_one_ground() {
    rune_ui_style::fonts::install(neko_app::ui::FONTS);
    let sc = scenes().iter().find(|s| s.0 == "pane-overview").expect("the scene").1;
    for surfaces in [None, Some(neko_app::view::Surfaces::Flush), Some(neko_app::view::Surfaces::Card)] {
        for dark in [false, true] {
            neko_app::view::set_surfaces(surfaces);
            assert!(surfaces.is_some() || neko_app::view::surfaces() == neko_app::view::Surfaces::Hybrid, "the hybrid is the default");
            let rt = runtime((1200.0, 800.0), dark, sc);
            let fill = |k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).unwrap_or_else(|| panic!("no {k}")).fill;
            let t = neko_app::view::theme(dark, false);
            let (content, pane, ground) = (fill("content"), fill("pane"), fill("neko-root"));
            let at = format!("{surfaces:?} dark {dark}");
            assert!(delta_e(neko_app::sidebar::panel_bg(&t), ground) < 1.0, "{at}: the sidebar's rows sit on the window's ground");
            assert!(delta_e(content, ground) < 1.0, "{at}: the content is the window's ground");
            for k in ["sidebar-root", "rail", "sidebar-card", "sidebar"] {
                assert_eq!(fill(k).a, 0.0, "{at}: {k} has no fill of its own");
            }
            match surfaces {
                Some(neko_app::view::Surfaces::Card) => assert!(!dark || delta_e(pane, ground) > 1.0, "{at}: B lifts its pane"),
                _ => assert!(delta_e(pane, ground) < 1.0, "{at}: the pane is the ground too"),
            }
        }
    }
    neko_app::view::set_surfaces(None);
}

/// CIE76 ΔE between two opaque colours (Rune's colours are linear sRGB; D65).
fn delta_e(a: rune::Color, b: rune::Color) -> f32 {
    fn lab(c: rune::Color) -> [f32; 3] {
        let (r, g, b) = (c.r, c.g, c.b);
        let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
        let f = |t: f32| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
        [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
    }
    let (p, q) = (lab(a), lab(b));
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
}
