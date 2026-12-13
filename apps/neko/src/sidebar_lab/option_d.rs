//! Option D of the Sidebar lab: **Inbox by state** (Linear and Halo style triage). The threads are grouped by what needs attention,
//! not by project.
//!
//! * **Top:** New thread, then a row of filter chips (All, Cats, one per project; it scrolls sideways when there are many), the
//!   chosen chip filled. The row is there only when it can narrow something (two projects, or a cat).
//! * **Sections**, each a header with a chevron that folds and the count at the right: Needs you (amber, open), Working, Failed
//!   (red, only when there are any), Done today, Earlier (folded at rest past 20), then Snoozed (each row with its wake time) and
//!   Settled, folded. A section past 20 rows shows 20 and "Show N more".
//! * **Rows:** two lines. The lead (the status mark for Working, Needs you and Failed; the unread dot otherwise) sits at the icons'
//!   x; the title (semibold while unread); then a meta line: what is needed or why it failed (Needs you and Failed), a cat's face
//!   (16 points) when the thread is in a clowder, the project (its hue dot and name), the PR and the kittens; the age at the right.
//! * **Foot:** the five-hour usage card (fake numbers), then Settings.
//!
//! Filipiuk's rule holds everywhere: a section header's words start exactly at the icons' x (New thread's icon, a row's lead, a
//! chip's words), and the hover and selected pill runs left past them to the list's edge (tested in `tests/lab_option_d.rs`).
//!
//! Lab-only flags live in [`Lab::flipped`] under keys of their own (`d-more:<section>` for "Show N more", `d-hover:<id>` to show a
//! row's hover in a render), so nothing outside this file changes.

use rune::{Color, El, Key, KeyEvent, col, el, row, text};
use rune_ui_style::{tabular, weight};

use super::{Lab, LabThread, PrState, ThreadState, age};
use crate::state::App;
use crate::status_mark::{MARK, Mark, SLOT};
use crate::ui::base::{Delta, Shape, State, States, Theme, glyph, paint_state};
use crate::ui::sidebar::SidebarItem;

/// The lab's clock: 15:40, so "today" is the last 940 minutes and the five-hour window resets at 17:00.
pub const NOW_MIN: u32 = 15 * 60 + 40;
/// Past this many rows a section shows this many and "Show N more" (500 threads stay fast).
pub const CAP: usize = 20;
/// Done today's cap (see [`Sec::cap`]).
pub const TODAY_CAP: usize = 10;
/// A cat's face in a row's meta line.
pub const FACE: f32 = 16.0;
/// The gap between a two-line row's lines (House's).
const LINE_GAP: f32 = 2.0;

/// The sections, in the order drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sec {
    Needs,
    Working,
    Failed,
    Today,
    Earlier,
    Snoozed,
    Settled,
}

impl Sec {
    pub const ALL: [Sec; 7] = [Sec::Needs, Sec::Working, Sec::Failed, Sec::Today, Sec::Earlier, Sec::Snoozed, Sec::Settled];
    pub fn id(self) -> &'static str {
        match self {
            Sec::Needs => "needs",
            Sec::Working => "working",
            Sec::Failed => "failed",
            Sec::Today => "today",
            Sec::Earlier => "earlier",
            Sec::Snoozed => "snoozed",
            Sec::Settled => "settled",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Sec::Needs => "Needs you",
            Sec::Working => "Working",
            Sec::Failed => "Failed",
            Sec::Today => "Done today",
            Sec::Earlier => "Earlier",
            Sec::Snoozed => "Snoozed",
            Sec::Settled => "Settled",
        }
    }
    /// The fold's key in the lab.
    pub fn fold_key(self) -> String {
        format!("d:{}", self.id())
    }
    /// The header's key.
    pub fn key(self) -> String {
        format!("lab-d-sec-{}", self.id())
    }
    /// How many rows it shows before "Show N more": Done today is the record of the day, not work to triage, so it keeps to ten.
    pub fn cap(self) -> usize {
        if self == Sec::Today { TODAY_CAP } else { CAP }
    }
    /// Whether it starts folded, holding `n` rows.
    pub fn folded_at_rest(self, n: usize) -> bool {
        match self {
            Sec::Snoozed | Sec::Settled => true,
            Sec::Earlier => n > CAP,
            _ => false,
        }
    }
}

/// Whether the filter lets `th` through: `"all"`, `"cats"` (threads in a clowder) or `"project:<id>"`.
pub fn passes(lab: &Lab, th: &LabThread) -> bool {
    match lab.filter.as_str() {
        "cats" => th.cat.is_some(),
        f => match f.strip_prefix("project:") {
            Some(id) => lab.data.projects.get(th.project).is_some_and(|p| p.id == id),
            None => true,
        },
    }
}

/// Which section a thread is in.
pub fn section_of(th: &LabThread) -> Sec {
    if th.settled {
        Sec::Settled
    } else if th.snoozed.is_some() {
        Sec::Snoozed
    } else {
        match th.state {
            ThreadState::NeedsYou => Sec::Needs,
            ThreadState::Working => Sec::Working,
            ThreadState::Failed => Sec::Failed,
            ThreadState::Done | ThreadState::Idle if th.age_min <= NOW_MIN => Sec::Today,
            _ => Sec::Earlier,
        }
    }
}

/// The filtered threads of each section, newest first.
pub fn sections(lab: &Lab) -> Vec<(Sec, Vec<&LabThread>)> {
    let mut out: Vec<(Sec, Vec<&LabThread>)> = Sec::ALL.iter().map(|s| (*s, Vec::new())).collect();
    for th in lab.data.threads.iter().filter(|th| passes(lab, th)) {
        let i = Sec::ALL.iter().position(|s| *s == section_of(th)).unwrap_or(0);
        out[i].1.push(th);
    }
    for (_, v) in &mut out {
        v.sort_by_key(|th| th.age_min);
    }
    out
}

/// What a Needs you row says is needed, in the words of the request's buttons: "Allow cargo test", "Answer: which region?".
/// Short, so the project still fits beside it at 256 points.
pub fn need_words(line: &str) -> String {
    if let Some(cmd) = line.strip_prefix("Run ") {
        return format!("Allow {cmd}");
    }
    if let Some(rest) = line.strip_prefix("Edit ") {
        let n = rest.split(' ').next().unwrap_or("1");
        return if n == "1" { "Allow 1 edit".to_owned() } else { format!("Allow {n} edits") };
    }
    if line.starts_with("Answer") {
        return "Answer 1 question".to_owned();
    }
    if line.starts_with("Push ") {
        return "Allow push".to_owned();
    }
    if line.starts_with("Approve the plan") {
        return "Review the plan".to_owned();
    }
    line.to_owned()
}

/// Why a Failed row stopped, in a few words: "Not signed in", "Tests failed 3×".
pub fn fail_words(line: &str) -> String {
    let l = line.trim_end_matches('.');
    if l.contains("not signed in") {
        "Not signed in".to_owned()
    } else if let Some(rest) = l.strip_prefix("The tests failed ") {
        format!("Tests failed {}", rest.replace(" times", "×"))
    } else if l.starts_with("Ran out of context") {
        "Out of context".to_owned()
    } else if l.contains("conflicts") {
        "Branch conflicts".to_owned()
    } else {
        l.to_owned()
    }
}

/// The five-hour limit's fake numbers: how much is used (a fraction) and when it resets.
pub fn usage(lab: &Lab) -> (f32, &'static str) {
    let n = lab.data.threads.len() as f32;
    let used = if n == 0.0 { 0.0 } else { (0.12 + n / 200.0).min(0.91) };
    (used, "17:00")
}

/// "1 thread", "3 threads" (the lab keeps its own words: it has no way to the protocol crate).
fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn flag(lab: &Lab, key: &str) -> bool {
    lab.flipped.contains(key)
}

/// The surface a row sits on (a dot is ringed in it): the panel, or the selected wash over it (B's raised pebble).
fn under(t: &Theme, selected: bool) -> Color {
    let panel = crate::sidebar::panel_bg(t);
    match (selected, crate::view::flat()) {
        (false, _) => panel,
        (true, true) => rune_ui_style::over(panel, t.c.selected),
        (true, false) => crate::view::raised_fill(t),
    }
}

/// A row's look: the sidebar's row material (hover, focus ring), the selected row House's selected wash.
fn row_look(t: &Theme, r: El, selected: bool, hover: bool) -> El {
    let mut st = States { selected: selected && crate::view::flat(), ..States::default() };
    st.set(State::Hover, hover);
    if !crate::view::flat() && selected {
        return paint_state(crate::view::raised(t, r), &t.mat.row, st);
    }
    paint_state(r, &t.mat.row, st)
}

pub fn view(_s: &App, t: &Theme, lab: &Lab, lights: f32, _layer: &mut Vec<El>) -> El {
    let px = t.space.at(2.0);
    let row_gap = t.space.at(crate::sidebar::ROW_GAP_STEPS);
    // The top tier: New thread and the filter, held while the list scrolls under them.
    let new = SidebarItem::<App>::new("lab-d-new", "New thread").icon(&crate::icons::COMPOSE).selected(lab.is_selected("new-thread")).on_press(Lab::select_press("new-thread")).build(t);
    let mut top = col().key("lab-d-top").w_full().px(px).gap(t.space.at(2.0)).child(new);
    if let Some(c) = chips(t, lab) {
        top = top.child(c);
    }
    let secs = sections(lab);
    let total: usize = secs.iter().map(|(_, v)| v.len()).sum();
    let mut body = col().key("lab-d-sections").w_full().px(px).pt(t.space.at(crate::sidebar::GROUP_GAP_STEPS) - t.space.at(2.0)).pb(t.space.at(4.0)).gap(t.space.at(crate::sidebar::SECTION_GAP_STEPS));
    if total == 0 {
        body = body.child(calm(t, lab));
    } else {
        for (sec, rows) in &secs {
            if let Some(e) = section(t, lab, *sec, rows) {
                body = body.child(e);
            }
        }
    }
    let list = col().key("lab-d-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).scroll_edge_fade(20.0).child(body);
    let column = col()
        .key("sidebar")
        .role("navigation")
        .label("Sidebar")
        .w_full()
        .h_full()
        .child(super::band(t, lights))
        .child(top)
        .child(list)
        .child(foot(t, lab, row_gap));
    crate::sidebar::panel(t, column)
}

/// The filter: All, Cats (when there are cats), then each project, the chosen one filled. Absent when it could not narrow anything
/// (fewer than two projects and no cat).
fn chips(t: &Theme, lab: &Lab) -> Option<El> {
    let has_cats = !lab.data.cats.is_empty();
    if lab.data.projects.len() < 2 && !has_cats {
        return None;
    }
    let mut strip = row().key("lab-d-chips-strip").gap(t.space.at(1.5)).center_y();
    strip = strip.child(chip(t, lab, "all", "All", None));
    if has_cats {
        strip = strip.child(chip(t, lab, "cats", "Cats", None));
    }
    for p in &lab.data.projects {
        let under = crate::sidebar::panel_bg(t);
        strip = strip.child(chip(t, lab, &format!("project:{}", p.id), &p.name, Some(Lab::hue(t, p.hue, under))));
    }
    // Sideways when there are many: the strip at its natural width, its edges fading where more waits.
    Some(row().key("lab-d-chips").role("radiogroup").label("Show").w_full().scroll_x().scroll_edge_fade(16.0).child(strip))
}

fn chip(t: &Theme, lab: &Lab, id: &str, words: &str, hue: Option<Color>) -> El {
    let on = lab.filter == id;
    let key = format!("lab-d-chip-{}", id.trim_start_matches("project:"));
    let h = 26.0;
    let mut c = row()
        .key(key)
        .role("radio")
        .label(words.to_owned())
        .checked(on)
        .focusable(true)
        .press_on_return()
        .h(h)
        .px(t.metrics.gap)
        .gap(t.space.at(1.5))
        .center_y()
        .radius(h / 2.0)
        .round_as(t);
    // The chosen chip is filled in the first ink, its words in the panel's colour; the others are a hairline and the second ink.
    let ink = if on { crate::sidebar::panel_bg(t) } else { t.ink_muted() };
    if on {
        c = c.fill(t.ink());
    } else {
        let mut m = t.mat.row.clone();
        m.selected = Delta::new();
        c = paint_state(c.border(1.0, t.c.line), &m, States::default());
    }
    if let Some(hue) = hue {
        let dot = 7.0;
        c = c.child(el().size(dot, dot).radius(dot / 2.0).fill(hue).a11y_hidden());
    }
    let id = id.to_owned();
    c.child(text(words.to_owned()).font(weight(t.ty.sm, t.ty.medium)).color(ink).a11y_hidden()).on_press(Lab::press(move |l| l.filter = id.clone()))
}

/// A section: its header, then its rows (when open), capped at [`CAP`] with "Show N more". None when it has nothing to show: every
/// section but Needs you goes when empty (Needs you says "Nothing needs you").
fn section(t: &Theme, lab: &Lab, sec: Sec, rows: &[&LabThread]) -> Option<El> {
    if rows.is_empty() && sec != Sec::Needs {
        return None;
    }
    let n = rows.len();
    let folded = lab.is_folded(&sec.fold_key(), sec.folded_at_rest(n));
    let mut out = col().key(format!("lab-d-{}", sec.id())).role("group").label(sec.name()).w_full().gap(t.space.at(crate::sidebar::ROW_GAP_STEPS)).child(header(t, sec, n, folded));
    // Snoozed and Settled are the put-away tier: a group gap above the first of them, not a section gap.
    let first_put_away = sec == Sec::Snoozed || (sec == Sec::Settled && !lab.data.threads.iter().any(|th| th.snoozed.is_some() && !th.settled && passes(lab, th)));
    if first_put_away {
        out = out.mt(t.space.at(crate::sidebar::GROUP_GAP_STEPS - crate::sidebar::SECTION_GAP_STEPS));
    }
    if folded {
        return Some(out);
    }
    if rows.is_empty() {
        let line = row()
            .key("lab-d-needs-none")
            .w_full()
            .h(crate::sidebar::row_1(t))
            .pl(t.metrics.gap)
            .gap(t.metrics.gap)
            .center_y()
            .child(el().w(SLOT).h(SLOT).center().child(glyph(&crate::ui::icons::CHECK, t.control.icon_sm, t.ink_faint())))
            .child(text("Nothing needs you").font(t.ty.sm).color(t.ink_faint()));
        return Some(out.child(line));
    }
    let more_key = format!("d-more:{}", sec.id());
    let cap = sec.cap();
    let all = flag(lab, &more_key) || n <= cap + 1;
    let shown = if all { n } else { cap };
    let mut list = col().key(format!("lab-d-{}-list", sec.id())).role("listbox").label(sec.name()).w_full().gap(t.space.at(crate::sidebar::ROW_GAP_STEPS)).focus_group();
    for (i, th) in rows.iter().take(shown).enumerate() {
        list = list.child(thread_row(t, lab, sec, th, i, shown));
    }
    out = out.child(list);
    if n > cap + 1 {
        let words = if all { "Show fewer".to_owned() } else { format!("Show {} more", n - cap) };
        let more = SidebarItem::<App>::new(format!("lab-d-{}-more", sec.id()), words)
            .icon(if all { &crate::ui::icons::CHEVRON_UP } else { &crate::ui::icons::CHEVRON_DOWN })
            .button(true)
            .on_press(Lab::fold_press(more_key))
            .build(t);
        out = out.child(more);
    }
    Some(out)
}

/// A section's header: its name where the icons start (Filipiuk), the chevron after it, the count at the right. A label, not a row:
/// no wash under the pointer (only the keyboard's focus ring), as House's headers. Needs you is amber, Failed red.
fn header(t: &Theme, sec: Sec, n: usize, folded: bool) -> El {
    let (ink, pill) = match sec {
        Sec::Needs if n > 0 => (t.c.warning.fg, Some((t.c.warning.bg, t.c.warning.fg))),
        Sec::Failed => (t.c.danger.fg, Some((t.c.danger.bg, t.c.danger.fg))),
        _ => (t.ink_muted(), None),
    };
    let chevron = glyph(if folded { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, t.control.icon_sm, t.ink_faint());
    let mut label = t.mat.row.clone();
    label.hover = Delta::new();
    label.pressed = Delta::new();
    let h = row()
        .key(sec.key())
        .role("button")
        .label(sec.name())
        .description(plural(n, "thread", "threads"))
        .expanded(!folded)
        .focusable(true)
        .press_on_return()
        .w_full()
        .h(crate::sidebar::header(t))
        .pl(t.metrics.gap)
        .pr(t.space.at(2.0))
        .gap(t.space.at(1.0))
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    let count = match pill {
        Some((bg, fg)) if n > 0 => row().h(18.0).min_w(18.0).px(t.space.at(1.5)).radius(9.0).center().fill(bg).child(text(n.to_string()).font(tabular(weight(t.ty.xs, t.ty.semibold))).color(fg).a11y_hidden()),
        _ if n > 0 => text(n.to_string()).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden(),
        _ => el(),
    };
    let key = sec.fold_key();
    let k2 = key.clone();
    paint_state(h, &label, States::default())
        .child(text(sec.name()).key(format!("{}-words", sec.key())).font(weight(t.ty.sm, t.ty.semibold)).color(ink).a11y_hidden())
        .child(chevron)
        .child(row().grow(1.0))
        .child(row().key(format!("{}-count", sec.key())).justify_end().child(count))
        .on_press(Lab::fold_press(key))
        .on_key(move |s: &mut App, ev: &KeyEvent, _: &mut rune::Tx| {
            let plain = !(ev.mods.alt || ev.mods.cmd || ev.mods.ctrl || ev.mods.shift);
            let Some(l) = s.lab.as_mut() else { return false };
            let at_rest = sec.folded_at_rest(sections(l).iter().find(|(x, _)| *x == sec).map_or(0, |(_, v)| v.len()));
            let folded = l.is_folded(&k2, at_rest);
            match ev.key {
                Key::Left if plain && !folded => l.toggle_fold(&k2),
                Key::Right if plain && folded => l.toggle_fold(&k2),
                _ => return false,
            }
            true
        })
}

/// A thread: the lead at the icons' x, the title, the meta line, the age at the right.
fn thread_row(t: &Theme, lab: &Lab, sec: Sec, th: &LabThread, i: usize, n: usize) -> El {
    let selected = lab.is_selected(&th.id);
    let hover = flag(lab, &format!("d-hover:{}", th.id));
    let under = under(t, selected);
    let project = lab.data.projects.get(th.project);
    let pname = project.map_or("", |p| p.name.as_str());
    let said = match sec {
        Sec::Needs => format!("Needs you: {}", need_words(&th.line)),
        Sec::Failed => format!("Failed: {}", th.line),
        Sec::Working => "Working".to_owned(),
        Sec::Snoozed => format!("Snoozed until {}", th.snoozed.clone().unwrap_or_default()),
        _ => String::new(),
    };
    let mut description = vec![];
    if !said.is_empty() {
        description.push(said);
    }
    if th.unread {
        description.push("Unread".to_owned());
    }
    description.push(format!("in {pname}"));
    if let Some(c) = th.cat.and_then(|c| lab.data.cats.get(c)) {
        description.push(format!("{}'s clowder", c.name));
    }
    if let Some(pr) = th.pr {
        description.push(format!("pull request {} {}", pr.number, pr_word(pr.state)));
    }
    if th.kittens > 0 {
        description.push(plural(th.kittens as usize, "kitten", "kittens"));
    }
    description.push(age(th.age_min));
    let r = row()
        .key(format!("lab-{}", th.id))
        .role("option")
        .label(th.title.clone())
        .description(description.join(", "))
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .w_full()
        .h(crate::sidebar::row_2(t))
        .pl(t.metrics.gap)
        .pr(t.space.at(2.0))
        .gap(t.metrics.gap)
        .center_y()
        .radius(t.radius.lg)
        .round_as(t);
    let r = row_look(t, r, selected, hover);
    // The lead sits on the title's line: the status mark while it says something the section does not (the ring while working,
    // the amber and red dots), else the unread dot.
    let title_h = t.ty.sm.line_height;
    let words_h = title_h + LINE_GAP + t.ty.xs.line_height;
    let top = (crate::sidebar::row_2(t) - words_h) / 2.0 + (title_h - SLOT) / 2.0;
    let mark = match th.state {
        _ if matches!(sec, Sec::Snoozed | Sec::Settled) => None,
        ThreadState::Working => Some(Mark::Working),
        ThreadState::NeedsYou => Some(Mark::NeedsYou),
        ThreadState::Failed => Some(Mark::Failed),
        _ => None,
    };
    let lead_in = match mark {
        Some(m) => crate::status_mark::glyph(t, m, MARK, under),
        None if th.unread => {
            let d = 7.0;
            let c = crate::ui::portrait::seen_on(t.identity().solid, t.identity().fg, under, crate::ui::portrait::DOT_CONTRAST);
            el().size(SLOT, SLOT).center().child(el().size(d, d).radius(d / 2.0).fill(c)).a11y_hidden()
        }
        None => el().size(SLOT, SLOT),
    };
    let lead = col().w(SLOT).h_full().child(el().key(format!("lab-{}-lead", th.id)).size(SLOT, SLOT).mt(top).child(lead_in).a11y_hidden());
    let title = text(th.title.clone()).key(format!("lab-{}-title", th.id)).font(weight(t.ty.sm, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().w_full().min_w(0.0).a11y_hidden();
    let words = col().grow(1.0).min_w(0.0).gap(LINE_GAP).child(title).child(meta(t, lab, sec, th, under));
    r.child(lead).child(words).on_press(Lab::select_press(th.id.clone()))
}

fn pr_word(s: PrState) -> &'static str {
    match s {
        PrState::Open => "open",
        PrState::Draft => "draft",
        PrState::Merged => "merged",
        PrState::Closed => "closed",
    }
}

/// The meta line: what is needed or what failed (or when a snoozed thread wakes), the cat's face, the project, the PR, the kittens;
/// the age at the right in House's 28 point slot. The project is left out while the filter is that project (every row is in it).
fn meta(t: &Theme, lab: &Lab, sec: Sec, th: &LabThread, under: Color) -> El {
    let faint = t.ink_faint();
    let muted = t.ink_muted();
    let dot = || text("·").font(t.ty.xs).color(faint).a11y_hidden();
    let mut parts: Vec<El> = Vec::new();
    let lead_words = match sec {
        Sec::Needs => Some((need_words(&th.line), crate::ui::portrait::seen_on(t.c.warning.fg, t.ink(), under, 4.5), true)),
        Sec::Failed => Some((fail_words(&th.line), crate::ui::portrait::seen_on(t.c.danger.fg, t.ink(), under, 4.5), true)),
        _ => None,
    };
    if let Some((w, ink, strong)) = lead_words {
        parts.push(text(w).font(weight(t.ty.xs, if strong { t.ty.medium } else { t.ty.regular })).color(ink).a11y_hidden());
    }
    if let Some(when) = th.snoozed.as_ref().filter(|_| sec == Sec::Snoozed) {
        parts.push(row().gap(3.0).center_y().child(glyph(&crate::icons::MOON, 12.0, muted)).child(text(when.clone()).font(tabular(t.ty.xs)).color(muted).a11y_hidden()));
    }
    // The cat and the project are one chip: the face, then the project's dot and name.
    let mut chip = row().gap(t.space.at(1.0)).center_y().min_w(0.0).shrink();
    let mut chip_has = false;
    if let Some(c) = th.cat.and_then(|c| lab.data.cats.get(c)) {
        chip = chip.child(face(t, &format!("lab-{}-face", th.id), &c.face));
        chip_has = true;
    }
    let project_filtered = lab.filter.starts_with("project:");
    if let Some(p) = lab.data.projects.get(th.project).filter(|_| !project_filtered) {
        let d = 6.0;
        chip = chip.child(el().size(d, d).radius(d / 2.0).fill(Lab::hue(t, p.hue, under)).a11y_hidden());
        // Beside what is needed and a cat's face there is no room for the name at 256 points ("m…" says nothing): the face and the
        // project's dot stay, the name is in the row's description.
        if !(lead_words_some(sec) && th.cat.is_some()) {
            chip = chip.child(text(p.name.clone()).font(t.ty.xs).color(muted).truncate().shrink().max_w(if lead_words_some(sec) { 92.0 } else { 112.0 }).a11y_hidden());
        }
        chip_has = true;
    }
    // Filtered to one project, the project's name would repeat on every row: the agent's last line takes its place (House's line 2).
    if project_filtered && !matches!(sec, Sec::Needs | Sec::Failed | Sec::Snoozed) && !th.line.is_empty() {
        chip = chip.child(text(th.line.clone()).font(t.ty.xs).color(muted).truncate().min_w(0.0).shrink().a11y_hidden());
        chip_has = true;
    }
    if chip_has {
        parts.push(chip);
    }
    if let Some(pr) = th.pr.filter(|_| !matches!(sec, Sec::Needs | Sec::Failed)) {
        let icon = if pr.state == PrState::Merged { &crate::icons::MERGED } else { &crate::icons::PULL_REQUEST };
        let ink = if matches!(pr.state, PrState::Draft | PrState::Closed) { faint } else { muted };
        parts.push(row().gap(2.0).center_y().child(glyph(icon, 12.0, ink)).child(text(format!("{}", pr.number)).font(tabular(t.ty.xs)).color(ink).a11y_hidden()));
    }
    if th.kittens > 0 && !matches!(sec, Sec::Needs | Sec::Failed) {
        parts.push(row().gap(2.0).center_y().child(glyph(&crate::icons::PAW, 12.0, muted)).child(text(th.kittens.to_string()).font(tabular(t.ty.xs)).color(muted).a11y_hidden()));
    }
    let mut line = row().gap(t.space.at(1.5)).center_y().min_w(0.0).grow(1.0).shrink();
    for (i, p) in parts.into_iter().enumerate() {
        if i > 0 {
            line = line.child(dot());
        }
        line = line.child(p);
    }
    row()
        .w_full()
        .h(t.ty.xs.line_height)
        .gap(t.space.at(1.5))
        .center_y()
        .min_w(0.0)
        .child(line)
        .child(row().key(format!("lab-{}-age", th.id)).w(crate::sidebar::AGE_SLOT).justify_end().child(text(age(th.age_min)).font(tabular(t.ty.xs)).color(faint).a11y_hidden()))
}

fn lead_words_some(sec: Sec) -> bool {
    matches!(sec, Sec::Needs | Sec::Failed)
}

/// A cat's face at 16 points: its 20 point portrait (the smallest tile) drawn at four fifths, in a 16 point box.
fn face(t: &Theme, key: &str, face: &str) -> El {
    let p = crate::faces::portrait(t, key, face, crate::ui::portrait::MIN);
    let off = (crate::ui::portrait::MIN - FACE) / 2.0;
    el().size(FACE, FACE).a11y_hidden().child(p.absolute(-off, -off).scale(FACE / crate::ui::portrait::MIN))
}

/// Nothing at all to show (no threads, or none the filter lets through): one calm line where Needs you would be.
fn calm(t: &Theme, lab: &Lab) -> El {
    let (head, sub) = if lab.data.threads.is_empty() {
        ("Nothing needs you", "Threads you start appear here.")
    } else {
        ("Nothing here", "No thread matches this filter.")
    };
    col()
        .key("lab-d-calm")
        .role("status")
        .label(format!("{head}. {sub}"))
        .w_full()
        .pl(t.metrics.gap)
        .pt(t.space.at(1.0))
        .gap(t.space.at(1.0))
        .child(
            row()
                .gap(t.metrics.gap)
                .center_y()
                .child(el().w(SLOT).h(SLOT).center().child(glyph(&crate::ui::icons::CIRCLE_CHECK, t.control.icon, t.ink_faint())))
                .child(text(head).key("lab-d-calm-head").font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).a11y_hidden()),
        )
        .child(row().pl(SLOT + t.metrics.gap).child(text(sub).font(t.ty.xs).color(t.ink_faint()).a11y_hidden()))
}

/// The foot: the five-hour usage card (a bar and "resets 17:00"), then Settings.
fn foot(t: &Theme, lab: &Lab, row_gap: f32) -> El {
    let (used, resets) = usage(lab);
    let pct = (used * 100.0).round() as u32;
    // The card's own lift: the floating surface in light, a step above the panel in dark (never the darker ground, which reads as a
    // hole in the card).
    let fill = if t.dark { rune_ui_style::mix(crate::sidebar::panel_bg(t), Color::WHITE, 0.045) } else { t.c.floating.bg };
    // The bar in the identity teal, amber past 85% (the Needs you dot's own amber).
    let ink = if used >= 0.85 {
        crate::status_mark::ink(t, Mark::NeedsYou, fill).unwrap_or(t.c.warning.fg)
    } else {
        crate::ui::portrait::seen_on(t.identity().solid, t.ink(), fill, crate::ui::portrait::DOT_CONTRAST)
    };
    let bar = rune_ui_style::paint(row().grow(1.0).h(4.0).radius(2.0), &t.mat.well.base).child(el().w_frac(used.clamp(0.0, 1.0)).h(4.0).radius(2.0).fill(ink)).a11y_hidden();
    let head = row()
        .w_full()
        .center_y()
        .child(text("5-hour limit").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).grow(1.0).a11y_hidden())
        .child(text(format!("resets {resets}")).key("lab-d-usage-resets").font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    let meter = row().w_full().gap(t.space.at(2.0)).center_y().child(bar).child(row().w(crate::sidebar::AGE_SLOT).justify_end().child(text(format!("{pct}%")).key("lab-d-usage-pct").font(tabular(t.ty.xs)).color(t.ink_muted()).a11y_hidden()));
    let card = col()
        .key("lab-d-usage")
        .role("button")
        .label("5-hour limit")
        .description(format!("{pct}% used, resets at {resets}"))
        .focusable(true)
        .press_on_return()
        .w_full()
        .px(t.metrics.gap)
        .pr(t.space.at(2.0))
        .py(t.space.at(2.0))
        .gap(t.space.at(1.5))
        .radius(t.radius.lg)
        .round_as(t)
        .fill(fill)
        .border(1.0, t.c.line)
        .child(head)
        .child(meter)
        .on_press(Lab::select_press("usage"));
    let mut m = t.mat.row.clone();
    m.selected = Delta::new();
    let card = paint_state(card, &m, States::default());
    let settings = SidebarItem::<App>::new("lab-d-settings", "Settings").icon(&crate::ui::icons::GEAR).selected(lab.is_selected("settings")).on_press(Lab::select_press("settings")).build(t);
    col().key("lab-d-foot").w_full().px(t.space.at(2.0)).pt(t.space.at(2.0)).pb(t.space.at(2.0)).gap(row_gap + t.space.at(1.5)).child(card).child(settings)
}

/// The `sidebar-lab-d-*` scenes (named so the structure test treats them as the lab): option D on fake data, the overlay folded to its pill so the sidebar is what shows. `which`: `power` (a
/// Needs you row selected, a Working row under the pointer), `empty`, `new`, `extreme`, `project` (one project's chip), `cats`,
/// `open` (every fold open, every "Show more" pressed), `focus` (the keyboard on a row).
pub fn scene(s: &mut App, which: &str) {
    let preset = match which {
        "empty" => super::Preset::Empty,
        "new" => super::Preset::NewUser,
        "extreme" => super::Preset::Extreme,
        _ => super::Preset::Power,
    };
    let mut lab = Lab::new(preset);
    lab.option = super::Opt::D;
    lab.collapsed = true;
    match which {
        "project" => lab.filter = format!("project:{}", lab.data.projects[0].id),
        "cats" => lab.filter = "cats".to_owned(),
        _ => {}
    }
    let secs: Vec<(Sec, Vec<String>)> = sections(&lab).into_iter().map(|(s, v)| (s, v.into_iter().map(|t| t.id.clone()).collect())).collect();
    let first = |sec: Sec, k: usize| secs.iter().find(|(x, _)| *x == sec).and_then(|(_, v)| v.get(k).cloned());
    match which {
        "power" | "extreme" => {
            lab.selected = first(Sec::Needs, 1);
            if let Some(id) = first(Sec::Working, 1) {
                lab.flipped.insert(format!("d-hover:{id}"));
            }
        }
        "project" => lab.selected = first(Sec::Today, 0),
        "open" => {
            lab.set_fold_all(false);
            for sec in Sec::ALL {
                lab.flipped.insert(format!("d-more:{}", sec.id()));
            }
        }
        "focus" => {
            if let Some(id) = first(Sec::Working, 0) {
                s.focus_next = Some(format!("lab-{id}"));
                s.focus_quiet = false;
            }
        }
        _ => {}
    }
    s.lab = Some(Box::new(lab));
}
