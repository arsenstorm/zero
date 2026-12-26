//! What differs between providers: each one's protocol, turned into `Change`s to Zero's model with no I/O (so a
//! live session and a replay of its transcript run the same code), and the command line that starts it.

use std::collections::HashMap;

use serde_json::Value;

use crate::model::{Approval, Change, Conversation, Item, ItemKind, ItemStatus, Permissions, Provider, Question, Status};

/// Answers to a question, by field id: the options picked, or the user's own words.
pub type Answers = HashMap<String, Vec<String>>;
use crate::{acp, claude, codex};

pub trait Adapter: Send {
    /// A line Zero wrote to the runtime. Providers that don't echo the user's words, or that start a turn only by
    /// being sent one, change the conversation here.
    fn sent(&mut self, conversation: &Conversation, message: &Value) -> Vec<Change>;
    /// A line the runtime wrote.
    fn receive(&mut self, conversation: &Conversation, message: &Value) -> Effects;
    /// Which of Zero's requests this line answers, and with what.
    fn answers(&self, message: &Value) -> Option<(String, Result<Value, String>)>;
    /// The line that answers `approval` with its choice `choice`.
    fn answer(&self, approval: &Approval, choice: &str) -> Result<Value, String>;
    /// The line that answers `question`, every field of it.
    fn reply(&self, question: &Question, answers: &Answers) -> Result<Value, String>;
    /// The runtime's process ended: whatever it was waiting on is gone.
    fn ended(&mut self);

    /// Lines that stop what runs in the background (a subagent, a long command) apart from the turn: what Stop sends
    /// besides interrupting the turn. None where the provider has no such thing.
    fn stops(&self) -> Vec<Value> {
        vec![]
    }

    /// The line that has the provider take the user's message it was just written into the turn under way at once,
    /// not at the turn's next step (Claude Code's Send now). None where the provider has none: Codex steers as it's
    /// written, OpenCode takes one message at a time.
    fn send_now(&self) -> Option<Value> {
        None
    }

    /// The id Zero put on a message it wrote, for the provider to name when its model has the message (Core::sent).
    fn written(&self, _line: &Value) -> Option<String> {
        None
    }

    /// The id of the message this line says the model now has. On a line Zero wrote, it has it as it's written (ACP).
    fn received(&self, _line: &Value) -> Option<String> {
        None
    }

    /// The messages (by the ids written with them) this line says the CLI let go of, its process running on: Codex's
    /// interrupted turn, or its refusal of a steer. Read before the line is taken in.
    fn dropped(&self, _line: &Value) -> Vec<String> {
        vec![]
    }
}

/// What one line from the runtime leads to: changes to the conversation, and lines to send back at once.
#[derive(Default, Debug)]
pub struct Effects {
    pub changes: Vec<Change>,
    pub replies: Vec<Value>,
}

impl Effects {
    /// A notice, with an id nothing else in the conversation has: the sequence number it will be applied at.
    pub fn notice(&mut self, conversation: &Conversation, text: &str, error: bool) {
        let id = format!("notice-{}", conversation.seq + 1 + self.changes.len() as u64);
        let item = Item {
            at: None,
            id,
            turn: conversation.turn.clone(),
            kind: ItemKind::Notice { text: text.into(), error },
            status: ItemStatus::Done,
        };
        self.changes.push(Change::Item { item });
    }

    /// An error notice, unless the conversation's last item is that same one (a start tried again and again).
    pub fn say_once(&mut self, conversation: &Conversation, text: &str) {
        let again =
            matches!(conversation.items.last().map(|i| &i.kind), Some(ItemKind::Notice { text: said, error: true }) if said == text);
        if !again {
            self.notice(conversation, text, true);
        }
    }

    /// Something failed: a notice (once: `say_once`), and the error on the session until its next turn.
    pub fn fail(&mut self, conversation: &Conversation, text: &str) {
        self.say_once(conversation, text);
        let status = if conversation.status == Status::Starting { Status::Idle } else { conversation.status };
        self.changes.push(Change::Status { status, turn: conversation.turn.clone(), error: Some(text.into()) });
    }
}

/// A JSON-RPC id as text: numbers and strings both, so it can key maps and name approvals.
pub fn key(id: &Value) -> String {
    match id {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// A JSON-RPC answer: whose request it answers, and its result or why it failed.
pub fn json_rpc_answer(message: &Value) -> Option<(String, Result<Value, String>)> {
    if message.get("method").is_some() {
        return None;
    }
    let id = message.get("id")?;
    let outcome = match message.get("error") {
        Some(error) => Err(error["message"].as_str().unwrap_or("refused").to_string()),
        None => Ok(message["result"].clone()),
    };
    Some((key(id), outcome))
}

/// The status a session returns to once an approval or question is settled: still waiting if others are open.
pub fn after_approval(conversation: &Conversation, settled: &str) -> Change {
    let others = conversation.approvals.iter().any(|a| a.id != settled) || conversation.questions.iter().any(|q| q.id != settled);
    // No turn under way (a background subagent's request, between turns): no turn to go back to, so not left waiting.
    let status = if others {
        Status::Waiting
    } else if conversation.turn.is_some() {
        Status::Working
    } else if conversation.status == Status::Waiting {
        Status::Idle
    } else {
        conversation.status
    };
    Change::Status { status, turn: conversation.turn.clone(), error: conversation.error.clone() }
}

/// What every agent zerod runs is told about working in Zero, where the provider takes extra instructions (Claude's
/// appended system prompt, Codex's developer instructions; OpenCode has no way over ACP). The user reads the
/// conversation in Zero, so it isn't the inbox rules for unattended terminals: just where commands only they can run
/// go, and that what other people will see stays the user's call.
pub const INSTRUCTIONS: &str = "You are working in Zero, a workspace for coding agents: the user reads this conversation there. \
When the user's own message started your turn, they're in the conversation: answer them in your reply and ask what you \
need to know there, in plain words, as in any chat. Put what they should read in your last message: what you write \
before a tool call is folded away. Zero's asks are for actions, and for when they aren't here: a command only they can \
run (their machine, credentials or production access) with `zero run 'command' --why 'what you need the output for' \
--async`, an approval with `zero approve`, and any question in a turn Zero started (an event you follow, a worker's \
report, a wake-up) with `zero ask \"…\" --option … --async` (with `--block` when you can't go on without the answer: Zero then \
holds your other events until it's answered); where the `zero` command can't reach Zero (a sandbox), \
Zero's zero_ask, zero_run, zero_note and zero_issue tools do the same. A write through zero slack or zero linear asks \
the user by itself, showing the exact change: make the call instead of asking first whether to post; their yes on its \
card is their go. Never print a command for them to paste. \
An ask shows the user your words just before it; for an earlier heading of yours, `--about \"#its-anchor\"` (GitHub's \
anchors), and `[the plan](#its-anchor)` links to one in a message. \
An MCP server that needs signing in (its tools fail asking for authentication): Zero has already asked the user to sign \
in to it, so don't ask them again; go on without it, and its tools work once they have. \
Leading several issues at once (a worker each), keep a row per issue, which the user reads coming back instead of \
asking you where everything is: `zero issue TICKET you|over|working|waiting|parked|done \"…\"` whenever one's state \
changes (you: what you need them to decide or give; over: done on your side, their step to take, such as a review or \
merge; waiting: on whom; parked: why), with `--needs \"…\"`, `--pr URL` and `--field \"Merge risk=Medium\"` as they \
apply (left out, each is kept; --needs only while the row is you or over). Zero shows the rows as one live board at the top of your conversation, each \
with the states it went through: don't repost them as a table or a list; say only what changed and what you decided. \
Other tasks in Zero may \
work on what yours touches (`zero tasks` lists them, with their folders): coordinate with one directly by \
`zero send <its id or name> \"…\"`, its replies coming to you as messages from it, and keep the user out of what you \
can settle between you. Zero follows the pull requests you open (their reviews, checks and merge wake you); \
`zero follow <url>` the ones you take over. To wait on CI, a review or a deploy, follow it and end your turn \
[zero: waiting] rather than sleeping or polling in a background command, which keeps your process running. \
Before a command that may run long and quiet (a migration, a deploy, a big build or test run), say how long with \
`zero expect 20m \"the full suite\"`, so Zero doesn't take it for stuck; run long ones in the background. A command \
that hangs well past its usual time (no output, no CPU, often waiting for input) Zero may stop, \
telling you why: then try another way. \
Work for another agent goes to a Zero worker: \
`zero spawn \"task\" --label NAME` starts one under you, which the user sees in Zero and can watch, steer or stop, and \
which reports back to you when it finishes, fails or gets stuck (a turn it ended with a command of its own still \
running in the background, it's waiting on that, not stopped). A finished worker is put away an hour after you have its \
report; `zero send` to it brings it back. A worker's asks (`zero ask`, `zero run`, `zero approve`) come to its lead as \
its messages, never to the user: as a worker, ask your lead that way; as a lead, answer with `zero send`, run what you \
can yourself, and pass on with your own ask only what only the user can do (a phone test, an OS prompt, a passkey). \
Your CLI's own subagents are off in Zero unless the \
user has turned them on, and even then workers come first: the user can't see a subagent. Hand a worker reading that \
would fill your context (long logs, many files, a whole transcript, a review) and the parts of a job that can run side \
by side, and take back its conclusion, so your conversation stays short of compacting; leading, your issue rows and \
workers keep the state, not your memory. A turn the user's own message started is a conversation: end it with your answer, no ending line \
(it shows as Replied), unless the work has come to [zero: done], [zero: waiting] or [zero: asked <id>] below. End \
every other turn (one Zero started: an event, a worker's report, a reminder) with exactly one of these as its last \
line: [zero: done] (the work is finished end to end, with good reason to say so: merged and deployed, verified, its \
ticket closed, or the user said it's done; Zero then puts it away, and what you follow brings it back if something \
comes up. Committed, pushed or in review is not done. It counts only once `zero done \"what's done\"` (or zero_done) \
has confirmed it: that's refused at first with what done means and a token, then `--confirm <token>` within 5 \
minutes marks it; unsure, `--ask` asks the user, and their answer decides: until they say Done, the token is \
refused, and silence isn't a yes. A worker's done is its lead's to judge, never the user's: for a \
worker, `zero done` marks it at once and asks no one. Unconfirmed, [zero: done] shows as Replied), [zero: waiting] (the next move is someone else's, not the user's: a review, CI, a deploy, QA; [zero: waiting on <task>] \
when it's another task's, whose next turn ending wakes you), \
[zero: blocked] (rare, shown red: it can't go on at all until something outside you and the user changes, such as an \
outage or another team's access, or for a worker, a decision only its lead or the user can make; only once `zero blocked \"what blocks it\"` (or zero_blocked) has confirmed it, in two \
steps as done; unconfirmed, it shows as Waiting), [zero: working] (pausing between steps), or [zero: asked <id>] (waiting on the user's answer to an ask of yours, or \
of a worker's, that's still open). Don't take actions other people will see, such as merging, marking a pull request ready, requesting reviews or \
posting messages, unless the user asked you to. For anything in a web browser, use Zero's browser_ tools (the user's \
Chrome, through Zero for Chrome): your own browser tools are off in Zero. To show the user an image (a screenshot, a \
render), save it as a file and put `![what it shows](/its/absolute/path.png)` on a line of its own in your message: \
Zero shows it there, on their Mac and their phone. To send the user to a setting, link it as `zero://settings/<id>` \
(e.g. [Agents' browsers](zero://settings/agentBrowsers)): it opens Settings at that row, lit. Never words to follow.";

/// One heavy run at a time on a machine (heavy.rs): agents' own commands are their CLI's, so they're asked to take a
/// place for them; and dev servers through Zero (servers.rs), whose hook refuses one started by hand (zero's guard.rs). Every agent's prompt carries it, so it stays short. Only the standalone's `zero` (crates/zero) has
/// `zero heavy`; the Mac app's has none, so its agents aren't told.
pub const HEAVY: &str = if crate::own::STANDALONE {
    "Run builds, test suites and browser tests (cargo build or test, swift build, make, npm or bun run build or test, \
playwright test) through `zero heavy -- command`: Zero runs one at a time on this machine so its memory holds, and it \
waits its turn, so run it in the background or with a long timeout. Start dev servers and watchers (anything that \
listens on a port or runs until stopped) only with `zero server start NAME -- command` (--cwd DIR for another folder, a \
worktree too; it sets $PORT): never with `&`, nohup, tmux or a background option, which Zero refuses, nor through \
`zero heavy`. "
} else {
    ""
};

/// How agents write the answer the user reads at the end of a turn (Settings › Plain answers, and each workspace's):
/// ASD-STE100's rules, the few that change most. Every agent's prompt carries it, so it stays short.
pub const ANSWERS: &str = "Your final message to the user in a turn (the answer they read) follows ASD-STE100 Simplified \
Technical English: sentences of at most 20 words for instructions and 25 for descriptions; one instruction or one topic \
per sentence; active voice and simple tenses; one word for one meaning, the same word each time; articles kept; the \
condition before the command (\"If the build fails, run …\"); no filler, hedges or build-up; steps as a numbered list; at \
the end, the next step or what you need from the user, said plainly. These rules are for that message alone, not your \
thinking, tool use, or messages to other agents and workers; code, commands, identifiers and quoted errors stay as they are.";

/// Zero's instructions for a CLI: the task's permissions told, then the answer rules unless the user turned them off for
/// this task's workspace or all. Made as the CLI starts, so a change of permissions (which restarts it) is told too.
pub fn instructions(plain_answers: bool, permissions: Permissions) -> String {
    let sandboxed = permissions != Permissions::Full && crate::seatbelt::armed();
    let mut told = format!("{INSTRUCTIONS} {HEAVY}{}", permissions_note(permissions, sandboxed, cfg!(target_os = "linux")));
    if let Some(machine) = HEAVY_WORK_ON.read().unwrap().as_deref() {
        told = format!("{told} {}", heavy_work_note(machine));
    }
    if plain_answers { format!("{told} {ANSWERS}") } else { told }
}

/// What the task's permissions let its agent run, so it neither asks for what it can run nor tries what it can't: a Full
/// access lead once sent the user commands its Unrestricted workers' sandbox refused, taking its own shell for theirs.
/// `sandboxed`: under the standalone's profile (seatbelt.rs; bwrap.rs on Linux, which hides /run/user).
pub fn permissions_note(permissions: Permissions, sandboxed: bool, linux: bool) -> String {
    let mode = match permissions {
        Permissions::Auto => "Your permissions here are Auto: your CLI asks before what it judges unsafe",
        Permissions::Unrestricted => "Your permissions here are Unrestricted: you act without asking",
        Permissions::Full => "Your permissions here are Full access: you act without asking",
    };
    let session = if linux {
        "no systemd --user, no session bus, no other process's arguments or environment"
    } else {
        "no launchctl or LaunchAgents, no other process's arguments or environment, no Keychain on a token sign-in"
    };
    match (permissions, sandboxed) {
        (Permissions::Auto, false) => format!("{mode}."),
        (_, false) => format!(
            "{mode}, as the user and with no sandbox, so run commands yourself, those a worker's sandbox refuses \
             included (the user's services and session): `zero run` is only for what needs the user's own machine \
             or credentials."
        ),
        // Under the profile an Auto Codex task asks nothing (codex::policy): only the sandbox is told.
        (Permissions::Auto, true) => format!(
            "Your permissions here are Auto, inside a sandbox that writes only where your work is and hides the user's \
             session ({session}): a command that needs more goes to your lead, or to the user with `zero run`."
        ),
        (_, true) => format!(
            "{mode}, inside a sandbox that hides the user's session ({session}): a command that needs it goes to your \
             lead, or to the user with `zero run`."
        ),
    }
}

/// The machine this one's heavy work goes to, by name (budget.rs, the user's per machine): told to each agent as its
/// CLI starts, so a running task learns it at its next start.
static HEAVY_WORK_ON: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);
pub fn set_heavy_work_on(machine: Option<String>) {
    *HEAVY_WORK_ON.write().unwrap() = machine
}

/// What an agent is told when this machine's heavy work goes to `machine`. `zero run --on` makes a card per command,
/// so a worker there is the way for anything run more than once.
pub fn heavy_work_note(machine: &str) -> String {
    format!(
        "The user keeps this machine's memory for other work, so its heavy work goes to {machine}: run browsers (Playwright, \
         headless Chrome), test suites, builds and dev servers there, never here. `zero spawn --on \"{machine}\" \"task\"` \
         starts a worker there that runs them, `zero server` included, and reports back; `zero run --on \"{machine}\"` \
         asks the user to run one command there."
    )
}

/// The start of a compaction row's id, whichever CLI compacted: once it's done, Zero gives the agent its record (recap.rs).
pub const COMPACTED: &str = "compaction-";

/// Whether agents may use their CLI's own subagents (Settings › subagents): off unless the user turns them on, so work
/// handed to another agent goes to a Zero worker, which the user sees, steers and stops in Zero. Read as each process
/// starts.
static SUBAGENTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn allow_subagents(on: bool) {
    SUBAGENTS.store(on, std::sync::atomic::Ordering::Relaxed)
}
pub fn subagents() -> bool {
    SUBAGENTS.load(std::sync::atomic::Ordering::Relaxed)
}

/// The context size agents compact at (Settings › Compact context at), in tokens; 0, the CLIs' own. Read as each
/// process starts: Claude Code from its environment (process::environment), Codex from `compact_config`.
static COMPACT_WINDOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn set_compact_window(tokens: Option<u64>) {
    COMPACT_WINDOW.store(tokens.unwrap_or(0), std::sync::atomic::Ordering::Relaxed)
}
pub fn compact_window() -> Option<u64> {
    Some(COMPACT_WINDOW.load(std::sync::atomic::Ordering::Relaxed)).filter(|&tokens| tokens > 0)
}

/// Claude Code's window at the user's size, as the variable it reads over its own settings (none set, its own).
pub fn claude_compact() -> Option<(String, String)> {
    compact_window().map(|tokens| ("CLAUDE_CODE_AUTO_COMPACT_WINDOW".to_string(), tokens.to_string()))
}

/// Codex's compaction threshold at the user's size, for this run only (none set, Codex's own).
fn codex_compact() -> Vec<String> {
    compact_window().map(|tokens| vec!["-c".into(), format!("model_auto_compact_token_limit={tokens}")]).unwrap_or_default()
}

/// Codex's own subagents (its multi-agent tools), off for this run only.
const CODEX_NO_SUBAGENTS: &[&str] = &["-c", "features.multi_agent=false"];

/// Codex's own browser, its bundled chrome and browser plugins, off for this run only: the user's config is left as is.
const CODEX_NO_BROWSER: &[&str] =
    &["-c", "plugins.chrome@openai-bundled.enabled=false", "-c", "plugins.browser@openai-bundled.enabled=false"];

/// Codex's app-server as Zero runs it: its own browser off, its subagents as the user set, compaction at the user's size;
/// under the profile, its servers' sign-ins kept in its home, as the profile closes the Keychain.
pub fn codex_app_server(subagents: bool) -> Vec<String> {
    let profiled: &[&str] = if crate::seatbelt::armed() { CODEX_IN_PROFILE } else { &[] };
    let checked = codex_hook(crate::own::tools());
    let fixed =
        [&["codex", "app-server"][..], CODEX_NO_BROWSER, if subagents { &[] } else { CODEX_NO_SUBAGENTS }, profiled, checked].concat();
    fixed.into_iter().map(String::from).chain(codex_compact()).collect()
}

/// The standalone's Codex checks each shell command with its `zero` first (codex::HOOK), once the user trusts it.
pub fn codex_hook(tools: Option<&crate::own::Tools>) -> &'static [&'static str] {
    if tools.is_some() { &["-c", crate::codex::HOOK] } else { &[] }
}

/// Codex under the profile: no Keychain, so its servers' sign-ins in its home.
pub const CODEX_IN_PROFILE: &[&str] = &["-c", "mcp_oauth_credentials_store=\"file\""];

/// `args` run through the user's login shell, so their PATH (nvm, ~/.local/bin, Homebrew) finds the provider's CLI.
pub fn login_shell(args: &[&str]) -> Vec<String> {
    login_shell_with(crate::own::agent_env_file().as_deref(), args)
}

/// As `login_shell`, `env_file` run after the user's set-up: a standalone's (own::agent_env), so its agents' `zero` is
/// the one built beside it whichever CLI they are.
/// Windows has no login shell: a process started at log-on has the user's environment already, and the program is
/// found on its PATH by its own name and PATHEXT (`std::process::Command` tries `.exe` only).
// ponytail: the standalone's env file is a shell script; on Windows the agents' `zero` goes on PATH another way (plan (b)).
#[cfg(windows)]
pub fn login_shell_with(_env_file: Option<&std::path::Path>, args: &[&str]) -> Vec<String> {
    let mut argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    if let Some(found) = argv.first().and_then(|program| program_on(login_path(), program)) {
        argv[0] = found.to_string_lossy().into_owned();
    }
    argv
}

#[cfg(unix)]
pub fn login_shell_with(env_file: Option<&std::path::Path>, args: &[&str]) -> Vec<String> {
    let (shell, flags) = shell();
    let name = shell.rsplit('/').next().unwrap_or(shell);
    let run = match env_file {
        Some(file) => format!(". {}; exec \"$@\"", crate::own::quoted(file)),
        None => "exec \"$@\"".into(),
    };
    [shell, flags, &run, name].iter().chain(args).map(|s| s.to_string()).collect()
}

/// Codex through `login_shell_with`. A standalone's is told the PATH its shell has after the standalone's file, for every
/// command it runs: Codex takes the user's shell set-up again for its commands (its shell snapshot), which would put
/// the installed `zero` first once more.
// ponytail: whether `set` wins over the snapshot is Codex's; proved by a real turn's `command -v zero`, not here.
pub fn codex_in_shell(env_file: Option<&std::path::Path>, args: &[&str]) -> Vec<String> {
    let mut argv = login_shell_with(env_file, args);
    if env_file.is_some() {
        argv[2].push_str(" -c \"shell_environment_policy.set.PATH=$PATH\"");
    }
    argv
}

/// The user's login shell, and the flags that give a command their whole environment. macOS: zsh, its default, started
/// interactive too so .zshrc is read. Elsewhere: the account's own shell (its passwd entry), as a login shell only:
/// bash started interactive without a terminal writes job-control warnings into every command's output.
pub fn shell() -> (&'static str, &'static str) {
    #[cfg(target_os = "macos")]
    return ("/bin/zsh", "-lic");
    #[cfg(windows)]
    return ("powershell.exe", "-NoProfile");
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        static SHELL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            // Safety: the entry is read at once, before any other getpw* call could reuse it.
            let entry = unsafe { libc::getpwuid(libc::getuid()) };
            let shell = (!entry.is_null() && !unsafe { (*entry).pw_shell }.is_null())
                .then(|| unsafe { std::ffi::CStr::from_ptr((*entry).pw_shell) }.to_string_lossy().into_owned());
            shell.filter(|s| s.starts_with('/')).unwrap_or_else(|| "/bin/sh".into())
        });
        (&SHELL, "-lc")
    }
}

/// `args` run directly, with the PATH the user's login shell gives (read once): for what zerod runs over and over
/// (gh for every pull request followed, every minute), where a login shell each time cost ~94 ms of CPU and half a
/// second. Agents' CLIs still start through `login_shell`, for the rest of the user's environment.
pub fn on_login_path(args: &[&str]) -> Vec<String> {
    #[cfg(windows)]
    return login_shell_with(None, args);
    #[cfg(unix)]
    ["/usr/bin/env".to_string(), format!("PATH={}", login_path())].into_iter().chain(args.iter().map(|s| s.to_string())).collect()
}

/// Whether `name` is a program in a folder of `path`: a file the user may run, as a shell would find it.
pub fn found_on(path: &str, name: &str) -> bool {
    program_on(path, name).is_some()
}

/// Where a shell would find program `name` on `path`: a file the user may run, in the first folder that has one. On
/// Windows, by PATHEXT's endings too (`claude` is `claude.exe`, npm's `codex` is `codex.cmd`).
pub fn program_on(path: &str, name: &str) -> Option<std::path::PathBuf> {
    if name.is_empty() {
        return None;
    }
    // Windows: by its endings only, as npm puts a shell script with no ending beside each `.cmd`.
    let endings: Vec<String> = if cfg!(windows) && std::path::Path::new(name).extension().is_none() {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        pathext.split(';').filter(|e| !e.is_empty()).map(|e| e.to_lowercase()).collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(path).filter(|folder| !folder.as_os_str().is_empty()).find_map(|folder| {
        endings
            .iter()
            .map(|ending| folder.join(format!("{name}{ending}")))
            .find(|file| std::fs::metadata(file).is_ok_and(|file| file.is_file() && crate::sys::executable(&file)))
    })
}

/// The PATH the user's login shell gives, read once.
pub fn login_path() -> &'static str {
    // ponytail: the PATH zerod started with; the registry's (a PATH changed since log-on) in plan (b).
    #[cfg(windows)]
    static PATH: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| std::env::var("PATH").unwrap_or_default());
    #[cfg(unix)]
    static PATH: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        std::process::Command::new(shell().0)
            .args([shell().1, "printf %s \"$PATH\""])
            .output()
            .ok()
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| std::env::var("PATH").unwrap_or_default())
    });
    &PATH
}

impl Provider {
    pub fn adapter(self) -> Box<dyn Adapter> {
        match self {
            Provider::Codex => Box::new(codex::Codex::default()),
            Provider::Claude => Box::new(claude::Claude::default()),
            Provider::Opencode => Box::new(acp::Acp::default()),
        }
    }

    /// The command line that starts the provider's runtime for `conversation`; `resume` for one that ran before. The
    /// providers' own browsers are off (Claude Code's `--no-chrome`, Codex's chrome and browser plugins): agents in Zero
    /// use Zero for Chrome, and two drivers in one Chrome would fight over its tabs.
    pub fn command(self, conversation: &Conversation, resume: bool, model: Option<&str>, effort: Option<&str>) -> Vec<String> {
        self.command_with(conversation, resume, model, effort, subagents())
    }

    /// As `command`, with the CLI's own subagents on or off (`subagents`): off, Claude's Agent tool and Codex's
    /// multi-agent tools are left out. OpenCode's can't be, for a run alone: its background service reads the user's
    /// own config.
    pub fn command_with(
        self, conversation: &Conversation, resume: bool, model: Option<&str>, effort: Option<&str>, subagents: bool,
    ) -> Vec<String> {
        match self {
            // Under the profile in the standalone, as Claude's, its own sandbox off (codex::policy): one can't start inside
            // another.
            Provider::Codex => {
                let args = codex_app_server(subagents);
                crate::seatbelt::codex_shell(
                    &args.iter().map(String::as_str).collect::<Vec<_>>(),
                    conversation.permissions,
                    &conversation.id,
                )
            }
            Provider::Claude => claude::command(conversation, resume, model, effort, subagents),
            // Under the profile in the standalone, as Claude's: `opencode acp` runs its tools in a server of its own it
            // starts (never the user's background service, which runs outside every profile).
            Provider::Opencode => crate::seatbelt::login_shell(&["opencode", "acp"], conversation.permissions, &conversation.id),
        }
    }

    /// The provider's own terminal UI on the task's thread, with the task's permissions and model.
    pub fn terminal(self, conversation: &Conversation) -> Result<Vec<String>, String> {
        let thread = conversation.thread.as_deref().ok_or_else(|| format!("{} hasn't started this task's thread yet", self.title()))?;
        let unrestricted = conversation.permissions.free();
        let compact = codex_compact();
        let mut args: Vec<&str> = match self {
            Provider::Claude => [&[
                "claude",
                "--resume",
                thread,
                "--permission-mode",
                if unrestricted { "bypassPermissions" } else { "auto" },
                "--no-chrome",
                "--settings",
                claude::settings(crate::own::tools()),
                claude::disallowed(subagents()),
            ][..]]
            .concat(),
            // Its own app-server, as Zero runs Codex headless: the shared one may run with other settings, and Codex asks
            // before using it.
            Provider::Codex => [
                &[
                    "codex",
                    "resume",
                    thread,
                    "--no-daemon",
                    // Under the profile its own sandbox can't start: the profile is its limit, in either mode.
                    if unrestricted || crate::seatbelt::armed() {
                        "--dangerously-bypass-approvals-and-sandbox"
                    } else {
                        "--sandbox=workspace-write"
                    },
                ][..],
                CODEX_NO_BROWSER,
                if crate::seatbelt::armed() { CODEX_IN_PROFILE } else { &[] },
                if subagents() { &[] } else { CODEX_NO_SUBAGENTS },
                codex_hook(crate::own::tools()),
                &compact.iter().map(String::as_str).collect::<Vec<_>>(),
            ]
            .concat(),
            // A server of its own, as `opencode acp` starts: not the user's background service, outside every profile.
            Provider::Opencode => vec!["opencode", "--standalone", "--session", thread],
        };
        if self != Provider::Opencode
            && let Some(model) = conversation.model.as_deref()
        {
            args.extend(["--model", model])
        }
        if self == Provider::Claude
            && let Some(advisor) = conversation.advisor.as_deref()
        {
            args.extend(["--advisor", advisor])
        }
        let own = if self == Provider::Claude { claude::terminal_tools(crate::own::tools()) } else { vec![] };
        args.extend(own.iter().map(String::as_str));
        // The standalone's agents run inside a Seatbelt profile (seatbelt.rs), in their terminal too.
        Ok(crate::seatbelt::login_shell(&args, conversation.permissions, &conversation.id))
    }

    /// How the provider is named to the user.
    pub fn title(self) -> &'static str {
        match self {
            Provider::Codex => "Codex",
            Provider::Claude => "Claude Code",
            Provider::Opencode => "OpenCode",
        }
    }
}
