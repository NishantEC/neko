//! The Needs you list (docs/knowledge/needs-you.md): one calm column of everything waiting for the person, oldest first, grouped by
//! workspace, each item answered where it is. ⌘2 or the sidebar's row opens it.
//!
//! Keys, as in a Mac list: Up and Down move between items, Return opens or expands one and never answers it (a request opens its
//! thread, a question its reply box, a failure its thread, a plugin its Settings page), ⌘↩ gives a request Allow once (not a
//! destructive one), Escape goes back. Tab reaches each item's own controls. Answering an item hides it at once and the next one takes
//! the keyboard, with its ring; ⌘↩ is ignored for 400 ms after the keyboard moves to another item, so a doubled key cannot approve
//! what nobody read. The answers have the same words and looks as the task's request card; that card is not used here because
//! Escape on it denies, and here Escape goes back.

use std::rc::Rc;

use neko_protocol::{Decision, FailureKind, Need, NeedsItem};
use rune::{El, Key, KeyEvent, Tx, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::state::{App, Daemon, need_key};
use crate::ui::agent::{PressTx, icon_button, mono, return_presses};
use crate::ui::base::{Shape, States, Theme, paint, paint_state};
use crate::controls::Control;
use crate::ui::button::Button;
use crate::ui::icons;
use crate::ui::input::Input;
use crate::view::COLUMN;

/// How long an item has waited, in a few words ("just now", "12 min", "3 h", "2 days").
pub fn waited(since_ms: i64, now_ms: i64) -> String {
    let mins = (now_ms - since_ms).max(0) / 60_000;
    match mins {
        0 => "just now".to_owned(),
        1..=59 => format!("{mins} min"),
        60..=1439 => format!("{} h", mins / 60),
        _ => match mins / 1440 {
            1 => "1 day".to_owned(),
            d => format!("{d} days"),
        },
    }
}

/// What an item asks, in a line or two.
pub fn what(item: &NeedsItem) -> String {
    match &item.need {
        Need::Permission { permission } => permission.title.clone(),
        Need::Question { question, .. } => question.clone(),
        Need::Failure { text, .. } => text.clone(),
        Need::Plugin { ask } => crate::plugins::ask_sentence(ask),
        Need::Proposal { proposal } => format!("Change its {}", proposal.file),
        Need::MergeConflict { kitten, files, .. } => format!("{}. Nothing was merged.", crate::land_view::conflict_words(kitten, files.len())),
        Need::Drafts { .. } | Need::Account { .. } => neko_protocol::status::need_leader(item),
    }
}

/// What Return does on an item's row: it opens or expands, never answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Default {
    /// The question's reply box.
    Reply,
    /// The thread (a request, a failure).
    Open,
    /// The plugin's page in Settings.
    Settings,
}

pub fn default_of(item: &NeedsItem) -> Default {
    match &item.need {
        Need::Permission { .. } | Need::Failure { .. } => Default::Open,
        Need::Question { .. } => Default::Reply,
        Need::Plugin { .. } => Default::Settings,
        // A cat's rules change only when the person has read the change: Return opens the cat, never approves.
        Need::Proposal { .. } => Default::Open,
        Need::MergeConflict { .. } => Default::Open,
        // Return opens the thread whose kittens wait, or (the account) shows its card; Start and Open Terminal are their own buttons.
        Need::Drafts { .. } | Need::Account { .. } => Default::Open,
    }
}

/// How long ⌘↩ is ignored after the keyboard moves to another item.
pub const SETTLE_MS: u128 = 400;

/// The request ⌘↩ allows on an item's row: one that is not destructive.
fn allows(item: &NeedsItem) -> bool {
    matches!(&item.need, Need::Permission { permission } if !permission.destructive)
}

/// A button that Return presses too while it has focus (Space always does), as the task's answers are.
fn answer(t: &Theme, key: String, words: &str, v: ButtonVariant, return_presses_it: bool, f: impl Fn(&mut App) + 'static) -> El {
    let f = Rc::new(f);
    let g = f.clone();
    let b = Button::<App>::new(key, words).variant(v).size(Size::Sm).on_press(move |s: &mut App| g(s)).build(t);
    // Return presses it, or (a decision about what cannot be undone or what runs on this Mac) presses nothing: it never falls through
    // to the row, which would open the item from under a focused answer.
    let holder = row().on_key(move |s: &mut App, k: &KeyEvent, _: &mut Tx| if return_presses_it { return_presses(k, || f(s)) } else { k.key == Key::Enter && k.mods == rune::Mods::default() });
    holder.child(b)
}

/// [`answer`] for a control with its own name.
fn named(c: Control<App>, t: &Theme, return_presses_it: bool, f: impl Fn(&mut App) + 'static) -> El {
    let f = Rc::new(f);
    let g = f.clone();
    let b = c.on_press(move |s: &mut App| g(s)).build(t);
    // Return presses it, or (a decision about what cannot be undone or what runs on this Mac) presses nothing: it never falls through
    // to the row, which would open the item from under a focused answer.
    let holder = row().on_key(move |s: &mut App, k: &KeyEvent, _: &mut Tx| if return_presses_it { return_presses(k, || f(s)) } else { k.key == Key::Enter && k.mods == rune::Mods::default() });
    holder.child(b)
}

/// A monospaced line with Copy (the sign-in or install line).
fn copy_line(t: &Theme, key: &str, words: &str) -> El {
    let w = words.to_owned();
    let press: PressTx<App> = Rc::new(move |_: &mut App, tx: &mut Tx| tx.copy(w.clone()));
    let p = press.clone();
    let copy = row().on_key(move |s: &mut App, k: &KeyEvent, tx: &mut Tx| return_presses(k, || p(s, tx))).child(icon_button(t, &format!("{key}-copy"), "Copy", &icons::COPY, None, false, Some(press)));
    paint(row().key(key.to_owned()).w_full().h(t.control.md).pl(t.space.at(3.0)).pr(t.space.at(1.0)).gap(t.space.at(2.0)).center_y().radius(t.radius.md).round_as(t), &t.mat.slab.base)
        .child(text(words.to_owned()).font(mono(t, t.ty.sm)).color(t.ink()).selectable(true).truncate().min_w(0.0).grow(1.0))
        .child(copy)
}

/// The keys on an item's row: Up and Down to the item before and after, Return to open it, ⌘↩ to allow a request once, Escape back.
#[allow(clippy::too_many_arguments)]
fn row_keys(s: &mut App, ev: &KeyEvent, tx: &mut Tx, item: &str, before: Option<&str>, after: Option<&str>, default: Default, allow: bool) -> bool {
    let m = ev.mods;
    if ev.key == Key::Enter && m.cmd && !(m.alt || m.ctrl || m.shift) {
        // Only a press made after the item had the keyboard for a moment: a doubled ⌘↩ lands on the next item unread.
        let settled = s.needs_moved.is_none_or(|at| at.elapsed().as_millis() >= SETTLE_MS);
        if allow && settled && !tx.key_repeat() {
            s.answer_need(item, Decision::AllowOnce);
        }
        return true;
    }
    let plain = !(m.cmd || m.alt || m.ctrl || m.shift);
    if !plain {
        return false;
    }
    match ev.key {
        Key::Up | Key::Down => {
            if let Some(k) = if ev.key == Key::Up { before } else { after } {
                tx.focus(k.to_owned(), true);
                s.needs_moved = Some(std::time::Instant::now());
            }
            true
        }
        Key::Enter => {
            match default {
                Default::Reply => {
                    s.need_reply_mut(item).focused = true;
                }
                Default::Open => s.open_need(item),
                Default::Settings => s.open_need_in_settings(item),
            }
            true
        }
        Key::Escape => {
            s.leave_needs();
            true
        }
        _ => false,
    }
}

/// The room a card's mark takes at its left.
const LEAD: f32 = 20.0;

/// One item: its task's title, where and how long it has waited, what is asked, and its answers.
pub(crate) fn item_row(s: &App, t: &Theme, item: &NeedsItem, workspace: &str, pos: usize, n: usize, before: Option<String>, after: Option<String>) -> El {
    let key = need_key(&item.id);
    let since = waited(item.since_ms, s.now_ms);
    let asked = what(item);
    // Led by a small mark, not a face: amber for what needs the person, red for what could not go on (a plug for a plugin). What it
    // says is "Claude asks", or "Kitten 1 asks" when a kitten did, and how long ago.
    let failed = matches!(item.need, Need::Failure { .. });
    let says = match &item.need {
        Need::Permission { .. } => match &item.subagent {
            Some(n) => format!("{} asks", crate::subagents::name(n)),
            None => "Claude asks".to_owned(),
        },
        // A kitten's question Claude passed up says whose it is and whom it came through.
        Need::Question { kitten, via, .. } => crate::subagents::question_says(kitten.as_deref(), via),
        Need::Failure { .. } => "Claude could not go on".to_owned(),
        Need::Plugin { ask } => if ask.changed { "A plugin changed" } else { "A plugin asks" }.to_owned(),
        Need::Proposal { .. } => format!("{} asks", item.cat_name),
        Need::MergeConflict { kitten, .. } => format!("{} conflicts", crate::subagents::name(kitten)),
        Need::Drafts { .. } | Need::Account { .. } => neko_protocol::status::need_leader(item),
    };
    let lead = if let Need::Plugin { .. } = &item.need {
        el().key(format!("{key}-mark")).size(LEAD, LEAD).center().child(crate::ui::base::glyph(&crate::ui::icons::PLUG, t.control.icon, crate::plugins_view::tile_ink(t))).a11y_hidden()
    } else {
        let ink = if failed { t.c.danger.fg } else { t.c.warning.fg };
        el().key(format!("{key}-mark")).size(LEAD, LEAD).center().child(el().size(8.0, 8.0).radius(4.0).fill(ink)).a11y_hidden()
    };
    let who = row()
        .key(format!("{key}-cat"))
        .w_full()
        .gap(t.space.at(1.5))
        .center_y()
        .child(text(says.clone()).font(weight(t.ty.sm, t.ty.semibold)).color(if failed { t.c.danger.fg } else { t.c.warning.fg }).truncate().min_w(0.0).shrink().a11y_hidden())
        .child(text("·").font(t.ty.sm).color(t.ink_faint()).a11y_hidden())
        .child(text(since.clone()).key(format!("{key}-when")).font(rune_ui_style::tabular(t.ty.sm)).color(t.ink_faint()).a11y_hidden());
    // A subagent's ask is led by its number; the thread it works for is the quiet second line.
    let head = match &item.subagent {
        Some(_) => text(format!("in {}", item.title)).key(format!("{key}-title")).font(t.ty.base).color(t.ink_muted()).truncate().min_w(0.0),
        None => text(item.title.clone()).key(format!("{key}-title")).font(weight(t.ty.md, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0),
    };
    let body = col().w_full().gap(t.space.at(2.5));
    // A plugin's card shows what will run in its own block, not as a sentence.
    let mut body = if matches!(item.need, Need::Plugin { .. } | Need::Proposal { .. }) { body } else { body.child(text(asked.clone()).key(format!("{key}-what")).font(t.ty.base).color(t.ink_muted()).wrap().min_w(0.0).a11y_hidden()) };
    let id = item.id.clone();
    let open = {
        let id = id.clone();
        if matches!(item.need, Need::Plugin { .. }) {
            answer(t, format!("{key}-open"), "Open in Settings", ButtonVariant::Ghost, true, move |s: &mut App| s.open_need_in_settings(&id))
        } else {
            let words = if matches!(item.need, Need::Proposal { .. }) { item.cat_name.clone() } else { item.subagent.as_deref().map_or_else(|| "Open thread".to_owned(), crate::subagents::name) };
            answer(t, format!("{key}-open"), &if item.subagent.is_some() || matches!(item.need, Need::Proposal { .. }) { format!("Open {words}") } else { words }, ButtonVariant::Ghost, true, move |s: &mut App| s.open_need(&id))
        }
    };
    let mut controls = row().key(format!("{key}-answers")).w_full().gap(t.space.at(2.0)).center_y().flex_wrap();
    match &item.need {
        Need::Permission { permission } => {
            body = body.child(
                text(permission.detail.clone())
                    .key(format!("{key}-detail"))
                    .help(permission.detail.clone())
                    .font(mono(t, t.ty.sm))
                    .color(t.ink())
                    .truncate_middle()
                    .min_w(0.0)
                    .max_w(COLUMN - LEAD - 3.0 * t.space.at(4.0)),
            );
            let destructive = permission.destructive;
            let (a, b, c) = (id.clone(), id.clone(), id.clone());
            // Named by what they act on ("Allow cargo test once"); Allow once shows its key, ⌘↩, while the row has the keyboard. A request that
            // cannot be undone: Allow and Deny at one weight (both secondary, neither the default), the red in Allow's words, and no key allows it.
            let [allow_name, always_name, deny_name] = crate::keyboard::answer_names(permission);
            let mut allow = Control::<App>::new(format!("{key}-allow"), "Allow once").name(allow_name).size(Size::Sm);
            allow = if destructive { allow.variant(ButtonVariant::Secondary).recipe(crate::view::red_words(t)) } else { allow.variant(ButtonVariant::Default).keys(crate::keyboard::ALLOW_KEYS) };
            controls = controls.child(named(allow, t, !destructive, move |s: &mut App| s.answer_need(&a, Decision::AllowOnce)));
            // "Always" only where a rule can cover the step; the card says what it covers.
            if !destructive && !permission.always.is_empty() {
                controls = controls.child(named(Control::new(format!("{key}-always"), "Always allow").name(always_name).variant(ButtonVariant::Secondary).size(Size::Sm), t, true, move |s: &mut App| s.answer_need(&b, Decision::AlwaysAllow)));
                body = body.child(text(format!("Always allow covers {} in {}, nothing wider.", permission.always, item.title)).key(format!("{key}-scope")).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
            }
            controls = controls.child(named(Control::new(format!("{key}-deny"), "Deny").name(deny_name).variant(if destructive { ButtonVariant::Secondary } else { ButtonVariant::Ghost }).size(Size::Sm), t, !destructive, move |s: &mut App| s.answer_need(&c, Decision::Deny)));
        }
        Need::Question { unanswered, .. } => {
            if *unanswered {
                body = body.child(text("Claude did not answer it, so Neko passed it to you.").key(format!("{key}-unanswered")).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0).a11y_hidden());
            }
            let reply = s.needs_replies.get(&item.id).cloned().unwrap_or_default();
            let (a, b, c) = (id.clone(), id.clone(), id.clone());
            let empty = reply.text.trim().is_empty();
            let field = Input::new(format!("{key}-reply"), &reply, move |s: &mut App| s.need_reply_mut(&a)).name(format!("Answer to {}", item.title)).placeholder("Answer the question").on_submit(move |s: &mut App| s.reply_need(&b)).build(t);
            controls = controls.child(row().grow(1.0).min_w(200.0).child(field)).child(
                Button::<App>::new(format!("{key}-send"), "Send").size(Size::Sm).disabled(empty).on_press(move |s: &mut App| s.reply_need(&c)).build(t),
            );
        }
        Need::Failure { failure, next, command, .. } => {
            if let Some(n) = next {
                body = body.child(text(n.replace('`', "")).key(format!("{key}-next")).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0).a11y_hidden());
            }
            if let Some(c) = command.as_ref().filter(|_| matches!(failure, FailureKind::NotSignedIn | FailureKind::NotInstalled)) {
                body = body.child(copy_line(t, &format!("{key}-command"), c));
            }
        }
        Need::Proposal { proposal } => {
            body = body.child(text(format!("{} wrote a new {}. It takes effect only when you apply it.", item.cat_name, proposal.file)).key(format!("{key}-what")).font(t.ty.base).color(t.ink_muted()).wrap().min_w(0.0));
            body = body.child(proposal_diff(t, &key, proposal));
            let (a, b) = (id.clone(), id.clone());
            // Applying changes what every run of the Cattain or its crew is handed: Return answers nothing, as on a plugin.
            controls = controls.child(answer(t, format!("{key}-apply"), "Apply", ButtonVariant::Default, false, move |s: &mut App| s.apply_proposal(&a)));
            controls = controls.child(answer(t, format!("{key}-discard"), "Discard", ButtonVariant::Secondary, false, move |s: &mut App| s.discard_proposal(&b)));
        }
        Need::MergeConflict { part, branch, files, .. } => {
            for (i, f) in files.iter().enumerate() {
                body = body.child(text(f.clone()).key(format!("{key}-file-{i}")).font(crate::ui::agent::mono(t, t.ty.sm)).color(t.ink()).truncate_middle().min_w(0.0));
            }
            body = body.child(text(format!("{branch} is unchanged and so is this thread's branch. Open the thread to try again, or leave it.")).key(format!("{key}-next")).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
            let (task, part) = (item.task.clone(), part.clone());
            controls = controls.child(answer(t, format!("{key}-leave"), "Leave unmerged", ButtonVariant::Secondary, false, move |s: &mut App| s.press_merge(&task, &part, neko_protocol::MergeAction::Leave, Vec::new(), String::new())));
        }
        Need::Plugin { ask } => {
            body = body.child(crate::plugins_view::ask_details(s, t, &key, ask, true));
            let (a, b, c) = (id.clone(), id.clone(), id.clone());
            // Approving decides what runs on this Mac: Return answers nothing, as on a destructive request.
            controls = controls.child(named(Control::new(format!("{key}-approve"), "Approve").name(format!("Approve {}", ask.name)).size(Size::Sm), t, false, move |s: &mut App| s.approve_need(&a)));
            controls = controls.child(named(Control::new(format!("{key}-decline"), "Decline").name(format!("Decline {}", ask.name)).variant(ButtonVariant::Secondary).size(Size::Sm), t, false, move |s: &mut App| s.decline_need(&b)));
            let _ = c;
        }
        Need::Drafts { .. } | Need::Account { .. } => {}
    }
    // The reply box takes the room a question's row has; elsewhere Open task sits at the row's end.
    if !matches!(item.need, Need::Question { .. }) {
        controls = controls.child(el().grow(1.0));
    }
    controls = controls.child(open);
    body = body.child(controls);
    // A request is named by who asks to do what, and where: "The agent asks to run cargo test in Fix login".
    let label = match &item.need {
        Need::Permission { permission } => format!("{} to {} in {}", says, crate::keyboard::asks_to(permission), item.title),
        _ => format!("{says}: {}: {asked}", item.title),
    };
    let description = format!("{workspace}, waiting {since}");
    let default = default_of(item);
    let allow = allows(item);
    let mine = item.id.clone();
    let r = col()
        .key(key)
        .role("listitem")
        .label(label)
        .description(description)
        .position_in_set(pos, n)
        .focusable(true)
        .w_full()
        .padding(t.space.at(4.0))
        .radius(t.radius.xl + 4.0)
        .round_as(t);
    let main = col().grow(1.0).min_w(0.0).gap(t.space.at(1.5)).child(who).child(head).child(body);
    paint_state(crate::turn::settling(crate::view::raised(t, r)), &t.mat.row, States::default())
        .child(row().w_full().gap(t.space.at(2.0)).items_start().child(lead).child(main))
        .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| row_keys(s, ev, tx, &mine, before.as_deref(), after.as_deref(), default, allow))
}

/// A proposal's change, as rune-ui's Diff draws a file: the lines kept, removed and added, open.
pub fn proposal_diff(t: &Theme, key: &str, p: &neko_protocol::cats::Proposal) -> El {
    use crate::ui::diff::{Diff, FileDiff, Line};
    use neko_protocol::cats::DiffKind;
    let lines = p.lines.iter().map(|l| (match l.kind { DiffKind::Same => Line::Context, DiffKind::Added => Line::Added, DiffKind::Removed => Line::Removed }, l.text.clone())).collect();
    let file = FileDiff { path: p.file.clone(), lines };
    let (added, removed) = (p.lines.iter().filter(|l| l.kind == DiffKind::Added).count(), p.lines.iter().filter(|l| l.kind == DiffKind::Removed).count());
    Diff::<App>::new(format!("{key}-diff"), &file, true).stats(added, removed).hide_zero(true).selectable(true).build(t)
}

/// How long the empty line waits before it fades in: an answered item's exit (seconds).
pub const EMPTY_AFTER: f32 = 0.25;

pub fn needs_view(s: &App, t: &Theme) -> El {
    let items = s.visible_needs();
    let n = items.len();
    let mut page = col().key("needs").w_full().max_w(COLUMN).gap(t.space.at(6.0));
    let mut title = row().w_full().gap(t.space.at(3.0)).center_y().child(text("Needs you").key("needs-title").role("heading").level(1).font(weight(t.ty.xl, t.ty.medium)).color(t.ink()));
    if n > 0 {
        title = title.child(text(if n == 1 { "1 waiting".to_owned() } else { format!("{n} waiting") }).key("needs-count").font(rune_ui_style::tabular(t.ty.base)).color(t.ink_faint()));
    }
    page = page.child(title);
    if let Some(words) = &s.needs_notice {
        page = page.child(text(words.clone()).key("needs-notice").role("status").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    if items.is_empty() {
        let waiting = !s.needs_loaded && s.daemon != Daemon::Absent;
        let words = if waiting { "Loading…" } else { "Nothing needs you right now." };
        // It fades in once the last item has faded out, never over it (and over its "1 waiting").
        page = page.child(text(words).key("needs-empty").role("status").font(t.ty.base).color(t.ink_muted()).wrap().min_w(0.0).transition(rune::Transition::opacity()).enter_delay(EMPTY_AFTER));
        return wrap(t, page);
    }
    // The daemon's order: groups by workspace, in the order of their oldest item.
    let keys: Vec<String> = items.iter().map(|i| need_key(&i.id)).collect();
    let mut groups: Vec<(String, Vec<(usize, &NeedsItem)>)> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        match groups.last_mut() {
            Some((w, list)) if *w == item.workspace => list.push((i, item)),
            _ => groups.push((item.workspace.clone(), vec![(i, item)])),
        }
    }
    for (ws, list) in groups {
        let name = group_name(s, &ws);
        let mut rows = col().key(format!("needs-list-{ws}")).role("list").label(format!("Waiting in {name}")).w_full().gap(t.space.at(3.0));
        let m = list.len();
        for (j, (i, item)) in list.into_iter().enumerate() {
            let before = i.checked_sub(1).map(|b| keys[b].clone());
            let after = keys.get(i + 1).cloned();
            rows = rows.child(item_row(s, t, item, &name, j + 1, m, before, after));
        }
        let head = text(name.clone()).key(format!("needs-group-{ws}")).role("heading").level(2).font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).truncate().min_w(0.0).px(t.metrics.inset);
        page = page.child(col().key(format!("needs-section-{ws}")).role("group").label(name).w_full().gap(t.space.at(2.0)).child(head).child(rows));
    }
    wrap(t, page)
}

/// The heading of a group: its workspace's name, or "Plugins" for the items that belong to no workspace.
pub fn group_name(s: &App, ws: &str) -> String {
    if ws.is_empty() {
        return "Plugins".to_owned();
    }
    s.workspace_of(ws).map_or_else(|| if ws == neko_protocol::GENERAL { "No project".to_owned() } else { "Project".to_owned() }, |w| w.name.clone())
}

fn wrap(t: &Theme, page: El) -> El {
    col().key("needs-scroll").w_full().grow(1.0).min_h(0.0).items_center().px(t.space.at(8.0)).pt(t.space.at(6.0)).pb(t.space.at(10.0)).scroll(rune::ScrollSpec { stick_bottom: false }).child(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_an_item_has_waited_reads_short() {
        let now = 10 * 86_400_000;
        assert_eq!(waited(now - 20_000, now), "just now");
        assert_eq!(waited(now - 12 * 60_000, now), "12 min");
        assert_eq!(waited(now - 3 * 3_600_000, now), "3 h");
        assert_eq!(waited(now - 86_400_000, now), "1 day");
        assert_eq!(waited(now - 3 * 86_400_000, now), "3 days");
        assert_eq!(waited(now + 5_000, now), "just now", "a clock a little ahead is not negative");
    }
}
