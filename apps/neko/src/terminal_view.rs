//! A terminal on screen (docs/knowledge/terminal.md): the grid of the shell's screen, drawn as rows of mono text with colours; the bar
//! above it (a shell's New terminal, Send to Claude, Open in Terminal; a dev server's address, Open in browser, Restart, Stop); and
//! Overview's "Terminal" section.
//!
//! The grid is the daemon's screen, row by row, each row one `text` with spans for the colours, so only rows that changed are shaped
//! again. The default ink is the theme's, and the 16 colours a program names come from two palettes, one for each appearance, so what a
//! program prints in red or blue reads in light and in dark.

use neko_protocol::{DevState, TaskId, TermColor, TermRun, TerminalId, TerminalInfo, TerminalScreen};
use rune::{Color, El, Span, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::state::App;
use crate::terminal::{self, PAD, is_dev};
use crate::ui::agent::mono;
use crate::ui::base::{Shape, Theme, glyph};
use crate::ui::icons;

// ---- Colour -----------------------------------------------------------------------------------------------------------------------

/// The 16 colours, as sRGB bytes: black, red, green, yellow, blue, magenta, cyan, white, then the bright eight. One palette for a dark
/// ground and one for a light.
const DARK: [(u8, u8, u8); 16] = [
    (0x4a, 0x4f, 0x5a),
    (0xe8, 0x73, 0x7b),
    (0x84, 0xcc, 0x74),
    (0xe6, 0xc2, 0x7e),
    (0x69, 0xb4, 0xf5),
    (0xcc, 0x7f, 0xe3),
    (0x5c, 0xbd, 0xc9),
    (0xd3, 0xd7, 0xdf),
    (0x80, 0x88, 0x97),
    (0xf4, 0x92, 0x99),
    (0x9c, 0xdd, 0x8e),
    (0xf2, 0xd3, 0x93),
    (0x86, 0xc4, 0xff),
    (0xdd, 0x95, 0xed),
    (0x77, 0xd2, 0xdf),
    (0xff, 0xff, 0xff),
];
const LIGHT: [(u8, u8, u8); 16] = [
    (0x2b, 0x2e, 0x35),
    (0xbf, 0x34, 0x2a),
    (0x2a, 0x78, 0x2f),
    (0x95, 0x62, 0x00),
    (0x1d, 0x5a, 0xb8),
    (0x97, 0x3a, 0xb0),
    (0x0b, 0x76, 0x80),
    (0x6a, 0x6f, 0x79),
    (0x55, 0x5b, 0x66),
    (0xd1, 0x40, 0x40),
    (0x37, 0x8e, 0x3c),
    (0xa8, 0x73, 0x00),
    (0x2b, 0x6d, 0xd1),
    (0xaa, 0x4b, 0xc3),
    (0x16, 0x8d, 0x98),
    (0x1b, 0x1d, 0x22),
];

fn rgb(r: u8, g: u8, b: u8) -> Color {
    rune::color::hex(&format!("#{r:02x}{g:02x}{b:02x}")).unwrap_or(Color::BLACK)
}

/// A colour a program named, for this appearance. `None` is the default.
pub fn resolve(c: TermColor, dark: bool) -> Option<Color> {
    let (r, g, b) = match c {
        TermColor::Default => return None,
        TermColor::Idx(i) if i < 16 => if dark { DARK[usize::from(i)] } else { LIGHT[usize::from(i)] },
        // The 6 × 6 × 6 cube, then 24 greys.
        TermColor::Idx(i) if i < 232 => {
            let n = i - 16;
            let step = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            (step(n / 36), step(n / 6 % 6), step(n % 6))
        }
        TermColor::Idx(i) => {
            let v = 8 + 10 * (i - 232);
            (v, v, v)
        }
        TermColor::Rgb(r, g, b) => (r, g, b),
    };
    Some(rgb(r, g, b))
}

/// A row's text and the spans that colour it. `ground` and `ink` are the default background and foreground (swapped for an inverse run).
pub fn row_text(runs: &[TermRun], dark: bool, ink: Color, ground: Color) -> (String, Vec<Span>) {
    let mut content = String::new();
    let mut spans = Vec::new();
    for r in runs {
        let (start, end) = (content.len(), content.len() + r.text.len());
        content.push_str(&r.text);
        let (mut fg, mut bg) = (resolve(r.fg, dark), resolve(r.bg, dark));
        if r.inverse {
            let (f, b) = (bg.unwrap_or(ground), fg.unwrap_or(ink));
            fg = Some(f);
            bg = Some(b);
        }
        if fg.is_none() && bg.is_none() && !r.bold && !r.italic && !r.underline {
            continue;
        }
        let mut s = Span::new(start, end);
        if let Some(c) = fg {
            s = s.color(c);
        }
        if let Some(c) = bg {
            s = s.bg(c, 0.0);
        }
        if r.bold {
            s = s.bold();
        }
        if r.italic {
            s = s.italic();
        }
        if r.underline {
            s = s.underline(fg.unwrap_or(ink));
        }
        spans.push(s);
    }
    (content, spans)
}

/// The runs of a row with the cursor drawn at `col`: that cell's look is swapped, and a cursor past the end of the row is a blank cell.
pub fn with_cursor(runs: &[TermRun], col: usize) -> Vec<TermRun> {
    let mut out: Vec<TermRun> = Vec::new();
    let mut at = 0usize;
    let mut placed = false;
    for r in runs {
        let n = r.text.chars().count();
        if !placed && col >= at && col < at + n {
            let (before, rest): (String, String) = (r.text.chars().take(col - at).collect(), r.text.chars().skip(col - at).collect());
            let mut cell = rest.chars();
            let c = cell.next().unwrap_or(' ').to_string();
            let after: String = cell.collect();
            if !before.is_empty() {
                out.push(TermRun { text: before, ..r.clone() });
            }
            out.push(TermRun { text: c, inverse: !r.inverse, ..r.clone() });
            if !after.is_empty() {
                out.push(TermRun { text: after, ..r.clone() });
            }
            placed = true;
        } else {
            out.push(r.clone());
        }
        at += n;
    }
    if !placed {
        if col > at {
            out.push(TermRun::plain(" ".repeat(col - at)));
        }
        out.push(TermRun { inverse: true, ..TermRun::plain(" ") });
    }
    out
}

// ---- The grid ---------------------------------------------------------------------------------------------------------------------

fn ground(t: &Theme) -> Color {
    crate::sidebar::pane_bg(t)
}

/// The grid of one terminal, with the keyboard, the wheel, the paste and the selection of a terminal.
pub(crate) fn grid(s: &App, t: &Theme, id: &TerminalId, screen: Option<&TerminalScreen>, alive: bool, interactive: bool) -> El {
    let style = mono(t, t.ty.sm);
    let (ink, ground) = (t.ink(), ground(t));
    let mut rows = col().w_full().gap(0.0).selection_group(true);
    match screen {
        Some(sc) => {
            for (i, runs) in sc.lines.iter().enumerate() {
                let shown;
                let runs: &[TermRun] = match sc.cursor {
                    Some((r, c)) if usize::from(r) == i && alive && interactive && s.term.focused => {
                        shown = with_cursor(runs, usize::from(c));
                        &shown
                    }
                    _ => runs,
                };
                let (content, spans) = row_text(runs, t.dark, ink, ground);
                let content = if content.is_empty() { " ".to_owned() } else { content };
                rows = rows.child(text(content).font(style).color(ink).nowrap().spans(spans).selectable(true));
            }
        }
        None => {
            rows = rows.child(text("Starting\u{2026}").font(style).color(t.ink_faint()).nowrap());
        }
    }
    let (kid, kid2, kid3, kid4) = (id.clone(), id.clone(), id.clone(), id.clone());
    let probe = text("M".repeat(16)).font(style).nowrap().absolute(0.0, 0.0).opacity(0.0).a11y_hidden().on_layout(|s: &mut App, [_, _, w, h]| s.term.cell = Some((w / 16.0, h)));
    col()
        .key(terminal::grid_key(id))
        .role("group")
        .label("Terminal")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(PAD)
        .fill(ground)
        .radius(t.radius.md)
        .round_as(t)
        .focusable(true)
        .clip_rounded(0.0)
        .on_layout(|s: &mut App, [_, _, w, h]| s.term.area = Some((w, h)))
        .on_key(move |s: &mut App, k: &rune::KeyEvent, _: &mut rune::Tx| s.terminal_key(&kid, k))
        .on_paste(move |s: &mut App, text: &str, _: &mut rune::Tx| s.terminal_paste(&kid2, text))
        .on_wheel(move |s: &mut App, e: rune::WheelEvent, tx: &mut rune::Tx| {
            s.terminal_wheel(&kid3, e.dy);
            tx.live_only();
            true
        })
        .on_focus_change(|s: &mut App, on: bool, _: &mut rune::Tx| s.term.focused = on)
        .on_selection_change(|s: &mut App, c: &rune::SelectionChange, _: &mut rune::Tx| s.term.selection = c.selection().map(|x| x.text().to_owned()).filter(|x| !x.is_empty()))
        .child(probe)
        .child(rows)
        .child(el().key(format!("term-grid-{}-end", kid4.0)).w(0.0).h(0.0))
}

// ---- The bar and the tab ---------------------------------------------------------------------------------------------------------

fn note(t: &Theme, key: &str, words: &str, warn: bool) -> El {
    let ink = if warn { t.c.warning.fg } else { t.ink_muted() };
    row()
        .key(key.to_owned())
        .role("status")
        .label(words.to_owned())
        .w_full()
        .gap(t.metrics.gap)
        .items_start()
        .child(row().size(t.control.icon, t.ty.sm.line_height.max(t.control.icon)).center().child(glyph(if warn { &icons::WARNING } else { &icons::TERMINAL }, t.control.icon, ink)))
        .child(text(words.to_owned()).font(t.ty.sm).color(ink).wrap().min_w(0.0).shrink().a11y_hidden())
}

/// An icon alone, named for assistive technology and, under the pointer, for people (the secondary actions of a bar).
fn icon_button(t: &Theme, key: &str, words: &str, icon: &'static rune::Icon, press: impl Fn(&mut App) + 'static) -> El {
    let b = crate::ui::button::Button::<App>::new(key.to_owned(), words.to_owned()).variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(icon).on_press(press).build(t);
    crate::ui::tooltip::Tooltip::new(words).wrap(b)
}

fn button(t: &Theme, key: &str, words: &str, name: String, icon: &'static rune::Icon, variant: ButtonVariant, press: impl Fn(&mut App) + 'static) -> El {
    crate::controls::Control::<App>::new(key.to_owned(), words.to_owned()).name(name).variant(variant).size(Size::Sm).icon(icon).on_press(press).build(t)
}

/// The words for how a terminal ended.
pub fn exit_words(exit: Option<i32>) -> String {
    match exit {
        Some(0) => "The shell ended.".to_owned(),
        Some(c) if c < 0 => format!("It was ended by signal {}.", -c),
        Some(c) => format!("It ended with code {c}."),
        None => String::new(),
    }
}

fn bar(s: &App, t: &Theme, root: &TaskId, info: &TerminalInfo) -> El {
    let mut head = row().w_full().gap(t.space.at(2.0)).center_y();
    let mut b = row().w_full().gap(t.space.at(1.0)).center_y();
    let (r1, r2, r3) = (root.clone(), root.clone(), root.clone());
    let id = info.id.clone();
    if is_dev(info) {
        let state = if info.alive { ("Running", t.c.success.fg) } else { ("Stopped", t.ink_faint()) };
        head = head.child(el().size(8.0, 8.0).radius(4.0).fill(state.1).a11y_hidden());
        head = head.child(text(info.command.clone().unwrap_or_else(|| "Dev server".to_owned())).key("dev-command").font(mono(t, t.ty.sm)).color(t.ink()).truncate().min_w(0.0).grow(1.0).help(format!("{}: {}", state.0, info.command.clone().unwrap_or_default())));
        if let Some(url) = info.url.clone() {
            let u = url.clone();
            b = b.child(button(t, "dev-open", "Open in browser", format!("Open {url} in your browser"), &icons::LINK, ButtonVariant::Secondary, move |s: &mut App| s.effects.push(crate::state::Effect::OpenUrl(u.clone()))));
        }
        let busy = s.term.busy.contains(root);
        if info.alive {
            b = b.child(icon_button(t, "dev-restart", "Restart the dev server", &icons::RETRY, move |s: &mut App| s.restart_dev(&r1)));
            b = b.child(icon_button(t, "dev-stop", "Stop the dev server", &icons::STOP, move |s: &mut App| s.stop_dev(&r2)));
        } else {
            b = b.child(button(t, "dev-start", "Start", "Start the dev server again".to_owned(), &icons::RETRY, ButtonVariant::Secondary, move |s: &mut App| s.start_dev(&r1, true)));
        }
        let _ = busy;
    } else {
        let folder = info.folder.clone();
        head = head.child(text(info.title.clone()).key("term-title").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).truncate().min_w(0.0).grow(1.0));
        b = b.child(icon_button(t, "term-new", "New terminal", &icons::PLUS, move |s: &mut App| s.open_terminal_tab(&r1)));
        b = b.child(icon_button(t, "term-open-app", &format!("Open Terminal.app at {}", folder_name(&folder)), &icons::TERMINAL, move |s: &mut App| s.open_in_terminal_app(&folder)));
    }
    let b = b.child(icon_button(t, "term-send", "Send the selection, or the last lines, to Claude's message box", &icons::ARROW_UP, move |s: &mut App| s.send_output_to_claude(&r3, &id)));
    col().key("term-bar").role("group").label("Terminal actions").w_full().gap(t.space.at(1.0)).px(t.space.at(4.0)).py(t.space.at(2.0)).child(head).child(b)
}

/// A folder's last part, for a button's name.
fn folder_name(folder: &str) -> String {
    std::path::Path::new(folder).file_name().map_or_else(|| folder.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// The tab of one terminal: its bar, its grid and a line that says how it ended.
pub fn tab(s: &App, t: &Theme, root: &TaskId, id: &TerminalId) -> El {
    let Some(info) = s.terminal_info(id).cloned() else {
        return col().key("term-tab").w_full().grow(1.0).padding(t.space.at(4.0)).child(text("Opening\u{2026}").key("term-opening").font(t.ty.sm).color(t.ink_faint()));
    };
    let mut page = col().key("term-tab").w_full().grow(1.0).min_h(0.0).gap(t.space.at(1.0));
    page = page.child(bar(s, t, root, &info));
    if s.term.confirm_replace.as_ref() == Some(root) {
        let (r1, r2) = (root.clone(), root.clone());
        page = page.child(
            col()
                .key("dev-replace")
                .role("group")
                .label("Stop the dev server and start another?")
                .w_full()
                .gap(t.space.at(2.0))
                .px(t.space.at(4.0))
                .py(t.space.at(2.0))
                .child(text("A dev server already runs for this thread. Starting another stops it first.").font(t.ty.sm).color(t.ink()).wrap().min_w(0.0))
                .child(
                    row()
                        .gap(t.space.at(2.0))
                        .child(button(t, "dev-replace-yes", "Stop it and start", "Stop the running dev server and start another".to_owned(), &icons::RETRY, ButtonVariant::Default, move |s: &mut App| s.start_dev(&r1, true)))
                        .child(button(t, "dev-replace-no", "Keep it", "Keep the running dev server".to_owned(), &icons::CLOSE, ButtonVariant::Ghost, move |s: &mut App| {
                            let _ = &r2;
                            s.term.confirm_replace = None;
                        })),
                ),
        );
    }
    if let Some(why) = s.term.notice.get(root) {
        page = page.child(row().w_full().px(t.space.at(4.0)).child(note(t, "term-notice", why, true)));
    }
    // The grid sits a little in from the pane's edges, clear of its resize handle.
    page = page.child(col().w_full().grow(1.0).min_h(0.0).px(t.space.at(2.0)).pb(t.space.at(2.0)).child(grid(s, t, id, s.term.screens.get(id), info.alive, !is_dev(&info))));
    if !info.alive {
        let mut words = exit_words(info.exit);
        if is_dev(&info) {
            words = format!("{} Its output stays here until you start it again.", words.replace("The shell ended.", "The dev server stopped."));
        }
        page = page.child(row().w_full().px(t.space.at(4.0)).py(t.space.at(2.0)).child(note(t, "term-ended", words.trim(), false)));
    }
    page
}

// ---- Overview's section -----------------------------------------------------------------------------------------------------------

/// Overview's "Terminal" section: a shell, and the dev server (what Start would run, or what runs).
pub fn overview_section(s: &App, t: &Theme, root: &TaskId) -> El {
    let (r1, r2, r3) = (root.clone(), root.clone(), root.clone());
    let dev = s.dev_of(root);
    let terminals = s.terminals_of(root);
    let shells = terminals.iter().filter(|i| !is_dev(i)).count();
    let running = dev.is_some_and(|d| d.state == DevState::Running) || terminals.iter().any(|i| is_dev(i) && i.alive);
    let mut sect = col().key("pane-terminal").role("group").label("Terminal and dev server").w_full().gap(t.space.at(2.0));
    sect = sect.child(text("Terminal").role("heading").level(3).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()));
    let mut buttons = row().w_full().gap(t.space.at(2.0)).flex_wrap();
    // The key comes from the one table (`keymap.rs`), whatever the person changed it to.
    let mut open = crate::controls::Control::<App>::new("pane-terminal-open", if shells == 0 { "Open terminal" } else { "Terminal" }.to_owned())
        .name("Open a terminal in this thread's folder")
        .variant(ButtonVariant::Secondary)
        .size(Size::Sm)
        .icon(&icons::TERMINAL)
        .on_press(move |s: &mut App| {
            s.select_or_open_terminal(&r1);
        });
    if let Some(keys) = s.keymap.label("neko-terminal") {
        open = open.keys(keys);
    }
    buttons = buttons.child(open.build(t));
    if let Some(i) = terminals.iter().find(|i| is_dev(i)) {
        let id = i.id.clone();
        buttons = buttons.child(button(t, "pane-dev-output", "Dev server output", "Show the dev server's output".to_owned(), &icons::TERMINAL, ButtonVariant::Ghost, move |s: &mut App| s.select_terminal(&r2, id.clone())));
    }
    sect = sect.child(buttons);
    let line = match dev {
        Some(d) if running => format!("Dev server running{}", d.command.as_ref().map(|c| format!(": {c}")).unwrap_or_default()),
        Some(d) => match &d.command {
            Some(c) => format!("Dev server: {c}"),
            None => String::new(),
        },
        None => String::new(),
    };
    if !line.is_empty() {
        sect = sect.child(text(line).key("pane-dev-line").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    } else if dev.is_some_and(|d| d.command.is_none()) {
        // Nothing found: say where to set one, and "Project page" opens it.
        let ws = s.tasks.iter().find(|x| &x.id == root).map(|x| x.workspace.clone()).unwrap_or_default();
        let words = "No dev server found. Set one on the Project page.";
        sect = sect.child(
            row()
                .key("pane-dev-line")
                .role("group")
                .label(words)
                .w_full()
                .gap(0.0)
                .center_y()
                .flex_wrap()
                .child(text("No dev server found. Set one on the ").font(t.ty.sm).color(t.ink_muted()).a11y_hidden())
                // A link's button has the padding of a button; inline in a sentence it takes it back, so the words keep one space
                // before it and the full stop follows it at once.
                .child(crate::controls::Control::<App>::new("pane-dev-project", "Project page".to_owned()).name("Open this project's page").variant(ButtonVariant::Link).size(Size::Sm).on_press(move |s: &mut App| s.open_project(&ws)).build(t).ml(-t.metrics.pad_sm).mr(-t.metrics.pad_sm))
                .child(text(".").font(t.ty.sm).color(t.ink_muted()).a11y_hidden()),
        );
    }
    if !running && dev.is_some_and(|d| d.command.is_some()) {
        sect = sect.child(row().w_full().child(button(t, "pane-dev-start", "Start dev server", "Start the dev server".to_owned(), &icons::RETRY, ButtonVariant::Secondary, move |s: &mut App| s.start_dev(&r3, false))));
    }
    if let Some(why) = s.term.notice.get(root) {
        sect = sect.child(note(t, "pane-terminal-notice", why, true));
    }
    sect
}

// ---- The Project page's section ---------------------------------------------------------------------------------------------------

/// The Project page's "Dev server": what Neko reads from the folder, and a command of the person's own that wins over it.
pub fn project_section(s: &App, t: &Theme, w: &neko_protocol::Workspace) -> El {
    let key = "project-dev";
    let Some(c) = s.term.commands.get(&w.id) else {
        return crate::pane_view::section(t, key, "Dev server", None, vec![text(if w.missing { "The folder is not there, so there is nothing to read." } else { "Reading the folder\u{2026}" }).key("project-dev-loading").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0)]);
    };
    let ws = w.id.clone();
    let found = match (&c.found, c.source) {
        (Some(cmd), Some(neko_protocol::DevSource::Start)) => format!("Neko reads \"{cmd}\" from package.json (its start script)."),
        (Some(cmd), _) => format!("Neko reads \"{cmd}\" from package.json (its dev script)."),
        (None, _) => "package.json names no dev or start script, so Neko finds none.".to_owned(),
    };
    let why = if c.custom.is_some() { "Your command is used instead of what Neko reads." } else { "Type a command to use another. Leave it empty to read the folder." };
    let edit = s.term.command_edit.get(&w.id).cloned().unwrap_or_default();
    let ws2 = ws.clone();
    let ws3 = ws.clone();
    let field = crate::ui::input::Input::new("project-dev-command", &edit, move |s: &mut App| s.term.command_edit.entry(ws2.clone()).or_default()).name("Dev server command").placeholder(c.found.clone().unwrap_or_else(|| "npm run dev".to_owned())).on_submit(move |s: &mut App| s.save_dev_command(&ws3)).build(t);
    let save = crate::ui::button::Button::<App>::new("project-dev-save", "Save").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.save_dev_command(&ws)).build(t);
    crate::pane_view::section(
        t,
        key,
        "Dev server",
        None,
        vec![
            text(found).key("project-dev-found").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0),
            row().w_full().gap(t.space.at(2.0)).center_y().child(row().grow(1.0).min_w(0.0).child(field)).child(save),
            text(why).key("project-dev-why").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_from_the_palette_of_the_appearance_and_the_cube_and_greys() {
        assert_eq!(resolve(TermColor::Default, true), None);
        assert!(resolve(TermColor::Idx(1), true).is_some());
        assert_ne!(resolve(TermColor::Idx(1), true), resolve(TermColor::Idx(1), false), "red reads differently on light and on dark");
        assert_eq!(resolve(TermColor::Idx(16), true), resolve(TermColor::Rgb(0, 0, 0), true));
        assert_eq!(resolve(TermColor::Idx(231), false), resolve(TermColor::Rgb(255, 255, 255), false));
        assert_eq!(resolve(TermColor::Idx(232), false), resolve(TermColor::Rgb(8, 8, 8), false));
    }

    #[test]
    fn a_row_is_one_string_with_spans_only_where_the_look_differs() {
        let ink = Color::BLACK;
        let runs = [TermRun::plain("ok "), TermRun { fg: TermColor::Idx(2), bold: true, ..TermRun::plain("done") }, TermRun::plain(" now")];
        let (text, spans) = row_text(&runs, true, ink, Color::WHITE);
        assert_eq!(text, "ok done now");
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].start, spans[0].end), (3, 7));
    }

    #[test]
    fn the_cursor_swaps_one_cell_and_may_sit_past_the_end() {
        let runs = [TermRun::plain("$ ls")];
        let c = with_cursor(&runs, 2);
        assert_eq!(c.iter().map(|r| (r.text.as_str(), r.inverse)).collect::<Vec<_>>(), [("$ ", false), ("l", true), ("s", false)]);
        let end = with_cursor(&runs, 6);
        assert_eq!(end.iter().map(|r| (r.text.as_str(), r.inverse)).collect::<Vec<_>>(), [("$ ls", false), ("  ", false), (" ", true)]);
        assert_eq!(with_cursor(&[], 0).len(), 1);
    }

    #[test]
    fn how_a_shell_ended_is_said_in_words() {
        assert_eq!(exit_words(Some(0)), "The shell ended.");
        assert_eq!(exit_words(Some(3)), "It ended with code 3.");
        assert_eq!(exit_words(Some(-15)), "It was ended by signal 15.");
        assert_eq!(exit_words(None), "");
    }
}
