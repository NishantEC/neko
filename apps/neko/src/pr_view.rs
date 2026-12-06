//! Pull requests, drawn (docs/knowledge/pull-requests.md): Open pull request… beside Land, the sheet, the card in the thread ("Opened
//! acme/web#12 · Draft · Open on GitHub"), the Overview's row (state, checks, review, conflicts, Push, Stop watching) and the Project
//! page's section (Ready or Draft, React or Ignore for each kind of news, how often to look, pushing by itself). Flat content with
//! hairlines: no shadow.

use neko_protocol::pr::{INTERVAL_DEFAULT, PrChecks, PrSettings, PrState, PullRequest, Reaction};
use neko_protocol::{Part, PartBody, TaskId, Workspace};
use rune::{El, Tx, col, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::pane_view::section;
use crate::state::App;
use crate::ui::agent::mono;
use crate::ui::base::{Shape, Theme};
use crate::ui::button::Button;
use crate::ui::dialog::Dialog;
use crate::ui::input::Input;
use crate::ui::segmented_control::SegmentedControl;
use crate::ui::switch::Switch;

fn dot(t: &Theme) -> El {
    text("\u{b7}").font(t.ty.sm).color(t.ink_faint()).mx(t.space.at(1.0)).a11y_hidden()
}

/// "Open on GitHub": the pull request in the person's browser. Neko never merges; this is where that is done.
fn open_on_github(t: &Theme, key: String, url: String) -> El {
    Button::<App>::new(key, "Open on GitHub").variant(ButtonVariant::Ghost).size(Size::Sm).build(t).on_press_tx(move |_: &mut App, tx: &mut Tx| {
        let _ = tx.open_url_then(&url, |_: &mut App, _, _| {});
    })
}

/// What stands where Merge into main and Squash would be while a pull request is open.
pub fn land_line(t: &Theme, prefix: &str, pr: &PullRequest) -> El {
    let key = format!("{prefix}-land-pr");
    let words = "This thread has a pull request: merge it on GitHub";
    row()
        .key(key.clone())
        .role("group")
        .label(words)
        .w_full()
        .min_h(t.control.md)
        .gap(t.space.at(2.0))
        .center_y()
        .flex_wrap()
        .child(text(words).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).shrink().a11y_hidden())
        // The Overview has a Pull request section right below with its own button: one, not two.
        .children((prefix != "overview").then(|| open_on_github(t, format!("{key}-open"), pr.url.clone())))
}

/// "Watching acme/web#12" with Stop watching, or "Not watching" with Watch again.
fn watching_line(t: &Theme, key: &str, task: &TaskId, pr: &PullRequest) -> Option<El> {
    if pr.state.over() {
        return None;
    }
    let (task, id, on) = (task.clone(), pr.id.clone(), pr.watching);
    let words = if on { format!("Watching {}", pr.name()) } else { format!("Not watching {}", pr.name()) };
    let label = if on { "Stop watching" } else { "Watch again" };
    Some(
        row()
            .key(format!("{key}-watching"))
            .role("group")
            .label(words.clone())
            .w_full()
            .min_h(t.control.md)
            .gap(0.0)
            .center_y()
            .flex_wrap()
            .child(text(words).font(t.ty.sm).color(t.ink_faint()).a11y_hidden())
            .child(dot(t))
            .child(Button::<App>::new(format!("{key}-watch"), label).variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.press_watch_pr(&task, &id, !on)).build(t)),
    )
}

/// The card in the thread: "Opened acme/web#12 · Draft · Open on GitHub", then how it stands and what is being watched.
pub fn card(s: &App, t: &Theme, p: &Part) -> Option<El> {
    let PartBody::PullRequest { pr } = &p.body else { return None };
    // Only the newest card of a thread watches; an older one (a closed pull request, a newer one opened) is a line.
    let newest = s.newest_pr(&p.task).is_some_and(|n| n.id == pr.id);
    let key = crate::task_view::kk(format!("pr-card-{}", p.seq));
    let words = pr.line();
    let ink = if pr.state.over() { t.ink_faint() } else { t.ink_muted() };
    let mut line = row().key(key.clone()).role("group").label(words.clone()).w_full().min_h(t.control.md).gap(0.0).center_y().flex_wrap().child(text(words).font(t.ty.sm).color(ink).a11y_hidden());
    // The Overview, when it is on screen, has the newest pull request's button and its watching line: said there, not twice.
    let overview_shows = newest && s.pane_visible() && s.pane_root().is_some_and(|r| s.tab_of(&r) == crate::pane::Tab::Overview);
    if !overview_shows {
        line = line.child(dot(t)).child(open_on_github(t, format!("{key}-open"), pr.url.clone()));
    }
    let mut out = col().w_full().gap(0.0).child(line);
    if newest && !pr.state.over() {
        let mut facts = pr.status_words();
        if let Some(why) = &pr.trouble {
            facts = why.clone();
        }
        out = out.child(text(facts).key(format!("{key}-status")).role("note").font(t.ty.sm).color(if pr.trouble.is_some() { t.c.warning.fg } else { t.ink_faint() }).wrap().min_w(0.0));
        if !overview_shows {
            out = out.children(watching_line(t, &key, &p.task, pr));
        }
    }
    Some(crate::turn::settling(out).my(t.space.at(1.0)))
}

fn state_ink(t: &Theme, pr: &PullRequest) -> rune::Color {
    match (pr.state, pr.checks) {
        (PrState::Merged | PrState::Closed, _) => t.ink_faint(),
        (_, PrChecks::Failing) => t.c.danger.fg,
        _ => t.ink(),
    }
}

/// The Overview's pull request row: the state, the checks, the review and conflicts, and what can be pressed.
pub fn overview(s: &App, t: &Theme, root: &TaskId) -> Option<El> {
    let pr = s.newest_pr(root)?;
    let key = "pane-pr";
    let mut rows: Vec<El> = Vec::new();
    rows.push(
        row()
            .key(format!("{key}-name"))
            .w_full()
            .gap(t.space.at(1.5))
            .center_y()
            .child(text(pr.name()).font(weight(t.ty.sm, t.ty.semibold)).color(state_ink(t, pr)).truncate_middle().min_w(0.0).shrink().a11y_hidden())
            .child(text(format!("\u{b7} {}", pr.state.word())).font(t.ty.sm).color(t.ink_muted()).a11y_hidden()),
    );
    if !pr.state.over() {
        let mut facts = vec![pr.checks.word().to_owned()];
        if pr.review != neko_protocol::pr::PrReview::None {
            facts.push(pr.review.word().to_owned());
        }
        if pr.conflicts {
            facts.push("Conflicts with the base".to_owned());
        }
        let words = facts.join(" \u{b7} ");
        let ink = if pr.checks == PrChecks::Failing || pr.conflicts { t.c.danger.fg } else { t.ink_muted() };
        rows.push(text(words).key(format!("{key}-facts")).role("note").font(t.ty.sm).color(ink).wrap().min_w(0.0));
        if !pr.failing.is_empty() {
            rows.push(text(format!("Failing: {}", pr.failing.join(", "))).key(format!("{key}-failing")).role("note").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
        }
        if let Some(why) = &pr.trouble {
            rows.push(text(why.clone()).key(format!("{key}-trouble")).role("note").font(t.ty.sm).color(t.c.warning.fg).wrap().min_w(0.0));
        }
    }
    let mut actions = row().key(format!("{key}-actions")).w_full().gap(t.space.at(2.0)).center_y().flex_wrap();
    actions = actions.child(open_on_github(t, format!("{key}-open"), pr.url.clone()));
    if pr.can_push() {
        let (task, id) = (root.clone(), pr.id.clone());
        let busy = s.busy_words(root).is_some() || pr.push_why.is_some();
        let label = if pr.unpushed == 1 { "Push 1 commit".to_owned() } else { format!("Push {} commits", pr.unpushed) };
        actions = actions.child(Button::<App>::new(format!("{key}-push"), label).variant(ButtonVariant::Secondary).size(Size::Sm).disabled(busy).on_press(move |s: &mut App| s.press_push_pr(&task, &id)).build(t));
    }
    rows.push(actions);
    if pr.can_push() {
        let why = pr.push_why.clone().unwrap_or_else(|| "These commits are only in your copy. Push sends them to the pull request.".to_owned());
        rows.push(text(why).key(format!("{key}-push-why")).role("note").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    }
    rows.extend(watching_line(t, key, root, pr));
    Some(section(t, key, "Pull request", None, rows))
}

/// Open pull request… next to Land, for a thread with a branch to open one for; or, when gh is missing or not signed in, why not.
pub fn open_row(s: &App, t: &Theme, root: &TaskId, prefix: &str) -> Option<El> {
    let plan = s.pr_offer(root)?;
    let can = s.pr_can_open(root);
    let task = root.clone();
    let key = format!("{prefix}-pr");
    let button = Button::<App>::new(format!("{key}-open"), "Open pull request\u{2026}").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(!can).on_press(move |s: &mut App| s.press_open_pr(&task)).build(t);
    let mut c = col().key(format!("{key}-row")).role("group").label(format!("Open a pull request on {}", plan.repo)).w_full().gap(t.space.at(1.5));
    c = c.child(
        row()
            .w_full()
            .gap(t.space.at(2.0))
            .center_y()
            .flex_wrap()
            .child(button)
            .child(text(format!("on github.com/{}", plan.repo)).font(t.ty.sm).color(t.ink_faint()).truncate_middle().min_w(0.0).shrink().a11y_hidden()),
    );
    if let Some(why) = plan.why.clone().or_else(|| s.busy_words(root).map(str::to_owned)) {
        c = c.child(text(why).key(format!("{key}-why")).role("note").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    Some(c)
}

/// The Open sheet: the title (editable), the description Neko wrote, Ready for review or Draft, the base, and exactly what pressing Open does.
pub fn sheet(s: &App, t: &Theme, layer: &mut Vec<El>) {
    let Some(sheet) = &s.ship.pr.sheet else { return };
    let plan = &sheet.plan;
    let described = format!("Neko wrote this from the thread's title, its {} and the files they changed. Change anything.", neko_protocol::words::plural(plan.commits as usize, "commit", "commits"));
    let field = Input::new("pr-title", &sheet.title, |s: &mut App| &mut s.ship.pr.sheet.as_mut().expect("sheet").title).name("Title").placeholder("What this changes").on_submit(|s: &mut App| s.send_open_pr()).build(t);
    let editor = rune::text_input(&sheet.body, t.ty.sm)
        .key("pr-body-input")
        .w_full()
        .h_full()
        .color(t.ink())
        .placeholder("What this changes and why", t.ink_faint())
        .caret(t.ink(), t.c.accent.fg.alpha(0.28))
        .label("Description")
        .on_edit(rune::edit_access(|s: &mut App| &mut s.ship.pr.sheet.as_mut().expect("sheet").body));
    let body = col().key("pr-body-box").w_full().gap(t.space.at(1.0)).child(text("Description").font(t.ty.sm).color(t.ink_muted())).child(
        col().key("pr-body").w_full().h(150.0).px(t.space.at(2.5)).py(t.space.at(2.0)).radius(t.radius.md).round_as(t).border(0.5, t.c.line).scroll(rune::ScrollSpec { stick_bottom: false }).child(editor),
    );
    let kind = SegmentedControl::<App>::new("pr-draft", "Open as", &["Ready for review", "Draft"], usize::from(sheet.draft)).full().on_change(|s: &mut App, i| s.set_pr_sheet_draft(i == 1)).build(t);
    let mut dialog = Dialog::<App>::new("pr", "Open a pull request").description(described).width(460.0).child(field).child(body).child(kind);
    if plan.bases.len() > 1 {
        let items: Vec<&str> = plan.bases.iter().map(String::as_str).collect();
        let at = plan.bases.iter().position(|b| b == &sheet.base).unwrap_or(0);
        let names = plan.bases.clone();
        let base = SegmentedControl::<App>::new("pr-base", "Into", &items, at).full().on_change(move |s: &mut App, i| {
            if let Some(b) = names.get(i) {
                s.set_pr_sheet_base(b);
            }
        });
        dialog = dialog.child(col().w_full().gap(t.space.at(1.0)).child(text("Into").font(t.ty.sm).color(t.ink_muted())).child(base.build(t)));
    }
    // Exactly what pressing Open does, in one sentence.
    dialog = dialog.child(text(plan.will(&plan.branch, &sheet.base)).key("pr-will").role("note").font(t.ty.sm).color(t.ink()).wrap().min_w(0.0));
    if let Some(said) = &sheet.error {
        dialog = dialog.child(
            col()
                .key("pr-error")
                .role("alert")
                .label(said.clone())
                .w_full()
                .px(t.space.at(2.5))
                .py(t.space.at(2.0))
                .radius(t.radius.md)
                .border(0.5, t.c.danger.fg)
                .child(text(said.clone()).font(mono(t, t.ty.xs)).color(t.c.danger.fg).wrap().min_w(0.0).a11y_hidden()),
        );
    }
    let cancel = Button::<App>::new("pr-cancel", "Cancel").variant(ButtonVariant::Secondary).on_press(|s: &mut App| s.close_pr_sheet()).build(t);
    let go = Button::<App>::new("pr-go", if sheet.draft { "Open draft" } else { "Open pull request" }).disabled(sheet.title.text.trim().is_empty() || sheet.busy).on_press(|s: &mut App| s.send_open_pr()).build(t);
    dialog.footer(vec![cancel, go]).open(true).on_close(|s: &mut App| s.close_pr_sheet()).build(t, layer);
}

fn react_row(t: &Theme, ws: &str, key: &str, label: &str, what: &str, now: Reaction, set: fn(&mut PrSettings, Reaction)) -> El {
    let w = ws.to_owned();
    let seg = SegmentedControl::<App>::new(format!("project-pr-{key}"), label.to_owned(), &["React", "Ignore"], usize::from(now == Reaction::Ignore)).size(Size::Sm).on_change(move |s: &mut App, i| {
        let w = w.clone();
        s.change_pr_settings(&w, |p| set(p, if i == 0 { Reaction::React } else { Reaction::Ignore }));
    });
    row()
        .key(format!("project-pr-{key}-row"))
        .my(t.space.at(1.5))
        .role("group")
        .label(format!("{label}: {}", if now == Reaction::React { "React" } else { "Ignore" }))
        .w_full()
        .gap(t.space.at(2.0))
        .center_y()
        .min_h(t.control.lg)
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(text(label.to_owned()).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).a11y_hidden()).child(text(what.to_owned()).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0).a11y_hidden()))
        .child(seg.build(t))
}

/// "every minute", "every 2 minutes", "every 30 seconds".
pub fn interval_words(secs: u64) -> String {
    match secs {
        60 => "every minute".to_owned(),
        s if s % 60 == 0 => format!("every {} minutes", s / 60),
        s => format!("every {s} seconds"),
    }
}

/// The Pull requests section of a project's page.
pub fn project_section(s: &App, t: &Theme, w: &Workspace) -> El {
    let key = "project-pr";
    let settings = s.ship.pr.settings.get(&w.id).cloned().unwrap_or_default();
    let ws = w.id.clone();
    let mut rows: Vec<El> = Vec::new();
    let a = ws.clone();
    rows.push(
        row()
            .key("project-pr-open-as-row")
            .my(t.space.at(1.5))
            .role("group")
            .label("Open pull requests as")
            .w_full()
            .gap(t.space.at(2.0))
            .center_y()
            .min_h(t.control.lg)
            .child(col().grow(1.0).min_w(0.0).gap(1.0).child(text("Open pull requests as").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).a11y_hidden()).child(text("What the sheet starts on. Neko opens one only when you press Open.").font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0).a11y_hidden()))
            .child(SegmentedControl::<App>::new("project-pr-draft", "Open pull requests as", &["Ready for review", "Draft"], usize::from(settings.draft)).size(Size::Sm).on_change(move |s: &mut App, i| {
                let a = a.clone();
                s.change_pr_settings(&a, |p| p.draft = i == 1);
            }).build(t)),
    );
    rows.push(react_row(t, &ws, "ci", "CI results", "A check failed on the newest commit: wake the thread with the failing checks and the end of their log.", settings.ci, |p, r| p.ci = r));
    rows.push(react_row(t, &ws, "review", "Review comments", "A new comment or a review that asks for changes: wake the thread with the comments and where they are.", settings.review, |p, r| p.review = r));
    rows.push(react_row(t, &ws, "conflicts", "Conflict response", "The pull request no longer merges into its base: wake the thread with the files that conflict.", settings.conflicts, |p, r| p.conflicts = r));
    let b = ws.clone();
    let auto = settings.auto_push;
    rows.push(Switch::<App>::new("project-pr-auto-push", "Push fixes to the pull request automatically", auto).show_label().on_toggle(move |s: &mut App| s.change_pr_settings(&b, |p| p.auto_push = !auto)).build(t));
    rows.push(
        text(if auto { "After a woken run commits, Neko pushes its new commits to the branch." } else { "Off. Pushing sends your work out, so Push on the pull request waits for your press." })
            .key("project-pr-auto-push-why")
            .font(t.ty.sm)
            .color(t.ink_faint())
            .wrap()
            .min_w(0.0),
    );
    let (down, up, c1, c2) = (ws.clone(), ws.clone(), settings.interval_secs, settings.interval_secs);
    let step = |t: &Theme, k: &str, label: &str, on: Box<dyn Fn(&mut App)>| Button::<App>::new(format!("project-pr-interval-{k}"), label.to_owned()).variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| on(s)).build(t);
    rows.push(
        row()
            .key("project-pr-interval")
            .role("group")
            .label(format!("Look at GitHub {}", interval_words(settings.interval_secs)))
            .w_full()
            .gap(t.space.at(2.0))
            .center_y()
            .min_h(t.control.lg)
            .child(text(format!("Look at GitHub {} while Neko runs", interval_words(settings.interval_secs))).font(t.ty.sm).color(t.ink_muted()).grow(1.0).min_w(0.0).wrap().a11y_hidden())
            .child(step(t, "less", "Less often", Box::new(move |s| s.change_pr_settings(&down, |p| p.interval_secs = (c1 * 2).min(neko_protocol::pr::INTERVAL_MAX))))
            )
            .child(step(t, "more", "More often", Box::new(move |s| s.change_pr_settings(&up, |p| p.interval_secs = (c2 / 2).max(neko_protocol::pr::INTERVAL_MIN))))),
    );
    if settings.interval_secs != INTERVAL_DEFAULT {
        let r = ws.clone();
        rows.push(Button::<App>::new("project-pr-interval-reset", "Back to every minute").variant(ButtonVariant::Link).size(Size::Sm).on_press(move |s: &mut App| s.change_pr_settings(&r, |p| p.interval_secs = INTERVAL_DEFAULT)).build(t));
    }
    rows.push(text("It looks with your own gh, backs off while nothing changes and stops when the pull request is merged or closed. Neko never merges one.").key("project-pr-note").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    section(t, key, "Pull requests", None, rows)
}
