//! Attachments, `@` and `/` in the composer (docs/knowledge/composer.md, "Attachments, @ and /"; protocol 49).
//!
//! A picture pasted or dropped, or a file picked, becomes a chip above the box (`Image #1`, the file's name) until the message is sent;
//! the daemon keeps each in the thread's folder and ends the words with a line for each (`neko_protocol::attach`). `@` opens a menu of
//! the project's files, other threads and skills, `/` the project's and the person's commands and skills. Both menus are this file's
//! own, drawn over the composer by `attach_view.rs`: rune-ui's prompt input offers one flat list that inserts nothing for a command, and
//! is not edited here. Its text field still does the typing, the pills and Backspace taking a whole pill.
//!
//! Nothing here changes what Return does: a closed menu never takes a key, and an open one with something to pick takes Up, Down,
//! Return, Tab and Escape, and gives them back the moment nothing is left to pick.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use neko_protocol::attach::{self, AttachmentIn, Mentions};
use neko_protocol::{Request, SendMode, TaskId};
use rune::{Pixels, TextEdit};

use crate::state::{App, Asked, Effect};
use crate::ui::prompt_input::{Kind, trigger};

/// How many rows of each kind the `@` menu shows at most.
const FILES_SHOWN: usize = 6;
const THREADS_SHOWN: usize = 4;
const SKILLS_SHOWN: usize = 3;
/// Rows the `/` menu shows at most.
const COMMANDS_SHOWN: usize = 10;
/// A thumbnail is at most this many pixels on a side.
const THUMB_PX: u32 = 192;

/// Where an attachment's bytes are.
#[derive(Clone)]
pub enum Src {
    /// A file the daemon reads itself (a picker, a drop).
    Path(PathBuf),
    /// A picture the window holds (pasted).
    Bytes(Arc<Vec<u8>>),
    /// Not a file: an element pointed at in the Browser tab (docs/knowledge/composer.md, "Pointing at an element"). It goes to the agent as
    /// a quoted block at the end of the words ([`with_elements`]), never as an attachment.
    Element(Box<Picked>),
}

/// An element pointed at in the Browser tab, with the page it was on.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    pub url: String,
    pub el: neko_protocol::PickElement,
}

impl Picked {
    /// The chip's name: "Element: button.save".
    pub fn chip_name(&self) -> String {
        format!("Element: {}", self.el.short)
    }

    /// The quoted block the agent reads: the page, a selector that matches the element alone, its words, role and name, and its box.
    pub fn block(&self) -> String {
        let e = &self.el;
        let mut lines = vec![format!("Element: {}", e.short), format!("Page: {}", self.url), format!("Selector: `{}` (browser_click and browser_type take it)", e.selector.replace('`', "'"))];
        if !e.text.is_empty() {
            lines.push(format!("Text: {}", e.text));
        }
        match (e.role.is_empty(), e.name.is_empty()) {
            (false, false) => lines.push(format!("Role: {}, name \"{}\"", e.role, e.name)),
            (false, true) => lines.push(format!("Role: {}", e.role)),
            (true, false) => lines.push(format!("Name: \"{}\"", e.name)),
            (true, true) => {}
        }
        let n = |v: f64| if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v:.1}") };
        lines.push(format!("Box: x {}, y {}, {} × {} (CSS pixels, in the visible part of the page)", n(e.x), n(e.y), n(e.w), n(e.h)));
        lines.iter().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n")
    }
}

/// The words with a quoted block after them for each element pointed at (none when there are none).
pub fn with_elements(words: String, drafts: &[Draft]) -> String {
    let blocks: Vec<String> = drafts
        .iter()
        .filter_map(|d| match &d.src {
            Src::Element(p) => Some(p.block()),
            _ => None,
        })
        .collect();
    if blocks.is_empty() {
        return words;
    }
    let mut out = words.trim_end().to_owned();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(&blocks.join("\n\n"));
    out
}

/// A picture made small enough to draw, with its size in points.
#[derive(Clone)]
pub struct Thumb {
    pub px: Pixels,
    pub w: u32,
    pub h: u32,
}

/// One attachment of a message being written.
#[derive(Clone)]
pub struct Draft {
    pub id: u64,
    pub name: String,
    pub image: bool,
    pub size: u64,
    pub src: Src,
    pub thumb: Option<Thumb>,
}

impl PartialEq for Draft {
    fn eq(&self, other: &Draft) -> bool {
        self.id == other.id
    }
}

impl std::fmt::Debug for Draft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Draft({} {})", self.id, self.name)
    }
}

/// What was sent and is waiting for the daemon to take it: the box as it was, so a refusal puts everything back.
#[derive(Clone, Debug)]
pub struct Flight {
    pub task: TaskId,
    pub edit: TextEdit,
    pub drafts: Vec<Draft>,
}

/// What the daemon last said the menus may offer, for which thread and which query.
#[derive(Clone, Debug)]
pub struct Fetched {
    pub task: TaskId,
    pub query: String,
    pub mentions: Mentions,
}

/// What the composer remembers about attachments and menus.
#[derive(Default)]
pub struct Attach {
    /// The attachments of each thread's unsent message.
    pub drafts: HashMap<TaskId, Vec<Draft>>,
    next: u64,
    /// Messages sent with attachments, by request.
    pub flights: HashMap<u64, Flight>,
    pub fetched: Option<Fetched>,
    /// The request for the menus' lists that is out, with its thread and query.
    pub asked: Option<(u64, TaskId, String)>,
    /// The row the menu has under it.
    pub highlight: usize,
    /// The menu Escape closed: it stays closed until a new `@` or `/`.
    pub dismissed: Option<(Kind, usize)>,
    /// Where the menu was last drawn, to put the highlight back on the first row when the words change.
    seen: Option<(Kind, usize, String)>,
    /// The chip the pointer is on (its picture is shown larger).
    pub hover: Option<u64>,
    /// The Mac's file panel is open.
    pub picking: bool,
}

/// What picking a row puts in the box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Insert {
    /// A token (a Rune pill) with an id (`file:path`, `thread:task_x`, `skill:name`) and its label.
    Pill(String, String),
    /// Plain words (a command).
    Words(String),
}

/// One row of a menu.
#[derive(Clone, Debug)]
pub struct Item {
    pub section: &'static str,
    pub label: String,
    pub detail: Option<String>,
    pub insert: Insert,
    /// What the row is: a file, a thread, a skill, a command.
    pub kind: &'static str,
}

/// The menu the words ask for now.
#[derive(Clone, Debug)]
pub struct Open {
    pub kind: Kind,
    /// Where its `@` or `/` is (a byte offset).
    pub at: usize,
    pub query: String,
    pub items: Vec<Item>,
    /// A line that stands in a section that cannot be offered ("Add a project to mention its files and skills").
    pub note: Option<String>,
}

pub const NO_PROJECT: &str = "Add a project to mention its files and skills";

/// Why this file cannot go with a message, in words, or None.
pub fn refusal(name: &str, size: u64, image: bool) -> Option<String> {
    let limit = if image { attach::MAX_IMAGE_BYTES } else { attach::MAX_FILE_BYTES };
    (size > limit).then(|| {
        let mb = limit / (1024 * 1024);
        if image { format!("{name} is over {mb} MB. Claude takes pictures up to {mb} MB: make it smaller and add it again.") } else { format!("{name} is over {mb} MB. Neko keeps files up to {mb} MB: share a smaller one, or put it in the project folder.") }
    })
}

/// "Image #1" and so on: the numbers images have in a message, in order.
pub fn image_number(drafts: &[Draft], id: u64) -> Option<usize> {
    drafts.iter().filter(|d| d.image).position(|d| d.id == id).map(|i| i + 1)
}

/// What a draft is called on its chip and to assistive technology: "Image 1, screenshot.png" or the file's name.
pub fn chip_name(drafts: &[Draft], d: &Draft) -> String {
    match image_number(drafts, d.id) {
        Some(n) => format!("Image {n}, {}", d.name),
        None => d.name.clone(),
    }
}

/// A size in words: "340 KB", "2.1 MB".
pub fn size_words(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// A picture made small: a PNG or a JPEG, shrunk by averaging until it fits `THUMB_PX`. None for anything else (a chip with an icon
/// stands in for it).
pub fn thumb_of(bytes: &[u8]) -> Option<Thumb> {
    let img = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { rune::image::png_rgba8(bytes).ok()? } else { image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg).ok()?.into_rgba8() };
    let (w, h) = img.dimensions();
    thumb_from_rgba(w, h, img.into_raw())
}

/// [`thumb_of`] for pixels already decoded: `w` by `h`, RGBA.
pub fn thumb_from_rgba(w: u32, h: u32, raw: Vec<u8>) -> Option<Thumb> {
    if w == 0 || h == 0 || raw.len() < (w * h * 4) as usize {
        return None;
    }
    let k = w.max(h).div_ceil(THUMB_PX).max(1);
    let (tw, th) = (w.div_ceil(k), h.div_ceil(k));
    let mut out = Vec::with_capacity((tw * th * 4) as usize);
    for ty in 0..th {
        for tx in 0..tw {
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for y in (ty * k)..((ty + 1) * k).min(h) {
                for x in (tx * k)..((tx + 1) * k).min(w) {
                    let i = ((y * w + x) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += u32::from(raw[i + c]);
                    }
                    n += 1;
                }
            }
            out.extend(sum.iter().map(|s| (s / n.max(1)) as u8));
        }
    }
    let px = Pixels::new();
    px.set(tw, th, out);
    Some(Thumb { px, w: tw, h: th })
}

/// The pictures drawn in the transcript, by file: made once, kept for the window's life (a small least-recently-made set).
pub fn transcript_thumb(path: &str) -> Option<Thumb> {
    thread_local! {
        static SEEN: std::cell::RefCell<Vec<(String, Option<Thumb>)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    SEEN.with(|s| {
        let mut s = s.borrow_mut();
        if let Some((_, t)) = s.iter().find(|(p, _)| p == path) {
            return t.clone();
        }
        let made = std::fs::metadata(path).ok().filter(|m| m.len() <= attach::MAX_IMAGE_BYTES).and_then(|_| std::fs::read(path).ok()).and_then(|b| thumb_of(&b));
        if s.len() >= 64 {
            s.remove(0);
        }
        s.push((path.to_owned(), made.clone()));
        made
    })
}

/// The words as they go to the agent: each token (a Rune pill) said in words the agent reads. A file stays `@path`; a thread says what it
/// is and how to read it; a skill is named.
pub fn expand(edit: &TextEdit) -> String {
    let mut text = edit.text.clone();
    let mut pills: Vec<(std::ops::Range<usize>, String)> = edit.pills().map(|(r, id)| (r, id.to_owned())).collect();
    pills.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    for (range, id) in pills {
        let Some(label) = text.get(range.clone()).map(str::to_owned) else { continue };
        let said = if let Some(thread) = id.strip_prefix("thread:") {
            format!("{label} (thread {thread}: read it with the read_thread tool)")
        } else if let Some(skill) = id.strip_prefix("skill:") {
            format!("the `{skill}` skill")
        } else {
            label
        };
        text.replace_range(range, &said);
    }
    text
}

/// A request that sends words and what goes with them.
pub fn request(task: TaskId, words: String, mode: Option<SendMode>, drafts: &[Draft]) -> Request {
    // An element pointed at is words (a quoted block `with_elements` put at the end of them), not an attachment.
    let attachments: Vec<AttachmentIn> = drafts
        .iter()
        .filter_map(|d| match &d.src {
            Src::Path(p) => Some(AttachmentIn { name: d.name.clone(), path: Some(p.to_string_lossy().into_owned()), data: None }),
            Src::Bytes(b) => Some(AttachmentIn { name: d.name.clone(), path: None, data: Some(attach::encode(b)) }),
            Src::Element(_) => None,
        })
        .collect();
    if attachments.is_empty() {
        return Request::FollowUp { task, words, answering: None, mode };
    }
    Request::FollowUpAttached { task, words, mode, attachments }
}

/// `create_task` with the first message's attachments.
pub fn create_request(crew: Option<String>, words: String, workspace: Option<String>, in_folder: bool, from_branch: Option<String>, choices: neko_protocol::Choices, drafts: &[Draft]) -> Request {
    let attachments = match request(TaskId(String::new()), String::new(), None, drafts) {
        Request::FollowUpAttached { attachments, .. } => attachments,
        _ => Vec::new(),
    };
    Request::CreateTaskAttached { words, workspace, in_folder, from_branch, crew, choices, attachments }
}

fn matches_query(label: &str, q: &str) -> Option<u8> {
    if q.is_empty() {
        return Some(1);
    }
    let l = label.to_lowercase();
    if l.starts_with(q) {
        Some(0)
    } else if l.contains(q) {
        Some(1)
    } else {
        None
    }
}

impl App {
    /// The attachments of the open thread's unsent message.
    pub fn drafts(&self) -> &[Draft] {
        self.draft_key().and_then(|t| self.attach.drafts.get(&t)).map_or(&[], Vec::as_slice)
    }

    /// Whose unsent message attachments belong to: the open thread's, or New thread's (an empty id).
    pub fn draft_key(&self) -> Option<TaskId> {
        if self.open_task().is_some() { self.open.clone() } else { self.new_thread_composer().then(|| TaskId(String::new())) }
    }

    /// New thread's composer is on screen and takes words.
    fn new_thread_composer(&self) -> bool {
        self.on_new_thread() && self.project_open.is_none() && self.creating.is_none() && self.new_thread.held.is_none()
    }

    /// The box attachments and menus work with: the open thread's reply, or New thread's words.
    pub fn compose_edit(&self) -> Option<&TextEdit> {
        if self.open_task().is_some() { self.reply_box() } else { Some(&self.draft) }
    }

    fn compose_mut(&mut self) -> &mut TextEdit {
        if self.open_task().is_some() { self.reply_mut() } else { &mut self.draft }
    }

    /// What the menus read files from: the open thread, or the project chosen on New thread.
    fn attach_scope(&self) -> Option<(TaskId, Option<TaskId>, Option<String>)> {
        match self.open_task() {
            Some(t) => Some((t.id.clone(), Some(t.id.clone()), None)),
            None if self.new_thread_composer() => {
                let ws = Some(self.workspace.clone()).filter(|w| w != neko_core_general());
                Some((TaskId(format!("ws:{}", ws.clone().unwrap_or_default())), None, ws))
            }
            None => None,
        }
    }

    pub fn has_drafts(&self) -> bool {
        !self.drafts().is_empty()
    }

    /// Whether the open thread has a composer that takes attachments (not a kitten's, not a page other than the thread).
    pub fn attach_ready(&self) -> bool {
        self.open_task().is_some_and(|t| t.subagent.is_none()) && !self.settings_open && !self.needs_open && !self.rounds_open && !self.briefing_open && !self.usage_open && self.project_open.is_none() || self.new_thread_composer() && !self.settings_open
    }

    fn add_draft(&mut self, name: String, image: bool, size: u64, src: Src, thumb: Option<Thumb>) -> bool {
        let Some(task) = self.draft_key() else { return false };
        if let Some(words) = refusal(&name, size, image) {
            self.notice = Some(words);
            return false;
        }
        let list = self.attach.drafts.entry(task).or_default();
        if list.len() >= attach::MAX_PER_MESSAGE {
            self.notice = Some(format!("A message can carry {} attachments. Send these first.", attach::MAX_PER_MESSAGE));
            return false;
        }
        self.attach.next += 1;
        let id = self.attach.next;
        list.push(Draft { id, name, image, size, src, thumb });
        self.notice = None;
        let n = list.iter().filter(|d| d.image).count();
        let said = if image { format!("Image {n} added") } else { "File added".to_owned() };
        self.say(said, false);
        true
    }

    /// An element pointed at in the Browser tab becomes a chip of the open thread's message (docs/knowledge/composer.md, "Pointing at an
    /// element"). Pointing at the same element of the same page twice adds it once. False when it was not added.
    pub fn add_element_chip(&mut self, picked: Picked, thumb: Option<Thumb>) -> bool {
        if !self.attach_ready() {
            return false;
        }
        let Some(task) = self.draft_key() else { return false };
        let list = self.attach.drafts.entry(task).or_default();
        if list.iter().any(|d| matches!(&d.src, Src::Element(p) if p.url == picked.url && p.el.selector == picked.el.selector)) {
            self.say("Already in the message", false);
            return true;
        }
        if list.len() >= attach::MAX_PER_MESSAGE {
            self.notice = Some(format!("A message can carry {} attachments. Send these first.", attach::MAX_PER_MESSAGE));
            return false;
        }
        self.attach.next += 1;
        let id = self.attach.next;
        let name = picked.chip_name();
        list.push(Draft { id, name: name.clone(), image: false, size: 0, src: Src::Element(Box::new(picked)), thumb });
        self.notice = None;
        self.say(format!("{name} added"), false);
        true
    }

    /// Files from the picker, a drop or the clipboard.
    pub fn attach_paths(&mut self, paths: &[PathBuf]) {
        if !self.attach_ready() {
            return;
        }
        for p in paths {
            let name = p.file_name().map_or_else(|| "attachment".to_owned(), |n| n.to_string_lossy().into_owned());
            let Ok(meta) = std::fs::metadata(p) else {
                self.notice = Some(format!("{name} is not there any more."));
                continue;
            };
            if meta.is_dir() {
                self.notice = Some(format!("{name} is a folder: only files can be attached."));
                continue;
            }
            let image = attach::image_type(&name).is_some();
            if let Some(words) = refusal(&name, meta.len(), image) {
                self.notice = Some(words);
                continue;
            }
            let thumb = if image && [".png", ".jpg", ".jpeg"].iter().any(|e| name.to_lowercase().ends_with(e)) { std::fs::read(p).ok().and_then(|b| thumb_of(&b)) } else { None };
            self.add_draft(name, image, meta.len(), Src::Path(p.clone()), thumb);
        }
    }

    /// A picture the clipboard held (⌘V).
    pub fn attach_png(&mut self, png: &[u8]) {
        if !self.attach_ready() {
            return;
        }
        let thumb = thumb_of(png);
        self.add_draft("Pasted image.png".to_owned(), true, png.len() as u64, Src::Bytes(Arc::new(png.to_vec())), thumb);
    }

    pub fn remove_draft(&mut self, id: u64) {
        if let Some(list) = self.draft_key().and_then(|t| self.attach.drafts.get_mut(&t)) {
            list.retain(|d| d.id != id);
        }
        if self.attach.hover == Some(id) {
            self.attach.hover = None;
        }
    }

    /// The `+` button and ⌘U: the Mac's file panel.
    pub fn attach_pick(&mut self) {
        if self.attach_ready() && !self.attach.picking {
            self.attach.picking = true;
            self.effects.push(Effect::PickFiles);
        }
    }

    /// The menu the words ask for now, with what it offers.
    pub fn attach_open(&self) -> Option<Open> {
        if !self.attach_ready() {
            return None;
        }
        let edit = self.compose_edit()?;
        if !edit.focused {
            return None;
        }
        let (kind, at, query) = trigger(edit)?;
        if self.attach.dismissed == Some((kind, at)) {
            return None;
        }
        let q = query.to_lowercase();
        let (key, ..) = self.attach_scope()?;
        let task = &key;
        let fetched = self.attach.fetched.as_ref().filter(|f| &f.task == task);
        let mut items = Vec::new();
        let mut note = None;
        match kind {
            Kind::Mention => {
                match fetched {
                    Some(f) if f.mentions.project => {
                        for file in f.mentions.files.iter().take(FILES_SHOWN) {
                            let (dir, name) = file.rsplit_once('/').map_or(("", file.as_str()), |(d, n)| (d, n));
                            items.push(Item { section: "Files", label: name.to_owned(), detail: (!dir.is_empty()).then(|| dir.to_owned()), insert: Insert::Pill(format!("file:{file}"), format!("@{file}")), kind: "file" });
                        }
                    }
                    Some(_) => note = Some(NO_PROJECT.to_owned()),
                    None => {}
                }
                let mut threads: Vec<(u8, &neko_protocol::Task)> = self
                    .tasks
                    .iter()
                    .filter(|t| t.subagent.is_none() && !t.archived && Some(&t.id) != Some(task) && !t.title.is_empty())
                    .filter_map(|t| matches_query(&t.title, &q).map(|r| (r, t)))
                    .collect();
                threads.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.activity_ms.cmp(&a.1.activity_ms)));
                for (_, t) in threads.into_iter().take(THREADS_SHOWN) {
                    let status = neko_protocol::status::describe(t, None, None).word.to_owned();
                    items.push(Item { section: "Threads", label: t.title.clone(), detail: Some(status).filter(|w| w == "Waiting for you" || w == "Working"), insert: Insert::Pill(format!("thread:{}", t.id.0), format!("@{}", t.title)), kind: "thread" });
                }
                if let Some(f) = fetched.filter(|f| f.mentions.project) {
                    let mut skills: Vec<_> = f.mentions.skills.iter().filter_map(|s| matches_query(&s.name, &q).map(|r| (r, s))).collect();
                    skills.sort_by_key(|(r, _)| *r);
                    for (_, s) in skills.into_iter().take(SKILLS_SHOWN) {
                        items.push(Item { section: "Skills", label: s.name.clone(), detail: (!s.description.is_empty()).then(|| s.description.clone()), insert: Insert::Pill(format!("skill:{}", s.name), format!("@{}", s.name)), kind: "skill" });
                    }
                }
            }
            Kind::Command => {
                if let Some(rank) = matches_query("plan", &q) {
                    let _ = rank;
                    items.push(Item { section: "Neko", label: "plan".to_owned(), detail: Some("Plan first: the agent proposes, you approve".to_owned()), insert: Insert::Words("/plan ".to_owned()), kind: "command" });
                }
                if let Some(_rank) = matches_query("side", &q) {
                    items.push(Item { section: "Neko", label: "side".to_owned(), detail: Some("A quick question in a copy of this conversation, kept out of the thread".to_owned()), insert: Insert::Words("/side ".to_owned()), kind: "command" });
                }
                if let Some(f) = fetched {
                    let mut commands: Vec<_> = f.mentions.commands.iter().filter_map(|c| matches_query(&c.name, &q).map(|r| (r, c))).collect();
                    commands.sort_by_key(|(r, _)| *r);
                    for (_, c) in commands {
                        items.push(Item { section: "Commands", label: c.name.clone(), detail: (!c.description.is_empty()).then(|| c.description.clone()), insert: Insert::Words(format!("/{} ", c.name)), kind: "command" });
                    }
                    let mut skills: Vec<_> = f.mentions.skills.iter().filter_map(|s| matches_query(&s.name, &q).map(|r| (r, s))).collect();
                    skills.sort_by_key(|(r, _)| *r);
                    for (_, s) in skills {
                        items.push(Item { section: "Skills", label: s.name.clone(), detail: (!s.description.is_empty()).then(|| s.description.clone()), insert: Insert::Words(format!("/{} ", s.name)), kind: "skill" });
                    }
                }
                items.truncate(COMMANDS_SHOWN);
            }
        }
        // Nothing to pick and nothing to say: no menu, so Return sends what was typed.
        if items.is_empty() && note.is_none() {
            return None;
        }
        Some(Open { kind, at, query, items, note })
    }

    /// The row the open menu has under it.
    pub fn attach_highlight(&self, n: usize) -> usize {
        self.attach.highlight.min(n.saturating_sub(1))
    }

    /// Keys for an open menu with rows to pick. Returns whether the key was taken.
    pub fn attach_key(&mut self, k: &rune::KeyEvent) -> bool {
        use rune::Key;
        let mods = k.mods;
        if mods.cmd || mods.ctrl || mods.alt {
            return false;
        }
        let Some(open) = self.attach_open() else { return false };
        let n = open.items.len();
        if n == 0 {
            // Only a note: nothing to pick, so every key is the box's own (Return sends what was typed).
            return false;
        }
        let h = self.attach_highlight(n);
        match k.key {
            Key::Down if !mods.shift => self.attach.highlight = (h + 1) % n,
            Key::Up if !mods.shift => self.attach.highlight = (h + n - 1) % n,
            Key::Enter | Key::Tab if !mods.shift => self.attach_pick_row(h),
            Key::Escape if !mods.shift => self.attach.dismissed = Some((open.kind, open.at)),
            _ => return false,
        }
        true
    }

    /// Picks row `i` of the open menu: a token or the command's words go where the `@` or `/` and what followed it were.
    pub fn attach_pick_row(&mut self, i: usize) {
        let Some(open) = self.attach_open() else { return };
        let Some(item) = open.items.get(i).cloned() else { return };
        let e = self.compose_mut();
        let caret = e.range().1;
        match item.insert {
            Insert::Pill(id, label) => {
                e.replace_with_pill(open.at..caret, id, &label);
                e.insert(" ");
            }
            Insert::Words(words) => {
                e.set_selection(open.at, caret);
                e.insert(&words);
            }
        }
        e.focused = true;
        self.attach.highlight = 0;
        self.attach.dismissed = None;
    }

    /// Each frame: the menus' lists are asked for when the words call for them, and the highlight goes back to the top when they change.
    pub fn attach_poll(&mut self) -> bool {
        let wanted = match (self.attach_ready(), self.compose_edit()) {
            (true, Some(e)) if e.focused => trigger(e),
            _ => None,
        };
        let Some((kind, at, query)) = wanted else {
            self.attach.seen = None;
            return false;
        };
        let mut changed = false;
        if self.attach.seen.as_ref() != Some(&(kind, at, query.clone())) {
            let fresh_menu = self.attach.seen.is_none();
            self.attach.seen = Some((kind, at, query.clone()));
            self.attach.highlight = 0;
            if self.attach.dismissed.is_some_and(|d| d != (kind, at)) {
                self.attach.dismissed = None;
            }
            changed = true;
            // Files follow what is typed; commands and skills are read when the menu opens.
            let Some((task, thread, workspace)) = self.attach_scope() else { return changed };
            let ask = match kind {
                Kind::Mention => query.clone(),
                Kind::Command => String::new(),
            };
            let stale = self.attach.fetched.as_ref().is_none_or(|f| f.task != task || (kind == Kind::Mention && f.query != ask) || fresh_menu);
            let already = self.attach.asked.as_ref().is_some_and(|(_, t, q)| *t == task && *q == ask);
            if stale && !already {
                self.ask_mentions(task, thread, workspace, ask);
            }
        }
        changed
    }

    fn ask_mentions(&mut self, task: TaskId, thread: Option<TaskId>, workspace: Option<String>, query: String) {
        if let Some(id) = self.send(Request::GetMentions { task: thread, workspace, query: query.clone() }) {
            self.asked.insert(id, Asked::Mentions);
            self.attach.asked = Some((id, task, query));
        }
    }

    /// The daemon's lists for the menus.
    pub fn mentions_answered(&mut self, id: u64, reply: &neko_protocol::Reply) {
        let Some((asked, task, query)) = self.attach.asked.clone() else { return };
        if asked != id {
            return;
        }
        self.attach.asked = None;
        if let neko_protocol::Reply::Mentions { mentions } = reply {
            self.attach.fetched = Some(Fetched { task, query, mentions: mentions.clone() });
        }
    }

    /// The daemon answered a send that carried attachments: taken, or refused (everything goes back in the box).
    pub fn attach_answered(&mut self, id: u64, reply: &neko_protocol::Reply) {
        let Some(flight) = self.attach.flights.remove(&id) else { return };
        if let neko_protocol::Reply::Error { .. } = reply {
            let r = if flight.task.0.is_empty() { &mut self.draft } else { self.replies.entry(flight.task.clone()).or_default() };
            if r.text.is_empty() {
                *r = flight.edit;
                r.focused = true;
            }
            let list = self.attach.drafts.entry(flight.task).or_default();
            if list.is_empty() {
                *list = flight.drafts;
            }
        }
    }
}

/// What General is called, for "no project".
fn neko_core_general() -> &'static str {
    neko_protocol::GENERAL
}

/// The keys of the box that go before the text field's own, in a thread's composer and in New thread's: an open menu's, and ⌘V for a
/// picture or files. True when the key was taken.
pub fn preview(s: &mut App, k: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    if s.attach_key(k) {
        return true;
    }
    let m = k.mods;
    if m.cmd && !(m.shift || m.alt || m.ctrl) && (k.is_command('v') || tx.physical_key() == Some(rune::PhysicalKeyCode::KeyV)) && s.attach_ready() {
        tx.read_clipboard(|s: &mut App, content: &rune::ClipboardContent, _: &mut rune::Tx| {
            if !content.text().is_empty() {
                return;
            }
            if !content.files().is_empty() {
                let files = content.files().to_vec();
                s.attach_paths(&files);
            } else if let Some(img) = content.image() {
                s.attach_png(img.png());
            }
        });
    }
    false
}

/// The file panel's answer.
pub fn picked(s: &mut App, paths: Option<Vec<PathBuf>>) {
    s.attach.picking = false;
    if let Some(paths) = paths {
        s.attach_paths(&paths);
    }
}

/// Whether `path` is a picture Claude takes, by its name.
pub fn is_image(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| attach::image_type(n).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_numbered_in_order_and_files_are_not() {
        let d = |id, name: &str, image| Draft { id, name: name.into(), image, size: 1, src: Src::Bytes(Arc::new(vec![])), thumb: None };
        let list = vec![d(1, "a.png", true), d(2, "brief.pdf", false), d(3, "b.png", true)];
        assert_eq!(image_number(&list, 3), Some(2));
        assert_eq!(image_number(&list, 2), None);
        assert_eq!(chip_name(&list, &list[2]), "Image 2, b.png");
        assert_eq!(chip_name(&list, &list[1]), "brief.pdf");
    }

    #[test]
    fn an_element_goes_as_a_quoted_block_after_the_words_and_never_as_an_attachment() {
        let el = neko_protocol::PickElement { selector: "form > button.save".into(), short: "button.save".into(), tag: "button".into(), text: "Save".into(), role: "button".into(), name: "Save".into(), x: 28.0, y: 206.5, w: 88.0, h: 30.0 };
        let p = Picked { url: "https://example.com/docs".into(), el };
        let d = Draft { id: 1, name: p.chip_name(), image: false, size: 0, src: Src::Element(Box::new(p)), thumb: None };
        let said = with_elements("Make it blue.".into(), std::slice::from_ref(&d));
        assert_eq!(
            said,
            "Make it blue.\n\n> Element: button.save\n> Page: https://example.com/docs\n> Selector: `form > button.save` (browser_click and browser_type take it)\n> Text: Save\n> Role: button, name \"Save\"\n> Box: x 28, y 206.5, 88 × 30 (CSS pixels, in the visible part of the page)"
        );
        assert!(with_elements("Plain.".into(), &[]) == "Plain.");
        assert!(matches!(request(TaskId("t".into()), said, None, &[d]), Request::FollowUp { .. }), "no attachment is sent for an element");
    }

    #[test]
    fn limits_are_said_in_words() {
        assert!(refusal("a.png", attach::MAX_IMAGE_BYTES, true).is_none());
        assert!(refusal("a.png", attach::MAX_IMAGE_BYTES + 1, true).unwrap().contains("5 MB"));
        assert!(refusal("a.zip", attach::MAX_FILE_BYTES + 1, false).unwrap().contains("20 MB"));
        assert_eq!(size_words(2_200_000), "2.1 MB");
    }

    #[test]
    fn tokens_are_said_in_words_the_agent_reads() {
        let mut e = TextEdit::new("Compare @a with @b and use @c now");
        e.replace_with_pill(8..10, "file:src/a.rs", "@src/a.rs");
        let at = e.text.find("@b").unwrap();
        e.replace_with_pill(at..at + 2, "thread:task_9", "@Fix login");
        let at = e.text.find("@c").unwrap();
        e.replace_with_pill(at..at + 2, "skill:deploy", "@deploy");
        let said = expand(&e);
        assert_eq!(said, "Compare @src/a.rs with @Fix login (thread task_9: read it with the read_thread tool) and use the `deploy` skill now");
    }
}
