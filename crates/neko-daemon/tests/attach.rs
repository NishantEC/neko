//! Attachments, `@` and `/` (docs/knowledge/composer.md, "Attachments, @ and /"), in the real daemon with the fake CLI recording exactly
//! what it was given (`NEKO_FAKE_RECORD`). Every wait has a deadline.

mod support;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use neko_protocol::attach::{self, AttachmentIn};
use neko_protocol::client::Client;
use neko_protocol::*;
use serde_json::Value;
use support::*;

const T: Duration = Duration::from_secs(30);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A repository with a few files, the person's commands and skills, in a folder of its own.
fn repo(d: &Daemon) -> PathBuf {
    let r = d.dir.join("acme-api");
    std::fs::create_dir_all(r.join("src")).unwrap();
    std::fs::create_dir_all(r.join(".claude/commands")).unwrap();
    std::fs::create_dir_all(r.join(".claude/skills/deploy")).unwrap();
    git(&r, &["init", "-q", "-b", "main"]);
    git(&r, &["config", "user.name", "Asha"]);
    git(&r, &["config", "user.email", "asha@example.com"]);
    git(&r, &["config", "commit.gpgsign", "false"]);
    std::fs::write(r.join("README.md"), "# Acme\n").unwrap();
    std::fs::write(r.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(r.join("src/composer.rs"), "// composer\n").unwrap();
    std::fs::write(r.join(".gitignore"), "target/\n").unwrap();
    std::fs::create_dir_all(r.join("target")).unwrap();
    std::fs::write(r.join("target/junk.o"), "x").unwrap();
    std::fs::write(r.join(".claude/commands/review.md"), "---\ndescription: Review the diff like a careful colleague\n---\nReview it.\n").unwrap();
    std::fs::write(r.join(".claude/commands/ship.md"), "# Ship the branch\n\nSteps\n").unwrap();
    std::fs::write(r.join(".claude/skills/deploy/SKILL.md"), "---\nname: deploy\ndescription: Deploy the app to staging\n---\nSteps\n").unwrap();
    git(&r, &["add", "-A"]);
    git(&r, &["commit", "-q", "-m", "first"]);
    // A file the person has not added yet still counts.
    std::fs::write(r.join("src/new_idea.rs"), "// new\n").unwrap();
    r
}

fn start(name: &str) -> (Daemon, PathBuf) {
    let dir = temp_dir(name);
    let rec = dir.join("record.jsonl");
    let rec_s = rec.to_string_lossy().into_owned();
    (Daemon::start_with(dir, &[("NEKO_FAKE_RECORD", &rec_s)]), rec)
}

fn watcher(d: &Daemon) -> Client {
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    c
}

fn add(c: &mut Client, folder: &Path) -> Workspace {
    match c.request(Request::AddWorkspace { folder: folder.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    }
}

fn create(c: &mut Client, words: &str, workspace: Option<&Workspace>, in_folder: bool) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: workspace.map(|w| w.id.clone()), in_folder, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn transcript(c: &mut Client, task: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: task.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn settled(c: &mut Client, task: &TaskId, runs: usize) -> Transcript {
    let end = Instant::now() + T;
    loop {
        let t = transcript(c, task);
        if t.runs.len() == runs && t.runs.iter().all(|r| r.status != RunStatus::Running) && t.task.status != TaskStatus::Working {
            return t;
        }
        assert!(Instant::now() < end, "timed out waiting for {runs} finished run(s); {:?}", t.runs.iter().map(|r| r.status).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn agent_words(t: &Transcript) -> String {
    t.parts.iter().filter_map(|p| if let PartBody::Agent { text, .. } = &p.body { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n")
}

fn record(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// The `content` of every user message the CLI read, in order.
fn user_contents(path: &Path) -> Vec<Value> {
    record(path).iter().filter(|v| v["stdin"]["type"] == "user").map(|v| v["stdin"]["message"]["content"].clone()).collect()
}

fn pasted(name: &str, bytes: &[u8]) -> AttachmentIn {
    AttachmentIn { name: name.into(), path: None, data: Some(attach::encode(bytes)) }
}

fn attached(c: &mut Client, task: &TaskId, words: &str, items: Vec<AttachmentIn>) -> Reply {
    c.request(Request::FollowUpAttached { task: task.clone(), words: words.into(), mode: None, attachments: items }).unwrap()
}

/// A tiny but valid-looking PNG: the signature and a few bytes (Neko checks the name and the size, not the pixels).
const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];

#[test]
fn a_pasted_picture_reaches_the_cli_as_an_image_block_and_stays_in_the_words() {
    let (d, rec) = start("attach-image");
    let mut c = watcher(&d);
    let t = create(&mut c, "Start [fake:plain]", None, false);
    settled(&mut c, &t.id, 1);
    let sent = attached(&mut c, &t.id, "What is wrong in Image #1? [fake:see]", vec![pasted("Image 1.png", PNG)]);
    assert!(matches!(sent, Reply::Sent { .. }), "{sent:?}");
    let t = settled(&mut c, &t.id, 2);
    // The CLI's second message: an image block, then the words with their attachment line.
    let second = user_contents(&rec).pop().unwrap();
    let blocks = second.as_array().unwrap();
    assert_eq!(blocks.len(), 2, "{second}");
    assert_eq!(blocks[0]["type"], "image");
    assert_eq!(blocks[0]["source"]["type"], "base64");
    assert_eq!(blocks[0]["source"]["media_type"], "image/png");
    assert_eq!(attach::decode(blocks[0]["source"]["data"].as_str().unwrap()).unwrap(), PNG);
    assert_eq!(blocks[1]["type"], "text");
    let words = blocks[1]["text"].as_str().unwrap();
    assert!(words.starts_with("What is wrong in Image #1?"), "{words}");
    let (_, found) = attach::split(words);
    assert_eq!(found.len(), 1);
    assert!(found[0].image && found[0].label == "Image #1" && found[0].name() == "Image 1.png");
    // The transcript keeps the words with their line: the screen draws the picture from it. The file is where the line says.
    let person = t.parts.iter().rev().find_map(|p| if let PartBody::Person { text } = &p.body { Some(text.clone()) } else { None }).unwrap();
    assert!(person.contains("[Image #1: "), "{person}");
    assert_eq!(std::fs::read(&found[0].path).unwrap(), PNG);
    assert!(agent_words(&t).contains("I see 1 picture(s): Image #1 is image/png, 12 bytes"), "{}", agent_words(&t));
}

#[test]
fn a_file_is_copied_in_and_named_as_a_path_with_no_image_block() {
    let (d, rec) = start("attach-file");
    let mut c = watcher(&d);
    let repo = repo(&d);
    let ws = add(&mut c, &repo);
    let t = create(&mut c, "Start [fake:mcp] write NOTES.md hello", Some(&ws), true);
    settled(&mut c, &t.id, 1);
    let brief = d.dir.join("brief.txt");
    std::fs::write(&brief, "the brief").unwrap();
    let sent = attached(&mut c, &t.id, "Read the brief [fake:see]", vec![AttachmentIn { name: "brief.txt".into(), path: Some(brief.to_string_lossy().into_owned()), data: None }]);
    assert!(matches!(sent, Reply::Sent { .. }), "{sent:?}");
    settled(&mut c, &t.id, 2);
    let second = user_contents(&rec).pop().unwrap();
    assert_eq!(second.as_array().unwrap().len(), 1, "a file is a path in the words, not a block: {second}");
    let (words, found) = attach::split(second[0]["text"].as_str().unwrap());
    assert_eq!(words, "Read the brief [fake:see]");
    assert_eq!(found.len(), 1);
    assert!(!found[0].image && found[0].path.starts_with(&*repo.canonicalize().unwrap().to_string_lossy()) || found[0].path.starts_with(&*repo.to_string_lossy()), "{}", found[0].path);
    assert!(found[0].path.contains("/.neko/attachments/") && found[0].path.ends_with("/brief.txt"));
    assert_eq!(std::fs::read_to_string(&found[0].path).unwrap(), "the brief");
    // The folder ignores itself: git sees nothing of it, and Commit… offers none of it.
    assert_eq!(std::fs::read_to_string(repo.join(".neko/.gitignore")).unwrap(), "*\n");
    assert!(!git(&repo, &["status", "--porcelain", "--untracked-files=all"]).contains(".neko"), "git status shows .neko");
    let Reply::CommitPlan { plan } = c.request(Request::GetCommit { task: t.id.clone() }).unwrap() else { panic!("commit plan") };
    let plan = plan.expect("a plan: the thread has changes to offer");
    assert!(plan.files.iter().all(|f| !f.path.contains(".neko")), "{:?}", plan.files.iter().map(|f| &f.path).collect::<Vec<_>>());
}

#[test]
fn what_is_too_big_or_too_many_or_gone_is_refused_in_words_and_nothing_is_kept() {
    let (d, rec) = start("attach-limits");
    let mut c = watcher(&d);
    let t = create(&mut c, "Start [fake:plain]", None, false);
    settled(&mut c, &t.id, 1);
    let size = |r: &Reply| if let Reply::Error { message, .. } = r { message.clone() } else { panic!("not refused: {r:?}") };
    let big_picture = pasted("big.png", &vec![7u8; (attach::MAX_IMAGE_BYTES + 1) as usize]);
    assert!(size(&attached(&mut c, &t.id, "x", vec![big_picture])).contains("5 MB"));
    let huge = d.dir.join("huge.bin");
    std::fs::File::create(&huge).unwrap().set_len(attach::MAX_FILE_BYTES + 1).unwrap();
    let words = size(&attached(&mut c, &t.id, "x", vec![AttachmentIn { name: "huge.bin".into(), path: Some(huge.to_string_lossy().into_owned()), data: None }]));
    assert!(words.contains("huge.bin") && words.contains("20 MB"), "{words}");
    assert!(size(&attached(&mut c, &t.id, "x", vec![AttachmentIn { name: "gone.txt".into(), path: Some("/nonexistent/gone.txt".into()), data: None }])).contains("not there"));
    let many: Vec<AttachmentIn> = (0..=attach::MAX_PER_MESSAGE).map(|i| pasted(&format!("n{i}.png"), PNG)).collect();
    assert!(size(&attached(&mut c, &t.id, "x", many)).contains("10 attachments"));
    // Nothing was sent, nothing was kept.
    assert_eq!(transcript(&mut c, &t.id).runs.len(), 1);
    assert_eq!(user_contents(&rec).len(), 1);
}

#[test]
fn the_menus_list_a_projects_files_skills_and_commands_and_no_project_says_so() {
    let (d, _rec) = start("mentions");
    let mut c = watcher(&d);
    let repo = repo(&d);
    // The person's own command and skill, in their HOME.
    let home = home_of(&d.dir);
    std::fs::create_dir_all(home.join(".claude/commands")).unwrap();
    std::fs::write(home.join(".claude/commands/standup.md"), "Write my standup\n").unwrap();
    let ws = add(&mut c, &repo);
    let t = create(&mut c, "Start [fake:plain]", Some(&ws), true);
    let ask = |c: &mut Client, task: &TaskId, q: &str| match c.request(Request::GetMentions { task: Some(task.clone()), workspace: None, query: q.into() }).unwrap() {
        Reply::Mentions { mentions } => mentions,
        r => panic!("{r:?}"),
    };
    let m = ask(&mut c, &t.id, "comp");
    assert!(m.project);
    assert_eq!(m.files.first().map(String::as_str), Some("src/composer.rs"), "{:?}", m.files);
    assert!(ask(&mut c, &t.id, "new_idea").files.contains(&"src/new_idea.rs".to_owned()), "a file not yet added still counts");
    assert!(ask(&mut c, &t.id, "junk").files.is_empty(), "ignored files never show");
    assert!(ask(&mut c, &t.id, "").files.iter().all(|f| !f.starts_with(".neko")));
    let names: Vec<(&str, &str, &str)> = m.commands.iter().map(|c| (c.name.as_str(), c.description.as_str(), c.source.as_str())).collect();
    assert!(names.contains(&("review", "Review the diff like a careful colleague", "project")), "{names:?}");
    assert!(names.contains(&("ship", "Ship the branch", "project")), "{names:?}");
    assert!(names.contains(&("standup", "Write my standup", "yours")), "{names:?}");
    assert_eq!(m.skills.iter().map(|s| (s.name.as_str(), s.description.as_str())).collect::<Vec<_>>(), [("deploy", "Deploy the app to staging")]);
    // No project: no files, and the screen says to add one.
    let n = create(&mut c, "Loose thought [fake:plain]", None, false);
    let m = ask(&mut c, &n.id, "comp");
    assert!(!m.project && m.files.is_empty());
    assert!(m.commands.iter().any(|c| c.name == "standup"), "the person's own commands are still offered");
}

#[test]
fn read_thread_returns_a_threads_words_and_never_wakes_it() {
    let (d, rec) = start("read-thread");
    let mut c = watcher(&d);
    let first = create(&mut c, "Fix the login redirect [fake:plain]", None, false);
    let before = settled(&mut c, &first.id, 1);
    let parts_before = before.parts.len();
    let call = format!("Look at that thread [fake:mcp] mcp neko read_thread {{\"id\":\"{}\"}}", first.id.0);
    let second = create(&mut c, &call, None, false);
    settled(&mut c, &second.id, 1);
    let text = record(&rec)
        .iter()
        .find_map(|v| if v["mcp_call"]["tool"] == "read_thread" { Some(v["mcp_call"].clone()) } else { None })
        .expect("the agent called read_thread");
    assert_eq!(text["error"], false, "{text}");
    let said = text["text"].as_str().unwrap();
    assert!(said.contains("Fix the login redirect") && said.contains(&first.id.0), "{said}");
    assert!(said.contains("Hello from the fake **Claude Code**"), "its last messages: {said}");
    // The thread read was not touched: no new run, no new part, still done.
    let after = transcript(&mut c, &first.id);
    assert_eq!(after.runs.len(), 1);
    assert_eq!(after.parts.len(), parts_before);
    assert_eq!(after.task.status, TaskStatus::Done);
    assert_eq!(after.task.activity_ms, before.task.activity_ms, "reading is not activity");
    // An id that is no thread is said in words.
    let bad = create(&mut c, "Try [fake:mcp] mcp neko read_thread {\"id\":\"task_nope\"}", None, false);
    settled(&mut c, &bad.id, 1);
    let calls: Vec<Value> = record(&rec).iter().filter(|v| v["mcp_call"]["tool"] == "read_thread").map(|v| v["mcp_call"].clone()).collect();
    assert_eq!(calls.last().unwrap()["error"], true);
}

#[test]
fn a_new_thread_can_start_with_a_picture_and_a_refusal_leaves_no_thread() {
    let (d, rec) = start("attach-new");
    let mut c = watcher(&d);
    let repo = repo(&d);
    let ws = add(&mut c, &repo);
    let make = |c: &mut Client, words: &str, items: Vec<AttachmentIn>| c.request(Request::CreateTaskAttached { words: words.into(), workspace: Some(ws.id.clone()), in_folder: false, from_branch: None, crew: None, choices: Default::default(), attachments: items }).unwrap();
    let count = |c: &mut Client| match c.request(Request::ListTasks).unwrap() {
        Reply::Tasks { tasks } => tasks.len(),
        r => panic!("{r:?}"),
    };
    // A refusal: no thread is made.
    let before = count(&mut c);
    let refused = make(&mut c, "Look [fake:see]", vec![pasted("big.png", &vec![7u8; (attach::MAX_IMAGE_BYTES + 1) as usize])]);
    assert!(matches!(refused, Reply::Error { .. }), "{refused:?}");
    assert_eq!(before, count(&mut c), "the refused thread was removed");
    // The first message carries the picture, in the thread's own worktree.
    let Reply::Task { task } = make(&mut c, "What is wrong in Image #1? [fake:see]", vec![pasted("shot.png", PNG)]) else { panic!("task") };
    let t = settled(&mut c, &task.id, 1);
    let first = user_contents(&rec).remove(0);
    assert_eq!(first[0]["type"], "image", "{first}");
    assert_eq!(attach::decode(first[0]["source"]["data"].as_str().unwrap()).unwrap(), PNG);
    assert!(agent_words(&t).contains("I see 1 picture(s): Image #1 is image/png"), "{}", agent_words(&t));
    // With no words at all it still starts.
    let Reply::Task { task } = make(&mut c, "", vec![pasted("shot.png", PNG)]) else { panic!("task") };
    settled(&mut c, &task.id, 1);
}
