//! One mark per state (docs/knowledge/design.md, "One mark per state"): every place that shows a thread's or a kitten's state draws it
//! with `status_mark::glyph`, so Working is the turning teal ring, Waiting the pause glyph, Queued the dashed ring, a request or a
//! question the amber dot, Failed the red dot and Done a tick, everywhere. The composer shows the context only over half full, in words.

mod support;
use neko_app::status_mark::{Mark, mark_of_status};
use neko_protocol::TaskStatus;
use support::*;

/// The app's own source files (not rune-ui's copies), with their text.
fn sources() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).expect("src").flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "ui") {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push((p.strip_prefix(&dir).expect("under src").display().to_string(), std::fs::read_to_string(&p).expect("read")));
            }
        }
    }
    out
}

/// Every call site that draws a state goes through `status_mark`; none draws its own ring, dot, triangle or hollow dot.
#[test]
fn every_state_mark_is_drawn_by_status_mark() {
    let src = sources();
    // The call sites, enumerated: each draws through the one module.
    let sites: Vec<(String, usize)> = src
        .iter()
        .filter(|(f, _)| f != "status_mark.rs")
        .map(|(f, s)| (f.clone(), ["status_mark::glyph(", "status_mark::status_mark(", "status_mark::bare_mark(", "status_glyph(", "still_ring("].iter().map(|p| s.matches(p).count()).sum()))
        .filter(|(_, n)| *n > 0)
        .collect();
    for want in ["sidebar/draw.rs", "pane_view.rs", "subagents_view.rs", "briefing_view.rs", "search_view.rs", "cattain_view.rs", "composer.rs", "turn.rs", "crew_view.rs"] {
        assert!(sites.iter().any(|(f, _)| f == want), "{want} draws its states through status_mark: {sites:?}");
    }
    // No other drawing of a state: the kit's coloured status marks, its spinner, a still ring of its own, the hollow dot, a triangle.
    for (f, s) in &src {
        if f == "status_mark.rs" {
            continue;
        }
        for banned in ["hollow_dot(", "still_ring_in(", "spinner_in(", "Status::Running", "Status::Waiting", "Status::Error", "Status::Pending", "glyph(&icons::CIRCLE,"] {
            // Whole words only: `TaskStatus::Waiting` is a status, not the kit's `Status::Waiting` mark.
            let own = s.match_indices(banned).any(|(i, _)| s[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric() && c != '_'));
            assert!(!own, "{f} draws a state itself ({banned})");
        }
        assert!(!s.to_lowercase().contains("triangle"), "{f}: no triangle marks a state");
    }
}

/// Each state has its one mark, and a question or a request is the amber dot wherever it is (a kitten's card too).
#[test]
fn each_state_has_one_mark() {
    assert_eq!(mark_of_status(TaskStatus::Working), Mark::Working);
    assert_eq!(mark_of_status(TaskStatus::Waiting), Mark::Waiting);
    assert_eq!(mark_of_status(TaskStatus::New), Mark::Queued);
    assert_eq!(mark_of_status(TaskStatus::Asked), Mark::NeedsYou, "a kitten's question is amber, not a grey ring");
    assert_eq!(mark_of_status(TaskStatus::NeedsYou), Mark::NeedsYou);
    assert_eq!(mark_of_status(TaskStatus::Failed), Mark::Failed);
    assert_eq!(mark_of_status(TaskStatus::Done), Mark::Done);
    rune_ui_style::fonts::install(neko_app::ui::FONTS);
    for dark in [false, true] {
        let t = neko_app::view::theme(dark, false);
        let under = t.c.page.bg;
        let ink = |m| neko_app::status_mark::ink(&t, m, under);
        assert_eq!(ink(Mark::Idle), None, "idle has no mark");
        assert_ne!(ink(Mark::NeedsYou), ink(Mark::Failed));
        assert_ne!(ink(Mark::Working), ink(Mark::Waiting), "work is teal, waiting is the second ink");
    }
}

/// Every scene builds every state's mark without a second glyph beside it: a mark slot holds at most one drawing.
fn no_mark_slot_holds_more_than_one_drawing(k: usize) {
    for (name, sc) in shard(k) {
        let rt = runtime((1200.0, 800.0), false, *sc);
        let all = rt.elements();
        for (i, e) in all.iter().enumerate() {
            if e.key.as_deref().is_some_and(|k| k.ends_with("-mark") && ["thread-", "top-", "rest-", "all-", "clowder-"].iter().any(|p| k.starts_with(p))) {
                let children = all.iter().filter(|c| c.parent == Some(i)).count();
                assert!(children <= 1, "{name}: {:?} holds {children} drawings", e.key);
            }
        }
    }
}
scene_shards!(no_mark_slot_holds_more_than_one_drawing);

/// The context is words and shows only over half full: at 24% the composer has no ring and no figure.
#[test]
fn the_composer_shows_no_context_under_half_full() {
    let mut rt = runtime((1200.0, 800.0), false, scenes().iter().find(|s| s.0 == "task-real-run").expect("scene").1);
    rt.update(|s, _| {
        let id = s.open.clone().expect("open");
        for r in &mut s.books.get_mut(&id).expect("book").runs {
            if let Some(u) = r.usage.as_mut().filter(|u| u.context_tokens.is_some()) {
                u.context_tokens = Some(48_000);
            }
        }
    });
    settle(&mut rt);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("ctx-trigger")), "no context at 24%");
    assert!(neko_app::task_view::CONTEXT_SHOWN_FROM == 0.5);
}
