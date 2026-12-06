//! Keyboard safety (docs/knowledge/app-shell.md, "Keyboard"): what Stop, a waiting request and the Thread menu act on, and the words
//! a request is named and announced with.
//!
//! The rules: Escape closes, goes back or gives focus back and never loses work (it answers a request only on that request's own
//! card, and stops a run only from an empty composer); ⌘. stops; a request never takes the keyboard from words being typed, and
//! ⌘↩ (Allow once) and ⌘⌫ (Deny) answer it from anywhere in its thread.

use neko_protocol::{Permission, TaskId};

use crate::state::{App, Confirm};

/// The longest a command or path may run in a name before it is cut (at a space, with no "…": a name is read, not drawn).
const NAME_CHARS: usize = 60;

/// What a request acts on, short enough for a name: the command or path's first line, cut at a word.
pub fn target(p: &Permission) -> String {
    let first = p.detail.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    if first.chars().count() <= NAME_CHARS {
        return first.to_owned();
    }
    let cut: String = first.chars().take(NAME_CHARS).collect();
    match cut.rfind(' ') {
        Some(i) if i > NAME_CHARS / 2 => cut[..i].to_owned(),
        _ => cut,
    }
}

/// What a request asks to do, after "asks to": "run cargo test", "edit src/main.rs", "fetch example.com".
pub fn asks_to(p: &Permission) -> String {
    let what = target(p);
    let verb = match p.tool.as_str() {
        "Bash" => Some("run"),
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => Some("edit"),
        "Read" | "NotebookRead" | "Glob" | "Grep" | "LS" => Some("read"),
        "WebFetch" => Some("fetch"),
        "WebSearch" => Some("search for"),
        _ => None,
    };
    match (verb, what.is_empty()) {
        (Some(v), false) => format!("{v} {what}"),
        _ => crate::turn::lower_first(&p.title),
    }
}

/// The names of a request's three answers, saying what each acts on: "Allow cargo test once", "Always allow cargo test", "Deny cargo
/// test". A request with no command or path names its kind instead ("Allow edit files in this folder once").
pub fn answer_names(p: &Permission) -> [String; 3] {
    let what = target(p);
    let what = if p.tool == "Bash" && !what.is_empty() { what } else { asks_to(p) };
    // "Always" names the rule it makes, from the words the daemon made the rule's own (`Permission.always`), never the step's.
    let always = if p.always.is_empty() { format!("Always allow {what}") } else { always_name(p) };
    [format!("Allow {what} once"), always, format!("Deny {what}")]
}

/// What "Always allow" does, said in full: "Always allow cargo and npm commands in this thread". The button's name.
pub fn always_name(p: &Permission) -> String {
    format!("Always allow {} in this thread", p.always)
}

/// The words on the "Always allow" button: the rule in a few words ("Always allow cargo test"). A rule too long for a button
/// ("Always allow these") says the rest on the line under it and in the button's name.
pub fn always_label(p: &Permission) -> String {
    let words = format!("Always allow {}", p.always);
    if words.chars().count() <= ALWAYS_CHARS { words } else { "Always allow these".to_owned() }
}

/// The longest "Always allow ..." a button shows.
const ALWAYS_CHARS: usize = 40;

/// The keys that answer a request from anywhere in its thread, as drawn on its buttons.
pub const ALLOW_KEYS: &str = "⌘↩";
pub const DENY_KEYS: &str = "⌘⌫";

impl App {
    /// The request waiting in the thread in view (the newest), while the thread itself shows.
    pub fn request_in_view(&self) -> Option<Permission> {
        if self.settings_open || self.needs_open || self.rounds_open || self.briefing_open || self.usage_open {
            return None;
        }
        match self.wait_now()?.0 {
            crate::pager::Wait::Request(p) | crate::pager::Wait::Ask(p) | crate::pager::Wait::Draft(p) => Some(p),
            crate::pager::Wait::Question { .. } | crate::pager::Wait::Checks { .. } => None,
        }
    }

    /// The person is typing in the thread's composer: it has the keyboard and words in it.
    pub fn typing_in_composer(&self) -> bool {
        self.open.is_some() && self.reply_box().is_some_and(|r| r.focused && !r.text.trim().is_empty())
    }

    /// What is said when a request appears: who asks to do what, where, and the keys that answer it.
    pub fn request_words(&self, id: &neko_protocol::PermissionId) -> Option<String> {
        let p = self.book()?.permissions.get(id)?;
        let task = self.open_task()?;
        let who = task.subagent_name().unwrap_or_else(|| "The agent".to_owned());
        if let Some(d) = &p.draft {
            return Some(format!("{who} wants to send this in {}: {}. Send or Skip it with its buttons; no key sends it.", task.title, neko_protocol::outbox::lead(&d.input, 80)));
        }
        let keys = if p.destructive { "It cannot be undone: press Allow once or Deny, or Command Delete denies." } else { "Command Return allows once, Command Delete denies." };
        Some(format!("{who} asks to {} in {}. {keys}", asks_to(p), task.title))
    }

    /// The live kittens under a task: its subagents, theirs, and so on, still at work.
    pub fn live_kittens_under(&self, id: &TaskId) -> usize {
        let under = |t: &neko_protocol::Task| {
            let mut up = t.subagent.as_ref().map(|o| o.parent.clone());
            while let Some(p) = up {
                if &p == id {
                    return true;
                }
                up = self.tasks.iter().find(|x| x.id == p).and_then(|x| x.subagent.as_ref().map(|o| o.parent.clone()));
            }
            false
        };
        self.tasks.iter().filter(|t| t.is_live_subagent() && under(t)).count()
    }

    /// Thread ▸ Stop (⌘., Escape in an empty composer, the composer's Stop): the thread in view stops, after a question when its
    /// kittens would stop with it. A kitten in view stops by itself (its parent carries on).
    pub fn ask_stop(&mut self) {
        // ⌘. in the question itself is Cancel, as in every Mac dialog.
        if matches!(self.confirm, Some(Confirm::StopWithKittens { .. })) {
            self.confirm = None;
            return;
        }
        let Some(id) = self.open.clone() else { return };
        if !self.open_is_working() {
            return;
        }
        let kittens = self.live_kittens_under(&id);
        if kittens > 0 {
            self.confirm = Some(Confirm::StopWithKittens { task: id, kittens });
        } else {
            self.stop();
        }
    }

    /// Thread ▸ Archive (⌃⌘A): archive the thread in view, or restore it.
    pub fn toggle_archive(&mut self, id: &TaskId) {
        let on = !self.tasks.iter().any(|t| &t.id == id && t.archived);
        self.archive_thread(id, on);
    }

    /// Thread ▸ Mark as Unread (⇧⌘U), or as read when it is unread.
    pub fn toggle_unread(&mut self, id: &TaskId) {
        if self.tasks.iter().any(|t| &t.id == id && t.unread()) {
            self.mark_read(id);
        } else {
            self.mark_unread(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neko_protocol::{PermissionId, PermissionState, RunId};

    fn perm(tool: &str, title: &str, detail: &str) -> Permission {
        Permission { id: PermissionId("p".into()), task: TaskId("t".into()), run: RunId("r".into()), tool: tool.into(), title: title.into(), why: String::new(), detail: detail.into(), destructive: false, state: PermissionState::Pending, asked_ms: 0, answered_ms: None, always: String::new(), never: String::new(), removed: false, person: None, draft: None }
    }

    #[test]
    fn a_request_is_named_by_what_it_acts_on() {
        let p = perm("Bash", "Run a command", "cargo test");
        assert_eq!(asks_to(&p), "run cargo test");
        assert_eq!(answer_names(&p), ["Allow cargo test once", "Always allow cargo test", "Deny cargo test"]);
        let e = perm("Edit", "Edit a file", "src/main.rs");
        assert_eq!(asks_to(&e), "edit src/main.rs");
        assert_eq!(answer_names(&e)[0], "Allow edit src/main.rs once");
        let long = perm("Bash", "Run a command", &format!("{}\nsecond line", "cargo test --workspace --all-targets --release -- --nocapture --test-threads 1"));
        let t = target(&long);
        assert!(t.chars().count() <= NAME_CHARS && !t.contains('…') && !t.contains("second"), "{t}");
        assert_eq!(asks_to(&perm("Task", "Start a subagent", "")), "start a subagent");
    }

    #[test]
    fn always_names_the_rule_it_makes() {
        let mut p = perm("Bash", "Run a command", "npm test && npm run lint");
        p.always = "npm commands".into();
        assert_eq!(answer_names(&p)[1], "Always allow npm commands in this thread");
        assert_eq!(always_label(&p), "Always allow npm commands");
        p.always = "npm, cargo, make, docker and kubectl commands".into();
        assert_eq!(always_label(&p), "Always allow these");
        assert_eq!(answer_names(&p)[1], "Always allow npm, cargo, make, docker and kubectl commands in this thread", "the name keeps the whole list");
        let mut e = perm("Edit", "Edit a file", "src/main.rs");
        e.always = "edits in this folder".into();
        assert_eq!(always_label(&e), "Always allow edits in this folder");
    }
}
