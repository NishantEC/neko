//! Settings ▸ Projects: the folders the person added, each with its folder and how many threads it has, and what can be done to it
//! (docs/knowledge/workspaces.md).

use std::rc::Rc;

use rune::{El, col, row, text};
use rune_ui_style::{ButtonVariant, Size};

use super::look::{self, Group, Row, footnote};
use super::Found;
use crate::state::App;
use crate::ui::badge::Badge;
use crate::ui::base::{Theme, Tone};
use crate::ui::button::Button;

fn card(s: &App, t: &Theme, w: &neko_protocol::Workspace) -> El {
    let key = format!("settings-ws-{}", w.id);
    let n = s.tasks_in(&w.id).len();
    let count = if n == 0 { "No threads yet".to_owned() } else { neko_protocol::words::plural(n, "thread", "threads") };
    let folder = match &w.folder {
        Some(f) => crate::task_view::show_path(f, "", s.home.as_deref()),
        None => "No folder: each thread gets a scratch folder of its own".to_owned(),
    };
    let mut r = Row::new(key.clone(), &crate::ui::icons::FOLDER, w.name.clone())
        .line(text(folder).key(format!("{key}-folder")).font(t.ty.xs).color(t.ink_muted()).truncate_middle().min_w(0.0).help(w.folder.clone().unwrap_or_default()))
        .line(text(count).key(format!("{key}-count")).font(t.ty.xs).color(t.ink_faint()));
    if w.missing {
        r = r.aside(Badge::new(format!("{key}-missing"), "Folder not found").tone(Tone::Warning).dot().build(t));
    }
    if !w.is_general() {
        let mut actions = row().gap(t.space.at(1.5)).center_y();
        let id = w.id.clone();
        actions = actions.child(Button::new(format!("{key}-rename"), "Rename…").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.start_rename(&id)).build(t));
        if w.missing {
            let id = w.id.clone();
            let locate: Rc<dyn Fn(&mut App, &mut rune::Tx)> = Rc::new(move |s: &mut App, tx: &mut rune::Tx| crate::pick_folder(s, crate::state::Pick::Locate(id.clone()), tx));
            actions = actions.child(Button::<App>::new(format!("{key}-locate"), "Locate…").variant(ButtonVariant::Secondary).size(Size::Sm).build(t).on_press_tx(move |s: &mut App, tx: &mut rune::Tx| locate(s, tx)));
        } else if let Some(f) = w.folder.clone() {
            actions = actions.child(Button::<App>::new(format!("{key}-reveal"), "Reveal in Finder").variant(ButtonVariant::Secondary).size(Size::Sm).build(t).on_press_tx(move |_: &mut App, tx: &mut rune::Tx| {
                let _ = tx.reveal_path(&f);
            }));
        }
        let id = w.id.clone();
        actions = actions.child(Button::new(format!("{key}-remove"), "Remove…").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.ask_remove_workspace(&id)).build(t));
        r = r.below(actions);
    }
    r.build(t).role("group").label(w.name.clone())
}

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    let mut foot = col().w_full().gap(t.space.at(1.0)).child(footnote(
        t,
        "settings-workspaces-words",
        "Folders you added. A new thread works in the one you choose; in No project each thread gets a scratch folder of its own. Removing a project takes it off the list only: nothing on disk is touched.",
    ));
    let removed: Vec<&str> = s.workspaces.iter().filter(|w| !w.is_active()).map(|w| w.name.as_str()).collect();
    if !removed.is_empty() {
        foot = foot.child(footnote(t, "settings-ws-removed", format!("Removed: {}. Their threads stay readable in the sidebar. Add a folder again to bring its project back.", removed.join(", "))));
    }
    let mut part = Group::new("settings-workspaces", "Folders").foot(foot);
    for w in s.workspaces.iter().filter(|w| w.is_active()) {
        part = part.row(f.lit_row(t, &format!("settings-ws-{}", w.id), card(s, t, w)));
    }
    let add = Button::<App>::new("settings-add-workspace", "Add project…").variant(ButtonVariant::Secondary).size(Size::Sm).build(t).on_press_tx(|s: &mut App, tx: &mut rune::Tx| crate::pick_folder(s, crate::state::Pick::Add { select: false }, tx));
    part = part.row(Row::new("settings-add-workspace-row", &crate::icons::FOLDER_PLUS, "Add a folder as a project").aside(f.lit_hug(t, "settings-add-workspace", add)).build(t));
    let branches = Group::new("settings-branches", "Worktree branches").row(
        Row::new("settings-branches-words", &crate::icons::BRANCH, "A branch for each thread")
            .desc("In a git project each new thread works in a worktree of its own, on a branch named neko/ and the thread's short id. Your own branches are never touched. Choose \u{201c}In the folder\u{201d} on New thread to work in the project's own folder instead.")
            .build(t),
    );
    look::groups(t, vec![part.build(t), f.lit(t, "settings-branches", branches.build(t))])
}
