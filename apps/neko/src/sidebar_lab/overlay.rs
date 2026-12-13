//! The lab's dev overlay: a compact floating card pinned to the window's bottom-right corner (House's floating surface, a hairline
//! and an overlay's shadow), draggable by its header, folding to a small pill. Every control changes only the lab ([`super::Lab`]):
//! the option, the data preset, the shape, each state's count, long titles, the look, the window's width, the folds and Shuffle.
//! Keys while it has focus: 1–4 choose A–D, Escape closes the lab.

use rune::{Color, El, Key, KeyEvent, Phase, Shadow, col, row, text};
use rune_ui_style::{ButtonVariant, tabular, weight};

use super::{Lab, Look, Opt, Preset};
use crate::state::App;
use crate::ui::base::{Shape, Size, Theme};
use crate::ui::button::Button;
use crate::ui::segmented_control::SegmentedControl;
use crate::ui::switch::Switch;

/// The card's width and its distance from the window's corner.
pub const WIDTH: f32 = 300.0;
const MARGIN: f32 = 16.0;
/// The window widths offered.
pub const WIDTHS: [f32; 3] = [760.0, 1024.0, 1280.0];

fn card(t: &Theme, e: El) -> El {
    let edge = if t.dark { Color::WHITE.alpha(0.10) } else { Color::BLACK.alpha(0.08) };
    e.fill(t.c.floating.bg)
        .border(1.0, edge)
        .radius(t.radius.xl)
        .round_as(t)
        .box_shadow(Shadow { y: 1.0, blur: 3.0, color: Color::BLACK.alpha(if t.dark { 0.4 } else { 0.08 }), ..Shadow::default() })
        .box_shadow(Shadow { y: 12.0, blur: 32.0, spread: -6.0, color: Color::BLACK.alpha(if t.dark { 0.55 } else { 0.18 }), ..Shadow::default() })
}

/// The overlay, for the window's layer.
pub fn overlay(s: &App, lab: &Lab, t: &Theme) -> El {
    let (dx, dy) = lab.offset;
    let at = |e: El| e.pin(None, None, Some(MARGIN + dx), Some(MARGIN + dy)).paint_order(30);
    if lab.collapsed {
        let pill = row()
            .key("lab-pill")
            .role("button")
            .label(format!("Sidebar lab, option {}. Show the lab's controls", lab.option.letter()))
            .focusable(true)
            .h(t.control.md)
            .px(t.space.at(3.0))
            .gap(t.space.at(2.0))
            .center_y()
            .child(text("Lab").font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).a11y_hidden())
            .child(text(format!("{} · {}", lab.option.letter(), lab.option.name())).font(t.ty.sm).color(t.ink_muted()).a11y_hidden())
            .on_press(Lab::press(|l| l.collapsed = false))
            .on_key(keys);
        return at(card(t, pill).radius(t.control.md / 2.0));
    }
    let h = super::HEIGHT.with(std::cell::Cell::get);
    let gap = t.space.at(3.0);
    let body = col()
        .key("lab-body")
        .w_full()
        .min_h(0.0)
        .shrink()
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(
            col()
                .w_full()
                .px(t.space.at(3.0))
                .pb(t.space.at(3.0))
                .gap(gap)
                .child(SegmentedControl::new("lab-option", "Option", &["A", "B", "C", "D", "E", "F"], lab.option.index()).size(Size::Sm).full().on_change(|s: &mut App, i| if let Some(l) = s.lab.as_mut() { l.option = Opt::ALL[i.min(5)] }).build(t))
                .child(caption(t, lab.option.name()))
                .child(section(t, "Data"))
                .child(SegmentedControl::new("lab-preset", "Data preset", &["Empty", "New", "Power", "Extreme"], lab.preset.index()).size(Size::Sm).full().on_change(|s: &mut App, i| if let Some(l) = s.lab.as_mut() { l.apply_preset(Preset::ALL[i.min(3)]) }).build(t))
                .child(stepper(t, "lab-projects", "Projects", lab.projects, 20, |l, n| l.projects = n))
                .child(stepper(t, "lab-threads", "Threads per project", lab.threads_per, 40, |l, n| l.threads_per = n))
                .child(stepper(t, "lab-cats", "Cats", lab.cats, 8, |l, n| l.cats = n))
                .child(section(t, "States"))
                .child(states(t, lab))
                .child(row().w_full().h(t.control.sm).center_y().child(text("Long titles").font(t.ty.sm).color(t.ink_muted()).grow(1.0).a11y_hidden()).child(Switch::new("lab-long", "Long titles", lab.long_titles).on_toggle(|s: &mut App| if let Some(l) = s.lab.as_mut() { l.long_titles = !l.long_titles; l.regenerate() }).build(t)))
                .child(section(t, "Window"))
                .child(SegmentedControl::new("lab-look", "Appearance", &["Light", "Dark", "System"], match lab.look { Look::Light => 0, Look::Dark => 1, Look::System => 2 }).size(Size::Sm).full().on_change(|s: &mut App, i| s.lab_look([Look::Light, Look::Dark, Look::System][i.min(2)])).build(t))
                .child(SegmentedControl::new("lab-width", "Window width", &["760", "1024", "1280"], width_index(s, lab)).size(Size::Sm).full().on_change(|s: &mut App, i| s.lab_width(WIDTHS[i.min(2)])).build(t))
                .child(
                    row()
                        .w_full()
                        .gap(t.space.at(2.0))
                        .child(small(t, "lab-fold-all", "Fold all", |l| l.set_fold_all(true)))
                        .child(small(t, "lab-open-all", "Open all", |l| l.set_fold_all(false)))
                        .child(row().grow(1.0))
                        .child(small(t, "lab-shuffle", "Shuffle", |l| {
                            l.seed = l.seed.wrapping_add(1);
                            l.regenerate();
                        })),
                ),
        );
    let head = row()
        .key("lab-head")
        .w_full()
        .h(t.control.lg + t.space.at(2.0))
        .pl(t.space.at(4.0))
        .pr(t.space.at(2.0))
        .gap(t.space.at(1.0))
        .center_y()
        .child(text("Sidebar Lab").role("heading").level(2).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()))
        .child(text("fake data").font(t.ty.xs).color(t.ink_faint()).grow(1.0))
        .child(Button::<App>::new("lab-collapse", "Fold the lab's controls").variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(&crate::ui::icons::MINUS).on_press(Lab::press(|l| l.collapsed = true)).build(t))
        .child(Button::<App>::new("lab-close", "Close the Sidebar lab").variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(&crate::ui::icons::CLOSE).on_press(|s: &mut App| s.toggle_lab()).build(t))
        .on_drag(|s: &mut App, d: &mut rune::Drag, _: &mut rune::Tx| {
            let Some(l) = s.lab.as_mut() else { return };
            match d.phase {
                Phase::Down => l.drag_from = l.offset,
                Phase::Move | Phase::Up => l.offset = ((l.drag_from.0 - d.dx).max(-MARGIN + 4.0), (l.drag_from.1 - d.dy).max(-MARGIN + 4.0)),
            }
        });
    let panel = col().key("lab-overlay").role("dialog").label("Sidebar lab").w(WIDTH).max_h((h - 2.0 * MARGIN).max(200.0)).child(head).child(body).on_key(keys);
    at(card(t, panel))
}

/// 1–4 choose the option, Escape closes the lab.
fn keys(s: &mut App, ev: &KeyEvent, _: &mut rune::Tx) -> bool {
    let m = ev.mods;
    if m.cmd || m.ctrl || m.alt {
        return false;
    }
    match &ev.key {
        Key::Escape => {
            s.toggle_lab();
            true
        }
        Key::Text(ch) => match ch.as_str() {
            "1" | "2" | "3" | "4" | "5" | "6" => {
                let i: usize = ch.parse().unwrap_or(1);
                if let Some(l) = s.lab.as_mut() {
                    l.option = Opt::ALL[i - 1];
                }
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn width_index(s: &App, lab: &Lab) -> usize {
    let w = lab.width.or(s.width).unwrap_or(1280.0);
    WIDTHS.iter().enumerate().min_by(|a, b| (a.1 - w).abs().total_cmp(&(b.1 - w).abs())).map_or(2, |(i, _)| i)
}

fn section(t: &Theme, words: &str) -> El {
    text(words.to_owned()).role("heading").level(3).font(weight(t.ty.xs, t.ty.semibold)).color(t.ink_faint()).pt(t.space.at(1.0))
}

fn caption(t: &Theme, words: &str) -> El {
    text(words.to_owned()).font(t.ty.xs).color(t.ink_muted()).mt(-t.space.at(1.5))
}

fn small(t: &Theme, key: &str, words: &str, f: impl Fn(&mut Lab) + 'static) -> El {
    Button::<App>::new(key, words).variant(ButtonVariant::Secondary).size(Size::Sm).on_press(Lab::press(f)).build(t)
}

/// A label, then − n +. Setting it makes the data again.
fn stepper(t: &Theme, key: &str, label: &str, n: usize, max: usize, set: fn(&mut Lab, usize)) -> El {
    row().w_full().h(t.control.sm).center_y().gap(t.space.at(2.0)).child(text(label.to_owned()).font(t.ty.sm).color(t.ink_muted()).grow(1.0).truncate().min_w(0.0)).child(steps(t, key, label, n, max, move |l, v| {
        set(l, v);
        l.regenerate();
    }))
}

fn steps(t: &Theme, key: &str, label: &str, n: usize, max: usize, set: impl Fn(&mut Lab, usize) + Clone + 'static) -> El {
    steps_at(t, key, label, n, max, false, set)
}

/// A small step button (the states' grid): 22 points, the ghost material.
fn tiny(t: &Theme, key: String, name: String, icon: &'static rune::Icon, off: bool, f: impl Fn(&mut Lab) + 'static) -> El {
    let b = row().key(key).role("button").label(name).focusable(!off).size(22.0, 22.0).center().radius(t.radius.sm).round_as(t);
    let b = crate::ui::base::paint_state(b, &t.mat.ghost, crate::ui::base::States { disabled: off, ..Default::default() }).child(crate::ui::base::glyph(icon, t.control.icon_sm, t.ink_muted()));
    if off { b.opacity(t.control.disabled) } else { b.on_press(Lab::press(f)) }
}

fn steps_at(t: &Theme, key: &str, label: &str, n: usize, max: usize, compact: bool, set: impl Fn(&mut Lab, usize) + Clone + 'static) -> El {
    let down = set.clone();
    if compact {
        return row()
            .key(key.to_owned())
            .role("group")
            .label(format!("{label}: {n}"))
            .center_y()
            .child(tiny(t, format!("{key}-less"), format!("Fewer: {label}"), &crate::ui::icons::MINUS, n == 0, move |l| down(l, n.saturating_sub(1))))
            .child(row().w(26.0).justify_center().child(text(n.to_string()).key(format!("{key}-n")).font(tabular(weight(t.ty.sm, t.ty.medium))).color(t.ink())))
            .child(tiny(t, format!("{key}-more"), format!("More: {label}"), &crate::ui::icons::PLUS, n >= max, move |l| set(l, (n + 1).min(max))));
    }
    row()
        .key(key.to_owned())
        .role("group")
        .label(format!("{label}: {n}"))
        .gap(t.space.at(0.5))
        .center_y()
        .child(Button::<App>::new(format!("{key}-less"), format!("Fewer: {label}")).variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(&crate::ui::icons::MINUS).disabled(n == 0).on_press(Lab::press(move |l| down(l, n.saturating_sub(1)))).build(t))
        .child(row().w(28.0).justify_center().child(text(n.to_string()).key(format!("{key}-n")).font(tabular(weight(t.ty.sm, t.ty.medium))).color(t.ink())))
        .child(Button::<App>::new(format!("{key}-more"), format!("More: {label}")).variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(&crate::ui::icons::PLUS).disabled(n >= max).on_press(Lab::press(move |l| set(l, (n + 1).min(max)))).build(t))
}

/// The eight states' counts, two to a row.
fn states(t: &Theme, lab: &Lab) -> El {
    let mut grid = col().w_full().gap(t.space.at(1.0));
    for pair in 0..4 {
        let mut r = row().w_full().gap(t.space.at(3.0));
        for i in [pair * 2, pair * 2 + 1] {
            let name = super::Counts::NAMES[i];
            let key = format!("lab-count-{}", name.to_ascii_lowercase().replace(' ', "-"));
            let cell = row().w((WIDTH - 2.0 * 12.0 - 12.0) / 2.0).min_w(0.0).h(t.control.sm).center_y().gap(t.space.at(1.0)).child(text(name).font(t.ty.xs).color(t.ink_muted()).grow(1.0).truncate().min_w(0.0)).child(steps_at(t, &key, name, lab.counts.get(i), 500, true, move |l, v| {
                l.counts.set(i, v);
                l.regenerate();
            }));
            r = r.child(cell);
        }
        grid = grid.child(r);
    }
    grid
}
