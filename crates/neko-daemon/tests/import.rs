//! Bringing in Claude Code sessions in the real daemon (docs/knowledge/import.md): the sheet's list is of one project's folder only,
//! nothing is read until it is asked for, an import makes threads that are searched and resumed, the same session is never made
//! twice, a bad line costs one line, and a big session is quick. The sessions are made by hand in the test daemon's own `~/.claude`;
//! no real session file is read.

mod support;
#[path = "../../../tests/support/claude_sessions.rs"]
mod fx;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use serde_json::Value;
use support::*;

const T: Duration = Duration::from_secs(60);
const S1: &str = "11111111-aaaa-4bbb-8ccc-000000000001";
const S2: &str = "22222222-aaaa-4bbb-8ccc-000000000002";
const S3: &str = "33333333-aaaa-4bbb-8ccc-000000000003";
const OTHER: &str = "99999999-aaaa-4bbb-8ccc-000000000009";

struct Rig {
    d: Daemon,
    config: PathBuf,
    record: PathBuf,
    api: String,
    web: String,
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// A daemon with two projects, acme-api and acme-web, and the fake CLI recording what it is given.
fn rig(name: &str) -> Rig {
    rig_with(name, false)
}

/// The same, with the daemon run under a sandbox that kills it the moment it touches another project's sessions, or lists the
/// folder they are all kept in: the proof that nothing but the chosen project's folder is read. Where the Mac has no `sandbox-exec`
/// the daemon runs plain (and the test says so).
fn rig_with(name: &str, guarded: bool) -> Rig {
    let dir = temp_dir(name).canonicalize().unwrap();
    let record = dir.join("record.jsonl");
    let r = record.to_string_lossy().into_owned();
    let mut folders = Vec::new();
    for n in ["acme-api", "acme-web"] {
        let f = dir.join(n);
        std::fs::create_dir_all(&f).unwrap();
        folders.push(f);
    }
    let config = home_of(&dir).join(".claude");
    let projects = config.join("projects");
    std::fs::create_dir_all(&projects).unwrap();
    let d = if guarded && Path::new("/usr/bin/sandbox-exec").exists() {
        let denied = [fx::encoded(&folders[1].to_string_lossy()), fx::encoded("/Users/example/elsewhere")];
        let mut profile = String::from("(version 1)(allow default)");
        for n in denied {
            profile += &format!("(deny file-read* (subpath \"{}\") (with send-signal SIGKILL))", projects.join(n).display());
        }
        profile += &format!("(deny file-read-data (literal \"{}\") (with send-signal SIGKILL))", projects.display());
        let mut c = std::process::Command::new("/usr/bin/sandbox-exec");
        c.args(["-p", &profile, env!("CARGO_BIN_EXE_neko-daemon"), "--data-dir"]).arg(&dir).env("NEKO_CLAUDE_BIN", fake_cli()).env("HOME", home_of(&dir)).env("NEKO_HEAT", "ok").env("NEKO_FAKE_RECORD", &r);
        c.env_remove("CLAUDE_CONFIG_DIR").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
        let d = Daemon { child: c.spawn().unwrap(), dir: dir.clone(), keep_dir: false };
        d.wait_ready();
        d
    } else {
        if guarded {
            eprintln!("no sandbox-exec here: the daemon runs unguarded, and only the answers are checked");
        }
        Daemon::start_with(dir.clone(), &[("NEKO_FAKE_RECORD", &r)])
    };
    let mut c = d.client();
    let mut add = |f: &Path| match c.request(Request::AddWorkspace { folder: f.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    };
    let api = add(&folders[0]);
    let web = add(&folders[1]);
    Rig { d, config, record, api: api.id, web: web.id }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }

    fn folder(&self, ws: &str) -> String {
        match self.client().request(Request::ListWorkspaces).unwrap() {
            Reply::Workspaces { workspaces } => workspaces.into_iter().find(|w| w.id == ws).and_then(|w| w.folder).unwrap(),
            r => panic!("{r:?}"),
        }
    }

    fn write(&self, folder: &str, sid: &str, lines: &[String]) -> PathBuf {
        fx::write(&self.config, folder, sid, lines)
    }

    fn list(&self, ws: &str, folder: Option<&str>) -> Reply {
        self.client().request(Request::ListClaudeSessions { workspace: ws.into(), folder: folder.map(str::to_owned) }).unwrap()
    }

    fn sessions(&self, ws: &str) -> ClaudeSessions {
        match self.list(ws, None) {
            Reply::ClaudeSessions { sessions } => sessions,
            r => panic!("list: {r:?}"),
        }
    }

    fn import(&self, c: &mut Client, ws: &str, folder: &str, ids: &[&str]) -> ImportResult {
        let sessions = ids.iter().map(|s| ImportPick { folder: folder.into(), session: (*s).into() }).collect();
        match c.request(Request::ImportClaudeSessions { workspace: ws.into(), sessions }).unwrap() {
            Reply::ClaudeImported { result } => result,
            r => panic!("import: {r:?}"),
        }
    }
}

fn transcript(c: &mut Client, id: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn recorded(record: &Path) -> Vec<Value> {
    std::fs::read_to_string(record).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Sets a file's access and modification times to 2001, and answers its access time: a read of the file moves it.
fn age(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    let t = libc::timeval { tv_sec: 1_000_000_000, tv_usec: 0 };
    // SAFETY: a valid C string and two valid timevals.
    assert_eq!(unsafe { libc::utimes(c.as_ptr(), [t, t].as_ptr()) }, 0);
}

fn atime(path: &Path) -> i64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).unwrap().atime()
}

#[test]
fn nothing_is_read_until_the_sheet_asks_and_then_only_the_projects_own_folder() {
    let r = rig_with("import-reads", true);
    let api = r.folder(&r.api);
    let web = r.folder(&r.web);
    let mine = r.write(&api, S1, &fx::session_lines(S1, &api, 1, 2));
    let mine2 = r.write(&api, S2, &fx::session_lines(S2, &api, 3, 1));
    // Another project's session, and one in a folder nobody added: neither is ever opened.
    let theirs = r.write(&web, OTHER, &fx::session_lines(OTHER, &web, 2, 1));
    let stranger = r.write("/Users/example/elsewhere", S3, &fx::session_lines(S3, "/Users/example/elsewhere", 2, 1));
    // The control: does a read move the access time on this disk? If it does not, the rest of the proof is vacuous and says so.
    for f in [&mine, &mine2, &theirs, &stranger] {
        age(f);
    }
    let control = std::fs::read(&stranger).unwrap();
    assert!(!control.is_empty());
    let reads_show = atime(&stranger) != 1_000_000_000;
    age(&stranger);
    if !reads_show {
        eprintln!("this disk does not record when a file was read: only the answer's content is checked");
    }

    // Time passes with the daemon running, a screen connected and the project list asked: nothing reads a session file.
    let mut c = r.client();
    assert!(matches!(c.request(Request::ListWorkspaces).unwrap(), Reply::Workspaces { .. }));
    std::thread::sleep(Duration::from_millis(1500));
    for f in [&mine, &mine2, &theirs, &stranger] {
        assert_eq!(atime(f), 1_000_000_000, "{} was read before anyone asked", f.display());
    }

    // The sheet opens for acme-api: its two sessions, newest first, and nothing from the other folders.
    let s = r.sessions(&r.api);
    assert_eq!(s.folders, vec![api.clone()]);
    assert_eq!(s.sessions.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), [S2, S1]);
    let first = &s.sessions[1];
    assert_eq!((first.first.as_str(), first.turns, first.branch.as_deref(), first.cwd.as_deref()), ("Fix the login test", 2, Some("main"), Some(api.as_str())));
    assert_eq!(first.state, SessionState::New);
    assert_eq!(first.started_ms, 1_796_119_200_000, "the first of December at ten, as the file says");
    assert_eq!(atime(&theirs), 1_000_000_000, "another project's session was opened for acme-api's sheet");
    assert_eq!(atime(&stranger), 1_000_000_000, "a folder nobody added was opened");
    if reads_show {
        assert_ne!(atime(&mine), 1_000_000_000, "the control: the project's own files are the ones read");
    }
    // "Show sessions from another folder…": the folder the person picked, and only it.
    let chosen = r.d.dir.join("chosen-folder");
    std::fs::create_dir_all(&chosen).unwrap();
    let chosen = chosen.to_string_lossy().into_owned();
    r.write(&chosen, S3, &fx::session_lines(S3, &chosen, 4, 1));
    match r.list(&r.api, Some(chosen.as_str())) {
        Reply::ClaudeSessions { sessions } => {
            assert_eq!(sessions.folders, vec![chosen.clone()]);
            assert_eq!(sessions.sessions.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), [S3]);
        }
        r => panic!("{r:?}"),
    }
    assert_eq!(atime(&stranger), 1_000_000_000);
    // A thing that is not a folder is refused, and General (no folder) takes no sessions.
    assert!(matches!(r.list(&r.api, Some("/no/such/folder")), Reply::Error { code: ErrorCode::InvalidWords, .. }));
    assert!(matches!(r.list("default", None), Reply::Error { code: ErrorCode::Refused, .. }));
    assert!(matches!(r.list("ws_nothing", None), Reply::Error { code: ErrorCode::NotFound, .. }));
}

#[test]
fn an_import_makes_a_thread_of_each_and_the_same_session_is_never_made_twice() {
    let r = rig("import-twice");
    let api = r.folder(&r.api);
    r.write(&api, S1, &fx::session_lines(S1, &api, 1, 3));
    r.write(&api, S2, &fx::session_lines(S2, &api, 2, 1));
    let mut c = r.client();
    let before = fs_snapshot(&r.config);

    let out = r.import(&mut c, &r.api, &api, &[S1, S2]);
    assert_eq!(out.results.len(), 2);
    assert!(out.results.iter().all(|x| x.task.is_some() && !x.already && x.error.is_none()));
    assert_eq!((out.results[0].turns, out.results[1].turns), (3, 1));
    assert_eq!(out.words(), "Brought in 2 sessions.");
    let (t1, t2) = (out.results[0].task.clone().unwrap(), out.results[1].task.clone().unwrap());
    // A TaskCreated event is pushed for each, so the sidebar shows them at once.
    let mut seen = 0;
    while let Some(m) = c.next_event(Duration::from_millis(300)).unwrap() {
        if matches!(m, ServerMessage::Event { change: Change::TaskCreated { .. }, .. }) {
            seen += 1;
        }
    }
    assert_eq!(seen, 2);

    let t = transcript(&mut c, &t1);
    assert_eq!((t.task.status, t.task.workspace.as_str(), t.task.words.as_str()), (TaskStatus::Done, r.api.as_str(), "Fix the login test"));
    assert_eq!(t.runs.len(), 3);
    assert!(t.runs.iter().all(|x| x.session.as_deref() == Some(S1) && x.workdir == api));
    assert!(matches!(&t.parts[0].body, PartBody::Notice { text, .. } if text.starts_with("Imported from Claude Code · ")), "{:?}", t.parts[0]);
    let tools = t.parts.iter().filter(|p| matches!(&p.body, PartBody::Tool { state: ToolState::Done, name, .. } if name == "Bash")).count();
    assert_eq!(tools, 3);
    let offers = neko_protocol::undo::offers(&t.runs);
    assert!(offers.iter().all(|o| o.action.is_none() && o.line.as_deref().is_some_and(|l| l.contains("Claude Code"))));

    // Again: nothing is made, and it says so.
    let again = r.import(&mut c, &r.api, &api, &[S1, S2]);
    assert!(again.results.iter().all(|x| x.already && x.task.is_some()));
    assert_eq!(again.results[0].task, Some(t1.clone()));
    assert_eq!(again.words(), "Nothing new was brought in. 2 were already imported.");
    let all = match c.request(Request::ListTasks).unwrap() {
        Reply::Tasks { tasks } => tasks,
        r => panic!("{r:?}"),
    };
    assert_eq!(all.iter().filter(|t| t.workspace == r.api).count(), 2);
    // The sheet shows them as already in Neko.
    let listed = r.sessions(&r.api);
    assert!(listed.sessions.iter().all(|s| matches!(&s.state, SessionState::Imported { task } if *task == t1 || *task == t2)));
    // Claude Code's own files were only read.
    assert_eq!(fs_snapshot(&r.config), before, "an import never changes a session file");
}

/// Every file under `dir` with its bytes: what must not change.
fn fs_snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() { stack.push(p) } else { out.push((p.clone(), std::fs::read(&p).unwrap())) }
        }
    }
    out.sort();
    out
}

#[test]
fn imported_words_are_found_by_search() {
    let r = rig("import-search");
    let api = r.folder(&r.api);
    let mut lines = fx::session_lines(S1, &api, 1, 1);
    lines.push(fx::user(S1, "u-late", &fx::at(1, 300), &api, "main", "Please rename the pomegranate module"));
    lines.push(fx::assistant(S1, "a-late", &fx::at(1, 305), &api, "msg-late", fx::text("The marmalade helper is renamed."), (1, 1, 0, 0)));
    r.write(&api, S1, &lines);
    let mut c = r.client();
    r.import(&mut c, &r.api, &api, &[S1]);
    for (q, by) in [("pomegranate", "the person's words"), ("marmalade", "the agent's words")] {
        match c.request(Request::Search { query: q.into(), limit: None }).unwrap() {
            Reply::Found { hits, .. } => assert!(!hits.is_empty(), "{by} are searched: {q}"),
            r => panic!("{r:?}"),
        }
    }
}

#[test]
fn the_first_follow_up_continues_the_same_session_in_the_projects_folder() {
    let r = rig("import-resume");
    let api = r.folder(&r.api);
    r.write(&api, S1, &fx::session_lines(S1, &api, 1, 2));
    let mut c = r.client();
    let t = r.import(&mut c, &r.api, &api, &[S1]).results[0].task.clone().unwrap();
    assert!(recorded(&r.record).is_empty(), "importing starts no agent");
    let sent = c.request(Request::FollowUp { task: t.clone(), words: "Now add a test for the empty case".into(), answering: None, mode: None }).unwrap();
    assert!(matches!(sent, Reply::Task { .. } | Reply::Sent { .. }), "{sent:?}");
    until("the follow-up's run", || {
        let t = transcript(&mut c, &t);
        t.runs.len() == 3 && t.runs.iter().all(|x| x.status != RunStatus::Running)
    });
    let argvs: Vec<Vec<String>> = recorded(&r.record).iter().filter_map(|v| v["argv"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())).collect();
    assert_eq!(argvs.len(), 1);
    let at = argvs[0].iter().position(|a| a == "--resume").expect("resumed");
    assert_eq!(argvs[0][at + 1], S1, "the same Claude Code session");
    let t = transcript(&mut c, &t);
    assert_eq!(t.runs[2].workdir, api, "in the project's own folder, not a copy of it");
    assert!(t.runs[2].branch.is_none());
    assert!(t.parts.iter().any(|p| matches!(&p.body, PartBody::Person { text } if text == "Now add a test for the empty case")));
    // The new run is a real one: it has its own checkpoints (or says why not), and the imported ones still say they never had any.
    assert_eq!(t.runs[0].undo.as_ref().unwrap().state, UndoState::Unavailable);
    // No worktree was made for it.
    assert!(!r.d.dir.join("worktrees").exists() || std::fs::read_dir(r.d.dir.join("worktrees")).unwrap().next().is_none());
}

#[test]
fn a_line_that_cannot_be_read_is_counted_and_the_rest_comes_in() {
    let r = rig("import-bad-lines");
    let api = r.folder(&r.api);
    let mut lines = fx::session_lines(S1, &api, 1, 2);
    lines.insert(3, "{ truncated".to_owned());
    lines.insert(5, "\u{0}\u{0} garbage".to_owned());
    lines.push("[\"not\", \"a record\"]".to_owned());
    r.write(&api, S1, &lines);
    let listed = r.sessions(&r.api);
    assert_eq!(listed.sessions[0].unreadable, 3, "the sheet says so before the import");
    let mut c = r.client();
    let out = r.import(&mut c, &r.api, &api, &[S1]);
    assert_eq!(out.results[0].unreadable, 3);
    assert_eq!(out.results[0].turns, 2);
    assert_eq!(out.words(), "Brought in 1 session. 3 lines could not be read and were left out; the rest came in.");
    let t = transcript(&mut c, out.results[0].task.as_ref().unwrap());
    assert_eq!(t.runs.len(), 2);
}

#[test]
fn a_session_whose_file_is_gone_or_empty_is_said_not_made() {
    let r = rig("import-gone");
    let api = r.folder(&r.api);
    r.write(&api, S2, &[json_line("summary")]);
    let mut c = r.client();
    let out = r.import(&mut c, &r.api, &api, &[S1, S2, "../../etc/passwd"]);
    assert!(out.results.iter().all(|x| x.task.is_none() && x.error.is_some()), "{out:?}");
    assert_eq!(out.words(), "Nothing new was brought in. 3 sessions could not be read at all.");
    assert!(r.sessions(&r.api).sessions.is_empty(), "a file with no message is not offered");
}

fn json_line(kind: &str) -> String {
    serde_json::json!({"type": kind, "summary": "nothing said"}).to_string()
}

#[test]
fn a_large_session_comes_in_within_a_few_seconds() {
    let r = rig("import-large");
    let api = r.folder(&r.api);
    // About six thousand lines: a thousand messages, each with words, a command and its output.
    let lines = fx::session_lines(S1, &api, 1, 1200);
    assert!(lines.len() > 6000);
    let file = r.write(&api, S1, &lines);
    let bytes = std::fs::metadata(&file).unwrap().len();
    let mut c = r.client();
    let listed_at = Instant::now();
    assert_eq!(r.sessions(&r.api).sessions[0].turns, 1200);
    let listed = listed_at.elapsed();
    let at = Instant::now();
    let out = r.import(&mut c, &r.api, &api, &[S1]);
    let took = at.elapsed();
    println!("{} lines, {bytes} bytes: listed in {listed:?}, imported in {took:?}", lines.len());
    assert_eq!(out.results[0].turns, 1200);
    assert!(took < Duration::from_secs(5), "imported in {took:?}");
    assert!(listed < Duration::from_secs(3), "listed in {listed:?}");
    let t = transcript(&mut c, out.results[0].task.as_ref().unwrap());
    assert_eq!(t.runs.len(), 1200);
    assert!(t.parts.len() > 4700);
}

#[test]
fn another_projects_own_sheet_shows_its_sessions_and_not_this_ones() {
    let r = rig("import-other-sheet");
    let (api, web) = (r.folder(&r.api), r.folder(&r.web));
    r.write(&api, S1, &fx::session_lines(S1, &api, 1, 1));
    r.write(&web, OTHER, &fx::session_lines(OTHER, &web, 2, 1));
    assert_eq!(r.sessions(&r.web).sessions.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), [OTHER]);
    assert_eq!(r.sessions(&r.api).sessions.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), [S1]);
    // A pick can only name a folder that exists: a session id from the other project, asked for under this one, is not found there.
    let mut c = r.client();
    let out = r.import(&mut c, &r.api, &api, &[OTHER]);
    assert!(out.results[0].task.is_none() && out.results[0].error.is_some());
}
