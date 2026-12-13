//! Option A of the Sidebar lab ("Refined list", `src/sidebar_lab/option_a.rs`): every state draws, the folds fold, a press selects
//! in the lab only, nothing reaches the daemon, the extreme preset stays a bounded number of rows, and Filipiuk's alignment holds
//! (section words on the icons' x, every label on one x, the pill reaching left past both).

mod support;
use std::collections::HashMap;

use neko_app::sidebar_lab::option_a::{self, ROWS};
use neko_app::sidebar_lab::{Lab, Opt, Preset, ThreadState};
use neko_app::state::App;
use rune::Runtime;
use support::runtime;

/// A window tall enough that every row of the power preset is on screen (presses land on what is drawn).
const TALL: (f32, f32) = (1280.0, 4000.0);

thread_local!(static NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) });

/// Frames with the clock moving, so rows that leave finish leaving.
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

fn open(rt: &mut Runtime<App>, preset: Preset, f: fn(&mut Lab)) {
    rt.update(move |s, _| {
        let mut l = Lab::new(preset);
        l.option = Opt::A;
        f(&mut l);
        s.lab = Some(Box::new(l));
    });
    settle(rt);
}

fn lab(rt: &Runtime<App>) -> &Lab {
    rt.state.lab.as_deref().expect("the lab is open")
}

fn rects(rt: &Runtime<App>) -> HashMap<String, [f32; 4]> {
    rt.elements().iter().filter_map(|e| e.key.clone().map(|k| (k, e.rect))).collect()
}

fn has(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn rect(r: &HashMap<String, [f32; 4]>, key: &str) -> [f32; 4] {
    *r.get(key).unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn centre_x(r: [f32; 4]) -> f32 {
    r[0] + r[2] / 2.0
}

fn blank(_: &mut Lab) {}

/// Every fold open and every project's rows and shelf shown, so every thread has its row.
fn everything(l: &mut Lab) {
    l.set_fold_all(false);
    l.toggle_fold(option_a::CATS_MORE);
    let ids: Vec<String> = l.data.projects.iter().map(|p| p.id.clone()).collect();
    for id in ids {
        l.toggle_fold(&option_a::more_key(&id));
        l.toggle_fold(&option_a::shelf_key(&id));
    }
}

#[test]
fn every_state_draws() {
    for dark in [false, true] {
        let mut rt = runtime(TALL, dark, |_| {});
        open(&mut rt, Preset::Power, everything);
        let l = lab(&rt).clone();
        assert!(has(&rt, "lab-a-nav") && has(&rt, "lab-a-cats-section") && has(&rt, "lab-a-projects-section") && has(&rt, "lab-a-usage"));
        for id in ["new-thread", "needs-you", "briefing", "rounds", "usage", "settings", "help"] {
            assert!(has(&rt, &format!("lab-nav-{id}")), "the {id} row");
        }
        assert!(has(&rt, "lab-a-needs-dot") && has(&rt, "lab-a-needs-count"), "Needs you has its count and the one amber dot");
        let mut seen = [false; 5];
        for th in &l.data.threads {
            let key = format!("lab-{}", th.id);
            assert!(has(&rt, &key), "every thread has its row with everything open: {}", th.title);
            if th.unread {
                // A clowder row says unread in its title's weight; a project row has the dot.
                assert!(has(&rt, &format!("{key}-unread")) || th.cat.is_some(), "the unread dot: {}", th.title);
            }
            if th.cat.is_none() && Lab::active(th) {
                if th.pr.is_some() {
                    assert!(has(&rt, &format!("{key}-pr")), "the pull request: {}", th.title);
                }
                if th.kittens > 0 {
                    assert!(has(&rt, &format!("{key}-kittens")), "the kittens: {}", th.title);
                }
                if th.state != ThreadState::Idle {
                    assert!(has(&rt, &format!("{key}-state")), "the state: {}", th.title);
                }
            }
            let i = match th.state {
                ThreadState::Working => 0,
                ThreadState::NeedsYou => 1,
                ThreadState::Failed => 2,
                ThreadState::Done => 3,
                ThreadState::Idle => 4,
            };
            seen[i] = true;
        }
        assert!(seen.iter().all(|s| *s), "the power preset has every state: {seen:?}");
        for c in &l.data.cats {
            for part in ["face", "name", "state"] {
                assert!(has(&rt, &format!("lab-cat-{}-{part}", c.id)), "{}'s {part}", c.name);
            }
        }
    }
}

#[test]
fn a_folded_project_keeps_its_amber_dot_and_the_scene_shows_the_states() {
    let mut rt = runtime(TALL, false, neko_app::scenes::SCENES.iter().find(|s| s.0 == "sidebar-lab-a-states").unwrap().1);
    let l = lab(&rt).clone();
    assert!(l.selected.as_deref().is_some_and(|id| id.starts_with("t-")), "a thread is selected");
    let folded = l.data.projects.iter().find(|p| l.is_folded(&option_a::project_key(&p.id), false)).expect("a folded project");
    assert!(has(&rt, &format!("lab-project-{}-dot", folded.id)), "the folded project says something waits in it");
    // Unfolding it takes the dot away (its rows say it).
    click(&mut rt, &format!("lab-project-{}", folded.id));
    assert!(!has(&rt, &format!("lab-project-{}-dot", folded.id)));
}

#[test]
fn folds_fold() {
    let mut rt = runtime(TALL, false, |_| {});
    open(&mut rt, Preset::Power, blank);
    let l = lab(&rt).clone();
    let p = l.data.projects[0].id.clone();
    let first = option_a::rows_of(&l, 0, &option_a::nested_threads(&l)).first().map(|t| t.id.clone()).unwrap();
    // A project folds and opens.
    assert!(has(&rt, &format!("lab-{first}")));
    click(&mut rt, &format!("lab-project-{p}"));
    assert!(!has(&rt, &format!("lab-{first}")), "the project's rows are gone when it folds");
    click(&mut rt, &format!("lab-project-{p}"));
    assert!(has(&rt, &format!("lab-{first}")));
    // "N more" shows the rest, and the shelf shows the snoozed and settled threads.
    let active = option_a::rows_of(&l, 0, &option_a::nested_threads(&l));
    assert!(active.len() > option_a::at_rest(&active), "the first project has threads behind N more");
    let hidden = active[option_a::at_rest(&active)].id.clone();
    assert!(!has(&rt, &format!("lab-{hidden}")));
    click(&mut rt, &format!("lab-project-{p}-more"));
    assert!(has(&rt, &format!("lab-{hidden}")), "N more opens the rest");
    let shelved: Vec<String> = l.threads_in(0).filter(|t| !Lab::active(t)).map(|t| t.id.clone()).collect();
    if let Some(s) = shelved.first() {
        assert!(!has(&rt, &format!("lab-{s}")), "snoozed and settled threads are out of the rows");
        click(&mut rt, &format!("lab-project-{p}-shelf"));
        assert!(has(&rt, &format!("lab-{s}")), "the quiet line opens them");
    }
    // Three cats show, the busiest first; the rest wait behind one quiet line.
    let order = option_a::cat_order(&l);
    assert!(order.len() > option_a::CATS);
    for (i, &c) in order.iter().enumerate() {
        assert_eq!(has(&rt, &format!("lab-cat-{}", l.data.cats[c].id)), i < option_a::CATS, "{} shows only among the first three", l.data.cats[c].name);
    }
    assert!(order[..option_a::CATS].iter().all(|&c| l.cat_state(c) != ThreadState::Idle), "the cats at work come first");
    // A cat that needs the person shows only what waits on them under it.
    let needy = order[0];
    assert_eq!(l.cat_state(needy), ThreadState::NeedsYou);
    for th in l.clowder(needy).filter(|t| Lab::active(t)) {
        let waits = matches!(th.state, ThreadState::NeedsYou | ThreadState::Failed);
        assert_eq!(has(&rt, &format!("lab-{}", th.id)) && th.cat == Some(needy) && option_a::nested_threads(&l).contains(&th.id), waits, "{}", th.title);
    }
    click(&mut rt, "lab-a-cats-more");
    // A cat's clowder folds under it; a napping cat starts folded.
    let (ci, cat) = l.data.cats.iter().enumerate().find(|(ci, _)| l.cat_state(*ci) == ThreadState::Idle && l.clowder(*ci).any(Lab::active)).map(|(ci, c)| (ci, c.clone())).unwrap();
    let t = l.clowder(ci).find(|t| Lab::active(t)).unwrap().id.clone();
    assert!(has(&rt, &format!("lab-cat-{}", cat.id)), "the quiet line shows the napping cats");
    assert!(!has(&rt, &format!("lab-a-cat-{}-clowder", cat.id)));
    click(&mut rt, &format!("lab-fold-cat-{}", cat.id));
    assert!(has(&rt, &format!("lab-a-cat-{}-clowder", cat.id)), "the chevron opens the clowder");
    assert_eq!(rt.elements().iter().filter(|e| e.key.as_deref() == Some(format!("lab-{t}").as_str())).count(), 1, "a clowder thread is in one row only");
    assert!(lab(&rt).selected.is_none(), "the chevron folds; it does not select");
    // The sections fold.
    click(&mut rt, "lab-a-cats-head");
    assert!(!has(&rt, &format!("lab-cat-{}", cat.id)));
    click(&mut rt, "lab-a-projects-head");
    assert!(!has(&rt, &format!("lab-project-{p}")));
    // Fold all and Open all reach every fold.
    rt.update(|s, _| s.lab.as_mut().unwrap().set_fold_all(false));
    settle(&mut rt);
    let first_cat = &l.data.cats[order[0]].id;
    assert!(has(&rt, &format!("lab-cat-{first_cat}")) && has(&rt, &format!("lab-project-{p}")));
}

#[test]
fn three_projects_show_above_the_foot_at_1280_by_800() {
    for dark in [false, true] {
        let mut rt = runtime((1280.0, 800.0), dark, |_| {});
        open(&mut rt, Preset::Power, blank);
        let l = lab(&rt).clone();
        let r = rects(&rt);
        let foot = rect(&r, "lab-a-foot")[1];
        let nested = option_a::nested_threads(&l);
        for pi in 0..3 {
            let head = rect(&r, &format!("lab-project-{}", l.data.projects[pi].id));
            let first = option_a::rows_of(&l, pi, &nested)[0].id.clone();
            let row = rect(&r, &format!("lab-{first}"));
            assert!(head[1] + head[3] <= foot && row[1] + row[3] <= foot, "dark {dark}: project {pi} and its first row end at {} over the foot at {foot}", row[1] + row[3]);
        }
    }
}

#[test]
fn a_press_selects_in_the_lab_only_and_nothing_reaches_the_daemon() {
    let mut rt = runtime(TALL, false, |_| {});
    open(&mut rt, Preset::Power, blank);
    let sent = rt.state.sends_tried.get();
    let before = format!("{:?}|{:?}|{:?}", rt.state.tasks, rt.state.workspaces, rt.state.cats);
    let l = lab(&rt).clone();
    let first = option_a::rows_of(&l, 1, &option_a::nested_threads(&l))[0].id.clone();
    click(&mut rt, &format!("lab-{first}"));
    assert_eq!(lab(&rt).selected.as_deref(), Some(first.as_str()));
    click(&mut rt, "lab-nav-needs-you");
    assert_eq!(lab(&rt).selected.as_deref(), Some("needs-you"));
    let cat = l.data.cats[option_a::cat_order(&l)[2]].id.clone();
    click(&mut rt, &format!("lab-cat-{cat}"));
    assert_eq!(lab(&rt).selected.as_deref(), Some(format!("cat:{cat}").as_str()));
    click(&mut rt, "lab-a-usage");
    click(&mut rt, "lab-nav-help");
    assert_eq!(lab(&rt).selected.as_deref(), Some("help"));
    assert_eq!(rt.state.sends_tried.get(), sent, "nothing was sent");
    assert!(rt.state.asked.is_empty() && rt.state.effects.is_empty(), "no request waits, no effect is queued");
    assert!(rt.state.open.is_none(), "no real thread opened");
    assert_eq!(format!("{:?}|{:?}|{:?}", rt.state.tasks, rt.state.workspaces, rt.state.cats), before, "the records are untouched");
    // The empty state's one button selects in the lab too.
    open(&mut rt, Preset::Empty, blank);
    assert!(has(&rt, "lab-a-empty"));
    click(&mut rt, "lab-a-add-project");
    assert_eq!(lab(&rt).selected.as_deref(), Some("add-project"));
    assert_eq!(rt.state.sends_tried.get(), sent);
}

#[test]
fn filipiuk_alignment_holds() {
    for dark in [false, true] {
        let mut rt = runtime(TALL, dark, |_| {});
        open(&mut rt, Preset::Power, |l| {
            l.selected = Some("needs-you".into());
        });
        let l = lab(&rt).clone();
        let r = rects(&rt);
        let icon = rect(&r, "lab-nav-needs-you-icon");
        let words = rect(&r, "lab-nav-needs-you-words");
        let pill = rect(&r, "lab-nav-needs-you");
        let (ix, lx) = (icon[0], words[0]);
        let near = |a: f32, b: f32, what: &str| assert!((a - b).abs() <= 0.5, "dark {dark}: {what}: {a} against {b}");
        // The section words start where the icons do; the pill reaches left past them.
        near(rect(&r, "lab-a-cats-heading")[0], ix, "Cats starts on the icons' x");
        near(rect(&r, "lab-a-projects-heading")[0], ix, "Projects starts on the icons' x");
        assert!(pill[0] <= ix - 7.5, "dark {dark}: the pill ({}) reaches left past the icons ({ix})", pill[0]);
        for id in ["new-thread", "briefing", "rounds", "usage", "settings"] {
            near(rect(&r, &format!("lab-nav-{id}-icon"))[0], ix, &format!("{id}'s icon"));
            near(rect(&r, &format!("lab-nav-{id}-words"))[0], lx, &format!("{id}'s words"));
        }
        // Help shares the foot's row with Settings: its icon stands in its own half as Settings' does in its.
        let (s, h) = (rect(&r, "lab-nav-settings"), rect(&r, "lab-nav-help"));
        near(rect(&r, "lab-nav-help-icon")[0] - h[0], rect(&r, "lab-nav-settings-icon")[0] - s[0], "Help's icon in its half");
        near(rect(&r, "lab-a-usage-title")[0], ix, "the usage card's words start on the icons' x");
        // Faces, folders and unread dots are centred on the icon column; names and titles start on the label column.
        let col = centre_x(icon);
        for c in option_a::cat_order(&l).into_iter().take(option_a::CATS).map(|c| &l.data.cats[c]) {
            near(centre_x(rect(&r, &format!("lab-cat-{}-face", c.id))), col, "a face on the icon column");
            near(rect(&r, &format!("lab-cat-{}-name", c.id))[0], lx, "a cat's name on the label column");
        }
        for p in &l.data.projects {
            near(rect(&r, &format!("lab-project-{}-mark", p.id))[0], ix, "a project's folder on the icons' x");
            near(rect(&r, &format!("lab-project-{}-name", p.id))[0], lx, "a project's name on the label column");
        }
        let nested = option_a::nested_threads(&l);
        let mut dots = 0;
        for pi in 0..l.data.projects.len() {
            let rows = option_a::rows_of(&l, pi, &nested);
            let rest = option_a::at_rest(&rows);
            for th in rows.into_iter().take(rest) {
                near(rect(&r, &format!("lab-{}-title", th.id))[0], lx, "a title on the label column");
                if th.unread {
                    near(centre_x(rect(&r, &format!("lab-{}-unread", th.id))), col, "an unread dot on the icon column");
                    dots += 1;
                }
            }
        }
        assert!(dots > 0, "some unread dot was measured");
    }
}

#[test]
fn the_extreme_preset_draws_a_bounded_number_of_rows() {
    let mut rt = runtime((1280.0, 800.0), false, |_| {});
    open(&mut rt, Preset::Extreme, blank);
    let l = lab(&rt).clone();
    assert_eq!(l.data.threads.len(), 500);
    let rows = rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("lab-t-") && k[6..].chars().all(|c| c.is_ascii_digit()))).count();
    assert!(rows <= l.data.projects.len() * ROWS + 3 * l.data.cats.len(), "{rows} thread rows for 500 threads");
    assert!(has(&rt, &format!("lab-project-{}-more", l.data.projects[0].id)), "the rest waits behind N more");
    // Open all still keeps N more and the shelf shut.
    rt.update(|s, _| s.lab.as_mut().unwrap().set_fold_all(false));
    settle(&mut rt);
    let open_rows = rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("lab-t-") && k[6..].chars().all(|c| c.is_ascii_digit()))).count();
    assert!(open_rows <= l.data.projects.len() * ROWS + 3 * l.data.cats.len(), "{open_rows} rows after Open all");
}

#[test]
fn a_new_user_is_told_what_cats_are() {
    let mut rt = runtime((1280.0, 800.0), false, |_| {});
    open(&mut rt, Preset::NewUser, blank);
    assert!(has(&rt, "lab-a-cats-none") && has(&rt, "lab-a-projects-section"));
    let r = rects(&rt);
    assert!(rect(&r, "lab-a-cats-none")[2] <= neko_app::view::SIDEBAR, "the hint wraps inside the card");
}
