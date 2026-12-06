//! An own copy starts ready to run (docs/knowledge/workspaces.md, "Ready to run").
//!
//! Right after Neko makes a git worktree it clones, with the filesystem's copy-on-write (`clonefile(2)` on APFS), the source
//! checkout's *ignored* dependency folders and env files into it, so the copy builds and runs at once and takes no extra disk.
//! Only what git ignores is cloned (asked of git, never guessed from a name), so a cloned file can never reach a commit or a
//! checkpoint. When a clone is not possible (another volume, a disk that cannot clone) the path is skipped: never a full copy.
//! Nothing here can fail a thread: every error is a skipped path.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use neko_protocol::{Ready, ReadySkip, SkipWhy};

/// How far below the checkout's top folder a workspace package (a folder with a `package.json`) is looked for.
pub const MAX_DEPTH: usize = 3;
/// The most folders looked at, so a huge tree cannot make the copy slow.
const MAX_FOLDERS: usize = 4000;

/// What may be cloned, in one place so it can grow. `.venv` (absolute paths inside), `target/`, build output and caches are
/// deliberately not here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    NodeModules,
    EnvFile,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::NodeModules => "node_modules",
            Kind::EnvFile => ".env",
        }
    }
}

/// Folders never searched for packages.
const SKIP_DIRS: &[&str] = &["node_modules", ".git", "target"];

/// `.env` and `.env.*`.
fn is_env_name(name: &str) -> bool {
    name == ".env" || name.starts_with(".env.")
}

/// Candidate paths (relative to `root`): in the top folder and next to each `package.json` up to [`MAX_DEPTH`] levels down, a
/// `node_modules` folder and the env files. Whether git ignores them is asked afterwards.
fn candidates(root: &Path) -> Vec<(Kind, PathBuf)> {
    let mut out = Vec::new();
    let mut seen = 0usize;
    let mut stack: Vec<(PathBuf, usize)> = vec![(PathBuf::new(), 0)];
    while let Some((rel, depth)) = stack.pop() {
        seen += 1;
        if seen > MAX_FOLDERS {
            break;
        }
        let Ok(entries) = std::fs::read_dir(root.join(&rel)) else { continue };
        let mut has_package = depth == 0;
        let mut found = Vec::new();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if name == "node_modules" {
                    found.push((Kind::NodeModules, rel.join(&name)));
                } else if depth < MAX_DEPTH && !SKIP_DIRS.contains(&name.as_str()) && !name.starts_with('.') {
                    stack.push((rel.join(&name), depth + 1));
                }
            } else if ft.is_file() {
                if name == "package.json" {
                    has_package = true;
                } else if is_env_name(&name) {
                    found.push((Kind::EnvFile, rel.join(&name)));
                }
            }
        }
        // Counted at the top folder, and next to a package.json below it.
        if has_package {
            out.extend(found);
        }
    }
    out.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    out
}

/// Which of `paths` git ignores in `root` (without `--no-index`: a tracked file is never reported ignored).
fn ignored(root: &Path, paths: &[&Path]) -> Vec<PathBuf> {
    if paths.is_empty() {
        return Vec::new();
    }
    let git = crate::find::find("git", None).unwrap_or_else(|| PathBuf::from("/usr/bin/git"));
    let mut c = std::process::Command::new(git);
    c.arg("-C").arg(root).args(["-c", "core.quotepath=off", "check-ignore", "--"]).args(paths).env("GIT_TERMINAL_PROMPT", "0").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let Some(out) = crate::find::run_for(c, Duration::from_secs(30)) else { return Vec::new() };
    // Exit 0: some ignored; 1: none; anything else: an error (nothing is cloned).
    if out.status.code() != Some(0) {
        return Vec::new();
    }
    out.stdout.split(|b| *b == b'\n').filter(|s| !s.is_empty()).map(|s| PathBuf::from(String::from_utf8_lossy(s).into_owned())).collect()
}

/// The copy-on-write clone of `src` to `dst` (which must not exist). A refusal is an error; there is no fallback to a copy.
#[cfg(target_os = "macos")]
pub fn clonefile(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let cs = std::ffi::CString::new(src.as_os_str().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let cd = std::ffi::CString::new(dst.as_os_str().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    // CLONE_NOFOLLOW (1): a link at the top is cloned as a link, never followed.
    // SAFETY: both are NUL-terminated C strings that outlive the call.
    let r = unsafe { libc::clonefile(cs.as_ptr(), cd.as_ptr(), 1) };
    if r == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Not macOS: nothing can be cloned.
#[cfg(not(target_os = "macos"))]
pub fn clonefile(_src: &Path, _dst: &Path) -> io::Result<()> {
    Err(io::Error::from_raw_os_error(libc::ENOTSUP))
}

fn why(e: &io::Error) -> SkipWhy {
    match e.raw_os_error() {
        Some(c) if c == libc::EXDEV || c == libc::ENOTSUP => SkipWhy::OtherDisk,
        _ => SkipWhy::Failed,
    }
}

/// Clones what is ignored in `source` (the checkout the copy was made from) into `tree` (the new worktree), with `clone` doing
/// each one. Never fails: what could not be cloned is said in the result.
pub fn make_ready_with(source: &Path, tree: &Path, clone: &dyn Fn(&Path, &Path) -> io::Result<()>) -> Ready {
    let mut report = Ready::default();
    let cands = candidates(source);
    let rels: Vec<&Path> = cands.iter().map(|(_, p)| p.as_path()).collect();
    let ignored = ignored(source, &rels);
    for (kind, rel) in &cands {
        if !ignored.iter().any(|i| i == rel) {
            continue;
        }
        let (src, dst) = (source.join(rel), tree.join(rel));
        // Already there (tracked, or made by the checkout), or the folder around it is not in the copy: left alone.
        if dst.symlink_metadata().is_ok() || !dst.parent().is_some_and(Path::is_dir) {
            continue;
        }
        match clone(&src, &dst) {
            Ok(()) => match kind {
                Kind::NodeModules => report.node_modules += 1,
                Kind::EnvFile => report.env_files += 1,
            },
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                eprintln!("neko: not cloned into the copy: {} ({e})", rel.display());
                // A half-made destination is removed; never left behind.
                let _ = std::fs::remove_dir_all(&dst);
                let what = kind.label().to_owned();
                if !report.skipped.iter().any(|s| s.what == what) {
                    report.skipped.push(ReadySkip { what, why: why(&e) });
                }
            }
        }
    }
    report
}

/// [`make_ready_with`] using `clonefile(2)`.
pub fn make_ready(source: &Path, tree: &Path) -> Ready {
    make_ready_with(source, tree, &clonefile)
}

/// Where the report of a copy is kept, so the Overview can say it later (not inside `worktrees/`, which holds only worktrees).
pub fn report_path(data_dir: &Path, short: &str) -> PathBuf {
    data_dir.join("ready").join(format!("{short}.json"))
}

/// Keeps `report` (or forgets the old one when there is nothing to say).
pub fn save_report(data_dir: &Path, short: &str, report: &Ready) {
    let path = report_path(data_dir, short);
    if report.is_empty() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec(report) {
        let _ = std::fs::write(&path, json);
    }
}

/// What was kept for the copy `short`, if anything.
pub fn load_report(data_dir: &Path, short: &str) -> Option<Ready> {
    let bytes = std::fs::read(report_path(data_dir, short)).ok()?;
    serde_json::from_slice::<Ready>(&bytes).ok().filter(|r| !r.is_empty())
}

/// Forgets the report (the copy is gone).
pub fn forget_report(data_dir: &Path, short: &str) {
    let _ = std::fs::remove_file(report_path(data_dir, short));
}
