//! Manifest format 2 (ADR 0003, docs/knowledge/plugins.md): how the file reads, what it must be consistent with, the files it lists and
//! the lines for what differs after a change. The file's own layout (`contributes`) is turned into the same [`Manifest`] format 1 is,
//! so the host has one shape to work with; the stored and sent form is that shape, and the file form is only ever read.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use super::{Budget, FORMAT_2, FileRef, FieldKind, Grants, MANIFEST_FILE, MAX_FILE_BYTES, MAX_FILES, Manifest, Mcp, Mode, PLUGIN_API, PluginKind, SendMode, SettingField, Tier, friendly, sha256_hex, zero_version};

/// The file as it is written. Read strictly: a key Neko does not know is an error, so a misspelt key is never ignored.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    #[allow(dead_code)]
    neko_plugin: u32,
    name: String,
    #[serde(default = "zero_version")]
    version: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    limitations: Option<String>,
    #[serde(default)]
    api: Option<String>,
    tier: Tier,
    contributes: Contributes,
    #[serde(default)]
    grants: Grants,
    #[serde(default)]
    budget: Option<Budget>,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    tests: Option<String>,
}

/// The closed list of contribution points (ADR 0003). Only `mcp` and `settings` do anything yet; the rest are in the list so a
/// manifest that uses one is told so in words rather than meeting "unknown field".
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Contributes {
    #[serde(default)]
    mcp: Option<Mcp>,
    #[serde(default)]
    settings: Vec<SettingField>,
    #[serde(default)]
    commands: Vec<Value>,
    #[serde(default)]
    views: Vec<Value>,
    #[serde(default)]
    rounds: Vec<Value>,
    #[serde(default)]
    triggers: Vec<Value>,
    #[serde(default)]
    channels: Vec<Value>,
    #[serde(default)]
    runtimes: Vec<Value>,
    #[serde(default)]
    tools: Vec<Value>,
}

/// Reads a format 2 file. The result still goes through [`Manifest::validate`].
pub(super) fn from_text(text: &str) -> Result<Manifest, String> {
    let w: Wire = serde_json::from_str(text).map_err(|e| format!("{MANIFEST_FILE} cannot be read: {}.", friendly(&e)))?;
    if w.tier != Tier::Mcp {
        return Err(format!("The tier “{}” is not available in this Neko yet. Only “mcp” is.", w.tier.word()));
    }
    let c = w.contributes;
    for (name, n) in [("commands", c.commands.len()), ("views", c.views.len()), ("rounds", c.rounds.len()), ("triggers", c.triggers.len()), ("channels", c.channels.len()), ("runtimes", c.runtimes.len()), ("tools", c.tools.len())] {
        if n > 0 {
            return Err(format!("“{name}” in contributes is not available in this Neko yet. A plugin can contribute an MCP server and settings."));
        }
    }
    let Some(mcp) = c.mcp else { return Err("A plugin of tier “mcp” needs contributes.mcp: the server it runs.".into()) };
    let mut files: Vec<FileRef> = w.files.into_iter().map(|path| FileRef { path, sha256: String::new() }).collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Manifest {
        neko_plugin: FORMAT_2,
        name: w.name,
        version: w.version,
        description: w.description,
        kind: PluginKind::Mcp,
        mcp,
        settings: c.settings,
        tier: Some(w.tier),
        limitations: w.limitations,
        api: w.api,
        grants: Some(w.grants),
        budget: w.budget,
        files,
        tests: w.tests,
    })
}

/// A format 1 manifest has none of what format 2 adds.
pub(super) fn check_v1_has_none(m: &Manifest) -> Result<(), String> {
    let mut used = Vec::new();
    for (key, present) in [("tier", m.tier.is_some()), ("limitations", m.limitations.is_some()), ("api", m.api.is_some()), ("grants", m.grants.is_some()), ("budget", m.budget.is_some()), ("files", !m.files.is_empty()), ("tests", m.tests.is_some())] {
        if present {
            used.push(key);
        }
    }
    if used.is_empty() { Ok(()) } else { Err(format!("{} belong to format {FORMAT_2}; this manifest says format 1.", used.join(", "))) }
}

fn one_line(s: &str, most: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= most && !s.contains('\n')
}

/// A relative path inside a plugin's folder: `/` separated, no `..`, no empty parts.
pub(super) fn valid_relative(p: &str) -> bool {
    let p = p.strip_suffix('/').unwrap_or(p);
    !p.is_empty() && p.chars().count() <= 200 && !p.starts_with('/') && !p.contains('\\') && !p.chars().any(char::is_control) && p.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

fn valid_host(h: &str) -> bool {
    h == "*" || (!h.is_empty() && h.len() <= 253 && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') && !h.starts_with('.') && !h.starts_with('-'))
}

fn valid_folder_grant(f: &str) -> bool {
    f == "*" || ((f.starts_with('/') || f.starts_with("~/") || f.starts_with("${plugin.dir}")) && f.chars().count() <= 300 && !f.chars().any(char::is_control) && f.split('/').all(|c| c != ".."))
}

/// The host of a url, without user, port or path.
pub(super) fn host_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    host.split(':').next().unwrap_or(host).to_owned()
}

fn unique<'a>(what: &str, list: &'a [String], most: usize, ok: &dyn Fn(&str) -> bool, bad: &str) -> Result<(), String> {
    if list.len() > most {
        return Err(format!("At most {most} {what} may be listed in grants."));
    }
    let mut seen = BTreeSet::new();
    for v in list {
        if !ok(v) {
            return Err(format!("“{v}” is not {bad}."));
        }
        if !seen.insert(v.as_str()) {
            return Err(format!("“{v}” is listed twice in grants.{what}."));
        }
    }
    Ok(())
}

/// What a format 2 manifest must be, beyond what format 1 must: the tier and API are ones this Neko has, the grants agree with what
/// the plugin runs and declares (so the card cannot say less than the manifest does), the spend is consistent, and every file the
/// command runs is listed (so the digest covers it).
pub(super) fn check_v2(m: &Manifest) -> Result<(), String> {
    if m.tier != Some(Tier::Mcp) {
        return Err("A format 2 manifest of this Neko has tier “mcp”.".into());
    }
    if let Some(a) = &m.api
        && a != PLUGIN_API
    {
        return Err(format!("This plugin was written for plugin API “{a}”; this Neko speaks {PLUGIN_API}."));
    }
    if m.limitations.as_ref().is_some_and(|l| !one_line(l, 300)) {
        return Err("The limitations must be one line of at most 300 characters.".into());
    }
    let Some(g) = &m.grants else { return Err("A format 2 manifest has grants (they may be empty).".into()) };
    unique("net", &g.net, 20, &valid_host, "a host name (or * for any address)")?;
    unique("fs", &g.fs, 20, &valid_folder_grant, "a folder Neko can name (a full path, ~/…, ${plugin.dir}/…, or * for any)")?;
    unique("exec", &g.exec, 20, &|p| !p.is_empty() && p.len() <= 100 && !p.contains('/') && !p.chars().any(|c| c.is_whitespace() || c.is_control()), "a program's file name")?;
    unique("send_tools", &g.send_tools, 50, &|t| !t.is_empty() && t.len() <= 64 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'), "a tool name (letters, digits, _ and -)")?;
    if !g.send_tools.is_empty() && g.effects.send != SendMode::Outbox {
        return Err("grants.send_tools names tools held in the Outbox, so effects.send must be \"outbox\".".into());
    }
    if g.net.len() > 1 && g.net.iter().any(|h| h == "*") {
        return Err("grants.net lists * and other hosts: * already means any address.".into());
    }

    // The grants say what the manifest does.
    if let Some(c) = &m.mcp.command {
        let program = c.rsplit('/').next().unwrap_or(c);
        if !g.exec.iter().any(|p| p == program) {
            return Err(format!("The plugin runs {program} but grants.exec does not list it. Add \"{program}\" so the card says so."));
        }
    }
    if let Some(u) = &m.mcp.url {
        let host = host_of(u);
        if host.contains("${") {
            if g.net.is_empty() {
                return Err("The plugin connects to an address made from a setting, so grants.net must say which hosts (or *).".into());
            }
        } else if !g.net.iter().any(|h| h == "*" || h.eq_ignore_ascii_case(&host)) {
            return Err(format!("The plugin connects to {host} but grants.net does not list it. Add \"{host}\" so the card says so."));
        }
    }
    let declared: BTreeSet<&str> = m.settings.iter().filter(|f| f.kind == FieldKind::Secret).map(|f| f.key.as_str()).collect();
    let granted: BTreeSet<&str> = g.secrets.iter().map(String::as_str).collect();
    if let Some(k) = declared.difference(&granted).next() {
        return Err(format!("The setting “{k}” is a secret, but grants.secrets does not list it."));
    }
    if let Some(k) = granted.difference(&declared).next() {
        return Err(format!("grants.secrets lists “{k}”, which is not a secret setting of this plugin."));
    }
    if g.secrets.len() != granted.len() {
        return Err("grants.secrets lists a key twice.".into());
    }

    // Spend: a plugin that may spend asks for an amount, and one that asks for an amount may spend.
    let b = m.budget.unwrap_or_default();
    if b.usd_per_month > 10_000 {
        return Err("budget.usd_per_month is at most 10,000.".into());
    }
    if b.calls_per_day.is_some_and(|n| n == 0 || n > 1_000_000) {
        return Err("budget.calls_per_day is 1 to 1,000,000; leave it out to ask for no limit.".into());
    }
    let may_spend = g.effects.spend != Mode::Off;
    if may_spend && b.usd_per_month == 0 {
        return Err("The plugin may spend money (effects.spend) but its budget asks for $0 a month. Say how much.".into());
    }
    if !may_spend && b.usd_per_month > 0 {
        return Err("The budget asks for money but effects.spend is off. Turn spend on or ask for $0.".into());
    }

    // Files.
    if m.files.len() > MAX_FILES {
        return Err(format!("A plugin may list at most {MAX_FILES} files."));
    }
    let mut last: Option<&str> = None;
    for f in &m.files {
        if !valid_relative(&f.path) || f.path.ends_with('/') {
            return Err(format!("“{}” is not a file path inside the plugin's folder (relative, no ..).", f.path));
        }
        if f.path == MANIFEST_FILE {
            return Err(format!("{MANIFEST_FILE} is covered already; do not list it."));
        }
        if let Some(l) = last
            && l >= f.path.as_str()
        {
            return Err(if l == f.path { format!("“{}” is listed twice in files.", f.path) } else { "The files are not sorted by path.".into() });
        }
        last = Some(&f.path);
        if !f.sha256.is_empty() && !(f.sha256.len() == 64 && f.sha256.chars().all(|c| c.is_ascii_hexdigit())) {
            return Err(format!("The hash of {} is not a SHA-256.", f.path));
        }
    }
    let listed: BTreeSet<&str> = m.files.iter().map(|f| f.path.as_str()).collect();
    for t in m.mcp.command.iter().chain(m.mcp.args.iter()) {
        if let Some(rest) = t.strip_prefix("${plugin.dir}/")
            && !rest.is_empty()
            && !listed.contains(rest)
            && !listed.iter().any(|f| rest.starts_with(&format!("{f}/")))
        {
            return Err(format!("The plugin runs ${{plugin.dir}}/{rest} but files does not list {rest}, so a change to it would go unnoticed. List it."));
        }
    }
    if let Some(t) = &m.tests
        && !valid_relative(t)
    {
        return Err(format!("“{t}” is not a folder inside the plugin's folder (relative, no ..)."));
    }
    Ok(())
}

impl Manifest {
    /// What the plugin may touch. A format 2 manifest's own grants; for a format 1 plugin, which said nothing, the most its program
    /// could mean: any address, any folder, the program it runs, its secrets, and every effect asked about (it is held like any tool).
    pub fn grants(&self) -> Grants {
        if let Some(g) = &self.grants {
            return g.clone();
        }
        let mut g = Grants { net: vec!["*".into()], fs: vec!["*".into()], ..Grants::default() };
        if let Some(c) = &self.mcp.command {
            g.exec.push(c.rsplit('/').next().unwrap_or(c).to_owned());
        }
        g.secrets = self.settings.iter().filter(|f| f.kind == FieldKind::Secret).map(|f| f.key.clone()).collect();
        g.effects = super::Effects { read: Mode::Ask, write: Mode::Ask, draft: Mode::Ask, send: SendMode::Outbox, spend: Mode::Ask, delete: Mode::Ask };
        g
    }

    /// What it asks to spend (nothing when it says nothing).
    pub fn budget(&self) -> Budget {
        self.budget.unwrap_or_default()
    }

    /// Fills in each listed file's SHA-256 from `read` (given the file's relative path; it must refuse a path that leaves the
    /// plugin's folder and a file that is not a plain file, and say why in words). A file that cannot be read is an error naming it,
    /// so a plugin whose file is gone is left out rather than approved without it.
    pub fn hash_files(&mut self, read: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<(), String> {
        for f in &mut self.files {
            let bytes = read(&f.path).map_err(|e| format!("{} is listed in {MANIFEST_FILE}, but {e}", f.path))?;
            if bytes.len() as u64 > MAX_FILE_BYTES {
                return Err(format!("{} is listed in {MANIFEST_FILE}, but it is larger than {} MB.", f.path, MAX_FILE_BYTES / 1024 / 1024));
            }
            f.sha256 = sha256_hex(&bytes);
        }
        Ok(())
    }
}

/// Lines for what differs between two format 2 manifests, for the card that asks again: grants and budget by their words, files by
/// path.
pub(super) fn changes(old: &Manifest, new: &Manifest, out: &mut Vec<String>) {
    let pairs = |m: &Manifest| -> Vec<(String, String)> { m.permission_pairs() };
    let (a, b) = (pairs(old), pairs(new));
    let had: BTreeMap<&str, &str> = a.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let has: BTreeMap<&str, &str> = b.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    for (k, v) in &b {
        match had.get(k.as_str()) {
            None => out.push(format!("Now also: {k}: {v}")),
            Some(o) if *o != v.as_str() => out.push(format!("{k}: {o} to {v}")),
            _ => {}
        }
    }
    for (k, v) in &a {
        if !has.contains_key(k.as_str()) {
            out.push(format!("No longer: {k}: {v}"));
        }
    }
    if old.limitations != new.limitations {
        out.push("What it says it cannot do changed.".into());
    }
    let (fa, fb): (BTreeMap<_, _>, BTreeMap<_, _>) = (old.files.iter().map(|f| (&f.path, &f.sha256)).collect(), new.files.iter().map(|f| (&f.path, &f.sha256)).collect());
    for (p, h) in &fb {
        match fa.get(p) {
            None => out.push(format!("New file: {p}")),
            Some(o) if o != h => out.push(format!("File changed: {p}")),
            _ => {}
        }
    }
    for p in fa.keys() {
        if !fb.contains_key(p) {
            out.push(format!("File removed: {p}"));
        }
    }
    if old.tier != new.tier {
        out.push(format!("Tier: {} to {}", old.tier.map_or("none", Tier::word), new.tier.map_or("none", Tier::word)));
    }
}
