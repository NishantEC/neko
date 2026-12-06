//! Checks (docs/knowledge/checks.md): which commands a project is checked with, and running one.
//!
//! Detection reads files and nothing else (no model, no command run): package.json scripts, Cargo.toml, a Makefile, pytest's config. The
//! person's own list, set on the Project page, always wins over what is read. A project's switch, list and limit are kept as one JSON
//! value in the settings table (`checks:<workspace>`), so the store did not change.

use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use neko_protocol::checks::{self, CheckResult, CheckSource, CheckState, ProjectCheck, ProjectChecks};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::store::{Store, StoreError};

// ---- Detection ------------------------------------------------------------------------------------------------------------------

/// The scripts of package.json that count, in the order they run: cheapest first.
const SCRIPTS: [&str; 3] = ["typecheck", "lint", "test"];

/// What Neko reads from a folder (never runs anything). Names are unique: the first source that names a check keeps it.
pub fn detect(dir: &Path) -> Vec<ProjectCheck> {
    let mut found: Vec<ProjectCheck> = Vec::new();
    package_json(dir, &mut found);
    cargo(dir, &mut found);
    makefile(dir, &mut found);
    python(dir, &mut found);
    let mut seen: Vec<String> = Vec::new();
    found.retain(|c| {
        let fresh = !seen.contains(&c.name);
        seen.push(c.name.clone());
        fresh
    });
    found.truncate(checks::MAX_CHECKS);
    found
}

fn check(id: &str, name: &str, command: &str, source: CheckSource) -> ProjectCheck {
    ProjectCheck { id: id.to_owned(), name: name.to_owned(), command: command.to_owned(), source, enabled: true }
}

fn package_json(dir: &Path, out: &mut Vec<ProjectCheck>) {
    let Ok(text) = std::fs::read_to_string(dir.join("package.json")) else { return };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return };
    let Some(scripts) = v.get("scripts").and_then(|s| s.as_object()) else { return };
    let runner = if dir.join("pnpm-lock.yaml").exists() {
        "pnpm run"
    } else if dir.join("yarn.lock").exists() {
        "yarn run"
    } else if dir.join("bun.lockb").exists() || dir.join("bun.lock").exists() {
        "bun run"
    } else {
        "npm run"
    };
    for name in SCRIPTS {
        let Some(body) = scripts.get(name).and_then(|s| s.as_str()) else { continue };
        // npm's own placeholder for "no tests" fails by design: it is not a check.
        if body.contains("no test specified") {
            continue;
        }
        out.push(check(&format!("pkg:{name}"), name, &format!("{runner} {name}"), CheckSource::Package));
    }
}

fn cargo(dir: &Path, out: &mut Vec<ProjectCheck>) {
    if !dir.join("Cargo.toml").is_file() {
        return;
    }
    out.push(check("cargo:check", "check", "cargo check", CheckSource::Cargo));
    if dir.join("tests").is_dir() || has_test_code(&dir.join("src")) || has_test_code(&dir.join("crates")) {
        out.push(check("cargo:test", "test", "cargo test", CheckSource::Cargo));
    }
}

/// Whether any Rust file under `dir` holds a test (`#[test]`), looking at a bounded number of files.
fn has_test_code(dir: &Path) -> bool {
    let mut left = 400usize;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name();
            if name == "target" || name.to_string_lossy().starts_with('.') {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                if left == 0 {
                    return false;
                }
                left -= 1;
                let mut buf = String::new();
                if std::fs::File::open(&p).and_then(|f| f.take(200_000).read_to_string(&mut buf)).is_ok() && (buf.contains("#[test]") || buf.contains("#[cfg(test)]")) {
                    return true;
                }
            }
        }
    }
    false
}

fn makefile(dir: &Path, out: &mut Vec<ProjectCheck>) {
    let Some(text) = ["Makefile", "makefile", "GNUmakefile"].iter().find_map(|n| std::fs::read_to_string(dir.join(n)).ok()) else { return };
    for target in ["check", "test"] {
        let has = text.lines().any(|l| l.strip_prefix(target).is_some_and(|rest| rest.trim_start().starts_with(':') && !rest.trim_start().starts_with(":=")));
        if has {
            out.push(check(&format!("make:{target}"), target, &format!("make {target}"), CheckSource::Make));
        }
    }
}

fn python(dir: &Path, out: &mut Vec<ProjectCheck>) {
    let pyproject = std::fs::read_to_string(dir.join("pyproject.toml")).unwrap_or_default();
    let configured = dir.join("pytest.ini").is_file()
        || pyproject.contains("[tool.pytest")
        || std::fs::read_to_string(dir.join("setup.cfg")).is_ok_and(|s| s.contains("[tool:pytest]"))
        || std::fs::read_to_string(dir.join("tox.ini")).is_ok_and(|s| s.contains("[pytest]"));
    if configured {
        out.push(check("py:pytest", "test", "pytest", CheckSource::Python));
    }
}

// ---- A project's settings -------------------------------------------------------------------------------------------------------

/// A thread's place in a chain of check follow-ups: `round` tries used, the words still owed to the agent, and whether they were sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chain {
    pub round: u32,
    #[serde(default)]
    pub words: String,
    pub sent: bool,
}

/// What is kept for a project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub on: bool,
    /// The first-run offer was made (once per project).
    #[serde(default)]
    pub offered: bool,
    /// The person's own list: when it is there, it replaces what is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<Vec<ProjectCheck>>,
    /// Ids of read checks the person switched off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
}

impl Config {
    /// The list as the person sees it: theirs when they set one, else what was read with their switches.
    pub fn resolve(&self, workspace: &str, detected: Vec<ProjectCheck>) -> ProjectChecks {
        let list = match &self.custom {
            Some(c) => c.clone(),
            None => detected.into_iter().map(|mut c| {
                c.enabled = !self.off.contains(&c.id);
                c
            }).collect(),
        };
        ProjectChecks { workspace: workspace.to_owned(), on: self.on, offered: self.offered, custom: self.custom.is_some(), timeout_secs: self.timeout_secs.unwrap_or(checks::DEFAULT_TIMEOUT_SECS), checks: list }
    }

    fn own(&mut self, now: &ProjectChecks) -> &mut Vec<ProjectCheck> {
        self.custom.get_or_insert_with(|| now.checks.clone())
    }

    /// One check's switch.
    pub fn set_enabled(&mut self, now: &ProjectChecks, id: &str, enabled: bool) -> Result<(), String> {
        if now.checks.iter().all(|c| c.id != id) {
            return Err("There is no such check.".into());
        }
        if self.custom.is_some() {
            if let Some(c) = self.own(now).iter_mut().find(|c| c.id == id) {
                c.enabled = enabled;
            }
        } else if enabled {
            self.off.retain(|o| o != id);
        } else if !self.off.iter().any(|o| o == id) {
            self.off.push(id.to_owned());
        }
        Ok(())
    }

    /// Add (no `id`) or change a command. The list becomes the person's.
    pub fn save(&mut self, now: &ProjectChecks, id: Option<&str>, name: &str, command: &str) -> Result<String, String> {
        let name = name.trim();
        let command = command.trim();
        if name.is_empty() {
            return Err("Give the check a name, like lint.".into());
        }
        if name.chars().count() > 40 {
            return Err("A check's name may be 40 characters at most.".into());
        }
        if command.is_empty() {
            return Err("Write the command to run, like npm run lint.".into());
        }
        if command.chars().count() > 500 || command.contains('\n') {
            return Err("A command is one line of 500 characters at most.".into());
        }
        let list = self.own(now);
        match id {
            Some(id) => {
                let Some(c) = list.iter_mut().find(|c| c.id == id) else { return Err("There is no such check.".into()) };
                c.name = name.to_owned();
                c.command = command.to_owned();
                c.source = CheckSource::Person;
                Ok(id.to_owned())
            }
            None => {
                if list.len() >= checks::MAX_CHECKS {
                    return Err(format!("A project lists {} checks at most.", checks::MAX_CHECKS));
                }
                let mut n = 1;
                while list.iter().any(|c| c.id == format!("own:{n}")) {
                    n += 1;
                }
                let id = format!("own:{n}");
                list.push(ProjectCheck { id: id.clone(), name: name.to_owned(), command: command.to_owned(), source: CheckSource::Person, enabled: true });
                Ok(id)
            }
        }
    }

    pub fn remove(&mut self, now: &ProjectChecks, id: &str) -> Result<(), String> {
        let list = self.own(now);
        let before = list.len();
        list.retain(|c| c.id != id);
        if list.len() == before { Err("There is no such check.".into()) } else { Ok(()) }
    }

    /// Back to what is read from the folder.
    pub fn reset(&mut self) {
        self.custom = None;
        self.off.clear();
    }
}

impl Store {
    fn checks_key(workspace: &str) -> String {
        format!("checks:{workspace}")
    }

    /// A project's checks settings (off, nothing offered, nothing of the person's own, for a project that never had any).
    pub fn checks_config(&self, workspace: &str) -> Result<Config, StoreError> {
        let v: Option<String> = self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [Self::checks_key(workspace)], |r| r.get(0)).optional()?;
        Ok(v.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default())
    }

    pub fn set_checks_config(&mut self, workspace: &str, c: &Config) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", rusqlite::params![Self::checks_key(workspace), serde_json::to_string(c).unwrap_or_default()])?;
        tx.commit()?;
        Ok(())
    }

    /// Where a thread stands in a chain of check follow-ups, if it is in one (kept, so a restart does not begin the count again).
    pub fn checks_chain(&self, task: &str) -> Result<Option<Chain>, StoreError> {
        let v: Option<String> = self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [format!("checks_chain:{task}")], |r| r.get(0)).optional()?;
        Ok(v.and_then(|v| serde_json::from_str(&v).ok()))
    }

    pub fn set_checks_chain(&mut self, task: &str, c: Option<&Chain>) -> Result<(), StoreError> {
        let key = format!("checks_chain:{task}");
        match c {
            Some(c) => {
                self.conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", rusqlite::params![key, serde_json::to_string(c).unwrap_or_default()])?;
            }
            None => {
                self.conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
            }
        }
        Ok(())
    }

    /// Every thread owed a follow-up that was not sent yet.
    pub fn checks_chains_owed(&self) -> Result<Vec<(String, Chain)>, StoreError> {
        let mut st = self.conn.prepare("SELECT key, value FROM settings WHERE key LIKE 'checks_chain:%'")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for r in rows {
            let (k, v) = r?;
            if let (Some(t), Ok(c)) = (k.strip_prefix("checks_chain:"), serde_json::from_str::<Chain>(&v))
                && !c.sent
            {
                out.push((t.to_owned(), c));
            }
        }
        Ok(out)
    }

    /// Forgets a project's checks settings (the project was removed for good).
    pub fn forget_checks(&mut self, workspace: &str) -> Result<(), StoreError> {
        self.conn.execute("DELETE FROM settings WHERE key = ?1", [Self::checks_key(workspace)])?;
        Ok(())
    }
}

// ---- Running one ----------------------------------------------------------------------------------------------------------------

/// What one check needs to run.
pub struct Job<'a> {
    pub check: &'a ProjectCheck,
    pub dir: &'a Path,
    pub timeout: Duration,
    /// The binary that is the run guard (the daemon's own).
    pub guard: &'a Path,
}

/// Why a running check was ended early.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ended {
    Stop,
    Time,
}

/// How long the last lines a check printed are kept while it runs, before they are cut to [`checks::KEEP_LINES`].
const KEEP_RAW: usize = 256 * 1024;

/// Runs one check: `sh -c <command>` in `job.dir` under the run guard, with its output (both streams) kept. `stop` is asked about
/// every 50 ms: when it says so the check is ended (polite first), as it is when `job.timeout` passes. Nothing it starts outlives it:
/// the guard ends a run's whole process tree, and the daemon's death ends it too. `tick` is called with the time so far, about every
/// half second, so the card's seconds move.
pub fn run(job: &Job<'_>, stop: &dyn Fn() -> bool, tick: &mut dyn FnMut(u64)) -> CheckResult {
    let started = Instant::now();
    let done = |state: CheckState, exit: Option<i32>, output: String| CheckResult { name: job.check.name.clone(), command: job.check.command.clone(), state, exit, ms: started.elapsed().as_millis() as u64, output: checks::trim_output(&output), changed: 0 };
    let script = format!("exec 2>&1; {}", job.check.command);
    let env = [("CI".to_owned(), "1".to_owned()), ("NO_COLOR".to_owned(), "1".to_owned()), ("FORCE_COLOR".to_owned(), "0".to_owned()), ("TERM".to_owned(), "dumb".to_owned())];
    let spawned = crate::guard::spawn(job.guard, Path::new("/bin/sh"), &["-c".to_owned(), script], job.dir, &env, |c| {
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    });
    let mut guarded = match spawned {
        Ok(g) => g,
        Err(e) => return done(CheckState::Broken, None, format!("Neko could not start this command: {e}")),
    };
    let raw: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
    let reader = guarded.child.stdout.take().map(|mut out| {
        let raw = raw.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = out.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut r = raw.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                r.extend_from_slice(&buf[..n]);
                if r.len() > KEEP_RAW * 2 {
                    let cut = r.len() - KEEP_RAW;
                    r.drain(..cut);
                }
            }
        })
    });
    let mut ended: Option<(Ended, Instant)> = None;
    let mut last_tick = Instant::now();
    let status = loop {
        match guarded.child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        match ended {
            None => {
                if stop() {
                    guarded.stopper.terminate();
                    ended = Some((Ended::Stop, Instant::now()));
                } else if started.elapsed() >= job.timeout {
                    guarded.stopper.terminate();
                    ended = Some((Ended::Time, Instant::now()));
                }
            }
            // Polite first; whatever is still running a moment later is ended outright.
            Some((_, at)) if at.elapsed() >= crate::guard::TERM_GRACE + Duration::from_secs(1) => guarded.stopper.stop(),
            Some(_) => {}
        }
        if last_tick.elapsed() >= Duration::from_millis(500) {
            last_tick = Instant::now();
            tick(started.elapsed().as_millis() as u64);
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    guarded.stopper.stop();
    let _ = guarded.child.wait();
    if let Some(r) = reader {
        let _ = r.join();
    }
    let text = String::from_utf8_lossy(&raw.lock().unwrap_or_else(std::sync::PoisonError::into_inner)).into_owned();
    use std::os::unix::process::ExitStatusExt;
    let code = status.map(|s| s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(1)));
    match (ended, code) {
        (Some((Ended::Stop, _)), c) => done(CheckState::Stopped, c, text),
        (Some((Ended::Time, _)), c) => done(CheckState::TimedOut, c, text),
        // The guard says 127 for a program it could not run (the shell, here, which says it itself for a missing command).
        (None, Some(0)) => done(CheckState::Passed, Some(0), text),
        (None, Some(c)) => done(CheckState::Failed, Some(c), text),
        (None, None) => done(CheckState::Broken, None, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("neko-checks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(c: &[ProjectCheck]) -> Vec<String> {
        c.iter().map(|c| format!("{}={}", c.name, c.command)).collect()
    }

    #[test]
    fn package_json_scripts_become_checks_in_a_fixed_order() {
        let d = dir("pkg");
        std::fs::write(d.join("package.json"), r#"{"scripts":{"test":"vitest","build":"tsc","lint":"eslint .","typecheck":"tsc --noEmit"}}"#).unwrap();
        assert_eq!(names(&detect(&d)), ["typecheck=npm run typecheck", "lint=npm run lint", "test=npm run test"]);
        std::fs::write(d.join("pnpm-lock.yaml"), "").unwrap();
        assert_eq!(names(&detect(&d))[0], "typecheck=pnpm run typecheck");
        std::fs::write(d.join("package.json"), r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1"}}"#).unwrap();
        assert!(detect(&d).is_empty(), "npm's placeholder is not a check");
    }

    #[test]
    fn cargo_checks_and_tests_only_when_there_are_tests() {
        let d = dir("cargo");
        std::fs::write(d.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/lib.rs"), "pub fn a() {}\n").unwrap();
        assert_eq!(names(&detect(&d)), ["check=cargo check"]);
        std::fs::write(d.join("src/lib.rs"), "pub fn a() {}\n#[cfg(test)]\nmod tests { #[test] fn t() {} }\n").unwrap();
        assert_eq!(names(&detect(&d)), ["check=cargo check", "test=cargo test"]);
    }

    #[test]
    fn a_makefile_test_or_check_target_and_pytest_config() {
        let d = dir("make");
        std::fs::write(d.join("Makefile"), "build:\n\tcc x.c\ntest: build\n\t./a.out\nCHECK := 1\ncheck:\n\ttrue\n").unwrap();
        assert_eq!(names(&detect(&d)), ["check=make check", "test=make test"]);
        let p = dir("py");
        std::fs::write(p.join("pyproject.toml"), "[tool.pytest.ini_options]\naddopts = \"-q\"\n").unwrap();
        assert_eq!(names(&detect(&p)), ["test=pytest"]);
        let q = dir("py2");
        std::fs::write(q.join("pytest.ini"), "[pytest]\n").unwrap();
        assert_eq!(names(&detect(&q)), ["test=pytest"]);
    }

    #[test]
    fn the_first_source_to_name_a_check_keeps_it() {
        let d = dir("dup");
        std::fs::write(d.join("package.json"), r#"{"scripts":{"test":"jest"}}"#).unwrap();
        std::fs::write(d.join("Makefile"), "test:\n\ttrue\n").unwrap();
        assert_eq!(names(&detect(&d)), ["test=npm run test"]);
    }

    #[test]
    fn nothing_found_in_an_empty_folder() {
        assert!(detect(&dir("empty")).is_empty());
    }

    #[test]
    fn the_persons_list_wins_and_starts_from_what_was_read() {
        let found = vec![check("pkg:lint", "lint", "npm run lint", CheckSource::Package), check("pkg:test", "test", "npm run test", CheckSource::Package)];
        let mut c = Config::default();
        let now = c.resolve("ws", found.clone());
        assert!(!now.on && !now.custom, "off by default");
        c.set_enabled(&now, "pkg:test", false).unwrap();
        let now = c.resolve("ws", found.clone());
        assert!(!now.checks[1].enabled && now.checks[0].enabled && !now.custom);
        // The first thing the person writes makes the list theirs, with what was read kept.
        let id = c.save(&now, None, "fmt", "cargo fmt --check").unwrap();
        assert_eq!(id, "own:1");
        // What is read changes later; their list does not.
        let now = c.resolve("ws", vec![check("pkg:typecheck", "typecheck", "x", CheckSource::Package)]);
        assert!(now.custom);
        assert_eq!(now.checks.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["pkg:lint", "pkg:test", "own:1"]);
        assert!(!now.checks[1].enabled, "their switches were kept");
        c.save(&now, Some("pkg:lint"), "lint", "npm run lint -- --max-warnings 0").unwrap();
        c.remove(&now, "pkg:test").unwrap();
        let now = c.resolve("ws", Vec::new());
        assert_eq!(now.checks.len(), 2);
        assert_eq!(now.checks[0].source, CheckSource::Person);
        c.reset();
        assert!(!c.resolve("ws", found).custom);
        assert!(c.save(&now, None, " ", "x").is_err() && c.save(&now, None, "a", "").is_err() && c.save(&now, None, "a", "x\ny").is_err());
    }
}
