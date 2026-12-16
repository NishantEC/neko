//! Mac notifications for "Needs you" (docs/knowledge/needs-you.md), as data first: which notification a change would post, with
//! which actions, and when one is taken back. Posting goes through a [`Poster`]: the real window hands in [`System`] (Rune's
//! `rune-notify`, `UNUserNotificationCenter`); everything else, tests and pictures included, keeps the [`Recorder`], so nothing
//! here ever reaches the system unless the real app is running.
//!
//! - One notification per task at a time (its id is the task's): a newer one for the same task replaces it, which is the closest
//!   `rune-notify` comes to grouping by task (it cannot set a thread identifier).
//! - Never more than one per item: an item is posted once, the first time it is seen, and never again.
//! - Taken back when its item leaves the list (answered here, in the task, or by a notification), and when the person opens the
//!   task.
//! - Posted only when it would not be noise: the app is not in front, or the person is looking at another task (the Needs you list
//!   shows every item, so it counts as looking).
//! - The morning briefing is one more notification (`neko.briefing`, title "Your briefing: 3 finished, 1 needs you"), posted when the
//!   daemon says it is the morning and the window has news, unless the person has the Briefing open in front. Its click opens
//!   `neko://briefing`; opening the page takes it back.
//! - A permission request carries Allow once (first), Always allow and Deny; a destructive one carries none and only opens the
//!   task. A question carries a reply field. A failure only opens the task.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use neko_protocol::{Decision, Need, NeedsItem, PermissionId, RunId, TaskId};

/// The actions' ids, as a click hands them back.
pub const ALLOW_ONCE: &str = "allow_once";
pub const ALWAYS_ALLOW: &str = "always_allow";
pub const DENY: &str = "deny";
pub const REPLY: &str = "reply";

/// The longest a notification's body is, in characters.
pub const BODY_CHARS: usize = 140;

/// The three switches on Settings ▸ Notifications, all on until the person turns one off. Kept in the app's prefs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Switches {
    /// A notification when a task starts needing the person.
    pub needs: bool,
    /// A notification when a run finishes.
    pub finished: bool,
    /// The count on the Dock icon.
    pub badge: bool,
}

impl Default for Switches {
    fn default() -> Self {
        Switches { needs: true, finished: true, badge: true }
    }
}

/// The prefs key the switches are kept under.
pub const SWITCHES_KEY: &str = "notifications";

/// Whether the Mac lets Neko post, as the system says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Allowed {
    /// Not read yet.
    #[default]
    Unknown,
    /// The person has not been asked: Neko asks the first time it would post.
    NotAsked,
    Granted,
    /// Turned off in System Settings.
    Denied,
    /// This copy cannot post at all: it is not running as an app bundle (`cargo run`, a test, a picture).
    Unavailable,
}

impl Allowed {
    fn code(self) -> u8 {
        match self {
            Allowed::Unknown => 0,
            Allowed::NotAsked => 1,
            Allowed::Granted => 2,
            Allowed::Denied => 3,
            Allowed::Unavailable => 4,
        }
    }

    pub fn from_code(c: u8) -> Allowed {
        match c {
            1 => Allowed::NotAsked,
            2 => Allowed::Granted,
            3 => Allowed::Denied,
            4 => Allowed::Unavailable,
            _ => Allowed::Unknown,
        }
    }
}

/// A button on a notification, or its reply field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Button {
    Action { id: &'static str, label: &'static str },
    Reply { id: &'static str, placeholder: &'static str, label: &'static str },
}

/// One notification, as data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// Posting another with the same id replaces it: one per task.
    pub id: String,
    pub title: String,
    pub body: String,
    /// What a click hands back: the task, the item, the link, and what an action needs.
    pub info: Vec<(String, String)>,
    pub buttons: Vec<Button>,
}

impl Note {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.info.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// Where notifications go.
pub trait Poster {
    fn post(&self, n: &Note);
    fn withdraw(&self, ids: &[String]);
}

/// What a [`Recorder`] saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Post(Note),
    Withdraw(Vec<String>),
}

/// The poster tests and pictures use: it keeps what would have been posted, and posts nothing.
#[derive(Clone, Default)]
pub struct Recorder(pub Rc<RefCell<Vec<Sent>>>);

impl Recorder {
    /// What was sent since the last look.
    pub fn take(&self) -> Vec<Sent> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

impl Poster for Recorder {
    fn post(&self, n: &Note) {
        self.0.borrow_mut().push(Sent::Post(n.clone()));
    }
    fn withdraw(&self, ids: &[String]) {
        self.0.borrow_mut().push(Sent::Withdraw(ids.to_vec()));
    }
}

/// With `NEKO_NOTIFY_LOG` naming a file, each notification posted or taken back, and each Dock badge count, is appended to it as
/// one JSON line, so the QA rig can check what a real window did without reading the system's notifications (docs/knowledge/qa.md).
pub fn log_event(event: serde_json::Value) {
    use std::io::Write;
    let Some(path) = std::env::var_os("NEKO_NOTIFY_LOG").filter(|p| !p.is_empty()) else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{event}");
    }
}

/// The real thing: Rune's `rune-notify`. The first post asks the person for permission (the system does, once); a post while it is
/// refused is dropped by the system. Silent: no sound is set, so the system's own rules (Focus among them) apply untouched.
pub struct System;

impl Poster for System {
    fn post(&self, n: &Note) {
        let mut r = rune_notify::Notification::new(n.id.clone(), n.title.clone()).body(n.body.clone());
        for (k, v) in &n.info {
            r = r.info(k.clone(), v.clone());
        }
        for b in &n.buttons {
            r = match b {
                Button::Action { id, label } => r.action(*id, *label),
                Button::Reply { id, placeholder, label } => r.reply(*id, *placeholder, *label),
            };
        }
        let posted = rune_notify::post(&r);
        let buttons: Vec<String> = n
            .buttons
            .iter()
            .map(|b| match b {
                Button::Action { label, .. } => (*label).to_owned(),
                Button::Reply { label, .. } => format!("reply: {label}"),
            })
            .collect();
        log_event(serde_json::json!({"post": n.id, "title": n.title, "body": n.body, "buttons": buttons, "posted": posted}));
    }
    fn withdraw(&self, ids: &[String]) {
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        rune_notify::remove(&ids);
        log_event(serde_json::json!({"withdraw": ids}));
    }
}

/// Where the person is when something would be posted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Here {
    /// Neko is the frontmost app with its window focused.
    pub front: bool,
    /// The task in view, if one is.
    pub task: Option<TaskId>,
    /// The Needs you list is in view.
    pub needs_view: bool,
    /// The Briefing is in view.
    pub briefing_view: bool,
}

/// What a task's notification is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Shown {
    Item(String),
    /// "Done", or "That was already answered": nothing to take back but on opening the task.
    Said,
}

/// The notification model. It decides; its [`Poster`] posts.
pub struct Notifier {
    pub switches: Switches,
    poster: Box<dyn Poster>,
    /// Each task's notification now in Notification Center, and what it is for.
    posted: HashMap<TaskId, Shown>,
    /// Every item already posted (or already there when the app first heard the list): never posted again.
    notified: HashSet<String>,
    /// The first list has been heard (what was waiting before the app started is not news).
    heard: bool,
    /// The morning briefing's notification is in Notification Center.
    briefing_posted: bool,
    /// The cats (or threads) whose drafts in Needs you have had their one notification: a batch of drafts is one banner, not one for
    /// each (docs/knowledge/outbox.md). It ends when none of that cat's drafts waits any more.
    draft_batches: HashSet<String>,
}

impl Default for Notifier {
    fn default() -> Self {
        Notifier::new(Box::new(Recorder::default()))
    }
}

/// A task's notification id. A plugin's card has no task: it is kept under `plugin:<id>` ([`key_of`]) and its id is
/// `neko.plugin.<id>`.
pub fn note_id(task: &TaskId) -> String {
    match task.0.strip_prefix(PLUGIN_KEY) {
        Some(plugin) => format!("neko.plugin.{plugin}"),
        None => format!("neko.task.{}", task.0),
    }
}

const PLUGIN_KEY: &str = "plugin:";

/// What an item's notification is kept under: its task, or for a plugin (which has none) its own id.
pub fn key_of(item: &NeedsItem) -> TaskId {
    if item.task.0.is_empty() { TaskId(item.id.clone()) } else { item.task.clone() }
}

/// The id of Settings' test notification.
pub const TEST_ID: &str = "neko.test";

impl Notifier {
    pub fn new(poster: Box<dyn Poster>) -> Notifier {
        Notifier { switches: Switches::default(), poster, posted: HashMap::new(), notified: HashSet::new(), heard: false, briefing_posted: false, draft_batches: HashSet::new() }
    }

    /// The daemon's list, as it is now, every item worded as a plain thread's. See [`Notifier::needs_with`].
    pub fn needs(&mut self, items: &[NeedsItem], here: &Here) {
        self.needs_with(items, here, &|_| Whose::Thread);
    }

    /// The daemon's list, as it is now. Takes back the notifications whose item is gone, and posts one for each item never seen
    /// before (oldest first), unless the switch is off or the person is already looking. `whose` says whose thread each item is in,
    /// for its words ([`note_for`]).
    pub fn needs_with(&mut self, items: &[NeedsItem], here: &Here, whose: &dyn Fn(&NeedsItem) -> Whose) {
        let live: HashSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
        let mut gone: Vec<TaskId> = self.posted.iter().filter(|(_, s)| matches!(s, Shown::Item(i) if !live.contains(i.as_str()))).map(|(t, _)| t.clone()).collect();
        gone.sort();
        if !gone.is_empty() {
            for t in &gone {
                self.posted.remove(t);
            }
            self.poster.withdraw(&gone.iter().map(note_id).collect::<Vec<_>>());
        }
        // A batch of drafts ends when its cat has none waiting.
        let waiting: HashSet<String> = items.iter().filter(|i| is_draft(i)).map(batch_of).collect();
        self.draft_batches.retain(|b| waiting.contains(b));
        if !std::mem::replace(&mut self.heard, true) {
            self.notified.extend(items.iter().map(|i| i.id.clone()));
            self.draft_batches.extend(waiting);
            return;
        }
        for item in items {
            if !self.notified.insert(item.id.clone()) {
                continue;
            }
            // A suggestion (a cat an agent suggested) waits in the list and never posts.
            if item.is_low() {
                continue;
            }
            // The next draft of a batch that was already told about is not told again.
            if is_draft(item) && self.draft_batches.contains(&batch_of(item)) {
                continue;
            }
            let plugin = matches!(item.need, Need::Plugin { .. });
            // A plugin's card belongs to no task. The person who just added it, or changed its folder, with Neko in front, is looking
            // at where it can be approved: only an app in the background is worth a banner.
            let worth = if plugin { !here.front } else { wanted(here, &item.task, true) };
            if !self.switches.needs || !worth {
                continue;
            }
            if is_draft(item) {
                self.draft_batches.insert(batch_of(item));
            }
            self.poster.post(&note_for(item, &whose(item)));
            self.posted.insert(key_of(item), Shown::Item(item.id.clone()));
        }
    }

    /// A run finished with nothing asked: "Done" and the first line of its answer.
    pub fn finished(&mut self, task: &TaskId, title: &str, answer: Option<&str>, here: &Here) {
        if !self.switches.finished || !wanted(here, task, false) {
            return;
        }
        self.poster.post(&done_note(task, title, answer));
        self.posted.insert(task.clone(), Shown::Said);
    }

    /// The person opened the task: its notification has done its work.
    pub fn opened(&mut self, task: &TaskId) {
        if self.posted.remove(task).is_some() {
            self.poster.withdraw(&[note_id(task)]);
        }
    }

    /// An action or reply from a notification came too late: says so plainly, in the task's notification.
    pub fn stale(&mut self, task: &TaskId, title: &str) {
        self.poster.post(&Note { id: note_id(task), title: title.to_owned(), body: "That was already answered.".into(), info: link_info(task, None), buttons: Vec::new() });
        self.posted.insert(task.clone(), Shown::Said);
    }

    /// The morning: "Your briefing: 3 finished, 1 needs you", unless the person is looking at the Briefing already.
    pub fn briefing(&mut self, counts: &neko_protocol::BriefingCounts, body: &str, here: &Here) {
        if !counts.news || (here.front && here.briefing_view) {
            return;
        }
        self.poster.post(&briefing_note(counts, body));
        self.briefing_posted = true;
    }

    /// The person opened the Briefing (or marked it read): its notification has done its work.
    pub fn briefing_opened(&mut self) {
        if std::mem::take(&mut self.briefing_posted) {
            self.poster.withdraw(&[BRIEFING_NOTE.to_owned()]);
        }
    }

    /// Settings' "Send a test notification": shaped like a finished thread's (the Mac adds "Neko" above the title).
    pub fn test(&mut self) {
        self.poster.post(&Note { id: TEST_ID.into(), title: "Test".into(), body: "This is how a finished thread will tell you.".into(), info: Vec::new(), buttons: Vec::new() });
    }

    /// Whether a notification for `task` is in Notification Center now.
    pub fn showing(&self, task: &TaskId) -> bool {
        self.posted.contains_key(task)
    }
}

/// Whether a notification about `task` is worth posting: the app is not in front, or the person looks at something else (the
/// Needs you list counts as looking at every item).
pub fn wanted(here: &Here, task: &TaskId, item: bool) -> bool {
    !here.front || (here.task.as_ref() != Some(task) && !(item && here.needs_view))
}

fn link_info(task: &TaskId, item: Option<&str>) -> Vec<(String, String)> {
    let mut info = vec![("task".to_owned(), task.0.clone()), ("url".to_owned(), crate::deeplink::url(task))];
    if let Some(i) = item {
        info.push(("item".to_owned(), i.to_owned()));
    }
    info
}

/// The morning briefing's notification id.
pub const BRIEFING_NOTE: &str = "neko.briefing";

/// The morning's notification: the counts in its title, one line of what is first in its body; a click opens `neko://briefing`.
pub fn briefing_note(counts: &neko_protocol::BriefingCounts, body: &str) -> Note {
    Note {
        id: BRIEFING_NOTE.into(),
        title: format!("Your briefing: {}", counts.headline()),
        body: short(body, BODY_CHARS),
        info: vec![("briefing".to_owned(), "1".to_owned()), ("url".to_owned(), crate::deeplink::BRIEFING_URL.to_owned())],
        buttons: Vec::new(),
    }
}

/// One line, spaces collapsed, cut at a word to `max` characters.
pub fn short(s: &str, max: usize) -> String {
    let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let cut: String = line.chars().take(max.saturating_sub(1)).collect();
    let at = cut.rfind(' ').filter(|&i| i > max / 2).unwrap_or(cut.len());
    format!("{}…", cut[..at].trim_end())
}

/// Whose thread a notification is about, for its words (docs/knowledge/needs-you.md, "Notifications"): a cat is named only where the
/// cat is the one who speaks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Whose {
    /// A thread of the person's: its title, no cat.
    #[default]
    Thread,
    /// A Cattain's own thread (the cat's name): its question reads "miso asks", the one notification that names a cat.
    Cattain(String),
    /// A thread in a Cattain's crew (the Cattain's name): "Fix login (miso's crew)".
    Crew(String),
}

/// A thread's title as a notification says it: "Fix login", or "Fix login (miso's crew)" for a crew thread.
pub fn titled(title: &str, whose: &Whose) -> String {
    match whose {
        Whose::Crew(name) => format!("{title} ({name}'s clowder)"),
        _ => title.to_owned(),
    }
}

/// What an item wants, in the words every surface uses for it ([`neko_protocol::status::need_leader`]: "Wants to run cargo test",
/// "Kitten 1 wants to edit a file", "Stopped unexpectedly"), and what it is about when the leader does not say so (a long command).
pub fn wants_words(item: &NeedsItem) -> String {
    let lead = neko_protocol::status::need_leader(item);
    match &item.need {
        Need::Permission { permission: p } if !p.detail.is_empty() && !lead.contains(&p.detail) => format!("{lead}: {}", p.detail),
        _ => lead,
    }
}

/// The notification for an item: the thread's title ("Fix login (miso's crew)" in a crew), then "Needs you: …" with what is asked in
/// short, and its actions. No cat is named (docs/knowledge/needs-you.md): the thread is the person's, whoever its agent is. The one
/// exception is a Cattain asking in its own thread (its `ask_person`, a turn that ended asking, or its own request): "miso asks", then
/// what it asks.
pub fn note_for(item: &NeedsItem, whose: &Whose) -> Note {
    let mut info = if item.task.0.is_empty() { vec![("item".to_owned(), item.id.clone())] } else { link_info(&item.task, Some(&item.id)) };
    let (body, buttons) = match &item.need {
        // A draft is sent in Neko's own window, by the person's press on Send: the banner only opens it, and says how many wait.
        Need::Permission { permission: p } if p.draft.is_some() => {
            info.push(("permission".into(), p.id.0.clone()));
            info.push(("draft".into(), "1".into()));
            (short(&draft_words(item, p), BODY_CHARS), Vec::new())
        }
        Need::Permission { permission: p } => {
            info.push(("permission".into(), p.id.0.clone()));
            // A subagent's request says which one asks: "Kitten 1 wants to edit a file".
            let body = short(&format!("Needs you: {}", wants_words(item)), BODY_CHARS);
            if p.destructive {
                // The destructive form has no default and never confirms from a banner: the notification only opens the task.
                info.push(("destructive".into(), "1".into()));
                (body, Vec::new())
            } else if p.always.is_empty() {
                // No "always" covers it (a command line Neko cannot see all of): once or no.
                (body, vec![Button::Action { id: ALLOW_ONCE, label: "Allow once" }, Button::Action { id: DENY, label: "Deny" }])
            } else {
                // The banner's buttons have fixed titles (rune-notify registers a category's actions once, with `&'static str` titles), so
                // the rule "Always allow" would make is said in the body instead.
                let body = short(&format!("Needs you: {} \u{b7} Always allow means {}", wants_words(item), p.always), BODY_CHARS);
                let b = vec![
                    Button::Action { id: ALLOW_ONCE, label: "Allow once" },
                    Button::Action { id: ALWAYS_ALLOW, label: "Always allow" },
                    Button::Action { id: DENY, label: "Deny" },
                ];
                (body, b)
            }
        }
        Need::Question { run, question, kitten, via, .. } => {
            info.push(("run".into(), run.0.clone()));
            let from = kitten.as_deref().map(|k| format!("{}: ", crate::subagents::question_says(Some(k), via))).unwrap_or_default();
            (short(&format!("Needs you: {from}{question}"), BODY_CHARS), vec![Button::Reply { id: REPLY, placeholder: "Your answer", label: "Send" }])
        }
        // A run that ended badly waits in Needs you, so the thread's word is "Needs you" here as on every other surface.
        Need::Failure { .. } => (short(&format!("Needs you: {}", wants_words(item)), BODY_CHARS), Vec::new()),
        // Approving a plugin is never done from a banner: the notification only opens the list.
        Need::Plugin { ask } => {
            info.push(("plugin".into(), ask.plugin.clone()));
            (short(&crate::plugins::note_words(ask), BODY_CHARS), Vec::new())
        }
        // A Cattain's change to its own rules is read whole before it is applied: the notification only opens it.
        Need::Proposal { .. } => (short(&format!("Needs you: {}", wants_words(item)), BODY_CHARS), Vec::new()),
        // The merge is the person's to settle in the thread: the notification only opens it.
        Need::MergeConflict { kitten, files, .. } => (short(&format!("Needs you: {}: {}", crate::land_view::conflict_words(kitten, files.len()), files.join(", ")), BODY_CHARS), Vec::new()),
        // Starting kittens and signing in are the person's to do in Neko or in Terminal: the notification only opens it.
        Need::Drafts { .. } | Need::Account { .. } | Need::Limit { .. } => (short(&format!("Needs you: {}", wants_words(item)), BODY_CHARS), Vec::new()),
        // A suggestion is never posted (`NeedsItem::is_low`); the arm only keeps the match whole.
        Need::CatSuggestion { name, purpose, .. } => (short(&format!("Claude suggests a cat: {name} \u{b7} {purpose}"), BODY_CHARS), Vec::new()),
    };
    // A Cattain's own question or request is the Cattain asking the person: its name asks, and what it asks is the whole body. (A
    // kitten's request in its thread stays the thread's: the kitten asks, not the Cattain.)
    let asks = matches!(item.need, Need::Question { .. } | Need::Proposal { .. }) || matches!(item.need, Need::Permission { .. }) && item.subagent.is_none();
    let (title, body) = match whose {
        Whose::Cattain(name) if asks => (format!("{name} asks"), body.strip_prefix("Needs you: ").map(str::to_owned).unwrap_or(body)),
        _ => (titled(&item.title, whose), body),
    };
    Note { id: note_id(&key_of(item)), title, body, info, buttons }
}

/// "Done", with the first line of the answer when there is one.
pub fn done_note(task: &TaskId, title: &str, answer: Option<&str>) -> Note {
    let body = match answer.and_then(first_line) {
        Some(a) => short(&format!("Done: {a}"), BODY_CHARS),
        None => "Done".to_owned(),
    };
    Note { id: note_id(task), title: title.to_owned(), body, info: link_info(task, None), buttons: Vec::new() }
}

/// The first line of an answer with words in it, without Markdown's marks.
pub fn first_line(words: &str) -> Option<String> {
    let line = words.lines().map(|l| l.trim().trim_start_matches(['#', '>', '-', '*']).trim()).find(|l| !l.is_empty())?;
    let plain = line.replace("**", "").replace("__", "").replace('`', "");
    Some(plain.trim().to_owned()).filter(|l| !l.is_empty())
}

/// Whether an item is a draft card of the Outbox.
pub fn is_draft(item: &NeedsItem) -> bool {
    matches!(&item.need, Need::Permission { permission } if permission.draft.is_some())
}

/// The batch a draft belongs to: its cat, or (a thread with no cat) its thread.
fn batch_of(item: &NeedsItem) -> String {
    if item.cat.is_empty() { item.task.0.clone() } else { item.cat.clone() }
}

/// A draft's banner: "Needs you: miso has 3 drafts to send", or the words of the one draft.
fn draft_words(item: &NeedsItem, p: &neko_protocol::Permission) -> String {
    let behind = p.draft.as_ref().map_or(0, |d| d.behind);
    let who = if item.cat_name.is_empty() { "Claude".to_owned() } else { item.cat_name.clone() };
    if behind > 0 {
        return format!("Needs you: {who} has {} drafts to send", behind + 1);
    }
    format!("Needs you: {}", wants_words(item))
}

/// What a click on a notification asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClickDo {
    /// Open Neko at the task (a click on the notification itself).
    Open(TaskId),
    /// An action on a permission request: the same answer the app's own control sends.
    Answer { task: TaskId, permission: PermissionId, decision: Decision },
    /// Words typed in a question's reply field: the same follow-up the app's reply box sends.
    Reply { task: TaskId, run: RunId, words: String },
    /// Open Neko at the Briefing (a click on the morning notification).
    OpenBriefing,
    /// Open Neko at the Needs you list, on the plugin card of this item (a click on a plugin's notification).
    OpenNeeds(String),
    /// Not one of Neko's.
    Nothing,
}

/// Reads a click: its action (None for the notification itself), the words typed, and its info. Anything odd opens the task at
/// most; an action never answers a destructive request.
pub fn read_click(action: Option<&str>, typed: Option<&str>, info: &[(String, String)]) -> ClickDo {
    let get = |k: &str| info.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
    // The morning briefing's notification has no actions: any click on it opens the Briefing.
    if get("briefing") == Some("1") && get("task").is_none() {
        return ClickDo::OpenBriefing;
    }
    // A plugin's notification has no task: a click opens its card in the list, and nothing on it ever approves.
    if get("task").is_none() && get("plugin").is_some() {
        return get("item").map_or(ClickDo::Nothing, |i| ClickDo::OpenNeeds(i.to_owned()));
    }
    let Some(task) = get("task").filter(|t| crate::deeplink::is_task_id(t)).map(|t| TaskId(t.to_owned())) else { return ClickDo::Nothing };
    let open = ClickDo::Open(task.clone());
    match action {
        None => open,
        Some(a @ (ALLOW_ONCE | ALWAYS_ALLOW | DENY)) => {
            let Some(p) = get("permission").filter(|p| !p.is_empty()) else { return open };
            // Nothing a banner does ever sends a draft, or answers a destructive request.
            if get("destructive") == Some("1") || get("draft") == Some("1") {
                return open;
            }
            let decision = match a {
                ALLOW_ONCE => Decision::AllowOnce,
                ALWAYS_ALLOW => Decision::AlwaysAllow,
                _ => Decision::Deny,
            };
            ClickDo::Answer { task, permission: PermissionId(p.to_owned()), decision }
        }
        Some(REPLY) => match (get("run").filter(|r| !r.is_empty()), typed.map(str::trim).filter(|w| !w.is_empty())) {
            (Some(run), Some(words)) => ClickDo::Reply { task, run: RunId(run.to_owned()), words: words.to_owned() },
            _ => open,
        },
        Some(_) => open,
    }
}

/// Asks the system, without asking the person, whether Neko may post, and keeps the answer in `out` (read each frame). Only a
/// bundled app can ask; anything else is [`Allowed::Unavailable`].
pub fn read_allowed(out: std::sync::Arc<std::sync::atomic::AtomicU8>) {
    use std::sync::atomic::Ordering;
    if !rune_notify::available() {
        out.store(Allowed::Unavailable.code(), Ordering::SeqCst);
        return;
    }
    #[cfg(target_os = "macos")]
    mac::read(out);
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod mac {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU8, Ordering};

    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    use super::Allowed;

    /// `getNotificationSettingsWithCompletionHandler:`: reads `authorizationStatus` (0 not determined, 1 denied, 2 authorized, 3
    /// provisional, 4 ephemeral). It never shows anything to the person.
    pub fn read(out: Arc<AtomicU8>) {
        let done = RcBlock::new(move |settings: *mut AnyObject| {
            if settings.is_null() {
                return;
            }
            // SAFETY: the center hands a live UNNotificationSettings; `authorizationStatus` is an NSInteger getter.
            let status: isize = unsafe { msg_send![settings, authorizationStatus] };
            let a = match status {
                0 => Allowed::NotAsked,
                1 => Allowed::Denied,
                _ => Allowed::Granted,
            };
            out.store(a.code(), Ordering::SeqCst);
        });
        // SAFETY: gated on `rune_notify::available()` (a bundled app, where the center exists; rune-notify links the framework);
        // the center copies the block.
        unsafe {
            let center: *mut AnyObject = msg_send![class!(UNUserNotificationCenter), currentNotificationCenter];
            let _: () = msg_send![center, getNotificationSettingsWithCompletionHandler: &*done];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neko_protocol::{FailureKind, Permission, PermissionState};

    const T1: &str = "task_00000000000000000000000001";
    const T2: &str = "task_00000000000000000000000002";

    fn perm(task: &str, destructive: bool) -> NeedsItem {
        let p = Permission {
            id: PermissionId(format!("perm_{task}")),
            task: TaskId(task.into()),
            run: RunId("run_1".into()),
            tool: "Bash".into(),
            title: "Run a command".into(),
            why: "Commands can change anything on this Mac.".into(),
            detail: if destructive { "rm -rf build".into() } else { "cargo test".into() },
            destructive,
            always: if destructive { String::new() } else { "cargo test".into() },
            never: String::new(),
            removed: false,
            state: PermissionState::Pending,
            asked_ms: 1,
            answered_ms: None, person: None, draft: None,
        };
        NeedsItem { id: format!("perm:{}", p.id.0), task: p.task.clone(), workspace: "default".into(), title: "Run the tests".into(), cat: "cat_miso".into(), cat_name: "miso".into(), since_ms: 1, need: Need::Permission { permission: p }, subagent: None }
    }

    fn question(task: &str) -> NeedsItem {
        NeedsItem { id: format!("question:{task}"), task: TaskId(task.into()), workspace: "default".into(), title: "Rename the button".into(), cat: "cat_mochi".into(), cat_name: "mochi".into(), since_ms: 2, need: Need::Question { run: RunId("run_2".into()), question: "Should I rename all four?".into(), kitten: None, via: Vec::new(), unanswered: false, options: vec![] }, subagent: None }
    }

    fn failure(task: &str) -> NeedsItem {
        NeedsItem {
            id: format!("failure:{task}"),
            task: TaskId(task.into()),
            workspace: "default".into(),
            title: "Tidy the folder".into(),
            cat: "cat_tofu".into(),
            cat_name: "tofu".into(),
            since_ms: 3,
            need: Need::Failure { failure: FailureKind::NotSignedIn, text: "Claude Code is not signed in.".into(), next: None, command: Some("claude auth login".into()) }, subagent: None
        }
    }

    fn away() -> Here {
        Here { front: false, task: None, needs_view: false, ..Here::default() }
    }

    fn notifier() -> (Notifier, Recorder) {
        let r = Recorder::default();
        let mut n = Notifier::new(Box::new(r.clone()));
        n.needs(&[], &away());
        (n, r)
    }

    fn posted(sent: &[Sent]) -> Vec<&Note> {
        sent.iter().filter_map(|s| if let Sent::Post(n) = s { Some(n) } else { None }).collect()
    }

    fn drafted(task: &str, id: &str, behind: u32) -> NeedsItem {
        let mut item = perm(task, false);
        if let Need::Permission { permission: p } = &mut item.need {
            p.id = PermissionId(id.into());
            p.always = String::new();
            p.detail = "Hello Asha".into();
            p.title = "Send with acme-outbox: send_message".into();
            p.draft = Some(neko_protocol::outbox::Draft { plugin: "acme-outbox".into(), tool: "send_message".into(), input: serde_json::json!({"text": "Hello Asha"}), expires_ms: None, behind });
        }
        item.id = format!("perm:{id}");
        item
    }

    #[test]
    fn a_batch_of_drafts_is_one_notification_with_no_button_that_sends() {
        let (mut n, r) = notifier();
        n.needs(&[drafted(T1, "perm_d1", 2)], &away());
        let sent = r.take();
        let notes = posted(&sent);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].buttons.is_empty(), "a banner never sends");
        assert!(notes[0].body.contains("miso has 3 drafts to send"), "{}", notes[0].body);
        // The first is answered and the next of the same cat shows: the same batch, no second banner.
        n.needs(&[drafted(T2, "perm_d2", 1)], &away());
        assert!(posted(&r.take()).is_empty());
        // A click on it only opens the thread, even with an allow action that was never offered.
        assert_eq!(read_click(Some(ALLOW_ONCE), None, &notes[0].info), ClickDo::Open(TaskId(T1.into())));
        // When the cat has none left, a new draft is a new batch.
        n.needs(&[], &away());
        n.needs(&[drafted(T1, "perm_d3", 0)], &away());
        assert_eq!(posted(&r.take()).len(), 1);
    }

    #[test]
    fn each_kind_of_item_posts_one_notification_with_its_actions() {
        let (mut n, r) = notifier();
        n.needs(&[perm(T1, false)], &away());
        let sent = r.take();
        let p = posted(&sent);
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].id.as_str(), p[0].title.as_str(), p[0].body.as_str()), ("neko.task.task_00000000000000000000000001", "Run the tests", "Needs you: Wants to run cargo test \u{b7} Always allow means cargo test"));
        assert_eq!(
            p[0].buttons,
            vec![Button::Action { id: ALLOW_ONCE, label: "Allow once" }, Button::Action { id: ALWAYS_ALLOW, label: "Always allow" }, Button::Action { id: DENY, label: "Deny" }],
            "the default first"
        );
        assert_eq!(p[0].get("url"), Some("neko://task/task_00000000000000000000000001"), "a click opens the thread by its link");
        n.needs(&[perm(T1, false)], &away());
        assert!(r.take().is_empty(), "never twice for one item");
        let d = note_for(&perm(T2, true), &Whose::Thread);
        assert!(d.buttons.is_empty(), "a destructive request's notification only opens the thread: {d:?}");
        let q = note_for(&question(T2), &Whose::Thread);
        assert_eq!((q.body.as_str(), &q.buttons[..]), ("Needs you: Should I rename all four?", &[Button::Reply { id: REPLY, placeholder: "Your answer", label: "Send" }][..]));
        let f = note_for(&failure(T2), &Whose::Thread);
        assert_eq!((f.body.as_str(), f.buttons.len()), ("Needs you: Claude Code is not signed in", 0));
        // A kitten's question the agent passed up says whose it is.
        let mut up = question(T2);
        if let Need::Question { kitten, via, .. } = &mut up.need {
            *kitten = Some("1.2".into());
            *via = vec!["1".into()];
        }
        assert_eq!(note_for(&up, &Whose::Thread).body, "Needs you: Kitten 1.2 asks (via Kitten 1 and Claude): Should I rename all four?");
    }

    #[test]
    fn a_cat_is_named_only_when_a_cattain_asks_and_a_crew_thread_says_whose_crew_it_is_in() {
        let miso = Whose::Cattain("miso".into());
        let mut ask = question(T1);
        ask.title = "miso".into();
        if let Need::Question { question, .. } = &mut ask.need {
            *question = "Merge acme#12?".into();
        }
        let n = note_for(&ask, &miso);
        assert_eq!((n.title.as_str(), n.body.as_str()), ("miso asks", "Merge acme#12?"), "the cat tags the person");
        assert_eq!(n.buttons, vec![Button::Reply { id: REPLY, placeholder: "Your answer", label: "Send" }], "answered from the banner as any question");
        // Its own request is the Cattain asking too; a kitten's request in its thread is the kitten's, under the thread's title.
        let own = note_for(&perm(T1, false), &miso);
        assert_eq!((own.title.as_str(), own.body.as_str(), own.buttons.len()), ("miso asks", "Wants to run cargo test \u{b7} Always allow means cargo test", 3));
        let mut kitten = perm(T1, false);
        kitten.subagent = Some("1".into());
        assert_eq!(note_for(&kitten, &miso).title, "Run the tests");
        assert_eq!(note_for(&failure(T1), &miso).body, "Needs you: Claude Code is not signed in");
        let crew = Whose::Crew("miso".into());
        let p = note_for(&perm(T2, false), &crew);
        assert_eq!((p.title.as_str(), p.body.as_str()), ("Run the tests (miso's clowder)", "Needs you: Wants to run cargo test \u{b7} Always allow means cargo test"));
        assert_eq!(note_for(&question(T2), &crew).title, "Rename the button (miso's clowder)");
        assert_eq!(titled("Fix login", &Whose::Thread), "Fix login");
        // The list as the app hands it: each item worded by whose it is, once.
        let (mut nt, r) = notifier();
        nt.needs_with(&[ask.clone(), perm(T2, false)], &away(), &|i| if i.task.0 == T1 { miso.clone() } else { crew.clone() });
        let sent = r.take();
        let titles: Vec<&str> = posted(&sent).iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["miso asks", "Run the tests (miso's clowder)"]);
        nt.needs_with(&[ask], &away(), &|_| Whose::Cattain("miso".into()));
        assert!(posted(&r.take()).is_empty(), "miso's question posts once");
    }

    #[test]
    fn nothing_is_posted_for_what_was_already_waiting_or_where_the_person_looks() {
        let r = Recorder::default();
        let mut n = Notifier::new(Box::new(r.clone()));
        n.needs(&[perm(T1, false)], &away());
        assert!(r.take().is_empty(), "the first list after launch is not news");
        let front_in_task = Here { front: true, task: Some(TaskId(T2.into())), needs_view: false, ..Here::default() };
        n.needs(&[perm(T1, false), question(T2)], &front_in_task);
        assert!(r.take().is_empty(), "the person is in that thread, in front");
        let front_elsewhere = Here { front: true, task: Some(TaskId(T1.into())), needs_view: false, ..Here::default() };
        n.needs(&[perm(T1, false), question(T2), failure("task_00000000000000000000000003")], &front_elsewhere);
        assert_eq!(posted(&r.take()).len(), 1, "in front, but in a different thread");
        let in_list = Here { front: true, task: None, needs_view: true, ..Here::default() };
        n.needs(&[perm(T1, false), question(T2), failure("task_00000000000000000000000003"), failure("task_00000000000000000000000004")], &in_list);
        assert!(r.take().is_empty(), "the Needs you list shows it");
        let home = Here { front: true, task: None, needs_view: false, ..Here::default() };
        n.needs(&[failure("task_00000000000000000000000005")], &home);
        assert_eq!(posted(&r.take()).len(), 1, "Home does not show it");
    }

    #[test]
    fn a_notification_is_taken_back_when_its_item_is_answered_elsewhere_or_the_task_is_opened() {
        let (mut n, r) = notifier();
        n.needs(&[perm(T1, false), question(T2)], &away());
        r.take();
        n.needs(&[question(T2)], &away());
        assert_eq!(r.take(), vec![Sent::Withdraw(vec![note_id(&TaskId(T1.into()))])]);
        n.opened(&TaskId(T2.into()));
        assert_eq!(r.take(), vec![Sent::Withdraw(vec![note_id(&TaskId(T2.into()))])]);
        n.opened(&TaskId(T2.into()));
        assert!(r.take().is_empty(), "nothing to take back twice");
        n.needs(&[], &away());
        assert!(r.take().is_empty(), "already taken back");
    }

    #[test]
    fn the_switches_hold() {
        let (mut n, r) = notifier();
        n.switches.needs = false;
        n.needs(&[perm(T1, false)], &away());
        assert!(r.take().is_empty(), "needs off");
        n.finished(&TaskId(T2.into()), "Draft the notes", Some("I drafted them.\n\nMore."), &away());
        assert_eq!(posted(&r.take())[0].body, "Done: I drafted them.");
        n.switches.finished = false;
        n.finished(&TaskId(T2.into()), "Draft the notes", None, &away());
        assert!(r.take().is_empty(), "finished off");
        n.switches.needs = true;
        n.needs(&[perm(T1, false)], &away());
        assert!(r.take().is_empty(), "an item seen while the switch was off is not posted later");
        assert_eq!(Switches::default(), Switches { needs: true, finished: true, badge: true }, "all on by default");
    }

    #[test]
    fn a_finished_run_says_done_with_its_first_line_unless_the_person_is_in_that_task() {
        let (mut n, r) = notifier();
        let here = Here { front: true, task: Some(TaskId(T1.into())), needs_view: true, ..Here::default() };
        n.finished(&TaskId(T1.into()), "Draft the notes", Some("Done."), &here);
        assert!(r.take().is_empty(), "the person is looking at it");
        n.finished(&TaskId(T2.into()), "Draft the notes", Some("## I renamed **the button**\n\n- and more"), &here);
        let sent = r.take();
        assert_eq!(posted(&sent)[0].body, "Done: I renamed the button", "the list shows needs only, so a finished thread is news");
        assert_eq!(done_note(&TaskId(T2.into()), "x", None).body, "Done");
        assert_eq!(first_line("\n\n  \n- `cargo test` passes"), Some("cargo test passes".into()));
    }

    #[test]
    fn a_click_is_read_strictly() {
        let n = note_for(&perm(T1, false), &Whose::Thread);
        assert_eq!(read_click(None, None, &n.info), ClickDo::Open(TaskId(T1.into())));
        assert_eq!(read_click(Some(ALWAYS_ALLOW), None, &n.info), ClickDo::Answer { task: TaskId(T1.into()), permission: PermissionId(format!("perm_{T1}")), decision: Decision::AlwaysAllow });
        assert_eq!(read_click(Some(DENY), None, &n.info), ClickDo::Answer { task: TaskId(T1.into()), permission: PermissionId(format!("perm_{T1}")), decision: Decision::Deny });
        let d = note_for(&perm(T1, true), &Whose::Thread);
        assert_eq!(read_click(Some(ALLOW_ONCE), None, &d.info), ClickDo::Open(TaskId(T1.into())), "never confirms a destructive step");
        let q = note_for(&question(T2), &Whose::Thread);
        assert_eq!(read_click(Some(REPLY), Some("  All four. "), &q.info), ClickDo::Reply { task: TaskId(T2.into()), run: RunId("run_2".into()), words: "All four.".into() });
        assert_eq!(read_click(Some(REPLY), Some("  "), &q.info), ClickDo::Open(TaskId(T2.into())), "nothing typed: open the thread");
        assert_eq!(read_click(None, None, &[("task".into(), "../etc".into())]), ClickDo::Nothing);
        assert_eq!(read_click(Some("unknown"), None, &q.info), ClickDo::Open(TaskId(T2.into())));
    }

    #[test]
    fn stale_answers_say_so_plainly() {
        let (mut n, r) = notifier();
        n.stale(&TaskId(T1.into()), "Run the tests");
        let sent = r.take();
        let p = posted(&sent);
        assert_eq!((p[0].id.as_str(), p[0].body.as_str()), ("neko.task.task_00000000000000000000000001", "That was already answered."));
        assert!(n.showing(&TaskId(T1.into())));
    }

    #[test]
    fn the_morning_briefing_is_one_notification_with_the_counts_and_its_own_click() {
        let (mut n, r) = notifier();
        let counts = neko_protocol::BriefingCounts { needs_you: 1, finished: 3, news: true, ..Default::default() };
        n.briefing(&counts, "mochi asks: Run a command: cargo test", &away());
        let sent = r.take();
        let p = posted(&sent);
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].id.as_str(), p[0].title.as_str(), p[0].body.as_str()), ("neko.briefing", "Your briefing: 3 finished, 1 needs you", "mochi asks: Run a command: cargo test"));
        assert!(p[0].buttons.is_empty(), "no actions: a click opens the Briefing");
        assert_eq!(read_click(None, None, &p[0].info), ClickDo::OpenBriefing);
        assert!(p[0].info.contains(&("url".to_owned(), "neko://briefing".to_owned())));
        // Opening the Briefing takes it back, once.
        n.briefing_opened();
        assert_eq!(r.take(), vec![Sent::Withdraw(vec!["neko.briefing".to_owned()])]);
        n.briefing_opened();
        assert!(r.take().is_empty(), "nothing left to take back");
    }

    #[test]
    fn the_morning_briefing_stays_quiet_when_there_is_no_news_or_the_person_is_reading_it() {
        let (mut n, r) = notifier();
        let counts = neko_protocol::BriefingCounts { finished: 1, news: true, ..Default::default() };
        n.briefing(&neko_protocol::BriefingCounts { news: false, ..counts }, "", &away());
        n.briefing(&counts, "", &Here { front: true, briefing_view: true, ..Here::default() });
        assert!(r.take().is_empty());
        n.briefing(&counts, "", &Here { front: true, task: None, needs_view: false, briefing_view: false });
        assert_eq!(posted(&r.take()).len(), 1, "in front on another page is worth one");
    }

    #[test]
    fn bodies_are_short() {
        let s = short(&"word ".repeat(100), BODY_CHARS);
        assert!(s.chars().count() <= BODY_CHARS && s.ends_with('…'), "{s}");
        assert_eq!(short("a\n  b", 10), "a b");
    }
}
