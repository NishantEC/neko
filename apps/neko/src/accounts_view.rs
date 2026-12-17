//! Claude accounts, drawn (docs/knowledge/accounts.md): Settings ▸ Accounts (the cards, the add form, the sign-in terminal, which
//! account each project and cat uses), and the out-of-limit card's words and buttons (in Needs you and above the thread's composer).

use neko_protocol::accounts::{Account, AccountChoice, AccountScope};
use neko_protocol::{Need, NeedsItem, Task, TaskId};
use rune::{El, col, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::accounts::{plain_resets, until_words};
use crate::settings_view::{Found, h4, note, section};
use crate::state::App;
use crate::ui::badge::Badge;
use crate::ui::base::{Shape, Theme, Tone, paint};
use crate::ui::button::Button;
use crate::ui::input::Input;

/// The sign-in's grid is this tall, in points.
const SIGN_IN_HEIGHT: f32 = 240.0;

fn state_of(a: &Account) -> (&'static str, Tone) {
    match a.signed_in {
        Some(true) => ("Signed in", Tone::Success),
        Some(false) => ("Not signed in", Tone::Warning),
        None => ("Unknown until its first run", Tone::Neutral),
    }
}

fn card(s: &App, t: &Theme, a: &Account) -> El {
    let key = format!("account-{}", a.id);
    let (word, tone) = state_of(a);
    let renaming = s.accounts.rename.as_ref().filter(|(id, _)| id == &a.id);
    let title = match renaming {
        Some(_) => {
            let id = a.id.clone();
            Input::new(format!("{key}-rename"), &s.accounts.rename.as_ref().expect("renaming").1, |s: &mut App| &mut s.accounts.rename.as_mut().expect("renaming").1).name("Account name").on_submit(|s: &mut App| s.submit_rename_account()).width(220.0).build(t).key(format!("{key}-rename-field-{id}"))
        }
        None => text(a.name.clone()).role("heading").level(4).font(weight(t.ty.md, t.ty.medium)).color(t.ink()).truncate().min_w(0.0).shrink(),
    };
    // The provider's mark before the account's name (docs/knowledge/design.md, "Provider marks").
    let head = row().w_full().gap(t.space.at(3.0)).center_y().child(crate::provider_mark::mark(t, &a.runtime, t.control.icon).key(format!("{key}-mark"))).child(row().grow(1.0).min_w(0.0).child(title)).child(Badge::new(format!("{key}-state"), word).tone(tone).dot().build(t));
    let mut facts: Vec<String> = Vec::new();
    facts.push(match &a.folder {
        Some(f) => f.replace(&std::env::var("HOME").unwrap_or_default(), "~"),
        None if a.runtime == neko_protocol::accounts::CODEX => "~/.codex".to_owned(),
        None if a.runtime == neko_protocol::accounts::GEMINI => "~/.gemini".to_owned(),
        None => "~/.claude".to_owned(),
    });
    if s.providers_offered() {
        facts.insert(0, neko_protocol::accounts::runtime_words(&a.runtime).to_owned());
    }
    if let Some(l) = &a.login {
        facts.push(format!("Signed in with {l}"));
    }
    if a.threads > 0 {
        facts.push(neko_protocol::words::plural(a.threads as usize, "thread", "threads"));
    }
    let mut c = paint(col().key(key.clone()).role("group").label(format!("{}: {word}", a.name)).w_full().padding(t.metrics.inset).gap(t.space.at(2.5)).radius(t.radius.xl).round_as(t), &t.mat.slab.base).child(head);
    c = c.child(text(facts.join(" \u{b7} ")).key(format!("{key}-facts")).font(t.ty.base).color(t.ink_muted()).wrap().min_w(0.0));
    if let Some(ms) = a.out_until_ms.filter(|ms| *ms > s.now_ms) {
        c = c.child(text(format!("Out of its usage limit until {}.", until_words(ms, s.now_ms, s.utc_offset_s))).key(format!("{key}-out")).font(t.ty.sm).color(t.c.warning.fg).wrap().min_w(0.0));
    }
    if a.signed_in.is_none() {
        c = c.child(note(t, &format!("{key}-unknown"), &format!("The installed {} could not say, and a run will tell. Nothing is spent to find out.", provider_name(&a.runtime))));
    }
    let mut buttons = row().key(format!("{key}-buttons")).w_full().gap(t.space.at(2.0)).center_y();
    let id = a.id.clone();
    if renaming.is_none() {
        let i = id.clone();
        buttons = buttons.child(Button::<App>::new(format!("{key}-rename-start"), "Rename").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.start_rename_account(&i)).build(t));
    }
    if a.is_default() {
        if a.signed_in == Some(false) {
            c = c.child(text("Sign in in Terminal:").font(t.ty.sm).color(t.ink_faint())).child(crate::task_view::command_line(t, &format!("{key}-sign-in-line"), sign_in_line(&a.runtime)));
        }
    } else {
        let i = id.clone();
        let word = if a.signed_in == Some(true) { "Sign in again" } else { "Sign in" };
        buttons = buttons.child(Button::<App>::new(format!("{key}-sign-in"), word).variant(if a.signed_in == Some(true) { ButtonVariant::Secondary } else { ButtonVariant::Default }).size(Size::Sm).on_press(move |s: &mut App| s.start_sign_in(&i)).build(t));
        let i = id.clone();
        let asking = s.accounts.confirm_remove.as_deref() == Some(a.id.as_str());
        let words = if asking { "Remove it" } else { "Remove" };
        buttons = buttons.child(el_grow()).child(Button::<App>::new(format!("{key}-remove"), words).variant(if asking { ButtonVariant::Destructive } else { ButtonVariant::Ghost }).size(Size::Sm).disabled(a.threads > 0).on_press(move |s: &mut App| s.remove_account(&i)).build(t));
        if a.threads > 0 {
            c = c.child(note(t, &format!("{key}-remove-why"), "Threads are on this account, so it stays. Its folder is never deleted by Neko."));
        } else if asking {
            c = c.child(note(t, &format!("{key}-remove-words"), "Neko forgets the account. Its folder and login stay where they are."));
        }
    }
    c.child(buttons)
}

/// A provider's name, as the Provider choice words it.
fn provider_name(runtime: &str) -> &'static str {
    match runtime {
        neko_protocol::accounts::CODEX => "Codex",
        neko_protocol::accounts::GEMINI => "Gemini",
        _ => "Claude Code",
    }
}

/// The command that signs a provider's own account in, in Terminal.
fn sign_in_line(runtime: &str) -> &'static str {
    match runtime {
        neko_protocol::accounts::CODEX => "codex login",
        neko_protocol::accounts::GEMINI => "gemini",
        _ => "claude auth login",
    }
}

/// What the folder is, for the form.
fn folder_words(runtime: &str) -> String {
    match runtime {
        neko_protocol::accounts::GEMINI => "Folder (Gemini keeps this account's login and conversations in a .gemini folder inside it)".to_owned(),
        r => format!("Folder ({} keeps this account's login and conversations in it)", provider_name(r)),
    }
}

/// What Add and sign in does, for the form.
fn add_words(runtime: &str) -> String {
    match runtime {
        neko_protocol::accounts::GEMINI => "The folder is made empty. Then a terminal runs `gemini` for it: choose how to sign in there, finish in the browser, then press Ctrl+C twice to leave it. Neko never sees the login.".to_owned(),
        r => format!("The folder is made empty. Then a terminal runs `{}` for it, and you finish signing in in the browser. Neko never sees the login.", sign_in_line(r)),
    }
}

fn el_grow() -> El {
    rune::el().grow(1.0)
}

fn add_form(s: &App, t: &Theme) -> El {
    let Some(f) = &s.accounts.form else {
        return row().child(Button::<App>::new("accounts-add", "Add account\u{2026}").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(|s: &mut App| s.open_add_account()).build(t));
    };
    let name = Input::new("accounts-add-name", &f.name, |s: &mut App| &mut s.accounts.form.as_mut().expect("the form is open").name).name("Account name").placeholder("Work").on_submit(|s: &mut App| s.submit_add_account()).build(t);
    let folder = Input::new("accounts-add-folder", &f.folder, |s: &mut App| &mut s.accounts.form.as_mut().expect("the form is open").folder).name("Configuration folder").placeholder(s.proposed_folder()).on_submit(|s: &mut App| s.submit_add_account()).build(t);
    let runtime = if f.runtime.is_empty() { neko_protocol::accounts::CLAUDE } else { f.runtime.as_str() };
    let provider = if s.providers_offered() {
        let all = s.providers();
        let chosen = all.iter().position(|r| *r == runtime);
        let labels: Vec<(&str, Option<&str>)> = all.iter().map(|r| (provider_name(r), None)).collect();
        crate::ui::radio_group::RadioGroup::<App>::new("accounts-add-provider", "Provider", &labels, chosen).on_change(move |s: &mut App, i| {
            let rt = s.providers().get(i).copied().unwrap_or(neko_protocol::accounts::CLAUDE);
            s.set_form_runtime(rt);
        }).build(t)
    } else {
        rune::el()
    };
    let ready = neko_protocol::accounts::clean_name(&f.name.text).is_some();
    let go = Button::<App>::new("accounts-add-go", "Add and sign in").size(Size::Sm).disabled(!ready).on_press(|s: &mut App| s.submit_add_account()).build(t);
    let cancel = Button::<App>::new("accounts-add-cancel", "Cancel").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.cancel_add_account()).build(t);
    paint(col().key("accounts-add-form").role("group").label("Add account").w_full().padding(t.metrics.inset).gap(t.space.at(2.5)).radius(t.radius.xl).round_as(t), &t.mat.slab.base)
        .child(h4(t, "Add account"))
        .child(provider)
        .child(text("Name").font(t.ty.sm).color(t.ink_faint()))
        .child(name)
        .child(text(folder_words(runtime)).font(t.ty.sm).color(t.ink_faint()))
        .child(folder)
        .child(note(t, "accounts-add-words", add_words(runtime)))
        .child(row().gap(t.space.at(2.0)).child(go).child(cancel))
}

/// The terminal a sign-in runs in, drawn on the page.
fn sign_in_panel(s: &App, t: &Theme) -> Option<El> {
    let si = s.accounts.signin.as_ref()?;
    let name = s.account_name(&si.account);
    let info = si.terminal.as_ref().and_then(|id| s.terminal_info(id));
    let alive = info.is_none_or(|i| i.alive);
    let grid = match &si.terminal {
        Some(id) => col().w_full().h(SIGN_IN_HEIGHT).child(crate::terminal_view::grid(s, t, id, s.term.screens.get(id), alive, true)),
        None => col().w_full().h(SIGN_IN_HEIGHT).padding(t.space.at(3.0)).child(text("Starting\u{2026}").font(t.ty.sm).color(t.ink_faint())),
    };
    let words = if alive { "Finish signing in in the browser window that opens. Nothing typed here is kept." } else { "The sign-in ended. The status above is what Claude Code says now." };
    let done = Button::<App>::new("accounts-signin-close", if alive { "Cancel" } else { "Done" }).variant(if alive { ButtonVariant::Ghost } else { ButtonVariant::Default }).size(Size::Sm).on_press(|s: &mut App| s.close_sign_in()).build(t);
    Some(
        paint(col().key("accounts-signin").role("group").label(format!("Signing in {name}")).w_full().padding(t.metrics.inset).gap(t.space.at(2.5)).radius(t.radius.xl).round_as(t), &t.mat.slab.base)
            .child(row().w_full().center_y().child(h4(t, &format!("Signing in {name}")).grow(1.0)).child(done))
            .child(note(t, "accounts-signin-words", words))
            .child(grid),
    )
}

/// Which account each project's and each cat's new threads use: a press goes to the next account.
fn defaults(s: &App, t: &Theme) -> Option<El> {
    if !s.accounts_many() {
        return None;
    }
    let mut c = section(t, "accounts-defaults", "Which account", Some("A thread uses its own account, else its cat's, else its project's, else Default. Press a name to change it."));
    let mut any = false;
    let line = |key: String, name: String, who: String, scope: AccountScope, id: String| {
        let b = crate::controls::Control::<App>::new(key, who.clone()).name(format!("Account for {name}: {who}. Press for the next account")).variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.cycle_account_default(scope, &id)).build(t);
        row().w_full().gap(t.space.at(3.0)).center_y().child(text(name.clone()).font(t.ty.base).color(t.ink()).truncate().min_w(0.0).shrink().grow(1.0)).child(b)
    };
    let mut rows = col().key("accounts-defaults-list").w_full().gap(t.space.at(2.0));
    for w in s.workspaces.iter().filter(|w| w.is_active()) {
        any = true;
        let who = s.account_name(&s.account_of(None, None, None, Some(&w.id)));
        rows = rows.child(line(format!("accounts-project-{}", w.id), w.name.clone(), who, AccountScope::Project, w.id.clone()));
    }
    for cat in s.cats.iter().filter(|c| c.is_active()) {
        any = true;
        let who = s.account_name(&s.account_of(None, None, Some(&cat.id), None));
        rows = rows.child(line(format!("accounts-cat-{}", cat.id), cat.name.clone(), who, AccountScope::Cat, cat.id.clone()));
    }
    if !any {
        return None;
    }
    c = c.child(rows);
    Some(c)
}

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    let mut p = col().w_full().gap(t.space.at(8.0));
    let mut list = section(t, "settings-accounts", if s.providers_offered() { "Accounts" } else { "Claude accounts" }, Some(if s.providers_offered() { "Each account is a login of one provider (Claude Code, Codex or Gemini) in a folder of its own. Each provider's first account is its own (~/.claude, ~/.codex, ~/.gemini). A thread stays on the account it started on, unless you move it: it then goes on from a summary." } else { "Each account is a Claude Code login in a folder of its own. The Default account is Claude Code's own (~/.claude). A thread stays on the account it started on." }));
    if !s.accounts.loaded {
        list = list.child(text("Reading the accounts\u{2026}").key("accounts-loading").role("status").font(t.ty.base).color(t.ink_faint()));
    }
    for a in &s.accounts.list {
        list = list.child(card(s, t, a));
    }
    if let Some(n) = &s.accounts.notice {
        list = list.child(text(n.clone()).key("accounts-notice").role("status").font(t.ty.sm).color(t.c.danger.fg).wrap().min_w(0.0));
    }
    if let Some(panel) = sign_in_panel(s, t) {
        list = list.child(panel);
    }
    list = list.child(f.lit(t, "settings-add-account", add_form(s, t)));
    p = p.child(f.lit(t, "settings-accounts", list));
    if let Some(d) = defaults(s, t) {
        p = p.child(f.lit(t, "settings-account-defaults", d));
    }
    p
}

// ---- The out-of-limit card ---------------------------------------------------------------------------------------------------------

/// "Work is out until 17:05. Continue on Personal?"
pub fn limit_words(s: &App, name: &str, resets: Option<&str>, resets_ms: Option<i64>, options: &[AccountChoice]) -> String {
    let until = resets_ms.filter(|ms| *ms > s.now_ms).map(|ms| until_words(ms, s.now_ms, s.utc_offset_s)).or_else(|| resets.map(plain_resets));
    let out = neko_protocol::accounts::out_words(name, until.as_deref());
    match options {
        [] => out,
        many => format!("{out} Continue on {}?", many.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(" or ")),
    }
}

/// The card's buttons: one for each other account, Wait, or (no other account) Add account… and Wait.
pub fn limit_buttons(t: &Theme, key: &str, item: &str, task: &TaskId, options: &[AccountChoice]) -> Vec<El> {
    let mut out = Vec::new();
    for (i, o) in options.iter().enumerate() {
        let (task, account) = (task.clone(), o.id.clone());
        let b = Button::<App>::new(format!("{key}-continue-{}", o.id), format!("Continue on {}", o.name)).variant(if i == 0 { ButtonVariant::Default } else { ButtonVariant::Secondary }).size(Size::Sm).on_press(move |s: &mut App| s.continue_on_account(&task, &account)).build(t);
        out.push(b);
    }
    if options.is_empty() {
        out.push(Button::<App>::new(format!("{key}-add"), "Add account\u{2026}").size(Size::Sm).on_press(|s: &mut App| s.open_add_account()).build(t));
    }
    let item = item.to_owned();
    out.push(Button::<App>::new(format!("{key}-wait"), "Wait").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut App| s.wait_out_limit(&item)).build(t));
    out
}

/// The card above the open thread's composer, while its account is out and nothing was said about it yet.
pub fn limit_card(s: &App, t: &Theme, task: &Task) -> Option<El> {
    let item: &NeedsItem = s.visible_needs().into_iter().find(|i| i.task == task.id && matches!(i.need, Need::Limit { .. }))?;
    let Need::Limit { account_name, resets, resets_ms, options, .. } = &item.need else { return None };
    let key = "waiting-limit";
    let words = limit_words(s, account_name, resets.as_deref(), *resets_ms, options);
    let mut buttons = row().key(format!("{key}-answers")).w_full().gap(t.space.at(2.0)).center_y();
    for b in limit_buttons(t, key, &item.id, &task.id, options) {
        buttons = buttons.child(b);
    }
    let inner = paint(col().key(key).role("region").label("Out of its usage limit").w_full().padding(t.metrics.inset).gap(t.space.at(2.5)).radius(t.radius.xl).round_as(t), &t.mat.slab.base)
        .child(text(words).key(format!("{key}-words")).font(t.ty.base).color(t.ink()).wrap().min_w(0.0))
        .child(buttons);
    Some(inner)
}
