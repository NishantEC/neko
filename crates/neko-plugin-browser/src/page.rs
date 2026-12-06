//! What can be done to one page: open an address, read it, click, type, take a picture. Everything goes through a `&mut dyn Cdp`, so it
//! is the same code against Chrome and against the fake server. Every function answers in words an agent can act on.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::cdp::{Cdp, CdpError};
use crate::js;

/// How long one ordinary call to the browser may take.
pub const CALL: Duration = Duration::from_secs(15);
/// How long a page may take to finish loading before the agent is told it is still loading.
pub const LOAD: Duration = Duration::from_secs(20);
/// The most page text the agent is given in one read.
pub const TEXT_MAX: usize = 12_000;
/// A picture is at most this many pixels wide (the pane shows it small, and the agent needs no more).
pub const SHOT_WIDTH: f64 = 640.0;

/// Where a page is.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Where {
    pub url: String,
    pub title: String,
}

/// One field, link or button on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub selector: String,
    pub tag: String,
    pub kind: String,
    pub label: String,
    pub href: Option<String>,
    pub password: bool,
}

/// A page as the agent reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub at: Where,
    pub text: String,
    pub truncated: bool,
    pub elements: Vec<Element>,
}

impl Read {
    /// The words the agent is given: the address and title, then the text, then what can be clicked or typed into, one per line with
    /// the selector to pass back. A password field says so, and that the person types there.
    pub fn render(&self) -> String {
        let mut out = format!("Page: {}\nTitle: {}\n\n{}", self.at.url, self.at.title, if self.text.is_empty() { "(no text on the page)" } else { &self.text });
        if self.truncated {
            out.push_str("\n\n(The text was cut here: the page has more.)");
        }
        if !self.elements.is_empty() {
            out.push_str("\n\nOn the page (pass the selector to browser_click or browser_type):");
            for e in &self.elements {
                let what = match (e.tag.as_str(), e.kind.as_str()) {
                    ("a", _) => "link".to_owned(),
                    ("button", _) | (_, "submit" | "button") => "button".to_owned(),
                    ("input", k) if !k.is_empty() => format!("{k} field"),
                    (t, _) => format!("{t}"),
                };
                let mut line = format!("\n- {what}");
                if !e.label.is_empty() {
                    line.push_str(&format!(" \"{}\"", e.label));
                }
                line.push_str(&format!(" {}", e.selector));
                if let Some(h) = &e.href {
                    line.push_str(&format!(" -> {h}"));
                }
                if e.password {
                    line.push_str(" (a password or secret field: you never type here; ask the person to take over)");
                }
                out.push_str(&line);
            }
        }
        out
    }
}

/// One element the person can point at: see [`js::pick`].
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Pickable {
    pub selector: String,
    pub short: String,
    pub tag: String,
    pub text: String,
    pub role: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The page as pointing at an element sees it: its visible size and every element in view.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Pick {
    pub at: Where,
    pub width: f64,
    pub height: f64,
    pub elements: Vec<Pickable>,
}

/// Why a page call did not do what was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageError {
    /// A password or secret field: the model does not type here.
    Password,
    /// The page or the browser, in words.
    Said(String),
    /// The link to the browser is gone.
    Gone,
}

impl PageError {
    fn of(e: CdpError) -> Self {
        match e {
            CdpError::Closed => PageError::Gone,
            CdpError::Timeout => PageError::Said("The browser took too long to answer.".into()),
            CdpError::Browser(m) | CdpError::Other(m) => PageError::Said(m),
        }
    }
}

/// One page, over one session.
pub struct Page<'a> {
    pub cdp: &'a mut dyn Cdp,
}

fn string(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_owned()
}

impl<'a> Page<'a> {
    pub fn new(cdp: &'a mut dyn Cdp) -> Self {
        Page { cdp }
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, PageError> {
        self.cdp.call(method, params, CALL).map_err(PageError::of)
    }

    /// Runs a script in the page and gives its value.
    pub fn evaluate(&mut self, expression: String) -> Result<Value, PageError> {
        let r = self.call("Runtime.evaluate", json!({"expression": expression, "returnByValue": true, "awaitPromise": false}))?;
        if let Some(x) = r.get("exceptionDetails") {
            let why = x["exception"]["description"].as_str().or_else(|| x["text"].as_str()).unwrap_or("the page's script failed");
            return Err(PageError::Said(format!("The page could not be read: {why}")));
        }
        Ok(r["result"]["value"].clone())
    }

    /// Where the page is now.
    pub fn whereabouts(&mut self) -> Result<Where, PageError> {
        let v = self.evaluate(js::whereabouts())?;
        Ok(Where { url: string(&v, "url"), title: string(&v, "title") })
    }

    /// Waits for the page to finish loading, up to `load`. Whether it did. A browser just started on an address is on a page that is
    /// still empty when its debugging link is up (a real Chrome showed a read straight after Take over finding no text and no title).
    pub fn wait_ready(&mut self, load: Duration) -> bool {
        let end = Instant::now() + load;
        while Instant::now() < end {
            if self.evaluate(js::ready_state()).is_ok_and(|v| v.as_str() == Some("complete")) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    /// Opens an address and waits for it to load, up to `load`. Returns where the page is after: a redirect shows in the address.
    pub fn open(&mut self, url: &str, load: Duration) -> Result<(Where, bool), PageError> {
        let r = self.call("Page.navigate", json!({"url": url}))?;
        if let Some(e) = r["errorText"].as_str().filter(|e| !e.is_empty()) {
            return Err(PageError::Said(format!("The page did not load: {e}.")));
        }
        let end = Instant::now() + load;
        let mut loaded = false;
        while Instant::now() < end {
            if self.evaluate(js::ready_state())?.as_str() == Some("complete") {
                loaded = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        Ok((self.whereabouts()?, loaded))
    }

    /// Reads the page.
    pub fn read(&mut self, max_chars: usize) -> Result<Read, PageError> {
        let v = self.evaluate(js::read(max_chars))?;
        let elements = v["elements"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|e| Element { selector: string(e, "selector"), tag: string(e, "tag"), kind: string(e, "kind"), label: string(e, "label"), href: e["href"].as_str().map(str::to_owned), password: e["password"].as_bool().unwrap_or(false) })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Read { at: Where { url: string(&v, "url"), title: string(&v, "title") }, text: string(&v, "text"), truncated: v["truncated"].as_bool().unwrap_or(false), elements })
    }

    /// Every element in view, with what pointing at one needs: a selector that matches it alone, its text, role, name and visible box.
    pub fn pick(&mut self, max: usize) -> Result<Pick, PageError> {
        let v = self.evaluate(js::pick(max))?;
        let num = |e: &Value, k: &str| e[k].as_f64().unwrap_or(0.0);
        let elements = v["elements"]
            .as_array()
            .map(|a| a.iter().map(|e| Pickable { selector: string(e, "selector"), short: string(e, "short"), tag: string(e, "tag"), text: string(e, "text"), role: string(e, "role"), name: string(e, "name"), x: num(e, "x"), y: num(e, "y"), w: num(e, "w"), h: num(e, "h") }).collect())
            .unwrap_or_default();
        Ok(Pick { at: Where { url: string(&v, "url"), title: string(&v, "title") }, width: num(&v, "width"), height: num(&v, "height"), elements })
    }

    /// Clicks the element named by `selector` or by the words on it. Returns what was clicked.
    pub fn click(&mut self, selector: Option<&str>, text: Option<&str>) -> Result<String, PageError> {
        if selector.is_none() && text.is_none() {
            return Err(PageError::Said("browser_click needs a selector or the text on the thing to click.".into()));
        }
        let v = self.evaluate(js::click(selector, text))?;
        if v["ok"].as_bool() == Some(true) {
            let label = string(&v, "label");
            Ok(if label.is_empty() { string(&v, "tag") } else { format!("{} \"{label}\"", string(&v, "tag")) })
        } else {
            Err(PageError::Said(format!("Nothing was clicked: {}. Read the page again to see what is there.", v["error"].as_str().unwrap_or("it was not found"))))
        }
    }

    /// Types `text` into a field, replacing what is there, and presses Return when `submit`. Never into a password or secret field:
    /// that answers [`PageError::Password`] before any key is sent, and the field is checked again just before the text goes in.
    pub fn type_text(&mut self, selector: Option<&str>, field: Option<&str>, text: &str, submit: bool) -> Result<(), PageError> {
        if selector.is_none() && field.is_none() {
            return Err(PageError::Said("browser_type needs a selector or the label of the field.".into()));
        }
        let v = self.evaluate(js::focus_field(selector, field))?;
        if v["password"].as_bool() == Some(true) {
            return Err(PageError::Password);
        }
        if v["ok"].as_bool() != Some(true) {
            return Err(PageError::Said(format!("Nothing was typed: {}. Read the page again to see its fields.", v["error"].as_str().unwrap_or("the field was not found"))));
        }
        if self.evaluate(js::focused_is_password())?["password"].as_bool() == Some(true) {
            return Err(PageError::Password);
        }
        self.call("Input.insertText", json!({"text": text}))?;
        if submit {
            for kind in ["keyDown", "keyUp"] {
                let mut p = json!({"type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13});
                if kind == "keyDown" {
                    p["text"] = json!("\r");
                }
                self.call("Input.dispatchKeyEvent", p)?;
            }
        }
        Ok(())
    }

    /// A picture of what the page shows, as base64 PNG, at most [`SHOT_WIDTH`] wide.
    pub fn screenshot(&mut self) -> Result<String, PageError> {
        let size = self.evaluate(js::size())?;
        let (w, h) = (size["w"].as_f64().unwrap_or(1280.0).max(1.0), size["h"].as_f64().unwrap_or(800.0).max(1.0));
        let scale = (SHOT_WIDTH / w).min(1.0);
        let r = self.call("Page.captureScreenshot", json!({"format": "png", "clip": {"x": 0, "y": 0, "width": w, "height": h, "scale": scale}}))?;
        r["data"].as_str().filter(|d| !d.is_empty()).map(str::to_owned).ok_or_else(|| PageError::Said("The browser gave no picture.".into()))
    }

    /// Brings the page's window forward (for a person who takes over).
    pub fn bring_to_front(&mut self) {
        let _ = self.call("Page.bringToFront", json!({}));
    }
}
