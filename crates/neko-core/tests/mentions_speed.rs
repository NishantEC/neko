//! The `@` menu on a large project (docs/knowledge/composer.md, "Speed"): a repository of 20,000 placeholder files is listed once and
//! then searched on every key. The numbers are printed (`--nocapture`) and held to budgets a debug build meets with room to spare.

use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use neko_core::mentions;

fn tree() -> PathBuf {
    let root = std::env::temp_dir().join(format!("neko-mentions-speed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    assert!(Command::new("git").arg("-C").arg(&root).args(["init", "-q"]).status().unwrap().success());
    std::fs::write(root.join(".gitignore"), "build/\n").unwrap();
    // 20 packages x 20 folders x 50 files.
    for p in 0..20 {
        for f in 0..20 {
            let dir = root.join(format!("packages/pkg-{p:02}/src/feature{f:02}"));
            std::fs::create_dir_all(&dir).unwrap();
            for n in 0..50 {
                std::fs::write(dir.join(format!("module_{n:02}.rs")), "").unwrap();
            }
        }
    }
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::write(root.join("build/ignored_output.rs"), "").unwrap();
    std::fs::write(root.join("packages/pkg-07/src/feature13/composer_view.rs"), "").unwrap();
    root
}

#[test]
fn twenty_thousand_files_are_listed_once_and_searched_in_a_blink() {
    let root = tree();
    let began = Instant::now();
    let all = mentions::files(&root);
    let listed = began.elapsed();
    assert!(all.len() >= 20_000, "{} files", all.len());
    assert!(!all.iter().any(|f| f.starts_with("build/")), "ignored files are not listed");
    let mut slowest = std::time::Duration::ZERO;
    for q in ["", "c", "comp", "composer", "pkg07 f13 comp", "zzzz"] {
        let began = Instant::now();
        let best = mentions::best(&all, q, 8);
        let took = began.elapsed();
        slowest = slowest.max(took);
        if q == "composer" {
            assert_eq!(best[0], "packages/pkg-07/src/feature13/composer_view.rs");
        }
    }
    // The second listing is the cached one.
    let began = Instant::now();
    let _ = mentions::files(&root);
    let cached = began.elapsed();
    println!("20,000 files: first listing {listed:?}, cached {cached:?}, slowest search {slowest:?} (debug build)");
    assert!(listed.as_millis() < 3_000, "listing took {listed:?}");
    assert!(slowest.as_millis() < 120, "a search took {slowest:?}");
    assert!(cached.as_millis() < 20, "the cached listing took {cached:?}");
    let _ = std::fs::remove_dir_all(&root);
}
