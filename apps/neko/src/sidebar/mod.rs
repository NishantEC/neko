//! The sidebar (docs/knowledge/app-shell.md, "The sidebar"; docs/knowledge/design.md, "Sidebar"): a rail of places and, where the
//! place has one, a panel beside it, both on the window's one ground, ended by one hairline (option E of the Sidebar lab, the
//! owner's pick, 2026-12-13; one surface and one line, 2026-12-16).
//!
//! * [`model`]: the view model, [`model::Side`], that both the real app and the lab map their data onto.
//! * [`draw`]: the one drawing code, from a [`model::Side`].
//! * [`real`]: the real app's data as a [`model::Side`], and what a press does in the app.
//!
//! Here: the ground the sidebar sits on and the width it takes, and the two menus only the real app has, a thread's and a project's,
//! opened by a right-click on the row.

pub mod draw;
pub mod model;
pub mod real;

pub use real::sidebar;

use neko_protocol::{Task, Workspace};
use rune::{Color, El, el};

use crate::shelf::Shelf;
use crate::state::{App, Effect, Pick};
use crate::ui::base::Theme;
use crate::ui::dropdown_menu::{DropdownMenu, DropdownMenuItem};
use crate::view::{SIDEBAR, menu_named};

/// The vertical rhythm Settings' lists share with the shell, in steps of the theme's spacing unit (docs/knowledge/design.md):
/// stacked rows `ROW_GAP_STEPS` apart, groups `SECTION_GAP_STEPS`, sections `GROUP_GAP_STEPS`.
pub const ROW_GAP_STEPS: f32 = 0.5;
pub const SECTION_GAP_STEPS: f32 = 3.0;
pub const GROUP_GAP_STEPS: f32 = 5.0;

/// What the sidebar sits on: the window's one ground, the page's colour, the same under the rail, the panel and the main area (the
/// owner, 2026-12-16: one surface, one line). Its rows' marks and dots are measured against it.
pub fn panel_bg(t: &Theme) -> Color {
    t.c.page.bg
}

/// The right pane's ground: the content's own in A and the hybrid (one plain ground for the content and the pane); B lifts it a
/// step in dark and warms it in light, as B's card was.
pub fn pane_bg(t: &Theme) -> Color {
    if crate::view::flat() {
        t.c.page.bg
    } else if !t.dark {
        rune_ui_style::mix(t.c.page.bg, t.c.surface.bg, 0.35)
    } else {
        rune_ui_style::mix(t.c.page.bg, Color::WHITE, 0.088)
    }
}

/// The width the sidebar takes in the window, its hairline included: the rail, the panel where the place has one
/// ([`model::Place::has_panel`]), and the one line that ends it.
pub fn outer_width(panel: bool) -> f32 {
    draw::RAIL + if panel { SIDEBAR } else { 0.0 } + HAIRLINE
}

/// The one line between the sidebar and the main area (House's `line` token).
pub const HAIRLINE: f32 = 1.0;

/// What a cat is doing, in a few words ("Needs you", "Working on 2", "Napping"): its Profile and Settings ▸ Cats say it.
pub fn cat_words(s: &App, c: &neko_protocol::Cat) -> String {
    let w = s.cat_state(&c.id).words();
    let mut ch = w.chars();
    ch.next().map(|f| f.to_uppercase().collect::<String>() + ch.as_str()).unwrap_or_default()
}

/// One of Pin, Settle and Archive as a menu item: it says which way it goes and is off while the thread cannot be settled or
/// archived (it works).
pub fn shelf_item(s: &App, task: &Task, shelf: Shelf, id: neko_protocol::TaskId) -> DropdownMenuItem<App> {
    match shelf {
        Shelf::Pin => {
            let on = task.pinned;
            DropdownMenuItem::new(if on { "Unpin" } else { "Pin to top" }).on_select(move |s: &mut App| s.pin_thread(&id, !on))
        }
        Shelf::Settle => {
            let on = task.settled;
            let item = DropdownMenuItem::new(if on { "Bring back" } else { "Settle" }).on_select(move |s: &mut App| s.settle_thread(&id, !on));
            if on { item } else { item.disabled(!s.can_shelve(&task.id, Shelf::Settle)) }
        }
        Shelf::Archive => {
            let on = task.archived;
            let item = DropdownMenuItem::new(if on { "Restore" } else { "Archive" }).on_select(move |s: &mut App| s.archive_thread(&id, !on));
            if on { item } else { item.disabled(!s.can_shelve(&task.id, Shelf::Archive)) }
        }
    }
}

/// The still anchor a right-click menu opens from: out of the accessibility tree (a button inside a list option is not allowed);
/// the menu itself is what the keys and VoiceOver reach.
fn anchor(key: String) -> El {
    el().key(key).size(24.0, 20.0).a11y_hidden()
}

/// A thread's menu (a right-click on its row): Pin, Settle, Mark as unread (or read), Archive, Snooze…, Remove thread…. Its letters
/// work while it is open ([`App::thread_menu_key`]); the same actions are in the band's menu and the Thread menu.
pub fn thread_menu(s: &App, t: &Theme, task: &Task, layer: &mut Vec<El>) -> El {
    let key = format!("thread-menu-{}", task.id.0);
    let open = s.menu_open.as_deref() == Some(key.as_str());
    let name = format!("Options for {}", task.title);
    let (a, b, c, d, e) = (task.id.clone(), task.id.clone(), task.id.clone(), task.id.clone(), task.id.clone());
    let unread = task.unread();
    let menu = DropdownMenu::new(key.clone())
        .trigger(anchor(format!("{key}-button")))
        .open(open)
        .min_width(210.0)
        .on_close(|s: &mut App| s.menu_open = None)
        .item(shelf_item(s, task, Shelf::Pin, a).shortcut("P"))
        .item(shelf_item(s, task, Shelf::Settle, b).shortcut("S"))
        .item(if unread {
            DropdownMenuItem::new("Mark as read").shortcut("U").on_select(move |s: &mut App| s.mark_read(&c))
        } else {
            // The thread in view is read as soon as anything arrives, so it cannot be left unread.
            DropdownMenuItem::new("Mark as unread").shortcut("U").disabled(s.open.as_ref() == Some(&task.id)).on_select(move |s: &mut App| s.mark_unread(&c))
        })
        .item(shelf_item(s, task, Shelf::Archive, d).shortcut("A"));
    let menu = snooze_items(s, task, menu).danger_item(DropdownMenuItem::new("Remove thread…").disabled(task.thread_status == neko_protocol::ThreadStatus::Working).on_select(move |s: &mut App| s.ask_remove_task(&e)));
    menu_named(menu, t, layer, &name, open)
}

/// The snooze row of a thread's menu: Snooze… (the panel has the four choices), or Unsnooze for a thread that is snoozed. One row, not
/// four: the kit's menu is 320 points high at most and scrolls past that, and Remove thread… must never be hidden below the fold.
fn snooze_items(s: &App, task: &Task, menu: DropdownMenu<App>) -> DropdownMenu<App> {
    let id = task.id.clone();
    if task.snoozed() {
        return menu.item(DropdownMenuItem::new("Unsnooze").shortcut("Z").on_select(move |s: &mut App| s.unsnooze_thread(&id)));
    }
    menu.item(DropdownMenuItem::new("Snooze…").shortcut("Z").disabled(!s.can_snooze(&task.id)).on_select(move |s: &mut App| s.open_snooze_dialog(&id)))
}

/// A project's menu (a right-click on its card): Open project, Rename…, Reveal in Finder, Locate… (when its folder is not found), Move
/// up and down, Remove project….
pub fn project_menu(s: &App, t: &Theme, w: &Workspace, layer: &mut Vec<El>) -> El {
    let key = format!("ws-menu-{}", w.id);
    let open = s.menu_open.as_deref() == Some(key.as_str());
    let (a, b, c, d, e) = (w.id.clone(), w.id.clone(), w.id.clone(), w.id.clone(), w.id.clone());
    let folder = w.folder.clone().unwrap_or_default();
    let mut menu = DropdownMenu::new(key.clone())
        .trigger(anchor(format!("ws-{}-menu", w.id)))
        .open(open)
        .min_width(200.0)
        .on_close(|s: &mut App| s.menu_open = None)
        .item(DropdownMenuItem::new("Open project").on_select({
            let id = w.id.clone();
            move |s: &mut App| {
                s.menu_open = None;
                s.open_project(&id);
            }
        }))
        .item(DropdownMenuItem::new("Rename…").on_select(move |s: &mut App| s.start_rename(&a)))
        .item(DropdownMenuItem::new("Reveal in Finder").disabled(w.missing).on_select(move |s: &mut App| {
            s.menu_open = None;
            s.effects.push(Effect::Reveal(folder.clone()));
        }));
    if w.missing {
        menu = menu.item(DropdownMenuItem::new("Locate…").on_select(move |s: &mut App| {
            s.menu_open = None;
            s.effects.push(Effect::PickFolder(Pick::Locate(b.clone())));
        }));
    }
    menu = menu
        .separator()
        .item(DropdownMenuItem::new("Move up").disabled(!s.can_move(&w.id, -1)).on_select(move |s: &mut App| s.move_workspace(&c, -1)))
        .item(DropdownMenuItem::new("Move down").disabled(!s.can_move(&w.id, 1)).on_select(move |s: &mut App| s.move_workspace(&d, 1)))
        .danger_item(DropdownMenuItem::new("Remove project…").on_select(move |s: &mut App| s.ask_remove_workspace(&e)));
    menu_named(menu, t, layer, &format!("{} options", w.name), open)
}
