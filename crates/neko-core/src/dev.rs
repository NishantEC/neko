//! Test overrides (docs/knowledge/permissions.md, "Test overrides"). The tests and the QA rig point a debug daemon at a fake CLI, a
//! helper of their own or shorter waits with `NEKO_*` variables. A release build reads none of them: a variable set in the person's
//! session (`launchctl setenv`, by any command an agent ran) must never swap the hook helper, the CLI or a limit of the Neko they use.

use std::ffi::OsString;

/// The variable `name`, in a debug build only, when it is set and not empty. A release build always says None.
pub fn var_os(name: &str) -> Option<OsString> {
    if cfg!(debug_assertions) { std::env::var_os(name).filter(|v| !v.is_empty()) } else { None }
}

/// [`var_os`] as text.
pub fn var(name: &str) -> Option<String> {
    var_os(name).and_then(|v| v.into_string().ok())
}

/// [`var`] read as a number of milliseconds (or any number), else `default`.
pub fn number<T: std::str::FromStr>(name: &str, default: T) -> T {
    var(name).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

#[cfg(test)]
mod tests {
    // `cargo test --release -p neko-core --lib dev::` runs the second; every other test run the first.
    #[test]
    #[cfg(debug_assertions)]
    fn a_debug_build_reads_its_overrides() {
        // SAFETY: this test alone reads and writes this variable.
        unsafe { std::env::set_var("NEKO_DEV_TEST_HOOK_HELPER", "/bin/true") };
        assert_eq!(super::var("NEKO_DEV_TEST_HOOK_HELPER").as_deref(), Some("/bin/true"));
        assert_eq!(super::number("NEKO_DEV_TEST_HOOK_HELPER_MS", 7u64), 7);
    }

    #[test]
    #[cfg(not(debug_assertions))]
    fn a_release_build_ignores_every_override() {
        // SAFETY: this test alone reads and writes these variables.
        unsafe {
            std::env::set_var("NEKO_HOOK_HELPER", "/bin/true");
            std::env::set_var("NEKO_HOOK_EXPIRE_MS", "1");
        }
        assert_eq!(super::var_os("NEKO_HOOK_HELPER"), None, "NEKO_HOOK_HELPER=/bin/true is ignored");
        assert_eq!(super::number("NEKO_HOOK_EXPIRE_MS", 86_340_000u64), 86_340_000);
    }
}
