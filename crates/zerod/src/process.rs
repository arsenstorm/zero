//! Starting a runtime's process: in the session's folder, through the user's login shell so their PATH applies, with
//! the login environment zerod has from launchd, as the provider's CLI has when run by hand (so its own settings, a
//! custom model provider's key say, come along; zerod never reads them). Only what would tell the agent it runs inside
//! whatever started zerod is left out.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::process::Command;

use crate::session::Transport;

/// What another agent or terminal sets for the processes it runs: an agent inheriting it would think it is nested in
/// Claude Code (and refuse to start), or take a Codex sandbox for its own.
pub(crate) const LEFT_OUT: [&str; 5] = ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_SSE_PORT", "CODEX_THREAD_ID", "CODEX_SANDBOX"];

/// Variables for one session's processes alone (its sign-in, as its CLI reads one; never an MCP server's value, which
/// every command the agent runs would get): set by zerod before it starts the session's CLI, by session.
pub static SESSION_ENV: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Variables>>> =
    std::sync::LazyLock::new(Default::default);

/// Names and values, as an environment has them.
pub type Variables = Vec<(String, String)>;

/// The environment a session's processes get: `login`, less what's left out, with Zero's own variables for the session.
pub fn environment(login: impl Iterator<Item = (String, String)>, id: &str) -> Vec<(String, String)> {
    let ours = |key: &str| key == "PATH" || key == "TERM" || key.starts_with("ZERO_");
    let mut env: Vec<(String, String)> = login.filter(|(key, _)| !LEFT_OUT.contains(&key.as_str()) && !ours(key)).collect();
    env.extend(
        [
            ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin".to_string()),
            ("TERM", "dumb".to_string()),
            ("ZERO_SESSION", id.to_string()),
            // The name its `zero` calls go by, the same the inbox shows its approvals under.
            ("ZERO_AGENT", format!("zerod-{id}")),
            // Zero's Claude Code plugin brings permission prompts to the inbox through hooks; zerod answers them itself.
            ("ZERO_MANAGED", "0".to_string()),
        ]
        .map(|(k, v)| (k.to_string(), v)),
    );
    // Settings › Compact context at, for Claude Code (which reads it over its own settings); other CLIs ignore it.
    env.extend(crate::adapter::claude_compact());
    // Settings › Shared build cache: builds through the compiler caches the user has.
    env.extend(crate::build_cache::environment());
    env.extend(SESSION_ENV.lock().unwrap().get(id).cloned().unwrap_or_default());
    // An isolated zerod's own sockets, so its agents' `zero` reaches it, never the user's Zero.
    env.extend(crate::own::sockets());
    // And a standalone's Claude agents, the `zero` built beside it (own::agent_env).
    env.extend(crate::own::agent_env_variable());
    env
}

/// The limits a command run for `conversation` has: its own profile's (by its permissions) when a task asked for
/// it (`from_task`: the agents' socket, a tool of the task's), as its agent has; none for the user's own (a watch
/// from their terminal), nor for a task whose agent runs under no profile (Codex's: Claude's and OpenCode's do, seatbelt.rs).
pub fn limits_of(conversation: &crate::model::Conversation, from_task: bool) -> Option<crate::model::Permissions> {
    (from_task && conversation.provider != crate::model::Provider::Codex).then_some(conversation.permissions)
}

/// The command line for `command`: through the user's login shell, and under `profile` (a task's, seatbelt.rs) when
/// there is one, as that task's (`id`) agent is started.
pub fn shell_command(command: &str, profile: Option<&Path>, id: &str) -> Vec<String> {
    let (program, flags) = crate::adapter::shell();
    match profile {
        Some(file) => crate::seatbelt::wrapped(file, &crate::seatbelt::own_of(id), &[program, "-c", command]),
        None => [program, flags, command].map(String::from).to_vec(),
    }
}

/// Runs `command` to its end through the same login shell and environment as the session's agent, in `cwd`: its exit
/// code (None if it was killed) and the end of what it printed, stdout and stderr together. With `limits`
/// (`limits_of`), under that task's profile where this zerod has profiles: zerod itself is under none, and a command
/// a task names would otherwise read and do what the task may not.
pub async fn run(command: &str, cwd: &Path, id: &str, limits: Option<crate::model::Permissions>) -> (Option<i32>, String) {
    // Within the task's limits or not at all: a profile that can't be written refuses the command.
    let profile =
        match limits.map(|permissions| crate::seatbelt::under(crate::seatbelt::armed(), crate::seatbelt::profile_for(permissions))) {
            Some(Err(why)) => return (None, format!("refused: {why}")),
            Some(Ok(profile)) => profile,
            None => None,
        };
    let argv = shell_command(command, profile.as_deref(), id);
    let mut shell = Command::new(&argv[0]);
    shell
        .args(&argv[1..])
        .current_dir(cwd)
        .env_clear()
        .envs(environment(std::env::vars(), id))
        .envs(crate::git::variables(cwd))
        .stdin(Stdio::null());
    match shell.output().await {
        Ok(output) => {
            let printed = String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr);
            let tail: String = printed.chars().rev().take(2000).collect::<Vec<_>>().into_iter().rev().collect();
            (output.status.code(), tail.trim().to_string())
        }
        Err(error) => (None, format!("couldn't run it: {error}")),
    }
}

/// Starts `argv` in `cwd` for session `id`, its stderr appended to `stderr` (else discarded).
pub fn spawn(argv: &[String], cwd: &Path, id: &str, stderr: Option<&Path>) -> std::io::Result<Transport> {
    let (program, arguments) = argv.split_first().ok_or_else(|| std::io::Error::other("no command to start"))?;
    let mut command = Command::new(program);
    // A group of its own, so stopping it stops what it started too (session.rs): the login shell may run the CLI as a
    // child rather than become it, and the CLI runs MCP servers, all holding its output open.
    // Settings › Agents › Git: the agents' own committer and signing key, where the user set them up.
    command
        .args(arguments)
        .current_dir(cwd)
        .env_clear()
        .envs(environment(std::env::vars(), id))
        .envs(crate::git::variables(cwd))
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    match stderr {
        Some(path) => {
            command.stderr(std::fs::OpenOptions::new().create(true).append(true).open(path)?);
        }
        None => {
            command.stderr(Stdio::null());
        }
    }
    let mut child = command.spawn()?;
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return Err(std::io::Error::other("no stdio")) };
    use std::os::fd::AsRawFd;
    let fds = (input.as_raw_fd(), output.as_raw_fd());
    Ok(Transport::new(output, input).with_child(child).with_pipes(fds.0, fds.1))
}

/// The program at `exe`'s path now: Linux names a running program whose file was replaced "<path> (deleted)".
pub fn on_disk(exe: PathBuf) -> PathBuf {
    match exe.to_str().and_then(|path| path.strip_suffix(" (deleted)")) {
        Some(path) => path.into(),
        None => exe,
    }
}

/// Set by `replace_self` to its pid, which the new build keeps: it is the one before, not another zerod (main.rs).
/// Under ZERO_, so no agent's environment carries it.
pub const REPLACED: &str = "ZERO_REPLACED";

/// This process becomes the zerod now on disk (a new build), with the same arguments. Its files close as it does, but
/// for the agents' pipes handed over (Daemon::hand_off), which the new zerod takes over; any it couldn't hand over had
/// their turns paused first (Daemon::pause_for_restart).
pub fn replace_self() -> ! {
    use std::os::unix::process::CommandExt;
    let exe = on_disk(std::env::current_exe().unwrap_or_else(|_| "zerod".into()));
    let error = std::process::Command::new(&exe).args(std::env::args_os().skip(1)).env(REPLACED, std::process::id().to_string()).exec();
    eprintln!("zerod: couldn't restart as {}: {error}", exe.display());
    std::process::exit(1)
}
