//! The Usage page (docs/knowledge/usage.md, ⌘5): what Claude Code reported, read at a glance. Limit bars first, each with a tick for
//! where steady use would be by now and one plain sentence about where it is heading; then the tokens in the range by kind with the
//! cache-hit rate and the cost as reported; then the split by project and thread, kittens under their parent.
//!
//! Nothing here is estimated. A limit that only gave a status says so and draws no percentage; a cost nobody reported is not drawn.
//!
//! Keys: Tab moves through the range control and the rows, Return opens a thread, Escape goes back.

use neko_protocol::usage::UsageSum;
use neko_protocol::{ProjectUsage, ThreadUsage, UsageReport};
use rune::{El, Key, KeyEvent, Tx, col, el, row, text};
use rune_ui_style::{Size, tabular, weight};

use crate::state::App;
use crate::ui::agent::tokens;
use crate::ui::base::{Shape, Theme, paint};
use crate::ui::empty::Empty;
use crate::ui::icons;
use crate::ui::segmented_control::SegmentedControl;
use crate::usage::{Heat, LimitLine, Range, cost_words, hit_words, limit_line, live, tokens_words, API_EQUIVALENT};
use crate::view::{COLUMN, well};

/// The most threads one project lists before "and N more".
pub const THREADS_SHOWN: usize = 8;

/// A section's head.
fn head(t: &Theme, key: &str, title: &str) -> El {
    text(title.to_owned()).key(format!("{key}-head")).role("heading").level(2).font(weight(t.ty.base, t.ty.semibold)).color(t.ink())
}

/// A card: one surface.
fn card(t: &Theme, key: &str) -> El {
    well(t, col().key(key.to_owned()).w_full().radius(t.radius.xl).round_as(t)).fill(t.c.input.bg).padding(t.space.at(4.0)).gap(t.space.at(2.5))
}

/// The ink a limit is drawn in: quiet until it warms.
fn heat_ink(t: &Theme, h: Heat) -> rune::Color {
    match h {
        Heat::Quiet => t.c.primary.bg,
        Heat::Warm => t.c.warning.solid,
        Heat::Hot => t.c.danger.solid,
    }
}

/// A bar `h` high: its track, the fill to `fill`, and a thin tick where steady use would be (`tick`, 0 to 1).
pub fn bar(t: &Theme, key: &str, fill: Option<f32>, tick: Option<f32>, ink: rune::Color, h: f32) -> El {
    let track = paint(row().w_full().h(h).radius(h / 2.0), &t.mat.well.base).child(match fill {
        Some(f) if f > 0.0 => el().w_frac(f.clamp(0.0, 1.0)).h(h).radius(h / 2.0).fill(ink),
        _ => el().w(0.0).h(h),
    });
    let mut at = row().key(key.to_owned()).w_full().h(h + 8.0).center_y().a11y_hidden().child(track.absolute(0.0, 4.0));
    if let Some(tick) = tick {
        // The mark is a spacer as wide as the elapsed share of the window, then a thin line: it stands over the track.
        at = at.child(row().absolute(0.0, 0.0).w_full().h(h + 8.0).center_y().child(el().w_frac(tick.clamp(0.0, 1.0)).h(1.0)).child(el().w(2.0).h(h + 8.0).radius(1.0).fill(t.ink())));
    }
    at
}

fn limit_card(t: &Theme, l: &LimitLine, account: Option<&str>) -> El {
    let ink = heat_ink(t, l.heat);
    let key = match account {
        Some(a) => format!("usage-limit-{a}-{}", l.kind),
        None => format!("usage-limit-{}", l.kind),
    };
    let mut name = format!("{}.", l.label);
    if let Some(share) = &l.share_text {
        name = format!("{} {share} used.", l.label);
    }
    if let Some(r) = &l.resets {
        name = format!("{name} {}.", capitalise(r));
    }
    name = format!("{name} {}", l.sentence);
    let mut top = row().w_full().gap(t.space.at(2.0)).center_y().child(text(l.label.clone()).font(weight(t.ty.base, t.ty.medium)).color(t.ink()).grow(1.0).truncate().min_w(0.0));
    if let Some(r) = &l.resets {
        top = top.child(text(r.clone()).font(tabular(t.ty.sm)).color(t.ink_faint()));
    }
    if let Some(share) = &l.share_text {
        top = top.child(text(share.clone()).key(format!("{key}-share")).font(tabular(weight(t.ty.base, t.ty.semibold))).color(t.ink()));
    }
    let sentence = text(l.sentence.clone()).key(format!("{key}-sentence")).font(t.ty.sm).color(if l.heat == Heat::Quiet { t.ink_muted() } else { ink }).wrap().min_w(0.0);
    card(t, &key).role("group").label(name).child(top.a11y_hidden()).child(bar(t, &format!("{key}-bar"), l.fill, l.tick, ink, 8.0)).child(sentence.a11y_hidden())
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

fn limits(s: &App, t: &Theme) -> El {
    let zone = s.zone();
    let windows = live(&s.limits, s.now_ms);
    let mut sec = col().key("usage-limits").w_full().gap(t.space.at(3.0)).child(head(t, "usage-limits", "Limits"));
    if windows.is_empty() {
        let said = if s.limits.is_empty() { "Claude Code has not reported a limit yet. It does while a thread runs." } else { "The limits Claude Code last reported have reset. It reports again while a thread runs." };
        return sec.child(text(said).key("usage-limits-none").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    }
    // With more than one account, each has its own bars under its name (Claude Code reports a limit for the account a run used).
    if s.accounts_many() {
        for a in &s.accounts.list {
            let mine: Vec<&neko_protocol::LimitWindow> = windows.iter().copied().filter(|w| w.account == a.id).collect();
            let mut group = col().key(format!("usage-account-{}", a.id)).w_full().gap(t.space.at(3.0)).child(text(a.name.clone()).key(format!("usage-account-{}-head", a.id)).role("heading").level(3).font(weight(t.ty.base, t.ty.medium)).color(t.ink_muted()));
            if mine.is_empty() {
                group = group.child(text("No limit reported yet. It is reported while a thread runs on this account.").key(format!("usage-account-{}-none", a.id)).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
            }
            for w in mine {
                group = group.child(limit_card(t, &limit_line(w, s.now_ms, &*zone), Some(&a.id)));
            }
            sec = sec.child(group);
        }
    } else {
        for w in windows {
            sec = sec.child(limit_card(t, &limit_line(w, s.now_ms, &*zone), None));
        }
    }
    sec.child(text("The tick is where steady use would be by now.").key("usage-limits-tick").font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0))
}

/// The four kinds of tokens, in the order of their bar: read from the cache, written to it, fresh input, output.
fn kinds(sum: &UsageSum) -> [(&'static str, u64); 4] {
    [("Cached", sum.cache_read_tokens), ("Cache write", sum.cache_write_tokens), ("Input", sum.input_tokens), ("Output", sum.output_tokens)]
}

fn swatch(t: &Theme, i: usize) -> rune::Color {
    match i {
        0 => t.c.primary.bg,
        1 => t.c.primary.bg.alpha(0.5),
        2 => t.ink_faint(),
        _ => t.c.accent.fg,
    }
}

fn totals(s: &App, t: &Theme, r: &UsageReport) -> El {
    let sum = &r.total;
    let sec = col().key("usage-totals").w_full().gap(t.space.at(3.0)).child(head(t, "usage-totals", "Tokens"));
    if sum.is_empty() {
        return sec.child(text(format!("No runs {}. Runs add up here once a thread has worked.", s.usage_range.phrase())).key("usage-empty").font(t.ty.base).color(t.ink_muted()));
    }
    let hit = hit_words(sum);
    let said = match &hit {
        Some(h) => format!("{} \u{b7} {h}", tokens_words(sum)),
        None => tokens_words(sum),
    };
    let big = row().w_full().gap(t.space.at(3.0)).center_y().child(text(tokens_words(sum)).key("usage-tokens").font(tabular(weight(t.ty.xl, t.ty.medium))).color(t.ink()).a11y_hidden()).child(
        match &hit {
            Some(h) => text(h.clone()).key("usage-hit").font(tabular(weight(t.ty.lg, t.ty.regular))).color(t.ink_muted()).a11y_hidden(),
            None => text(String::new()).a11y_hidden(),
        },
    );
    let total = sum.total_tokens().max(1) as f32;
    let mut stack = paint(row().w_full().h(10.0).radius(5.0), &t.mat.well.base);
    for (i, (_, n)) in kinds(sum).into_iter().enumerate() {
        if n > 0 {
            stack = stack.child(el().w_frac(n as f32 / total).h(10.0).fill(swatch(t, i)));
        }
    }
    let mut legend = col().key("usage-kinds").role("list").label("Tokens by kind").w_full().gap(t.space.at(1.0));
    for (i, (name, n)) in kinds(sum).into_iter().enumerate() {
        let pct = (n as f64 / total as f64 * 100.0).round() as u32;
        let share = if n > 0 && pct == 0 { "<1".to_owned() } else { pct.to_string() };
        legend = legend.child(
            row()
                .key(format!("usage-kind-{i}"))
                .role("listitem")
                .label(format!("{name}: {} tokens, {share}%", tokens(n)))
                .w_full()
                .h(t.space.at(6.0))
                .gap(t.space.at(2.0))
                .center_y()
                .child(el().size(8.0, 8.0).radius(2.0).fill(swatch(t, i)).a11y_hidden())
                .child(text(name.to_owned()).font(t.ty.sm).color(t.ink_muted()).grow(1.0).a11y_hidden())
                .child(text(tokens(n)).font(tabular(t.ty.sm)).color(t.ink()).a11y_hidden())
                .child(text(format!("{share}%")).font(tabular(t.ty.sm)).color(t.ink_faint()).w(40.0).a11y_hidden().align(rune::Align::End)),
        );
    }
    let mut body = card(t, "usage-totals-card").role("group").label(format!("{said} {}", s.usage_range.phrase())).child(big).child(stack.a11y_hidden()).child(legend);
    // The cost as Claude Code reported it, and what kind of price it is.
    if let Some(c) = cost_words(sum) {
        let mut line = col().key("usage-cost").w_full().gap(t.space.at(0.5)).child(
            row().w_full().gap(t.space.at(2.0)).child(text("Cost as Claude Code reports it").font(t.ty.sm).color(t.ink_muted()).grow(1.0)).child(text(c).font(tabular(weight(t.ty.sm, t.ty.medium))).color(t.ink())),
        );
        if sum.api_equivalent {
            line = line.child(text(API_EQUIVALENT).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0));
        }
        body = body.child(line.border_sides([0.5, 0.0, 0.0, 0.0], t.c.line).pt(t.space.at(2.5)));
    }
    if let Some(m) = by_model(t, r) {
        body = body.child(m);
    }
    if r.kittens.runs > 0 {
        let k = &r.kittens;
        let mut parts = vec![tokens_words(k)];
        parts.extend(cost_words(k));
        body = body.child(text(format!("Of which kittens: {}", parts.join(" \u{b7} "))).key("usage-kittens").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    if r.side.runs > 0 {
        let k = &r.side;
        let mut parts = vec![tokens_words(k)];
        parts.extend(cost_words(k));
        body = body.child(text(format!("Of which side questions: {}", parts.join(" \u{b7} "))).key("usage-side").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    sec.child(body)
}

/// The split by model inside the Tokens card: each model's tokens, runs and reported cost, biggest first. Nothing when no run named a
/// model. The rows add up to the card's total.
fn by_model(t: &Theme, r: &UsageReport) -> Option<El> {
    if r.by_model.is_empty() {
        return None;
    }
    let mut list = col().key("usage-by-model").role("list").label("Tokens by model").w_full().gap(t.space.at(1.0));
    for m in &r.by_model {
        let name = crate::usage::model_name(&m.model);
        let runs = neko_protocol::words::plural(m.sum.runs as usize, "run", "runs");
        let mut said = format!("{name}: {}, {runs}", tokens_words(&m.sum));
        let cost = cost_words(&m.sum);
        if let Some(c) = &cost {
            said = format!("{said}, {c}");
        }
        list = list.child(
            row()
                .key(format!("usage-model-{}", if m.model.is_empty() { "none" } else { &m.model }))
                .role("listitem")
                .label(said)
                .w_full()
                .h(t.space.at(6.0))
                .gap(t.space.at(2.0))
                .center_y()
                .child(text(name).font(t.ty.sm).color(t.ink_muted()).grow(1.0).truncate().min_w(0.0).a11y_hidden())
                .child(text(tokens(m.sum.total_tokens())).font(tabular(t.ty.sm)).color(t.ink()).a11y_hidden())
                .child(text(runs).font(tabular(t.ty.sm)).color(t.ink_faint()).w(64.0).a11y_hidden().align(rune::Align::End))
                .child(text(cost.unwrap_or_default()).font(tabular(t.ty.sm)).color(t.ink()).w(72.0).a11y_hidden().align(rune::Align::End)),
        );
    }
    Some(col().key("usage-model-split").w_full().gap(t.space.at(1.5)).child(text("By model").font(t.ty.sm).color(t.ink_muted()).key("usage-by-model-head")).child(list).border_sides([0.5, 0.0, 0.0, 0.0], t.c.line).pt(t.space.at(2.5)))
}

/// A row's numbers at its right: tokens, cache hit, cost.
fn figures(t: &Theme, sum: &UsageSum, small: bool) -> El {
    let f = if small { t.ty.xs } else { t.ty.sm };
    let col_w = |w: f32, s: String, ink: rune::Color| text(s).font(tabular(f)).color(ink).w(w).align(rune::Align::End).a11y_hidden();
    row()
        .gap(t.space.at(2.0))
        .center_y()
        .child(col_w(60.0, tokens(sum.total_tokens()), t.ink()))
        .child(col_w(44.0, sum.cache_hit().map_or_else(String::new, |h| format!("{}%", (h * 100.0).round() as u32)), t.ink_muted()))
        .child(col_w(64.0, cost_words(sum).unwrap_or_default(), t.ink_muted()))
}

fn figures_name(sum: &UsageSum) -> String {
    let mut parts = vec![tokens_words(sum)];
    parts.extend(hit_words(sum));
    parts.extend(cost_words(sum));
    parts.join(", ")
}

fn thread_rows(s: &App, t: &Theme, project: &str, th: &ThreadUsage, rows: &mut Vec<El>) {
    let whole = th.whole();
    let key = format!("usage-thread-{}", th.task.0);
    let title = if th.title.trim().is_empty() { "Untitled thread".to_owned() } else { th.title.clone() };
    let known = s.tasks.iter().any(|x| x.id == th.task);
    let mut line = crate::pane_view::press_row(t, key, format!("{title}, {}", figures_name(&whole)), t.control.md + 6.0).role("listitem");
    line = line.child(text(title).font(t.ty.sm).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden()).child(figures(t, &whole, false));
    let id = th.task.clone();
    rows.push(if known { line.on_press(move |s: &mut App| s.open_task_id(&id)).on_key(move |_: &mut App, _: &KeyEvent, _: &mut Tx| false) } else { line });
    let _ = project;
    if th.kittens.is_empty() && th.side.is_empty() {
        return;
    }
    // The thread's own runs apart, when it has kittens or side questions: what they add is then plain.
    if !th.own.is_empty() {
        rows.push(
            row()
                .key(format!("usage-own-{}", th.task.0))
                .role("listitem")
                .label(format!("Itself, {}", figures_name(&th.own)))
                .w_full()
                .h(t.control.md)
                .pl(t.space.at(7.0))
                .pr(t.space.at(1.5))
                .gap(t.space.at(2.0))
                .center_y()
                .child(text("Itself").font(t.ty.xs).color(t.ink_faint()).grow(1.0).a11y_hidden())
                .child(figures(t, &th.own, true)),
        );
    }
    for k in &th.kittens {
        let who = match &k.number {
            Some(n) => format!("Kitten {n}"),
            None => "Kitten".to_owned(),
        };
        let label = format!("{who}, {}, {}", k.title, figures_name(&k.sum));
        let mut r = row().key(format!("usage-kitten-{}", k.task.0)).role("listitem").label(label).w_full().h(t.control.md).pl(t.space.at(7.0)).pr(t.space.at(1.5)).gap(t.space.at(2.0)).center_y();
        r = r.child(text(who).font(weight(t.ty.xs, t.ty.medium)).color(t.ink_muted()).a11y_hidden()).child(text(k.title.clone()).font(t.ty.xs).color(t.ink_faint()).truncate().grow(1.0).min_w(0.0).a11y_hidden());
        rows.push(r.child(figures(t, &k.sum, true)));
    }
    if !th.side.is_empty() {
        rows.push(
            row()
                .key(format!("usage-side-{}", th.task.0))
                .role("listitem")
                .label(format!("Of which side questions, {}", figures_name(&th.side)))
                .w_full()
                .h(t.control.md)
                .pl(t.space.at(7.0))
                .pr(t.space.at(1.5))
                .gap(t.space.at(2.0))
                .center_y()
                .child(text("Of which side questions").font(t.ty.xs).color(t.ink_faint()).grow(1.0).a11y_hidden())
                .child(figures(t, &th.side, true)),
        );
    }
}

fn project_block(s: &App, t: &Theme, p: &ProjectUsage) -> El {
    let whole = p.whole();
    let key = format!("usage-project-{}", p.workspace);
    let mut head = row().key(format!("{key}-head")).w_full().gap(t.space.at(2.0)).center_y().px(t.space.at(1.5)).child(
        text(p.name.clone()).role("heading").level(3).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink_muted()).truncate().grow(1.0).min_w(0.0),
    );
    head = head.child(figures(t, &whole, false));
    let mut rows: Vec<El> = Vec::new();
    for th in p.threads.iter().take(THREADS_SHOWN) {
        thread_rows(s, t, &p.workspace, th, &mut rows);
    }
    let mut list = well(t, col().key(format!("{key}-list")).role("list").label(format!("Threads in {}", p.name)).w_full().radius(t.radius.xl).round_as(t)).fill(t.c.input.bg).padding(t.space.at(1.0));
    for r in rows {
        list = list.child(r);
    }
    let mut block = col().key(key.clone()).w_full().gap(t.space.at(1.5)).child(head).child(list);
    if p.threads.len() > THREADS_SHOWN {
        block = block.child(text(format!("and {} more", p.threads.len() - THREADS_SHOWN)).key(format!("{key}-more")).font(t.ty.sm).color(t.ink_faint()).px(t.space.at(1.5)));
    }
    block
}

fn split(s: &App, t: &Theme, r: &UsageReport) -> Option<El> {
    if r.projects.is_empty() {
        return None;
    }
    let mut sec = col().key("usage-split").w_full().gap(t.space.at(4.0)).child(head(t, "usage-split", "By project and thread"));
    for p in &r.projects {
        sec = sec.child(project_block(s, t, p));
    }
    Some(sec)
}

pub fn usage_view(s: &App, t: &Theme) -> El {
    let range = SegmentedControl::<App>::new("usage-range", "Range", &Range::LABELS, s.usage_range.index()).on_change(|s: &mut App, i| s.set_usage_range(Range::at(i))).size(Size::Sm).build(t);
    let title = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(t.space.at(1.5))
        .child(text("Usage").key("usage-title").role("heading").level(1).font(weight(t.ty.xl, t.ty.medium)).color(t.ink()))
        .child(text("What Claude Code reported, as it reported it.").key("usage-sub").font(t.ty.base).color(t.ink_muted()).wrap().min_w(0.0));
    let mut page = col().key("usage").w_full().max_w(COLUMN).gap(t.space.at(7.0)).child(row().w_full().gap(t.space.at(4.0)).items_start().child(title).child(range));
    page = page.child(limits(s, t));
    match &s.usage {
        None => {
            let waiting = if s.daemon == crate::state::Daemon::Absent { "" } else { "Loading\u{2026}" };
            page = page.child(text(waiting).key("usage-loading").role("status").font(t.ty.lg).color(t.ink_muted()));
        }
        Some(r) => {
            page = page.child(totals(s, t, r));
            if let Some(sp) = split(s, t, r) {
                page = page.child(sp);
            } else if r.total.is_empty() {
                page = page.child(Empty::new("usage-none", &icons::INBOX, "Nothing used yet").description("Runs show here once Claude Code reports what they used.").build(t));
            }
        }
    }
    col().key("usage-scroll").w_full().grow(1.0).min_h(0.0).items_center().px(t.space.at(8.0)).pt(t.space.at(6.0)).pb(t.space.at(12.0)).scroll(rune::ScrollSpec { stick_bottom: false }).child(page).on_key(|s: &mut App, ev: &KeyEvent, _: &mut Tx| {
        if ev.key == Key::Escape && !(ev.mods.cmd || ev.mods.alt || ev.mods.ctrl || ev.mods.shift) {
            s.leave_usage();
            return true;
        }
        false
    })
}

/// The small meter at the sidebar's foot: what the most used limit says in a few words, with a thin bar, opening Usage. Only drawn when
/// there is something to say (`crate::usage::meter`).
pub fn meter_button(t: &Theme, m: &crate::usage::Meter, open: bool) -> El {
    let ink = heat_ink(t, m.heat);
    let mut r = row()
        .key("usage-meter")
        .role("button")
        .label(m.name.clone())
        .focusable(true)
        .w_full()
        .h(t.control.md)
        .px(t.space.at(4.0))
        .gap(t.space.at(2.5))
        .center_y()
        .radius(t.radius.md)
        .round_as(t)
        .hover_group()
        .on_press(|s: &mut App| s.open_usage());
    r = crate::ui::base::paint_state(r, &t.mat.row, crate::ui::base::States { selected: open, ..Default::default() });
    r = r.child(text(m.text.clone()).key("usage-meter-text").font(tabular(t.ty.xs)).color(if m.heat == Heat::Quiet { t.ink_muted() } else { ink }).truncate().grow(1.0).min_w(0.0).a11y_hidden());
    if let Some(f) = m.fill {
        r = r.child(paint(row().w(48.0).h(4.0).radius(2.0), &t.mat.well.base).child(el().w_frac(f.clamp(0.0, 1.0)).h(4.0).radius(2.0).fill(ink)).a11y_hidden());
    }
    r
}
