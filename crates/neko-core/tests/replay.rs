//! Real Claude Code streams, replayed: each `tests/fixtures/real/<name>.jsonl` is a real run's stdout (stream-json), kept by
//! `scripts/qa/all.sh --real` and cleaned by `scripts/qa/fixture.py`, fed line by line through the stream [`Mapper`] and compared
//! with `<name>.said`, what it meant the day it was recorded (docs/knowledge/qa.md, "Replay fixtures"). So the runtime contract is
//! held to what the real CLI sends, not only to Neko's own fake. `NEKO_BLESS=1` writes the `.said` files (look at the diff).

use std::path::{Path, PathBuf};

use neko_core::claude::stream::{Mapper, Said};
use serde_json::Value;

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/real")
}

fn streams() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder()).map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "jsonl")).collect()).unwrap_or_default();
    found.sort();
    found
}

/// What a stream means, one line per thing said, and the facts every real stream must hold.
fn replay(path: &Path) -> (String, Vec<String>) {
    let text = std::fs::read_to_string(path).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let parsed: Vec<Value> = lines.iter().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let workdir = parsed.iter().find(|v| v["type"] == "system" && v["subtype"] == "init").and_then(|v| v["cwd"].as_str()).unwrap_or("").to_owned();
    let mut m = Mapper::new();
    let mut said = Vec::new();
    let mut ended = 0;
    for l in &lines {
        for s in m.feed(l, &workdir) {
            if matches!(s, Said::TurnEnded { .. }) {
                ended += 1;
            }
            said.push(format!("{s:?}"));
        }
    }
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let mut broken = Vec::new();
    if parsed.len() != lines.len() {
        broken.push(format!("{name}: {} line(s) are not JSON", lines.len() - parsed.len()));
    }
    if !m.noise.is_empty() {
        broken.push(format!("{name}: the mapper kept noise: {:?}", m.noise));
    }
    let results = parsed.iter().filter(|v| v["type"] == "result").count();
    if results != ended {
        broken.push(format!("{name}: {results} result line(s) but {ended} turn end(s)"));
    }
    if parsed.iter().any(|v| v["type"] == "system" && v["subtype"] == "init") && m.session.is_none() {
        broken.push(format!("{name}: an init line, and no session id taken from it"));
    }
    (said.join("\n") + "\n", broken)
}

#[test]
fn replay_every_recorded_real_stream() {
    let bless = std::env::var_os("NEKO_BLESS").is_some_and(|v| v == "1");
    let all = streams();
    let mut problems = Vec::new();
    for path in &all {
        let (said, broken) = replay(path);
        problems.extend(broken);
        let golden = path.with_extension("said");
        if bless {
            std::fs::write(&golden, &said).unwrap();
            continue;
        }
        match std::fs::read_to_string(&golden) {
            Ok(want) if want == said => {}
            Ok(want) => {
                let at = want.lines().zip(said.lines()).position(|(a, b)| a != b).unwrap_or(want.lines().count().min(said.lines().count()));
                problems.push(format!(
                    "{}: the mapper now says something else at line {}:\n  was: {}\n  now: {}\n(NEKO_BLESS=1 writes the new meaning, if it is right)",
                    path.display(),
                    at + 1,
                    want.lines().nth(at).unwrap_or("(nothing)"),
                    said.lines().nth(at).unwrap_or("(nothing)")
                ));
            }
            Err(_) => problems.push(format!("{} has no {}: run with NEKO_BLESS=1 and read it", path.display(), golden.display())),
        }
    }
    println!("replayed {} recorded real stream(s) from {}", all.len(), folder().display());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn replay_fixtures_hold_nothing_private() {
    // scripts/qa/fixture.py writes placeholders; this holds a fixture to them even if it was edited by hand.
    for path in streams() {
        let text = std::fs::read_to_string(&path).unwrap();
        for (i, line) in text.lines().enumerate() {
            for at in line.match_indices("/Users/").map(|(a, _)| a) {
                assert!(line[at..].starts_with("/Users/example"), "{}:{}: a home folder other than /Users/example", path.display(), i + 1);
            }
            assert!(!line.contains("/var/folders/"), "{}:{}: a temporary folder of this Mac", path.display(), i + 1);
        }
    }
}

#[test]
fn replay_measured_version_is_recorded() {
    // all.sh --real warns when `claude --version` differs from this (docs/knowledge/runtimes.md: the version last measured).
    let v = std::fs::read_to_string(folder().join("claude-version.txt")).unwrap();
    let v = v.trim();
    assert!(v.split('.').count() == 3 && v.split('.').all(|p| p.parse::<u32>().is_ok()), "claude-version.txt holds a version: {v:?}");
    let doc = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/knowledge/runtimes.md")).unwrap();
    assert!(doc.contains(v), "runtimes.md names the measured version {v}");
}
