//! Neko Mock: a small control window for the fake data of a real daemon (docs/knowledge/mocking.md).
//!
//! The real Neko is wired to the real daemon, started by `scripts/mock.sh` on a store the generator made, with the fake CLI as
//! `claude`. This window changes what the app shows with **the same requests the app sends**: it starts threads whose words carry
//! fake-CLI scripts (so a request really waits, a run really works), stops, snoozes, settles and marks threads unread. Time moves
//! with the existing debug clock. A preset, a shuffle or long titles mean a new store: this window writes a request file and the
//! script quits the daemon, generates the folder again and starts the daemon; Neko Dev reconnects as after any restart.
//! It draws with the app's own copied rune-ui parts and theme, and never touches an installed Neko or its data.
//!
//! ```text
//! neko-mock --data-dir DIR --control-dir DIR [--neko-app PATH] [--preset NAME]   (the script gives them)
//! ```

#[path = "mock/live.rs"]
mod live;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use live::Live;
use neko_app::ui::base::{ButtonVariant, Size, Theme};
use neko_app::ui::button::Button;
use neko_app::ui::segmented_control::SegmentedControl;
use neko_app::ui::switch::Switch;
use neko_protocol::client::{Client, find};
use neko_protocol::{Reply, Request};
use rune::{AppSpec, Cx, El, Tx, col, row, text};

const PRESETS: [&str; 4] = ["empty", "new", "power", "extreme"];
/// The states a preset starts live (needs you, working), as the generator states them.
const PRESET_LIVE: [(u32, u32); 4] = [(0, 0), (0, 1), (4, 5), (12, 14)];

/// What a job thread hands back to the window.
enum Msg {
    State(Live, u16),
    /// The daemon cannot be reached, or refused: the words.
    Trouble(String),
}

struct Mock {
    data_dir: PathBuf,
    control_dir: PathBuf,
    neko_app: Option<PathBuf>,
    preset: usize,
    long_titles: bool,
    /// What the daemon has now; None until it answers.
    state: Option<Live>,
    /// The live states (needs you, working) to reach once a new daemon answers.
    target: Option<(u32, u32)>,
    /// A new store was asked for and the old daemon has not gone yet.
    restarting: bool,
    clock_minutes: i64,
    trouble: Option<String>,
    /// Jobs in flight.
    busy: usize,
    inbox: Arc<Mutex<Vec<Msg>>>,
    last_look: f64,
    port: u16,
}

fn arg(name: &str) -> Option<String> {
    let mut a = std::env::args().skip(1);
    while let Some(x) = a.next() {
        if x == name {
            return a.next();
        }
    }
    None
}

fn init() -> Mock {
    let data_dir = arg("--data-dir").or_else(|| std::env::var("NEKO_DATA_DIR").ok()).map(PathBuf::from).unwrap_or_default();
    let control_dir = arg("--control-dir").map(PathBuf::from).unwrap_or_else(|| data_dir.clone());
    let neko_app = arg("--neko-app").or_else(|| std::env::var("NEKO_MOCK_NEKO_APP").ok()).filter(|p| !p.is_empty()).map(PathBuf::from);
    let preset = arg("--preset").and_then(|p| PRESETS.iter().position(|n| *n == p)).unwrap_or(2);
    Mock { data_dir, control_dir, neko_app, preset, long_titles: false, state: None, target: Some(PRESET_LIVE[preset]), restarting: false, clock_minutes: 0, trouble: None, busy: 0, inbox: Arc::default(), last_look: -10.0, port: 0 }
}

impl Mock {
    /// One job on a thread of its own (the window never waits for the network): it connects with the app's own token, and what
    /// it returns (the live counts after it) comes back through the inbox.
    fn job(&mut self, job: impl FnOnce(&mut Client) -> Result<Live, String> + Send + 'static) {
        self.busy += 1;
        let (dir, inbox) = (self.data_dir.clone(), self.inbox.clone());
        let _ = std::thread::Builder::new().name("neko-mock-request".into()).spawn(move || {
            let msg = (|| -> Result<Msg, String> {
                let (info, token) = find(&dir).map_err(|_| "Waiting for the daemon.".to_owned())?;
                let mut c = Client::connect(info.port, &token, "neko-mock").map_err(|e| e.to_string())?;
                let out = job(&mut c);
                c.close();
                out.map(|l| Msg::State(l, info.port))
            })();
            inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(msg.unwrap_or_else(Msg::Trouble));
        });
    }

    fn look(&mut self) {
        self.job(|c| live::read(c));
    }

    fn set_live(&mut self, i: usize, delta: i32) {
        let Some(mut l) = self.state else { return };
        let slot = match i {
            0 => &mut l.needs,
            1 => &mut l.working,
            2 => &mut l.failed,
            3 => &mut l.unread,
            4 => &mut l.snoozed,
            _ => &mut l.settled,
        };
        *slot = (*slot as i32 + delta).max(0) as u32;
        self.job(move |c| live::apply(c, l));
    }

    /// The clock moves forward by the real debug-clock request (the daemon runs with NEKO_DEBUG_CLOCK=1).
    fn advance(&mut self, minutes: i64) {
        self.clock_minutes += minutes;
        let ms = self.clock_minutes * 60_000;
        self.job(move |c| match c.request(Request::DebugClock { offset_ms: Some(ms) }).map_err(|e| e.to_string())? {
            Reply::Error { message, .. } => Err(message),
            _ => live::read(c),
        });
    }

    /// A new store: the script quits the daemon, generates the folder again and starts the daemon.
    fn new_store(&mut self, preset: usize, shuffle: bool, long_titles: bool) {
        self.preset = preset;
        self.long_titles = long_titles;
        self.clock_minutes = 0;
        self.target = Some(PRESET_LIVE[preset]);
        self.restarting = true;
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_secs());
        let line = format!("preset={} shuffle={} long={} seed={seed}\n", PRESETS[preset], u8::from(shuffle), u8::from(long_titles));
        let tmp = self.control_dir.join("request.tmp");
        if std::fs::write(&tmp, line).and_then(|()| std::fs::rename(&tmp, self.control_dir.join("request"))).is_err() {
            self.trouble = Some("Could not write the request for scripts/mock.sh.".into());
            self.restarting = false;
        }
    }

    /// Opens the real Neko (the development bundle) on this daemon's folder, with preferences of its own.
    fn open_neko(&mut self) {
        let Some(app) = self.neko_app.clone() else {
            self.trouble = Some("No Neko to open: start this window with scripts/mock.sh.".into());
            return;
        };
        let dir = self.data_dir.to_string_lossy().into_owned();
        let prefs = self.control_dir.join("prefs").to_string_lossy().into_owned();
        let _ = std::process::Command::new("/usr/bin/open").arg("-n").arg(&app).args(["--env", &format!("NEKO_DATA_DIR={dir}"), "--env", &format!("RUNE_PREFS_DIR={prefs}")]).spawn();
    }
}

const COUNTS: [(&str, &str); 6] = [
    ("Needs you", "Threads with a request or a question waiting"),
    ("Working", "Threads with a run going"),
    ("Failed", "Threads whose last run failed"),
    ("Unread", "Threads at rest with something unread"),
    ("Snoozed", "Threads snoozed"),
    ("Settled", "Threads settled"),
];

fn value(c: &Live, i: usize) -> u32 {
    [c.needs, c.working, c.failed, c.unread, c.snoozed, c.settled][i]
}

fn heading(t: &Theme, words: &str) -> El {
    text(words.to_owned()).role("heading").level(3).font(t.ty.sm).color(t.ink_muted())
}

fn view(s: &Mock, cx: &mut Cx<Mock>) -> El {
    let t = neko_app::view::theme(cx.system_dark(), cx.is_reduced_motion());
    let t = &t;
    let mut page = col().w_full().gap(t.space.at(4.0)).padding(t.space.at(5.0)).pt(t.space.at(9.0));
    page = page.child(text("Neko Mock").role("heading").level(1).font(t.ty.xl).color(t.ink()));
    let status = match (&s.state, &s.trouble) {
        _ if s.restarting => "Making a new store and restarting the daemon\u{2026}".to_owned(),
        (Some(_), _) if s.busy > 0 => format!("Working\u{2026} Time moved on {} min.", s.clock_minutes),
        (Some(_), _) => format!("Connected. Time moved on {} min.", s.clock_minutes),
        (None, Some(e)) => e.clone(),
        (None, None) => "Looking for the daemon\u{2026}".to_owned(),
    };
    page = page.child(text(status).key("mock-status").role("status").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    let Some(st) = s.state else {
        return col().w_full().h_full().fill(t.c.page.bg).child(page);
    };
    // Preset: a new store.
    let names = ["Empty", "New user", "Power user", "Extreme"];
    let long = s.long_titles;
    page = page.child(
        col().w_full().gap(t.space.at(1.5)).child(heading(t, "Preset (makes a new store)")).child(
            SegmentedControl::<Mock>::new("mock-preset", "Preset", &names, s.preset).full().on_change(move |s: &mut Mock, i| s.new_store(i.min(3), false, long)).build(t),
        ),
    );
    // Live counts.
    let mut counts = col().w_full().gap(t.space.at(1.0)).child(heading(t, "Live states (real threads, the fake CLI)"));
    for (i, (name, about)) in COUNTS.iter().enumerate() {
        let n = value(&st, i);
        let line = row()
            .key(format!("mock-count-{i}"))
            .role("group")
            .label(format!("{name}: {n}. {about}"))
            .w_full()
            .center_y()
            .gap(t.space.at(2.0))
            .child(text((*name).to_owned()).font(t.ty.base).color(t.ink()).w(120.0).a11y_hidden())
            .child(Button::<Mock>::new(format!("mock-count-{i}-less"), "\u{2212}").name(format!("Fewer {name}")).variant(ButtonVariant::Secondary).size(Size::Sm).disabled(n == 0).on_press(move |s: &mut Mock| s.set_live(i, -1)).build(t))
            .child(row().w(36.0).center().child(text(n.to_string()).font(t.ty.base).color(t.ink()).a11y_hidden()))
            .child(Button::<Mock>::new(format!("mock-count-{i}-more"), "+").name(format!("More {name}")).variant(ButtonVariant::Secondary).size(Size::Sm).on_press(move |s: &mut Mock| s.set_live(i, 1)).build(t));
        counts = counts.child(line);
    }
    page = page.child(counts);
    // Shuffle, clock, long titles.
    let preset = s.preset;
    page = page.child(
        col()
            .w_full()
            .gap(t.space.at(1.5))
            .child(heading(t, "Data"))
            .child(
                row()
                    .w_full()
                    .gap(t.space.at(2.0))
                    .child(Button::<Mock>::new("mock-shuffle", "Shuffle").variant(ButtonVariant::Secondary).on_press(move |s: &mut Mock| s.new_store(preset, true, long)).build(t))
                    .child(Button::<Mock>::new("mock-clock-15m", "+15 min").variant(ButtonVariant::Secondary).on_press(|s: &mut Mock| s.advance(15)).build(t))
                    .child(Button::<Mock>::new("mock-clock-1h", "+1 hour").variant(ButtonVariant::Secondary).on_press(|s: &mut Mock| s.advance(60)).build(t))
                    .child(Button::<Mock>::new("mock-clock-1d", "+1 day").variant(ButtonVariant::Secondary).on_press(|s: &mut Mock| s.advance(1440)).build(t)),
            )
            .child(Switch::<Mock>::new("mock-long-titles", "Long titles", long).show_label().on_toggle(move |s: &mut Mock| s.new_store(preset, false, !long)).build(t)),
    );
    // Open the real Neko.
    page = page.child(
        col()
            .w_full()
            .gap(t.space.at(1.5))
            .child(heading(t, "Neko"))
            .child(Button::<Mock>::new("mock-open", "Open Neko on this daemon").variant(ButtonVariant::Default).disabled(s.neko_app.is_none()).on_press(|s: &mut Mock| s.open_neko()).build(t))
            .child(text(format!("Data folder: {}", s.data_dir.display())).key("mock-folder").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0)),
    );
    if let Some(e) = &s.trouble {
        page = page.child(text(e.clone()).key("mock-trouble").role("alert").font(t.ty.sm).color(t.c.danger.fg).wrap().min_w(0.0));
    }
    col().w_full().h_full().fill(t.c.page.bg).color(t.ink()).child(page)
}

/// Takes what the job threads brought, and looks at the daemon every second. A new daemon (another port) is brought to the
/// preset's live states.
fn poll(s: &mut Mock, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let got: Vec<Msg> = std::mem::take(&mut *s.inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for m in got {
        s.busy = s.busy.saturating_sub(1);
        changed = true;
        match m {
            Msg::State(l, port) => {
                s.trouble = None;
                if port != s.port {
                    s.port = port;
                    s.restarting = false;
                }
                s.state = Some(l);
            }
            Msg::Trouble(e) => {
                s.trouble = Some(e);
                s.state = None;
            }
        }
    }
    let ready = s.state.is_some() && !s.restarting && s.busy == 0;
    if ready && let Some((needs, working)) = s.target.take() {
        let want = Live { needs, working, ..s.state.unwrap_or_default() };
        if want != s.state.unwrap_or_default() {
            s.job(move |c| live::apply(c, want));
        }
    } else if s.busy == 0 && now - s.last_look >= 1.0 {
        s.last_look = now;
        s.look();
    }
    tx.wake_after(Duration::from_millis(if s.busy > 0 { 50 } else { 500 }));
    changed
}

fn main() {
    rune::run(AppSpec::<Mock> { poll: Some(poll), fonts: rune_ui_style::fonts::install(neko_app::ui::FONTS), min_size: Some((380.0, 520.0)), ..AppSpec::new("Neko Mock", (420.0, 700.0), init, view) });
}
