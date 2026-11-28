//! The run guard with real processes: a grandchild in its own process group (as an agent's shell command is) dies when the run
//! ends and when it is stopped. (When the daemon itself dies: `crates/neko-daemon/tests/runs.rs`.) Every wait has a deadline.

mod support;
use std::time::Duration;

use neko_core::runtime::{Outcome, Runtime};
use support::*;

#[test]
fn a_deep_descendant_dies_when_the_run_ends() {
    let dir = Temp::new("guard-end");
    let pidfile = dir.0.join("grandchild.pid");
    let s = claude_on_fake().start(spec(&format!("[fake:spawn:{}]", pidfile.display()), &dir.0)).unwrap();
    let pid = pid_in(&pidfile);
    let _reap = Reap(pid);
    let ev = drain(&s, Duration::from_secs(20), |_, _| None);
    assert_eq!(finished(&ev), &Outcome::Done);
    until("the grandchild to die after the run ended", Duration::from_secs(5), || !alive(pid));
}

#[test]
fn a_deep_descendant_dies_when_the_run_is_stopped() {
    let dir = Temp::new("guard-stop");
    let pidfile = dir.0.join("grandchild.pid");
    let s = claude_on_fake().start(spec(&format!("[fake:spawn-stay:{}]", pidfile.display()), &dir.0)).unwrap();
    let pid = pid_in(&pidfile);
    let _reap = Reap(pid);
    assert!(alive(pid));
    // Long enough for the guard to have looked at the tree.
    until("the run to say something after the spawn", Duration::from_secs(10), || matches!(s.events.recv_timeout(Duration::from_millis(50)), Ok(neko_core::runtime::AgentEvent::TextDelta(_))));
    s.control.stop();
    let ev = drain(&s, Duration::from_secs(5), |_, _| None);
    assert_eq!(finished(&ev), &Outcome::Stopped);
    until("the grandchild to die after Stop", Duration::from_secs(5), || !alive(pid));
}

/// A shell script under the guard (the fake CLI is the guardian), its output thrown away.
fn guarded(script: &str, dir: &std::path::Path) -> neko_core::guard::Guarded {
    neko_core::guard::spawn(&fake_cli(), std::path::Path::new("/bin/sh"), &["-c".to_owned(), script.to_owned()], dir, &[], |c| {
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    })
    .unwrap()
}

/// The guardian's exit, waited for with a deadline: its code (the child's, or 128 and the signal that ended it) and when.
fn ended(g: &mut neko_core::guard::Guarded, limit: Duration) -> (i32, std::time::Instant) {
    let end = std::time::Instant::now() + limit;
    loop {
        if let Some(st) = g.child.try_wait().unwrap() {
            return (st.code().unwrap_or(-1), std::time::Instant::now());
        }
        assert!(std::time::Instant::now() < end, "the guardian did not end");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_polite_stop_lets_a_child_that_hears_sigterm_end_by_itself() {
    let dir = Temp::new("guard-term");
    let mark = dir.0.join("cleaned");
    let ready = dir.0.join("ready");
    let mut g = guarded(&format!("trap 'echo clean > \"{}\"; exit 0' TERM; touch \"{}\"; while :; do sleep 0.1; done", mark.display(), ready.display()), &dir.0);
    until("the child to set its trap", Duration::from_secs(10), || ready.exists());
    let asked = std::time::Instant::now();
    g.stopper.terminate();
    let (code, at) = ended(&mut g, Duration::from_secs(10));
    assert_eq!(code, 0, "it exited by itself, with its own code: never SIGKILLed (137)");
    assert!(at - asked < Duration::from_millis(1500), "it ended when it chose to, not at the grace ({:?})", at - asked);
    assert_eq!(std::fs::read_to_string(&mark).unwrap().trim(), "clean", "it had the time to clean up");
}

#[test]
fn a_polite_stop_kills_a_child_that_ignores_sigterm_after_the_grace() {
    let dir = Temp::new("guard-deaf");
    let ready = dir.0.join("ready");
    let mut g = guarded(&format!("trap '' TERM; touch \"{}\"; while :; do sleep 0.1; done", ready.display()), &dir.0);
    until("the child to ignore SIGTERM", Duration::from_secs(10), || ready.exists());
    let asked = std::time::Instant::now();
    g.stopper.terminate();
    let (code, at) = ended(&mut g, Duration::from_secs(10));
    assert_eq!(code, 128 + libc::SIGKILL, "it was killed");
    let took = at - asked;
    let grace = neko_core::guard::TERM_GRACE;
    assert!(took >= grace - Duration::from_millis(500) && took <= grace + Duration::from_millis(500), "SIGKILL came the grace after SIGTERM ({took:?})");
    // Stop after terminate (and twice) is harmless.
    g.stopper.stop();
    g.stopper.terminate();
}
