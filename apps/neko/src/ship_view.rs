//! Committing and landing, drawn (docs/knowledge/commit.md): the Commit… button, the commit sheet (a suggested message, editable, and
//! the files that go in), and the landing line ("Squashed into main as 3f2c1ab · Undo"). Flat content with hairlines: no shadow.

use neko_protocol::land::{self, LandUndoKind, LandedState};
use neko_protocol::{LandHow, Part, PartBody};
use rune::{El, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::state::App;
use crate::ui::agent::mono;
use crate::ui::base::Theme;
use crate::ui::button::Button;
use crate::ui::dialog::Dialog;
use crate::ui::input::Input;

/// "Commit…" for a thread that has something to commit and is at rest; none otherwise. `key` names it ("run-…-commit",
/// "overview-commit").
pub fn commit_button(s: &App, t: &Theme, task: &neko_protocol::TaskId, key: &str, variant: ButtonVariant) -> Option<El> {
    s.commit_offer(task)?;
    let task = task.clone();
    Some(Button::<App>::new(key.to_owned(), "Commit\u{2026}").variant(variant).size(Size::Sm).on_press(move |s: &mut App| s.press_commit(&task)).build(t))
}

/// The reason an Undo shows while what it can do is being asked of the daemon.
pub const CHECKING: &str = "Checking\u{2026}";

/// The landing line: what Neko did to the base, in order in the thread, with its Undo (or "Revert on main" once the base has moved).
pub fn landed_line(s: &App, t: &Theme, p: &Part) -> Option<El> {
    let PartBody::Landed { how, base, before, after, state, .. } = &p.body else { return None };
    let key = crate::task_view::kk(format!("landed-{}", p.seq));
    let words = land::landed_words(*how, base, after, state, before);
    let standing = matches!(state, LandedState::Landed);
    let ink = if standing { t.ink_muted() } else { t.ink_faint() };
    let mut line = row().key(key.clone()).role("group").label(words.clone()).w_full().min_h(t.control.md).gap(0.0).center_y().flex_wrap().child(text(words).font(t.ty.sm).color(ink).a11y_hidden());
    let now = s.landed_now(&p.task, &p.id);
    if standing && let Some(kind) = now.and_then(|n| n.kind) {
        let (task, part) = (p.task.clone(), p.id.clone());
        let label = match kind {
            LandUndoKind::Reset => "Undo".to_owned(),
            LandUndoKind::Revert => format!("Revert on {base}"),
        };
        let busy = s.busy_words(&p.task).is_some();
        let dot = text("\u{b7}").font(t.ty.sm).color(t.ink_faint()).mx(t.space.at(1.0)).a11y_hidden();
        line = line.child(dot).child(Button::<App>::new(format!("{key}-undo"), label).variant(ButtonVariant::Ghost).size(Size::Sm).disabled(busy).on_press(move |s: &mut App| s.press_undo_land(&task, &part, kind)).build(t));
    }
    let pending = standing && s.landed_pending(&p.task, &p.id);
    if pending {
        let dot = text("\u{b7}").font(t.ty.sm).color(t.ink_faint()).mx(t.space.at(1.0)).a11y_hidden();
        line = line.child(dot).child(Button::<App>::new(format!("{key}-undo"), "Undo").variant(ButtonVariant::Ghost).size(Size::Sm).disabled(true).build(t));
    }
    let mut out = col().w_full().gap(0.0).child(line);
    if pending {
        out = out.child(text(CHECKING).key(format!("{key}-why")).role("note").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    } else if standing && let Some(why) = now.and_then(|n| n.why.clone()) {
        out = out.child(text(why).key(format!("{key}-why")).role("note").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    }
    Some(crate::turn::settling(out).my(t.space.at(1.0)))
}

/// The Overview's "Landed in main" (only while no Land row is showing).
pub fn landed_in(s: &App, t: &Theme, root: &neko_protocol::TaskId) -> Option<El> {
    let l = s.pane.overview.get(root)?.landed.as_ref()?;
    let how = match l.how {
        LandHow::Merge => "Merged",
        LandHow::Squash => "Squashed",
    };
    let words = format!("Landed in {}", l.base);
    let detail = format!("\u{b7} {how} as {}", land::short(&l.id));
    Some(
        row()
            .key("overview-landed")
            .role("note")
            .label(format!("{words}, {} as {}", how.to_lowercase(), land::short(&l.id)))
            .w_full()
            .min_h(t.control.md)
            .gap(t.space.at(1.5))
            .center_y()
            .child(text(words).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).a11y_hidden())
            .child(text(detail).font(t.ty.sm).color(t.ink_muted()).a11y_hidden()),
    )
}

/// The commit sheet.
pub fn commit_sheet(s: &App, t: &Theme, layer: &mut Vec<El>) {
    let Some(sheet) = &s.ship.sheet else { return };
    let plan = &sheet.plan;
    let own = plan.own;
    let n = plan.files.len();
    let title = if own { "Commit".to_owned() } else { neko_protocol::commit::branch_question(&plan.branch) };
    let described = if own {
        format!("On {}, in this thread's own copy. Neko wrote the message from the thread's title and its files.", plan.branch)
    } else {
        format!("{} is your own branch, not one Neko made. Neko commits on it only after you say yes.", plan.branch)
    };
    let field = Input::new("commit-message", &sheet.edit, |s: &mut App| &mut s.ship.sheet.as_mut().expect("sheet").edit).name("Message").placeholder("What changed").on_submit(|s: &mut App| s.send_commit()).build(t);
    let mut files = col().key("commit-files").role("list").label(format!("{} that {} in", neko_protocol::words::plural(n, "file", "files"), if n == 1 { "goes" } else { "go" })).w_full().gap(0.0);
    for (i, f) in plan.files.iter().enumerate() {
        let mut line = row().key(format!("commit-file-{i}")).role("listitem").label(crate::review_view::file_label(f)).w_full().min_h(t.control.md - 4.0).gap(t.space.at(2.0)).center_y().child(
            text(crate::review_view::file_label(f)).font(mono(t, t.ty.sm)).color(t.ink()).truncate_middle().min_w(0.0).grow(1.0).a11y_hidden(),
        );
        if !f.binary {
            line = line.children(crate::turn::file_figures(t, f.added, f.removed));
        }
        files = files.child(line);
    }
    let mut list = col().key("commit-files-box").w_full().gap(t.space.at(1.5)).child(text(format!("{} {} in", neko_protocol::words::plural(n, "file", "files"), if n == 1 { "goes" } else { "go" })).font(t.ty.sm).color(t.ink_muted())).child(files);
    if plan.generated > 0 {
        list = list.child(text(format!("{} stay out.", neko_protocol::words::plural(plan.generated as usize, "generated file", "generated files"))).key("commit-generated").role("note").font(t.ty.sm).color(t.ink_faint()));
    }
    let mut dialog = Dialog::<App>::new("commit", title).description(described).width(440.0).child(field).child(list);
    if let Some(said) = &sheet.error {
        dialog = dialog.child(
            col()
                .key("commit-error")
                .role("alert")
                .label(said.clone())
                .w_full()
                .px(t.space.at(2.5))
                .py(t.space.at(2.0))
                .radius(t.radius.md)
                .border(0.5, t.c.danger.fg)
                .child(text(said.clone()).font(mono(t, t.ty.xs)).color(t.c.danger.fg).wrap().min_w(0.0).a11y_hidden()),
        );
    }
    let go_words = if own { "Commit".to_owned() } else { format!("Commit on {}", plan.branch) };
    let cancel = Button::<App>::new("commit-cancel", "Cancel").variant(ButtonVariant::Secondary).on_press(|s: &mut App| s.close_commit()).build(t);
    let go = Button::<App>::new("commit-go", go_words).disabled(sheet.edit.text.trim().is_empty() || sheet.busy).on_press(|s: &mut App| s.send_commit()).build(t);
    dialog.footer(vec![cancel, go]).open(true).on_close(|s: &mut App| s.close_commit()).build(t, layer);
    let _ = el();
}
