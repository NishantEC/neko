//! A long conversation draws in time that grows with its runs (docs/knowledge/app-shell.md): a thread with five hundred runs is drawn with work that grows
//! with the runs, not with their square (what undo offers each run was worked out for all of them, once per run drawn, and each part
//! searched every run for its own).

mod support;
use std::time::{Duration, Instant};

use neko_app::state::App;
use neko_protocol::{Changes, Part, PartBody, PartId, RunId, RunUndo, ToolState, UndoState};
use support::*;

const RUNS: i64 = 500;

/// The longest a frame of five hundred runs may take here. The goal is sixteen milliseconds (a frame at sixty to the second); it is not
/// met: the whole conversation is built, laid out and painted every frame (nothing of it is left out for being off screen), which
/// measured about 65 ms in a release build and 0.4 to 0.6 s in a debug one (the tests), on a busy machine. The bounds are about twice
/// and three times those. What this holds is that a long thread is drawn in time that grows with its runs, not with their square
/// (`a_book_five_times_as_long_does_not_draw_twenty_five_times_slower`), and does not get worse than measured.
const FRAME: Duration = if cfg!(debug_assertions) { Duration::from_millis(1500) } else { Duration::from_millis(150) };

fn long_book(s: &mut App, runs: i64) {
    let id = s.open.clone().expect("a scene with a thread open");
    let now = s.now_ms;
    let book = s.books.get_mut(&id).expect("its book");
    let template = book.runs[0].clone();
    book.runs.clear();
    book.parts.clear();
    let t0 = now - runs * 120_000;
    let mut seq = 0;
    for i in 0..runs {
        let at = t0 + i * 120_000;
        let run_id = RunId(format!("run_{i}"));
        let mut run = template.clone();
        run.id = run_id.clone();
        run.started_ms = at;
        run.ended_ms = Some(at + 60_000);
        run.undo = Some(RunUndo { state: UndoState::Applied, why: None, changes: Some(Changes { files: 2, added: 9, removed: 3, generated: 0 }), commits: 0, committed: false, head: None });
        run.changes = Some(Changes { files: 2, added: 9, removed: 3, generated: 0 });
        book.runs.push(run);
        let bodies = [
            PartBody::Person { text: format!("Step {i}: tidy the notes.") },
            PartBody::Thinking { text: "Looking at the notes first.".into(), done: true },
            PartBody::Tool { call: format!("call_{i}"), name: "Read".into(), summary: "notes.md".into(), input: "{}".into(), output: Some("# Notes".into()), state: ToolState::Done, exit: None },
            PartBody::Agent { text: format!("Tidied the notes of step {i}."), done: true },
        ];
        for (k, body) in bodies.into_iter().enumerate() {
            seq += 1;
            let at_ms = at + k as i64 * 10_000;
            book.parts.push(Part { id: PartId(format!("part_{i}_{k}")), task: id.clone(), run: Some(run_id.clone()), seq, at_ms, ended_ms: Some(at_ms + 1000), body });
        }
    }
}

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
fn a_thread_with_five_hundred_runs_draws_within_the_bound_measured() {
    let took = frame_of(RUNS);
    eprintln!("a frame of {RUNS} runs: {took:?}");
    assert!(took < FRAME, "a frame of {RUNS} runs took {took:?}");
}

#[test]
fn a_book_five_times_as_long_does_not_draw_twenty_five_times_slower() {
    let (short, long) = (frame_of(100), frame_of(500));
    eprintln!("a frame of 100 runs: {short:?}; of 500: {long:?}");
    // Linear is five times; quadratic is twenty-five. Twelve leaves room for a busy machine and for what is not linear on purpose.
    assert!(long < short * 12 + Duration::from_millis(2), "100 runs took {short:?} and 500 took {long:?}");
}
