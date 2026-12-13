//! A nearly full disk (stress test, 2026-12-13): the data folder on a small disk image, filled to the last few KB. Ignored by default;
//! `NEKO_DISK_DIR` names a folder on a mounted disk image the test may fill:
//!
//! ```text
//! hdiutil create -size 40m -fs APFS -volname nekofull /tmp/nekofull.dmg && hdiutil attach /tmp/nekofull.dmg
//! NEKO_DISK_DIR=/Volumes/nekofull/data cargo test -p neko-daemon --test disk_full -- --ignored --nocapture
//! ```

mod support;
use std::io::Write;
use std::time::{Duration, Instant};

use neko_protocol::*;
use support::*;

#[test]
#[ignore = "needs a small disk image: NEKO_DISK_DIR"]
fn a_full_disk_refuses_in_words_and_loses_nothing_already_kept() {
    let dir = std::path::PathBuf::from(std::env::var("NEKO_DISK_DIR").expect("NEKO_DISK_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut d = Daemon::start_in(dir.clone());
    d.keep_dir = true;
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    let Reply::Task { task: first } = c.request(Request::CreateTask { crew: None, words: "Before the disk fills [fake:plain]".into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() else { panic!("create") };
    let t = Instant::now();
    while !matches!(c.request(Request::GetTask { task: first.id.clone() }).unwrap(), Reply::Task { task } if task.status == TaskStatus::Done) {
        assert!(t.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(50));
    }
    // Fill the disk.
    let filler = dir.parent().unwrap().join("filler");
    let mut f = std::fs::File::create(&filler).unwrap();
    let block = vec![7u8; 64 * 1024];
    while f.write_all(&block).is_ok() {}
    let small = vec![7u8; 1024];
    while f.write_all(&small).is_ok() {}
    let _ = f.sync_all();
    drop(f);
    println!("disk filled");
    // Everything the person does now answers, in words or not at all; nothing hangs and the daemon stays up.
    for (what, r) in [
        ("create", Request::CreateTask { crew: None, words: "After the disk filled [fake:long:50]".into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }),
        ("follow-up", Request::FollowUp { task: first.id.clone(), words: "More [fake:long:50]".into(), answering: None, mode: None }),
        ("list", Request::ListTasks),
        ("transcript", Request::GetTranscript { task: first.id.clone() }),
        ("needs", Request::ListNeeds),
    ] {
        let t = Instant::now();
        let reply = c.request(r);
        println!("{what}: {:?} in {} ms", reply.as_ref().map(|r| format!("{r:?}").chars().take(160).collect::<String>()), t.elapsed().as_millis());
    }
    // Every screen hears that the follow-up failed, and why, though the store could not keep it.
    let mut said = None;
    let t = Instant::now();
    while said.is_none() && t.elapsed() < Duration::from_secs(10) {
        if let Ok(Some(ServerMessage::Event { change: Change::TaskUpdated { task }, .. })) = c.next_event(Duration::from_millis(200))
            && task.id == first.id
            && task.status == TaskStatus::Failed
        {
            said = Some(task.failure_line);
        }
    }
    println!("the screens heard: {said:?}");
    assert!(said.as_deref().is_some_and(|l| l.contains("disk is full") || l.contains("No space left")), "the follow-up failed in words: {said:?}");
    let tasks = match c.request(Request::ListTasks).unwrap() {
        Reply::Tasks { tasks } => tasks,
        r => panic!("{r:?}"),
    };
    for t in &tasks {
        println!("  {} {:?} {:?} {:?}", t.title, t.status, t.thread_status, t.failure_line);
    }
    assert!(d.child.try_wait().unwrap().is_none(), "the daemon is still up");
    // Room again: the daemon goes on, and what was kept before is all there.
    std::fs::remove_file(&filler).unwrap();
    let Reply::Transcript { transcript } = c.request(Request::GetTranscript { task: first.id.clone() }).unwrap() else { panic!("transcript") };
    assert!(transcript.parts.iter().any(|p| matches!(&p.body, PartBody::Agent { .. })), "the first run's words are kept");
    let made = c.request(Request::CreateTask { crew: None, words: "Room again, a new one [fake:plain]".into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap();
    println!("create after room again: {}", format!("{made:?}").chars().take(200).collect::<String>());
    let r = c.request(Request::FollowUp { task: first.id.clone(), words: "Room again [fake:plain]".into(), answering: None, mode: None }).unwrap();
    println!("after room again: {r:?}");
    let t = Instant::now();
    let mut ran = false;
    while t.elapsed() < Duration::from_secs(20) {
        let Reply::Transcript { transcript } = c.request(Request::GetTranscript { task: first.id.clone() }).unwrap() else { panic!("transcript") };
        if transcript.runs.last().is_some_and(|r| r.status == RunStatus::Done) && transcript.parts.iter().any(|p| matches!(&p.body, PartBody::Person { text } if text.contains("Room again"))) {
            ran = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let Reply::Transcript { transcript } = c.request(Request::GetTranscript { task: first.id.clone() }).unwrap() else { panic!("transcript") };
    let Reply::Task { task } = c.request(Request::GetTask { task: first.id.clone() }).unwrap() else { panic!("task") };
    println!("runs: {:?}", transcript.runs.iter().map(|r| (r.id.0.clone(), r.status)).collect::<Vec<_>>());
    println!("queued: {:?}; task {:?} {:?} {:?}", transcript.queued.len(), task.status, task.thread_status, task.failure_line);
    d.stop();
    let mut err = String::new();
    use std::io::Read;
    let _ = d.child.stderr.take().unwrap().read_to_string(&mut err);
    println!("daemon said:\n{}", err.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"));
    assert!(ran, "a follow-up runs once there is room");
}
