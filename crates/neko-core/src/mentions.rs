//! What the composer's `@` and `/` menus list (docs/knowledge/composer.md): a project's files (fuzzy, as `git ls-files` sees them, so
//! ignored files never show), its skills and commands, and the person's own. Reading is local, quick and never runs anything.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use neko_protocol::attach::Described;

/// How long a folder's file list is kept before it is read again.
const KEEP: Duration = Duration::from_secs(8);
/// More files than this are not listed (a folder that is no project, such as a home folder).
const MOST_FILES: usize = 200_000;
/// Folders a plain walk (no repository) never enters.
const SKIP: &[&str] = &["node_modules", "target", "dist", "build", "venv", "__pycache__", "Pods"];

type Index = Arc<Vec<String>>;

fn cache() -> &'static Mutex<HashMap<PathBuf, (Instant, Index)>> {
    static C: std::sync::OnceLock<Mutex<HashMap<PathBuf, (Instant, Index)>>> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}

/// Every file of a project, relative to its folder: tracked and untracked but not ignored in a repository, else a plain walk that
/// leaves out hidden folders and the usual build folders. Kept for a few seconds.
pub fn files(root: &Path) -> Index {
    if let Some((at, list)) = cache().lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(root)
        && at.elapsed() < KEEP
    {
        return list.clone();
    }
    let list: Index = Arc::new(read_files(root));
    cache().lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(root.to_owned(), (Instant::now(), list.clone()));
    list
}

fn read_files(root: &Path) -> Vec<String> {
    let listed = Command::new("git")
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .current_dir(root)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success());
    let mut out: Vec<String> = match listed {
        Some(o) => o.stdout.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).filter(|p| root.join(p).is_file()).take(MOST_FILES).collect(),
        None => {
            let mut v = Vec::new();
            walk(root, root, &mut v);
            v
        }
    };
    // Neko's own attachment folder is never offered.
    out.retain(|p| !p.starts_with(".neko/"));
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for e in read.flatten() {
        if out.len() >= MOST_FILES {
            return;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || SKIP.contains(&name.as_str()) {
            continue;
        }
        let path = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(root, &path, out),
            Ok(t) if t.is_file() => {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_string_lossy().into_owned());
                }
            }
            _ => {}
        }
    }
}

/// How well `query` matches `path` as typed letters in order (a fuzzy match): None when it does not. Better is larger. A match in the
/// file's own name, at word starts and in a row, scores more; a shorter path breaks ties.
pub fn score(path: &str, query: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(-(path.len() as i32) - 10 * path.matches('/').count() as i32);
    }
    let p: Vec<char> = path.chars().collect();
    let name_at = path.rfind('/').map_or(0, |i| path[..=i].chars().count());
    let q: Vec<char> = query.chars().map(|c| c.to_ascii_lowercase()).collect();
    // The letters in order, from `from`: tried in the file's own name first, then anywhere in the path.
    let run_from = |from: usize| -> Option<i32> {
        let (mut at, mut total, mut run) = (from, 0i32, 0i32);
        let mut prev: Option<usize> = None;
        for qc in &q {
            let found = (at..p.len()).find(|&i| p[i].to_ascii_lowercase() == *qc)?;
            let word_start = found == 0 || matches!(p[found - 1], '/' | '_' | '-' | '.' | ' ') || (p[found].is_uppercase() && p[found - 1].is_lowercase());
            run = if prev.is_some_and(|b| b + 1 == found) { run + 1 } else { 0 };
            total += 10 + run * 8 + if word_start { 12 } else { 0 } + if found >= name_at { 6 } else { 0 };
            prev = Some(found);
            at = found + 1;
        }
        Some(total)
    };
    let mut total = [run_from(name_at), run_from(0)].into_iter().flatten().max()?;
    let lower = path.to_ascii_lowercase();
    let q_text: String = q.iter().collect();
    if lower.rsplit('/').next().is_some_and(|n| n.starts_with(&q_text)) {
        total += 60;
    } else if lower.contains(&q_text) {
        total += 30;
    }
    Some(total * 4 - path.len() as i32 - 2 * path.matches('/').count() as i32)
}

/// The best `limit` of `files` for `query`, best first.
pub fn best(files: &[String], query: &str, limit: usize) -> Vec<String> {
    let mut scored: Vec<(i32, &String)> = files.iter().filter_map(|f| score(f, query).map(|s| (s, f))).collect();
    if scored.len() > limit {
        scored.select_nth_unstable_by(limit, |a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        scored.truncate(limit);
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    scored.into_iter().map(|(_, f)| f.clone()).collect()
}

/// The `name:` and `description:` of a Markdown file's front matter, and the first line of its body.
fn front(text: &str) -> (Option<String>, Option<String>, String) {
    let (mut name, mut description) = (None, None);
    let mut body = text;
    if let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n"))
        && let Some(end) = rest.find("\n---")
    {
        for l in rest[..end].lines() {
            let unquote = |v: &str| v.trim().trim_matches(['"', '\'']).trim().to_owned();
            if let Some(v) = l.strip_prefix("name:") {
                name = Some(unquote(v));
            } else if let Some(v) = l.strip_prefix("description:") {
                let v = unquote(v);
                if !v.is_empty() && !v.starts_with(['>', '|']) {
                    description = Some(v);
                }
            }
        }
        body = rest[end + 4..].trim_start_matches(['\n', '\r']);
    }
    let first = body.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty()).unwrap_or("").to_owned();
    (name, description, first)
}

fn short(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 140 { format!("{}…", one.chars().take(139).collect::<String>().trim_end()) } else { one }
}

/// The skills in `<base>/skills/*/SKILL.md`.
fn skills_in(base: &Path, source: &str) -> Vec<Described> {
    let Ok(read) = std::fs::read_dir(base.join("skills")) else { return Vec::new() };
    let mut v: Vec<Described> = read
        .flatten()
        .filter_map(|e| {
            let text = std::fs::read_to_string(e.path().join("SKILL.md")).ok()?;
            let folder = e.file_name().to_string_lossy().into_owned();
            let (name, description, first) = front(&text);
            Some(Described { name: name.filter(|n| !n.is_empty()).unwrap_or(folder), description: short(&description.unwrap_or(first)), source: source.to_owned() })
        })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

/// The commands in `<base>/commands/**/*.md`: a file in a folder is `folder:name`, as Claude Code names it.
fn commands_in(base: &Path, source: &str) -> Vec<Described> {
    fn go(dir: &Path, prefix: &str, source: &str, out: &mut Vec<Described>, depth: usize) {
        let Ok(read) = std::fs::read_dir(dir) else { return };
        for e in read.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            if path.is_dir() && depth < 3 && !name.starts_with('.') {
                go(&path, &format!("{prefix}{name}:"), source, out, depth + 1);
            } else if let Some(stem) = name.strip_suffix(".md").filter(|s| !s.is_empty() && !s.starts_with('.')) {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let (_, description, first) = front(&text);
                out.push(Described { name: format!("{prefix}{stem}"), description: short(&description.unwrap_or(first)), source: source.to_owned() });
            }
        }
    }
    let mut v = Vec::new();
    go(&base.join("commands"), "", source, &mut v, 0);
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

fn home_claude() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".claude"))
}

/// Skills and commands, the project's first and then the person's own (a name the project has is not listed twice).
pub fn skills_and_commands(root: Option<&Path>) -> (Vec<Described>, Vec<Described>) {
    let mut skills = root.map(|r| skills_in(&r.join(".claude"), "project")).unwrap_or_default();
    let mut commands = root.map(|r| commands_in(&r.join(".claude"), "project")).unwrap_or_default();
    if let Some(h) = home_claude() {
        for s in skills_in(&h, "yours") {
            if !skills.iter().any(|x| x.name == s.name) {
                skills.push(s);
            }
        }
        for c in commands_in(&h, "yours") {
            if !commands.iter().any(|x| x.name == c.name) {
                commands.push(c);
            }
        }
    }
    (skills, commands)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_prefers_the_files_own_name() {
        let files: Vec<String> = ["src/main.rs", "src/composer.rs", "docs/knowledge/composer.md", "tests/composer_layout.rs", "README.md", "src/lib.rs"].iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(best(&files, "comp", 3)[0], "src/composer.rs");
        assert_eq!(best(&files, "kcm", 1), ["docs/knowledge/composer.md"]);
        assert!(best(&files, "zzz", 3).is_empty());
        assert_eq!(best(&files, "", 2).len(), 2);
        assert_eq!(best(&files, "readme", 1), ["README.md"]);
    }

    #[test]
    fn front_matter_gives_a_one_line_description() {
        let (n, d, f) = front("---\nname: deploy\ndescription: \"Ship it\"\n---\n# Deploy\n\nSteps");
        assert_eq!((n.as_deref(), d.as_deref(), f.as_str()), (Some("deploy"), Some("Ship it"), "Deploy"));
        let (n, d, f) = front("# Review a PR\n\nBody");
        assert_eq!((n, d, f.as_str()), (None, None, "Review a PR"));
    }
}
