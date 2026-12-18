//! The composer while the agent works (docs/knowledge/composer.md): Return steers, ⌥Return queues, ⌘Return steers and ⇧⌘Return interrupts (the first two
//! swap when Settings says so); what waits above the composer, one quiet row each; the activity bar, one thin line that opens on
//! demand; and ↑ to bring a message back. At rest every key just sends.
//!
//! The composer is rune-ui's PromptInput, which knows one way to send. The keys that choose a mode are read by the wrapper round it
//! (`key_preview`), before the text field sees them; a typed message goes to the daemon with its mode, and the daemon decides when
//! and how it reaches the agent. Every send has a fate the window shows: until the daemon answers, the words stand at the end of the
//! thread as "Sending…"; a run they started, a row above the composer, or a refusal with its words takes them over; words with no run
//! five seconds after they were sent say "Did not start" with Retry.

use neko_protocol::{Part, PartBody, Queued, QueuedId, QueuedKind, Reply, Request, Run, RunId, SendFate, SendMode, Task, TaskId, TaskStatus};
use rune::{El, Key, KeyEvent, Tx, col, row, text};
use rune_ui_style::{ButtonVariant as Variant, Size, weight};

use crate::state::{App, Asked};
use crate::ui::agent::{PressTx, icon_button};
use crate::ui::base::{Shape, Theme, glyph};
use crate::ui::button::Button;
use crate::ui::dropdown_menu::{DropdownMenu, DropdownMenuItem};
use crate::view::menu_named;

/// A Bash step still running after this long is a command still running (a quick one is just a step).
pub const COMMAND_AFTER_MS: i64 = 5_000;
/// Queued messages shown one by one; more fold behind "N queued".
pub const SHOWN_QUEUED: usize = 2;

/// How long sent words may wait for their run to start before they say they did not.
pub const START_WITHIN_MS: i64 = 5_000;

/// Words sent from a composer whose fate is not on screen yet: no reply, or a reply that names a run which has not started.
#[derive(Clone, Debug, PartialEq)]
pub struct Sending {
    /// The request that sent them.
    pub request: u64,
    pub task: TaskId,
    pub words: String,
    pub mode: Option<SendMode>,
    /// When they were sent (the window's clock).
    pub at_ms: i64,
    /// The run the daemon said they started, until it does.
    pub run: Option<RunId>,
    /// What went with them (`attach.rs`), to send again with them on Retry.
    pub drafts: Vec<crate::attach::Draft>,
}

impl Sending {
    /// No run five seconds after they were sent.
    pub fn late(&self, now_ms: i64) -> bool {
        now_ms - self.at_ms >= START_WITHIN_MS
    }
}

/// What the composer remembers beyond its words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Composer {
    /// Words sent whose fate is not on screen yet, oldest first.
    pub sends: Vec<Sending>,
    /// How many of them said "Did not start" when the window was last drawn.
    pub late_seen: usize,
    /// The activity bar is open.
    pub activity_open: bool,
    /// The folded queue is open.
    pub queue_open: bool,
    /// The mode menu beside Send is open.
    pub mode_open: bool,
    /// Which of the three chips' menus is open (`chips.rs`).
    pub chip_open: Option<crate::chips::Chip>,
    /// The provider tab the Model menu shows, when the person looked at another than the thread's own (None: the thread's).
    pub model_tab: Option<String>,
    /// The effort stop last sent while the Model menu is open: shown at once, so a drag does not send a stop twice.
    pub effort_sent: Option<Option<neko_protocol::Effort>>,
    /// ↑ brought a message back: the draft it replaced, and what it brought (↓ gives the draft back while the words are unchanged).
    pub recall: Option<Recall>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recall {
    pub task: TaskId,
    pub draft: String,
    pub words: String,
}

/// What a command in the activity bar is.
#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    pub words: String,
    pub since_ms: i64,
}

/// "2m", "1h 5m", "just started": how long something has run, in as few characters as read.
pub fn running_for(now_ms: i64, since_ms: i64) -> String {
    let minutes = (now_ms - since_ms).max(0) / 60_000;
    match minutes {
        0 => "just started".to_owned(),
        1..60 => format!("{minutes}m"),
        _ => format!("{}h {}m", minutes / 60, minutes % 60).replace(" 0m", ""),
    }
}

/// The first line of a message, for a row.
pub fn first_line(words: &str) -> String {
    words.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_owned()
}

impl App {
    /// Whether a run is going in the open thread now (a thread that only waits on its kittens has none: every key just sends).
    pub fn open_is_running(&self) -> bool {
        self.open_task().is_some_and(|t| t.status.is_active()) || self.book().is_some_and(|b| b.running().is_some())
    }

    pub(crate) fn queue_first(&self) -> bool {
        self.runtimes.as_ref().is_some_and(|(_, s)| s.queue_first)
    }

    /// What Return does while the agent works, and what ⌥Return does (Settings ▸ Shortcuts gives out the roles).
    pub fn return_mode(&self) -> SendMode {
        self.send_keys()[0]
    }

    pub fn option_return_mode(&self) -> SendMode {
        self.send_keys()[1]
    }

    /// The words in the open thread's composer, when there are any (a picture or a file with no words counts).
    pub fn has_words(&self) -> bool {
        self.has_drafts() || self.reply_box().is_some_and(|r| !r.text.trim().is_empty())
    }

    /// Sends the open thread's composer. `mode` is how it reaches a working agent (None: Return's); at rest every mode just sends.
    pub fn send_words(&mut self, mode: Option<SendMode>) {
        let Some(task) = self.open.clone() else { return };
        // Tokens (files, threads, skills) said in the words the agent reads (`attach.rs`).
        let (edit, words) = self.reply_box().map(|r| (r.clone(), crate::attach::expand(r))).unwrap_or_default();
        // `/side question`: asked in a side panel, not sent to the thread (docs/knowledge/side-and-fork.md).
        if let Some(q) = words.trim().strip_prefix("/side").filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace)).map(str::trim)
            && self.thread_in_view().is_some()
        {
            let q = q.to_owned();
            if self.side_open(Some(q).filter(|q| !q.is_empty())) {
                self.replies.insert(task, rune::TextEdit::default());
                return;
            }
        }
        let drafts: Vec<crate::attach::Draft> = self.drafts().to_vec();
        // An element pointed at in the Browser tab goes as a quoted block after the words (`attach::with_elements`).
        let words = crate::attach::with_elements(words, &drafts);
        // A request waits for its answer: words are not sent past it.
        if (words.trim().is_empty() && drafts.is_empty()) || self.pending_request().is_some() {
            return;
        }
        let mode = self.open_is_running().then(|| mode.unwrap_or_else(|| self.return_mode()));
        if let Some(id) = self.send(crate::attach::request(task.clone(), words.clone(), mode, &drafts)) {
            self.track_send(id, task.clone(), words.clone(), mode, drafts.clone());
            self.asked.insert(id, Asked::FollowUp(task.clone(), words));
            if !drafts.is_empty() {
                self.attach.drafts.remove(&task);
                self.attach.flights.insert(id, crate::attach::Flight { task: task.clone(), edit, drafts });
            }
            self.attach.hover = None;
            // The keyboard stays in the box: the next message can follow at once.
            let mut empty = rune::TextEdit::default();
            empty.focused = true;
            self.replies.insert(task, empty);
            self.composer.recall = None;
            self.composer.mode_open = false;
            self.at_bottom = true;
        }
    }

    /// Words went to the daemon: they stand as "Sending…" until their fate is on screen.
    pub fn track_send(&mut self, request: u64, task: TaskId, words: String, mode: Option<SendMode>, drafts: Vec<crate::attach::Draft>) {
        let at_ms = self.now_ms;
        self.composer.sends.push(Sending { request, task, words, mode, at_ms, run: None, drafts });
    }

    /// The daemon's reply to a follow-up: a run it started stands as "Sending…" until the run is there; a queued or steered message
    /// is its row above the composer now; a refusal puts the words back in the box (`state.rs`).
    pub fn send_answered(&mut self, request: u64, reply: &Reply) {
        let Some(at) = self.composer.sends.iter().position(|s| s.request == request) else { return };
        match reply {
            Reply::Sent { fate: SendFate::Started { run } } => {
                let task = self.composer.sends[at].task.clone();
                if self.books.get(&task).is_some_and(|b| b.runs.iter().any(|r| &r.id == run)) {
                    self.composer.sends.remove(at);
                } else {
                    self.composer.sends[at].run = Some(run.clone());
                }
            }
            _ => {
                self.composer.sends.remove(at);
            }
        }
    }

    /// A run arrived: the words that started it are in it now.
    pub fn send_saw_run(&mut self, run: &Run) {
        self.composer.sends.retain(|s| s.run.as_ref() != Some(&run.id));
    }

    /// The person's words arrived in the thread (a run that could not start still keeps them, with a notice that says why).
    pub fn send_saw_part(&mut self, part: &Part) {
        if let PartBody::Person { text } = &part.body
            && let Some(at) = self.composer.sends.iter().position(|s| s.task == part.task && s.words == neko_protocol::attach::split(text).0)
        {
            self.composer.sends.remove(at);
        }
    }

    /// Retry on words that did not start: sent again as they were.
    pub fn retry_send(&mut self, request: u64) {
        let Some(at) = self.composer.sends.iter().position(|s| s.request == request) else { return };
        let old = self.composer.sends.remove(at);
        let mode = self.books.get(&old.task).is_some_and(|b| b.running().is_some()).then_some(old.mode).flatten();
        if let Some(id) = self.send(crate::attach::request(old.task.clone(), old.words.clone(), mode, &old.drafts)) {
            self.track_send(id, old.task.clone(), old.words.clone(), mode, old.drafts.clone());
            self.asked.insert(id, Asked::FollowUp(old.task, old.words));
        } else {
            // Nothing to send it with: it stays, still not started.
            self.composer.sends.insert(at, old);
        }
    }

    /// In how many milliseconds a send turns late and must be drawn again, if one waits.
    pub fn sends_due_in(&self) -> Option<i64> {
        self.composer.sends.iter().filter(|s| !s.late(self.now_ms)).map(|s| s.at_ms + START_WITHIN_MS - self.now_ms).min()
    }

    pub fn send_queued_now(&mut self, queued: &QueuedId) {
        if let Some(task) = self.open.clone()
            && let Some(id) = self.send(Request::SendQueuedNow { task, queued: queued.clone() })
        {
            self.asked.insert(id, Asked::Queued);
        }
    }

    pub fn discard_queued(&mut self, queued: &QueuedId) {
        if let Some(task) = self.open.clone()
            && let Some(id) = self.send(Request::DiscardQueued { task, queued: queued.clone() })
        {
            self.asked.insert(id, Asked::Queued);
        }
    }

    /// Edit: the message leaves the list and its words come back into the composer, in front of what is there.
    pub fn edit_queued(&mut self, q: &Queued) {
        if let Some(id) = self.send(Request::DiscardQueued { task: q.task.clone(), queued: q.id.clone() }) {
            self.asked.insert(id, Asked::EditQueued(q.task.clone(), q.words.clone()));
        }
    }

    /// The words of an edited message are in the composer.
    pub fn queued_edited(&mut self, task: TaskId, words: String) {
        let r = self.replies.entry(task).or_default();
        let joined = if r.text.trim().is_empty() { words } else { format!("{words}\n\n{}", r.text) };
        *r = rune::TextEdit::new(&joined);
        r.focused = true;
    }

    /// Stops one kitten (and any it started): the × on its chip.
    pub fn stop_kitten(&mut self, id: &TaskId) {
        self.stop_task(id);
    }

    /// The commands still running in the open thread: Bash steps of its running run that have gone on a while.
    pub fn running_commands(&self) -> Vec<Running> {
        let Some(book) = self.book() else { return Vec::new() };
        let Some(run) = book.running() else { return Vec::new() };
        // A command still waiting for the person's yes has not started: the card above the composer says it waits, not this line.
        let waiting: Vec<&str> = book.permissions.values().filter(|q| q.state == neko_protocol::PermissionState::Pending && q.tool == "Bash").map(|q| q.detail.trim()).collect();
        book.parts
            .iter()
            .filter(|p| p.run.as_ref() == Some(&run.id))
            .filter_map(|p| match &p.body {
                neko_protocol::PartBody::Tool { name, summary, state: neko_protocol::ToolState::Running, .. } if name == "Bash" && self.now_ms - p.at_ms >= COMMAND_AFTER_MS && !waiting.iter().any(|w| *w == summary.trim() || (!summary.trim().is_empty() && w.contains(summary.trim()))) => Some(Running { words: summary.clone(), since_ms: p.at_ms }),
                _ => None,
            })
            .collect()
    }

    /// ↑ in an empty composer: the newest queued message to edit, else the last message the person sent. ↓ gives the draft back.
    fn recall_up(&mut self) -> bool {
        let Some(task) = self.open.clone() else { return false };
        if self.reply_box().is_some_and(|r| !r.text.is_empty()) {
            return false;
        }
        let queued = self.book().and_then(|b| b.queued.iter().rev().find(|q| q.kind == QueuedKind::Queued)).cloned();
        if let Some(q) = queued {
            self.edit_queued(&q);
            return true;
        }
        let last = self.book().and_then(|b| b.parts.iter().rev().find_map(|p| if let neko_protocol::PartBody::Person { text } = &p.body { Some(text.clone()) } else { None }));
        let Some(words) = last.or_else(|| self.open_task().map(|t| t.words.clone())).filter(|w| !w.trim().is_empty()) else { return false };
        self.composer.recall = Some(Recall { task: task.clone(), draft: String::new(), words: words.clone() });
        let r = self.replies.entry(task).or_default();
        *r = rune::TextEdit::new(&words);
        r.focused = true;
        true
    }

    fn recall_down(&mut self) -> bool {
        let Some(r) = self.composer.recall.clone() else { return false };
        if self.open.as_ref() != Some(&r.task) || self.reply_box().map(|b| b.text.as_str()) != Some(r.words.as_str()) {
            self.composer.recall = None;
            return false;
        }
        let e = self.replies.entry(r.task).or_default();
        *e = rune::TextEdit::new(&r.draft);
        e.focused = true;
        self.composer.recall = None;
        true
    }
}

/// What Return with these modifiers sends as. `None`: the key is not ours (the text field takes it). `Some(None)`: send, with no mode
/// (nothing runs, so every mode just sends). While the agent works, `roles` (Return, ⌥Return, ⌘Return: Settings ▸ Shortcuts gives
/// them out in any order; today Return steers, ⌥Return queues, ⌘Return steers); ⇧⌘Return always interrupts. At rest
/// ⌘Return sends, as Return does; ⌥Return and ⇧Return stay a new line, as in every text field. ⌘Return means "send now" everywhere
/// (New thread: start it).
pub fn mode_of(cmd: bool, alt: bool, shift: bool, running: bool, roles: crate::keymap::SendKeys) -> Option<Option<SendMode>> {
    match (cmd, alt, shift, running) {
        (false, false, false, true) => Some(Some(roles[0])),
        (true, false, false, true) => Some(Some(roles[2])),
        (true, false, true, true) => Some(Some(SendMode::Interrupt)),
        (false, true, false, true) => Some(Some(roles[1])),
        (true, false, false, false) => Some(None),
        _ => None,
    }
}

/// The keys that choose how words reach the agent, read before the text field sees them (the wrapper round the composer).
pub fn key_preview(s: &mut App, k: &KeyEvent, tx: &mut Tx) -> bool {
    let m = k.mods;
    // An open `@` or `/` menu with something to pick takes Up, Down, Return, Tab and Escape first, and ⌘V may attach a picture
    // (`attach.rs`); with nothing to pick, or closed, it takes nothing, so Return sends and Escape stops as ever.
    if crate::attach::preview(s, k, tx) {
        return true;
    }
    match k.key {
        Key::Enter if !m.ctrl && (!m.shift || m.cmd) => {
            if !s.has_words() || s.pending_request().is_some() {
                return false;
            }
            let Some(mode) = mode_of(m.cmd, m.alt, m.shift, s.open_is_running(), s.send_keys()) else { return false };
            if !tx.key_repeat() {
                s.send_words(mode);
            }
            true
        }
        // Escape stops the agent only from an empty box (as in Claude Code): with words typed it never does, so a reflexive Escape
        // loses nothing. ⌘. stops from anywhere.
        Key::Escape if !(m.cmd || m.shift || m.alt || m.ctrl) && !s.has_words() && s.open_is_working() && s.pending_request().is_none() => {
            s.ask_stop();
            true
        }
        Key::Up if !(m.cmd || m.shift || m.alt || m.ctrl) => s.recall_up(),
        Key::Down if !(m.cmd || m.shift || m.alt || m.ctrl) => s.recall_down(),
        _ => false,
    }
}

/// Who the person is talking to in this thread, for its words: the cat's name in a cat's own thread, else the runtime the next
/// message goes to (Claude or Codex).
fn talking_to(s: &App, task: &Task) -> String {
    s.cattain_of(&task.id).map_or_else(|| agent_name(s), |c| c.name.clone())
}

/// The name of the agent the open thread's next message goes to: "Codex" on a Codex account, "Gemini" on a Gemini one, "Claude" otherwise.
pub fn agent_name(s: &App) -> String {
    neko_protocol::accounts::runtime_words(&s.chip_runtime()).to_owned()
}

/// Whether the agent the next message goes to takes words while it works. Gemini does not (its protocol has no steer): the daemon holds such
/// words as a queued message, and the composer says so instead of promising a steer (docs/knowledge/gemini.md).
pub fn steers(s: &App) -> bool {
    s.chip_runtime() != neko_protocol::accounts::GEMINI
}

/// The longest placeholder: a few words, never a sentence. What the keys do is in [`help`], the box's tooltip.
pub const PLACEHOLDER_MAX: usize = 24;

/// The placeholder of the composer: who the words go to, and while Claude works what Return does with them ("Steer Claude").
pub fn placeholder(s: &App, task: &Task, asking: bool) -> String {
    let named = |name: &str| {
        let p = format!("Message {name}");
        if p.chars().count() <= PLACEHOLDER_MAX { p } else { "Message".to_owned() }
    };
    // What waits for the person's answer comes first, even while the thread rests on its kittens or its clowder.
    let asked = task.status == TaskStatus::Asked
        || s.thread_need(task).is_some_and(|n| match &n.need {
            neko_protocol::Need::Question { .. } => true,
            neko_protocol::Need::Permission { permission } => matches!(permission.person, Some(neko_protocol::PersonAsk::Questions { .. })),
            _ => false,
        });
    if asking {
        "Answer the request above".to_owned()
    } else if asked {
        "Answer the question".to_owned()
    } else if s.rests_on_crew(task) {
        s.cattain_of(&task.id).map_or_else(|| "Message the cat".to_owned(), |c| named(&c.name))
    } else if task.status == TaskStatus::Waiting {
        named(&agent_name(s))
    } else if s.open_is_running() {
        match s.return_mode() {
            SendMode::Queue => format!("Queue for {}", agent_name(s)),
            SendMode::Interrupt => format!("Interrupt {}", agent_name(s)),
            SendMode::Steer if !steers(s) => format!("Queue for {}", agent_name(s)),
            SendMode::Steer => format!("Steer {}", agent_name(s)),
        }
    } else if let Some(c) = s.cattain_of(&task.id) {
        named(&c.name)
    } else {
        named(&agent_name(s))
    }
}

/// The composer's tooltip: what the keys do here, the words the placeholder leaves out.
pub fn help(s: &App, task: &Task, asking: bool) -> String {
    if asking {
        // What cannot be undone has no key that allows it: only its own button does.
        if s.request_in_view().is_some_and(|p| p.draft.is_some()) { "Send or skip the draft above the box. No key does either.".to_owned() } else if s.request_in_view().is_some_and(|p| p.person.is_some()) { "Answer the question above the box: a number picks, ⌘↩ submits.".to_owned() } else if s.request_in_view().is_some_and(|p| p.destructive) { "Answer the request above the box. ⌘⌫ denies it.".to_owned() } else { "Answer the request above the box. ⌘↩ allows it once, ⌘⌫ denies it.".to_owned() }
    } else if task.status == TaskStatus::Asked || s.thread_need(task).is_some_and(|n| matches!(n.need, neko_protocol::Need::Question { .. })) {
        // What waits for the person's answer comes first, even while the thread rests on its kittens or its clowder.
        format!("{} is waiting for your answer. Pick one above, or write your own here.", s.cattain_of(&task.id).map_or_else(|| "Claude".to_owned(), |c| c.name.clone()))
    } else if s.rests_on_crew(task) {
        let name = s.cattain_of(&task.id).map_or_else(|| "The cat".to_owned(), |c| c.name.clone());
        format!("{name} is waiting on its clowder. A message wakes it now.")
    } else if task.status == TaskStatus::Waiting && s.live_subagents(&task.id).is_empty() && !task.waits.is_empty() {
        // Resting on its timers and watches: what it waits for, and that a message wakes it sooner.
        let rest = crate::waits::rest_words(task, s.now_ms, &*s.zone()).unwrap_or_else(|| "Waiting".to_owned());
        let mut c = rest.chars();
        let rest: String = c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default();
        format!("{} is {rest}. A message wakes it now.", s.cattain_of(&task.id).map_or_else(|| "Claude".to_owned(), |c| c.name.clone()))
    } else if task.status == TaskStatus::Waiting {
        format!("{} is waiting on its kittens. A message wakes it; ⌘. stops it.", s.cattain_of(&task.id).map_or_else(|| "Claude".to_owned(), |c| c.name.clone()))
    } else if s.open_is_running() {
        keys_line(s)
    } else {
        "Return sends · ⇧Return starts a new line · /plan before a message plans first".to_owned()
    }
}

/// What each Return does while the agent works. It is the send mode's tooltip and its accessible description: nothing is drawn for it
/// under or inside the box, so nothing can overlap the chips (docs/knowledge/composer.md, "Layout").
pub fn keys_line(s: &App) -> String {
    let line = keys_line_of(s.send_keys());
    if steers(s) { line } else { format!("{line}. {} cannot take words while it works: they wait for its turn to end.", agent_name(s)) }
}

/// "Return steers · ⌥Return queues · ⌘Return steers · ⇧⌘Return interrupts", for these roles: the words come from `keymap::role_verb`.
pub fn keys_line_of(roles: crate::keymap::SendKeys) -> String {
    use crate::keymap::role_verb as v;
    format!("Return {} · ⌥Return {} · ⌘Return {} · ⇧⌘Return {}", v(roles[0]), v(roles[1]), v(roles[2]), v(SendMode::Interrupt))
}

/// The mode beside Send while words wait to go to a working agent: what Return does, and the other ways, each of which sends.
pub fn mode_chip(s: &App, t: &Theme, layer: &mut Vec<El>) -> Option<El> {
    if !s.open_is_running() || !s.has_words() || s.pending_request().is_some() {
        return None;
    }
    let (ret, alt) = (s.return_mode(), s.option_return_mode());
    let word = crate::keymap::role_name(ret);
    let name = crate::keymap::role_name;
    let face = crate::ui::agent::chip(t, "send-mode", None)
        .role("button")
        .label(format!("Send as: {word}"))
        .help(keys_line(s))
        .expanded(s.composer.mode_open)
        .focusable(true)
        .child(text(word).font(t.ty.sm).color(t.ink()).a11y_hidden())
        .child(glyph(&crate::ui::icons::CHEVRON_UP_DOWN, t.control.icon_sm, t.ink_faint()))
        .on_press(|s: &mut App| s.composer.mode_open = !s.composer.mode_open);
    let item = |m: SendMode, keys: &'static str| DropdownMenuItem::new(name(m)).shortcut(keys).checked(m == ret).on_select(move |s: &mut App| s.send_words(Some(m)));
    // One item for each way words can go, with the first key that does it (the roles may share a way).
    let mut ways = vec![(ret, "↩"), (alt, "⌥↩")];
    for (way, keys) in [(s.send_keys()[2], "⌘↩"), (SendMode::Interrupt, "⇧⌘↩")] {
        if !ways.iter().any(|(m, _)| *m == way) {
            ways.push((way, keys));
        }
    }
    let mut menu = DropdownMenu::new("send-mode-menu").trigger(face).open(s.composer.mode_open).min_width(220.0).on_close(|s: &mut App| s.composer.mode_open = false).label("Send while it works");
    for (way, keys) in ways {
        menu = menu.item(item(way, keys));
    }
    Some(menu_named(menu, t, layer, "Send while it works", s.composer.mode_open))
}

fn ghost(t: &Theme, key: String, words: &str, press: impl Fn(&mut App) + 'static) -> El {
    Button::<App>::new(key, words).variant(Variant::Ghost).size(Size::Sm).on_press(press).build(t)
}

/// One message waiting, one line: what it is, its words, and what can be done with it.
pub(crate) fn waiting_row(t: &Theme, q: &Queued, n: usize, rule: bool) -> El {
    let (kind, tail) = match q.kind {
        QueuedKind::Queued => ("Queued", ""),
        QueuedKind::Steered => ("Steered", "waiting to be read"),
        QueuedKind::Interrupting => ("Interrupting", ""),
        // Steered into a run that ended before the agent read it: held for the person, who sends it (docs/knowledge/composer.md).
        QueuedKind::Unread => ("Not read", ""),
    };
    let line = first_line(&q.words);
    let said = if tail.is_empty() { format!("{kind}: {line}") } else { format!("{kind}, {tail}: {line}") };
    let mut r = row()
        .key(format!("waiting-{n}"))
        .role("group")
        .label(said)
        .w_full()
        .min_h(t.control.sm + 4.0)
        .pl(t.space.at(3.0))
        .pr(t.space.at(1.0))
        .gap(t.space.at(2.0))
        .center_y()
        .child(text(kind).font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).a11y_hidden())
        .child(text(line).font(t.ty.sm).color(t.ink_faint()).truncate().grow(1.0).shrink().min_w(0.0).a11y_hidden());
    if rule {
        r = r.border_sides([0.0, 0.0, 1.0, 0.0], t.c.line);
    }
    if !tail.is_empty() {
        r = r.child(text(tail).font(t.ty.sm).color(t.ink_faint()).a11y_hidden().pr(t.space.at(2.0)));
    }
    if matches!(q.kind, QueuedKind::Queued | QueuedKind::Unread) {
        let (send, edit, drop) = (q.clone(), q.clone(), q.id.clone());
        let word = if q.kind == QueuedKind::Unread { "Send" } else { "Send now" };
        r = r
            .child(ghost(t, format!("waiting-{n}-send"), word, move |s: &mut App| s.send_queued_now(&send.id)))
            .child(ghost(t, format!("waiting-{n}-edit"), "Edit", move |s: &mut App| s.edit_queued(&edit)))
            .child(icon_button(t, &format!("waiting-{n}-discard"), "Discard", &crate::ui::icons::CLOSE, None, false, Some(discard_press(drop))));
    }
    r
}

/// The open thread's words on their way, at its end: the person's well, and under it "Sending…", or "Did not start" with Retry.
pub fn sending(s: &App, t: &Theme, task: &Task) -> Vec<El> {
    let mut out = Vec::new();
    for (n, w) in s.composer.sends.iter().filter(|w| w.task == task.id).enumerate() {
        let key = crate::task_view::kk(format!("sending-{n}"));
        let late = w.late(s.now_ms);
        let state = if late { "Did not start" } else { "Sending\u{2026}" };
        let mut line = row().key(format!("{key}-state")).role("status").label(state).w_full().gap(t.space.at(2.0)).center_y().child(row().grow(1.0));
        line = line.child(text(state).font(t.ty.xs).color(if late { t.ink_muted() } else { t.ink_faint() }).a11y_hidden());
        if late {
            let request = w.request;
            line = line.child(ghost(t, format!("{key}-retry"), "Retry", move |s: &mut App| s.retry_send(request)));
        }
        out.push(col().key(key.clone()).w_full().gap(t.space.at(1.0)).child(crate::turn::person(s, t, &format!("{key}-message"), &format!("{key}-words"), &w.words)).child(line));
    }
    out
}

fn discard_press(id: QueuedId) -> PressTx<App> {
    std::rc::Rc::new(move |s: &mut App, _: &mut Tx| s.discard_queued(&id))
}

/// What waits, as the rows of the drawer on top of the composer, a hairline between them: the steered and interrupting messages as
/// they are, the queued ones one by one (two at most), more folded behind "3 queued". Empty when nothing waits.
pub fn waiting_rows(s: &App, t: &Theme) -> Vec<El> {
    let Some(book) = s.book() else { return Vec::new() };
    let queued = &book.queued;
    if queued.is_empty() {
        return Vec::new();
    }
    let held: Vec<&Queued> = queued.iter().filter(|q| q.kind == QueuedKind::Queued).collect();
    let mut shown: Vec<&Queued> = queued.iter().filter(|q| q.kind != QueuedKind::Queued).collect();
    let on_way = shown.len();
    let folded = held.len() > SHOWN_QUEUED;
    let open = s.composer.queue_open;
    if !folded || open {
        shown.extend(held.iter().copied());
    }
    let rows = shown.len() + usize::from(folded);
    let mut out = Vec::new();
    let mut n = 0;
    for (i, q) in shown.iter().enumerate() {
        // The fold stands after the messages on their way and before the queued ones it holds.
        if folded && i == on_way {
            out.push(fold_row(t, held.len(), open, n + 1 < rows));
            n += 1;
        }
        out.push(waiting_row(t, q, n, n + 1 < rows));
        n += 1;
    }
    if folded && !open {
        out.push(fold_row(t, held.len(), open, false));
    }
    out
}

fn fold_row(t: &Theme, count: usize, open: bool, rule: bool) -> El {
    let said = format!("{count} queued");
    let mut r = row()
        .key("waiting-fold")
        .role("button")
        .label(said.clone())
        .expanded(open)
        .focusable(true)
        .w_full()
        .min_h(t.control.sm + 4.0)
        .pl(t.space.at(3.0))
        .pr(t.space.at(3.0))
        .gap(t.space.at(2.0))
        .center_y()
        .child(text(said).font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).grow(1.0).a11y_hidden())
        .child(glyph(if open { &crate::ui::icons::CHEVRON_UP } else { &crate::ui::icons::CHEVRON_DOWN }, t.control.icon_sm, t.ink_faint()))
        .on_press(|s: &mut App| s.composer.queue_open = !s.composer.queue_open);
    if rule {
        r = r.border_sides([0.0, 0.0, 1.0, 0.0], t.c.line);
    }
    r
}

/// What is running for the thread, besides the words: its kittens and its long commands, in a sentence.
fn summary(working: usize, queued: usize, commands: usize) -> String {
    let k = crate::subagents::crowd_words(working, queued);
    let c = match commands {
        0 => None,
        1 => Some("1 command running".to_owned()),
        n => Some(format!("{n} commands running")),
    };
    [k, c].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// The activity bar: one thin line above the composer while a kitten works or a command runs, opening on demand to what it is. The
/// pane's Overview holds the detail (titles, states, the tree); the bar is the quick way to see and to stop. None when nothing but
/// the run itself goes (the conversation shows that).
pub fn activity_bar(s: &App, t: &Theme) -> Option<El> {
    let task = s.open_task().filter(|t| t.is_thread())?;
    let kittens = s.live_subagents(&task.id);
    let commands = s.running_commands();
    if kittens.is_empty() && commands.is_empty() {
        // Only its timers and watches: quiet lines, each with its × (docs/knowledge/waits.md). Nothing to fold: they are few.
        return (!task.waits.is_empty()).then(|| crate::waits::activity(s, t, task));
    }
    let (working, queued) = s.kitten_counts(&task.id);
    let mut said = summary(working, queued, commands.len());
    if let Some(w) = crate::waits::summary_words(task, s.now_ms, &*s.zone()) {
        said = format!("{said} · {w}");
    }
    let open = s.composer.activity_open;
    let face = row()
        .key("activity-bar")
        .role("button")
        .label(format!("Running: {said}"))
        .expanded(open)
        .focusable(true)
        .w_full()
        .h(t.control.md)
        .px(t.space.at(3.0))
        .gap(t.space.at(2.0))
        .center_y()
        .radius(t.radius.lg)
        .round_as(t)
        .hover(t.c.hover)
        .child(crate::status_mark::glyph(t, crate::status_mark::Mark::Working, t.control.icon - 2.0, crate::sidebar::panel_bg(t)))
        .child(text(said).font(t.ty.sm).color(t.ink_muted()).truncate().grow(1.0).shrink().min_w(0.0).a11y_hidden())
        .child(glyph(if open { &crate::ui::icons::CHEVRON_DOWN } else { &crate::ui::icons::CHEVRON_UP }, t.control.icon_sm, t.ink_faint()))
        .on_press(|s: &mut App| s.composer.activity_open = !s.composer.activity_open);
    let mut bar = col().key("activity").role("group").label("What is running").w_full().gap(0.0);
    if open {
        let mut list = col().key("activity-list").role("list").w_full().pb(t.space.at(1.0));
        if s.open_is_running() {
            let stop: PressTx<App> = std::rc::Rc::new(|s: &mut App, _: &mut Tx| s.stop());
            let who = talking_to(s, task);
            let stop_words = format!("Stop {who}");
            list = list.child(item(t, "activity-run", &who, "", "working", Some((stop_words.as_str(), stop))));
        }
        for k in kittens {
            let (id, id2) = (k.id.clone(), k.id.clone());
            let name = k.subagent_name().unwrap_or_default();
            let since = s.books.get(&k.id).and_then(|b| b.runs.last().map(|r| r.started_ms)).unwrap_or(k.created_ms);
            let age = if k.status == TaskStatus::New { "waiting its turn".to_owned() } else { running_for(s.now_ms, since) };
            let stop: PressTx<App> = std::rc::Rc::new(move |s: &mut App, _: &mut Tx| s.stop_kitten(&id));
            let num = k.subagent.as_ref().map(|o| o.number.clone()).unwrap_or_default();
            let mut line = item(t, &format!("activity-kitten-{num}"), &name, &k.title, &age, Some((&format!("Stop {name}"), stop)));
            line = line.on_press(move |s: &mut App| s.open_kitten_tab(&id2));
            list = list.child(line);
        }
        for (i, c) in commands.iter().enumerate() {
            list = list.child(item(t, &format!("activity-command-{i}"), &c.words, "", &running_for(s.now_ms, c.since_ms), None));
        }
        list = list.children(crate::waits::rows(s, t, "activity-wait", task));
        bar = bar.child(face).child(list);
    } else {
        bar = bar.child(face);
    }
    Some(bar)
}

/// One line of the open bar: a name, how long, and the × that stops it (a command has none: stopping the agent stops it).
fn item(t: &Theme, key: &str, name: &str, detail: &str, age: &str, stop: Option<(&str, PressTx<App>)>) -> El {
    let mut r = row()
        .key(key.to_owned())
        .role("listitem")
        .label(if detail.is_empty() { format!("{name}, {age}") } else { format!("{name}, {detail}, {age}") })
        .w_full()
        .min_h(t.control.sm + 4.0)
        .pl(t.space.at(3.0))
        .pr(t.space.at(1.0))
        .gap(t.space.at(2.0))
        .center_y()
        .radius(t.radius.lg)
        .round_as(t)
        .hover(t.c.hover)
        .child(text(name.to_owned()).font(t.ty.sm).color(t.ink()).truncate().shrink().min_w(0.0).a11y_hidden())
        .child(text(detail.to_owned()).font(t.ty.sm).color(t.ink_faint()).truncate().grow(1.0).shrink().min_w(0.0).a11y_hidden())
        .child(text(age.to_owned()).font(t.ty.sm).color(t.ink_faint()).a11y_hidden());
    if let Some((words, press)) = stop {
        r = r.child(icon_button(t, &format!("{key}-stop"), words, &crate::ui::icons::CLOSE, None, false, Some(press)));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_reads_short() {
        assert_eq!(running_for(30_000, 0), "just started");
        assert_eq!(running_for(2 * 60_000 + 5, 0), "2m");
        assert_eq!(running_for(65 * 60_000, 0), "1h 5m");
        assert_eq!(running_for(60 * 60_000, 0), "1h");
    }

    #[test]
    fn return_steers_option_return_queues_command_return_sends_now_and_shift_command_return_interrupts_while_it_works() {
        use crate::keymap::SEND_DEFAULT as D;
        assert_eq!(mode_of(false, false, false, true, D), Some(Some(SendMode::Steer)));
        assert_eq!(mode_of(false, true, false, true, D), Some(Some(SendMode::Queue)));
        assert_eq!(mode_of(true, false, false, true, D), Some(Some(SendMode::Steer)), "⌘Return steers by default");
        assert_eq!(mode_of(true, false, true, true, D), Some(Some(SendMode::Interrupt)));
        // ⌥⌘ and ⇧ alone are no mode of ours (⇧Return is a new line).
        assert_eq!(mode_of(true, true, false, true, D), None);
        assert_eq!(mode_of(false, false, true, true, D), None);
    }

    #[test]
    fn the_three_keys_can_be_given_the_roles_in_any_order() {
        let swapped = [SendMode::Queue, SendMode::Steer, SendMode::Steer];
        assert_eq!(mode_of(false, false, false, true, swapped), Some(Some(SendMode::Queue)), "Return queues when set so");
        assert_eq!(mode_of(false, true, false, true, swapped), Some(Some(SendMode::Steer)));
        assert_eq!(mode_of(true, false, false, true, swapped), Some(Some(SendMode::Steer)));
        let capy = [SendMode::Steer, SendMode::Queue, SendMode::Interrupt];
        assert_eq!(mode_of(true, false, false, true, capy), Some(Some(SendMode::Interrupt)), "⌘Return interrupts when set so");
        assert_eq!(mode_of(true, false, true, true, capy), Some(Some(SendMode::Interrupt)), "⇧⌘Return always does");
        let all = [SendMode::Interrupt, SendMode::Steer, SendMode::Queue];
        assert_eq!(mode_of(false, false, false, true, all), Some(Some(SendMode::Interrupt)));
        assert_eq!(mode_of(false, true, false, true, all), Some(Some(SendMode::Steer)));
        assert_eq!(mode_of(true, false, false, true, all), Some(Some(SendMode::Queue)));
        // Nothing is running: ⌘Return sends whatever it is.
        assert_eq!(mode_of(true, false, false, false, all), Some(None));
    }

    #[test]
    fn every_page_takes_the_key_words_from_the_keymap() {
        use crate::keymap::{ROLE_ORDER, role_name, role_verb};
        // The Shortcuts page's buttons and the composer's menu share `role_name`; the hints share `role_verb`.
        for m in ROLE_ORDER {
            assert!(keys_line_of([m, m, m]).contains(role_verb(m)));
            assert_eq!(role_name(m).to_lowercase() + "s", role_verb(m));
        }
        // No source says the old second name for what ⌘Return does.
        let old = ["sends", " now"].concat();
        for (file, src) in [("composer", include_str!("composer.rs")), ("shortcuts", include_str!("settings_view/shortcuts.rs")), ("general", include_str!("settings_view/general.rs")), ("keymap", include_str!("keymap.rs"))] {
            let hits = src.lines().filter(|l| l.contains(&old) && !l.contains("let old")).count();
            assert_eq!(hits, 0, "{file} still says {old:?}");
        }
    }

    #[test]
    fn the_keys_line_says_the_roles() {
        assert_eq!(keys_line_of(crate::keymap::SEND_DEFAULT), "Return steers · ⌥Return queues · ⌘Return steers · ⇧⌘Return interrupts");
        assert_eq!(keys_line_of([SendMode::Queue, SendMode::Steer, SendMode::Steer]), "Return queues · ⌥Return steers · ⌘Return steers · ⇧⌘Return interrupts");
        assert_eq!(keys_line_of([SendMode::Steer, SendMode::Queue, SendMode::Interrupt]), "Return steers · ⌥Return queues · ⌘Return interrupts · ⇧⌘Return interrupts");
    }

    #[test]
    fn at_rest_command_return_sends_and_option_return_stays_a_new_line() {
        use crate::keymap::SEND_DEFAULT as D;
        assert_eq!(mode_of(true, false, false, false, D), Some(None));
        assert_eq!(mode_of(false, true, false, false, D), None);
        assert_eq!(mode_of(false, false, false, false, D), None, "plain Return at rest is the composer's own submit");
    }

    #[test]
    fn a_row_shows_the_first_line_of_the_message() {
        assert_eq!(first_line("\n  Check the docs\nthen the tests"), "Check the docs");
        assert_eq!(first_line("   "), "");
    }

    #[test]
    fn the_summary_counts_what_runs() {
        assert_eq!(summary(2, 0, 1), "2 kittens working · 1 command running");
        assert_eq!(summary(1, 0, 0), "1 kitten working");
        assert_eq!(summary(0, 0, 3), "3 commands running");
        // A kitten that waits its turn is not "working": the sentence says how many of each.
        assert_eq!(summary(1, 1, 0), "1 kitten working, 1 waiting its turn");
        assert_eq!(summary(2, 3, 1), "2 kittens working, 3 waiting their turn \u{b7} 1 command running");
        assert_eq!(summary(0, 2, 0), "2 kittens waiting their turn");
    }
}
