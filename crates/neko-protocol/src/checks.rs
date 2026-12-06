//! Checks (docs/knowledge/checks.md): the project's own commands (typecheck, lint, test) that Neko runs after a run that changed files,
//! the Proof card that says honestly which ran and how each ended, and the words sent back to the agent when one failed.
//!
//! Nothing here runs anything. The words are built in one place so the daemon, the screens and the tests say the same thing.

use serde::{Deserialize, Serialize};

/// The most rounds of "a check failed, the agent tried again" in a row. The third failure goes to the person.
pub const MAX_ROUNDS: u32 = 3;
/// The longest one check may run, unless the project says otherwise (seconds).
pub const DEFAULT_TIMEOUT_SECS: u64 = 600;
/// The shortest and longest a project may set (seconds).
pub const MIN_TIMEOUT_SECS: u64 = 5;
pub const MAX_TIMEOUT_SECS: u64 = 4 * 3600;
/// How many last lines of a check's output are kept and sent back.
pub const KEEP_LINES: usize = 150;
/// The most bytes of output kept for one check.
pub const KEEP_BYTES: usize = 24 * 1024;
/// The most checks a project lists.
pub const MAX_CHECKS: usize = 12;

/// Where a check came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckSource {
    /// A `typecheck`, `lint` or `test` script in package.json.
    Package,
    /// Cargo.toml.
    Cargo,
    /// A `test` or `check` target in a Makefile.
    Make,
    /// pyproject.toml or pytest's own config.
    Python,
    /// The person wrote it on the Project page. A person's list always wins over what Neko reads.
    Person,
}

impl CheckSource {
    /// "package.json", for the line under a check.
    pub fn words(self) -> &'static str {
        match self {
            CheckSource::Package => "package.json",
            CheckSource::Cargo => "Cargo.toml",
            CheckSource::Make => "Makefile",
            CheckSource::Python => "pytest",
            CheckSource::Person => "yours",
        }
    }
}

/// One command a project is checked with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCheck {
    /// Stable for a command: `pkg:lint`, `cargo:test`, or `own:<n>` for the person's.
    pub id: String,
    /// What the card calls it: `lint`.
    pub name: String,
    /// The command line, run by `sh -c` in the thread's folder.
    pub command: String,
    pub source: CheckSource,
    pub enabled: bool,
}

/// What a project's Checks section shows (answers `get_checks` and every change to it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectChecks {
    pub workspace: String,
    /// Checks run after a run only when the person turned them on for this project (the default is off: they run code the person
    /// did not write this minute).
    pub on: bool,
    /// The first-run offer was already made once.
    #[serde(default)]
    pub offered: bool,
    /// The list is the person's own (it replaces what Neko reads).
    #[serde(default)]
    pub custom: bool,
    /// What each may take, in seconds.
    pub timeout_secs: u64,
    pub checks: Vec<ProjectCheck>,
}

/// How one check ended, or where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    /// Not started yet.
    Waiting,
    Running,
    Passed,
    /// It ended with a code other than 0.
    Failed,
    /// It ran past the limit and was ended.
    TimedOut,
    /// Stop was pressed (or the daemon quit).
    Stopped,
    /// It could not start (a program that is not there).
    Broken,
}

impl CheckState {
    pub fn bad(self) -> bool {
        matches!(self, CheckState::Failed | CheckState::TimedOut | CheckState::Broken)
    }
}

/// One check's result inside a Proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckResult {
    pub name: String,
    pub command: String,
    pub state: CheckState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<i32>,
    /// How long it took, in milliseconds (so far, while it runs).
    #[serde(default)]
    pub ms: u64,
    /// The last [`KEEP_LINES`] lines of what it printed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output: String,
    /// Files this check wrote or changed (a formatter): "lint changed 3 files". Zero for a check that changes nothing.
    #[serde(default)]
    pub changed: u32,
}

/// Where a Proof stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofState {
    /// The one quiet offer: this project has checks and they are off. `results` hold their names only.
    Offer,
    /// Checks are running: `current` of the results.
    Running,
    /// Every check ended.
    Done,
}

/// The card a run that had checks ends with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    pub state: ProofState,
    /// Which try this is, from 1; at most [`MAX_ROUNDS`]. Round 2 ran after the agent was told round 1's failure.
    pub round: u32,
    /// Which check is running, from 1.
    #[serde(default)]
    pub current: u32,
    pub results: Vec<CheckResult>,
    /// The offer was answered (the card keeps its words, without buttons).
    #[serde(default)]
    pub answered: bool,
}

impl Proof {
    /// The card's one line: "Running checks · lint (2 of 3)", "Checks passed", "1 of 3 failed". Honest: only what the results say.
    pub fn headline(&self) -> String {
        let total = self.results.len();
        match self.state {
            ProofState::Offer => {
                let names: Vec<&str> = self.results.iter().map(|r| r.name.as_str()).collect();
                format!("Neko can run this project's checks after each run: {}", names.join(", "))
            }
            ProofState::Running => {
                let r = self.results.get((self.current as usize).saturating_sub(1));
                format!("Running checks · {} ({} of {})", r.map_or("", |r| r.name.as_str()), self.current.max(1), total)
            }
            ProofState::Done => {
                let ran: Vec<&CheckResult> = self.results.iter().filter(|r| r.state != CheckState::Waiting).collect();
                let bad = ran.iter().filter(|r| r.state.bad()).count();
                if ran.iter().any(|r| r.state == CheckState::Stopped) {
                    return format!("Checks stopped · {} of {} ran", ran.iter().filter(|r| r.state != CheckState::Stopped).count(), total);
                }
                if bad == 0 {
                    if total == 1 { "Check passed".to_owned() } else { "Checks passed".to_owned() }
                } else {
                    format!("{bad} of {total} failed")
                }
            }
        }
    }

    /// Every check ran and passed.
    pub fn passed(&self) -> bool {
        self.state == ProofState::Done && !self.results.is_empty() && self.results.iter().all(|r| r.state == CheckState::Passed)
    }

    /// The results that failed.
    pub fn failures(&self) -> impl Iterator<Item = &CheckResult> {
        self.results.iter().filter(|r| r.state.bad())
    }
}

impl CheckResult {
    /// "3.2 s", "1 min 4 s", "412 ms".
    pub fn took(&self) -> String {
        duration_words(self.ms)
    }

    /// "lint changed 3 files" for a check that wrote files.
    pub fn changed_words(&self) -> Option<String> {
        (self.changed > 0).then(|| format!("{} changed {} {}", self.name, self.changed, if self.changed == 1 { "file" } else { "files" }))
    }
}

/// "412 ms", "3.2 s", "1 min 4 s".
pub fn duration_words(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.1} s", ms as f64 / 1000.0)
    } else {
        format!("{} min {} s", ms / 60_000, (ms % 60_000) / 1000)
    }
}

/// The last [`KEEP_LINES`] lines (and at most [`KEEP_BYTES`]) of `text`, with a first line saying how much was left out.
pub fn trim_output(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let skip = lines.len().saturating_sub(KEEP_LINES);
    let mut kept = lines[skip..].join("\n");
    let mut left_out = skip;
    if kept.len() > KEEP_BYTES {
        let mut cut = kept.len() - KEEP_BYTES;
        while !kept.is_char_boundary(cut) {
            cut += 1;
        }
        // Start at a whole line.
        let at = kept[cut..].find('\n').map_or(cut, |i| cut + i + 1);
        left_out += kept[..at].lines().count();
        kept = kept[at..].to_owned();
    }
    if left_out > 0 { format!("… {left_out} earlier lines left out\n{kept}") } else { kept }
}

/// The follow-up the agent is sent when checks failed: each failing command, its exit code and the end of its output.
pub fn failure_message(proof: &Proof) -> String {
    let mut out = format!(
        "Neko ran this project's checks after your last turn and {} did not pass. Fix what they report, then stop; Neko will run them again after your turn (round {} of {}).",
        if proof.failures().count() == 1 { "one" } else { "some" },
        proof.round + 1,
        MAX_ROUNDS
    );
    for r in proof.failures() {
        let how = match r.state {
            CheckState::TimedOut => format!("ran past its time limit ({})", r.took()),
            CheckState::Broken => "could not start".to_owned(),
            _ => format!("exit code {}", r.exit.map_or_else(|| "unknown".to_owned(), |c| c.to_string())),
        };
        out.push_str(&format!("\n\n$ {}\n({how})\n{}", r.command, trim_output(&r.output)));
    }
    out
}

/// What Needs you says when the third try failed: the failing names and the end of the first failure's output, short.
pub fn giving_up_next(proof: &Proof) -> String {
    let names: Vec<&str> = proof.failures().map(|r| r.name.as_str()).collect();
    let tail: Vec<&str> = proof.failures().next().map(|r| r.output.lines().rev().take(8).collect::<Vec<_>>()).unwrap_or_default();
    let tail: Vec<&str> = tail.into_iter().rev().collect();
    let mut s = format!("Still failing: {}.", names.join(", "));
    if !tail.is_empty() {
        let body = tail.join("\n");
        let body: String = body.chars().take(600).collect();
        s.push('\n');
        s.push_str(&body);
    }
    s
}

/// What the person picks on a thread whose checks kept failing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChecksAnswer {
    /// Run the checks again now; if they fail, the agent gets three more tries.
    TryAgain,
    /// Stop asking: the thread goes back to Done, the card keeps what failed.
    Leave,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(name: &str, state: CheckState, output: &str) -> CheckResult {
        CheckResult { name: name.into(), command: format!("npm run {name}"), state, exit: (state == CheckState::Failed).then_some(1), ms: 1200, output: output.into(), changed: 0 }
    }

    #[test]
    fn the_headline_says_only_what_happened() {
        let mut p = Proof { state: ProofState::Running, round: 1, current: 2, results: vec![r("typecheck", CheckState::Passed, ""), r("lint", CheckState::Running, ""), r("test", CheckState::Waiting, "")], answered: false };
        assert_eq!(p.headline(), "Running checks · lint (2 of 3)");
        p.state = ProofState::Done;
        p.results[1].state = CheckState::Failed;
        p.results[2].state = CheckState::Passed;
        assert_eq!(p.headline(), "1 of 3 failed");
        p.results[1].state = CheckState::Passed;
        assert_eq!(p.headline(), "Checks passed");
        assert!(p.passed());
        p.results[2].state = CheckState::Stopped;
        assert_eq!(p.headline(), "Checks stopped · 2 of 3 ran");
        assert!(!p.passed());
    }

    #[test]
    fn output_keeps_its_last_lines() {
        let text: String = (1..=400).map(|n| format!("line {n}\n")).collect();
        let t = trim_output(&text);
        assert!(t.starts_with("… 250 earlier lines left out\nline 251"), "{}", &t[..60]);
        assert!(t.ends_with("line 400"));
        assert_eq!(trim_output("short"), "short");
    }

    #[test]
    fn the_follow_up_names_each_failing_command_and_code() {
        let p = Proof { state: ProofState::Done, round: 1, current: 0, results: vec![r("lint", CheckState::Failed, "src/a.ts:1 unused"), r("test", CheckState::Passed, "")], answered: false };
        let m = failure_message(&p);
        assert!(m.contains("$ npm run lint\n(exit code 1)\nsrc/a.ts:1 unused"), "{m}");
        assert!(!m.contains("npm run test"), "{m}");
        assert!(m.contains("round 2 of 3"));
    }
}
