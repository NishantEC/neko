//! The real launcher against a stand-in program, never a real browser: a shell script that does what Chrome does at start (reads
//! `--user-data-dir`, writes `DevToolsActivePort` there) and then runs. The port it writes belongs to a fake CDP server, so the
//! launcher finds it, a page opens through it, and Stop ends the process by its pid.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use neko_plugin_browser::cdp::{WsCdp, page_ws};
use neko_plugin_browser::chrome::{ChromeLauncher, Found, Launcher, args, reap};
use neko_plugin_browser::fake::FakeCdp;
use neko_plugin_browser::page::{LOAD, Page};

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("neko-launch-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn stand_in(dir: &std::path::Path, port: u16, then: &str) -> Found {
    let path = dir.join("fake-chrome");
    let script = format!("#!/bin/sh\nfor a in \"$@\"; do case \"$a\" in --user-data-dir=*) d=\"${{a#--user-data-dir=}}\";; esac; done\nmkdir -p \"$d\"\nprintf '%s\\n/devtools/browser/x\\n' {port} > \"$d/DevToolsActivePort\"\necho \"$@\" > \"$d/args\"\n{then}\n");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    Found { path, name: "Stand-in".into() }
}

#[test]
fn the_launcher_reads_the_port_the_browser_wrote_and_stops_it_by_pid() {
    let dir = temp("ok");
    let fake = FakeCdp::start(None).unwrap();
    let port: u16 = fake.addr().rsplit(':').next().unwrap().parse().unwrap();
    let mut launcher = ChromeLauncher::with(stand_in(&dir, port, "exec sleep 60"));
    // The stand-in never quits on `Browser.close` as Chrome does, so Stop has to end it by its pid: it need not wait six seconds first.
    launcher.stop_grace = Duration::from_millis(300);
    assert_eq!(launcher.available().unwrap(), "Stand-in");
    let profile = dir.join("profile");
    let mut running = launcher.launch(&profile, false, Some("https://example.com/")).unwrap();
    assert_eq!(running.addr(), fake.addr());
    assert!(running.alive());
    let given = std::fs::read_to_string(profile.join("args")).unwrap();
    assert_eq!(given.trim(), args(&profile, false, Some("https://example.com/")).join(" "), "exactly the arguments Neko builds");
    let pid = running.pid().unwrap();
    let ws = page_ws(&running.addr(), Duration::from_secs(3)).unwrap();
    let mut c = WsCdp::connect(&ws, Duration::from_secs(3)).unwrap();
    assert_eq!(Page::new(&mut c).open("https://example.com/", LOAD).unwrap().0.title, "Example Domain");
    running.stop();
    assert!(!running.alive());
    // SAFETY: signal 0 only asks whether a process this test started is still there.
    assert_eq!(unsafe { libc::kill(pid as i32, 0) }, -1, "the process is gone");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_browser_that_quits_at_once_means_the_profile_is_open_elsewhere_and_is_said_so() {
    let dir = temp("busy");
    let launcher = ChromeLauncher::with(Found { path: PathBuf::from("/usr/bin/true"), name: "Stand-in".into() });
    let err = launcher.launch(&dir.join("profile"), true, None).err().unwrap();
    assert!(err.contains("quit as it started") && err.contains("close that window"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_stale_pid_that_is_not_our_browser_is_never_touched() {
    let dir = temp("reap");
    let pid_file = dir.join("pid");
    // This test's own process: its command line does not name the profile, so reaping it must do nothing.
    std::fs::write(&pid_file, std::process::id().to_string()).unwrap();
    assert!(!reap(&pid_file, &dir.join("profile")));
    assert!(!pid_file.exists(), "the file is consumed either way");
    let _ = std::fs::remove_dir_all(&dir);
}
