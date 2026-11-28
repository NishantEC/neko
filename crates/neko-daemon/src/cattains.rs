//! A Cattain's files and what its runs are handed, as the daemon serves them (docs/knowledge/cats.md, "Cattains"). The rules are in
//! `neko_core::cattains`; this file reads the folder under the core's lock and tells every screen what changed.

use neko_protocol::{Change, ErrorCode, Reply, ServerMessage, Task};

use crate::server::{Shared, lock};

/// Every screen hears each file that changed.
fn tell(shared: &Shared, changed: neko_core::cattains::Changed) {
    for (file, revision) in changed {
        shared.broadcast(&ServerMessage::Event { revision, change: Change::CattainFileChanged { file } });
    }
}

/// What a run of `task` is handed by its cat (RULES.md or CREW.md, read from the folder now), telling every screen about files the
/// Cattain changed meanwhile. A Cattain's own thread whose folder cannot be read does not run; anything else runs without a block.
pub fn handed(shared: &Shared, task: &Task) -> Result<Option<neko_core::cattains::Handed>, String> {
    let core = &mut *lock(&shared.core);
    let fresh = core.store.get_task(&task.id).ok().flatten().unwrap_or_else(|| task.clone());
    match core.handed(&fresh) {
        Ok((h, changed)) => {
            tell(shared, changed);
            Ok(h)
        }
        Err(e) if fresh.cattain => Err(format!("Neko could not read {}'s folder: {e}", fresh.title)),
        Err(_) => Ok(None),
    }
}

/// Looks at a Cattain's folder (after a run of its own thread) and tells every screen what changed.
pub fn look(shared: &Shared, cat: &str) {
    let changed = lock(&shared.core).sync_cattain(cat).unwrap_or_default();
    tell(shared, changed);
}

fn refused(e: neko_core::CatError) -> Reply {
    use neko_core::CatError as C;
    let code = match &e {
        C::NotFound => ErrorCode::NotFound,
        C::InvalidName(_) => ErrorCode::InvalidName,
        C::Refused(_) => ErrorCode::Refused,
        C::Store(_) => ErrorCode::Internal,
    };
    Reply::error(code, e.to_string())
}

/// `open_cattain`: its own thread, made now if it has none (every screen hears the thread, then the cat that names it).
pub fn open(shared: &Shared, cat: &str) -> Reply {
    let core = &mut *lock(&shared.core);
    match core.cattain_thread(cat) {
        Ok((task, cat, made)) => {
            if let Some(revision) = made {
                shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskCreated { task: task.clone() } });
                shared.broadcast(&ServerMessage::Event { revision, change: Change::CatUpdated { cat } });
            }
            Reply::Task { task }
        }
        Err(e) => refused(e),
    }
}

/// `get_cattain_file`: the file as it is on disk now.
pub fn get(shared: &Shared, cat: &str, name: &str) -> Reply {
    let found = lock(&shared.core).cattain_file(cat, name);
    match found {
        Ok((file, changed)) => {
            tell(shared, changed);
            Reply::CattainFile { file }
        }
        Err(e) => refused(e),
    }
}

/// `save_cattain_file` and `restore_cattain_file`: the file as it is now, to the asker and to every screen.
pub fn change(shared: &Shared, cat: &str, name: &str, text: Option<&str>) -> Reply {
    let core = &mut *lock(&shared.core);
    let before = core.store.revision().unwrap_or(0);
    let done = match text {
        Some(t) => core.save_cattain_file(cat, name, t),
        None => core.restore_cattain_file(cat, name),
    };
    match done {
        Ok((file, revision)) => {
            if revision > before {
                shared.broadcast(&ServerMessage::Event { revision, change: Change::CattainFileChanged { file: file.clone() } });
            }
            Reply::CattainFile { file }
        }
        Err(e) => refused(e),
    }
}

/// `apply_cattain_proposal` (`apply`) and `discard_cattain_proposal`: the file as it is now, to the asker and to every screen (Needs you
/// follows the file's change).
pub fn proposal(shared: &Shared, cat: &str, name: &str, apply: bool) -> Reply {
    let core = &mut *lock(&shared.core);
    let done = if apply { core.apply_cattain_proposal(cat, name) } else { core.discard_cattain_proposal(cat, name) };
    match done {
        Ok((file, revision)) => {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::CattainFileChanged { file: file.clone() } });
            Reply::CattainFile { file }
        }
        Err(e) => refused(e),
    }
}

// ---- Making one by asking (version 22) ----------------------------------------------------------------------------------------

fn answer(text: impl Into<String>, error: bool) -> serde_json::Value {
    serde_json::json!({"text": text.into(), "error": error})
}

/// A thread's agent may make Cattains: it is not a subagent, and the person did not keep them to making by hand.
pub fn may_make(core: &neko_core::Core, task: &neko_protocol::TaskId) -> bool {
    let thread = core.store.get_task(task).ok().flatten().is_some_and(|t| t.subagent.is_none());
    thread && !core.store.settings().is_ok_and(|s| s.cattains_by_hand)
}

/// The longest brief an agent may hand a Cattain it makes.
pub const MAX_BRIEF: usize = 16 * 1024;

/// Neko's `make_cattain` tool, from the run `run`: the Cattain is made (or one with that purpose is named), every screen hears it,
/// and the thread that asked gets its note. The words tell the agent its name and to tell the person. Asked again in the same run for
/// the same Cattain (its name, or its purpose when no name is given), it answers what it answered the first time and makes nothing
/// (docs/knowledge/cats.md). A `brief` seeds the Cattain's own thread with it, from the asking thread, and nothing runs until the
/// person presses Start.
pub fn make_tool(shared: &Shared, run: &crate::runs::McpRun, args: &serde_json::Value) -> serde_json::Value {
    let text = |k: &str| args[k].as_str();
    let Some(purpose) = text("purpose") else { return answer("make_cattain needs a purpose: a few words on what the Cattain looks after.", true) };
    let key = match text("name").map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => format!("make_cattain name {}", n.to_lowercase()),
        None => format!("make_cattain purpose {}", purpose.trim().trim_end_matches(['.', '!', '?']).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()),
    };
    if let Some((words, error)) = lock(&run.book).said_once.get(&key).cloned() {
        return answer(words, error);
    }
    let said = make_once(shared, run, args, purpose);
    if let (Some(words), Some(error)) = (said["text"].as_str(), said["error"].as_bool()) {
        let mut b = lock(&run.book);
        b.said_once.insert(key, (words.to_owned(), error));
        // The same Cattain asked for by its name answers the same too.
        if !error
            && let Some(name) = made_name(words)
        {
            b.said_once.entry(format!("make_cattain name {}", name.to_lowercase())).or_insert((words.to_owned(), error));
        }
    }
    said
}

/// The name a `make_cattain` answer gave ("Made a Cattain: yuzu (…", "yuzu already looks after this …").
fn made_name(words: &str) -> Option<&str> {
    words.strip_prefix("Made a Cattain: ").and_then(|r| r.split(" (").next()).or_else(|| words.split(" already looks after this").next().filter(|n| n.len() < words.len()))
}

fn make_once(shared: &Shared, run: &crate::runs::McpRun, args: &serde_json::Value, purpose: &str) -> serde_json::Value {
    let text = |k: &str| args[k].as_str();
    let brief = text("brief").map(str::trim).filter(|b| !b.is_empty());
    if brief.is_some_and(|b| b.len() > MAX_BRIEF) {
        return answer(format!("A brief can be at most {} KB. Make it shorter.", MAX_BRIEF / 1024), true);
    }
    let ask = neko_core::cats::MakeAsk { name: text("name"), purpose, project: text("project"), rules: text("rules") };
    let made = {
        let core = &mut *lock(&shared.core);
        if core.store.get_task(&run.task).ok().flatten().is_some_and(|t| t.subagent.is_some()) {
            return answer("Only a thread's own agent can make a Cattain, not a subagent. Say in your report that one is needed.", true);
        }
        if !may_make(core, &run.task) {
            return answer("The person makes Cattains by hand only (Settings ▸ Cattains). Tell them which one would help and why.", true);
        }
        core.make_cattain(&run.task, &ask)
    };
    match made {
        Ok(neko_core::cats::Made::Reused(cat)) => {
            let briefed = brief.is_some_and(|b| seed_brief(shared, run, &cat.id, b));
            answer(
                format!(
                    "{} already looks after this ({}), so no Cattain was made.{} Tell the person to write to {} in its own thread in Neko.",
                    cat.name,
                    cat.purpose.clone().unwrap_or_default(),
                    if briefed { " Your brief is in its own thread; it starts when the person presses Start." } else { "" },
                    cat.name
                ),
                false,
            )
        }
        Ok(neko_core::cats::Made::New { cat, revision, rules: (file, file_rev) }) => {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::CatAdded { cat: cat.clone() } });
            shared.broadcast(&ServerMessage::Event { revision: file_rev, change: Change::CattainFileChanged { file } });
            {
                let mut b = lock(&run.book);
                let mut core = lock(&shared.core);
                let now = core.now();
                if let Ok(outs) = b.cattain_note(&mut core, &cat, now) {
                    crate::runs::push(shared, &run.task, outs, run.control.as_ref());
                }
            }
            let project = cat.workspace.as_deref().and_then(|w| lock(&shared.core).store.get_workspace(w).ok().flatten()).map(|w| format!(" in the project {}", w.name)).unwrap_or_default();
            let briefed = brief.is_some_and(|b| seed_brief(shared, run, &cat.id, b));
            answer(
                format!(
                    "Made a Cattain: {} ({}){project}. Address it as {}. The person sees it in Neko (Settings ▸ Cattains, Search) and talks to it in its own thread; {} Tell the person you made {} and what it is for.",
                    cat.name,
                    cat.purpose.clone().unwrap_or_default(),
                    cat.name,
                    if briefed { "your brief is there, and it starts on it when the person presses Start." } else { "it has no work until they write to it there." },
                    cat.name
                ),
                false,
            )
        }
        Err(e) => answer(e.to_string(), true),
    }
}

/// Seeds a Cattain's own thread with the brief the agent of `run`'s thread wrote: one part, "From the agent in “<thread>”", and no run.
/// Every screen hears the thread and the part. Whether it was seeded.
fn seed_brief(shared: &Shared, run: &crate::runs::McpRun, cat: &str, brief: &str) -> bool {
    let mut core = lock(&shared.core);
    let from = core.store.get_task(&run.task).ok().flatten().map(|t| t.title).unwrap_or_default();
    let Ok((thread, cat, made)) = core.cattain_thread(cat) else { return false };
    if let Some(rev) = made {
        shared.broadcast(&ServerMessage::Event { revision: rev, change: Change::TaskCreated { task: thread.clone() } });
        shared.broadcast(&ServerMessage::Event { revision: rev, change: Change::CatUpdated { cat } });
    }
    let now = core.now();
    let Ok(seq) = core.store.next_part_seq(&thread.id) else { return false };
    let part = neko_protocol::Part {
        id: neko_protocol::PartId(core.new_id("part")),
        task: thread.id.clone(),
        run: None,
        seq,
        at_ms: now,
        ended_ms: Some(now),
        body: neko_protocol::PartBody::Brief { from: run.task.clone(), thread: from, text: brief.to_owned() },
    };
    let Ok(rev) = core.store.insert_part(&part, now) else { return false };
    shared.broadcast(&ServerMessage::Event { revision: rev, change: Change::PartChanged { part } });
    true
}

/// Start, on a thread that opens on a brief: its first run is told the brief (the part already shows it, so no words of the person's
/// are written). Refused once the thread has run, or with no brief.
pub fn start_brief(shared: &std::sync::Arc<Shared>, task: &neko_protocol::TaskId) -> Reply {
    let (t, brief, ran) = {
        let core = lock(&shared.core);
        let Ok(Some(t)) = core.store.get_task(task) else { return Reply::error(neko_protocol::ErrorCode::NotFound, "There is no such thread.") };
        let parts = core.store.parts_of(task).unwrap_or_default();
        let brief = parts.iter().rev().find_map(|p| match &p.body {
            neko_protocol::PartBody::Brief { text, thread, .. } => Some(format!("A brief from the agent in the thread “{thread}”, which made you:\n\n{text}")),
            _ => None,
        });
        let ran = !core.store.runs_of(task).unwrap_or_default().is_empty();
        (t, brief, ran)
    };
    let Some(brief) = brief else { return Reply::error(neko_protocol::ErrorCode::Refused, "This thread has no brief to start.") };
    if ran {
        return Reply::error(neko_protocol::ErrorCode::Refused, "This thread has started already. Write to it instead.");
    }
    match crate::runs::start_shown(shared, t, brief) {
        Ok(run) => Reply::Sent { fate: neko_protocol::SendFate::Started { run } },
        Err(r) => r,
    }
}

/// Neko's `list_cattains` tool: the Cattains at work, in words. Read-only.
pub fn list_tool(shared: &Shared, run: &crate::runs::McpRun) -> serde_json::Value {
    let core = lock(&shared.core);
    if core.store.get_task(&run.task).ok().flatten().is_some_and(|t| t.subagent.is_some()) {
        return answer("Only a thread's own agent looks after Cattains, not a subagent.", true);
    }
    match core.cattains_text() {
        Ok(t) => answer(t, false),
        Err(e) => answer(format!("Neko could not list the Cattains: {e}"), true),
    }
}

/// `undo_make_cattain`: the toast's Undo. Every screen hears the cat, retired.
pub fn undo_make(shared: &Shared, cat: &str) -> Reply {
    let done = lock(&shared.core).undo_make_cattain(cat);
    match done {
        Ok((cat, revision)) => {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::CatUpdated { cat: cat.clone() } });
            Reply::Cat { cat }
        }
        Err(e) => refused(e),
    }
}
