//! The reading measure, a wide Review and the streaming caret (docs/knowledge/design.md, "Reading measure"): prose lines are at most
//! about 75 characters, Review expanded shows a long diff line whole, and the caret sits on the last line of the words.

mod support;
use neko_app::state::App;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

const PROSE: &str = "The handler checks the session before it checks the password, so a person whose session has expired is turned away before their password is read. I moved the password check first and kept the session check for the redirect, then ran the tests for the sign-in page again and they all pass now, including the two that were skipped.";

/// Prose at 15 points runs at most about 75 characters a line (the measure), though the column is wider for code and cards.
#[test]
fn prose_lines_are_at_most_75_characters() {
    for dark in [false, true] {
        let mut rt = runtime((1400.0, 900.0), dark, scene("task-done"));
        rt.update(|s, _| {
            let id = s.open.clone().expect("open");
            let book = s.books.get_mut(&id).expect("book");
            if let Some(neko_protocol::PartBody::Agent { text, .. }) = book.parts.iter_mut().rev().map(|p| &mut p.body).find(|b| matches!(b, neko_protocol::PartBody::Agent { .. })) {
                *text = PROSE.to_owned();
            }
        });
        settle(&mut rt);
        let e = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("The handler checks the session before"))).expect("the answer's paragraph");
        let size = e.text_style.as_ref().map(|s| s.size).expect("its style");
        let lh = e.text_style.as_ref().map(|s| s.line_height).filter(|h| *h > 0.0).unwrap_or(size * 1.25);
        let lines = (e.text_size.expect("laid out")[1] / lh).round().max(1.0);
        let per_line = PROSE.chars().count() as f32 / lines;
        assert_eq!(size, 15.0, "the answer is 15 point prose");
        assert!(per_line <= 75.0, "dark {dark}: {per_line:.0} characters a line over {lines} lines, {} points wide", e.rect[2]);
        assert!(per_line >= 55.0, "dark {dark}: the measure is not cramped ({per_line:.0} a line)");
    }
}

/// A 120 character diff line is never cut at the pane's edge: it wraps in rows of its own (rune-ui's Diff::wrap), and Review expanded
/// (⌥⌘↩), which takes the conversation's area, needs fewer rows for it.
#[test]
fn a_long_diff_line_wraps_and_review_expanded_needs_fewer_rows() {
    let line: String = format!("+    let message = format!(\"{{}} could not be saved because the folder {{}} is read-only; choose another folder\", a, b);");
    let line = format!("{line}{}", " ".repeat(121usize.saturating_sub(line.chars().count())));
    assert!(line.trim_end().chars().count() >= 110);
    let long = line.clone();
    let mut rt = runtime((1440.0, 900.0), false, scene("review-open"));
    rt.update(move |s, _| {
        if let Some(r) = s.review.as_mut()
            && let Some(p) = r.patches.values_mut().next()
        {
            p.lines.insert(1, long.clone());
        }
    });
    settle(&mut rt);
    let words = line[1..].trim_end().to_owned();
    // The rows of the line: texts that are part of it (a piece is cut after a space or a mark, so each is found inside it).
    let rows = |rt: &Runtime<App>| -> Vec<rune::ElementInfo> { rt.elements().into_iter().filter(|e| e.text.as_deref().is_some_and(|t| t.trim().chars().count() >= 12 && words.contains(t.trim()))).collect() };
    let docked = rows(&rt);
    assert!(docked.len() >= 2, "docked, the line wraps into rows: {} found", docked.len());
    assert!(docked.iter().all(|e| e.visible[2] + 1.0 >= e.rect[2]), "no row is cut at the edge: {:?}", docked.iter().map(|e| (e.visible, e.rect)).collect::<Vec<_>>());
    press(&mut rt, rune::Key::Enter, rune::Mods { cmd: true, alt: true, ..rune::Mods::default() });
    assert!(rt.state.review_expanded(), "⌥⌘↩ expands Review while it shows");
    settle(&mut rt);
    let wide = rows(&rt);
    assert!(!wide.is_empty() && wide.len() < docked.len(), "expanded it needs fewer rows: {} against {}", wide.len(), docked.len());
    assert!(wide.iter().all(|e| e.visible[2] + 1.0 >= e.rect[2]), "and none is cut");
    press(&mut rt, rune::Key::Enter, rune::Mods { cmd: true, alt: true, ..rune::Mods::default() });
    assert!(!rt.state.review_expanded(), "the same key gives the area back");
}

/// While words stream, the caret is at the end of the last line of words, never on a line of its own.
#[test]
fn the_streaming_caret_sits_on_the_last_line() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-working-live"));
    rt.update(|s, _| {
        let id = s.open.clone().expect("open");
        let book = s.books.get_mut(&id).expect("book");
        if let Some(neko_protocol::PartBody::Agent { text, .. }) = book.parts.iter_mut().rev().map(|p| &mut p.body).find(|b| matches!(b, neko_protocol::PartBody::Agent { .. })) {
            *text = "I am reading the sign-in handler now.\n\n".to_owned();
        }
    });
    settle(&mut rt);
    let caret = neko_app::ui::response::CARET;
    let with: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).filter(|t| t.contains(caret)).collect();
    assert!(!with.is_empty(), "the caret shows while it streams");
    assert!(with.iter().all(|t| t.trim() != caret), "the caret is on a line of words, not alone: {with:?}");
}
