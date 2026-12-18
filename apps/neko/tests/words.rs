//! The words the person reads (docs/knowledge/cats.md, the glossary): a long-lived named agent is a cat, the threads it runs are its
//! clowder, the helpers a thread starts are kittens. Code keeps its older names (`cattain_*`, `crew_of`, `subagent`), but none of them
//! may reach a screen: not a label, a tooltip, an accessibility name, a notification or the Briefing, and no raw task id or file name
//! stands in for a thread. Every scene is read, at one size, in light, with everything it shows.

mod support;
use support::*;

use neko_app::notify::{Whose, briefing_note, note_for};

/// Why a text is banned, or `None`. Matched without case; "crew" only as a whole word; a thread's id is `task_` and 26 capitals or
/// digits.
fn banned(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    if lower.contains("cattain") {
        return Some("cattain");
    }
    if lower.contains("captain") {
        return Some("captain");
    }
    if lower.contains("subagent") {
        return Some("subagent");
    }
    let bytes = lower.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut from = 0;
    while let Some(i) = lower[from..].find("crew") {
        let at = from + i;
        let mut end = at + 4;
        if bytes.get(end) == Some(&b's') {
            end += 1;
        }
        if (at == 0 || !word(bytes[at - 1])) && (end >= bytes.len() || !word(bytes[end])) {
            return Some("crew");
        }
        from = at + 4;
    }
    let raw = text.as_bytes();
    let mut from = 0;
    while let Some(i) = text[from..].find("task_") {
        let start = from + i + 5;
        if raw.len() >= start + 26 && raw[start..start + 26].iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            return Some("a raw task id");
        }
        from = start;
    }
    None
}

/// Every string of the accessibility tree that is a word for a person (not a key, a role or an id).
fn spoken(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        // The palette names its active row by the row's key (`palette-thread:task_…`): an identifier, not words.
        serde_json::Value::String(s) if s.starts_with("palette-") => {}
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(a) => a.iter().for_each(|x| spoken(x, out)),
        serde_json::Value::Object(o) => {
            for (k, x) in o {
                if !matches!(k.as_str(), "key" | "role" | "id" | "path") {
                    spoken(x, out);
                }
            }
        }
        _ => {}
    }
}

fn no_scene_says_cattain_captain_crew_subagent_or_a_task_id(k: usize) {
    let mut hits = Vec::new();
    for &(name, scene) in shard(k) {
        let rt = runtime((1200.0, 800.0), false, scene);
        let mut words: Vec<(&str, String)> = Vec::new();
        for e in rt.elements() {
            for (what, text) in [("text", &e.text), ("label", &e.label), ("tooltip", &e.help), ("description", &e.description), ("value", &e.selected)] {
                if let Some(t) = text {
                    words.push((what, t.clone()));
                }
            }
        }
        let mut tree = Vec::new();
        spoken(&rt.accessibility_json(), &mut tree);
        words.extend(tree.into_iter().map(|t| ("accessibility", t)));
        words.push(("window title", rt.state.window_title()));
        // What would be posted for each thing that needs the person, in a thread of theirs, in a cat's own and in a cat's clowder.
        for item in &rt.state.needs {
            for whose in [rt.state.whose(&item.task), Whose::Thread, Whose::Cattain("miso".into()), Whose::Crew("miso".into())] {
                let n = note_for(item, &whose);
                words.push(("notification title", n.title));
                words.push(("notification body", n.body));
            }
        }
        if let Some(b) = &rt.state.briefing {
            let body = neko_app::briefing::note_body(b, &|t| rt.state.whose(t));
            let n = briefing_note(&b.counts(), &body);
            words.push(("catch up notification title", n.title));
            words.push(("catch up notification body", n.body));
        }
        for (what, text) in words {
            if let Some(why) = banned(&text) {
                hits.push(format!("{name}: {what} says {why}: {text:?}"));
            }
        }
    }
    hits.sort();
    hits.dedup();
    assert!(hits.is_empty(), "{} words a person must not read:\n{}", hits.len(), hits.join("\n"));
}
scene_shards!(no_scene_says_cattain_captain_crew_subagent_or_a_task_id);

#[test]
fn the_matcher_matches_what_it_should() {
    for bad in ["New Cattain…", "cattains", "Retired captain", "miso's crew", "Crews", "crew thread", "Subagent 1", "the subagents", "task_01ARZ3NDEKTSV4RRFFQ69G5FAV"] {
        assert!(banned(bad).is_some(), "{bad:?} is banned");
    }
    for fine in ["New cat…", "miso's clowder", "Kitten 1.2", "3 kittens", "screws", "task_01arz3ndektsv4rrffq69g5fav", "task_SHORT", "a crewneck"] {
        assert!(banned(fine).is_none(), "{fine:?} is fine");
    }
}
