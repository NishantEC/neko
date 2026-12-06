//! Landing in the app (docs/knowledge/subagents.md, "Merging"; docs/knowledge/workspaces.md, "Landing"): the card where own-copy kittens
//! committed ("Kitten 1 and 2 committed on 2 branches · Merge into this thread · Review") and the Land row ("neko/4f2a · 3 commits ahead
//! of main · Merge into main / Squash") in the Changes footer and the Overview. Neko runs the git commands; this only asks, after a
//! question that names the branches (`state.rs`, `view.rs`). Flat content with hairlines: no shadow.

use neko_protocol::land::{self, MergeAction, MergeKitten, MergeState};
use neko_protocol::{Land, LandHow, Part, PartBody, TaskId};
use rune::{El, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::state::App;
use crate::ui::agent::mono;
use crate::ui::base::{Shape, Theme};
use crate::ui::button::Button;

/// The conflict's words: "Kitten 2 conflicts with this thread in 2 files".
pub fn conflict_words(number: &str, files: usize) -> String {
    format!("Kitten {number} conflicts with this thread in {files} file{}", if files == 1 { "" } else { "s" })
}

/// The merge card, where the kittens' reports are: a hairline box, the title, a line per branch, and what can be done.
pub fn merge_card(s: &App, t: &Theme, p: &Part) -> Option<El> {
    let PartBody::KittenMerge { kittens, state } = &p.body else { return None };
    let title = land::card_title(kittens);
    let key = crate::task_view::kk(format!("merge-card-{}", p.seq));
    // The thread's own branch, as its newest run recorded it.
    let into = s.books.get(&p.task).and_then(|b| b.runs.iter().rev().find_map(|r| r.branch.clone())).unwrap_or_else(|| "this thread's branch".to_owned());
    let mut lines = col().key(format!("{key}-branches")).role("list").label("Branches").w_full().gap(t.space.at(1.0));
    for k in kittens {
        lines = lines.child(branch_line(t, &key, k));
    }
    let head = text(title.clone()).key(format!("{key}-title")).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0).a11y_hidden();
    let (note, actions) = match state {
        MergeState::Ready => (None, ready_actions(s, t, p, &key, kittens, &into)),
        MergeState::Merged { .. } => (Some(("Merged into this thread.".to_owned(), false)), merged_actions(s, t, p, &key, kittens)),
        MergeState::Conflict { number, files } => (Some((format!("{}: {}.", conflict_words(number, files.len()), files.join(", ")), true)), conflict_actions(s, t, p, &key, kittens, &into)),
        MergeState::Left => (Some(("Left unmerged.".to_owned(), false)), review_only(s, t, p, &key, kittens)),
    };
    let mut card = col().key(key.clone()).role("group").label(match &note {
        Some((n, _)) => format!("{title}. {n}"),
        None => title.clone(),
    });
    card = card.w_full().px(t.space.at(3.0)).py(t.space.at(2.5)).gap(t.space.at(2.0)).radius(t.radius.lg).round_as(t).border(0.5, t.c.line).child(head).child(lines);
    if let Some((words, bad)) = note {
        card = card.child(text(words).key(format!("{key}-note")).role("note").font(t.ty.sm).color(if bad { t.c.danger.fg } else { t.ink_muted() }).wrap().min_w(0.0));
    }
    // The daemon refuses a merge while a run of the thread goes: the buttons are off and this says why.
    if !matches!(state, MergeState::Left)
        && let Some(why) = s.busy_words(&p.task)
    {
        card = card.child(text(why.replace("This waits", "Merge waits")).key(format!("{key}-busy")).role("note").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    Some(crate::turn::settling(card.child(actions)).my(t.space.at(1.0)))
}

fn branch_line(t: &Theme, key: &str, k: &MergeKitten) -> El {
    let commits = if k.commits == 1 { "1 commit".to_owned() } else { format!("{} commits", k.commits) };
    row()
        .key(format!("{key}-branch-{}", k.number))
        .role("listitem")
        .label(format!("Kitten {}, {}, {commits}", k.number, k.branch))
        .w_full()
        .gap(t.space.at(2.0))
        .center_y()
        .child(text(format!("Kitten {}", k.number)).font(t.ty.sm).color(t.ink_muted()).a11y_hidden())
        .child(text(k.branch.clone()).font(mono(t, t.ty.sm)).color(t.ink()).truncate_middle().min_w(0.0).shrink().a11y_hidden())
        .child(text(format!("\u{b7} {commits}")).font(t.ty.sm).color(t.ink_faint()).a11y_hidden())
}

fn actions_row(t: &Theme, key: &str, buttons: Vec<El>) -> El {
    row().key(format!("{key}-actions")).w_full().gap(t.space.at(2.0)).center_y().flex_wrap().child(el().grow(1.0)).children(buttons)
}

/// Review opens the first kitten's work in the right pane.
fn review(s: &App, t: &Theme, p: &Part, key: &str, kittens: &[MergeKitten]) -> Option<El> {
    let number = kittens.first()?.number.clone();
    let id = s.tasks.iter().find(|x| x.subagent.as_ref().is_some_and(|o| o.parent == p.task && o.number == number)).map(|x| x.id.clone())?;
    Some(Button::new(format!("{key}-review"), "Review").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.open_kitten_tab(&id)).build(t))
}

fn press(task: &TaskId, part: &neko_protocol::PartId, action: MergeAction, kittens: &[MergeKitten], into: &str) -> impl Fn(&mut App) + 'static {
    let (task, part, into) = (task.clone(), part.clone(), into.to_owned());
    let branches: Vec<String> = kittens.iter().map(|k| k.branch.clone()).collect();
    move |s: &mut App| s.press_merge(&task, &part, action, branches.clone(), into.clone())
}

fn ready_actions(s: &App, t: &Theme, p: &Part, key: &str, kittens: &[MergeKitten], into: &str) -> El {
    let mut b = Vec::new();
    let busy = s.busy_words(&p.task).is_some();
    b.push(Button::new(format!("{key}-leave"), "Leave").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(press(&p.task, &p.id, MergeAction::Leave, kittens, into)).build(t));
    b.extend(review(s, t, p, key, kittens));
    b.push(Button::new(format!("{key}-merge"), "Merge into this thread").variant(ButtonVariant::Default).size(Size::Sm).disabled(busy).on_press(press(&p.task, &p.id, MergeAction::Merge, kittens, into)).build(t));
    actions_row(t, key, b)
}

fn merged_actions(s: &App, t: &Theme, p: &Part, key: &str, kittens: &[MergeKitten]) -> El {
    let mut b: Vec<El> = review(s, t, p, key, kittens).into_iter().collect();
    b.push(Button::new(format!("{key}-undo"), "Undo merge").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(s.busy_words(&p.task).is_some()).on_press(press(&p.task, &p.id, MergeAction::Undo, kittens, "")).build(t));
    actions_row(t, key, b)
}

fn conflict_actions(s: &App, t: &Theme, p: &Part, key: &str, kittens: &[MergeKitten], into: &str) -> El {
    let mut b = vec![Button::new(format!("{key}-leave"), "Leave").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(press(&p.task, &p.id, MergeAction::Leave, kittens, into)).build(t)];
    b.extend(review(s, t, p, key, kittens));
    b.push(Button::new(format!("{key}-merge"), "Try again").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(s.busy_words(&p.task).is_some()).on_press(press(&p.task, &p.id, MergeAction::Merge, kittens, into)).build(t));
    actions_row(t, key, b)
}

fn review_only(s: &App, t: &Theme, p: &Part, key: &str, kittens: &[MergeKitten]) -> El {
    actions_row(t, key, review(s, t, p, key, kittens).into_iter().collect())
}

/// The Land row of a thread (from its overview), when its own branch is ahead of its base: "neko/4f2a · 3 commits ahead of main", the
/// conflicts if there are any, why it cannot land now, and Merge into main / Squash (each asks first). `prefix` names its keys.
pub fn land_row(s: &App, t: &Theme, root: &TaskId, prefix: &str) -> Option<El> {
    let land: &Land = s.pane.overview.get(root)?.land.as_ref()?;
    // A thread with a pull request is merged on GitHub: Land would go behind its back (`pull-requests.md`). Closed without merging, Land is back.
    if let Some(pr) = s.newest_pr(root) {
        match pr.state {
            neko_protocol::pr::PrState::Open | neko_protocol::pr::PrState::Draft => return Some(crate::pr_view::land_line(t, prefix, pr)),
            neko_protocol::pr::PrState::Merged => return None,
            neko_protocol::pr::PrState::Closed => {}
        }
    }
    let busy = s.busy_words(root);
    let blocked = !land.conflicts.is_empty() || land.why.is_some() || busy.is_some();
    let words = land.words();
    let mut col_ = col().key(format!("{prefix}-land")).role("group").label(format!("Land {}", words)).w_full().gap(t.space.at(1.5));
    // Only the branch is monospace; how far ahead is in the UI face and the second ink, as the Folder and Branch rows are.
    let n = if land.ahead == 1 { "1 commit".to_owned() } else { format!("{} commits", land.ahead) };
    col_ = col_.child(
        row()
            .key(format!("{prefix}-land-words"))
            .w_full()
            .gap(t.space.at(1.5))
            .center_y()
            .child(text(land.branch.clone()).font(mono(t, t.ty.sm)).color(t.ink()).truncate_middle().min_w(0.0).shrink().a11y_hidden())
            .child(text(format!("\u{b7} {n} ahead of {}", land.base)).font(t.ty.sm).color(t.ink_muted()).a11y_hidden()),
    );
    if let Some(c) = land.conflict_words() {
        let files = land.conflicts.join(", ");
        col_ = col_.child(text(format!("{c}: {files}. Nothing can land until they are settled.")).key(format!("{prefix}-land-conflicts")).role("note").font(t.ty.sm).color(t.c.danger.fg).wrap().min_w(0.0));
    } else if let Some(why) = land.why.clone().or_else(|| busy.map(str::to_owned)) {
        col_ = col_.child(text(why).key(format!("{prefix}-land-why")).role("note").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    let (task, branch, base) = (root.clone(), land.branch.clone(), land.base.clone());
    let (t2, b2, base2) = (task.clone(), branch.clone(), base.clone());
    let merge = Button::new(format!("{prefix}-land-merge"), format!("Merge into {base}")).variant(ButtonVariant::Secondary).size(Size::Sm).disabled(blocked).on_press(move |s: &mut App| s.press_land(&task, LandHow::Merge, &branch, &base)).build(t);
    let squash = Button::new(format!("{prefix}-land-squash"), "Squash").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(blocked).on_press(move |s: &mut App| s.press_land(&t2, LandHow::Squash, &b2, &base2)).build(t);
    Some(col_.child(row().key(format!("{prefix}-land-actions")).w_full().gap(t.space.at(2.0)).center_y().flex_wrap().child(merge).child(squash)))
}
