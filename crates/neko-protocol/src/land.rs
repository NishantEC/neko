//! Landing (docs/knowledge/workspaces.md, "Landing"; docs/knowledge/subagents.md, "Merging"; protocol 29): the kittens' merge card and
//! the Land row. Neko, not the model, runs the git commands; this is what screens read and ask.

use serde::{Deserialize, Serialize};

use crate::{PartId, TaskId};

/// A kitten that committed on the branch of its own copy, as the merge card lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeKitten {
    /// Its number ("1", "1.2").
    pub number: String,
    /// The branch of its copy (`neko/4f2a-1`).
    pub branch: String,
    /// How many commits the thread's branch lacks.
    pub commits: u32,
}

/// Where the merge card stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MergeState {
    /// The branches wait to be merged into the thread's branch: "Merge into this thread".
    Ready,
    /// Merged, each with `git merge --no-ff`. `before` is the thread's branch tip before, `head` after: "Undo merge" moves it back.
    Merged { before: String, head: String },
    /// A merge conflicted: `number` is the kitten whose branch did, `files` the files. The thread's branch was left as it was.
    Conflict { number: String, files: Vec<String> },
    /// The person left them unmerged.
    Left,
}

impl MergeState {
    /// Nothing more to do with this card (merged, or left): a kitten that ends later gets a card of its own.
    pub fn closed(&self) -> bool {
        matches!(self, MergeState::Merged { .. } | MergeState::Left)
    }
}

/// What a press on the merge card asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeAction {
    /// Merge every branch of the card into the thread's branch (all or nothing).
    Merge,
    /// Move the thread's branch back to where it was before the merge.
    Undo,
    /// Leave the branches unmerged: the card closes.
    Leave,
}

/// The thread's branch against the one it began from: the Land row (`get_land`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Land {
    pub task: TaskId,
    /// The thread's own branch (`neko/4f2a`).
    pub branch: String,
    /// The branch it would land in (`main`).
    pub base: String,
    /// Commits the thread's branch has that `base` lacks; 0 when `base` already has all it changed (a squash landed it).
    pub ahead: u32,
    /// Files that would conflict if it landed now (`git merge-tree`); empty: it lands cleanly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
    /// Why it cannot land now, in words ("Neko is working on this thread").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

impl Land {
    /// The row's words: "neko/4f2a · 3 commits ahead of main".
    pub fn words(&self) -> String {
        let n = match self.ahead {
            1 => "1 commit".to_owned(),
            n => format!("{n} commits"),
        };
        format!("{} \u{b7} {n} ahead of {}", self.branch, self.base)
    }

    /// "Conflicts in 2 files".
    pub fn conflict_words(&self) -> Option<String> {
        match self.conflicts.len() {
            0 => None,
            1 => Some("Conflicts in 1 file".to_owned()),
            n => Some(format!("Conflicts in {n} files")),
        }
    }
}

/// How the thread's branch lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LandHow {
    /// `git merge --no-ff`: the commits stay, with a merge commit.
    Merge,
    /// One new commit with the thread's whole diff.
    Squash,
}

/// Where a landing stands: the base still holds it, or Neko took it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LandedState {
    Landed,
    /// The base was moved back to where it was before the landing.
    Undone,
    /// A new commit on the base (`id`) took the landing back, because the base had moved on.
    Reverted { id: String },
}

/// How Neko can take a landing back now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LandUndoKind {
    /// The base has not moved since: it goes back to where it was (`reset --keep`, or `update-ref` when it is checked out nowhere).
    Reset,
    /// The base has new commits: one new commit takes the landing back (`revert`).
    Revert,
}

/// What can be done with a landing line now (`get_landed`): the daemon looks at the base every time it is asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandedNow {
    pub part: PartId,
    /// How it can be taken back; None: it cannot now, and `why` says why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<LandUndoKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// The Overview's "Landed in main": the thread's branch is in its base, and nothing new is waiting to land.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandedIn {
    pub base: String,
    pub how: LandHow,
    /// The commit on the base (full id).
    pub id: String,
}

/// A full commit id as a person reads it.
pub fn short(id: &str) -> &str {
    &id[..id.len().min(7)]
}

/// The landing line: "Squashed into main as 3f2c1ab", "Merged into main as 3f2c1ab"; once taken back, what happened.
pub fn landed_words(how: LandHow, base: &str, after: &str, state: &LandedState, before: &str) -> String {
    let did = match how {
        LandHow::Merge => format!("Merged into {base} as {}", short(after)),
        LandHow::Squash => format!("Squashed into {base} as {}", short(after)),
    };
    match state {
        LandedState::Landed => did,
        LandedState::Undone => format!("{did} \u{b7} undone, {base} is back at {}", short(before)),
        LandedState::Reverted { id } => format!("{did} \u{b7} reverted on {base} as {}", short(id)),
    }
}

/// The question before Undo takes a landing back, naming the base.
pub fn undo_land_question(kind: LandUndoKind, base: &str) -> String {
    match kind {
        LandUndoKind::Reset => format!("Move {base} back to before this landing?"),
        LandUndoKind::Revert => format!("Revert this landing on {base}?"),
    }
}

/// What the question's answer does, in words.
pub fn undo_land_words(kind: LandUndoKind, base: &str, branch: &str, before: &str) -> String {
    match kind {
        LandUndoKind::Reset => format!("{base} goes back to {}, where it was before. Nothing has been added to {base} since. {branch} is kept.", short(before)),
        LandUndoKind::Revert => format!("{base} has new commits since, so Neko does not move it back. It adds one new commit on {base} that undoes this landing. Nothing is rewritten. {branch} is kept."),
    }
}

/// The question before a merge card's Merge: it names the branches.
pub fn merge_question(branches: &[String], into: &str) -> String {
    format!("Merge {} into {into}?", branches.join(" and "))
}

/// The question before landing, naming both branches.
pub fn land_question(how: LandHow, branch: &str, base: &str) -> String {
    match how {
        LandHow::Merge => format!("Merge {branch} into {base}?"),
        LandHow::Squash => format!("Squash {branch} into {base}?"),
    }
}

/// The card's title: "Kitten 1 and 2 committed on 2 branches".
pub fn card_title(kittens: &[MergeKitten]) -> String {
    let numbers: Vec<&str> = kittens.iter().map(|k| k.number.as_str()).collect();
    let who = match numbers.as_slice() {
        [] => "Kittens".to_owned(),
        [one] => format!("Kitten {one}"),
        [first @ .., last] => format!("Kitten {} and {last}", first.join(", ")),
    };
    let branches = match kittens.len() {
        1 => "1 branch".to_owned(),
        n => format!("{n} branches"),
    };
    format!("{who} committed on {branches}")
}

/// The need-id of a merge conflict waiting on the person.
pub fn need_id(part: &PartId) -> String {
    format!("merge:{}", part.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(n: &str) -> MergeKitten {
        MergeKitten { number: n.into(), branch: format!("neko/4f2a-{n}"), commits: 1 }
    }

    #[test]
    fn the_card_and_the_row_say_who_what_and_where() {
        assert_eq!(card_title(&[k("1")]), "Kitten 1 committed on 1 branch");
        assert_eq!(card_title(&[k("1"), k("2")]), "Kitten 1 and 2 committed on 2 branches");
        assert_eq!(card_title(&[k("1"), k("2"), k("3")]), "Kitten 1, 2 and 3 committed on 3 branches");
        let land = Land { task: TaskId("t".into()), branch: "neko/4f2a".into(), base: "main".into(), ahead: 3, conflicts: vec!["a.txt".into(), "b.txt".into()], why: None };
        assert_eq!(land.words(), "neko/4f2a \u{b7} 3 commits ahead of main");
        assert_eq!(land.conflict_words().as_deref(), Some("Conflicts in 2 files"));
        assert_eq!(land_question(LandHow::Squash, "neko/4f2a", "main"), "Squash neko/4f2a into main?");
        assert_eq!(merge_question(&["neko/4f2a-1".into(), "neko/4f2a-2".into()], "neko/4f2a"), "Merge neko/4f2a-1 and neko/4f2a-2 into neko/4f2a?");
    }
}
