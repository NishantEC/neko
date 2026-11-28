//! The rig's checks of words, honest by construction (docs/knowledge/qa.md, "Checks of words"): a command's output or a file holds
//! `has` (exactly, case and all), `has_i` (ignoring case), `is` (the whole of it), `matches` (a pattern, `pattern.rs`), and lacks
//! `lacks`. Every key given must hold, and a failure names each one that does not. A check is never made to pass by cutting its
//! words short: `has_i` says outright that case does not matter.

use serde_json::Value;

use crate::pattern::Pattern;

/// The keys a check of words may have.
#[allow(dead_code)]
pub const KEYS: [&str; 5] = ["has", "has_i", "is", "matches", "lacks"];

/// Whether `text` passes every key of `spec` that is there. `what` names where the words came from, for the reason.
pub fn words(text: &str, spec: &Value, what: &str) -> Result<(), String> {
    let mut fails = Vec::new();
    if let Some(h) = spec["has"].as_str()
        && !text.contains(h)
    {
        fails.push(format!("no {h:?}"));
    }
    if let Some(h) = spec["has_i"].as_str()
        && !text.to_lowercase().contains(&h.to_lowercase())
    {
        fails.push(format!("no {h:?} in any case"));
    }
    if let Some(h) = spec["is"].as_str()
        && text != h
    {
        fails.push(format!("not exactly {h:?}"));
    }
    if let Some(p) = spec["matches"].as_str() {
        match Pattern::new(p) {
            Ok(pat) if pat.found(text) => {}
            Ok(_) => fails.push(format!("nothing matches /{p}/")),
            Err(e) => fails.push(e),
        }
    }
    if let Some(h) = spec["lacks"].as_str()
        && text.contains(h)
    {
        fails.push(format!("{h:?}, which it must not hold"));
    }
    if fails.is_empty() { Ok(()) } else { Err(format!("{what} holds {:?}: {}", short(text, 160), fails.join("; "))) }
}

/// Every result, not the first failure: "2 of 3 checks fail:" and each reason on a line of its own.
pub fn every(results: Vec<Result<(), String>>) -> Result<(), String> {
    let n = results.len();
    let fails: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    match fails.len() {
        0 => Ok(()),
        1 if n == 1 => Err(fails.into_iter().next().unwrap_or_default()),
        k => Err(format!("{k} of {n} checks fail:\n{}", fails.iter().map(|f| format!("- {}", f.replace('\n', "\n  "))).collect::<Vec<_>>().join("\n"))),
    }
}

fn short(s: &str, n: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n { one } else { format!("{}…", one.chars().take(n).collect::<String>()) }
}
