//! The accessibility tree of every scene, held to rules: controls have names, list rows say where they are and whether they are
//! chosen, fields are labelled, each page has one main heading, and the landmarks are there; and the structure (`structure`): no
//! control inside a control, no cut name, no named `none`, toggles say on or off, no name twice in a region; the run counter is not
//! a live region, and announcements queue with what needs the person first.

mod support;
use support::*;

fn every_scene_reads_well_to_assistive_technology(k: usize) {
    for &(name, scene) in shard(k) {
        for size in SIZES {
            let rt = runtime(size, false, scene);
            let at = format!("{name} at {}x{}", size.0, size.1);
            let all = nodes(&rt.accessibility_json());
            let children = |i: usize| all.iter().enumerate().filter(move |(_, (p, _))| *p == Some(i)).map(|(j, _)| j);
            for (i, (parent, n)) in all.iter().enumerate() {
                let role = str_of(n, "role");
                let named = !str_of(n, "name").trim().is_empty();
                // Anything the keyboard can reach has a name.
                if has(n, "actions", "focus") {
                    assert!(named, "{at}: a focusable {role} has no name: {n}");
                }
                // Anything pressable has a name too (rune-ui 0.9 hides its 40 point hit areas: no unnamed buttons round a control).
                if has(n, "actions", "click") {
                    assert!(named, "{at}: an unnamed pressable {role}: {n}");
                }
                if role.contains("text-input") || role == "text-field" {
                    assert!(named, "{at}: a field without a label: {n}");
                }
                if role == "list-box-option" {
                    let list = &all[parent.expect("an option has a list")].1;
                    let size = list.get("setSize").and_then(|v| v.as_u64()).unwrap_or(0);
                    let pos = n.get("position").and_then(|v| v.as_u64()).unwrap_or(0);
                    assert!(pos >= 1 && pos <= size, "{at}: a row without its place ({pos} of {size}): {n}");
                    // The palette's rows (rune-ui's Command) are not focusable: the field names the active one (`active_descendant`) and only
                    // that row says it is selected, so the others have no state of their own. An upstream ask (`rune-ui-in-neko.md`);
                    // below, the palette is held to exactly one selected row whenever it has rows.
                    let mut up = *parent;
                    let mut in_palette = false;
                    while let Some(p) = up {
                        in_palette |= str_of(&all[p].1, "key") == "palette";
                        up = all[p].0;
                    }
                    assert!(in_palette || has(n, "states", "selected") || has(n, "states", "unselected"), "{at}: a row that does not say whether it is chosen: {n}");
                }
                if role == "list-box" {
                    let chosen = children(i).filter(|&c| has(&all[c].1, "states", "selected")).count();
                    assert!(chosen <= 1, "{at}: {chosen} rows chosen in one list");
                    assert!(named, "{at}: a list without a name");
                }
            }
            structure(&at, &all);
            if let Some(p) = all.iter().position(|(_, n)| str_of(n, "key") == "palette") {
                let in_it = |mut i: usize| {
                    while let Some(up) = all[i].0 {
                        if up == p {
                            return true;
                        }
                        i = up;
                    }
                    false
                };
                let rows: Vec<usize> = (0..all.len()).filter(|&i| str_of(&all[i].1, "role") == "list-box-option" && in_it(i)).collect();
                let chosen = rows.iter().filter(|&&i| has(&all[i].1, "states", "selected")).count();
                assert_eq!(chosen, usize::from(!rows.is_empty()), "{at}: the palette has one chosen row when it has rows");
            }
            // A modal panel (the context ring's) hides the page from assistive technology by design: it is named, and the page's
            // own rules hold again once it closes.
            if let Some((_, m)) = all.iter().find(|(_, n)| has(n, "states", "modal")) {
                assert!(!str_of(m, "name").trim().is_empty(), "{at}: a modal panel without a name: {m}");
                continue;
            }
            let h1 = all.iter().filter(|(_, n)| str_of(n, "role") == "heading" && n.get("level").and_then(|v| v.as_u64()) == Some(1)).count();
            assert_eq!(h1, 1, "{at}: one main heading");
            assert!(all.iter().any(|(_, n)| str_of(n, "role") == "main"), "{at}: a main landmark");
            if size.0 >= 1000.0 {
                assert!(all.iter().any(|(_, n)| str_of(n, "role") == "navigation"), "{at}: the sidebar is a navigation landmark");
            }
            // The open task is the chosen row.
            if let Some(open) = &rt.state.open {
                // A subagent has no row of its own: its thread's row is the chosen one.
                let id = rt.state.tasks.iter().find(|t| &t.id == open).and_then(|t| t.subagent.as_ref().map(|s| s.root.clone())).unwrap_or_else(|| open.clone());
                // A cat's own thread is not a thread row: its cat's row is the chosen one (when the cat is among Home's top six). Any
                // other thread always has its row in its project's card (`sidebar::draw::project_card`), and is chosen there.
                let own = rt.state.cattain_of(&id).map(|c| c.id.clone());
                if own.as_ref().is_some_and(|c| !all.iter().any(|(_, n)| str_of(n, "key") == format!("cat-{c}"))) {
                    continue;
                }
                let want = own.as_ref().map_or_else(|| format!("thread-{}", id.0), |c| format!("cat-{c}"));
                let row = all.iter().find(|(_, n)| str_of(n, "key") == want).map(|(_, n)| n.clone());
                if size.0 >= 1000.0 {
                    assert!(row.is_some_and(|r| has(&r, "states", "selected")), "{at}: the open thread's row is selected");
                }
            }
        }
    }
}
scene_shards!(every_scene_reads_well_to_assistive_technology);

/// The roles that are one control: nothing the keyboard reaches may sit inside one (assistive technology reads a button inside a
/// button as one control, and cannot reach the inner one). rune-ui's Tabs put a close button inside a closable tab: an upstream ask
/// (`docs/knowledge/rune-ui-in-neko.md`), so `tab` is not held to it yet.
const CONTROLS: [&str; 10] = ["button", "link", "checkbox", "switch", "radio", "menuitem", "menuitemcheckbox", "menuitemradio", "list-box-option", "toggle-button"];

/// The roles that say on or off, and must say which.
const TOGGLES: [&str; 4] = ["checkbox", "switch", "menuitemcheckbox", "toggle-button"];

/// Where a name must be unique: the nearest of these round a control (a landmark, a dialog, a group, a list's item).
const REGIONS: [&str; 17] = ["main", "navigation", "complementary", "region", "dialog", "alertdialog", "banner", "contentinfo", "search", "form", "group", "listitem", "list-item", "article", "row", "toolbar", "tabpanel"];

/// The structure, not only that names exist: no control inside a control, no "…" inside a control's name (a cut name is read; only
/// a trailing "…", a command that asks for more, is the Mac's), a `none` role carries no name or state, toggles say on or off, and no
/// two controls in one region share a name ("Stop" twice: which one?).
fn structure(at: &str, all: &[(Option<usize>, serde_json::Value)]) {
    let up = |mut i: usize| {
        let mut v = Vec::new();
        while let Some(p) = all[i].0 {
            v.push(p);
            i = p;
        }
        v
    };
    let mut names: std::collections::HashMap<(usize, String), usize> = std::collections::HashMap::new();
    for (i, (_, n)) in all.iter().enumerate() {
        let role = str_of(n, "role");
        let name = str_of(n, "name");
        let focusable = has(n, "actions", "focus");
        let control = focusable || has(n, "actions", "click");
        if focusable && let Some(outer) = up(i).into_iter().find(|&a| CONTROLS.contains(&str_of(&all[a].1, "role"))) {
            let o = &all[outer].1;
            panic!("{at}: a focusable {role} \"{name}\" inside the {} \"{}\" ({})", str_of(o, "role"), str_of(o, "name"), str_of(n, "key"));
        }
        if control {
            let cut = name.trim_end().strip_suffix('…').unwrap_or(name);
            assert!(!cut.contains('…'), "{at}: a control's name is cut (\"…\" inside it): {role} \"{name}\" ({})", str_of(n, "key"));
        }
        if role == "none" {
            assert!(name.is_empty() && n.get("states").is_none() && n.get("description").is_none(), "{at}: a role none carries a name or state: {n}");
        }
        if TOGGLES.contains(&role) {
            let said = ["checked", "unchecked", "mixed"].iter().any(|s| has(n, "states", s));
            assert!(said, "{at}: a {role} that does not say on or off: {n}");
        }
        if control && !name.is_empty() {
            let region = up(i).into_iter().find(|&a| REGIONS.contains(&str_of(&all[a].1, "role"))).unwrap_or(0);
            *names.entry((region, name.to_owned())).or_default() += 1;
        }
    }
    for ((region, name), count) in names {
        assert!(count == 1, "{at}: duplicate name {name} ({count} controls in one {} \"{}\")", str_of(&all[region].1, "role"), str_of(&all[region].1, "name"));
    }
    // What stops a run or answers a request names its target anywhere in the window, not only in its region: two controls both read
    // "Stop" (the thread's and a kitten's), or two "Approve", and the person cannot tell which one acts on what.
    for verb in CONSEQUENTIAL {
        let count = all.iter().filter(|(_, n)| (has(n, "actions", "focus") || has(n, "actions", "click")) && str_of(n, "name") == verb).count();
        assert!(count <= 1, "{at}: duplicate name {verb} ({count} controls in the window; name each by what it acts on, like \"Stop Kitten 1\")");
    }
}

/// The words of controls that stop a run or answer a request: alone, each may appear once in a window.
const CONSEQUENTIAL: [&str; 6] = ["Stop", "Allow once", "Always allow", "Deny", "Approve", "Decline"];

#[test]
fn nothing_in_the_band_talks_while_a_run_works() {
    // The run counter was a polite live region that spoke at every step (roast batch 5); the band now has no counter, and nothing in
    // the window but the conversation (rune-ui's log, an upstream ask: `rune-ui-in-neko.md`) is a live region while a run works.
    let rt = runtime((1200.0, 800.0), false, scenes().iter().find(|s| s.0 == "task-working").unwrap().1);
    let all = nodes(&rt.accessibility_json());
    assert!(!all.iter().any(|(_, n)| str_of(n, "key") == "run-counter"), "no run counter");
    let live: Vec<String> = all
        .iter()
        .map(|(_, n)| n)
        .filter(|n| n.get("states").and_then(|s| s.as_array()).is_some_and(|s| s.iter().any(|x| x.as_str().is_some_and(|x| x.starts_with("live")))))
        // The conversation (`log`), and Rune's own announcer (an empty `status`: what `Tx::announce` says goes through it, once).
        .filter(|n| str_of(n, "role") != "log" && !str_of(n, "name").is_empty())
        .map(|n| n.to_string())
        .collect();
    assert!(live.is_empty(), "live regions while a run works: {live:?}");
}

#[test]
fn what_needs_the_person_is_announced_first_and_assertively_even_when_more_arrives_in_the_same_drain() {
    let mut s = neko_app::headless_state();
    let mut tasks = neko_app::scenes::sample_tasks();
    tasks.truncate(2);
    for t in &mut tasks {
        t.status = neko_protocol::TaskStatus::Working;
    }
    for t in tasks.clone() {
        s.change(neko_protocol::Change::TaskCreated { task: t });
    }
    let _ = s.take_announcement();
    let (mut a, mut b) = (tasks[0].clone(), tasks[1].clone());
    a.status = neko_protocol::TaskStatus::NeedsYou;
    b.status = neko_protocol::TaskStatus::Done;
    // One drain: a thread needs the person, then another finishes.
    s.change(neko_protocol::Change::TaskUpdated { task: a.clone() });
    s.change(neko_protocol::Change::TaskUpdated { task: b.clone() });
    let (words, urgent) = s.take_announcement().expect("something is said");
    assert!(words.starts_with(&format!("{} is waiting for you", a.title)), "{words}");
    assert!(words.contains(&format!("{} is done", b.title)), "the polite line follows, not lost: {words}");
    assert!(urgent, "at assertive priority");
    assert_eq!(s.take_announcement(), None, "said once");
}
