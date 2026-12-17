//! Keeping the Mac awake while Neko works (docs/knowledge/run-guard.md, "Sleep"). macOS puts an idle Mac to sleep, and a sleeping
//! Mac runs nothing: a run left working over lunch stood still until someone came back. While a run works, or a round is due within
//! five minutes, the daemon holds one power assertion (`PreventUserIdleSystemSleep`, as `caffeinate -i` does: the display may still
//! sleep, the lid still closes), and releases it when nothing works. `pmset -g assertions` lists it, named "Neko is working". The
//! person turns it off in Settings (`Settings.mac_may_sleep`).
//!
//! A small binding of IOKit's two calls, written here rather than taken from a crate (Neko's dependencies are MIT or Apache-2.0
//! only, and this is all Neko needs). One thread holds the assertion; it looks again when a run starts, when Settings change, when the
//! rounds thread says when the next round is due, and every two seconds while a run works or it holds one (so it is gone within
//! seconds of the last run ending). With no run and no round soon it sets no timer at all. The same thread keeps [`ACTIVE_FILE`]: how
//! many runs work, for the scripts that restart Neko (docs/knowledge/run-guard.md, "A restart").

use std::ffi::c_void;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use neko_core::{Clock, SystemClock};

use crate::server::{Shared, lock};

type CFStringRef = *const c_void;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(kind: CFStringRef, level: u32, name: CFStringRef, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(alloc: *const c_void, bytes: *const u8, len: isize, encoding: u32, external: u8) -> CFStringRef;
    fn CFRelease(cf: *const c_void);
}

const UTF8: u32 = 0x0800_0100;
/// `kIOPMAssertionLevelOn`.
const LEVEL_ON: u32 = 255;
/// `kIOPMAssertPreventUserIdleSystemSleep`.
pub const KIND: &str = "PreventUserIdleSystemSleep";
/// What `pmset -g assertions` calls it.
pub const NAME: &str = "Neko is working";
/// A round due this soon keeps the Mac awake for it.
pub const ROUND_AHEAD_MS: i64 = 5 * 60_000;
/// How often the thread looks again while it holds the assertion.
const WHILE_HELD: Duration = Duration::from_secs(2);
/// How often it looks again while a round is due soon and nothing works.
const WHILE_ROUND_SOON: Duration = Duration::from_secs(30);

fn cf(s: &str) -> CFStringRef {
    // SAFETY: the bytes are valid UTF-8 for their length; the string is released by its owner.
    unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, 0) }
}

/// A held assertion; released when dropped.
pub struct Assertion(u32);

impl Assertion {
    /// Asks macOS to keep the Mac from sleeping while it is idle. None when it refused.
    pub fn hold(name: &str) -> Option<Assertion> {
        let (kind, name) = (cf(KIND), cf(name));
        if kind.is_null() || name.is_null() {
            return None;
        }
        let mut id = 0u32;
        // SAFETY: two valid CFStrings and a place for the id; both strings are released after (IOKit keeps its own copies).
        let r = unsafe { IOPMAssertionCreateWithName(kind, LEVEL_ON, name, &mut id) };
        unsafe {
            CFRelease(kind);
            CFRelease(name);
        }
        (r == 0).then_some(Assertion(id))
    }
}

impl Drop for Assertion {
    fn drop(&mut self) {
        // SAFETY: an id IOKit gave this process, released once.
        unsafe { IOPMAssertionRelease(self.0) };
    }
}

/// The thread's state.
#[derive(Default)]
struct State {
    dirty: bool,
    /// When the next round is due (wall-clock ms), as the rounds thread last said.
    next_round_ms: Option<i64>,
}

/// The daemon's power bookkeeping.
#[derive(Default)]
pub struct Hub {
    state: Mutex<State>,
    wake: Condvar,
}

impl Hub {
    pub fn new() -> Hub {
        Hub::default()
    }
}

/// Look again now: a run started, or Settings changed.
pub fn poke(shared: &Shared) {
    lock(&shared.power.state).dirty = true;
    shared.power.wake.notify_all();
}

/// The rounds thread's word on when the next round is due (None: none is on).
pub fn round_due(shared: &Shared, at_ms: Option<i64>) {
    let mut st = lock(&shared.power.state);
    if st.next_round_ms != at_ms {
        st.next_round_ms = at_ms;
        st.dirty = true;
        shared.power.wake.notify_all();
    }
}

/// The daemon is stopping: the thread wakes, lets go and ends.
pub fn stopping(shared: &Shared) {
    shared.power.wake.notify_all();
}

/// The file in the data folder that says how many runs work now (a number and a new line), for scripts that restart Neko and wait
/// until nothing works (`scripts/wait-idle.sh`). Written when the number changes; removed when the daemon stops. A file rather than a
/// request, so a script of any version reads a daemon of any version.
pub const ACTIVE_FILE: &str = "runs-active";

fn tell_active(dir: &std::path::Path, runs: usize) {
    let tmp = dir.join(format!("{ACTIVE_FILE}.tmp"));
    if std::fs::write(&tmp, format!("{runs}\n")).and_then(|()| std::fs::rename(&tmp, dir.join(ACTIVE_FILE))).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Whether the Mac should stay awake now: the setting allows it, and a run works or a round is due within [`ROUND_AHEAD_MS`].
pub fn wanted(may_sleep: bool, runs: usize, next_round_ms: Option<i64>, now_ms: i64) -> bool {
    !may_sleep && (runs > 0 || next_round_ms.is_some_and(|at| at - now_ms <= ROUND_AHEAD_MS))
}

/// The thread that holds the assertion.
pub fn spawn(shared: Arc<Shared>) -> std::io::Result<()> {
    std::thread::Builder::new().name("neko-power".into()).spawn(move || {
        let mut held: Option<Assertion> = None;
        let mut told: Option<usize> = None;
        loop {
            if shared.stopping.load(Ordering::SeqCst) {
                let _ = std::fs::remove_file(shared.runs.data_dir.join(ACTIVE_FILE));
                return;
            }
            let may_sleep = lock(&shared.core).store.settings().is_ok_and(|s| s.mac_may_sleep);
            let runs = crate::side::running(&shared);
            let next_round = lock(&shared.power.state).next_round_ms;
            let now = SystemClock.now_ms();
            let want = wanted(may_sleep, runs, next_round, now);
            if want && held.is_none() {
                held = Assertion::hold(NAME);
                if held.is_none() {
                    eprintln!("neko-daemon: macOS did not let Neko keep the Mac awake");
                }
            } else if !want && held.take().is_some() {
                // Dropped: released.
            }
            if told != Some(runs) {
                told = Some(runs);
                tell_active(&shared.runs.data_dir, runs);
            }
            let soon = !may_sleep && next_round.is_some_and(|at| at - now <= ROUND_AHEAD_MS);
            let hub = &shared.power;
            let mut st = lock(&hub.state);
            let wait = if held.is_some() || runs > 0 {
                Some(WHILE_HELD)
            } else if soon {
                Some(WHILE_ROUND_SOON)
            } else {
                None
            };
            while !st.dirty && !shared.stopping.load(Ordering::SeqCst) {
                match wait {
                    Some(d) => {
                        let (g, timeout) = hub.wake.wait_timeout(st, d).unwrap_or_else(std::sync::PoisonError::into_inner);
                        st = g;
                        if timeout.timed_out() {
                            break;
                        }
                    }
                    None => st = hub.wake.wait(st).unwrap_or_else(std::sync::PoisonError::into_inner),
                }
            }
            st.dirty = false;
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mac_stays_awake_while_runs_work_or_a_round_is_due_soon_unless_it_may_sleep() {
        let now = 1_000_000_000;
        assert!(wanted(false, 1, None, now), "a run works");
        assert!(!wanted(false, 0, None, now), "nothing works");
        assert!(wanted(false, 0, Some(now + 4 * 60_000), now), "a schedule within five minutes");
        assert!(wanted(false, 0, Some(now - 1_000), now), "a schedule that is due now");
        assert!(!wanted(false, 0, Some(now + 6 * 60_000), now), "a schedule later on");
        assert!(!wanted(true, 3, Some(now), now), "the person let the Mac sleep");
    }
}
