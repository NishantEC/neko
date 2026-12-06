//! Pull requests (docs/knowledge/pull-requests.md, protocol 50): a thread opens one through the person's own `gh`, shows it as a card
//! and wakes when CI results, review comments or a conflict arrive. Neko never merges one. This file holds the shapes both sides read:
//! the sheet's plan, the card's state, the per-project settings, and the words written with no model (the title, the body, the lines).

use serde::{Deserialize, Serialize};

use crate::TaskId;

/// What to do when one kind of news arrives. Capy's words: React or Ignore.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reaction {
    /// Wake the thread with a note and the details.
    #[default]
    React,
    /// Only show it on the card.
    Ignore,
}

/// A project's pull request settings (Project page). The defaults: ready for review (not a draft), React to all three, look every
/// minute, never push by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrSettings {
    /// Open as a draft (remembered from the last press of Open).
    #[serde(default)]
    pub draft: bool,
    /// CI results: a check failed on the newest commit.
    #[serde(default)]
    pub ci: Reaction,
    /// Review comments: a new comment or a review that asks for changes.
    #[serde(default)]
    pub review: Reaction,
    /// Conflict response: the pull request no longer merges into its base.
    #[serde(default)]
    pub conflicts: Reaction,
    /// How often to look while the app runs, in seconds (it backs off when nothing changes).
    #[serde(default = "default_interval")]
    pub interval_secs: u64,
    /// Push the thread's new commits to the pull request by itself (off: pushing is outward, the person presses Push).
    #[serde(default)]
    pub auto_push: bool,
}

pub const INTERVAL_DEFAULT: u64 = 60;
pub const INTERVAL_MIN: u64 = 30;
pub const INTERVAL_MAX: u64 = 3_600;

fn default_interval() -> u64 {
    INTERVAL_DEFAULT
}

impl Default for PrSettings {
    fn default() -> Self {
        PrSettings { draft: false, ci: Reaction::React, review: Reaction::React, conflicts: Reaction::React, interval_secs: INTERVAL_DEFAULT, auto_push: false }
    }
}

impl PrSettings {
    /// The interval kept within its limits.
    pub fn clamped(mut self) -> Self {
        self.interval_secs = self.interval_secs.clamp(INTERVAL_MIN, INTERVAL_MAX);
        self
    }
}

/// Where a pull request stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrState {
    Open,
    Draft,
    Merged,
    Closed,
}

impl PrState {
    pub fn word(self) -> &'static str {
        match self {
            PrState::Open => "Open",
            PrState::Draft => "Draft",
            PrState::Merged => "Merged",
            PrState::Closed => "Closed",
        }
    }

    /// Merged or closed: nothing more to watch.
    pub fn over(self) -> bool {
        matches!(self, PrState::Merged | PrState::Closed)
    }
}

/// The checks as a whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrChecks {
    /// No checks (or not read yet).
    #[default]
    None,
    Pending,
    Passing,
    Failing,
}

impl PrChecks {
    pub fn word(self) -> &'static str {
        match self {
            PrChecks::None => "No checks",
            PrChecks::Pending => "Checks pending",
            PrChecks::Passing => "Checks passing",
            PrChecks::Failing => "Checks failing",
        }
    }
}

/// What reviewers decided.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrReview {
    #[default]
    None,
    Approved,
    ChangesRequested,
    Required,
}

impl PrReview {
    pub fn word(self) -> &'static str {
        match self {
            PrReview::None => "No review yet",
            PrReview::Approved => "Approved",
            PrReview::ChangesRequested => "Changes requested",
            PrReview::Required => "Review required",
        }
    }
}

/// A pull request as the card and the Overview's row show it. Kept in the thread's part, and changed in place at each look.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    /// Neko's id for it (`pr_…`).
    pub id: String,
    /// `acme/web`.
    pub repo: String,
    pub number: u64,
    pub url: String,
    /// The thread's branch, and the one the pull request goes into.
    pub branch: String,
    pub base: String,
    pub state: PrState,
    #[serde(default)]
    pub checks: PrChecks,
    #[serde(default)]
    pub review: PrReview,
    /// It no longer merges into its base.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub conflicts: bool,
    /// The newest commit GitHub has (7 characters).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub head: String,
    /// The names of the checks failing now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failing: Vec<String>,
    /// Neko looks at it every so often while the app runs.
    #[serde(default)]
    pub watching: bool,
    /// Commits on the thread's branch that GitHub does not have yet (what Push would send).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unpushed: u32,
    /// When it was last looked at (ms), and how it was last pushed or looked at wrongly, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looked_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
    /// Why Push cannot be pressed now ("Neko is working on this thread.").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_why: Option<String>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl PullRequest {
    /// "acme/web#12".
    pub fn name(&self) -> String {
        format!("{}#{}", self.repo, self.number)
    }

    /// The card's line: "Opened acme/web#12 · Draft", "Merged acme/web#12", "Closed acme/web#12".
    pub fn line(&self) -> String {
        match self.state {
            PrState::Merged => format!("Merged {}", self.name()),
            PrState::Closed => format!("Closed {}", self.name()),
            s => format!("Opened {} \u{b7} {}", self.name(), s.word()),
        }
    }

    /// The Overview row's second line: "Checks failing · Changes requested · Conflicts".
    pub fn status_words(&self) -> String {
        if self.state.over() {
            return self.state.word().to_owned();
        }
        let mut v = vec![self.state.word().to_owned(), self.checks.word().to_owned()];
        if self.review != PrReview::None {
            v.push(self.review.word().to_owned());
        }
        if self.conflicts {
            v.push("Conflicts with the base".to_owned());
        }
        v.join(" \u{b7} ")
    }

    /// Whether Push is offered: commits GitHub lacks, and the pull request is still open.
    pub fn can_push(&self) -> bool {
        self.unpushed > 0 && !self.state.over()
    }
}

/// What the sheet shows before Open is pressed (answers `pr_plan`). `None` as a reply: no offer at all (the thread has no branch of its
/// own, no commits, no GitHub remote, or it already has a pull request that is not over).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrPlan {
    pub task: TaskId,
    /// The thread's branch (`neko/ab12`), the remote it goes to (`origin`) and the repository on GitHub (`acme/web`).
    pub branch: String,
    pub remote: String,
    pub repo: String,
    /// The branch the pull request goes into, and the others it could.
    pub base: String,
    #[serde(default)]
    pub bases: Vec<String>,
    /// Written with no model, from the thread's title, commits and files; the person edits the title.
    pub title: String,
    pub body: String,
    /// The project's remembered choice.
    pub draft: bool,
    pub commits: u32,
    /// Why Open cannot be pressed now, in words ("gh is not signed in: run gh auth login in Terminal.").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

impl PrPlan {
    /// What pressing Open does, said plainly: "Pushes neko/abc to origin and opens a pull request on github.com/acme/web".
    pub fn will(&self, branch: &str, base: &str) -> String {
        format!("Pushes {branch} to {} and opens a pull request into {base} on github.com/{}.", self.remote, self.repo)
    }
}

/// What the app asks gh for, spelled once so a test can see that Neko never asks it to merge. Every verb Neko runs is one of these.
pub const GH_VERBS: [&str; 5] = ["auth token", "pr create", "pr view", "pr checks", "run view"];

/// `acme/web` from a git remote URL, when it is a GitHub one: `https://github.com/acme/web.git`, `git@github.com:acme/web`,
/// `ssh://git@github.com/acme/web.git`. Other hosts give None.
pub fn repo_of_remote(url: &str) -> Option<String> {
    let u = url.trim();
    let rest = u
        .strip_prefix("https://github.com/")
        .or_else(|| u.strip_prefix("http://github.com/"))
        .or_else(|| u.strip_prefix("ssh://git@github.com/"))
        .or_else(|| u.strip_prefix("git@github.com:"))
        .or_else(|| u.strip_prefix("git://github.com/"))?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = rest.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    if parts.next().is_some() || owner.is_empty() || name.is_empty() {
        return None;
    }
    let ok = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (ok(owner) && ok(name)).then(|| format!("{owner}/{name}"))
}

/// The pull request number in the address `gh pr create` prints: `https://github.com/acme/web/pull/12` gives 12.
pub fn number_of_url(text: &str) -> Option<(u64, String)> {
    text.split_whitespace().rev().find_map(|w| {
        let (_, n) = w.rsplit_once("/pull/")?;
        let n: u64 = n.trim_end_matches('/').parse().ok()?;
        Some((n, w.to_owned()))
    })
}

/// A title and a body, with no model: the thread's title when it reads as a change, else the one commit's subject, else what the files
/// say; the body lists the commits and the changed files.
pub fn suggest(title: &str, subjects: &[String], files: &[String]) -> (String, String) {
    let from_title = crate::commit::title_of(title);
    let heading = match (from_title, subjects) {
        (Some(t), _) => t,
        (None, [one]) => one.clone(),
        (None, []) => "Update".to_owned(),
        (None, many) => format!("{} and {} more", many[0], many.len() - 1),
    };
    let heading: String = heading.chars().take(72).collect();
    let mut body = String::new();
    if !subjects.is_empty() {
        body.push_str("## Changes\n");
        for s in subjects.iter().take(12) {
            body.push_str(&format!("- {s}\n"));
        }
        if subjects.len() > 12 {
            body.push_str(&format!("- and {} more commits\n", subjects.len() - 12));
        }
    }
    if !files.is_empty() {
        body.push_str("\n## Files\n");
        for f in files.iter().take(15) {
            body.push_str(&format!("- `{f}`\n"));
        }
        if files.len() > 15 {
            body.push_str(&format!("- and {} more files\n", files.len() - 15));
        }
    }
    body.push_str("\nOpened from Neko.");
    (heading, body.trim_start().to_owned())
}

/// The centred note's first line for news: "CI failing on #12 at 3e9b07c", "New review comments on #12", "Conflicts on #12".
pub fn headline(kind: News, number: u64, head: &str) -> String {
    match kind {
        News::Ci => format!("CI failing on #{number} at {head}"),
        News::Review => format!("New review comments on #{number}"),
        News::Conflicts => format!("#{number} conflicts with its base"),
    }
}

/// The three kinds of news a pull request wakes a thread for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum News {
    Ci,
    Review,
    Conflicts,
}

impl News {
    pub fn name(self) -> &'static str {
        match self {
            News::Ci => "ci",
            News::Review => "review",
            News::Conflicts => "conflicts",
        }
    }
}

/// The run of a short id: 7 characters.
pub fn short(sha: &str) -> String {
    sha.chars().take(7).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_github_remote_gives_its_repository_and_nothing_else_does() {
        for u in ["https://github.com/acme/web.git", "https://github.com/acme/web", "git@github.com:acme/web.git", "ssh://git@github.com/acme/web.git", "https://github.com/acme/web/"] {
            assert_eq!(repo_of_remote(u).as_deref(), Some("acme/web"), "{u}");
        }
        for u in ["https://gitlab.com/acme/web.git", "/Users/example/web.git", "git@github.com:acme", "https://github.com/acme/web/extra/x", "https://github.com.evil.test/acme/web", ""] {
            assert_eq!(repo_of_remote(u), None, "{u}");
        }
    }

    #[test]
    fn the_number_comes_from_the_address_gh_prints() {
        assert_eq!(number_of_url("\nhttps://github.com/acme/web/pull/12\n"), Some((12, "https://github.com/acme/web/pull/12".into())));
        assert_eq!(number_of_url("Creating pull request for neko/ab12 into main in acme/web\n\nhttps://github.com/acme/web/pull/7"), Some((7, "https://github.com/acme/web/pull/7".into())));
        assert_eq!(number_of_url("nothing here"), None);
    }

    #[test]
    fn the_title_and_body_are_written_from_the_thread() {
        let (t, b) = suggest("Add multiply to the calculator", &["Add multiply".into(), "Test multiply".into()], &["calc.py".into(), "test_calc.py".into()]);
        assert_eq!(t, "Add multiply to the calculator");
        assert!(b.starts_with("## Changes\n- Add multiply\n- Test multiply\n"), "{b}");
        assert!(b.contains("## Files\n- `calc.py`\n- `test_calc.py`\n") && b.ends_with("Opened from Neko."), "{b}");
        // A title that says what is wrong is not a title: the one commit's subject is.
        let (t, _) = suggest("why does calc fail?", &["Fix the divide by zero".into()], &[]);
        assert_eq!(t, "Fix the divide by zero");
        let (t, _) = suggest("is it broken", &["Fix a".into(), "Fix b".into(), "Fix c".into()], &[]);
        assert_eq!(t, "Fix a and 2 more");
    }

    #[test]
    fn the_card_and_the_row_say_where_it_stands() {
        let mut pr = PullRequest {
            id: "pr_1".into(),
            repo: "acme/web".into(),
            number: 12,
            url: "https://github.com/acme/web/pull/12".into(),
            branch: "neko/ab12".into(),
            base: "main".into(),
            state: PrState::Draft,
            checks: PrChecks::Failing,
            review: PrReview::ChangesRequested,
            conflicts: true,
            head: "3e9b07c".into(),
            failing: vec!["test".into()],
            watching: true,
            unpushed: 0,
            looked_ms: None,
            trouble: None,
            push_why: None,
        };
        assert_eq!(pr.line(), "Opened acme/web#12 \u{b7} Draft");
        assert_eq!(pr.status_words(), "Draft \u{b7} Checks failing \u{b7} Changes requested \u{b7} Conflicts with the base");
        assert!(!pr.can_push());
        pr.unpushed = 2;
        assert!(pr.can_push());
        pr.state = PrState::Merged;
        assert_eq!(pr.line(), "Merged acme/web#12");
        assert!(!pr.can_push(), "nothing to push to a merged one");
        assert_eq!(headline(News::Ci, 12, "3e9b07c"), "CI failing on #12 at 3e9b07c");
    }

    #[test]
    fn neko_never_asks_gh_to_merge() {
        assert!(GH_VERBS.iter().all(|v| !v.contains("merge") && !v.contains("close") && !v.contains("edit")));
    }
}
