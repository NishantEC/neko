//! Snooze and the next unread thread, in the window (docs/knowledge/threads.md, "Snooze" and "Next unread").
//!
//! Snooze sends a thread away until a time the daemon works out (Later today, Tomorrow morning, Next week, or a picked day and time,
//! `neko_protocol::snooze`), and it comes back unread and on top. The window sends the person's choice and shows what the daemon
//! pushes; it never computes a wake time. The keys: ⌥⌘Z snoozes the thread in view (or ends its snooze), ⌥⇧⌘↓ and ⌥⇧⌘↑ jump to the
//! next and previous unread thread in list order, wrapping; with none unread a quiet message says so.

use neko_protocol::snooze::SnoozeUntil;
use neko_protocol::{Request, Task, TaskId, ThreadStatus};
use rune::{TextEdit, col, row, text};

use crate::state::{App, Asked};
use crate::ui::base::Theme;
use crate::ui::button::Button;
use crate::ui::dialog::Dialog;
use crate::ui::input::Input;
use crate::ui::segmented_control::SegmentedControl;
use crate::ui::toast::ToastSpec;
use rune_ui_style::ButtonVariant;

/// How many days ahead the Pick a time panel offers (today, tomorrow and the next three).
pub const PICK_DAYS: usize = 5;

/// The Pick a time panel's state: which thread, which day (0 is today) and the time being typed ("09:00").
#[derive(Clone, Debug)]
pub struct SnoozeDialog {
    pub task: TaskId,
    pub day: usize,
    pub time: TextEdit,
}

impl App {
    fn task_of(&self, id: &TaskId) -> Option<&Task> {
        self.tasks.iter().find(|t| &t.id == id)
    }

    /// Whether the thread can be snoozed now (the daemon says no to a thread that works, unless it waits on the person, to a kitten,
    /// to a cat's own thread and to an archived one): the menus offer what can be done.
    pub fn can_snooze(&self, id: &TaskId) -> bool {
        self.task_of(id).is_some_and(|t| t.listed() && !t.archived && (t.thread_status != ThreadStatus::Working || t.needs_you))
    }

    /// Snooze it until one of the choices; a toast says until when, with Undo.
    pub fn snooze_thread(&mut self, id: &TaskId, until: SnoozeUntil) {
        self.menu_open = None;
        self.snooze_dialog = None;
        if !self.can_snooze(id) {
            return self.shelf_refused("It is working. Snooze it when it stops.".to_owned());
        }
        if let Some(req) = self.send(Request::SnoozeTask { task: id.clone(), until: Some(until) }) {
            self.asked.insert(req, Asked::Snooze);
        }
    }

    /// End a snooze: the thread goes back to the list as it was (no mark).
    pub fn unsnooze_thread(&mut self, id: &TaskId) {
        self.menu_open = None;
        if let Some(req) = self.send(Request::SnoozeTask { task: id.clone(), until: None }) {
            self.asked.insert(req, Asked::Shelf);
        }
    }

    /// The daemon answered a snooze: the toast says until when, in the person's own clock.
    pub fn snoozed_said(&mut self, task: &Task) {
        let Some(at) = task.snoozed_until_ms else { return };
        let when = crate::threads::when(self.now_ms, self.utc_offset_s, at);
        self.say(format!("Snoozed until {when}: {}", task.title), false);
        self.toasts.push(ToastSpec::new(format!("Snoozed until {when}")).description(task.title.clone()).action("Undo", format!("unsnooze:{}", task.id.0)));
    }

    /// ⌥⌘Z (Thread ▸ Snooze): on the thread in view, open the choices, or end its snooze when it is snoozed.
    pub fn toggle_snooze(&mut self, id: &TaskId) {
        match self.task_of(id).map(Task::snoozed) {
            Some(true) => self.unsnooze_thread(id),
            Some(false) if self.can_snooze(id) => self.open_snooze_dialog(id),
            Some(false) => self.shelf_refused("It is working. Snooze it when it stops.".to_owned()),
            None => {}
        }
    }

    /// The Pick a time panel (also the way ⌥⌘Z offers the four choices): tomorrow at 09:00 to begin with.
    pub fn open_snooze_dialog(&mut self, id: &TaskId) {
        self.menu_open = None;
        let mut time = TextEdit::new("09:00");
        time.focused = false;
        self.snooze_dialog = Some(SnoozeDialog { task: id.clone(), day: 1, time });
    }

    /// Snooze in the panel: the chosen day at the typed time.
    pub fn finish_snooze_dialog(&mut self) {
        let Some(d) = self.snooze_dialog.clone() else { return };
        let at = d.time.text.trim().to_owned();
        if neko_protocol::schedule::parse_at(&at).is_none() {
            return self.shelf_refused(format!("\"{at}\" is not a time. Write it as 09:30."));
        }
        self.snooze_thread(&d.task, SnoozeUntil::On { days_ahead: d.day as u32, at });
    }

    /// The labels of the panel's day choices: Today, Tomorrow, then the weekday.
    pub fn snooze_days(&self) -> Vec<String> {
        let day = (self.now_ms / 1000 + self.utc_offset_s).div_euclid(86_400);
        (0..PICK_DAYS)
            .map(|i| match i {
                0 => "Today".to_owned(),
                1 => "Tomorrow".to_owned(),
                n => ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][(day + n as i64).rem_euclid(7) as usize].to_owned(),
            })
            .collect()
    }

    // ---- Next unread -----------------------------------------------------------------------------------------------------------

    /// The unread threads in the order the sidebar lists them: Pinned, then each project's. A project the person folded or a "Show
    /// more" that is not pressed still counts: the jump opens it.
    pub fn unread_order(&self) -> Vec<TaskId> {
        let mut out: Vec<TaskId> = Vec::new();
        if let Some(p) = self.pinned_group() {
            out.extend(p.threads.iter().filter(|t| t.unread()).map(|t| t.id.clone()));
        }
        for g in self.thread_groups() {
            out.extend(g.threads.iter().filter(|t| t.unread()).map(|t| t.id.clone()));
        }
        out
    }

    /// ⌥⇧⌘↓ and ⌥⇧⌘↑: the next (`delta` 1) or previous (-1) unread thread after the one in view, wrapping. With none unread a quiet
    /// message says so. True when a thread was opened.
    pub fn jump_unread(&mut self, delta: i32) -> bool {
        let order = self.unread_order();
        let view = self.thread_in_view();
        // Every thread in list order, to know where the one in view stands among the unread ones.
        let all = self.list_order_all();
        let at = view.as_ref().and_then(|v| all.iter().position(|x| x == v));
        let pick = match at {
            None => if delta > 0 { order.first() } else { order.last() },
            Some(i) => {
                let after = |x: &&TaskId| all.iter().position(|y| y == *x).is_some_and(|p| p > i);
                let before = |x: &&TaskId| all.iter().position(|y| y == *x).is_some_and(|p| p < i);
                if delta > 0 { order.iter().find(after).or(order.iter().find(|x| Some(*x) != view.as_ref())) } else { order.iter().rev().find(before).or(order.iter().rev().find(|x| Some(*x) != view.as_ref())) }
            }
        }
        .cloned();
        let Some(id) = pick else {
            self.say("Nothing unread.", false);
            self.toasts.push(ToastSpec::new("Nothing unread").timeout(3.0));
            return false;
        };
        // A folded project opens to show the thread.
        if let Some(w) = self.tasks.iter().find(|t| t.id == id).map(|t| t.workspace.clone()) {
            self.folded.remove(&w);
        }
        self.open_task_id(&id);
        true
    }

    /// Every listed thread in the order the sidebar would draw it with every fold open.
    fn list_order_all(&self) -> Vec<TaskId> {
        let mut out: Vec<TaskId> = Vec::new();
        if let Some(p) = self.pinned_group() {
            out.extend(p.threads.iter().map(|t| t.id.clone()));
        }
        for g in self.thread_groups() {
            out.extend(g.threads.iter().map(|t| t.id.clone()));
            out.extend(g.settled.iter().map(|t| t.id.clone()));
        }
        out
    }
}

/// The Snooze panel, when it is open.
pub fn dialog(s: &App, t: &Theme, layer: &mut Vec<rune::El>) {
    let Some(d) = &s.snooze_dialog else { return };
    let title = s.task_of(&d.task).map_or_else(String::new, |x| x.title.clone());
    let quick = |key: &'static str, words: &'static str, until: SnoozeUntil, id: TaskId| {
        Button::<App>::new(key, words).variant(ButtonVariant::Secondary).on_press(move |s: &mut App| s.snooze_thread(&id, until.clone())).build(t).w_full()
    };
    let days = s.snooze_days();
    let labels: Vec<&str> = days.iter().map(String::as_str).collect();
    let seg = SegmentedControl::<App>::new("snooze-day", "Day", &labels, d.day).on_change(|s: &mut App, i| {
        if let Some(d) = s.snooze_dialog.as_mut() {
            d.day = i;
        }
    });
    let field = Input::new("snooze-time", &d.time, |s: &mut App| &mut s.snooze_dialog.as_mut().expect("snoozing").time).name("Time, like 09:30").on_submit(|s: &mut App| s.finish_snooze_dialog()).build(t);
    let body = col()
        .key("snooze-body")
        .w_full()
        .gap(t.space.at(2.0))
        .child(quick("snooze-later", "Later today (3 hours)", SnoozeUntil::LaterToday, d.task.clone()))
        .child(quick("snooze-tomorrow", "Tomorrow morning (9:00)", SnoozeUntil::TomorrowMorning, d.task.clone()))
        .child(quick("snooze-week", "Next week (Monday 9:00)", SnoozeUntil::NextWeek, d.task.clone()))
        .child(text("Or pick a time").key("snooze-pick-label").font(t.ty.sm).color(t.ink_muted()))
        .child(seg.build(t))
        .child(row().w_full().gap(t.space.at(2.0)).center_y().child(field));
    let cancel = Button::<App>::new("snooze-cancel", "Cancel").variant(ButtonVariant::Secondary).on_press(|s: &mut App| s.snooze_dialog = None).build(t);
    let go = Button::<App>::new("snooze-go", "Snooze").disabled(neko_protocol::schedule::parse_at(d.time.text.trim()).is_none()).on_press(|s: &mut App| s.finish_snooze_dialog()).build(t);
    Dialog::new("snooze", "Snooze until…")
        .description(title)
        .child(body)
        .footer(vec![cancel, go])
        .width(400.0)
        .open(true)
        .on_close(|s: &mut App| s.snooze_dialog = None)
        .build(t, layer);
}
