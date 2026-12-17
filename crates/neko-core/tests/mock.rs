//! The mock generator (docs/knowledge/mocking.md): each preset writes a real store with the counts it states (the live states,
//! needs and working, are never stored), seeded and deterministic.

use neko_core::mock::{Counts, MockClock, Preset, generate};
use neko_core::{Core, RandomIds};
use neko_protocol::{PartBody, TaskStatus};

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("neko-mock-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn made(name: &str, preset: Preset, seed: u64, long: bool) -> (Core, std::path::PathBuf) {
    let d = dir(name);
    let clock = MockClock::default();
    let mut core = Core::open(&d.join("neko.sqlite3"), Box::new(clock.clone()), Box::new(RandomIds)).unwrap();
    generate(&mut core, &clock, preset, seed, long, &d).unwrap();
    (core, d)
}

/// The counts the store really has, read as a screen would, and how many threads there are.
fn counted(core: &Core) -> (Counts, usize) {
    let all = core.store.all_tasks().unwrap();
    let threads: Vec<_> = all.iter().filter(|t| t.listed() && t.workspace != neko_core::DEFAULT_WORKSPACE).collect();
    let prs = threads.iter().filter(|t| core.store.parts_of(&t.id).unwrap().iter().any(|p| matches!(p.body, PartBody::PullRequest { .. }))).count();
    let c = Counts {
        needs: threads.iter().filter(|t| t.status == TaskStatus::NeedsYou).count() as u32,
        working: threads.iter().filter(|t| t.status == TaskStatus::Working).count() as u32,
        failed: threads.iter().filter(|t| t.status == TaskStatus::Failed).count() as u32,
        unread: threads.iter().filter(|t| t.unread()).count() as u32,
        prs: prs as u32,
        kittens: all.iter().filter(|t| t.subagent.is_some()).count() as u32,
        snoozed: threads.iter().filter(|t| t.snoozed()).count() as u32,
        settled: threads.iter().filter(|t| t.settled).count() as u32,
    };
    (c, threads.len())
}

#[test]
fn each_preset_stores_the_counts_it_states() {
    for p in Preset::ALL {
        let (core, d) = made(p.name(), p, 7, false);
        let shape = p.shape();
        let (c, threads) = counted(&core);
        assert_eq!(c, shape.counts.stored(), "{} counts (needs and working are live, never stored)", p.name());
        assert_eq!(threads, shape.projects * shape.threads_per, "{} threads", p.name());
        assert_eq!(core.store.list_cats().unwrap().len(), shape.cats, "{} cats", p.name());
        assert_eq!(core.store.round_rows().unwrap().len(), shape.rounds, "{} schedules", p.name());
        assert!(core.store.pending_permissions().unwrap().is_empty(), "no request waits in a store with no daemon");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn the_live_counts_are_stated_for_the_live_step() {
    let c = Preset::Power.shape().counts;
    assert_eq!((c.needs, c.working), (4, 5));
    assert_eq!(c.stored(), Counts { needs: 0, working: 0, ..c });
    assert_eq!(Preset::parse("Power user"), Some(Preset::Power));
    assert_eq!(Preset::parse("new-user"), Some(Preset::NewUser));
    assert_eq!(Preset::parse("nonsense"), None);
}

#[test]
fn the_same_seed_makes_the_same_data_and_another_moves_the_states() {
    let titles = |c: &Core, only: fn(&neko_protocol::Task) -> bool| -> Vec<String> {
        let mut v: Vec<String> = c.store.all_tasks().unwrap().into_iter().filter(|t| only(t)).map(|t| t.title).collect();
        v.sort();
        v
    };
    let (a, da) = made("same-a", Preset::Power, 7, false);
    let (b, db) = made("same-b", Preset::Power, 7, false);
    let (c, dc) = made("same-c", Preset::Power, 8, false);
    assert_eq!(titles(&a, |_| true), titles(&b, |_| true));
    let failed = |t: &neko_protocol::Task| t.status == TaskStatus::Failed;
    assert_eq!(titles(&a, failed), titles(&b, failed));
    assert_ne!(titles(&a, failed), titles(&c, failed), "another seed fails other threads");
    for d in [da, db, dc] {
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[test]
fn long_titles_are_long() {
    let longest = |c: &Core| c.store.all_tasks().unwrap().iter().filter(|t| t.workspace != neko_core::DEFAULT_WORKSPACE).map(|t| t.title.chars().count()).max().unwrap();
    let (short, d1) = made("long-a", Preset::Power, 7, false);
    let (long, d2) = made("long-b", Preset::Power, 7, true);
    assert!(longest(&short) <= 70);
    assert!(longest(&long) > 100, "a long title is not cut by the store: {}", longest(&long));
    let _ = (std::fs::remove_dir_all(&d1), std::fs::remove_dir_all(&d2));
}

#[test]
fn ages_run_from_minutes_to_days_and_stay_under_the_week_that_settles_threads() {
    let (core, d) = made("ages", Preset::Power, 7, false);
    let now = core.now();
    let ages: Vec<i64> = core.store.all_tasks().unwrap().iter().filter(|t| t.listed() && t.workspace != neko_core::DEFAULT_WORKSPACE).map(|t| (now - t.activity_ms) / 60_000).collect();
    assert!(ages.iter().any(|a| *a < 60), "some are minutes old");
    assert!(ages.iter().any(|a| *a > 24 * 60), "some are days old");
    assert!(ages.iter().all(|a| *a < 7 * 24 * 60 + 5), "none is a week old, which the daemon would settle by itself");
    let _ = std::fs::remove_dir_all(&d);
}
