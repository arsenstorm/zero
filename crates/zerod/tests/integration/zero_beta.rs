//! A zero-beta's Claude agents call the `zero` built from source beside it (its `bin`), never the installed one, which
//! the user's shell puts first on PATH (~/.local/bin) and which writes into ~/.zero. Claude Code runs CLAUDE_ENV_FILE
//! ahead of every Bash command, after the user's shell set-up: the file zero-beta gives it settles which `zero` runs.

use crate::common::temp_dir;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn program(path: &Path, says: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\necho {says}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `zero` as an agent's Bash command calls it: the installed one first on PATH, then the env file run, as Claude Code
/// does. What it printed, and whether it ran.
fn agents_zero(home: &Path, bin: &Path, shell: &str) -> (String, bool) {
    let installed = home.join("local-bin");
    program(&installed.join("zero"), "installed");
    let file = zerod::beta::agent_env(&home.join("zero"), bin).unwrap();
    let output = std::process::Command::new(shell)
        .args(["-f", "-c", ". \"$CLAUDE_ENV_FILE\"; zero"])
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", installed.display()))
        .env("CLAUDE_ENV_FILE", &file)
        .output()
        .unwrap();
    (String::from_utf8_lossy(&output.stdout).trim().to_string(), output.status.success())
}

#[test]
fn a_beta_agent_calls_the_zero_built_beside_it() {
    for shell in ["/bin/zsh", "/bin/bash"] {
        let home = temp_dir(&format!("beta-agent-zero-{}", &shell[5..]));
        // A folder with a quote in its name stays one word.
        let bin = home.join("it's bin");
        program(&bin.join("zero"), "source");
        assert_eq!(agents_zero(&home, &bin, shell), ("source".into(), true), "{shell}");
    }
}

#[test]
fn without_one_its_agents_reach_no_zero() {
    let home = temp_dir("beta-agent-no-zero");
    let (said, ran) = agents_zero(&home, &home.join("bin"), "/bin/zsh");
    assert!(!ran && !said.contains("installed"), "refused, never the installed one: {said}");
}

/// In a beta build, every session's environment names that file.
#[cfg(feature = "beta")]
#[test]
fn its_sessions_are_given_the_file() {
    let home = temp_dir("beta-agent-env");
    let file = zerod::beta::agent_env(&home.join("zero"), &home.join("bin")).unwrap();
    zerod::beta::set_agent_env(&file);
    let env = zerod::process::environment([("CLAUDE_ENV_FILE".to_string(), "/elsewhere".to_string())].into_iter(), "s1");
    let given: Vec<_> = env.iter().filter(|(k, _)| k == "CLAUDE_ENV_FILE").map(|(_, v)| v.clone()).collect();
    assert_eq!(given.last(), Some(&file.to_string_lossy().to_string()), "the last one set wins: {given:?}");
}

/// `zero` as a Codex or OpenCode agent finds it: they don't read CLAUDE_ENV_FILE, so the file is run in the login shell
/// they start in, after the user's set-up (here a .zshrc putting the installed one first, as the user's does).
fn codex_agents_zero(home: &Path, bin: &Path) -> (String, bool) {
    let installed = home.join("local-bin");
    program(&installed.join("zero"), "installed");
    std::fs::write(home.join(".zshrc"), format!("export PATH='{}':\"$PATH\"\n", installed.display())).unwrap();
    let file = zerod::beta::agent_env(&home.join("zero"), bin).unwrap();
    let argv = zerod::adapter::login_shell_with(Some(&file), &["sh", "-c", "zero"]);
    let output =
        std::process::Command::new(&argv[0]).args(&argv[1..]).env_clear().env("HOME", home).env("PATH", "/usr/bin:/bin").output().unwrap();
    (String::from_utf8_lossy(&output.stdout).trim().to_string(), output.status.success())
}

#[test]
fn a_beta_codex_or_opencode_agent_calls_the_zero_built_beside_it() {
    let home = temp_dir("beta-codex-zero");
    let bin = home.join("it's bin");
    program(&bin.join("zero"), "source");
    assert_eq!(codex_agents_zero(&home, &bin), ("source".into(), true));
}

#[test]
fn without_one_a_beta_codex_or_opencode_agent_reaches_no_zero() {
    let home = temp_dir("beta-codex-no-zero");
    let (said, ran) = codex_agents_zero(&home, &home.join("bin"));
    assert!(!ran && !said.contains("installed"), "refused, never the installed one: {said}");
}
