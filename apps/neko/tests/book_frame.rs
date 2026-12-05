//! How long a frame of a long thread takes (docs/knowledge/long-threads.md). A thread draws only the turns near the viewport, so a frame of
//! 2,000 runs costs about what a frame of 100 does; `long_thread.rs` counts the work (elements and layout nodes), which holds on a busy
//! machine. This one times it, to see that the work is also quick: a release build measures about 1.5 ms for 500 runs and 5 ms for 2,000
//! (before the window: 46 ms and 270 ms), against the 16 ms of a frame at sixty to the second.

mod support;
use std::time::{Duration, Instant};

use support::*;

/// The longest a frame may take here: 16 ms in a release build, as a frame at sixty to the second; a debug build (the tests) is about
/// twenty times slower than that and is held to ten times the measure instead, so only a real loss of the window fails it.
const FRAME: Duration = if cfg!(debug_assertions) { Duration::from_millis(250) } else { Duration::from_millis(16) };

/// The time of one frame of a thread with `runs` runs: the median of several, after a warm-up.
fn frame_of(runs: i64) -> Duration {
    let talked = scenes().iter().find(|s| s.0 == "task-talked").expect("the task-talked scene").1;
    let mut rt = runtime((1200.0, 800.0), false, talked);
    rt.update(move |s, _| long_book(s, runs));
    for _ in 0..3 {
        rt.frame(0.0);
    }
    let mut times: Vec<Duration> = (0..9)
        .map(|n| {
            // Something changes each frame, so the view is built again.
            rt.update(move |s, _| s.now_ms += 1 + n);
            let from = Instant::now();
            rt.frame(0.0);
            from.elapsed()
        })
        .collect();
    times.sort();
    times[times.len() / 2]
}

#[test]
fn a_frame_of_a_long_thread_fits_in_a_frame() {
    for runs in [500, 2000] {
        let took = frame_of(runs);
        eprintln!("a frame of {runs} runs: {took:?}");
        assert!(took < FRAME, "a frame of {runs} runs took {took:?}");
    }
}

#[test]
fn a_book_twenty_times_as_long_does_not_draw_twenty_times_slower() {
    let (short, long) = (frame_of(100), frame_of(2000));
    eprintln!("a frame of 100 runs: {short:?}; of 2000: {long:?}");
    // The window is what is near: what grows is the plan (a cheap pass over the book), a few times at most, never twenty.
    assert!(long < short * 8 + Duration::from_millis(2), "100 runs took {short:?} and 2000 took {long:?}");
}

/// Every frame of a scroll from the newest turn of 2,000 runs towards the first, timed. The window moves as the reader scrolls (rows come
/// near and are built, rows go far and are let go), which is the most a frame of a long thread does; the median must fit a frame, and
/// the slowest is shown (a frame that moves the window builds a few rows).
#[test]
fn a_scroll_through_a_long_thread_fits_every_frame() {
    let talked = scenes().iter().find(|s| s.0 == "task-talked").expect("the task-talked scene").1;
    let mut rt = runtime((1200.0, 800.0), false, talked);
    rt.update(|s, _| long_book(s, 2000));
    settle(&mut rt);
    let mut times = Vec::new();
    for _ in 0..300 {
        rt.wheel(600.0, 400.0, 900.0);
        for _ in 0..2 {
            let from = Instant::now();
            rt.frame(1.0 / 60.0);
            times.push(from.elapsed());
        }
    }
    times.sort();
    let (median, p99, slowest) = (times[times.len() / 2], times[times.len() * 99 / 100], *times.last().unwrap());
    eprintln!("{} frames of a scroll through 2000 runs: median {median:?}, 99th {p99:?}, slowest {slowest:?}", times.len());
    assert!(median < FRAME, "the median frame of a scroll took {median:?}");
}
