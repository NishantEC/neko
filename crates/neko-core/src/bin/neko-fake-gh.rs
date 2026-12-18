//! A stand-in for the person's `gh` (docs/knowledge/pull-requests.md). Never talks to GitHub.
//!
//! State is one JSON file, `NEKO_FAKE_GH`, that a test or the QA rig edits between calls:
//!
//! ```json
//! {"signed_in": true, "login": "asha", "repo": "acme/web", "next_number": 12, "auto": false,
//!  "pr": {"number": 12, "state": "OPEN", "draft": false, "head": "3e9b07c...", "mergeable": "MERGEABLE", "review": "",
//!         "comments": [{"id": "IC_1", "login": "lee", "body": "..."}], "reviews": [{"id": "R1", "login": "lee", "state": "CHANGES_REQUESTED", "body": "..."}],
//!         "line_comments": [{"id": 5, "login": "lee", "path": "src/lib.rs", "line": 14, "body": "..."}],
//!         "checks": [{"name": "test", "bucket": "fail", "link": "https://github.com/acme/web/actions/runs/99/job/1"}]},
//!  "logs": {"99": "text of the failed log"}}
//! ```
//!
//! With `"auto": true` the pull request follows the folder it is run in: checks fail while the branch on `origin` is the commit the
//! pull request was opened at, and pass after a new one is pushed; it reads as merged once a file named `<state>.merged` exists. Every
//! call is appended to `NEKO_FAKE_GH_LOG` (its arguments, one line). `pr merge`, and anything not listed, fails and is logged, so a test
//! can see Neko never asks for it.

use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

fn state_path() -> PathBuf {
    PathBuf::from(std::env::var("NEKO_FAKE_GH").unwrap_or_else(|_| "/nonexistent/neko-fake-gh.json".into()))
}

fn read() -> Value {
    std::fs::read_to_string(state_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({}))
}

fn write(v: &Value) {
    let _ = std::fs::write(state_path(), serde_json::to_string_pretty(v).unwrap_or_default());
}

fn rev(args: &[&str]) -> Option<String> {
    let o = Command::new("git").args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned()).filter(|s| !s.is_empty())
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn fail(words: &str, code: i32) -> ! {
    eprintln!("{words}");
    std::process::exit(code)
}

/// In `auto` mode the pull request follows the folder's remote-tracking branch.
fn auto_view(state: &mut Value) {
    if state["auto"].as_bool() != Some(true) || state["pr"].is_null() {
        return;
    }
    let branch = state["pr"]["branch"].as_str().unwrap_or("").to_owned();
    let first = state["pr"]["first_head"].as_str().unwrap_or("").to_owned();
    let head = rev(&["rev-parse", "--verify", "--quiet", &format!("refs/remotes/origin/{branch}")]).unwrap_or_else(|| first.clone());
    let failing = head == first;
    state["pr"]["head"] = json!(head);
    state["pr"]["checks"] = if failing {
        json!([{"name": "test", "bucket": "fail", "link": "https://github.com/acme/web/actions/runs/99/job/1"}, {"name": "lint", "bucket": "pass", "link": "https://github.com/acme/web/actions/runs/99/job/2"}])
    } else {
        json!([{"name": "test", "bucket": "pass", "link": "https://github.com/acme/web/actions/runs/100/job/1"}, {"name": "lint", "bucket": "pass", "link": "https://github.com/acme/web/actions/runs/100/job/2"}])
    };
    if PathBuf::from(format!("{}.merged", state_path().display())).exists() {
        state["pr"]["state"] = json!("MERGED");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Ok(log) = std::env::var("NEKO_FAKE_GH_LOG")
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log)
    {
        let _ = f.write_all(format!("{}\n", args.join(" ").replace('\n', "\\n")).as_bytes());
    }
    let mut state = read();
    auto_view(&mut state);
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["auth", "token", ..] => {
            if state["signed_in"].as_bool() == Some(true) {
                println!("gho_fake0000000000000000000000000000");
            } else {
                fail("no oauth token found for github.com", 1);
            }
        }
        ["pr", "create", ..] => {
            if state["signed_in"].as_bool() != Some(true) {
                fail("To get started with GitHub CLI, please run:  gh auth login", 4);
            }
            if !state["pr"].is_null() && state["pr"]["state"].as_str() == Some("OPEN") {
                fail("a pull request for this branch already exists", 1);
            }
            let number = state["next_number"].as_u64().unwrap_or(12);
            let head = flag(&args, "--head").unwrap_or_default();
            let first = rev(&["rev-parse", "--verify", "--quiet", &head]).or_else(|| rev(&["rev-parse", "HEAD"])).unwrap_or_default();
            let mut fresh = read();
            fresh["pr"] = json!({
                "number": number, "state": "OPEN", "draft": args.iter().any(|a| a == "--draft"), "head": first, "first_head": first,
                "branch": head, "base": flag(&args, "--base"), "title": flag(&args, "--title"), "body": flag(&args, "--body"),
                "mergeable": "MERGEABLE", "review": "", "comments": [], "reviews": [], "line_comments": [],
                "checks": [{"name": "test", "bucket": "pending", "link": ""}]
            });
            fresh["next_number"] = json!(number + 1);
            write(&fresh);
            let repo = fresh["repo"].as_str().unwrap_or("acme/web");
            println!("https://github.com/{repo}/pull/{number}");
        }
        ["pr", "view", ..] => {
            if state["pr"].is_null() {
                fail("no pull requests found", 1);
            }
            let pr = &state["pr"];
            let pick = |list: &Value, extra: bool| -> Vec<Value> {
                list.as_array()
                    .map(|a| {
                        a.iter()
                            .map(|c| {
                                let mut o = json!({"id": c["id"], "author": {"login": c["login"]}, "body": c["body"]});
                                if extra {
                                    o["state"] = c["state"].clone();
                                }
                                o
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let out = json!({
                "number": pr["number"], "url": format!("https://github.com/{}/pull/{}", state["repo"].as_str().unwrap_or("acme/web"), pr["number"]),
                "state": pr["state"], "isDraft": pr["draft"], "headRefOid": pr["head"], "baseRefName": pr["base"], "headRefName": pr["branch"],
                "mergeable": pr["mergeable"], "reviewDecision": pr["review"],
                "comments": pick(&pr["comments"], false), "reviews": pick(&pr["reviews"], true),
            });
            println!("{out}");
        }
        ["pr", "checks", ..] => {
            if state["pr"].is_null() {
                fail("no pull requests found", 1);
            }
            let checks = state["pr"]["checks"].clone();
            println!("{checks}");
            let any = |b: &str| checks.as_array().is_some_and(|a| a.iter().any(|c| c["bucket"] == b));
            std::process::exit(if any("fail") { 1 } else if any("pending") { 8 } else { 0 });
        }
        ["run", "view", id, ..] => {
            let log = state["logs"][*id].as_str().unwrap_or("test_multiply ... FAILED\nassertion failed: multiply(2, 3) == 6\n");
            print!("{log}");
        }
        ["api", "user", ..] => println!("{}", json!({"login": state["login"].as_str().unwrap_or("asha")})),
        ["api", path, ..] if path.ends_with("/comments") => {
            let list: Vec<Value> = state["pr"]["line_comments"]
                .as_array()
                .map(|a| a.iter().map(|c| json!({"id": c["id"], "user": {"login": c["login"]}, "path": c["path"], "line": c["line"], "body": c["body"]})).collect())
                .unwrap_or_default();
            println!("{}", Value::Array(list));
        }
        _ => fail("neko-fake-gh: this command is not one the fake knows", 2),
    }
}
