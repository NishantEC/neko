//! The browser plugin in the window (docs/knowledge/browser.md): what the daemon last said about the plugin and about each thread's cat's
//! browser, the picture decoded for the Browser tab, Take over and I'm done, and the plugin's switch and removal. The drawing is
//! `browser_view.rs`.
//!
//! The Browser tab asks for the latest picture about every second and a half while it is shown (`browser_tick`), one request at a time;
//! the daemon answers from its last picture and never waits for the cat's step. Nothing is asked while the tab is not on screen.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use neko_protocol::{BrowserInfo, BrowserPick, BrowserShot, BrowserState, Reply, Request, TaskId};
use rune::{Pixels, Tx};

use crate::pane::Tab;
use crate::state::App;

/// How often the Browser tab asks for a picture while it is shown.
pub const POLL_SECS: f64 = 1.5;

/// What a request of ours was for, by its id.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    Info,
    /// The plugin's numbers asked again (how many profiles): changes nothing on the card.
    Refresh,
    Shot(TaskId),
    /// A frozen look at the page, for pointing at an element.
    Pick(TaskId),
    Take(TaskId),
    Back(TaskId),
    Remove,
}

/// A thread's browser as the tab draws it: the daemon's words, and the picture decoded.
pub struct Seen {
    pub shot: BrowserShot,
    pub pixels: Option<Pixels>,
}

/// A frozen look at the page while the person points at an element: the daemon's picture and elements, the picture decoded for
/// drawing and kept as pixels for the chip's crop, and what is highlighted now.
pub struct Look {
    pub pick: BrowserPick,
    pub pixels: Option<Pixels>,
    /// The picture's size and RGBA bytes, for the crop on the chip's preview.
    pub rgba: Option<Rc<(u32, u32, Vec<u8>)>>,
    /// The element highlighted (an index into `pick.elements`): under the pointer, or where the arrow keys are.
    pub hover: Option<usize>,
}

/// Pick mode: the person is pointing at an element in this thread's Browser tab (docs/knowledge/browser.md, "Point at an element").
pub struct PickMode {
    pub task: TaskId,
    /// None until the daemon has answered.
    pub look: Option<Look>,
}

/// The smallest element that holds the point (`x`, `y`, in CSS pixels of the page's visible area); of equal size the later one.
pub fn element_at(pick: &BrowserPick, x: f64, y: f64) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (i, e) in pick.elements.iter().enumerate() {
        if x >= e.x && x < e.x + e.w && y >= e.y && y < e.y + e.h {
            let area = e.w * e.h;
            if best.is_none_or(|(_, a)| area <= a) {
                best = Some((i, area));
            }
        }
    }
    best.map(|(i, _)| i)
}

#[derive(Default)]
pub struct State {
    /// Pick mode, when the person is pointing at an element.
    pub pick: Option<PickMode>,
    /// Where the pick picture was last drawn, `[x, y, w, h]` in points: pointer positions are mapped from it to the page's pixels.
    pub pick_box: [f32; 4],
    /// The plugin: None until the daemon says.
    pub info: Option<BrowserInfo>,
    /// Each thread's browser (by the thread the pane is about), as last said.
    pub seen: HashMap<TaskId, Seen>,
    pending: HashMap<u64, Pending>,
    /// The thread whose picture is being asked for now, and when each was last asked (seconds on the window's clock).
    asking: HashSet<TaskId>,
    asked_at: HashMap<TaskId, f64>,
    /// Take over or I'm done is on its way for this thread.
    pub busy: HashSet<TaskId>,
    /// A refusal or failure to say on the card or the tab, in words.
    pub card_error: Option<String>,
    pub tab_error: HashMap<TaskId, String>,
    /// Remove was pressed: the card asks once more, saying what goes.
    pub confirm_remove: bool,
    /// The plugin's own request is on its way (the switch, Remove).
    pub card_busy: bool,
    /// When the plugin's numbers were last asked for, while Settings' Plugins page is open.
    refreshed_at: Option<f64>,
}

impl State {
    pub fn on(&self) -> bool {
        self.info.as_ref().is_some_and(|i| i.on)
    }
}

/// Standard base64 decoded (padding optional; white space skipped). None on a character that is not base64.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The element's crop of the picture, with a little around it, made small enough for the chip's preview. None for a box with nothing in it.
pub(crate) fn crop_thumb(img: &(u32, u32, Vec<u8>), pick: &BrowserPick, e: &neko_protocol::PickElement) -> Option<crate::attach::Thumb> {
    let (iw, ih, raw) = (img.0, img.1, &img.2);
    if pick.width <= 0.0 || pick.height <= 0.0 {
        return None;
    }
    let (kx, ky) = (f64::from(iw) / pick.width, f64::from(ih) / pick.height);
    let pad = 6.0;
    let x0 = (((e.x - pad) * kx).floor().max(0.0) as u32).min(iw.saturating_sub(1));
    let y0 = (((e.y - pad) * ky).floor().max(0.0) as u32).min(ih.saturating_sub(1));
    let x1 = (((e.x + e.w + pad) * kx).ceil() as u32).min(iw).max(x0 + 1);
    let y1 = (((e.y + e.h + pad) * ky).ceil() as u32).min(ih).max(y0 + 1);
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut out = Vec::with_capacity((cw * ch * 4) as usize);
    for y in y0..y1 {
        let start = ((y * iw + x0) * 4) as usize;
        out.extend_from_slice(raw.get(start..start + (cw * 4) as usize)?);
    }
    crate::attach::thumb_from_rgba(cw, ch, out)
}

/// A picture, base64 PNG, as pixels.
fn decode(png: &str) -> Option<Pixels> {
    let bytes = base64_decode(png)?;
    let img = rune::image::png_rgba8(&bytes).ok()?;
    let (w, h) = img.dimensions();
    let p = Pixels::new();
    p.set(w, h, img.into_raw());
    Some(p)
}

impl App {
    /// The state of the thread's browser for the tab, if the daemon has said.
    pub fn browser_seen(&self, root: &TaskId) -> Option<&Seen> {
        self.browser.seen.get(root)
    }

    pub fn browser_on(&self) -> bool {
        self.browser.on()
    }

    /// Asks the daemon about the plugin.
    pub fn browser_ask_info(&mut self) {
        if let Some(id) = self.send(Request::GetBrowser) {
            self.browser.pending.insert(id, Pending::Info);
        }
    }

    /// The switch on the plugin's card.
    pub fn set_browser_on(&mut self, on: bool) {
        if let Some(id) = self.send(Request::SetBrowserOn { on }) {
            self.browser.pending.insert(id, Pending::Info);
            self.browser.card_busy = true;
            self.browser.card_error = None;
        }
    }

    /// Remove on the card: it asks once more, naming what goes.
    pub fn browser_ask_remove(&mut self) {
        self.browser.confirm_remove = true;
        // The words name how many profiles go: ask again so the number is today's.
        if let Some(id) = self.send(Request::GetBrowser) {
            self.browser.pending.insert(id, Pending::Refresh);
        }
    }

    pub fn browser_cancel_remove(&mut self) {
        self.browser.confirm_remove = false;
    }

    /// The confirmed removal: the daemon closes every browser, deletes every profile and turns the plugin off.
    pub fn browser_remove(&mut self) {
        if let Some(id) = self.send(Request::RemoveBrowser) {
            self.browser.pending.insert(id, Pending::Remove);
            self.browser.card_busy = true;
        }
    }

    /// Take over: a window opens on the cat's profile, and the cat waits.
    pub fn browser_take_over(&mut self, root: &TaskId) {
        if self.browser.busy.contains(root) {
            return;
        }
        if let Some(id) = self.send(Request::BrowserTakeOver { task: root.clone() }) {
            self.browser.pending.insert(id, Pending::Take(root.clone()));
            self.browser.busy.insert(root.clone());
            self.browser.tab_error.remove(root);
        }
    }

    /// I'm done: the window closes, the sign-ins stay, the cat has its browser again.
    pub fn browser_hand_back(&mut self, root: &TaskId) {
        if self.browser.busy.contains(root) {
            return;
        }
        if let Some(id) = self.send(Request::BrowserHandBack { task: root.clone() }) {
            self.browser.pending.insert(id, Pending::Back(root.clone()));
            self.browser.busy.insert(root.clone());
            self.browser.tab_error.remove(root);
        }
    }

    /// Each frame: while the Browser tab is shown, ask for the picture now and then, one at a time. Returns whether the window changed.
    pub fn browser_tick(&mut self, t: f64, tx: &mut Tx) -> bool {
        // Settings' Plugins page shows how many cats have a profile: asked again every few seconds while it is open.
        if self.settings_open && self.settings_page == crate::plugins::SETTINGS_PAGE && self.conn.is_some() {
            let due = self.browser.refreshed_at.is_none_or(|at| t - at >= 3.0);
            if due {
                if let Some(id) = self.send(Request::GetBrowser) {
                    self.browser.pending.insert(id, Pending::Refresh);
                }
                self.browser.refreshed_at = Some(t);
            }
            tx.wake_after(std::time::Duration::from_secs(3));
        }
        if !self.browser.on() || !self.pane_visible() || self.browser.pick.is_some() {
            return false;
        }
        let Some(root) = self.pane_root() else { return false };
        if self.tab_of(&root) != Tab::Browser || self.conn.is_none() {
            return false;
        }
        if self.browser.asking.contains(&root) {
            tx.wake_after(std::time::Duration::from_millis(400));
            return false;
        }
        let since = self.browser.asked_at.get(&root).map_or(f64::INFINITY, |at| t - at);
        if since >= POLL_SECS {
            if let Some(id) = self.send(Request::BrowserShot { task: root.clone() }) {
                self.browser.pending.insert(id, Pending::Shot(root.clone()));
                self.browser.asking.insert(root.clone());
                self.browser.asked_at.insert(root, t);
            }
            tx.wake_after(std::time::Duration::from_secs_f64(POLL_SECS));
        } else {
            tx.wake_after(std::time::Duration::from_secs_f64((POLL_SECS - since).max(0.05)));
        }
        false
    }

    /// The first time the tab is shown for a thread, a picture is asked for at once (not after a wait).
    pub fn browser_sync(&mut self) {
        // Pointing ends when the person leaves the tab, the thread or the pane.
        if let Some(pm) = &self.browser.pick
            && !(self.browser.on() && self.pane_visible() && self.pane_root().as_ref() == Some(&pm.task) && self.tab_of(&pm.task) == Tab::Browser)
        {
            self.browser.pick = None;
        }
        if !self.browser.on() || !self.pane_visible() {
            return;
        }
        let Some(root) = self.pane_root() else { return };
        if self.tab_of(&root) == Tab::Browser && !self.browser.seen.contains_key(&root) && !self.browser.asking.contains(&root) && self.conn.is_some() {
            if let Some(id) = self.send(Request::BrowserShot { task: root.clone() }) {
                self.browser.pending.insert(id, Pending::Shot(root.clone()));
                self.browser.asking.insert(root);
            }
        }
    }

    /// A reply to one of our requests (and no other). Returns whether it was one.
    pub fn browser_reply(&mut self, id: u64, reply: &Reply) -> bool {
        let Some(what) = self.browser.pending.remove(&id) else { return false };
        match (what, reply) {
            (what, Reply::Browser { browser }) => {
                let on = browser.on;
                self.browser.info = Some(browser.clone());
                if what != Pending::Refresh {
                    self.browser.card_busy = false;
                    self.browser.confirm_remove = false;
                    self.browser.card_error = None;
                }
                if !on {
                    self.browser.seen.clear();
                }
            }
            (Pending::Pick(root), Reply::BrowserPicked { pick }) => {
                // Cancelled while it was on its way: the look is dropped.
                if let Some(pm) = self.browser.pick.as_mut().filter(|p| p.task == root) {
                    let rgba = pick.png.as_deref().and_then(base64_decode).and_then(|b| rune::image::png_rgba8(&b).ok()).map(|img| {
                        let (w, h) = img.dimensions();
                        Rc::new((w, h, img.into_raw()))
                    });
                    let pixels = rgba.as_ref().map(|r| {
                        let p = Pixels::new();
                        p.set(r.0, r.1, r.2.clone());
                        p
                    });
                    pm.look = Some(Look { pick: pick.clone(), pixels, rgba, hover: None });
                }
            }
            (what, Reply::BrowserShot { shot }) => {
                let root = shot.task.clone();
                self.browser.asking.remove(&root);
                self.browser.busy.remove(&root);
                let pixels = match self.browser.seen.get(&root) {
                    Some(old) if old.shot.at_ms == shot.at_ms && shot.png.is_some() => old.pixels.clone(),
                    _ => shot.png.as_deref().and_then(decode).or_else(|| self.browser.seen.get(&root).and_then(|o| o.pixels.clone())),
                };
                if matches!(what, Pending::Take(_) | Pending::Back(_)) {
                    self.browser.tab_error.remove(&root);
                }
                self.browser.seen.insert(root, Seen { shot: shot.clone(), pixels });
            }
            (what, Reply::Error { message, .. }) => {
                match what {
                    Pending::Shot(root) => {
                        self.browser.asking.remove(&root);
                    }
                    Pending::Take(root) | Pending::Back(root) => {
                        self.browser.busy.remove(&root);
                        self.browser.tab_error.insert(root, message.clone());
                    }
                    Pending::Pick(root) => {
                        if self.browser.pick.as_ref().is_some_and(|p| p.task == root) {
                            self.browser.pick = None;
                        }
                        self.browser.tab_error.insert(root, message.clone());
                    }
                    Pending::Refresh => {}
                    Pending::Info | Pending::Remove => {
                        self.browser.card_busy = false;
                        self.browser.card_error = Some(message.clone());
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// The link is gone: nothing asked will be answered.
    pub fn browser_link_lost(&mut self) {
        self.browser.pick = None;
        self.browser.pending.clear();
        self.browser.asking.clear();
        self.browser.busy.clear();
        self.browser.card_busy = false;
    }

    /// "Point at an element" (the button, ⌘⌥⇧P): shows the Browser tab and asks the daemon for a frozen look at the cat's page. Pointing
    /// then adds a chip to the message being written. False when there is nothing to point at here (plugin off, no thread, no link).
    pub fn browser_pick_start(&mut self) -> bool {
        if !self.browser.on() || self.conn.is_none() || !self.attach_ready() || self.open_task().is_none() {
            return false;
        }
        let Some(root) = self.pane_root() else { return false };
        if self.browser.pick.as_ref().is_some_and(|p| p.task == root) {
            return true;
        }
        self.show_pane();
        if let Some(i) = self.tabs_of(&root).iter().position(|t| *t == Tab::Browser) {
            self.select_tab(i);
        }
        if let Some(id) = self.send(Request::BrowserPick { task: root.clone() }) {
            self.browser.pending.insert(id, Pending::Pick(root.clone()));
            self.browser.tab_error.remove(&root);
            self.browser.pick = Some(PickMode { task: root, look: None });
            self.say("Pointing at an element: arrow keys step through them, Return picks, Escape cancels", false);
            return true;
        }
        false
    }

    /// The keys of pick mode, with no modifier: Escape cancels; the arrows step through the elements; Return or Space picks the one
    /// highlighted. True when the key was taken (nothing else sees it while the person is pointing).
    pub fn browser_pick_key(&mut self, ev: &rune::KeyEvent) -> bool {
        use rune::Key;
        if self.browser.pick.is_none() || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.shift {
            return false;
        }
        match &ev.key {
            Key::Escape => self.browser_pick_cancel(),
            Key::Down | Key::Right => {
                self.browser_pick_step(1);
                true
            }
            Key::Up | Key::Left => {
                self.browser_pick_step(-1);
                true
            }
            Key::Enter => {
                self.browser_pick_choose();
                true
            }
            _ => false,
        }
    }

    /// Escape, Cancel, or leaving the tab: pointing ends and nothing is added.
    pub fn browser_pick_cancel(&mut self) -> bool {
        if self.browser.pick.take().is_none() {
            return false;
        }
        self.say("Stopped pointing", false);
        true
    }

    /// The pointer is at (`x`, `y`) points inside the picture: highlight what is under it.
    pub fn browser_pick_hover(&mut self, x: f32, y: f32) {
        let [_, _, w, h] = self.browser.pick_box;
        let Some(look) = self.browser.pick.as_mut().and_then(|p| p.look.as_mut()) else { return };
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let at = element_at(&look.pick, f64::from(x / w) * look.pick.width, f64::from(y / h) * look.pick.height);
        look.hover = at;
    }

    /// The pointer pressed at (`x`, `y`): that element becomes a chip in the composer.
    pub fn browser_pick_press(&mut self, x: f32, y: f32) {
        self.browser_pick_hover(x, y);
        self.browser_pick_choose();
    }

    /// The arrow keys: the next (`1`) or previous (`-1`) element in the page's order becomes the highlighted one.
    pub fn browser_pick_step(&mut self, by: i32) {
        let Some(look) = self.browser.pick.as_mut().and_then(|p| p.look.as_mut()) else { return };
        let n = look.pick.elements.len() as i32;
        if n == 0 {
            return;
        }
        let next = match look.hover {
            Some(i) => (i as i32 + by).rem_euclid(n),
            None if by > 0 => 0,
            None => n - 1,
        };
        look.hover = Some(next as usize);
        let e = &look.pick.elements[next as usize];
        let said = match (e.role.is_empty(), e.name.is_empty()) {
            (false, false) => format!("{}, {} {}", e.short, e.role, e.name),
            (false, true) => format!("{}, {}", e.short, e.role),
            _ => e.short.clone(),
        };
        self.say(said, false);
    }

    /// Return or a press: the highlighted element is added to the message as a chip, and pointing ends.
    pub fn browser_pick_choose(&mut self) {
        let Some(pm) = self.browser.pick.as_ref() else { return };
        let Some(look) = pm.look.as_ref() else { return };
        let Some(i) = look.hover else { return };
        let el = look.pick.elements[i].clone();
        let thumb = look.rgba.as_ref().and_then(|r| crop_thumb(r, &look.pick, &el));
        let picked = crate::attach::Picked { url: look.pick.url.clone(), el };
        if self.add_element_chip(picked, thumb) {
            self.browser.pick = None;
            // A sheet would cover the composer the chip is in.
            if self.pane_is_sheet() {
                self.close_sheet();
            }
            self.focus_next = Some("reply-input".to_owned());
        }
    }

    /// Where the thread's browser stands, for words.
    pub fn browser_state(&self, root: &TaskId) -> BrowserState {
        self.browser_seen(root).map_or(BrowserState::Idle, |s| s.shot.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neko_protocol::PickElement;

    fn el(short: &str, x: f64, y: f64, w: f64, h: f64) -> PickElement {
        PickElement { selector: short.into(), short: short.into(), tag: "div".into(), text: String::new(), role: String::new(), name: String::new(), x, y, w, h }
    }

    #[test]
    fn the_smallest_element_under_the_point_is_the_one_pointed_at() {
        let pick = BrowserPick { task: TaskId("t".into()), url: "https://example.com/".into(), title: String::new(), width: 400.0, height: 300.0, png: None, elements: vec![el("div.card", 0.0, 0.0, 400.0, 300.0), el("button.save", 20.0, 20.0, 80.0, 30.0), el("span", 30.0, 25.0, 20.0, 10.0)] };
        assert_eq!(element_at(&pick, 200.0, 200.0), Some(0));
        assert_eq!(element_at(&pick, 25.0, 45.0), Some(1));
        assert_eq!(element_at(&pick, 35.0, 30.0), Some(2), "the innermost wins");
        assert_eq!(element_at(&pick, 400.0, 10.0), None, "the right edge is outside");
    }

    #[test]
    fn a_crop_is_the_element_with_a_little_around_it() {
        let (w, h) = (80u32, 60u32);
        let raw: Vec<u8> = (0..w * h).flat_map(|_| [10u8, 20, 30, 255]).collect();
        let pick = BrowserPick { task: TaskId("t".into()), url: String::new(), title: String::new(), width: 160.0, height: 120.0, png: None, elements: vec![] };
        let t = crop_thumb(&(w, h, raw.clone()), &pick, &el("a", 40.0, 40.0, 40.0, 20.0)).expect("a crop");
        // 160 css pixels are 80 picture pixels: 40 + 12 padding wide, 20 + 12 high, at half size.
        assert_eq!((t.w, t.h), (26, 16));
        let corner = crop_thumb(&(w, h, raw), &pick, &el("a", 0.0, 0.0, 10.0, 10.0)).expect("a crop at the corner");
        assert!(corner.w >= 1 && corner.h >= 1);
    }

    #[test]
    fn base64_reads_with_and_without_padding() {
        assert_eq!(base64_decode("TWFu").unwrap(), b"Man");
        assert_eq!(base64_decode("TWE=").unwrap(), b"Ma");
        assert_eq!(base64_decode("TQ").unwrap(), b"M");
        assert_eq!(base64_decode("TW\nFu").unwrap(), b"Man");
        assert_eq!(base64_decode("T*Fu"), None);
    }
}
