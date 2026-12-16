//! `neko-qa`: drives the real app through one scenario against a real daemon and records it (docs/knowledge/qa.md).
//!
//! Run by `scripts/qa/run.sh`, which builds it, makes the temporary folders and checks afterwards that nothing it started is left.
//!
//! ```text
//! neko-qa --scenario FILE --out DIR --work DIR --daemon BIN [--fake BIN] [--cli fake|real] [--window --app BIN] [--commit SHA]
//! ```
//!
//! Headless (the default): the app's own view, state and link run in Rune's headless runtime, connected to a real `neko-daemon`
//! on a temporary data folder. Unlike Rune's `--script` (which replays on a virtual clock), each step can wait on the wall clock
//! for what the daemon and the CLI do, with a deadline, while frames keep being drawn: every frame goes to ffmpeg for the video,
//! steps that ask for one leave a picture, and each check leaves the accessibility tree.
//!
//! `--window`: the real app in a real window (`qa/window.rs`).

#[path = "qa/pattern.rs"]
mod pattern;
#[path = "qa/record.rs"]
mod record;
#[path = "qa/scenario.rs"]
mod scenario;
#[path = "qa/text.rs"]
mod text;
#[path = "qa/window.rs"]
mod window;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use neko_app::state::{App, Daemon};
use rune::{Env, ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use record::Recorder;
use scenario::{Places, Scenario, Step};

/// Frames per second of the video.
const FPS: f64 = 8.0;
/// A step's wait when the scenario gives none, in seconds.
const WAIT: f64 = 15.0;
/// How long a picture waits for the app to stop moving before it is taken anyway (and the report says so).
const SETTLE_CAP: f64 = 2.0;
/// How long a send may take to show its fate (a thread, a run, a queued row, or the app's words), in seconds.
const SEND_FATE: f64 = 5.0;

pub struct Opts {
    pub scenario: PathBuf,
    pub out: PathBuf,
    pub work: PathBuf,
    pub daemon: PathBuf,
    pub fake: Option<PathBuf>,
    pub app: Option<PathBuf>,
    pub real: bool,
    pub window: bool,
    pub commit: String,
}

fn opts() -> Result<Opts, String> {
    let mut a = std::env::args().skip(1);
    let (mut scenario, mut out, mut work, mut daemon, mut fake, mut app) = (None, None, None, None, None, None);
    let (mut real, mut window, mut commit) = (false, false, "unknown".to_owned());
    while let Some(x) = a.next() {
        let mut val = || a.next().ok_or(format!("{x} needs a value"));
        match x.as_str() {
            "--scenario" => scenario = Some(PathBuf::from(val()?)),
            "--out" => out = Some(PathBuf::from(val()?)),
            "--work" => work = Some(PathBuf::from(val()?)),
            "--daemon" => daemon = Some(PathBuf::from(val()?)),
            "--fake" => fake = Some(PathBuf::from(val()?)),
            "--app" => app = Some(PathBuf::from(val()?)),
            "--cli" => real = val()? == "real",
            "--window" => window = true,
            "--commit" => commit = val()?,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let o = Opts {
        scenario: scenario.ok_or("--scenario FILE")?,
        out: out.ok_or("--out DIR")?,
        work: work.ok_or("--work DIR")?,
        daemon: daemon.ok_or("--daemon BIN")?,
        fake,
        app,
        real,
        window,
        commit,
    };
    if !o.real && o.fake.is_none() {
        return Err("--cli fake needs --fake BIN".into());
    }
    if o.window && o.app.is_none() {
        return Err("--window needs --app BIN".into());
    }
    Ok(o)
}

fn main() {
    let o = match opts() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("neko-qa: {e}");
            std::process::exit(2);
        }
    };
    std::process::exit(match run(&o) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            eprintln!("neko-qa: {e}");
            2
        }
    });
}

/// One expectation's outcome.
pub struct Outcome {
    pub step: usize,
    pub expect: String,
    pub ok: Option<bool>,
    pub reason: String,
    pub secs: f64,
    pub picture: Option<String>,
}

/// What every run shares: the folders, the log, the PIDs it started.
pub struct Run {
    pub o: Opts,
    pub s: Scenario,
    pub places: Places,
    pub log: std::fs::File,
    pub began: Instant,
    pub outcomes: Vec<Outcome>,
    pub daemon: Option<Child>,
    /// Problems that fail the run (a recording that broke).
    pub notes: Vec<String>,
    /// Facts worth reading that fail nothing (launch time, steps a window leaves out).
    pub notes_info: Vec<String>,
    /// Records made during the run (a checkout's state before), by name.
    pub notes_marks: BTreeMap<String, String>,
}

impl Run {
    pub fn say(&mut self, line: &str) {
        let t = self.began.elapsed().as_secs_f64();
        let _ = writeln!(self.log, "[{t:7.2}] {line}");
        println!("  {line}");
    }

    /// Records a PID this run started, for run.sh's check that nothing is left.
    pub fn started(&mut self, what: &str, pid: u32) {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.o.out.join(".pids")) {
            let _ = writeln!(f, "{pid} {what}");
        }
    }

    /// The daemon's environment: fake runs get a HOME of their own, a short PATH and the fake CLI; real runs the person's own
    /// environment (their login), the cheapest model, and nothing of the Claude Code session this rig may run inside.
    fn daemon_command(&self, extra: &BTreeMap<String, String>) -> Command {
        let mut c = Command::new(&self.o.daemon);
        c.arg("--data-dir").arg(&self.places.data).arg("--exit-with-parent").arg(std::process::id().to_string());
        if self.o.real {
            for (k, _) in std::env::vars_os() {
                let k = k.to_string_lossy().into_owned();
                if k.starts_with("CLAUDE") || k.starts_with("NEKO_") || k == "ANTHROPIC_API_KEY" {
                    c.env_remove(&k);
                }
            }
            c.env("NEKO_CLAUDE_MODEL", std::env::var("NEKO_QA_MODEL").unwrap_or_else(|_| "haiku".into()));
            // `all.sh --real` keeps each run's stream-json for the replay fixtures: the real CLI behind scripts/qa/claude-record.sh,
            // its copies in the run's own folder.
            if let (Some(recorder), Some(real)) = (std::env::var_os("NEKO_QA_RECORDER"), std::env::var_os("NEKO_QA_REAL_CLAUDE")) {
                c.env("NEKO_CLAUDE_BIN", recorder).env("NEKO_QA_REAL_CLAUDE", real).env("NEKO_QA_STREAMS", self.o.out.join("streams"));
            }
        } else {
            c.env_clear();
            c.env("HOME", &self.places.home).env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin").env("LANG", "en_US.UTF-8").env("TMPDIR", self.places.work.join("tmp"));
            if let Some(f) = &self.o.fake {
                // A fake run is about the app, not about this Mac's heat: a scenario that wants a warm one says so in `daemon_env`.
                c.env("NEKO_CLAUDE_BIN", f).env("NEKO_HEAT", "ok");
            }
        }
        for (k, v) in &self.s.daemon_env {
            // `$fake_codex` is the fake Codex CLI beside the fake Claude one: only a scenario that asks for Codex has it.
            match (v.as_str(), &self.o.fake) {
                ("$fake_codex", Some(f)) => c.env(k, f.with_file_name("neko-fake-codex")),
                ("$fake_gemini", Some(f)) => c.env(k, f.with_file_name("neko-fake-gemini")),
                _ => c.env(k, v),
            };
        }
        for (k, v) in extra {
            c.env(k, v);
        }
        c
    }

    pub fn start_daemon(&mut self, extra: &BTreeMap<String, String>) -> Result<(), String> {
        use std::os::unix::process::CommandExt;
        let log = std::fs::OpenOptions::new().create(true).append(true).open(self.places.work.join("daemon.log")).map_err(|e| e.to_string())?;
        let child = self.daemon_command(extra).stdin(Stdio::null()).stdout(log.try_clone().map_err(|e| e.to_string())?).stderr(log).process_group(0).spawn().map_err(|e| format!("the daemon could not start: {e}"))?;
        let pid = child.id();
        self.started("neko-daemon", pid);
        self.daemon = Some(child);
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            if let Ok((info, _)) = neko_protocol::client::find(&self.places.data)
                && info.pid == pid
            {
                break;
            }
            if let Some(Ok(Some(st))) = self.daemon.as_mut().map(Child::try_wait) {
                return Err(format!("the daemon ended at start: {st}"));
            }
            if Instant::now() > end {
                return Err("the daemon did not write daemon.json within 15 s".into());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        self.say(&format!("daemon started (pid {pid})"));
        Ok(())
    }

    /// Stops the daemon this run started: SIGTERM (or SIGKILL), then SIGKILL after five seconds. Its runs' processes are
    /// recorded first, so run.sh can check they went with it.
    pub fn stop_daemon(&mut self, kill: bool) -> Result<(), String> {
        let Some(mut child) = self.daemon.take() else { return Ok(()) };
        let pid = child.id() as i32;
        let below = descendants(pid);
        for (p, what) in &below {
            self.started(what, *p);
        }
        // SAFETY: the daemon this run started, by its PID.
        unsafe { libc::kill(pid, if kill { libc::SIGKILL } else { libc::SIGTERM }) };
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(Some(_)) = child.try_wait() {
                break;
            }
            if Instant::now() > end {
                // SAFETY: as above.
                unsafe { libc::kill(pid, libc::SIGKILL) };
                let _ = child.wait();
                self.say("the daemon did not stop within 5 s and was killed");
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.say(&format!("daemon stopped ({})", if kill { "SIGKILL" } else { "SIGTERM" }));
        // Its runs' processes (guardian, CLI, what they started) must follow it: the run guard allows itself about two seconds.
        let end = Instant::now() + Duration::from_secs(4);
        // SAFETY: signal 0 only asks whether a process this run recorded still exists.
        let alive = |p: u32| unsafe { libc::kill(p as i32, 0) == 0 };
        while Instant::now() < end && below.iter().any(|(p, _)| alive(*p)) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let left: Vec<String> = below.iter().filter(|(p, _)| alive(*p)).map(|(p, w)| format!("{w} ({p})")).collect();
        if !left.is_empty() {
            let line = format!("Still running 4 s after the daemon stopped: {}", left.join(", "));
            self.say(&line);
            self.notes.push(line);
        }
        Ok(())
    }

    pub fn outcome(&mut self, step: &Step, ok: Option<bool>, reason: String, secs: f64, picture: Option<String>) {
        let expect = step.expect().map(str::to_owned).unwrap_or_else(|| format!("Step {} ({}) runs", step.n, step.kind()));
        let mark = match ok {
            Some(true) => "pass",
            Some(false) => "FAIL",
            None => "skip",
        };
        self.say(&format!("{mark}  {:02} {expect}{}", step.n, if reason.is_empty() { String::new() } else { format!(" — {reason}") }));
        self.outcomes.push(Outcome { step: step.n, expect, ok, reason, secs, picture });
    }

    /// The usage the daemon's runs reported (tokens, cost), asked of the daemon itself.
    pub fn usage(&self) -> Option<Value> {
        let (info, token) = neko_protocol::client::find(&self.places.data).ok()?;
        let mut c = neko_protocol::client::Client::connect(info.port, &token, "neko-qa").ok()?;
        let r = c.request(neko_protocol::Request::DayUsage { from_ms: 0 }).ok()?;
        c.close();
        match r {
            neko_protocol::Reply::DayUsage { usage } => serde_json::to_value(usage).ok(),
            _ => None,
        }
    }
}

/// Every process below `root`: (pid, what).
pub fn descendants(root: i32) -> Vec<(u32, String)> {
    let Ok(out) = Command::new("ps").args(["-axo", "pid=,ppid=,comm="]).output() else { return Vec::new() };
    let rows: Vec<(i32, i32, String)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((w.next()?.parse().ok()?, w.next()?.parse().ok()?, w.collect::<Vec<_>>().join(" ")))
        })
        .collect();
    let mut found = Vec::new();
    let mut frontier = vec![root];
    while let Some(p) = frontier.pop() {
        for (pid, ppid, comm) in &rows {
            if *ppid == p && !found.iter().any(|(f, _)| *f == *pid as u32) {
                found.push((*pid as u32, Path::new(comm).file_name().map_or(comm.clone(), |n| n.to_string_lossy().into_owned())));
                frontier.push(*pid);
            }
        }
    }
    found
}

fn run(o: &Opts) -> Result<bool, String> {
    let places = Places { work: o.work.clone(), files: o.work.join("files"), home: o.work.join("home"), data: o.work.join("data"), fake_mcp: o.fake.as_ref().map(|f| f.with_file_name("neko-fake-mcp")).unwrap_or_default(), fake_gh: o.fake.as_ref().map(|f| f.with_file_name("neko-fake-gh")).unwrap_or_default(), daemon: o.daemon.clone() };
    // The app's prefs (frame, last workspace, folded sections) live in the run's folder, never the person's.
    // SAFETY: set before any other thread starts.
    unsafe { std::env::set_var("RUNE_DIRS_ROOT", o.work.join("rune")) };
    for d in [&places.files, &places.home.join(".claude"), &places.data, &o.work.join("tmp"), &o.out.join("steps"), &o.out.join("tree")] {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let s = scenario::load(&o.scenario, &places)?;
    // Gemini has no status command: it is signed in when its login file exists, so a scenario that runs the fake Gemini gets one in its own home.
    if s.daemon_env.values().any(|v| v == "$fake_gemini") {
        let dir = places.home.join(".gemini");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        std::fs::write(dir.join("oauth_creds.json"), b"{}").map_err(|e| e.to_string())?;
    }
    let cli = if o.real { "real" } else { "fake" };
    if !s.cli.iter().any(|c| c == cli) {
        return Err(format!("{} does not run with --cli {cli} (it runs with {})", s.name, s.cli.join(", ")));
    }
    if !o.window && !s.headless {
        return Err(format!("{} runs only in a window (--window)", s.name));
    }
    if o.window && !s.window {
        return Err(format!("{} has no --window form", s.name));
    }
    scenario::make_files(&s, &places)?;
    if let Some(settings) = &s.claude_settings {
        std::fs::write(places.home.join(".claude/settings.json"), serde_json::to_vec_pretty(settings).unwrap_or_default()).map_err(|e| e.to_string())?;
    }
    let log = std::fs::File::create(o.out.join("driver.log")).map_err(|e| e.to_string())?;
    let opts = Opts { scenario: o.scenario.clone(), out: o.out.clone(), work: o.work.clone(), daemon: o.daemon.clone(), fake: o.fake.clone(), app: o.app.clone(), real: o.real, window: o.window, commit: o.commit.clone() };
    let mut r = Run { o: opts, s, places, log, began: Instant::now(), outcomes: Vec::new(), daemon: None, notes: Vec::new(), notes_info: Vec::new(), notes_marks: BTreeMap::new() };
    println!("{} ({}, {})", r.s.name, cli, if o.window { "window" } else { "headless" });
    let started_utc = utc_now();
    if r.s.starter_cats {
        let done = Command::new(&r.o.daemon).arg("--data-dir").arg(&r.places.data).arg("--seed-starter-cats").stdin(Stdio::null()).output().map_err(|e| format!("the daemon could not seed the starter cats: {e}"))?;
        if !done.status.success() {
            return Err(format!("the daemon could not seed the starter cats: {}", String::from_utf8_lossy(&done.stderr)));
        }
    }
    if let Some(preset) = r.s.mock.clone() {
        // Fake data, real code: the generator writes a real store before the real daemon opens it (docs/knowledge/mocking.md).
        let generator = r.o.daemon.with_file_name("neko-mock-store");
        let done = Command::new(&generator).arg("--preset").arg(&preset).arg("--out").arg(&r.places.data).stdin(Stdio::null()).output().map_err(|e| format!("neko-mock-store could not start ({}; build it with cargo build -p neko-core --bins): {e}", generator.display()))?;
        if !done.status.success() {
            return Err(format!("neko-mock-store failed: {}", String::from_utf8_lossy(&done.stderr)));
        }
    }
    r.start_daemon(&BTreeMap::new())?;
    let video = if o.window { window::run(&mut r) } else { headless(&mut r) };
    let usage = if o.real { r.usage() } else { None };
    r.stop_daemon(false)?;
    if let Err(e) = &video {
        r.notes.push(format!("Recording: {e}"));
    }
    write_results(&r, &started_utc, usage)
}

// ---------------------------------------------------------------------------------------------------------------------------
// Headless

/// The window's size and the person's home, for the app's first state.
static FIRST: OnceLock<((f32, f32), Option<String>)> = OnceLock::new();

/// The app's first state in a QA run: the real clock, the person's home for `~/` paths, waiting for the daemon.
fn qa_state() -> App {
    let (size, home) = FIRST.get().cloned().unwrap_or(((1200.0, 800.0), None));
    let (now_ms, utc_offset_s) = neko_app::state::system_clock();
    // As the real window does: the last workspace and the folded sections from the prefs, and choices written back. The prefs are
    // the run's own (`RUNE_DIRS_ROOT` points into its folder), so a quit and relaunch keeps them and nothing else is touched.
    let prefs = rune::prefs::Prefs::open(neko_app::PREFS_ID);
    let workspace = prefs.get::<String>(neko_app::WORKSPACE_KEY).filter(|w| !w.is_empty()).unwrap_or_else(|| neko_protocol::GENERAL.to_owned());
    let folded = prefs.get::<Vec<String>>(neko_app::FOLDED_KEY).unwrap_or_default().into_iter().collect();
    App { daemon: Daemon::Starting, now_ms, utc_offset_s, clock: neko_app::state::system_clock, home, width: Some(size.0), persist: true, read_unfronted: true, workspace, folded, grouping: neko_app::threads::Grouping::from_key(&prefs.get::<String>(neko_app::GROUPING_KEY).unwrap_or_default()), ..App::default() }
}

/// A poster that posts nothing: it writes what would have been posted, as `NEKO_NOTIFY_LOG` has it (`notify::System` logs the same).
struct LogPoster(PathBuf);

impl LogPoster {
    fn write(&self, event: Value) {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.0) {
            let _ = writeln!(f, "{event}");
        }
    }
}

impl neko_app::notify::Poster for LogPoster {
    fn post(&self, n: &neko_app::notify::Note) {
        let buttons: Vec<String> = n
            .buttons
            .iter()
            .map(|b| match b {
                neko_app::notify::Button::Action { label, .. } => (*label).to_owned(),
                neko_app::notify::Button::Reply { label, .. } => format!("reply: {label}"),
            })
            .collect();
        self.write(json!({"post": n.id, "title": n.title, "body": n.body, "buttons": buttons, "posted": true}));
    }
    fn withdraw(&self, ids: &[String]) {
        self.write(json!({"withdraw": ids}));
    }
}

/// `{{utc+N}}` in a step's words: the UTC time of day N minutes from now, as HH:MM (for a time the daemon, started with `TZ=UTC`, reads).
fn with_times(text: &str) -> String {
    let mut out = text.to_owned();
    while let Some(at) = out.find("{{utc+") {
        let Some(end) = out[at..].find("}}") else { break };
        let minutes: i64 = out[at + 6..at + end].parse().unwrap_or(0);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let m = (now / 60 + minutes).rem_euclid(24 * 60);
        out.replace_range(at..at + end + 2, &format!("{:02}:{:02}", m / 60, m % 60));
    }
    out
}

fn new_app(r: &Run) -> Runtime<App> {
    let _ = FIRST.set((r.s.size, std::env::var("HOME").ok()));
    let mut rt = neko_app::app().init(qa_state).headless_runtime(r.s.size, Env::new(false, 2.0));
    let conn = neko_app::link::Conn::start(r.places.data.clone(), None, || {});
    // Nothing reaches the system: what the app would post goes to the run's own log, in the form the window runs' log has, so the
    // same checks (`notified`, `withdrawn`, `posts`) read it.
    let log = r.places.work.join("notify.jsonl");
    rt.update(move |s, _| {
        s.notifier = neko_app::notify::Notifier::new(Box::new(LogPoster(log)));
        s.link_started(conn);
    });
    rt
}

struct Headless<'a> {
    r: &'a mut Run,
    rt: Option<Runtime<App>>,
    rec: Recorder,
    last: Instant,
    marks: BTreeMap<String, String>,
    /// What was still moving when the last settle gave up.
    still: String,
}

impl Headless<'_> {
    /// One frame on the wall clock, and the video's share of it.
    fn pump(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f64().min(0.1);
        self.last = now;
        if let Some(rt) = &mut self.rt {
            rt.frame(dt);
            self.rec.tick(rt);
        }
    }

    fn rt(&mut self) -> Result<&mut Runtime<App>, String> {
        self.rt.as_mut().ok_or_else(|| "the app is not running".to_owned())
    }

    fn sleep(&mut self, secs: f64) {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            self.pump();
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    /// Pumps frames until nothing is animating: no element moving, revealing, scrolling or growing, and the picture the same for
    /// two frames in a row. A looping animation on purpose (a spinner, the working pulse: Rune's `loop_phase`) never ends, so it
    /// is not waited for: its own area is left out of the comparison. Gives up after `SETTLE_CAP` seconds; returns whether it
    /// settled (when it did not, the report names what was still moving). No fixed sleep stands in for this.
    fn settle(&mut self) -> bool {
        use std::hash::{Hash, Hasher};
        let end = Instant::now() + Duration::from_secs_f64(SETTLE_CAP);
        let mut last: Option<u64> = None;
        let mut same = 0;
        self.still = String::new();
        loop {
            self.pump();
            let Some(rt) = self.rt.as_mut() else { return true };
            let all = rt.elements();
            let busy = all.iter().find(|e| e.loop_phase.is_none() && (e.moving || e.revealing || e.scrolling || e.in_growing_row));
            self.still = busy.map(describe).unwrap_or_default();
            let busy = busy.is_some();
            // The looping areas, in pixels, with a margin.
            let scale = self.rec.width as f32 / self.r.s.size.0.max(1.0);
            let holes: Vec<[usize; 4]> = all
                .iter()
                .filter(|e| e.loop_phase.is_some())
                .map(|e| {
                    let (x0, y0) = (((e.rect[0] - 2.0) * scale).max(0.0) as usize, ((e.rect[1] - 2.0) * scale).max(0.0) as usize);
                    [x0, y0, ((e.rect[0] + e.rect[2] + 2.0) * scale).max(0.0) as usize, ((e.rect[1] + e.rect[3] + 2.0) * scale).max(0.0) as usize]
                })
                .collect();
            let mut px = self.rec.pixels(rt);
            let w = self.rec.width as usize;
            for [x0, y0, x1, y1] in holes {
                for y in y0..y1.min(self.rec.height as usize) {
                    let (a, b) = ((y * w + x0.min(w)) * 4, (y * w + x1.min(w)) * 4);
                    if a < b && b <= px.len() {
                        px[a..b].fill(0);
                    }
                }
            }
            let mut h = std::collections::hash_map::DefaultHasher::new();
            px.hash(&mut h);
            let h = h.finish();
            same = if !busy && last == Some(h) { same + 1 } else { 0 };
            last = Some(h);
            if same >= 2 {
                self.still = String::new();
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn snap(&mut self, stem: &str) -> Result<String, String> {
        if !self.settle() {
            // Never hidden: the picture is taken anyway and the report says it.
            let what = if self.still.is_empty() { "the picture kept changing".to_owned() } else { format!("still moving: {}", self.still) };
            let line = format!("Picture {stem} was taken while still moving (nothing settled within {SETTLE_CAP} s; {what}).");
            self.r.say(&line);
            self.r.notes_info.push(line);
        }
        let rel = format!("steps/{stem}.png");
        let path = self.r.o.out.join(&rel);
        let rt = self.rt.as_mut().ok_or("the app is not running")?;
        self.rec.png(rt, &path)?;
        self.tree(stem)?;
        Ok(rel)
    }

    fn tree(&mut self, stem: &str) -> Result<(), String> {
        let rt = self.rt.as_ref().ok_or("the app is not running")?;
        let tree = rt.accessibility_json();
        std::fs::write(self.r.o.out.join(format!("tree/{stem}.json")), serde_json::to_vec_pretty(&tree).unwrap_or_default()).map_err(|e| e.to_string())
    }

    fn click(&mut self, sel: &Value) -> Result<(), String> {
        self.press(sel, false)
    }

    /// A right-click (a thread row's menu, a project card's menu), as a person's secondary button would.
    fn right_click(&mut self, sel: &Value) -> Result<(), String> {
        self.press(sel, true)
    }

    fn press(&mut self, sel: &Value, secondary: bool) -> Result<(), String> {
        // As a person would: wait (up to a second) for the target to stop moving before pressing it.
        let end = Instant::now() + Duration::from_secs(1);
        while Instant::now() < end && {
            let all = self.rt()?.elements();
            all.iter().any(|e| matches(&all, e, sel) && (e.moving || e.opacity < 0.99))
        } {
            self.pump();
            std::thread::sleep(Duration::from_millis(15));
        }
        self.reveal(sel)?;
        let rt = self.rt()?;
        let all = rt.elements();
        let e = pick(&all, sel)?;
        let r = if e.visible[2] > 0.0 && e.visible[3] > 0.0 { e.visible } else { e.rect };
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_move(x, y);
        if secondary {
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
        } else {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        }
        self.pump();
        self.pump();
        Ok(())
    }

    /// As a person would: an element that is not on screen (clipped by a scroll area, below the fold) is scrolled into view, the
    /// area settles, and only then is it pressed. If it is still not visible, the step fails instead of clicking nothing.
    fn reveal(&mut self, sel: &Value) -> Result<(), String> {
        let hit = |all: &[ElementInfo], sel: &Value| -> Result<bool, String> {
            let e = pick(all, sel)?;
            // An element with no size has nothing to show; the click's own fallback (its rect) stays for those.
            if e.rect[2] <= 0.0 || e.rect[3] <= 0.0 {
                return Ok(true);
            }
            Ok(e.visible[2] > 1.0 && e.visible[3] > 1.0)
        };
        let all = self.rt()?.elements();
        if hit(&all, sel)? {
            return Ok(());
        }
        let key = pick(&all, sel)?.key.clone();
        if let Some(key) = key {
            self.rt()?.update(move |_, tx| tx.scroll_into_view(key.clone()));
            self.settle();
        }
        let all = self.rt()?.elements();
        if hit(&all, sel)? {
            self.r.say(&format!("scrolled {} into view", describe(pick(&all, sel)?)));
            return Ok(());
        }
        Err(format!("not visible on screen: {} is clipped away and scrolling did not bring it into view", describe(pick(&all, sel)?)))
    }

    fn key(&mut self, ev: KeyEvent) -> Result<(), String> {
        self.rt()?.key(ev);
        self.pump();
        self.pump();
        Ok(())
    }

    /// Whether `c` holds now; Err says what was seen instead.
    fn check(&self, c: &Value) -> Result<(), String> {
        let rt = self.rt.as_ref();
        // `banned_words`: nothing on screen says Neko's old words or a thread's raw id (`neko_protocol::words::banned`): what the
        // agent wrote and Neko drew alike.
        if c.get("banned_words").is_some() {
            let rt = rt.ok_or("the app is not running")?;
            let hits: Vec<String> = rt
                .elements()
                .iter()
                .filter(|e| !e.exiting)
                .flat_map(|e| [e.text.clone(), e.label.clone()])
                .flatten()
                // What the rig itself typed (a fake CLI script, `[fake:…]`, naming Neko's tools) is the test's words, not Neko's.
                .filter(|t| !t.contains("[fake:"))
                .filter_map(|t| neko_protocol::words::banned(&t).map(|w| format!("{w}: {}", cut(&t, 80))))
                .collect();
            return if hits.is_empty() { Ok(()) } else { Err(format!("{} text(s) with a banned word: {}", hits.len(), hits.join(" | "))) };
        }
        // Every sub-check is tried, and each that fails is named (never just the first).
        if let Some(list) = c["all"].as_array() {
            return text::every(list.iter().map(|x| self.check(x)).collect());
        }
        if let Some(list) = c["any"].as_array() {
            let mut why = Vec::new();
            for x in list {
                match self.check(x) {
                    Ok(()) => return Ok(()),
                    Err(e) => why.push(e),
                }
            }
            return Err(why.join("; and "));
        }
        if c.get("notified").is_some() || c.get("withdrawn").is_some() || c.get("posts").is_some() {
            return window::check_notify_log(self.r, c);
        }
        if let Some(sel) = c.get("see") {
            let rt = rt.ok_or("the app is not running")?;
            return pick(&rt.elements(), sel).map(|_| ());
        }
        if let Some(sel) = c.get("gone") {
            let rt = rt.ok_or("the app is not running")?;
            let all = rt.elements();
            let n = matching(&all, sel).len();
            return if n == 0 { Ok(()) } else { Err(format!("{n} element(s) match {sel} (expected none)")) };
        }
        // `order`: the elements the selectors name are on screen from top to bottom in this order (each strictly below the last).
        if let Some(list) = c.get("order").and_then(Value::as_array) {
            let rt = rt.ok_or("the app is not running")?;
            let all = rt.elements();
            let mut last: Option<(f32, String)> = None;
            for sel in list {
                let e = pick(&all, sel)?;
                if let Some((y, who)) = &last
                    && e.rect[1] <= *y
                {
                    return Err(format!("{} is not below {who}", describe(e)));
                }
                last = Some((e.rect[1], describe(e)));
            }
            return Ok(());
        }
        if let Some(sel) = c.get("count") {
            let rt = rt.ok_or("the app is not running")?;
            let all = rt.elements();
            let n = matching(&all, &sel["of"]).len() as u64;
            let (min, max) = (sel["min"].as_u64().or(sel["is"].as_u64()).unwrap_or(0), sel["max"].as_u64().or(sel["is"].as_u64()).unwrap_or(u64::MAX));
            return if n >= min && n <= max { Ok(()) } else { Err(format!("{n} element(s) match {}", sel["of"])) };
        }
        if let Some(sel) = c.get("focus") {
            let rt = rt.ok_or("the app is not running")?;
            let all = rt.elements();
            let Some(f) = all.iter().find(|e| e.focused && !e.exiting) else { return Err("nothing has keyboard focus".into()) };
            if !matches(&all, f, sel) {
                return Err(format!("focus is on {}, not {sel}", describe(f)));
            }
            if !f.focus_visible && c["ring"].as_bool() != Some(false) {
                return Err(format!("{} has focus but no focus ring is drawn", describe(f)));
            }
            return Ok(());
        }
        if let Some(t) = c["title"].as_str() {
            let rt = rt.ok_or("the app is not running")?;
            let got = rt.state.window_title();
            return if got == t { Ok(()) } else { Err(format!("the window's title is {got:?}")) };
        }
        if let Some(want) = c["daemon"].as_str() {
            let rt = rt.ok_or("the app is not running")?;
            let got = match &rt.state.daemon {
                Daemon::Connected => "connected",
                Daemon::Starting => "starting",
                Daemon::Lost(_) => "lost",
                Daemon::Absent => "absent",
            };
            return if got == want { Ok(()) } else { Err(format!("the app's link is {got}")) };
        }
        if let Some(f) = c.get("file") {
            let path = f["path"].as_str().unwrap_or("");
            let body = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", short(path)))?;
            return text::words(&body, f, &short(path));
        }
        if let Some(p) = c["no_file"].as_str() {
            return if Path::new(p).exists() { Err(format!("{} exists", short(p))) } else { Ok(()) };
        }
        if let Some(sh) = c.get("sh") {
            let cmd = sh["run"].as_str().unwrap_or("");
            let out = Command::new("/bin/sh")
                .arg("-c")
                .arg(cmd)
                .current_dir(&self.r.places.work)
                .env("HOME", &self.r.places.home)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .output()
                .map_err(|e| e.to_string())?;
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            return text::words(&text, sh, &format!("`{}`", short(cmd)));
        }
        if let Some(name) = c["git_same"].as_str() {
            let (repo, before) = self.marks.get(name).cloned().map(|v| v.split_once('\n').map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap_or_default()).ok_or(format!("no git record named {name}"))?;
            let now = git_state(&repo, &self.r.places.home)?;
            return if now == before { Ok(()) } else { Err(format!("the checkout changed: before {:?}, now {:?}", cut(&before, 160), cut(&now, 160))) };
        }
        Err(format!("unknown check {c}"))
    }

    fn wait(&mut self, c: &Value, within: f64) -> Result<(), String> {
        let end = Instant::now() + Duration::from_secs_f64(within);
        loop {
            self.pump();
            match self.check(c) {
                Ok(()) => return Ok(()),
                Err(e) if Instant::now() > end => return Err(format!("after {within} s: {e}")),
                Err(_) => std::thread::sleep(Duration::from_millis(15)),
            }
        }
    }

    /// One step. Ok(None) for an action; Ok(Some(picture)) or Err for a check.
    fn step(&mut self, step: &Step) -> Result<Option<String>, String> {
        let v = &step.v;
        let within = v["within"].as_f64().unwrap_or(WAIT);
        // A send (Return in a composer, its Send button, a folder sent to at once): what it sends, and the line under the composer
        // before it, for the send's fate below. `"fate": false` says a step's Return is not a send to check (and why, in `why`).
        let sends = if v["fate"].as_bool() == Some(false) { None } else { self.sending(step) };
        let notice_before = self.rt.as_ref().and_then(|rt| rt.state.notice.clone());
        if sends.is_some() && std::env::var_os("NEKO_QA_DROP_SEND").is_some_and(|x| x == "1") {
            // The rig's own test of this check: the send is dropped (the key never reaches the app), so its fate must fail.
            self.r.say("NEKO_QA_DROP_SEND=1: this send is dropped on purpose");
            let words = sends.unwrap_or_default();
            return self.fate(&words, SEND_FATE, notice_before).map(|()| None);
        }
        match step.kind() {
            "snap" => {
                self.pump();
                return self.snap(&step.stem()).map(Some);
            }
            "click" => self.click(&v["on"])?,
            "right-click" => self.right_click(&v["on"])?,
            "type" => self.key(KeyEvent { key: Key::Text(with_times(v["text"].as_str().unwrap_or(""))), mods: Mods::default() })?,
            "key" => {
                let n = v["times"].as_u64().unwrap_or(1);
                for _ in 0..n {
                    self.key(parse_key(v["key"].as_str().unwrap_or(""))?)?;
                }
            }
            "sleep" => self.sleep(v["secs"].as_f64().unwrap_or(1.0)),
            "scroll" => {
                // The wheel over an element, `times` times by `by` points each (negative is up, as a person's wheel reads), a pause between
                // for the area to settle. The slowest frame of the scroll goes in the log: a long thread draws what is near.
                let on = v["on"].clone();
                let (by, times) = (v["by"].as_f64().unwrap_or(-600.0) as f32, v["times"].as_u64().unwrap_or(1));
                let mut slowest = Duration::ZERO;
                for _ in 0..times {
                    let all = self.rt()?.elements();
                    let e = pick(&all, &on)?;
                    let r = if e.visible[2] > 0.0 && e.visible[3] > 0.0 { e.visible } else { e.rect };
                    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
                    // Rune's wheel reads a positive delta as scrolling down.
                    self.rt()?.wheel(x, y, -by);
                    let end = Instant::now() + Duration::from_secs_f64(v["pause"].as_f64().unwrap_or(0.25));
                    while Instant::now() < end {
                        let from = Instant::now();
                        self.pump();
                        slowest = slowest.max(from.elapsed());
                        std::thread::sleep(Duration::from_millis(8));
                    }
                }
                self.r.say(&format!("scrolled {times} times by {by}: the slowest frame took {slowest:?}"));
            }
            "menu" => {
                // A menu item of the app's menu bar, as choosing it would run it (the headless window has no native menu).
                let id = v["item"].as_str().unwrap_or("").to_owned();
                self.rt()?.update(move |s, tx| neko_app::menu::action(&id)(s, tx));
                self.pump();
            }
            "wait" => {
                self.wait(&v["until"], within)?;
            }
            "assert" => {
                self.pump();
                self.check(&v["that"])?;
            }
            "add-plugin-folder" => {
                // A plugin folder added as the app's folder panel would (the app's own request goes through `add_plugin_folder`):
                // straight to the daemon, which the app hears from by itself. The panel's own code is covered by the app's tests.
                use neko_protocol::{Reply, Request};
                let (info, token) = neko_protocol::client::find(&self.r.places.data).map_err(|e| e.to_string())?;
                let mut c = neko_protocol::client::Client::connect(info.port, &token, "neko-qa").map_err(|e| e.to_string())?;
                let reply = c.request(Request::AddPluginFolder { folder: v["path"].as_str().unwrap_or("").to_owned() }).map_err(|e| e.to_string())?;
                c.close();
                if !matches!(reply, Reply::Plugin { .. }) {
                    return Err(format!("add_plugin_folder: {reply:?}"));
                }
                self.r.say("a plugin folder was added");
            }
            "choose-folder" | "add-workspace" => {
                // The Mac's folder panel cannot open headless: Rune's headless runtime holds the app's own request for it, and
                // this answers it with the path, so the app's own code adds the folder as a workspace.
                let path = v["path"].as_str().unwrap_or("").to_owned();
                if step.kind() == "choose-folder" {
                    // Home's composer: the workspace picker's "Add folder…" (the new workspace is then chosen).
                    self.click(&json!({"key": "workspace-picker"}))?;
                    self.click(&json!({"name": "Add folder…", "role": "menuitem"}))?;
                } else if self.rt()?.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("add-project")) {
                    // The sidebar's Add project… (Home shows it only while the person has no project).
                    self.click(&json!({"key": "add-project"}))?;
                } else {
                    // With a project already there, Add project… is in Settings ▸ Projects (and the import sheet): the same request
                    // for the folder panel, made here without opening Settings, so the screen stays where the scenario left it.
                    self.rt()?.update(|s, tx| neko_app::pick_folder(s, neko_app::state::Pick::Add { select: false }, tx));
                    self.r.say("Add project… as Settings ▸ Projects asks for it (the sidebar shows it only before the first project)");
                }
                self.pump();
                self.rt()?.resolve_file_dialog(Some(PathBuf::from(&path))).map_err(|e| format!("the folder panel: {e:?}"))?;
                if v["send"].as_bool() == Some(true) {
                    // One frame runs the panel's answer (the app asks the daemon to add the folder), and nothing hears the daemon's
                    // reply before the send below.
                    self.rt()?.frame(0.0);
                    // The folder race: Return at once, before a frame has heard the daemon make the folder a project. The words are
                    // already in the composer; the app's own submit holds them until the project is there.
                    self.rt()?.update(|s, _| s.submit());
                }
                self.pump();
                self.pump();
            }
            "attach-file" => {
                // The `+` and the Mac's file panel, which cannot open headless: the panel is answered with a file the rig makes in its work
                // folder (a placeholder picture of `w` by `h` points, or `text` as a plain file), so the app's own code attaches it.
                let name = v["name"].as_str().unwrap_or("screenshot.png").to_owned();
                let path = self.r.places.work.join(&name);
                match (v["text"].as_str(), v["word"].as_str()) {
                    (_, Some(word)) => std::fs::write(&path, neko_app::scenes::attach::word_png(word, 240)).map_err(|e| e.to_string())?,
                    (Some(text), _) => std::fs::write(&path, text).map_err(|e| e.to_string())?,
                    (None, None) => std::fs::write(&path, neko_app::scenes::attach::placeholder_png(v["w"].as_u64().unwrap_or(640) as u32, v["h"].as_u64().unwrap_or(400) as u32)).map_err(|e| e.to_string())?,
                }
                self.click(&json!({"key": "reply-attach"}))?;
                self.pump();
                self.rt()?.resolve_file_dialog_files(Some(vec![path])).map_err(|e| format!("the file panel: {e:?}"))?;
                self.pump();
                self.pump();
            }
            "daemon" => {
                // A request straight to the daemon, as a screen would send it (a round made for a cat, for a scenario that needs a
                // task that has one: a thread the person starts has none). The app hears the change by itself.
                use neko_protocol::{Reply, Request};
                // `$name` in the request is what an earlier step kept (`save_as`): the id of the round or task the daemon answered with.
                let mut text = v["request"].to_string();
                for (k, id) in &self.marks {
                    text = text.replace(&format!("${k}"), id);
                }
                let request: Request = serde_json::from_str(&text).map_err(|e| format!("the request: {e}"))?;
                let (info, token) = neko_protocol::client::find(&self.r.places.data).map_err(|e| e.to_string())?;
                let mut c = neko_protocol::client::Client::connect(info.port, &token, "neko-qa").map_err(|e| e.to_string())?;
                let reply = c.request(request).map_err(|e| e.to_string())?;
                c.close();
                if let Some(name) = v["save_as"].as_str() {
                    let got = serde_json::to_value(&reply).map_err(|e| e.to_string())?;
                    let id = got["round"]["id"].as_str().or_else(|| got["task"]["id"].as_str()).ok_or(format!("no id in the reply {reply:?}"))?;
                    self.marks.insert(name.to_owned(), id.to_owned());
                }
                match (&reply, v["expect_error"].as_bool() == Some(true)) {
                    (Reply::Error { message, .. }, true) => self.r.say(&format!("refused: {message}")),
                    (Reply::Error { .. }, false) | (_, true) => return Err(format!("the daemon answered {reply:?}")),
                    _ => self.r.say("the daemon took the request"),
                }
            }
            "git-record" => {
                let repo = v["repo"].as_str().unwrap_or("").to_owned();
                let st = git_state(&repo, &self.r.places.home)?;
                self.marks.insert(v["as"].as_str().unwrap_or("before").to_owned(), format!("{repo}\n{st}"));
            }
            "remove" => {
                let p = PathBuf::from(v["path"].as_str().unwrap_or(""));
                if !p.starts_with(&self.r.places.work) {
                    return Err(format!("refusing to remove {} (outside the run's folder)", p.display()));
                }
                std::fs::remove_dir_all(&p).or_else(|_| std::fs::remove_file(&p)).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            "quit-app" => {
                self.rt = None;
                self.r.say("app quit (its link closed)");
            }
            "start-app" => {
                let rt = new_app(self.r);
                self.rt = Some(rt);
                self.r.say("app started");
            }
            "stop-daemon" => self.r.stop_daemon(v["signal"].as_str() == Some("kill"))?,
            "start-daemon" => {
                let env: BTreeMap<String, String> = v["env"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), x.as_str().unwrap_or("").to_owned())).collect()).unwrap_or_default();
                self.r.start_daemon(&env)?;
            }
            "tab-to" => {
                // Tab (or Shift+Tab) until `on` has focus, checking a focus ring is drawn at every stop on the way.
                let back = v["back"].as_bool().unwrap_or(false);
                let max = v["max"].as_u64().unwrap_or(20);
                let mut stops = Vec::new();
                for _ in 0..max {
                    self.key(KeyEvent { key: Key::Tab, mods: Mods { shift: back, ..Mods::default() } })?;
                    let all = self.rt()?.elements();
                    let Some(f) = all.iter().find(|e| e.focused && !e.exiting) else {
                        stops.push("(nothing)".to_owned());
                        continue;
                    };
                    stops.push(f.key.clone().or(f.label.clone()).unwrap_or_else(|| f.role.to_owned()));
                    if !f.focus_visible {
                        return Err(format!("no focus ring at {}; stops: {}", describe(f), stops.join(" → ")));
                    }
                    if matches(&all, f, &v["on"]) {
                        self.r.say(&format!("tab stops: {}", stops.join(" → ")));
                        return Ok(None);
                    }
                }
                return Err(format!("{} not reached in {max} presses; stops: {}", v["on"], stops.join(" → ")));
            }
            "allow-until" => {
                // Answers every request with Allow once until `until` holds (a real agent may ask more than once).
                let end = Instant::now() + Duration::from_secs_f64(within);
                let mut allowed = 0;
                loop {
                    self.pump();
                    if self.check(&v["until"]).is_ok() {
                        break;
                    }
                    // A request's Allow in a thread, or the same request's Allow in Needs you (a kitten's, when Needs you is open).
                    let found = ["perm-*-allow", "need-perm:*-allow"].into_iter().find(|g| self.rt().is_ok_and(|rt| rt.elements().iter().any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| glob(g, k)))));
                    if let Some(g) = found {
                        if allowed == 0 && v["snap_first"].as_bool() == Some(true) {
                            let _ = self.snap(&format!("{}-request", step.stem()));
                        }
                        self.click(&json!({"key": g}))?;
                        allowed += 1;
                        self.sleep(0.3);
                    }
                    if Instant::now() > end {
                        return Err(format!("after {within} s ({allowed} allowed): {}", self.check(&v["until"]).err().unwrap_or_default()));
                    }
                    std::thread::sleep(Duration::from_millis(30));
                }
                self.r.say(&format!("allowed {allowed} request(s)"));
            }
            "run" => {
                // A person's own change on disk (an edit by hand), inside the run's folder only.
                let cmd = v["cmd"].as_str().unwrap_or("");
                let st = Command::new("/bin/sh").arg("-c").arg(cmd).current_dir(&self.r.places.work).env("HOME", &self.r.places.home).env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", "/dev/null").status().map_err(|e| e.to_string())?;
                if !st.success() {
                    return Err(format!("`{}` ended with {st}", short(cmd)));
                }
            }
            "stale-answer" => {
                // A second answer to a question already answered, sent as the app sends one (follow_up naming the run it answers),
                // straight to the daemon: it must be refused.
                use neko_protocol::{Reply, Request};
                let (info, token) = neko_protocol::client::find(&self.r.places.data).map_err(|e| e.to_string())?;
                let mut c = neko_protocol::client::Client::connect(info.port, &token, "neko-qa").map_err(|e| e.to_string())?;
                let want = v["task"].as_str().unwrap_or("");
                let tasks = match c.request(Request::ListTasks).map_err(|e| e.to_string())? {
                    Reply::Tasks { tasks } => tasks,
                    other => return Err(format!("list_tasks: {other:?}")),
                };
                let task = tasks.into_iter().find(|t| t.title.starts_with(want)).ok_or(format!("no thread titled {want:?}"))?;
                let runs = match c.request(Request::GetTranscript { task: task.id.clone() }).map_err(|e| e.to_string())? {
                    Reply::Transcript { transcript } => transcript.runs,
                    other => return Err(format!("get_transcript: {other:?}")),
                };
                let asked = runs.iter().rev().nth(1).ok_or("the thread has no earlier run")?.id.clone();
                let reply = c.request(Request::FollowUp { task: task.id, words: v["words"].as_str().unwrap_or("Again").to_owned(), answering: Some(asked), mode: None }).map_err(|e| e.to_string())?;
                c.close();
                match reply {
                    Reply::Error { message, .. } => self.r.say(&format!("refused: {message}")),
                    other => return Err(format!("a second answer was taken: {other:?}")),
                }
            }
            "clock" => {
                // The rounds scheduler's clock, `minutes` ahead of the real one (a debug daemon started with NEKO_DEBUG_CLOCK=1 only).
                use neko_protocol::{Reply, Request};
                let (info, token) = neko_protocol::client::find(&self.r.places.data).map_err(|e| e.to_string())?;
                let mut c = neko_protocol::client::Client::connect(info.port, &token, "neko-qa").map_err(|e| e.to_string())?;
                let offset_ms = v["minutes"].as_i64().map(|m| m * 60_000);
                let reply = c.request(Request::DebugClock { offset_ms }).map_err(|e| e.to_string())?;
                c.close();
                if reply != Reply::Ok {
                    return Err(format!("debug_clock: {reply:?}"));
                }
                self.r.say(&format!("the scheduler's clock is {} minutes ahead", v["minutes"].as_i64().unwrap_or(0)));
            }
            "dump" => {
                let rt = self.rt()?;
                let lines: Vec<String> = rt.elements().iter().filter(|e| !e.exiting && (e.key.is_some() || e.text.is_some() || e.label.is_some())).map(describe).collect();
                std::fs::write(self.r.o.out.join(format!("tree/{}-elements.txt", step.stem())), lines.join("\n")).map_err(|e| e.to_string())?;
            }
            other => return Err(format!("unknown step {other:?}")),
        }
        // Every message the person sends ends visibly: within five seconds a thread or a run has the words, they wait above the
        // composer (queued or steered), or the app says why not (a refusal, or a line under the composer).
        if let Some(words) = sends {
            let secs = v["fate_within"].as_f64().unwrap_or(SEND_FATE);
            self.fate(&words, secs, notice_before)?;
        }
        // A check after an action, if the step asks for one.
        if let Some(c) = v.get("then") {
            self.wait(c, within)?;
        }
        Ok(None)
    }
}

impl Headless<'_> {
    /// The words a step sends, if it is a send: Return (or ⌘/⌥Return, not ⇧Return) with a composer focused, a click on a composer's
    /// Send, or a folder chosen and sent to at once. None for anything else, and for an empty composer (which sends nothing).
    fn sending(&self, step: &Step) -> Option<String> {
        let v = &step.v;
        let rt = self.rt.as_ref()?;
        let box_of = |key: &str| match key {
            "composer-input" | "composer-submit" => Some(rt.state.draft.text.clone()),
            // Tokens are said in words before they are sent (`attach.rs`), and the daemon ends the words with their attachments.
            "reply-input" | "reply-submit" => rt.state.reply_box().map(neko_app::attach::expand),
            _ => None,
        };
        let words = match step.kind() {
            "key" => {
                let ev = parse_key(v["key"].as_str()?).ok()?;
                if !matches!(ev.key, Key::Enter) || ev.mods.shift {
                    return None;
                }
                let all = rt.elements();
                let focused = all.iter().find(|e| e.focused && !e.exiting)?;
                box_of(focused.key.as_deref()?)?
            }
            "click" => {
                let key = v["on"]["key"].as_str()?;
                let all = rt.elements();
                // While the agent works an empty composer's button is Stop, which sends nothing.
                let stop = all.iter().any(|e| !e.exiting && e.key.as_deref() == Some(key) && e.label.as_deref().is_some_and(|l| l.starts_with("Stop")));
                if stop || !key.ends_with("-submit") {
                    return None;
                }
                box_of(key)?
            }
            "choose-folder" if v["send"].as_bool() == Some(true) => rt.state.draft.text.clone(),
            _ => return None,
        };
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        (!words.is_empty()).then_some(words)
    }

    /// Where the daemon has the words: a thread they started, a run that read them (the person's part), or a row above the composer.
    fn words_in_daemon(&self, words: &str) -> Result<Option<String>, String> {
        use neko_protocol::{PartBody, Reply, Request};
        let one = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        let (info, token) = neko_protocol::client::find(&self.r.places.data).map_err(|e| format!("the daemon: {e}"))?;
        let mut c = neko_protocol::client::Client::connect(info.port, &token, "neko-qa").map_err(|e| format!("the daemon: {e}"))?;
        let tasks = match c.request(Request::ListTasks).map_err(|e| e.to_string())? {
            Reply::Tasks { tasks } => tasks,
            other => return Err(format!("list_tasks: {other:?}")),
        };
        let mut found = tasks.iter().find(|t| one(&t.words).contains(words)).map(|t| format!("it started the thread {:?}", t.title));
        for t in &tasks {
            if found.is_some() {
                break;
            }
            let Ok(Reply::Transcript { transcript }) = c.request(Request::GetTranscript { task: t.id.clone() }) else { continue };
            if let Some(q) = transcript.queued.iter().find(|q| one(&q.words).contains(words)) {
                found = Some(format!("it waits above {:?}'s composer ({:?})", t.title, q.kind));
            } else if transcript.parts.iter().any(|p| matches!(&p.body, PartBody::Person { text } if one(&neko_protocol::attach::split(text).0).contains(words))) {
                found = Some(format!("a run of {:?} has it", t.title));
            }
            if found.is_some() {
                break;
            }
        }
        c.close();
        Ok(found)
    }

    /// The send's fate, within `secs`: Ok once it is visible; Err "no run or queued row N s after send" if it is not.
    fn fate(&mut self, words: &str, secs: f64, notice_before: Option<String>) -> Result<(), String> {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        let mut last = String::new();
        loop {
            self.pump();
            if let Some(rt) = &self.rt {
                let said = if let Some(r) = &rt.state.refusal {
                    Some(format!("refused: {} — {}", r.title, r.words))
                } else if rt.state.notice.is_some() && rt.state.notice != notice_before {
                    Some(format!("the app says: {}", rt.state.notice.clone().unwrap_or_default()))
                } else if rt.state.new_thread.queued_background {
                    Some("the app holds it until the daemon is up".to_owned())
                } else {
                    None
                };
                if let Some(said) = said {
                    self.r.say(&format!("the send: {said}"));
                    return Ok(());
                }
            }
            match self.words_in_daemon(words) {
                Ok(Some(how)) => {
                    self.r.say(&format!("the send: {how}"));
                    return Ok(());
                }
                Ok(None) => last.clear(),
                Err(e) => last = format!("; {e}"),
            }
            if Instant::now() > end {
                return Err(format!("no run or queued row {secs} s after send (the words: {:?}){last}", cut(words, 80)));
            }
            self.sleep(0.2);
        }
    }
}

fn headless(r: &mut Run) -> Result<(), String> {
    let video = r.o.out.join("video.mp4");
    let ffmpeg_log = r.places.work.join("ffmpeg.log");
    let (rec, pid) = Recorder::new(r.s.size, 2.0, Some(&video), FPS, &ffmpeg_log)?;
    if let Some(p) = pid {
        r.started("ffmpeg", p);
    }
    let rt = new_app(r);
    let steps: Vec<Step> = std::mem::take(&mut r.s.steps);
    let mut h = Headless { r, rt: Some(rt), rec, last: Instant::now(), marks: BTreeMap::new(), still: String::new() };
    // The app connects to the daemon before the first step, as a person would see it after launch.
    let _ = h.wait(&json!({"daemon": "connected"}), 15.0);
    let mut failed = false;
    for step in &steps {
        if failed {
            if step.expect().is_some() {
                h.r.outcome(step, None, "not reached: an earlier step failed".into(), 0.0, None);
            }
            continue;
        }
        let t = Instant::now();
        match h.step(step) {
            Ok(pic) => {
                if step.expect().is_some() {
                    let _ = h.tree(&step.stem());
                    let pic = pic.or_else(|| step.v["snap"].as_bool().filter(|b| *b).and_then(|_| h.snap(&step.stem()).ok()));
                    h.r.outcome(step, Some(true), String::new(), t.elapsed().as_secs_f64(), pic);
                }
            }
            Err(e) => {
                let stem = format!("{}-FAILED", step.stem());
                let pic = h.snap(&stem).ok();
                let _ = h.step(&Step { n: step.n, v: json!({"do": "dump", "name": "FAILED"}) });
                h.r.outcome(step, Some(false), e, t.elapsed().as_secs_f64(), pic);
                // A soft check records its failure and the journey goes on.
                failed = step.v["soft"].as_bool() != Some(true);
            }
        }
    }
    if h.rt.is_some() {
        let _ = h.snap(&format!("{:02}-end", steps.len() + 1));
    }
    h.r.s.steps = steps;
    let mut rec = h.rec;
    // The app's link closes before the daemon stops.
    drop(h.rt.take());
    rec.finish()
}

// ---------------------------------------------------------------------------------------------------------------------------
// Selectors

/// Whether `pattern` (with `*` for any run of characters) matches `s` whole.
pub fn glob(pattern: &str, s: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == s;
    }
    let mut rest = s;
    for (i, p) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(p) else { return false };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(p);
        } else {
            let Some(at) = rest.find(p) else { return false };
            rest = &rest[at + p.len()..];
        }
    }
    true
}

fn matches(all: &[ElementInfo], e: &ElementInfo, sel: &Value) -> bool {
    if e.exiting {
        return false;
    }
    let has = |field: &Option<String>, want: &str| field.as_deref().is_some_and(|t| t.contains(want));
    // `"on_screen": true`: some of it is in view (not clipped away by the area it scrolls in), as well as built.
    if sel["on_screen"].as_bool() == Some(true) && !(e.visible[2] > 0.0 && e.visible[3] > 0.0) {
        return false;
    }
    if let Some(k) = sel["key"].as_str()
        && !e.key.as_deref().is_some_and(|key| glob(k, key))
    {
        return false;
    }
    if let Some(t) = sel["text"].as_str()
        && !has(&e.text, t)
    {
        return false;
    }
    if let Some(t) = sel["label"].as_str()
        && !has(&e.label, t)
    {
        return false;
    }
    if let Some(t) = sel["label_is"].as_str()
        && e.label.as_deref() != Some(t)
    {
        return false;
    }
    if let Some(t) = sel["name"].as_str()
        && !(has(&e.text, t) || has(&e.label, t) || has(&e.description, t))
    {
        return false;
    }
    // The same, ignoring case: said outright rather than by cutting the words short.
    let has_i = |field: &Option<String>, want: &str| field.as_deref().is_some_and(|t| t.to_lowercase().contains(&want.to_lowercase()));
    if let Some(t) = sel["text_i"].as_str()
        && !has_i(&e.text, t)
    {
        return false;
    }
    if let Some(t) = sel["name_i"].as_str()
        && !(has_i(&e.text, t) || has_i(&e.label, t) || has_i(&e.description, t))
    {
        return false;
    }
    // A pattern (`qa/pattern.rs`) found in its text, label or description.
    if let Some(p) = sel["matches"].as_str()
        && !pattern_found(p, [&e.text, &e.label, &e.description])
    {
        return false;
    }
    if let Some(t) = sel["role"].as_str()
        && e.role != t
    {
        return false;
    }
    if let Some(f) = sel["focused"].as_bool()
        && e.focused != f
    {
        return false;
    }
    // A chosen item of a list, a segmented control or a group (`focus_selected`).
    if let Some(f) = sel["selected"].as_bool()
        && e.item_selected != f
    {
        return false;
    }
    // At least this wide, in points (a title keeps its room).
    if let Some(w) = sel["min_w"].as_f64()
        && f64::from(e.rect[2]) < w
    {
        return false;
    }
    if let Some(inside) = sel.get("in") {
        let mut p = e.parent;
        let mut found = false;
        while let Some(i) = p {
            if all.get(i).is_some_and(|a| matches(all, a, inside)) {
                found = true;
                break;
            }
            p = all.get(i).and_then(|a| a.parent);
        }
        if !found {
            return false;
        }
    }
    true
}

/// Whether pattern `p` is found in any of `fields` (compiled once per run). A pattern that does not compile matches nothing; the
/// scenarios' own test (`apps/neko/tests/qa_rig.rs`) refuses one before it runs.
fn pattern_found(p: &str, fields: [&Option<String>; 3]) -> bool {
    thread_local! {
        static SEEN: std::cell::RefCell<BTreeMap<String, Option<pattern::Pattern>>> = const { std::cell::RefCell::new(BTreeMap::new()) };
    }
    SEEN.with(|seen| {
        let mut seen = seen.borrow_mut();
        let pat = seen.entry(p.to_owned()).or_insert_with(|| pattern::Pattern::new(p).ok());
        pat.as_ref().is_some_and(|pat| fields.iter().any(|f| f.as_deref().is_some_and(|t| pat.found(t))))
    })
}

fn matching<'a>(all: &'a [ElementInfo], sel: &Value) -> Vec<&'a ElementInfo> {
    all.iter().filter(|e| matches(all, e, sel)).collect()
}

/// The element `sel` names (its `nth` match, the first by default); Err says what is on screen instead.
fn pick<'a>(all: &'a [ElementInfo], sel: &Value) -> Result<&'a ElementInfo, String> {
    let found = matching(all, sel);
    let nth = sel["nth"].as_u64().unwrap_or(0) as usize;
    found.get(nth).copied().ok_or_else(|| {
        let texts: Vec<String> = all.iter().filter(|e| !e.exiting).filter_map(|e| e.text.clone().filter(|t| !t.trim().is_empty())).map(|t| cut(&t, 60)).take(40).collect();
        format!("nothing matches {sel} ({} found); on screen: {}", found.len(), texts.join(" | "))
    })
}

fn describe(e: &ElementInfo) -> String {
    let mut s = format!("[{}]", e.role);
    if let Some(k) = &e.key {
        s.push_str(&format!(" key={k}"));
    }
    if let Some(l) = &e.label {
        s.push_str(&format!(" label={:?}", cut(l, 60)));
    }
    if let Some(t) = &e.text {
        s.push_str(&format!(" text={:?}", cut(t, 60)));
    }
    if e.focused {
        s.push_str(if e.focus_visible { " (focused, ring)" } else { " (focused, no ring)" });
    }
    s
}

pub fn cut(s: &str, n: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n { one } else { format!("{}…", one.chars().take(n).collect::<String>()) }
}

/// A path or command with the person's home as `~`.
pub fn short(s: &str) -> String {
    match std::env::var("HOME") {
        Ok(h) if !h.is_empty() => s.replace(&h, "~"),
        _ => s.to_owned(),
    }
}

/// `return`, `escape`, `tab`, `shift+tab`, `up`, `down`, `space`, `cmd+n`, `ctrl+cmd+s`, `cmd+,`.
pub fn parse_key(s: &str) -> Result<KeyEvent, String> {
    let mut mods = Mods::default();
    let parts: Vec<&str> = s.split('+').collect();
    let (name, held) = parts.split_last().ok_or("an empty key")?;
    for m in held {
        match *m {
            "cmd" => mods.cmd = true,
            "ctrl" => mods.ctrl = true,
            "shift" => mods.shift = true,
            "alt" | "option" => mods.alt = true,
            other => return Err(format!("unknown modifier {other}")),
        }
    }
    let key = match *name {
        "return" | "enter" => Key::Enter,
        "escape" | "esc" => Key::Escape,
        "tab" => Key::Tab,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "space" => Key::Text(" ".into()),
        "backspace" => Key::Backspace,
        c if c.chars().count() == 1 && mods.cmd => Key::Command(c.chars().next().unwrap_or(' ').to_ascii_lowercase()),
        c if c.chars().count() == 1 => Key::Text(c.to_owned()),
        other => return Err(format!("unknown key {other}")),
    };
    Ok(KeyEvent { key, mods })
}

/// HEAD, the branch and the status of a checkout, as one string.
pub fn git_state(repo: &str, home: &Path) -> Result<String, String> {
    let dir = Path::new(repo);
    let head = scenario::git(dir, home, &["rev-parse", "HEAD"])?;
    let branch = scenario::git(dir, home, &["branch", "--show-current"])?;
    let status = scenario::git(dir, home, &["status", "--porcelain"])?;
    Ok(format!("HEAD {} on {} status [{}]", head.trim(), branch.trim(), status.trim()))
}

// ---------------------------------------------------------------------------------------------------------------------------
// Results

pub fn utc_now() -> String {
    let out = Command::new("date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default()
}

fn write_results(r: &Run, started_utc: &str, usage: Option<Value>) -> Result<bool, String> {
    let checks: Vec<&Outcome> = r.outcomes.iter().collect();
    let picture_only = |c: &Outcome| c.ok.is_none() && (c.reason.starts_with("picture only") || c.reason.starts_with("needs the person once"));
    let passed = !checks.is_empty() && checks.iter().all(|c| c.ok == Some(true) || picture_only(c)) && r.notes.is_empty();
    let mode = if r.o.window { "window" } else { "headless" };
    let cli = if r.o.real { "real" } else { "fake" };
    let result = json!({
        "scenario": r.s.name,
        "title": r.s.title,
        "commit": r.o.commit,
        "cli": cli,
        "mode": mode,
        "passed": passed,
        "started_utc": started_utc,
        "duration_s": (r.began.elapsed().as_secs_f64() * 10.0).round() / 10.0,
        "expectations": checks.iter().map(|c| json!({"step": c.step, "expect": c.expect, "result": match c.ok { Some(true) => "pass", Some(false) => "fail", None if picture_only(c) => if c.reason.starts_with("needs") { "needs the person once" } else { "picture only" }, None => "not reached" }, "reason": c.reason, "secs": (c.secs * 100.0).round() / 100.0, "picture": c.picture})).collect::<Vec<_>>(),
        "notes": r.notes,
        "info": r.notes_info,
        "usage": usage,
        "video": if r.o.out.join("video.mp4").is_file() { Some("video.mp4") } else { None },
    });
    std::fs::write(r.o.out.join("result.json"), serde_json::to_vec_pretty(&result).unwrap_or_default()).map_err(|e| e.to_string())?;
    // The human summary.
    let mut md = format!("# {} — {}\n\n{}\n\n", r.s.name, r.s.title, r.s.about);
    md.push_str(&format!("Commit `{}`, CLI {cli}, {mode}, started {started_utc}, took {:.1} s. **{}**\n\n", r.o.commit, r.began.elapsed().as_secs_f64(), if passed { "PASSED" } else { "FAILED" }));
    md.push_str("| Step | Expectation | Result | Picture |\n| --- | --- | --- | --- |\n");
    for c in &checks {
        let res = match c.ok {
            Some(true) => "pass".to_owned(),
            Some(false) => format!("**FAIL**: {}", c.reason.replace('|', "\\|").replace('\n', "<br>")),
            None if picture_only(c) => if c.reason.starts_with("needs") { "needs the person once".to_owned() } else { "picture only".to_owned() },
            None => "not reached".to_owned(),
        };
        md.push_str(&format!("| {:02} | {} | {} | {} |\n", c.step, c.expect.replace('|', "\\|"), res, c.picture.clone().unwrap_or_default()));
    }
    // Every failure in full, each failing sub-check on a line of its own (soft ones too).
    let failed: Vec<&&Outcome> = checks.iter().filter(|c| c.ok == Some(false)).collect();
    if !failed.is_empty() {
        md.push_str("\n## What failed\n");
        for c in failed {
            md.push_str(&format!("\n### Step {:02}: {}\n\n", c.step, c.expect));
            for line in c.reason.lines() {
                let line = line.trim_start_matches("- ").trim();
                if !line.is_empty() {
                    md.push_str(&format!("- {line}\n"));
                }
            }
        }
    }
    for n in r.notes.iter().chain(&r.notes_info) {
        md.push_str(&format!("\n- {n}"));
    }
    if let Some(u) = &usage {
        md.push_str(&format!("\n\nReal runs reported: {} run(s), {} tokens in, {} out, cost {} (as Claude Code reports it).\n", u["runs"], u["input_tokens"], u["output_tokens"], u["cost_usd"]));
    }
    md.push('\n');
    std::fs::write(r.o.out.join("report.md"), md).map_err(|e| e.to_string())?;
    // The log: the driver's, the daemon's, ffmpeg's; the person's home as `~`.
    let mut log = String::new();
    for (name, path) in [("driver", r.o.out.join("driver.log")), ("daemon", r.places.work.join("daemon.log")), ("app (window)", r.places.work.join("app.log")), ("notifications the app posted (window)", r.places.work.join("notify.jsonl")), ("ffmpeg", r.places.work.join("ffmpeg.log"))] {
        if let Ok(t) = std::fs::read_to_string(&path) {
            log.push_str(&format!("==== {name} ====\n{}\n", short(&t)));
        }
    }
    let _ = std::fs::remove_file(r.o.out.join("driver.log"));
    std::fs::write(r.o.out.join("log.txt"), log).map_err(|e| e.to_string())?;
    println!("{} {}: {}", if passed { "PASS" } else { "FAIL" }, r.s.name, r.o.out.display());
    Ok(passed)
}
