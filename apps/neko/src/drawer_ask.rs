//! What waits for the person, drawn inside the composer's drawer (docs/knowledge/needs-you.md, "The drawer"): a request, Claude Code's
//! questions or plan, an `ask_person` question, a draft, failing checks. The drawer's tint is the ground (`pill_composer.rs`), so
//! nothing here has a card, a border or a shadow: a head line (a glyph and the kind in a word, the pager at the right), the title, and
//! the answers as numbered rows, the first key of each at its right. Under the rows a hairline and a quiet row for the person's own
//! words. The same answers as in the card (`ask_card.rs`, `turn.rs`): the same keys, names and requests; only the drawing is new.

use std::rc::Rc;

use neko_protocol::{AskQuestion, Decision, Permission, RunId, TaskId};
use rune::{El, Icon, KeyEvent, Transition, Tx, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, tabular, weight};

use crate::ask_card::{DrawerHead, answers_of, needs_send, recommended};
use crate::state::{App, need_key};
use crate::ui::base::{Shape, Theme, glyph, paint};
use crate::ui::input::Input;

/// What the quiet row says on a request: nothing sends words past a waiting request (`send_words`), so it points at the box.
pub const TYPE_BELOW: &str = "Or type in the box below";

// ---- the pieces ---------------------------------------------------------------------------------------------------------------

/// A fill one step lighter than the drawer's tint: the card white in light, a light wash in dark (the raised fill is darker than the
/// amber and red tints there).
fn lift(t: &Theme) -> rune::Color {
    if t.dark { rune::Color::WHITE.alpha(0.08) } else { crate::view::raised_fill(t) }
}

/// The number chip of an answer: 20 by 20, the answer that is the default filled with ink (its digit in the pane's colour), the others
/// one step lighter than the drawer's tint.
fn chip(t: &Theme, key: &str, n: usize, ink: bool) -> El {
    let digit = if n <= 9 { n.to_string() } else { String::new() };
    let face = row().key(format!("{key}-digit")).size(20.0, 20.0).center().radius(6.0).round_as(t);
    let face = if ink { paint(face, &t.mat.ink.base) } else { face.fill(lift(t)) };
    let ink_of = if ink { t.c.primary.fg } else { t.ink_muted() };
    face.child(text(digit).font(tabular(weight(t.ty.xs, t.ty.medium))).color(ink_of).a11y_hidden())
}

/// One numbered answer.
pub struct Answer {
    pub key: String,
    /// What assistive technology reads ("Allow cargo test once").
    pub name: String,
    pub words: String,
    pub line: Option<String>,
    pub n: usize,
    /// The default answer: its chip is ink.
    pub ink: bool,
    /// Picked (a question's pick, kept until Submit): a wash behind the row and an ink chip.
    pub on: bool,
    pub recommended: bool,
    /// The key that answers it, as caps ("⌘↩").
    pub cap: Option<&'static str>,
    /// Return on the row gives it (not on a step that cannot be undone).
    pub enter: bool,
    pub press: Rc<dyn Fn(&mut App)>,
}

/// A numbered row: 36 high at least, the chip, the words (and a line under them), the key at the right.
pub fn answer_row(t: &Theme, a: Answer) -> El {
    let mut words = col().grow(1.0).shrink().min_w(0.0).gap(1.0).py(5.0);
    let head = row().gap(6.0).center_y().child(text(a.words).font(t.ty.sm).color(t.ink()).truncate().min_w(0.0).shrink().a11y_hidden());
    let head = if a.recommended { head.child(text("Recommended").key(format!("{}-recommended", a.key)).font(weight(t.ty.xs, t.ty.medium)).color(t.c.success.fg).a11y_hidden()) } else { head };
    words = words.child(head);
    if let Some(l) = a.line.filter(|l| !l.is_empty()) {
        words = words.child(text(l).key(format!("{}-help", a.key)).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0).a11y_hidden());
    }
    let press = a.press.clone();
    let mut r = row().key(a.key.clone()).role("button").label(a.name).focusable(true).w_full().min_h(36.0).px(8.0).gap(10.0).center_y().radius(8.0).round_as(t).focus_highlight(t.c.hover);
    r = if a.on { r.fill(t.c.hover).hover(t.c.hover) } else { r.hover(t.c.hover) };
    r = r.checked(a.on).child(chip(t, &a.key, a.n, a.ink || a.on)).child(words);
    if let Some(c) = a.cap {
        r = r.description(crate::controls::spoken(c)).child(crate::controls::keycaps(t, &format!("{}-keys", a.key), c));
    }
    let enter = a.enter;
    let go = press.clone();
    r = r.on_press(move |s: &mut App| press(s));
    if enter {
        r = r.on_key(move |s: &mut App, k: &KeyEvent, _: &mut Tx| crate::ui::agent::return_presses(k, || go(s)));
    }
    r
}

/// A hairline across the drawer's width.
pub fn rule(t: &Theme) -> El {
    el().w_full().h(1.0).fill(t.c.line).a11y_hidden()
}

/// The quiet row under the answers: a pencil and the person's own way in a few words (pressing it does `press`), and a small button
/// at the right.
pub fn quiet_row(t: &Theme, key: &str, words: &str, name: &str, press: Rc<dyn Fn(&mut App)>, small: Option<El>) -> El {
    let said = row()
        .key(key.to_owned())
        .role("button")
        .label(name.to_owned())
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .h(32.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .round_as(t)
        .hover(t.c.hover)
        .focus_highlight(t.c.hover)
        .child(glyph(&crate::icons::PENCIL, 14.0, t.ink_faint()))
        .child(text(words.to_owned()).font(t.ty.sm).color(t.ink_faint()).truncate().min_w(0.0).shrink().a11y_hidden())
        .on_press(move |s: &mut App| press(s));
    row().w_full().gap(8.0).center_y().child(said).children(small)
}

/// A small secondary button (Deny, Skip, Keep planning) at the right of the quiet row.
pub fn small_button(t: &Theme, key: &str, words: &str, name: &str, press: impl Fn(&mut App) + 'static) -> El {
    crate::controls::Control::<App>::new(key.to_owned(), words.to_owned()).name(name.to_owned()).variant(ButtonVariant::Secondary).size(Size::Sm).on_press(press).build(t)
}

/// The command (or any exact words) on a box one step lighter than the tint: monospaced, scrolling sideways, at most `max_h` tall.
pub fn command_box(t: &Theme, key: &str, body: &str, max_h: f32) -> El {
    let style = crate::ui::agent::mono(t, t.ty.sm);
    let mut lines = col().py(8.0).px(10.0).gap(0.0);
    for l in body.lines() {
        lines = lines.child(text(if l.is_empty() { " ".to_owned() } else { l.to_owned() }).font(style).color(t.ink()));
    }
    let b = col().key(key.to_owned()).role("code").label(body.lines().next().unwrap_or_default().to_owned()).w_full().radius(10.0).round_as(t).clip_rounded(10.0).fill(lift(t));
    b.max_h(max_h).scroll(rune::ScrollSpec { stick_bottom: false }).child(col().key(format!("{key}-x")).w_full().scroll_x().child(lines))
}

/// The head line: a 14 point glyph and the kind in a word, the pager at the right.
fn head_line(t: &Theme, key: &str, h: &DrawerHead, pager: Option<El>) -> El {
    let ink = if h.red { t.c.danger.fg } else { t.c.warning.fg };
    row()
        .key(format!("{key}-head"))
        .w_full()
        .min_h(20.0)
        .gap(6.0)
        .center_y()
        .child(glyph(h.icon, 14.0, ink))
        .child(text(h.kind.clone()).key(format!("{key}-kind")).font(weight(t.ty.xs, t.ty.medium)).color(ink).a11y_hidden())
        .child(el().grow(1.0))
        .children(pager)
}

/// An ask in the drawer: the head line, the title, then `body`. No card: the drawer is its ground.
pub fn frame(t: &Theme, key: &str, label: String, h: &DrawerHead, body: El, pager: Option<El>) -> El {
    let mut c = col().key(key.to_owned()).role("group").label(label).w_full().gap(8.0).child(head_line(t, key, h, pager));
    if !h.title.is_empty() {
        c = c.child(text(h.title.clone()).key(format!("{key}-title")).font(weight(t.ty.md, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0).selectable(true));
    }
    if let Some(u) = &h.under {
        c = c.child(text(u.clone()).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0).a11y_hidden());
    }
    c.child(body).transition(Transition::opacity())
}

/// A quiet line of the second sort (the reason, what Always covers).
fn note(t: &Theme, key: String, words: String) -> El {
    text(words).key(key).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0)
}

// ---- a request ----------------------------------------------------------------------------------------------------------------

/// The decisions of a request's numbered rows, in order: Allow once, Always allow (only where a rule can cover the step) and Deny.
/// What a digit picks too (`pager::pager_digit`).
pub fn request_choices(p: &Permission) -> Vec<Decision> {
    if !p.destructive && !p.always.is_empty() { vec![Decision::AllowOnce, Decision::AlwaysAllow, Decision::Deny] } else { vec![Decision::AllowOnce, Decision::Deny] }
}

/// The kind of a request in a word and its glyph.
pub fn request_kind(p: &Permission) -> (&'static Icon, &'static str) {
    if p.destructive {
        return (&crate::ui::icons::WARNING, "Cannot be undone");
    }
    match p.tool.as_str() {
        "Bash" => (&crate::ui::icons::TERMINAL, "Run a command"),
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => (&crate::ui::icons::FILE_CODE, "Edit a file"),
        "Read" | "NotebookRead" | "Glob" | "Grep" | "LS" => (&crate::ui::icons::FILE_TEXT, "Read a file"),
        "WebFetch" | "WebSearch" => (&crate::ui::icons::GLOBE, "Use the web"),
        _ => (&crate::ui::icons::SHIELD, "Needs your OK"),
    }
}

/// What a request is, in a few words and never the command itself (the box under the title has it): "Run a command".
fn request_what(p: &Permission) -> String {
    match p.tool.as_str() {
        "Bash" => "Run a command".to_owned(),
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => "Edit a file".to_owned(),
        "Read" | "NotebookRead" | "Glob" | "Grep" | "LS" => "Read a file".to_owned(),
        "WebFetch" | "WebSearch" => "Use the web".to_owned(),
        _ => p.title.clone(),
    }
}

/// A request that waits, in the drawer: its kind, what it asks, the exact command, the numbered answers, the person's own way and
/// the reason. Keys, names and decisions are the card's.
pub fn request(t: &Theme, p: &Permission, name: &str, pager: Option<El>) -> El {
    let key = format!("perm-{}", p.id.0);
    let destructive = p.destructive;
    let (icon, kind) = request_kind(p);
    // A title that only repeats the kind says what is asked instead ("Claude wants to run cargo test").
    let title = if p.title.eq_ignore_ascii_case(kind) { format!("{name} wants to {}", crate::turn::lower_first(&request_what(p))) } else { p.title.clone() };
    let head = DrawerHead { icon, kind: kind.to_owned(), red: destructive, title, under: None };
    let [allow_name, always_name, deny_name] = crate::keyboard::answer_names(p);
    let decide = |d: Decision| -> Rc<dyn Fn(&mut App)> {
        let id = p.id.clone();
        Rc::new(move |s: &mut App| s.decide(&id, d))
    };
    let mut body = col().w_full().gap(10.0);
    if !p.detail.is_empty() {
        body = body.child(command_box(t, &format!("{key}-detail"), &p.detail, 96.0));
    }
    let mut rows = col().key(format!("{key}-answers")).w_full().gap(2.0);
    let mut n = 1;
    rows = rows.child(answer_row(
        t,
        Answer {
            key: format!("{key}-allow"),
            name: allow_name,
            words: "Allow once".to_owned(),
            line: destructive.then(|| "Neko asks every time for this".to_owned()),
            n,
            ink: !destructive,
            on: false,
            recommended: false,
            cap: (!destructive).then_some(crate::keyboard::ALLOW_KEYS),
            enter: !destructive,
            press: decide(Decision::AllowOnce),
        },
    ));
    if !destructive && !p.always.is_empty() {
        n += 1;
        rows = rows.child(answer_row(
            t,
            Answer {
                key: format!("{key}-always"),
                name: always_name,
                words: crate::keyboard::always_label(p),
                line: Some("In this thread, every time".to_owned()),
                n,
                ink: false,
                on: false,
                recommended: false,
                cap: None,
                enter: true,
                press: decide(Decision::AlwaysAllow),
            },
        ));
    }
    n += 1;
    rows = rows.child(answer_row(
        t,
        Answer { key: format!("{key}-deny"), name: deny_name.clone(), words: "Deny".to_owned(), line: None, n, ink: destructive, on: false, recommended: false, cap: Some(crate::keyboard::DENY_KEYS), enter: !destructive, press: decide(Decision::Deny) },
    ));
    body = body.child(rows).child(rule(t));
    let focus: Rc<dyn Fn(&mut App)> = Rc::new(|s: &mut App| s.reply_mut().focused = true);
    let deny = decide(Decision::Deny);
    body = body.child(quiet_row(t, &format!("{key}-instead"), TYPE_BELOW, "Type in the message box instead", focus, Some(small_button(t, &format!("{key}-deny-quiet"), "Deny", &deny_name, move |s: &mut App| deny(s)))));
    if !p.why.is_empty() {
        body = body.child(note(t, format!("{key}-why"), format!("{name} asks because {}", crate::turn::lower_first(&p.why))));
    }
    if !destructive && !p.always.is_empty() {
        body = body.child(note(t, format!("{key}-scope"), format!("Always allow means {} in this thread and its kittens, nothing wider. Remove it any time in Overview.", p.always)));
    }
    if (destructive || p.always.is_empty()) && !p.never.is_empty() {
        body = body.child(note(t, format!("{key}-never"), p.never.clone()));
    }
    let how = if destructive { "It cannot be undone: press Allow once to allow it. Command Delete or Escape denies." } else { "Command Return allows once, Command Delete denies; Escape here denies too." };
    let inner = frame(t, &format!("{key}-ask"), format!("{name} asks to {}", crate::keyboard::asks_to(p)), &head, body, pager);
    crate::turn::request_keys(col().key(key).role("alertdialog").label(format!("{name} asks to {}", crate::keyboard::asks_to(p))).description(how).focusable(true).w_full().child(inner), p)
}

// ---- Claude Code's questions --------------------------------------------------------------------------------------------------

/// Claude Code's own questions, as numbered rows with a quiet row for "Something else" and Skip. The picks are kept (`pager_pick`) and
/// one Submit sends them when there is more than one answer to give.
pub fn askq(s: &App, t: &Theme, item: &str, perm: &Permission, questions: &[AskQuestion], together: bool) -> El {
    let key = need_key(item);
    let ui = s.ask_ui.get(item).cloned().unwrap_or_default();
    let send = needs_send(questions, &ui) || together;
    let mut c = col().key(format!("{key}-ask")).w_full().gap(8.0);
    let many = questions.len() > 1;
    for (qi, q) in questions.iter().enumerate() {
        let qkey = format!("{key}-q{qi}");
        let mut block = col().key(qkey.clone()).w_full().gap(6.0);
        if many {
            if !q.header.is_empty() {
                block = block.child(text(q.header.clone()).key(format!("{qkey}-header")).font(weight(t.ty.xs, t.ty.medium)).color(t.ink_faint()).truncate().min_w(0.0));
            }
            block = block.child(text(q.question.clone()).key(format!("{qkey}-question")).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).wrap().min_w(0.0).selectable(true));
        }
        let picked = ui.picks.get(&qi);
        let mut options = col().key(format!("{qkey}-options")).w_full().gap(2.0).role(if q.multi { "group" } else { "radiogroup" }).label(if q.header.is_empty() { q.question.clone() } else { format!("{}: {}", q.header, q.question) });
        for (oi, o) in q.options.iter().enumerate() {
            let on = picked.is_some_and(|p| p.contains(&oi));
            let id = item.to_owned();
            let (shown, tagged) = recommended(&o.label);
            options = options.child(answer_row(
                t,
                Answer {
                    key: format!("{qkey}-option-{oi}"),
                    name: shown.clone(),
                    words: shown,
                    line: Some(o.description.clone()),
                    n: oi + 1,
                    ink: false,
                    on,
                    recommended: tagged,
                    cap: None,
                    enter: true,
                    press: Rc::new(move |s: &mut App| s.pager_pick(&id, qi, oi)),
                },
            ));
        }
        block = block.child(options);
        let id = item.to_owned();
        let other_on = ui.other_open.contains(&qi);
        let last = qi + 1 == questions.len();
        let skip = last.then(|| {
            let (a, pid, task) = (item.to_owned(), perm.id.clone(), perm.task.clone());
            small_button(t, &format!("{key}-skip"), "Skip", "Skip the question", move |s: &mut App| s.answer_person(&a, &pid, &task, Decision::Deny, Vec::new(), None))
        });
        block = block.child(rule(t)).child(quiet_row(t, &format!("{qkey}-other"), "Something else", "Other…", Rc::new(move |s: &mut App| s.ask_toggle_other(&id, qi)), skip));
        if other_on {
            let edit = ui.others.get(&qi).cloned().unwrap_or_default();
            let id = item.to_owned();
            let field = Input::new(format!("{qkey}-other-reply"), &edit, move |s: &mut App| s.ask_text_mut(&id, qi)).name(format!("Your answer to {}", q.question)).placeholder("Your answer").build(t);
            block = block.child(row().w_full().child(field));
        }
        c = c.child(block);
    }
    if send {
        let ready = if together { s.together_ready() } else { answers_of(questions, &ui).is_some() };
        let count = if together { s.together_count() } else { 1 };
        let words = if count > 1 { format!("Submit {count} answers") } else { "Submit".to_owned() };
        let b = crate::controls::Control::<App>::new(format!("{key}-send"), words).keys("⌘↩").variant(ButtonVariant::Default).disabled(!ready).on_press(|s: &mut App| s.pager_submit()).build(t);
        c = c.child(row().key(format!("{key}-answers")).w_full().gap(8.0).center_y().child(el().grow(1.0)).child(b));
    }
    c
}

/// The question the agent asked with `ask_person` (and a kitten's, passed up): a numbered row for each answer it offered, "Something
/// else" for the person's own words; only the box when it offered none.
#[allow(clippy::too_many_arguments)]
pub fn question(s: &App, t: &Theme, item: &str, task: &TaskId, run: &RunId, title: &str, options: &[String], together: bool) -> El {
    let key = need_key(item);
    let other = s.ask_ui.get(item).is_some_and(|u| u.other_open.contains(&0));
    let picked = s.ask_ui.get(item).and_then(|u| u.picks.get(&0)).and_then(|p| p.iter().next().copied());
    let reply = s.needs_replies.get(item).cloned().unwrap_or_default();
    let mut c = col().key(format!("{key}-ask")).w_full().gap(8.0);
    let a = item.to_owned();
    let send_typed = {
        let (item, task, run) = (item.to_owned(), task.clone(), run.clone());
        move |s: &mut App| {
            if together {
                s.pager_submit();
            } else {
                s.answer_question_typed(&item, &task, &run);
            }
        }
    };
    let typed = |placeholder: &str, id: String| {
        let s2 = send_typed.clone();
        let field = Input::new(format!("{key}-reply"), &reply, move |s: &mut App| s.need_reply_mut(&id)).name(format!("Answer to {title}")).placeholder(placeholder.to_owned()).on_submit(move |s: &mut App| s2(s)).build(t);
        let empty = reply.text.trim().is_empty();
        let send = send_typed.clone();
        row().w_full().gap(8.0).center_y().child(row().grow(1.0).min_w(200.0).child(field)).child(crate::controls::Control::<App>::new(format!("{key}-send"), "Send").variant(ButtonVariant::Default).size(Size::Sm).disabled(empty).on_press(move |s: &mut App| send(s)).build(t))
    };
    if options.is_empty() {
        return c.child(typed("Answer the question", a));
    }
    let mut choices = col().key(format!("{key}-options")).w_full().gap(2.0).role(if together { "group" } else { "radiogroup" }).label(format!("Answers to {title}"));
    for (i, o) in options.iter().enumerate() {
        let id = item.to_owned();
        let (shown, tagged) = recommended(o);
        choices = choices.child(answer_row(
            t,
            Answer { key: format!("{key}-option-{i}"), name: shown.clone(), words: shown, line: None, n: i + 1, ink: false, on: picked == Some(i) && !other, recommended: tagged, cap: None, enter: true, press: Rc::new(move |s: &mut App| s.pager_pick(&id, 0, i)) },
        ));
    }
    c = c.child(choices);
    let id = item.to_owned();
    let toggle: Rc<dyn Fn(&mut App)> = Rc::new(move |s: &mut App| {
        if s.ask_ui.get(&id).is_some_and(|u| u.other_open.contains(&0)) {
            s.ask_toggle_other(&id, 0);
        } else {
            s.ask_open_other(&id, 0);
        }
    });
    c = c.child(rule(t)).child(quiet_row(t, &format!("{key}-other"), "Something else", "Other…", toggle, None));
    if other {
        c = c.child(typed("Your answer", item.to_owned()));
    }
    if together {
        c = c.child(crate::ask_card::submit_row(t, &key, s.together_count(), s.together_ready()));
    }
    c
}

// ---- the plan -----------------------------------------------------------------------------------------------------------------

/// The plan's title: its first line, without the Markdown marks (a plan starts with its heading).
pub fn plan_title(plan: &str, fallback: &str) -> String {
    let first = plan.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let t = first.trim_start_matches('#').trim().trim_matches('*').trim();
    if t.is_empty() { fallback.to_owned() } else { t.to_owned() }
}

/// The plan, read in a box of its own height (the answers never scroll away), and its two rows: Approve and build (the default),
/// Keep planning. "Or say what to change" opens the note.
pub fn plan(s: &App, t: &Theme, item: &str, perm: &Permission, plan: &str) -> El {
    let key = need_key(item);
    let ui = s.ask_ui.get(item).cloned().unwrap_or_default();
    // A plan that starts with its heading: the heading is the drawer's title, not said twice.
    let body_text = match plan.trim_start().lines().next() {
        Some(l) if l.trim_start().starts_with('#') => plan.trim_start().split_once('\n').map_or("", |(_, rest)| rest).trim_start().to_owned(),
        _ => plan.to_owned(),
    };
    let mut c = col().key(format!("{key}-ask")).w_full().gap(8.0);
    let text_box = col().key(format!("{key}-plan")).w_full().max_h(150.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(crate::ui::response::Response::new(format!("{key}-plan-text"), body_text).selectable(true).column(crate::view::COLUMN).build(t));
    c = c.child(text_box);
    let (a, pa, ta) = (item.to_owned(), perm.id.clone(), perm.task.clone());
    let id = item.to_owned();
    let toggle: Rc<dyn Fn(&mut App)> = Rc::new(move |s: &mut App| s.ask_toggle_keep(&id));
    let mut rows = col().key(format!("{key}-answers")).w_full().gap(2.0);
    rows = rows.child(answer_row(
        t,
        Answer {
            key: format!("{key}-approve"),
            name: "Approve and build".to_owned(),
            words: "Approve and build".to_owned(),
            line: None,
            n: 1,
            ink: true,
            on: false,
            recommended: false,
            cap: Some(crate::keyboard::ALLOW_KEYS),
            enter: true,
            press: Rc::new(move |s: &mut App| s.answer_person(&a, &pa, &ta, Decision::AllowOnce, Vec::new(), None)),
        },
    ));
    rows = rows.child(answer_row(t, Answer { key: format!("{key}-keep"), name: "Keep planning…".to_owned(), words: "Keep planning".to_owned(), line: None, n: 2, ink: false, on: ui.keep, recommended: false, cap: None, enter: true, press: toggle.clone() }));
    let small = small_button(t, &format!("{key}-keep-small"), "Keep planning", "Keep planning", {
        let toggle = toggle.clone();
        move |s: &mut App| toggle(s)
    });
    c = c.child(rows).child(rule(t)).child(quiet_row(t, &format!("{key}-keep-words"), "Or say what to change", "Say what to change", toggle, Some(small)));
    if ui.keep {
        let (a, pa, ta) = (item.to_owned(), perm.id.clone(), perm.task.clone());
        let (b, pb, tb) = (item.to_owned(), perm.id.clone(), perm.task.clone());
        let id = item.to_owned();
        let field = Input::new(format!("{key}-note-reply"), &ui.note, move |s: &mut App| s.ask_note_mut(&id)).name("What should change?").placeholder("What should change?").on_submit(move |s: &mut App| s.send_keep_planning(&a, &pa, &ta)).build(t);
        let empty = ui.note.text.trim().is_empty();
        c = c.child(
            row().w_full().gap(8.0).center_y().child(row().grow(1.0).min_w(200.0).child(field)).child(crate::controls::Control::<App>::new(format!("{key}-note-send"), "Send").variant(ButtonVariant::Default).size(Size::Sm).disabled(empty).on_press(move |s: &mut App| s.send_keep_planning(&b, &pb, &tb)).build(t)),
        );
    }
    c
}
