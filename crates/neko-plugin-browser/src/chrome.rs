//! Finding the Mac's Chrome and starting it on a profile of Neko's own. Everything that starts a process is behind [`Launcher`], so the
//! daemon's tests and the QA rig hand it [`crate::fake::FakeLauncher`] and no real browser is ever started by a test.
//!
//! The real launcher runs the installed Chromium-based browser with `--user-data-dir=<the cat's folder>`, so it is a browser of its own
//! that shares nothing with the person's own Chrome (their windows, tabs, sign-ins and extensions are never touched), and with
//! `--remote-debugging-port=0`: the browser picks a free port and writes it to `DevToolsActivePort` in the profile folder, which is
//! read from there. No port is guessed and none can clash.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A browser found on this Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    /// Its name for a screen: "Google Chrome".
    pub name: String,
}

/// Where a Chromium-based browser lives on a Mac, in the order of preference: (path under `/Applications` or `~/Applications`, name).
pub const CANDIDATES: &[(&str, &str)] = &[
    ("Google Chrome.app/Contents/MacOS/Google Chrome", "Google Chrome"),
    ("Chromium.app/Contents/MacOS/Chromium", "Chromium"),
    ("Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary", "Google Chrome Canary"),
    ("Microsoft Edge.app/Contents/MacOS/Microsoft Edge", "Microsoft Edge"),
    ("Brave Browser.app/Contents/MacOS/Brave Browser", "Brave"),
];

/// The first browser of [`CANDIDATES`] that `exists` says is there, in `/Applications` and then the person's `~/Applications`.
pub fn find_in(home: Option<&Path>, exists: impl Fn(&Path) -> bool) -> Option<Found> {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(h) = home {
        roots.push(h.join("Applications"));
    }
    CANDIDATES.iter().find_map(|(rel, name)| roots.iter().map(|r| r.join(rel)).find(|p| exists(p)).map(|path| Found { path, name: (*name).to_owned() }))
}

/// The browser on this Mac, if there is one.
pub fn find() -> Option<Found> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    find_in(home.as_deref(), |p| p.is_file())
}

/// What to say when no browser is found.
pub const NOT_FOUND: &str = "No Chrome was found on this Mac. The browser plugin uses the Google Chrome you have installed (Chromium, Edge and Brave work too). Install one and try again.";

/// The arguments the browser is started with. Pure, so a test can read them.
pub fn args(profile: &Path, headed: bool, start_url: Option<&str>) -> Vec<String> {
    let mut a = vec![
        format!("--user-data-dir={}", profile.display()),
        "--remote-debugging-port=0".to_owned(),
        "--no-first-run".to_owned(),
        "--no-default-browser-check".to_owned(),
        // The browser's cookie key would otherwise sit in the person's login Keychain, behind a prompt: the profile folder holds it all.
        "--use-mock-keychain".to_owned(),
        "--password-store=basic".to_owned(),
        "--disable-background-networking".to_owned(),
        "--disable-sync".to_owned(),
        "--mute-audio".to_owned(),
    ];
    if headed {
        a.push("--window-size=1100,800".to_owned());
    } else {
        a.push("--headless=new".to_owned());
        a.push("--window-size=1280,800".to_owned());
        a.push("--hide-scrollbars".to_owned());
    }
    a.push(start_url.unwrap_or("about:blank").to_owned());
    a
}

/// A browser that is running.
pub trait Running: Send {
    /// Its debugging address: `127.0.0.1:PORT`.
    fn addr(&self) -> String;
    /// Whether it has not quit.
    fn alive(&mut self) -> bool;
    /// Quits it: politely first (the profile is written out), then for certain. Returns when it is gone.
    fn stop(&mut self);
    /// Its process, when it has one, for the pid file (a daemon that dies leaves it; the next one reaps it by this).
    fn pid(&self) -> Option<u32>;
    /// The debugging address of the one page this browser is for, when the browser is shared and the first page of its list is not
    /// ours ([`ExistingChrome`]). None: the first page of `addr` is the one.
    fn page_ws(&self) -> Option<String> {
        None
    }
}

/// Starts browsers.
pub trait Launcher: Send + Sync {
    /// Whether a browser can be started, and its name; otherwise the plain words saying why not.
    fn available(&self) -> Result<String, String>;
    /// Starts a browser on `profile`, visible (`headed`) or not, opened on `start_url`.
    fn launch(&self, profile: &Path, headed: bool, start_url: Option<&str>) -> Result<Box<dyn Running>, String>;
}

/// The real thing: the installed Chrome.
pub struct ChromeLauncher {
    pub chrome: Option<Found>,
    /// How long Stop waits for the browser to quit on its own after `Browser.close` before it ends it by its pid.
    pub stop_grace: Duration,
}

/// What a real Chrome needs to write its profile out and quit after `Browser.close`.
const STOP_GRACE: Duration = Duration::from_secs(6);

impl ChromeLauncher {
    pub fn new() -> Self {
        ChromeLauncher { chrome: find(), stop_grace: STOP_GRACE }
    }

    /// With a program of the caller's choosing (a test's stand-in script).
    pub fn with(found: Found) -> Self {
        ChromeLauncher { chrome: Some(found), stop_grace: STOP_GRACE }
    }
}

impl Default for ChromeLauncher {
    fn default() -> Self {
        Self::new()
    }
}

/// How long a started browser has to say where it listens.
const START_WITHIN: Duration = Duration::from_secs(20);

struct Spawned {
    child: Child,
    addr: String,
    stop_grace: Duration,
}

impl Running for Spawned {
    fn addr(&self) -> String {
        self.addr.clone()
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn stop(&mut self) {
        // Politely: Browser.close over its own socket writes the profile out (cookies, so a sign-in stays).
        if let Ok(ws) = crate::cdp::browser_ws(&self.addr, Duration::from_secs(2))
            && let Ok(mut c) = crate::cdp::WsCdp::connect(&ws, Duration::from_secs(2))
        {
            use crate::cdp::Cdp;
            let _ = c.call("Browser.close", serde_json::json!({}), Duration::from_secs(3));
        }
        let end = Instant::now() + self.stop_grace;
        while Instant::now() < end {
            if !self.alive() {
                let _ = self.child.wait();
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Still there: the process this launcher started, by its pid.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn pid(&self) -> Option<u32> {
        Some(self.child.id())
    }
}

/// A Chrome somebody else started and that this launcher only connects to: a test-only stand-in for [`ChromeLauncher`], chosen by
/// `NEKO_BROWSER_CDP_URL` in a debug daemon (a release build never reads it). Each launch makes a browser context of its own in that
/// Chrome and one page in it; stopping closes that page and drops that context, and nothing else: the Chrome, and every page of
/// anyone else in it, is left alone. It exists so a machine that never lets a test start its own Chrome can still prove the page
/// scripts against a real one (`scripts/qa/browser-real.sh`). The profile folder is not used (a context has none on disk) and a
/// window cannot be shown: a visible launch is the same headless page.
pub struct ExistingChrome {
    /// `127.0.0.1:PORT`.
    pub addr: String,
}

impl ExistingChrome {
    /// From `http://127.0.0.1:9333`, `127.0.0.1:9333` or `ws://…` (the scheme and any path are dropped).
    pub fn from_url(url: &str) -> Self {
        let rest = url.split_once("://").map_or(url, |(_, r)| r);
        ExistingChrome { addr: rest.split('/').next().unwrap_or(rest).to_owned() }
    }

    fn browser(addr: &str) -> Result<crate::cdp::WsCdp, String> {
        let ws = crate::cdp::browser_ws(addr, Duration::from_secs(5)).map_err(|e| format!("The shared Chrome at {addr} did not answer: {e}."))?;
        crate::cdp::WsCdp::connect(&ws, Duration::from_secs(5)).map_err(|e| format!("The shared Chrome at {addr} did not accept the link: {e}."))
    }
}

struct Borrowed {
    addr: String,
    context: String,
    target: String,
}

impl Running for Borrowed {
    fn addr(&self) -> String {
        self.addr.clone()
    }

    fn alive(&mut self) -> bool {
        crate::cdp::http(&self.addr, "GET", "/json/list", Duration::from_secs(3)).is_ok_and(|b| b.contains(&format!("\"{}\"", self.target)))
    }

    fn stop(&mut self) {
        if let Ok(mut c) = ExistingChrome::browser(&self.addr) {
            use crate::cdp::Cdp;
            let w = Duration::from_secs(5);
            let _ = c.call("Target.closeTarget", serde_json::json!({"targetId": self.target}), w);
            let _ = c.call("Target.disposeBrowserContext", serde_json::json!({"browserContextId": self.context}), w);
        }
    }

    fn pid(&self) -> Option<u32> {
        None
    }

    fn page_ws(&self) -> Option<String> {
        Some(format!("ws://{}/devtools/page/{}", self.addr, self.target))
    }
}

impl Launcher for ExistingChrome {
    fn available(&self) -> Result<String, String> {
        Self::browser(&self.addr).map(|_| "Shared Chrome (test)".to_owned())
    }

    fn launch(&self, _profile: &Path, _headed: bool, start_url: Option<&str>) -> Result<Box<dyn Running>, String> {
        use crate::cdp::Cdp;
        let mut c = Self::browser(&self.addr)?;
        let w = Duration::from_secs(10);
        let context = c.call("Target.createBrowserContext", serde_json::json!({}), w).map_err(|e| format!("The shared Chrome made no context: {e}."))?["browserContextId"].as_str().unwrap_or("").to_owned();
        let made = c.call("Target.createTarget", serde_json::json!({"url": start_url.unwrap_or("about:blank"), "browserContextId": context, "width": 1280, "height": 800}), w);
        let target = match made {
            Ok(v) => v["targetId"].as_str().unwrap_or("").to_owned(),
            Err(e) => {
                let _ = c.call("Target.disposeBrowserContext", serde_json::json!({"browserContextId": context}), w);
                return Err(format!("The shared Chrome made no page: {e}."));
            }
        };
        Ok(Box::new(Borrowed { addr: self.addr.clone(), context, target }))
    }
}

/// `DevToolsActivePort`'s first line: the port the browser listens on.
pub fn read_port(profile: &Path) -> Option<u16> {
    std::fs::read_to_string(profile.join("DevToolsActivePort")).ok()?.lines().next()?.trim().parse().ok().filter(|p| *p > 0)
}

impl Launcher for ChromeLauncher {
    fn available(&self) -> Result<String, String> {
        self.chrome.as_ref().map(|c| c.name.clone()).ok_or_else(|| NOT_FOUND.to_owned())
    }

    fn launch(&self, profile: &Path, headed: bool, start_url: Option<&str>) -> Result<Box<dyn Running>, String> {
        let Some(chrome) = &self.chrome else { return Err(NOT_FOUND.to_owned()) };
        std::fs::create_dir_all(profile).map_err(|e| format!("Neko could not make the browser's folder: {e}."))?;
        let _ = std::fs::remove_file(profile.join("DevToolsActivePort"));
        let mut child = Command::new(&chrome.path).args(args(profile, headed, start_url)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("{} could not be started: {e}.", chrome.name))?;
        let end = Instant::now() + START_WITHIN;
        loop {
            if let Some(port) = read_port(profile) {
                return Ok(Box::new(Spawned { child, addr: format!("127.0.0.1:{port}"), stop_grace: self.stop_grace }));
            }
            // A browser already open on this profile hands the work to that one and quits at once: nothing here is ours.
            if let Ok(Some(_)) = child.try_wait() {
                return Err(format!("{} quit as it started. This cat's browser may already be open in a window of its own: close that window and try again.", chrome.name));
            }
            if Instant::now() >= end {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{} did not start within {} seconds.", chrome.name, START_WITHIN.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Whether `pid` is a browser started on `profile` (its command line names the profile folder). A pid reused by something else is never
/// touched.
pub fn pid_is_ours(pid: u32, profile: &Path) -> bool {
    let Ok(out) = Command::new("ps").args(["-p", &pid.to_string(), "-o", "command="]).output() else { return false };
    String::from_utf8_lossy(&out.stdout).contains(&format!("--user-data-dir={}", profile.display()))
}

/// Stops a browser a dead daemon left running on `profile`, by the pid it wrote, only if that pid is still that browser. Returns whether
/// one was stopped.
pub fn reap(pid_file: &Path, profile: &Path) -> bool {
    let Some(pid) = std::fs::read_to_string(pid_file).ok().and_then(|t| t.trim().parse::<u32>().ok()) else { return false };
    let _ = std::fs::remove_file(pid_file);
    if !pid_is_ours(pid, profile) {
        return false;
    }
    // SAFETY: a signal to a process this program checked is a browser it started (its command line names Neko's own profile folder).
    unsafe { libc::kill(pid as i32, libc::SIGTERM) };
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end && pid_is_ours(pid, profile) {
        std::thread::sleep(Duration::from_millis(100));
    }
    if pid_is_ours(pid, profile) {
        // SAFETY: as above.
        unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_is_found_in_applications_first_then_the_persons_own_folder() {
        let home = Path::new("/Users/example");
        let only_user = |p: &Path| p.starts_with("/Users/example/Applications") && p.ends_with("Google Chrome");
        let f = find_in(Some(home), only_user).unwrap();
        assert_eq!(f.name, "Google Chrome");
        assert!(f.path.starts_with("/Users/example/Applications"));
        let both = |p: &Path| p.ends_with("Google Chrome") || p.ends_with("Brave Browser");
        assert_eq!(find_in(Some(home), both).unwrap().path, PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"));
        let brave = |p: &Path| p.ends_with("Brave Browser");
        assert_eq!(find_in(Some(home), brave).unwrap().name, "Brave");
        assert_eq!(find_in(Some(home), |_| false), None);
    }

    #[test]
    fn the_arguments_give_the_cat_a_browser_of_its_own() {
        let p = Path::new("/data/browser/profiles/miso/chrome");
        let a = args(p, false, Some("https://example.com/"));
        assert!(a.contains(&"--user-data-dir=/data/browser/profiles/miso/chrome".to_owned()));
        assert!(a.contains(&"--remote-debugging-port=0".to_owned()), "the browser picks the port");
        assert!(a.contains(&"--headless=new".to_owned()));
        assert!(a.contains(&"--use-mock-keychain".to_owned()), "no prompt from the person's Keychain");
        assert_eq!(a.last().unwrap(), "https://example.com/");
        let h = args(p, true, None);
        assert!(!h.iter().any(|x| x.starts_with("--headless")), "taking over opens a window");
        assert_eq!(h.last().unwrap(), "about:blank");
        assert!(!a.iter().any(|x| x.contains("remote-allow-origins") || x.contains("remote-debugging-address")), "loopback only, no web page may reach it");
    }

    #[test]
    fn with_no_browser_the_launcher_says_so_plainly() {
        let l = ChromeLauncher { chrome: None, stop_grace: STOP_GRACE };
        assert_eq!(l.available().unwrap_err(), NOT_FOUND);
        assert!(l.launch(Path::new("/nonexistent/x"), false, None).is_err());
    }
}
