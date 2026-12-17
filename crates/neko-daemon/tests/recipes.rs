//! Recipes and house rules (docs/knowledge/recipes.md; protocol 52, store 36), through the real daemon with the fake CLI as `claude`:
//! Build, then review starts exactly one review run after a run with changes and none after a run without; Plan, build, review waits
//! for the plan's approval, then builds, then reviews; a project's default reaches new threads and never a round's; the house rules
//! reach every run as `--append-system-prompt`, and the switch and the text change what is passed. Every wait has a deadline.

mod support;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::recipes::{HOUSE_RULES, REVIEWED_CLEAN, REVIEW_PROMPT, Recipe};
use neko_protocol::*;
use serde_json::Value;
use support::*;

const T: Duration = Duration::from_secs(60);

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A placeholder project: a repository holding a README.
fn repo(name: &str) -> PathBuf {
    let r = temp_dir(name).join("acme-api");
    std::fs::create_dir_all(&r).unwrap();
    git(&r, &["init", "-q", "-b", "main"]);
    std::fs::write(r.join("README.md"), "# Acme\nA small project.\n").unwrap();
    git(&r, &["add", "."]);
    git(&r, &["-c", "user.name=Asha", "-c", "user.email=asha@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "first"]);
    r.canonicalize().unwrap()
}

struct Rig {
    d: Daemon,
    record: PathBuf,
    folder: PathBuf,
}

fn rig(name: &str) -> Rig {
    rig_with(name, &[])
}

fn rig_with(name: &str, env: &[(&str, &str)]) -> Rig {
    let folder = repo(name);
    let dir = folder.parent().unwrap().join("data");
    let record = folder.parent().unwrap().join("record.jsonl");
    let r = record.to_string_lossy().into_owned();
    let mut all = vec![("NEKO_FAKE_RECORD", r.as_str())];
    all.extend_from_slice(env);
    Rig { d: Daemon::start_with(dir, &all), record, folder }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }

    fn project(&self, c: &mut Client) -> Workspace {
        match c.request(Request::AddWorkspace { folder: self.folder.to_string_lossy().into_owned() }).unwrap() {
            Reply::Workspace { workspace, .. } => workspace,
            r => panic!("add: {r:?}"),
        }
    }

    fn recorded(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.record).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    /// Each run's start, in order: its arguments.
    fn starts(&self) -> Vec<Vec<String>> {
        self.recorded().iter().filter_map(|v| v["argv"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect::<Vec<_>>())).filter(|a| a.iter().any(|x| x == "-p")).collect()
    }

    /// Every message the CLI was given on stdin, in order.
    fn said(&self) -> Vec<String> {
        self.recorded().iter().filter_map(|v| v.get("stdin").map(Value::to_string)).collect()
    }
}

fn flag<'a>(argv: &'a [String], name: &str) -> Option<&'a str> {
    argv.iter().position(|a| a == name).and_then(|i| argv.get(i + 1)).map(String::as_str)
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn task(c: &mut Client, id: &TaskId) -> Task {
    match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("task: {r:?}"),
    }
}

fn transcript(c: &mut Client, id: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn create(c: &mut Client, words: &str, ws: &Workspace, recipe: Option<Recipe>) -> Task {
    let choices = Choices { recipe, ..Default::default() };
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: Some(ws.id.clone()), in_folder: false, from_branch: None, choices }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

/// Waits until the thread is Done and nothing more starts (a review begins a moment after a run ends).
fn rests(c: &mut Client, id: &TaskId) {
    until("the thread to be done", || task(c, id).status == TaskStatus::Done);
    std::thread::sleep(Duration::from_millis(600));
    until("the thread to settle", || task(c, id).status == TaskStatus::Done);
}

fn agent_words(t: &Transcript) -> Vec<String> {
    t.parts.iter().filter_map(|p| if let PartBody::Agent { text, .. } = &p.body { Some(text.clone()) } else { None }).collect()
}

fn answer_plan(c: &mut Client, id: &TaskId) {
    let mut found = None;
    until("the plan card", || {
        found = match c.request(Request::ListNeeds).unwrap() {
            Reply::Needs { items } => items.into_iter().find_map(|i| match i.need {
                Need::Permission { permission } if &i.task == id => Some(permission),
                _ => None,
            }),
            r => panic!("needs: {r:?}"),
        };
        found.is_some()
    });
    let p = found.unwrap();
    assert!(matches!(p.person, Some(PersonAsk::Plan { .. })), "a plan card: {p:?}");
    assert_eq!(c.request(Request::AnswerPermission { permission: p.id, decision: Decision::AllowOnce, answers: vec![], note: None }).unwrap(), Reply::Ok);
}

#[test]
fn build_then_review_starts_one_review_run_after_changes_and_none_after_none() {
    let r = rig("recipes-review");
    let mut c = r.client();
    let ws = r.project(&mut c);
    let t = create(&mut c, "Tidy the README [fake:edit]", &ws, Some(Recipe::BuildReview));
    assert_eq!(t.choices.recipe, Some(Recipe::BuildReview));
    rests(&mut c, &t.id);
    let tr = transcript(&mut c, &t.id);
    assert_eq!(tr.runs.len(), 2, "the run and exactly one review run: {:?}", tr.runs);
    let said = r.said();
    assert_eq!(said.iter().filter(|s| s.contains("Review pass. Read the diff")).count(), 1, "{said:?}");
    assert!(REVIEW_PROMPT.contains(REVIEWED_CLEAN));
    assert!(agent_words(&tr).iter().any(|w| w.contains(REVIEWED_CLEAN)), "{:?}", agent_words(&tr));
    // The review prompt is Neko's, never shown as the person's words; the thread says it is a review pass.
    assert!(!tr.parts.iter().any(|x| matches!(&x.body, PartBody::Person { text } if text.contains("Review pass."))));
    assert!(tr.parts.iter().any(|x| matches!(&x.body, PartBody::Notice { text, .. } if text.contains("Review pass"))));

    // A run that changes nothing is not reviewed.
    let quiet = create(&mut c, "Just say hello [fake:plain]", &ws, Some(Recipe::BuildReview));
    rests(&mut c, &quiet.id);
    assert_eq!(transcript(&mut c, &quiet.id).runs.len(), 1);
}

#[test]
fn a_review_that_fixes_something_is_not_reviewed_again() {
    let r = rig_with("recipes-review-fix", &[("NEKO_FAKE_REVIEW_FIX", "1")]);
    let mut c = r.client();
    let ws = r.project(&mut c);
    let t = create(&mut c, "Tidy the README [fake:edit]", &ws, Some(Recipe::BuildReview));
    rests(&mut c, &t.id);
    let tr = transcript(&mut c, &t.id);
    assert_eq!(tr.runs.len(), 2, "one review, though it changed files: {:?}", tr.runs);
    assert!(agent_words(&tr).iter().any(|w| w.contains("I found one leftover and fixed it.")));
}

#[test]
fn just_build_never_reviews() {
    let r = rig("recipes-just");
    let mut c = r.client();
    let ws = r.project(&mut c);
    let t = create(&mut c, "Tidy the README [fake:edit]", &ws, None);
    rests(&mut c, &t.id);
    assert_eq!(transcript(&mut c, &t.id).runs.len(), 1);
    assert!(task(&mut c, &t.id).choices.recipe.is_none(), "none stored: Just build");
}

#[test]
fn plan_build_review_waits_for_the_plans_approval_then_builds_then_reviews() {
    let r = rig("recipes-plan");
    let mut c = r.client();
    let ws = r.project(&mut c);
    let t = create(&mut c, "Rename the button [fake:plan:edit]", &ws, Some(Recipe::PlanBuildReview));
    // The first run is a plan and waits on its card: nothing built, no review.
    until("the plan to wait", || task(&mut c, &t.id).status == TaskStatus::NeedsYou);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(transcript(&mut c, &t.id).runs.len(), 1);
    assert_eq!(flag(&r.starts()[0], "--permission-mode"), Some("plan"), "{:?}", r.starts()[0]);
    answer_plan(&mut c, &t.id);
    rests(&mut c, &t.id);
    let tr = transcript(&mut c, &t.id);
    assert_eq!(tr.runs.len(), 2, "the plan run that built, then the review: {:?}", tr.runs);
    let starts = r.starts();
    assert_eq!(starts.len(), 2);
    assert_ne!(flag(&starts[1], "--permission-mode"), Some("plan"), "the review is not a plan");
    assert!(agent_words(&tr).iter().any(|w| w.starts_with("The plan is approved")));
    assert!(agent_words(&tr).iter().any(|w| w.contains(REVIEWED_CLEAN)));
    // Only the first run is a plan: a follow-up builds.
    assert!(matches!(c.request(Request::FollowUp { task: t.id.clone(), words: "More [fake:plain]".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    until("the follow-up", || transcript(&mut c, &t.id).runs.len() >= 3 && task(&mut c, &t.id).status == TaskStatus::Done);
    assert_ne!(flag(&r.starts()[2], "--permission-mode"), Some("plan"));
}

#[test]
fn a_projects_recipe_is_the_default_for_new_threads_and_a_choice_wins() {
    let r = rig("recipes-project");
    let mut c = r.client();
    let ws = r.project(&mut c);
    assert_eq!(c.request(Request::GetProjectRecipe { workspace: ws.id.clone() }).unwrap(), Reply::ProjectRecipe { workspace: ws.id.clone(), recipe: Recipe::JustBuild });
    assert_eq!(c.request(Request::SetProjectRecipe { workspace: ws.id.clone(), recipe: Some(Recipe::BuildReview) }).unwrap(), Reply::ProjectRecipe { workspace: ws.id.clone(), recipe: Recipe::BuildReview });
    assert_eq!(c.request(Request::GetProjectRecipe { workspace: ws.id.clone() }).unwrap(), Reply::ProjectRecipe { workspace: ws.id.clone(), recipe: Recipe::BuildReview });
    let a = create(&mut c, "Tidy [fake:edit]", &ws, None);
    assert_eq!(a.choices.recipe, Some(Recipe::BuildReview), "the project's default");
    rests(&mut c, &a.id);
    assert_eq!(transcript(&mut c, &a.id).runs.len(), 2);
    let b = create(&mut c, "Tidy [fake:edit]", &ws, Some(Recipe::JustBuild));
    assert_eq!(b.choices.recipe, Some(Recipe::JustBuild), "the person's choice");
    rests(&mut c, &b.id);
    assert_eq!(transcript(&mut c, &b.id).runs.len(), 1);
    // The recipe of a thread can be changed for its next run; a recipe is never cleared by a request that names none.
    let Reply::Task { task: t } = c.request(Request::SetChoices { task: b.id.clone(), model: None, effort: None, access: None, recipe: Some(Recipe::PlanBuildReview) }).unwrap() else { panic!("set_choices") };
    assert_eq!(t.choices.recipe, Some(Recipe::PlanBuildReview));
    let Reply::Task { task: t } = c.request(Request::SetChoices { task: b.id.clone(), model: Some("sonnet".into()), effort: None, access: None, recipe: None }).unwrap() else { panic!("set_choices") };
    assert_eq!(t.choices.recipe, Some(Recipe::PlanBuildReview));
}

#[test]
fn a_round_defaults_to_just_build_whatever_the_projects_recipe() {
    let r = rig("recipes-round");
    let mut c = r.client();
    let ws = r.project(&mut c);
    assert!(matches!(c.request(Request::SetProjectRecipe { workspace: ws.id.clone(), recipe: Some(Recipe::PlanBuildReview) }).unwrap(), Reply::ProjectRecipe { .. }));
    let Reply::Round { round } = c.request(Request::CreateRound { name: "Tidy".into(), words: "Tidy the README [fake:edit]".into(), cat: None, standing: false, workspace: Some(ws.id.clone()), schedule: neko_protocol::schedule::Schedule::Every { hours: 24 }, on: false }).unwrap() else { panic!("create_round") };
    assert!(matches!(c.request(Request::RunRoundNow { round: round.id.clone() }).unwrap(), Reply::Ok | Reply::Round { .. } | Reply::Task { .. }));
    let mut made = None;
    until("the schedule's thread", || {
        let Reply::Tasks { tasks } = c.request(Request::ListTasks).unwrap() else { panic!("tasks") };
        made = tasks.into_iter().find(|t| t.round.as_ref().is_some_and(|x| x.id == round.id));
        made.is_some()
    });
    let t = made.unwrap();
    assert!(t.choices.recipe.is_none(), "a schedule's thread is Just build: {:?}", t.choices);
    until("its run", || task(&mut c, &t.id).status == TaskStatus::Done);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(transcript(&mut c, &t.id).runs.len(), 1, "no plan, no review");
    assert_ne!(flag(&r.starts()[0], "--permission-mode"), Some("plan"));
}

#[test]
fn house_rules_reach_every_run_as_append_system_prompt_and_the_switch_and_text_change_them() {
    let r = rig("recipes-rules");
    let mut c = r.client();
    let ws = r.project(&mut c);
    // Defaults: on, Neko's text.
    let Reply::HouseRules { rules } = c.request(Request::GetHouseRules).unwrap() else { panic!("house_rules") };
    assert!(rules.on && !rules.edited && rules.text == HOUSE_RULES);
    assert_eq!(HOUSE_RULES.matches(". ").count() + 1, 8, "eight sentences");
    let a = create(&mut c, "Hello [fake:plain]", &ws, None);
    rests(&mut c, &a.id);
    let first = r.starts().remove(0);
    let given = flag(&first, "--append-system-prompt").expect("the house rules are appended to the system prompt");
    assert!(given.starts_with(HOUSE_RULES), "the exact text comes first: {given}");
    assert!(given.contains("CLAUDE.md and AGENTS.md take precedence"));

    // Off: not passed.
    let Reply::HouseRules { rules } = c.request(Request::SetHouseRules { on: false, text: Some(HOUSE_RULES.into()) }).unwrap() else { panic!("house_rules") };
    assert!(!rules.on && !rules.edited, "Neko's own text is not an edit");
    let b = create(&mut c, "Hello again [fake:plain]", &ws, None);
    rests(&mut c, &b.id);
    let second = r.starts().remove(1);
    assert!(!flag(&second, "--append-system-prompt").unwrap_or("").contains("House rules from Neko"), "{second:?}");

    // On, edited: the person's own text goes.
    let Reply::HouseRules { rules } = c.request(Request::SetHouseRules { on: true, text: Some("Answer in one line.".into()) }).unwrap() else { panic!("house_rules") };
    assert!(rules.on && rules.edited && rules.text == "Answer in one line.");
    let d = create(&mut c, "Third [fake:plain]", &ws, None);
    rests(&mut c, &d.id);
    let third = r.starts().remove(2);
    let given = flag(&third, "--append-system-prompt").unwrap();
    assert!(given.starts_with("Answer in one line.") && !given.contains("House rules from Neko"), "{given}");

    // Reset to Neko's text.
    let Reply::HouseRules { rules } = c.request(Request::SetHouseRules { on: true, text: None }).unwrap() else { panic!("house_rules") };
    assert!(rules.on && !rules.edited && rules.text == HOUSE_RULES);
    let too_long = "x".repeat(neko_protocol::recipes::HOUSE_RULES_MAX + 1);
    assert!(matches!(c.request(Request::SetHouseRules { on: true, text: Some(too_long) }).unwrap(), Reply::Error { .. }));
}

#[test]
fn a_review_owed_when_the_daemon_stops_is_started_at_the_next_start() {
    let mut r = rig("recipes-restart");
    let data = r.d.dir.clone();
    let record = r.record.to_string_lossy().into_owned();
    let id = {
        let mut c = r.client();
        let ws = r.project(&mut c);
        // A build run that ended well, as it stands the moment its review is owed: resting, with the mark.
        let t = create(&mut c, "Tidy the README [fake:edit]", &ws, None);
        rests(&mut c, &t.id);
        assert_eq!(transcript(&mut c, &t.id).runs.len(), 1);
        t.id
    };
    r.d.keep_dir = true;
    r.d.stop();
    {
        let mut store = neko_core::Store::open(&data.join(neko_protocol::files::STORE)).unwrap();
        store.set_task_status(&id, TaskStatus::Waiting, 1_800_000_000_000).unwrap();
        assert!(!store.set_review_owed(&id.0, true).unwrap(), "no mark before");
        assert_eq!(store.reviews_owed().unwrap(), vec![id.0.clone()]);
    }
    let mut d2 = Daemon::start_with(data.clone(), &[("NEKO_FAKE_RECORD", record.as_str())]);
    let mut c = d2.client();
    until("the review to start and end", || transcript(&mut c, &id).runs.len() == 2 && task(&mut c, &id).status == TaskStatus::Done);
    let tr = transcript(&mut c, &id);
    assert!(agent_words(&tr).iter().any(|w| w.contains(REVIEWED_CLEAN)), "{:?}", agent_words(&tr));
    // Once only: the mark is gone, and nothing more starts.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(transcript(&mut c, &id).runs.len(), 2);
    assert!(neko_core::Store::open(&data.join(neko_protocol::files::STORE)).map(|s| s.reviews_owed().unwrap().is_empty()).unwrap_or(true));
    d2.keep_dir = false;
}
