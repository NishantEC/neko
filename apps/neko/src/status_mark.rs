//! The one mark per state (docs/knowledge/design.md, "One mark per state"). Every place that shows a thread's or a kitten's state
//! draws it with [`glyph`], so a state looks the same in the sidebar, the pane, the Briefing, Search, a Cattain's crew and a kitten's
//! card:
//!
//! - **Working:** a small turning ring in the identity teal (a still arc under Reduce Motion).
//! - **Waiting** (on subagents, its crew, the agents above it): a pause glyph in the second ink: it is not busy.
//! - **Queued** (waiting its turn to start): a dashed ring in the second ink.
//! - **Needs you** (a request or a question for the person): an amber filled dot, over everything else.
//! - **Failed:** a red dot.
//! - **Done:** a tick in the second ink.
//! - **Idle** (and stopped, interrupted): nothing; the slot is kept so titles line up. The words say it.
//!
//! Every colour is taken toward its strong ink until it reaches its contrast against the surface it sits on. The mark is hidden
//! from assistive technology: the row's description says the state in words ([`crate::threads::state_words`]).

use neko_protocol::{Task, TaskStatus, ThreadStatus};
use rune::{Color, El, Shadow, col, el};

use crate::ui::base::{Theme, glyph as icon, spinner_in};
use crate::ui::portrait::{DOT_CONTRAST, RING_CONTRAST, seen_on};

/// The slot every row gives its mark, so nothing moves when the state changes.
pub const SLOT: f32 = 16.0;
/// The ring's size.
pub const MARK: f32 = 12.0;
/// How far down the slot the mark is: the title's line, in a 52 point row (a 13/18 title over a 12/16 line, 2 apart).
const TOP: f32 = 9.0;
/// The dots' size at a 12 point mark: lighter than the ring, because a filled disc weighs more than a thin arc.
const DOT: f32 = 8.0;

/// What the mark is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    NeedsYou,
    Failed,
    Working,
    Waiting,
    Queued,
    Done,
    Idle,
}

impl Mark {
    /// Every mark, for the tests and the pictures.
    pub const ALL: [Mark; 7] = [Mark::NeedsYou, Mark::Failed, Mark::Working, Mark::Waiting, Mark::Queued, Mark::Done, Mark::Idle];
}

/// The mark of a thread: Needs you, then Failed, then Working, then Waiting, then none (the order the daemon's statuses follow).
pub fn mark_of(task: &Task) -> Mark {
    if task.needs_you {
        Mark::NeedsYou
    } else {
        match task.thread_status {
            ThreadStatus::Failed => Mark::Failed,
            ThreadStatus::Working => Mark::Working,
            ThreadStatus::Waiting => Mark::Waiting,
            ThreadStatus::Idle => Mark::Idle,
        }
    }
}

/// The mark of a task by its own status (a kitten's card, a crew row): new is queued, a request or a question needs the person.
pub fn mark_of_status(st: TaskStatus) -> Mark {
    match st {
        TaskStatus::New => Mark::Queued,
        TaskStatus::Working => Mark::Working,
        TaskStatus::Waiting => Mark::Waiting,
        TaskStatus::NeedsYou | TaskStatus::Asked => Mark::NeedsYou,
        TaskStatus::Done => Mark::Done,
        TaskStatus::Failed => Mark::Failed,
        TaskStatus::Stopped | TaskStatus::Interrupted => Mark::Idle,
    }
}

/// The colour a state is drawn in on `under`: the dots and ring taken toward their strong ink until they show.
pub fn ink(t: &Theme, mark: Mark, under: Color) -> Option<Color> {
    match mark {
        Mark::NeedsYou => Some(seen_on(t.c.warning.solid, t.c.warning.fg, under, DOT_CONTRAST)),
        Mark::Failed => Some(seen_on(t.c.danger.solid, t.c.danger.fg, under, DOT_CONTRAST)),
        Mark::Working => {
            let id = t.identity();
            Some(seen_on(id.solid, id.fg, under, RING_CONTRAST))
        }
        Mark::Waiting | Mark::Queued | Mark::Done => Some(seen_on(t.ink_muted(), t.ink(), under, RING_CONTRAST)),
        Mark::Idle => None,
    }
}

/// The one drawing of a state, `size` across, on `under` (the surface it sits on). Idle is an empty box of the same size.
pub fn glyph(t: &Theme, mark: Mark, size: f32, under: Color) -> El {
    let slot = el().size(size, size).center().a11y_hidden();
    let Some(c) = ink(t, mark, under) else { return slot };
    let dot = (size * DOT / MARK).min(DOT).round();
    match mark {
        Mark::Working => slot.child(spinner_in(t, size, c, "").a11y_hidden()),
        Mark::Waiting => slot.child(icon(&crate::icons::PAUSE, size, c)),
        Mark::Queued => slot.child(icon(&crate::icons::QUEUED, size, c)),
        Mark::Done => slot.child(icon(&crate::ui::icons::CHECK, size, c)),
        Mark::NeedsYou | Mark::Failed => slot.child(el().size(dot, dot).radius(dot / 2.0).fill(c).box_shadow(Shadow { spread: 1.0, color: under, ..Shadow::default() })),
        Mark::Idle => slot,
    }
}

/// The lead of a line that folds (a run's steps, a report, a brief): no mark, only the room one takes, so the words line up with
/// the steps'; the fold's own chevron says it opens.
pub fn no_lead(t: &Theme) -> El {
    el().size(t.control.icon, t.control.icon).a11y_hidden()
}

/// A thread's mark in its slot, `key` its own key (unique on the page). `under` is the surface the row sits on.
pub fn status_mark(t: &Theme, key: &str, task: &Task, under: Color) -> El {
    // The mark sits on the title's line, not between the two lines: its slot is the row's height with the mark `TOP` down.
    let slot = el().key(key.to_owned()).size(SLOT, SLOT).center().a11y_hidden().child(glyph(t, mark_of(task), MARK, under));
    col().w(SLOT).h_full().child(slot.mt(TOP))
}

/// A thread's mark by itself, centred in a square of `size` (a palette row's lead, which is not 52 points tall): the same drawing as
/// [`status_mark`], nothing in an idle thread's place but the room.
pub fn bare_mark(t: &Theme, key: &str, task: &Task, under: Color, size: f32) -> El {
    el().key(key.to_owned()).size(size, size).center().a11y_hidden().child(glyph(t, mark_of(task), MARK.min(size), under))
}

#[cfg(test)]
mod tests {
    use super::*;
    use neko_protocol::{TaskId, TaskStatus};

    fn task() -> Task {
        Task::blank(TaskId("t".into()), "default", "w", "t", 1, None)
    }

    #[test]
    fn needs_you_leads_then_failed_then_working() {
        let mut t = task();
        assert_eq!(mark_of(&t), Mark::Idle);
        t.thread_status = ThreadStatus::Working;
        t.status = TaskStatus::Working;
        assert_eq!(mark_of(&t), Mark::Working);
        t.thread_status = ThreadStatus::Failed;
        assert_eq!(mark_of(&t), Mark::Failed);
        t.needs_you = true;
        assert_eq!(mark_of(&t), Mark::NeedsYou, "the amber dot replaces the other marks");
        t.needs_you = false;
        t.thread_status = ThreadStatus::Waiting;
        assert_eq!(mark_of(&t), Mark::Waiting, "no run, its subagents work: the pause glyph");
    }

    #[test]
    fn a_question_and_a_request_are_the_amber_dot_and_new_is_queued() {
        assert_eq!(mark_of_status(TaskStatus::Asked), Mark::NeedsYou);
        assert_eq!(mark_of_status(TaskStatus::NeedsYou), Mark::NeedsYou);
        assert_eq!(mark_of_status(TaskStatus::New), Mark::Queued);
        assert_eq!(mark_of_status(TaskStatus::Done), Mark::Done);
        assert_eq!(mark_of_status(TaskStatus::Stopped), Mark::Idle);
    }

    #[test]
    fn every_mark_shows_against_the_panel_in_both_looks() {
        rune_ui_style::fonts::install(crate::ui::FONTS);
        for dark in [false, true] {
            let t = crate::view::theme(dark, false);
            let under = crate::sidebar::panel_bg(&t);
            for mark in Mark::ALL {
                let min = match mark {
                    Mark::NeedsYou | Mark::Failed => DOT_CONTRAST,
                    _ => RING_CONTRAST,
                };
                match ink(&t, mark, under) {
                    Some(c) => assert!(rune_ui_style::contrast(c, under) >= min, "{mark:?} dark={dark}"),
                    None => assert_eq!(mark, Mark::Idle),
                }
            }
        }
    }
}
