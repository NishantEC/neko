//! The Task view (docs/knowledge/app-shell.md, "The Task view"): the conversation with the agent, and the composer under it.
//!
//! The answer is the page: the agent's words sit on it with no bubble. Thinking and tool calls are quiet single lines that fold.
//! While a run works its steps show as they happen; once it ends they fold behind one "Worked for 2m 14s" line and its final
//! answer stays open. A run card shows only when the run changed files, has a branch or failed. Everything shares one reading
//! column: one left edge and one width. Nothing about money shows until the person opens the context ring in the composer.
//! Colour is for state only.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use neko_protocol::{Part, PartBody, PermissionState, Pricing, Run, RunId, RunStatus, Task, Tone as NoticeTone, ToolState};
use rune::{El, Tx, col, el, row, text};
use rune_ui_style::weight;

use crate::state::{App, Book};
use crate::turn;
use crate::ui::agent::{FoldLine, PressTx, elapsed, icon_button, mono};
use crate::ui::base::{Theme, glyph};
use crate::ui::context::{Context, Usage as Meter};
use crate::ui::conversation::Conversation;
use crate::ui::icons;
use crate::ui::message::{BLOCK_GAP, Message};
use crate::ui::prompt_input::{Phase, PromptInput};
use crate::ui::response::Response;
use crate::view::{COLUMN, MEASURE};
use neko_protocol::undo::{self, Offer};

/// The context window assumed when the CLI did not report one.
pub const ASSUMED_WINDOW: u64 = 200_000;

/// The longest a step's line is, in characters, before its middle is cut (its whole text is in the fold).
const LINE_CHARS: usize = 72;

/// A copy button for `words`.
fn copy(t: &Theme, key: &str, words: String) -> El {
    let press: PressTx<App> = Rc::new(move |_: &mut App, tx: &mut Tx| tx.copy(words.clone()));
    icon_button(t, &format!("copy-{key}"), "Copy", &icons::COPY, None, false, Some(press))
}

/// The agent's words as Markdown on the page: rune-ui's `Response` at the prose measure, selectable once whole. Interim words
/// (`muted`) are in the second ink, quieter than the answer. Only a run's final answer (`last`) has a copy button, right under it,
/// shown while the pointer is on the answer or focus is in it.
fn answer(t: &Theme, key: &str, words: &str, streaming: bool, last: bool, muted: bool, fork: Option<(neko_protocol::TaskId, Option<RunId>)>) -> El {
    let body = Response::new(format!("{key}-answer"), words).streaming(streaming).selectable(!streaming).muted(muted).column(MEASURE).build(t);
    if last && !streaming {
        let extra = fork.map(|(task, run)| crate::side_view::fork_button(t, key, &task, run));
        return col().key(key.to_owned()).w_full().child(turn::hover_with(t, key, words, MEASURE, body, extra));
    }
    body
}

/// Words of an earlier turn as Markdown, dimmed (a fork's "Carried from" card): the same renderer as an answer, without a copy button.
pub fn carried_prose(t: &Theme, key: &str, words: &str) -> El {
    Response::new(format!("{key}-answer"), words).selectable(true).muted(true).column(MEASURE).build(t)
}

/// `s` with its middle cut to fit `max` characters.
pub fn cut_middle(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        return s.to_owned();
    }
    let keep = max.saturating_sub(1);
    let head = keep.div_ceil(2);
    let tail = keep - head;
    format!("{}…{}", chars[..head].iter().collect::<String>(), chars[chars.len() - tail..].iter().collect::<String>())
}

/// A path as a person reads it: relative inside the task's folder, `~/…` under their home, else whole.
pub fn show_path(path: &str, workdir: &str, home: Option<&str>) -> String {
    // One rule for the daemon and the app, `/private/tmp` and `/tmp` being one folder (neko_protocol::paths).
    neko_protocol::paths::show(path, workdir, home)
}

/// One line for a command: its lines joined, spaces collapsed.
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a step did, in a short human phrase: a shell step is its command; other tools read as words ("Read src/app.rs",
/// "Edited notes.md", "Searched for “Settings”").
pub fn phrase(name: &str, summary: &str, input: &str, running: bool, workdir: &str, home: Option<&str>) -> String {
    cut_middle(&phrase_whole(name, summary, input, running, workdir, home), LINE_CHARS)
}

/// [`phrase`] whole, not cut to a line: what a step is named for assistive technology (a name is read, never drawn cut).
pub fn phrase_whole(name: &str, summary: &str, input: &str, running: bool, workdir: &str, home: Option<&str>) -> String {
    let path = || show_path(summary, workdir, home);
    let tense = |now: &str, done: &str| if running { now.to_owned() } else { done.to_owned() };
    let words = match name {
        "Bash" => one_line(if input.trim().is_empty() { summary } else { input }),
        "Read" | "NotebookRead" => format!("{} {}", tense("Reading", "Read"), path()),
        "Edit" | "MultiEdit" | "NotebookEdit" => format!("{} {}", tense("Editing", "Edited"), path()),
        "Write" => format!("{} {}", tense("Writing", "Wrote"), path()),
        "Grep" => format!("{} “{summary}”", tense("Searching for", "Searched for")),
        "Glob" => format!("{} {summary}", tense("Finding", "Found")),
        "LS" => format!("{} {}", tense("Listing", "Listed"), path()),
        "WebFetch" => format!("{} {summary}", tense("Fetching", "Fetched")),
        "WebSearch" => format!("{} “{summary}”", tense("Searching the web for", "Searched the web for")),
        "Task" | "Agent" => format!("{} {summary}", tense("Asking a helper:", "Asked a helper:")),
        "TodoWrite" => tense("Updating the plan", "Updated the plan"),
        other => {
            // An MCP tool (a plugin's) reads as its server's name and its own: `mcp__acme-docs__find_issue` is "acme-docs · find issue".
            let named = match neko_protocol::plugins::mcp_tool(other) {
                Some((server, tool)) => format!("{server} · {}", tool.replace('_', " ")),
                None => other.to_owned(),
            };
            format!("{named} {summary}").trim().to_owned()
        }
    };
    words.trim().to_owned()
}

/// Neko's own tools in a person's words: "Started Kitten 1 \u{b7} Check links", "Asked about kittens", "Stopped Kitten 2". None for
/// any other tool (and for a Neko tool this app has no words for).
fn neko_phrase(name: &str, summary: &str, input: &str, output: Option<&str>, running: bool) -> Option<String> {
    // Claude Code's own person-facing tools, in words: what was asked, then what the person did.
    match name {
        "AskUserQuestion" => {
            let v: serde_json::Value = serde_json::from_str(input).unwrap_or_default();
            let qs = v["questions"].as_array().cloned().unwrap_or_default();
            let asked = match qs.len() {
                0 | 1 => match qs.first().and_then(|q| q["question"].as_str()).map(|q| q.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|q| !q.is_empty()) {
                    Some(q) => format!("Asked you \u{b7} {q}"),
                    None => "Asked you a question".to_owned(),
                },
                n => format!("Asked you {n} questions"),
            };
            let out = output.unwrap_or("");
            return Some(if running {
                asked
            } else if out.starts_with("User has answered") || out.contains("\"=\"") {
                // Claude Code's own answer reads `"question"="answer"`; the fake CLI's has no words to show.
                let given: Vec<String> = out.split("\"=\"").skip(1).filter_map(|r| r.split('"').next()).map(str::to_owned).collect();
                if given.is_empty() { "You answered".to_owned() } else { format!("You answered: {}", given.join(", ")) }
            } else {
                "You did not answer".to_owned()
            });
        }
        "ExitPlanMode" => {
            let out = output.unwrap_or("");
            return Some(if running {
                "Asked you to approve a plan".to_owned()
            } else if out.starts_with("User has answered") || out.to_lowercase().contains("approved") {
                "You approved the plan".to_owned()
            } else {
                "You sent the plan back".to_owned()
            });
        }
        _ => {}
    }
    let tool = name.strip_prefix("mcp__neko__")?;
    let v: serde_json::Value = serde_json::from_str(input).unwrap_or_default();
    // The input may have been cut for the fold, so the summary the daemon made stands in.
    let title = v["title"].as_str().map(str::to_owned).unwrap_or_else(|| if tool == "start_subagent" { summary.to_owned() } else { String::new() });
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let id = v["id"].as_str().map(str::to_owned).unwrap_or_else(|| summary.to_owned());
    let id = id.trim().trim_start_matches("Subagent").trim_start_matches("Kitten").trim().to_owned();
    let with = |head: String| if title.is_empty() { head } else { format!("{head} \u{b7} {title}") };
    Some(match tool {
        "start_subagent" => {
            let draft = v["draft"].as_bool().unwrap_or(false);
            // The number the answer gave it ("Kitten 1 (...) is started"; an older answer said "Subagent 1").
            let number = output.and_then(|o| o.strip_prefix("Kitten ").or_else(|| o.strip_prefix("Subagent "))).and_then(|r| r.split_whitespace().next()).filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '.')).map(str::to_owned);
            match (running, number) {
                (true, _) => with(if draft { "Saving a kitten as a draft" } else { "Starting a kitten" }.to_owned()),
                (false, Some(n)) if draft => with(format!("Saved Kitten {n} as a draft")),
                (false, Some(n)) => with(format!("Started Kitten {n}")),
                (false, None) if output.is_some_and(|o| !o.is_empty()) => with("Could not start a kitten".to_owned()),
                (false, None) => with(if draft { "Saved a kitten as a draft" } else { "Started a kitten" }.to_owned()),
            }
        }
        "start_drafts" => if running { "Starting the drafts" } else { "Started the drafts" }.to_owned(),
        "subagents" if !id.is_empty() => if running { format!("Reading Kitten {id}'s report") } else { format!("Read Kitten {id}'s report") },
        "subagents" => if running { "Asking about kittens" } else { "Asked about kittens" }.to_owned(),
        "stop_subagent" if !id.is_empty() => if running { format!("Stopping Kitten {id}") } else { format!("Stopped Kitten {id}") },
        "stop_subagent" => if running { "Stopping a kitten" } else { "Stopped a kitten" }.to_owned(),
        // Questions go up: what was asked, and an answer passed down.
        "message_subagent" if !id.is_empty() => if running { format!("Writing to Kitten {id}") } else { format!("Wrote to Kitten {id}") },
        "message_subagent" => if running { "Writing to a kitten" } else { "Wrote to a kitten" }.to_owned(),
        // A cat an agent suggested (docs/knowledge/cats.md, "Suggested by an agent"): its name from the answer. Older transcripts say it
        // made one.
        "make_cattain" => {
            let purpose = v["purpose"].as_str().map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|p| !p.is_empty()).unwrap_or_else(|| summary.to_owned());
            let about = |head: String| if purpose.is_empty() { head } else { format!("{head} \u{b7} {purpose}") };
            let out = output.unwrap_or("");
            if running {
                about("Suggesting a cat".to_owned())
            } else if let Some(name) = out.strip_prefix("Suggested a cat: ").and_then(|r| r.split(" (").next()).filter(|n| !n.is_empty()) {
                about(format!("Suggested {name}"))
            } else if let Some(name) = out.strip_prefix("Made a cat: ").or_else(|| out.strip_prefix("Made a Cattain: ")).and_then(|r| r.split(" (").next()).filter(|n| !n.is_empty()) {
                about(format!("Made {name}"))
            } else if let Some((name, _)) = out.split_once(" already looks after this") {
                about(format!("Found {name}"))
            } else if out.is_empty() {
                about("Suggested a cat".to_owned())
            } else {
                about("Could not suggest a cat".to_owned())
            }
        }
        "list_cattains" => if running { "Looking at the cats" } else { "Looked at the cats" }.to_owned(),
        // A Cattain's crew (docs/knowledge/cats.md, "The crew"): the thread by its title, from the input or the answer's first quote.
        "start_crew_thread" => match (running, output.filter(|o| !o.is_empty())) {
            (true, _) => with("Starting a thread in its clowder".to_owned()),
            (false, Some(o)) if !o.starts_with('"') => with("Could not start a thread in its clowder".to_owned()),
            (false, _) => with("Started a thread in its clowder".to_owned()),
        },
        "crew" | "message_crew" => {
            let named = output.and_then(|o| o.strip_prefix('"')).and_then(|r| r.split_once('"')).map(|(n, _)| n.to_owned()).filter(|n| !n.is_empty());
            // Every answer that sent the words says "your message"; a refusal does not.
            let sent = output.is_some_and(|o| o.contains("your message"));
            match (tool, running, named) {
                ("crew", true, _) => "Looking at the clowder".to_owned(),
                ("crew", false, Some(n)) => format!("Read {n}"),
                ("crew", false, None) => "Looked at the clowder".to_owned(),
                (_, true, _) => "Writing to a thread in its clowder".to_owned(),
                (_, false, Some(n)) if sent => format!("Wrote to {n}"),
                (_, false, Some(n)) => format!("Could not write to {n}"),
                (_, false, None) => "Could not write to a thread in its clowder".to_owned(),
            }
        }
        "ask_parent" | "ask_person" => {
            let q = v["question"].as_str().map(|q| q.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
            let whom = if tool == "ask_parent" { "Claude" } else { "you" };
            let head = match v["subagent"].as_str().filter(|n| !n.is_empty()) {
                Some(n) => format!("Passed Kitten {n}'s question to {whom}"),
                None => format!("Asked {whom}"),
            };
            if q.is_empty() { head } else { format!("{head} \u{b7} {q}") }
        }
        _ => return None,
    })
}

/// [`phrase`] for a tool part: Neko's own tools read as a person would say them, every other tool as [`phrase`] does.
pub fn step_phrase(name: &str, summary: &str, input: &str, output: Option<&str>, running: bool, workdir: &str, home: Option<&str>) -> String {
    match neko_phrase(name, summary, input, output, running) {
        Some(p) => cut_middle(p.trim(), LINE_CHARS),
        None => phrase(name, summary, input, running, workdir, home),
    }
}

/// [`step_phrase`] whole, not cut to a line (a step's name).
pub fn step_phrase_whole(name: &str, summary: &str, input: &str, output: Option<&str>, running: bool, workdir: &str, home: Option<&str>) -> String {
    match neko_phrase(name, summary, input, output, running) {
        Some(p) => p.trim().to_owned(),
        None => phrase_whole(name, summary, input, running, workdir, home),
    }
}

/// A notice: what happened, and what to do next.
fn notice(t: &Theme, p: &Part) -> Option<El> {
    let PartBody::Notice { tone, text: words, next, .. } = &p.body else { return None };
    let (icon, ink) = match tone {
        NoticeTone::Error => (&icons::CIRCLE_X, t.c.danger.fg),
        NoticeTone::Warning => (&icons::WARNING, t.c.warning.fg),
        NoticeTone::Info => (&icons::INFO, t.ink_faint()),
    };
    // An imported thread's mark keeps the import day out of sight: it is the tooltip and the accessible description.
    let imported = words.starts_with("Imported from Claude Code");
    let label = match next {
        Some(n) if !imported => format!("{words} {n}"),
        _ => words.clone(),
    };
    let mut lines = col().gap(t.space.at(1.0)).min_w(0.0).shrink().child(text(words.clone()).font(weight(t.ty.base, t.ty.medium)).color(t.ink()).wrap().min_w(0.0).selectable(true));
    if let Some(n) = next.as_ref().filter(|_| !imported) {
        lines = lines.child(text(n.clone()).font(t.ty.base).color(t.ink_muted()).wrap().min_w(0.0).selectable(true));
    }
    // "Continued on Codex": the provider's own mark in place of the info sign (docs/knowledge/design.md, "Provider marks").
    let moved_to = words.strip_prefix("Continued on ").and_then(crate::provider_mark::runtime_named);
    let lead = match moved_to {
        Some(r) => crate::provider_mark::mark(t, r, t.control.icon).key(kk(format!("notice-{}-mark", p.seq))),
        None => glyph(icon, t.control.icon, ink),
    };
    let mut r = row()
        .key(kk(format!("notice-{}", p.seq)))
        .role("status")
        .label(label)
        .w_full()
        .gap(t.metrics.gap)
        .items_start()
        .child(row().size(t.control.icon, t.ty.base.line_height.max(t.control.icon)).center().child(lead))
        .child(lines);
    if let Some(d) = next.as_ref().filter(|_| imported) {
        r = r.description(d.clone()).help(d.clone());
    }
    Some(r)
}

/// The quiet line before a run whose cat's rules changed since the task's last run (docs/knowledge/cats.md).
fn rules_changed(t: &Theme, p: &Part) -> Option<El> {
    let PartBody::RulesChanged { name, file, .. } = &p.body else { return None };
    let words = match file {
        Some(f) => format!("{name}'s {} changed since the last run.", neko_protocol::cats::file_name(f)),
        None => format!("{name}'s rules changed since the last run."),
    };
    Some(
        row()
            .key(kk(format!("rules-changed-{}", p.seq)))
            .role("status")
            .label(words.clone())
            .w_full()
            .h(t.control.md)
            .gap(t.metrics.gap)
            .center_y()
            .child(row().size(t.control.icon, t.control.icon).center().child(glyph(&icons::INFO, t.control.icon, t.ink_faint())))
            .child(text(words).font(t.ty.sm).color(t.ink_muted()).a11y_hidden()),
    )
}

/// "From the round Docs check, due 09:00": a task a round made says so, with the round's name as a link to the Rounds page.
fn from_round(s: &App, t: &Theme, task: &Task) -> Option<El> {
    let r = task.round.as_ref()?;
    let said = match r.due_ms {
        Some(due) => format!("From the schedule {}, due {}", r.name, crate::rounds::when_at(due, s.now_ms, &*s.zone())),
        None => format!("From the schedule {}, run by hand", r.name),
    };
    let mut line = row().key("task-round").role("note").label(said.clone()).w_full().gap(t.space.at(2.0)).center_y().min_w(0.0);
    line = line.child(glyph(&crate::icons::ROUNDS, t.control.icon_sm, t.ink_faint()).a11y_hidden());
    line = line.child(text(said.clone()).font(t.ty.sm).color(t.ink_muted()).truncate().min_w(0.0).shrink().a11y_hidden());
    if s.round(&r.id).is_some() {
        line = line.child(crate::ui::button::Button::new("task-round-open", "Open schedule").variant(rune_ui_style::ButtonVariant::Link).size(rune_ui_style::Size::Sm).on_press(|s: &mut App| s.open_rounds()).build(t));
    }
    Some(line)
}

/// "Commit…" on the card of the newest run, when the thread has changes that are not committed (docs/knowledge/commit.md): one place
/// on the conversation, beside the newest card's Undo, so no older card offers it.
fn commit_here(s: &App, t: &Theme, book: &Book, r: &Run) -> Option<El> {
    (book.runs.last().is_some_and(|last| last.id == r.id)).then(|| crate::ship_view::commit_button(s, t, &r.task, &format!("run-{}-commit", r.id.0), rune_ui_style::ButtonVariant::Ghost)).flatten()
}

/// What a run itself changed: between its checkpoints when it has them, else what its branch changed (from before undo).
fn own_changes(r: &Run) -> Option<neko_protocol::Changes> {
    // A run that only committed has a line of its own: the commit it made.
    let committed = r.undo.as_ref().is_some_and(|u| u.ready() && u.committed);
    match &r.undo {
        Some(u) if u.ready() => u.changes.or(committed.then(neko_protocol::Changes::default)),
        _ => r.changes,
    }
    .filter(|c| c.all_files() > 0 || committed)
}

/// What the transcript is made of, in order.
enum Block<'a> {
    Person(&'a Part),
    Run(&'a Run, Vec<&'a Part>),
    Loose(&'a Part),
}

fn blocks<'a>(book: &'a Book) -> Vec<Block<'a>> {
    let mut out: Vec<Block<'a>> = Vec::new();
    // Words the person steered into a run while it worked (stored with no run, at a time the run was going, and moved by the daemon to
    // where the agent read them) stay in that run's block, where they fell: the run draws them at that point (`run_block`). Steered
    // words that came before the run said anything wait for its block.
    let mut held: Vec<&'a Part> = Vec::new();
    // Runs by id, once: a part finds its run without a search of all of them.
    let by_id: HashMap<&RunId, &'a Run> = book.runs.iter().map(|r| (&r.id, r)).collect();
    let within = |p: &Part| book.runs.iter().find(|r| r.started_ms <= p.at_ms && r.ended_ms.is_none_or(|e| p.at_ms <= e)).map(|r| r.id.clone());
    for p in &book.parts {
        // The link between a message and its edit is a record, never drawn (`edit.rs`).
        if let PartBody::Edited { .. } = p.body {
            continue;
        }
        if let PartBody::Person { .. } = p.body {
            match (p.run.is_none().then(|| within(p)).flatten(), out.last_mut()) {
                (Some(run), Some(Block::Run(r, parts))) if r.id == run => parts.push(p),
                (Some(_), _) => held.push(p),
                (None, _) => {
                    out.extend(held.drain(..).map(Block::Person));
                    out.push(Block::Person(p));
                }
            }
            continue;
        }
        let same_run = matches!((out.last(), p.run.as_ref()), (Some(Block::Run(r, _)), Some(id)) if &r.id == id);
        if !same_run {
            out.extend(held.drain(..).map(Block::Person));
        }
        // The rules line and the note that a report woke the thread stand before their run, outside its fold.
        if let PartBody::RulesChanged { .. } | PartBody::Wake { .. } | PartBody::CrewWake { .. } | PartBody::EventWake { .. } = p.body {
            // A note stored after its run had already said something (the agent reads the wake a moment after it starts) still stands
            // before that run: the run stays one block, so its change line and its commit are drawn once.
            match out.last() {
                Some(Block::Run(..)) if same_run => {
                    let at = out.len() - 1;
                    out.insert(at, Block::Loose(p));
                }
                _ => out.push(Block::Loose(p)),
            }
            continue;
        }
        // The Proof card stands after the run it checked, under the work and its change line, not above them.
        if let PartBody::Checks { .. } = p.body {
            out.push(Block::Loose(p));
            continue;
        }
        let Some(run) = p.run.as_ref().and_then(|id| by_id.get(id).copied()) else {
            out.push(Block::Loose(p));
            continue;
        };
        match out.last_mut() {
            Some(Block::Run(r, parts)) if r.id == run.id => parts.push(p),
            _ => out.push(Block::Run(run, vec![p])),
        }
    }
    out.extend(held.drain(..).map(Block::Person));
    // A run that has said nothing yet still shows (working, or its line).
    let mut shown: HashSet<&RunId> = out.iter().filter_map(|b| if let Block::Run(x, _) = b { Some(&x.id) } else { None }).collect();
    for r in &book.runs {
        if shown.insert(&r.id) {
            let at = out.iter().position(|b| match b {
                Block::Person(p) | Block::Loose(p) => p.at_ms > r.started_ms,
                Block::Run(x, _) => x.started_ms > r.started_ms,
            });
            out.insert(at.unwrap_or(out.len()), Block::Run(r, Vec::new()));
        }
    }
    out
}

/// The blocks of an edited message's versions that are not the one in view are left out: each message that was edited shows one version at
/// a time (the newest, until the person steps back with "‹ ›"), its run beside it.
fn in_view<'a>(s: &App, task: &Task, book: &'a Book, all: Vec<Block<'a>>) -> Vec<Block<'a>> {
    let mut out_of_view: HashSet<RunId> = HashSet::new();
    for chain in neko_protocol::edits::chains(&book.parts) {
        let shown = s.version_shown(&task.id, &chain);
        out_of_view.extend(chain.iter().enumerate().filter(|(i, _)| *i != shown).map(|(_, r)| r.clone()));
    }
    if out_of_view.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|b| match b {
            Block::Person(p) | Block::Loose(p) => p.run.as_ref().is_none_or(|r| !out_of_view.contains(r)),
            Block::Run(r, _) => !out_of_view.contains(&r.id),
        })
        .collect()
}

/// A run's parts cut where the person's steered words fell: one piece before each, and the rest after the last.
fn pieces<'a>(parts: &[&'a Part], steered: &[&Part]) -> Vec<Vec<&'a Part>> {
    let mut out = vec![Vec::new()];
    let mut cuts = steered.iter().map(|p| p.seq).peekable();
    for p in parts {
        while cuts.peek().is_some_and(|&c| p.seq > c) {
            cuts.next();
            out.push(Vec::new());
        }
        if let Some(last) = out.last_mut() {
            last.push(*p);
        }
    }
    while cuts.next().is_some() {
        out.push(Vec::new());
    }
    out
}

/// Thinking and tool calls: the steps a finished run folds and counts.
fn quiet_line(p: &Part) -> bool {
    matches!(p.body, PartBody::Thinking { .. } | PartBody::Tool { .. })
}

/// Who did a run, in words. A thread's agent has no name or face (docs/knowledge/threads.md): `name` is empty, and what needs a
/// subject says "the agent". A subagent has its number.
pub struct Who {
    pub name: String,
}

impl Who {
    /// For a sentence's subject: "Claude", or the kitten's number.
    pub fn subject(&self) -> String {
        if self.name.is_empty() { "Claude".to_owned() } else { self.name.clone() }
    }
}

fn who(task: &Task) -> Who {
    Who { name: task.subagent_name().unwrap_or_default() }
}

/// One part as drawn in a run: a step, words on the way (`muted`, or the final answer when `last`), a request, a notice.
#[allow(clippy::too_many_arguments)]
fn part_el(s: &App, t: &Theme, book: &Book, r: &Run, w: &Who, p: &Part, streaming: bool, last: bool, muted: bool) -> Option<El> {
    let key = kk(format!("part-{}", p.seq));
    match &p.body {
        PartBody::Thinking { .. } => turn::thought(s, t, &key, p),
        PartBody::Tool { .. } => turn::step(s, t, &key, p, &r.workdir),
        // A request still waiting is the card above the composer (`pager.rs`); the transcript keeps the line of its answer.
        PartBody::Permission { permission } => book.permissions.get(permission).filter(|perm| perm.state != neko_protocol::PermissionState::Pending).map(|perm| turn::request(s, t, perm, &w.subject(), false)),
        PartBody::Agent { text: words, .. } if words.trim().is_empty() => None,
        PartBody::Agent { text: words, .. } => {
            // Fork from here, on a run that has ended: in a kitten's conversation the menu says it cannot be.
            let kitten = s.open_task().is_none_or(|t| t.subagent.is_some());
            let fork = s.open.clone().filter(|_| r.status != RunStatus::Running && !kk(String::new()).starts_with("pane-")).map(|id| (id, if kitten { None } else { Some(r.id.clone()) }));
            Some(answer(t, &key, words, streaming, last, muted, fork))
        }
        PartBody::Notice { .. } => crate::busy_card::card(s, t, book, p).or_else(|| notice(t, p)),
        PartBody::ToSubagent { .. } => crate::subagents_view::to_kitten_note(s, t, p, &w.subject()),
        PartBody::CattainMade { .. } => crate::cattain_view::made_note(s, t, p),
        PartBody::CatSuggestion { .. } => crate::cattain_view::suggestion_card(s, t, p),
        PartBody::Forked { .. } => crate::side_view::forked_note(s, t, p),
        PartBody::Edited { .. } | PartBody::Person { .. } | PartBody::RulesChanged { .. } | PartBody::Subagent { .. } | PartBody::Wake { .. } | PartBody::CrewWake { .. } | PartBody::EventWake { .. } | PartBody::Brief { .. } | PartBody::KittenMerge { .. } | PartBody::Landed { .. } | PartBody::Checks { .. } | PartBody::PullRequest { .. } => None,
    }
}

/// Consecutive steps hang on one rail; everything else stands on the reading edge.
fn group_steps(t: &Theme, tagged: Vec<(bool, El)>) -> Vec<El> {
    let mut out = Vec::new();
    let mut steps: Vec<El> = Vec::new();
    for (step, e) in tagged {
        if step {
            steps.push(e);
            continue;
        }
        if !steps.is_empty() {
            out.push(turn::rail(t, std::mem::take(&mut steps)));
        }
        out.push(e);
    }
    if !steps.is_empty() {
        out.push(turn::rail(t, steps));
    }
    out
}

/// Parts in order. Words with a step after them are interim (`muted`); `last_at` is the final answer.
fn lay_out(s: &App, t: &Theme, book: &Book, r: &Run, w: &Who, parts: &[&Part], streaming_at: Option<usize>, last_at: Option<usize>) -> Vec<El> {
    let last_step = parts.iter().rposition(|p| quiet_line(p));
    let one = |i: usize, p: &Part| {
        let interim = last_step.is_some_and(|l| i < l) && Some(i) != last_at;
        part_el(s, t, book, r, w, p, Some(i) == streaming_at, Some(i) == last_at, interim).map(|e| (quiet_line(p), e))
    };
    let mut tagged: Vec<(bool, El)> = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let p = parts[i];
        if !matches!(p.body, PartBody::Subagent { .. }) {
            tagged.extend(one(i, p));
            i += 1;
            continue;
        }
        // Kittens started one after another are one card with a row each; only Neko's own tool steps (the calls that started
        // them) may stand between them. Those steps follow the card.
        let (mut group, mut last, mut j) = (vec![p], i, i + 1);
        while j < parts.len() {
            match &parts[j].body {
                PartBody::Subagent { .. } => {
                    group.push(parts[j]);
                    last = j;
                }
                PartBody::Tool { name, .. } if name.starts_with("mcp__neko__") => {}
                _ => break,
            }
            j += 1;
        }
        if let Some(card) = crate::subagents_view::card_stack(s, t, &group) {
            tagged.push((false, card));
        }
        for k in (i + 1..last).filter(|&k| !matches!(parts[k].body, PartBody::Subagent { .. })) {
            tagged.extend(one(k, parts[k]));
        }
        j = last + 1;
        i = j;
    }
    group_steps(t, tagged)
}

/// What a finished run's line says: how long it worked, or how it ended.
fn worked_words(r: &Run) -> String {
    let secs = r.ended_ms.map_or(0.0, |e| (e - r.started_ms).max(0) as f64 / 1000.0).round().max(1.0);
    let d = elapsed(secs);
    match r.status {
        RunStatus::Stopped => format!("Stopped after {d}"),
        RunStatus::Interrupted => format!("Interrupted after {d}"),
        _ => format!("Worked for {d}"),
    }
}

/// The model the CLI reported for a run, for a line's accessible description only ("Model: claude-sonnet-5-5"); empty if it reported none.
fn model_note(r: &Run) -> String {
    r.usage.as_ref().and_then(|u| u.model.as_deref()).filter(|m| !m.is_empty()).map(|m| format!("Model: {m}")).unwrap_or_default()
}

/// One run, as one turn of the agent's (rune-ui's rhythm: its blocks [`BLOCK_GAP`] apart). While it works: its steps and words as
/// they come, and the live line. Once it ends: one "Worked for" fold that opens to its steps on the page's own edge (`indent(false)`),
/// the final answer, notices, and the card if it earns one. Words the person steered in while it worked stand where the agent read
/// them: the turn is cut there, the person's well between its pieces, and the run keeps its one fold (in the first piece).
fn run_block(s: &App, t: &Theme, book: &Book, r: &Run, parts: &[&Part], task: &Task, offer: Offer) -> Vec<El> {
    let w = who(task);
    let steered: Vec<&Part> = parts.iter().copied().filter(|p| matches!(p.body, PartBody::Person { .. })).collect();
    let parts: Vec<&Part> = parts.iter().copied().filter(|p| !matches!(p.body, PartBody::Person { .. })).collect();
    // No turn has a head (no portrait, no name, not even in a cat's own thread): the words are the agent's, as in any agent app and
    // in T3 Code. What a run is doing is its live line, then its fold; what a thread rests on is the line that ends the conversation.
    let bubble = |p: &Part| turn::person(s, t, &format!("part-{}", p.seq), &format!("part-{}-words", p.seq), p.body.text());
    // The pieces become turns: the first with something in it carries the run's key.
    let assemble = |chunks: Vec<Vec<El>>| -> Vec<El> {
        let mut els = Vec::new();
        let mut first = true;
        for (i, chunk) in chunks.into_iter().enumerate() {
            if !chunk.is_empty() {
                let key = if first { format!("turn-{}", r.id.0) } else { format!("turn-{}-{i}", r.id.0) };
                let turn = Message::assistant(key, w.subject()).column(COLUMN);
                first = false;
                els.push(chunk.into_iter().fold(turn, Message::child).build(t));
            }
            if let Some(p) = steered.get(i) {
                els.push(bubble(p));
            }
        }
        els
    };
    if r.status == RunStatus::Running {
        let streaming = parts.last().is_some_and(|p| matches!(&p.body, PartBody::Agent { done: false, .. }) || matches!(&p.body, PartBody::Thinking { done: false, text } if !text.trim().is_empty()));
        let waiting = parts.iter().any(|p| matches!(&p.body, PartBody::Permission { permission } if book.permissions.get(permission).is_some_and(|x| x.state == PermissionState::Pending)));
        let tool_running = parts.iter().any(|p| matches!(&p.body, PartBody::Tool { state: ToolState::Running, .. }));
        let cut = pieces(&parts, &steered);
        let n = cut.len();
        let mut chunks: Vec<Vec<El>> = cut
            .iter()
            .enumerate()
            .map(|(i, piece)| {
                let at = (i == n - 1 && streaming && !piece.is_empty()).then(|| piece.len() - 1);
                lay_out(s, t, book, r, &w, piece, at, None)
            })
            .collect();
        // Once the agent's turn is over its checks are the live thing: the Proof card says "Running checks · lint (2 of 3)" with Stop, and
        // after it nothing live remains (docs/knowledge/checks.md).
        let checking = book.parts.iter().any(|p| p.run.as_ref() == Some(&r.id) && matches!(&p.body, PartBody::Checks { proof } if proof.state != neko_protocol::checks::ProofState::Offer));
        if !streaming && !waiting && !tool_running && !checking {
            let steps = parts.iter().filter(|p| matches!(p.body, PartBody::Tool { .. })).count();
            if let Some(last) = chunks.last_mut() {
                last.push(turn::live_line(t, r, &w.subject(), book.thinking, book.retry.as_ref(), steps));
            }
        }
        // A turn that has said nothing yet still stands (its live line, or nothing while it streams its first words).
        if chunks.iter().all(Vec::is_empty) {
            return vec![Message::assistant(format!("turn-{}", r.id.0), w.subject()).column(COLUMN).build(t)];
        }
        return assemble(chunks);
    }
    // The final answer is the words after the last step; notices stay in sight; everything else folds.
    let tail_from = parts.iter().rposition(|p| !matches!(p.body, PartBody::Agent { .. } | PartBody::Notice { .. })).map_or(0, |i| i + 1);
    let (work, tail) = parts.split_at(tail_from);
    let work: Vec<&Part> = work.iter().copied().filter(|p| part_el(s, t, book, r, &w, p, false, false, false).is_some() && !matches!(p.body, PartBody::Notice { .. } | PartBody::ToSubagent { .. } | PartBody::CattainMade { .. } | PartBody::CatSuggestion { .. })).collect();
    let key = format!("worked-{}", r.id.0);
    // The newest run of a thread that rests on its subagents says so on its own line, never "done": the thread is not.
    let resting = book
        .runs
        .last()
        .is_some_and(|x| x.id == r.id)
        .then(|| {
            crate::crew_view::run_words(s, task)
                .or_else(|| crate::subagents_view::waiting_words(s, task))
                .or_else(|| (task.status == neko_protocol::TaskStatus::Waiting).then(|| crate::waits::rest_words(task, s.now_ms, &*s.zone())).flatten())
        })
        .flatten();
    let mut out = Vec::new();
    // "Worked for" starts on the answer's left edge (T3's one left edge): no mark slot before its words.
    if r.runtime == "neko" {
        // Neko's own commit is not Claude's work: no "Worked for", no steps; its line (below) is all there is.
    } else if work.is_empty() {
        // Nothing to open: one quiet line with the time.
        let mut words = if offer.undone { format!("{} · undone", worked_words(r)) } else { worked_words(r) };
        if let Some(w) = &resting {
            words = format!("{words} · {w}");
        }
        out.push(row().key(key).role("status").label(words.clone()).description(model_note(r)).w_full().h(t.control.md).gap(t.metrics.gap).center_y().child(text(words).font(t.ty.base).color(t.ink_muted()).a11y_hidden()));
    } else {
        // The same count as the band's chip: tool calls (a thought is not a step).
        let n = turn::step_count(parts.iter().copied());
        let k = key.clone();
        let mut line = FoldLine::<App>::new(key.clone(), worked_words(r), s.is_open(&key)).flush(true).indent(false).on_toggle(move |s: &mut App| s.flip(&k));
        // An undone run's steps stay readable, marked "undone".
        let steps = (n > 0).then(|| neko_protocol::words::plural(n as usize, "step", "steps"));
        let meta = match (steps, offer.undone) {
            (Some(st), true) => Some(format!("{st} · undone")),
            (None, true) => Some("undone".to_owned()),
            (st, false) => st,
        };
        let meta = match (meta, &resting) {
            (Some(m), Some(w)) => Some(format!("{m} · {w}")),
            (None, Some(w)) => Some(w.clone()),
            (m, None) => m,
        };
        if let Some(m) = meta {
            line = line.meta(m);
        }
        // Inside the fold every word is interim: quieter than the answer.
        let steps = if s.is_open(&key) { vec![col().key(format!("{key}-steps")).w_full().gap(t.space.at(BLOCK_GAP)).children(lay_out_folded(s, t, book, r, &w, &work))] } else { Vec::new() };
        // A control's width short of the column's right edge: the answer under it has its Copy button in its top right corner, over
        // this line's end, and a long line ("3 steps · Watching build/deploy.log and a check") reached it in a narrow column.
        out.push(row().key(format!("{key}-room")).w_full().pr(t.control.sm).child(line.build(t, steps).description(model_note(r)).grow(1.0).min_w(0.0)));
    }
    // The subagents it started stay in sight, as one card, outside the fold.
    let started: Vec<&Part> = parts.iter().copied().filter(|p| matches!(p.body, PartBody::Subagent { .. })).collect();
    out.extend(crate::subagents_view::card_stack(s, t, &started));
    // And what it wrote to them, each a quiet note: "The agent answered Kitten 1".
    out.extend(parts.iter().filter_map(|p| crate::subagents_view::to_kitten_note(s, t, p, &w.subject())));
    // And a Cattain it made, once: "Made a Cattain: yuzu · iOS work · Open".
    out.extend(parts.iter().filter_map(|p| crate::cattain_view::made_note(s, t, p)));
    // And a cat it suggested: "Claude suggests a cat: yuzu · iOS work · Make cat · Not now".
    out.extend(parts.iter().filter_map(|p| crate::cattain_view::suggestion_card(s, t, p)));
    // The answer, cut where steered words fell inside it; words read during the folded work stand after the fold, before the answer
    // they led to.
    let first_tail = tail.first().map(|p| p.seq);
    let (before, inside): (Vec<&Part>, Vec<&Part>) = steered.iter().copied().partition(|p| first_tail.is_none_or(|f| p.seq < f));
    let mut chunks: Vec<Vec<El>> = vec![out];
    for _ in &before {
        chunks.push(Vec::new());
    }
    let tail_pieces = pieces(tail, &inside);
    let last_words = tail.iter().rposition(|p| matches!(&p.body, PartBody::Agent { text, .. } if !text.trim().is_empty())).map(|i| tail[i].seq);
    for (i, piece) in tail_pieces.iter().enumerate() {
        let at = last_words.and_then(|seq| piece.iter().position(|p| p.seq == seq));
        let els = lay_out(s, t, book, r, &w, piece, None, at);
        if i == 0 {
            if let Some(c) = chunks.last_mut() {
                c.extend(els);
            }
        } else {
            chunks.push(els);
        }
    }
    // A Cattain's own runs change only its own files, which keep their own previous version (Files): no change line, no Review.
    if !task.cattain
        && let Some(line) = turn::change_line(t, r, &offer, own_changes(r), task.subagent.is_some(), crate::busy_card::ended_busy(book, r), commit_here(s, t, book, r))
        && let Some(c) = chunks.last_mut()
    {
        // A control's width short of the column's right edge, as the fold's line above: the answer over it has Fork from here just
        // under its Copy, which reaches past a one-line answer, over this line's end (its Undo, in a wide enough column).
        c.push(row().key(format!("run-{}-room", r.id.0)).w_full().pr(t.control.sm).child(line.grow(1.0).min_w(0.0)));
    }
    assemble(chunks)
}

/// Whether a part of a finished run is in the run's closed fold: words before the run's last step are interim and fold with the steps;
/// the words after it are the answer and stay on the page.
pub fn in_fold(book: &Book, p: &Part) -> bool {
    let Some(run) = &p.run else { return false };
    if book.runs.iter().find(|r| &r.id == run).is_none_or(|r| r.status == RunStatus::Running) {
        return false;
    }
    let parts: Vec<&Part> = book.parts.iter().filter(|x| x.run.as_ref() == Some(run) && !matches!(x.body, PartBody::Person { .. })).collect();
    let tail_from = parts.iter().rposition(|p| !matches!(p.body, PartBody::Agent { .. } | PartBody::Notice { .. })).map_or(0, |i| i + 1);
    parts.iter().position(|x| x.id == p.id).is_some_and(|i| i < tail_from)
}

/// A finished run's folded work: steps, and words that are all interim.
fn lay_out_folded(s: &App, t: &Theme, book: &Book, r: &Run, w: &Who, work: &[&Part]) -> Vec<El> {
    let tagged = work.iter().filter_map(|p| part_el(s, t, book, r, w, p, false, false, true).map(|e| (quiet_line(p), e))).collect();
    group_steps(t, tagged)
}

/// What the task's runs used, for the context ring: the context the newest run held against its window, and the tokens and cost
/// over every run, as reported.
pub struct TaskUsage {
    pub context: u64,
    pub window: u64,
    pub window_assumed: bool,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub cost: Option<f64>,
    pub pricing: Pricing,
    pub reported_by: String,
}

pub fn task_usage(book: &Book) -> Option<TaskUsage> {
    let with: Vec<&neko_protocol::Usage> = book.runs.iter().filter_map(|r| r.usage.as_ref()).collect();
    let newest = with.last()?;
    // The context the thread holds is the newest provider's own: a run on another runtime (before a switch) measured another window, so
    // its numbers never stand in for a newer run that reported none.
    let runtime = book.runs.iter().rev().find(|r| r.usage.is_some()).map(|r| r.runtime.as_str());
    let held = book.runs.iter().rev().filter(|r| Some(r.runtime.as_str()) == runtime).filter_map(|r| r.usage.as_ref()).find(|u| u.context_tokens.is_some());
    let window = held.and_then(|u| u.context_window).or(newest.context_window);
    Some(TaskUsage {
        context: held.and_then(|u| u.context_tokens).unwrap_or(0),
        window: window.unwrap_or(ASSUMED_WINDOW),
        window_assumed: window.is_none(),
        input: with.iter().map(|u| u.input_tokens).sum(),
        output: with.iter().map(|u| u.output_tokens).sum(),
        cached: with.iter().map(|u| u.cached_tokens).sum(),
        cost: with.iter().filter_map(|u| u.cost_usd).fold(None, |a, c| Some(a.unwrap_or(0.0) + c)),
        pricing: newest.pricing,
        reported_by: if newest.reported_by.is_empty() { "Claude".to_owned() } else { newest.reported_by.clone() },
    })
}

/// The line under the cost, only for a subscription login, where the cost the CLI reports is not money charged.
pub fn cost_note(u: &TaskUsage) -> Option<String> {
    (u.cost.is_some() && u.pricing == Pricing::ApiEquivalent).then(|| format!("API-equivalent, as {} reports it. Not charged on a subscription.", u.reported_by))
}

/// The share of the context window over which the composer shows it ("62% context").
pub const CONTEXT_SHOWN_FROM: f32 = 0.5;

/// The context in the composer's footer, in words ("62% context") and only over half full: rune-ui's Context (the words face and its popover: context used and window, tokens in,
/// out and cached, the cost when reported, and the note for a subscription). The only place money shows. None before any run
/// reported usage.
fn context_ring(s: &App, t: &Theme, book: &Book, layer: &mut Vec<El>) -> Option<El> {
    let u = task_usage(book)?;
    let meter = Meter { context: u.context, limit: u.window, input: u.input, output: u.output, cache: u.cached, cost: u.cost };
    // Only once the context is more than half full: under that it is nothing to act on, and a ring at rest is one more mark.
    if meter.share() <= CONTEXT_SHOWN_FROM {
        return None;
    }
    // The ring sits at the composer's left, so its breakdown opens from the trigger's start (the default hangs out over the sidebar);
    // a window the model did not report says so.
    let mut ring = Context::<App>::new("ctx", &meter, s.context_open).face(crate::ui::context::Face::Words).placement(rune_kit::Placement::TopStart).limit_assumed(u.window_assumed).on_open(|s: &mut App, open| s.context_open = open);
    if let Some(n) = cost_note(&u) {
        ring = ring.note(n);
    }
    Some(ring.build(t, layer))
}

thread_local! {
    /// The conversation being built is a kitten's tab in the right pane, beside its thread's own: every key that is not unique to the
    /// task (a part's place in its transcript) takes a prefix, so no two elements of the window share one.
    static IN_PANE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A key that is only unique within one task's transcript: prefixed when the conversation is in the right pane.
pub fn kk(key: String) -> String {
    if IN_PANE.with(std::cell::Cell::get) { format!("pane-{key}") } else { key }
}

/// A thread with more blocks than this draws only the turns near the viewport (`Conversation::rows`); a shorter one builds all of them
/// (`Conversation::grouped`, the same rows laid out the same way). Under it the whole conversation is on screen anyway, and every key of it
/// can be found by a test or a screen reader at once.
pub const WINDOWED_FROM: usize = 40;

/// What a turn is likely to measure before it has been seen: a person's line is about half this, a run with its steps and card about twice.
const ESTIMATE: f32 = 150.0;

/// One row of the main conversation: what to build, by where it sits in the book (not what it holds, so a plan is cheap).
enum Row {
    /// The task's own words, and the line a thread that has not begun shows.
    Head,
    /// A part of the person's, standing alone (its index in `book.parts`).
    Person(usize),
    /// A note, a card or a line that stands alone between runs.
    Loose(usize),
    /// A run (its index in `book.runs`) with its parts (their indexes in `book.parts`).
    Run(usize, Vec<usize>),
    /// What the thread waits on, at the end.
    Tail,
}

/// The place of `item` in `all` (both from the same slice).
fn place<T>(all: &[T], item: &T) -> usize {
    let at = (std::ptr::from_ref(item) as usize).wrapping_sub(all.as_ptr() as usize) / std::mem::size_of::<T>().max(1);
    debug_assert!(at < all.len(), "an item of the slice");
    at
}

/// The key a block's row has. Never a key an element inside has, so a turn that is far away is reached by its row.
fn row_key(b: &Block) -> String {
    match b {
        Block::Person(p) | Block::Loose(p) => format!("row-part-{}", p.seq),
        Block::Run(r, _) => format!("row-run-{}", r.id.0),
    }
}

/// The conversation of a thread as the rows it is drawn in. Cheap: nothing here builds an element but the head and the tail (a few).
struct Plan {
    rows: Vec<Row>,
    keys: Vec<String>,
    /// How many of the rows are blocks of the book (the head and the tail are not).
    blocks: usize,
    head: Vec<El>,
    tail: Vec<El>,
    /// What each run's card offers, by the run's place in `book.runs`.
    offers: Vec<Offer>,
}

fn plan_of(s: &App, t: &Theme, task: &Task, book: &Book) -> Plan {
    // The task's own words first (their text keyed "task-words", as in S0). A Cattain's own thread has none: it opens on who it is.
    // A forked thread has no words of the person's own: its title is not a message. It opens on what it carries.
    let forked = book.parts.iter().find_map(|p| if let PartBody::Forked { into: false, thread, title, run, summary, carried, .. } = &p.body { Some((thread.clone(), title.clone(), run.clone(), *summary, carried.clone())) } else { None });
    let mut head = if let Some((thread, title, run, summary, carried)) = forked {
        crate::side_view::carried(s, t, &thread, &title, run.as_ref(), summary, carried.as_deref()).into_iter().collect()
    } else { match s.cattain_of(&task.id) {
        // A brief another thread's agent left is not a run: it opens on who it is too, then the brief.
        Some(c) if task.words.is_empty() && book.runs.is_empty() && book.parts.iter().all(|p| matches!(p.body, PartBody::Brief { .. })) => vec![crate::cattain_view::intro(t, c)],
        Some(_) if task.words.is_empty() => Vec::new(),
        // A crew thread its Cattain started opens on the Cattain's brief, led by its face: never read as the person's words.
        _ => match crate::crew_view::not_the_persons(s, task, &task.words, true) {
            Some((c, said)) => vec![turn::person_from_cat(s, t, "task-message", "task-words", said, c)],
            // A kitten's first words are its brief, written by the agent that started it: "Brief from Claude", never a person's bubble.
            None if task.subagent.is_some() => vec![turn::brief_from(s, t, "task-message", "task-words", &task.words, &crate::subagents::asked_whom(s.parent_of(task)))],
            None => head_message(s, t, task, book).into_iter().collect(),
        },
    } };
    if !task.cattain && book.loaded && book.runs.is_empty() && book.parts.is_empty() && task.status == neko_protocol::TaskStatus::New && task.subagent.is_none() {
        head.push(status_line(s, t, task));
    }
    let mut rows = vec![Row::Head];
    let mut keys = vec!["row-head".to_owned()];
    let all = in_view(s, task, book, blocks(book));
    let blocks = all.len();
    for b in &all {
        keys.push(row_key(b));
        rows.push(match b {
            Block::Person(p) => Row::Person(place(&book.parts, p)),
            Block::Loose(p) => Row::Loose(place(&book.parts, p)),
            Block::Run(r, parts) => Row::Run(place(&book.runs, r), parts.iter().map(|p| place(&book.parts, p)).collect()),
        });
    }
    rows.push(Row::Tail);
    keys.push("row-tail".to_owned());
    // Words on their way stand at the end until their fate is on screen.
    let mut tail: Vec<El> = crate::composer::sending(s, t, task).into_iter().collect();
    // A thread resting on its subagents ends on what it waits for (a Cattain, on its crew); one that asked, on its question.
    tail.extend(crate::crew_view::waiting_line(s, t, task).or_else(|| crate::subagents_view::waiting_line(s, t, task)).or_else(|| crate::waits::waiting_line(s, t, task)));
    tail.extend(crate::subagents_view::question_block(s, t, task, book.runs.last()));
    let old = neko_protocol::edits::superseded(&book.parts);
    let mut offers = undo::offers_after(&book.runs, &undo::landed_ms(&book.parts));
    for (o, r) in offers.iter_mut().zip(&book.runs) {
        if old.contains(&r.id) {
            *o = Offer { undone: o.undone || o.action.is_some() || o.review, ..Offer::default() };
        }
    }
    // A reason that holds for the whole thread ("Undo is not available for this run: it was run in Claude Code...") is said once,
    // under the first run it applies to.
    let mut said: Vec<String> = Vec::new();
    for o in &mut offers {
        if o.action.is_none()
            && !o.review
            && let Some(line) = &o.line
            && line.starts_with("Undo is not available for this run")
        {
            if said.contains(line) {
                o.line = None;
            } else {
                said.push(line.clone());
            }
        }
    }
    Plan { rows, keys, blocks, head, tail, offers }
}

/// The elements of row `i` of the plan.
fn build_row(s: &App, t: &Theme, task: &Task, book: &Book, plan: &Plan, i: usize) -> Vec<El> {
    let part = |at: &usize| book.parts.get(*at);
    match plan.rows.get(i) {
        Some(Row::Head) => plan.head.clone(),
        Some(Row::Tail) => plan.tail.clone(),
        Some(Row::Person(at)) => part(at).map(|p| vec![person_turn(s, t, task, book, p)]).unwrap_or_default(),
        Some(Row::Loose(at)) => part(at)
            .and_then(|p| {
                notice(t, p).or_else(|| crate::side_view::forked_note(s, t, p)).or_else(|| crate::cattain_view::brief(s, t, book, p)).or_else(|| rules_changed(t, p)).or_else(|| crate::subagents_view::wake_note(s, t, p)).or_else(|| crate::crew_view::wake_note(s, t, p)).or_else(|| crate::waits::wake_note(s, t, p)).or_else(|| crate::waits::round_message(s, t, p)).or_else(|| crate::land_view::merge_card(s, t, p)).or_else(|| crate::ship_view::landed_line(s, t, p)).or_else(|| crate::pr_view::card(s, t, p)).or_else(|| crate::checks_view::card(s, t, p)).or_else(|| crate::subagents_view::card_stack(s, t, &[p]))
            })
            .into_iter()
            .collect(),
        Some(Row::Run(at, parts)) => match book.runs.get(*at) {
            Some(r) => {
                let parts: Vec<&Part> = parts.iter().filter_map(part).collect();
                run_block(s, t, book, r, &parts, task, plan.offers.get(*at).cloned().unwrap_or_default())
            }
            None => Vec::new(),
        },
        None => Vec::new(),
    }
}

/// The thread's first message (its words), with its Edit and, once it was edited, its versions. When a later version is the one in view the
/// words are that version's message, drawn where it stands, and this is nothing.
fn head_message(s: &App, t: &Theme, task: &Task, book: &Book) -> Option<El> {
    // A round's, a cat's or a kitten's first words were not the person's: no Edit.
    let Some(run) = crate::edit::head_run(book).filter(|_| task.round.is_none() && task.started_by.is_none() && !task.cattain) else {
        return Some(turn::person(s, t, "task-message", "task-words", &task.words));
    };
    let chain = neko_protocol::edits::chain_of(&book.parts, run);
    if let Some(c) = &chain
        && s.version_shown(&task.id, c) != 0
    {
        return None;
    }
    if s.editing().is_some_and(|e| &e.run == run)
        && let Some(editor) = crate::edit_view::editor(s, t, "task-message")
    {
        return Some(editor);
    }
    let live = chain.as_ref().is_none_or(|c| c.last() == Some(run));
    let extra = live.then(|| crate::edit_view::pencil(t, "task-message", run, &s.edit_rule(task, book, run)));
    let below = chain.as_ref().map(|c| {
        let mut b = col().w_full().child(crate::edit_view::switcher(s, t, "task-message", &task.id, c));
        if !live {
            b = b.child(crate::edit_view::old_note(t, "task-message"));
        }
        b
    });
    Some(turn::person_full(s, t, "task-message", "task-words", &task.words, extra, below))
}

/// A part of the person's as a turn: in a kitten's conversation it is its parent's (an answer, or more to do); words its Cattain sent
/// (`message_crew`) are the Cattain's, led by its face.
fn person_turn(s: &App, t: &Theme, task: &Task, book: &Book, p: &Part) -> El {
    let (key, words_key) = (format!("part-{}", p.seq), format!("part-{}-words", p.seq));
    if task.subagent.is_some() {
        return turn::person_from(s, t, &key, &words_key, p.body.text(), &crate::subagents::asked_whom(s.parent_of(task)));
    }
    match crate::crew_view::not_the_persons(s, task, p.body.text(), false) {
        Some((c, said)) => turn::person_from_cat(s, t, &key, &words_key, said, c),
        None => {
            let Some(run) = p.run.as_ref() else { return turn::person_with(s, t, &key, &words_key, p.body.text(), None) };
            // The editor takes the bubble's place while it is open.
            if s.editing().is_some_and(|e| &e.run == run)
                && let Some(editor) = crate::edit_view::editor(s, t, &key)
            {
                return editor;
            }
            let chain = neko_protocol::edits::chain_of(&book.parts, run);
            // Only the newest version of a message is live: the earlier ones are read, and have no Edit and no fork.
            let live = chain.as_ref().is_none_or(|c| c.last() == Some(run));
            let mut actions: Vec<El> = Vec::new();
            if live {
                actions.push(crate::edit_view::pencil(t, &key, run, &s.edit_rule(task, book, run)));
                // Fork from here: at the end of the run this message began.
                if book_run_ended(s, task, run) {
                    actions.push(crate::side_view::fork_button(t, &key, &task.id, Some(run.clone())));
                }
            }
            let extra = (!actions.is_empty()).then(|| row().gap(t.space.at(0.5)).children(actions));
            let below = chain.as_ref().map(|c| {
                let mut b = col().w_full().child(crate::edit_view::switcher(s, t, &key, &task.id, c));
                if !live {
                    b = b.child(crate::edit_view::old_note(t, &key));
                }
                b
            });
            turn::person_full(s, t, &key, &words_key, p.body.text(), extra, below)
        }
    }
}

/// Whether a run of the thread has ended (a run still working cannot be forked at).
fn book_run_ended(s: &App, task: &Task, run: &RunId) -> bool {
    s.books.get(&task.id).is_some_and(|b| b.runs.iter().any(|r| &r.id == run && r.status != RunStatus::Running))
}

/// A task's conversation as the elements of one column, all built (the right pane's kitten tab): the person's words, then each run, note
/// and card in order, and what the thread waits on at the end.
fn items_of(s: &App, t: &Theme, task: &Task, book: &Book) -> Vec<El> {
    let plan = plan_of(s, t, task, book);
    (0..plan.rows.len()).flat_map(|i| build_row(s, t, task, book, &plan, i)).collect()
}

/// Where a part the person asked to see sits when the main conversation draws only the turns near the viewport: the key of its row, which
/// `tx.scroll_into_view` reaches wherever it is. The key as given when the thread is short, since all of it is built.
pub fn reveal_key(s: &App, key: &str) -> String {
    let Some(book) = s.book() else { return key.to_owned() };
    let all = blocks(book);
    if all.len() <= WINDOWED_FROM {
        return key.to_owned();
    }
    if key == "task-words" {
        return "row-head".to_owned();
    }
    let seq = key.strip_prefix("part-").and_then(|k| k.strip_suffix("-words").or_else(|| k.strip_suffix("-answer"))).and_then(|n| n.parse::<u64>().ok());
    let Some(seq) = seq else { return key.to_owned() };
    all.iter()
        .find(|b| match b {
            Block::Person(p) | Block::Loose(p) => p.seq == seq,
            Block::Run(_, parts) => parts.iter().any(|p| p.seq == seq),
        })
        .map(row_key)
        .unwrap_or_else(|| key.to_owned())
}

/// A kitten's conversation for its tab in the right pane: the same blocks as the main view, with keys of their own.
pub fn kitten_items(s: &App, t: &Theme, task: &Task, book: &Book) -> Vec<El> {
    IN_PANE.with(|c| c.set(true));
    let mut items = items_of(s, t, task, book);
    IN_PANE.with(|c| c.set(false));
    // Its first words are the brief, which the tab folds above: not said twice.
    if !items.is_empty() {
        items.remove(0);
    }
    items
}

/// The open task: its conversation, and its composer.
pub fn task_view(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let Some(task) = s.open_task() else { return el() };
    let empty = Book::default();
    let book = s.book().unwrap_or(&empty);
    let plan = Rc::new(plan_of(s, t, task, book));
    // One reading column: the conversation's content and the composer have the same width and left edge.
    let inset = t.metrics.inset;
    let conversation = Conversation::<App>::new("transcript", s.at_bottom).column(COLUMN + 2.0 * inset);
    let conversation = if plan.blocks > WINDOWED_FROM {
        // A long thread builds only the turns near the viewport, each when it comes near, from the plan.
        let (keys, rows) = (plan.clone(), plan.clone());
        conversation.rows(
            plan.rows.len(),
            ESTIMATE,
            move |_: &App, i| std::borrow::Cow::Owned(keys.keys.get(i).cloned().unwrap_or_default()),
            move |s: &App, i| match (s.open_task(), s.book()) {
                (Some(task), Some(book)) => build_row(s, &crate::view::theme_now(), task, book, &rows, i),
                _ => Vec::new(),
            },
        )
    } else {
        conversation.grouped((0..plan.rows.len()).map(|i| (plan.keys[i].clone(), build_row(s, t, task, book, &plan, i))).filter(|(_, els)| !els.is_empty()))
    };
    let conversation = conversation.on_at_bottom(|s: &mut App, at| s.at_bottom = at).build(t);
    // The words selected in it (a comment, a side question or a fork can start from them): which run they are in is read from the
    // part their text belongs to (`part-N-…`).
    let conversation = col()
        .key("transcript-select")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .selection_group(true)
        .on_selection_change(|s: &mut App, c: &rune::SelectionChange, _: &mut rune::Tx| {
            let text = c.selection().map(|x| x.text().to_owned());
            let run = c.selection().and_then(|x| x.texts().iter().find_map(|t| t.key().and_then(crate::side_view::seq_of))).and_then(|seq| s.book().and_then(|b| b.parts.iter().find(|p| p.seq == seq).and_then(|p| p.run.clone())));
            s.selection_changed(text, run);
        })
        .child(conversation);
    let working = s.open_is_working();
    // While a request waits, Escape answers it no (`lib.rs`), so the composer does not take Escape as Stop then: the answer comes
    // first, and Stop comes back as soon as the request is answered.
    let asking = working && s.pending_request().is_some();
    let reply = s.reply_box().cloned().unwrap_or_default();
    // While the agent works the button is Stop for an empty box and Send, in the mode Return uses, for words (`composer.rs`).
    let has_words = !reply.text.trim().is_empty() || s.has_drafts();
    let phase = if working && !asking && !has_words { Phase::Streaming } else { Phase::Ready };
    let placeholder = crate::composer::placeholder(s, task, asking);
    // The `+` (the Mac's file panel), the attachments above the text and the `@` and `/` menus (`attach_view.rs`).
    let attachments = crate::attach_view::chips(s, t, layer);
    crate::attach_view::menu(s, t, layer);
    // Model, Effort and Access for this thread (`chips.rs`), then the context ring and the send mode. A development-only direction
    // (`NEKO_COMPOSER`, `chips/options`) draws its own box and footer and moves the ring.
    let option = crate::chips::options::on();
    let ring = context_ring(s, t, book, layer);
    let mut strip_ring = None;
    let boxed = if crate::chips::options::is_pill() {
        let lead = crate::chips::options::plus_menu(s, t, layer);
        let tools = crate::chips::options::tools(s, t, layer);
        strip_ring = ring;
        let attached = crate::chips::options::attached(s);
        let rows = (1, if crate::chips::options::look() == crate::chips::options::Look::PillDrawer { crate::chips::options::max_rows() } else { 8 });
        let pill = crate::chips::options::pill_box(t, crate::chips::options::PillArgs { key: "reply", edit: &reply, access: Rc::new(|s: &mut App| s.reply_mut()), placeholder, phase, rows, on_submit: Rc::new(|s: &mut App| s.follow_up()), on_stop: Some(Rc::new(|s: &mut App| s.ask_stop())), spellcheck: true, attachments, lead, tools, attached, per_line: 48 });
        crate::chips::options::compose(s, t, pill, None).0
    } else {
        let mut composer = PromptInput::new("reply", &reply, |s: &mut App| s.reply_mut()).placeholder(placeholder).spellcheck(true).phase(phase).on_submit(|s: &mut App| s.follow_up()).on_stop(|s: &mut App| s.ask_stop());
        if option {
            composer = composer.rows(1, 8);
        }
        composer = composer.tool(crate::chips::options::attach_button(t));
        for chip in attachments {
            composer = composer.attachment(chip);
        }
        if option {
            for tool in crate::chips::options::tools(s, t, layer) {
                composer = composer.tool(tool);
            }
            let attached = crate::chips::options::attached(s);
            let well = crate::chips::options::style_well(composer.build(t), t, attached);
            let (stack, left) = crate::chips::options::compose(s, t, well, ring);
            strip_ring = left;
            stack
        } else {
            if let Some(chips) = crate::chips::chips(s, t, layer) {
                composer = composer.tool(chips);
            }
            if let Some(ring) = ring {
                composer = composer.tool(ring);
            }
            if let Some(chip) = crate::composer::mode_chip(s, t, layer) {
                composer = composer.tool(chip);
            }
            composer.build(t)
        }
    };
    // The composer stands alone: who will answer is already in the band and in its placeholder ("Reply to miso"). The keys that choose
    // how words reach a working agent are read by the wrapper, before the text field sees them.
    let composer = col().key("reply-block").w_full().help(crate::composer::help(s, task, asking)).on_key_preview(crate::composer::key_preview).child(boxed);
    let mut foot = col().key("reply-area").w_full().max_w(COLUMN).gap(t.space.at(2.0));
    // A subagent is read, not talked to: no composer, a quiet line and the way back (and Stop while it works).
    if task.subagent.is_some() {
        if let Some(w) = crate::pager::card(s, t, task) {
            foot = foot.child(w);
        }
        foot = foot.child(crate::subagents_view::readonly_foot(s, t, task));
    } else {
        // Claude Code is not installed or not signed in: the one band that says so, above everything the box carries.
        if let Some(b) = crate::account_band::band(s, t) {
            foot = foot.child(b);
        }
        // Everything that waits for the person, in one card, above everything else the box carries (`pager.rs`).
        if !crate::chips::options::drawer_has_request(s) && let Some(w) = crate::pager::card(s, t, task) {
            foot = foot.child(w);
        }
        // The thread's account is out of its usage limit: Continue on another account, or Wait (`accounts_view.rs`).
        if let Some(w) = crate::accounts_view::limit_card(s, t, task) {
            foot = foot.child(w);
        }
        // The pane is folded into its sheet (under 1150 points): Land stays in the thread, as Commit does on the newest card.
        if s.pane_is_sheet() && !s.pane_visible() && let Some(root) = s.pane_root() && let Some(w) = crate::land_view::land_row(s, t, &root, "thread") {
            foot = foot.child(crate::view::well(t, crate::ui::base::Shape::round_as(col().key("thread-land-card").w_full().px(t.space.at(4.0)).py(t.space.at(3.0)).radius(t.radius.lg), t)).child(w));
        }
        // Above the box: what waits to be read or sent, then the one thin line of what still runs.
        if !crate::chips::options::drawer_replaces_cards() {
            if let Some(w) = crate::composer::waiting(s, t) {
                foot = foot.child(w);
            }
            if let Some(bar) = crate::composer::activity_bar(s, t) {
                foot = foot.child(bar);
            }
        }
        foot = foot.child(composer);
        if option && let Some(strip) = crate::chips::options::thread_strip(s, t, layer, strip_ring) {
            foot = foot.child(strip);
        }
    }
    if let Some(line) = crate::view::slow_line(s, t) {
        foot = foot.child(line);
    }
    if let Some(n) = &s.notice {
        foot = foot.child(text(n.clone()).key("reply-notice").role("status").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    // Where the task came from stays in sight above the conversation (which scrolls to its newest words), not in it.
    // It has the page's own ground and a hairline under it, and is drawn above the conversation, so nothing shows through it.
    crate::side_view::panel(s, t, layer);
    crate::side_view::fork_menu(s, t, layer);
    crate::side_view::selection_bar(s, t, layer);
    let from = from_round(s, t, task).or_else(|| crate::crew_view::started_by(s, t, task)).map(|line| {
        row().key("task-round-strip").w_full().justify_center().px(inset).pt(t.space.at(2.0)).pb(t.space.at(2.0)).fill(crate::sidebar::panel_bg(t)).border_sides([0.0, 0.0, 1.0, 0.0], t.c.line).paint_order(1).child(col().w_full().max_w(COLUMN).child(line))
    });
    let mut page = col().key("task").w_full().grow(1.0).min_h(0.0).items_center();
    if let Some(strip) = from {
        page = page.child(strip);
    }
    crate::view::page_swap(
        page
            .child(col().w_full().grow(1.0).min_h(0.0).child(conversation))
            .child(row().w_full().justify_center().px(inset).pt(t.space.at(2.0)).pb(t.space.at(5.0)).child(foot)),
    )
}

/// S0's quiet line for a task no agent has started.
fn status_line(s: &App, t: &Theme, task: &Task) -> El {
    let added = crate::clock::added(task.created_ms, s.now_ms, s.utc_offset_s);
    row()
        .key("task-status")
        .role("status")
        .label(format!("Claude has not started yet. Added {added}."))
        .w_full()
        .gap(t.space.at(2.0))
        .center_y()
        .justify_end()
        .pr(t.space.at(2.0))
        .child(crate::status_mark::glyph(t, crate::status_mark::Mark::Queued, t.control.icon_sm, crate::sidebar::panel_bg(t)))
        .child(text("Claude has not started yet").font(t.ty.sm).color(t.ink_muted()).a11y_hidden())
        .child(text(format!("· Added {added}")).font(t.ty.sm).color(t.ink_faint()).a11y_hidden())
}

/// A monospaced line the person can copy (an install or sign-in command).
pub fn command_line(t: &Theme, key: &str, words: &str) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .gap(t.space.at(2.0))
        .center_y()
        .child(text(words.to_owned()).font(mono(t, t.ty.sm)).color(t.ink()).selectable(true).truncate().min_w(0.0).shrink())
        .child(copy(t, key, words.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usage_line_never_takes_context_from_another_runtime() {
        let usage = |model: &str, ctx: Option<u64>, window: u64| neko_protocol::Usage { model: Some(model.into()), context_tokens: ctx, context_window: Some(window), ..Default::default() };
        let run = |id: &str, runtime: &str, usage: neko_protocol::Usage| Run {
            id: RunId(id.into()),
            task: neko_protocol::TaskId("t".into()),
            runtime: runtime.into(),
            model: None,
            status: RunStatus::Done,
            started_ms: 0,
            ended_ms: Some(10),
            session: None,
            workdir: "/w".into(),
            branch: None,
            reason: None,
            usage: Some(usage),
            changes: None,
            undo: None,
            cat: None,
            rules_hash: None,
            ask: None,
        };
        let mut book = Book::default();
        book.runs.push(run("r1", "claude", usage("claude-sonnet-4-5", Some(90_000), 200_000)));
        book.runs.push(run("r2", "gemini", usage("gemini-2.5-pro", None, 1_000_000)));
        let u = task_usage(&book).expect("usage");
        assert_eq!(u.context, 0, "Gemini reported none: Claude's 90k is not shown as Gemini's");
        assert_eq!(u.window, 1_000_000);
    }

    #[test]
    fn a_wake_note_stored_inside_its_run_stands_before_it_and_the_run_is_one_block() {
        let part = |seq: u64, run: Option<&str>, body: PartBody| Part { id: neko_protocol::PartId(format!("p{seq}")), task: neko_protocol::TaskId("t".into()), run: run.map(|r| RunId(r.into())), seq, at_ms: seq as i64, ended_ms: None, body };
        let run = Run {
            id: RunId("r2".into()),
            task: neko_protocol::TaskId("t".into()),
            runtime: "claude".into(),
            model: None,
            status: RunStatus::Done,
            started_ms: 0,
            ended_ms: Some(10),
            session: None,
            workdir: "/w".into(),
            branch: None,
            reason: None,
            usage: None,
            changes: None,
            undo: None,
            cat: None,
            rules_hash: None,
            ask: None,
        };
        let mut book = Book::default();
        book.runs.push(run);
        book.parts.push(part(1, Some("r2"), PartBody::Thinking { text: "Looking at the log.".into(), done: true }));
        book.parts.push(part(2, Some("r2"), PartBody::EventWake { event: neko_protocol::EventKind::PullRequest, note: "CI failing on #12 at 3e9b07c".into(), detail: String::new(), at_ms: None, from: String::new() }));
        book.parts.push(part(3, Some("r2"), PartBody::Agent { text: "Fixed.".into(), done: true }));
        let b = blocks(&book);
        let runs = b.iter().filter(|x| matches!(x, Block::Run(..))).count();
        assert_eq!(runs, 1, "one run, one block: its commit line is drawn once");
        assert!(matches!(b.first(), Some(Block::Loose(_))) && matches!(b.last(), Some(Block::Run(_, parts)) if parts.len() == 2));
    }

    #[test]
    fn claude_codes_own_questions_and_plan_read_in_neko_words() {
        let one = r#"{"questions":[{"question":"Which database should the migration target?","options":[]}]}"#;
        let two = r#"{"questions":[{"question":"a"},{"question":"b"}]}"#;
        assert_eq!(step_phrase("AskUserQuestion", "", one, None, true, "/w", None), "Asked you \u{b7} Which database should the migration target?");
        assert_eq!(step_phrase("AskUserQuestion", "", two, None, true, "/w", None), "Asked you 2 questions");
        assert_eq!(step_phrase("AskUserQuestion", "", one, Some("User has answered your questions: \"Which database?\"=\"Postgres\"."), false, "/w", None), "You answered: Postgres");
        assert_eq!(step_phrase("AskUserQuestion", "", one, Some("User has answered."), false, "/w", None), "You answered");
        assert_eq!(step_phrase("ExitPlanMode", "", "{}", None, true, "/w", None), "Asked you to approve a plan");
        assert_eq!(step_phrase("ExitPlanMode", "", "{}", Some("User has approved your plan."), false, "/w", None), "You approved the plan");
    }

    #[test]
    fn steps_read_as_phrases_with_short_paths() {
        let w = "/Users/example/Library/Application Support/neko/worktrees/x7k2m9qa";
        let home = Some("/Users/example");
        assert_eq!(phrase("Bash", "cargo test", "cargo test\n  --all", false, w, home), "cargo test --all", "a command is itself, on one line");
        assert_eq!(phrase("Read", &format!("{w}/src/app.rs"), "{}", false, w, home), "Read src/app.rs");
        assert_eq!(phrase("Read", "src/app.rs", "{}", false, w, home), "Read src/app.rs");
        assert_eq!(phrase("Edit", "/Users/example/notes.md", "{}", false, w, home), "Edited ~/notes.md");
        assert_eq!(phrase("Edit", "notes.md", "{}", true, w, home), "Editing notes.md");
        assert_eq!(phrase("Grep", "Settings", "{}", false, w, home), "Searched for “Settings”");
        assert_eq!(phrase("mcp__acme__find_issue", "ENG-123", "{}", false, w, home), "acme · find issue ENG-123");
        assert_eq!(phrase("mcp__acme-docs__search", "", "{}", false, w, home), "acme-docs · search");
        assert_eq!(show_path("/Users/examplex/a", w, home), "/Users/examplex/a", "a sibling of home is not home");
        // The CLI names a temp folder through its real path: still the thread's folder.
        assert_eq!(phrase("Edit", "/private/tmp/neko-work/worktrees/x7k2m9qa/test_calc.py", "{}", false, "/tmp/neko-work/worktrees/x7k2m9qa", home), "Edited test_calc.py");
        // Neko's own tools read as words, not as a server and a tool name.
        let start = "{\n  \"title\": \"Check links\"\n}";
        let said = "Kitten 1 (\"Check links\") is started. It is working now.";
        assert_eq!(step_phrase("mcp__neko__start_subagent", "Check links", start, Some(said), false, w, home), "Started Kitten 1 \u{b7} Check links");
        assert_eq!(step_phrase("mcp__neko__start_subagent", "Check links", start, None, true, w, home), "Starting a kitten \u{b7} Check links");
        assert_eq!(step_phrase("mcp__neko__start_subagent", "Check links", "{\n  \"prompt\": \"A long brief that was cut", Some("Kitten 1.2 (\"Check links\") is started."), false, w, home), "Started Kitten 1.2 \u{b7} Check links", "a cut input: the summary stands in");
        let draft = "{\"draft\": true, \"title\": \"Later\"}";
        assert_eq!(step_phrase("mcp__neko__start_subagent", "Later", draft, Some("Kitten 3 (\"Later\") is saved as a draft."), false, w, home), "Saved Kitten 3 as a draft \u{b7} Later");
        assert_eq!(step_phrase("mcp__neko__start_subagent", "Later", "{}", Some("Placement own_copy needs the project to be a git repository."), false, w, home), "Could not start a kitten \u{b7} Later");
        assert_eq!(step_phrase("mcp__neko__subagents", "", "{}", Some("Kitten 1 \u{b7} x"), false, w, home), "Asked about kittens");
        assert_eq!(step_phrase("mcp__neko__subagents", "2", "{\"id\": \"2\"}", None, false, w, home), "Read Kitten 2's report");
        assert_eq!(step_phrase("mcp__neko__stop_subagent", "2", "{\"id\": \"Kitten 2\"}", None, false, w, home), "Stopped Kitten 2");
        assert_eq!(step_phrase("mcp__neko__start_drafts", "", "{}", None, false, w, home), "Started the drafts");
        // A cat an agent suggested: its name from the answer; a near-twin found; the limit; an older transcript's "Made a cat".
        let make = "{\"purpose\": \"iOS work\"}";
        assert_eq!(step_phrase("mcp__neko__make_cattain", "iOS work", make, None, true, w, home), "Suggesting a cat \u{b7} iOS work");
        assert_eq!(step_phrase("mcp__neko__make_cattain", "iOS work", make, Some("Suggested a cat: yuzu (iOS work). Neko made nothing."), false, w, home), "Suggested yuzu \u{b7} iOS work");
        assert_eq!(step_phrase("mcp__neko__make_cattain", "iOS work", make, Some("Made a cat: yuzu (iOS work). Address it as yuzu."), false, w, home), "Made yuzu \u{b7} iOS work");
        assert_eq!(step_phrase("mcp__neko__make_cattain", "iOS work", make, Some("miso already looks after this (iOS work), so nothing was suggested."), false, w, home), "Found miso \u{b7} iOS work");
        assert_eq!(step_phrase("mcp__neko__make_cattain", "iOS work", make, Some("Neko keeps at most 16 cats at work, and 16 are: miso"), false, w, home), "Could not suggest a cat \u{b7} iOS work");
        assert_eq!(step_phrase("mcp__neko__list_cattains", "", "{}", Some("3 of at most 16"), false, w, home), "Looked at the cats");
        assert_eq!(step_phrase("mcp__acme__find_issue", "ENG-123", "{}", None, false, w, home), "acme \u{b7} find issue ENG-123", "a plugin keeps its own reading");
        let long = phrase("Bash", "", &format!("git status --short && git log --oneline -5 --decorate && {}", "x ".repeat(40)), false, w, home);
        assert_eq!(long.chars().count(), LINE_CHARS);
        assert!(long.starts_with("git status --short") && long.contains('…'), "{long}");
    }
}
