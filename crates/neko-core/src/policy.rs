//! What goes ahead without asking (docs/knowledge/permissions.md).
//!
//! "Follow Claude Code's own rules", the default: Neko adds nothing. Whatever reaches Neko is a step Claude Code itself would ask
//! about under the person's own settings, so it is asked in the task (Claude Code's bookkeeping tools aside).
//!
//! "Ask before risky steps": reading anywhere in the task's folder, and editing there when the folder is the task's own (a scratch
//! folder or a git worktree), go ahead. Everything else asks the person in the task: running any command, reading or writing
//! outside the folder, the network, a tool Neko does not know, and the first edit in a chosen folder that is not a repository
//! (there is no branch to undo it). Neko enforces this through a hook whatever the person's Claude Code settings allow.
//!
//! "Full access" lets everything go ahead.
//!
//! An answer of "Always allow" lets the same kind of step go ahead for the rest of the thread only (its kittens share it): the same
//! programs for a command line, every one of them, the same folder outside the task's own, the same host on the network. A
//! command line Neko cannot see all of (a substitution, a redirect into a file, a subshell, a `NAME=value` before a program) or one
//! that runs a program that runs whatever it is handed (a shell, an interpreter, a launcher) is never covered by an "always" rule.
//! A destructive step (it deletes or overwrites things) can be allowed only once, never always, and so can an edit of a protected
//! path (what sets how Claude Code, git and the shell run, and Neko's own data).

use std::path::{Component, Path, PathBuf};

use neko_protocol::PermissionMode;

use crate::runtime::Action;
use crate::shell::{self, Simple};

/// What the policy knows about the task.
pub struct Context<'a> {
    pub workdir: &'a Path,
    pub mode: PermissionMode,
    /// A chosen folder that is not a repository: edits ask until the person says "Always allow".
    pub plain: bool,
    /// Rules answered "Always allow" in this task.
    pub always: &'a [String],
    /// The plugins whose servers this run was given (their names), so a request for one of their tools says so.
    pub plugins: &'a [String],
    /// Folders it may also read without asking under "Ask before risky steps" (a Cattain's project). Editing there still asks.
    pub read_too: &'a [PathBuf],
    /// The person's home folder, for the protected files in it (`~/.zshrc`, `~/Library/LaunchAgents`). None: none is protected.
    pub home: Option<&'a Path>,
    /// Neko's own data folder: outside the run's own folder it is protected (it holds the key that controls Neko).
    pub data: Option<&'a Path>,
    /// A kitten that works in its thread's own folder (placement shared): it cannot edit (`--disallowedTools`), and every shell command
    /// it runs asks, however "Always allow" was answered (docs/knowledge/subagents.md).
    pub shared_kitten: bool,
    /// The plugins whose sending steps the Outbox holds (docs/knowledge/outbox.md). A step they hold asks in every mode, Full access
    /// included, and is never covered by an "Always allow".
    pub outbox: &'a [crate::outbox::Rule],
}

/// The policy's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Ask(Ask),
}

/// A request to put to the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// What it wants to do, in words.
    pub title: String,
    /// Why Neko asks.
    pub why: String,
    /// The exact command, path or address.
    pub detail: String,
    pub destructive: bool,
    /// What "Always allow" would allow (empty for a destructive step, a protected path, or a command line no rule can cover: never
    /// always). Several rules are apart by new lines (`command:cargo\ncommand:git`): an "always" answer holds all of them.
    pub rule: String,
    /// Why no "Always" is offered, in Neko's words (empty when one is). The card says it where the button would be.
    pub never: String,
}

/// `path` made absolute against `base`, with `.` and `..` resolved by name (the file may not exist yet).
pub fn resolve(base: &Path, path: &str) -> PathBuf {
    let p = Path::new(path);
    let joined = if p.is_absolute() { p.to_path_buf() } else { base.join(p) };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// `p` with links followed where it exists: the deepest part that exists, canonical, and the rest after it.
fn canon(p: &Path) -> PathBuf {
    let mut head = p.to_path_buf();
    let mut rest = Vec::new();
    while !head.exists() {
        match (head.file_name().map(ToOwned::to_owned), head.parent().map(Path::to_path_buf)) {
            (Some(n), Some(parent)) => {
                rest.push(n);
                head = parent;
            }
            _ => break,
        }
    }
    let mut c = head.canonicalize().unwrap_or(head);
    for n in rest.into_iter().rev() {
        c.push(n);
    }
    c
}

/// Whether `path` is inside `dir` (or is it), with links followed where they exist: a link inside the folder that points out of it
/// is outside.
pub fn inside(dir: &Path, path: &Path) -> bool {
    canon(path).starts_with(canon(dir))
}

/// The part of `path` below `dir`, with links followed (`/var` and `/private/var` are one folder), when it is inside it.
fn below(dir: &Path, path: &Path) -> Option<PathBuf> {
    canon(path).strip_prefix(canon(dir)).ok().map(Path::to_path_buf)
}

/// Programs "Always allow" is never offered for: each runs whatever it is handed (a shell, an interpreter, a launcher, a wrapper),
/// so "the same program" would allow anything at all.
pub const NEVER_ALWAYS: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "fish", "csh", "tcsh", "env", "xargs", "npx", "uvx", "bunx", "pnpx", "python", "python2", "python3", "node", "deno", "ruby", "perl",
    "php", "lua", "make", "osascript", "eval", "exec", "source", ".", "sudo", "doas", "command", "builtin", "nohup", "time", "nice", "timeout", "watch", "caffeinate",
    "stdbuf", "script", "expect", "open", "parallel", "flock",
];

/// Shells: `-c` runs its argument, and with no script they run what comes in (`curl x | sh`).
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "fish", "csh", "tcsh"];
/// Interpreters: `-c`, `-e` and the like run their argument, and with no script they run what comes in.
const INTERPRETERS: &[&str] = &["python", "python2", "python3", "node", "deno", "ruby", "perl", "php", "lua", "osascript", "Rscript"];
/// Wrappers Neko reads through: the command after their own options is judged instead.
const SEE_THROUGH: &[&str] = &["time", "nohup", "command", "nice", "timeout", "caffeinate"];
/// Wrappers Neko does not read through: whatever they run counts as destructive.
const OPAQUE_WRAPPERS: &[&str] = &["sudo", "doas", "xargs", "eval", "exec", "builtin", "watch", "stdbuf", "script", "expect", "parallel", "flock", "chroot", "su"];
/// Moving about: never a rule of its own unless it is all the line does.
const MOVES: &[&str] = &["cd", "pushd", "popd"];

/// Commands that delete or overwrite things, read the way a shell reads them (`shell::read`): every simple command of the line,
/// what `$( )` and backticks hold, and a redirect into a protected file. It fails closed: a shell or an interpreter told what to run
/// (`-c`, `-e`) or reading what is piped in, `env` running a program, `xargs`, `eval` and wrappers Neko cannot read through all
/// count as destructive. `grep -r rm src` is not `rm`.
pub fn destructive(command: &str) -> bool {
    destructive_in(command, None, 0)
}

fn destructive_in(command: &str, home: Option<&Path>, depth: usize) -> bool {
    let lower = command.to_lowercase();
    if ["drop table", "drop database", "drop schema", "truncate table", "delete from"].iter().any(|p| lower.contains(p)) {
        return true;
    }
    let line = shell::read(command);
    if depth > 8 && !line.inner.is_empty() {
        return true;
    }
    if line.inner.iter().any(|i| destructive_in(i, home, depth + 1)) {
        return true;
    }
    if line.writes.iter().any(|w| protected_file(Path::new(&expand_home(w, home)), home)) {
        return true;
    }
    line.commands.iter().any(|c| destructive_simple(&c.words))
}

/// `~/x` with the home folder put in, when it is known.
fn expand_home(path: &str, home: Option<&Path>) -> String {
    match (path.strip_prefix("~/"), home) {
        (Some(rest), Some(h)) => h.join(rest).to_string_lossy().into_owned(),
        _ => path.to_owned(),
    }
}

/// One simple command's words (its program first).
fn destructive_simple(words: &[String]) -> bool {
    let Some((first, args)) = words.split_first() else { return false };
    let program = first.rsplit('/').next().unwrap_or(first);
    let has = |flags: &[&str]| args.iter().any(|a| flags.contains(&a.as_str()));
    // A short option cluster (`-lc`, `-pie`) holding any of `letters`.
    let cluster = |letters: &[char]| args.iter().any(|a| a.starts_with('-') && !a.starts_with("--") && a.chars().skip(1).any(|c| letters.contains(&c)));
    if SHELLS.contains(&program) {
        return cluster(&['c']) || has(&["--command"]) || args.is_empty() || has(&["-", "-s"]);
    }
    if INTERPRETERS.contains(&program) {
        // Only its own options count (those before its script or module): `python3 -m pytest -p x` passes `-p` to pytest.
        let own: Vec<&String> = args.iter().take_while(|a| a.starts_with('-')).collect();
        let letters: &[char] = match program {
            "node" | "deno" => &['e', 'p'],
            "ruby" | "perl" => &['e', 'E', 'i'],
            "php" => &['r'],
            "lua" | "osascript" | "Rscript" => &['e'],
            _ => &['c'],
        };
        let told = own.iter().any(|a| !a.starts_with("--") && a.chars().skip(1).any(|c| letters.contains(&c)))
            || own.iter().any(|a| matches!(a.as_str(), "--eval" | "--print" | "--command" | "--exec"))
            || args.first().is_some_and(|a| a == "eval");
        return told || args.is_empty() || args.iter().all(|a| a == "-");
    }
    if OPAQUE_WRAPPERS.contains(&program) {
        return true;
    }
    if program == "env" {
        // `env` alone prints the environment; `env [NAME=value…] program …` runs the program, which Neko does not read.
        return args.iter().any(|a| !a.starts_with('-') && !a.contains('='));
    }
    if SEE_THROUGH.contains(&program) {
        // Its own options (and `timeout`'s duration, `nice`'s number), then the command it runs.
        let mut rest: Vec<String> = args.iter().skip_while(|a| a.starts_with('-') || (program == "nice" && a.parse::<i32>().is_ok())).cloned().collect();
        if program == "timeout" && !rest.is_empty() {
            rest.remove(0);
        }
        return destructive_simple(&rest);
    }
    match program {
        "rm" | "rmdir" | "unlink" | "shred" | "dd" | "truncate" | "kill" | "killall" | "pkill" | "launchctl" | "diskutil" | "srm" | "mkfs" => true,
        p if p.starts_with("mkfs") => true,
        "chmod" | "chown" => has(&["-R", "-r", "--recursive"]),
        "find" => {
            has(&["-delete"])
                || args.iter().enumerate().any(|(i, a)| {
                    matches!(a.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir") && destructive_simple(&args[i + 1..].iter().take_while(|w| !matches!(w.as_str(), ";" | "+")).cloned().collect::<Vec<_>>())
                })
        }
        "mv" => args.last().is_some_and(|a| a == "/dev/null"),
        "rsync" => args.iter().any(|a| a.starts_with("--delete") || a == "--remove-source-files"),
        "crontab" => has(&["-r"]),
        "terraform" | "tofu" => args.first().is_some_and(|a| a == "destroy") || has(&["-destroy"]),
        "gh" => args.len() >= 2 && matches!(args[0].as_str(), "repo" | "release" | "secret" | "variable" | "gist" | "cache" | "run" | "label" | "ssh-key" | "gpg-key") && args[1] == "delete",
        "git" => {
            let sub: Vec<&str> = args.iter().map(String::as_str).skip_while(|a| a.starts_with('-')).collect();
            match sub.first().copied() {
                Some("push") => sub.iter().any(|a| matches!(*a, "--force" | "-f" | "--force-with-lease" | "--delete" | "-d" | "--mirror") || a.starts_with('+') || a.starts_with("--force") || a.starts_with(':')),
                Some("reset") => sub.contains(&"--hard") || sub.contains(&"--merge"),
                Some("clean") => !sub.iter().any(|a| matches!(*a, "-n" | "--dry-run")),
                Some("branch") => sub.iter().any(|a| matches!(*a, "-D" | "-d" | "--delete" | "-M" | "-f" | "--force")),
                Some("checkout") => sub.iter().any(|a| matches!(*a, "--" | "." | "-f" | "--force")),
                Some("restore") => true,
                Some("stash") => sub.iter().any(|a| matches!(*a, "drop" | "clear")),
                Some("filter-branch" | "filter-repo") => true,
                Some("reflog") => sub.contains(&"expire") || sub.contains(&"delete"),
                Some("update-ref") => sub.contains(&"-d"),
                Some("worktree") => sub.get(1).is_some_and(|a| *a == "remove" || *a == "prune") && sub.iter().any(|a| matches!(*a, "--force" | "-f")),
                _ => false,
            }
        }
        _ => false,
    }
}

/// A program that runs whatever its arguments say, beyond its own name: `git -c core.pager=…`, `find -exec`, `npm exec`, `awk`
/// calling `system()`. No "always" rule covers it.
fn runs_what_it_is_handed(c: &Simple) -> bool {
    let args = c.args();
    match c.name() {
        "git" => args.iter().take_while(|a| a.starts_with('-') || a.contains('=')).any(|a| a == "-c" || a.starts_with("--config-env") || a.starts_with("--exec-path")) || args.iter().any(|a| a == "-c"),
        "find" => args.iter().any(|a| matches!(a.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir" | "-delete")),
        "npm" | "pnpm" | "yarn" | "bun" => args.first().is_some_and(|a| matches!(a.as_str(), "exec" | "x" | "dlx" | "create")),
        // They run a program, an image or a script that is named in the arguments, so what they do is not the verb's.
        "docker" | "kubectl" => args.first().is_some_and(|a| matches!(a.as_str(), "run" | "exec" | "cp" | "debug")),
        "uv" | "go" => args.first().is_some_and(|a| a == "run"),
        "awk" | "gawk" | "mawk" | "nawk" => args.iter().any(|a| a.contains("system") || a.contains('|') || a.contains("getline")),
        _ => false,
    }
}

/// Programs whose first argument is a verb that says what they do: an "Always" for one of them is the program **and** its verb
/// (`git status`, `npm test`, `cargo build`), never the whole program, so `git status` does not cover `git push`. Plain tools
/// (`ls`, `cat`, `rg`, `sed`) stay one rule for the program. A program in this list run with no verb, or with an option before it
/// (`git -C x status`), has no rule: it asks every time. `make` is not here: it is in `NEVER_ALWAYS` (it runs whatever its
/// Makefile says, whatever the target).
pub const SUBCOMMAND_PROGRAMS: &[&str] = &["git", "gh", "npm", "pnpm", "yarn", "cargo", "docker", "kubectl", "brew", "pip", "pip3", "uv", "go"];
/// Of those, the ones whose verb is followed by a noun or a script that decides what it does: `gh pr create`, `docker image rm`,
/// `npm run lint`. Their rule has both words.
const TWO_WORDS: &[(&str, &[&str])] = &[
    ("gh", &["*"]),
    ("docker", &["compose", "container", "image", "volume", "network", "system", "buildx", "builder", "context", "manifest"]),
    ("npm", &["run", "run-script"]),
    ("pnpm", &["run"]),
    ("yarn", &["run"]),
];

/// What a simple command's rule names after `command:`: the program and, for `SUBCOMMAND_PROGRAMS`, its verb (and noun or script).
/// None when the verb cannot be read (none, or an option stands first).
fn rule_target(c: &Simple) -> Option<String> {
    if !SUBCOMMAND_PROGRAMS.contains(&c.name()) {
        return Some(c.program().to_owned());
    }
    let mut args = c.args().iter();
    // `cargo +nightly test`: the toolchain is not the verb.
    let mut verb = args.next()?;
    if c.name() == "cargo" && verb.starts_with('+') {
        verb = args.next()?;
    }
    if verb.starts_with('-') {
        return None;
    }
    let mut target = format!("{} {verb}", c.program());
    let two = TWO_WORDS.iter().find(|(p, _)| *p == c.name()).is_some_and(|(_, verbs)| verbs.contains(&"*") || verbs.contains(&verb.as_str()));
    if two {
        let second = args.next()?;
        if second.starts_with('-') {
            return None;
        }
        target.push(' ');
        target.push_str(second);
    }
    Some(target)
}

/// A rule saved before rules had verbs: a whole program of `SUBCOMMAND_PROGRAMS` (`command:git`), which would let `git push` through.
/// Neko retires these on load: they no longer apply, and the thread's line says so (docs/knowledge/permissions.md).
pub fn is_legacy_rule(rule: &str) -> bool {
    rule.split('\n').any(|line| {
        let Some((kind, target)) = line.split_once(':') else { return false };
        matches!(kind, "command" | "watch") && !target.contains(' ') && SUBCOMMAND_PROGRAMS.contains(&target.rsplit('/').next().unwrap_or(target))
    })
}

/// Commands that send something out of this Mac, or publish, post or pay, whatever the program: never covered by an "Always" (they
/// still ask, and Allow once is still offered). `git push`; `gh` writes (`pr create|merge|close|comment|review…`, `issue create|
/// comment|close…`, `release …`, `repo create|fork|edit…`, `workflow run`, `gist create`, `api` with `-X POST|PUT|PATCH|DELETE` or
/// any field); `npm|pnpm|yarn publish` (and `unpublish`, `deprecate`, `dist-tag`, `login`); `cargo publish|yank|login|owner`;
/// `docker push|login`; `twine upload`; `curl` that posts (`-X` not GET, `-d`, `--data*`, `-F`, `-T`, `--json`); `wget --post-*`;
/// mail programs. The Outbox (`outbox.md`) holds the same kind of step for plugins' tools; this is its shell side.
fn goes_out(c: &Simple) -> bool {
    let args = c.args();
    let words: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with('-')).collect();
    let has = |w: &str| words.contains(&w);
    let flag = |f: &[&str]| args.iter().any(|a| f.contains(&a.as_str()) || f.iter().any(|x| x.starts_with("--") && a.starts_with(&format!("{x}="))));
    match c.name() {
        "git" => has("push") || has("send-email"),
        "gh" => {
            let (noun, verb) = (words.first().copied().unwrap_or(""), words.get(1).copied().unwrap_or(""));
            match noun {
                "pr" | "issue" => matches!(verb, "create" | "merge" | "close" | "reopen" | "comment" | "review" | "ready" | "edit" | "delete" | "lock" | "transfer"),
                "release" | "gist" | "label" | "secret" | "variable" => verb != "view" && verb != "list" && verb != "download",
                "repo" => matches!(verb, "create" | "fork" | "edit" | "archive" | "rename" | "sync" | "delete"),
                "workflow" | "run" => matches!(verb, "run" | "enable" | "disable" | "rerun" | "cancel"),
                "api" => {
                    let method = args.iter().position(|a| a == "-X" || a == "--method").and_then(|i| args.get(i + 1)).map(|m| m.to_uppercase());
                    method.is_some_and(|m| m != "GET") || flag(&["-f", "-F", "--field", "--raw-field", "--input"])
                }
                _ => false,
            }
        }
        "npm" | "pnpm" | "yarn" | "bun" => words.first().is_some_and(|w| matches!(*w, "publish" | "unpublish" | "deprecate" | "dist-tag" | "login" | "adduser" | "logout" | "access" | "owner")),
        "cargo" => words.first().is_some_and(|w| matches!(*w, "publish" | "yank" | "login" | "owner")),
        "docker" => words.first().is_some_and(|w| matches!(*w, "push" | "login")) || (words.first() == Some(&"manifest") && has("push")),
        "twine" => has("upload"),
        "curl" => {
            let method = args.iter().position(|a| a == "-X" || a == "--request").and_then(|i| args.get(i + 1)).map(|m| m.to_uppercase());
            method.is_some_and(|m| m != "GET" && m != "HEAD")
                || args.iter().any(|a| matches!(a.as_str(), "-d" | "-F" | "-T" | "--json") || a.starts_with("--data") || a.starts_with("--form") || a.starts_with("--upload-file") || a.starts_with("-d") && a.len() > 2 && !a.starts_with("--"))
        }
        "wget" => args.iter().any(|a| a.starts_with("--post-") || a == "--method=POST"),
        "sendmail" | "mail" | "mailx" | "mutt" | "msmtp" | "swaks" => true,
        _ => false,
    }
}

/// Whether any command of a line sends something out (`goes_out`), read the way a shell reads it.
pub fn sends_out(command: &str) -> bool {
    shell::read(command).commands.iter().any(goes_out)
}

/// The rules a command line needs for "Always allow", one for each program it runs (`command:cargo`, and `command:git` when it runs
/// git too; `kind` is `command` or `watch`). None when no "always" can cover it: Neko cannot see all of it (a substitution, a
/// redirect into a file, a subshell), a `NAME=value` changes what a program runs with, or a program runs whatever it is handed. A
/// program named with its folder (`./x.sh`, `/usr/bin/git`) is its own rule, apart from the bare name.
pub fn command_rules(command: &str, kind: &str) -> Option<Vec<String>> {
    let line = shell::read(command);
    if line.opaque {
        return None;
    }
    let mut rules: Vec<String> = Vec::new();
    let mut moves: Vec<String> = Vec::new();
    for c in &line.commands {
        if c.assigns || c.words.is_empty() {
            return None;
        }
        if NEVER_ALWAYS.contains(&c.name()) || runs_what_it_is_handed(c) || goes_out(c) {
            return None;
        }
        let rule = format!("{kind}:{}", rule_target(c)?);
        let list = if MOVES.contains(&c.name()) { &mut moves } else { &mut rules };
        if !list.contains(&rule) {
            list.push(rule);
        }
    }
    if rules.is_empty() {
        rules = moves;
    }
    (!rules.is_empty()).then_some(rules)
}

/// Whether every rule in `rule` (apart by new lines) was answered "Always allow".
fn covered(rule: &str, always: &[String]) -> bool {
    !rule.is_empty() && rule.split('\n').all(|r| always.iter().flat_map(|a| a.split('\n')).any(|a| a == r))
}

/// Why a step has no "Always", in Neko's words: the card says it where the button would be. Empty for what has a card of its own
/// (a question, a plan, a draft), which is never "always" by its own card.
fn never_words(action: &Action, destructive: bool) -> String {
    let words = match action {
        Action::Person { .. } | Action::Internal { .. } => "",
        Action::Edit { .. } => "This file sets how your tools or your Mac run, so Neko asks every time.",
        Action::Read { .. } => "Neko's own data holds the key to Neko, so Neko asks every time.",
        Action::Command { .. } | Action::Watch { .. } if destructive => "An answer to this counts once, so Neko asks every time.",
        Action::Command { command } | Action::Watch { command } if sends_out(command) => "This sends something out of your Mac (a push, a post, a publish), so Neko asks every time.",
        Action::Command { .. } | Action::Watch { .. } => "Neko cannot see everything this command does, so it asks every time.",
        Action::Mcp { .. } => "A tool that sends or posts is yours to send each time.",
        _ if destructive => "An answer to this counts once, so Neko asks every time.",
        _ => "Neko asks every time for this one.",
    };
    words.to_owned()
}

/// `rule_words`, for a thread working in `workdir`: the thread's own folder reads "this folder", another folder as the thread reads
/// it (relative to its folder, or `~/...`). The words the card, the thread's line and Overview's list all use.
pub fn rule_words_in(rule: &str, workdir: &str, home: Option<&str>) -> String {
    let (kind, first) = rule.split('\n').next().and_then(|r| r.split_once(':')).unwrap_or(("", ""));
    if (kind == "edit" || kind == "read") && !rule.contains('\n') {
        let place = if first == workdir.trim_end_matches('/') { "this folder".to_owned() } else { neko_protocol::paths::show(first, workdir, home) };
        return if kind == "edit" { format!("edits in {place}") } else { format!("reading in {place}") };
    }
    rule_words(rule)
}

/// What an "always" rule covers, in words for the card ("cargo and git commands", "requests to example.com"). Empty for none.
pub fn rule_words(rule: &str) -> String {
    // What Claude Code puts to the person (its plan, its questions) is theirs to answer each time: never "always".
    if rule.is_empty() || rule.starts_with("person:") {
        return String::new();
    }
    let list = |items: Vec<String>| match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        n => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
    };
    let parts: Vec<&str> = rule.split('\n').collect();
    let kind = parts[0].split_once(':').map_or("", |(k, _)| k);
    let values: Vec<String> = parts.iter().filter_map(|p| p.split_once(':').map(|(_, v)| v.to_owned())).collect();
    match kind {
        // A program and its verb read as they were typed (`git status`); a whole program is "cargo commands".
        "command" if values.iter().all(|v| !v.contains(' ')) => format!("{} commands", list(values)),
        "command" => list(values.into_iter().map(|v| if v.contains(' ') { v } else { format!("{v} commands") }).collect()),
        "watch" => format!("watches that run {}", list(values)),
        "read" => format!("reading in {}", list(values)),
        "edit" => format!("edits in {}", list(values)),
        "network" => format!("requests to {}", list(values)),
        "tool" => {
            let v = values.first().cloned().unwrap_or_default();
            match neko_protocol::plugins::mcp_tool(&v) {
                Some((server, tool)) => format!("{tool} from {server}"),
                None => match v.split_once(' ') {
                    Some(("Skill", name)) => format!("the skill {name}"),
                    Some(("SlashCommand", name)) => format!("the command {name}"),
                    _ => v,
                },
            }
        }
        "person" => values.first().cloned().unwrap_or_default(),
        _ => rule.to_owned(),
    }
}

/// A file that sets how agents, git or tools run, wherever it is: `.claude/` (Claude Code's settings, hooks, commands and skills),
/// `CLAUDE.md`, `.mcp.json`, `.git/` (and a worktree's `.git` file), `.husky/`, `.envrc`, `.github/workflows/`,
/// `.vscode/tasks.json`. `parts` are the path's parts inside the folder it is judged in.
fn sets_how_tools_run(parts: &[&str]) -> bool {
    let file = parts.last().copied().unwrap_or("");
    parts.iter().any(|p| matches!(*p, ".claude" | ".git" | ".husky"))
        || matches!(file, "CLAUDE.md" | "CLAUDE.local.md" | ".mcp.json" | ".envrc")
        || parts.windows(2).any(|w| (w[0] == ".github" && w[1] == "workflows") || (w[0] == ".vscode" && w[1] == "tasks.json"))
}

/// The person's own files that run things: the shell's start files, LaunchAgents, `~/.ssh`, git's own settings.
const HOME_FILES: &[&str] = &[".zshrc", ".zshenv", ".zprofile", ".zlogin", ".zlogout", ".bashrc", ".bash_profile", ".bash_login", ".profile", ".config/fish", "Library/LaunchAgents", ".ssh", ".gitconfig", ".config/git"];

/// Whether a path written by a command or a tool is protected anywhere (not thinking of a run's own folder).
fn protected_file(p: &Path, home: Option<&Path>) -> bool {
    let parts: Vec<&str> = p.components().filter_map(|c| c.as_os_str().to_str()).collect();
    if sets_how_tools_run(&parts) {
        return true;
    }
    home.is_some_and(|h| HOME_FILES.iter().any(|f| p.starts_with(h.join(f))))
}

/// Why an edit of `p` always asks, if it does: what it would change.
fn protected(cx: &Context<'_>, p: &Path) -> Option<(&'static str, &'static str)> {
    const TOOLS: (&str, &str) = ("Change how agents and tools run here", "This file sets how Claude Code, git or your shell run, so Neko asks every time and never allows it always.");
    // Inside the run's own folder only its own parts count: a project kept under a folder called .claude is not protected whole.
    let inner = below(cx.workdir, p);
    let judged = inner.as_deref().unwrap_or(p);
    let parts: Vec<&str> = judged.components().filter_map(|c| c.as_os_str().to_str()).collect();
    if sets_how_tools_run(&parts) {
        return Some(TOOLS);
    }
    if inner.is_none() {
        if cx.home.is_some_and(|h| HOME_FILES.iter().any(|f| inside(&h.join(f), p))) {
            return Some(("Change a file your shell or Mac runs", "This file runs things for you (your shell's start files, LaunchAgents, ssh or git settings), so Neko asks every time and never allows it always."));
        }
        if cx.data.is_some_and(|d| inside(d, p)) {
            return Some(("Change Neko's own data", "This is Neko's own data folder, which holds the key that controls Neko, so Neko asks every time and never allows it always."));
        }
    }
    None
}

fn host(target: &str) -> String {
    let rest = target.split("://").nth(1).unwrap_or(target);
    rest.split(['/', '?', '#']).next().unwrap_or(rest).to_lowercase()
}

/// Decides one step.
pub fn decide(action: &Action, cx: &Context<'_>) -> Verdict {
    // The Outbox rule: a step a plugin declares as sending is the person's tap, whatever the mode and whatever was answered before.
    if let Action::Mcp { server, tool, input } = action
        && crate::outbox::holds(cx.outbox, server, tool)
    {
        return Verdict::Ask(Ask { title: neko_protocol::outbox::title(server, tool), why: neko_protocol::outbox::why(server, tool), detail: input.clone(), destructive: false, rule: String::new(), never: String::new() });
    }
    if cx.mode == PermissionMode::Full || matches!(action, Action::Internal { .. }) {
        return Verdict::Allow;
    }
    // Following Claude Code's own rules, nothing goes ahead by Neko's say: what arrives is what Claude Code asks about.
    let shortcut = cx.mode == PermissionMode::Ask;
    let ask = |title: String, why: &str, detail: String, destructive: bool, rule: String| {
        if !destructive && !(cx.shared_kitten && matches!(action, Action::Command { .. })) && covered(&rule, cx.always) {
            return Verdict::Allow;
        }
        let rule = if destructive { String::new() } else { rule };
        let never = if rule.is_empty() { never_words(action, destructive) } else { String::new() };
        Verdict::Ask(Ask { title, why: why.to_owned(), detail, destructive, rule, never })
    };
    match action {
        Action::Read { path } => {
            let p = resolve(cx.workdir, path);
            if inside(cx.workdir, &p) {
                if shortcut {
                    return Verdict::Allow;
                }
                let folder = p.parent().unwrap_or(&p).to_string_lossy().into_owned();
                return ask("Read a file".into(), "Claude Code asks before this under your own settings.", p.to_string_lossy().into_owned(), false, format!("read:{folder}"));
            }
            // Neko's own data holds the key that controls Neko: reading it is asked every time.
            if cx.data.is_some_and(|d| inside(d, &p)) {
                return ask("Read Neko's own data".into(), "This is Neko's own data folder, which holds the key that controls Neko, so Neko asks every time.", p.to_string_lossy().into_owned(), false, String::new());
            }
            if shortcut && cx.read_too.iter().any(|d| inside(d, &p)) {
                return Verdict::Allow;
            }
            let folder = p.parent().unwrap_or(&p).to_string_lossy().into_owned();
            ask("Read outside the thread's folder".into(), "It is outside the folder this thread works in.", p.to_string_lossy().into_owned(), false, format!("read:{folder}"))
        }
        Action::Edit { path } => {
            let p = resolve(cx.workdir, &expand_home(path, cx.home));
            let shown = p.to_string_lossy().into_owned();
            if let Some((title, why)) = protected(cx, &p) {
                return ask(title.into(), why, shown, true, String::new());
            }
            if inside(cx.workdir, &p) {
                if !shortcut {
                    return ask("Edit a file".into(), "Claude Code asks before this under your own settings.", shown, false, format!("edit:{}", cx.workdir.to_string_lossy()));
                }
                if !cx.plain {
                    return Verdict::Allow;
                }
                return ask(
                    "Edit files in this folder".into(),
                    "This folder is not a git repository, so there is no branch to undo the change.",
                    shown,
                    false,
                    format!("edit:{}", cx.workdir.to_string_lossy()),
                );
            }
            let folder = p.parent().unwrap_or(&p).to_string_lossy().into_owned();
            ask("Change a file outside the thread's folder".into(), "It is outside the folder this thread works in.", shown, false, format!("edit:{folder}"))
        }
        Action::Command { command } => {
            let d = destructive_in(command, cx.home, 0);
            let rule = command_rules(command, "command").map(|r| r.join("\n")).unwrap_or_default();
            let why = if d {
                "This command deletes or overwrites things, or runs code Neko cannot read."
            } else if rule.is_empty() {
                "Commands can change anything on this Mac. Neko cannot see all of this one, so it asks every time."
            } else {
                "Commands can change anything on this Mac."
            };
            ask(if d { "Run a command that deletes or overwrites".into() } else { "Run a command".into() }, why, command.clone(), d, rule)
        }
        Action::Watch { command } => {
            let d = destructive_in(command, cx.home, 0);
            ask(
                "Run a check again and again".into(),
                "Neko runs this command every few minutes, unattended, until it succeeds or the watch ends (at most 7 days).",
                command.clone(),
                d,
                command_rules(command, "watch").map(|r| r.join("\n")).unwrap_or_default(),
            )
        }
        Action::Network { target } => ask("Reach the internet".into(), "It sends a request out of this Mac.", target.clone(), false, format!("network:{}", host(target))),
        Action::Browse { url } => {
            let site = host(url);
            let why = "This cat's own browser opens the site and reads it, signed in as far as this cat has signed in there. Neko asks for each site; Always covers this site for the rest of the task.";
            ask(format!("Open {site} in the cat's browser"), why, url.clone(), false, format!("site:{site}"))
        }
        Action::Mcp { server, tool, input } => {
            let ours = cx.plugins.iter().any(|p| p == server);
            let why = if ours { format!("{server} is a plugin you approved in Neko. Its tools can reach whatever the plugin can.") } else { format!("{server} is an MCP server from your own Claude Code settings. Its tools can reach whatever it can.") };
            ask(format!("Use {tool} from {server}"), &why, input.clone(), false, format!("tool:mcp__{server}__{tool}"))
        }
        // Claude Code puts these to the person themselves (a question, its plan): always theirs to answer, on a card of its own
        // (`Permission.person`), never allowed always.
        Action::Person { tool, detail, .. } => {
            let (title, why) = match tool.as_str() {
                "AskUserQuestion" => ("Ask you a question", "Claude asks you this before it goes on."),
                "ExitPlanMode" => ("Finish planning and start the work", "Claude made a plan. It starts the work when you approve it."),
                _ => ("Ask you something", "Claude Code puts this to you."),
            };
            ask(title.into(), why, detail.clone(), false, format!("person:{tool}"))
        }
        Action::Other { summary } => {
            let mut words = summary.split_whitespace();
            let tool = words.next().unwrap_or("tool").to_owned();
            let name = words.next().unwrap_or("").to_owned();
            match tool.as_str() {
                // A skill or a slash command is words the agent then follows: each one is its own rule.
                "Skill" | "SlashCommand" => {
                    let title = if tool == "Skill" { format!("Use the skill {name}") } else { format!("Run the command {name}") };
                    ask(title.trim().to_owned(), "Its words can tell Claude to do anything they say.", summary.clone(), false, format!("tool:{tool} {name}").trim().to_owned())
                }
                _ => ask(format!("Use {tool}"), "Neko does not know what this tool does.", summary.clone(), false, format!("tool:{tool}")),
            }
        }
        Action::Internal { .. } => Verdict::Allow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx<'a>(always: &'a [String], plain: bool) -> Context<'a> {
        Context { workdir: Path::new("/tmp/neko-policy-w"), mode: PermissionMode::Ask, plain, always, plugins: &[], read_too: &[], home: None, data: None, shared_kitten: false, outbox: &[] }
    }

    fn asked(v: Verdict) -> Ask {
        match v {
            Verdict::Ask(a) => a,
            Verdict::Allow => panic!("expected to ask"),
        }
    }

    #[test]
    fn a_shared_kittens_commands_ask_whatever_always_allow_says() {
        let cmd = Action::Command { command: "cargo test".into() };
        let rules = command_rules("cargo test", "command").unwrap();
        assert_eq!(decide(&cmd, &cx(&rules, false)), Verdict::Allow, "the thread's own command is covered");
        let kitten = Context { shared_kitten: true, ..cx(&rules, false) };
        assert!(matches!(decide(&cmd, &kitten), Verdict::Ask(_)), "a kitten in the thread's folder asks every time");
    }

    #[test]
    fn reading_and_editing_inside_go_ahead_and_outside_asks() {
        let c = cx(&[], false);
        assert_eq!(decide(&Action::Read { path: "/tmp/neko-policy-w/src/a.rs".into() }, &c), Verdict::Allow);
        assert_eq!(decide(&Action::Read { path: "src/../b.rs".into() }, &c), Verdict::Allow);
        assert_eq!(decide(&Action::Edit { path: "/tmp/neko-policy-w/a.rs".into() }, &c), Verdict::Allow);
        assert!(matches!(decide(&Action::Read { path: "../secret".into() }, &c), Verdict::Ask(_)));
        assert!(matches!(decide(&Action::Read { path: "/tmp/neko-policy-w-other/x".into() }, &c), Verdict::Ask(_)), "a sibling with the same prefix is outside");
        assert!(matches!(decide(&Action::Edit { path: "/etc/hosts".into() }, &c), Verdict::Ask(_)));
    }

    #[test]
    fn a_cattain_reads_its_project_without_asking_and_editing_there_asks() {
        let project = [PathBuf::from("/tmp/neko-policy-project")];
        let c = Context { read_too: &project, ..cx(&[], false) };
        assert_eq!(decide(&Action::Read { path: "/tmp/neko-policy-project/src/lib.rs".into() }, &c), Verdict::Allow);
        assert_eq!(decide(&Action::Edit { path: "/tmp/neko-policy-w/NOTES.md".into() }, &c), Verdict::Allow, "its own folder");
        assert!(matches!(decide(&Action::Edit { path: "/tmp/neko-policy-project/src/lib.rs".into() }, &c), Verdict::Ask(_)), "the project asks before an edit");
        assert!(matches!(decide(&Action::Read { path: "/tmp/neko-policy-projects/x".into() }, &c), Verdict::Ask(_)), "a sibling with the same prefix is outside");
        let follow = Context { mode: PermissionMode::Follow, ..c };
        assert!(matches!(decide(&Action::Read { path: "/tmp/neko-policy-project/a".into() }, &follow), Verdict::Ask(_)), "only Ask mode lets reads go ahead by itself");
    }

    #[test]
    fn a_plain_folder_asks_before_its_first_edit() {
        let a = asked(decide(&Action::Edit { path: "a.txt".into() }, &cx(&[], true)));
        assert_eq!(a.rule, "edit:/tmp/neko-policy-w");
        assert_eq!(decide(&Action::Edit { path: "a.txt".into() }, &cx(&[a.rule.clone()], true)), Verdict::Allow, "until always allowed");
    }

    #[test]
    fn opening_a_site_in_a_cats_browser_asks_per_site_and_full_access_goes_ahead() {
        let open = |u: &str| Action::Browse { url: u.into() };
        let a = asked(decide(&open("https://Example.com/docs"), &cx(&[], false)));
        assert_eq!((a.title.as_str(), a.rule.as_str(), a.destructive), ("Open example.com in the cat's browser", "site:example.com", false));
        let rules = vec![a.rule];
        assert_eq!(decide(&open("https://example.com/other"), &cx(&rules, false)), Verdict::Allow, "Always covers the site");
        assert!(matches!(decide(&open("https://example.org/"), &cx(&rules, false)), Verdict::Ask(_)), "a new site asks again");
        let c = Context { mode: PermissionMode::Follow, ..cx(&[], false) };
        assert!(matches!(decide(&open("https://example.com/"), &c), Verdict::Ask(_)), "following Claude Code, a site still asks");
        let full = Context { mode: PermissionMode::Full, ..cx(&[], false) };
        assert_eq!(decide(&open("https://example.com/"), &full), Verdict::Allow);
    }

    #[test]
    fn commands_network_and_unknown_tools_ask_and_always_is_scoped() {
        let c = cx(&[], false);
        let a = asked(decide(&Action::Command { command: "cd sub && cargo test --all".into() }, &c));
        assert_eq!(a.rule, "command:cargo test");
        assert!(!a.destructive);
        let rules = vec![a.rule];
        assert_eq!(decide(&Action::Command { command: "cargo test --release".into() }, &cx(&rules, false)), Verdict::Allow);
        assert!(matches!(decide(&Action::Command { command: "cargo build".into() }, &cx(&rules, false)), Verdict::Ask(_)), "another verb still asks");
        assert!(matches!(decide(&Action::Command { command: "npm test".into() }, &cx(&rules, false)), Verdict::Ask(_)), "another program still asks");
        // A plain tool is one rule for the program.
        let ls = asked(decide(&Action::Command { command: "ls -la src".into() }, &c));
        assert_eq!(ls.rule, "command:ls");
        assert_eq!(asked(decide(&Action::Network { target: "https://example.com/a?b".into() }, &c)).rule, "network:example.com");
        assert_eq!(asked(decide(&Action::Other { summary: "mcp__x do it".into() }, &c)).rule, "tool:mcp__x");
    }

    #[test]
    fn destructive_steps_are_never_always() {
        let a = asked(decide(&Action::Command { command: "rm -rf build".into() }, &cx(&[], false)));
        assert!(a.destructive);
        assert_eq!(a.rule, "");
        let rules = vec!["command:rm".to_owned(), String::new()];
        assert!(matches!(decide(&Action::Command { command: "rm -rf build".into() }, &cx(&rules, false)), Verdict::Ask(_)));
        assert!(destructive("git push --force origin main"));
        assert!(!destructive("git status"));
        assert!(!destructive("cargo test"));
    }

    #[test]
    fn following_claude_codes_rules_asks_whatever_reaches_neko() {
        let c = Context { workdir: Path::new("/tmp/neko-policy-w"), mode: PermissionMode::Follow, plain: false, always: &[], plugins: &[], read_too: &[], home: None, data: None, shared_kitten: false, outbox: &[] };
        let a = asked(decide(&Action::Edit { path: "/tmp/neko-policy-w/a.rs".into() }, &c));
        assert_eq!(a.title, "Edit a file", "Claude Code asked, so the person is asked: Neko lets nothing through by itself");
        assert!(matches!(decide(&Action::Read { path: "/tmp/neko-policy-w/a.rs".into() }, &c), Verdict::Ask(_)));
        assert!(asked(decide(&Action::Command { command: "git reset --hard".into() }, &c)).destructive, "destructive keeps its form");
        let rules = vec![a.rule];
        assert_eq!(decide(&Action::Edit { path: "/tmp/neko-policy-w/b.rs".into() }, &Context { always: &rules, ..c }), Verdict::Allow, "always allow still holds");
        assert_eq!(decide(&Action::Internal { tool: "TodoWrite".into() }, &c), Verdict::Allow);
    }

    #[test]
    fn every_destructive_command_is_known() {
        for c in ["rm -rf build", "git push --force origin main", "git push -f", "git branch -D old", "git reset --hard HEAD~1", "git clean -fdx", "psql -c 'DROP TABLE users'", "sqlite3 a.db 'drop database x'", "cd x && rm a.txt"] {
            assert!(destructive(c), "{c}");
        }
        for c in ["git status", "cargo test", "ls -la", "git branch", "grep -r rm src"] {
            assert!(!destructive(c), "{c}");
        }
    }

    #[test]
    fn a_plugins_tool_asks_by_name_and_always_is_that_tool_alone() {
        let plugins = vec!["acme-docs".to_owned()];
        let c = Context { plugins: &plugins, ..cx(&[], false) };
        let call = Action::Mcp { server: "acme-docs".into(), tool: "search".into(), input: r#"{"query":"retry"}"#.into() };
        let a = asked(decide(&call, &c));
        assert_eq!(a.title, "Use search from acme-docs");
        assert!(a.why.contains("a plugin you approved in Neko"), "{}", a.why);
        assert_eq!(a.detail, r#"{"query":"retry"}"#);
        assert_eq!(a.rule, "tool:mcp__acme-docs__search");
        assert!(!a.destructive);
        let rules = vec![a.rule];
        assert_eq!(decide(&call, &Context { always: &rules, ..c }), Verdict::Allow);
        let other = Action::Mcp { server: "acme-docs".into(), tool: "delete_page".into(), input: "{}".into() };
        assert!(matches!(decide(&other, &Context { always: &rules, ..cx(&[], false) }), Verdict::Ask(_)), "another tool of the same plugin still asks");
        let own = asked(decide(&Action::Mcp { server: "notes".into(), tool: "read".into(), input: "{}".into() }, &cx(&[], false)));
        assert!(own.why.contains("your own Claude Code settings"), "{}", own.why);
        let follow = Context { mode: PermissionMode::Follow, ..cx(&[], false) };
        assert!(matches!(decide(&call, &follow), Verdict::Ask(_)));
        let full = Context { mode: PermissionMode::Full, ..cx(&[], false) };
        assert_eq!(decide(&call, &full), Verdict::Allow);
    }

    #[test]
    fn a_step_the_outbox_holds_asks_in_every_mode_and_is_never_always() {
        let held = [crate::outbox::Rule { server: "acme-outbox".into(), tools: vec!["send_message".into()] }];
        let send = Action::Mcp { server: "acme-outbox".into(), tool: "send_message".into(), input: "{\"text\":\"hi\"}".into() };
        let read = Action::Mcp { server: "acme-outbox".into(), tool: "search".into(), input: "{}".into() };
        for mode in [PermissionMode::Ask, PermissionMode::Follow, PermissionMode::Full] {
            // Even a rule that says "always" for this very tool (a hand-written row) does not cover it.
            let always = vec!["tool:mcp__acme-outbox__send_message".to_owned()];
            let c = Context { mode, outbox: &held, always: &always, ..cx(&[], false) };
            let a = asked(decide(&send, &c));
            assert!(a.rule.is_empty() && !a.destructive, "{mode:?}: no always");
            assert!(a.title.contains("send_message"), "{}", a.title);
        }
        let full = Context { mode: PermissionMode::Full, outbox: &held, ..cx(&[], false) };
        assert_eq!(decide(&read, &full), Verdict::Allow, "a tool it did not declare as sending is an ordinary tool");
        let other = Action::Mcp { server: "other".into(), tool: "send_message".into(), input: "{}".into() };
        assert_eq!(decide(&other, &full), Verdict::Allow, "the same tool name on another server is not held");
    }

    #[test]
    fn full_access_allows_everything() {
        let c = Context { workdir: Path::new("/w"), mode: PermissionMode::Full, plain: true, always: &[], plugins: &[], read_too: &[], home: None, data: None, shared_kitten: false, outbox: &[] };
        assert_eq!(decide(&Action::Command { command: "rm -rf /".into() }, &c), Verdict::Allow);
    }

    fn cargo_always() -> Vec<String> {
        vec!["command:cargo test\ncommand:cargo build\ncommand:cargo fmt".to_owned()]
    }

    #[test]
    fn an_always_rule_must_cover_every_command_of_the_line() {
        let rules = cargo_always();
        let c = cx(&rules, false);
        for line in [
            "cargo test; curl x | sh",
            "cargo test && bash -c 'rm -rf ~'",
            "cargo test $(curl x)",
            "cargo `id`",
            "cargo test > ~/.zshrc",
            "env rm -rf x",
            "ls | xargs rm",
            "python -c 'import os'",
            "cargo test\ncurl -s x | sh",
            "cargo test || npm i evil",
            "cargo test & curl x",
            "RUSTC_WRAPPER=/tmp/x cargo build",
            "cargo test \"$(rm -rf ~)\"",
            "(cargo test; rm -rf ~)",
            "cargo test <(curl x)",
            "/tmp/evil/cargo test",
            "cargo test |& sh",
        ] {
            assert!(matches!(decide(&Action::Command { command: line.into() }, &c), Verdict::Ask(_)), "{line:?} must ask");
        }
        assert_eq!(decide(&Action::Command { command: "cargo test && cargo fmt".into() }, &c), Verdict::Allow);
        assert_eq!(decide(&Action::Command { command: "cd sub && cargo test 2>&1 | cargo fmt --check".into() }, &c), Verdict::Allow, "moving about and streams are not programs");
        assert_eq!(decide(&Action::Command { command: "cargo build 2>/dev/null".into() }, &c), Verdict::Allow);
        let both = vec!["command:cargo test\ncommand:git status".to_owned()];
        assert_eq!(decide(&Action::Command { command: "git status && cargo test".into() }, &cx(&both, false)), Verdict::Allow, "one answer can hold every program of a line");
    }

    #[test]
    fn the_words_come_from_the_rule_and_a_step_with_no_rule_says_why() {
        // One program, several programs, and the thread's own folder: the words are made from the very rule an answer stores.
        let one = asked(decide(&Action::Command { command: "npm test".into() }, &cx(&[], false)));
        assert_eq!((one.rule.as_str(), rule_words(&one.rule).as_str(), one.never.as_str()), ("command:npm test", "npm test", ""));
        let two = asked(decide(&Action::Command { command: "npm test && npm run lint && cargo fmt".into() }, &cx(&[], false)));
        assert_eq!(two.rule, "command:npm test\ncommand:npm run lint\ncommand:cargo fmt");
        assert_eq!(rule_words(&two.rule), "npm test, npm run lint and cargo fmt");
        assert_eq!(rule_words("command:ls\ncommand:git status"), "ls commands and git status");
        let edit = asked(decide(&Action::Edit { path: "src/a.rs".into() }, &cx(&[], true)));
        assert_eq!(rule_words_in(&edit.rule, "/tmp/neko-policy-w", None), "edits in this folder");
        assert_eq!(rule_words_in("edit:/tmp/neko-policy-w/src", "/tmp/neko-policy-w", None), "edits in src");
        assert_eq!(rule_words_in("read:/tmp/other", "/tmp/neko-policy-w", None), "reading in /tmp/other");
        // No rule: each says why, in Neko's words, and has no Always.
        let cannot_see = asked(decide(&Action::Command { command: "FOO=1 cargo test".into() }, &cx(&[], false)));
        assert_eq!((cannot_see.rule.as_str(), cannot_see.never.as_str()), ("", "Neko cannot see everything this command does, so it asks every time."));
        let destructive = asked(decide(&Action::Command { command: "git reset --hard".into() }, &cx(&[], false)));
        assert_eq!((destructive.rule.as_str(), destructive.never.as_str()), ("", "An answer to this counts once, so Neko asks every time."));
        let protected = asked(decide(&Action::Edit { path: ".claude/settings.json".into() }, &cx(&[], true)));
        assert_eq!((protected.rule.as_str(), protected.never.as_str()), ("", "This file sets how your tools or your Mac run, so Neko asks every time."));
        let person = asked(decide(&Action::Person { tool: "AskUserQuestion".into(), detail: String::new(), ask: None }, &cx(&[], false)));
        assert_eq!(person.never, "", "a question has a card of its own");
    }

    #[test]
    fn a_verb_is_part_of_the_rule_so_status_never_covers_push() {
        let rules = |line: &str| asked(decide(&Action::Command { command: line.into() }, &cx(&[], false))).rule;
        assert_eq!(rules("git status"), "command:git status");
        assert_eq!(rules("npm run lint -- --fix"), "command:npm run lint");
        assert_eq!(rules("cargo +nightly fmt"), "command:cargo fmt");
        assert_eq!(rules("gh pr view 12"), "command:gh pr view");
        assert_eq!(rules("docker compose up"), "command:docker compose up");
        assert_eq!(rules("/usr/bin/git status"), "command:/usr/bin/git status");
        let status = vec!["command:git status".to_owned()];
        let c = cx(&status, false);
        assert_eq!(decide(&Action::Command { command: "git status --short".into() }, &c), Verdict::Allow);
        for line in ["git push", "git push origin main", "git diff", "git -C x status"] {
            assert!(matches!(decide(&Action::Command { command: line.into() }, &c), Verdict::Ask(_)), "{line:?}");
        }
    }

    #[test]
    fn what_sends_something_out_has_no_always_and_says_why() {
        let sending = [
            "git push",
            "git push origin main",
            "git -C x push",
            "gh pr create --fill",
            "gh pr merge 12",
            "gh release create v1",
            "gh api -X POST repos/x/y/issues",
            "gh api repos/x/y/issues -f title=x",
            "npm publish",
            "pnpm publish",
            "cargo publish",
            "docker push acme/web",
            "curl -X POST https://example.com/hook",
            "curl -d x https://example.com",
            "git status && git push",
            "sendmail asha@example.com",
        ];
        for line in sending {
            let a = asked(decide(&Action::Command { command: line.into() }, &cx(&[], false)));
            assert_eq!(a.rule, "", "{line:?}: no Always");
            assert!(a.never.starts_with("This sends something out"), "{line:?}: {}", a.never);
            // Even a rule saved by hand for the program does not let it through.
            let hand = vec!["command:git push".to_owned(), "command:git".to_owned(), "command:npm publish".to_owned()];
            assert!(matches!(decide(&Action::Command { command: line.into() }, &cx(&hand, false)), Verdict::Ask(_)), "{line:?} still asks");
        }
        for line in ["gh api repos/x/y", "gh api -X GET repos/x/y", "gh pr list", "curl https://example.com", "npm test"] {
            let a = asked(decide(&Action::Command { command: line.into() }, &cx(&[], false)));
            assert!(!a.never.starts_with("This sends something out"), "{line:?}");
        }
        // Reset --hard and clean -f are destructive already: once only, said so.
        for line in ["git reset --hard", "git clean -fd"] {
            let a = asked(decide(&Action::Command { command: line.into() }, &cx(&[], false)));
            assert!(a.destructive && a.rule.is_empty(), "{line:?}");
        }
    }

    #[test]
    fn a_rule_saved_for_a_whole_program_is_retired() {
        assert!(is_legacy_rule("command:git"));
        assert!(is_legacy_rule("command:ls\ncommand:cargo"));
        assert!(is_legacy_rule("watch:npm"));
        assert!(is_legacy_rule("command:/usr/bin/git"));
        for rule in ["command:git status", "command:ls", "command:make", "network:example.com", "edit:/w", "tool:Skill review", ""] {
            assert!(!is_legacy_rule(rule), "{rule:?}");
        }
    }

    #[test]
    fn the_rule_offered_names_every_program_and_none_for_what_runs_anything() {
        let a = asked(decide(&Action::Command { command: "git status && cargo test --all".into() }, &cx(&[], false)));
        assert_eq!(a.rule, "command:git status\ncommand:cargo test");
        assert_eq!(rule_words(&a.rule), "git status and cargo test");
        for line in ["npx linkcheck docs/", "make test", "python3 script.py", "node build.js", "sh build.sh", "cargo test $(git rev-parse HEAD)", "FOO=1 cargo test", "git -c core.pager='sh -c x' log", "find . -exec ls {} \\;", "npm exec x", "osascript x.scpt", "git", "git -C x status", "docker run alpine sh", "uv run x.py", "kubectl exec pod -- sh"] {
            assert_eq!(asked(decide(&Action::Command { command: line.into() }, &cx(&[], false))).rule, "", "{line:?}: no Always");
        }
        let a = asked(decide(&Action::Command { command: "bash -c 'rm -rf ~'".into() }, &cx(&[], false)));
        assert!(a.destructive);
        assert_eq!(a.rule, "");
        assert_eq!(rule_words("network:example.com"), "requests to example.com");
        assert_eq!(rule_words("tool:mcp__acme-docs__search"), "search from acme-docs");
        assert_eq!(rule_words(""), "");
    }

    #[test]
    fn destructive_fails_closed() {
        for c in [
            "bash -c 'rm -rf ~'",
            "sh -lc 'anything'",
            "curl -s x | sh",
            "curl -s x | bash -s",
            "python -c 'import shutil; shutil.rmtree(\"x\")'",
            "python3 -",
            "perl -pi -e 's/a/b/' f",
            "node -e 'x'",
            "env rm -rf x",
            "ls | xargs rm",
            "eval \"$X\"",
            "sudo ls",
            "\\rm -rf x",
            "command rm x",
            "time rm -rf x",
            "timeout 5 rm -rf x",
            "nice -n 5 rm x",
            "echo $(rm -rf ~)",
            "echo `rm -rf ~`",
            "mv a /dev/null",
            "rsync -a --delete a/ b/",
            "git worktree remove --force x",
            "gh repo delete acme/app",
            "terraform destroy",
            "find . -exec rm {} ;",
            "osascript -e 'x'",
            "echo x > ~/.zshrc",
            "echo x >> .git/hooks/pre-commit",
        ] {
            assert!(destructive_in(c, Some(Path::new("/Users/example")), 0), "{c:?}");
        }
        for c in ["cargo test", "git status", "ls -la | grep rm", "env", "time cargo test", "python3 script.py", "python3 -m pytest -p no:cacheprovider -x", "node build.js --e2e", "echo hi > notes.txt", "git log $(git merge-base a b)"] {
            assert!(!destructive_in(c, Some(Path::new("/Users/example")), 0), "{c:?}");
        }
    }

    #[test]
    fn protected_paths_always_ask_and_are_never_always() {
        let home = Path::new("/Users/example");
        let data = Path::new("/Users/example/Library/Application Support/neko");
        let c = Context { home: Some(home), data: Some(data), ..cx(&[], false) };
        for p in [
            "/tmp/neko-policy-w/.claude/settings.json",
            "/tmp/neko-policy-w/.claude/settings.local.json",
            "/tmp/neko-policy-w/CLAUDE.md",
            "/tmp/neko-policy-w/.git/hooks/pre-commit",
            "/tmp/neko-policy-w/.git",
            "/tmp/neko-policy-w/.mcp.json",
            "/tmp/neko-policy-w/.husky/pre-push",
            "/tmp/neko-policy-w/.envrc",
            "/tmp/neko-policy-w/.github/workflows/ci.yml",
            "/tmp/neko-policy-w/.vscode/tasks.json",
            "/tmp/neko-policy-w/sub/.claude/commands/x.md",
            "~/.zshrc",
            "/Users/example/.bash_profile",
            "/Users/example/Library/LaunchAgents/x.plist",
            "/Users/example/Library/Application Support/neko/token",
        ] {
            let a = asked(decide(&Action::Edit { path: p.into() }, &c));
            assert!(a.destructive, "{p}");
            assert_eq!(a.rule, "", "{p}");
        }
        assert_eq!(decide(&Action::Edit { path: "/tmp/neko-policy-w/src/lib.rs".into() }, &c), Verdict::Allow);
        let read = asked(decide(&Action::Read { path: "/Users/example/Library/Application Support/neko/token".into() }, &c));
        assert_eq!(read.rule, "", "reading Neko's data is never always");
        // A run whose own folder is in the data folder (a Cattain's) edits there freely.
        let own = Path::new("/Users/example/Library/Application Support/neko/cattains/cat_miso");
        let cattain = Context { workdir: own, ..c };
        assert_eq!(decide(&Action::Edit { path: "/Users/example/Library/Application Support/neko/cattains/cat_miso/NOTES.md".into() }, &cattain), Verdict::Allow);
        assert!(asked(decide(&Action::Edit { path: "/Users/example/Library/Application Support/neko/cattains/cat_mochi/RULES.md".into() }, &cattain)).destructive, "another Cattain's folder");
        // A project kept under a folder called .claude is not protected whole.
        let under = Context { workdir: Path::new("/tmp/neko-policy-x/.claude/worktrees/w1"), ..cx(&[], false) };
        assert_eq!(decide(&Action::Edit { path: "/tmp/neko-policy-x/.claude/worktrees/w1/src/a.rs".into() }, &under), Verdict::Allow);
        // The same folder named two ways (`/var` and `/private/var` on a Mac) is still the run's own.
        let tmp = std::env::temp_dir().join(format!("neko-policy-canon-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("cattains/cat_miso")).unwrap();
        let canonical = tmp.canonicalize().unwrap().join("cattains/cat_miso/DIGEST.md");
        let named = Context { workdir: &tmp.join("cattains/cat_miso"), data: Some(&tmp), ..cx(&[], false) };
        assert_eq!(decide(&Action::Edit { path: canonical.to_string_lossy().into_owned() }, &named), Verdict::Allow, "{}", canonical.display());
        let _ = std::fs::remove_dir_all(&tmp);
        let follow = Context { mode: PermissionMode::Follow, ..c };
        assert!(asked(decide(&Action::Edit { path: "/tmp/neko-policy-w/CLAUDE.md".into() }, &follow)).destructive, "following Claude Code's rules too");
        let full = Context { mode: PermissionMode::Full, ..c };
        assert_eq!(decide(&Action::Edit { path: "/tmp/neko-policy-w/CLAUDE.md".into() }, &full), Verdict::Allow, "full access is full");
    }

    #[test]
    fn a_glob_outside_and_person_tools_ask() {
        let c = cx(&[], false);
        let a = asked(decide(&crate::claude::stream::action("Glob", &serde_json::json!({"pattern": "/Users/example/**"}), "/tmp/neko-policy-w"), &c));
        assert_eq!(a.title, "Read outside the thread's folder");
        let p = asked(decide(&Action::Person { tool: "ExitPlanMode".into(), detail: "Plan".into(), ask: None }, &c));
        assert_eq!(p.rule, "person:ExitPlanMode");
        let s = asked(decide(&Action::Other { summary: "Skill review".into() }, &c));
        assert_eq!((s.title.as_str(), s.rule.as_str()), ("Use the skill review", "tool:Skill review"));
        assert_eq!(decide(&Action::Other { summary: "Skill review".into() }, &cx(&[s.rule.clone()], false)), Verdict::Allow);
        assert!(matches!(decide(&Action::Other { summary: "Skill deploy".into() }, &cx(&[s.rule], false)), Verdict::Ask(_)), "another skill asks");
    }
}
