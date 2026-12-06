//! Pull requests through the person's own `gh` (docs/knowledge/pull-requests.md): the sheet's plan, Open, the card, looking at GitHub
//! every so often, waking the thread with what CI, a review or a conflict said, and Push.
//!
//! - **Nothing here merges.** The only `gh` verbs Neko runs are `auth token`, `pr create`, `pr view`, `pr checks`, `run view` and
//!   `api` (reads), listed in `neko_protocol::pr::GH_VERBS`. Pushing is `git push` of the thread's own branch, never forced.
//! - **Open and Push are the person's press** (or, for Push, the project's own setting). An agent has no tool that opens or pushes; a
//!   round only ever wakes a thread that already has a pull request.
//! - **Looking** is on the rounds scheduler's clock: the scheduler's pass asks [`pass`] what is due and each look runs on a thread of its
//!   own (one at a time for each pull request), in a process group, within a minute. Nothing is looked at while automatic work is paused.
//! - **No tokens are read or kept**: `gh auth token` is asked only whether it succeeds; its output is dropped at once.

use std::collections::HashSet;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use neko_core::pr::{self as rules, Look, Watch};
use neko_core::workplace;
use neko_protocol::pr::{self, News, PrChecks, PrPlan, PrSettings, PrState, PullRequest};
use neko_protocol::{Change, ErrorCode, Part, PartBody, PartId, Reply, ServerMessage, TaskId};

use crate::land::{self, Git};
use crate::server::{Shared, lock};

/// Longest one `gh` call may take.
const LIMIT: Duration = Duration::from_secs(60);
/// Longest a push may take.
const PUSH_LIMIT: Duration = Duration::from_secs(120);

fn refused(words: impl Into<String>) -> Reply {
    Reply::error(ErrorCode::Refused, words)
}

fn polling() -> &'static Mutex<HashSet<String>> {
    static P: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    P.get_or_init(Mutex::default)
}

fn paused(shared: &Shared) -> bool {
    lock(&shared.core).store.rounds_paused().unwrap_or(false)
}

// ---- gh ---------------------------------------------------------------------------------------------------------------------------

/// What one program printed.
struct Printed {
    ok: bool,
    out: String,
    err: String,
}

/// The `gh` to run: the test override (a debug build only), else the first one in the places Homebrew and the installer put it, else
/// the PATH. An app opened from the Dock has a short PATH, so the usual places come first.
fn gh_bin() -> Option<PathBuf> {
    if let Some(p) = neko_core::dev::var_os("NEKO_GH_BIN") {
        let p = PathBuf::from(p);
        return p.is_file().then_some(p);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut places: Vec<PathBuf> = vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into(), "/usr/bin".into()];
    if let Some(h) = home {
        places.push(h.join(".local/bin"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path));
    }
    places.into_iter().map(|p| p.join("gh")).find(|p| p.is_file())
}

/// Runs a program in `cwd` with both streams kept, in a process group of its own, ended with the whole group after `limit`.
fn print(mut cmd: Command, cwd: &Path, limit: Duration) -> Option<Printed> {
    cmd.current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    cmd.env("GH_PROMPT_DISABLED", "1").env("GH_NO_UPDATE_NOTIFIER", "1").env("NO_COLOR", "1").env("GH_PAGER", "cat").env("GIT_TERMINAL_PROMPT", "0");
    let mut child = cmd.spawn().ok()?;
    let pg = child.id() as i32;
    let read = |p: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut s = Vec::new();
            if let Some(p) = p {
                let _ = std::io::Read::read_to_end(&mut std::io::Read::take(p, 4 * 1024 * 1024), &mut s);
            }
            s
        })
    };
    let o = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
    let e = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
    let until = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                unsafe {
                    libc::kill(-pg, libc::SIGKILL);
                }
                let _ = child.wait();
                break None;
            }
        }
    };
    unsafe {
        libc::kill(-pg, libc::SIGKILL);
    }
    let out = String::from_utf8_lossy(&o.join().unwrap_or_default()).into_owned();
    let err = String::from_utf8_lossy(&e.join().unwrap_or_default()).into_owned();
    status.map(|s| Printed { ok: s.success(), out, err })
}

/// `gh <args>` in `cwd`. None: `gh` is missing, could not start or ran past its time.
fn gh(args: &[&str], cwd: &Path) -> Option<Printed> {
    let bin = gh_bin()?;
    let mut c = Command::new(bin);
    c.args(args);
    print(c, cwd, LIMIT)
}

/// Why `gh` cannot be used, in words, or None when it is installed and signed in. Asks nothing of the network: a token is either stored
/// or it is not. The token itself is never read.
fn gh_ready(cwd: &Path) -> Option<String> {
    if gh_bin().is_none() {
        return Some("gh is not installed: install it from cli.github.com, then run gh auth login in Terminal.".to_owned());
    }
    match gh(&["auth", "token", "--hostname", "github.com"], cwd) {
        Some(p) if p.ok && !p.out.trim().is_empty() => None,
        Some(_) => Some("gh is not signed in: run gh auth login in Terminal.".to_owned()),
        None => Some("gh did not answer. Try again in a moment.".to_owned()),
    }
}

/// The first line of what a failed call said, for a line of the card.
fn first_line(p: &Printed) -> String {
    let t = if p.err.trim().is_empty() { &p.out } else { &p.err };
    t.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("it said nothing").chars().take(200).collect()
}

fn plainly(p: &Printed) -> String {
    let t = if p.err.trim().is_empty() { p.out.trim() } else { p.err.trim() };
    let mut s: String = t.chars().take(1_500).collect();
    if t.chars().count() > 1_500 {
        s.push('\u{2026}');
    }
    s
}

// ---- The plan ---------------------------------------------------------------------------------------------------------------------

/// The name of the thread's pull request while it is open or a draft: landing the branch locally would go behind its back.
pub fn open_pr_name(shared: &Shared, task: &TaskId) -> Option<String> {
    lock(&shared.core).store.pr_watches().ok()?.into_iter().find(|w| &w.task == task && !w.pr.state.over()).map(|w| w.pr.name())
}

fn is_over(shared: &Shared, task: &TaskId) -> bool {
    lock(&shared.core).store.pr_watches().unwrap_or_default().into_iter().filter(|w| &w.task == task).all(|w| w.pr.state.over())
}

/// What opening a pull request would do now, or None when the thread has nothing to offer: it is a kitten or a Cattain's thread, it has
/// no branch of its own or no commit on it, its repository is not on GitHub (through `origin`), or it already has a pull request.
pub fn plan(shared: &Shared, task: &TaskId) -> Option<PrPlan> {
    let (title, workspace, skip) = {
        let core = lock(&shared.core);
        let t = core.store.get_task(task).ok().flatten()?;
        (t.title.clone(), t.workspace.clone(), t.subagent.is_some() || t.cattain)
    };
    if skip || !is_over(shared, task) {
        return None;
    }
    let own = land::own_quiet(shared, task)?;
    if !workplace::branch_exists(&own.repo, &own.branch) {
        return None;
    }
    let base = land::base_of(shared, task, &own)?;
    let repo = Git(own.repo.clone());
    let commits = repo.count(&format!("{base}..{}", own.branch));
    if commits == 0 {
        return None;
    }
    let remote = "origin".to_owned();
    // The URL as the person's config says it (`insteadOf` rewrites are not applied: a test points a GitHub address at a local folder).
    let slug = pr::repo_of_remote(&repo.out(&["config", "--get", &format!("remote.{remote}.url")])?)?;
    let why = if lock(&shared.runs.active).contains_key(task) { Some("Neko is working on this thread.".to_owned()) } else { gh_ready(&own.repo) };
    let subjects: Vec<String> = repo.out(&["log", "--reverse", "--format=%s", &format!("{base}..{}", own.branch)]).map(|s| s.lines().map(str::to_owned).collect()).unwrap_or_default();
    let files: Vec<String> = repo.out(&["diff", "--name-only", &format!("{base}...{}", own.branch)]).map(|s| s.lines().map(str::to_owned).collect()).unwrap_or_default();
    let (title, body) = pr::suggest(&title, &subjects, &files);
    let settings = lock(&shared.core).store.pr_settings(&workspace).unwrap_or_default();
    let mut bases = vec![base.clone()];
    let default = repo.out(&["symbolic-ref", "--quiet", "--short", &format!("refs/remotes/{remote}/HEAD")]).and_then(|b| b.strip_prefix(&format!("{remote}/")).map(str::to_owned));
    for b in default.into_iter().chain(["main".to_owned(), "master".to_owned()]) {
        if b != own.branch && !bases.contains(&b) && workplace::branch_exists(&own.repo, &b) {
            bases.push(b);
        }
    }
    Some(PrPlan { task: task.clone(), branch: own.branch, remote, repo: slug, base, bases, title, body, draft: settings.draft, commits, why })
}

/// `get_pr_plan`.
pub fn get_plan(shared: &Arc<Shared>, task: &TaskId) -> Reply {
    Reply::PrPlan { plan: plan(shared, task) }
}

// ---- Open -------------------------------------------------------------------------------------------------------------------------

/// `open_pr`: the person's press. Pushes the thread's branch, opens the pull request with `gh pr create`, and the card goes in the
/// thread.
pub fn open(shared: &Arc<Shared>, task: &TaskId, title: &str, body: &str, base: &str, draft: bool) -> Reply {
    crate::undo::guarded(shared, task, "Opening a pull request", || open_inner(shared, task, title, body, base, draft))
}

fn open_inner(shared: &Arc<Shared>, task: &TaskId, title: &str, body: &str, base: &str, draft: bool) -> Reply {
    let title = title.trim();
    if title.is_empty() {
        return refused("Write a title for the pull request first. Nothing was pushed.");
    }
    let Some(plan) = plan(shared, task) else { return refused("There is nothing to open a pull request for here. Nothing was pushed.") };
    if let Some(why) = &plan.why {
        return refused(format!("{why} Nothing was pushed."));
    }
    if base != plan.base && !plan.bases.iter().any(|b| b == base) {
        return refused(format!("{base} is not a branch this pull request could go into. Look at the sheet again. Nothing was pushed."));
    }
    let Ok(own) = land::own(shared, task) else { return refused("This thread has no branch of its own. Nothing was pushed.") };
    let workspace = lock(&shared.core).store.get_task(task).ok().flatten().map(|t| t.workspace).unwrap_or_default();
    {
        let mut core = lock(&shared.core);
        let mut s = core.store.pr_settings(&workspace).unwrap_or_default();
        if s.draft != draft {
            s.draft = draft;
            let _ = core.store.set_pr_settings(&workspace, &s);
        }
    }
    // 1. Push the branch (never forced).
    let g = Git(own.tree.clone());
    let push = g.signed_command(&["push", "--set-upstream", &plan.remote, &own.branch]);
    match print(push, &own.tree, PUSH_LIMIT) {
        Some(p) if p.ok => {}
        Some(p) => return refused(format!("git could not push {}. It said:\n\n{}\n\nNo pull request was opened.", own.branch, plainly(&p))),
        None => return refused("git took too long to push, so Neko stopped waiting. Check your connection and try again."),
    }
    let pushed = g.head();
    // 2. Open it with the person's own gh.
    let mut args = vec!["pr", "create", "--repo", plan.repo.as_str(), "--base", base, "--head", own.branch.as_str(), "--title", title, "--body", body];
    if draft {
        args.push("--draft");
    }
    let made = match gh(&args, &own.tree) {
        Some(p) if p.ok => p,
        Some(p) => return refused(format!("gh did not open the pull request. It said:\n\n{}\n\nThe branch {} is pushed.", plainly(&p), own.branch)),
        None => return refused(format!("gh did not answer, so no pull request was opened. The branch {} is pushed.", own.branch)),
    };
    let Some((number, url)) = pr::number_of_url(&made.out) else {
        return refused(format!("gh opened something Neko could not read:\n\n{}\n\nThe branch {} is pushed.", plainly(&made), own.branch));
    };
    // 3. The card, and the first look.
    let id = lock(&shared.core).new_id("pr");
    let mut card = PullRequest {
        id: id.clone(),
        repo: plan.repo.clone(),
        number,
        url,
        branch: own.branch.clone(),
        base: base.to_owned(),
        state: if draft { PrState::Draft } else { PrState::Open },
        checks: PrChecks::None,
        review: pr::PrReview::None,
        conflicts: false,
        head: pushed.as_deref().map(pr::short).unwrap_or_default(),
        failing: Vec::new(),
        watching: true,
        unpushed: 0,
        looked_ms: None,
        trouble: None,
        push_why: None,
    };
    let mut seen = rules::Seen::default();
    let look = look_at(&card, &own.repo, &own.tree);
    if let Ok(l) = &look {
        apply(&mut card, l);
        // What was there when it opened is the baseline, not news.
        let _ = rules::detect(l, &mut seen, None, &PrSettings::default());
        // Only the comments are a baseline: a check that already failed, or a conflict, is news at the first look that follows.
        seen.ci_head = None;
        seen.conflict = false;
    }
    let now = shared.rounds.now();
    let part = {
        let mut core = lock(&shared.core);
        let at = core.now();
        let Ok(seq) = core.store.next_part_seq(task) else { return Reply::error(ErrorCode::Internal, "The pull request was opened, but Neko could not record it.") };
        let part = Part { id: PartId(core.new_id("part")), task: task.clone(), run: None, seq, at_ms: at, ended_ms: Some(at), body: PartBody::PullRequest { pr: card.clone() } };
        match core.store.insert_part(&part, at) {
            Ok(revision) => {
                drop(core);
                shared.broadcast(&ServerMessage::Event { revision, change: Change::PartChanged { part: part.clone() } });
            }
            Err(e) => return Reply::error(ErrorCode::Internal, format!("The pull request was opened, but Neko could not record it: {e}")),
        }
        part
    };
    let settings = lock(&shared.core).store.pr_settings(&workspace).unwrap_or_default();
    let watch = Watch { task: task.clone(), part: part.id.clone(), workspace, pr: card.clone(), seen, next_ms: now + rules::interval_ms(settings.interval_secs, 0), quiet: 0, me: None, pushed };
    let _ = lock(&shared.core).store.save_pr_watch(&watch);
    crate::undo::note_line(shared, task, &format!("Opened {}", card.name()));
    shared.rounds.poke();
    Reply::Ok
}

/// What `gh` says about a pull request now.
fn look_at(card: &PullRequest, repo: &Path, tree: &Path) -> Result<Look, String> {
    let cwd = if tree.is_dir() { tree } else { repo };
    let n = card.number.to_string();
    let view = gh(&["pr", "view", &n, "--repo", &card.repo, "--json", "state,isDraft,headRefOid,mergeable,reviewDecision,reviews,comments"], cwd).ok_or("gh did not answer")?;
    if !view.ok {
        return Err(first_line(&view));
    }
    let mut look = rules::parse_view(&view.out).ok_or("gh said something Neko could not read")?;
    // `gh pr checks` exits 1 for a failure and 8 while pending: its words are read whatever the code.
    if let Some(c) = gh(&["pr", "checks", &n, "--repo", &card.repo, "--json", "name,bucket,link"], cwd) {
        look.checks = rules::parse_checks(&c.out);
    }
    if let Some(c) = gh(&["api", &format!("repos/{}/pulls/{n}/comments", card.repo)], cwd)
        && c.ok
    {
        look.comments.extend(rules::parse_line_comments(&c.out));
    }
    Ok(look)
}

/// Puts what a look found on the card.
fn apply(card: &mut PullRequest, l: &Look) {
    if let Some(s) = l.state {
        card.state = s;
    }
    card.checks = rules::checks_of(&l.checks);
    card.review = l.review;
    if let Some(c) = l.conflicts {
        card.conflicts = c;
    }
    if !l.head.is_empty() {
        card.head = pr::short(&l.head);
    }
    card.failing = l.checks.iter().filter(|c| c.bucket == "fail").map(|c| c.name.clone()).collect();
    card.trouble = None;
}

/// Stores the card's new state on its part and tells every screen.
fn save_card(shared: &Shared, w: &Watch) {
    let mut core = lock(&shared.core);
    let now = core.now();
    let part = core.store.parts_of(&w.task).unwrap_or_default().into_iter().find(|p| p.id == w.part);
    if let Some(mut part) = part {
        part.body = PartBody::PullRequest { pr: w.pr.clone() };
        if let Ok(revision) = core.store.update_part(&part, now) {
            drop(core);
            shared.broadcast(&ServerMessage::Event { revision, change: Change::PartChanged { part } });
        }
    }
}

// ---- Looking ----------------------------------------------------------------------------------------------------------------------

/// What the scheduler does on each pass: starts a look at every pull request whose time has come. Returns when it should look again.
pub fn pass(shared: &Arc<Shared>) -> Option<i64> {
    let n = shared.rounds.now();
    let watches = lock(&shared.core).store.pr_watches().unwrap_or_default();
    let live: Vec<Watch> = watches.into_iter().filter(|w| w.pr.watching && !w.pr.state.over()).collect();
    if live.is_empty() {
        return None;
    }
    if paused(shared) {
        // Nothing is looked at while automatic work is paused; look again in a minute in case it was resumed.
        return Some(n + 60_000);
    }
    let mut next: Option<i64> = None;
    for w in live {
        let settings = lock(&shared.core).store.pr_settings(&w.workspace).unwrap_or_default();
        // A time far ahead of the longest gap is from another clock (a restart): it is due now.
        let due = w.next_ms <= n || w.next_ms > n + rules::interval_ms(settings.interval_secs, 99) * 2;
        if due {
            start_look(shared, w.pr.id.clone());
            next = Some(next.map_or(n + 1_000, |x| x.min(n + 1_000)));
        } else {
            next = Some(next.map_or(w.next_ms, |x| x.min(w.next_ms)));
        }
    }
    next
}

fn start_look(shared: &Arc<Shared>, id: String) {
    if !lock(polling()).insert(id.clone()) {
        return;
    }
    let shared = shared.clone();
    let spawned = std::thread::Builder::new().name("neko-pr".into()).spawn({
        let id = id.clone();
        move || {
            if !shared.stopping.load(std::sync::atomic::Ordering::SeqCst) {
                look(&shared, &id);
            }
            lock(polling()).remove(&id);
            shared.rounds.poke();
        }
    });
    if spawned.is_err() {
        lock(polling()).remove(&id);
    }
}

/// One look at one pull request, and what it makes of it.
fn look(shared: &Arc<Shared>, id: &str) {
    let Some(mut w) = lock(&shared.core).store.pr_watch(id).ok().flatten() else { return };
    if !w.pr.watching || w.pr.state.over() {
        return;
    }
    let settings = lock(&shared.core).store.pr_settings(&w.workspace).unwrap_or_default();
    let task = w.task.clone();
    // A thread that was removed ends its watch.
    if lock(&shared.core).store.get_task(&task).ok().flatten().is_none() {
        let _ = lock(&shared.core).store.delete_pr_watches_of(&task);
        return;
    }
    let (repo, tree) = match land::own_quiet(shared, &task) {
        Some(o) => (o.repo, o.tree),
        None => (PathBuf::from("/"), PathBuf::from("/")),
    };
    let n = shared.rounds.now();
    let found = look_at(&w.pr, &repo, &tree);
    let before = w.pr.clone();
    let l = match found {
        Ok(l) => l,
        Err(why) => {
            w.pr.trouble = Some(format!("Neko could not look at GitHub: {why}"));
            w.quiet += 1;
            w.next_ms = n + rules::interval_ms(settings.interval_secs, w.quiet);
            let _ = lock(&shared.core).store.save_pr_watch(&w);
            if w.pr.trouble != before.trouble {
                save_card(shared, &w);
            }
            return;
        }
    };
    if w.me.is_none() {
        w.me = gh(&["api", "user"], if tree.is_dir() { &tree } else { &repo }).filter(|p| p.ok).and_then(|p| rules::parse_login(&p.out));
    }
    apply(&mut w.pr, &l);
    let news = rules::detect(&l, &mut w.seen, w.me.as_deref(), &settings);
    let mut wakes = Vec::new();
    if let Some(failing) = &news.ci {
        let cwd = if tree.is_dir() { tree.clone() } else { repo.clone() };
        let mut logs: Vec<(String, String)> = Vec::new();
        let mut asked = HashSet::new();
        for c in failing.iter().take(4) {
            if let Some(run) = rules::run_id_of(&c.link)
                && asked.insert(run.clone())
                && let Some(p) = gh(&["run", "view", &run, "--repo", &w.pr.repo, "--log-failed"], &cwd)
                && p.ok
            {
                // A run's failed log belongs to the checks of that run: each of its failing checks gets it.
                for f in failing.iter().filter(|f| rules::run_id_of(&f.link).as_deref() == Some(run.as_str())) {
                    logs.push((f.name.clone(), p.out.clone()));
                }
            }
        }
        wakes.push((News::Ci, rules::ci_details(failing, &logs)));
    }
    if let Some(comments) = &news.review {
        wakes.push((News::Review, rules::review_details(comments)));
    }
    if news.conflict {
        wakes.push((News::Conflicts, rules::conflict_details(&w.pr.base, &conflicted_files(&repo, &tree, &w.pr.base))));
    }
    refresh_local(shared, &mut w);
    // The time of the look alone is not a change: a quiet pull request backs off, and no screen is told.
    let card_changed = w.pr != before;
    let changed = card_changed || !wakes.is_empty();
    w.pr.looked_ms = Some(n);
    w.quiet = if changed { 0 } else { w.quiet + 1 };
    w.next_ms = n + rules::interval_ms(settings.interval_secs, w.quiet);
    if w.pr.state.over() {
        w.pr.watching = false;
    }
    {
        let mut core = lock(&shared.core);
        let now = core.now();
        let _ = core.store.save_pr_watch(&w);
        for (news, details) in &wakes {
            let wake = rules::wake_of(&mut core, &task, &w.pr, *news, details.clone(), now);
            let _ = core.store.insert_wake(&wake, "pending", now);
        }
    }
    if card_changed {
        save_card(shared, &w);
    }
    if w.pr.state.over() && !before.state.over() {
        crate::undo::note_line(shared, &task, &w.pr.line());
    }
    if !wakes.is_empty() {
        crate::subagents::poke(shared);
    }
    if settings.auto_push && w.pr.can_push() && !lock(&shared.runs.active).contains_key(&task) {
        let _ = push(shared, &task, &w.pr.id);
    }
}

/// The files that conflict with the base, from git alone: the base is fetched (a read of the person's own remote), then the merge is
/// computed in git's object store (`git merge-tree`), writing nothing to any folder. Empty when git cannot say.
fn conflicted_files(repo: &Path, tree: &Path, base: &str) -> Vec<String> {
    let dir = if tree.join(".git").exists() { tree } else { repo };
    let g = Git(dir.to_path_buf());
    let mut fetch = g.signed_command(&["fetch", "--quiet", "origin", base]);
    fetch.env("GIT_TERMINAL_PROMPT", "0");
    if !print(fetch, dir, LIMIT).is_some_and(|p| p.ok) {
        return Vec::new();
    }
    let theirs = format!("origin/{base}");
    let Some(o) = g.run(&["merge-tree", "--write-tree", "--name-only", "HEAD", &theirs]) else { return Vec::new() };
    if o.status.code() != Some(1) {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    let mut files: Vec<String> = text.lines().skip(1).take_while(|l| !l.is_empty()).map(str::to_owned).collect();
    files.sort();
    files.dedup();
    files
}

/// What Push would send, and why it cannot be pressed: counted in git alone.
fn refresh_local(shared: &Shared, w: &mut Watch) {
    let Some(own) = land::own_quiet(shared, &w.task) else { return };
    let g = Git(own.repo.clone());
    w.pr.unpushed = match &w.pushed {
        Some(p) => g.count(&format!("{p}..{}", own.branch)),
        None => 0,
    };
    w.pr.push_why = (w.pr.unpushed > 0 && lock(&shared.runs.active).contains_key(&w.task)).then(|| "Neko is working on this thread.".to_owned());
}

/// A run ended or the person committed: what is not pushed is counted again, and pushed by itself when the project says so.
pub fn after_run(shared: &Arc<Shared>, task: &TaskId) {
    let watches: Vec<Watch> = lock(&shared.core).store.pr_watches().unwrap_or_default().into_iter().filter(|w| &w.task == task && !w.pr.state.over()).collect();
    for mut w in watches {
        let before = w.pr.clone();
        refresh_local(shared, &mut w);
        if w.pr != before {
            let _ = lock(&shared.core).store.save_pr_watch(&w);
            save_card(shared, &w);
        }
        let auto = lock(&shared.core).store.pr_settings(&w.workspace).map(|s| s.auto_push).unwrap_or(false);
        if auto && w.pr.can_push() {
            let _ = push(shared, task, &w.pr.id);
        }
    }
}

// ---- Push and Watch ---------------------------------------------------------------------------------------------------------------

/// `push_pr`: the thread's new commits go to the pull request's branch. A plain `git push`, never forced.
pub fn push(shared: &Arc<Shared>, task: &TaskId, id: &str) -> Reply {
    crate::undo::guarded(shared, task, "Push", || push_inner(shared, task, id))
}

fn push_inner(shared: &Arc<Shared>, task: &TaskId, id: &str) -> Reply {
    let Some(mut w) = lock(&shared.core).store.pr_watch(id).ok().flatten().filter(|w| &w.task == task) else { return Reply::error(ErrorCode::NotFound, "There is no such pull request.") };
    if w.pr.state.over() {
        return refused("This pull request is over, so there is nothing to push to.");
    }
    let Ok(own) = land::own(shared, task) else { return refused("This thread has no branch of its own. Nothing was pushed.") };
    let g = Git(own.tree.clone());
    let push = g.signed_command(&["push", "origin", &own.branch]);
    match print(push, &own.tree, PUSH_LIMIT) {
        Some(p) if p.ok => {}
        Some(p) => return refused(format!("git could not push {}. It said:\n\n{}\n\nNothing changed on GitHub.", own.branch, plainly(&p))),
        None => return refused("git took too long to push, so Neko stopped waiting. Check your connection and try again."),
    }
    w.pushed = g.head();
    w.pr.unpushed = 0;
    w.pr.push_why = None;
    // CI is about to run again: look soon, and the newest commit is news again when it fails.
    w.quiet = 0;
    w.next_ms = shared.rounds.now() + 5_000;
    let _ = lock(&shared.core).store.save_pr_watch(&w);
    save_card(shared, &w);
    crate::undo::note_line(shared, task, &format!("Pushed to {}", w.pr.name()));
    shared.rounds.poke();
    Reply::Ok
}

/// `watch_pr`: Stop watching, or watch again.
pub fn watch(shared: &Arc<Shared>, task: &TaskId, id: &str, on: bool) -> Reply {
    let Some(mut w) = lock(&shared.core).store.pr_watch(id).ok().flatten().filter(|w| &w.task == task) else { return Reply::error(ErrorCode::NotFound, "There is no such pull request.") };
    if w.pr.state.over() {
        return refused("This pull request is over, so there is nothing to watch.");
    }
    if w.pr.watching == on {
        return Reply::Ok;
    }
    w.pr.watching = on;
    w.next_ms = shared.rounds.now();
    let _ = lock(&shared.core).store.save_pr_watch(&w);
    save_card(shared, &w);
    shared.rounds.poke();
    Reply::Ok
}

// ---- Settings ---------------------------------------------------------------------------------------------------------------------

pub fn get_settings(shared: &Shared, workspace: &str) -> Reply {
    match lock(&shared.core).store.pr_settings(workspace) {
        Ok(settings) => Reply::PrSettings { workspace: workspace.to_owned(), settings },
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

pub fn set_settings(shared: &Shared, workspace: &str, settings: PrSettings) -> Reply {
    let settings = settings.clamped();
    let mut core = lock(&shared.core);
    match core.store.set_pr_settings(workspace, &settings) {
        Ok(()) => {
            drop(core);
            shared.rounds.poke();
            Reply::PrSettings { workspace: workspace.to_owned(), settings }
        }
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

/// A thread was removed: its pull requests are no longer looked at.
pub fn forget_task(shared: &Shared, task: &TaskId) {
    let _ = lock(&shared.core).store.delete_pr_watches_of(task);
}
