//! The sidebar (docs/knowledge/app-shell.md, "The sidebar"; docs/knowledge/design.md, "Sidebar"): a rail of places on the window's
//! ground, and beside it, where the place has one, a panel inside the window's one grey card, which holds the main area too; one
//! hairline in the card divides the panel from the main area (option E of the Sidebar lab, the owner's pick, 2026-12-13; one card
//! for everything right of the rail, 2026-12-16).
//!
//! * [`model`]: the view model, [`model::Side`], that both the real app and the lab map their data onto.
//! * [`draw`]: the one drawing code, from a [`model::Side`].
//! * [`real`]: the real app's data as a [`model::Side`], and what a press does in the app.
//!
//! Here: the card (its colour, inset, corner and shadows: [`card`]), the width the sidebar takes, and the two menus only the real app
//! has, a thread's and a project's, opened by a right-click on the row.

pub mod draw;
pub mod model;
pub mod real;

pub use real::sidebar;

use neko_protocol::{Task, Workspace};
use rune::{Color, El, Shadow, el};

use crate::shelf::Shelf;
use crate::state::{App, Effect, Pick};
use crate::ui::base::{Shape, Theme};
use crate::ui::dropdown_menu::{DropdownMenu, DropdownMenuItem};
use crate::view::{SIDEBAR, menu_named};

/// The vertical rhythm Settings' lists share with the shell, in steps of the theme's spacing unit (docs/knowledge/design.md):
/// stacked rows `ROW_GAP_STEPS` apart, groups `SECTION_GAP_STEPS`, sections `GROUP_GAP_STEPS`.
pub const ROW_GAP_STEPS: f32 = 0.5;
pub const SECTION_GAP_STEPS: f32 = 3.0;
pub const GROUP_GAP_STEPS: f32 = 5.0;

/// How far the card sits in from the window's right and bottom edges and from the rail (from the window's left edge while the
/// sidebar is hidden); its top is [`draw::card_top`], under the traffic lights.
pub const INSET: f32 = 8.0;
/// The card's corner radius: the window's own corner less the inset, so the two curves run parallel.
pub const PANEL_RADIUS: f32 = 14.0;

/// The card's colour, which the panel, the main area and the right pane all sit on (none has a fill of its own): in light a step
/// warmer than the page (the paper), as Mac sidebars sit beside their content. In dark, A: the window's one ground; B and the hybrid:
/// the ground lifted a fixed step (the page and the ground are one colour in dark, so the lift is taken from the ground, never from
/// the page). Every mark, dot and ring inside the card is measured against it.
pub fn panel_bg(t: &Theme) -> Color {
    if !t.dark {
        rune_ui_style::mix(t.c.page.bg, t.c.surface.bg, 0.35)
    } else if crate::view::flush() {
        t.c.page.bg
    } else {
        // The card's lift is taken from the page's colour (the window's dark ground in every look).
        rune_ui_style::mix(t.c.page.bg, Color::WHITE, 0.088)
    }
}

/// The right pane's ground: the card's, as the conversation's (the pane has no fill of its own; its marks are measured against it).
pub fn pane_bg(t: &Theme) -> Color {
    panel_bg(t)
}

/// The width the sidebar takes in the window, where the main area starts: the rail, the card's inset beside it, and the panel and
/// its hairline where the place has one ([`model::Place::has_panel`]).
pub fn outer_width(panel: bool) -> f32 {
    draw::RAIL + INSET + if panel { SIDEBAR + HAIRLINE } else { 0.0 }
}

/// The one line inside the card between the panel and the main area (House's `line` token).
pub const HAIRLINE: f32 = 1.0;

/// The window's one grey card behind everything right of the rail: [`panel_bg`], [`PANEL_RADIUS`], a hairline edge, a soft
/// shadow, lit from above in dark; out of the flow, pinned [`INSET`] in from the rail (or the window's left edge) and from the
/// window's right and bottom edges, and [`draw::card_top`] from its top. It paints under its siblings (the panel and the main
/// area lie over it, with no fill of their own).
pub fn card(t: &Theme, left: f32) -> El {
    let edge = if t.dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.07) };
    let mut p = el()
        .key("window-card")
        .pin(Some(left), Some(draw::card_top()), Some(INSET), Some(INSET))
        .radius(PANEL_RADIUS)
        .round_as(t)
        .fill(panel_bg(t))
        .border(1.0, edge)
        .box_shadow(Shadow { y: 1.0, blur: 3.0, color: Color::BLACK.alpha(if t.dark { 0.4 } else { 0.06 }), ..Shadow::default() })
        .box_shadow(Shadow { y: 8.0, blur: 24.0, spread: -8.0, color: Color::BLACK.alpha(if t.dark { 0.5 } else { 0.12 }), ..Shadow::default() })
        .paint_order(-1)
        .a11y_hidden();
    if t.dark {
        p = p.box_shadow(Shadow { y: 1.0, inset: true, color: Color::WHITE.alpha(0.06), ..Shadow::default() });
    }
    p
}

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
            let item = DropdownMenuItem::new(if on { "Bring back" } else { "Put away" }).on_select(move |s: &mut App| s.settle_thread(&id, !on));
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
