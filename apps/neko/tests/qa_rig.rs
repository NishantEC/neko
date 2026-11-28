//! The QA rig's own checks (docs/knowledge/qa.md): its pattern language and checks of words, and every scenario in apps/neko/qa read
//! the way the rig reads it, so a scenario that cannot hold honestly is refused here rather than passing in a run.

#[path = "../examples/qa/pattern.rs"]
mod pattern;
#[path = "../examples/qa/text.rs"]
mod text;

use std::path::{Path, PathBuf};

use pattern::Pattern;
use serde_json::{Value, json};

fn found(p: &str, t: &str) -> bool {
    Pattern::new(p).unwrap_or_else(|e| panic!("{e}")).found(t)
}

#[test]
fn the_pattern_language_finds_what_it_says() {
    assert!(found("crew checked", "Crew checked? crew checked."));
    assert!(!found("^crew checked", "Crew checked"));
    assert!(found("(?i)^crew checked", "Crew checked"));
    assert!(found(r"\d+ of \d+", "held 3 of 12"));
    assert!(!found(r"^\d+$", "12a"));
    assert!(found("colou?r", "color") && found("colou?r", "colour"));
    assert!(found("^(Done|Stalled)$", "Stalled") && !found("^(Done|Stalled)$", "Done twice"));
    assert!(found("^[a-z]+ until [0-9]{2}:[0-9]{2}$", "napping until 18:00"));
    assert!(found(r"a\.b", "a.b") && !found(r"a\.b", "axb"));
    assert!(found("[^ ]+@example\\.com", "write to lee@example.com"));
    assert!(found("x{2,3}", "axxb") && !found("^x{2,3}$", "xxxx"));
    assert!(found("(?i)[a-c]+", "BBB"));
    assert!(found("", "anything"), "an empty pattern is found anywhere");
    for bad in ["(open", "close)", "[abc", "*first", "x{2"] {
        assert!(Pattern::new(bad).is_err(), "{bad} should not compile");
    }
}

#[test]
fn a_check_of_words_names_every_key_that_fails() {
    let ok = text::words("Crew checked.", &json!({"has_i": "crew checked", "matches": "(?i)^crew"}), "DIGEST.md");
    assert_eq!(ok, Ok(()));
    let err = text::words("Crew checked.", &json!({"has": "crew checked", "is": "crew", "lacks": "Crew", "matches": "^x"}), "DIGEST.md").unwrap_err();
    for part in ["no \"crew checked\"", "not exactly \"crew\"", "\"Crew\", which it must not hold", "nothing matches /^x/"] {
        assert!(err.contains(part), "{err:?} lacks {part:?}");
    }
    let every = text::every(vec![Ok(()), Err("one".into()), Err("two".into())]).unwrap_err();
    assert_eq!(every, "2 of 3 checks fail:\n- one\n- two");
    assert_eq!(text::every(vec![Err("only".into())]), Err("only".into()));
}

fn scenarios() -> Vec<(PathBuf, Value)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("qa");
    let mut out: Vec<(PathBuf, Value)> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| {
            let v = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            (p, v)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Every object anywhere in `v`.
fn objects<'a>(v: &'a Value, out: &mut Vec<&'a serde_json::Map<String, Value>>) {
    match v {
        Value::Object(o) => {
            out.push(o);
            o.values().for_each(|x| objects(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| objects(x, out)),
        _ => {}
    }
}

/// False when `want` is in `typed` only cut out of longer words: found, but never starting and ending on a word's edge.
fn whole_words(typed: &str, want: &str) -> bool {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric());
    let mut places = typed.match_indices(want).peekable();
    places.peek().is_none()
        || places.any(|(at, _)| {
            let before = typed[..at].chars().next_back();
            let after = typed[at + want.len()..].chars().next();
            !(word(before) && want.chars().next().is_some_and(char::is_alphanumeric)) && !(word(after) && want.chars().next_back().is_some_and(char::is_alphanumeric))
        })
}

#[test]
fn every_scenario_checks_honestly() {
    let all = scenarios();
    assert!(all.len() > 50, "the scenarios are where they were ({} found)", all.len());
    let mut problems = Vec::new();
    for (path, v) in &all {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        assert_eq!(v["name"].as_str(), Some(name.as_str()), "{}: its name is its file's", path.display());
        let mut objs = Vec::new();
        objects(v, &mut objs);
        // What the scenario types: the words the agent is told to write.
        let typed: Vec<&str> = v["steps"].as_array().into_iter().flatten().filter(|s| s["do"] == "type").filter_map(|s| s["text"].as_str()).collect();
        for o in &objs {
            for kind in ["sh", "file"] {
                let Some(check) = o.get(kind).and_then(Value::as_object) else { continue };
                for k in check.keys() {
                    if !text::KEYS.contains(&k.as_str()) && !["run", "path"].contains(&k.as_str()) {
                        problems.push(format!("{name}: a `{kind}` check has {k:?}, which the rig does not read (it would pass unchecked)"));
                    }
                }
            }
            if let Some(p) = o.get("matches").and_then(Value::as_str)
                && let Err(e) = Pattern::new(p)
            {
                problems.push(format!("{name}: {e}"));
            }
            // A check's words cut out of the middle of a word the agent was told to write ("rew checked" for "crew checked"):
            // say `has_i` for a difference of case, or check the whole words.
            for k in ["has", "has_i", "text", "text_i", "name", "name_i"] {
                let Some(want) = o.get(k).and_then(Value::as_str) else { continue };
                // A selector's short words (a count, a mark) are about the screen, not about what was typed.
                if !k.starts_with("has") && (want.chars().count() < 4 || !want.chars().any(char::is_alphabetic)) {
                    continue;
                }
                let all_typed = typed.join("\n");
                let (t, w) = if k.ends_with("_i") { (all_typed.to_lowercase(), want.to_lowercase()) } else { (all_typed, want.to_owned()) };
                if !w.is_empty() && !whole_words(&t, &w) {
                    problems.push(format!("{name}: {k} {want:?} cuts a word it typed short"));
                }
            }
        }
        if v["cli"].as_array().is_some_and(|c| c.iter().any(|x| x == "real")) && !name.starts_with("real-") {
            problems.push(format!("{name}: a scenario for the real CLI is named real-…, so all.sh --real finds it"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_lint_catches_the_loosened_crew_check() {
    // The check committed after a failed real run: it passes on "Crew checked" only because it dropped the first letter.
    assert!(!whole_words("write one line saying: crew checked.", "rew checked"));
    assert!(whole_words("write one line saying: crew checked.", "crew checked"));
}
