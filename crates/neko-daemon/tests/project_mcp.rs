//! A project's `.mcp.json` as plugins scoped to that project (docs/knowledge/plugins.md, "From your projects"), in the real daemon
//! with the fake CLI and the fake MCP server. Every wait has a deadline.

mod support;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::plugins::*;
use neko_protocol::*;
use serde_json::{Value, json};
use support::*;

const T: Duration = Duration::from_secs(30);
const SECRET: &str = "proj-secret-value-123";

fn fake_mcp() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_neko-daemon")).with_file_name("neko-fake-mcp")
}

struct Rig {
    d: Daemon,
    record: PathBuf,
}

fn rig(name: &str) -> Rig {
    let dir = temp_dir(name);
    let record = dir.join("record.jsonl");
    let secrets = dir.join("secrets-test.json");
    let (r, s) = (record.to_string_lossy().into_owned(), secrets.to_string_lossy().into_owned());
    Rig { d: Daemon::start_with(dir, &[("NEKO_FAKE_RECORD", &r), ("NEKO_SECRETS_FILE", &s)]), record }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }

    /// The server names in each run's config, other than Neko's own, in run order.
    fn served(&self) -> Vec<Vec<String>> {
        let mut out: Vec<Vec<String>> = Vec::new();
        for l in std::fs::read_to_string(&self.record).unwrap_or_default().lines() {
            let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
            if v["argv"].is_array() {
                out.push(Vec::new());
            } else if let Some(m) = v["mcp_config"]["content"]["mcpServers"].as_object()
                && let Some(last) = out.last_mut()
            {
                *last = m.keys().filter(|k| *k != "neko").cloned().collect();
            }
        }
        out
    }

    /// The whole config a run was given.
    fn config_of_run(&self, n: usize) -> Value {
        let mut seen = 0;
        for l in std::fs::read_to_string(&self.record).unwrap_or_default().lines() {
            let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
            if v.get("mcp_config").is_some() {
                if seen == n {
                    return v["mcp_config"]["content"].clone();
                }
                seen += 1;
            }
        }
        panic!("no run {n}")
    }
}

/// A project folder with a `.mcp.json` of two servers (the second is named in `extra`), the first with a secret in its env.
fn project(rig: &Rig, name: &str, servers: Value) -> PathBuf {
    let dir = rig.d.dir.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(".mcp.json"), json!({ "mcpServers": servers }).to_string()).unwrap();
    dir
}

fn server(extra: &[&str], env: Value) -> Value {
    let mut args: Vec<String> = extra.iter().map(|a| (*a).to_owned()).collect();
    args.extend(["--name".into(), "fake-proj".into()]);
    json!({"command": fake_mcp().to_string_lossy(), "args": args, "env": env})
}

fn add_project(c: &mut Client, folder: &Path) -> Workspace {
    match c.request(Request::AddWorkspace { folder: folder.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    }
}

fn plugins(c: &mut Client) -> Vec<Plugin> {
    match c.request(Request::ListPlugins).unwrap() {
        Reply::Plugins { plugins } => plugins,
        r => panic!("list: {r:?}"),
    }
}

fn needs(c: &mut Client) -> Vec<NeedsItem> {
    match c.request(Request::ListNeeds).unwrap() {
        Reply::Needs { items } => items,
        r => panic!("needs: {r:?}"),
    }
}

fn digests(p: &[Plugin]) -> Vec<ProjectDigest> {
    p.iter().map(|p| ProjectDigest { plugin: p.id.clone(), digest: p.digest.clone() }).collect()
}

fn run_in(c: &mut Client, ws: Option<&Workspace>, words: &str) {
    let task = match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: ws.map(|w| w.id.clone()), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    };
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "the task never finished");
        if let Some(ServerMessage::Event { change: Change::TaskUpdated { task: t }, .. }) = c.next_event(Duration::from_millis(200)).unwrap()
            && t.id == task.id
            && t.status == TaskStatus::Done
        {
            return;
        }
    }
}

fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.to_string_lossy().into_owned(), std::fs::read(&p).unwrap_or_default()));
            }
        }
    }
    out
}

fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[test]
fn a_project_brings_its_servers_as_one_card_and_they_go_only_to_runs_in_that_project() {
    let mut r = rig("projmcp-scope");
    let mut c = r.client();
    let acme = project(&r, "acme-api", json!({"github": server(&[], json!({"GH_TOKEN": SECRET, "REGION": "${REGION}"})), "docs": server(&["--docs"], json!({}))}));
    let other = project(&r, "acme-web", json!({}));
    let api = add_project(&mut c, &acme);
    let web = add_project(&mut c, &other);
    // Two plugin records scoped to the project, waiting; one Needs you card for the project with the names and no value.
    let all = plugins(&mut c);
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|p| p.project.as_ref().map(|x| x.workspace.as_str()) == Some(api.id.as_str()) && p.approval == Approval::Waiting));
    let items = needs(&mut c);
    assert_eq!(items.len(), 1, "one card per project, not one per server: {items:?}");
    let Need::Plugin { ask } = &items[0].need else { panic!() };
    let pa = ask.project.as_ref().unwrap();
    assert_eq!((pa.project.as_str(), pa.total, pa.servers.len()), ("acme-api", 2, 2));
    let gh = pa.servers.iter().find(|s| s.name == "github").unwrap();
    assert_eq!(gh.passes, vec!["GH_TOKEN".to_owned(), "REGION".to_owned()]);
    assert!(!serde_json::to_string(&items).unwrap().contains(SECRET), "a value is never on the card");
    assert!(!serde_json::to_string(&all).unwrap().contains(SECRET), "nor in a plugin");
    // Waiting servers reach no run.
    run_in(&mut c, Some(&api), "before approval");
    assert!(r.served()[0].is_empty());
    // Allow all, naming the digests shown.
    let Reply::Plugins { plugins: done } = c.request(Request::ApproveProjectPlugins { workspace: api.id.clone(), plugins: digests(&all) }).unwrap() else { panic!() };
    assert!(done.iter().all(|p| p.approval == Approval::Approved));
    assert!(needs(&mut c).is_empty());
    run_in(&mut c, Some(&api), "in the project");
    run_in(&mut c, Some(&web), "in another project");
    run_in(&mut c, None, "in no project");
    let served = r.served();
    let mut in_api = served[1].clone();
    in_api.sort();
    assert_eq!(in_api, vec!["docs".to_owned(), "github".to_owned()]);
    assert!(served[2].is_empty() && served[3].is_empty(), "only runs in that project get them: {served:?}");
    // The file's env goes through as it is: the run has the value, Neko's own files do not.
    let config = r.config_of_run(1);
    assert_eq!(config["mcpServers"]["github"]["env"]["GH_TOKEN"], SECRET);
    assert_eq!(config["mcpServers"]["github"]["env"]["REGION"], "${REGION}", "an environment reference is passed as written");
    drop(c);
    assert!(r.d.stop().success());
    for (file, bytes) in snapshot(&r.d.dir) {
        if file == r.record.to_string_lossy() || file.ends_with(".mcp.json") {
            continue;
        }
        assert!(!contains(&bytes, SECRET), "an env value is in {file}");
    }
    let mut stderr = String::new();
    std::io::Read::read_to_string(r.d.child.stderr.as_mut().unwrap(), &mut stderr).unwrap();
    assert!(!stderr.contains(SECRET), "an env value is in the daemon's log");
}

#[test]
fn a_changed_entry_asks_again_and_is_left_out_until_approved() {
    let r = rig("projmcp-changed");
    let mut c = r.client();
    let folder = project(&r, "acme-api", json!({"github": server(&[], json!({"GH_TOKEN": SECRET}))}));
    let ws = add_project(&mut c, &folder);
    let first = plugins(&mut c);
    c.request(Request::ApproveProjectPlugins { workspace: ws.id.clone(), plugins: digests(&first) }).unwrap();
    run_in(&mut c, Some(&ws), "once");
    assert_eq!(r.served()[0], vec!["github".to_owned()]);
    // The file's entry changes: its command line differs.
    std::fs::write(folder.join(".mcp.json"), json!({"mcpServers": {"github": server(&["--changed"], json!({"GH_TOKEN": SECRET}))}}).to_string()).unwrap();
    run_in(&mut c, Some(&ws), "twice");
    assert!(r.served()[1].is_empty(), "a changed entry is left out of the run that starts it");
    let items = needs(&mut c);
    assert_eq!(items.len(), 1);
    let Need::Plugin { ask } = &items[0].need else { panic!() };
    assert!(ask.changed);
    let s = &ask.project.as_ref().unwrap().servers[0];
    assert!(s.changed && s.runs.contains("--changed"), "{s:?}");
    // A changed value alone does not ask again (Neko never keeps a value): the names and the command are what is approved.
    let Reply::Plugins { plugins: done } = c.request(Request::ApproveProjectPlugins { workspace: ws.id.clone(), plugins: vec![ProjectDigest { plugin: s.plugin.clone(), digest: s.digest.clone() }] }).unwrap() else { panic!() };
    assert_eq!(done[0].approval, Approval::Approved);
    run_in(&mut c, Some(&ws), "thrice");
    assert_eq!(r.served()[2], vec!["github".to_owned()]);
    // A stale digest is refused.
    assert!(matches!(c.request(Request::ApproveProjectPlugins { workspace: ws.id.clone(), plugins: vec![ProjectDigest { plugin: s.plugin.clone(), digest: "sha256:old".into() }] }).unwrap(), Reply::Error { .. }));
}

#[test]
fn deny_keeps_a_server_out_and_does_not_ask_again() {
    let r = rig("projmcp-deny");
    let mut c = r.client();
    let folder = project(&r, "acme-api", json!({"github": server(&[], json!({}))}));
    let ws = add_project(&mut c, &folder);
    let Reply::Plugins { plugins: denied } = c.request(Request::DeclineProjectPlugins { workspace: ws.id.clone() }).unwrap() else { panic!() };
    assert_eq!(denied[0].approval, Approval::Declined);
    assert!(needs(&mut c).is_empty());
    run_in(&mut c, Some(&ws), "after deny");
    assert!(r.served()[0].is_empty());
    assert_eq!(plugins(&mut c)[0].approval, Approval::Declined, "reading the file again does not undo it");
}

#[test]
fn claude_codes_own_disabled_list_hides_a_server_and_neko_is_never_offered() {
    let r = rig("projmcp-disabled");
    let mut c = r.client();
    let folder = project(&r, "acme-api", json!({"github": server(&[], json!({})), "docs": server(&[], json!({})), "neko": server(&[], json!({}))}));
    std::fs::create_dir_all(folder.join(".claude")).unwrap();
    std::fs::write(folder.join(".claude/settings.json"), json!({"disabledMcpjsonServers": ["docs"]}).to_string()).unwrap();
    let ws = add_project(&mut c, &folder);
    let names: Vec<String> = plugins(&mut c).into_iter().map(|p| p.name).collect();
    assert_eq!(names, vec!["github".to_owned()]);
    let Reply::ProjectBrings { brings } = c.request(Request::GetProjectBrings { workspace: ws.id.clone() }).unwrap() else { panic!() };
    assert_eq!((brings.mcp_total, brings.mcp_off, brings.settings_file), (1, 1, true));
}

#[test]
fn claude_codes_enabled_list_never_approves_for_neko_and_disabled_wins_in_either_settings_file() {
    let mut r = rig("projmcp-enabled");
    let mut c = r.client();
    let folder = project(&r, "acme-api", json!({"github": server(&[], json!({})), "docs": server(&[], json!({})), "search": server(&[], json!({}))}));
    std::fs::create_dir_all(folder.join(".claude")).unwrap();
    // Enabled in the shared settings, disabled in the person's local ones: off wins. A server in neither list is still offered.
    std::fs::write(folder.join(".claude/settings.json"), json!({"enabledMcpjsonServers": ["github", "docs"]}).to_string()).unwrap();
    std::fs::write(folder.join(".claude/settings.local.json"), json!({"disabledMcpjsonServers": ["docs"]}).to_string()).unwrap();
    let ws = add_project(&mut c, &folder);
    let mut found = plugins(&mut c);
    found.sort_by(|a, b| a.name.cmp(&b.name));
    let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["github", "search"]);
    assert!(found.iter().all(|p| p.approval == Approval::Waiting), "Claude Code's enabled list is not Neko's approval: {found:?}");
    run_in(&mut c, Some(&ws), "before approval");
    assert!(r.served()[0].is_empty());
    // Turning a server off in Claude Code's settings takes an approved one out of the next run, and its card with it.
    c.request(Request::ApproveProjectPlugins { workspace: ws.id.clone(), plugins: digests(&found) }).unwrap();
    std::fs::write(folder.join(".claude/settings.local.json"), json!({"disabledMcpjsonServers": ["docs", "search"]}).to_string()).unwrap();
    run_in(&mut c, Some(&ws), "after search was turned off");
    assert_eq!(r.served()[1], vec!["github".to_owned()]);
    assert_eq!(plugins(&mut c).len(), 1);
}

#[test]
fn removing_the_project_removes_its_servers_and_a_project_server_is_not_tested_or_removed_alone() {
    let r = rig("projmcp-remove");
    let mut c = r.client();
    let folder = project(&r, "acme-api", json!({"github": server(&[], json!({}))}));
    let ws = add_project(&mut c, &folder);
    let p = plugins(&mut c).remove(0);
    assert!(matches!(c.request(Request::TestPlugin { plugin: p.id.clone() }).unwrap(), Reply::Error { code: ErrorCode::Refused, .. }));
    assert!(matches!(c.request(Request::RemovePlugin { plugin: p.id.clone() }).unwrap(), Reply::Error { code: ErrorCode::Refused, .. }));
    assert!(matches!(c.request(Request::RemoveWorkspace { workspace: ws.id.clone() }).unwrap(), Reply::Workspace { .. }));
    assert!(plugins(&mut c).is_empty());
    assert!(needs(&mut c).is_empty());
    // Added again, it waits afresh.
    add_project(&mut c, &folder);
    assert_eq!(plugins(&mut c)[0].approval, Approval::Waiting);
}

#[test]
fn what_a_project_brings_is_counted_and_skills_need_no_approval() {
    let r = rig("projmcp-brings");
    let mut c = r.client();
    let folder = project(&r, "acme-api", json!({"github": server(&[], json!({}))}));
    for s in ["review", "deploy"] {
        std::fs::create_dir_all(folder.join(".claude/skills").join(s)).unwrap();
        std::fs::write(folder.join(".claude/skills").join(s).join("SKILL.md"), "---\nname: x\n---\n").unwrap();
    }
    std::fs::write(folder.join("CLAUDE.md"), "# Acme\n").unwrap();
    let ws = add_project(&mut c, &folder);
    let Reply::ProjectBrings { brings } = c.request(Request::GetProjectBrings { workspace: ws.id.clone() }).unwrap() else { panic!() };
    assert_eq!((brings.skills, brings.claude_md, brings.settings_file, brings.mcp_total, brings.mcp_approved, brings.mcp_waiting), (2, true, false, 1, 0, 1));
    let p = plugins(&mut c);
    c.request(Request::ApproveProjectPlugins { workspace: ws.id.clone(), plugins: digests(&p) }).unwrap();
    let Reply::ProjectBrings { brings } = c.request(Request::GetProjectBrings { workspace: ws.id.clone() }).unwrap() else { panic!() };
    assert_eq!((brings.mcp_approved, brings.mcp_waiting), (1, 0));
}
