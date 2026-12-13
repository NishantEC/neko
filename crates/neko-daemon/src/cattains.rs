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

// ---- A cat suggested by an agent (protocol 56) ----------------------------------------------------------------------------------

fn answer(text: impl Into<String>, error: bool) -> serde_json::Value {
    serde_json::json!({"text": text.into(), "error": error})
}

/// The longest brief an agent may hand a Cattain it suggests.
pub const MAX_BRIEF: usize = 16 * 1024;

/// Neko's `make_cattain` tool, from the run `run`: it makes no cat. The thread shows a card, "Claude suggests a cat: yuzu · iOS work",
/// with Make cat and Not now, and Needs you lists it (low priority). The words tell the agent the person was asked; how they answer
/// reaches it at its next run (`news`), and asked again it says where the suggestion stands. Asked again in the same run for the same
/// cat (its name, or its purpose when no name is given), it answers what it answered the first time (docs/knowledge/cats.md).
pub fn make_tool(shared: &Shared, run: &crate::runs::McpRun, args: &serde_json::Value) -> serde_json::Value {
    let text = |k: &str| args[k].as_str();
    let Some(purpose) = text("purpose") else { return answer("make_cattain needs a purpose: a few words on what the cat looks after.", true) };
    let key = match text("name").map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => format!("make_cattain name {}", n.to_lowercase()),
        None => format!("make_cattain purpose {}", purpose.trim().trim_end_matches(['.', '!', '?']).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()),
    };
    if let Some((words, error)) = lock(&run.book).said_once.get(&key).cloned() {
        return answer(words, error);
    }
    let said = suggest_once(shared, run, args, purpose);
    if let (Some(words), Some(error)) = (said["text"].as_str(), said["error"].as_bool()) {
        let mut b = lock(&run.book);
        b.said_once.insert(key, (words.to_owned(), error));
        // The same cat asked for by its name answers the same too.
        if !error
            && let Some(name) = suggested_name(words)
        {
            b.said_once.entry(format!("make_cattain name {}", name.to_lowercase())).or_insert((words.to_owned(), error));
        }
    }
    said
}

/// The name a `make_cattain` answer gave ("Suggested a cat: yuzu (…", "yuzu already looks after this …").
fn suggested_name(words: &str) -> Option<&str> {
    words.strip_prefix("Suggested a cat: ").and_then(|r| r.split(" (").next()).or_else(|| words.split(" already looks after this").next().filter(|n| n.len() < words.len()))
}

/// The cards of a thread in which a cat was suggested, newest first.
fn suggestions_of(shared: &Shared, task: &neko_protocol::TaskId) -> Vec<neko_protocol::Part> {
    let mut all: Vec<_> = lock(&shared.core).store.parts_of(task).unwrap_or_default().into_iter().filter(|p| matches!(p.body, neko_protocol::PartBody::CatSuggestion { .. })).collect();
    all.reverse();
    all
}

fn suggest_once(shared: &Shared, run: &crate::runs::McpRun, args: &serde_json::Value, purpose: &str) -> serde_json::Value {
    use neko_protocol::PartBody;
    use neko_protocol::cats::SuggestState;
    let text = |k: &str| args[k].as_str();
    let brief = text("brief").map(str::trim).filter(|b| !b.is_empty());
    if brief.is_some_and(|b| b.len() > MAX_BRIEF) {
        return answer(format!("A brief can be at most {} KB. Make it shorter.", MAX_BRIEF / 1024), true);
    }
    let ask = neko_core::cats::MakeAsk { name: text("name"), purpose, project: text("project"), rules: text("rules") };
    let plan = {
        let core = &mut *lock(&shared.core);
        if core.store.get_task(&run.task).ok().flatten().is_some_and(|t| t.subagent.is_some()) {
            return answer("Only a thread's own agent can suggest a cat, not a kitten. Say in your report that one would help.", true);
        }
        match core.plan_cat(&run.task, &ask) {
            Ok(p) => p,
            Err(e) => return answer(e.to_string(), true),
        }
    };
    let plan = match plan {
        neko_core::cats::Planned::Reused(cat) => {
            return answer(format!("{} already looks after this ({}), so nothing was suggested. Tell the person to write to {} in its own thread in Neko.", cat.name, cat.purpose.clone().unwrap_or_default(), cat.name), false);
        }
        neko_core::cats::Planned::New(p) => p,
    };
    // This thread was asked already: say where it stands, make no second card.
    for part in suggestions_of(shared, &run.task) {
        let PartBody::CatSuggestion { name, purpose: asked_for, state, .. } = &part.body else { continue };
        if !(name.eq_ignore_ascii_case(&plan.name) || neko_core::cats::same_purpose(asked_for, &plan.purpose)) {
            continue;
        }
        match state {
            SuggestState::Waiting => return answer(format!("Suggested a cat: {name} ({asked_for}). The person was asked already and has not answered. Carry on; Neko tells you how they answer."), false),
            SuggestState::Made { cat } => {
                let now = lock(&shared.core).store.get_cat(cat).ok().flatten().map_or_else(|| name.clone(), |c| c.name);
                return answer(format!("The person made the cat you suggested: {now} ({asked_for}). It has its own thread in Neko."), false);
            }
            SuggestState::NotNow => {}
        }
    }
    let project_name = plan.workspace.as_deref().and_then(|w| lock(&shared.core).store.get_workspace(w).ok().flatten()).map(|w| w.name);
    let body = PartBody::CatSuggestion {
        name: plan.name.clone(),
        purpose: plan.purpose.clone(),
        project: plan.workspace.clone(),
        project_name: project_name.clone(),
        rules: text("rules").map(str::trim).filter(|r| !r.is_empty()).map(str::to_owned),
        brief: brief.map(str::to_owned),
        state: SuggestState::Waiting,
        told: false,
    };
    {
        let mut b = lock(&run.book);
        let mut core = lock(&shared.core);
        let now = core.now();
        match b.cat_suggestion(&mut core, body, now) {
            Ok((_, outs)) => crate::runs::push(shared, &run.task, outs, run.control.as_ref()),
            Err(e) => return answer(format!("Neko could not write the suggestion: {e}"), true),
        }
    }
    shared.needs_changed();
    let project = project_name.map(|n| format!(" in the project {n}")).unwrap_or_default();
    answer(
        format!(
            "Suggested a cat: {} ({}){project}. Neko made nothing: the person was asked, and sees a card in this thread with Make cat and Not now. Do not wait for the answer: carry on, and Neko tells you how they answered. Tell the person you suggested {} and what it would be for.",
            plan.name, plan.purpose, plan.name
        ),
        false,
    )
}

/// What the agent of `task` has not been told yet about the cats it suggested: how the person answered, in a line each. Each is told
/// once (the card is marked), before the person's words of the run that starts now.
pub fn news(shared: &Shared, task: &Task) -> Option<String> {
    use neko_protocol::PartBody;
    use neko_protocol::cats::SuggestState;
    if task.subagent.is_some() {
        return None;
    }
    let mut lines = Vec::new();
    for mut part in suggestions_of(shared, &task.id).into_iter().rev() {
        let PartBody::CatSuggestion { name, purpose, state, told: false, .. } = part.body.clone() else { continue };
        let line = match &state {
            SuggestState::Waiting => continue,
            SuggestState::Made { cat } => {
                let now = lock(&shared.core).store.get_cat(cat).ok().flatten().map_or(name.clone(), |c| c.name);
                format!("Neko: the person made the cat you suggested, {now} ({purpose}). It has its own thread in Neko, and it starts on your brief when the person presses Start there.")
            }
            SuggestState::NotNow => format!("Neko: the person said Not now to the cat you suggested, {name} ({purpose}). Do not suggest it again unless they ask."),
        };
        lines.push(line);
        if let PartBody::CatSuggestion { told, .. } = &mut part.body {
            *told = true;
        }
        let mut core = lock(&shared.core);
        let now = core.now();
        if let Ok(revision) = core.store.update_part(&part, now) {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::PartChanged { part } });
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// `answer_cat_suggestion`: the person's press on the card. Make cat makes the cat as it was suggested (every screen hears it, and its
/// brief opens its own thread, from the asking one); Not now closes the card. Either way the card changes in place and the agent is
/// told at its next run. Refused when the card was answered already or the cat cannot be made (the card stays as it was).
pub fn answer_suggestion(shared: &Shared, task: &neko_protocol::TaskId, part: &neko_protocol::PartId, make: bool) -> Reply {
    use neko_protocol::PartBody;
    use neko_protocol::cats::SuggestState;
    let Some(card) = lock(&shared.core).store.parts_of(task).unwrap_or_default().into_iter().find(|p| &p.id == part) else { return Reply::error(ErrorCode::NotFound, "There is no such card.") };
    let PartBody::CatSuggestion { name, purpose, project, rules, brief, state, .. } = card.body.clone() else { return Reply::error(ErrorCode::Refused, "That is not a suggestion of a cat.") };
    if state != SuggestState::Waiting {
        return Reply::error(ErrorCode::Refused, "This suggestion was answered already.");
    }
    let new_state = if make {
        let ask = neko_core::cats::MakeAsk { name: Some(&name), purpose: &purpose, project: project.as_deref(), rules: rules.as_deref() };
        let made = lock(&shared.core).make_cattain(task, &ask);
        match made {
            Ok(neko_core::cats::Made::Reused(cat)) => SuggestState::Made { cat: cat.id },
            Ok(neko_core::cats::Made::New { cat, revision, rules: (file, file_rev) }) => {
                shared.broadcast(&ServerMessage::Event { revision, change: Change::CatAdded { cat: cat.clone() } });
                shared.broadcast(&ServerMessage::Event { revision: file_rev, change: Change::CattainFileChanged { file } });
                if let Some(b) = brief.as_deref() {
                    seed_brief(shared, task, &cat.id, b);
                }
                SuggestState::Made { cat: cat.id }
            }
            Err(e) => return refused(e),
        }
    } else {
        SuggestState::NotNow
    };
    let mut part = card;
    if let PartBody::CatSuggestion { state, .. } = &mut part.body {
        *state = new_state;
    }
    {
        let mut core = lock(&shared.core);
        let now = core.now();
        part.ended_ms = Some(now);
        if let Ok(revision) = core.store.update_part(&part, now) {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::PartChanged { part } });
        }
    }
    shared.needs_changed();
    Reply::Ok
}

/// Seeds a Cattain's own thread with the brief the agent of thread `from` wrote: one part, "From the agent in “<thread>”", and no run.
/// Every screen hears the thread and the part. Whether it was seeded.
fn seed_brief(shared: &Shared, from_task: &neko_protocol::TaskId, cat: &str, brief: &str) -> bool {
    let mut core = lock(&shared.core);
    let from = core.store.get_task(from_task).ok().flatten().map(|t| t.title).unwrap_or_default();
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
        body: neko_protocol::PartBody::Brief { from: from_task.clone(), thread: from, text: brief.to_owned() },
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
        return answer("Only a thread's own agent looks after cats, not a kitten.", true);
    }
    match core.cattains_text() {
        Ok(t) => answer(t, false),
        Err(e) => answer(format!("Neko could not list the cats: {e}"), true),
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
