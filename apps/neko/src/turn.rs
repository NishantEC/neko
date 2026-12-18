//! The pieces of a task's conversation in Neko's design (docs/knowledge/design.md): the person's words in a soft well, each turn led
//! by its cat, steps on a quiet rail with neutral marks, a request led by the cat that asks, the live line, and the receipt a run
//! ends with. Built over rune-ui's FoldLine, Button and theme; rune-ui's own Tool, Reasoning, Confirmation and Task are not used
//! because their marks and headers carry colour and words this design gives to the cat (upstream asks in design.md).

use std::rc::Rc;

use neko_protocol::undo::{Action, Offer};
use neko_protocol::{Part, PartBody, Permission, PermissionState, Run, RunStatus, ToolState};
use rune::{El, Key, KeyEvent, Transition, Tx, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, tabular, weight};

use crate::ask_card::Frame;
use crate::state::App;
use crate::ui::agent::{FoldLine, Marks, PressTx, Status, caption, icon_button, mark_with, pre, return_presses, took};
use crate::ui::reasoning::Reasoning;
use crate::ui::base::{Shape, Theme, glyph};
use crate::ui::button::Button;
use crate::ui::icons;
use crate::ui::message::{Bubble, Message};
use crate::view::raised;

/// How a card that arrives settles in: up eight points and in, on the theme's settle (a fade alone under Reduce Motion).
pub fn settling(e: El) -> El {
    e.transition(Transition::offset(0.0, 8.0).combined(Transition::opacity()))
}

/// The person's words: rune-ui's `Message` with the well bubble at the right. Copy shows under them while the pointer is over them or
/// the keyboard is in them, and takes no room while hidden (it stays in the Tab order).
pub fn person(s: &App, t: &Theme, key: &str, words_key: &str, words: &str) -> El {
    person_with(s, t, key, words_key, words, None)
}

/// [`person`] with a second action in the corner beside Copy (Fork from here: `side_view.rs`).
pub fn person_with(s: &App, t: &Theme, key: &str, words_key: &str, words: &str, extra: Option<El>) -> El {
    person_full(s, t, key, words_key, words, extra, None)
}

/// [`person_with`] and a line under the bubble (the versions of an edited message: `edit_view.rs`).
pub fn person_full(s: &App, t: &Theme, key: &str, words_key: &str, words: &str, extra: Option<El>, below: Option<El>) -> El {
    let (key, words_key) = (crate::task_view::kk(key.to_owned()), crate::task_view::kk(words_key.to_owned()));
    let (key, words_key) = (key.as_str(), words_key.as_str());
    // What a message ended with (pictures, files: `attach.rs`) is drawn under the words, not read in them.
    let (clean, attached) = neko_protocol::attach::split(words);
    let said = text(clean.clone()).key(words_key.to_owned()).font(t.ty.md).color(t.ink()).wrap().min_w(0.0).selectable(true);
    let _ = s;
    let mut message = Message::user(key.to_owned(), "You").bubble(Bubble::Well).column(crate::appearance::column());
    if !clean.trim().is_empty() || attached.is_empty() {
        message = message.child(said);
    }
    if !attached.is_empty() {
        message = message.child(crate::attach_view::sent(t, key, &attached));
    }
    let message = hover_at(t, key, &clean, crate::appearance::column(), message.build(t), extra, true);
    // The versions stand under the message, outside its hover corner (the corner's actions hang from the bubble's own edge).
    match below {
        Some(b) => col().key(format!("{key}-with-versions")).w_full().max_w(crate::appearance::column()).child(message).child(b.pt(t.space.at(3.0))),
        None => message,
    }
}

/// Words a kitten was sent by the agent that started it (an answer, or more to do), in its own conversation: on the left like any
/// other agent's words, not in the person's bubble, with who wrote them above ("From Claude"), so they are never read as the person's.
pub fn person_from(s: &App, t: &Theme, key: &str, words_key: &str, words: &str, from: &str) -> El {
    agent_words(s, t, key, words_key, words, from, &format!("From {from}"))
}

/// A kitten's brief (the first words of its conversation), written by the agent that started it: "Brief from Claude", on the left.
pub fn brief_from(s: &App, t: &Theme, key: &str, words_key: &str, words: &str, from: &str) -> El {
    agent_words(s, t, key, words_key, words, from, &format!("Brief from {from}"))
}

/// Words an agent wrote into a conversation, under a label that says who: the plain left-hand form of an agent's message.
fn agent_words(s: &App, t: &Theme, key: &str, words_key: &str, words: &str, from: &str, label: &str) -> El {
    let (key, words_key) = (crate::task_view::kk(key.to_owned()), crate::task_view::kk(words_key.to_owned()));
    let (key, words_key) = (key.as_str(), words_key.as_str());
    let said = text(words.to_owned()).key(words_key.to_owned()).font(t.ty.md).color(t.ink()).wrap().min_w(0.0).selectable(true);
    let _ = s;
    let mut who = from.to_owned();
    if let Some(c) = who.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    let message = Message::assistant(key.to_owned(), who)
        .header(text(label.to_owned()).key(format!("{key}-from")).font(t.ty.xs).color(t.ink_muted()).a11y_hidden())
        .column(crate::appearance::column())
        .child(said)
        .build(t);
    hover_copy(t, key, words, crate::appearance::column(), message)
}

/// Words a Cattain wrote to a thread of its crew (its brief, or what it sent with `message_crew`): on the left, not in the person's
/// bubble, led by its 14 point face and "From miso", so they are never read as the person's.
pub fn person_from_cat(s: &App, t: &Theme, key: &str, words_key: &str, words: &str, cat: &neko_protocol::Cat) -> El {
    let (key, words_key) = (crate::task_view::kk(key.to_owned()), crate::task_view::kk(words_key.to_owned()));
    let (key, words_key) = (key.as_str(), words_key.as_str());
    let said = text(words.to_owned()).key(words_key.to_owned()).font(t.ty.md).color(t.ink()).wrap().min_w(0.0).selectable(true);
    let _ = s;
    let head = row()
        .key(format!("{key}-from"))
        .gap(t.space.at(1.5))
        .center_y()
        .child(crate::faces::portrait(t, &format!("{key}-from-face"), &cat.face, 14.0))
        .child(text(format!("From {}", cat.name)).font(t.ty.xs).color(t.ink_muted()))
        .a11y_hidden();
    let message = Message::assistant(key.to_owned(), cat.name.clone()).header(head).column(crate::appearance::column()).child(said).build(t);
    hover_copy(t, key, words, crate::appearance::column(), message)
}

/// A message with its Copy button in the one place every message has it: the top right corner, shown while the pointer is on the
/// message or the keyboard is in it, and out of the flow, so it takes no room and moves nothing (it stays in the Tab order).
pub fn hover_copy(t: &Theme, key: &str, words: &str, width: f32, message: El) -> El {
    hover_with(t, key, words, width, message, None)
}

/// [`hover_copy`] with another action in the same corner, before Copy.
pub fn hover_with(t: &Theme, key: &str, words: &str, width: f32, message: El, extra: Option<El>) -> El {
    hover_at(t, key, words, width, message, extra, false)
}

/// [`hover_with`]; with `beside` the other action stands to the left of Copy, on the same line, so it never sits lower than the message's top
/// (a person's message: its Edit and Fork, `edit_view.rs`).
pub fn hover_at(t: &Theme, key: &str, words: &str, width: f32, message: El, extra: Option<El>, beside: bool) -> El {
    let w = words.to_owned();
    let press: PressTx<App> = Rc::new(move |_: &mut App, tx: &mut Tx| tx.copy(w.clone()));
    let copy = icon_button(t, &format!("copy-{key}"), "Copy", &icons::COPY, None, false, Some(press));
    let corner = row().key(format!("{key}-copy-corner")).pin(None, Some(-t.control.sm / 2.0), Some(0.0), None).group_opacity(0.0, 1.0).child(copy);
    // The second action (Fork from here) sits just under Copy, on the message itself, so neither covers what stands above it.
    let at = if beside { (-t.control.sm / 2.0, t.control.sm + 2.0) } else { (t.control.sm / 2.0 + 2.0, 0.0) };
    let under = extra.map(|x| row().key(format!("{key}-extra-corner")).pin(None, Some(at.0), Some(at.1), None).group_opacity(0.0, 1.0).child(x));
    let mut out = col().key(format!("{key}-hover")).w_full().max_w(width).hover_group().child(message).child(corner);
    if let Some(u) = under {
        out = out.child(u);
    }
    out
}

/// A step's mark, from the one mark per state (`status_mark`): the turning teal ring while it runs, a tick once done, a red dot for a
/// tool that could not run; a denied step is rune-ui's neutral dash. Two points under the icon's size, so a step stays quiet.
fn mark(t: &Theme, st: ToolState) -> El {
    mark_for(t, st, false)
}

/// Claude Code's own questions and plan wait on the person while they run: nothing is working, so they get the Needs you mark
/// (`status_mark::Mark::NeedsYou`) and no turning ring.
pub fn waits_on_person(name: &str) -> bool {
    matches!(name, "AskUserQuestion" | "ExitPlanMode")
}

/// The mark a step with this tool name and state has (a denied step draws rune-ui's dash instead, so Idle here).
pub fn step_mark(name: &str, st: ToolState) -> crate::status_mark::Mark {
    use crate::status_mark::Mark;
    match st {
        ToolState::Running if waits_on_person(name) => Mark::NeedsYou,
        ToolState::Running => Mark::Working,
        ToolState::Done => Mark::Done,
        ToolState::Failed => Mark::Failed,
        ToolState::Denied => Mark::Idle,
    }
}

fn mark_for(t: &Theme, st: ToolState, waiting: bool) -> El {
    let i = t.control.icon;
    let under = crate::sidebar::panel_bg(t);
    match st {
        ToolState::Running if waiting => row().size(i, i).center().a11y_hidden().child(crate::status_mark::glyph(t, crate::status_mark::Mark::NeedsYou, i - 2.0, under)),
        ToolState::Running => row().size(i, i).center().a11y_hidden().child(crate::status_mark::glyph(t, crate::status_mark::Mark::Working, i - 2.0, under)),
        ToolState::Done => row().size(i, i).center().a11y_hidden().child(crate::status_mark::glyph(t, crate::status_mark::Mark::Done, i - 2.0, under)),
        ToolState::Failed => row().size(i, i).center().a11y_hidden().child(crate::status_mark::glyph(t, crate::status_mark::Mark::Failed, i - 2.0, under)),
        ToolState::Denied => mark_with(t, Status::Denied, i, Marks::Neutral),
    }
}

/// A tool call on the rail: the phrase, its time or its note, folding to its input and output.
pub fn step(s: &App, t: &Theme, key: &str, p: &Part, workdir: &str) -> Option<El> {
    let PartBody::Tool { name, summary, input, output, state, exit, .. } = &p.body else { return None };
    let running = *state == ToolState::Running;
    let label = crate::task_view::step_phrase(name, summary, input, output.as_deref(), running, workdir, s.home.as_deref());
    // Drawn cut to a line, named whole: assistive technology reads the full command or path, never one with "…" in its middle.
    let whole = crate::task_view::step_phrase_whole(name, summary, input, output.as_deref(), running, workdir, s.home.as_deref());
    let open = s.is_open(key);
    let k = key.to_owned();
    let words = text(label).font(t.ty.base).color(t.ink_muted()).min_w(0.0).shrink().truncate_middle();
    let mut line = FoldLine::<App>::new(key.to_owned(), whole, open).flush(true).words(words).lead(mark_for(t, *state, waits_on_person(name))).truncate_middle(true).on_toggle(move |s: &mut App| s.flip(&k));
    match (state, exit) {
        (ToolState::Denied, _) => line = line.meta("Denied".to_owned()),
        (ToolState::Failed, _) => line = line.meta("Could not run".to_owned()),
        (ToolState::Done, Some(code)) => line = line.meta(format!("exit {code}")),
        (ToolState::Done, None) => {
            if let Some(d) = p.ended_ms.map(|e| (e - p.at_ms).max(0) as f64 / 1000.0).and_then(took) {
                line = line.meta(d);
            }
        }
        _ => {}
    }
    let mut body = Vec::new();
    if open {
        if !input.is_empty() {
            body.push(caption(t, "Input"));
            body.push(pre(t, &format!("{key}-input"), input, t.ink(), 200.0));
        }
        let failed = *state == ToolState::Failed;
        match output.as_ref().filter(|o| !o.is_empty()) {
            Some(o) => {
                body.push(caption(t, if failed { "Error" } else { "Output" }));
                body.push(pre(t, &format!("{key}-output"), o, if failed { t.c.danger.fg } else { t.ink_muted() }, 240.0));
            }
            None if failed => body.push(text("Failed \u{b7} It left no output.").font(t.ty.sm).color(t.c.danger.fg)),
            None => {}
        }
    }
    Some(line.build(t, body))
}

/// A thought on the rail: rune-ui's `Reasoning` with the hollow dot ("Thought for 4s", folding to its words). A thought with no words
/// is no step: left out.
pub fn thought(s: &App, t: &Theme, key: &str, p: &Part) -> Option<El> {
    let PartBody::Thinking { text: words, done } = &p.body else { return None };
    if words.trim().is_empty() {
        return None;
    }
    let secs = p.ended_ms.map_or(0.0, |e| (e - p.at_ms).max(0) as f64 / 1000.0);
    let k = key.to_owned();
    let r = Reasoning::<App>::new(key.to_owned(), !*done, secs, s.is_open(key)).text(words.clone()).icon(None).flush(true).on_toggle(move |s: &mut App| s.flip(&k));
    // While it thinks, its shimmer fades to the page's colour: on the card, the card's.
    Some(if *done { r.build(t) } else { r.build(&crate::view::on_card(t)) })
}

/// Steps in a row hang on a rail: a hairline in the margin, twelve points left of the reading edge; the steps keep the edge.
pub fn rail(t: &Theme, steps: Vec<El>) -> El {
    col().w_full().gap(1.0).ml(-t.space.at(3.0)).pl(t.space.at(3.0) - 1.0).border_sides([0.0, 0.0, 0.0, 1.0], t.c.line).children(steps)
}

/// The live line: what the agent is doing now, with the step it is on: one quiet line with the turning mark a running step has. Its
/// name for assistive technology says who ("The agent is thinking").
pub fn live_line(t: &Theme, r: &Run, name: &str, thinking: bool, retry: Option<&neko_protocol::RetryNote>, steps: usize) -> El {
    let doing = if thinking { "thinking" } else { "working" };
    let seen = if thinking { "Thinking…" } else { "Working…" };
    // Claude Code is trying a busy provider again: that is what the line says until it works or gives up.
    let (label, words) = match retry {
        Some(n) => (format!("Anthropic is busy, trying again, try {}", n.attempt.max(1)), crate::busy_card::live_words(n)),
        None => (format!("{name} is {doing}"), if steps > 0 { format!("{seen} · step {}", steps + 1) } else { seen.to_owned() }),
    };
    row()
        .key(format!("run-{}-working", r.id.0))
        .role("status")
        .label(label)
        .w_full()
        .h(t.control.lg)
        // On the column's edge like a flush step (rune-ui's FoldLine::flush), so the mark and the words sit under the steps'.
        .gap(t.metrics.gap)
        .center_y()
        .child(row().size(t.control.icon, t.control.icon).center().child(mark(t, ToolState::Running)))
        .child(text(words).font(t.ty.base).color(t.ink_muted()).a11y_hidden())
}

/// A permission request, led by a small amber mark: "The agent asks" (or "Kitten 1 asks"), what it wants to do and why, the exact
/// command, and the three answers (two for what cannot be taken back), each named by what it acts on ("Allow cargo test once").
/// Keys (docs/knowledge/app-shell.md, "Keyboard"): ⌘↩ allows once and ⌘⌫ denies from anywhere in the thread (the caps on the
/// buttons say so; a destructive request has no key that allows it). The card takes the keyboard when it appears unless words are
/// being typed (`typing`: then its edge turns amber and the keyboard stays). On the card, Return presses nothing and Escape denies;
/// on an answer, Return or Space gives it (not on a destructive one). Answered, it is one quiet line in the third ink.
pub fn request(s: &App, t: &Theme, p: &Permission, name: &str, typing: bool) -> El {
    let key = format!("perm-{}", p.id.0);
    if p.state != PermissionState::Pending {
        // rune-ui's `Confirmation::answered_marks(Marks::Neutral)` draws the same line with the mark at the icon's full size; a step's
        // tick here is two points smaller, so the answered line's words line up with the steps' (upstream ask: a mark size).
        let small = t.control.icon - 2.0;
        // Claude Code's own questions and plan are answered, approved or sent back, not "allowed".
        let (allowed, denied) = match &p.person {
            None if p.draft.is_some() => ("Sent", "Skipped"),
            Some(neko_protocol::PersonAsk::Questions { .. }) => ("Answered", "Not answered"),
            Some(neko_protocol::PersonAsk::Plan { .. }) => ("Plan approved", "Kept planning"),
            None => ("Allowed once", "Denied"),
        };
        // The ledger: one quiet line saying what was answered and to what, in the same words the card used.
        let ordinary = p.draft.is_none() && p.person.is_none();
        let target = crate::keyboard::target(p);
        let (mark, word, what, tail) = match p.state {
            PermissionState::Allowed if ordinary => (mark_with(t, Status::Done, small, Marks::Neutral), "Allowed".to_owned(), target, "once".to_owned()),
            PermissionState::Allowed => (mark_with(t, Status::Done, small, Marks::Neutral), allowed.to_owned(), p.title.clone(), String::new()),
            PermissionState::AlwaysAllowed if p.removed => (glyph(&icons::CLOCK, small, t.ink_faint()), "Rule removed".to_owned(), p.always.clone(), "in this thread".to_owned()),
            PermissionState::AlwaysAllowed if !p.always.is_empty() => (mark_with(t, Status::Done, small, Marks::Neutral), "Always allowing".to_owned(), p.always.clone(), "in this thread".to_owned()),
            PermissionState::AlwaysAllowed => (mark_with(t, Status::Done, small, Marks::Neutral), "Always allowed".to_owned(), p.title.clone(), String::new()),
            PermissionState::Denied if ordinary => (mark_with(t, Status::Denied, t.control.icon, Marks::Neutral), "Denied".to_owned(), target, String::new()),
            PermissionState::Denied => (mark_with(t, Status::Denied, t.control.icon, Marks::Neutral), denied.to_owned(), p.title.clone(), String::new()),
            _ if p.draft.is_some() => (glyph(&icons::CLOCK, small, t.ink_faint()), "Expired, not sent".to_owned(), p.title.clone(), String::new()),
            _ if s.run_was_stopped(&p.run) => (glyph(&icons::CLOCK, small, t.ink_faint()), "Expired".to_owned(), if ordinary { target } else { p.title.clone() }, "you stopped the run".to_owned()),
            _ => (glyph(&icons::CLOCK, small, t.ink_faint()), "Expired".to_owned(), if ordinary { target } else { p.title.clone() }, String::new()),
        };
        let what = if what.is_empty() { p.title.clone() } else { what };
        let said = [word.as_str(), what.as_str(), tail.as_str()].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join(" ");
        let mut line = row()
            .key(key)
            .role("status")
            .label(format!("{}: {said}", p.title))
            .w_full()
            .h(t.control.md)
            .gap(t.metrics.gap)
            .center_y()
            .child(mark)
            .child(text(word).font(weight(t.ty.base, t.ty.medium)).color(t.ink_muted()).a11y_hidden())
            .child(text(what).font(t.ty.base).color(t.ink_faint()).truncate().min_w(0.0).a11y_hidden());
        if !tail.is_empty() {
            line = line.child(text(tail).font(t.ty.base).color(t.ink_faint()).a11y_hidden());
        }
        return line;
    }
    // A request still waiting is not in the transcript: it is the card above the composer (`pager.rs`), which calls `request_card`.
    request_card(s, t, p, name, typing, None, None, Frame::Card)
}

/// A request that waits, as the ask in the drawer (`Frame::Drawer`) or its own card, with the pager's line at the top when other asks wait too
/// (`pager`), and `together` when several questions wait and one Submit sends them all.
#[allow(clippy::too_many_arguments)]
pub fn request_card(s: &App, t: &Theme, p: &Permission, name: &str, typing: bool, pager: Option<El>, together: Option<bool>, frame: Frame) -> El {
    request_card_with(s, t, p, name, typing, pager, together, true, frame)
}

/// The answers to a request that asks: Allow once, Always allow (only where a rule can cover the step) and Deny, named by what they act
/// on, with their keys. A step that cannot be undone has two equal buttons and no default. The card and the composer's drawer share them.
pub fn request_answers(t: &Theme, p: &Permission, keycaps: bool) -> El {
    let key = format!("perm-{}", p.id.0);
    let destructive = p.destructive;
    let id = p.id.clone();
    let decide = Rc::new(move |s: &mut App, d: neko_protocol::Decision| s.decide(&id, d));
    let [allow_name, always_name, deny_name] = crate::keyboard::answer_names(p);
    let answer = |suffix: &str, words: &str, name: String, keys: Option<&str>, v: ButtonVariant, d: neko_protocol::Decision| {
        let f = decide.clone();
        let g = decide.clone();
        let mut c = crate::controls::Control::<App>::new(format!("{key}-{suffix}"), words).name(name).variant(v);
        if let Some(k) = keys.filter(|_| keycaps) {
            c = c.keys(k);
        }
        // A request that cannot be undone: Allow and Deny at one weight (both secondary), the red in Allow's words.
        if destructive && d == neko_protocol::Decision::AllowOnce {
            c = c.recipe(crate::view::red_words(t));
        }
        let b = c.on_press(move |s: &mut App| f(s, d)).build(t);
        let mut holder = row();
        if !destructive {
            holder = holder.on_key(move |s: &mut App, k: &KeyEvent, _: &mut Tx| return_presses(k, || g(s, d)));
        }
        holder.child(b)
    };
    let mut answers = row().key(format!("{key}-answers")).gap(t.space.at(2.0)).flex_wrap().child(answer(
        "allow",
        "Allow once",
        allow_name,
        (!destructive).then_some(crate::keyboard::ALLOW_KEYS),
        if destructive { ButtonVariant::Secondary } else { ButtonVariant::Default },
        neko_protocol::Decision::AllowOnce,
    ));
    // "Always" only where a rule can cover the step (not a destructive one, not a line Neko cannot see all of).
    if !destructive && !p.always.is_empty() {
        answers = answers.child(answer("always", &crate::keyboard::always_label(p), always_name, None, ButtonVariant::Secondary, neko_protocol::Decision::AlwaysAllow));
    }
    answers = answers.child(answer("deny", "Deny", deny_name, Some(crate::keyboard::DENY_KEYS), if destructive { ButtonVariant::Secondary } else { ButtonVariant::Ghost }, neko_protocol::Decision::Deny));
    answers
}

/// What a card of a request does with keys: Escape on it or its answers denies; Return on the card itself presses nothing (an answer
/// with the keyboard took its own Return already).
pub fn request_keys(e: El, p: &Permission) -> El {
    let id = p.id.clone();
    e.on_key(move |s: &mut App, k: &KeyEvent, _: &mut Tx| match k.key {
        Key::Escape if !(k.mods.cmd || k.mods.alt || k.mods.ctrl || k.mods.shift) => {
            s.decide(&id, neko_protocol::Decision::Deny);
            true
        }
        Key::Enter if !k.mods.cmd => true,
        _ => false,
    })
}

/// `request_card`, with `keycaps` false where no key answers it (a kitten's tab: the chords act on the card of the thread in view, so
/// the tab's card shows buttons only, and says nothing of those keys).
#[allow(clippy::too_many_arguments)]
pub fn request_card_with(s: &App, t: &Theme, p: &Permission, name: &str, typing: bool, pager: Option<El>, together: Option<bool>, keycaps: bool, frame: Frame) -> El {
    let key = format!("perm-{}", p.id.0);
    // A step that sends, posts or pays: a draft card, with the exact fields and Send, Edit and Skip (docs/knowledge/outbox.md).
    if let Some(d) = &p.draft {
        return crate::draft_card::inline(s, t, p, d, name, pager, frame);
    }
    // Claude Code's own questions and plan have a card of their own, in the words of Needs you.
    if let Some(ask) = &p.person {
        return person_card(s, t, p, ask, name, pager, together, frame);
    }
    // In the composer's drawer: numbered rows, no card (`drawer_ask.rs`).
    if frame == Frame::Drawer {
        return crate::drawer_ask::request(t, p, name, pager);
    }
    let destructive = p.destructive;
    let id = p.id.clone();
    let decide = Rc::new(move |s: &mut App, d: neko_protocol::Decision| s.decide(&id, d));
    let answers = request_answers(t, p, keycaps);
    let asks = if destructive { format!("{name} asks to do something that cannot be undone") } else { format!("{name} asks") };
    // A small mark leads it: amber for what needs the person, red when what is asked cannot be taken back.
    let mark_ink = if destructive { t.c.danger.fg } else { t.c.warning.fg };
    let head = row()
        .w_full()
        .gap(t.space.at(2.5))
        .items_start()
        .child(row().key(format!("{key}-mark")).size(t.control.icon, t.control.icon).center().child(el().size(8.0, 8.0).radius(4.0).fill(mark_ink)).a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .pt(2.0)
                .child(text(asks).font(weight(t.ty.sm, t.ty.semibold)).color(if destructive { t.c.danger.fg } else { t.c.warning.fg }).wrap().min_w(0.0).a11y_hidden())
                .child(text(p.title.clone()).font(weight(t.ty.md, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0)),
        );
    let mut body = col().w_full().gap(t.space.at(3.0));
    if let Some(p) = pager {
        body = body.child(p);
    }
    body = body.child(head);
    let mut detail = col().w_full().pl(t.control.icon + t.space.at(2.5)).gap(t.space.at(3.0));
    if !p.why.is_empty() {
        detail = detail.child(text(format!("{name} asks because {}", lower_first(&p.why))).key(format!("{key}-why")).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    if !p.detail.is_empty() {
        detail = detail.child(pre(t, &format!("{key}-detail"), &p.detail, t.ink(), 160.0));
    }
    if !destructive && !p.always.is_empty() {
        detail = detail.child(text(format!("Always allow means {} in this thread and its kittens, nothing wider. Remove it any time in Overview.", p.always)).key(format!("{key}-scope")).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    }
    // No "Always" for this one: say why, where the button would be.
    if (destructive || p.always.is_empty()) && !p.never.is_empty() {
        detail = detail.child(text(p.never.clone()).key(format!("{key}-never")).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    }
    body = body.child(detail.child(answers));
    let how = if !keycaps {
        "Press Allow once to allow it, or Deny. Escape here denies too."
    } else if destructive {
        "It cannot be undone: press Allow once to allow it. Command Delete or Escape denies."
    } else {
        "Command Return allows once, Command Delete denies; Escape here denies too."
    };
    let edge = if destructive { t.c.danger.solid } else { t.c.warning.solid };
    let card = col()
        .key(key)
        .role("alertdialog")
        .label(format!("{name} asks to {}", crate::keyboard::asks_to(p)))
        .description(how)
        // The keyboard comes here when the request appears (unless words are being typed): a stop where Return presses nothing.
        .focusable(true)
        .w_full()
        .padding(t.space.at(4.0))
        .radius(t.radius.xl + 4.0)
        .round_as(t);
    // While words are typed in the composer the card does not take the keyboard: its edge says it waits, in full amber.
    let (width, alpha) = if typing { (2.0, 1.0) } else { (1.0, if t.dark { 0.45 } else { 0.4 }) };
    let f = decide.clone();
    settling(raised(t, card).border(width, edge.alpha(alpha)).child(body)).on_key(move |s: &mut App, k: &KeyEvent, _: &mut Tx| match k.key {
        // Escape denies only here, on the card or its answers; anywhere else it never answers a request.
        Key::Escape if !(k.mods.cmd || k.mods.alt || k.mods.ctrl || k.mods.shift) => {
            f(s, neko_protocol::Decision::Deny);
            true
        }
        // Return on the card itself presses nothing (an answer with the keyboard took its own Return already): no default.
        Key::Enter if !k.mods.cmd => true,
        _ => false,
    })
}

/// Claude Code's own question or plan, in the thread where it waits: the same card as in Needs you (`ask_card.rs`). A kitten's is led
/// by its name ("Kitten 1 has a question"), the agent's own by the verb ("Has a question").
#[allow(clippy::too_many_arguments)]
fn person_card(s: &App, t: &Theme, p: &Permission, ask: &neko_protocol::PersonAsk, name: &str, pager: Option<El>, together: Option<bool>, frame: Frame) -> El {
    let item = crate::ask_card::perm_item(&p.id);
    let key = format!("perm-{}", p.id.0);
    let lead = |rest: &str| if name == "Claude" { crate::ask_card::first_upper(rest) } else { format!("{name} {rest}") };
    let (leader, body, label, head) = match ask {
        neko_protocol::PersonAsk::Plan { plan } => (
            lead("has a plan for you to approve"),
            crate::ask_card::plan_answers(s, t, &item, p, plan, None, frame),
            "A plan to approve".to_owned(),
            crate::ask_card::DrawerHead { icon: &crate::icons::LIST, kind: "Plan ready".to_owned(), red: false, title: crate::drawer_ask::plan_title(plan, &p.title), under: None },
        ),
        neko_protocol::PersonAsk::Questions { questions } => {
            let title = match questions.as_slice() {
                [q] => q.question.clone(),
                many => neko_protocol::words::plural(many.len(), "question", "questions"),
            };
            (
                lead("has a question"),
                crate::ask_card::askq_answers(s, t, &item, p, questions, None, together, frame),
                questions.first().map_or_else(|| p.title.clone(), |q| q.question.clone()),
                crate::ask_card::DrawerHead { icon: &crate::icons::HELP, kind: format!("{name} asks"), red: false, title, under: None },
            )
        }
    };
    crate::ask_card::paged_card(t, frame, &key, &leader, None, format!("{leader}: {label}"), body, pager, &head)
}

pub fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Plus and minus figures, in green and red, tabular.
fn figures(t: &Theme, added: u32, removed: u32, style: rune::TextStyle) -> [El; 2] {
    [text(format!("+{added}")).font(tabular(style)).color(t.c.success.fg).a11y_hidden(), text(format!("\u{2212}{removed}")).font(tabular(style)).color(t.c.danger.fg).a11y_hidden()]
}

/// A file's own figures in the receipt's form (the small step, green and red, only the side that says something): a file that
/// only gained lines shows no "\u{2212}0". Review's file headers use the same.
pub fn file_figures(t: &Theme, added: u32, removed: u32) -> Vec<El> {
    let [plus, minus] = figures(t, added, removed, t.ty.xs);
    let mut v = Vec::new();
    if added > 0 {
        v.push(plus);
    }
    if removed > 0 {
        v.push(minus);
    }
    v
}

/// The quiet line a run that changed files ends its fold with: `Changed 3 files · +19 −7 · Review · Undo` (the full receipt, with the
/// files, the folder and the branch, is in the right pane's Overview). A failed run says so first, in red; a stopped or interrupted
/// one says how far it got; an undone run says "now undone" and offers Redo. A run that changed nothing and did not fail has no line,
/// only the one quiet sentence undo sometimes has. A kitten's line has no buttons: its changes are read, and undone through its thread.
///
/// A run that ended because the provider was busy (`busy`) has a card of its own that says so (`busy_card.rs`): its line never says
/// "Failed" and has nothing to say when nothing changed.
pub fn change_line(t: &Theme, r: &Run, o: &Offer, changed: Option<neko_protocol::Changes>, kitten: bool, busy: bool, commit_button: Option<El>) -> Option<El> {
    let failed = r.status == RunStatus::Failed && !busy;
    let key = format!("run-{}", r.id.0);
    let note = |line: &String| text(line.clone()).key(format!("{key}-note")).role("note").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0);
    if changed.is_none() && !failed {
        return o.line.as_ref().map(note);
    }
    let files = |n: u32| neko_protocol::words::plural(n as usize, "file", "files");
    let generated = |n: u32| neko_protocol::words::plural(n as usize, "generated file", "generated files");
    let commit = r.undo.as_ref().filter(|u| u.committed);
    // What it changed, in words: the files a status shows; or, when there are none, the generated files, or the commit it made.
    let what = |c: neko_protocol::Changes| match (c.files, c.generated) {
        (0, 0) => commit.map_or_else(|| "nothing".to_owned(), committed_words),
        (0, g) => generated(g),
        (n, _) => files(n),
    };
    // A failure says what every surface says of one: its word and its cause (`neko_protocol::status`), then what it changed.
    let failure = || crate::briefing::end_words(neko_protocol::briefing::FinishedEnd::Failed, r.reason.as_deref().filter(|w| !w.is_empty()));
    let only_commit = changed.is_some_and(|c| c.files == 0 && c.generated == 0) && commit.is_some();
    let words = match (if busy { RunStatus::Done } else { r.status }, changed) {
        (RunStatus::Failed, Some(c)) => format!("{} \u{b7} changed {}", failure(), what(c)),
        (RunStatus::Failed, None) => failure(),
        (RunStatus::Stopped, Some(c)) => format!("Stopped after changing {}", what(c)),
        (RunStatus::Interrupted, Some(c)) => format!("Interrupted after changing {}", what(c)),
        (_, Some(c)) if only_commit => what(c),
        (_, Some(c)) if o.undone => format!("Changed {}, now undone", what(c)),
        (_, Some(c)) if c.files == 0 => format!("Added {}", what(c)),
        (_, Some(c)) => format!("Changed {}", what(c)),
        _ => "Finished".to_owned(),
    };
    let ink = if failed { t.c.danger.fg } else if o.undone { t.ink_faint() } else { t.ink_muted() };
    let dot = || text("\u{b7}").font(t.ty.sm).color(t.ink_faint()).mx(t.space.at(1.0)).a11y_hidden();
    let mut line = row().key(key.clone()).role("group").label(words.clone()).w_full().min_h(t.control.md).gap(0.0).center_y().flex_wrap().child(text(words).font(t.ty.sm).color(ink).a11y_hidden());
    if let Some(c) = changed.filter(|c| c.files > 0) {
        let mut facts = row().key(format!("{key}-facts")).gap(t.space.at(1.5)).label(format!("{} lines added, {} removed", c.added, c.removed)).role("note").children(figures(t, c.added, c.removed, weight(t.ty.sm, t.ty.semibold)));
        if o.undone {
            facts = facts.opacity(0.6);
        }
        line = line.child(dot()).child(facts);
        // The generated files are one quiet word after the counts, never in them.
        if c.generated > 0 {
            line = line.child(dot()).child(text(generated(c.generated)).key(format!("{key}-generated")).role("note").font(t.ty.sm).color(t.ink_faint()));
        }
    }
    if !kitten {
        if o.review {
            let (task, run) = (r.task.clone(), r.id.clone());
            line = line.child(dot()).child(Button::new(format!("{key}-review"), "Review").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.open_review(&task, Some(run.clone()))).build(t));
        }
        if let Some((action, enabled)) = o.action {
            let run = r.id.clone();
            let words = match action {
                Action::Undo => "Undo",
                Action::Redo => "Redo",
                Action::Revert => "Revert commits",
            };
            let (task, offer) = (r.task.clone(), o.clone());
            line = line.child(dot()).child(Button::new(format!("{key}-{}", words.split(' ').next().unwrap_or(words).to_lowercase()), words).variant(ButtonVariant::Ghost).size(Size::Sm).disabled(!enabled).on_press(move |s: &mut App| s.press_undo(&task, &run, action, &offer)).build(t));
        }
    }
    if let Some(button) = commit_button {
        line = line.child(dot()).child(button);
    }
    let mut out = col().w_full().gap(0.0).child(line);
    // A run that changed files and also committed says which commit, on a line of its own.
    if let (Some(u), false) = (commit, only_commit) {
        out = out.child(text(committed_words(u)).key(format!("{key}-committed")).role("note").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    }
    if let Some(l) = &o.line {
        out = out.child(note(l));
    }
    Some(out)
}

/// What a run's commits read as: "Committed a1cfcc7 · Add multiply", or "Committed 2 commits · last a1cfcc7 · Add multiply".
pub fn committed_words(u: &neko_protocol::RunUndo) -> String {
    match (&u.head, u.commits) {
        (Some(h), 0 | 1) => format!("Committed {} \u{b7} {}", h.id, h.subject),
        (Some(h), n) => format!("Committed {n} commits \u{b7} last {} \u{b7} {}", h.id, h.subject),
        (None, 0 | 1) => "Committed".to_owned(),
        (None, n) => format!("Committed {n} commits"),
    }
}

/// How many steps a run took: its tool calls. The band's chip and the run's own fold both count this, so they agree.
pub fn step_count<'a>(parts: impl Iterator<Item = &'a Part>) -> usize {
    parts.filter(|p| matches!(p.body, PartBody::Tool { .. })).count()
}

/// The band's one word about a run, only while Stop is being honoured (a polite stop takes a few seconds, docs/knowledge/run-guard.md):
/// "Stopping…" in the second ink. No step pill and no breathing dot otherwise: the working ring says it works (one mark per state).
pub fn stopping(s: &App, t: &Theme) -> Option<El> {
    let r = s.book()?.runs.last()?;
    (r.status == RunStatus::Running && s.stopping.contains(&r.id)).then(|| text("Stopping…").key("run-stopping").role("status").label("Stopping").font(t.ty.sm).color(t.ink_muted()))
}

#[cfg(test)]
mod waiting_tests {
    use super::*;
    use crate::status_mark::Mark;

    #[test]
    fn a_question_or_plan_waiting_on_the_person_has_the_needs_you_mark_not_a_ring() {
        for name in ["AskUserQuestion", "ExitPlanMode"] {
            assert_eq!(step_mark(name, ToolState::Running), Mark::NeedsYou, "{name}");
            assert_eq!(step_mark(name, ToolState::Done), Mark::Done, "answered, it is a tick like any step");
        }
        assert_eq!(step_mark("Bash", ToolState::Running), Mark::Working, "other running steps keep the turning ring");
    }
}
