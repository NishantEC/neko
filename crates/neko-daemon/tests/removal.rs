//! Removing a plugin leaves nothing (docs/knowledge/plugins.md, "Remove"): one `removing_leaves_nothing` test for each kind of
//! plugin (an MCP server pasted in, a format 2 plugin from a folder, the Browser, Telegram), a Keychain that refuses keeps the
//! plugin, and a daemon killed in the middle finishes the removal at its next start. Real daemon, fake CLI, fake Bot API, fake Chrome,
//! a secrets file standing in for the Keychain: nothing real is touched.

mod support;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_plugin_telegram::fake::FakeBot;
use neko_protocol::client::Client;
use neko_protocol::plugins::*;
use neko_protocol::*;
use serde_json::json;
use support::*;

const T: Duration = Duration::from_secs(30);
const SECRET: &str = "s3cret-value-xyz";
const TOKEN: &str = "123456:ABC-placeholder-token";
const ASHA: i64 = 1001;

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn fake_mcp() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_neko-daemon")).with_file_name("neko-fake-mcp")
}

/// A data folder with a secrets file of its own beside it, and a daemon on it.
struct Rig {
    d: Daemon,
    secrets: PathBuf,
}

fn rig(name: &str, extra: &[(&str, &str)]) -> Rig {
    let dir = temp_dir(name);
    let secrets = dir.join("secrets-test.json");
    let s = secrets.to_string_lossy().into_owned();
    let mut env: Vec<(&str, &str)> = vec![("NEKO_SECRETS_FILE", &s)];
    env.extend_from_slice(extra);
    Rig { d: Daemon::start_with(dir, &env), secrets }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }

    fn secrets_text(&self) -> String {
        std::fs::read_to_string(&self.secrets).unwrap_or_default()
    }
}

fn list(c: &mut Client) -> Vec<Plugin> {
    match c.request(Request::ListPlugins).unwrap() {
        Reply::Plugins { plugins } => plugins,
        r => panic!("list: {r:?}"),
    }
}

fn paste(name: &str) -> String {
    json!({"mcpServers": {name: {"command": fake_mcp().to_string_lossy(), "args": ["--name", format!("fake-{name}")], "env": {"ACME_TOKEN": SECRET}}}}).to_string()
}

fn add_pasted(c: &mut Client, name: &str) -> Plugin {
    match c.request(Request::AddMcpJson { json: paste(name), name: None }).unwrap() {
        Reply::Plugins { mut plugins } => plugins.remove(0),
        r => panic!("add: {r:?}"),
    }
}

fn approve(c: &mut Client, p: &Plugin) -> Plugin {
    match c.request(Request::ApprovePlugin { plugin: p.id.clone(), digest: p.digest.clone() }).unwrap() {
        Reply::Plugin { plugin } => plugin,
        r => panic!("approve: {r:?}"),
    }
}

/// A format 2 plugin in a folder of the person's own, with a listed file and a secret setting.
const MAIL: &str = r#"{"neko_plugin":2,"name":"acme-mail","version":"0.3.0","description":"Read mail and draft replies.","api":"^1","tier":"mcp","contributes":{"mcp":{"command":"node","args":["${plugin.dir}/server.js"],"env":{"MAIL_PASS":"${settings.pass}"}},"settings":[{"key":"pass","kind":"secret","label":"App password","required":true}]},"grants":{"exec":["node"],"secrets":["pass"],"effects":{"read":"on","draft":"on","send":"outbox"}},"files":["server.js"]}"#;

fn add_folder(c: &mut Client, dir: &Path) -> Plugin {
    match c.request(Request::AddPluginFolder { folder: dir.to_string_lossy().into_owned() }).unwrap() {
        Reply::Plugin { plugin } => plugin,
        r => panic!("add folder: {r:?}"),
    }
}

/// Every file under `dir` (not the SQLite files, whose event log names what was removed on purpose) that holds one of `needles`, and
/// every file or folder whose name does.
fn leftovers(dir: &Path, needles: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if needles.iter().any(|n| name.contains(n)) {
                found.push(format!("name: {}", path.display()));
            }
            let meta = std::fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() && !name.starts_with("neko.sqlite3") {
                let bytes = std::fs::read(&path).unwrap_or_default();
                for n in needles {
                    if bytes.windows(n.len()).any(|w| w == n.as_bytes()) {
                        found.push(format!("{n:?} in {}", path.display()));
                    }
                }
            }
        }
    }
    found
}

fn no_marks(dir: &Path) {
    let left: Vec<_> = std::fs::read_dir(dir.join("removing")).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    assert!(left.is_empty(), "a finished removal leaves no mark: {left:?}");
}

fn stopped(d: &mut Daemon) -> neko_core::Store {
    assert!(d.stop().success());
    neko_core::Store::open(&d.dir.join("neko.sqlite3")).unwrap()
}

#[test]
fn removing_leaves_nothing_an_mcp_plugin() {
    let r = rig("removal-mcp", &[]);
    let mut c = r.client();
    let p = add_pasted(&mut c, "acme-docs");
    approve(&mut c, &p);
    assert!(r.secrets_text().contains(SECRET));
    assert_eq!(c.request(Request::RemovePlugin { plugin: p.id.clone() }).unwrap(), Reply::Ok);
    assert!(list(&mut c).is_empty());
    drop(c);
    let mut d = r.d;
    let store = stopped(&mut d);
    assert!(store.plugin_row(&p.id).unwrap().is_none() && store.plugin_values(&p.id).unwrap().is_empty(), "no row, no setting");
    let left = leftovers(&d.dir, &[SECRET, &p.id, "acme_token"]);
    assert!(left.is_empty(), "nothing of it is left in the data folder or the Keychain: {left:?}");
    no_marks(&d.dir);
}

#[test]
fn removing_leaves_nothing_a_format_2_plugin() {
    let r = rig("removal-v2", &[]);
    let mut c = r.client();
    let dir = r.d.dir.join("mail-folder");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("neko-plugin.json"), MAIL).unwrap();
    std::fs::write(dir.join("server.js"), "console.log('one')").unwrap();
    let p = add_folder(&mut c, &dir);
    let first = approve(&mut c, &p);
    assert!(matches!(c.request(Request::SetPluginSetting { plugin: p.id.clone(), key: "pass".into(), value: Some(SECRET.into()) }).unwrap(), Reply::Plugin { .. }));
    // A second approved version, so two copies are kept.
    std::fs::write(dir.join("server.js"), "console.log('two')").unwrap();
    let _ = c.request(Request::TestPlugin { plugin: p.id.clone() });
    let changed = list(&mut c).remove(0);
    assert_eq!(changed.state(), PluginState::Changed);
    let second = approve(&mut c, &changed);
    assert_eq!(second.previous.as_deref(), Some("0.3.0"));
    assert_ne!(first.digest, second.digest);
    let kept = r.d.dir.join("plugin-approved").join(&p.id);
    assert!(kept.join("current").is_dir() && kept.join("previous").is_dir());
    assert!(r.secrets_text().contains(SECRET));

    assert_eq!(c.request(Request::RemovePlugin { plugin: p.id.clone() }).unwrap(), Reply::Ok);
    drop(c);
    let mut d = r.d;
    let store = stopped(&mut d);
    assert!(store.plugin_row(&p.id).unwrap().is_none() && store.plugin_values(&p.id).unwrap().is_empty());
    assert!(!kept.exists(), "both kept copies of its files went");
    let left = leftovers(&d.dir.join("plugin-approved"), &["console.log"]);
    assert!(left.is_empty(), "{left:?}");
    let left: Vec<String> = leftovers(&d.dir, &[SECRET, &p.id]).into_iter().filter(|l| !l.contains("mail-folder")).collect();
    assert!(left.is_empty(), "no secret and no id is left anywhere: {left:?}");
    assert!(dir.join("server.js").is_file() && dir.join("neko-plugin.json").is_file(), "the person's own folder is not touched");
    no_marks(&d.dir);
}

#[test]
fn removing_leaves_nothing_the_browser() {
    let r = rig("removal-browser", &[("NEKO_BROWSER_FAKE", "1")]);
    let mut c = r.client();
    assert!(matches!(c.request(Request::SetBrowserOn { on: true }).unwrap(), Reply::Browser { browser } if browser.on));
    let profile = r.d.dir.join("browser/profiles/cat_miso/chrome/Default");
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(profile.join("Cookies"), "sign-in-of-asha").unwrap();
    assert!(matches!(c.request(Request::GetBrowser).unwrap(), Reply::Browser { browser } if browser.profiles == 1));
    match c.request(Request::RemoveBrowser).unwrap() {
        Reply::Browser { browser } => assert_eq!((browser.on, browser.profiles), (false, 0)),
        r => panic!("remove: {r:?}"),
    }
    drop(c);
    let mut d = r.d;
    let store = stopped(&mut d);
    assert!(!store.bundled_switch("browser").unwrap(), "the switch is off");
    assert!(!d.dir.join("browser").exists(), "every profile, with its sign-ins, is gone");
    // The fake Chrome's own log is the test's, not the plugin's.
    let left: Vec<String> = leftovers(&d.dir, &["sign-in-of-asha", "profiles"]);
    assert!(left.is_empty(), "{left:?}");
    no_marks(&d.dir);
}

fn paired_telegram(c: &mut Client, bot: &FakeBot) {
    let channel = |c: &mut Client, r: Request| match c.request(r).unwrap() {
        Reply::Channel { channel } => channel,
        r => panic!("channel: {r:?}"),
    };
    assert!(channel(c, Request::SetChannelOn { channel: "telegram".into(), on: true }).on);
    let info = channel(c, Request::SetChannelToken { channel: "telegram".into(), token: TOKEN.into() });
    bot.say(ASHA, "Asha", &info.code.expect("a code"), None);
    until("the pairing", || channel(c, Request::GetChannel { channel: "telegram".into() }).state == ChannelState::Paired);
}

fn telegram_rig(name: &str, extra: &[(&str, &str)]) -> (Rig, FakeBot) {
    let bot = FakeBot::start(TOKEN, None).unwrap();
    let addr = bot.addr();
    let mut env: Vec<(&str, &str)> = vec![("NEKO_TELEGRAM_API", addr.as_str()), ("NEKO_TELEGRAM_POLL_SECS", "1")];
    env.extend_from_slice(extra);
    (rig(name, &env), bot)
}

#[test]
fn removing_leaves_nothing_telegram() {
    let (r, bot) = telegram_rig("removal-telegram", &[]);
    let mut c = r.client();
    paired_telegram(&mut c, &bot);
    assert!(r.secrets_text().contains(TOKEN));
    match c.request(Request::RemoveChannel { channel: "telegram".into() }).unwrap() {
        Reply::Channel { channel } => assert_eq!((channel.on, channel.state, channel.owner, channel.bot), (false, ChannelState::Off, None, None)),
        r => panic!("remove: {r:?}"),
    }
    drop(c);
    let mut d = r.d;
    let store = stopped(&mut d);
    assert_eq!(store.channel_row("telegram").unwrap(), neko_core::channel::Row::default(), "the pairing and the settings row are gone");
    assert!(store.sent_need_ids("telegram").unwrap().is_empty(), "every message it remembers is gone");
    assert!(!store.bundled_switch("telegram").unwrap());
    let left = leftovers(&d.dir, &[TOKEN, "bot_token"]);
    assert!(left.is_empty(), "the token is out of the Keychain and out of every file: {left:?}");
    no_marks(&d.dir);
}

#[test]
fn a_keychain_that_refuses_keeps_the_plugin_and_says_why() {
    let r = rig("removal-refused", &[("NEKO_SECRETS_REFUSE", "delete")]);
    let mut c = r.client();
    let p = add_pasted(&mut c, "acme-docs");
    match c.request(Request::RemovePlugin { plugin: p.id.clone() }).unwrap() {
        Reply::Error { code: ErrorCode::Internal, message } => assert!(message.contains("acme-docs was kept") && message.contains("Keychain"), "{message}"),
        r => panic!("remove: {r:?}"),
    }
    assert_eq!(list(&mut c).len(), 1, "the plugin is kept");
    assert!(r.secrets_text().contains(SECRET), "and so is its secret: nothing is half removed");
    drop(c);
    let mut d = r.d;
    let _ = stopped(&mut d);
    no_marks(&d.dir);
}

#[test]
fn a_keychain_that_refuses_keeps_telegram_and_its_pairing() {
    let (r, bot) = telegram_rig("removal-refused-telegram", &[("NEKO_SECRETS_REFUSE", "delete")]);
    let mut c = r.client();
    paired_telegram(&mut c, &bot);
    match c.request(Request::RemoveChannel { channel: "telegram".into() }).unwrap() {
        Reply::Error { message, .. } => assert!(message.contains("Telegram was kept") && message.contains("Keychain"), "{message}"),
        r => panic!("remove: {r:?}"),
    }
    match c.request(Request::GetChannel { channel: "telegram".into() }).unwrap() {
        Reply::Channel { channel } => assert_eq!((channel.on, channel.state), (true, ChannelState::Paired)),
        r => panic!("{r:?}"),
    }
    drop(c);
    let mut d = r.d;
    let _ = stopped(&mut d);
    no_marks(&d.dir);
}

/// Starts the daemon again on a folder the last one died in, with no kill switch.
fn restart(dir: &Path, secrets: &Path, extra: &[(&str, &str)]) -> Daemon {
    let s = secrets.to_string_lossy().into_owned();
    let mut env: Vec<(&str, &str)> = vec![("NEKO_SECRETS_FILE", &s)];
    env.extend_from_slice(extra);
    Daemon::start_with(dir.to_path_buf(), &env)
}

fn died(d: &mut Daemon) {
    until("the daemon to die in the removal", || d.child.try_wait().unwrap().is_some());
    assert_eq!(d.child.try_wait().unwrap().and_then(|s| s.code()), Some(9), "it died where the test said");
}

#[test]
fn a_daemon_killed_in_the_middle_of_a_removal_finishes_it_at_the_next_start() {
    // An MCP plugin: killed after its secrets went and before its row did.
    let mut r = rig("removal-killed", &[("NEKO_DIE_IN_REMOVE", "after-secrets")]);
    r.d.keep_dir = true;
    let mut c = r.client();
    let p = add_pasted(&mut c, "acme-docs");
    let _ = c.request(Request::RemovePlugin { plugin: p.id.clone() });
    drop(c);
    died(&mut r.d);
    assert!(!r.secrets_text().contains(SECRET), "the secret was already gone");
    assert!(r.d.dir.join("removing").join(format!("{}.json", p.id)).is_file(), "the mark says what was being removed");
    assert!(neko_core::Store::open(&r.d.dir.join("neko.sqlite3")).unwrap().plugin_row(&p.id).unwrap().is_some(), "but the plugin is still there");
    let dir = r.d.dir.clone();
    let mut again = restart(&dir, &r.secrets, &[]);
    let mut c = again.client();
    until("the removal to finish", || list(&mut c).is_empty());
    until("the mark to go", || !dir.join("removing").join(format!("{}.json", p.id)).exists());
    drop(c);
    let store = stopped(&mut again);
    assert!(store.plugin_row(&p.id).unwrap().is_none() && store.plugin_values(&p.id).unwrap().is_empty());
    let left = leftovers(&dir, &[SECRET, &p.id]);
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_daemon_killed_after_the_mark_finishes_removing_the_browser_and_telegram() {
    // The Browser: killed right after the mark, before anything was deleted.
    let mut r = rig("removal-killed-browser", &[("NEKO_BROWSER_FAKE", "1"), ("NEKO_DIE_IN_REMOVE", "after-mark")]);
    r.d.keep_dir = true;
    let mut c = r.client();
    assert!(matches!(c.request(Request::SetBrowserOn { on: true }).unwrap(), Reply::Browser { browser } if browser.on));
    let profile = r.d.dir.join("browser/profiles/cat_miso/chrome/Default");
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(profile.join("Cookies"), "sign-in-of-asha").unwrap();
    let _ = c.request(Request::RemoveBrowser);
    drop(c);
    died(&mut r.d);
    assert!(r.d.dir.join("browser").exists(), "nothing had been deleted yet");
    let dir = r.d.dir.clone();
    let mut again = restart(&dir, &r.secrets, &[("NEKO_BROWSER_FAKE", "1")]);
    until("the browser's profiles to go", || !dir.join("browser").exists());
    until("the mark to go", || !dir.join("removing/browser.json").exists());
    let store = stopped(&mut again);
    assert!(!store.bundled_switch("browser").unwrap());

    // Telegram: the same.
    let bot = FakeBot::start(TOKEN, None).unwrap();
    let addr = bot.addr();
    let env = [("NEKO_TELEGRAM_API", addr.as_str()), ("NEKO_TELEGRAM_POLL_SECS", "1")];
    let mut extra = vec![("NEKO_DIE_IN_REMOVE", "after-mark")];
    extra.extend_from_slice(&env);
    let mut r = rig("removal-killed-telegram", &extra);
    r.d.keep_dir = true;
    let mut c = r.client();
    paired_telegram(&mut c, &bot);
    let _ = c.request(Request::RemoveChannel { channel: "telegram".into() });
    drop(c);
    died(&mut r.d);
    assert!(r.secrets_text().contains(TOKEN), "the token was still in the Keychain when it died");
    let dir = r.d.dir.clone();
    let mut again = restart(&dir, &r.secrets, &env);
    until("the token to leave the Keychain", || !r.secrets_text().contains(TOKEN));
    until("the mark to go", || !dir.join("removing/telegram.json").exists());
    let store = stopped(&mut again);
    assert_eq!(store.channel_row("telegram").unwrap(), neko_core::channel::Row::default());
    assert!(!store.bundled_switch("telegram").unwrap());
}
