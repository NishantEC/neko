//! The Sidebar lab (docs/knowledge/sidebar-lab.md): the real sidebar's drawing (`crate::sidebar::draw`, option E, the owner's pick)
//! fed by fake data, with a dev overlay pinned bottom-right that sets every state: the data preset, the shape, each state's count,
//! long titles, the look, the window's width, the folds. Help ▸ Sidebar Lab… or ⌥⌘⇧L opens and closes it; closing it brings back
//! the real sidebar with the real data, untouched.
//!
//! **The lab never sends anything to the daemon and never touches the store.** Its data lives here, in memory, made from a seed; a
//! press in the lab changes only [`Lab`] (and asks the window to resize or change appearance through [`LabFx`]).
//!
//! # How it reaches the drawing
//!
//! The lab's [`Data`] is the sidebar's own view model (`crate::sidebar::model`): [`Lab::side`] makes the [`Side`] the real sidebar is
//! drawn from, with [`Source::Lab`], so a press comes back here ([`act`]) and changes only the lab: a rail tile sets the place (Rounds,
//! Briefing, Usage, Help and Settings light their tile and leave the panel where it was, as their pages do in the app), a row is
//! selected, a fold flips.
//!
//! # The data
//!
//! * [`Lab`]: the lab's whole state. `preset` ([`Preset`]), the shape (`projects`, `threads_per`, `cats`), `counts` ([`Counts`]),
//!   `long_titles`, `look` ([`Look`]), `width` (the window width chosen, if any), `seed`, `data` ([`Data`]), `selected` (a thread's
//!   `t-…` id, `cat:<id>`, or a button's own word such as `"new-thread"`), the folds (`fold_all`, `flipped`), `place` (the panel's)
//!   and `page` (a tile that stands for a page).
//! * [`Data`]: `projects`, `threads`, `cats` (`crate::sidebar::model`). A thread's `idle_s` is its age; within a project the threads
//!   are newest first. Cats are miso, mochi, tofu, yuzu, kuro, sesame, nori and kinako; a cat's state comes from its clowder.
//! * [`Counts`]: how many threads are in each state: `needs`, `working`, `failed`, `unread`, `prs`, `kittens` (threads with
//!   kittens), `snoozed`, `settled`. The data has exactly these (clamped to what fits).

pub mod overlay;

use std::collections::HashSet;

use rune::El;

pub use crate::sidebar::model::{Data, Place, Pr, PrState, ThreadState};
use crate::sidebar::model::{Act, Cat, HUES, NeedRow, Project, Side, Source, Thread, age, lower_first};
use crate::state::App;
use crate::ui::base::Theme;

/// The data presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Preset {
    Empty,
    NewUser,
    #[default]
    Power,
    Extreme,
}

impl Preset {
    pub const ALL: [Preset; 4] = [Preset::Empty, Preset::NewUser, Preset::Power, Preset::Extreme];
    pub fn name(self) -> &'static str {
        match self {
            Preset::Empty => "Empty",
            Preset::NewUser => "New",
            Preset::Power => "Power",
            Preset::Extreme => "Extreme",
        }
    }
    pub fn index(self) -> usize {
        Preset::ALL.iter().position(|o| *o == self).unwrap_or(0)
    }
    /// Projects, threads per project, cats, counts, long titles.
    pub fn shape(self) -> (usize, usize, usize, Counts, bool) {
        match self {
            Preset::Empty => (0, 0, 0, Counts::default(), false),
            Preset::NewUser => (1, 2, 0, Counts { working: 1, unread: 1, ..Counts::default() }, false),
            Preset::Power => (8, 15, 6, Counts { needs: 4, working: 5, failed: 2, unread: 9, prs: 14, kittens: 6, snoozed: 3, settled: 12 }, false),
            Preset::Extreme => (20, 25, 8, Counts { needs: 12, working: 14, failed: 6, unread: 40, prs: 60, kittens: 20, snoozed: 15, settled: 80 }, true),
        }
    }
}

/// Light, dark or the system's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Look {
    Light,
    Dark,
    #[default]
    System,
}

/// How many threads are in each state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Counts {
    pub needs: usize,
    pub working: usize,
    pub failed: usize,
    pub unread: usize,
    pub prs: usize,
    pub kittens: usize,
    pub snoozed: usize,
    pub settled: usize,
}

/// One count, by its place in [`Counts::NAMES`].
impl Counts {
    pub const NAMES: [&'static str; 8] = ["Needs you", "Working", "Failed", "Unread", "PRs", "Kittens", "Snoozed", "Settled"];
    pub fn get(&self, i: usize) -> usize {
        [self.needs, self.working, self.failed, self.unread, self.prs, self.kittens, self.snoozed, self.settled][i.min(7)]
    }
    pub fn set(&mut self, i: usize, n: usize) {
        match i {
            0 => self.needs = n,
            1 => self.working = n,
            2 => self.failed = n,
            3 => self.unread = n,
            4 => self.prs = n,
            5 => self.kittens = n,
            6 => self.snoozed = n,
            _ => self.settled = n,
        }
    }
}

/// What the lab asks of the window (the next poll does it): only the window's own size and appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LabFx {
    Resize(f32, f32),
    /// None: the system's appearance again.
    Scheme(Option<bool>),
}

/// The lab's whole state.
#[derive(Clone, Debug)]
pub struct Lab {
    pub preset: Preset,
    pub projects: usize,
    pub threads_per: usize,
    pub cats: usize,
    pub counts: Counts,
    pub long_titles: bool,
    pub look: Look,
    pub width: Option<f32>,
    pub seed: u64,
    pub data: Data,
    pub selected: Option<String>,
    /// "Fold all" (Some(true)) or "Open all" (Some(false)) since the last press; None: each fold at rest.
    pub fold_all: Option<bool>,
    /// Folds flipped from what they would be otherwise.
    pub flipped: HashSet<String>,
    /// The place the panel shows (a list place), and the tile lit for a page (Rounds, Briefing, Usage, Help, Settings).
    pub place: Place,
    pub page: Option<Place>,
    /// The overlay folded to a pill; how far it was dragged from its corner (points left and up).
    pub collapsed: bool,
    pub offset: (f32, f32),
    pub drag_from: (f32, f32),
    /// The window's size before the lab changed it (restored on close).
    pub size_before: Option<(f32, f32)>,
}

impl Default for Lab {
    fn default() -> Self {
        Lab::new(Preset::Power)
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

const NEEDS: [&str; 6] = ["Run cargo test", "Edit 3 files in src/auth", "Answer: which region?", "Approve the plan", "Run npm install", "Push to origin"];
const FAILS: [&str; 4] = ["Claude Code is not signed in.", "The tests failed 3 times.", "Ran out of context.", "The branch has conflicts."];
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
const SNOOZES: [&str; 4] = ["Mon 09:00", "Tomorrow 08:00", "Fri 14:00", "Dec 20"];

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


/// Makes the data: `projects` × `threads_per` threads, `cats` cats, exactly `counts` (clamped to what fits; the clamped counts are
/// returned).
pub fn generate(seed: u64, projects: usize, threads_per: usize, cats: usize, counts: Counts, long_titles: bool) -> (Data, Counts) {
    let mut r = Rng(seed.wrapping_mul(7919).wrapping_add(17));
    let projects = projects.min(PROJECTS.len());
    let cats = cats.min(CATS.len());
    let ps: Vec<Project> = (0..projects).map(|i| Project { id: PROJECTS[i].to_owned(), name: PROJECTS[i].to_owned(), hue: i % HUES.len(), page: true }).collect();
    let cs: Vec<Cat> = (0..cats).map(|i| Cat { id: CATS[i].0.to_owned(), name: CATS[i].0.to_owned(), face: CATS[i].1.to_owned(), purpose: CATS[i].2.to_owned(), state: ThreadState::Idle, doing: String::new(), idle_s: u64::MAX }).collect();
    let total = projects * threads_per;
    let mut threads: Vec<Thread> = Vec::with_capacity(total);
    // Minutes since each thread's last activity, by index.
    let mut ages: Vec<u32> = Vec::with_capacity(total);
    // Every title is different (a list reads each row by its name): the base titles in a seeded order, and past them the same work
    // somewhere else ("… on staging").
    let mut bases: Vec<usize> = (0..TITLES.len()).collect();
    r.shuffle(&mut bases);
    for p in 0..projects {
        for _ in 0..threads_per {
            let n = threads.len();
            let mut title = TITLES[bases[n % TITLES.len()]].to_owned();
            if n >= TITLES.len() {
                title.push_str(WHERE[(n / TITLES.len() - 1) % WHERE.len()]);
            }
            if long_titles && r.below(3) != 0 {
                title.push_str(LONG_TAILS[r.below(LONG_TAILS.len())]);
            }
            // Where it works was drawn here once; the draws stay, so a seed makes the same data it always made.
            if r.below(20) <= 16 {
                r.below(BRANCHES.len());
            }
            // Mostly recent, a long tail of older work.
            let age_min = match r.below(10) {
                0..=3 => 1 + r.below(59) as u32,
                4..=6 => 60 + r.below(60 * 23) as u32,
                _ => 60 * 24 + r.below(60 * 24 * 20) as u32,
            };
            ages.push(age_min);
            threads.push(Thread {
                id: format!("t-{n}"),
                project: p,
                title,
                state: if r.below(3) == 0 { ThreadState::Idle } else { ThreadState::Done },
                unread: false,
                snoozed: None,
                settled: false,
                archived: false,
                pinned: false,
                kittens: 0,
                pr: None,
                idle_s: 0,
                age: String::new(),
                cat: None,
                line: LINES[r.below(LINES.len())].to_owned(),
            });
        }
    }
    let mut c = counts;
    // States: needs, then working, then failed, from one shuffled order.
    let mut order: Vec<usize> = (0..total).collect();
    r.shuffle(&mut order);
    c.needs = c.needs.min(total);
    c.working = c.working.min(total - c.needs);
    c.failed = c.failed.min(total - c.needs - c.working);
    let busy = c.needs + c.working + c.failed;
    for (k, &i) in order.iter().enumerate().take(busy) {
        let th = &mut threads[i];
        if k < c.needs {
            th.state = ThreadState::NeedsYou;
            th.line = NEEDS[r.below(NEEDS.len())].to_owned();
            ages[i] = ages[i].min(90);
        } else if k < c.needs + c.working {
            th.state = ThreadState::Working;
            ages[i] = ages[i].min(30);
        } else {
            th.state = ThreadState::Failed;
            th.line = FAILS[r.below(FAILS.len())].to_owned();
        }
    }
    // Snoozed and settled: only threads at rest, apart.
    let rest: Vec<usize> = order[busy..].to_vec();
    c.snoozed = c.snoozed.min(rest.len());
    c.settled = c.settled.min(rest.len() - c.snoozed);
    for (k, &i) in rest.iter().enumerate().take(c.snoozed + c.settled) {
        if k < c.snoozed {
            threads[i].snoozed = Some(SNOOZES[r.below(SNOOZES.len())].to_owned());
        } else {
            threads[i].settled = true;
            ages[i] = ages[i].max(60 * 24 * 2);
        }
    }
    // Unread, PRs and kittens: each its own pick of threads.
    let pick = |n: usize, r: &mut Rng| -> Vec<usize> {
        let mut o: Vec<usize> = (0..total).collect();
        r.shuffle(&mut o);
        o.truncate(n.min(total));
        o
    };
    c.unread = c.unread.min(total);
    for i in pick(c.unread, &mut r) {
        threads[i].unread = true;
    }
    c.prs = c.prs.min(total);
    for i in pick(c.prs, &mut r) {
        let state = match r.below(20) {
            0..=11 => PrState::Open,
            12..=15 => PrState::Draft,
            16..=18 => PrState::Merged,
            _ => PrState::Closed,
        };
        threads[i].pr = Some(Pr { number: 120 + r.below(880) as u32, state });
    }
    c.kittens = c.kittens.min(total);
    for i in pick(c.kittens, &mut r) {
        threads[i].kittens = 1 + r.below(4) as u8;
    }
    // Clowders: each cat leads with a thread in a telling state (needs, working, working, failed, …), then two more at rest.
    let wants = [ThreadState::NeedsYou, ThreadState::Working, ThreadState::Working, ThreadState::Failed, ThreadState::Done, ThreadState::Idle];
    for ci in 0..cats {
        let want = wants[ci % wants.len()];
        if let Some(i) = order.iter().copied().find(|&i| threads[i].cat.is_none() && threads[i].state == want && !threads[i].settled && threads[i].snoozed.is_none()) {
            threads[i].cat = Some(ci);
        }
        for _ in 0..2 {
            if let Some(i) = order.iter().copied().find(|&i| threads[i].cat.is_none() && matches!(threads[i].state, ThreadState::Done | ThreadState::Idle) && !threads[i].settled && threads[i].snoozed.is_none() && r.below(3) == 0) {
                threads[i].cat = Some(ci);
            }
        }
    }
    for (th, m) in threads.iter_mut().zip(ages) {
        th.idle_s = u64::from(m) * 60;
        th.age = age(m);
    }
    // Newest first within a project.
    threads.sort_by_key(|t| (t.project, t.idle_s));
    let mut data = Data { projects: ps, threads, cats: cs };
    fill_cats(&mut data);
    (data, c)
}

/// Each cat's state from its clowder (Needs you, else Failed, else Working, else napping), what it is doing, and how recent it is.
fn fill_cats(d: &mut Data) {
    for c in 0..d.cats.len() {
        let states: Vec<ThreadState> = d.clowder(c).map(|t| t.state).collect();
        let st = [ThreadState::NeedsYou, ThreadState::Failed, ThreadState::Working].into_iter().find(|s| states.contains(s)).unwrap_or(ThreadState::Idle);
        let lead = d.clowder(c).filter(|x| x.state == st).min_by_key(|x| x.idle_s);
        let doing = match (st, lead) {
            (ThreadState::NeedsYou | ThreadState::Failed, Some(x)) => x.line.trim_end_matches('.').to_owned(),
            (ThreadState::Working, Some(x)) => lower_first(&x.title),
            _ => d.cats[c].purpose.clone(),
        };
        let idle = d.clowder(c).map(|x| x.idle_s).min().unwrap_or(u64::MAX);
        let cat = &mut d.cats[c];
        (cat.state, cat.doing, cat.idle_s) = (st, doing, idle);
    }
}

impl Lab {
    pub fn new(preset: Preset) -> Lab {
        let mut l = Lab {
            preset,
            projects: 0,
            threads_per: 0,
            cats: 0,
            counts: Counts::default(),
            long_titles: false,
            look: Look::System,
            width: None,
            seed: 1,
            data: Data::default(),
            selected: None,
            fold_all: None,
            flipped: HashSet::new(),
            place: Place::Home,
            page: None,
            collapsed: false,
            offset: (0.0, 0.0),
            drag_from: (0.0, 0.0),
            size_before: None,
        };
        l.apply_preset(preset);
        l
    }

    /// The preset's shape and counts, then fresh data.
    pub fn apply_preset(&mut self, p: Preset) {
        let (projects, per, cats, counts, long) = p.shape();
        self.preset = p;
        (self.projects, self.threads_per, self.cats, self.counts, self.long_titles) = (projects, per, cats, counts, long);
        self.regenerate();
    }

    /// Makes the data again from the shape, the counts and the seed; the counts become what fitted.
    pub fn regenerate(&mut self) {
        let (data, counts) = generate(self.seed, self.projects, self.threads_per, self.cats, self.counts, self.long_titles);
        self.data = data;
        self.counts = counts;
        if self.selected.as_ref().is_some_and(|id| id.starts_with("t-") && !self.data.threads.iter().any(|t| &t.id == id)) {
            self.selected = None;
        }
    }

    /// The appearance the lab forces, if any.
    pub fn dark(&self) -> Option<bool> {
        match self.look {
            Look::Light => Some(false),
            Look::Dark => Some(true),
            Look::System => None,
        }
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.as_deref() == Some(id)
    }

    /// Whether the fold `key` is shut. `folded_at_rest`: how it starts. Fold all and Open all set every fold; a press on one flips
    /// it from there.
    pub fn is_folded(&self, key: &str, folded_at_rest: bool) -> bool {
        self.fold_all.unwrap_or(folded_at_rest) != self.flipped.contains(key)
    }

    pub fn toggle_fold(&mut self, key: &str) {
        if !self.flipped.remove(key) {
            self.flipped.insert(key.to_owned());
        }
    }

    pub fn set_fold_all(&mut self, folded: bool) {
        self.fold_all = Some(folded);
        self.flipped.clear();
    }

    /// How many threads are in a state.
    pub fn count(&self, st: ThreadState) -> usize {
        self.data.threads.iter().filter(|t| t.state == st).count()
    }

    /// The Needs you place's rows: what waits and what could not go on, newest first.
    pub fn needs(&self) -> Vec<NeedRow> {
        self.data
            .threads
            .iter()
            .filter(|x| Data::active(x) && matches!(x.state, ThreadState::NeedsYou | ThreadState::Failed))
            .map(|x| NeedRow {
                id: x.id.clone(),
                title: x.title.clone(),
                line: x.line.clone(),
                project: self.data.projects.get(x.project).map(|p| p.name.clone()).unwrap_or_default(),
                age: x.age.clone(),
                order: x.idle_s,
                unread: x.unread,
                failed: x.state == ThreadState::Failed,
            })
            .collect()
    }

    /// The view model the real sidebar is drawn from, made of the lab's data.
    pub fn side(&self) -> Side<'_> {
        Side {
            src: Source::Lab,
            place: self.place,
            lit: self.page.unwrap_or(self.place),
            data: &self.data,
            selected: self.selected.clone(),
            menu_thread: None,
            fold_all: self.fold_all,
            flipped: &self.flipped,
            needs: self.needs(),
            waiting: self.count(ThreadState::NeedsYou),
            loading: false,
            foot: None,
            meter: None,
            menus: None,
            menu_placed: std::cell::Cell::new(false),
            layer: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// Any change to the lab from a press: `f` on the lab, when it is open.
    pub fn press(f: impl Fn(&mut Lab) + 'static) -> impl Fn(&mut App) + 'static {
        move |s: &mut App| {
            if let Some(l) = s.lab.as_mut() {
                f(l);
            }
        }
    }
}

/// What a press in the lab's sidebar does: it changes only the lab. A list place shows; a page's tile is lit; a row or a button is
/// selected; a fold flips. Nothing here reaches the daemon.
pub fn act(s: &mut App, a: &Act) {
    let Some(l) = s.lab.as_mut() else { return };
    match a {
        Act::Go(p) if p.is_list() => {
            l.place = *p;
            l.page = None;
        }
        Act::Go(p) => l.page = Some(*p),
        Act::Search => l.selected = Some("search".to_owned()),
        Act::NewThread => l.selected = Some("new-thread".to_owned()),
        Act::NewCat => l.selected = Some("new-cat".to_owned()),
        Act::AddProject => l.selected = Some("add-project".to_owned()),
        Act::Thread(id) | Act::Need(id) => l.selected = Some(id.clone()),
        Act::Cat(id) => l.selected = Some(format!("cat:{id}")),
        Act::Project(id) => l.selected = Some(format!("project:{id}")),
        Act::Fold(key) => l.toggle_fold(key),
        Act::ThreadMenu(_) | Act::ProjectMenu(_) => {}
    }
}

thread_local! {
    /// The window's height as the last view saw it (a width preset keeps it).
    pub static HEIGHT: std::cell::Cell<f32> = const { std::cell::Cell::new(800.0) };
}

impl App {
    /// Help ▸ Sidebar Lab… and ⌥⌘⇧L: opens the lab (the power-user preset), or closes it and gives back the real sidebar, its
    /// appearance and the window's size as they were.
    pub fn toggle_lab(&mut self) {
        match self.lab.take() {
            Some(l) => {
                if l.look != Look::System {
                    self.lab_fx.push(LabFx::Scheme(None));
                }
                if let Some((w, h)) = l.size_before {
                    self.lab_fx.push(LabFx::Resize(w, h));
                }
            }
            None => self.lab = Some(Box::new(Lab::new(Preset::Power))),
        }
    }

    /// The overlay's width presets: resizes the window, keeping its height.
    pub fn lab_width(&mut self, w: f32) {
        let now = (self.width.unwrap_or(1200.0), HEIGHT.with(std::cell::Cell::get));
        if let Some(l) = self.lab.as_mut() {
            l.size_before.get_or_insert(now);
            l.width = Some(w);
            self.lab_fx.push(LabFx::Resize(w, now.1));
        }
    }

    pub fn lab_look(&mut self, look: Look) {
        if let Some(l) = self.lab.as_mut() {
            l.look = look;
            let d = l.dark();
            self.lab_fx.push(LabFx::Scheme(d));
        }
    }
}

/// The sidebar while the lab is open: the real sidebar's drawing of the lab's data, keyed `lab-sidebar`.
pub fn sidebar(s: &App, t: &Theme, _lights: f32, layer: &mut Vec<El>) -> El {
    let Some(lab) = s.lab.as_deref() else { return rune::el() };
    let side = lab.side();
    let v = crate::sidebar::draw::view(t, &side);
    layer.extend(side.layer.take());
    rune::col().key("lab-sidebar").role("group").label("Sidebar lab").h_full().child(v)
}

/// The lab's scenes (`scenes.rs`, `sidebar-lab-*`): the power user at Home unless `which` says otherwise.
pub fn scene(s: &mut App, which: &str) {
    let preset = match which {
        "empty" | "empty-cats" => Preset::Empty,
        "new" => Preset::NewUser,
        "extreme" | "extreme-cats" => Preset::Extreme,
        _ => Preset::Power,
    };
    let mut lab = Lab::new(preset);
    match which {
        "cats" | "empty-cats" | "extreme-cats" => lab.place = Place::Cats,
        "threads" => lab.place = Place::Threads,
        "needs" => lab.place = Place::NeedsYou,
        "pill" => lab.collapsed = true,
        "states" => {
            // A selected thread in the Threads section, the second project folded, the first project's "and N more" and the snoozed
            // and settled list open.
            let pick = crate::sidebar::draw::top_threads(&lab.side()).get(1).map(|x| x.id.clone());
            lab.selected = pick;
            if let Some(p) = lab.data.projects.get(1).map(|p| crate::sidebar::model::project_key(&p.id)) {
                lab.toggle_fold(&p);
            }
            if let Some(p) = lab.data.projects.first().map(|p| crate::sidebar::model::more_key(&p.id)) {
                lab.flipped.insert(p);
            }
            lab.flipped.insert(crate::sidebar::model::REST_KEY.to_owned());
        }
        _ => {}
    }
    s.lab = Some(Box::new(lab));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_make_the_stated_shape() {
        let l = Lab::new(Preset::Power);
        assert_eq!((l.data.projects.len(), l.data.threads.len(), l.data.cats.len()), (8, 120, 6));
        assert!(l.data.threads.iter().any(|t| t.pr.is_some()) && l.data.threads.iter().any(|t| t.kittens > 0));
        let e = Lab::new(Preset::Extreme);
        assert_eq!((e.data.projects.len(), e.data.threads.len()), (20, 500));
        assert!(e.data.threads.iter().any(|t| t.title.chars().count() > 80), "extreme has very long titles");
        let n = Lab::new(Preset::NewUser);
        assert_eq!((n.data.projects.len(), n.data.threads.len(), n.data.cats.len()), (1, 2, 0));
        let z = Lab::new(Preset::Empty);
        assert!(z.data.projects.is_empty() && z.data.threads.is_empty() && z.data.cats.is_empty());
    }

    #[test]
    fn the_data_has_exactly_the_counts() {
        for p in Preset::ALL {
            let l = Lab::new(p);
            let th = &l.data.threads;
            let c = l.counts;
            assert_eq!(c, p.shape().3, "{p:?}: the preset's counts all fit");
            assert_eq!(th.iter().filter(|t| t.state == ThreadState::NeedsYou).count(), c.needs, "{p:?}");
            assert_eq!(th.iter().filter(|t| t.state == ThreadState::Working).count(), c.working, "{p:?}");
            assert_eq!(th.iter().filter(|t| t.state == ThreadState::Failed).count(), c.failed, "{p:?}");
            assert_eq!(th.iter().filter(|t| t.unread).count(), c.unread, "{p:?}");
            assert_eq!(th.iter().filter(|t| t.pr.is_some()).count(), c.prs, "{p:?}");
            assert_eq!(th.iter().filter(|t| t.kittens > 0).count(), c.kittens, "{p:?}");
            assert_eq!(th.iter().filter(|t| t.snoozed.is_some()).count(), c.snoozed, "{p:?}");
            assert_eq!(th.iter().filter(|t| t.settled).count(), c.settled, "{p:?}");
            assert!(th.iter().all(|t| !(t.settled && t.snoozed.is_some())), "snoozed and settled are apart");
        }
    }

    #[test]
    fn counts_past_what_fits_are_clamped_and_the_same_seed_makes_the_same_data() {
        let big = Counts { needs: 999, working: 999, failed: 999, unread: 999, prs: 999, kittens: 999, snoozed: 999, settled: 999 };
        let (d, c) = generate(3, 2, 3, 1, big, false);
        assert_eq!(d.threads.len(), 6);
        assert_eq!(c.needs + c.working + c.failed + c.snoozed + c.settled, 6);
        assert_eq!(generate(9, 8, 15, 6, Preset::Power.shape().3, false), generate(9, 8, 15, 6, Preset::Power.shape().3, false));
        assert_ne!(generate(9, 8, 15, 6, Preset::Power.shape().3, false).0, generate(10, 8, 15, 6, Preset::Power.shape().3, false).0);
    }

    #[test]
    fn the_power_users_cats_show_every_state() {
        let l = Lab::new(Preset::Power);
        let states: Vec<ThreadState> = l.data.cats.iter().map(|c| c.state).collect();
        for s in [ThreadState::NeedsYou, ThreadState::Working, ThreadState::Failed, ThreadState::Idle] {
            assert!(states.contains(&s), "a cat in {s:?}: {states:?}");
        }
    }

    #[test]
    fn folds_follow_fold_all_then_each_press() {
        let mut l = Lab::new(Preset::Power);
        assert!(!l.is_folded("project:docs", false) && l.is_folded("clowder:miso", true));
        l.toggle_fold("project:docs");
        assert!(l.is_folded("project:docs", false));
        l.set_fold_all(false);
        assert!(!l.is_folded("project:docs", false) && !l.is_folded("clowder:miso", true));
        l.set_fold_all(true);
        l.toggle_fold("clowder:miso");
        assert!(l.is_folded("project:docs", false) && !l.is_folded("clowder:miso", true));
    }

    #[test]
    fn every_title_is_different() {
        let l = Lab::new(Preset::Extreme);
        let mut titles: Vec<&str> = l.data.threads.iter().map(|t| t.title.as_str()).collect();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), l.data.threads.len());
    }

    #[test]
    fn a_page_lights_its_tile_and_leaves_the_panel() {
        let mut l = Lab::new(Preset::Power);
        l.place = Place::Cats;
        l.page = Some(Place::Rounds);
        let side = l.side();
        assert_eq!((side.place, side.lit), (Place::Cats, Place::Rounds));
    }
}
