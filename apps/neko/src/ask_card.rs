//! The cards that put a question to the person (docs/knowledge/needs-you.md, "The cards"): a question the agent asked with
//! `ask_person` (a button for each answer it offered, and "Other…"), Claude Code's own questions (`AskUserQuestion`: a pick for each
//! answer, one or several questions, one or many picks) and its plan (`ExitPlanMode`: Approve, or Keep planning with a note).
//!
//! One component each, used twice: in Needs you, and inline in the thread where the question waits. Both draw the same elements
//! with the same keys and answer through the same requests, so what is typed or picked in one is there in the other.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use neko_protocol::{AskQuestion, Decision, Permission, PermissionId, QuestionAnswer, Request, RunId, TaskId};
use rune::{El, TextEdit, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::needs_view::answer;
use crate::state::{App, Asked, need_key};
use crate::ui::base::{Shape, Theme};
use crate::ui::button::Button;
use crate::ui::input::Input;
use crate::ui::response::Response;
use crate::view::{COLUMN, raised};

/// What is picked and typed on one card, kept by the card's item id (`perm:<id>`, `question:<run>`).
#[derive(Clone, Debug, Default)]
pub struct AskUi {
    /// The questions whose "Other…" box is showing (an `ask_person` question is question 0).
    pub other_open: HashSet<usize>,
    /// The options picked, by question, as indexes.
    pub picks: HashMap<usize, BTreeSet<usize>>,
    /// What was typed under "Other…", by question.
    pub others: HashMap<usize, TextEdit>,
    /// "Keep planning…" is open: its note box shows.
    pub keep: bool,
    /// The note for "Keep planning…".
    pub note: TextEdit,
    /// A draft card (the Outbox, `draft_card.rs`): its fields are boxes the person edits, by field key.
    pub draft_edit: bool,
    pub draft_fields: HashMap<String, TextEdit>,
}

/// The words with a capital first letter.
pub fn first_upper(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// The item id of a pending request.
pub fn perm_item(id: &PermissionId) -> String {
    format!("perm:{}", id.0)
}

/// The item id of a run's question.
pub fn question_item(run: &RunId) -> String {
    format!("question:{}", run.0)
}

/// The words of what an answer is: the pick, or what was typed; a multi-select's picks joined with ", " and what was typed after them.
/// None while the question has no answer yet.
pub fn answer_of(q: &AskQuestion, picks: Option<&BTreeSet<usize>>, typed: &str) -> Option<String> {
    let typed = typed.trim();
    let picked: Vec<&str> = picks.map(|p| p.iter().filter_map(|i| q.options.get(*i).map(|o| o.label.as_str())).collect()).unwrap_or_default();
    if q.multi {
        let mut all: Vec<&str> = picked;
        if !typed.is_empty() {
            all.push(typed);
        }
        (!all.is_empty()).then(|| all.join(", "))
    } else if !typed.is_empty() {
        Some(typed.to_owned())
    } else {
        picked.first().map(|p| (*p).to_owned())
    }
}

/// Every question's answer, or None while one has none.
pub fn answers_of(questions: &[AskQuestion], ui: &AskUi) -> Option<Vec<QuestionAnswer>> {
    questions.iter().enumerate().map(|(i, q)| answer_of(q, ui.picks.get(&i), ui.others.get(&i).map_or("", |e| e.text.as_str())).map(|a| QuestionAnswer { question: q.question.clone(), answer: a })).collect()
}

/// Whether the questions need a Send button: a click answers only a lone question with one answer to pick and no box open.
pub fn needs_send(questions: &[AskQuestion], ui: &AskUi) -> bool {
    questions.len() != 1 || questions[0].multi || questions[0].options.is_empty() || !ui.other_open.is_empty()
}

impl App {
    pub(crate) fn ask_ui_mut(&mut self, item: &str) -> &mut AskUi {
        self.ask_ui.entry(item.to_owned()).or_default()
    }

    /// "Other…" on a question: shows its box (and gives it the keyboard), or hides it.
    pub fn ask_toggle_other(&mut self, item: &str, q: usize) {
        let ui = self.ask_ui_mut(item);
        if !ui.other_open.remove(&q) {
            ui.other_open.insert(q);
            ui.others.entry(q).or_default().focused = true;
        }
    }

    /// The box under "Other…" shows (Return on a question with answers to pick).
    pub fn ask_open_other(&mut self, item: &str, q: usize) {
        let ui = self.ask_ui_mut(item);
        ui.other_open.insert(q);
        ui.others.entry(q).or_default().focused = true;
        self.need_reply_mut(item).focused = true;
    }

    /// An option picked: a multi-select toggles it, a single choice replaces the pick (and drops what was typed).
    pub fn ask_pick(&mut self, item: &str, q: usize, option: usize, multi: bool) {
        let ui = self.ask_ui_mut(item);
        let picks = ui.picks.entry(q).or_default();
        if multi {
            if !picks.remove(&option) {
                picks.insert(option);
            }
        } else {
            picks.clear();
            picks.insert(option);
            ui.others.remove(&q);
            ui.other_open.remove(&q);
        }
    }

    /// The box under a question's "Other…".
    pub fn ask_text_mut(&mut self, item: &str, q: usize) -> &mut TextEdit {
        self.ask_ui_mut(item).others.entry(q).or_default()
    }

    /// "Keep planning…" on a plan: shows its note box, or hides it.
    pub fn ask_toggle_keep(&mut self, item: &str) {
        let ui = self.ask_ui_mut(item);
        ui.keep = !ui.keep;
        if ui.keep {
            ui.note.focused = true;
        }
    }

    /// The note under "Keep planning…".
    pub fn ask_note_mut(&mut self, item: &str) -> &mut TextEdit {
        &mut self.ask_ui_mut(item).note
    }

    /// An answer to a question the agent asked: a follow-up that names the run (refused if it was answered already). The card goes
    /// at once, as an answered request does.
    pub fn answer_question(&mut self, item: &str, task: &TaskId, run: &RunId, words: &str) {
        if words.trim().is_empty() {
            return;
        }
        if let Some(id) = self.send(Request::FollowUp { task: task.clone(), words: words.to_owned(), answering: Some(run.clone()), mode: None }) {
            self.asked.insert(id, Asked::Answer { item: item.to_owned(), task: task.clone(), from_notification: false });
            self.needs_replies.remove(item);
            self.ask_ui.remove(item);
            self.answered(item);
        }
    }

    /// Return or Send in a question's box.
    pub fn answer_question_typed(&mut self, item: &str, task: &TaskId, run: &RunId) {
        let words = self.needs_replies.get(item).map(|r| r.text.clone()).unwrap_or_default();
        self.answer_question(item, task, run, &words);
    }

    /// An answer to Claude Code's own question or plan: the request that answers a permission, with what the person picked or wrote.
    pub fn answer_person(&mut self, item: &str, permission: &PermissionId, task: &TaskId, decision: Decision, answers: Vec<QuestionAnswer>, note: Option<String>) {
        if let Some(id) = self.send(Request::AnswerPermission { permission: permission.clone(), decision, answers, note }) {
            self.asked.insert(id, Asked::Answer { item: item.to_owned(), task: task.clone(), from_notification: false });
            self.ask_ui.remove(item);
            self.answered(item);
        }
    }

    /// Send on a card of questions: every question has its answer.
    pub fn send_questions(&mut self, item: &str, permission: &PermissionId, task: &TaskId, questions: &[AskQuestion]) {
        let ui = self.ask_ui.get(item).cloned().unwrap_or_default();
        if let Some(answers) = answers_of(questions, &ui) {
            self.answer_person(item, permission, task, Decision::AllowOnce, answers, None);
        }
    }

    /// Send under "Keep planning…": the plan goes back with the person's words.
    pub fn send_keep_planning(&mut self, item: &str, permission: &PermissionId, task: &TaskId) {
        let note = self.ask_ui.get(item).map(|u| u.note.text.trim().to_owned()).unwrap_or_default();
        if !note.is_empty() {
            self.answer_person(item, permission, task, Decision::Deny, Vec::new(), Some(note));
        }
    }

    /// Retry on a card for a thread that stopped unexpectedly: the same follow-up the person would type.
    pub fn retry_need(&mut self, item: &str) {
        let Some(task) = self.needs.iter().find(|i| i.id == item).map(|i| i.task.clone()) else { return };
        if let Some(id) = self.send(Request::FollowUp { task: task.clone(), words: "Try again.".into(), answering: None, mode: None }) {
            self.asked.insert(id, Asked::Answer { item: item.to_owned(), task, from_notification: false });
            self.answered(item);
        }
    }

    /// Start on a card of draft kittens: each of the thread's drafts starts.
    pub fn start_drafts_need(&mut self, item: &str) {
        let Some(task) = self.needs.iter().find(|i| i.id == item).map(|i| i.task.clone()) else { return };
        let drafts: Vec<TaskId> = self.draft_subagents(&task).iter().map(|t| t.id.clone()).collect();
        for id in &drafts {
            self.start_draft(id);
        }
        if !drafts.is_empty() {
            self.answered(item);
        }
    }

    /// Escape in the open thread must not answer a plan or a question for the person: those are answered with words.
    pub fn pending_person_ask(&self) -> bool {
        let Some(id) = self.pending_request() else { return false };
        // A draft is the person's to send or skip with its own buttons: Escape and ⌘↩ never answer it either.
        self.book().is_some_and(|b| b.permissions.get(&id).is_some_and(|p| p.person.is_some() || p.draft.is_some()))
    }
}

pub(crate) fn selected_button(t: &Theme, key: String, words: &str, on: bool, f: impl Fn(&mut App) + 'static) -> El {
    let f = Rc::new(f);
    let g = f.clone();
    let b = Button::<App>::new(key, words).variant(if on { ButtonVariant::Default } else { ButtonVariant::Secondary }).size(Size::Sm).selected(on).on_press(move |s: &mut App| g(s)).build(t);
    row().on_key(move |s: &mut App, k: &rune::KeyEvent, _: &mut rune::Tx| crate::ui::agent::return_presses(k, || f(s))).child(b)
}

/// A line with a box for the person's own words, and Send beside it.
fn typed_row(t: &Theme, key: &str, edit: &TextEdit, name: String, placeholder: &str, access: impl Fn(&mut App) -> &mut TextEdit + Clone + 'static, send: impl Fn(&mut App) + Clone + 'static) -> El {
    let s2 = send.clone();
    let field = Input::new(format!("{key}-reply"), edit, access).name(name).placeholder(placeholder.to_owned()).on_submit(move |s: &mut App| s2(s)).build(t);
    let empty = edit.text.trim().is_empty();
    row().w_full().gap(t.space.at(2.0)).center_y().child(row().grow(1.0).min_w(200.0).child(field)).child(Button::<App>::new(format!("{key}-send"), "Send").size(Size::Sm).disabled(empty).on_press(move |s: &mut App| send(s)).build(t))
}

/// The answers of a question the agent asked: a button for each answer it offered, "Other…" for the person's own words, or only the
/// box when it offered none. `open` goes at the end of the controls (Needs you's "Open thread"), none inline.
#[allow(clippy::too_many_arguments)]
pub fn question_answers(s: &App, t: &Theme, item: &str, task: &TaskId, run: &RunId, title: &str, options: &[String], open: Option<El>) -> El {
    let key = need_key(item);
    let other = s.ask_ui.get(item).is_some_and(|u| u.other_open.contains(&0));
    let mut c = col().key(format!("{key}-ask")).w_full().gap(t.space.at(2.5));
    let reply = s.needs_replies.get(item).cloned().unwrap_or_default();
    let (a, b) = (item.to_owned(), item.to_owned());
    let (task, run) = (task.clone(), run.clone());
    let (task2, run2) = (task.clone(), run.clone());
    if options.is_empty() {
        let (a2, b2) = (a.clone(), b.clone());
        let mut line = typed_row(t, &key, &reply, format!("Answer to {title}"), "Answer the question", move |s: &mut App| s.need_reply_mut(&a2), move |s: &mut App| s.answer_question_typed(&b2, &task2, &run2));
        if let Some(o) = open {
            line = line.child(o);
        }
        return c.child(line);
    }
    let mut choices = row().key(format!("{key}-options")).w_full().gap(t.space.at(2.0)).flex_wrap();
    for (i, o) in options.iter().enumerate() {
        let (id, task, run, words) = (item.to_owned(), task.clone(), run.clone(), o.clone());
        choices = choices.child(answer(t, format!("{key}-option-{i}"), o, ButtonVariant::Secondary, true, move |s: &mut App| s.answer_question(&id, &task, &run, &words)));
    }
    let id = item.to_owned();
    choices = choices.child(selected_button(t, format!("{key}-other"), "Other…", other, move |s: &mut App| {
        if s.ask_ui.get(&id).is_some_and(|u| u.other_open.contains(&0)) {
            s.ask_toggle_other(&id, 0);
        } else {
            s.ask_open_other(&id, 0);
        }
    }));
    c = c.child(choices);
    if other {
        c = c.child(typed_row(t, &key, &reply, format!("Answer to {title}"), "Your answer", move |s: &mut App| s.need_reply_mut(&a), move |s: &mut App| s.answer_question_typed(&b, &task2, &run2)));
    }
    if let Some(o) = open {
        c = c.child(row().w_full().child(el().grow(1.0)).child(o));
    }
    c
}

/// The answers of Claude Code's own questions: each question with its header, its words and a pick for each answer (its description
/// under it), "Other…" for the person's own words; Send when the answer is more than one click.
pub fn askq_answers(s: &App, t: &Theme, item: &str, perm: &Permission, questions: &[AskQuestion], open: Option<El>) -> El {
    let key = need_key(item);
    let ui = s.ask_ui.get(item).cloned().unwrap_or_default();
    let send = needs_send(questions, &ui);
    let one_click = !send;
    let mut c = col().key(format!("{key}-ask")).w_full().gap(t.space.at(4.0));
    for (qi, q) in questions.iter().enumerate() {
        let qkey = format!("{key}-q{qi}");
        let mut block = col().key(qkey.clone()).w_full().gap(t.space.at(2.0));
        if !q.header.is_empty() {
            block = block.child(text(q.header.clone()).key(format!("{qkey}-header")).font(weight(t.ty.xs, t.ty.medium)).color(t.ink_faint()).truncate().min_w(0.0));
        }
        block = block.child(text(q.question.clone()).key(format!("{qkey}-question")).font(t.ty.md).color(t.ink()).wrap().min_w(0.0).selectable(true));
        let picked = ui.picks.get(&qi);
        let mut options = col().key(format!("{qkey}-options")).w_full().gap(t.space.at(2.0));
        for (oi, o) in q.options.iter().enumerate() {
            let on = picked.is_some_and(|p| p.contains(&oi));
            let (id, pid, task, multi) = (item.to_owned(), perm.id.clone(), perm.task.clone(), q.multi);
            let answer_now = QuestionAnswer { question: q.question.clone(), answer: o.label.clone() };
            let b = if one_click {
                selected_button(t, format!("{qkey}-option-{oi}"), &o.label, false, move |s: &mut App| s.answer_person(&id, &pid, &task, Decision::AllowOnce, vec![answer_now.clone()], None))
            } else {
                selected_button(t, format!("{qkey}-option-{oi}"), &o.label, on, move |s: &mut App| s.ask_pick(&id, qi, oi, multi))
            };
            // The answer, and what it means beside it in the second ink.
            let mut line = row().w_full().gap(t.space.at(3.0)).center_y().child(b);
            if !o.description.is_empty() {
                line = line.child(text(o.description.clone()).key(format!("{qkey}-option-{oi}-help")).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).shrink());
            }
            options = options.child(line);
        }
        let id = item.to_owned();
        let other_on = ui.other_open.contains(&qi);
        options = options.child(row().child(selected_button(t, format!("{qkey}-other"), "Other…", other_on, move |s: &mut App| s.ask_toggle_other(&id, qi))));
        block = block.child(options);
        if other_on {
            let edit = ui.others.get(&qi).cloned().unwrap_or_default();
            let id = item.to_owned();
            let field = Input::new(format!("{qkey}-other-reply"), &edit, move |s: &mut App| s.ask_text_mut(&id, qi)).name(format!("Your answer to {}", q.question)).placeholder("Your answer").build(t);
            block = block.child(row().w_full().child(field));
        }
        c = c.child(block);
    }
    let mut controls = row().key(format!("{key}-answers")).w_full().gap(t.space.at(2.0)).center_y().flex_wrap();
    if send {
        let (id, pid, task, qs) = (item.to_owned(), perm.id.clone(), perm.task.clone(), questions.to_vec());
        let ready = answers_of(questions, &ui).is_some();
        controls = controls.child(Button::<App>::new(format!("{key}-send"), "Send").size(Size::Sm).disabled(!ready).on_press(move |s: &mut App| s.send_questions(&id, &pid, &task, &qs)).build(t));
    }
    controls = controls.child(el().grow(1.0));
    if let Some(o) = open {
        controls = controls.child(o);
    }
    c.child(controls)
}

/// The plan, as Markdown, and its answers: Approve (the default), or "Keep planning…" with a note for the agent. No "Always".
pub fn plan_answers(s: &App, t: &Theme, item: &str, perm: &Permission, plan: &str, open: Option<El>) -> El {
    let key = need_key(item);
    let ui = s.ask_ui.get(item).cloned().unwrap_or_default();
    let mut c = col().key(format!("{key}-ask")).w_full().gap(t.space.at(3.0));
    c = c.child(el().key(format!("{key}-plan")).w_full().child(Response::new(format!("{key}-plan-text"), plan.to_owned()).selectable(true).column(COLUMN).build(t)));
    let (a, pa, ta) = (item.to_owned(), perm.id.clone(), perm.task.clone());
    let id = item.to_owned();
    let mut controls = row().key(format!("{key}-answers")).w_full().gap(t.space.at(2.0)).center_y().flex_wrap();
    controls = controls.child(answer(t, format!("{key}-approve"), "Approve", ButtonVariant::Default, true, move |s: &mut App| s.answer_person(&a, &pa, &ta, Decision::AllowOnce, Vec::new(), None)));
    controls = controls.child(selected_button(t, format!("{key}-keep"), "Keep planning…", ui.keep, move |s: &mut App| s.ask_toggle_keep(&id)));
    controls = controls.child(el().grow(1.0));
    if let Some(o) = open {
        controls = controls.child(o);
    }
    c = c.child(controls);
    if ui.keep {
        let (a, pa, ta) = (item.to_owned(), perm.id.clone(), perm.task.clone());
        let (b, pb, tb) = (item.to_owned(), perm.id.clone(), perm.task.clone());
        let id = item.to_owned();
        let field = Input::new(format!("{key}-note-reply"), &ui.note, move |s: &mut App| s.ask_note_mut(&id)).name("What should change?").placeholder("What should change?").on_submit(move |s: &mut App| s.send_keep_planning(&a, &pa, &ta)).build(t);
        let empty = ui.note.text.trim().is_empty();
        c = c.child(row().w_full().gap(t.space.at(2.0)).center_y().child(row().grow(1.0).min_w(200.0).child(field)).child(Button::<App>::new(format!("{key}-note-send"), "Send").size(Size::Sm).disabled(empty).on_press(move |s: &mut App| s.send_keep_planning(&b, &pb, &tb)).build(t)));
    }
    c
}

/// A card in the thread where the question waits: led by what it is (the amber mark and the leader's words), what is asked, and the
/// answers, in the raised card a request has.
pub fn inline_card(t: &Theme, key: &str, leader: &str, under: Option<&str>, label: String, body: El) -> El {
    let head = row()
        .w_full()
        .gap(t.space.at(2.5))
        .items_start()
        .child(row().key(format!("{key}-mark")).size(t.control.icon, t.control.icon).center().child(el().size(8.0, 8.0).radius(4.0).fill(t.c.warning.fg)).a11y_hidden())
        .child({
            let mut lines = col().grow(1.0).min_w(0.0).gap(2.0).pt(2.0).child(text(leader.to_owned()).font(weight(t.ty.sm, t.ty.semibold)).color(t.c.warning.fg).wrap().min_w(0.0).a11y_hidden());
            if let Some(u) = under {
                lines = lines.child(text(u.to_owned()).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).a11y_hidden());
            }
            lines
        });
    let card = col().key(key.to_owned()).role("group").label(label).w_full().padding(t.space.at(4.0)).radius(t.radius.xl + 4.0).round_as(t).gap(t.space.at(3.0));
    crate::turn::settling(raised(t, card).border(1.0, t.c.warning.solid.alpha(if t.dark { 0.45 } else { 0.4 })).child(head).child(col().w_full().pl(t.control.icon + t.space.at(2.5)).child(body)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use neko_protocol::AskOption;

    fn q(multi: bool) -> AskQuestion {
        AskQuestion { question: "Which branch?".into(), header: "Branch".into(), options: ["main", "release", "dev"].iter().map(|l| AskOption { label: (*l).into(), description: String::new() }).collect(), multi }
    }

    #[test]
    fn a_single_choice_is_the_pick_or_the_words_typed() {
        let one = q(false);
        assert_eq!(answer_of(&one, None, ""), None);
        assert_eq!(answer_of(&one, Some(&BTreeSet::from([1])), ""), Some("release".into()));
        assert_eq!(answer_of(&one, Some(&BTreeSet::from([1])), " the hotfix branch "), Some("the hotfix branch".into()), "words typed win");
    }

    #[test]
    fn a_multi_select_joins_its_picks_with_a_comma_and_the_words_after_them() {
        let many = q(true);
        assert_eq!(answer_of(&many, Some(&BTreeSet::from([0, 2])), ""), Some("main, dev".into()));
        assert_eq!(answer_of(&many, Some(&BTreeSet::from([2])), "staging"), Some("dev, staging".into()));
        assert_eq!(answer_of(&many, None, "staging"), Some("staging".into()));
        assert_eq!(answer_of(&many, Some(&BTreeSet::new()), ""), None);
    }

    #[test]
    fn a_click_answers_only_one_question_with_one_choice() {
        let ui = AskUi::default();
        assert!(!needs_send(&[q(false)], &ui), "one question, one answer: a click");
        assert!(needs_send(&[q(true)], &ui), "a multi-select needs Send");
        assert!(needs_send(&[q(false), q(false)], &ui), "several questions need Send");
        let mut open = AskUi::default();
        open.other_open.insert(0);
        assert!(needs_send(&[q(false)], &open), "words typed need Send");
    }

    #[test]
    fn every_question_needs_its_answer_before_send() {
        let qs = [q(false), q(true)];
        let mut ui = AskUi::default();
        ui.picks.insert(0, BTreeSet::from([0]));
        assert!(answers_of(&qs, &ui).is_none());
        ui.picks.insert(1, BTreeSet::from([1, 2]));
        let a = answers_of(&qs, &ui).unwrap();
        assert_eq!((a[0].answer.as_str(), a[1].answer.as_str()), ("main", "release, dev"));
    }
}
