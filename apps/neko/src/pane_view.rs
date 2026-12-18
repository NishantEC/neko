//! The right pane (docs/knowledge/app-shell.md, "The right pane"): a header of tabs on the band's line, then the tab's body. Overview
//! says in a few seconds what needs the person, which kittens work, what changed, where and on what branch, what the thread waits on
//! and what it used. Changes is the diff (`review_view.rs`). A kitten's tab is its own conversation, read here. The state and the
//! words are `pane.rs`.
//!
//! Docked, the pane is a region of the window (rune-ui's Split) inside the window's grey card, a hairline at its edge; in a
//! window under 1150 points it is a sheet over the conversation's right edge. Either way the same header and body are drawn.

use std::rc::Rc;

use neko_protocol::undo::{Action, Offer};
use neko_protocol::{DiffSource, NeedsItem, Need, Overview, Task, TaskId, TaskStatus};
use rune::{El, Tx, col, el, row, text};
use rune_ui_style::{ButtonVariant, tabular, weight};

use crate::pane::Tab;
use crate::state::App;
use crate::subagents::{kitten_word, name, order_words, place_words};
use crate::subagents_view::{still_ring, status_glyph};
use crate::ui::agent::{PressTx, icon_button, mono};
use crate::ui::base::{Shape, Size, States, Theme, glyph, paint_state};
use crate::ui::button::Button;
use crate::ui::icons;
use crate::ui::tabs::{Tabs, TabsVariant};
use crate::view::BAND;

/// A section's heading: its words, and how many are in it.
pub(crate) fn heading(t: &Theme, key: &str, words: &str, count: Option<usize>) -> El {
    let mut h = row().key(key.to_owned()).w_full().gap(t.space.at(1.5)).center_y().child(text(words.to_owned()).role("heading").level(3).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink_muted()));
    if let Some(n) = count {
        h = h.child(text(n.to_string()).font(tabular(t.ty.sm)).color(t.ink_faint()).a11y_hidden());
    }
    h
}

/// A section: its heading, then its rows.
pub(crate) fn section(t: &Theme, key: &str, words: &str, count: Option<usize>, rows: Vec<El>) -> El {
    col().key(key.to_owned()).role("group").label(words.to_owned()).w_full().gap(t.space.at(1.5)).child(heading(t, &format!("{key}-heading"), words, count)).children(rows)
}

/// The age of a thing, in a few words.
pub(crate) fn age(s: &App, ms: i64) -> String {
    crate::view::since(s, ms)
}

/// A row that opens something: the row material's hover and focus ring, a button's role.
pub(crate) fn press_row(t: &Theme, key: String, label: String, h: f32) -> El {
    let r = row().key(key).role("button").label(label).focusable(true).w_full().h(h).px(t.space.at(1.5)).gap(t.space.at(2.0)).center_y().radius(t.radius.md).round_as(t).hover_group();
    paint_state(r, &t.mat.row, States::default())
}

/// A small word-button in a row's right slot.
fn slot_button(t: &Theme, key: String, words: &str, name: &str, v: ButtonVariant, f: impl Fn(&mut App) + 'static) -> El {
    // The name on the button itself (`controls.rs`), not on the hit area round it.
    crate::controls::Control::<App>::new(key, words).name(name).variant(v).size(Size::Sm).on_press(f).build(t)
}

// ---- Overview -------------------------------------------------------------------------------------------------------------------------

/// What waits for the person in this thread, its kittens' too: an amber dot, what is asked, how long ago; the answers show under the pointer.
fn needs(s: &App, t: &Theme, root: &TaskId) -> Option<El> {
    let items: Vec<&NeedsItem> = s.visible_needs().into_iter().filter(|i| !i.task.0.is_empty() && &s.root_of(&i.task) == root).collect();
    if items.is_empty() {
        return None;
    }
    let mut rows = Vec::new();
    for item in &items {
        let key = format!("pane-need-{}", item.id.replace(':', "-"));
        let words = match (&item.subagent, &item.need) {
            (Some(n), Need::Permission { .. }) => format!("{} asks: {}", name(n), crate::needs_view::what(item)),
            (Some(n), _) => format!("{}: {}", name(n), crate::needs_view::what(item)),
            (None, _) => crate::needs_view::what(item),
        };
        let since = age(s, item.since_ms);
        // A list item, not a button: it holds its own answers (never buttons inside a button). A press or Return still opens it.
        let mut line = press_row(t, key.clone(), format!("{words}, {since}"), t.control.md + 4.0).role("listitem");
        let target = item.subagent.as_ref().map(|_| item.task.clone());
        line = line.child(el().size(8.0, 8.0).radius(4.0).fill(t.c.warning.fg).a11y_hidden());
        line = line.child(text(words).font(t.ty.sm).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden());
        // The age gives way to the answers under the pointer, as a thread's row gives way to its menu.
        let slot_w = if matches!(&item.need, Need::Permission { permission } if permission.draft.is_none()) { 138.0 } else { 36.0 };
        let said = row().absolute(0.0, 0.0).size(slot_w, t.control.md).justify_end().center_y().child(text(since).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden()).group_opacity(1.0, 0.0);
        let mut acts = row().absolute(0.0, 0.0).size(slot_w, t.control.md).justify_end().center_y().gap(t.space.at(1.0)).group_opacity(0.0, 1.0);
        // A draft is sent or skipped on its own card, never from a quick button.
        if let Need::Permission { permission } = &item.need
            && permission.draft.is_none()
        {
            let (a, b) = (item.id.clone(), item.id.clone());
            let destructive = permission.destructive;
            let [allow_name, _, deny_name] = crate::keyboard::answer_names(permission);
            acts = acts
                .child(slot_button(t, format!("{key}-allow"), "Allow once", &allow_name, if destructive { ButtonVariant::Destructive } else { ButtonVariant::Secondary }, move |s: &mut App| s.answer_need(&a, neko_protocol::Decision::AllowOnce)))
                .child(slot_button(t, format!("{key}-deny"), "Deny", &deny_name, ButtonVariant::Ghost, move |s: &mut App| s.answer_need(&b, neko_protocol::Decision::Deny)));
        }
        line = line.child(el().size(slot_w, t.control.md).child(said).child(acts));
        rows.push(line.on_press(move |s: &mut App| match &target {
            Some(k) => s.open_kitten_tab(k),
            None => s.close_sheet(),
        }));
    }
    Some(section(t, "pane-needs", "Inbox", Some(items.len()), rows))
}

/// The "always" rules this thread and its kittens hold: what each lets go ahead, when it was answered, and Remove (it stops applying
/// at the next request). Nothing here but the person's own answers (docs/knowledge/permissions.md, "Rules in this thread").
fn rules(s: &App, t: &Theme, root: &TaskId) -> Option<El> {
    let list = s.pane.rules.get(root).filter(|l| !l.is_empty())?;
    let mut rows = Vec::new();
    for (i, r) in list.iter().enumerate() {
        let key = format!("pane-rule-{i}");
        let from = s.tasks.iter().find(|x| x.id == r.task).and_then(|x| x.subagent_name()).filter(|_| &r.task != root);
        let since = age(s, r.at_ms);
        let said = match &from {
            Some(k) => format!("Always allow {}, answered on {k}, {since}", r.words),
            None => format!("Always allow {}, {since}", r.words),
        };
        let id = r.permission.clone();
        let words = format!("Always allow {}", r.words);
        let mut line = row().key(key.clone()).role("listitem").label(said).w_full().min_h(t.control.md + 4.0).px(t.space.at(1.5)).gap(t.space.at(2.0)).center_y();
        line = line.child(text(words).font(t.ty.sm).color(t.ink()).wrap().grow(1.0).min_w(0.0).a11y_hidden());
        line = line.child(text(from.map_or(since.clone(), |k| format!("{k} \u{b7} {since}"))).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
        let name = format!("Remove the rule: always allow {}", r.words);
        line = line.child(slot_button(t, format!("{key}-remove"), "Remove", &name, ButtonVariant::Ghost, move |s: &mut App| s.remove_rule(&id)));
        rows.push(line);
    }
    let body = col().key("pane-rules-list").role("list").label("Rules in this thread").w_full().gap(0.0).children(rows);
    let note = text("A rule is for this thread and its kittens, nothing wider. A removed rule asks again at the next request.").key("pane-rules-note").font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0);
    Some(section(t, "pane-rules", "Rules in this thread", Some(list.len()), vec![body, note]))
}

/// The kittens of the thread as a tree, numbered `1`, `1.1`, `1.2`, each step in 12 points.
fn kittens(s: &App, t: &Theme, root: &TaskId) -> Option<El> {
    let mut list: Vec<&Task> = s.tasks.iter().filter(|x| x.subagent.as_ref().is_some_and(|o| &o.root == root)).collect();
    if list.is_empty() {
        return None;
    }
    list.sort_by_key(|x| x.subagent.as_ref().map(|o| o.number.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>()));
    let mut rows = Vec::new();
    for k in &list {
        let Some(of) = &k.subagent else { continue };
        let who = name(&of.number);
        let word = kitten_word(k);
        let depth = of.number.matches('.').count() as f32;
        // The model the run reported (the one that did most of its work, else the one it began on); nothing while that is not known.
        let model = s.books.get(&k.id).and_then(|b| b.runs.last()).and_then(|r| r.usage.as_ref().and_then(|u| u.model.clone()).or_else(|| r.model.clone())).filter(|m| !m.trim().is_empty());
        // Where it works and where it stands in line come first: they are what the person came for, and the model is what gives way
        // when the line is cut.
        let mut facts: Vec<String> = Vec::new();
        facts.push(place_words(k).replace("\u{b7} branch ", "\u{b7} "));
        let order = order_words(k);
        // A kitten that waits its turn has not run: its line is where it works and whom it follows.
        let waiting_in_line = order.is_some();
        facts.extend(order);
        if !waiting_in_line {
            facts.extend(model);
        }
        let key = format!("pane-kitten-{}", of.number);
        let label = format!("{who}: {}, {word}, {}", k.title, age(s, k.created_ms));
        let live = k.is_live_subagent();
        let id = k.id.clone();
        // A list item, not a button: a live kitten's row holds its Stop (never a button inside a button). A press still opens it.
        let mut line = press_row(t, key.clone(), label, t.control.lg + 8.0).role("listitem").grow(1.0).min_w(0.0);
        // Its provider's mark, with a dot while it is live (T3 Code's lineage); the still status glyph for the rest.
        let dot = match k.status {
            TaskStatus::Working => Some(t.c.accent.fg),
            TaskStatus::NeedsYou | TaskStatus::Asked => Some(t.c.warning.fg),
            TaskStatus::Failed => Some(t.c.danger.fg),
            _ => None,
        };
        let runtime = s.provider_of(k);
        line = line.child(crate::provider_mark::with_dot(t, &format!("{key}-mark"), &runtime, t.control.icon, dot, crate::sidebar::pane_bg(t)));
        let first = row().w_full().gap(t.space.at(1.5)).center_y().child(text(who.clone()).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).a11y_hidden()).child(text(k.title.clone()).font(t.ty.sm).color(t.ink_muted()).truncate().min_w(0.0).grow(1.0).a11y_hidden());
        let second = text(facts.join(" \u{b7} ")).font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0).a11y_hidden();
        line = line.child(col().grow(1.0).min_w(0.0).gap(1.0).child(first).child(second));
        // The state word at the right; under the pointer a live kitten shows Stop in its place.
        let ink = match k.status {
            TaskStatus::Working => t.c.accent.fg,
            TaskStatus::NeedsYou | TaskStatus::Asked => t.c.warning.fg,
            TaskStatus::Failed => t.c.danger.fg,
            _ => t.ink_muted(),
        };
        let w = 96.0;
        let said = row()
            .absolute(0.0, 0.0)
            .size(w, t.control.md)
            .justify_end()
            .center_y()
            .gap(t.space.at(1.5))
            .child(text(word).font(weight(t.ty.xs, t.ty.medium)).color(ink).a11y_hidden())
            .child(text(age(s, k.created_ms)).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
        let mut slot = el().size(w, t.control.md);
        if live {
            let sid = id.clone();
            let stop = row().absolute(0.0, 0.0).size(w, t.control.md).justify_end().center_y().child(slot_button(t, format!("{key}-stop"), "Stop", &format!("Stop {who}"), ButtonVariant::Ghost, move |s: &mut App| s.stop_task(&sid)));
            slot = slot.child(said.group_opacity(1.0, 0.0)).child(stop.group_opacity(0.0, 1.0));
        } else {
            slot = slot.child(said);
        }
        line = line.child(slot);
        // Each step down the tree is 12 points in.
        rows.push(row().w_full().pl(depth * 12.0).child(line.on_press(move |s: &mut App| s.open_kitten_tab(&id))));
    }
    Some(section(t, "pane-kittens", "Kittens", Some(list.len()), rows))
}

/// The newest run of the thread that offers Undo or Redo, with what it offers.
fn offered(s: &App, root: &TaskId) -> Option<(neko_protocol::RunId, Offer)> {
    offered_for(s, root, None)
}

/// What a run offers (`run`), else what the newest run that offers Undo or Redo offers.
pub fn offered_for(s: &App, root: &TaskId, run: Option<&neko_protocol::RunId>) -> Option<(neko_protocol::RunId, Offer)> {
    let b = s.books.get(root)?;
    let all = neko_protocol::undo::offers_after(&b.runs, &neko_protocol::undo::landed_ms(&b.parts));
    let (id, mut offer) = match run {
        Some(id) => b.runs.iter().zip(all).find(|(r, _)| &r.id == id).map(|(r, o)| (r.id.clone(), o)),
        None => b.runs.iter().zip(all).rev().find(|(_, o)| o.action.is_some()).map(|(r, o)| (r.id.clone(), o)),
    }?;
    // While a run of the thread goes the daemon refuses Undo, Redo and Revert: the button is off and the line says why.
    if let (Some(why), Some((_, enabled))) = (s.busy_words(root), offer.action.as_mut()) {
        *enabled = false;
        offer.line = Some(why.to_owned());
    }
    Some((id, offer))
}

/// A file with its own counts: name in mono, cut in the middle, then only the figures that say something.
fn file_line(t: &Theme, key: String, path: &str, counts: Option<(u32, u32)>, muted: bool) -> El {
    let mut line = row()
        .key(key)
        .role("listitem")
        .label(match counts {
            Some((a, b)) => format!("{path}, {a} added, {b} removed"),
            None => path.to_owned(),
        })
        .w_full()
        .h(t.control.md)
        .gap(t.space.at(2.0))
        .center_y()
        .child(glyph(&icons::FILE, t.control.icon_sm, t.ink_faint()))
        .child(text(path.to_owned()).font(mono(t, t.ty.sm)).color(if muted { t.ink_muted() } else { t.ink() }).truncate_middle().min_w(0.0).grow(1.0).a11y_hidden());
    if let Some((a, b)) = counts {
        line = line.children(crate::turn::file_figures(t, a, b));
    }
    line
}

/// How many files Overview lists before "Show all".
const FILES: usize = 5;

/// "+9 −1 · 2 files", as one line of figures (the label says it in words).
fn figures_line(t: &Theme, key: &str, c: neko_protocol::Changes, undone: bool) -> El {
    let figures = row()
        .key(key.to_owned())
        .role("note")
        .label(format!("{} changed, {} lines added, {} removed{}", crate::pane::files_words(c.files), c.added, c.removed, if undone { ", now undone" } else { "" }))
        .gap(t.space.at(2.0))
        .center_y()
        .child(text(format!("+{}", c.added)).font(weight(tabular(t.ty.sm), t.ty.semibold)).color(t.c.success.fg).a11y_hidden())
        .child(text(format!("\u{2212}{}", c.removed)).font(weight(tabular(t.ty.sm), t.ty.semibold)).color(t.c.danger.fg).a11y_hidden())
        .child(text(format!("\u{b7} {}", crate::pane::files_words(c.files))).font(t.ty.sm).color(t.ink_muted()).a11y_hidden());
    if undone { figures.child(text("\u{b7} now undone").font(t.ty.sm).color(t.ink_muted()).a11y_hidden()) } else { figures }
}

/// The generated files, as one quiet line at the end of a list; it opens the Changes tab on `source`, where they are listed last.
fn generated_line(t: &Theme, key: &str, n: u32, source: DiffSource) -> El {
    let words = neko_protocol::words::plural(n as usize, "generated file", "generated files");
    row().key(format!("{key}-row")).child(Button::<App>::new(key.to_owned(), words).variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.open_changes_source(source)).build(t))
}

/// The first files of a list (generated ones never), each with its own counts.
fn file_list(t: &Theme, files: &[neko_protocol::DiffFile], undone: bool) -> El {
    let mut list = col().key("pane-changes-files").role("list").label("Files changed").w_full();
    for (i, f) in files.iter().filter(|f| !f.generated).take(FILES).enumerate() {
        list = list.child(file_line(t, format!("pane-file-{i}"), &crate::review_view::file_label(f), (!f.binary).then_some((f.added, f.removed)), undone));
    }
    list
}

/// What the thread changed: the figures, the first files, Review, Undo or Redo, and the one quiet line undo sometimes has. Once the
/// thread's branch holds commits, it says what is committed and what is not, apart.
fn changes(s: &App, t: &Theme, root: &TaskId, o: Option<&Overview>) -> Option<El> {
    let c = o.and_then(|o| o.changes.as_ref()).filter(|c| !c.files.is_empty());
    let committed = o.and_then(|o| o.committed.as_ref());
    let offer = offered(s, root);
    if c.is_none() && committed.is_none() && offer.is_none() {
        return None;
    }
    let mut body = Vec::new();
    // Landed in main heads the block: what follows is in main already.
    body.extend(crate::ship_view::landed_in(s, t, root));
    let undone = offer.as_ref().is_some_and(|(_, o)| o.undone);
    if let (Some(done), Some(o)) = (committed, o) {
        // Committed on the thread's branch, and what is still loose in the folder.
        body.push(text(format!("Committed on {}", done.branch)).key("pane-committed").role("note").font(t.ty.sm).color(t.ink_muted()).truncate_middle().min_w(0.0));
        body.push(figures_line(t, "pane-committed-figures", done.changes, false));
        let loose = o.uncommitted.unwrap_or_default();
        // Everything committed: the Overview says only that ("Not committed \u{b7} nothing" beside "Committed" said two things at once).
        if loose.files > 0 || loose.generated > 0 {
            body.push(text("Not committed").key("pane-uncommitted").role("note").font(t.ty.sm).color(t.ink_muted()));
            if loose.files > 0 {
                body.push(figures_line(t, "pane-uncommitted-figures", loose, false));
                body.push(file_list(t, &o.uncommitted_files, false));
                if loose.files as usize > FILES {
                    body.push(row().child(Button::<App>::new("pane-changes-all", format!("Show all {}", loose.files)).variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.open_changes_source(DiffSource::Uncommitted)).build(t)));
                }
            }
            if loose.generated > 0 {
                body.push(generated_line(t, "pane-generated", loose.generated, DiffSource::Uncommitted));
            }
        }
    } else if let Some(c) = c {
        let shown = c.source_files().count() as u32;
        let counts = neko_protocol::Changes { files: shown, added: c.added, removed: c.removed, generated: c.generated() };
        if shown > 0 {
            body.push(figures_line(t, "pane-changes-figures", counts, undone));
            body.push(file_list(t, &c.files, undone));
            if shown as usize > FILES {
                body.push(row().child(Button::<App>::new("pane-changes-all", format!("Show all {shown}")).variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.open_changes_source(DiffSource::Thread)).build(t)));
            }
        }
        if counts.generated > 0 {
            body.push(generated_line(t, "pane-generated", counts.generated, DiffSource::Thread));
        }
    }
    // The landing is the newest action while it stands: its Undo is the Overview's, with the same words and the same question.
    let landing = offer.as_ref().filter(|(_, o)| o.line.as_deref() == Some(neko_protocol::undo::LINE_LANDED_FIRST)).and_then(|_| s.newest_landing(root));
    if landing.is_none()
        && let Some((_, offer)) = &offer
        && let Some(line) = &offer.line
    {
        body.push(text(line.clone()).key("pane-changes-note").role("note").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    let landing_pending = landing.as_ref().is_some_and(|(part, _, _)| s.landed_pending(root, part));
    let mut actions = row().key("pane-changes-actions").w_full().gap(t.space.at(2.0)).center_y().flex_wrap();
    actions = actions.child(Button::<App>::new("overview-review", "Review").variant(ButtonVariant::Secondary).size(Size::Sm).icon(&icons::FILE_CODE).on_press(|s: &mut App| s.open_changes(None)).build(t));
    if let Some((part, kind, base)) = landing {
        let root = root.clone();
        let words = match kind {
            Some(neko_protocol::land::LandUndoKind::Revert) => format!("Revert on {base}"),
            _ => "Undo".to_owned(),
        };
        let off = kind.is_none() || s.busy_words(&root).is_some();
        actions = actions.child(
            Button::<App>::new("overview-undo-land", words)
                .variant(ButtonVariant::Secondary)
                .size(Size::Sm)
                .icon(&icons::RESTORE)
                .disabled(off)
                .on_press(move |s: &mut App| {
                    if let Some(k) = kind {
                        s.press_undo_land(&root, &part, k);
                    }
                })
                .build(t),
        );
    } else if let Some((run, offer)) = offer
        && let Some((action, enabled)) = offer.action
    {
        let root = root.clone();
        let (words, icon, key) = match action {
            Action::Undo => ("Undo last run", &icons::RESTORE, "overview-undo"),
            Action::Redo => ("Redo", &icons::RETRY, "overview-redo"),
            Action::Revert => ("Revert commits", &icons::RESTORE, "overview-revert"),
        };
        actions = actions.child(Button::<App>::new(key, words).variant(ButtonVariant::Secondary).size(Size::Sm).icon(icon).disabled(!enabled).on_press(move |s: &mut App| s.press_undo(&root, &run, action, &offer)).build(t));
    }
    actions = actions.children(crate::ship_view::commit_button(s, t, root, "overview-commit", ButtonVariant::Secondary));
    if landing_pending {
        body.push(text(crate::ship_view::CHECKING).key("pane-changes-checking").role("note").font(t.ty.sm).color(t.ink_muted()));
    }
    body.push(actions);
    // The thread's own branch, when it is ahead of the one it began from; once it is in, "Landed in main".
    body.extend(crate::land_view::land_row(s, t, root, "overview"));
    // Open pull request…, beside Land, when there is a branch to open one for (or why there is not).
    body.extend(crate::pr_view::open_row(s, t, root, "overview"));
    Some(col().key("pane-changes").role("group").label("Changes").w_full().gap(t.space.at(2.5)).child(heading(t, "pane-changes-heading", "Changes", None)).children(body))
}

/// A label and its value, on one line.
pub(crate) fn fact(t: &Theme, key: &str, label: &str, value: El, end: Vec<El>) -> El {
    let mut r = row().key(key.to_owned()).w_full().min_h(t.control.md).gap(t.space.at(2.0)).center_y().child(text(label.to_owned()).font(t.ty.sm).color(t.ink_faint()).w(52.0).a11y_hidden());
    r = r.child(value);
    r.child(el().grow(1.0)).children(end)
}

/// "acme-calc · its own copy" when the thread works in a copy of its project's folder (its folder differs from the project's);
/// just the project's name while it works in the project's own folder outside home (the copy is not made yet);
/// `None` when it works in the project's own folder under home (shown as `~/…`) or has no project folder.
pub(crate) fn folder_words(s: &App, working_in: &str) -> Option<String> {
    let task = s.open_task()?;
    let project = task.folder.as_deref()?;
    if working_in.is_empty() {
        return None;
    }
    let name = s.workspaces.iter().find(|w| w.id == task.workspace).map_or_else(|| crate::new_thread::folder_name(project), |w| s.project_name(w));
    if neko_protocol::paths::same(working_in, project) {
        // In the project's own folder (before its copy exists, or by choice): a folder under home reads `~/…`; one outside it (a temp
        // folder) is never shown as a raw path, the project's name stands for it.
        let shown = crate::task_view::show_path(working_in, "", s.home.as_deref());
        return shown.starts_with('/').then_some(name);
    }
    Some(format!("{name} \u{b7} its own copy"))
}

/// Where the thread works: the project and its own copy, or the folder (`~/…`, cut in the middle); the branch, Reveal in Finder, Copy branch.
fn folder(s: &App, t: &Theme, o: Option<&Overview>) -> Option<El> {
    let folder = o.and_then(|o| o.folder.clone()).or_else(|| s.open_task().and_then(|x| x.folder.clone()))?;
    let branch = o.and_then(|o| o.branch.clone());
    let shown = crate::task_view::show_path(&folder, "", s.home.as_deref());
    let place = match folder_words(s, &folder) {
        // A thread working in a copy of its project's folder says the project and the copy, not the copy's temporary path.
        Some(words) => text(words.clone()).key("pane-folder-path").role("note").label(format!("Folder {words}")).help(shown.clone()).font(t.ty.sm).color(t.ink()).truncate().min_w(0.0).shrink(),
        None => text(shown.clone()).key("pane-folder-path").role("note").label(format!("Folder {shown}")).help(folder.clone()).font(mono(t, t.ty.sm)).color(t.ink()).truncate_middle().min_w(0.0).shrink().grow(1.0),
    };
    let f2 = folder.clone();
    let reveal: PressTx<App> = Rc::new(move |_: &mut App, tx: &mut Tx| {
        let _ = tx.reveal_path(&f2);
    });
    let mut rows = vec![fact(t, "pane-folder", "Folder", place, vec![icon_button(t, "overview-reveal", "Reveal in Finder", &icons::FOLDER_OPEN, None, false, Some(reveal))])];
    // What Neko cloned into the copy so it runs at once (docs/knowledge/workspaces.md, "Ready to run"): quiet lines under the folder.
    for (i, line) in o.and_then(|o| o.ready.as_ref()).map(neko_protocol::Ready::lines).unwrap_or_default().into_iter().enumerate() {
        rows.push(row().key(format!("pane-ready-{i}")).role("note").label(line.clone()).w_full().gap(t.space.at(2.0)).child(el().w(52.0)).child(text(line).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0).shrink().a11y_hidden()));
    }
    if let Some(b) = branch {
        let b2 = b.clone();
        let copy: PressTx<App> = Rc::new(move |_: &mut App, tx: &mut Tx| tx.copy(b2.clone()));
        let value = row().key("pane-branch").role("note").label(format!("Branch {b}")).min_w(0.0).shrink().gap(t.space.at(1.5)).center_y().child(glyph(&icons::COMMIT, t.control.icon_sm, t.ink_faint())).child(text(b).font(mono(t, t.ty.sm)).color(t.ink_muted()).truncate_middle().min_w(0.0).shrink().a11y_hidden());
        rows.push(fact(t, "pane-branch-row", "Branch", value, vec![icon_button(t, "overview-copy-branch", "Copy branch", &icons::COPY, None, false, Some(copy))]));
    }
    Some(col().key("pane-folder-section").role("group").label("Folder and branch").w_full().gap(0.0).children(rows))
}

/// Putting the thread away: Settle once it is done (Bring back when it is settled), and Snooze…. Not for a thread that works, which can
/// do neither, nor a kitten's or a cat's own.
fn put_away(s: &App, t: &Theme, root: &TaskId) -> Option<El> {
    let task = s.tasks.iter().find(|x| &x.id == root)?;
    if !task.listed() || task.archived || (task.thread_status == neko_protocol::ThreadStatus::Working && !task.needs_you) {
        return None;
    }
    let mut buttons = row().key("pane-put-away-buttons").w_full().gap(t.space.at(2.0)).center_y().flex_wrap();
    let id = task.id.clone();
    if task.settled {
        buttons = buttons.child(Button::<App>::new("overview-unsettle", "Bring back").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.settle_thread(&id, false)).build(t));
    } else if task.status == TaskStatus::Done && task.thread_status != neko_protocol::ThreadStatus::Working {
        buttons = buttons.child(Button::<App>::new("overview-settle", "Put away").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.settle_thread(&id, true)).build(t));
    }
    let id = task.id.clone();
    buttons = if task.snoozed() {
        buttons.child(Button::<App>::new("overview-unsnooze", "Unsnooze").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.unsnooze_thread(&id)).build(t))
    } else {
        buttons.child(Button::<App>::new("overview-snooze", "Snooze…").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(!s.can_snooze(&task.id)).on_press(move |s: &mut App| s.open_snooze_dialog(&id)).build(t))
    };
    let said = if task.snoozed() {
        task.snoozed_until_ms.map(|at| format!("Snoozed until {}.", crate::threads::when(s.now_ms, s.utc_offset_s, at)))
    } else if task.settled {
        Some("Put away: it waits in the Put away line. New activity brings it back.".to_owned())
    } else {
        None
    };
    let mut body = Vec::new();
    if let Some(said) = said {
        body.push(text(said).key("pane-put-away-note").role("note").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    body.push(buttons);
    Some(section(t, "pane-put-away", "Put away", None, body))
}

/// What the thread rests on, each name a link to its tab.
fn waiting(s: &App, t: &Theme, root: &TaskId) -> Option<El> {
    let task = s.tasks.iter().find(|x| &x.id == root)?;
    // Its timers and watches, each with Stop watching (docs/knowledge/waits.md), whether it rests or works.
    let mut lines = crate::waits::section_rows(s, t, task);
    let live = s.live_subagents(root);
    if task.status != TaskStatus::Waiting || (live.is_empty() && !lines.is_empty()) {
        return (!lines.is_empty()).then(|| section(t, "pane-waiting", "Waiting on", None, vec![col().key("pane-waits").role("list").label("Timers and watches").w_full().gap(0.0).children(std::mem::take(&mut lines))]));
    }
    let names: Vec<String> = live.iter().filter_map(|x| x.subagent_name()).collect();
    let said = if names.is_empty() { "Reading the reports".to_owned() } else { crate::subagents::names_sentence(&names) };
    let line = row().key("pane-waiting-line").role("status").label(said.clone()).w_full().gap(t.space.at(2.0)).center_y().child(still_ring(t, t.control.icon - 2.0).a11y_hidden()).child(text(said).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).shrink().a11y_hidden());
    let mut body = vec![line];
    if !lines.is_empty() {
        body.push(col().key("pane-waits").role("list").label("Timers and watches").w_full().gap(0.0).children(lines));
    }
    Some(section(t, "pane-waiting", "Waiting on", None, body))
}

/// "61.4k", "820".
fn tokens(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1e3).replace(".0k", "k"),
        _ => format!("{:.1}M", n as f64 / 1e6).replace(".0M", "M"),
    }
}

/// A model id as a short name: "claude-sonnet-5-5" is "Sonnet 5.5". An id that is not of that shape is shown as the CLI gave it.
pub(crate) fn friendly_model(id: &str) -> String {
    let base = id.split('[').next().unwrap_or(id);
    let parts: Vec<&str> = base.split('-').collect();
    if let ["claude", family, rest @ ..] = parts.as_slice() {
        let known = matches!(*family, "opus" | "sonnet" | "haiku" | "fable");
        // Version digits only (a trailing date such as 20261101 is not part of the name).
        let digits: Vec<&str> = rest.iter().copied().take_while(|d| d.len() <= 2 && d.chars().all(|c| c.is_ascii_digit())).collect();
        if known && !digits.is_empty() && digits.len() <= 2 {
            let mut name = family.to_string();
            name[..1].make_ascii_uppercase();
            return format!("{name} {}", digits.join("."));
        }
    }
    id.to_owned()
}

/// The context ring's numbers in one line (the cost stays in the ring's popover).
fn usage(s: &App, t: &Theme, root: &TaskId) -> Option<El> {
    let mut rows = Vec::new();
    if let Some(u) = s.books.get(root).and_then(crate::task_view::task_usage) {
        let pct = if u.window == 0 { 0 } else { ((u.context as f64 / u.window as f64) * 100.0).round() as u64 };
        let mut said = format!("{pct}% of context \u{b7} {} of {} tokens", tokens(u.context), tokens(u.window));
        // The model the CLI reported for the last finished run, never the one asked for.
        if let Some(m) = s.books.get(root).and_then(|b| b.runs.iter().rev().find(|r| r.usage.is_some())).and_then(|r| r.usage.as_ref()).and_then(|u| u.model.as_deref()).filter(|m| !m.is_empty()) {
            said = format!("{} \u{b7} {said}", friendly_model(m));
        }
        rows.push(text(said.clone()).key("pane-usage-line").role("note").label(format!("Usage: {said}")).font(tabular(t.ty.sm)).color(t.ink_muted()).wrap().min_w(0.0));
    }
    // What the thread has used in all, its kittens included: tokens, the cache-hit rate and the cost as Claude Code reported it
    // (docs/knowledge/usage.md). A subscription's cost is an API-equivalent price, and the Usage page says so.
    if let Some(line) = s.thread_usage.get(root).and_then(crate::usage::thread_line) {
        rows.push(text(format!("In all: {line}")).key("pane-usage-total").role("note").label(format!("Used in all, kittens included: {line}")).font(tabular(t.ty.sm)).color(t.ink_muted()).wrap().min_w(0.0));
    }
    if rows.is_empty() {
        return None;
    }
    Some(section(t, "pane-usage", "Usage", None, rows))
}

/// The Overview tab.
fn overview_body(s: &App, t: &Theme, root: &TaskId) -> El {
    let o = s.pane.overview.get(root);
    let mut page = col().key("pane-overview").w_full().gap(t.space.at(6.0));
    let parts = [needs(s, t, root), kittens(s, t, root), crate::recipes_view::overview(s, t, root), rules(s, t, root), changes(s, t, root, o), crate::pr_view::overview(s, t, root), folder(s, t, o), waiting(s, t, root), usage(s, t, root)];
    let mut any = false;
    for p in parts.into_iter().flatten() {
        any = true;
        page = page.child(p);
    }
    if !any {
        page = page.child(text("Nothing here yet. What is waiting for you, the kittens, the changes and the folder show here as they come.").key("pane-overview-empty").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    }
    // The terminal and the dev server are always offered; they do not count as something to show either.
    page = page.child(crate::terminal_view::overview_section(s, t, root));
    // Putting the thread away is offered wherever it can be done; it does not count as something to show.
    if let Some(a) = put_away(s, t, root) {
        page = page.child(a);
    }
    col().key("pane-overview-scroll").w_full().grow(1.0).min_h(0.0).px(t.space.at(4.0)).pt(t.space.at(3.0)).pb(t.space.at(8.0)).scroll(rune::ScrollSpec { stick_bottom: false }).child(page)
}

// ---- A kitten's tab -------------------------------------------------------------------------------------------------------------------

/// A kitten's own conversation, read here: the brief folded, Stop and Open in main view, the report first once it is done, then what it said and did.
fn kitten_body(s: &App, t: &Theme, kitten: &TaskId, layer: &mut Vec<El>) -> El {
    let Some(task) = s.tasks.iter().find(|x| &x.id == kitten) else { return el() };
    let who = task.subagent_name().unwrap_or_default();
    let live = task.is_live_subagent();
    let word = kitten_word(task);
    let mut top = col().key("pane-kitten-top").w_full().gap(t.space.at(2.0)).px(t.space.at(4.0)).pt(t.space.at(2.0)).pb(t.space.at(2.0));
    let head = row()
        .w_full()
        .gap(t.space.at(2.0))
        .center_y()
        .child(status_glyph(t, task.status, t.control.icon - 2.0))
        .child(text(task.title.clone()).key("pane-kitten-title").role("heading").level(3).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).grow(1.0))
        .child(text(word).font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).a11y_hidden());
    top = top.child(head);
    let id = task.id.clone();
    let mut buttons = row().w_full().gap(t.space.at(2.0)).center_y().flex_wrap();
    if live {
        let sid = id.clone();
        buttons = buttons.child(crate::controls::Control::<App>::new("pane-kitten-stop", "Stop").name(format!("Stop {who}")).variant(ButtonVariant::Secondary).size(Size::Sm).icon(&icons::STOP).on_press(move |s: &mut App| s.stop_task(&sid)).build(t));
    }
    let mid = id.clone();
    buttons = buttons.child(Button::<App>::new("pane-kitten-main", "Open in main view").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.open_kitten_main(&mid)).build(t));
    top = top.child(buttons);
    // The brief the thread gave it, folded.
    let open = s.pane.brief_open;
    let fold = crate::ui::agent::FoldLine::<App>::new("pane-kitten-brief", "Brief", open).lead(crate::status_mark::no_lead(t)).on_toggle(|s: &mut App| s.pane.brief_open = !s.pane.brief_open);
    let brief = if open { vec![text(task.words.clone()).key("pane-kitten-brief-words").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).selectable(true).pl(t.space.at(1.5))] } else { Vec::new() };
    top = top.child(fold.build(t, brief));
    // A finished kitten's report comes first: its final words, in the second ink. They are said once: the conversation below leaves
    // them out (its last words are the report, never a second copy).
    let book = s.books.get(kitten);
    // One waiting on an answer has no report yet: its question ends its conversation instead.
    let asking = task.subagent.as_ref().is_some_and(|o| o.question.is_some());
    let report = if live || asking { None } else { book.and_then(|b| b.parts.iter().rev().find(|p| matches!(&p.body, neko_protocol::PartBody::Agent { text, .. } if !text.trim().is_empty()))) };
    if let Some(p) = report
        && let neko_protocol::PartBody::Agent { text: words, .. } = &p.body
    {
        top = top.child(
            col()
                .key("pane-kitten-report")
                .role("group")
                .label(format!("Report from {who}"))
                .w_full()
                .gap(t.space.at(1.0))
                .child(heading(t, "pane-kitten-report-heading", "Report", None))
                .child(crate::ui::response::Response::new("pane-kitten-report-words", words.clone()).selectable(true).muted(true).column(crate::appearance::column()).build(t)),
        );
    }
    let without_report;
    let book = match (book, report) {
        (Some(b), Some(r)) => {
            let mut c = b.clone();
            c.parts.retain(|p| p.id != r.id);
            without_report = c;
            Some(&without_report)
        }
        (b, _) => b,
    };
    let items = match book {
        Some(b) if b.loaded || !b.parts.is_empty() => crate::task_view::kitten_items(s, t, task, b),
        _ => vec![text("Reading what it did…").key("pane-kitten-loading").role("status").font(t.ty.sm).color(t.ink_faint())],
    };
    let inset = t.space.at(4.0);
    let conversation = crate::ui::conversation::Conversation::<App>::new("pane-transcript", s.pane.at_bottom).column(crate::appearance::column() + 2.0 * inset).children(items).on_at_bottom(|s: &mut App, at| s.pane.at_bottom = at).build(t);
    let _ = layer;
    // A request still waiting is not in the transcript (`task_view::part_el`): in the tab it is a card under the conversation, so the
    // tab stays answerable. (The thread in view has `pager::card`; a tab is not the thread in view, so the chords are not this card's:
    // it shows buttons and no keycaps. A kitten's own questions and plans wait in Needs you.)
    let who_asks = if who.is_empty() { "The kitten".to_owned() } else { who.clone() };
    let waiting: Vec<El> = s
        .books
        .get(kitten)
        .map(|b| b.permissions.values().filter(|p| p.state == neko_protocol::PermissionState::Pending && p.person.is_none() && !s.stopping.contains(&p.run)).map(|p| col().key(format!("pane-kitten-waiting-{}", p.id.0)).w_full().px(t.space.at(4.0)).pb(t.space.at(3.0)).child(crate::turn::request_card_with(s, t, p, &who_asks, false, None, None, false, crate::ask_card::Frame::Card))).collect())
        .unwrap_or_default();
    col().key("pane-kitten").w_full().grow(1.0).min_h(0.0).child(top).child(el().w_full().h(1.0).fill(t.c.line).a11y_hidden()).child(col().w_full().grow(1.0).min_h(0.0).child(conversation)).children(waiting)
}

// ---- The header and the whole -----------------------------------------------------------------------------------------------------------

/// The pane button: shows or hides the pane (⌥⌘B).
pub fn toggle_button(t: &Theme, shown: bool) -> El {
    let (key, words) = if shown { ("pane-hide", "Hide pane") } else { ("pane-show", "Show pane") };
    let b = Button::new(key, words).variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(&icons::PANEL_RIGHT).on_press(|s: &mut App| s.toggle_pane()).build(t);
    crate::ui::tooltip::Tooltip::new(words).keys("\u{2325}\u{2318}B").wrap(b)
}

/// The Changes tab's badge: the files Overview counts (generated files are not in it, a new binary file is).
pub fn changes_count(s: &App, root: &TaskId) -> Option<usize> {
    s.pane.overview.get(root).and_then(|o| o.changes.as_ref()).map(|c| c.source_files().count()).filter(|n| *n > 0)
}

/// The tab strip: Overview, Changes, a tab for each kitten opened, folded into a More menu when they do not fit.
fn tab_strip(s: &App, t: &Theme, root: &TaskId, layer: &mut Vec<El>) -> El {
    let tabs = s.tabs_of(root);
    let selected = tabs.iter().position(|x| x == &s.tab_of(root)).unwrap_or(0);
    let mut strip = Tabs::<App>::new("pane-tabs", "Pane").variant(TabsVariant::Pane).selected(selected);
    for tab in &tabs {
        strip = match tab {
            Tab::Overview => strip.tab("Overview", None).permanent(),
            Tab::Changes => {
                strip.tab("Changes", changes_count(s, root)).permanent()
            }
            Tab::Digest => strip.tab("Digest", None).permanent(),
            Tab::Files => strip.tab("Files", None).permanent(),
            Tab::Profile => strip.tab("Profile", None).permanent(),
            Tab::Browser => strip.tab("Browser", None).permanent(),
            Tab::Terminal(id) => strip.tab(s.terminal_info(id).map_or_else(|| "Terminal".to_owned(), |i| i.title.clone()), None),
            Tab::Kitten(k) => strip.tab(s.tasks.iter().find(|x| &x.id == k).and_then(|x| x.subagent_name()).unwrap_or_else(|| "Kitten".to_owned()), None),
        };
    }
    strip.on_change(|s: &mut App, i| s.select_tab(i)).on_close(|s: &mut App, i| s.close_tab(i)).overflow(&s.pane.tabs, |s: &mut App| &mut s.pane.tabs).build_in(t, layer)
}

/// The pane's header, on the band's line: its tabs, and the pane button when the pane is docked (a sheet has its own close).
fn header(s: &App, t: &Theme, root: &TaskId, docked: bool, layer: &mut Vec<El>) -> El {
    let mut h = row().key("pane-band").w_full().h(BAND).center_y().px(t.space.at(3.0)).gap(t.space.at(2.0)).window_drag();
    h = h.child(row().grow(1.0).min_w(0.0).child(tab_strip(s, t, root, layer)));
    if docked {
        h = h.child(toggle_button(t, true));
    }
    h
}

/// The body of the tab shown.
fn body(s: &App, t: &Theme, root: &TaskId, layer: &mut Vec<El>) -> El {
    let tab = s.tab_of(root);
    if let Some(b) = crate::cattain_view::body(s, t, root, &tab, layer) {
        return b;
    }
    match tab {
        Tab::Overview => overview_body(s, t, root),
        Tab::Digest | Tab::Files | Tab::Profile => el(),
        Tab::Browser => crate::browser_view::tab(s, t, root),
        Tab::Terminal(id) => crate::terminal_view::tab(s, t, root, &id),
        Tab::Changes => crate::review_view::changes_tab(s, t, root, layer),
        Tab::Kitten(k) => kitten_body(s, t, &k, layer),
    }
}

/// The pane, docked: a region of the window's card, with no fill of its own (the card's hairline at its left is the split's handle).
/// Its band rises above the card onto the strip under the traffic lights, beside the content's, on the same line.
pub fn pane(s: &App, t: &Theme, root: &TaskId, layer: &mut Vec<El>) -> El {
    // The body that replaces another is gone in that frame and the new one fades in (never two drawn over each other).
    let page = crate::view::page_swap(body(s, t, root, layer));
    col().key("pane").role("complementary").label("Details").w_full().h_full().child(header(s, t, root, true, layer).mt(-crate::sidebar::draw::card_top())).child(page)
}

/// The pane as a sheet over the conversation's right edge (a window under 1150 points): the same tabs and bodies under a close button.
pub fn sheet(s: &App, t: &Theme, root: &TaskId, layer: &mut Vec<El>) {
    let tabs = tab_strip(s, t, root, layer);
    let page = crate::view::page_swap(body(s, t, root, layer));
    crate::ui::sheet::Sheet::<App>::new("pane", "Details").side(crate::ui::sheet::Side::Right).size(crate::pane::DEFAULT_WIDTH).child(row().w_full().child(tabs)).child(page).open(true).return_focus("pane-show").on_close(|s: &mut App| s.close_sheet()).build(t, layer);
}

#[cfg(test)]
mod model_name_tests {
    use super::friendly_model;

    #[test]
    fn known_ids_read_short_and_unknown_ones_as_given() {
        assert_eq!(friendly_model("claude-sonnet-5-5"), "Sonnet 5.5");
        assert_eq!(friendly_model("claude-haiku-5-5"), "Haiku 5.5");
        assert_eq!(friendly_model("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(friendly_model("claude-fable-5-2"), "Fable 5.2");
        assert_eq!(friendly_model("claude-sonnet-5-5[1m]"), "Sonnet 5.5");
        assert_eq!(friendly_model("claude-sonnet-5-5-20261101"), "Sonnet 5.5");
        assert_eq!(friendly_model("claude-fake-1"), "claude-fake-1");
        assert_eq!(friendly_model("gpt-x"), "gpt-x");
    }
}
