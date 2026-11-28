//! The docs lint: what the documents say is held to the code, so a stale line fails a test instead of misleading a reader.
//!
//! - `docs/knowledge/store.md` names every store version (a migration added without its line fails here).
//! - `docs/knowledge/qa.md` names every scenario in `apps/neko/qa/`.
//! - Every document quotes the run limits as the constants have them (runs across Neko, subagents per thread, depth, unfinished).
//! - Words that went stale: `docs/architecture.md` does not say which slice it describes.
//! - Neko's words (cats, a cat's clowder, kittens): no "Cattain" or "crew" in what the person sees. Ignored until the words batch
//!   renames them; `cargo test -p neko-core --test docs -- --ignored` lists what is left.

use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(repo().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The store versions from 2 to `upto` that `doc` never names as "version N" (any case).
fn missing_versions(doc: &str, upto: i64) -> Vec<i64> {
    let lower = doc.to_lowercase();
    (2..=upto)
        .filter(|n| {
            let want = format!("version {n}");
            !lower.match_indices(&want).any(|(at, _)| !lower[at + want.len()..].starts_with(|c: char| c.is_ascii_digit()))
        })
        .collect()
}

#[test]
fn docs_store_md_names_every_migration() {
    let missing = missing_versions(&read("docs/knowledge/store.md"), neko_core::store::SCHEMA_VERSION);
    assert!(missing.is_empty(), "docs/knowledge/store.md has no line for store version(s) {missing:?}: say what each migration adds");
}

#[test]
fn docs_lint_catches_a_migration_with_no_line() {
    let doc = read("docs/knowledge/store.md");
    let next = neko_core::store::SCHEMA_VERSION + 1;
    assert_eq!(missing_versions(&doc, next), vec![next], "a migration added without a store.md line is found");
    assert_eq!(missing_versions("Version 2 adds a; version 3 adds b; version 30 adds c.", 4), vec![4]);
}

#[test]
fn docs_qa_md_names_every_scenario() {
    let qa = read("docs/knowledge/qa.md");
    let mut missing = Vec::new();
    for e in std::fs::read_dir(repo().join("apps/neko/qa")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "json") {
            let name = p.file_stem().unwrap().to_string_lossy().into_owned();
            if !qa.contains(&format!("`{name}`")) {
                missing.push(name);
            }
        }
    }
    missing.sort();
    assert!(missing.is_empty(), "docs/knowledge/qa.md does not name these scenarios (in backticks): {missing:?}");
}

/// Every number written just before `suffix` in `text` (white space folded), with its place.
fn numbers_before(text: &str, suffix: &str) -> Vec<(usize, String)> {
    text.match_indices(suffix)
        .filter_map(|(at, _)| {
            let head = &text[..at];
            let digits: String = head.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
            let before = head[..head.len() - digits.len()].chars().next_back();
            (!digits.is_empty() && !before.is_some_and(|c| c.is_alphanumeric() || c == '.')).then_some((at, digits))
        })
        .collect()
}

/// Every number written just after `prefix`.
fn numbers_after(text: &str, prefix: &str) -> Vec<(usize, String)> {
    text.match_indices(prefix)
        .filter_map(|(at, _)| {
            let digits: String = text[at + prefix.len()..].chars().take_while(char::is_ascii_digit).collect();
            (!digits.is_empty()).then_some((at, digits))
        })
        .collect()
}

#[test]
fn docs_quote_the_run_limits_from_the_constants() {
    let runs = neko_protocol::RUNS_ACROSS_NEKO.to_string();
    let per_thread = neko_protocol::SUBAGENTS_PER_THREAD.to_string();
    let depth = neko_protocol::SUBAGENT_DEPTH.to_string();
    let live = neko_core::subagents::MAX_LIVE_PER_THREAD.to_string();
    let before: [(&str, &str); 7] = [
        (" runs across", &runs),
        (" runs at once across", &runs),
        (" runs are going", &runs),
        (" subagents of a thread", &per_thread),
        (" kittens of a thread", &per_thread),
        (" per thread, ", &per_thread),
        (" unfinished per", &live),
    ];
    let after: [(&str, &str); 2] = [("thread, depth ", &depth), ("at most ", "")];
    let mut wrong = Vec::new();
    let mut docs: Vec<PathBuf> = vec![repo().join("docs/architecture.md"), repo().join("README.md")];
    for dir in ["docs/knowledge", "docs"] {
        for e in std::fs::read_dir(repo().join(dir)).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "md") && !docs.contains(&p) {
                docs.push(p);
            }
        }
    }
    for path in &docs {
        let text: String = std::fs::read_to_string(path).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        let name = path.strip_prefix(repo()).unwrap_or(path).display().to_string();
        for (suffix, want) in before {
            for (at, n) in numbers_before(&text, suffix) {
                if n != want {
                    wrong.push(format!("{name}: \"…{n}{suffix}…\" (near {:?}), but the limit is {want}", &text[at.saturating_sub(40)..at]));
                }
            }
        }
        for (prefix, want) in after {
            for (at, n) in numbers_after(&text, prefix) {
                // "at most N levels" is the depth; other "at most"s are other limits.
                let rest = &text[at + prefix.len() + n.len()..];
                let want = if prefix == "at most " { if rest.starts_with(" levels") { depth.as_str() } else { continue } } else { want };
                if n != want {
                    wrong.push(format!("{name}: \"{prefix}{n}\", but the limit is {want}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "documents quote run limits the code does not have:\n{}", wrong.join("\n"));
}

#[test]
fn docs_architecture_does_not_say_which_slice_it_describes() {
    let a = read("docs/architecture.md");
    assert!(!a.contains("(slice S"), "docs/architecture.md says which slice it describes; it describes what is built now");
}

/// String literals in the app's own code that a person reads (they hold a space, or start with a capital) and use a word given up.
fn given_up_words() -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![repo().join("apps/neko/src")];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if p.extension().is_none_or(|x| x != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            for (i, line) in text.lines().enumerate() {
                let code = line.trim_start();
                if code.starts_with("//") || code.starts_with("#[") {
                    continue;
                }
                for lit in line.split('"').skip(1).step_by(2) {
                    let seen = lit.contains(' ') || lit.starts_with(|c: char| c.is_uppercase());
                    let lower = lit.to_lowercase();
                    let crew_word = lower.split(|c: char| !c.is_alphanumeric()).any(|w| w == "crew" || w == "crews");
                    if seen && (lower.contains("cattain") || crew_word) {
                        found.push(format!("{}:{}: {lit:?}", p.strip_prefix(repo()).unwrap_or(&p).display(), i + 1));
                    }
                }
            }
        }
    }
    found.sort();
    found
}

#[test]
#[ignore = "expected to fail until the words batch renames Cattain and crew in the app (roast r1): cats, a cat's clowder, kittens"]
fn docs_the_app_says_cats_and_clowder_not_cattain_or_crew() {
    let found = given_up_words();
    assert!(found.is_empty(), "{} string(s) the person reads still say Cattain or crew:\n{}", found.len(), found.join("\n"));
}
