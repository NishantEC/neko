//! A plain sidebar drawn from the lab's data, in House's skin: what each option shows until it is built. Each project is a header
//! that folds, its threads two-line rows led by the status mark (the title, then the state or last line and the age). Selecting a
//! row selects it in the lab only.

use rune::{El, col, row, text};
use rune_ui_style::{tabular, weight};

use super::{Lab, LabThread, ThreadState, age};
use crate::state::App;
use crate::status_mark::{Mark, SLOT};
use crate::ui::base::{Shape, States, Theme, glyph, paint_state};

/// The status mark of a lab thread.
pub fn mark(t: &LabThread) -> Mark {
    match t.state {
        ThreadState::Working => Mark::Working,
        ThreadState::NeedsYou => Mark::NeedsYou,
        ThreadState::Failed => Mark::Failed,
        ThreadState::Done | ThreadState::Idle => Mark::Idle,
    }
}

pub fn view(_s: &App, t: &Theme, lab: &Lab, lights: f32, _layer: &mut Vec<El>, which: &str) -> El {
    let px = t.space.at(2.0);
    let mut body = col().w_full().px(px).gap(t.space.at(0.5)).pb(t.space.at(4.0));
    body = body.child(row().w_full().h(crate::sidebar::header(t)).pl(t.metrics.gap).center_y().child(text(format!("Option {which} (placeholder)")).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink_muted())));
    for (pi, p) in lab.data.projects.iter().enumerate() {
        let key = format!("project:{}", p.id);
        let folded = lab.is_folded(&key, false);
        let chevron = glyph(if folded { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, t.control.icon_sm, t.ink_faint());
        body = body.child(
            row()
                .key(format!("lab-{key}"))
                .role("button")
                .label(p.name.clone())
                .expanded(!folded)
                .focusable(true)
                .w_full()
                .h(crate::sidebar::header(t))
                .pl(t.metrics.gap)
                .gap(t.space.at(1.5))
                .center_y()
                .mt(if pi == 0 { 0.0 } else { t.space.at(2.5) })
                .child(text(p.name.clone()).font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).a11y_hidden())
                .child(chevron)
                .on_press(Lab::fold_press(key.clone())),
        );
        if folded {
            continue;
        }
        let rows: Vec<&LabThread> = lab.threads_in(pi).filter(|x| Lab::active(x)).take(8).collect();
        let n = rows.len();
        let mut list = col().role("listbox").label(format!("Threads in {}", p.name)).w_full().gap(t.space.at(0.5)).focus_group();
        for (i, th) in rows.into_iter().enumerate() {
            list = list.child(thread_row(t, lab, th, i, n));
        }
        body = body.child(list);
    }
    let list = col().w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(body);
    crate::sidebar::panel(t, col().key("sidebar").role("navigation").label("Sidebar").w_full().h_full().child(super::band(t, lights)).child(list))
}

fn thread_row(t: &Theme, lab: &Lab, th: &LabThread, i: usize, n: usize) -> El {
    let selected = lab.is_selected(&th.id);
    let under = crate::sidebar::panel_bg(t);
    let r = row()
        .key(format!("lab-{}", th.id))
        .role("option")
        .label(th.title.clone())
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
    let r = paint_state(r, &t.mat.row, States { selected, ..States::default() });
    let ink = match th.state {
        ThreadState::NeedsYou => t.c.warning.fg,
        ThreadState::Failed => t.c.danger.fg,
        _ => t.ink_muted(),
    };
    let title = text(th.title.clone()).font(weight(t.ty.sm, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().min_w(0.0).a11y_hidden();
    let second = row().w_full().gap(t.space.at(1.5)).child(text(th.line.clone()).font(t.ty.xs).color(ink).truncate().grow(1.0).min_w(0.0).a11y_hidden()).child(text(age(th.age_min)).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    let lead = col().w(SLOT).h_full().justify_center().child(crate::status_mark::glyph(t, mark(th), crate::status_mark::MARK, under));
    r.child(lead).child(col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(second)).on_press(Lab::select_press(th.id.clone()))
}
