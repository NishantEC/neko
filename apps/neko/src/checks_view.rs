//! Checks, drawn (docs/knowledge/checks.md): the Proof card a run that had checks ends with, the one quiet offer to turn them on, and the
//! Project page's Checks section. Flat content with hairlines, no shadow; the card says only what the results say.

use neko_protocol::checks::{CheckResult, CheckState, MAX_ROUNDS, MAX_TIMEOUT_SECS, MIN_TIMEOUT_SECS, ProofState, ProjectChecks};
use neko_protocol::{Part, PartBody, Workspace};
use rune::{El, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::pane_view::section;
use crate::state::App;
use crate::ui::agent::{FoldLine, caption, mono, pre};
use crate::ui::base::{Shape, Theme, glyph};
use crate::ui::button::Button;
use crate::ui::icons;
use crate::ui::input::Input;
use crate::ui::switch::Switch;

/// The mark for one check's state.
fn state_mark(t: &Theme, s: CheckState) -> El {
    use crate::status_mark::Mark;
    let m = match s {
        CheckState::Waiting => Mark::Queued,
        CheckState::Running => Mark::Working,
        CheckState::Passed => Mark::Done,
        CheckState::Failed | CheckState::TimedOut | CheckState::Broken => Mark::Failed,
        CheckState::Stopped => Mark::Waiting,
    };
    crate::status_mark::glyph(t, m, t.control.icon, crate::sidebar::panel_bg(t))
}

/// What a check's line says besides its name: how it ended, and how long.
fn result_words(r: &CheckResult) -> String {
    match r.state {
        CheckState::Waiting => "waiting".to_owned(),
        CheckState::Running => format!("running, {}", r.took()),
        CheckState::Passed => format!("passed, {}", r.took()),
        CheckState::Failed => format!("failed{}, {}", r.exit.map(|c| format!(" (exit {c})")).unwrap_or_default(), r.took()),
        CheckState::TimedOut => format!("ran past its time limit, {}", r.took()),
        CheckState::Stopped => "stopped".to_owned(),
        CheckState::Broken => "could not start".to_owned(),
    }
}

fn result_line(s: &App, t: &Theme, key: &str, r: &CheckResult) -> El {
    let k = format!("{key}-{}", r.name);
    let open = s.is_open(&k);
    let flip = k.clone();
    let mut line = FoldLine::<App>::new(k.clone(), format!("{}, {}", r.name, result_words(r)), open).words(text(r.name.clone()).font(t.ty.base).color(if r.state.bad() { t.ink() } else { t.ink_muted() }).truncate().min_w(0.0).shrink()).lead(state_mark(t, r.state)).on_toggle(move |s: &mut App| s.flip(&flip));
    if matches!(r.state, CheckState::Passed | CheckState::Failed | CheckState::TimedOut) {
        line = line.meta(r.took());
    }
    let mut body = Vec::new();
    if open {
        body.push(text(r.command.clone()).key(format!("{k}-command")).font(mono(t, t.ty.sm)).color(t.ink_faint()).wrap().min_w(0.0).selectable(true));
        if r.output.trim().is_empty() {
            body.push(text("It printed nothing.").font(t.ty.sm).color(t.ink_faint()));
        } else {
            body.push(caption(t, "Output"));
            body.push(pre(t, &format!("{k}-output"), &r.output, if r.state.bad() { t.c.danger.fg } else { t.ink_muted() }, 240.0));
        }
    }
    let mut out = col().w_full().gap(0.0).child(line.build(t, body));
    if let Some(w) = r.changed_words() {
        out = out.child(text(w).key(format!("{k}-changed")).font(t.ty.sm).color(t.ink_faint()).pl(t.space.at(1.5) + t.control.icon + t.metrics.gap).wrap().min_w(0.0));
    }
    out
}

/// The card for a Checks part, or None for any other part.
pub fn card(s: &App, t: &Theme, p: &Part) -> Option<El> {
    let PartBody::Checks { proof } = &p.body else { return None };
    let key = crate::task_view::kk(format!("checks-{}", p.seq));
    let headline = proof.headline();
    // Which try it is: from the second on, and a first one that failed (one that passed has nothing to count).
    let failed = proof.state == ProofState::Done && !proof.passed();
    let tries = (proof.round > 1 || failed).then(|| format!("Try {} of {}", proof.round.max(1), MAX_ROUNDS));
    let name = match &tries {
        Some(w) => format!("{headline}. {w}"),
        None => headline.clone(),
    };
    let mut card = col().key(key.clone()).role("group").label(name).w_full().px(t.space.at(3.0)).py(t.space.at(2.5)).gap(t.space.at(1.5)).radius(t.radius.lg).round_as(t).border(0.5, t.c.line);
    let lead = match proof.state {
        ProofState::Offer => glyph(&icons::SHIELD, t.control.icon, t.ink_faint()),
        ProofState::Running => state_mark(t, CheckState::Running),
        ProofState::Done if proof.passed() => state_mark(t, CheckState::Passed),
        ProofState::Done if proof.results.iter().any(|r| r.state == CheckState::Stopped) => state_mark(t, CheckState::Stopped),
        ProofState::Done => state_mark(t, CheckState::Failed),
    };
    let mut head = row().key(format!("{key}-head")).w_full().gap(t.metrics.gap).center_y().child(row().size(t.control.icon, t.control.icon).center().child(lead));
    head = head.child(text(headline).key(format!("{key}-title")).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0).shrink().a11y_hidden());
    if let Some(w) = tries {
        head = head.child(text(w).key(format!("{key}-try")).font(t.ty.sm).color(t.ink_faint()).a11y_hidden());
    }
    head = head.child(el().grow(1.0));
    if proof.state == ProofState::Running {
        let task = p.task.clone();
        head = head.child(crate::controls::Control::<App>::new(format!("{key}-stop"), "Stop").name("Stop checks").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.stop_task(&task)).build(t));
    }
    card = card.child(head);
    match proof.state {
        ProofState::Offer => {
            card = card.child(text("They run commands from the project, so they stay off until you turn them on. Turn them on or off any time on the project's page.").key(format!("{key}-why")).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
            if !s.checks_answered.contains(&p.id) {
                let (ws, id, id2) = (s.tasks.iter().find(|x| x.id == p.task).map(|x| x.workspace.clone()).unwrap_or_default(), p.id.clone(), p.id.clone());
                let on = Button::<App>::new(format!("{key}-on"), "Turn on").variant(ButtonVariant::Default).size(Size::Sm).on_press(move |s: &mut App| s.turn_on_checks_from_offer(&ws, &id)).build(t);
                let not = Button::<App>::new(format!("{key}-not-now"), "Not now").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.dismiss_checks_offer(&id2)).build(t);
                card = card.child(row().key(format!("{key}-actions")).w_full().gap(t.space.at(2.0)).center_y().child(on).child(not));
            }
        }
        _ => {
            for r in &proof.results {
                card = card.child(result_line(s, t, &key, r));
            }
        }
    }
    Some(crate::turn::settling(card).my(t.space.at(1.0)))
}

// ---- The Project page's Checks -----------------------------------------------------------------------------------------------------

fn minutes(secs: u64) -> String {
    if secs.is_multiple_of(60) { format!("{} min", secs / 60) } else { format!("{secs} s") }
}

fn timeout_row(t: &Theme, ws: &str, c: &ProjectChecks) -> El {
    let step = 300u64;
    let (a, b) = (ws.to_owned(), ws.to_owned());
    let (less, more) = (c.timeout_secs.saturating_sub(step).max(MIN_TIMEOUT_SECS), (c.timeout_secs + step).min(MAX_TIMEOUT_SECS));
    let minus = Button::<App>::new("project-checks-less", "Shorter").variant(ButtonVariant::Ghost).size(Size::Sm).icon(&icons::MINUS).disabled(c.timeout_secs <= MIN_TIMEOUT_SECS).on_press(move |s: &mut App| s.set_checks_timeout(&a, less)).build(t);
    let plus = Button::<App>::new("project-checks-more", "Longer").variant(ButtonVariant::Ghost).size(Size::Sm).icon(&icons::PLUS).disabled(c.timeout_secs >= MAX_TIMEOUT_SECS).on_press(move |s: &mut App| s.set_checks_timeout(&b, more)).build(t);
    row()
        .key("project-checks-timeout")
        .w_full()
        .gap(t.space.at(2.0))
        .center_y()
        .child(text(format!("Each check may run {}", minutes(c.timeout_secs))).key("project-checks-timeout-words").font(t.ty.sm).color(t.ink_muted()).min_w(0.0).shrink())
        .child(minus)
        .child(plus)
}

fn form(s: &App, t: &Theme) -> Option<El> {
    let f = s.checks_form.as_ref()?;
    let name = Input::new("project-check-name", &f.name, |s: &mut App| &mut s.checks_form.as_mut().expect("the form is open").name).name("Name").placeholder("lint").build(t);
    let command = Input::new("project-check-command", &f.command, |s: &mut App| &mut s.checks_form.as_mut().expect("the form is open").command).name("Command").placeholder("npm run lint").on_submit(|s: &mut App| s.save_check()).build(t);
    let label = |w: &str| text(w.to_owned()).role("heading").level(3).font(weight(t.ty.sm, t.ty.medium)).color(t.ink());
    let mut c = col()
        .key("project-check-form")
        .role("group")
        .label(if f.id.is_some() { "Edit command" } else { "Add command" })
        .w_full()
        .gap(t.space.at(2.0))
        .px(t.space.at(3.0)).py(t.space.at(3.0))
        .radius(t.radius.lg)
        .round_as(t)
        .border(0.5, t.c.line)
        .child(label("Name"))
        .child(name)
        .child(label("Command"))
        .child(command)
        .child(text("It runs in the thread's folder, one after another with the others.").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    if let Some(e) = &f.error {
        c = c.child(text(e.clone()).key("project-check-error").role("status").font(t.ty.sm).color(t.c.danger.fg).wrap().min_w(0.0));
    }
    let save = Button::<App>::new("project-check-save", "Save").variant(ButtonVariant::Default).size(Size::Sm).on_press(|s: &mut App| s.save_check()).build(t);
    let cancel = Button::<App>::new("project-check-cancel", "Cancel").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.close_check_form()).build(t);
    Some(c.child(row().gap(t.space.at(2.0)).child(save).child(cancel)))
}

/// The Checks section of a project's page.
pub fn project_section(s: &App, t: &Theme, w: &Workspace) -> El {
    let key = "project-checks";
    let Some(c) = s.project_checks.get(&w.id) else {
        return section(t, key, "Checks", None, vec![text(if w.missing { "The folder is not there, so there is nothing to read." } else { "Reading the folder…" }).key("project-checks-loading").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0)]);
    };
    let ws = w.id.clone();
    let on = c.on;
    let ws2 = ws.clone();
    let master = Switch::<App>::new("project-checks-on", "Run checks after a run", on).show_label().on_toggle(move |s: &mut App| s.set_checks_on(&ws2, !on)).build(t);
    let mut rows: Vec<El> = vec![master];
    rows.push(text(if on { "After a run that changed files, Neko runs these one after another in the thread's folder and sends what failed back to the agent, up to 3 tries." } else { "Off. These run commands from this project, code you did not write this minute, so Neko runs none until you turn this on." }).key("project-checks-why").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    if c.checks.is_empty() {
        rows.push(text("No checks found. Add a command to use as one.").key("project-checks-empty").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    }
    for k in &c.checks {
        let (a, b, d, id1, id2, id3) = (ws.clone(), ws.clone(), ws.clone(), k.id.clone(), k.id.clone(), k.id.clone());
        let enabled = k.enabled;
        let sw = Switch::<App>::new(format!("project-check-{}-on", k.id), format!("Run {}", k.name), enabled && on).disabled(!on).on_toggle(move |s: &mut App| s.set_check_enabled(&a, &id1, !enabled)).build(t);
        let edit = Button::<App>::new(format!("project-check-{}-edit", k.id), "Edit").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.open_check_form(&b, Some(&id2))).build(t);
        let remove = Button::<App>::new(format!("project-check-{}-remove", k.id), "Remove").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.remove_check(&d, &id3)).build(t);
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(1.0)
            .child(row().gap(t.space.at(2.0)).center_y().child(text(k.name.clone()).font(weight(t.ty.sm, t.ty.medium)).color(if enabled && on { t.ink() } else { t.ink_muted() }).truncate().min_w(0.0).shrink().a11y_hidden()).child(text(k.source.words()).font(t.ty.xs).color(t.ink_faint()).a11y_hidden()))
            .child(text(k.command.clone()).key(format!("project-check-{}-command", k.id)).font(mono(t, t.ty.xs)).color(t.ink_faint()).truncate_middle().min_w(0.0).a11y_hidden());
        rows.push(row().key(format!("project-check-{}", k.id)).role("group").label(format!("{}, {}, {}", k.name, k.command, if enabled && on { "on" } else { "off" })).w_full().gap(t.space.at(2.0)).center_y().min_h(t.control.lg).child(sw).child(words).child(edit).child(remove));
    }
    if let Some(f) = form(s, t) {
        rows.push(f);
    } else {
        let a = ws.clone();
        let mut actions = row().gap(t.space.at(2.0)).center_y().pt(t.space.at(1.0)).child(Button::<App>::new("project-checks-add", "Add command\u{2026}").variant(ButtonVariant::Secondary).size(Size::Sm).icon(&icons::PLUS).on_press(move |s: &mut App| s.open_check_form(&a, None)).build(t));
        if c.custom {
            let r = ws.clone();
            actions = actions.child(Button::<App>::new("project-checks-reset", "Use what Neko reads").variant(ButtonVariant::Link).size(Size::Sm).on_press(move |s: &mut App| s.reset_checks(&r)).build(t));
        }
        rows.push(actions);
    }
    rows.push(timeout_row(t, &ws, c));
    section(t, key, "Checks", None, rows)
}
