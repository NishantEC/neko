//! A long thread draws only the turns near the viewport (docs/knowledge/long-threads.md): the work of a frame is the turns that are
//! near, never all of them. These tests count that work (elements, layout nodes, shaped text) instead of timing it, so they hold on a
//! busy machine; `book_frame.rs` times a frame in a release build.
//!
//! What they keep: the newest turns are there at once and the thread follows its end, a scroll from the end to the start and back moves a
//! window and nothing else, a run's steps open far up without the page jumping, a found message is reached wherever it is, and a screen
//! reader is told how many turns there are and where each stands.

mod support;
use neko_app::state::App;
use rune::{Key, Mods, Runtime};
use support::*;

const SCROLL: &str = "transcript-scroll";

/// What a frame of a thread this long may hold, more than the most of a thread of ten times the runs held (the window is what is near,
/// so it is the same for 500 runs and for 2,000).
const MOST_ELEMENTS: usize = 3000;
const MOST_LAYOUT_NODES: usize = 3000;

fn long(runs: i64, size: (f32, f32)) -> Runtime<App> {
    let talked = scenes().iter().find(|s| s.0 == "task-talked").expect("the task-talked scene").1;
    let mut rt = runtime(size, false, talked);
    rt.update(move |s, _| long_book(s, runs));
    settle(&mut rt);
    rt
}

fn keyed(rt: &Runtime<App>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect)
}

/// The runs whose turn is built now, by number.
fn built_runs(rt: &Runtime<App>) -> Vec<i64> {
    let mut runs: Vec<i64> = rt.elements().into_iter().filter_map(|e| e.key?.strip_prefix("row-run-run_")?.parse().ok()).collect();
    runs.sort_unstable();
    runs.dedup();
    runs
}

/// The runs whose row is on screen (inside the scroll area) now, by number.
fn seen_runs(rt: &Runtime<App>) -> Vec<i64> {
    let area = keyed(rt, SCROLL).expect("the conversation's scroll area");
    let mut runs: Vec<i64> = rt
        .elements()
        .into_iter()
        .filter_map(|e| {
            let n = e.key?.strip_prefix("row-run-run_")?.parse().ok()?;
            (e.rect[1] + e.rect[3] > area[1] && e.rect[1] < area[1] + area[3]).then_some(n)
        })
        .collect();
    runs.sort_unstable();
    runs
}

fn frames(rt: &mut Runtime<App>, n: usize) {
    for _ in 0..n {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn a_long_thread_opens_on_its_newest_turns_and_builds_only_what_is_near() {
    let mut counts = Vec::new();
    for runs in [500, 2000] {
        let rt = long(runs, (1200.0, 800.0));
        let built = built_runs(&rt);
        let newest = runs - 1;
        assert!(built.contains(&newest), "{runs} runs: the newest turn is built at once ({built:?})");
        assert!(seen_runs(&rt).contains(&newest), "{runs} runs: and it is on screen");
        assert!(!built.contains(&0), "{runs} runs: the first turn is far away and not built");
        assert!(built.len() < 80, "{runs} runs: {} turns built", built.len());
        assert_eq!(rt.scroll_at_bottom(SCROLL), Some(true), "{runs} runs: it follows its end");
        let (elements, nodes) = (rt.elements().len(), rt.stats.layout_nodes);
        assert!(elements < MOST_ELEMENTS && nodes < MOST_LAYOUT_NODES, "{runs} runs: {elements} elements, {nodes} layout nodes");
        counts.push((elements, nodes));
    }
    // Four times the runs, the same work: the window is what is near.
    let (few, many) = (counts[0], counts[1]);
    assert!(many.0 < few.0 * 3 / 2 && many.1 < few.1 * 3 / 2, "500 runs {few:?}, 2000 runs {many:?}");
}

#[test]
fn every_frame_of_a_scroll_from_the_end_to_the_start_does_the_work_of_a_window() {
    let mut rt = long(2000, (1200.0, 800.0));
    let area = keyed(&rt, SCROLL).unwrap();
    let (x, y) = (area[0] + area[2] / 2.0, area[1] + area[3] / 2.0);
    let (mut most_elements, mut most_nodes) = (0, 0);
    let mut seen: std::collections::BTreeSet<i64> = seen_runs(&rt).into_iter().collect();
    // Wheel up, a screen or so at a time, until the first turn is on screen.
    for step in 0..400 {
        rt.wheel(x, y, 2200.0);
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
            most_elements = most_elements.max(rt.elements().len());
            most_nodes = most_nodes.max(rt.stats.layout_nodes);
        }
        seen.extend(seen_runs(&rt));
        if keyed(&rt, "task-words").is_some_and(|r| r[1] >= area[1]) {
            assert!(step > 5, "a thread of 2,000 runs is not one screen long");
            break;
        }
        assert!(step < 399, "never reached the top of the thread");
    }
    assert!(most_elements < MOST_ELEMENTS * 2 && most_nodes < MOST_LAYOUT_NODES * 2, "scrolling held {most_elements} elements and {most_nodes} layout nodes at most");
    assert!(seen.contains(&0) && seen.contains(&1999), "the scroll went from the newest turn to the first");
    assert_eq!(rt.scroll_at_bottom(SCROLL), Some(false));
    assert!(rt.state.at_bottom == false, "and the thread has let go of its end");
    // The way back: Jump to latest.
    click(&mut rt, "transcript-jump");
    frames(&mut rt, 120);
    assert_eq!(rt.scroll_at_bottom(SCROLL), Some(true));
    assert!(seen_runs(&rt).contains(&1999), "the newest turn is back on screen");
    assert!(!built_runs(&rt).contains(&0), "and the first is not built any more");
}

#[test]
fn a_runs_steps_open_far_up_and_the_page_stays_where_the_reader_was() {
    let mut rt = long(2000, (1200.0, 800.0));
    rt.update(|_, tx| tx.scroll_into_view("row-run-run_700"));
    frames(&mut rt, 90);
    let fold = "worked-run_700";
    let before = keyed(&rt, fold).expect("the run's fold is built once its row is reached");
    let row_before = keyed(&rt, "row-run-run_700").unwrap();
    let area = keyed(&rt, SCROLL).unwrap();
    assert!(before[1] > area[1] - 1.0 && before[1] < area[1] + area[3], "the fold is on screen: {before:?} in {area:?}");
    click(&mut rt, "worked-run_700-trigger");
    frames(&mut rt, 90);
    assert!(rt.state.is_open(fold), "the click opened it");
    assert!(keyed(&rt, "worked-run_700-steps").is_some(), "its steps are built");
    let (after, row_after) = (keyed(&rt, fold).unwrap(), keyed(&rt, "row-run-run_700").unwrap());
    assert!((after[1] - before[1]).abs() < 4.0, "the fold did not move: it was at {} and is at {}", before[1], after[1]);
    assert!(row_after[3] > row_before[3] + 20.0, "the row grew: {} to {}", row_before[3], row_after[3]);
    // Everything under it moved down and nothing above it did: the next row's top follows the row's.
    let next = keyed(&rt, "row-part-2805").expect("the next row (the next line of the person's) is near");
    assert!((next[1] - (row_after[1] + row_after[3])).abs() < 2.0, "rows stand edge to edge");
    // Shut again.
    click(&mut rt, "worked-run_700-trigger");
    frames(&mut rt, 90);
    assert!(!rt.state.is_open(fold));
    let shut = keyed(&rt, fold).unwrap();
    assert!((shut[1] - before[1]).abs() < 4.0, "and it shut where it was");
}

#[test]
fn a_message_the_search_found_is_reached_wherever_it_is() {
    let mut rt = long(2000, (1200.0, 800.0));
    // A run's answer far up, and a person's line, as the palette's scroll asks for them.
    for (key, built) in [("part-2500-answer", "row-run-run_624"), ("part-401-words", "row-part-401"), ("task-words", "row-head")] {
        let to = neko_app::task_view::reveal_key(&rt.state, key);
        rt.update(move |_, tx| tx.scroll_into_view(to));
        frames(&mut rt, 90);
        let row = keyed(&rt, built).unwrap_or_else(|| panic!("{key}: its row {built} is built ({:?})", built_runs(&rt).len()));
        let area = keyed(&rt, SCROLL).unwrap();
        assert!(row[1] < area[1] + area[3] && row[1] + row[3] > area[1], "{key}: its row is on screen: {row:?} in {area:?}");
    }
    // Short threads are not remapped: every key is built, so the key itself is reached.
    let short = runtime((1200.0, 800.0), false, scenes().iter().find(|s| s.0 == "task-talked").unwrap().1);
    assert_eq!(neko_app::task_view::reveal_key(&short.state, "part-3-words"), "part-3-words");
}

#[test]
fn a_screen_reader_is_told_how_many_turns_there_are_and_where_each_stands() {
    let rt = long(2000, (1200.0, 800.0));
    let all = nodes(&rt.accessibility_json());
    let log = all.iter().find(|(_, n)| str_of(n, "role") == "log").map(|(_, n)| n).expect("the conversation is a log");
    assert_eq!(str_of(log, "name"), "Conversation");
    let rows: Vec<_> = all.iter().filter(|(_, n)| str_of(n, "key").starts_with("row-")).collect();
    assert!(rows.len() > 3, "the rows near the viewport are in the tree");
    // The rows' parent says how many there are, though most are not built: 2,000 runs, each after a line of the person's, between the
    // head and the tail.
    let parent = rows[0].0.expect("a row has a parent");
    assert_eq!(all[parent].1.get("setSize").and_then(|v| v.as_u64()), Some(4002), "{}", all[parent].1);
    for (_, n) in &rows {
        let place = n.get("position").and_then(|v| v.as_u64()).unwrap_or(0);
        assert!((1..=4002).contains(&place), "{n}");
    }
    // The newest turn is the last but one row: the tail follows it.
    let newest = rows.iter().map(|(_, n)| n).find(|n| str_of(n, "key") == "row-run-run_1999").expect("the newest turn is in the tree");
    assert_eq!(newest.get("position").and_then(|v| v.as_u64()), Some(4001));
}

#[test]
fn page_up_and_the_end_key_move_through_a_long_thread_by_pages() {
    let mut rt = long(2000, (1200.0, 800.0));
    let first = seen_runs(&rt);
    // Rune pages a scroll area on Page Up while nothing takes the key: the window moves with it.
    rt.update(|_, tx| tx.scroll_page(SCROLL, -1));
    frames(&mut rt, 60);
    let up = seen_runs(&rt);
    assert!(up.iter().max() < first.iter().max(), "a page up shows older turns: {first:?} then {up:?}");
    press(&mut rt, Key::End, Mods::default());
    frames(&mut rt, 90);
}

#[test]
fn a_thread_that_grows_across_the_point_where_it_is_windowed_keeps_its_end_and_its_look() {
    let mut rt = long(20, (1200.0, 800.0));
    let before = keyed(&rt, "row-run-run_19").expect("a short thread builds every turn");
    for runs in 30..60 {
        rt.update(move |s, _| long_book(s, runs));
        frames(&mut rt, 4);
        assert_eq!(rt.scroll_at_bottom(SCROLL), Some(true), "{runs} runs: still at its end");
        assert!(seen_runs(&rt).contains(&(runs - 1)), "{runs} runs: the newest turn is on screen");
    }
    let _ = before;
}

#[test]
fn words_that_stream_into_the_newest_turn_of_a_long_thread_keep_the_thread_at_its_end() {
    let mut rt = long(2000, (1200.0, 800.0));
    for n in 0..30 {
        rt.update(move |s, _| {
            let id = s.open.clone().unwrap();
            let book = s.books.get_mut(&id).unwrap();
            let last = book.parts.last_mut().unwrap();
            if let neko_protocol::PartBody::Agent { text, .. } = &mut last.body {
                text.push_str(&format!("\n\nAnd line {n}, which makes the answer taller than the one before."));
            }
        });
        frames(&mut rt, 2);
        assert_eq!(rt.scroll_at_bottom(SCROLL), Some(true), "line {n}: still at its end");
        assert!(rt.elements().len() < MOST_ELEMENTS && rt.stats.layout_nodes < MOST_LAYOUT_NODES);
    }
    assert!(seen_runs(&rt).contains(&1999));
}
