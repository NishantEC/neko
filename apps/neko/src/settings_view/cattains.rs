//! Settings ▸ Cattains: every Cattain, the active ones with Open, the retired ones with Bring back, New Cattain…, and whether a
//! thread's agent may make one (docs/knowledge/cats.md).

use rune::{El, row, text};
use rune_ui_style::{ButtonVariant, Size};

use super::look::{self, Group, Row, footnote};
use super::Found;
use crate::state::App;
use crate::ui::badge::Badge;
use crate::ui::base::{Theme, Tone};
use crate::ui::button::Button;

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn card(s: &App, t: &Theme, c: &neko_protocol::Cat) -> El {
    let key = format!("settings-cat-{}", c.id);
    let n = s.tasks.iter().filter(|x| x.listed() && x.crew_of() == Some(c.id.as_str())).count();
    let count = if n == 0 { "No clowder yet".to_owned() } else { format!("{} in its clowder", neko_protocol::words::plural(n, "thread", "threads")) };
    let mut state = if c.is_active() { format!("{} · {count}", capital(&crate::sidebar::cat_words(s, c))) } else { count };
    // One an agent made says where, while that thread is there.
    if let Some(by) = c.made_in.as_ref().and_then(|m| s.tasks.iter().find(|x| &x.id == m)) {
        state.push_str(&format!(" · made in \u{201c}{}\u{201d}", by.title));
    }
    let id = c.id.clone();
    let action = if c.is_active() {
        Button::new(format!("{key}-open"), "Open").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| {
            s.settings_open = false;
            s.open_cattain(&id);
        })
        .build(t)
    } else {
        Button::new(format!("{key}-back"), "Bring back").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.bring_back_cat(&id)).build(t)
    };
    let st = if c.is_active() { crate::cattain_view::cattain_status(s, c) } else { None };
    let face = crate::faces::portrait_in(t, &format!("{key}-face"), &c.face, 24.0, st, fill_under(t));
    let face = if c.is_active() { face } else { face.opacity(0.55) };
    let mut r = Row::led(key.clone(), face, c.name.clone());
    if let Some(p) = c.purpose.as_ref().filter(|p| !p.is_empty()) {
        r = r.line(text(p.clone()).key(format!("{key}-purpose")).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(0.0));
    }
    r = r.line(text(state).key(format!("{key}-facts")).font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0));
    let mut side = row().gap(t.space.at(2.0)).center_y();
    if !c.is_active() {
        side = side.child(Badge::new(format!("{key}-retired"), "Retired").tone(Tone::Neutral).dot().build(t));
    }
    r.aside(side.child(action)).build(t).role("group").label(c.name.clone())
}

/// What a face is drawn over: the box's own ground.
fn fill_under(t: &Theme) -> rune::Color {
    crate::sidebar::panel_bg(t)
}

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    let active = s.active_cats().len();
    let about = format!(
        "Cats with a thread of their own to talk to, their own files (RULES.md, CLOWDER.md, NOTES.md, DIGEST.md) and a clowder of threads. A retired cat keeps its threads readable and takes no new threads until you bring it back. {active} of at most {} are active.",
        neko_protocol::cats::MAX_ACTIVE
    );
    let foot = f.lit(t, "settings-cats-about", footnote(t, "settings-cats-about", about));
    let mut part = Group::new("settings-cats", "Your cats").foot(foot);
    // Cattains are made here (the sidebar lists only the ones at work): name it, and its thread opens on its Profile.
    let new = Button::new("settings-new-cat", "New cat…").variant(ButtonVariant::Secondary).size(Size::Sm).icon(&crate::ui::icons::PLUS).disabled(active >= neko_protocol::cats::MAX_ACTIVE).on_press(|s: &mut App| s.start_new_cat()).build(t);
    part = part.row(Row::new("settings-new-cat-row", &crate::icons::CAT, "Make a cat").aside(f.lit_hug(t, "settings-new-cat", new)).build(t));
    for c in &s.cats {
        part = part.row(f.lit_row(t, &format!("settings-cat-{}", c.id), card(s, t, c)));
    }
    look::groups(t, vec![part.build(t)])
}
