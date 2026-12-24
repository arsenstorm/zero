//! Runtime processes: started in the session's folder with a clean environment, their output read as the
//! session's input, their errors kept in a file, and ended by `stop`.

use crate::common::{temp_dir, until};
use tokio::sync::broadcast;
use zerod::model::{Conversation, Provider, Status};
use zerod::process;
use zerod::session::Session;

/// A stand-in runtime: names the thread after what it can see of its environment, then waits on its input.
fn script(body: &str) -> Vec<String> {
    vec!["/bin/sh".into(), "-c".into(), body.into()]
}

#[tokio::test]
async fn a_runtime_runs_in_the_sessions_folder_with_its_own_name_for_zero() {
    let dir = temp_dir("process-env");
    let cwd = dir.canonicalize().unwrap();
    let (events, _) = broadcast::channel(16);
    let session = Session::new(Conversation::new("s1", Provider::Codex, cwd.to_str().unwrap()), None, events).unwrap();
    let body = r#"printf '{"method":"thread/name/updated","params":{"threadName":"%s %s"}}\n' "$ZERO_SESSION/$ZERO_AGENT/$ZERO_MANAGED" "$(pwd -P)"; cat >/dev/null"#;
    session.attach(process::spawn(&script(body), &cwd, "s1", None).unwrap());
    let named = until(&session, |c| c.title.is_some()).await;
    assert_eq!(
        named.title.unwrap(),
        format!("s1/zerod-s1/0 {}", cwd.display()),
        "the session's own name for its zero calls; Zero's plugin stands down, since zerod answers and brings the rules"
    );
}

#[test]
fn a_runtime_gets_the_login_environment_but_not_who_started_zero() {
    let login = [
        ("HOME", "/Users/u"),
        ("CLIPROXY_API_KEY", "k"),
        ("PATH", "/opt/x/bin"),
        ("CLAUDECODE", "1"),
        ("CLAUDE_CODE_ENTRYPOINT", "cli"),
        ("CLAUDE_CODE_MAX_OUTPUT_TOKENS", "9"),
        ("ZERO_AGENT", "claude-7"),
        ("CODEX_THREAD_ID", "t"),
    ];
    let env: std::collections::HashMap<String, String> =
        process::environment(login.iter().map(|(k, v)| (k.to_string(), v.to_string())), "s1").into_iter().collect();
    // As Codex gets it when run by hand: a provider's own settings (here a key for a custom model provider) come along.
    assert_eq!(
        (env["HOME"].as_str(), env["CLIPROXY_API_KEY"].as_str(), env["CLAUDE_CODE_MAX_OUTPUT_TOKENS"].as_str()),
        ("/Users/u", "k", "9")
    );
    // Whatever started zerod (a terminal, a Claude Code session, Codex) isn't the agent's parent: it isn't told it's nested in one.
    for gone in ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CODEX_THREAD_ID"] {
        assert!(!env.contains_key(gone), "{gone}")
    }
    assert_eq!((env["ZERO_AGENT"].as_str(), env["ZERO_SESSION"].as_str(), env["TERM"].as_str()), ("zerod-s1", "s1", "dumb"));
    assert_eq!(env["PATH"], "/usr/bin:/bin:/usr/sbin:/sbin", "the login shell builds the PATH from the user's profile");
}

#[tokio::test]
async fn stopping_ends_the_process_and_the_session_goes_offline() {
    let dir = temp_dir("process-stop");
    let (events, _) = broadcast::channel(16);
    let session = Session::new(Conversation::new("s1", Provider::Codex, dir.to_str().unwrap()), None, events).unwrap();
    session.attach(process::spawn(&script("sleep 30"), &dir, "s1", None).unwrap());
    session.stop();
    until(&session, |c| c.status == Status::Offline).await;
}

#[tokio::test]
async fn stopping_ends_everything_the_runtime_started_too() {
    // As the login shell runs Claude Code, and Claude Code its MCP servers: children that keep its output open, so the
    // session would never see it end if only the first process were stopped.
    let dir = temp_dir("process-tree");
    let (events, _) = broadcast::channel(16);
    let session = Session::new(Conversation::new("s1", Provider::Codex, dir.to_str().unwrap()), None, events).unwrap();
    session.attach(process::spawn(&script("sleep 30 & sleep 30 & wait"), &dir, "s1", None).unwrap());
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    session.stop();
    until(&session, |c| c.status == Status::Offline).await;
}

#[tokio::test]
async fn what_the_runtime_prints_as_errors_is_kept() {
    let dir = temp_dir("process-stderr");
    let log = dir.join("stderr.log");
    let (events, _) = broadcast::channel(16);
    let session = Session::new(Conversation::new("s1", Provider::Codex, dir.to_str().unwrap()), None, events).unwrap();
    session.attach(process::spawn(&script("echo 'no auth' >&2"), &dir, "s1", Some(&log)).unwrap());
    until(&session, |c| c.status == Status::Offline).await;
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "no auth\n");
}

#[test]
fn every_runtime_starts_through_the_login_shell_so_its_path_is_arsens() {
    for provider in [Provider::Codex, Provider::Claude, Provider::Opencode] {
        let argv = provider.command(&Conversation::new("s1", provider, "/"), false, None, None);
        assert_eq!(argv[..4], zerod::adapter::login_shell(&[])[..]);
    }
    assert_eq!(Provider::Codex.command(&Conversation::new("s1", Provider::Codex, "/"), false, None, None)[4..6], ["codex", "app-server"]);
}

#[test]
fn two_daemons_started_at_once_on_one_home_leave_one_running() {
    let dir = temp_dir("process-lock");
    let start = |socket: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
            .args(["--home", dir.join("data").to_str().unwrap(), "--socket", dir.join(socket).to_str().unwrap()])
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map(crate::common::Started)
            .unwrap()
    };
    let mut both = [start("a.sock"), start("b.sock")];
    let mut ended = None;
    for _ in 0..500 {
        ended = both.iter_mut().position(|d| d.try_wait().unwrap().is_some());
        if ended.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let ended = ended.expect("one of them left");
    let mut said = String::new();
    std::io::Read::read_to_string(&mut both[ended].stderr.take().unwrap(), &mut said).unwrap();
    assert!(said.contains("another zerod has"), "{said}");
    std::thread::sleep(std::time::Duration::from_millis(100));
    let other = &mut both[1 - ended];
    assert!(other.try_wait().unwrap().is_none(), "the other keeps running");
    other.kill().unwrap();
}

/// What zerod runs on a task's word (`zero watch <command>`, a browser review) runs as the task's agent does: under
/// the task's own profile, by its permissions. zerod is under none, so run plainly the command reads what the
/// profile refuses the task (Zero's folder, its pairing code) and tells the task what it printed. A watch the user
/// starts from their own terminal is theirs, and runs as before; so does one for a task with no profile.
#[test]
fn a_command_run_on_a_tasks_word_has_that_tasks_limits() {
    use zerod::model::{Conversation, Permissions, Provider};
    let task = |provider, permissions| Conversation { permissions, ..Conversation::new("s1", provider, "/work/project") };
    let limits = zerod::process::limits_of;
    assert_eq!(limits(&task(Provider::Claude, Permissions::Auto), true), Some(Permissions::Auto));
    assert_eq!(
        limits(&task(Provider::Claude, Permissions::Unrestricted), true),
        Some(Permissions::Unrestricted),
        "its own limits, not none"
    );
    assert_eq!(limits(&task(Provider::Claude, Permissions::Auto), false), None, "the user's own watch, from their terminal");
    assert_eq!(limits(&task(Provider::Codex, Permissions::Auto), true), Some(Permissions::Auto), "Codex's runs under one too");
    assert_eq!(limits(&task(Provider::Opencode, Permissions::Auto), true), Some(Permissions::Auto), "OpenCode's runs under one");

    // Under a profile, the command is started by sandbox-exec with that profile's file (on Linux, by the file, which
    // hands it to zerod's sandbox: bwrap.rs), after the user's shell set-up.
    let profile = std::path::Path::new("/tmp/zero test/agent.sb");
    let wrapped = zerod::process::shell_command("cat ~/.zero/code", Some(profile), "s1");
    let applies = if cfg!(target_os = "linux") { "exec /bin/sh \"$0\"" } else { "exec /usr/bin/sandbox-exec" };
    assert!(wrapped.iter().any(|part| part.contains(applies)), "{wrapped:?}");
    assert!(wrapped.iter().any(|part| part == "/tmp/zero test/agent.sb"), "{wrapped:?}");
    assert_eq!(wrapped.last().map(String::as_str), Some("cat ~/.zero/code"), "the command whole, as one argument");
    // Where this zerod has profiles and one can't be written, nothing of the task's runs: never with no limits.
    let under = zerod::seatbelt::under;
    assert_eq!(under(true, Some(profile.into())), Ok(Some(profile.into())));
    assert_eq!(under(false, None), Ok(None), "a build with no profiles runs as before");
    // "Has profiles" is this daemon's own word (the real one says it as it starts, or a folder was set up for them),
    // not the build's: a daemon that set none up, as a test's, runs as before and refuses nothing.
    if zerod::own::agent_env_file().is_none() {
        assert!(!zerod::seatbelt::armed(), "a daemon that never set profiles up was taken to have them");
    }
    let refused = under(true, None).unwrap_err();
    assert!(refused.contains("couldn't write this task's profile") && refused.contains("try again"), "{refused}");
    let plain = zerod::process::shell_command("cat ~/.zero/code", None, "s1");
    assert!(!plain.iter().any(|part| part.contains("sandbox-exec")), "{plain:?}");
    assert_eq!(plain.last().map(String::as_str), Some("cat ~/.zero/code"));
}

/// On Linux an agent and all it starts go before zerod when the OOM killer picks (2026-12-24: one OOM kill stopped
/// zerod's whole unit, every task with it): their score is raised above zerod's own.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn what_zerod_starts_for_a_task_goes_before_zerod_when_memory_runs_out() {
    let dir = temp_dir("process-oom");
    let file = dir.join("score");
    let own: i32 = std::fs::read_to_string("/proc/self/oom_score_adj").unwrap().trim().parse().unwrap();
    let _agent =
        process::spawn(&script(&format!("cat /proc/self/oom_score_adj > '{}'; sleep 5", file.display())), &dir, "s1", None).unwrap();
    crate::common::eventually("the agent ran", || std::fs::read_to_string(&file).is_ok_and(|s| !s.is_empty())).await;
    let score: i32 = std::fs::read_to_string(&file).unwrap().trim().parse().unwrap();
    assert!(score > own || own == 1000, "the agent's {score}, zerod's {own}");
}
