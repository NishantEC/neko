//! `neko-mock-store`: writes a real store of fake data into a data folder, for the real daemon to open (docs/knowledge/mocking.md).
//!
//! ```text
//! neko-mock-store --preset empty|new|power|extreme --out DIR [--seed N] [--long-titles]
//! ```
//!
//! DIR must not hold a store yet. It runs before any daemon, never calls a model, and for tests, design and the QA rig only (built
//! with the workspace's tests, never shipped).

use std::path::PathBuf;
use std::process::ExitCode;

use neko_core::mock::{MockClock, Preset, generate};
use neko_core::{Core, RandomIds};

fn main() -> ExitCode {
    let mut preset = Preset::Power;
    let (mut out, mut seed, mut long) = (None::<PathBuf>, 7u64, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--preset" => match args.next().as_deref().and_then(Preset::parse) {
                Some(p) => preset = p,
                None => return usage("--preset is empty, new, power or extreme"),
            },
            "--out" => out = args.next().map(PathBuf::from),
            "--seed" => match args.next().and_then(|n| n.parse().ok()) {
                Some(n) => seed = n,
                None => return usage("--seed takes a number"),
            },
            "--long-titles" => long = true,
            other => return usage(&format!("unknown argument {other}")),
        }
    }
    let Some(out) = out else { return usage("--out DIR is needed") };
    if let Err(e) = std::fs::create_dir_all(&out) {
        return usage(&format!("{}: {e}", out.display()));
    }
    let store = out.join(neko_protocol::files::STORE);
    if store.exists() {
        return usage(&format!("{} has a store already", out.display()));
    }
    let clock = MockClock::default();
    let mut core = match Core::open(&store, Box::new(clock.clone()), Box::new(RandomIds)) {
        Ok(c) => c,
        Err(e) => return usage(&e.to_string()),
    };
    match generate(&mut core, &clock, preset, seed, long, &out) {
        Ok(m) => {
            println!("{}: {} projects, {} threads, {} cats, {} schedules; stored {:?}", preset.name(), m.projects, m.threads, m.cats, m.rounds, m.counts);
            ExitCode::SUCCESS
        }
        Err(e) => usage(&e),
    }
}

fn usage(why: &str) -> ExitCode {
    eprintln!("neko-mock-store: {why}\nusage: neko-mock-store --preset empty|new|power|extreme --out DIR [--seed N] [--long-titles]");
    ExitCode::from(2)
}
