//! A project's MCP servers on screen: the Needs you card's body (every server with its exact command and the names it is handed) and
//! Settings ▸ Plugins' "From your projects" group, one block per project. Flat, hairlines, no ring unless the keyboard asks for one.

use neko_protocol::plugins::{Plugin, PluginAsk, PluginState};
use rune::{El, col, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::controls::Control;
use crate::plugins::{passes_words, state_tone, state_words};
use crate::state::App;
use crate::ui::agent::mono;
use crate::ui::badge::Badge;
use crate::ui::base::{Shape, Theme, paint};
use crate::ui::switch::Switch;
use crate::view::well;

fn rule(t: &Theme) -> El {
    row().w_full().h(1.0).fill(t.c.line)
}

/// The card's body: each server by name, its exact command in mono, the names it is handed (never a value) and, when its entry
/// changed, what differs. Then the one plain line about where the servers run.
pub fn ask_details(t: &Theme, key: &str, ask: &PluginAsk) -> El {
    let Some(p) = &ask.project else { return col() };
    let mut body = col().key(format!("{key}-ask")).w_full().gap(t.space.at(3.0));
    let mut list = col().key(format!("{key}-servers")).role("list").label("MCP servers").w_full().gap(t.space.at(3.0));
    for (i, s) in p.servers.iter().enumerate() {
        let k = format!("{key}-server-{i}");
        let mut one = col().key(format!("srv-{k}")).role("listitem").label(format!("{}: {}", s.name, s.runs)).position_in_set(i + 1, p.servers.len()).w_full().gap(t.space.at(1.5));
        let mut head = row().w_full().gap(t.space.at(2.0)).items_end().child(text(s.name.clone()).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).shrink().a11y_hidden());
        if s.changed {
            head = head.child(text("changed").font(t.ty.xs).color(t.c.warning.fg).a11y_hidden());
        }
        one = one.child(head);
        one = one.child(
            well(t, row().key(format!("{k}-runs-box")).w_full().padding(t.space.at(2.5)).radius(t.radius.md).round_as(t))
                .child(text(s.runs.clone()).key(format!("{k}-runs")).font(mono(t, t.ty.sm)).color(t.ink()).selectable(true).wrap().min_w(0.0).shrink().a11y_hidden()),
        );
        if let Some(w) = passes_words(s.remote, &s.passes) {
            one = one.child(text(w).key(format!("{k}-passes")).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).a11y_hidden());
        }
        for (j, c) in s.changes.iter().enumerate() {
            one = one.child(text(c.clone()).key(format!("{k}-change-{j}")).font(t.ty.sm).color(t.ink()).wrap().min_w(0.0).a11y_hidden());
        }
        list = list.child(one);
    }
    body = body.child(list);
    body.child(
        text("They run only in threads in this project, started by Claude Code. Neko keeps no value from the file: it passes the file's own settings through, as Claude Code would.")
            .key(format!("{key}-scope"))
            .font(t.ty.sm)
            .color(t.ink_faint())
            .wrap()
            .min_w(0.0),
    )
}
