//! Temporary folders for tests, shared by the three test suites (crates/neko-core, crates/neko-daemon and apps/neko include this
//! file with `#[path]`). Every folder made or named here is removed when the test binary ends, pass or fail, except:
//!
//! - a folder whose test failed is kept, and its path printed, so the failure can be looked at;
//! - `NEKO_KEEP_TEST_DIRS=1` keeps them all (and prints where they are).
//!
//! A guard that removes its folder on drop calls [`remove`], which keeps the folder while its test is panicking. The sweep at exit
//! is the backstop for folders no guard holds (a helper that returns a path, a folder kept for a second daemon). See
//! docs/knowledge/qa.md, "Temporary folders".
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, Once};

/// Every folder to remove at exit, with the test (its thread's name) that made it.
static DIRS: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());
/// The tests that panicked.
static FAILED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ONCE: Once = Once::new();

fn test_name() -> String {
    std::thread::current().name().unwrap_or("main").to_owned()
}

/// Whether `NEKO_KEEP_TEST_DIRS=1` asks to keep every folder.
pub fn keep_all() -> bool {
    std::env::var_os("NEKO_KEEP_TEST_DIRS").is_some_and(|v| v == "1")
}

/// A new empty folder `<temp>/<prefix>-<pid>-<n>-<nanos>`, removed when the binary ends.
pub fn dir(prefix: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let d = std::env::temp_dir().join(format!("{prefix}-{}-{n}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display()));
    track(&d);
    d
}

/// Removes `path` when the binary ends, as [`dir`]'s folders are (for a folder made another way).
pub fn track(path: &Path) {
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Ok(mut f) = FAILED.lock() {
                f.push(test_name());
            }
            before(info);
        }));
        // SAFETY: registers a plain function with no arguments to run at exit.
        unsafe { libc::atexit(sweep) };
    });
    if let Ok(mut d) = DIRS.lock() {
        d.push((path.to_path_buf(), test_name()));
    }
}

/// For a guard's drop: removes the folder now, unless its test is failing or every folder is kept (then it says where it is).
pub fn remove(path: &Path) {
    if std::thread::panicking() || keep_all() {
        eprintln!("kept the test folder {}", path.display());
        return;
    }
    let _ = std::fs::remove_dir_all(path);
}

extern "C" fn sweep() {
    let failed = FAILED.lock().map(|f| f.clone()).unwrap_or_default();
    let Ok(dirs) = DIRS.lock() else { return };
    for (path, test) in dirs.iter() {
        if !path.exists() {
            continue;
        }
        if keep_all() || failed.contains(test) {
            eprintln!("kept the test folder of {test}: {}", path.display());
            continue;
        }
        let _ = std::fs::remove_dir_all(path);
    }
}
