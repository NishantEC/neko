//! Where the time goes from process start to the first frame (docs/knowledge/app-shell.md, "Launch speed"). With `NEKO_TRACE_START=1`
//! each mark prints one line to stderr: the milliseconds since the process began (`main`), and since the mark before. Without it a mark is
//! one relaxed load and nothing else, so the marks stay in the code.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static START: OnceLock<Instant> = OnceLock::new();
static LAST_US: AtomicU64 = AtomicU64::new(0);
static ON: OnceLock<bool> = OnceLock::new();

fn on() -> bool {
    *ON.get_or_init(|| std::env::var_os("NEKO_TRACE_START").is_some_and(|v| !v.is_empty() && v != "0"))
}

/// Starts the clock (first thing in `main`).
pub fn begin() {
    START.get_or_init(Instant::now);
}

/// Says that `what` has been reached.
pub fn mark(what: &str) {
    if !on() {
        return;
    }
    let start = START.get_or_init(Instant::now);
    let now = start.elapsed().as_micros() as u64;
    let before = LAST_US.swap(now, Ordering::Relaxed);
    let epoch_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    eprintln!("start-trace {:>8.1} ms  (+{:>7.1})  {what}  [epoch {epoch_ms}]", now as f64 / 1000.0, now.saturating_sub(before) as f64 / 1000.0);
}

/// Says that the first frame has been built, once.
pub fn first_frame() {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if on() && !DONE.swap(true, Ordering::Relaxed) {
        mark("first view built");
    }
}
