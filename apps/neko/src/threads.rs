//! The words and the order of the sidebar's threads (docs/knowledge/threads.md): how a thread's age reads, which line goes under its
//! title, how rows are ordered inside a group, and how the groups are made. No drawing here, so each rule is a plain test.

use neko_protocol::{NeedsItem, Task, TaskId, ThreadStatus, Workspace};

use crate::state::{App, SECTION_ROWS};

/// How the Threads section is grouped (View ▸ Group by).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    /// One group per project, No project last.
    #[default]
    Project,
    /// One list by last activity.
    None,
}

impl Grouping {
    /// The word kept in the prefs.
    pub fn key(self) -> &'static str {
        match self {
            Grouping::Project => "project",
            Grouping::None => "none",
        }
    }

    pub fn from_key(k: &str) -> Grouping {
        if k == "none" { Grouping::None } else { Grouping::Project }
    }
}

/// One group of the Threads section: a project (its id is the workspace's) or, ungrouped, the one list.
pub struct Group<'a> {
    /// The workspace's id, or [`ALL`] (or [`PINNED`], [`ARCHIVED`]).
    pub id: String,
    pub name: String,
    pub workspace: Option<&'a Workspace>,
    /// The threads that are in the list: not pinned (those are in Pinned), not settled, not archived.
    pub threads: Vec<&'a Task>,
    /// The ones the person settled or a week put away: in the group's Settled fold.
    pub settled: Vec<&'a Task>,
}

/// The id of the one list when the section is not grouped.
pub const ALL: &str = "all";
/// The id of the Pinned group, the first of the Threads (any project).
pub const PINNED: &str = "pinned";
/// The id of the Archived fold View ▸ Show archived adds at the end of the Threads.
pub const ARCHIVED: &str = "archived";
/// The id of the Snoozed fold, which is there while any thread is snoozed.
pub const SNOOZED: &str = "snoozed";

/// What a thread's second line says, and in which ink.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// "Needs you · Run cargo test", amber.
    NeedsYou(String),
    /// "Failed · Claude Code is not signed in.", red.
    Failed(String),
    /// "Stopped · You stopped it.", "Waiting · Napping until 18:00", the agent's last line, or a plain word for a thread that has said
    /// nothing yet, in the second ink.
    Quiet(String),
}

impl Line {
    /// The line as it is drawn and read.
    pub fn spoken(&self) -> String {
        self.words().to_owned()
    }

    pub fn words(&self) -> &str {
        match self {
            Line::NeedsYou(w) | Line::Failed(w) | Line::Quiet(w) => w,
        }
    }
}

/// What a request or question says in a few words, after "Needs you · " ([`neko_protocol::status::need_reason`]: one source).
pub fn need_words(item: &NeedsItem) -> String {
    neko_protocol::status::need_reason(item)
}

/// What a thread rests on, after "Waiting · ": the words of [`App::thread_line`] without their own "Waiting" ("Waiting on Kitten 1" is
/// read "On Kitten 1"; "Napping until 18:00" and "2 kittens working" stand as they are).
pub fn waiting_reason(line: &str) -> String {
    let rest = line.strip_prefix("Waiting ").unwrap_or(line);
    let mut c = rest.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The thread's state ([`neko_protocol::status::describe`]: the one function every surface calls). `waiting` is what it rests on, from
/// [`App::thread_line`]; it is passed on only while the thread rests.
pub fn described(task: &Task, need: Option<&NeedsItem>, waiting: Option<&str>) -> neko_protocol::status::Described {
    let rest = waiting.filter(|_| task.thread_status == ThreadStatus::Waiting || task.status == neko_protocol::TaskStatus::Waiting).map(waiting_reason);
    neko_protocol::status::describe(task, need, rest.as_deref())
}

/// The line under a thread's title: its state in words when it has one that needs saying (Needs you, Failed, Stopped, Interrupted,
/// Waiting: `describe`, "Failed · Claude Code is not signed in."), else what its kittens do ("2 kittens working": `subagents`, from
/// [`App::thread_line`]), then the agent's latest line. A thread that has said nothing yet says what it is.
pub fn second_line(task: &Task, need: Option<&NeedsItem>, subagents: Option<&str>) -> Line {
    use neko_protocol::status::State;
    let d = described(task, need, subagents);
    match d.state {
        State::NeedsYou => return Line::NeedsYou(d.line()),
        State::Failed if task.neko_acted && !task.latest_line.is_empty() => return Line::Quiet(task.latest_line.clone()),
        State::Failed => return Line::Failed(d.line()),
        State::Stopped | State::Interrupted if task.neko_acted && !task.latest_line.is_empty() => return Line::Quiet(task.latest_line.clone()),
        State::Stopped | State::Interrupted | State::Waiting => return Line::Quiet(d.line()),
        State::Working | State::Done | State::New => {}
    }
    if let Some(w) = subagents {
        return Line::Quiet(w.to_owned());
    }
    if !task.latest_line.is_empty() {
        return Line::Quiet(task.latest_line.clone());
    }
    Line::Quiet(if d.state == State::Working { "Working…".to_owned() } else { d.word.to_owned() })
}

/// The thread's state in words, for assistive technology (the mark and the bold title carry it to the eye): its word as `describe`
/// says it, in lower case, then what else is true of it.
pub fn state_words(task: &Task) -> String {
    use neko_protocol::status::State;
    let mut parts: Vec<String> = Vec::new();
    let d = neko_protocol::status::describe(task, None, None);
    match d.state {
        State::NeedsYou | State::Working | State::Failed | State::Waiting | State::Stopped | State::Interrupted => parts.push(d.word.to_lowercase()),
        State::Done | State::New => {}
    }
    // A thread with a request that still works says both.
    if task.needs_you && task.thread_status == ThreadStatus::Working {
        parts.push("working".to_owned());
    }
    if task.pinned {
        parts.push("pinned".to_owned());
    }
    if task.settled {
        parts.push("put away".to_owned());
    }
    if task.archived {
        parts.push("archived".to_owned());
    }
    if task.snoozed() {
        parts.push("snoozed".to_owned());
    }
    if task.back_from_snooze {
        parts.push("back from snooze".to_owned());
    }
    if task.unread() {
        parts.push("unread".to_owned());
    }
    parts.join(", ")
}

/// How long ago, in as few characters as read: "now", "2m", "3h", the weekday within the week ("Mon"), else "Oct 3". `utc_offset_s`
/// is the local zone's offset from UTC.
pub fn age(now_ms: i64, utc_offset_s: i64, then_ms: i64) -> String {
    let minutes = (now_ms - then_ms).max(0) / 60_000;
    if minutes < 1 {
        return "now".to_owned();
    }
    if minutes < 60 {
        return format!("{minutes}m");
    }
    if minutes < 24 * 60 {
        return format!("{}h", minutes / 60);
    }
    let day = |ms: i64| (ms / 1000 + utc_offset_s).div_euclid(86_400);
    let ago = day(now_ms) - day(then_ms);
    // 1970-01-01 was a Thursday.
    let weekday = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][day(then_ms).rem_euclid(7) as usize];
    if ago < 7 {
        return weekday.to_owned();
    }
    let (_, month, d) = civil(day(then_ms));
    format!("{} {d}", ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][month as usize - 1])
}

/// When a snoozed thread comes back, as a person says it: "today 17:20", "tomorrow 9:00", "Mon 9:00" within the week, else "Dec 14, 9:00".
/// `utc_offset_s` is the local zone's offset from UTC now.
pub fn when(now_ms: i64, utc_offset_s: i64, at_ms: i64) -> String {
    let local = at_ms / 1000 + utc_offset_s;
    let day = |ms: i64| (ms / 1000 + utc_offset_s).div_euclid(86_400);
    let clock = format!("{}:{:02}", local.rem_euclid(86_400) / 3600, local.rem_euclid(86_400) % 3600 / 60);
    let ahead = day(at_ms) - day(now_ms);
    match ahead {
        i64::MIN..=0 => format!("today {clock}"),
        1 => format!("tomorrow {clock}"),
        2..=6 => format!("{} {clock}", ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][day(at_ms).rem_euclid(7) as usize]),
        _ => {
            let (_, month, d) = civil(day(at_ms));
            format!("{} {d}, {clock}", ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][month as usize - 1])
        }
    }
}

/// (year, month, day) of a day count since 1970-01-01.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

impl App {
    /// The item in Needs you that is this thread's: its own, or one of its kittens' (the first, the oldest). None when nothing of it
    /// waits. A suggestion (a cat its agent suggested) is not one: it never makes the thread "Needs you" (docs/knowledge/cats.md).
    pub fn thread_need(&self, task: &Task) -> Option<&NeedsItem> {
        self.visible_needs().into_iter().filter(|x| !x.is_low()).find(|x| x.task == task.id || self.tasks.iter().any(|u| u.id == x.task && u.subagent.as_ref().is_some_and(|o| o.root == task.id)))
    }

    /// The thread's state in words, as every surface says it: the row's second line, the band, the notification, the Briefing.
    pub fn thread_described(&self, task: &Task) -> neko_protocol::status::Described {
        described(task, self.thread_need(task), self.thread_line(task).as_deref())
    }

    /// The time a thread is placed by: its last activity, but held while it works, so a row does not move under the pointer as its
    /// words stream (the time it had when it began to work); it moves when the work ends.
    pub fn sort_ms(&self, t: &Task) -> i64 {
        self.sort_hold.get(&t.id).copied().unwrap_or(t.activity_ms)
    }

    /// Threads in a group's order: those that need the person first, then the rest by last activity (newest first).
    pub fn ordered<'a>(&self, mut threads: Vec<&'a Task>) -> Vec<&'a Task> {
        threads.sort_by(|a, b| (!a.needs_you, std::cmp::Reverse(self.sort_ms(a)), std::cmp::Reverse(&a.id)).cmp(&(!b.needs_you, std::cmp::Reverse(self.sort_ms(b)), std::cmp::Reverse(&b.id))));
        threads
    }

    /// A Cattain's crew threads at work now (working, waiting on a request, or asked a question), newest first.
    pub fn crew_at_work(&self, cat: &str) -> Vec<&Task> {
        self.cat_work(cat).into_iter().filter(|x| x.crew_of() == Some(cat)).collect()
    }

    /// The crew threads the sidebar draws nested under their Cattain (two or more of one Cattain's crew at work, the Cattain at
    /// work). While they are there they leave their project's group and Pinned, so a thread is in exactly one row.
    ///
    /// The sidebar asks this for every project's group on every build, so it is one pass over the threads for all the cats (it was a
    /// cat's state and its clowder for each cat, each a pass: 18 ms a build of 2,000 threads; stress test, 2026-12-13). The same rule
    /// as [`App::cat_state`] and [`App::crew_at_work`].
    pub fn nested_crew(&self) -> Vec<TaskId> {
        use std::collections::HashMap;
        let active: Vec<&str> = self.cats.iter().filter(|c| c.is_active()).map(|c| c.id.as_str()).collect();
        if active.is_empty() {
            return Vec::new();
        }
        // Per cat: how many of its threads work (not napping), and its clowder at work.
        let mut working: HashMap<&str, usize> = HashMap::new();
        let mut crew: HashMap<&str, Vec<&Task>> = HashMap::new();
        for t in self.tasks.iter().filter(|t| t.is_thread()) {
            let Some(cat) = t.cat.as_deref() else { continue };
            if t.status.is_active() {
                *working.entry(cat).or_default() += 1;
            }
            if (t.status.is_active() || t.status == neko_protocol::TaskStatus::Asked) && t.crew_of() == Some(cat) {
                crew.entry(cat).or_default().push(t);
            }
        }
        let asking: Vec<&str> = self.visible_needs().into_iter().filter(|i| !i.is_low()).map(|i| i.cat.as_str()).collect();
        let mut out = Vec::new();
        for c in active {
            let napping = !asking.contains(&c) && working.get(c).copied().unwrap_or(0) == 0;
            if napping {
                continue;
            }
            if let Some(mut list) = crew.remove(c).filter(|l| l.len() >= 2) {
                list.sort_by_key(|t| std::cmp::Reverse(t.created_ms));
                out.extend(list.into_iter().map(|x| x.id.clone()));
            }
        }
        out
    }

    /// The threads of the section that are listed in a group: pinned ones are in Pinned, archived ones are out of the lists, and a
    /// crew thread nested under its Cattain is there only.
    fn listed(&self, nested: &[TaskId], of: impl Fn(&Task) -> bool) -> (Vec<&Task>, Vec<&Task>) {
        let mine = |t: &&Task| t.listed() && !t.pinned && !t.archived && !t.snoozed() && of(t) && !nested.contains(&t.id);
        let all: Vec<&Task> = self.tasks.iter().filter(mine).collect();
        let (settled, active): (Vec<&Task>, Vec<&Task>) = all.into_iter().partition(|t| t.settled);
        (self.ordered(active), self.ordered(settled))
    }

    /// The Threads section's groups. Grouped by project: the projects as the person ordered them, the removed ones that still have
    /// threads, No project last; a project with no threads is still a group (its heading is how a thread is started in it). Not
    /// grouped: one list, with no heading of its own. Pinned and archived threads are in neither (see [`App::pinned_group`]).
    pub fn thread_groups(&self) -> Vec<Group<'_>> {
        match self.grouping {
            Grouping::None => {
                let (threads, settled) = self.listed(&self.nested_crew(), |_| true);
                vec![Group { id: ALL.to_owned(), name: "Threads".to_owned(), workspace: None, threads, settled }]
            }
            Grouping::Project => {
                let nested = self.nested_crew();
                self.sections()
                    .into_iter()
                    .map(|w| {
                        let (threads, settled) = self.listed(&nested, |t| t.workspace == w.id);
                        Group { id: w.id.clone(), name: self.project_name(&w), workspace: self.workspaces.iter().find(|x| x.id == w.id), threads, settled }
                    })
                    .collect()
            }
        }
    }

    /// The Pinned group: every pinned thread of any project (archived ones are out), those that need the person first. None when
    /// nothing is pinned.
    pub fn pinned_group(&self) -> Option<Group<'_>> {
        let nested = self.nested_crew();
        let threads = self.ordered(self.tasks.iter().filter(|t| t.listed() && t.pinned && !t.archived && !t.snoozed() && !nested.contains(&t.id)).collect());
        (!threads.is_empty()).then(|| Group { id: PINNED.to_owned(), name: "Pinned".to_owned(), workspace: None, threads, settled: Vec::new() })
    }

    /// The archived threads, newest activity first, for the fold View ▸ Show archived adds. None when there are none.
    pub fn archived_group(&self) -> Option<Group<'_>> {
        let threads = self.ordered(self.tasks.iter().filter(|t| t.listed() && t.archived).collect());
        (!threads.is_empty()).then(|| Group { id: ARCHIVED.to_owned(), name: "Archived".to_owned(), workspace: None, threads, settled: Vec::new() })
    }

    /// The snoozed threads, the soonest to come back first, for the Snoozed fold. None when none is snoozed.
    pub fn snoozed_group(&self) -> Option<Group<'_>> {
        let mut threads: Vec<&Task> = self.tasks.iter().filter(|t| t.listed() && t.snoozed() && !t.archived).collect();
        threads.sort_by_key(|t| (t.snoozed_until_ms, t.id.clone()));
        (!threads.is_empty()).then(|| Group { id: SNOOZED.to_owned(), name: "Snoozed".to_owned(), workspace: None, threads, settled: Vec::new() })
    }

    /// The rows a group shows: all of them, or the newest [`SECTION_ROWS`] until "Show more" is pressed.
    pub fn shown_rows<'a>(&self, g: &Group<'a>) -> Vec<&'a Task> {
        if self.show_all.contains(&g.id) || g.threads.len() <= SECTION_ROWS + 1 { g.threads.clone() } else { g.threads.iter().take(SECTION_ROWS).copied().collect() }
    }

    /// Whether a group's Settled fold shows its threads: pressed open, or View ▸ Show settled is on.
    pub fn settled_shown(&self, group: &str) -> bool {
        self.show_settled || self.settled_open.contains(group)
    }

    /// The threads in the order the sidebar draws them, for ⌥1 to ⌥9 and ⌘⌥↑ / ⌘⌥↓: Pinned, then each group that is not folded
    /// (its rows, then its settled ones when that fold is open), then the archived ones when they are shown.
    pub fn thread_order(&self) -> Vec<TaskId> {
        let mut out: Vec<TaskId> = Vec::new();
        if let Some(p) = self.pinned_group() {
            out.extend(self.shown_rows(&p).into_iter().map(|t| t.id.clone()));
        }
        for g in self.thread_groups() {
            if g.workspace.is_some() && self.folded.contains(&g.id) {
                continue;
            }
            out.extend(self.shown_rows(&g).into_iter().map(|t| t.id.clone()));
            if self.settled_shown(&g.id) {
                out.extend(g.settled.iter().map(|t| t.id.clone()));
            }
        }
        if let Some(z) = self.snoozed_group()
            && self.settled_open.contains(SNOOZED)
        {
            out.extend(z.threads.iter().map(|t| t.id.clone()));
        }
        if self.show_archived
            && let Some(a) = self.archived_group()
            && self.settled_open.contains(ARCHIVED)
        {
            out.extend(a.threads.iter().map(|t| t.id.clone()));
        }
        out
    }

    /// A project's name as the person reads it: General is "No project".
    pub fn project_name(&self, w: &Workspace) -> String {
        if w.is_general() { "No project".to_owned() } else { w.name.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neko_protocol::{TaskId, TaskStatus};

    fn t(id: &str, activity: i64) -> Task {
        let mut t = Task::blank(TaskId(id.into()), "default", "words", id, 1, None);
        t.activity_ms = activity;
        t.last_read_ms = activity;
        t
    }

    #[test]
    fn an_age_reads_in_as_few_characters_as_it_can() {
        let now = 1_764_000_000_000; // Mon 2025-11-24 16:00 UTC
        let m = 60_000;
        assert_eq!(age(now, 0, now - 20_000), "now");
        assert_eq!(age(now, 0, now - 2 * m), "2m");
        assert_eq!(age(now, 0, now - 59 * m), "59m");
        assert_eq!(age(now, 0, now - 3 * 60 * m), "3h");
        assert_eq!(age(now, 0, now - 2 * 24 * 60 * m), "Sat");
        assert_eq!(age(now, 0, now - 30 * 24 * 60 * m), "Oct 25");
    }

    #[test]
    fn needs_you_comes_first_then_by_last_activity_and_a_working_row_keeps_its_place() {
        let mut a = App::default();
        let mut asks = t("asks", 10);
        asks.needs_you = true;
        asks.status = TaskStatus::Asked;
        let mut working = t("working", 50);
        working.status = TaskStatus::Working;
        working.thread_status = ThreadStatus::Working;
        let newer = t("newer", 90);
        let older = t("older", 20);
        a.tasks = vec![older.clone(), newer.clone(), working.clone(), asks.clone()];
        let order = |a: &App| a.ordered(a.tasks.iter().collect()).iter().map(|t| t.id.0.clone()).collect::<Vec<_>>();
        assert_eq!(order(&a), ["asks", "newer", "working", "older"]);
        // Its words stream: its activity moves on, its place does not.
        a.sort_hold.insert(working.id.clone(), 50);
        a.tasks[2].activity_ms = 200;
        assert_eq!(order(&a), ["asks", "newer", "working", "older"]);
        // The work ends: it takes the time it ended.
        a.sort_hold.remove(&working.id);
        assert_eq!(order(&a), ["asks", "working", "newer", "older"]);
    }

    #[test]
    fn what_neko_did_last_takes_the_row_even_after_a_stopped_failed_or_interrupted_run() {
        for (status, thread) in [(TaskStatus::Stopped, ThreadStatus::Idle), (TaskStatus::Interrupted, ThreadStatus::Idle), (TaskStatus::Failed, ThreadStatus::Failed)] {
            let mut task = t("a", 1);
            task.status = status;
            task.thread_status = thread;
            task.latest_line = "Landed in main".into();
            assert_ne!(second_line(&task, None, None).words(), "Landed in main", "the run's state shows until Neko acts");
            task.neko_acted = true;
            assert_eq!(second_line(&task, None, None), Line::Quiet("Landed in main".into()), "{status:?}");
        }
    }

    #[test]
    fn the_second_line_is_the_first_that_applies() {
        let mut task = t("a", 1);
        task.latest_line = "Renamed the label.".into();
        assert_eq!(second_line(&task, None, None), Line::Quiet("Renamed the label.".into()));
        assert_eq!(second_line(&task, None, Some("2 kittens working")), Line::Quiet("2 kittens working".into()), "what its kittens do comes before its last words");
        let mut rests = t("r", 1);
        rests.status = TaskStatus::Waiting;
        rests.thread_status = ThreadStatus::Waiting;
        assert_eq!(second_line(&rests, None, Some("Waiting on Kitten 1")), Line::Quiet("Waiting \u{b7} On Kitten 1".into()), "what it rests on follows the word");
        assert_eq!(second_line(&rests, None, Some("Napping until 18:00")).words(), "Waiting \u{b7} Napping until 18:00");
        task.thread_status = ThreadStatus::Failed;
        task.failure_line = "Claude Code is not signed in.".into();
        assert_eq!(second_line(&task, None, Some("2 kittens working")), Line::Failed("Failed \u{b7} Claude Code is not signed in.".into()));
        task.failure_line.clear();
        assert_eq!(second_line(&task, None, None), Line::Failed(format!("Failed \u{b7} {}", neko_protocol::status::NO_CAUSE)), "a failure always has a cause");
        task.needs_you = true;
        assert_eq!(second_line(&task, None, None), Line::NeedsYou("Waiting for you".into()), "Waiting for you comes before Failed; with no item there is no reason");
        let mut stopped = t("s", 1);
        stopped.status = TaskStatus::Stopped;
        assert_eq!(second_line(&stopped, None, None), Line::Quiet("Stopped \u{b7} You stopped it.".into()));
        stopped.status = TaskStatus::Interrupted;
        assert_eq!(second_line(&stopped, None, None).words().split(" \u{b7} ").next(), Some("Interrupted"));
        let mut quiet = t("b", 1);
        assert_eq!(second_line(&quiet, None, None), Line::Quiet("Not started".into()));
        quiet.status = TaskStatus::Working;
        quiet.thread_status = ThreadStatus::Working;
        assert_eq!(second_line(&quiet, None, None), Line::Quiet("Working…".into()));
    }

    #[test]
    fn a_thread_says_its_state_in_words() {
        let mut task = t("a", 5);
        assert_eq!(state_words(&task), "");
        task.last_read_ms = 1;
        task.thread_status = ThreadStatus::Working;
        task.needs_you = true;
        assert_eq!(state_words(&task), "waiting for you, working, unread");
        task.thread_status = ThreadStatus::Waiting;
        task.needs_you = false;
        assert_eq!(state_words(&task), "waiting, unread");
    }
}
