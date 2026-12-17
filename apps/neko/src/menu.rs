//! The menu bar (docs/knowledge/app-shell.md), through Rune's native menus.
//!
//! * Neko: **About Neko**, Services, Hide Neko ⌘H, Hide Others ⌥⌘H, Show All, Quit Neko ⌘Q
//! * File: **New Thread ⌘N**, **Search… ⌘K**, **Close Window ⌘W**
//! * Edit: Undo ⌘Z, Redo ⇧⌘Z, Cut, Copy, Paste, Select All, then AppKit's Start Dictation and Emoji & Symbols ⌃⌘Space
//! * View: **Home ⌘1**, **Needs You ⌘2**, **Rounds ⌘3**, **Briefing ⌘4**, **Usage ⌘5**, **Hide Sidebar / Show Sidebar ⌃⌘S**, **Enter / Exit Full Screen ⌃⌘F**
//! * Thread: **Stop ⌘.**, **Pin ⇧⌘P**, **Settle ⇧⌘S**, **Archive ⌃⌘A**, **Mark as Unread ⇧⌘U**, **Snooze… ⌥⌘Z**, **Previous Thread ⌘[**, **Next Thread ⌘]**, **Next Unread Thread ⌥⇧⌘↓**, **Previous Unread Thread ⌥⇧⌘↑**
//!   (the thread in view; a thread's row has the same items on a right-click and under its ⋯)
//! * Window: Minimize ⌘M, Zoom, Bring All to Front, the window list
//! * Help: **Neko Help** (the public README), registered as the help menu so macOS adds its search field, and **Sidebar Lab… ⌥⌘⇧L** (docs/knowledge/sidebar-lab.md)
//!
//! Every key here is the key table's (`keymap.rs`); the person can change any of them in Settings ▸ Shortcuts, and the bar is rebuilt.
//!
//! Neko's items are in bold. The app menu's Hide, Hide Others, Show All and Quit are winit's; Edit and Window are Rune's
//! `standard_menus`. Three things Rune does not do at this rev go through raw AppKit ([`native::fix_up`], run again for a moment after
//! every menu change, since Rune rebuilds its items then): registering the Help menu, removing Rune's own Window ▸ Close (File ▸
//! Close Window has ⌘W, as in Mail and Notes), and an Enter Full Screen AppKit may add by itself (kept off with
//! `NSFullScreenMenuItemEverywhere`, as Electron does, and removed if it shows anyway).

use rune::{MenuItem, Shortcut, Tx};

use crate::keymap::Keymap;
use crate::state::App;

/// What Help ▸ Neko Help opens.
pub const HELP_URL: &str = "https://github.com/NishantEC/neko#readme"; // privacy-ok: Neko's own public repository

/// One of Neko's items: its id, title, menu, key, and whether the window's own keys see the chord first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: &'static str,
    pub title: &'static str,
    /// None is the application menu.
    pub menu: Option<&'static str>,
    pub key: Option<String>,
    pub keys_first: bool,
    pub separator: bool,
}

/// The items Rune and AppKit put in the menu bar themselves, with their keys: listed so a test can prove no Neko key takes one of
/// theirs. Rune's Window ▸ Close ⌘W is not here: [`native::fix_up`] removes it.
pub const NATIVE: [(&str, &str, Option<&str>); 16] = [
    ("Neko", "Services", None),
    ("Neko", "Hide Neko", Some("cmd+h")),
    ("Neko", "Hide Others", Some("cmd+alt+h")),
    ("Neko", "Show All", None),
    ("Neko", "Quit Neko", Some("cmd+q")),
    ("Edit", "Undo", Some("cmd+z")),
    ("Edit", "Redo", Some("cmd+shift+z")),
    ("Edit", "Cut", Some("cmd+x")),
    ("Edit", "Copy", Some("cmd+c")),
    ("Edit", "Paste", Some("cmd+v")),
    ("Edit", "Select All", Some("cmd+a")),
    ("Edit", "Start Dictation", None),
    ("Edit", "Emoji & Symbols", Some("ctrl+cmd+space")),
    ("Window", "Minimize", Some("cmd+m")),
    ("Window", "Zoom", None),
    ("Window", "Bring All to Front", None),
];

/// One of Neko's items, with no key yet: [`model`] gives each the key the key table says (`keymap.rs`), so a key is written once.
fn item(id: &'static str, title: &'static str, menu: Option<&'static str>) -> Item {
    Item { id, title, menu, key: None, keys_first: true, separator: false }
}

/// Every item Neko adds, in menu order, for a window whose sidebar shows or not, whose right pane shows or not, and which is full screen or not.
pub fn model(keys: &Keymap, sidebar: bool, pane: bool, full_screen: bool, safe: bool) -> Vec<Item> {
    let items = vec![
        Item { keys_first: false, ..item("neko-about", "About Neko", None) },
        // After About in the app menu, where Mac apps keep it.
        item("neko-settings", "Settings…", None),
        // Safe mode (docs/knowledge/plugins.md): every plugin off for this session, nothing deleted.
        item("neko-safe-mode", if safe { "Start With Plugins" } else { "Start Without Plugins" }, None),
        item("neko-new-task", "New Thread", Some("File")),
        item("neko-search", "Search…", Some("File")),
        // Nothing is read until this is chosen (docs/knowledge/import.md). No key by default: it is used once; Settings ▸ Shortcuts can give it one.
        item("neko-import", "Import from Claude Code…", Some("File")),
        Item { separator: true, ..item("neko-file-sep", "", Some("File")) },
        item("neko-close-window", "Close Window", Some("File")),
        item("neko-home", "Home", Some("View")),
        item("neko-needs", "Needs You", Some("View")),
        item("neko-rounds", "Schedules", Some("View")),
        item("neko-briefing", "Catch up", Some("View")),
        item("neko-usage", "Usage", Some("View")),
        Item { separator: true, ..item("neko-view-sep", "", Some("View")) },
        item("neko-sidebar", if sidebar { "Hide Sidebar" } else { "Show Sidebar" }, Some("View")),
        item("neko-pane", if pane { "Hide Pane" } else { "Show Pane" }, Some("View")),
        item("neko-changes", "Changes", Some("View")),
        // The terminal and the dev server (docs/knowledge/terminal.md). ⌥⌘D, the key Pogon uses, is macOS's own Dock hiding, so Start is ⌥⌘R.
        item("neko-terminal", "Terminal", Some("View")),
        item("neko-dev-start", "Start Dev Server", Some("View")),
        item("neko-dev-output", "Dev Server Output", Some("View")),
        item("neko-dev-browser", "Open Dev Server in Browser", Some("View")),
        Item { keys_first: false, ..item("neko-full-screen", if full_screen { "Exit Full Screen" } else { "Enter Full Screen" }, Some("View")) },
        // Stop is ⌘., as in Terminal and Xcode: Escape never stops a run from here (docs/knowledge/app-shell.md, "Keyboard").
        item("neko-stop", "Stop", Some("Thread")),
        Item { separator: true, ..item("neko-thread-sep", "", Some("Thread")) },
        item("neko-pin", "Pin", Some("Thread")),
        item("neko-settle", "Put away", Some("Thread")),
        item("neko-archive", "Archive", Some("Thread")),
        item("neko-unread", "Mark as Unread", Some("Thread")),
        item("neko-side", "Side Question…", Some("Thread")),
        item("neko-fork", "Fork from Here…", Some("Thread")),
        item("neko-comment", "Comment on Selection", Some("Thread")),
        item("neko-snooze", "Snooze…", Some("Thread")),
        Item { separator: true, ..item("neko-thread-sep-2", "", Some("Thread")) },
        item("neko-previous", "Previous Thread", Some("Thread")),
        item("neko-next", "Next Thread", Some("Thread")),
        item("neko-next-unread", "Next Unread Thread", Some("Thread")),
        item("neko-previous-unread", "Previous Unread Thread", Some("Thread")),
        // The next ask waiting for the person (docs/knowledge/needs-you.md, "The card above the composer"): the next page of the card,
        // then the next thread that needs the person.
        item("neko-next-ask", "Next That Needs You", Some("Thread")),
        Item { keys_first: false, ..item("neko-help", "Neko Help", Some("Help")) },
        // The sidebar's drawing on fake data, to set every state (docs/knowledge/sidebar-lab.md).
        item("neko-sidebar-lab", "Sidebar Lab…", Some("Help")),
    ];
    items.into_iter().map(|i| Item { key: keys.chord(i.id), ..i }).collect()
}

/// The key a menu item has now, as it is written for people, from the key table the menu bar is built from (Search's actions show it).
pub fn key_of(keys: &Keymap, id: &str) -> Option<String> {
    keys.label(id)
}

pub fn action(id: &str) -> fn(&mut App, &mut Tx) {
    match id {
        "neko-about" => |_, _| crate::about::show(),
        "neko-settings" => |s, tx| {
            s.open_settings();
            tx.instant();
        },
        "neko-safe-mode" => |s, _| s.toggle_safe_mode(),
        "neko-new-task" => |s, tx| crate::new_thread(s, tx),
        "neko-home" => |s, tx| {
            s.go_new_thread();
            s.side_place = crate::sidebar::model::Place::Home;
            tx.instant();
        },
        "neko-needs" => |s, tx| {
            s.open_needs();
            tx.instant();
        },
        "neko-rounds" => |s, tx| {
            s.open_rounds();
            tx.instant();
        },
        "neko-briefing" => |s, tx| {
            s.open_briefing();
            tx.instant();
        },
        "neko-usage" => |s, tx| {
            s.open_usage();
            tx.instant();
        },
        "neko-search" => |s, tx| {
            s.toggle_palette();
            tx.instant();
        },
        "neko-import" => |s, tx| {
            s.open_import();
            tx.instant();
        },
        "neko-close-window" => |_, tx| tx.close_window(),
        "neko-sidebar" => |s, tx| {
            s.toggle_sidebar();
            tx.instant();
        },
        "neko-pane" => |s, tx| {
            s.toggle_pane();
            tx.instant();
        },
        "neko-changes" => |s, tx| {
            s.open_changes(None);
            tx.instant();
        },
        "neko-terminal" => |s, tx| {
            s.toggle_terminal();
            tx.instant();
        },
        "neko-dev-start" => |s, tx| {
            s.start_dev_in_view();
            tx.instant();
        },
        "neko-dev-output" => |s, tx| {
            s.show_dev_output();
            tx.instant();
        },
        "neko-dev-browser" => |s, _| s.open_dev_in_browser(),
        "neko-full-screen" => |_, tx| tx.toggle_full_screen(),
        "neko-stop" => |s, tx| {
            s.ask_stop();
            tx.instant();
        },
        "neko-pin" => |s, _| {
            if let Some(id) = s.thread_in_view() {
                s.toggle_pin(&id);
            }
        },
        "neko-settle" => |s, _| {
            if let Some(id) = s.thread_in_view() {
                s.toggle_settle(&id);
            }
        },
        "neko-archive" => |s, _| {
            if let Some(id) = s.thread_in_view() {
                s.toggle_archive(&id);
            }
        },
        "neko-unread" => |s, _| {
            if let Some(id) = s.thread_in_view() {
                s.toggle_unread(&id);
            }
        },
        "neko-side" => |s, tx| {
            if s.side_open(None) {
                tx.instant();
            }
        },
        "neko-fork" => |s, tx| {
            if s.fork_menu_here() {
                tx.instant();
            }
        },
        "neko-comment" => |s, tx| {
            if s.comment_selection() {
                tx.focus("reply-input", true);
            }
        },
        "neko-snooze" => |s, _| {
            if let Some(id) = s.thread_in_view() {
                s.toggle_snooze(&id);
            }
        },
        "neko-next-unread" => |s, tx| {
            if s.jump_unread(1) {
                tx.instant();
            }
        },
        "neko-previous-unread" => |s, tx| {
            if s.jump_unread(-1) {
                tx.instant();
            }
        },
        "neko-next-ask" => |s, tx| {
            if s.wait_next() {
                tx.instant();
            }
        },
        "neko-previous" => |s, tx| {
            if s.step_thread(-1) {
                tx.instant();
            }
        },
        "neko-next" => |s, tx| {
            if s.step_thread(1) {
                tx.instant();
            }
        },
        "neko-sidebar-lab" => |s, tx| {
            s.toggle_lab();
            tx.instant();
        },
        "neko-help" => |_, tx| {
            let _ = tx.open_url_then(HELP_URL, |_: &mut App, _, _| {});
        },
        _ => |_, _| {},
    }
}

/// The model as Rune's menu items.
pub fn items(model: &[Item]) -> Vec<MenuItem<App>> {
    model
        .iter()
        .map(|i| {
            if i.separator {
                return MenuItem::separator().menu(i.menu.unwrap_or("File"));
            }
            // In the app menu: About replaces AppKit's own; anything else follows it (Rune's default place).
            let mut m = if i.id == "neko-about" { MenuItem::about(i.title, action(i.id)) } else { MenuItem::new(i.title, action(i.id)) };
            m = m.id(i.id);
            if let Some(menu) = i.menu {
                m = m.menu(menu);
            }
            if let Some(key) = i.key.as_deref().and_then(|k| k.parse::<Shortcut>().ok()) {
                m = m.key_equivalent(key);
            }
            if i.keys_first {
                m = m.keys_first();
            }
            m
        })
        .collect()
}

/// Raw AppKit, for what Rune does not do at this rev.
pub mod native {
    /// Before the first window: keep AppKit from adding an Enter Full Screen item of its own to the View menu.
    pub fn prepare() {
        #[cfg(target_os = "macos")]
        mac::prepare();
    }

    /// After Rune has put Neko's items in: registers the Help menu, removes Rune's Window ▸ Close (File ▸ Close Window has ⌘W) and
    /// an AppKit Enter Full Screen if one appeared. True once the Help menu is found and registered.
    pub fn fix_up() -> bool {
        #[cfg(target_os = "macos")]
        {
            mac::fix_up()
        }
        #[cfg(not(target_os = "macos"))]
        {
            true
        }
    }

    #[cfg(target_os = "macos")]
    #[allow(unsafe_code)]
    mod mac {
        use objc2::rc::Retained;
        use objc2::runtime::AnyObject;
        use objc2::{MainThreadMarker, msg_send, sel};
        use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
        use objc2_foundation::NSString;

        /// What Rune's `MenuItem::menu` names a top-level menu it made (`rune.menu.<name>`), else its title.
        fn name(top: &NSMenuItem) -> String {
            // SAFETY: NSMenuItem implements NSUserInterfaceItemIdentification; main thread.
            let id: Option<Retained<NSString>> = unsafe { msg_send![top, identifier] };
            id.and_then(|id| id.to_string().strip_prefix("rune.menu.").map(str::to_owned)).unwrap_or_else(|| top.title().to_string())
        }

        fn menu_named(app: &NSApplication, wanted: &str) -> Option<Retained<NSMenu>> {
            let root = app.mainMenu()?;
            (0..root.numberOfItems()).filter_map(|i| root.itemAtIndex(i)).find(|i| name(i) == wanted).and_then(|i| i.submenu())
        }

        /// Removes the items of `menu` with `action` that AppKit routes (no target): Rune's and AppKit's own, never Neko's (each of
        /// Neko's items has Rune's target).
        fn remove_untargeted(menu: &NSMenu, action: objc2::runtime::Sel) {
            let found: Vec<_> = (0..menu.numberOfItems()).filter_map(|i| menu.itemAtIndex(i)).filter(|i| i.action() == Some(action) && i.target().is_none()).collect();
            for item in found {
                menu.removeItem(&item);
            }
        }

        pub fn prepare() {
            // SAFETY: NSUserDefaults is thread-safe; the dictionary and its key and value are retained for the call.
            unsafe {
                let defaults: Retained<AnyObject> = msg_send![objc2::class!(NSUserDefaults), standardUserDefaults];
                let no: Retained<AnyObject> = msg_send![objc2::class!(NSNumber), numberWithBool: false];
                let key = NSString::from_str("NSFullScreenMenuItemEverywhere");
                let dict: Retained<AnyObject> = msg_send![objc2::class!(NSDictionary), dictionaryWithObject: &*no, forKey: &*key];
                let _: () = msg_send![&*defaults, registerDefaults: &*dict];
            }
        }

        pub fn fix_up() -> bool {
            let Some(mtm) = MainThreadMarker::new() else { return false };
            let app = NSApplication::sharedApplication(mtm);
            if let Some(window) = menu_named(&app, "Window") {
                remove_untargeted(&window, sel!(performClose:));
            }
            if let Some(view) = menu_named(&app, "View") {
                remove_untargeted(&view, sel!(toggleFullScreen:));
            }
            let Some(help) = menu_named(&app, "Help") else { return false };
            // SAFETY: main thread; the menu is retained by the menu bar and by `help`.
            unsafe {
                let current: Option<Retained<NSMenu>> = msg_send![&*app, helpMenu];
                if current.as_deref().is_none_or(|c| !std::ptr::eq(c, &*help)) {
                    let _: () = msg_send![&*app, setHelpMenu: &*help];
                }
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_model() -> Vec<Item> {
        model(&Keymap::default(), true, false, false, false)
    }

    #[test]
    fn the_menus_hold_what_a_mac_user_expects() {
        let lines: Vec<String> = default_model().iter().filter(|i| !i.separator).map(|i| format!("{} / {} / {}", i.menu.unwrap_or("Neko"), i.title, i.key.as_deref().unwrap_or("-"))).collect();
        assert_eq!(
            lines,
            ["Neko / About Neko / -", "Neko / Settings… / cmd+,", "Neko / Start Without Plugins / -", "File / New Thread / cmd+n", "File / Search… / cmd+k", "File / Import from Claude Code… / -", "File / Close Window / cmd+w", "View / Home / cmd+1", "View / Needs You / cmd+2", "View / Schedules / cmd+3", "View / Catch up / cmd+4", "View / Usage / cmd+5", "View / Hide Sidebar / ctrl+cmd+s", "View / Show Pane / alt+cmd+b", "View / Changes / shift+cmd+g", "View / Terminal / cmd+j", "View / Start Dev Server / alt+cmd+r", "View / Dev Server Output / alt+shift+cmd+o", "View / Open Dev Server in Browser / alt+shift+cmd+w", "View / Enter Full Screen / ctrl+cmd+f", "Thread / Stop / cmd+.", "Thread / Pin / shift+cmd+p", "Thread / Put away / shift+cmd+s", "Thread / Archive / ctrl+cmd+a", "Thread / Mark as Unread / shift+cmd+u", "Thread / Side Question… / alt+cmd+s", "Thread / Fork from Here… / alt+cmd+f", "Thread / Comment on Selection / alt+cmd+c", "Thread / Snooze… / alt+cmd+z", "Thread / Previous Thread / cmd+[", "Thread / Next Thread / cmd+]", "Thread / Next Unread Thread / alt+shift+cmd+down", "Thread / Previous Unread Thread / alt+shift+cmd+up", "Thread / Next That Needs You / shift+cmd+.", "Help / Neko Help / -", "Help / Sidebar Lab… / alt+shift+cmd+l"]
        );
        let folded = model(&Keymap::default(), false, true, true, false);
        assert!(folded.iter().any(|i| i.title == "Show Sidebar") && folded.iter().any(|i| i.title == "Hide Pane") && folded.iter().any(|i| i.title == "Exit Full Screen"), "titles follow the window");
    }

    /// Every menu item with a key is a command of the key table, and shows the key the table (with the person's changes) says.
    #[test]
    fn a_menu_shows_only_keys_from_the_table_changed_ones_included() {
        let mut changed = Keymap::default();
        changed.set("neko-next-unread", Some("ctrl+cmd+j".into()));
        changed.set("neko-pin", None);
        for map in [Keymap::default(), changed.clone()] {
            for i in model(&map, true, false, false, false) {
                if i.separator {
                    continue;
                }
                assert!(crate::keymap::find(i.id).is_some(), "{} is a command of the table", i.id);
                assert_eq!(i.key, map.chord(i.id), "{} shows the table's key", i.id);
            }
        }
        let m = model(&changed, true, false, false, false);
        assert_eq!(m.iter().find(|i| i.id == "neko-next-unread").and_then(|i| i.key.as_deref()), Some("ctrl+cmd+j"));
        assert_eq!(m.iter().find(|i| i.id == "neko-pin").and_then(|i| i.key.as_deref()), None, "a cleared key leaves the item with none");
        assert_eq!(key_of(&changed, "neko-next-unread").as_deref(), Some("⌃ ⌘ J"));
        assert_eq!(key_of(&Keymap::default(), "neko-next-unread").as_deref(), Some("⌥ ⇧ ⌘ ↓"));
    }

    /// No file writes a key chord by itself: the table is the one place (the native items and tests excepted).
    #[test]
    fn no_chord_is_written_outside_the_table() {
        let mut found = Vec::new();
        let mut stack = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                if !name.ends_with(".rs") || name == "keymap.rs" || name == "scenes.rs" {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                let live = text.split("#[cfg(test)]").next().unwrap_or("");
                for (n, line) in live.lines().enumerate() {
                    if line.trim_start().starts_with("//") || line.trim_start().starts_with("(\"") {
                        continue;
                    }
                    for word in ["\"ctrl+", "\"alt+", "\"shift+", "\"cmd+"] {
                        if line.contains(word) {
                            found.push(format!("{name}:{}: {}", n + 1, line.trim()));
                        }
                    }
                }
            }
        }
        assert!(found.is_empty(), "a chord is written outside the key table:\n{}", found.join("\n"));
    }

    /// The first chord two of these share, by what each is called.
    fn duplicate(all: impl IntoIterator<Item = (String, String)>) -> Option<String> {
        let mut seen: Vec<(Shortcut, String)> = Vec::new();
        for (key, name) in all {
            let parsed = key.parse::<Shortcut>().unwrap_or_else(|_| panic!("{key} parses"));
            if let Some((_, other)) = seen.iter().find(|(k, _)| *k == parsed) {
                return Some(format!("{name} and {other} both take {key}"));
            }
            seen.push((parsed, name));
        }
        None
    }

    /// Every chord of the menu bar, with the system's and AppKit's own.
    fn menu_and_native(model: Vec<Item>) -> Vec<(String, String)> {
        let native = NATIVE.iter().filter_map(|(menu, title, key)| key.map(|k| (k.to_owned(), format!("{menu} ▸ {title}"))));
        let ours = model.into_iter().filter_map(|i| i.key.map(|k| (k, format!("{:?} ▸ {}", i.menu, i.title))));
        native.chain(ours).collect()
    }

    #[test]
    fn no_two_menu_items_share_a_key_neither_neko_s_nor_the_system_s() {
        if let Some(clash) = duplicate(menu_and_native(default_model())) {
            panic!("{clash}");
        }
        // The check itself catches a chord bound twice: ⌘⇧G once more.
        let mut twice = default_model();
        twice.push(Item { key: Some("shift+cmd+g".into()), ..item("neko-changes-again", "Changes again", Some("View")) });
        assert!(duplicate(menu_and_native(twice)).is_some_and(|c| c.contains("shift+cmd+g")), "a chord bound twice fails");
    }

    #[test]
    fn ids_are_unique() {
        let m = default_model();
        let mut ids: Vec<&str> = m.iter().map(|i| i.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), m.len());
    }
}
