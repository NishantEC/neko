//! What a project brings (docs/knowledge/plugins.md, "From your projects"; docs/knowledge/projects.md).
//!
//! A project's `.mcp.json` lists MCP servers. Each becomes a plugin scoped to that project: it waits for the person's approval by
//! digest like any other, and goes only to runs in that project (`--strict-mcp-config` stays on). Neko never stores the *values* of
//! a server's `env` or `headers`: the manifest holds a marker in their place and the names only, and a run reads the values from the
//! file again, as Claude Code would. A value that is already a reference to the environment (`${HOME}`) is kept as written.
//!
//! Skills (`.claude/skills`), `CLAUDE.md` and `.claude/settings.json` are Claude Code's own and need no approval: they are only
//! counted, for the page.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use neko_protocol::plugins::{self, Approval, Manifest, Plugin, PluginAsk, ProjectAsk, ProjectBrings, ProjectDigest, ProjectServerAsk};
use serde_json::Value;

use crate::mcp::{self, Target};
use crate::plugins::{PluginError, Row};
use crate::store::StoreError;
use crate::Core;

/// What stands in a manifest for a value Neko does not keep.
pub const MARKER: &str = "(set in .mcp.json)";
/// The longest file read.
const MAX_FILE: u64 = 256 * 1024;
/// The most servers one project may bring.
pub const MAX_SERVERS: usize = 40;

/// One server of a project's `.mcp.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectServer {
    /// Its manifest, with every value of `env` and `headers` that is not an environment reference replaced by [`MARKER`].
    pub manifest: Manifest,
    /// The values the markers stand for (name to value). Only ever in memory, for the run being started.
    pub live: BTreeMap<String, String>,
}

/// What a look at a project's folder found.
#[derive(Clone, Debug, Default)]
pub struct ProjectRead {
    pub servers: Vec<ProjectServer>,
    /// Servers Claude Code's own project settings turn off: not offered.
    pub off: Vec<String>,
    /// Servers that could not be read, each in words.
    pub notes: Vec<String>,
    /// The file is there and cannot be read at all (not JSON, too long).
    pub problem: Option<String>,
    pub skills: u32,
    pub claude_md: bool,
    pub settings_file: bool,
}

fn read_limited(path: &Path) -> Result<Option<String>, String> {
    let f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{} cannot be read: {e}.", path.display())),
    };
    let mut text = String::new();
    f.take(MAX_FILE + 1).read_to_string(&mut text).map_err(|e| format!("{} cannot be read: {e}.", path.display()))?;
    if text.len() as u64 > MAX_FILE {
        return Err(format!("{} is too long to read.", path.display()));
    }
    Ok(Some(text))
}

/// Looks at a project's folder. Reads files, so no lock may be held.
pub fn read(folder: &str) -> ProjectRead {
    let root = Path::new(folder);
    let mut out = ProjectRead { claude_md: root.join("CLAUDE.md").is_file() || root.join(".claude/CLAUDE.md").is_file(), settings_file: root.join(".claude/settings.json").is_file(), ..Default::default() };
    out.skills = std::fs::read_dir(root.join(".claude/skills")).map(|d| d.flatten().filter(|e| e.path().join("SKILL.md").is_file()).count() as u32).unwrap_or(0);
    // Claude Code's own project settings: `disabledMcpjsonServers` turns a server off. (`enabledMcpjsonServers` does not stand for
    // Neko's approval: the person approves in Neko.)
    let mut disabled: Vec<String> = Vec::new();
    for f in [".claude/settings.json", ".claude/settings.local.json"] {
        if let Ok(Some(t)) = read_limited(&root.join(f))
            && let Ok(v) = serde_json::from_str::<Value>(&t)
            && let Some(a) = v.get("disabledMcpjsonServers").and_then(Value::as_array)
        {
            disabled.extend(a.iter().filter_map(Value::as_str).map(str::to_owned));
        }
    }
    let text = match read_limited(&root.join(".mcp.json")) {
        Ok(Some(t)) => t,
        Ok(None) => return out,
        Err(w) => {
            out.problem = Some(w);
            return out;
        }
    };
    let v: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            out.problem = Some(format!(".mcp.json is not valid JSON ({e})."));
            return out;
        }
    };
    let Some(map) = v.get("mcpServers").and_then(Value::as_object) else {
        if v.as_object().is_some_and(|o| o.is_empty()) {
            return out;
        }
        out.problem = Some(".mcp.json has no \"mcpServers\".".into());
        return out;
    };
    for (raw, server) in map {
        if disabled.iter().any(|d| d == raw) {
            out.off.push(raw.clone());
            continue;
        }
        if out.servers.len() >= MAX_SERVERS {
            out.notes.push(format!("More than {MAX_SERVERS} servers: the rest are not offered."));
            break;
        }
        let one = serde_json::json!({ "mcpServers": { raw.clone(): server.clone() } });
        match plugins::parse_mcp_json(&one.to_string(), None) {
            Ok(mut found) if found.len() == 1 => {
                let parsed = found.remove(0);
                if parsed.manifest.name.eq_ignore_ascii_case(crate::subagents::SERVER) {
                    out.notes.push(format!("“{raw}” is not offered: the name neko is Neko's own."));
                    continue;
                }
                out.servers.push(mask(parsed));
            }
            Ok(_) => out.notes.push(format!("“{raw}” was not read.")),
            Err(w) => out.notes.push(w),
        }
    }
    out
}

/// A pasted-style server turned into a project's: values out, markers in, settings gone.
fn mask(parsed: plugins::Parsed) -> ProjectServer {
    let mut manifest = parsed.manifest;
    let secrets: BTreeMap<String, String> = parsed.secrets.into_iter().collect();
    let mut live = BTreeMap::new();
    let mut take = |m: &mut BTreeMap<String, String>| {
        for (k, v) in m.iter_mut() {
            if let Some(key) = v.strip_prefix("${settings.").and_then(|r| r.strip_suffix('}')) {
                live.insert(k.clone(), secrets.get(key).cloned().unwrap_or_default());
                *v = MARKER.to_owned();
            }
        }
    };
    take(&mut manifest.mcp.env);
    take(&mut manifest.mcp.headers);
    manifest.settings.clear();
    ProjectServer { manifest, live }
}

/// The target of an approved project server for a run: its manifest's command and address, with the markers filled from `live`.
pub fn target(p: &Plugin, live: &BTreeMap<String, String>) -> Target {
    let mut t = mcp::target(p, &BTreeMap::new(), &BTreeMap::new());
    let fill = |m: &mut BTreeMap<String, String>| {
        for (k, v) in m.iter_mut() {
            if v == MARKER {
                *v = live.get(k).cloned().unwrap_or_default();
            }
        }
    };
    match &mut t {
        Target::Stdio(l) => fill(&mut l.env),
        Target::Remote { headers, .. } => fill(headers),
    }
    t
}

/// What changed in the plugin records when a project was read.
#[derive(Debug)]
pub enum Changed {
    Added(Plugin, u64),
    Updated(Plugin, u64),
    Removed(String, u64),
}

impl Core {
    fn project_rows(&self, ws: &str) -> Result<Vec<Row>, StoreError> {
        Ok(self.store.plugin_rows()?.into_iter().filter(|r| r.project.as_deref() == Some(ws)).collect())
    }

    /// Takes what a look at the project's folder found. A new server waits for approval; one whose manifest differs is adopted (and
    /// asks again if it had been approved); one that is gone from the file is removed. A file that cannot be read marks the servers it
    /// had as problems and keeps them.
    pub fn sync_project_plugins(&mut self, ws: &str, folder: &str, read: &ProjectRead) -> Result<Vec<Changed>, PluginError> {
        let now = self.now();
        let mut out = Vec::new();
        let rows = self.project_rows(ws)?;
        if let Some(why) = &read.problem {
            for mut r in rows {
                if r.problem.as_deref() != Some(why.as_str()) {
                    r.problem = Some(why.clone());
                    let seq = self.store.write_plugin(&r, "plugin_problem", serde_json::json!({ "name": r.manifest.name }), now)?;
                    out.push(Changed::Updated(self.done(&r.id, seq)?.0, seq));
                }
            }
            return Ok(out);
        }
        let mut seen = Vec::new();
        for s in &read.servers {
            let key = s.manifest.name.to_lowercase();
            seen.push(key.clone());
            let digest = s.manifest.digest(Some(folder));
            match rows.iter().find(|r| r.manifest.name.to_lowercase() == key) {
                None => {
                    let id = self.new_id("plugin");
                    let row = Row {
                        id,
                        kind: s.manifest.kind,
                        folder: None,
                        digest,
                        manifest: s.manifest.clone(),
                        approved_digest: None,
                        approved_manifest: None,
                        approved_ms: None,
                        declined_digest: None,
                        enabled: true,
                        access: Default::default(),
                        last_check: None,
                        problem: None,
                        created_ms: now,
                        changed_ms: now,
                        manifest_ms: now,
                        project: Some(ws.to_owned()),
                    };
                    let seqs = self.store.insert_plugins(&[(row.clone(), Vec::new())], now)?;
                    let (p, seq) = self.done(&row.id, seqs[0])?;
                    out.push(Changed::Added(p, seq));
                }
                Some(r) if r.digest != digest => {
                    let mut r = r.clone();
                    r.manifest = s.manifest.clone();
                    r.digest = digest;
                    r.problem = None;
                    r.manifest_ms = now;
                    let seq = self.store.write_plugin(&r, "plugin_changed", serde_json::json!({ "name": r.manifest.name, "digest": r.digest }), now)?;
                    out.push(Changed::Updated(self.done(&r.id, seq)?.0, seq));
                }
                Some(r) if r.problem.is_some() => {
                    let mut r = r.clone();
                    r.problem = None;
                    let seq = self.store.write_plugin(&r, "plugin_problem_cleared", serde_json::json!({ "name": r.manifest.name }), now)?;
                    out.push(Changed::Updated(self.done(&r.id, seq)?.0, seq));
                }
                Some(_) => {}
            }
        }
        for r in rows.iter().filter(|r| !seen.contains(&r.manifest.name.to_lowercase())) {
            let seq = self.store.delete_plugin(&r.id, &r.manifest.name, now)?;
            out.push(Changed::Removed(r.id.clone(), seq));
        }
        Ok(out)
    }

    /// The project is gone from the list: so are its servers.
    pub fn remove_project_plugins(&mut self, ws: &str) -> Result<Vec<(String, u64)>, PluginError> {
        let now = self.now();
        let mut out = Vec::new();
        for r in self.project_rows(ws)? {
            let seq = self.store.delete_plugin(&r.id, &r.manifest.name, now)?;
            out.push((r.id, seq));
        }
        Ok(out)
    }

    /// A project's servers that go to a run of `cat` working in it: approved as they are now, on, and open to the cat.
    pub fn project_plugins_for(&self, cat: &str, ws: &str) -> Result<Vec<Plugin>, StoreError> {
        Ok(self.store.plugins()?.into_iter().filter(|p| p.project.as_ref().is_some_and(|x| x.workspace == ws) && p.runs_for(cat)).collect())
    }

    /// Approves each server named, with the digest the person was shown. A server of another project is refused.
    pub fn approve_project_plugins(&mut self, ws: &str, list: &[ProjectDigest]) -> Result<Vec<(Plugin, u64)>, PluginError> {
        let mut out = Vec::new();
        for d in list {
            if self.plugin_row(&d.plugin)?.project.as_deref() != Some(ws) {
                return Err(PluginError::Refused("That server is not this project's.".into()));
            }
        }
        for d in list {
            out.push(self.approve_plugin(&d.plugin, &d.digest)?);
        }
        Ok(out)
    }

    /// Says no to every server of the project that waits (new or changed).
    pub fn decline_project_plugins(&mut self, ws: &str) -> Result<Vec<(Plugin, u64)>, PluginError> {
        let mut out = Vec::new();
        for r in self.project_rows(ws)? {
            if matches!(r.approval(), Approval::Waiting | Approval::Changed) {
                out.push(self.decline_plugin(&r.id)?);
            }
        }
        Ok(out)
    }

    /// What the project brings, from what was read and the records kept.
    pub fn project_brings(&self, ws: &str, read: &ProjectRead) -> Result<ProjectBrings, StoreError> {
        let plugins: Vec<Plugin> = self.store.plugins()?.into_iter().filter(|p| p.project.as_ref().is_some_and(|x| x.workspace == ws)).collect();
        Ok(ProjectBrings {
            workspace: ws.to_owned(),
            skills: read.skills,
            claude_md: read.claude_md,
            settings_file: read.settings_file,
            mcp_total: plugins.len() as u32,
            mcp_approved: plugins.iter().filter(|p| p.approval == Approval::Approved).count() as u32,
            mcp_waiting: plugins.iter().filter(|p| matches!(p.approval, Approval::Waiting | Approval::Changed)).count() as u32,
            mcp_off: read.off.len() as u32,
            problem: read.problem.clone(),
        })
    }
}

/// One "Needs you" ask per project that has servers waiting, with the oldest waiting time: (workspace, since, ask).
pub fn project_asks(store: &crate::store::Store) -> Result<Vec<(i64, PluginAsk)>, StoreError> {
    let mut by: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    for r in store.plugin_rows()? {
        if let Some(w) = r.project.clone() {
            by.entry(w).or_default().push(r);
        }
    }
    let mut out = Vec::new();
    for (ws, rows) in by {
        let name = store.get_workspace(&ws)?.map(|w| w.name).unwrap_or_default();
        let total = rows.len() as u32;
        let mut since = i64::MAX;
        let mut servers = Vec::new();
        for r in rows.into_iter().filter(|r| matches!(r.approval(), Approval::Waiting | Approval::Changed)) {
            since = since.min(r.manifest_ms);
            let p = store.plugin(&r.id)?;
            let Some(p) = p else { continue };
            let a = crate::plugins::ask_of(&p);
            servers.push(ProjectServerAsk { plugin: p.id, name: p.name, digest: p.digest, runs: a.runs, remote: a.remote, passes: a.passes, changed: a.changed, changes: a.changes });
        }
        if servers.is_empty() {
            continue;
        }
        out.push((
            since,
            PluginAsk {
                plugin: String::new(),
                name: name.clone(),
                version: "0".into(),
                digest: String::new(),
                runs: String::new(),
                remote: false,
                passes: Vec::new(),
                changed: servers.iter().any(|s| s.changed),
                changes: Vec::new(),
                description: None,
                folder: None,
                card: Vec::new(),
                project: Some(ProjectAsk { workspace: ws, project: name, total, servers }),
            },
        ));
    }
    Ok(out)
}
