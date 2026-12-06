//! Neko commits itself (docs/knowledge/commit.md, protocol 37): the sheet's suggested message, written from the thread's title and
//! the files with no model, and what the person is shown before pressing Commit.

use serde::{Deserialize, Serialize};

use crate::{DiffFile, TaskId};

/// The longest first line of a suggested message.
pub const SUBJECT_MAX: usize = 60;

/// What a commit would hold: the files that are uncommitted in the thread's folder (generated files left out, as Changes counts them),
/// and the message Neko suggests. `None` as a reply: nothing to commit, or the thread has no folder that can be committed in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitPlan {
    pub task: TaskId,
    /// The branch the commit goes on.
    pub branch: String,
    /// It is a branch Neko made for the thread (`neko/...`). On any other branch (the person's own folder) the request must name it.
    pub own: bool,
    /// The suggested first line, editable.
    pub message: String,
    /// Exactly the files that go in, in review order.
    pub files: Vec<DiffFile>,
    /// New generated files that stay out (`__pycache__`, `.DS_Store`, ...).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub generated: u32,
    /// Why Commit cannot be pressed now, in words ("Neko is working on this thread.").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The question before committing on a branch that is not Neko's own.
pub fn branch_question(branch: &str) -> String {
    format!("Commit on {branch}?")
}

const POLITE: [&str; 9] = ["please ", "can you ", "could you ", "would you ", "can we ", "i want you to ", "i'd like you to ", "i need you to ", "let's "];
const QUESTIONS: [&str; 9] = ["how ", "why ", "what ", "where ", "when ", "which ", "is ", "are ", "does "];
const CLAUSE_ENDS: [&str; 7] = [", ", " and then ", " then ", ". ", "; ", " (", " so that "];
const JOINING: [&str; 11] = ["a", "an", "the", "and", "or", "to", "for", "of", "in", "on", "with"];

/// A suggested first line, with no model: the thread's short title when it reads as a change (an instruction, not a question, cut at a
/// clause or a word to fit [`SUBJECT_MAX`]); otherwise what the files say ("Add multiply.py", "Update calc.py and test_calc.py").
pub fn suggest_message(title: &str, files: &[DiffFile]) -> String {
    from_title(title).unwrap_or_else(|| from_files(files))
}

/// The title as a first line, when it reads as a change (see [`suggest_message`]); a pull request's title uses the same rule.
pub fn title_of(title: &str) -> Option<String> {
    from_title(title)
}

fn from_title(title: &str) -> Option<String> {
    let mut t = title.lines().next().unwrap_or("").trim().to_owned();
    t = t.trim_end_matches(['\u{2026}', '.', ',', ':', ';', '!', ' ']).trim().to_owned();
    t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut lower = t.to_lowercase();
    while let Some(p) = POLITE.iter().find(|p| lower.starts_with(*p)) {
        t = t[p.len()..].trim().to_owned();
        lower = t.to_lowercase();
    }
    if t.chars().count() < 3 || t.ends_with('?') || QUESTIONS.iter().any(|q| lower.starts_with(q)) || starts_with_path(&t) || states_a_problem(&lower) {
        return None;
    }
    let fits = |s: &str| s.chars().count() <= SUBJECT_MAX;
    if !fits(&t) {
        // The first whole clause, when it says enough; else the words that fit.
        let clause = CLAUSE_ENDS.iter().filter_map(|e| t.find(e)).filter(|&i| i >= 8).min().map(|i| t[..i].trim().to_owned()).filter(|c| fits(c));
        t = match clause {
            Some(c) => c,
            None => {
                let mut cut = String::new();
                for word in t.split(' ') {
                    let next = if cut.is_empty() { word.to_owned() } else { format!("{cut} {word}") };
                    if !fits(&next) {
                        break;
                    }
                    cut = next;
                }
                // A cut that ends on a joining word reads unfinished: "Add a multiply function to calc.py and".
                while let Some((head, last)) = cut.rsplit_once(' ') {
                    if JOINING.contains(&last.to_lowercase().as_str()) {
                        cut = head.to_owned();
                    } else {
                        break;
                    }
                }
                cut
            }
        };
    }
    let t = t.trim_end_matches([',', ':', ';', ' ']).to_owned();
    if t.chars().count() < 3 {
        return None;
    }
    let mut chars = t.chars();
    let first = chars.next()?;
    Some(format!("{}{}", first.to_uppercase(), chars.as_str()))
}

/// A title that begins with a path or a file name ("scripts/failed-tests.py has no tests", "calc.py is broken"): it names a place, not a
/// change, and a path is never capitalised.
fn starts_with_path(title: &str) -> bool {
    let first = title.split_whitespace().next().unwrap_or("").trim_matches(['`', '"', '\'', '(']);
    if first.starts_with(['/', '~']) || first.starts_with("./") || first.starts_with("../") || first.contains('/') {
        return true;
    }
    // "calc.py", "Cargo.toml": a dot with a short extension of letters or digits after it.
    first.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && (1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// A title that says what is wrong instead of what to do ("... has no tests", "login is broken", "upload fails", "doesn't work"). Only the
/// first clause counts: "Fix the flaky test (it fails on slow disks)" is an instruction.
fn states_a_problem(lower: &str) -> bool {
    let first = lower.split([',', '(', ';']).next().unwrap_or(lower);
    const SAYS: [&str; 16] = [" has no ", " have no ", " has not ", " is broken", " are broken", " is missing", " are missing", " fails", " failing", " doesn't", " does not", " don't", " isn't", " not working", " crashes", " keeps failing"];
    SAYS.iter().any(|p| first.contains(p)) || first.starts_with("no ")
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn from_files(files: &[DiffFile]) -> String {
    use crate::FileStatus::{Added, Deleted};
    let real: Vec<&DiffFile> = files.iter().filter(|f| !f.generated).collect();
    if real.is_empty() {
        return "Update files".to_owned();
    }
    let verb = if real.iter().all(|f| f.status == Added) {
        "Add"
    } else if real.iter().all(|f| f.status == Deleted) {
        "Remove"
    } else {
        "Update"
    };
    // A name alone, unless two files share one: then each with its folder.
    let names: Vec<String> = real.iter().map(|f| if real.len() == 1 || real.iter().filter(|g| base(&g.path) == base(&f.path)).count() > 1 { f.path.clone() } else { base(&f.path).to_owned() }).collect();
    let line = |shown: usize| {
        let list = &names[..shown];
        let rest = names.len() - shown;
        let who = match (list.len(), rest) {
            (1, 0) => list[0].clone(),
            (_, 0) => format!("{} and {}", list[..list.len() - 1].join(", "), list[list.len() - 1]),
            (_, r) => format!("{} and {r} more {}", list.join(", "), if r == 1 { "file" } else { "files" }),
        };
        format!("{verb} {who}")
    };
    (1..=names.len()).rev().map(line).find(|l| l.chars().count() <= SUBJECT_MAX).unwrap_or_else(|| format!("{verb} {} files", names.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FileStatus;

    fn f(path: &str, status: FileStatus) -> DiffFile {
        DiffFile { path: path.into(), old_path: None, status, added: 1, removed: 0, binary: false, old_size: None, new_size: None, old_mode: None, new_mode: None, generated: false }
    }

    #[test]
    fn twenty_titles_each_give_a_first_line_of_at_most_sixty_characters() {
        let files = [f("calc.py", FileStatus::Modified), f("test_calc.py", FileStatus::Modified)];
        let cases = [
            ("Add multiply", "Add multiply"),
            ("add multiply", "Add multiply"),
            ("Add multiply.", "Add multiply"),
            ("Add a multiply(a, b) function to calc.py and a test for it\u{2026}", "Add a multiply(a, b) function to calc.py and a test for it"),
            ("Please add a retry to the sync job", "Add a retry to the sync job"),
            ("Could you fix the login redirect, and then update the docs", "Fix the login redirect, and then update the docs"),
            ("Fix the flaky upload test (it fails on slow disks)", "Fix the flaky upload test (it fails on slow disks)"),
            ("Please rename every setting in the config loader, and then update the docs and the examples", "Rename every setting in the config loader"),
            ("Rename the config loader so that every caller reads it the same way", "Rename the config loader"),
            ("Refactor the settings page into smaller components with shared state and tests", "Refactor the settings page into smaller components"),
            ("How do I add a multiply function?", "Update calc.py and test_calc.py"),
            ("", "Update calc.py and test_calc.py"),
            ("Write the changelog\nand the release notes", "Write the changelog"),
            // Real-looking titles that state a problem or begin with a path: the files say what changed, and a path is never capitalised.
            ("scripts/failed-tests.py has no tests", "Update calc.py and test_calc.py"),
            ("calc.py is broken", "Update calc.py and test_calc.py"),
            ("crates/neko-core/src/lib.rs fails to compile on stable", "Update calc.py and test_calc.py"),
            ("The login page doesn't redirect after sign in", "Update calc.py and test_calc.py"),
            ("Upload keeps failing on large files", "Update calc.py and test_calc.py"),
            ("~/notes/todo.md is missing a heading", "Update calc.py and test_calc.py"),
            ("Is the retry logic correct", "Update calc.py and test_calc.py"),
            ("Cargo.toml does not list the new crate", "Update calc.py and test_calc.py"),
        ];
        for (title, want) in cases {
            let got = suggest_message(title, &files);
            assert_eq!(got, want, "title {title:?}");
            assert!(got.chars().count() <= SUBJECT_MAX, "{got:?} is longer than {SUBJECT_MAX}");
            assert!(!got.contains('\n') && !got.ends_with('.') && !got.ends_with(' '), "{got:?}");
        }
    }

    #[test]
    fn a_path_title_asks_the_files_and_names_an_added_file() {
        let new = [f("scripts/test_failed_tests.py", FileStatus::Added)];
        assert_eq!(suggest_message("scripts/failed-tests.py has no tests", &new), "Add scripts/test_failed_tests.py");
    }

    #[test]
    fn the_files_name_what_was_done_when_the_title_cannot() {
        let one = [f("src/calc.py", FileStatus::Modified)];
        assert_eq!(suggest_message("", &one), "Update src/calc.py", "one file is named with its folder");
        assert_eq!(suggest_message("", &[f("a/mod.rs", FileStatus::Added), f("b/mod.rs", FileStatus::Added)]), "Add a/mod.rs and b/mod.rs");
        assert_eq!(suggest_message("", &[f("OLD.md", FileStatus::Deleted)]), "Remove OLD.md");
        let many: Vec<DiffFile> = (0..9).map(|i| f(&format!("module_number_{i}.py"), FileStatus::Modified)).collect();
        let line = suggest_message("", &many);
        assert!(line.starts_with("Update ") && line.chars().count() <= SUBJECT_MAX && line.contains("more files"), "{line}");
        let mut generated = f("__pycache__/a.pyc", FileStatus::Added);
        generated.generated = true;
        assert_eq!(suggest_message("", &[f("calc.py", FileStatus::Modified), generated]), "Update calc.py", "a generated file is never named");
        assert_eq!(suggest_message("", &[]), "Update files");
    }
}
