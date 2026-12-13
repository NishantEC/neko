//! Cats (docs/knowledge/cats.md): named agents with a face. Since version 21 every cat (a `Cattain` in the code) has its own thread to
//! talk to, its own folder of four files (RULES.md, CLOWDER.md, NOTES.md, DIGEST.md), an optional project, a model and an access mode,
//! and a clowder: the threads it runs. The daemon keeps them; a screen lists and changes them through requests.

use serde::{Deserialize, Serialize};

/// The longest name a cat may have, in characters.
pub const MAX_NAME: usize = 40;
/// The longest purpose line, in characters.
pub const MAX_PURPOSE: usize = 200;
/// The longest standing rules, in bytes (16 KB): the most the person may save in RULES.md or CLOWDER.md.
pub const MAX_RULES: usize = 16 * 1024;
/// The most of a Cattain's file a screen is sent or a run is handed, in bytes (256 KB); a longer file is cut, and says so.
pub const MAX_FILE_READ: usize = 256 * 1024;
/// How many cats may be active at once.
pub const MAX_ACTIVE: usize = 16;

/// A Cattain's own rules: they reach its own thread on every run.
pub const RULES: &str = "RULES.md";
/// What every thread in the cat's clowder reads on every run, verbatim (store 24; it was CREW.md).
pub const CLOWDER: &str = "CLOWDER.md";
/// The code's older name for [`CLOWDER`].
pub const CREW: &str = CLOWDER;
/// The file's name before store 24: Neko renames it to [`CLOWDER`] in a cat's folder, and a screen or an agent that still says it
/// means CLOWDER.md ([`file_name`]).
pub const OLD_CLOWDER: &str = "CREW.md";
/// The Cattain's own plan, which it keeps.
pub const NOTES: &str = "NOTES.md";
/// What happened, which it keeps for the person.
pub const DIGEST: &str = "DIGEST.md";
/// A Cattain's four files, in the order they are listed.
pub const FILES: &[&str] = &[RULES, CLOWDER, NOTES, DIGEST];

/// A file's name as it is now: CREW.md, its name before store 24, is CLOWDER.md.
pub fn file_name(name: &str) -> &str {
    if name == OLD_CLOWDER { CLOWDER } else { name }
}

/// Whether the person may save `name` from a screen (RULES.md and CLOWDER.md). NOTES.md and DIGEST.md are the cat's to write; a
/// screen reads them.
pub fn editable(name: &str) -> bool {
    let name = file_name(name);
    name == RULES || name == CLOWDER
}

/// The models a Cattain's Profile offers, as the CLI's aliases (`claude --model`), with their words. Any other name the daemon is
/// given is kept and passed as it is.
pub const MODELS: &[(&str, &str)] = &[("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];

/// The faces a cat may have, by id. The app draws each; the ids are the contract.
pub const FACES: &[&str] = &["tabby", "ginger", "tuxedo", "calico", "siamese", "void", "snow", "smoke"];

/// The three cats older installs started with (miso, mochi, tofu): their fixed ids, names and faces. Neko makes none any more (store
/// 37); the migrations that retire the unused ones know them by these ids.
pub const STARTERS: &[(&str, &str, &str)] = &[("cat_miso", "miso", "ginger"), ("cat_mochi", "mochi", "snow"), ("cat_tofu", "tofu", "calico")];

/// The names a Cattain an agent makes is given when the agent names none, in this order: the first no cat has (retired ones too,
/// compared without case). Past the end, the first with the lowest free number after it ("yuzu 2").
pub const NAME_POOL: &[&str] = &[
    "yuzu", "kuro", "sesame", "azuki", "kinako", "nori", "ume", "sumi", "hana", "momo", "sora", "mikan", "shiro", "kabu", "ponzu", "daifuku", "kiku", "kumo", "taro",
    "natsu",
];

/// A named agent with a face, its own thread and its own files: a Cattain (version 21).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cat {
    /// `cat_` and a name for a starter cat, else `cat_` and 26 letters and digits.
    pub id: String,
    /// 1 to 40 characters, one line, unique among all cats (retired ones too), compared without case.
    pub name: String,
    /// One of [`FACES`].
    pub face: String,
    /// A short line about what it is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// Its project (a workspace's id), when it has one: its own thread may read the project's folder (`--add-dir`), and a crew
    /// thread started from it is made there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// Its own thread (version 21): the conversation the person has with it. Every cat has one once the daemon has opened its store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<crate::TaskId>,
    /// The model its own thread asks for (`--model`: an alias such as `sonnet`, or a full name). None: the CLI's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The access its own thread runs with. None: the mode in Settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<crate::PermissionMode>,
    pub created_ms: i64,
    /// When it was retired: its threads stay readable; it takes no new crew until it is brought back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired_ms: Option<i64>,
    /// The thread whose agent suggested it with Neko's `make_cattain` and whose person pressed Make cat (version 22; a suggestion since 56). None: made by hand, or a starter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_in: Option<crate::TaskId>,
    /// The mode for runs Neko starts by itself for it (version 27): its rounds, the crew threads its agent starts, wakes and kittens.
    /// None: "Ask before risky steps", or Full access when Settings say Full access ([`away_mode`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub away: Option<crate::PermissionMode>,
    /// The projects (workspace ids) besides its own it may start crew threads in (version 27): "May start work in" on its Profile.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub may_start_in: Vec<String>,
}

impl Cat {
    /// Not retired: it takes new work.
    pub fn is_active(&self) -> bool {
        self.retired_ms.is_none()
    }
}

/// One of a Cattain's files as it is now (`get_cattain_file`, `save_cattain_file`, `restore_cattain_file`, and the
/// `cattain_file_changed` event when it changed, by the person or by the Cattain).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CattainFile {
    /// The Cattain's id.
    pub cat: String,
    /// One of [`FILES`].
    pub name: String,
    /// Its words, at most [`MAX_FILE_READ`] bytes of them.
    pub text: String,
    /// The file was longer and `text` is cut.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
    /// One earlier version is kept: Restore previous puts it back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub previous: bool,
    /// When it last changed (saved, restored, or written by the Cattain) as Neko saw it; None: never since it was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_ms: Option<i64>,
    /// Where it is on disk (Reveal in Finder).
    pub path: String,
    /// The person may save it ([`editable`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub editable: bool,
    /// What the Cattain wrote that waits for the person (version 27): RULES.md and CLOWDER.md change only when the person applies it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed: Option<String>,
}

/// Where a cat an agent suggested stands (`PartBody::CatSuggestion`, version 56).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SuggestState {
    /// The person has not answered.
    Waiting,
    /// Make cat: the cat is `cat` (its id).
    Made { cat: String },
    /// Not now.
    NotNow,
}

/// A suggestion's id in Needs you: `suggest:<part id>`.
pub fn suggestion_need_id(part: &crate::PartId) -> String {
    format!("suggest:{}", part.0)
}

/// A Cattain's edit of its RULES.md or CLOWDER.md, waiting for the person (version 27).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub cat: String,
    /// RULES.md or CLOWDER.md.
    pub file: String,
    /// The file as it is, and as the Cattain wrote it.
    pub current: String,
    pub proposed: String,
    /// The change, line by line.
    pub lines: Vec<DiffLine>,
    pub since_ms: i64,
}

/// One line of a proposal's change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Same,
    Added,
    Removed,
}

/// The change from `a` to `b`, line by line (the longest common run of lines kept; at most 400 lines each way are compared, the rest
/// shown as removed and added).
pub fn line_diff(a: &str, b: &str) -> Vec<DiffLine> {
    let x: Vec<&str> = a.lines().collect();
    let y: Vec<&str> = b.lines().collect();
    let (n, m) = (x.len().min(400), y.len().min(400));
    // lcs[i][j]: the longest common run of x[i..n] and y[j..m].
    let mut lcs = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if x[i] == y[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let line = |kind, t: &str| DiffLine { kind, text: t.to_owned() };
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        if x[i] == y[j] {
            out.push(line(DiffKind::Same, x[i]));
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            out.push(line(DiffKind::Removed, x[i]));
            i += 1;
        } else {
            out.push(line(DiffKind::Added, y[j]));
            j += 1;
        }
    }
    out.extend(x[i..].iter().map(|t| line(DiffKind::Removed, t)));
    out.extend(y[j..].iter().map(|t| line(DiffKind::Added, t)));
    out
}

/// The mode a run Neko starts by itself for this Cattain runs in (version 27): its own `away`, else "Ask before risky steps" (Full
/// access when Settings say Full access), never wider than `cap`, the mode the same thread runs in when the person writes to it.
pub fn away_mode(settings: crate::PermissionMode, away: Option<crate::PermissionMode>, cap: crate::PermissionMode) -> crate::PermissionMode {
    use crate::PermissionMode::{Ask, Follow, Full};
    let rank = |m: crate::PermissionMode| match m {
        Ask => 0,
        Follow => 1,
        Full => 2,
    };
    let base = away.unwrap_or(if settings == Full { Full } else { Ask });
    if rank(base) <= rank(cap) { base } else { cap }
}

/// The version of a block's words (a Cattain's RULES.md, its CLOWDER.md): FNV-1a (64 bits) of their bytes, as 16 hex digits. It
/// only tells versions apart; it is not a secret and not a check against tampering.
pub fn rules_hash(rules: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in rules.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The words a Cattain sends a thread of its crew with Neko's `message_crew` (version 23), as the thread's agent reads them and its
/// transcript keeps them: inside `<neko-from>`, so neither the agent nor the person reads them as the person's.
pub fn from_cattain(name: &str, text: &str) -> String {
    format!("<neko-from cat=\"{}\">\n{}\n</neko-from>", name.replace('"', "'"), text.trim_end())
}

/// The cat's name and its words, when a message is one from a cat ([`from_cattain`]). Before store 24 the tag said `cattain=`; a
/// transcript keeps those words, so they read back too.
pub fn read_from_cattain(message: &str) -> Option<(&str, &str)> {
    let rest = message.strip_prefix("<neko-from cat=\"").or_else(|| message.strip_prefix("<neko-from cattain=\""))?;
    let (name, rest) = rest.split_once("\">\n")?;
    let words = rest.strip_suffix("\n</neko-from>")?;
    Some((name, words))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_tells_versions_apart_and_is_stable() {
        assert_eq!(rules_hash(""), "cbf29ce484222325");
        assert_eq!(rules_hash("a"), "af63dc4c8601ec8c");
        assert_ne!(rules_hash("Write tests first."), rules_hash("Write tests first. "));
        assert!(STARTERS.iter().all(|(_, _, f)| FACES.contains(f)));
    }

    #[test]
    fn a_message_from_a_cat_reads_back_in_the_old_form_too() {
        assert_eq!(read_from_cattain("<neko-from cattain=\"miso\">\nmerge them\n</neko-from>"), Some(("miso", "merge them")));
        assert_eq!(read_from_cattain(&from_cattain("miso", "merge them")), Some(("miso", "merge them")));
    }

    #[test]
    fn only_rules_and_crew_are_the_persons_to_save() {
        assert!(editable(RULES) && editable(CLOWDER) && editable(OLD_CLOWDER));
        assert_eq!(file_name("CREW.md"), "CLOWDER.md");
        assert!(!editable(NOTES) && !editable(DIGEST) && !editable("reports/a.md"));
        assert_eq!(FILES, &["RULES.md", "CLOWDER.md", "NOTES.md", "DIGEST.md"]);
    }
}
