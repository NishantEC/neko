//! Import from Claude Code, drawn (docs/knowledge/import.md): the sheet and the quiet offer. The sheet is a dialog with the project
//! first, then the sessions as rows with a tick, newest first, the last seven days already ticked.

use rune::{El, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::icons;
use crate::import::{ImportSheet, Phase};
use crate::state::App;
use crate::ui::base::{Shape, Theme, glyph};
use crate::ui::button::Button;
use crate::ui::dialog::Dialog;
use crate::ui::select::Select;
use neko_protocol::{ClaudeSession, SessionState};

/// The sheet's width.
const WIDTH: f32 = 560.0;
/// The most a row of the list says of the first message.
const BOX: f32 = 16.0;

/// A tick box: a drawn square that holds a mark when on. Out of the accessibility tree (the row says it is checked).
fn tick(t: &Theme, on: bool, faint: bool) -> El {
    let b = col().size(BOX, BOX).radius(t.radius.sm).round_as(t).items_center().justify_center().a11y_hidden();
    if on {
        b.fill(t.c.primary.bg).child(glyph(&crate::ui::icons::CHECK, 12.0, t.c.primary.fg))
    } else {
        b.border(1.0, if faint { t.c.line } else { t.ink_faint() })
    }
}

/// One session: a tick, its first message, and its date, turns and branch under it.
fn session_row(s: &App, t: &Theme, x: &ClaudeSession, ticked: bool) -> El {
    let already = matches!(x.state, SessionState::Imported { .. });
    let turns = if x.turns == 1 { "1 turn".to_owned() } else { format!("{} turns", x.turns) };
    let mut meta = vec![s.import_date(x.ended_ms), turns];
    if let Some(b) = &x.branch {
        meta.push(b.clone());
    }
    if already {
        meta.push("Already imported".to_owned());
    }
    let meta = meta.join(" · ");
    let first = if x.first.is_empty() { "(no words)".to_owned() } else { x.first.clone() };
    let label = format!("{first}, {meta}");
    let id = x.id.clone();
    let mut r = crate::pane_view::press_row(t, format!("import-session-{}", x.id), label, 44.0).role("checkbox").checked(ticked && !already).child(tick(t, ticked && !already, already));
    r = r.child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(t.space.at(0.5))
            .child(text(first).key(format!("import-first-{}", x.id)).font(t.ty.sm).color(if already { t.ink_faint() } else { t.ink() }).truncate().min_w(0.0).a11y_hidden())
            .child(text(meta).font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0).a11y_hidden()),
    );
    if already {
        r = r.disabled(true);
    }
    r.on_press(move |s: &mut App| s.import_toggle(&id))
}

/// The sheet's body for a phase.
fn body(s: &App, t: &Theme, sheet: &ImportSheet, layer: &mut Vec<El>) -> Vec<El> {
    let mut out: Vec<El> = Vec::new();
    let projects = s.import_projects();
    if projects.is_empty() {
        out.push(
            col()
                .key("import-none")
                .w_full()
                .gap(t.space.at(3.0))
                .child(text("Add the project's folder to Neko first. Sessions are brought into a project, and Neko reads only that project's folder.").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0))
                .child(row().child(Button::<App>::new("import-add-project", "Add a project…").variant(ButtonVariant::Secondary).size(Size::Sm).icon(&icons::FOLDER_PLUS).on_press(|s: &mut App| s.effects.push(crate::state::Effect::PickFolder(crate::state::Pick::Add { select: false }))).build(t))),
        );
        return out;
    }
    // The project, and which folder is read.
    let names: Vec<String> = projects.iter().map(|w| w.name.clone()).collect();
    let current = sheet.workspace.as_deref().and_then(|id| projects.iter().find(|w| w.id == id)).map(|w| w.name.clone());
    let mut select = Select::<App>::new("import-project", "Project", &names).width(260.0).open(sheet.projects_open).on_toggle(|s: &mut App| {
        if let Some(i) = s.import.as_mut() {
            i.projects_open = !i.projects_open;
        }
    }).on_close(|s: &mut App| {
        if let Some(i) = s.import.as_mut() {
            i.projects_open = false;
        }
    }).on_choose(|s: &mut App, name: &str| s.import_choose_project_named(name));
    if let Some(c) = &current {
        select = select.current(c);
    }
    let folder_words = match (&sheet.folder, sheet.workspace.as_deref().and_then(|id| s.workspace_of(id))) {
        (Some(f), _) => format!("Reading {}", crate::task_view::show_path(f, "", s.home.as_deref())),
        (None, Some(w)) => format!("Reading {}", crate::task_view::show_path(w.folder.as_deref().unwrap_or(""), "", s.home.as_deref())),
        _ => String::new(),
    };
    out.push(
        row()
            .key("import-head")
            .w_full()
            .gap(t.space.at(3.0))
            .center_y()
            .child(text("Into project").font(t.ty.sm).color(t.ink_muted()).a11y_hidden())
            .child(select.build(t, layer))
            .child(el().grow(1.0)),
    );
    let mut source = row().key("import-source").w_full().gap(t.space.at(2.0)).center_y();
    source = source.child(text(folder_words).key("import-folder").role("note").font(t.ty.xs).color(t.ink_faint()).truncate_middle().min_w(0.0).shrink().grow(1.0));
    if sheet.folder.is_some() {
        source = source.child(Button::<App>::new("import-own-folder", "Back to the project").variant(ButtonVariant::Link).size(Size::Sm).on_press(|s: &mut App| s.import_own_folder()).build(t));
    }
    source = source.child(Button::<App>::new("import-other-folder", "Show sessions from another folder…").variant(ButtonVariant::Link).size(Size::Sm).on_press(|s: &mut App| s.import_other_folder()).build(t));
    out.push(source);

    match &sheet.phase {
        Phase::NoProject => {}
        Phase::Loading => out.push(text("Reading the folder…").key("import-loading").role("status").font(t.ty.sm).color(t.ink_muted())),
        Phase::Importing => out.push(text("Bringing the sessions in…").key("import-working").role("status").font(t.ty.sm).color(t.ink_muted())),
        Phase::Problem(why) => out.push(text(why.clone()).key("import-problem").role("alert").font(t.ty.sm).color(t.c.warning.fg).wrap().min_w(0.0)),
        Phase::Listed(list) if list.sessions.is_empty() => out.push(
            text(if sheet.folder.is_some() { "Claude Code kept no sessions for that folder." } else { "Claude Code kept no sessions for this project's folder. If you worked from another folder, choose it above." }).key("import-empty").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0),
        ),
        Phase::Listed(list) => {
            let new = sheet.importable().count();
            let ticked = sheet.ticked.len();
            let said = if new == 0 { "All of them are in Neko already".to_owned() } else { format!("{ticked} of {new} selected") };
            let all = Button::<App>::new("import-all", "Select all").variant(ButtonVariant::Link).size(Size::Sm).disabled(new == 0 || ticked == new).on_press(|s: &mut App| s.import_select_all()).build(t);
            let none = Button::<App>::new("import-none-btn", "None").variant(ButtonVariant::Link).size(Size::Sm).disabled(ticked == 0).on_press(|s: &mut App| s.import_select_none()).build(t);
            out.push(row().key("import-bar").w_full().gap(t.space.at(2.0)).center_y().child(text(said).key("import-count").role("status").font(t.ty.sm).color(t.ink_muted()).grow(1.0)).child(all).child(none));
            let rows: Vec<El> = list.sessions.iter().map(|x| session_row(s, t, x, sheet.ticked.contains(&x.id))).collect();
            out.push(col().key("import-list").role("list").label("Claude Code sessions").w_full().gap(t.space.at(0.5)).children(rows));
        }
    }
    out
}

/// The sheet, when it is open.
pub fn dialog(s: &App, t: &Theme, layer: &mut Vec<El>) {
    let Some(sheet) = &s.import else { return };
    let mut inner = Vec::new();
    let content = body(s, t, sheet, &mut inner);
    let mut b = col().key("import-body").w_full().gap(t.space.at(3.0));
    for c in content {
        b = b.child(c);
    }
    let n = sheet.ticked.len();
    let importing = sheet.phase == Phase::Importing;
    let go_words = match n {
        0 | 1 => if n == 0 { "Import".to_owned() } else { "Import 1 session".to_owned() },
        n => format!("Import {n} sessions"),
    };
    let cancel = Button::<App>::new("import-cancel", "Cancel").variant(ButtonVariant::Secondary).on_press(|s: &mut App| s.close_import()).build(t);
    let go = Button::<App>::new("import-go", go_words).disabled(n == 0 || !matches!(sheet.phase, Phase::Listed(_))).loading(importing).on_press(|s: &mut App| s.import_go()).build(t);
    Dialog::new("import", "Import from Claude Code")
        .description("Neko reads this project's Claude Code sessions only now, only from its folder, and never changes them. Nothing leaves your Mac.")
        .child(b)
        .footer(vec![cancel, go])
        .width(WIDTH)
        .scroll_body(true)
        .open(true)
        .on_close(|s: &mut App| s.close_import())
        .build(t, layer);
    layer.append(&mut inner);
}

/// The one quiet line offered in an empty Neko and in a project with no threads: bring in the sessions, or never be asked again.
pub fn offer(s: &App, t: &Theme, project: bool, workspace: Option<&str>) -> El {
    let words = s.import_offer_words(project);
    let target = workspace.map(str::to_owned);
    let open = Button::<App>::new("import-offer-open", "Choose sessions…").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| match &target {
        Some(w) => s.open_import_for(w),
        None => s.open_import(),
    }).build(t);
    let dismiss = Button::<App>::new("import-offer-dismiss", "Dismiss").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.dismiss_import_offer()).build(t);
    let r = row().key("import-offer").role("group").label(words).w_full().px(t.space.at(4.0)).py(t.space.at(2.5)).gap(t.space.at(3.0)).center_y().radius(t.radius.xl).round_as(t);
    crate::view::well(t, r)
        .fill(t.c.input.bg)
        .child(glyph(&icons::IMPORT, t.control.icon, t.ink_muted()))
        .child(text(words).key("import-offer-words").font(weight(t.ty.base, t.ty.medium)).color(t.ink()).wrap().min_w(0.0).shrink().grow(1.0).a11y_hidden())
        .child(open)
        .child(dismiss)
}
