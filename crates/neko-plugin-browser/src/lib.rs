//! The browser plugin (docs/knowledge/browser.md): a Chrome profile of its own for each cat, driven over the Chrome DevTools Protocol,
//! offered to a cat's runs as tools of Neko's own MCP server while the plugin is on.
//!
//! This crate holds what needs no Neko state: where a profile lives, which addresses may be opened, the tools the agent is told,
//! the page scripts, a small CDP client over a WebSocket, finding and launching the Mac's Chrome (behind the [`chrome::Launcher`]
//! trait, so nothing here has to start a real browser to be tested) and a fake CDP server that stands in for Chrome in tests and in
//! the QA rig. The daemon's `browser.rs` joins it to the store, the permissions and the protocol.
//!
//! The crate starts a process only through a [`chrome::Launcher`] it is handed, and the one real launcher only ever runs the
//! installed Chrome with a `--user-data-dir` of Neko's own.

use std::path::{Path, PathBuf};

pub mod cdp;
pub mod chrome;
pub mod fake;
pub mod js;
pub mod page;
pub mod tools;

/// The plugin's name, as Settings, the store and the docs say it.
pub const PLUGIN: &str = "browser";

/// The folder all browser data lives in, under Neko's data folder. Removing the plugin removes it whole.
pub fn root(data: &Path) -> PathBuf {
    data.join("browser")
}

/// A profile key made safe as a folder name: letters, digits, `-` and `_` stay; anything else becomes `_`.
pub fn safe_key(key: &str) -> String {
    let k: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(80).collect();
    if k.is_empty() { "_".to_owned() } else { k }
}

/// A cat's own Chrome profile: the `--user-data-dir` its browser is started with. Sign-ins live here and nowhere else.
pub fn profile_dir(data: &Path, key: &str) -> PathBuf {
    root(data).join("profiles").join(safe_key(key)).join("chrome")
}

/// The keys of the profiles on disk (the folders under `profiles/`).
pub fn profile_keys(data: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(root(data).join("profiles")).map(|d| d.filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Deletes every profile and everything else the plugin keeps. Returns how many profiles there were. A folder that is not there is not
/// an error.
pub fn remove_all(data: &Path) -> std::io::Result<usize> {
    let n = profile_keys(data).len();
    match std::fs::remove_dir_all(root(data)) {
        Ok(()) => Ok(n),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

/// The host of an address (lower case, no port, no user), when it has one: `https://Example.com:8080/a` is `example.com`.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    let host = if let Some(v6) = authority.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { authority.split(':').next().unwrap_or("") };
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// An address the agent may ask to open: `http` and `https` only. A bare `example.com/a` gets `https://`. Anything else (`file:`,
/// `javascript:`, `data:`, `chrome:`, `about:`) is refused in words, so a cat's browser never reads the person's files or runs a script
/// as the address.
pub fn clean_url(input: &str) -> Result<String, String> {
    let u = input.trim();
    if u.is_empty() {
        return Err("browser_open needs an address, such as https://example.com/.".into());
    }
    if u.len() > 2_000 || u.chars().any(char::is_whitespace) {
        return Err("That address is not one Neko can open: it has spaces or is far too long.".into());
    }
    let first = u.split(['/', '?', '#']).next().unwrap_or("");
    let port_only = first.rsplit_once(':').is_some_and(|(_, p)| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    let full = if let Some((scheme, _)) = u.split_once("://") {
        if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") {
            return Err(format!("Neko opens only http and https addresses, not {scheme}."));
        }
        u.to_owned()
    } else if first.contains(':') && !port_only {
        let scheme = first.split(':').next().unwrap_or("");
        return Err(format!("Neko opens only http and https addresses, not {scheme}."));
    } else {
        format!("https://{u}")
    };
    host_of(&full).map(|_| full).ok_or_else(|| "That address has no site in it.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_is_a_folder_of_its_own_under_the_data_folder() {
        let p = profile_dir(Path::new("/data"), "cat_miso");
        assert_eq!(p, PathBuf::from("/data/browser/profiles/cat_miso/chrome"));
        assert_eq!(safe_key("../x y"), "___x_y", "a key can never leave the profiles folder");
        assert_eq!(safe_key(""), "_");
    }

    #[test]
    fn hosts_are_read_without_port_user_or_case() {
        assert_eq!(host_of("https://Example.com:8080/a?b#c").as_deref(), Some("example.com"));
        assert_eq!(host_of("https://user:pw@example.org/").as_deref(), Some("example.org"));
        assert_eq!(host_of("http://[::1]:3000/").as_deref(), Some("::1"));
        assert_eq!(host_of("about:blank"), None);
    }

    #[test]
    fn only_web_addresses_open() {
        assert_eq!(clean_url("example.com/a").unwrap(), "https://example.com/a");
        assert_eq!(clean_url("  http://example.com ").unwrap(), "http://example.com");
        assert_eq!(clean_url("localhost:3000/x").unwrap(), "https://localhost:3000/x", "a port is not a scheme");
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "data:text/html,hi", "chrome://settings", "about:blank", "ftp://example.com", "", "a b"] {
            assert!(clean_url(bad).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn removing_deletes_every_profile_and_counts_them() {
        let d = std::env::temp_dir().join(format!("neko-browser-lib-{}", std::process::id()));
        for k in ["a", "b"] {
            std::fs::create_dir_all(profile_dir(&d, k)).unwrap();
        }
        assert_eq!(profile_keys(&d), ["a", "b"]);
        assert_eq!(remove_all(&d).unwrap(), 2);
        assert!(!root(&d).exists());
        assert_eq!(remove_all(&d).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }
}
