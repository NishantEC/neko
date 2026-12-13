//! Fake data for design and testing (docs/knowledge/mocking.md): a **real store** filled with realistic placeholder data, written into
//! a data folder **before** any daemon runs. The real, unchanged daemon then opens that folder; nothing in the daemon or the app knows
//! the data is fake. States that need a live run (working, waiting on the person) are not stored: they come from real threads started
//! afterwards (`apps/neko/examples/mock/live.rs`).
//!
//! Everything goes through the calls a real run goes through (`RunBook` begins and finishes), so every row is one the app already
//! knows how to draw. Nothing here calls a model or a paid service. Names are placeholders (acme, miso, mochi, tofu). The data is
//! seeded: the same preset and seed make the same data. It started as the load test's generator (`tests/load.rs`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use neko_protocol::pr::{PrChecks, PrReview, PrState, PullRequest};
use neko_protocol::schedule::{Schedule, SystemZone};
use neko_protocol::{Part, PartBody, PartId, PermissionMode, Pricing, SubPlace, TaskId};

use crate::clock::Clock;
use crate::conductor::{Out, RunBook, Who};
use crate::rounds::Env;
use crate::runtime::{AgentEvent, Failure, Outcome, Reported};
use crate::subagents::NewSubagent;
use crate::{Core, Place};

/// How many threads are in each state. A thread is counted in at most one of `needs`, `working` and `failed`; `snoozed` and
/// `settled` are threads at rest, apart; `unread`, `prs` and `kittens` are each their own pick of threads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Threads with a request or a question waiting for the person (live: never stored).
    pub needs: u32,
    /// Threads with a run going (live: never stored).
    pub working: u32,
    pub failed: u32,
    pub unread: u32,
    pub prs: u32,
    pub kittens: u32,
    pub snoozed: u32,
    pub settled: u32,
}

impl Counts {
    /// What a store can hold with no daemon running: everything but the states of a live run.
    pub fn stored(self) -> Counts {
        Counts { needs: 0, working: 0, ..self }
    }
}

/// The presets (the Sidebar lab's, now data in a real store).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Preset {
    Empty,
    NewUser,
    #[default]
    Power,
    Extreme,
}

/// What a preset makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub projects: usize,
    pub threads_per: usize,
    pub cats: usize,
    pub rounds: usize,
    /// All eight counts: `needs` and `working` are for the live step, the rest are stored.
    pub counts: Counts,
    pub long_titles: bool,
}

impl Preset {
    pub const ALL: [Preset; 4] = [Preset::Empty, Preset::NewUser, Preset::Power, Preset::Extreme];

    /// The name `neko-mock-store --preset` and `scripts/mock.sh` take.
    pub fn name(self) -> &'static str {
        match self {
            Preset::Empty => "empty",
            Preset::NewUser => "new",
            Preset::Power => "power",
            Preset::Extreme => "extreme",
        }
    }

    /// A preset by name (`new_user` and `new-user` are `new`).
    pub fn parse(name: &str) -> Option<Preset> {
        match name.trim().to_lowercase().replace(['_', '-', ' '], "").as_str() {
            "empty" => Some(Preset::Empty),
            "new" | "newuser" => Some(Preset::NewUser),
            "power" | "poweruser" => Some(Preset::Power),
            "extreme" => Some(Preset::Extreme),
            _ => None,
        }
    }

    pub fn shape(self) -> Shape {
        let c = |needs, working, failed, unread, prs, kittens, snoozed, settled| Counts { needs, working, failed, unread, prs, kittens, snoozed, settled };
        match self {
            Preset::Empty => Shape { projects: 0, threads_per: 0, cats: 0, rounds: 0, counts: Counts::default(), long_titles: false },
            Preset::NewUser => Shape { projects: 1, threads_per: 2, cats: 0, rounds: 0, counts: c(0, 1, 0, 1, 0, 0, 0, 0), long_titles: false },
            Preset::Power => Shape { projects: 8, threads_per: 15, cats: 6, rounds: 2, counts: c(4, 5, 2, 9, 14, 6, 3, 12), long_titles: false },
            Preset::Extreme => Shape { projects: 20, threads_per: 25, cats: 8, rounds: 4, counts: c(12, 14, 6, 40, 60, 20, 15, 80), long_titles: true },
        }
    }
}

/// A clock for the generator: the system's, unless pinned. While a thread is made it is pinned to when that thread "happened", so
/// ages run from minutes to days.
#[derive(Clone, Default)]
pub struct MockClock(Arc<AtomicI64>);

impl MockClock {
    pub fn pin(&self, ms: i64) {
        self.0.store(ms, Ordering::SeqCst);
    }
    pub fn unpin(&self) {
        self.0.store(0, Ordering::SeqCst);
    }
}

impl Clock for MockClock {
    fn now_ms(&self) -> i64 {
        match self.0.load(Ordering::SeqCst) {
            0 => crate::SystemClock.now_ms(),
            pinned => pinned,
        }
    }
}

/// What one thread should be, from the plan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Flags {
    failed: bool,
    snoozed: bool,
    settled: bool,
    unread: bool,
    pr: Option<PrState>,
    kittens: usize,
}

/// What a run of the generator made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub projects: usize,
    pub threads: usize,
    pub cats: usize,
    pub rounds: usize,
    /// The counts stored (`needs` and `working` are 0: those are the live step's).
    pub counts: Counts,
}

fn who() -> Who {
    Who { id: "claude".into(), name: "Claude Code".into(), sign_in: "claude auth login".into(), install: "install".into(), pricing: Pricing::ApiEquivalent }
}

/// Fills the store of `core` (empty; its data folder is `dir`, where the projects' folders are made) with `preset`'s data. `seed`
/// picks which threads are in which state; the same seed makes the same data. `long_titles` forces long titles.
pub fn generate(core: &mut Core, clock: &MockClock, preset: Preset, seed: u64, long_titles: bool, dir: &Path) -> Result<Made, String> {
    let s = preset.shape();
    let long_titles = long_titles || s.long_titles;
    // A store made to be thrown away: no fsync at each of the thousands of small writes.
    let _ = core.store.conn.execute_batch("PRAGMA synchronous = OFF");
    let projects = s.projects.min(PROJECTS.len());
    let mut places: Vec<(String, String)> = Vec::new();
    for name in PROJECTS.iter().take(projects) {
        let folder: PathBuf = dir.join("folders").join(name);
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let folder_s = std::fs::canonicalize(&folder).map_err(|e| e.to_string())?.to_string_lossy().into_owned();
        let added = core.add_workspace(&folder_s).map_err(|e| format!("{e:?}"))?;
        places.push((added.workspace.id.clone(), folder_s));
    }
    let mut cats: Vec<String> = Vec::new();
    for (name, face, purpose) in CATS.iter().take(s.cats.min(CATS.len())) {
        let (cat, _) = core.create_cat(name, Some(face), Some(purpose), places.first().map(|p| p.0.as_str())).map_err(|e| format!("{e:?}"))?;
        cats.push(cat.id);
    }
    let total = projects * s.threads_per;
    let mut r = Rng(seed.wrapping_mul(7919).wrapping_add(17));
    let mut bases: Vec<usize> = (0..TITLES.len()).collect();
    r.shuffle(&mut bases);
    let cat_of = cat_threads(total, cats.len());
    let (flags, stored) = plan(seed, total, s.counts.stored());
    let now = core.now();
    let mut ids: Vec<(TaskId, usize)> = Vec::new();
    for n in 0..total {
        let p = n / s.threads_per;
        let (ws, folder) = places[p].clone();
        let title = title_of(seed, n, &bases, long_titles);
        clock.pin(now - age_minutes(seed, n) as i64 * 60_000);
        let cat = cat_of.get(&n).map(|c| cats[*c].clone());
        let (task, _) = core.create_task_for(&title, Some(&ws), cat.as_deref()).map_err(|e| format!("{e:?}"))?;
        set_title(core, &task.id, &title, long_titles)?;
        let f = flags[n];
        if f.failed {
            let why = match n % 4 {
                0 => Failure::Reported("Claude Code stopped without finishing.".into()),
                1 => Failure::Reported("The tests failed 3 times.".into()),
                2 => Failure::Reported("Ran out of context.".into()),
                _ => Failure::Reported("The branch has conflicts.".into()),
            };
            finished_run(core, &task.id, &folder, 1, &title, Outcome::Failed(why)).map_err(|e| e.to_string())?;
        } else {
            finished_run(core, &task.id, &folder, 1 + n % 3, &title, Outcome::Done).map_err(|e| e.to_string())?;
        }
        // Kittens: finished helpers under the thread.
        for k in 0..f.kittens {
            let (sub, _) = core.create_subagent(&task.id, &format!("Check part {}", k + 1), "Look at the tests and report.", NewSubagent { placement: SubPlace::Shared, after: None, draft: false })?;
            finished_run(core, &sub.id, &folder, 1, "Check the tests", Outcome::Done).map_err(|e| e.to_string())?;
        }
        if let Some(state) = f.pr {
            let at = core.now();
            let part = Part { id: PartId(core.new_id("part")), task: task.id.clone(), run: None, seq: core.store.next_part_seq(&task.id).map_err(|e| e.to_string())?, at_ms: at, ended_ms: Some(at), body: PartBody::PullRequest { pr: pull_request(n, state) } };
            core.store.insert_part(&part, at).map_err(|e| e.to_string())?;
        }
        // Read as of the end of what happened; unread is what the plan says (set below).
        let at = core.now();
        core.store.set_read(&task.id, true, at).map_err(|e| e.to_string())?;
        ids.push((task.id, n));
    }
    clock.unpin();
    let now = core.now();
    for (id, n) in &ids {
        let f = flags[*n];
        if f.settled {
            core.store.set_shelf(id, crate::shelf::Shelf::Settle, true, now).map_err(|e| e.to_string())?;
        } else if f.snoozed {
            let days = [1, 2, 4, 9][*n % 4];
            core.store.set_snooze(id, Some(now + days * 86_400_000), now).map_err(|e| e.to_string())?;
        }
        if f.unread {
            core.store.set_read(id, false, now).map_err(|e| e.to_string())?;
        }
    }
    let mut rounds = 0;
    for (name, words, hours) in ROUNDS.iter().take(s.rounds) {
        let ws = places.get(rounds % places.len().max(1)).map(|p| p.0.clone());
        let env = Env { now: core.now(), zone: &SystemZone };
        if core.create_round(name, words, None, false, ws.as_deref(), &Schedule::Every { hours: *hours }, false, env).is_ok() {
            rounds += 1;
        }
    }
    core.store.checkpoint().map_err(|e| e.to_string())?;
    Ok(Made { projects, threads: total, cats: cats.len(), rounds, counts: stored })
}

/// The plan for these counts: what each thread should be. Independent shuffles per kind. Returns the plan and the counts as clamped.
fn plan(seed: u64, total: usize, c: Counts) -> (Vec<Flags>, Counts) {
    let mut flags = vec![Flags::default(); total];
    let order = |salt: u64| -> Vec<usize> {
        let mut r = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D).wrapping_add(salt));
        let mut o: Vec<usize> = (0..total).collect();
        r.shuffle(&mut o);
        o
    };
    let failed = (c.failed as usize).min(total);
    for &i in order(1).iter().take(failed) {
        flags[i].failed = true;
    }
    let rest: Vec<usize> = order(2).into_iter().filter(|&i| !flags[i].failed).collect();
    let snoozed = (c.snoozed as usize).min(rest.len());
    let settled = (c.settled as usize).min(rest.len() - snoozed);
    for (k, &i) in rest.iter().enumerate().take(snoozed + settled) {
        if k < snoozed {
            flags[i].snoozed = true;
        } else {
            flags[i].settled = true;
        }
    }
    let unread = (c.unread as usize).min(total);
    for &i in order(3).iter().take(unread) {
        flags[i].unread = true;
    }
    let prs = (c.prs as usize).min(total);
    for (k, &i) in order(4).iter().take(prs).enumerate() {
        flags[i].pr = Some(match (i * 7 + k) % 20 {
            0..=11 => PrState::Open,
            12..=15 => PrState::Draft,
            16..=18 => PrState::Merged,
            _ => PrState::Closed,
        });
    }
    let kittens = if total == 0 { 0 } else { (c.kittens as usize).min(total * 3) };
    let korder = order(5);
    for k in 0..kittens {
        flags[korder[k % total]].kittens += 1;
    }
    let clamped = Counts { needs: 0, working: 0, failed: failed as u32, unread: unread as u32, prs: prs as u32, kittens: kittens as u32, snoozed: snoozed as u32, settled: settled as u32 };
    (flags, clamped)
}

fn title_of(seed: u64, n: usize, bases: &[usize], long: bool) -> String {
    let mut title = TITLES[bases[n % TITLES.len()]].to_owned();
    if n >= TITLES.len() {
        title.push_str(WHERE[(n / TITLES.len() - 1) % WHERE.len()]);
    }
    let mut r = Rng(seed ^ (n as u64).wrapping_mul(0x9E37_79B9));
    if long && r.below(3) != 0 {
        title.push_str(LONG_TAILS[r.below(LONG_TAILS.len())]);
    }
    title
}

/// A thread's title: the full words when long titles are on (what the app must cut itself), else as the daemon cuts them.
fn set_title(core: &mut Core, id: &TaskId, text: &str, long: bool) -> Result<(), String> {
    let title = if long { text.to_owned() } else { neko_protocol::title::short_title(text) };
    core.store.conn.execute("UPDATE tasks SET title = ?2, words = ?3 WHERE id = ?1", rusqlite::params![id.0, title, text]).map_err(|e| e.to_string())?;
    Ok(())
}

/// A finished run in `folder`: a tool call, a few words and usage per turn.
fn finished_run(core: &mut Core, task: &TaskId, folder: &str, turns: usize, words: &str, outcome: Outcome) -> Result<Vec<Out>, crate::StoreError> {
    let place = Place { workdir: folder.to_owned(), branch: None, base_commit: None, repo: None, plain: true };
    let (mut b, mut outs) = RunBook::begin(core, task, who(), place, PermissionMode::Ask, None, Some(words), None)?;
    for i in 0..turns {
        let now = core.now();
        outs.extend(b.on(core, AgentEvent::ToolStarted { id: format!("toolu_{i}"), name: "Read".into(), summary: format!("src/file_{i}.rs"), input: format!("{{\"file_path\":\"src/file_{i}.rs\"}}") }, now)?);
        outs.extend(b.on(core, AgentEvent::ToolFinished { id: format!("toolu_{i}"), ok: true, output: "fn main() {}\n".repeat(3), exit: None }, now)?);
        outs.extend(b.on(core, AgentEvent::TextDelta(LINES[(i + words.len()) % LINES.len()].to_owned()), now)?);
        outs.extend(b.on(core, AgentEvent::TextDone, now)?);
    }
    let now = core.now();
    outs.extend(b.on(core, AgentEvent::Usage(Reported { input_tokens: 1200, output_tokens: 300, cached_tokens: 9000, cost_usd: Some(0.02), model: Some("claude-sonnet-4-5".into()), context_tokens: None, context_window: None, cache_write_tokens: Some(200) }), now)?);
    outs.extend(b.finish(core, outcome, None, now, false)?);
    Ok(outs)
}

fn pull_request(n: usize, state: PrState) -> PullRequest {
    let number = 120 + (n as u64 * 37) % 880;
    let branch = BRANCHES[n % BRANCHES.len()].to_owned();
    PullRequest {
        id: format!("pr_mock{n}"),
        repo: "acme/web".into(),
        number,
        url: format!("https://example.com/acme/web/pull/{number}"),
        branch,
        base: "main".into(),
        state,
        checks: match n % 4 {
            0 => PrChecks::Passing,
            1 => PrChecks::Pending,
            2 => PrChecks::Failing,
            _ => PrChecks::None,
        },
        review: if n % 5 == 0 { PrReview::Approved } else { PrReview::None },
        conflicts: false,
        head: "a1b2c3d".into(),
        failing: Vec::new(),
        watching: false,
        unpushed: 0,
        looked_ms: None,
        trouble: None,
        push_why: None,
    }
}

/// Which threads each cat leads, by their place in the order they were made: three each, apart.
fn cat_threads(total: usize, cats: usize) -> HashMap<usize, usize> {
    let mut m = HashMap::new();
    if total == 0 {
        return m;
    }
    for c in 0..cats {
        for k in 0..3 {
            let mut i = (c * 11 + k * 5) % total;
            while m.contains_key(&i) {
                i = (i + 1) % total;
            }
            m.insert(i, c);
        }
    }
    m
}

/// How old a thread is, in minutes: mostly recent, with a long tail.
fn age_minutes(seed: u64, n: usize) -> u32 {
    let mut r = Rng(seed ^ (n as u64).wrapping_mul(0xA24B_AED4_963E_E407));
    match r.below(10) {
        0..=3 => 1 + r.below(59) as u32,
        4..=6 => 60 + r.below(60 * 23) as u32,
        // Under the week after which the daemon settles a thread by itself, so the settled count is the plan's.
        _ => 60 * 24 + r.below(60 * 24 * 4) as u32,
    }
}

/// A small seeded random source (SplitMix64): the same seed makes the same data.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}

const PROJECTS: [&str; 20] = [
    "acme-api",
    "acme-web",
    "acme-ios",
    "docs",
    "infra",
    "billing",
    "marketing-site",
    "design-system",
    "acme-android",
    "analytics",
    "auth-service",
    "search",
    "notifications",
    "payments",
    "data-pipeline",
    "admin-console",
    "mobile-sdk",
    "status-page",
    "cli",
    "edge-proxy",
];

const CATS: [(&str, &str, &str); 8] = [
    ("miso", "tabby", "Keeps the API green"),
    ("mochi", "ginger", "Reviews every pull request"),
    ("tofu", "tuxedo", "Docs and release notes"),
    ("yuzu", "calico", "iOS work"),
    ("kuro", "void", "Infra and on-call"),
    ("sesame", "siamese", "Billing and invoices"),
    ("nori", "snow", "Design system"),
    ("kinako", "smoke", "Search quality"),
];

const ROUNDS: [(&str, &str, u32); 4] = [
    ("Morning triage", "Look at what came in overnight and say what needs a person.", 24),
    ("Dependency check", "List the dependencies with a new release and say which are safe to bump.", 12),
    ("Docs link check", "Check every link in the docs and list the broken ones.", 24),
    ("Flaky test hunt", "Run the test suite three times and list the tests that disagree.", 24),
];

const TITLES: [&str; 48] = [
    "Fix the token refresh race on login",
    "Add rate limiting to the public API",
    "Move session storage to Redis",
    "Migrate the users table to UUID keys",
    "Speed up the nightly build",
    "Flaky test in checkout flow",
    "Add dark mode to the settings page",
    "Upgrade React Native to 0.76",
    "Write the v2 webhooks guide",
    "Retry failed invoice emails",
    "Paginate the audit log endpoint",
    "Crash on launch when offline",
    "Replace moment with date-fns",
    "Add Terraform for the staging VPC",
    "Rotate the S3 access keys",
    "Search returns stale results after edit",
    "Add Apple Pay to checkout",
    "Tidy the onboarding copy",
    "Fix 500 on empty cart",
    "Cache avatars on the CDN",
    "Make the hero image load faster",
    "Port the button to the new tokens",
    "Add an index for orders by customer",
    "Explain the spike in p95 latency",
    "Bump the Node runtime to 22",
    "Fix push notifications on Android 15",
    "Add CSV export to reports",
    "Remove the legacy v1 endpoints",
    "Write tests for the proration logic",
    "Draft the Q1 changelog",
    "Handle SSO users without email",
    "Fix the date picker in Safari",
    "Add a health check for the worker",
    "Split the monolith's billing module",
    "Translate the pricing page",
    "Fix memory leak in the image resizer",
    "Add feature flags for the new editor",
    "Investigate the dropped webhooks",
    "Make the sidebar keyboard friendly",
    "Add OpenTelemetry tracing",
    "Clean up unused CSS",
    "Fix double charge on retry",
    "Add the status page incident banner",
    "Rename the Settings button to Preferences",
    "Lint the Terraform modules",
    "Set up preview deploys per branch",
    "Add a dry run to the migration script",
    "Answer the question about the refund policy",
];

const LONG_TAILS: [&str; 6] = [
    " and keep the old endpoint working until every mobile client has moved over",
    " without breaking the customers who still pin the 2024-06 API version",
    " (the one that only happens on the second login after a password reset)",
    " across web, iOS and Android, with a migration note for the support team",
    " and add a regression test so it never comes back in the next release",
    " then write up what we learned for the incident review on Thursday",
];

const WHERE: [&str; 11] = [
    " on staging",
    " for the EU region",
    " in the admin view",
    " for enterprise accounts",
    " behind a flag",
    " for the v2 API",
    " on Android",
    " in the iOS app",
    " before the release",
    " for new sign-ups",
    " in the nightly job",
];

const LINES: [&str; 10] = [
    "Added the migration and a test for it.",
    "Running the tests for acme-api.",
    "Checked all 31 links; two redirect.",
    "Renamed the label in 4 files.",
    "The nightly build is slow because of the asset step.",
    "Wrote the guide's first draft.",
    "Found the race: two refreshes share one token.",
    "Moved the blog to the new layout.",
    "Reading the logs from last night.",
    "Opened a pull request with the fix.",
];

const BRANCHES: [&str; 8] = ["fix/token-refresh", "feat/rate-limit", "chore/node-22", "fix/empty-cart", "feat/apple-pay", "docs/webhooks-v2", "fix/safari-picker", "feat/csv-export"];
