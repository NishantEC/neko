//! Everything in a thread that waits for the person, in the composer's drawer (docs/knowledge/needs-you.md, "The drawer"; a kitten's
//! page, which has no composer, keeps the card above its foot): permission requests, Claude Code's own questions and plan, a question the agent asked with `ask_person` (a kitten's,
//! passed up, included) and the Outbox's drafts, in the order they arrived. A pager says where the person is ("2 of 4", ‹ ›),
//! answering moves to the next one, ⇧⌘. goes to the next ask, across threads when this one has no more.
//!
//! The card is built from the same pieces as Needs you's rows (`ask_card.rs`, `turn::request_card`, `draft_card.rs`), so what is
//! picked or typed in one is there in the other. The thread's transcript keeps the line of every answer.
//!
//! Keys. ⌘↩ is the primary answer (Allow once, Approve, Submit), ⌘⌫ denies a request, Escape on the card says no, as before. Digits 1 to 9
//! pick the numbered answer of a question or a request. Every one of these is read before a text field sees it, so the rule is: **a chord with ⌘
//! never types, so it always works; a bare key (a digit) acts only when no text field has the keyboard**: neither the composer with
//! words in it nor an "Other…" or reply box. An empty composer does not keep a digit from picking. No key ever answers a draft.

use std::rc::Rc;

use neko_protocol::{Decision, Permission, PermissionState, PersonAsk, QuestionAnswer, RunAsk, RunId, Task, TaskId, TaskStatus};
use rune::{El, Key, KeyEvent, Tx, col, el, row, text};
use rune_ui_style::{tabular, weight};

use crate::ask_card::{Frame, answer_of, answers_of, perm_item, question_item};
use crate::state::App;
use crate::ui::agent::{PressTx, icon_button};
use crate::ui::base::{Shape, Theme};
use crate::ui::icons;

/// One ask waiting in the open thread.
#[derive(Clone, Debug)]
pub enum Wait {
    /// An ordinary permission request.
    Request(Permission),
    /// Claude Code's own questions or plan (`AskUserQuestion`, `ExitPlanMode`).
    Ask(Permission),
    /// A step that sends, posts or pays: answered only by the person's own press on Send or Skip.
    Draft(Permission),
    /// A question the agent asked with Neko's `ask_person`, the last words of a run that ended asking.
    Question { run: RunId, ask: RunAsk, since: i64 },
    /// The checks still failed after three tries (`FailureKind::ChecksFailing`, Needs you's item): Try again, or Leave it.
    Checks { item: String, text: String, next: Option<String>, since: i64 },
}

impl Wait {
    /// The item's id, the one Needs you uses (`perm:<id>`, `question:<run>`).
    pub fn item(&self) -> String {
        match self {
            Wait::Request(p) | Wait::Ask(p) | Wait::Draft(p) => perm_item(&p.id),
            Wait::Question { run, .. } => question_item(run),
            Wait::Checks { item, .. } => item.clone(),
        }
    }

    fn since(&self) -> i64 {
        match self {
            Wait::Request(p) | Wait::Ask(p) | Wait::Draft(p) => p.asked_ms,
            Wait::Question { since, .. } | Wait::Checks { since, .. } => *since,
        }
    }

    /// Whether it is a question to answer (a pick or words) rather than a request or a plan: the asks whose answers are kept and sent
    /// together.
    pub fn is_question(&self) -> bool {
        match self {
            Wait::Ask(p) => matches!(p.person, Some(PersonAsk::Questions { .. })),
            Wait::Question { .. } => true,
            Wait::Request(_) | Wait::Draft(_) | Wait::Checks { .. } => false,
        }
    }
}

impl App {
    /// What waits for the person in the open thread, in the order it arrived. Empty when no thread is in view.
    pub fn waits(&self) -> Vec<Wait> {
        if self.settings_open || self.needs_open || self.rounds_open || self.briefing_open || self.project_open.is_some() {
            return Vec::new();
        }
        let (Some(task), Some(book)) = (self.open_task(), self.book()) else { return Vec::new() };
        let mut all: Vec<Wait> = Vec::new();
        for p in book.permissions.values().filter(|p| p.state == PermissionState::Pending && !self.stopping.contains(&p.run) && !self.needs_hidden.contains(&perm_item(&p.id))) {
            all.push(if p.draft.is_some() {
                Wait::Draft(p.clone())
            } else if p.person.is_some() {
                Wait::Ask(p.clone())
            } else {
                Wait::Request(p.clone())
            });
        }
        // The question a run ended on (a kitten's own question, waiting on its parent, is a quiet line in its tab, not an ask here).
        if task.status == TaskStatus::Asked
            && task.subagent.is_none()
            && let Some(run) = book.runs.last()
            && let Some(ask) = run.ask.as_ref().filter(|a| a.to == neko_protocol::AskTo::Person)
            && !self.needs_hidden.contains(&question_item(&run.id))
        {
            all.push(Wait::Question { run: run.id.clone(), ask: ask.clone(), since: run.ended_ms.unwrap_or(run.started_ms) });
        }
        // Checks that failed three times wait in Needs you's list (the daemon's), and are a page of this card too.
        for i in self.visible_needs() {
            if i.task == task.id
                && let neko_protocol::Need::Failure { failure, text, next, .. } = &i.need
                && failure.is_checks()
            {
                all.push(Wait::Checks { item: i.id.clone(), text: text.clone(), next: next.clone(), since: i.since_ms });
            }
        }
        all.sort_by(|a, b| (a.since(), a.item()).cmp(&(b.since(), b.item())));
        all
    }

    /// The page the open thread's card is on: the item it was left on, or where that item stood once it is answered.
    pub fn wait_page(&self, waits: &[Wait]) -> usize {
        let last = waits.len().saturating_sub(1);
        match self.open.as_ref().and_then(|id| self.pager.get(id)) {
            Some((item, at)) => waits.iter().position(|w| &w.item() == item).unwrap_or((*at).min(last)),
            None => 0,
        }
    }

    /// The ask on the card now, its page and how many wait.
    pub fn wait_now(&self) -> Option<(Wait, usize, usize)> {
        let waits = self.waits();
        if waits.is_empty() {
            return None;
        }
        let at = self.wait_page(&waits).min(waits.len() - 1);
        Some((waits[at].clone(), at, waits.len()))
    }

    /// Goes to a page of the open thread's card and says where it is.
    pub fn wait_go(&mut self, to: usize) {
        let waits = self.waits();
        let Some(task) = self.open.clone() else { return };
        let Some(w) = waits.get(to) else { return };
        self.pager.insert(task, (w.item(), to));
        let words = format!("{} of {}. {}", to + 1, waits.len(), self.wait_words(w));
        self.say(words, false);
    }

    /// A page of a thread's card, set without a word said (the pictures of a card on its second page).
    pub fn wait_go_quiet(&mut self, task: &TaskId, to: usize) {
        let waits = self.waits();
        if let Some(w) = waits.get(to) {
            self.pager.insert(task.clone(), (w.item(), to));
        }
    }

    /// ‹ and ›: a page back or on. The ends stop (the buttons are off there).
    pub fn wait_step(&mut self, by: isize) {
        let Some((_, at, len)) = self.wait_now() else { return };
        let to = at as isize + by;
        if (0..len as isize).contains(&to) {
            self.wait_go(to as usize);
        }
    }

    /// ⇧⌘.: the next ask. In this thread when it has one more; else the next thread that needs the person, in Needs you's order (then
    /// the first again). Returns whether anything moved.
    pub fn wait_next(&mut self) -> bool {
        if let Some((_, at, len)) = self.wait_now()
            && at + 1 < len
        {
            self.wait_go(at + 1);
            return true;
        }
        let mut threads: Vec<TaskId> = Vec::new();
        for i in self.visible_needs().into_iter().filter(|i| !i.is_low()) {
            if !i.task.0.is_empty() && !threads.contains(&i.task) {
                threads.push(i.task.clone());
            }
        }
        let here = if self.settings_open || self.needs_open || self.rounds_open || self.briefing_open { None } else { self.open.clone() };
        let target = match here.as_ref().and_then(|h| threads.iter().position(|t| t == h)) {
            Some(i) if threads.len() > 1 => threads[(i + 1) % threads.len()].clone(),
            Some(_) => {
                self.say("Nothing else in your inbox.", false);
                return false;
            }
            None => match threads.first() {
                Some(t) => t.clone(),
                None => {
                    self.say("Nothing in your inbox.", false);
                    return false;
                }
            },
        };
        self.pager.remove(&target);
        self.open_task_id(&target);
        let title = self.tasks.iter().find(|t| t.id == target).map(|t| t.title.clone()).unwrap_or_default();
        self.say(format!("Opened {title}, where something waits for you."), false);
        true
    }

    /// Opening an item from Needs you: the thread, on that item's page.
    pub fn wait_open_item(&mut self, task: &TaskId, item: &str) {
        self.pager.insert(task.clone(), (item.to_owned(), 0));
    }

    /// What an ask says when it is announced: who asks and what, in a short sentence.
    pub fn wait_words(&self, w: &Wait) -> String {
        let who = self.open_task().and_then(Task::subagent_name).unwrap_or_else(|| "The agent".to_owned());
        match w {
            Wait::Request(p) => format!("{who} asks to {}.", crate::keyboard::asks_to(p)),
            Wait::Checks { text, .. } => format!("{text}."),
            Wait::Draft(p) => format!("{who} wants to send this: {}.", p.draft.as_ref().map(|d| neko_protocol::outbox::lead(&d.input, 80)).unwrap_or_default()),
            Wait::Ask(p) => match &p.person {
                Some(PersonAsk::Plan { .. }) => format!("{who} has a plan for you to approve."),
                Some(PersonAsk::Questions { questions }) => format!("{who} asks: {}", questions.first().map(|q| q.question.clone()).unwrap_or_default()),
                None => p.title.clone(),
            },
            Wait::Question { ask, .. } => format!("{who} asks: {}", ask.text),
        }
    }

    /// The key of the card on show, the one that takes the keyboard when it appears (a question does not: its thread is at rest).
    pub fn wait_focus_key(&self) -> Option<String> {
        match self.wait_now()?.0 {
            Wait::Request(p) | Wait::Ask(p) | Wait::Draft(p) => Some(format!("perm-{}", p.id.0)),
            Wait::Question { .. } | Wait::Checks { .. } => None,
        }
    }

    /// What is said when the card on show changes: who asks what, the place among the rest, and the keys.
    pub fn wait_announcement(&self) -> Option<String> {
        let (w, at, len) = self.wait_now()?;
        let keys = match &w {
            Wait::Request(p) if p.destructive => "It cannot be undone: press Allow once or Deny, or Command Delete denies.",
            Wait::Request(_) => "Command Return allows once, Command Delete denies.",
            Wait::Draft(_) => "Send or Skip it with its buttons; no key sends it.",
            Wait::Checks { .. } => "Command Return tries again.",
            Wait::Ask(p) if matches!(p.person, Some(PersonAsk::Plan { .. })) => "Command Return approves.",
            Wait::Ask(_) | Wait::Question { .. } => "Number keys pick an answer, Command Return submits.",
        };
        let place = if len > 1 { format!("Waiting for you, {} of {len}. ", at + 1) } else { String::new() };
        Some(format!("{place}{} {keys}", self.wait_words(&w)))
    }

    /// The words that answer a question the agent asked with `ask_person`, as far as they are given: the pick, or what was typed.
    fn question_words(&self, item: &str, ask: &RunAsk) -> Option<String> {
        let ui = self.ask_ui.get(item);
        let typed = self.needs_replies.get(item).map(|r| r.text.trim().to_owned()).unwrap_or_default();
        let other = ui.is_some_and(|u| u.other_open.contains(&0)) || ask.options.is_empty();
        if other && !typed.is_empty() {
            return Some(typed);
        }
        let i = ui.and_then(|u| u.picks.get(&0)).and_then(|p| p.iter().next().copied())?;
        ask.options.get(i).cloned()
    }

    /// Whether a question has all its answers (so Submit may send it).
    pub fn wait_ready(&self, w: &Wait) -> bool {
        match w {
            Wait::Ask(p) => match &p.person {
                Some(PersonAsk::Questions { questions }) => answers_of(questions, &self.ask_ui.get(&perm_item(&p.id)).cloned().unwrap_or_default()).is_some(),
                _ => false,
            },
            Wait::Question { run, ask, .. } => self.question_words(&question_item(run), ask).is_some(),
            Wait::Request(_) | Wait::Draft(_) | Wait::Checks { .. } => false,
        }
    }

    /// How many questions wait in the open thread: more than one and their answers are kept and sent together.
    pub fn together_count(&self) -> usize {
        self.waits().iter().filter(|w| w.is_question()).count()
    }

    /// Every question waiting has its answer.
    pub fn together_ready(&self) -> bool {
        let waits = self.waits();
        waits.iter().filter(|w| w.is_question()).all(|w| self.wait_ready(w))
    }

    /// An answer picked on a numbered row (a click or a digit). A lone question that takes one answer is answered at once, as a click
    /// has always answered it; otherwise the pick is kept (a multi-select toggles it) and, once a single choice completes the
    /// question, the card moves on to the next question that is not answered. Nothing is sent before Submit.
    pub fn pager_pick(&mut self, item: &str, q: usize, option: usize) {
        let waits = self.waits();
        let together = waits.iter().filter(|w| w.is_question()).count() > 1;
        let Some(w) = waits.iter().find(|w| w.item() == item).cloned() else { return };
        match &w {
            Wait::Ask(p) => {
                let Some(PersonAsk::Questions { questions }) = &p.person else { return };
                let (Some(question), Some(o)) = (questions.get(q), questions.get(q).and_then(|x| x.options.get(option))) else { return };
                if !together && questions.len() == 1 && !question.multi {
                    let one = QuestionAnswer { question: question.question.clone(), answer: o.label.clone() };
                    self.answer_person(item, &p.id, &p.task, Decision::AllowOnce, vec![one], None);
                    self.settle_focus();
                    return;
                }
                self.ask_pick(item, q, option, question.multi);
                if !question.multi {
                    self.advance_after(&w);
                }
            }
            Wait::Question { run, ask, .. } => {
                let Some(words) = ask.options.get(option).cloned() else { return };
                if !together {
                    let task = self.open.clone().unwrap_or(TaskId(String::new()));
                    self.answer_question(item, &task, run, &words);
                    self.settle_focus();
                    return;
                }
                self.ask_pick(item, 0, option, false);
                self.advance_after(&w);
            }
            Wait::Request(_) | Wait::Draft(_) | Wait::Checks { .. } => {}
        }
    }

    /// After a pick completes a question, to the next one that has no answer yet (the pager's page; nothing when all are answered).
    fn advance_after(&mut self, w: &Wait) {
        let waits = self.waits();
        if !self.wait_ready(w) {
            return;
        }
        let now = waits.iter().position(|x| x.item() == w.item()).unwrap_or(0);
        if let Some(i) = waits.iter().enumerate().skip(now + 1).find(|(_, x)| x.is_question() && !self.wait_ready(x)).map(|(i, _)| i) {
            self.wait_go(i);
        }
    }

    /// What an answer from the card leaves behind: Needs you's list is not in view, so the keyboard stays with the thread.
    fn settle_focus(&mut self) {
        self.focus_next = None;
        self.needs_moved = None;
    }

    /// Submit (⌘↩ on a question): every question's answers, together. If one has none yet, the card goes to it instead and says so.
    pub fn pager_submit(&mut self) {
        let waits = self.waits();
        let asks: Vec<&Wait> = waits.iter().filter(|w| w.is_question()).collect();
        if asks.is_empty() {
            return;
        }
        if let Some(i) = waits.iter().position(|w| w.is_question() && !self.wait_ready(w)) {
            self.wait_go(i);
            self.say("Answer this one first. Nothing is sent until every question has its answer.", false);
            return;
        }
        for w in asks {
            let item = w.item();
            match w {
                Wait::Ask(p) => {
                    let Some(PersonAsk::Questions { questions }) = &p.person else { continue };
                    let ui = self.ask_ui.get(&item).cloned().unwrap_or_default();
                    if let Some(answers) = answers_of(questions, &ui) {
                        self.answer_person(&item, &p.id, &p.task, Decision::AllowOnce, answers, None);
                    }
                }
                Wait::Question { run, ask, .. } => {
                    if let Some(words) = self.question_words(&item, ask) {
                        let task = self.open.clone().unwrap_or(TaskId(String::new()));
                        self.answer_question(&item, &task, run, &words);
                    }
                }
                Wait::Request(_) | Wait::Draft(_) | Wait::Checks { .. } => {}
            }
        }
        self.settle_focus();
    }

    /// A digit (0 for the key "1"): picks that numbered answer of the question on show, or opens its "Other…" when the digit is the
    /// one after the last answer. A question with several questions takes the first that has no answer. False when it is not ours.
    pub fn pager_digit(&mut self, n: usize) -> bool {
        let Some((w, _, _)) = self.wait_now() else { return false };
        let item = w.item();
        match &w {
            Wait::Ask(p) => {
                let Some(PersonAsk::Questions { questions }) = &p.person else { return false };
                let ui = self.ask_ui.get(&item).cloned().unwrap_or_default();
                let qi = questions
                    .iter()
                    .enumerate()
                    .position(|(i, q)| answer_of(q, ui.picks.get(&i), ui.others.get(&i).map_or("", |e| e.text.as_str())).is_none())
                    .unwrap_or(questions.len().saturating_sub(1));
                let Some(q) = questions.get(qi) else { return false };
                if n < q.options.len() {
                    self.pager_pick(&item, qi, n);
                    true
                } else if n == q.options.len() {
                    if !ui.other_open.contains(&qi) {
                        self.ask_toggle_other(&item, qi);
                    }
                    true
                } else {
                    false
                }
            }
            Wait::Question { ask, .. } => {
                if n < ask.options.len() {
                    self.pager_pick(&item, 0, n);
                    true
                } else if n == ask.options.len() && !ask.options.is_empty() {
                    self.ask_open_other(&item, 0);
                    true
                } else {
                    false
                }
            }
            // A request's rows are numbered as drawn (`drawer_ask::request_choices`). No bare key allows a step that cannot be undone.
            Wait::Request(p) => {
                let Some(d) = crate::drawer_ask::request_choices(p).get(n).copied() else { return false };
                if p.destructive && d == Decision::AllowOnce {
                    self.say("This step cannot be undone, so no key allows it: press its Allow once row.", false);
                } else {
                    self.decide(&p.id, d);
                }
                true
            }
            Wait::Draft(_) | Wait::Checks { .. } => false,
        }
    }

    /// No text field has the keyboard: the composer holds no words and no box on the card is being typed in.
    pub fn keys_free(&self) -> bool {
        if self.typing_in_composer() || self.confirm.is_some() || self.palette.open {
            return false;
        }
        let Some((w, _, _)) = self.wait_now() else { return false };
        let item = w.item();
        let ui = self.ask_ui.get(&item);
        let in_box = ui.is_some_and(|u| u.others.values().any(|e| e.focused) || u.note.focused || u.draft_fields.values().any(|e| e.focused)) || self.needs_replies.get(&item).is_some_and(|r| r.focused);
        !in_box
    }

    /// ⌘↩ and ⌘⌫ on the card on show. True when the key was taken.
    fn wait_chord(&mut self, w: &Wait, enter: bool) -> bool {
        match (w, enter) {
            // A draft is sent or skipped by the person's own press on its buttons, in every mode: no key does either.
            (Wait::Draft(_), _) => {
                self.say("A draft is sent or skipped with its own buttons. No key does it.", false);
                true
            }
            (Wait::Request(p), false) => {
                self.decide(&p.id, Decision::Deny);
                true
            }
            (Wait::Request(p), true) if p.destructive => {
                self.say("This step cannot be undone, so no key allows it: press its Allow once button.", false);
                true
            }
            (Wait::Request(p), true) => {
                self.decide(&p.id, Decision::AllowOnce);
                true
            }
            (Wait::Ask(p), true) if matches!(p.person, Some(PersonAsk::Plan { .. })) => {
                let item = perm_item(&p.id);
                self.answer_person(&item, &p.id, &p.task, Decision::AllowOnce, Vec::new(), None);
                self.settle_focus();
                true
            }
            (Wait::Ask(_) | Wait::Question { .. }, true) => {
                self.pager_submit();
                true
            }
            // Checks that keep failing: ⌘↩ tries again. Leaving it is a press of its own button, as is every "no" that is not a request's.
            (Wait::Checks { item, .. }, true) => {
                self.answer_checks(item, neko_protocol::checks::ChecksAnswer::TryAgain);
                self.settle_focus();
                true
            }
            // Keep planning and a question have no "no" in a key: ⌘⌫ stays a text field's own.
            (Wait::Ask(_) | Wait::Question { .. } | Wait::Checks { .. }, false) => false,
        }
    }
}

/// The keys of the card above the composer, read before a focused field sees them (`lib.rs`, `global_keys`). `digit` is the digit key
/// (0 for "1") when the key is one.
pub fn keys(s: &mut App, ev: &KeyEvent, tx: &mut Tx, digit: Option<usize>) -> bool {
    let m = ev.mods;
    // ⇧⌘. (the next ask, wherever the person is) is a command of the key table (`keymap.rs`, `neko-next-ask`).
    if m.cmd && !(m.shift || m.alt || m.ctrl) && matches!(ev.key, Key::Enter | Key::Backspace) {
        let Some((w, _, _)) = s.wait_now() else { return false };
        if tx.key_repeat() {
            return true;
        }
        return s.wait_chord(&w, ev.key == Key::Enter);
    }
    if let Some(n) = digit
        && !(m.cmd || m.ctrl || m.alt || m.shift)
        && s.keys_free()
    {
        return s.pager_digit(n);
    }
    false
}

/// The pager: where the person is ("2 of 4"), ‹ › and the key for the next. In a card it is a line of its own at the top; in the
/// drawer (`Frame::Drawer`) it is small and quiet, at the right of the head line.
fn pager_row(t: &Theme, at: usize, len: usize, frame: Frame) -> El {
    let (prev, next): (PressTx<App>, PressTx<App>) = (Rc::new(|s: &mut App, _: &mut Tx| s.wait_step(-1)), Rc::new(|s: &mut App, _: &mut Tx| s.wait_step(1)));
    if frame == Frame::Drawer {
        let step = |key: &str, name: &str, icon: &'static rune::Icon, off: bool, press: PressTx<App>| {
            let mut b = row().key(key.to_owned()).role("button").label(name.to_owned()).help(name.to_owned()).focusable(!off).size(20.0, 20.0).center().radius(6.0).round_as(t).child(crate::ui::base::glyph(icon, 12.0, if off { t.ink_faint().alpha(0.4) } else { t.ink_faint() }));
            if off {
                b = b.disabled(true);
            } else {
                b = b.hover(t.c.hover).on_press_tx(move |s: &mut App, tx: &mut Tx| press(s, tx));
            }
            b
        };
        return row()
            .key("waiting-pager")
            .role("group")
            .label(format!("{} of {len}", at + 1))
            .gap(2.0)
            .center_y()
            .child(step("waiting-prev", "Previous ask", &icons::CHEVRON_LEFT, at == 0, prev))
            .child(text(format!("{} of {len}", at + 1)).key("waiting-place").font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden())
            .child(step("waiting-next", "Next ask", &icons::CHEVRON_RIGHT, at + 1 == len, next))
            .child(el().w(6.0))
            .child(crate::ui::kbd::Kbd::new("waiting-keys", "⇧⌘.").build(t).a11y_hidden());
    }
    row()
        .key("waiting-pager")
        .role("group")
        .label(format!("{} of {len}", at + 1))
        .w_full()
        .gap(t.space.at(1.0))
        .center_y()
        .child(text(format!("{} of {len}", at + 1)).key("waiting-place").font(tabular(weight(t.ty.sm, t.ty.medium))).color(t.ink_muted()).a11y_hidden())
        .child(icon_button(t, "waiting-prev", "Previous ask", &icons::CHEVRON_LEFT, None, at == 0, Some(prev)))
        .child(icon_button(t, "waiting-next", "Next ask", &icons::CHEVRON_RIGHT, None, at + 1 == len, Some(next)))
        .child(el().grow(1.0))
        .child(text("Next").key("waiting-keys-label").font(t.ty.xs).color(t.ink_faint()).a11y_hidden())
        .child(crate::ui::kbd::Kbd::new("waiting-keys", "⇧⌘.").build(t).a11y_hidden())
}

/// Checks that still failed after three tries: what fails in the daemon's words, Try again (⌘↩) and Leave it.
fn checks_card(t: &Theme, item: &str, text: &str, next: Option<&str>, pager: Option<El>, frame: Frame) -> El {
    let key = crate::state::need_key(item);
    let mut body = col().w_full().gap(t.space.at(3.0));
    if let Some(n) = next {
        body = body.child(crate::ui::agent::pre(t, &format!("{key}-failing"), n, t.ink_muted(), 160.0));
    }
    let (a, b) = (item.to_owned(), item.to_owned());
    let again = crate::controls::Control::<App>::new(format!("{key}-checks-again"), "Try again").keys("⌘↩").variant(rune_ui_style::ButtonVariant::Default).on_press(move |s: &mut App| {
        s.answer_checks(&a, neko_protocol::checks::ChecksAnswer::TryAgain);
        s.settle_focus();
    });
    let leave = crate::controls::Control::<App>::new(format!("{key}-checks-leave"), "Leave it").variant(rune_ui_style::ButtonVariant::Secondary).on_press(move |s: &mut App| {
        s.answer_checks(&b, neko_protocol::checks::ChecksAnswer::Leave);
        s.settle_focus();
    });
    body = body.child(row().key(format!("{key}-answers")).w_full().gap(t.space.at(2.0)).center_y().child(again.build(t)).child(leave.build(t)));
    let head = crate::ask_card::DrawerHead { icon: &icons::CIRCLE_X, kind: "Checks still fail".to_owned(), red: false, title: text.to_owned(), under: None };
    crate::ask_card::paged_card(t, frame, "waiting-checks", text, None, text.to_owned(), body, pager, &head)
}

/// The tallest the ask grows before it scrolls.
const CARD_MAX: f32 = 340.0;

/// The tallest the drawer's ask grows: over half the window, so the answers and the reason stay in sight.
fn drawer_max() -> f32 {
    (crate::sidebar_lab::HEIGHT.with(std::cell::Cell::get) * 0.55).clamp(300.0, 460.0)
}

/// The ask on show, with its pager when more than one waits: in the composer's drawer, or (`Frame::Card`) as the card above a
/// kitten's foot. None when nothing waits.
pub fn card(s: &App, t: &Theme, task: &Task, frame: Frame) -> Option<El> {
    let waits = s.waits();
    if waits.is_empty() {
        return None;
    }
    let len = waits.len();
    let at = s.wait_page(&waits).min(len - 1);
    let together = waits.iter().filter(|w| w.is_question()).count() > 1;
    let pager = (len > 1).then(|| pager_row(t, at, len, frame));
    let who = task.subagent_name().unwrap_or_else(|| "Claude".to_owned());
    let inner = match &waits[at] {
        Wait::Checks { item, text, next, .. } => checks_card(t, item, text, next.as_deref(), pager, frame),
        Wait::Request(p) | Wait::Ask(p) | Wait::Draft(p) => crate::turn::request_card(s, t, p, &who, s.typing_in_composer(), pager, Some(together), frame),
        Wait::Question { run, .. } => {
            let run = s.book()?.runs.iter().find(|r| &r.id == run)?;
            crate::subagents_view::question_card(s, t, task, run, pager, together, frame)?
        }
    };
    let label = if len > 1 { format!("Waiting for you, {} of {len}", at + 1) } else { "Waiting for you".to_owned() };
    // A tall ask (a plan, several questions) scrolls inside its own height, so the conversation above it keeps room.
    Some(col().key("waiting").role("region").label(label).w_full().max_h(if frame == Frame::Drawer { drawer_max() } else { CARD_MAX }).scroll(rune::ScrollSpec { stick_bottom: false }).child(inner))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_label_ending_in_recommended_is_tagged_and_shown_without_it() {
        assert_eq!(crate::ask_card::recommended("Use Postgres (Recommended)"), ("Use Postgres".to_owned(), true));
        assert_eq!(crate::ask_card::recommended("Use Postgres (recommended)"), ("Use Postgres".to_owned(), true));
        assert_eq!(crate::ask_card::recommended("Use SQLite"), ("Use SQLite".to_owned(), false));
        assert_eq!(crate::ask_card::recommended("(Recommended)"), ("(Recommended)".to_owned(), false), "a label of only the tag is left alone");
    }
}
