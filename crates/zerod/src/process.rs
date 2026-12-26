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
            ("PATH", agents_path()),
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
    // And its OpenCode agents, its plugin that checks their shell commands (own::opencode_config).
    env.extend(crate::own::opencode_config(crate::own::tools()));
    env
}

/// The PATH an agent starts with. Unix: the system's, as its login shell then gives it the user's. Windows has no login
/// shell: the user's own (adapter::login_path), with the standalone's `zero` first (own::agent_bin).
fn agents_path() -> String {
    #[cfg(unix)]
    return "/usr/bin:/bin:/usr/sbin:/sbin".to_string();
    #[cfg(windows)]
    {
        let folders = crate::own::agent_bin().into_iter().chain(std::env::split_paths(crate::adapter::login_path()));
        std::env::join_paths(folders).map(|path| path.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// The limits a command run for `conversation` has: its own profile's (by its permissions) when a task asked for
/// it (`from_task`: the agents' socket, a tool of the task's), as its agent has; none for the user's own (a watch
/// from their terminal).
pub fn limits_of(conversation: &crate::model::Conversation, from_task: bool) -> Option<crate::model::Permissions> {
    from_task.then_some(conversation.permissions)
}

/// The command line for `command`: through the user's login shell, and under `profile` (a task's, seatbelt.rs) when
/// there is one, as that task's (`id`) agent is started.
pub fn shell_command(command: &str, profile: Option<&Path>, id: &str) -> Vec<String> {
    let (program, flags) = crate::adapter::shell();
    match profile {
        Some(file) => crate::seatbelt::wrapped_task(file, &crate::seatbelt::own_of(id), id, &[program, "-c", command]),
        None => [program, flags, command].map(String::from).to_vec(),
    }
}

/// Runs `command` to its end through the same login shell and environment as the session's agent, in `cwd`: its exit
/// code (None if it was killed) and the end of what it printed, stdout and stderr together. With `limits`
/// (`limits_of`), under that task's profile where this zerod has profiles: zerod itself is under none, and a command
/// a task names would otherwise read and do what the task may not.
pub async fn run(command: &str, cwd: &Path, id: &str, limits: Option<crate::model::Permissions>) -> (Option<i32>, String) {
    // Within the task's limits or not at all: a profile that can't be written refuses the command.
    let profile = match limits.map(crate::seatbelt::limits) {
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
        .stdin(Stdio::null())
        // A review whose time ran out (run_rules.rs) leaves nothing running. ponytail: the shell alone; a CLI it
        // started as a child of its own lives on.
        .kill_on_drop(true);
    expendable(shell.as_std_mut());
    match shell.output().await {
        Ok(output) => {
            let printed = String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr);
            let tail: String = printed.chars().rev().take(2000).collect::<Vec<_>>().into_iter().rev().collect();
            (output.status.code(), tail.trim().to_string())
        }
        Err(error) => (None, format!("couldn't run it: {error}")),
    }
}

/// On Linux, what zerod starts for its tasks (an agent, a run, a server, a terminal, and all they start) goes before
/// zerod when the kernel's OOM killer picks: one task's build that runs the machine out of memory takes that build, not
/// zerod and every task with it (2026-12-24). Raised above zerod's own score, as a user's systemd unit can't lower
/// zerod's; a score already at the top stays.
pub fn expendable(command: &mut std::process::Command) {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        static SCORE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        // 100 above zerod's own (about 3 GB of 30 in the kernel's count): enough to rank its tasks above zerod, and
        // small beside what the unit's own score already puts them above the machine's other work.
        // ponytail: fixed; a setting if a machine wants its tasks ranked otherwise.
        let Some(score) = SCORE
            .get_or_init(|| {
                let own: i32 = std::fs::read_to_string("/proc/self/oom_score_adj").ok()?.trim().parse().ok()?;
                (own < 1000).then(|| (own + 100).min(1000).to_string())
            })
            .as_deref()
        else {
            return;
        };
        // Safety: open, write and close are async-signal-safe, and the bytes were made before the fork. A score that
        // won't take (none of /proc) starts it as before.
        unsafe {
            command.pre_exec(move || {
                let fd = libc::open(c"/proc/self/oom_score_adj".as_ptr(), libc::O_WRONLY);
                if fd >= 0 {
                    libc::write(fd, score.as_ptr().cast(), score.len());
                    libc::close(fd);
                }
                Ok(())
            });
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = command;
}

/// Starts `argv` in `cwd` with `env` detached from zerod, as runs.rs starts a run: in the background of a shell that
/// exits at once (launchd or init takes it on), in a session and process group of its own, so neither zerod's restart
/// nor its end reaches it, and a stop of the group reaches all it started. What it prints is added to `out`; its exit
/// code lands in `exit` whole (written aside, then moved), which the next zerod reads as well as this one. Its pid and
/// process group.
#[cfg(unix)]
pub fn detached(argv: &[String], cwd: &Path, env: &[(String, String)], out: &Path, exit: &Path) -> Result<(u32, u32), String> {
    let pid = exit.with_extension("pid");
    let _ = std::fs::remove_file(exit);
    let _ = std::fs::remove_file(&pid);
    let script = r#"( "$@" < /dev/null >> "$ZERO_LOG" 2>&1; echo $? > "$ZERO_EXIT.part"; mv "$ZERO_EXIT.part" "$ZERO_EXIT" ) & echo $! > "$ZERO_PID""#;
    let mut start = std::process::Command::new("/bin/sh");
    start
        .args(["-c", script, "sh"])
        .args(argv)
        .current_dir(cwd)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .env("ZERO_LOG", out)
        .env("ZERO_EXIT", exit)
        .env("ZERO_PID", &pid)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Safety: setsid is async-signal-safe, and all the child does before exec.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut start, || {
            if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
        })
    };
    expendable(&mut start);
    let mut starter = start.spawn().map_err(|e| format!("It didn't start: {e}"))?;
    let pgid = starter.id();
    if !starter.wait().is_ok_and(|s| s.success()) {
        return Err("It didn't start".into());
    }
    let started: u32 = std::fs::read_to_string(&pid).ok().and_then(|p| p.trim().parse().ok()).ok_or("It didn't start")?;
    let _ = std::fs::remove_file(&pid);
    Ok((started, pgid))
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
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    #[cfg(unix)]
    command.process_group(0);
    expendable(command.as_std_mut());
    // No console window for a console program started by a zerod that has none; held until it's in its task's job.
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW | crate::sys::CREATE_SUSPENDED);
    match stderr {
        Some(path) => {
            command.stderr(std::fs::OpenOptions::new().create(true).append(true).open(path)?);
        }
        None => {
            command.stderr(Stdio::null());
        }
    }
    let mut child = command.spawn()?;
    // Windows has no process groups: a job of the task's own (sys::into_job) is what stopping it ends.
    #[cfg(windows)]
    if let Err(error) = into_job(&child, &crate::sys::job_name(&crate::own::zero_home(), id)) {
        return Err(std::io::Error::other(format!("it couldn't be put in its task's job: {error}")));
    }
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return Err(std::io::Error::other("no stdio")) };
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let fds = (input.as_raw_fd(), output.as_raw_fd());
        Ok(Transport::new(output, input).with_child(child).with_pipes(fds.0, fds.1))
    }
    // Nothing to hand over in a restart (plan-windows.md 1.7): its turns pause instead.
    #[cfg(windows)]
    Ok(Transport::new(output, input).with_child(child))
}

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Puts `child`, started suspended, in the job `name` (sys::into_job), or ends it: a process held suspended forever
/// would hold its pipes open.
#[cfg(windows)]
pub(crate) fn into_job(child: &tokio::process::Child, name: &str) -> std::io::Result<()> {
    let (Some(handle), Some(pid)) = (child.raw_handle(), child.id()) else { return Err(std::io::Error::other("it has ended")) };
    let joined = crate::sys::into_job(Some(name).filter(|name| !name.is_empty()), handle, pid);
    if joined.is_err() {
        crate::sys::kill(pid as i32, crate::sys::SIGKILL);
    }
    joined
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
#[cfg(windows)]
pub fn replace_self() -> ! {
    // No exec on Windows: the new build starts on its own, out of this one's console and job, and this one ends. It
    // takes the pipes' names once this process has let them go (ipc::Listener::bind waits for that).
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let exe = std::env::current_exe().unwrap_or_else(|_| "zerod".into());
    let start = |flags: u32| {
        std::process::Command::new(&exe)
            .args(std::env::args_os().skip(1))
            .env(REPLACED, std::process::id().to_string())
            .stdin(std::process::Stdio::null())
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | flags)
            .spawn()
    };
    // A job that refuses breakaway (one Task Scheduler made) refuses the flag: started in it then.
    match start(CREATE_BREAKAWAY_FROM_JOB).or_else(|_| start(0)) {
        Ok(_) => std::process::exit(0),
        Err(error) => {
            eprintln!("zerod: couldn't restart as {}: {error}", exe.display());
            std::process::exit(1)
        }
    }
}

#[cfg(unix)]
pub fn replace_self() -> ! {
    use std::os::unix::process::CommandExt;
    let exe = on_disk(std::env::current_exe().unwrap_or_else(|_| "zerod".into()));
    // Its listening sockets go across the exec, still queueing connections (ipc::handed).
    let error = std::process::Command::new(&exe)
        .args(std::env::args_os().skip(1))
        .env(REPLACED, std::process::id().to_string())
        .env(crate::ipc::handed::VARIABLE, crate::ipc::handed::for_exec())
        .exec();
    eprintln!("zerod: couldn't restart as {}: {error}", exe.display());
    std::process::exit(1)
}
