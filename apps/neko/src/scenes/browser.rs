//! The browser plugin's scenes (docs/knowledge/browser.md): the Browser tab of the right pane (a cat's browser open and pictured, not
//! open, taken over, with a notice) and the plugin's card in Settings ▸ Plugins (off, on, no Chrome found, Remove asking what goes).
//! The picture is a drawn placeholder page on example.com; no real screen is ever captured. Placeholder data only.

use neko_protocol::{BrowserInfo, BrowserShot, BrowserState};
use rune::Pixels;

use super::with_workspaces;
use crate::browser::Seen;
use crate::pane::Tab;
use crate::state::App;

/// A flat page, as a browser's picture of one: an address bar, a heading, lines of text and two buttons.
fn raw() -> (u32, u32, Vec<u8>) {
    let (w, h) = (480u32, 300u32);
    let paper = [250u8, 250, 248, 255];
    let bar = [236u8, 236, 232, 255];
    let pill = [214u8, 214, 208, 255];
    let ink = [60u8, 60, 56, 255];
    let grey = [190u8, 190, 184, 255];
    let blue = [59u8, 110, 245, 255];
    let mut raw = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let px = if y < 28 {
                if (36..300).contains(&x) && (7..21).contains(&y) { pill } else { bar }
            } else if y == 28 {
                pill
            } else if (52..64).contains(&y) && (28..180).contains(&x) {
                ink
            } else if (206..236).contains(&y) && (28..116).contains(&x) {
                blue
            } else if (206..236).contains(&y) && (126..206).contains(&x) {
                pill
            } else if y >= 84 && (y - 84) % 22 < 8 && (y - 84) / 22 < 5 && (28..(180 + ((y - 84) / 22 * 53) % 240)).contains(&x) {
                grey
            } else {
                paper
            };
            raw.extend(px);
        }
    }
    (w, h, raw)
}

fn picture() -> Pixels {
    let (w, h, raw) = raw();
    let p = Pixels::new();
    p.set(w, h, raw);
    p
}

/// What pointing at an element finds on that page: the heading, a paragraph, two buttons. Boxes are in the picture's own pixels.
pub fn sample_pick(task: &neko_protocol::TaskId) -> (neko_protocol::BrowserPick, std::rc::Rc<(u32, u32, Vec<u8>)>) {
    use neko_protocol::PickElement;
    let el = |short: &str, selector: &str, tag: &str, text: &str, role: &str, name: &str, x: f64, y: f64, w: f64, h: f64| PickElement { selector: selector.into(), short: short.into(), tag: tag.into(), text: text.into(), role: role.into(), name: name.into(), x, y, w, h };
    let elements = vec![
        el("h1", "h1", "h1", "Getting started", "heading", "Getting started", 28.0, 48.0, 160.0, 20.0),
        el("p.lead", "p.lead", "p", "Install the tool and make your first project.", "", "", 28.0, 84.0, 330.0, 100.0),
        el("button.save", "form > button.save", "button", "Save", "button", "Save", 28.0, 206.0, 88.0, 30.0),
        el("button.cancel", "form > button.cancel", "button", "Cancel", "button", "Cancel", 126.0, 206.0, 80.0, 30.0),
    ];
    let (w, h, bytes) = raw();
    let pick = neko_protocol::BrowserPick { task: task.clone(), url: "https://example.com/docs/getting-started".into(), title: "Getting started".into(), width: 480.0, height: 300.0, png: None, elements };
    (pick, std::rc::Rc::new((w, h, bytes)))
}

fn info(on: bool, chrome: bool, profiles: u32) -> BrowserInfo {
    BrowserInfo { on, chrome: chrome.then(|| "Google Chrome".to_owned()), problem: (!chrome).then(|| "No Chrome was found on this Mac. The browser plugin uses the Google Chrome you have installed (Chromium, Edge and Brave work too). Install one and try again.".to_owned()), profiles }
}

/// mochi's own thread with its Browser tab shown, in the state given.
fn tab(s: &mut App, state: BrowserState, pic: bool, notice: Option<&str>) {
    let own = super::cattains::talked(s);
    s.browser.info = Some(info(true, true, 2));
    let (url, title) = if state == BrowserState::Idle && !pic { (String::new(), String::new()) } else { ("https://example.com/docs/getting-started".to_owned(), "Getting started".to_owned()) };
    let shot = BrowserShot { task: own.clone(), state, cat: Some("mochi".into()), url, title, png: None, at_ms: s.now_ms - 2_000, notice: notice.map(str::to_owned) };
    s.browser.seen.insert(own.clone(), Seen { shot, pixels: pic.then(picture) });
    s.open = Some(own.clone());
    s.pane.choice = Some(true);
    s.pane.sheet = true;
    s.pane.tab.insert(own, Tab::Browser);
}

/// Pointing at an element: the page's frozen picture, and the button under the pointer outlined and named.
pub fn pick_hover(s: &mut App, hover: Option<usize>) {
    tab(s, BrowserState::Open, true, None);
    let own = s.open.clone().unwrap_or_else(|| neko_protocol::TaskId(String::new()));
    let (pick, rgba) = sample_pick(&own);
    let pixels = Pixels::new();
    pixels.set(rgba.0, rgba.1, rgba.2.clone());
    s.browser.pick = Some(crate::browser::PickMode { task: own, look: Some(crate::browser::Look { pick, pixels: Some(pixels), rgba: Some(rgba), hover }) });
}

/// The cat's browser open on a page, the picture following its steps.
pub fn tab_open(s: &mut App) {
    tab(s, BrowserState::Open, true, None);
}

/// No browser open for the cat yet.
pub fn tab_idle(s: &mut App) {
    tab(s, BrowserState::Idle, false, None);
}

/// The person has the browser: a window opened for them to sign in.
pub fn tab_taken(s: &mut App) {
    tab(s, BrowserState::Taken, true, None);
}

/// Handed back, with the daemon's note.
pub fn tab_handed_back(s: &mut App) {
    tab(s, BrowserState::Idle, true, Some("Handed back. Sign-ins are kept for this cat."));
}

fn settings(s: &mut App, i: BrowserInfo) {
    with_workspaces(s);
    s.browser.info = Some(i);
    s.settings_open = true;
    s.settings_page = crate::plugins::SETTINGS_PAGE;
    s.plugin_ui.view = crate::plugins::View::Detail(crate::plugins::Which::Browser);
    s.tasks_loaded = true;
}

/// Settings ▸ Plugins with the browser off, as it ships.
pub fn settings_off(s: &mut App) {
    settings(s, info(false, true, 0));
}

/// On, with two cats' profiles saved.
pub fn settings_on(s: &mut App) {
    settings(s, info(true, true, 2));
}

/// On, and no Chrome on this Mac.
pub fn settings_no_chrome(s: &mut App) {
    settings(s, info(true, false, 0));
}

/// Remove pressed: the card says what goes.
pub fn settings_remove(s: &mut App) {
    settings(s, info(true, true, 2));
    s.browser.confirm_remove = true;
}
