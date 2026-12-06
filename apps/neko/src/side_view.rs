//! What side questions, forks and comments look like (docs/knowledge/side-and-fork.md): the side panel over the thread's composer, the
//! fork menu under a message's Fork button, the small bar over a selection, and the quiet "Forked from" and "Forked into" lines.

use neko_protocol::{Part, PartBody, RunId, SideState};
use rune::{Align, El, Side, col, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::state::App;
use crate::ui::agent::{PressTx, icon_button};
use crate::ui::base::{Shape, Theme, paint};
use crate::ui::button::Button;
use crate::ui::icons;
use crate::ui::input::Input;

/// The composer's key: what floats over it is placed against it.
const BOX: &str = "reply";
const PANEL_W: f32 = 380.0;

/// The side question panel of the thread in view: a card over the composer, a named region. Closing it discards it (a line asks first
/// when it holds an answer).
pub fn panel(s: &App, t: &Theme, layer: &mut Vec<El>) {
    let Some(p) = s.side_panel() else { return };
    let working = p.state == Some(SideState::Working);
    let mut body = col().w_full().gap(t.space.at(2.5));
    body = body.child(text("Asked in a copy of this conversation. It can read your files, change nothing, and stays out of the thread.").key("side-note").font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0));
    if let Some(c) = &p.context {
        let shown: String = c.chars().take(240).collect();
        body = body.child(
            row().key("side-context").role("note").label(format!("About: {shown}")).w_full().pl(t.space.at(2.0)).border_sides([0.0, 0.0, 0.0, 2.0], t.c.line).child(text(shown).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).a11y_hidden()),
        );
    }
    if let Some(q) = &p.asked {
        body = body.child(text(q.clone()).key("side-asked").font(weight(t.ty.md, t.ty.medium)).color(t.ink()).wrap().min_w(0.0).selectable(true));
    }
    if p.state.is_some() {
        let answer: El = if p.answer.trim().is_empty() {
            let line = match p.state {
                Some(SideState::Working) => "Thinking…".to_owned(),
                Some(SideState::Failed) => p.note.clone().unwrap_or_else(|| "It could not answer.".to_owned()),
                Some(SideState::Stopped) => "Stopped.".to_owned(),
                _ => "No answer.".to_owned(),
            };
            text(line).key("side-answer-empty").role("status").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0)
        } else {
            let mut a = col().key("side-answer").role("note").label("Answer").w_full().gap(t.space.at(1.5)).child(crate::ui::response::Response::new("side-answer-words", p.answer.clone()).streaming(working).selectable(!working).column(PANEL_W - 2.0 * t.metrics.panel).build(t));
            if let (Some(SideState::Failed), Some(n)) = (p.state, &p.note) {
                a = a.child(text(n.clone()).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
            }
            a
        };
        body = body.child(answer);
    }
    // The box: a follow-up question is another side question, in a fresh copy of the same conversation.
    let field = Input::new("side-input", &p.input, |s: &mut App| s.side_input_mut())
        .name("Side question")
        .placeholder(if p.asked.is_some() { "Ask another" } else { "Ask a side question" })
        .on_submit(|s: &mut App| s.side_ask())
        .build(t);
    body = body.child(field);
    let can_add = !p.answer.trim().is_empty() && !working;
    let actions = row()
        .key("side-actions")
        .w_full()
        .gap(t.space.at(2.0))
        .center_y()
        .child(if working {
            Button::new("side-stop", "Stop").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(|s: &mut App| s.side_close(true)).build(t)
        } else {
            Button::new("side-ask", "Ask").variant(ButtonVariant::Default).size(Size::Sm).disabled(p.input.text.trim().is_empty()).on_press(|s: &mut App| s.side_ask()).build(t)
        })
        .child(rune::el().grow(1.0))
        .child(Button::new("side-add", "Add to thread").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(!can_add).on_press(|s: &mut App| s.side_add_to_thread()).build(t));
    body = body.child(actions);
    if p.confirm {
        body = body.child(
            row()
                .key("side-confirm")
                .role("alert")
                .label("Discard this answer?")
                .w_full()
                .gap(t.space.at(2.0))
                .center_y()
                .child(text("Discard this answer?").font(t.ty.sm).color(t.ink()).a11y_hidden())
                .child(rune::el().grow(1.0))
                .child(Button::new("side-keep", "Keep").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| {
                    if let Some(p) = s.open.clone().and_then(|t| s.side.panels.get_mut(&t)) {
                        p.confirm = false;
                    }
                }).build(t))
                .child(Button::new("side-discard", "Discard").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(|s: &mut App| s.side_close(true)).build(t)),
        );
    }
    let close: PressTx<App> = std::rc::Rc::new(|s: &mut App, _: &mut rune::Tx| s.side_close(false));
    let head = row()
        .w_full()
        .center_y()
        .child(text("Side question").font(weight(t.ty.md, t.ty.semibold)).color(t.c.floating.fg).role("heading").level(3).grow(1.0))
        .child(icon_button(t, "side-close", "Close the side question", &icons::CLOSE, None, false, Some(close)));
    let card = paint(col().key("side-panel").role("region").label("Side question").w(PANEL_W).max_h(430.0).padding(t.metrics.panel).gap(t.space.at(2.5)).radius(t.radius.lg).round_as(t), &t.mat.floating.base).child(head).child(body);
    layer.push(card.anchored_fit(BOX.to_owned(), Side::Top, Align::End, t.space.at(1.5)));
}

/// The small Fork button of a message: opens the fork menu under it. A kitten's says it cannot be forked.
pub fn fork_button(t: &Theme, key: &str, task: &neko_protocol::TaskId, run: Option<RunId>) -> El {
    let (id, anchor) = (task.clone(), format!("fork-{key}"));
    let at = anchor.clone();
    let press: PressTx<App> = std::rc::Rc::new(move |s: &mut App, _: &mut rune::Tx| {
        let same = s.side.fork_menu.as_ref().is_some_and(|m| m.anchor == at);
        s.side.fork_menu = if same { None } else { Some(crate::side::ForkMenu { task: id.clone(), run: run.clone(), anchor: at.clone() }) };
    });
    icon_button(t, &anchor, "Fork from here", &crate::icons::BRANCH, None, false, Some(press))
}

/// The fork menu: Fork, Fork with a summary (or, for a kitten, why not), hung under the button it opened from.
pub fn fork_menu(s: &App, t: &Theme, layer: &mut Vec<El>) {
    let Some(m) = &s.side.fork_menu else { return };
    let mut rows = col().key("fork-menu").role("menu").label("Fork from here").padding(t.space.at(1.0)).gap(t.space.at(0.5)).w(260.0).radius(t.radius.lg).round_as(t);
    match &m.run {
        Some(run) => {
            let (a, b) = (run.clone(), run.clone());
            rows = rows
                .child(Button::new("fork-full", "Fork").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.fork_at(Some(a.clone()), false)).build(t))
                .child(text("A new thread with this conversation and its own copy of the files.").font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0).px(t.space.at(2.0)))
                .child(Button::new("fork-summary", "Fork with a summary").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.fork_at(Some(b.clone()), true)).build(t))
                .child(text("Starts fresh from a short summary Neko writes.").font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0).px(t.space.at(2.0)));
        }
        None => {
            rows = rows.child(text("A kitten can't be forked. Fork its thread.").key("fork-kitten").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).padding(t.space.at(2.0)));
        }
    }
    let anchor = m.anchor.clone();
    layer.push(paint(rows, &t.mat.floating.base).anchored_fit(anchor, Side::Bottom, Align::End, t.space.at(1.0)));
}

/// The bar over a selection in the conversation: Comment, Side question, Fork from here. A press leaves the selection as it is, so
/// the words are still there to be read.
pub fn selection_bar(s: &App, t: &Theme, layer: &mut Vec<El>) {
    let Some(sel) = s.side.selection.as_ref().filter(|x| Some(&x.task) == s.open.as_ref()) else { return };
    if s.side_panel().is_some() || s.side.fork_menu.is_some() || s.open_task().is_none_or(|t| t.subagent.is_some()) {
        return;
    }
    let key = |k: &str| k.to_owned();
    let bar = row()
        .key(key("selection-bar"))
        .role("toolbar")
        .label("Selected text")
        .gap(t.space.at(1.0))
        .padding(t.space.at(1.0))
        .center_y()
        .radius(t.radius.lg)
        .round_as(t)
        .child(Button::new("selection-comment", "Comment").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| {
            s.comment_selection();
        }).build(t).keeps_text_selection())
        .child(Button::new("selection-side", "Side question").variant(ButtonVariant::Ghost).size(Size::Sm).disabled(!s.side_ready()).on_press(|s: &mut App| {
            s.side_open(None);
        }).build(t).keeps_text_selection())
        .child(Button::new("selection-fork", "Fork from here").variant(ButtonVariant::Ghost).size(Size::Sm).disabled(sel.run.is_none() && s.fork_run().is_none()).on_press(|s: &mut App| {
            s.fork_menu_here();
        }).build(t).keeps_text_selection());
    layer.push(paint(bar, &t.mat.floating.base).anchored_fit(BOX.to_owned(), Side::Top, Align::Start, t.space.at(1.5)));
}

/// The quiet line where a thread was forked: "Forked from Fix login · today at 14:05 · Open" in the new thread, "Forked into Fix login ·
/// Open" in the one it came from. The title is the other thread's as it is now.
pub fn forked_note(s: &App, t: &Theme, p: &Part) -> Option<El> {
    let PartBody::Forked { into, thread, title, at_ms, summary, note, .. } = &p.body else { return None };
    let now = crate::task_view::cut_middle(s.tasks.iter().find(|x| x.id == *thread).map_or(title.as_str(), |x| x.title.as_str()), 44);
    let mut said = if *into {
        format!("Forked into {now}")
    } else {
        format!("Forked from {now} \u{b7} {}", crate::clock::added(*at_ms, s.now_ms, s.utc_offset_s))
    };
    if *summary {
        said.push_str(" \u{b7} from a summary");
    }
    if let Some(n) = note {
        said.push_str(&format!(" \u{b7} {n}"));
    }
    let key = crate::task_view::kk(format!("forked-{}", p.seq));
    let hair = || rune::el().grow(1.0).h(1.0).fill(t.c.line);
    let exists = s.tasks.iter().any(|x| x.id == *thread);
    let id = thread.clone();
    let mut line = row()
        .key(key.clone())
        .role("note")
        .label(said.clone())
        .w_full()
        .min_h(t.control.md)
        .gap(t.space.at(3.0))
        .center_y()
        .child(hair())
        .child(text(said).font(t.ty.xs).color(t.ink_muted()).wrap().max_w(520.0).min_w(0.0).shrink().a11y_hidden());
    if exists {
        line = line.child(Button::new(format!("{key}-open"), "Open").variant(ButtonVariant::Link).size(Size::Sm).on_press(move |s: &mut App| s.open_task_id(&id)).build(t));
    }
    Some(line.child(hair()))
}

/// The number of the part a text's key names (`part-12-words` and `part-12-answer` are the part 12's).
pub fn seq_of(key: &str) -> Option<u64> {
    let k = key.strip_prefix("pane-").unwrap_or(key).strip_prefix("part-")?;
    k.split('-').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::seq_of;

    #[test]
    fn a_selected_texts_key_names_its_part() {
        assert_eq!(seq_of("part-12-words"), Some(12));
        assert_eq!(seq_of("part-7-answer-p3"), Some(7));
        assert_eq!(seq_of("pane-part-3-words"), Some(3));
        assert_eq!(seq_of("task-words"), None);
    }
}

/// What a forked thread carries, under a fold: the source's turns up to the fork point, read only and dimmed ("Carried from Tidy the
/// project · 3 turns"), or, for a fork from a summary, the summary that was sent as its first message.
pub fn carried(s: &App, t: &Theme, thread: &neko_protocol::TaskId, title: &str, run: Option<&RunId>, summary: bool, sent: Option<&str>) -> Option<El> {
    let name = crate::task_view::cut_middle(s.tasks.iter().find(|x| x.id == *thread).map_or(title, |x| x.title.as_str()), 44);
    let key = crate::task_view::kk("carried".to_owned());
    let mut body: Vec<El> = Vec::new();
    let label;
    let meta;
    if summary {
        label = format!("Summary from {name}");
        meta = Some("sent as the first message".to_owned());
        if let Some(w) = sent {
            body.push(text(w.to_owned()).key(format!("{key}-summary")).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).selectable(true));
        }
    } else {
        let book = s.books.get(thread)?;
        let upto = run.and_then(|r| book.runs.iter().position(|x| x.id == *r)).unwrap_or(book.runs.len().saturating_sub(1));
        let included: Vec<&RunId> = book.runs.iter().take(upto + 1).map(|r| &r.id).collect();
        let first = s.tasks.iter().find(|x| x.id == *thread).map(|x| x.words.clone()).unwrap_or_default();
        let mut turns = 0;
        if !first.trim().is_empty() {
            turns += 1;
            body.push(text(first).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).selectable(true));
        }
        for p in book.parts.iter().filter(|p| p.run.as_ref().is_none_or(|r| included.contains(&r))) {
            match &p.body {
                PartBody::Person { text: w } if !w.trim().is_empty() => {
                    turns += 1;
                    body.push(text(format!("You: {w}")).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).selectable(true));
                }
                PartBody::Agent { text: w, done: true } if !w.trim().is_empty() => body.push(text(w.clone()).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0).selectable(true)),
                _ => {}
            }
        }
        label = format!("Carried from {name}");
        meta = Some(neko_protocol::words::plural(turns.max(1), "turn", "turns"));
    }
    let open = s.is_open(&key);
    let k = key.clone();
    let mut line = crate::ui::agent::FoldLine::<App>::new(key.clone(), label, open).indent(false).on_toggle(move |s: &mut App| s.flip(&k));
    if let Some(m) = meta {
        line = line.meta(m);
    }
    let inner = if open { vec![col().key(format!("{key}-body")).w_full().gap(t.space.at(2.0)).pl(t.space.at(3.0)).opacity(0.75).children(body)] } else { Vec::new() };
    Some(line.build(t, inner))
}
