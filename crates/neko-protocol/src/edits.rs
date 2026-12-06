//! Editing a message you sent (docs/knowledge/composer.md, "Editing a message you sent"; protocol 55).
//!
//! The rules live here so the daemon (which refuses) and the screen (which offers) read the same ones. A message may be edited only when it
//! is **the person's most recent** and its run has ended, so the conversation before it is exactly what the agent saw. Saving undoes that
//! run's files and starts a new run in a fork of the session before it. The old message and its run stay as an earlier version.
//!
//! Versions are the links `PartBody::Edited { from_run, to_run }`, each stored with the new run's parts. A message's versions are the chain
//! of runs they join, oldest first; the last is live, every other is read-only.

use std::collections::HashSet;

use crate::{Part, PartBody, Run, RunId, RunStatus};

/// Why an earlier message has no Edit (its tooltip).
pub const ONLY_LAST: &str = "Only your last message can be edited";
/// Why the newest message has no Edit while its run works.
pub const WAIT: &str = "Wait for this run to end, or stop it, to edit this message";
/// Why a message that something else ran after has no Edit.
pub const SOMETHING_ELSE_RAN: &str = "Something else ran after this message, so it can't be edited";
/// Why a kitten's messages have no Edit.
pub const KITTEN: &str = "A kitten's messages are its thread's, so they can't be edited here";

/// Whether a message may be edited now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// It may: the run it started has ended and nothing came after.
    Yes,
    /// It would be allowed once the run ends.
    Wait(&'static str),
    /// It may not, and why (the tooltip of its disabled Edit).
    No(&'static str),
}

impl Edit {
    pub fn is_yes(&self) -> bool {
        matches!(self, Edit::Yes)
    }
}

/// The runs a later version replaced: each `from_run` of an `Edited` part.
pub fn superseded(parts: &[Part]) -> HashSet<RunId> {
    parts.iter().filter_map(|p| if let PartBody::Edited { from_run, .. } = &p.body { Some(from_run.clone()) } else { None }).collect()
}

/// Every message that was edited, as the runs of its versions oldest first (`[first, edited once, edited twice]`). A message never edited has no
/// chain.
pub fn chains(parts: &[Part]) -> Vec<Vec<RunId>> {
    let links: Vec<(&RunId, &RunId)> = parts.iter().filter_map(|p| if let PartBody::Edited { from_run, to_run } = &p.body { Some((from_run, to_run)) } else { None }).collect();
    let mut out: Vec<Vec<RunId>> = Vec::new();
    for (from, to) in links {
        match out.iter_mut().find(|c| c.last() == Some(from)) {
            Some(c) => c.push(to.clone()),
            None => out.push(vec![from.clone(), to.clone()]),
        }
    }
    out
}

/// The chain `run` is a version in, if its message was edited.
pub fn chain_of(parts: &[Part], run: &RunId) -> Option<Vec<RunId>> {
    chains(parts).into_iter().find(|c| c.contains(run))
}

/// The run that starts the message `part` (a person's part stored with its run): the part's own run.
pub fn started(part: &Part) -> Option<&RunId> {
    matches!(part.body, PartBody::Person { .. }).then_some(part.run.as_ref()).flatten()
}

/// The run that started the person's most recent message that is not an older version. A message is a person's part stored with its run, or,
/// for a thread's first message (which the thread itself holds as its words, with no part of its own), the first run. `Some(None)` is a
/// message steered into a run: it started none. None when the person has said nothing yet.
pub fn last_message_run(parts: &[Part], runs: &[Run]) -> Option<Option<RunId>> {
    let old = superseded(parts);
    let last = parts.iter().filter(|p| matches!(p.body, PartBody::Person { .. }) && p.run.as_ref().is_none_or(|r| !old.contains(r))).max_by_key(|p| p.seq);
    match last {
        Some(p) => Some(p.run.clone()),
        None => runs.first().filter(|r| !old.contains(&r.id)).map(|r| Some(r.id.clone())),
    }
}

/// Whether the message that started `run` may be edited: it is the person's last, and `run` is the thread's newest run and has ended.
/// `kitten` for a kitten's thread, whose messages are its parent's.
pub fn can_edit(parts: &[Part], runs: &[Run], run: &RunId, kitten: bool) -> Edit {
    if kitten {
        return Edit::No(KITTEN);
    }
    if superseded(parts).contains(run) || last_message_run(parts, runs) != Some(Some(run.clone())) {
        return Edit::No(ONLY_LAST);
    }
    let Some(at) = runs.iter().position(|r| &r.id == run) else { return Edit::No(ONLY_LAST) };
    if at + 1 != runs.len() {
        return Edit::No(SOMETHING_ELSE_RAN);
    }
    if runs[at].status == RunStatus::Running {
        return Edit::Wait(WAIT);
    }
    Edit::Yes
}

/// The conversation an edited message starts from: the session of the newest run before `run` that has one and is not an older version.
/// None for the thread's first message (the new run starts a fresh conversation).
pub fn base_session(runs: &[Run], old: &HashSet<RunId>, run: &RunId) -> Option<String> {
    let at = runs.iter().position(|r| &r.id == run)?;
    runs[..at].iter().rev().filter(|r| !old.contains(&r.id)).find_map(|r| r.session.clone())
}

/// The session a plain follow-up resumes: the newest that is not an older version's.
pub fn newest_session(runs: &[Run], old: &HashSet<RunId>) -> Option<String> {
    runs.iter().rev().filter(|r| !old.contains(&r.id)).find_map(|r| r.session.clone())
}

/// The words of the message with an attachment line for each of `kept`, as the editor sends them (images numbered again from 1).
pub fn words_with(text: &str, kept: &[crate::attach::Attached]) -> String {
    let mut images = 0usize;
    let lines: Vec<String> = kept
        .iter()
        .map(|a| {
            if a.image {
                images += 1;
                crate::attach::line(Some(images), &a.path)
            } else {
                crate::attach::line(None, &a.path)
            }
        })
        .collect();
    let text = text.trim_end();
    match (text.is_empty(), lines.is_empty()) {
        (_, true) => text.to_owned(),
        (true, false) => lines.join("\n"),
        (false, false) => format!("{text}\n\n{}", lines.join("\n")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PartId, TaskId};

    fn run(n: u32, status: RunStatus, session: Option<&str>) -> Run {
        Run {
            id: RunId(format!("run_{n}")),
            task: TaskId("task_1".into()),
            runtime: "claude".into(),
            model: None,
            status,
            started_ms: n as i64,
            ended_ms: None,
            session: session.map(str::to_owned),
            workdir: "/Users/example/acme-api".into(),
            branch: None,
            reason: None,
            usage: None,
            changes: None,
            undo: None,
            cat: None,
            rules_hash: None,
            ask: None,
        }
    }

    fn part(seq: u64, run: Option<u32>, body: PartBody) -> Part {
        Part { id: PartId(format!("p{seq}")), task: TaskId("task_1".into()), run: run.map(|n| RunId(format!("run_{n}"))), seq, at_ms: seq as i64, ended_ms: None, body }
    }

    fn person(seq: u64, run: Option<u32>) -> Part {
        part(seq, run, PartBody::Person { text: format!("message {seq}") })
    }

    #[test]
    fn only_the_last_message_after_its_run_ended_may_be_edited() {
        let runs = vec![run(1, RunStatus::Done, Some("s1")), run(2, RunStatus::Done, Some("s2"))];
        let parts = vec![person(1, Some(1)), part(2, Some(1), PartBody::Agent { text: "a".into(), done: true }), person(3, Some(2))];
        let (r1, r2) = (RunId("run_1".into()), RunId("run_2".into()));
        assert_eq!(can_edit(&parts, &runs, &r2, false), Edit::Yes);
        assert_eq!(can_edit(&parts, &runs, &r1, false), Edit::No(ONLY_LAST), "an earlier message");
        assert_eq!(can_edit(&parts, &runs, &r2, true), Edit::No(KITTEN), "a kitten's");
        let working = vec![run(1, RunStatus::Done, Some("s1")), run(2, RunStatus::Running, Some("s2"))];
        assert_eq!(can_edit(&parts, &working, &r2, false), Edit::Wait(WAIT));
        for ended in [RunStatus::Failed, RunStatus::Stopped, RunStatus::Interrupted] {
            let r = vec![run(1, RunStatus::Done, Some("s1")), run(2, ended, None)];
            assert!(can_edit(&parts, &r, &r2, false).is_yes(), "{ended:?}");
        }
        // A thread's first message has no part of its own (the thread holds it): it is the first run's.
        let first = vec![run(1, RunStatus::Done, Some("s1"))];
        assert!(can_edit(&[], &first, &r1, false).is_yes());
        assert_eq!(can_edit(&[], &[], &r1, false), Edit::No(ONLY_LAST));
    }

    #[test]
    fn a_steered_message_a_later_run_and_an_older_version_have_no_edit() {
        let runs = vec![run(1, RunStatus::Done, Some("s1")), run(2, RunStatus::Done, Some("s2"))];
        // A message steered into the run (no run of its own) is the last person's: the one that started the run is no longer last.
        let steered = vec![person(1, Some(1)), person(2, None)];
        let (r1, r2) = (RunId("run_1".into()), RunId("run_2".into()));
        assert_eq!(can_edit(&steered, &runs, &r2, false), Edit::No(ONLY_LAST));
        assert_eq!(can_edit(&steered, &runs, &r1, false), Edit::No(ONLY_LAST));
        // A wake or round ran after it.
        let later = vec![person(1, Some(1))];
        assert_eq!(can_edit(&later, &runs, &r1, false), Edit::No(SOMETHING_ELSE_RAN));
        // The edited message's older version is not the last message.
        let edited = vec![person(1, Some(1)), person(2, Some(2)), part(3, Some(2), PartBody::Edited { from_run: RunId("run_1".into()), to_run: RunId("run_2".into()) })];
        assert_eq!(can_edit(&edited, &runs, &r1, false), Edit::No(ONLY_LAST));
        assert!(can_edit(&edited, &runs, &r2, false).is_yes(), "the edited message is the last one now");
        // An edited first message: the head's run is replaced, the new message is a part.
        let first_edited = vec![person(1, Some(2)), part(2, Some(2), PartBody::Edited { from_run: RunId("run_1".into()), to_run: RunId("run_2".into()) })];
        assert_eq!(can_edit(&first_edited, &runs, &r1, false), Edit::No(ONLY_LAST));
        assert!(can_edit(&first_edited, &runs, &r2, false).is_yes());
    }

    #[test]
    fn versions_are_a_chain_and_the_base_is_the_session_before_the_edited_run() {
        let link = |seq: u64, from: u32, to: u32| part(seq, Some(to), PartBody::Edited { from_run: RunId(format!("run_{from}")), to_run: RunId(format!("run_{to}")) });
        let parts = vec![person(1, Some(1)), person(2, Some(2)), link(3, 2, 3), person(4, Some(3)), link(5, 3, 4), person(6, Some(4))];
        assert_eq!(chains(&parts), vec![vec![RunId("run_2".into()), RunId("run_3".into()), RunId("run_4".into())]]);
        assert_eq!(chain_of(&parts, &RunId("run_3".into())).map(|c| c.len()), Some(3));
        assert_eq!(chain_of(&parts, &RunId("run_1".into())), None);
        let old = superseded(&parts);
        assert_eq!(old.len(), 2);
        let runs = vec![run(1, RunStatus::Done, Some("s1")), run(2, RunStatus::Done, Some("s2")), run(3, RunStatus::Done, Some("s3-fork")), run(4, RunStatus::Done, None)];
        // The newest message's run is 4: the base is run 1's session, never the older versions' (2 and 3).
        assert_eq!(base_session(&runs, &old, &RunId("run_4".into())).as_deref(), Some("s1"));
        // The first message of a thread has nothing before it.
        assert_eq!(base_session(&runs, &old, &RunId("run_1".into())), None);
        assert_eq!(newest_session(&runs, &old).as_deref(), Some("s1"), "a follow-up never resumes a replaced version's conversation");
    }

    #[test]
    fn the_words_keep_their_attachments_and_number_the_images_again() {
        let kept = vec![
            crate::attach::Attached { label: "Image #2".into(), image: true, path: "/Users/example/acme/.neko/attachments/a1/shot.png".into() },
            crate::attach::Attached { label: "File".into(), image: false, path: "/Users/example/acme/.neko/attachments/b2/brief.pdf".into() },
        ];
        let words = words_with("Look at this  ", &kept);
        assert_eq!(words, "Look at this\n\n[Image #1: /Users/example/acme/.neko/attachments/a1/shot.png]\n[File: /Users/example/acme/.neko/attachments/b2/brief.pdf]");
        let (clean, back) = crate::attach::split(&words);
        assert_eq!((clean.as_str(), back.len()), ("Look at this", 2));
        assert_eq!(words_with("hi", &[]), "hi");
    }
}
