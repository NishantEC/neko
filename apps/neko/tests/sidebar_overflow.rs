//! No text in the sidebar runs past the sidebar's right edge (the empty line of a project with no threads wraps), at the narrowest
//! window and a wide one, with the sidebar open in both.

mod support;
use support::*;

#[test]
fn no_sidebar_text_overflows_its_column_at_760_and_1280() {
    let mut saw_empty_line = false;
    // Scenes with nothing drawn over the window: a dialog or menu covering the sidebar is not the sidebar's text.
    const PLAIN: [&str; 6] = ["new-thread", "tasks-home", "task-open", "workspaces", "sparse-empty", "workspace-missing"];
    for &(name, scene) in scenes().iter().filter(|s| PLAIN.contains(&s.0)) {
        // Each scene as it is, and again with one project emptied of threads while the others keep theirs (the empty line).
        for emptied in [false, true] {
            for size in [(760.0, 560.0), (1280.0, 800.0)] {
                let mut rt = runtime(size, false, scene);
                rt.update(|s, _| {
                    s.sidebar_choice = Some(true);
                    if emptied {
                        s.tasks.retain(|t| t.workspace != "ws_acme");
                    }
                });
                settle(&mut rt);
                let els = rt.elements();
                let Some(side) = els.iter().find(|e| e.key.as_deref() == Some("sidebar-panel")) else { continue };
                // The panel's own edge: the window's margin (sidebar::INSET) is outside what the sidebar draws in.
                let right = side.rect[0] + side.rect[2] - neko_app::sidebar::INSET;
                for e in &els {
                    let Some(t) = &e.text else { continue };
                    if e.rect[0] >= side.rect[0] && e.rect[0] < right && e.opacity > 0.0 && e.rect[2] > 0.0 {
                        assert!(e.rect[0] + e.rect[2] <= right + 0.5, "{name} at {}x{}: {t:?} runs past the sidebar's edge ({:?}, sidebar right {right})", size.0, size.1, e.rect);
                    }
                    saw_empty_line |= t.starts_with("No threads yet. Press");
                }
            }
        }
    }
    assert!(saw_empty_line, "some scene shows the empty line, so the check covers it");
}
