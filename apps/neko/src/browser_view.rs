//! The browser plugin on screen (docs/knowledge/browser.md): the Browser tab of the right pane (the latest picture of the cat's own
//! browser, what it is on, Take over and I'm done) and the plugin's card at the top of Settings ▸ Plugins (the switch, which Chrome,
//! what it will and will not do, and Remove with what goes).
//!
//! The picture is flat: a hairline, a small radius, no shadow. While the cat works the picture follows each step; while the person has the
//! browser the tab says so and the one button is I'm done.

use neko_protocol::{BrowserShot, BrowserState, TaskId};
use rune::{Cursor, El, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::state::App;
use crate::ui::base::{Shape, Theme, glyph, paint};
use crate::ui::icons;
use crate::ui::portrait::{Activity, Portrait};
use crate::ui::switch::Switch;

/// The cat's name for words: "miso", or "this thread" for a thread with no cat.
fn whose(shot: Option<&BrowserShot>) -> String {
    shot.and_then(|s| s.cat.clone()).unwrap_or_else(|| "this thread".to_owned())
}

/// "miso's browser", "this thread's browser".
pub fn possessive(who: &str) -> String {
    format!("{who}'s browser")
}

/// [`possessive`] for the start of a line, the tab's heading: "This thread's browser". A cat's name is kept as it is written.
pub fn heading(who: &str) -> String {
    let words = possessive(who);
    match words.strip_prefix("this thread") {
        Some(rest) => format!("This thread{rest}"),
        None => words,
    }
}

/// The state in a few words.
pub fn state_words(state: BrowserState) -> &'static str {
    match state {
        BrowserState::Off => "Off",
        BrowserState::Idle => "Not open",
        BrowserState::Open => "Open",
        BrowserState::Taken => "You have it",
    }
}

/// A line with a mark: a warning or a note, in words.
fn note_line(t: &Theme, key: &str, icon: &'static rune::Icon, ink: rune::Color, words: &str) -> El {
    row()
        .key(key.to_owned())
        .role("status")
        .label(words.to_owned())
        .w_full()
        .gap(t.metrics.gap)
        .items_start()
        .child(row().size(t.control.icon, t.ty.sm.line_height.max(t.control.icon)).center().child(glyph(icon, t.control.icon, ink)))
        .child(text(words.to_owned()).font(t.ty.sm).color(ink).wrap().min_w(0.0).shrink().a11y_hidden())
}

// ---- The Browser tab ------------------------------------------------------------------------------------------------------------

/// Pick mode: the page's frozen picture with the element under the pointer outlined and named, and what the person can do.
fn pick_body(s: &App, t: &Theme, root: &TaskId) -> El {
    let who = whose(s.browser_seen(root).map(|x| &x.shot));
    let mut page = col().key("browser-tab").w_full().gap(t.space.at(3.0));
    page = page.child(
        row()
            .key("browser-pick-head")
            .role("group")
            .label("Pointing at an element")
            .w_full()
            .gap(t.space.at(2.0))
            .center_y()
            .child(glyph(&crate::icons::POINT, t.control.icon, t.c.accent.fg))
            .child(text("Point at an element").role("heading").level(3).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).grow(1.0))
            .child(
                crate::controls::Control::<App>::new("browser-pick-cancel", "Cancel")
                    .name("Stop pointing (Escape)")
                    .variant(ButtonVariant::Secondary)
                    .size(Size::Sm)
                    .on_press(|s: &mut App| {
                        s.browser_pick_cancel();
                    })
                    .build(t),
            ),
    );
    let look = s.browser.pick.as_ref().filter(|p| &p.task == root).and_then(|p| p.look.as_ref());
    match look.and_then(|l| l.pixels.as_ref().map(|px| (l, px))) {
        Some((look, px)) => {
            let [_, _, bw, bh] = s.browser.pick_box;
            let (kx, ky) = if look.pick.width > 0.0 && look.pick.height > 0.0 && bw > 0.0 { (bw / look.pick.width as f32, bh / look.pick.height as f32) } else { (0.0, 0.0) };
            let mut picture = el()
                .key("browser-pick-picture")
                .role("group")
                .label(format!("The frozen page of {}: point at an element", possessive(&who)))
                .w_full()
                .radius(t.radius.md)
                .round_as(t)
                .clip_rounded(t.radius.md)
                .border(1.0, t.c.line)
                .pixels(px)
                .hit()
                .cursor(Cursor::Crosshair)
                .on_layout(|s: &mut App, r: [f32; 4]| {
                    if s.browser.pick_box != r {
                        s.browser.pick_box = r;
                    }
                })
                .on_pointer_move_local(|s: &mut App, p, _tx| s.browser_pick_hover(p.x, p.y))
                .on_any_press(|s: &mut App, _b, p, _tx| s.browser_pick_press(p.x, p.y));
            if let Some(e) = look.hover.and_then(|i| look.pick.elements.get(i)) {
                let (x, y, w, h) = (e.x as f32 * kx, e.y as f32 * ky, (e.w as f32 * kx).max(2.0), (e.h as f32 * ky).max(2.0));
                let ink = t.c.accent.fg;
                picture = picture.child(el().key("browser-pick-box").absolute(x, y).size(w, h).radius(2.0).border(2.0, ink).fill(ink.alpha(0.14)).a11y_hidden());
                let label_h = 20.0;
                let above = y >= label_h + 2.0;
                let top = if above { y - label_h - 2.0 } else { (y + h + 2.0).min((bh - label_h).max(0.0)) };
                picture = picture.child(
                    row()
                        .key("browser-pick-label")
                        .absolute(x.min((bw - 40.0).max(0.0)), top)
                        .h(label_h)
                        .px(t.space.at(1.5))
                        .center_y()
                        .radius(4.0)
                        .fill(t.c.primary.bg)
                        .a11y_hidden()
                        .child(text(e.short.clone()).font(weight(t.ty.xs, t.ty.medium)).color(t.c.primary.fg)),
                );
            }
            page = page.child(picture);
            let readout = match look.hover.and_then(|i| look.pick.elements.get(i)) {
                Some(e) => {
                    let mut words = e.short.clone();
                    if !e.role.is_empty() {
                        words.push_str(&format!(" · {}", e.role));
                    }
                    if !e.name.is_empty() {
                        words.push_str(&format!(" \"{}\"", e.name));
                    }
                    words
                }
                None => "Move over the page, or use the arrow keys".to_owned(),
            };
            page = page.child(text(readout).key("browser-pick-readout").role("status").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).truncate_middle().min_w(0.0));
        }
        None => {
            page = page.child(
                paint(col().key("browser-pick-loading").role("status").label("Looking at the page").w_full().padding(t.space.at(4.0)).gap(t.space.at(1.0)).radius(t.radius.md).round_as(t), &t.mat.well.base)
                    .child(text("Looking at the page…").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).wrap().min_w(0.0)),
            );
        }
    }
    page = page.child(text("Click an element to put it in your message. The arrow keys step through them and Return picks. Escape stops.").key("browser-pick-hint").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    col().key("browser-tab-scroll").w_full().grow(1.0).min_h(0.0).px(t.space.at(4.0)).pt(t.space.at(3.0)).pb(t.space.at(8.0)).scroll(rune::ScrollSpec { stick_bottom: false }).child(page)
}

/// The Browser tab's body for the thread the pane is about.
pub fn tab(s: &App, t: &Theme, root: &TaskId) -> El {
    if s.browser.pick.as_ref().is_some_and(|p| &p.task == root) {
        return pick_body(s, t, root);
    }
    let seen = s.browser_seen(root);
    let shot = seen.map(|x| &x.shot);
    let state = shot.map_or(BrowserState::Idle, |x| x.state);
    let who = whose(shot);
    let busy = s.browser.busy.contains(root);
    let mut page = col().key("browser-tab").w_full().gap(t.space.at(3.0));

    // Whose browser it is, and where it stands.
    let dot = match state {
        BrowserState::Taken => t.c.warning.fg,
        BrowserState::Open => t.c.success.fg,
        _ => t.ink_faint(),
    };
    let words = state_words(state);
    page = page.child(
        row()
            .key("browser-head")
            .role("group")
            .label(format!("{}: {words}", possessive(&who)))
            .w_full()
            .gap(t.space.at(2.0))
            .center_y()
            .child(glyph(&icons::GLOBE, t.control.icon, t.ink_muted()))
            .child(text(heading(&who)).role("heading").level(3).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).grow(1.0))
            .child(el().size(8.0, 8.0).radius(4.0).fill(dot).a11y_hidden())
            .child(text(words).key("browser-state").font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).a11y_hidden()),
    );

    // Where it is: the title, and the address.
    if let Some(sh) = shot.filter(|x| !x.url.is_empty()) {
        let mut at = col().key("browser-at").w_full().gap(t.space.at(0.5));
        if !sh.title.is_empty() {
            at = at.child(text(sh.title.clone()).key("browser-title").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).truncate().min_w(0.0));
        }
        at = at.child(text(sh.url.clone()).key("browser-url").font(t.ty.xs).color(t.ink_faint()).truncate_middle().min_w(0.0).help(sh.url.clone()));
        page = page.child(at);
    }

    // The picture, or why there is none.
    let dim = if state == BrowserState::Taken { 0.55 } else { 1.0 };
    match seen.and_then(|x| x.pixels.as_ref()) {
        Some(px) => {
            let label = format!("The latest picture of {}", possessive(&who));
            page = page.child(el().key("browser-picture").role("img").label(label).w_full().radius(t.radius.md).round_as(t).clip_rounded(t.radius.md).border(1.0, t.c.line).opacity(dim).pixels(px));
        }
        None => {
            let (head, body) = match state {
                BrowserState::Idle => (format!("No browser is open for {who}"), format!("It opens by itself when {who} needs a page. You can open it yourself to sign in.")),
                _ => ("Waiting for the first picture".to_owned(), "It shows here as soon as the browser has a page.".to_owned()),
            };
            page = page.child(
                paint(col().key("browser-empty").w_full().padding(t.space.at(4.0)).gap(t.space.at(1.0)).radius(t.radius.md).round_as(t), &t.mat.well.base)
                    .child(text(head).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).wrap().min_w(0.0))
                    .child(text(body).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0)),
            );
        }
    }

    // What the person can do.
    let id = root.clone();
    match state {
        BrowserState::Taken => {
            page = page.child(
                paint(col().key("browser-taken").role("group").label("You have the browser").w_full().padding(t.space.at(3.0)).gap(t.space.at(3.0)).radius(t.radius.md).round_as(t), &t.mat.well.base)
                    .child(text(format!("You have {}. A window opened on it: sign in there, then press I'm done.", possessive(&who))).font(t.ty.sm).color(t.ink()).wrap().min_w(0.0))
                    .child(text(format!("{who} waits until you do, and keeps what you signed in to.")).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0))
                    .child(row().w_full().child(crate::controls::Control::<App>::new("browser-done", "I'm done").name(format!("I'm done: give {who} its browser back")).size(Size::Sm).disabled(busy).on_press(move |s: &mut App| s.browser_hand_back(&id)).build(t))),
            );
        }
        _ => {
            page = page
                .child(
                    row()
                        .w_full()
                        .gap(t.space.at(2.0))
                        .child(crate::controls::Control::<App>::new("browser-take-over", "Take over").name(format!("Take over {}", possessive(&who))).variant(ButtonVariant::Secondary).size(Size::Sm).icon(&icons::GLOBE).disabled(busy).on_press(move |s: &mut App| s.browser_take_over(&id)).build(t))
                        .child(
                            crate::controls::Control::<App>::new("browser-point", "Point at an element")
                                .name("Point at an element (⌘⌥⇧P)")
                                .variant(ButtonVariant::Secondary)
                                .size(Size::Sm)
                                .icon(&crate::icons::POINT)
                                .disabled(busy || state != BrowserState::Open || !s.attach_ready())
                                .on_press(|s: &mut App| {
                                    s.browser_pick_start();
                                })
                                .build(t),
                        ),
                )
                .child(text(format!("Sign-ins stay with {who}. Take over opens its browser in a window so you can sign in yourself: {who} never types a password.")).key("browser-explain").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
        }
    }

    if let Some(why) = s.browser.tab_error.get(root).cloned().or_else(|| shot.and_then(|x| x.notice.clone())) {
        page = page.child(note_line(t, "browser-notice", &icons::WARNING, t.c.warning.fg, &why));
    }

    col().key("browser-tab-scroll").w_full().grow(1.0).min_h(0.0).px(t.space.at(4.0)).pt(t.space.at(3.0)).pb(t.space.at(8.0)).scroll(rune::ScrollSpec { stick_bottom: false }).child(page)
}

// ---- The plugin's card in Settings ▸ Plugins ------------------------------------------------------------------------------------

/// The browser plugin's card: it ships inside Neko and is off until it is switched on.
pub fn plugin_card(s: &App, t: &Theme) -> El {
    let info = s.browser.info.clone();
    let on = info.as_ref().is_some_and(|i| i.on);
    let busy = s.browser.card_busy;
    let profiles = info.as_ref().map_or(0, |i| i.profiles);
    let words = if on { "On" } else { "Off" };
    let tile = Portrait::new("browser-tile", "Browser", 40.0).face(row().size(40.0, 40.0).center().child(glyph(&icons::GLOBE, 18.4, t.ink_muted()))).ground(crate::plugins_view::tile_ground(t)).state(Activity::None).decorative(true).build(t);
    let who = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(t.space.at(0.5))
        .child(text("Browser").key("browser-card-name").role("heading").level(3).font(weight(t.ty.md, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0))
        .child(text("Comes with Neko").key("browser-card-kind").font(t.ty.sm).color(t.ink_faint()).truncate().min_w(0.0));
    let switch = Switch::<App>::new("browser-switch", format!("Browser is {}", if on { "on" } else { "off" }), on).disabled(busy || info.is_none() || s.plugin_ui.safe).on_toggle(move |s: &mut App| s.set_browser_on(!on)).build(t);
    let head = row().w_full().gap(t.space.at(3.0)).center_y().child(tile).child(who).child(switch);

    let mut card = col().key("browser-card").role("group").label(format!("Browser: {words}")).w_full().padding(t.metrics.inset).gap(t.space.at(3.0)).radius(t.radius.xl).round_as(t);
    card = paint(card, &t.mat.slab.base).child(head);
    card = card.child(text("Gives each cat a browser of its own, with its own sign-ins, that it can open, read, click in and type in. You watch it work in the Browser tab of the right pane, and take over to sign in yourself.").key("browser-card-about").font(t.ty.base).color(t.ink_muted()).wrap().min_w(0.0));

    match info.as_ref() {
        Some(i) if i.chrome.is_some() => {
            card = card.child(text(format!("Uses {}, with a folder of its own for each cat. Your own Chrome windows, tabs and sign-ins are never touched.", i.chrome.clone().unwrap_or_default())).key("browser-card-chrome").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
        }
        Some(i) => {
            card = card.child(note_line(t, "browser-card-problem", &icons::WARNING, t.c.warning.fg, i.problem.as_deref().unwrap_or("No Chrome was found on this Mac.")));
        }
        None => {}
    }
    card = card.child(
        col()
            .key("browser-card-rules")
            .role("list")
            .label("What it will and will not do")
            .w_full()
            .gap(t.space.at(1.0))
            .child(text("Under Ask before risky steps, every new site asks first.").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0))
            .child(text("A cat never types into a password field. You take over and sign in.").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0))
            .child(text("A click that leads to a site you were not asked about is undone.").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0)),
    );
    if let Some(why) = &s.browser.card_error {
        card = card.child(note_line(t, "browser-card-error", &icons::WARNING, t.c.danger.fg, why));
    }

    // Remove: names what goes.
    let line = el().w_full().h(1.0).fill(t.c.line);
    card = card.child(line);
    if s.browser.confirm_remove {
        let what = match profiles {
            0 => "No cat has signed in yet, so no sign-in is lost.".to_owned(),
            1 => "This deletes the browser profile of 1 cat, with every sign-in in it.".to_owned(),
            n => format!("This deletes the browser profiles of {n} cats, with every sign-in in them."),
        };
        card = card.child(
            paint(col().key("browser-remove-confirm").role("group").label("Remove the browser").w_full().padding(t.space.at(3.0)).gap(t.space.at(3.0)).radius(t.radius.lg).round_as(t), &t.mat.well.base)
                .child(text("Remove the browser?").font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0))
                .child(text(format!("It closes every cat's browser and turns the plugin off. {what} It cannot be undone.")).key("browser-remove-words").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0))
                .child(
                    row()
                        .gap(t.space.at(2.0))
                        .center_y()
                        .child(crate::controls::Control::<App>::new("browser-remove-go", "Remove and delete").name("Remove the browser and delete every profile").variant(ButtonVariant::Destructive).size(Size::Sm).disabled(busy).on_press(|s: &mut App| s.browser_remove()).build(t))
                        .child(crate::controls::Control::<App>::new("browser-remove-cancel", "Cancel").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(|s: &mut App| s.browser_cancel_remove()).build(t)),
                ),
        );
    } else {
        card = card.child(
            row().w_full().gap(t.space.at(3.0)).center_y().child(text(if profiles == 0 { "Nothing saved yet.".to_owned() } else if profiles == 1 { "1 cat has a browser profile saved.".to_owned() } else { format!("{profiles} cats have a browser profile saved.") }).key("browser-card-saved").font(t.ty.sm).color(t.ink_faint()).grow(1.0).min_w(0.0)).child(
                crate::controls::Control::<App>::new("browser-remove", "Remove…").name("Remove the browser").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(busy || info.is_none()).on_press(|s: &mut App| s.browser_ask_remove()).build(t),
            ),
        );
    }
    card
}
