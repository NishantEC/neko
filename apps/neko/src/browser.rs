//! The browser plugin in the window (docs/knowledge/browser.md): what the daemon last said about the plugin and about each thread's cat's
//! browser, the picture decoded for the Browser tab, Take over and I'm done, and the plugin's switch and removal. The drawing is
//! `browser_view.rs`.
//!
//! The Browser tab asks for the latest picture about every second and a half while it is shown (`browser_tick`), one request at a time;
//! the daemon answers from its last picture and never waits for the cat's step. Nothing is asked while the tab is not on screen.

use std::collections::{HashMap, HashSet};

use neko_protocol::{BrowserInfo, BrowserShot, BrowserState, Reply, Request, TaskId};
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
    Take(TaskId),
    Back(TaskId),
    Remove,
}

/// A thread's browser as the tab draws it: the daemon's words, and the picture decoded.
pub struct Seen {
    pub shot: BrowserShot,
    pub pixels: Option<Pixels>,
}

#[derive(Default)]
pub struct State {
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
        if !self.browser.on() || !self.pane_visible() {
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
        self.browser.pending.clear();
        self.browser.asking.clear();
        self.browser.busy.clear();
        self.browser.card_busy = false;
    }

    /// Where the thread's browser stands, for words.
    pub fn browser_state(&self, root: &TaskId) -> BrowserState {
        self.browser_seen(root).map_or(BrowserState::Idle, |s| s.shot.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_reads_with_and_without_padding() {
        assert_eq!(base64_decode("TWFu").unwrap(), b"Man");
        assert_eq!(base64_decode("TWE=").unwrap(), b"Ma");
        assert_eq!(base64_decode("TQ").unwrap(), b"M");
        assert_eq!(base64_decode("TW\nFu").unwrap(), b"Man");
        assert_eq!(base64_decode("T*Fu"), None);
    }
}
