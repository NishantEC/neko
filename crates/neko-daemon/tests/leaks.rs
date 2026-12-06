//! Nothing a test starts outlives it (docs/knowledge/run-guard.md, "Test daemons").
mod support;

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use support::*;

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn gone_within(pid: i32, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// A test that panics after starting a daemon: the guard's drop stops it, so no process is left.
#[test]
fn a_test_that_panics_leaves_no_daemon() {
    let pid = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
    let seen = pid.clone();
    let r = std::panic::catch_unwind(move || {
        let d = Daemon::start("leaks-panic");
        seen.store(d.child.id() as i32, std::sync::atomic::Ordering::SeqCst);
        panic!("the test fails mid-way");
    });
    assert!(r.is_err());
    let pid = pid.load(std::sync::atomic::Ordering::SeqCst);
    assert!(pid > 0);
    assert!(gone_within(pid, 10), "daemon {pid} is still running after the test panicked");
}

/// A daemon whose owner dies without stopping it (a killed test binary, a rig run killed by its deadline) stops by itself.
#[test]
fn a_daemon_stops_when_its_owner_is_gone() {
    let dir = temp_dir("leaks-owner");
    // The owner: a process of its own that ends after a moment.
    let mut owner = Command::new("sleep").arg("3").stdin(Stdio::null()).spawn().unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_neko-daemon"));
    c.arg("--data-dir").arg(&dir).arg("--exit-with-parent").arg(owner.id().to_string()).env("NEKO_CLAUDE_BIN", fake_cli()).env("HOME", home_of(&dir)).stdout(Stdio::null()).stderr(Stdio::null());
    let child = c.spawn().unwrap();
    let pid = child.id() as i32;
    let mut guard = Daemon { child, dir: dir.clone(), keep_dir: false };
    guard.wait_ready();
    assert!(alive(pid));
    let _ = owner.wait();
    // The daemon is this test's child: it is gone once it can be reaped (a zombie still answers signal 0).
    let end = Instant::now() + Duration::from_secs(25);
    while guard.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < end, "daemon {pid} outlived its owner");
        std::thread::sleep(Duration::from_millis(100));
    }
}
