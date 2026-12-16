//! The agent contract (docs/knowledge/runtimes.md): what every runtime Neko can start does, in Neko's own words.
//!
//! A runtime is an agent CLI already installed and signed in on this Mac (Claude Code today). It is found and read with
//! [`Runtime::detect`], which spends nothing. [`Runtime::start`] runs it on a task's words in a folder and hands back a [`Control`]
//! and a stream of [`AgentEvent`]s. The stream always ends with exactly one [`AgentEvent::Finished`], then closes. Through the
//! control the daemon sends a follow-up ([`Control::steer`]), answers a permission request ([`Control::answer`]) and stops the run
//! ([`Control::stop`]; the stream then ends within a second with [`Outcome::Stopped`]).
//!
//! The events are Neko's, not the CLI's: a runtime maps its CLI's protocol onto them, and nothing above this module knows which CLI
//! ran. Permission requests carry an [`Action`], so Neko's own policy (`policy.rs`) decides what goes ahead without asking.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use neko_protocol::{PermissionMode, Pricing};

/// What `detect` found.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Detection {
    pub found: bool,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    /// None when the CLI cannot say without spending anything.
    pub signed_in: Option<bool>,
    pub login: Option<Login>,
    /// Its `--help` lists `--effort` (protocol 30): a thread's Effort chip is shown only then.
    pub effort: bool,
    /// The models the CLI itself lists, when it has a catalogue to read for free (Codex: `codex debug models`); empty when the runtime's
    /// models are known by heart (Claude Code's aliases).
    pub models: Vec<neko_protocol::ModelChoice>,
}

/// Which login the CLI uses, as it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Login {
    /// A subscription; the plan's name if the CLI gives one ("max", "team").
    Subscription(Option<String>),
    /// An API key: calls are charged.
    ApiKey,
    /// A cloud provider's account (Bedrock, Vertex): calls are charged there.
    Cloud(String),
    Other(String),
}

impl Login {
    /// How a reported cost is to be read under this login.
    pub fn pricing(&self) -> Pricing {
        match self {
            Login::Subscription(_) => Pricing::ApiEquivalent,
            Login::ApiKey | Login::Cloud(_) => Pricing::Charged,
            Login::Other(_) => Pricing::Unknown,
        }
    }

    /// In words, for Settings.
    pub fn words(&self, vendor: &str) -> String {
        match self {
            Login::Subscription(Some(plan)) => format!("{vendor} subscription ({})", capitalise(plan)),
            Login::Subscription(None) => format!("{vendor} subscription"),
            Login::ApiKey => "API key".to_owned(),
            Login::Cloud(c) => c.clone(),
            Login::Other(o) => o.clone(),
        }
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// What a run is asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartSpec {
    /// The person's words for this turn.
    pub words: String,
    /// The folder the agent works in (it exists).
    pub workdir: PathBuf,
    /// The CLI's conversation to continue.
    pub resume: Option<String>,
    pub mode: PermissionMode,
    /// In "Ask before risky steps": where the run's hook helper reaches the daemon. None in the other modes.
    pub hook: Option<HookLink>,
    /// Standing instructions for the agent on this run (the task's cat: `cats::block`), given the way the CLI takes them best. Text
    /// only: they change no permission, flag or hook.
    pub instructions: Option<String>,
    /// A file of MCP servers for this run alone (the plugins that go to the task's cat): handed on as `--mcp-config`. Written by the
    /// daemon with mode 0600 and removed when the run ends; the CLI keeps its own MCP servers too (docs/knowledge/plugins.md).
    pub mcp_config: Option<PathBuf>,
    /// Also load the MCP servers in the person's own Claude Code settings. Off: `--strict-mcp-config`, so the run has only what
    /// `mcp_config` names.
    pub own_mcp: bool,
    /// The model this run asks for (a Cattain's own thread: `--model`). None: `NEKO_CLAUDE_MODEL` when the daemon has it, else the
    /// CLI's default.
    pub model: Option<String>,
    /// Folders the agent may also read (a Cattain's project), handed on as `--add-dir`.
    pub add_dirs: Vec<PathBuf>,
    /// Tools the CLI is not given at all (`--disallowedTools`): a kitten in its thread's own folder cannot edit.
    pub disallowed: Vec<String>,
    /// How hard the agent thinks (`--effort`), when the thread chose. None: the CLI's own (protocol 30).
    pub effort: Option<String>,
    /// This one message runs in plan mode (`/plan`): `--permission-mode plan` in place of the thread's mode, for this run only.
    pub plan: bool,
    /// Resume `resume` as a new session of its own (`--fork-session`, protocol 51): the conversation up to now is the new session's
    /// start, and the first one is left as it was. Only with `resume`; a side question and the first run of a forked thread.
    pub fork: bool,
    /// The plugins whose sending steps the Outbox holds (docs/knowledge/outbox.md). When there are any, the run has its hook in every
    /// mode, for those tools at least.
    pub outbox: Vec<crate::outbox::Rule>,
    /// The Claude account's configuration folder (protocol 57): set as `CLAUDE_CONFIG_DIR` in this run's environment, and nothing else
    /// about the environment changes (`HOME` is never touched, so the keychain paths stay intact). None: the CLI's own folder.
    pub config_dir: Option<PathBuf>,
}

/// What a run's own MCP server needs to reach the daemon (docs/knowledge/subagents.md): written into Neko's own entry of the run's
/// `mcp_config` (its `env`, a 0600 file removed when the run ends), so only that server has it; never the CLI's environment, which
/// every command the agent runs and every other server would inherit, and never argv.
#[derive(Clone, PartialEq, Eq)]
pub struct McpLink {
    pub port: u16,
    pub secret: String,
}

impl std::fmt::Debug for McpLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "McpLink {{ port: {}, secret: <hidden> }}", self.port)
    }
}

pub const MCP_PORT_ENV: &str = "NEKO_MCP_PORT";
pub const MCP_SECRET_ENV: &str = "NEKO_MCP_SECRET";

/// How a run's `PreToolUse` hook helper (`neko-daemon --hook`) reaches the daemon: its loopback port and the run's own secret,
/// handed to the CLI's environment for that run only (docs/knowledge/permissions.md).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookLink {
    pub port: u16,
    pub secret: String,
    /// The helper Claude Code runs as the hook (the daemon's own binary).
    pub helper: PathBuf,
}

/// The environment variables a hook helper reads.
pub const HOOK_PORT_ENV: &str = "NEKO_HOOK_PORT";
pub const HOOK_SECRET_ENV: &str = "NEKO_HOOK_SECRET";

/// What a tool wants to do, as Neko's policy sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Read a file or a folder.
    Read { path: String },
    /// Write, edit or create a file.
    Edit { path: String },
    /// Run a command line.
    Command { command: String },
    /// Run a check command again and again, unattended, until it succeeds: Neko's `watch_command` (docs/knowledge/waits.md).
    Watch { command: String },
    /// Reach the network (a URL or a search).
    Network { target: String },
    /// Open an address in the cat's own browser (the browser plugin's `browser_open`, docs/knowledge/browser.md): a site, with whatever
    /// sign-ins that cat's browser has kept.
    Browse { url: String },
    /// A tool of an MCP server (`mcp__<server>__<tool>`): a plugin of Neko's, or one of the person's own Claude Code servers. `input` is
    /// what it was called with, as compact JSON (shortened).
    Mcp { server: String, tool: String, input: String },
    /// Something Claude Code puts to the person themselves (`AskUserQuestion`, `ExitPlanMode`): a request with a card of its own (the
    /// plan, or the questions and their answers: `ask`). `detail` is what it puts, shortened.
    Person { tool: String, detail: String, ask: Option<neko_protocol::PersonAsk> },
    /// Anything else, named by the tool.
    Other { summary: String },
    /// Claude Code's own bookkeeping (its to-do list, a subagent, a tool search) and Neko's own named tools: nothing on the Mac
    /// changes by it, so Neko leaves it to Claude Code.
    Internal { tool: String },
}

/// How a run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Stopped,
    /// The person interrupted the turn (⌘Return with new words): the run ended on purpose and a new one starts with the words. The
    /// daemon makes this of a `Stopped` it asked for; a runtime reports `Stopped`.
    Interrupted,
    Failed(Failure),
}

/// Why a run failed, so the task can say what to do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NotInstalled,
    NotSignedIn,
    /// The account's usage limit. `resets` is the CLI's own words or time for when it resets, if it said.
    UsageLimit { resets: Option<String> },
    /// The working folder is gone.
    FolderGone,
    /// The CLI ended without finishing: its exit code and its last words on stderr (shortened).
    Crashed { code: Option<i32>, words: String },
    /// The CLI said the run failed; its words.
    Reported(String),
    /// Ran past the wall-clock limit.
    TimedOut,
    /// Said nothing for too long.
    Stalled,
    /// The provider was busy or overloaded (a 529 or a 5xx) and Claude Code's own retries ran out. `tries`: the highest retry number
    /// it reported (0 when it reported none), `secs`: how long it kept trying (the daemon measures it), `model`: the model it asked.
    Busy { tries: u32, secs: Option<u64>, model: Option<String> },
    /// Asking before risky steps, a step ran that Neko's hook could not check; the words name it.
    Unchecked { step: Option<String> },
    /// Asking before risky steps, the hook helper is missing or cannot run, so nothing started.
    HookMissing,
}

/// One limit window as a CLI reported it in a limit event (docs/knowledge/usage.md). Only what it said: no share is guessed.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitReport {
    /// `five_hour`, `seven_day`, `seven_day_opus`, `seven_day_sonnet`, `seven_day_overage_included`, `overage`.
    pub kind: String,
    /// The share used, 0 to 1 and a little above when use ran past the cap.
    pub utilization: Option<f64>,
    pub status: Option<String>,
    /// When it resets, Unix seconds.
    pub resets_at: Option<i64>,
}

/// The usage a CLI reported for a run. Figures it did not report are zero or None, never guessed.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Reported {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub cost_usd: Option<f64>,
    pub model: Option<String>,
    /// The context the last model call held (its input, cache read and cache written), when a message reported its usage.
    pub context_tokens: Option<u64>,
    /// The model's context window, when the CLI reported it.
    pub context_window: Option<u64>,
    /// Of `input_tokens`, what was written to the prompt cache (`cache_creation_input_tokens`), when the CLI reported usage.
    pub cache_write_tokens: Option<u64>,
}

/// Neko's events, the same for every runtime.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentEvent {
    /// The CLI is up: its conversation id (for a follow-up) and model, when it says.
    Started { session: Option<String>, model: Option<String> },
    /// Words of the answer, as they arrive.
    TextDelta(String),
    /// The current block of words is whole.
    TextDone,
    /// The agent began thinking (Claude Code sends no words for it, only that it thinks).
    ThinkingStarted,
    /// Thinking, as it arrives.
    ThinkingDelta(String),
    ThinkingDone,
    /// A tool call began: its id, its name, a few words of what it does, and its input (shortened).
    ToolStarted { id: String, name: String, summary: String, input: String },
    /// A tool call ended, with its output (shortened). `ok` is false only when the tool could not run (denied, an error, cut
    /// off); a command that ran and exited non-zero is `ok` with its `exit` code.
    ToolFinished { id: String, ok: bool, output: String, exit: Option<i32> },
    /// The agent asks to do something. Answer with [`Control::answer`] and the same id. `tool_use` is the call it is for.
    PermissionAsked { id: String, tool: String, action: Action, tool_use: Option<String> },
    /// A step a plugin declares as sending, caught by the run's hook (docs/knowledge/outbox.md): held as a draft card. `id` is the hook's
    /// request (`hook:…`), `plugin` and `tool` the server and tool, `input` exactly what the tool was called with.
    DraftAsked { id: String, plugin: String, tool: String, input: serde_json::Value, tool_use: Option<String> },
    /// The CLI took back a request it asked (it no longer needs the answer).
    PermissionWithdrawn { id: String },
    /// A hook gave Claude Code no usable verdict, and it ran the call unchecked (it fails open).
    Unchecked { tool_use: Option<String> },
    Usage(Reported),
    /// The account's limit news: `status` is as the CLI said it (`allowed`, `allowed_warning`, `rejected`…), `resets_at` seconds
    /// since the epoch when it said. The daemon holds back runs it starts by itself while the limit is reached.
    RateLimit { status: String, resets_at: Option<i64>, windows: Vec<LimitReport> },
    /// The provider was busy and Claude Code is trying again (`system` / `api_retry`): which retry this is, the most it will make, and
    /// how long it waits first. Shown while it lasts; never stored.
    Retrying { attempt: u32, max: u32, delay_ms: u64, status: Option<u16> },
    /// The agent began a new model call (a message of its own, not a subagent's): everything the person wrote to it before the call
    /// began is in it. With [`AgentEvent::StepEnded`], what tells the daemon that a steered message was read.
    StepBegan,
    /// That model call is over.
    StepEnded,
    /// The CLI consumed one of the user messages written to it (the first, or a steer): it is in the conversation now, read in this
    /// turn or the next. `text` is the message as the CLI echoed it. The daemon settles a steer, or the reports a message carried, on
    /// this alone (docs/knowledge/runtimes.md, "When a run ends").
    Consumed { text: String },
    /// The CLI said something, whatever it was (any line on its stdout, a subagent's own lines inside a `Task` call too): it is alive.
    /// Never stored or shown; the daemon's silence limit counts from the last one (docs/knowledge/run-guard.md). `quiet_ms`: while a
    /// tool call that may rightly run in silence is open (a shell command, for its own timeout and a minute more), how long silence
    /// is still healthy; None when no such call is open, and the usual limit applies.
    Alive { quiet_ms: Option<u64> },
    /// The last event.
    Finished(Outcome),
}

/// A permission answer, as a runtime passes it on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Allow,
    Deny,
}

/// Why a runtime could not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlError(pub String);

/// The running agent, as the daemon steers it. Safe to call from any thread.
pub trait Control: Send + Sync {
    /// More words from the person, while it runs.
    fn steer(&self, words: &str) -> Result<(), ControlError>;
    /// The answer to a [`AgentEvent::PermissionAsked`].
    fn answer(&self, id: &str, answer: Answer) -> Result<(), ControlError>;
    /// The person's answer to a person-facing tool (`AskUserQuestion`, `ExitPlanMode`): allowed with `answers` (what the person picked,
    /// question by question, filled into the tool's input as `answers`), or denied with `message` (what the agent reads: the person's
    /// note). The default is [`Control::answer`] alone.
    fn answer_person(&self, id: &str, allow: bool, answers: &[neko_protocol::QuestionAnswer], message: Option<&str>) -> Result<(), ControlError> {
        let _ = (answers, message);
        self.answer(id, if allow { Answer::Allow } else { Answer::Deny })
    }
    /// Stops it, politely first (docs/knowledge/run-guard.md): the CLI's own interrupt where it has one (its turn ends, the
    /// conversation is kept), then SIGTERM to it and everything it started, then SIGKILL to whatever is left. The event stream ends
    /// with [`Outcome::Stopped`] within a second for a CLI that hears its interrupt, and within a few seconds at most. Calling it twice
    /// is harmless.
    fn stop(&self);
    /// Ends it at once with SIGKILL, it and everything it started: the daemon is stopping, or a step ran that Neko could not check.
    /// The stream ends with [`Outcome::Stopped`] within a second. The default is [`Control::stop`]. Harmless twice, and after `stop`.
    fn kill(&self) {
        self.stop();
    }
    /// Ends the turn that is running, keeping the conversation resumable (the CLI's own interrupt where it has one). The stream ends
    /// with [`Outcome::Stopped`] soon after: within a few seconds at most, because a CLI that does not answer is stopped. The default
    /// is [`Control::stop`]. Calling it twice is harmless.
    fn interrupt(&self) {
        self.stop();
    }
    /// Whether the agent still takes words now. False once its turn is over and its input is closed, while the process ends: words
    /// sent then wait for the next run instead (docs/knowledge/composer.md). The default is true.
    fn takes_words(&self) -> bool {
        true
    }
}

/// A started run: its control and its events.
pub struct Started {
    pub control: Arc<dyn Control>,
    pub events: Receiver<AgentEvent>,
}

/// An agent CLI Neko can run.
pub trait Runtime: Send + Sync {
    /// Short and stable ("claude").
    fn id(&self) -> &'static str;
    /// For people ("Claude Code").
    fn name(&self) -> &'static str;
    /// The one line that signs in, for Settings and for the notice when it is not signed in.
    fn sign_in_line(&self) -> &'static str;
    /// The one line that installs it.
    fn install_line(&self) -> &'static str;
    /// Finds the CLI and reads its version and login, spending nothing.
    fn detect(&self) -> Detection;
    /// Runs it. An error is a failure before anything ran (not installed, the folder gone).
    fn start(&self, spec: StartSpec) -> Result<Started, Failure>;
    /// Whether the account whose configuration folder is `config_dir` is signed in, and how, as the CLI itself says. Spends nothing and
    /// reads no credential: it is the same status line `detect` reads, with the account's folder in its environment. `(None, None)`
    /// when the CLI cannot say, or has no accounts.
    fn account_status(&self, _config_dir: &std::path::Path) -> (Option<bool>, Option<Login>) {
        (None, None)
    }
    /// The program, arguments and environment that sign in the account whose folder is `config_dir`, run in Neko's own terminal so the
    /// person finishes the sign-in themselves. None when the runtime has no such step.
    fn sign_in_command(&self, _config_dir: &std::path::Path) -> Option<SignInCommand> {
        None
    }
}

/// A sign-in to run in a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Shortens `s` to at most `max` bytes at a character boundary, saying how much was left out.
pub fn shorten(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut cut = max;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}\n… ({} more bytes)", &s[..cut], s.len() - cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorten_keeps_characters_whole() {
        assert_eq!(shorten("abc", 5), "abc");
        assert!(shorten("ééé", 3).starts_with('é'));
        assert!(shorten(&"x".repeat(100), 10).ends_with("(90 more bytes)"));
    }

    #[test]
    fn logins_say_how_a_cost_reads() {
        assert_eq!(Login::Subscription(Some("max".into())).pricing(), Pricing::ApiEquivalent);
        assert_eq!(Login::ApiKey.pricing(), Pricing::Charged);
        assert_eq!(Login::Subscription(Some("max".into())).words("Claude"), "Claude subscription (Max)");
    }
}
