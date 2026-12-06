//! The checks scenes (docs/knowledge/checks.md): the Proof card running, passed, failed and offered; the Needs you card when the checks
//! kept failing; the Project page's Checks. Placeholder data only.

use neko_protocol::checks::{CheckResult, CheckSource, CheckState, Proof, ProofState, ProjectCheck, ProjectChecks};
use neko_protocol::{FailureKind, Need, NeedsItem, Part, PartBody, PartId, RunStatus, TaskStatus};

use super::{Script, open_with, run, sample_tasks, start, with_workspaces};
use crate::state::App;

fn result(name: &str, state: CheckState, ms: u64, output: &str) -> CheckResult {
    CheckResult { name: name.into(), command: format!("npm run {name}"), state, exit: (state == CheckState::Failed).then_some(1), ms, output: output.into(), changed: 0 }
}

const LINT_OUT: &str = "> acme-api@1.4.0 lint\n> eslint src\n\n/Users/example/acme-api/src/retry.ts\n  14:7  error  'limit' is assigned a value but never used  no-unused-vars\n  31:3  error  Missing return type on function  explicit-return\n\n2 problems (2 errors, 0 warnings)";

/// A transcript that ends with `proof`, with the run it checked (as the daemon writes it).
fn with_proof(s: &mut App, status: TaskStatus, run_status: RunStatus, proof: Proof) {
    let task = &sample_tasks()[1];
    let mut sc = Script::new(task, "run_1", start(s));
    sc.person("Make the retry limit configurable.");
    sc.think("The limit is a constant in retry.ts; I will read it from the config.", 2);
    sc.tool("Edit", "src/retry.ts", "{\n  \"file_path\": \"src/retry.ts\"\n}", "Edited src/retry.ts", neko_protocol::ToolState::Done, 1);
    sc.part(PartBody::Agent { text: "The retry limit now comes from `retry.limit` in the config, and the default stays at 3.".into(), done: true }, 3, true);
    let at = sc.parts.last().map_or(0, |p| p.ended_ms.unwrap_or(p.at_ms)) + 1_000;
    let seq = sc.parts.len() as u64 + 1;
    sc.parts.push(Part { id: PartId("part_checks_1".into()), task: task.id.clone(), run: Some(neko_protocol::RunId("run_1".into())), seq, at_ms: at, ended_ms: Some(at), body: PartBody::Checks { proof } });
    let r = run("run_1", task, run_status, start(s), 20);
    open_with(s, status, vec![r], vec![sc]);
}

fn proof(state: ProofState, round: u32, current: u32, results: Vec<CheckResult>) -> Proof {
    Proof { state, round, current, results, answered: false }
}

pub fn running(s: &mut App) {
    let p = proof(ProofState::Running, 1, 2, vec![result("typecheck", CheckState::Passed, 3_200, ""), result("lint", CheckState::Running, 1_400, ""), result("test", CheckState::Waiting, 0, "")]);
    with_proof(s, TaskStatus::Working, RunStatus::Running, p);
}

pub fn passed(s: &mut App) {
    let mut lint = result("lint", CheckState::Passed, 2_100, "");
    lint.changed = 3;
    let p = proof(ProofState::Done, 2, 0, vec![result("typecheck", CheckState::Passed, 3_200, ""), lint, result("test", CheckState::Passed, 64_000, "running 41 tests\n41 passed")]);
    with_proof(s, TaskStatus::Done, RunStatus::Done, p);
}

pub fn failed(s: &mut App) {
    let p = proof(ProofState::Done, 1, 0, vec![result("typecheck", CheckState::Passed, 3_200, ""), result("lint", CheckState::Failed, 2_100, LINT_OUT), result("test", CheckState::Passed, 9_800, "")]);
    with_proof(s, TaskStatus::Done, RunStatus::Done, p);
    // The card's own fold key: its part's key and the check's name.
    let seq = s.books.values().next().and_then(|b| b.parts.iter().find(|p| matches!(p.body, PartBody::Checks { .. })).map(|p| p.seq)).unwrap_or(0);
    s.flip(&format!("{}-lint", crate::task_view::kk(format!("checks-{seq}"))));
}

pub fn offer(s: &mut App) {
    let p = proof(ProofState::Offer, 1, 0, vec![result("typecheck", CheckState::Waiting, 0, ""), result("lint", CheckState::Waiting, 0, ""), result("test", CheckState::Waiting, 0, "")]);
    with_proof(s, TaskStatus::Done, RunStatus::Done, p);
}

/// Needs you: the third try failed.
pub fn giving_up(s: &mut App) {
    let p = proof(ProofState::Done, 3, 0, vec![result("typecheck", CheckState::Passed, 3_200, ""), result("lint", CheckState::Failed, 2_100, LINT_OUT)]);
    with_proof(s, TaskStatus::Failed, RunStatus::Done, p);
    let tail: Vec<&str> = LINT_OUT.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect();
    let next = format!("Still failing: lint.\n{}", tail.join("\n"));
    s.tasks[1].failure_line = "Checks still failing after 3 tries".into();
    s.tasks[1].needs_you = true;
    let t = s.tasks[1].clone();
    s.needs = vec![NeedsItem {
        id: "failure:checks".into(),
        task: t.id.clone(),
        workspace: t.workspace.clone(),
        title: t.title.clone(),
        cat: String::new(),
        cat_name: String::new(),
        since_ms: s.now_ms - 120_000,
        need: Need::Failure { failure: FailureKind::ChecksFailing, text: "Checks still failing after 3 tries".into(), next: Some(next), command: None },
        subagent: None,
    }];
    s.open_needs();
}

fn check(id: &str, name: &str, command: &str, source: CheckSource, enabled: bool) -> ProjectCheck {
    ProjectCheck { id: id.into(), name: name.into(), command: command.into(), source, enabled }
}

fn acme(s: &mut App, c: ProjectChecks) {
    // A project nothing has happened in, so the section sits near the top of the page.
    with_workspaces(s);
    let mut w = s.workspaces.iter().find(|w| w.id == "ws_acme").cloned().expect("a sample project");
    w.id = "ws_garden".into();
    w.name = "acme-api".into();
    w.folder = Some("/Users/example/acme-api".into());
    s.workspaces.retain(|x| x.id != "ws_acme");
    s.workspaces.push(w);
    s.project_open = Some("ws_garden".into());
    s.project_brings.insert("ws_garden".into(), neko_protocol::ProjectBrings { workspace: "ws_garden".into(), ..Default::default() });
    let mut c = c;
    c.workspace = "ws_garden".into();
    s.project_checks.insert("ws_garden".into(), c);
}

/// Detected from package.json, one of them switched off, the master switch on.
pub fn project(s: &mut App) {
    let checks = vec![
        check("pkg:typecheck", "typecheck", "npm run typecheck", CheckSource::Package, true),
        check("pkg:lint", "lint", "npm run lint", CheckSource::Package, true),
        check("pkg:test", "test", "npm run test", CheckSource::Package, false),
    ];
    acme(s, ProjectChecks { workspace: "ws_acme".into(), on: true, offered: true, custom: false, timeout_secs: 600, checks });
}

/// Off (the default), with the person's own command among what was read.
pub fn project_off_custom(s: &mut App) {
    let checks = vec![check("own:1", "fmt", "cargo fmt --check", CheckSource::Person, true), check("own:2", "test", "cargo test --quiet", CheckSource::Person, true)];
    acme(s, ProjectChecks { workspace: "ws_acme".into(), on: false, offered: false, custom: true, timeout_secs: 600, checks });
}

/// Nothing detected, and the form open to add one.
pub fn project_empty(s: &mut App) {
    acme(s, ProjectChecks { workspace: "ws_acme".into(), on: false, offered: false, custom: false, timeout_secs: 600, checks: Vec::new() });
}

pub fn project_form(s: &mut App) {
    project(s);
    s.open_check_form("ws_garden", Some("pkg:lint"));
}
