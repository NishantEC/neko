//! When the model provider is busy (docs/knowledge/transcript.md, "When the provider is busy"; protocol 42).
//!
//! While Claude Code tries a busy provider again, the thread's live line says so ("Anthropic is busy · trying again (3rd try)"). When
//! its retries run out, the run ends with a quiet card instead of a failed run: that Anthropic was busy, how many times it tried over how
//! long, and two ways on: **Try again** (the same thread, resumed) and **Try again with Sonnet** (or Opus), which sets the model chip
//! first and so follows the chip's own rules. Nothing else is offered. Only the newest run's card has buttons.

use neko_protocol::{Part, PartBody, RetryNote, RunStatus, TaskId, TaskStatus};
use rune::{El, col, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::state::{App, Asked, Book};
use crate::ui::base::{Shape, Theme, glyph};
use crate::ui::button::Button;
use crate::ui::icons;

/// "1st", "2nd", "3rd", "4th", "11th", "22nd".
pub fn ordinal(n: u32) -> String {
    let suffix = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// The live line's words while Claude Code tries again: "Anthropic is busy · trying again (3rd try)".
pub fn live_words(r: &RetryNote) -> String {
    format!("Anthropic is busy \u{b7} trying again ({} try)", ordinal(r.attempt.max(1)))
}

/// Whether the run ended with a card of its own that says why (the busy card, or an error notice with its fix): then the run's closing
/// line does not say "Failed \u{b7} reason" a second time. The header and the row give the reason once; the card gives the details once.
pub fn ended_busy(book: &Book, r: &neko_protocol::Run) -> bool {
    r.status == RunStatus::Failed
        && book.parts.iter().any(|p| {
            p.run.as_ref() == Some(&r.id) && matches!(&p.body, PartBody::Notice { failure: Some(neko_protocol::FailureKind::Busy), .. } | PartBody::Notice { tone: neko_protocol::Tone::Error, .. })
        })
}

/// The card for a notice of a busy provider, or None for any other notice.
pub fn card(s: &App, t: &Theme, book: &Book, p: &Part) -> Option<El> {
    let PartBody::Notice { failure: Some(neko_protocol::FailureKind::Busy), busy, .. } = &p.body else { return None };
    let info = busy.clone().unwrap_or_default();
    // Buttons only on the newest run's card, while the thread rests failed: a later run has moved on.
    let newest = p.run.as_ref().is_some_and(|r| book.runs.last().is_some_and(|l| &l.id == r && l.status != RunStatus::Running));
    let failed = s.tasks.iter().find(|x| x.id == p.task).is_some_and(|x| x.status == TaskStatus::Failed);
    let live = newest && failed;
    let key = crate::task_view::kk(format!("busy-card-{}", p.seq));
    let (title, tried) = (if live { "Anthropic is busy right now" } else { "Anthropic was busy" }, info.tried_words());
    let mut card = col().key(key.clone()).role("group").label(format!("{title}. {tried}")).w_full().px(t.space.at(3.0)).py(t.space.at(2.5)).gap(t.space.at(2.0)).radius(t.radius.lg).round_as(t).border(0.5, t.c.line);
    let head = row()
        .key(format!("{key}-head"))
        .w_full()
        .gap(t.metrics.gap)
        .center_y()
        .child(row().size(t.control.icon, t.control.icon).center().child(glyph(&icons::WARNING, t.control.icon, t.c.warning.fg)))
        .child(text(title).key(format!("{key}-title")).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0).a11y_hidden());
    card = card.child(head).child(text(tried).key(format!("{key}-tried")).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).a11y_hidden());
    if live {
        let (task, other) = (p.task.clone(), info.other_model());
        let (task2, model) = (task.clone(), other.0);
        let again = Button::new(format!("{key}-again"), "Try again").variant(ButtonVariant::Default).size(Size::Sm).on_press(move |s: &mut App| s.try_again(&task, None)).build(t);
        let with = Button::new(format!("{key}-other"), format!("Try again with {}", other.1)).variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.try_again(&task2, Some(model))).build(t);
        card = card.child(row().key(format!("{key}-actions")).w_full().gap(t.space.at(2.0)).center_y().flex_wrap().child(again).child(with));
    }
    Some(crate::turn::settling(card).my(t.space.at(1.0)))
}

impl App {
    /// Try again on a busy provider's card: the thread's own session, resumed with the same words Needs you's Retry sends. With a
    /// model, the thread's model chip is set first, as the chip's menu would, so the choice stays with the thread and the daemon's
    /// rules for choices apply.
    pub fn try_again(&mut self, task: &TaskId, model: Option<&str>) {
        if let Some(m) = model {
            let pick = m.to_owned();
            if self.open.as_ref() == Some(task) {
                self.choose(move |c| c.model = Some(pick));
            } else if let Some(t) = self.tasks.iter().find(|x| &x.id == task) {
                let c = t.choices.clone();
                if let Some(req) = self.send(neko_protocol::Request::SetChoices { task: task.clone(), model: Some(pick), effort: c.effort, access: c.access, recipe: c.recipe }) {
                    self.asked.insert(req, Asked::Choices);
                }
            }
        }
        let words = "Try again.".to_owned();
        if let Some(id) = self.send(neko_protocol::Request::FollowUp { task: task.clone(), words: words.clone(), answering: None, mode: None }) {
            self.track_send(id, task.clone(), words.clone(), None, Vec::new());
            self.asked.insert(id, Asked::FollowUp(task.clone(), words));
            self.at_bottom = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinals_follow_english() {
        let said: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 101, 111].iter().map(|n| ordinal(*n)).collect();
        assert_eq!(said, ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "23rd", "101st", "111th"]);
    }

    #[test]
    fn the_live_line_names_the_retry() {
        assert_eq!(live_words(&RetryNote { attempt: 3, max: 10, delay_ms: 500 }), "Anthropic is busy \u{b7} trying again (3rd try)");
    }
}
