//! Attachments and the menus' lists (docs/knowledge/composer.md, "Attachments, @ and /"): a message's files are copied into the
//! thread's folder under `.neko/attachments/` and named at the end of its words; `.neko/` ignores itself, so nothing here is ever
//! committed. The `@` and `/` menus ask for a thread's files, skills and commands.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use neko_protocol::attach::{self, AttachmentIn, Mentions};
use neko_protocol::{ErrorCode, Reply, TaskId};

use crate::server::{Shared, lock};

/// The folder a thread works in, made again if it was tidied away: where its attachments go.
fn root_of(shared: &Shared, task: &TaskId) -> Option<PathBuf> {
    let place = lock(&shared.core).store.place(task).ok().flatten()?;
    neko_core::workplace::reopen(&shared.runs.data_dir, task, &place).ok()?;
    Some(PathBuf::from(place.workdir)).filter(|p| p.is_dir())
}

/// The folder the menus read a thread's files from: its working folder while it exists, else its project's own. Never makes one.
fn project_root(shared: &Shared, task: &TaskId) -> Option<PathBuf> {
    let core = lock(&shared.core);
    let t = core.store.get_task(task).ok().flatten()?;
    let folder = PathBuf::from(t.folder?);
    let work = core.store.place(task).ok().flatten().map(|p| PathBuf::from(p.workdir)).filter(|p| p.is_dir());
    work.or(Some(folder).filter(|f| f.is_dir()))
}

fn megabytes(n: u64) -> String {
    format!("{} MB", n / (1024 * 1024))
}

fn refuse(words: String) -> Reply {
    Reply::error(ErrorCode::InvalidWords, words)
}

/// Copies the attachments into the thread's folder and returns the words with a line for each at their end. Nothing is written when
/// one of them is refused (too big, not there, too many).
pub fn prepare(shared: &Shared, task: &TaskId, words: String, items: Vec<AttachmentIn>) -> Result<String, Reply> {
    if items.is_empty() {
        return Ok(words);
    }
    if items.len() > attach::MAX_PER_MESSAGE {
        return Err(refuse(format!("A message can carry {} attachments. Send the rest in the next one.", attach::MAX_PER_MESSAGE)));
    }
    let Some(root) = root_of(shared, task) else { return Err(refuse("Neko has no folder for this thread, so it cannot keep an attachment.".into())) };
    // Read and check every one first.
    let mut loaded: Vec<(String, Vec<u8>, bool)> = Vec::new();
    for item in &items {
        let name = attach::clean_name(&item.name);
        let image = attach::image_type(&name).is_some();
        let limit = if image { attach::MAX_IMAGE_BYTES } else { attach::MAX_FILE_BYTES };
        let too_big = || refuse(format!("{name} is over {}. {}", megabytes(limit), if image { "Claude takes pictures up to 5 MB: make it smaller and add it again." } else { "Neko keeps files up to 20 MB: share a smaller one, or put it in the project folder." }));
        let bytes = match (&item.path, &item.data) {
            (Some(path), _) => {
                let path = Path::new(path);
                let meta = std::fs::metadata(path).map_err(|_| refuse(format!("{name} is not there any more.")))?;
                if !meta.is_file() {
                    return Err(refuse(format!("{name} is a folder: only files can be attached.")));
                }
                if meta.len() > limit {
                    return Err(too_big());
                }
                std::fs::read(path).map_err(|_| refuse(format!("Neko could not read {name}.")))?
            }
            (None, Some(data)) => {
                if data.len() as u64 > limit.div_ceil(3) * 4 + 8 {
                    return Err(too_big());
                }
                let bytes = attach::decode(data).ok_or_else(|| refuse(format!("{name} could not be read.")))?;
                if bytes.len() as u64 > limit {
                    return Err(too_big());
                }
                bytes
            }
            (None, None) => return Err(refuse(format!("{name} has nothing in it."))),
        };
        loaded.push((name, bytes, image));
    }
    let base = root.join(attach::DIR);
    std::fs::create_dir_all(&base).map_err(|_| refuse("Neko could not make the attachments folder in this thread's folder.".into()))?;
    // `.neko/` ignores itself: no commit, no checkpoint, no review ever takes it.
    let ignore = root.join(".neko/.gitignore");
    if !ignore.exists() {
        let _ = std::fs::write(ignore, "*\n");
    }
    let mut lines = Vec::new();
    let mut images = 0usize;
    for (name, bytes, image) in loaded {
        let id = crate::files::random_hex(4).unwrap_or_else(|_| format!("{:08x}", bytes.len()));
        let dir = base.join(&id);
        std::fs::create_dir_all(&dir).map_err(|_| refuse("Neko could not make the attachments folder in this thread's folder.".into()))?;
        let path = dir.join(&name);
        std::fs::write(&path, &bytes).map_err(|_| refuse(format!("Neko could not keep {name}.")))?;
        let shown = path.to_string_lossy().into_owned();
        lines.push(if image {
            images += 1;
            attach::line(Some(images), &shown)
        } else {
            attach::line(None, &shown)
        });
    }
    let words = words.trim_end();
    Ok(if words.is_empty() { lines.join("\n") } else { format!("{words}\n\n{}", lines.join("\n")) })
}

/// `follow_up_attached`: the files are kept, then the words go as a `follow_up` would.
pub fn follow_up(shared: &Arc<Shared>, task: TaskId, words: String, mode: Option<neko_protocol::SendMode>, items: Vec<AttachmentIn>) -> Reply {
    if words.trim().is_empty() && items.is_empty() {
        return refuse("Type something first.".into());
    }
    let words = match prepare(shared, &task, words, items) {
        Ok(w) => w,
        Err(r) => return r,
    };
    crate::server::call(shared, neko_protocol::Request::FollowUp { task, words, answering: None, mode })
}

/// `get_mentions`: a thread's files matching the query, its skills and its commands.
pub fn mentions(shared: &Shared, task: Option<&TaskId>, workspace: Option<&str>, query: &str) -> Reply {
    let root = match (task, workspace) {
        (Some(t), _) => project_root(shared, t),
        (None, Some(w)) => lock(&shared.core).store.get_workspace(w).ok().flatten().and_then(|w| w.folder).map(PathBuf::from).filter(|f| f.is_dir()),
        (None, None) => None,
    };
    let (skills, commands) = neko_core::mentions::skills_and_commands(root.as_deref());
    let (files, file_count) = match &root {
        Some(r) => {
            let all = neko_core::mentions::files(r);
            (neko_core::mentions::best(&all, query.trim_start_matches('@'), 8), all.len() as u32)
        }
        None => (Vec::new(), 0),
    };
    Reply::Mentions { mentions: Mentions { project: root.is_some(), files, file_count, skills, commands } }
}

fn clip(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() > n { format!("{}…", s.chars().take(n).collect::<String>().trim_end()) } else { s.to_owned() }
}

/// `read_thread {id, messages?}`: another thread as the agent may read it. Only reads the store and the thread's folder; it never
/// wakes the thread, starts a run in it, or writes to it.
pub fn read_thread(shared: &Arc<Shared>, args: &serde_json::Value) -> serde_json::Value {
    let answer = |text: String, error: bool| serde_json::json!({"text": text, "error": error});
    let Some(id) = args["id"].as_str().map(str::trim).filter(|i| !i.is_empty()) else { return answer("read_thread needs the thread's id.".into(), true) };
    let want = args["messages"].as_u64().map_or(6, |n| n.clamp(1, 20) as usize);
    let (task, parts) = {
        let core = lock(&shared.core);
        let all = core.store.all_tasks().unwrap_or_default();
        let found = all.iter().find(|t| t.id.0 == id).or_else(|| {
            let hits: Vec<_> = all.iter().filter(|t| t.subagent.is_none() && t.title.eq_ignore_ascii_case(id)).collect();
            (hits.len() == 1).then(|| hits[0])
        });
        let Some(task) = found.cloned() else { return answer(format!("There is no thread {id}. Use the id from the person's message."), true) };
        let parts = core.store.parts_of(&task.id).unwrap_or_default();
        (task, parts)
    };
    let mut out = format!("\"{}\" ({}) · {}", task.title, task.id.0, neko_core::crew::state_words(&task));
    if let Some(p) = lock(&shared.core).workspaces().ok().and_then(|w| w.into_iter().find(|w| w.id == task.workspace)).filter(|w| w.folder.is_some()) {
        out.push_str(&format!(" · project {}", p.name));
    }
    let said: Vec<(&str, String)> = parts
        .iter()
        .filter_map(|p| match &p.body {
            neko_protocol::PartBody::Person { text } => Some(("The person", neko_protocol::attach::split(text).0)),
            neko_protocol::PartBody::Agent { text, .. } if !text.trim().is_empty() => Some(("The agent", text.clone())),
            _ => None,
        })
        .collect();
    out.push_str("\n\nLast messages:\n");
    if said.is_empty() {
        out.push_str("It has no messages yet.\n");
    }
    for (who, text) in said.iter().skip(said.len().saturating_sub(want)) {
        out.push_str(&format!("\n{who}: {}\n", clip(text, 1500)));
    }
    let has_runs = lock(&shared.core).store.runs_of(&task.id).map(|r| !r.is_empty()).unwrap_or(false);
    if has_runs && let Ok(sum) = crate::undo::summary(shared, &task.id, None, neko_protocol::undo::DiffSource::Thread) {
        out.push_str("\nFiles it changed:\n");
        if sum.files.is_empty() {
            out.push_str("none\n");
        }
        for f in sum.files.iter().take(30) {
            out.push_str(&format!("{} +{} -{}\n", f.path, f.added, f.removed));
        }
        if sum.files.len() > 30 {
            out.push_str(&format!("and {} more\n", sum.files.len() - 30));
        }
    }
    answer(out, false)
}

/// The first words of a new thread with attachments: its folder is prepared (as its first run would), the attachments are copied in and
/// named at the end of the words. A refusal is the reply to send; the caller removes the thread.
pub fn first_words(shared: &Arc<Shared>, task: &neko_protocol::Task, words: &str, items: Vec<AttachmentIn>) -> Result<String, Reply> {
    use neko_core::workplace::{self, Placement};
    if lock(&shared.core).store.place(&task.id).ok().flatten().is_none() {
        let placed = workplace::prepare(&shared.runs.data_dir, &task.id, task.folder.as_deref(), &Placement { in_folder: task.in_folder, from_branch: task.from_branch.clone() }).map_err(|_| refuse("Neko could not make this thread's folder, so it cannot keep an attachment.".into()))?;
        let mut core = lock(&shared.core);
        let now = core.now();
        let _ = core.store.set_place(&task.id, &placed, now);
    }
    let words = if words.trim().is_empty() { "Look at the attached.".to_owned() } else { words.to_owned() };
    prepare(shared, &task.id, words, items)
}
