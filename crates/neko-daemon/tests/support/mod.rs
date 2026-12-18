//! What the daemon tests share: a real daemon on a temporary data folder, always with the fake CLI as its `claude` (never the
//! real one: no test spends anything), stopped by its PID when the test ends, pass or fail.
#![allow(dead_code)]

#[path = "../../../../tests/support/scratch.rs"]
pub mod scratch;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use neko_protocol::client::{Client, find};

/// The fake `claude`, built beside the daemon (scripts/check.sh builds both).
pub fn fake_cli() -> PathBuf {
    let p = Path::new(env!("CARGO_BIN_EXE_neko-daemon")).with_file_name("neko-fake-claude");
    assert!(p.is_file(), "build the fake CLI first: cargo build -p neko-core --bins ({} is missing)", p.display());
    p
}

/// The fake `codex` (its app server), built beside the daemon.
pub fn fake_codex() -> PathBuf {
    let p = Path::new(env!("CARGO_BIN_EXE_neko-daemon")).with_file_name("neko-fake-codex");
    assert!(p.is_file(), "build the fake CLI first: cargo build -p neko-core --bins ({} is missing)", p.display());
    p
}

/// The fake `gemini` (its agent protocol), built beside the daemon.
pub fn fake_gemini() -> PathBuf {
    let p = Path::new(env!("CARGO_BIN_EXE_neko-daemon")).with_file_name("neko-fake-gemini");
    assert!(p.is_file(), "build the fake CLI first: cargo build -p neko-core --bins ({} is missing)", p.display());
    p
}

/// A folder of the test's own, removed when the test binary ends (kept, and its path printed, if the test failed): a folder kept
/// for a second daemon (`keep_dir`) goes then too.
pub fn temp_dir(name: &str) -> PathBuf {
    // The test's name keeps parallel tests apart; the time keeps runs apart.
    scratch::dir(&format!("neko-daemon-test-{name}"))
}

/// A daemon this test started, stopped (by its PID) and its folder removed on drop.
pub struct Daemon {
    pub child: Child,
    pub dir: PathBuf,
    pub keep_dir: bool,
}

pub fn spawn(dir: &Path) -> Child {
    spawn_with(dir, &[])
}

/// The HOME a test's daemon (and so the fake CLI) sees: a folder of its own beside the data folder, so the person's own Claude
/// Code settings never reach a test. A test writes the settings it wants there.
pub fn home_of(dir: &Path) -> PathBuf {
    let h = dir.join("home");
    std::fs::create_dir_all(h.join(".claude")).unwrap();
    // A Gemini login is a file in `~/.gemini`: the fake's own home is signed in, as the fake Claude's and Codex's are, unless a test removes it.
    if !h.join(".gemini").exists() {
        std::fs::create_dir_all(h.join(".gemini")).unwrap();
        std::fs::write(h.join(".gemini/oauth_creds.json"), "{}").unwrap();
    }
    h
}

/// The daemon with the fake CLI and `env` (short run limits, a signed-out fake, …). Needs you is derived at most every 20 ms here
/// (a second in the daemon): a test that waits for it does not wait a second for each change.
pub fn spawn_with(dir: &Path, env: &[(&str, &str)]) -> Child {
    seed_cats(dir, env);
    let mut c = Command::new(env!("CARGO_BIN_EXE_neko-daemon"));
    c.arg("--data-dir").arg(dir).arg("--exit-with-parent").arg(std::process::id().to_string()).env("NEKO_CLAUDE_BIN", fake_cli()).env("NEKO_CODEX_BIN", fake_codex()).env("NEKO_GEMINI_BIN", fake_gemini()).env("HOME", home_of(dir)).env("NEKO_HEAT", "ok").env("NEKO_NEEDS_DEBOUNCE_MS", "20").env_remove("CLAUDE_CONFIG_DIR").env_remove("NEKO_FAKE_AUTH").env_remove("NEKO_FAKE_SCRIPT").env_remove("NEKO_HOOK_EXPIRE_MS");
    if let Some(path) = path_with_real_git() {
        c.env("PATH", path);
    }
    for (k, v) in env {
        c.env(k, v);
    }
    c.stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap()
}

/// The PATH a test's daemon gets: the folder holding the developer tools' own `git` first. `/usr/bin/git` on a Mac is a shim that
/// finds the real one (xcode-select) on every call, 10 to 15 ms each, and a checkpoint is some ten calls: a run's start and end alone
/// would spend most of their time there. The same git runs, found without the shim. None where those folders are not there.
fn path_with_real_git() -> Option<std::ffi::OsString> {
    let dir = ["/Applications/Xcode.app/Contents/Developer/usr/bin", "/Library/Developer/CommandLineTools/usr/bin"].into_iter().map(Path::new).find(|d| d.join("git").is_file())?;
    let mut parts = vec![dir.to_path_buf()];
    parts.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    std::env::join_paths(parts).ok()
}

/// A new Neko has no cats (store 37). Most tests are about what cats do, so a daemon made here starts with miso, mochi and tofu in its
/// store, as older stores had them, unless the test says `NEKO_TEST_NO_CATS` (a test of what a new store holds). Only a store that is
/// not there yet is seeded.
fn seed_cats(dir: &Path, env: &[(&str, &str)]) {
    let path = dir.join(neko_protocol::files::STORE);
    if env.iter().any(|(k, _)| *k == "NEKO_TEST_NO_CATS") || path.exists() {
        return;
    }
    std::fs::create_dir_all(dir).unwrap();
    let mut store = neko_core::Store::open(&path).unwrap();
    store.seed_starter_cats(1_764_000_000_000).unwrap();
}

impl Daemon {
    pub fn start(name: &str) -> Daemon {
        Daemon::start_in(temp_dir(name))
    }

    pub fn start_in(dir: PathBuf) -> Daemon {
        Daemon::start_with(dir, &[])
    }

    pub fn start_with(dir: PathBuf, env: &[(&str, &str)]) -> Daemon {
        let child = spawn_with(&dir, env);
        let d = Daemon { child, dir, keep_dir: false };
        d.wait_ready();
        d
    }

    pub fn wait_ready(&self) {
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            if let Ok((info, _)) = find(&self.dir)
                && info.pid == self.child.id()
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the daemon did not start");
    }

    pub fn port(&self) -> u16 {
        find(&self.dir).unwrap().0.port
    }

    pub fn token(&self) -> String {
        find(&self.dir).unwrap().1
    }

    pub fn client(&self) -> Client {
        Client::connect(self.port(), &self.token(), "test").unwrap()
    }

    pub fn signal(&self, sig: i32) {
        // SAFETY: signals the child this test spawned, by its PID.
        unsafe { libc::kill(self.child.id() as i32, sig) };
    }

    /// Sends SIGTERM and waits for the exit status.
    pub fn stop(&mut self) -> std::process::ExitStatus {
        self.signal(libc::SIGTERM);
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < until, "the daemon did not stop on SIGTERM");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if !self.keep_dir {
            scratch::remove(&self.dir);
        }
    }
}


/// A task that has a cat. A thread the person starts has none (protocol 14), so one comes the way such a task still does: from a
/// round, run now. The round's words are the task's words.
pub fn task_of_cat(c: &mut Client, words: &str, cat: &str) -> neko_protocol::Task {
    use neko_protocol::{Reply, Request, Schedule};
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let round = match c.request(Request::CreateRound { name: format!("Schedule {n}"), words: words.into(), cat: Some(cat.into()), standing: false, workspace: None, schedule: Schedule::Every { hours: 24 }, on: false }).unwrap() {
        Reply::Round { round } => round,
        r => panic!("create_round: {r:?}"),
    };
    match c.request(Request::RunRoundNow { round: round.id }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("run_round_now: {r:?}"),
    }
}
