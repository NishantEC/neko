//! A big store for load tests (docs/knowledge/qa.md, "Load"): 50 projects, 2,000 threads, 20 cats (16 at work, 4 retired), 200
//! kittens, runs with usage, and one long thread of 5,000 parts. Ignored by default; it writes where `NEKO_LOAD_OUT` says:
//!
//! ```text
//! NEKO_LOAD_OUT=/tmp/neko-load cargo test -p neko-core --test load -- --ignored --nocapture
//! ```
//!
//! Then start a debug daemon (and the app) on that folder with the fake CLI. Every name is a placeholder; nothing calls a model.

use std::path::PathBuf;
use std::time::Instant;

use neko_core::conductor::{RunBook, Who};
use neko_core::runtime::{AgentEvent, Outcome, Reported};
use neko_core::subagents::NewSubagent;
use neko_core::{Core, Place, RandomIds, SystemClock};
use neko_protocol::{Pricing, SubPlace, TaskId};

const PROJECTS: usize = 50;
const THREADS: usize = 2_000;
const CATS: usize = 20;
const KITTENS: usize = 200;
const LONG_PARTS: usize = 5_000;

fn who() -> Who {
    Who { id: "claude".into(), name: "Claude Code".into(), sign_in: "claude auth login".into(), install: "install".into(), pricing: Pricing::ApiEquivalent }
}

/// One run of `task` in `folder`: a tool call, a few words, usage; `turns` of them make the parts.
fn run(core: &mut Core, task: &TaskId, folder: &str, turns: usize, words: &str) {
    let place = Place { workdir: folder.to_owned(), branch: None, base_commit: None, repo: None, plain: true };
    let (mut b, _) = RunBook::begin(core, task, who(), place, neko_protocol::PermissionMode::Follow, None, Some(words), None).unwrap();
    for i in 0..turns {
        let now = core.now();
        b.on(core, AgentEvent::ToolStarted { id: format!("toolu_{i}"), name: "Read".into(), summary: format!("src/file_{i}.rs"), input: format!("{{\"file_path\":\"src/file_{i}.rs\"}}") }, now).unwrap();
        b.on(core, AgentEvent::ToolFinished { id: format!("toolu_{i}"), ok: true, output: "fn main() {}\n".repeat(4), exit: None }, now).unwrap();
        b.on(core, AgentEvent::TextDelta(format!("I read file {i} and the handler checks the session before the password; moving on to the next step of {words}.")), now).unwrap();
        b.on(core, AgentEvent::TextDone, now).unwrap();
    }
    let now = core.now();
    b.on(core, AgentEvent::Usage(Reported { input_tokens: 1200, output_tokens: 300, cached_tokens: 9000, cost_usd: Some(0.02), model: Some("claude-sonnet-4-5".into()), context_tokens: None, context_window: None, cache_write_tokens: Some(200) }), now).unwrap();
    b.finish(core, Outcome::Done, None, now, false).unwrap();
}

#[test]
#[ignore = "writes a big store where NEKO_LOAD_OUT says"]
fn make_a_big_store() {
    let out = PathBuf::from(std::env::var("NEKO_LOAD_OUT").expect("NEKO_LOAD_OUT: the folder to write"));
    std::fs::create_dir_all(&out).unwrap();
    assert!(!out.join("neko.sqlite3").exists(), "the folder has a store already");
    let started = Instant::now();
    let mut core = Core::open(&out.join("neko.sqlite3"), Box::new(SystemClock), Box::new(RandomIds)).unwrap();
    let mut projects = Vec::new();
    for p in 0..PROJECTS {
        let folder = out.join("folders").join(format!("acme-{p:02}"));
        std::fs::create_dir_all(&folder).unwrap();
        let added = core.add_workspace(&folder.to_string_lossy()).unwrap();
        projects.push((added.workspace.id.clone(), folder.to_string_lossy().into_owned()));
    }
    let mut cats = Vec::new();
    for c in 0..CATS {
        let name = format!("{} {c}", ["miso", "mochi", "tofu", "yuzu", "kuro"][c % 5]);
        let (cat, _) = core.create_cat(&name, None, Some(&format!("Looks after area {c}")), Some(&projects[c % PROJECTS].0)).unwrap();
        cats.push(cat.id.clone());
        if c >= 16 - 1 && c < CATS - 1 {
            // Four retired, sixteen at work at the end.
            core.retire_cat(&cat.id).unwrap();
        }
    }
    let mut threads = Vec::new();
    for t in 0..THREADS {
        let (ws, folder) = &projects[t % PROJECTS];
        let cat = (t % 10 == 0).then(|| cats[t % CATS].as_str());
        let words = format!("Fix the login redirect in module {t} of acme");
        let (task, _) = core.create_task_for(&words, Some(ws), cat).unwrap();
        run(&mut core, &task.id, folder, 1 + t % 3, &words);
        threads.push((task.id.clone(), folder.clone()));
    }
    for k in 0..KITTENS {
        let (parent, folder) = &threads[k * 7 % THREADS];
        let (sub, _) = core.create_subagent(parent, &format!("Check part {k}"), "Look at the tests and report.", NewSubagent { placement: SubPlace::Shared, after: None, draft: false }).unwrap();
        run(&mut core, &sub.id, folder, 1, "Check the tests");
    }
    // The long thread: runs of 25 turns (4 parts each, plus the person's words) until 5,000 parts.
    let (ws, folder) = &projects[0];
    let (long, _) = core.create_task_in("The long thread: refactor everything in acme", Some(ws)).unwrap();
    let mut i = 0;
    while core.store.parts_of(&long.id).unwrap().len() < LONG_PARTS {
        run(&mut core, &long.id, folder, 25, &format!("Next step {i} of the refactor"));
        i += 1;
    }
    let parts = core.store.parts_of(&long.id).unwrap().len();
    core.store.checkpoint().unwrap();
    println!("made {PROJECTS} projects, {THREADS} threads, {CATS} cats, {KITTENS} kittens and a thread of {parts} parts in {:.1} s at {}", started.elapsed().as_secs_f64(), out.display());
}
