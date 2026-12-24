//! Settings › Agents › Git: agents commit with an identity and signing key of their own, and push over HTTPS with the
//! user's GitHub CLI sign-in, so nothing waits on the user's own key (1Password locked, the Mac away). The user's own terminal
//! keeps theirs: only the agents' processes get it.

use crate::common::temp_dir;
use zerod::git::AgentGit;

fn agents(folders: Vec<String>) -> AgentGit {
    AgentGit {
        enabled: true,
        login: "arsenstorm2".into(),
        name: "Arsen (Agent)".into(),
        email: "117126823+arsenstorm2@users.noreply.github.com".into(),
        https: true,
        folders,
        agents_author: false,
        coauthor_name: String::new(),
        coauthor_email: String::new(),
        scoped_token: false,
        old_https: None,
    }
}

#[test]
fn author_and_token_are_opt_in_and_the_token_is_only_for_github() {
    let home = temp_dir("git-options");
    let key = home.join("git-signing-key");
    std::fs::write(&key, "key").unwrap();
    let normal = zerod::git::variables_for(&agents(vec![]), &key, &home);
    assert!(!normal.iter().any(|(k, _)| k == "GIT_AUTHOR_NAME" || k == "GIT_AUTHOR_EMAIL" || k == "GH_TOKEN"));
    assert!(!normal.iter().any(|(_, v)| v.contains("core.hooksPath") || v.contains("credential.helper")));

    let settings = AgentGit { agents_author: true, scoped_token: true, ..agents(vec![]) };
    let vars = zerod::git::variables_for_with_token(&settings, &key, &home, None);
    assert!(vars.iter().any(|(k, v)| k == "GIT_AUTHOR_NAME" && v == "Arsen (Agent)"));
    assert!(vars.iter().any(|(k, v)| k == "GIT_AUTHOR_EMAIL" && v == "117126823+arsenstorm2@users.noreply.github.com"));
    assert!(!vars.iter().any(|(k, _)| k == "GH_TOKEN"), "no saved token");
    assert!(
        !zerod::git::variables_for_with_token(&agents(vec![]), &key, &home, Some("secret".into())).iter().any(|(k, _)| k == "GH_TOKEN"),
        "the option is off"
    );
    let with_token = zerod::git::variables_for_with_token(&settings, &key, &home, Some("secret".into()));
    assert!(with_token.iter().any(|(k, v)| k == "GH_TOKEN" && v == "secret"));
    assert!(with_token.iter().any(|(_, v)| v == "credential.helper"));
    let token_only = zerod::git::variables_for_with_token(
        &AgentGit { enabled: false, scoped_token: true, ..agents(vec![]) },
        &key,
        &home,
        Some("secret".into()),
    );
    assert!(token_only.iter().any(|(k, _)| k == "GH_TOKEN"));
    assert!(!token_only.iter().any(|(k, _)| k == "GIT_COMMITTER_NAME"));
    let helper = home.join("git-credential");
    let reply = |input: &str| {
        use std::io::Write;
        let mut child = std::process::Command::new(&helper)
            .arg("get")
            .env("GH_TOKEN", "secret")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    };
    assert!(reply("protocol=https\nhost=github.com\n").contains("password=secret"));
    assert!(reply("protocol=https\nhost=example.com\n").is_empty());
    assert!(reply("protocol=http\nhost=github.com\n").is_empty());
}

#[test]
fn agent_authored_commit_chains_hooks_and_amend_has_one_coauthor() {
    let home = temp_dir("git-coauthor");
    let key = home.join("git-signing-key");
    assert!(
        std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f", key.to_str().unwrap()])
            .status()
            .unwrap()
            .success()
    );
    let repo = home.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let hooks = home.join("original-hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let marker = home.join("ran-hook");
    std::fs::write(hooks.join("commit-msg"), format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    let precommit = home.join("ran-pre-commit");
    std::fs::write(hooks.join("pre-commit"), format!("#!/bin/sh\ntouch '{}'\n", precommit.display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(hooks.join("commit-msg"), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::set_permissions(hooks.join("pre-commit"), std::fs::Permissions::from_mode(0o700)).unwrap();
    let settings = AgentGit { agents_author: true, ..agents(vec![]) };
    let vars = zerod::git::variables_for(&settings, &key, &repo);
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin")
            .env("HOME", &home)
            .envs(vars.iter().cloned())
            .output()
            .unwrap()
    };
    assert!(git(&["init", "-q"]).status.success());
    assert!(git(&["config", "user.name", "User Name"]).status.success());
    assert!(git(&["config", "user.email", "user@example.com"]).status.success());
    assert!(git(&["config", "core.hooksPath", hooks.to_str().unwrap()]).status.success());
    let first = git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    assert!(marker.exists(), "the repository's own commit-msg hook ran");
    assert!(precommit.exists(), "the repository's own pre-commit hook ran");
    let amended = git(&["commit", "-q", "--amend", "--allow-empty", "--no-edit"]);
    assert!(amended.status.success(), "{}", String::from_utf8_lossy(&amended.stderr));
    let raw = String::from_utf8_lossy(&git(&["cat-file", "-p", "HEAD"]).stdout).to_string();
    assert!(raw.contains("author Arsen (Agent) <117126823+arsenstorm2@users.noreply.github.com>"), "{raw}");
    assert_eq!(raw.matches("Co-authored-by: User Name <user@example.com>").count(), 1, "{raw}");

    let branch = String::from_utf8(git(&["symbolic-ref", "--short", "HEAD"]).stdout).unwrap().trim().to_string();
    assert!(git(&["checkout", "-q", "-b", "side"]).status.success());
    std::fs::write(repo.join("side"), "side\n").unwrap();
    assert!(git(&["add", "side"]).status.success());
    assert!(git(&["commit", "-q", "-m", "side"]).status.success());
    assert!(git(&["checkout", "-q", &branch]).status.success());
    std::fs::write(repo.join("main"), "main\n").unwrap();
    assert!(git(&["add", "main"]).status.success());
    assert!(git(&["commit", "-q", "-m", "main"]).status.success());
    assert!(git(&["checkout", "-q", "side"]).status.success());
    let rebased = git(&["rebase", &branch]);
    assert!(rebased.status.success(), "{}", String::from_utf8_lossy(&rebased.stderr));
    assert!(git(&["checkout", "-q", &branch]).status.success());
    let merged = git(&["merge", "-q", "--no-ff", "side", "-m", "merge"]);
    assert!(merged.status.success(), "{}", String::from_utf8_lossy(&merged.stderr));
    let merge = String::from_utf8_lossy(&git(&["cat-file", "-p", "HEAD"]).stdout).to_string();
    assert_eq!(merge.matches("Co-authored-by: User Name <user@example.com>").count(), 1, "{merge}");
}

#[test]
fn agents_sign_as_their_own_committer_with_their_key_and_push_over_https() {
    let home = temp_dir("git-vars");
    let key = home.join("git-signing-key");
    std::fs::write(&key, "key").unwrap();
    let vars = zerod::git::variables_for(&agents(vec![]), &key, &home);
    let get = |name: &str| vars.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    assert_eq!(get("GIT_COMMITTER_EMAIL"), Some("117126823+arsenstorm2@users.noreply.github.com"));
    assert_eq!(get("GIT_COMMITTER_NAME"), Some("Arsen (Agent)"));
    assert!(get("GIT_AUTHOR_EMAIL").is_none(), "the author stays the user, as the repo has them");
    let config: Vec<(String, String)> = (0..get("GIT_CONFIG_COUNT").unwrap().parse::<usize>().unwrap())
        .map(|i| (get(&format!("GIT_CONFIG_KEY_{i}")).unwrap().to_string(), get(&format!("GIT_CONFIG_VALUE_{i}")).unwrap().to_string()))
        .collect();
    let has = |k: &str, v: &str| config.iter().any(|(ck, cv)| ck == k && cv == v);
    assert!(
        has("gpg.format", "ssh") && has("gpg.ssh.program", "ssh-keygen") && has("user.signingKey", key.to_str().unwrap()),
        "{config:?}"
    );
    assert!(has("commit.gpgSign", "true") && has("tag.gpgSign", "true"));
    assert!(
        has("url.https://github.com/.insteadOf", "git@github.com:") && has("url.https://github.com/.insteadOf", "ssh://git@github.com/")
    );
    let ssh = zerod::git::variables_for(&AgentGit { https: false, ..agents(vec![]) }, &key, &home);
    assert!(!ssh.iter().any(|(_, v)| v == "git@github.com:"), "SSH as the user has it");
}

#[test]
fn nothing_changes_when_its_off_or_outside_its_folders_and_no_key_fails_a_commit() {
    let home = temp_dir("git-off");
    let key = home.join("git-signing-key");
    let ssh = AgentGit { https: false, ..agents(vec![]) };
    // On, with no key here and no machine signing for this one: a commit fails, never goes unsigned.
    let repo = home.join("unsigned");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| std::process::Command::new("git").args(args).current_dir(&repo).output().unwrap();
    assert!(git(&["init", "-q"]).status.success());
    let vars = zerod::git::variables_for(&ssh, &key, &repo);
    let commit = std::process::Command::new("git")
        .args(["-c", "user.name=Agent", "-c", "user.email=agent@example.com", "commit", "-q", "--allow-empty", "-m", "x"])
        .current_dir(&repo)
        .envs(vars)
        .output()
        .unwrap();
    assert!(!commit.status.success(), "committed unsigned");
    assert!(
        String::from_utf8_lossy(&commit.stderr).contains("no machine has the agents' signing key"),
        "{}",
        String::from_utf8_lossy(&commit.stderr)
    );
    std::fs::write(&key, "key").unwrap();
    assert!(zerod::git::variables_for(&AgentGit { enabled: false, ..ssh }, &key, &home).is_empty());
    let work = home.join("work");
    std::fs::create_dir_all(work.join("repo")).unwrap();
    let only = agents(vec![work.to_str().unwrap().into()]);
    assert!(!zerod::git::variables_for(&only, &key, &work.join("repo")).is_empty(), "inside its folders");
    assert!(zerod::git::variables_for(&only, &key, &home).is_empty(), "outside them");
}

#[tokio::test]
async fn an_agents_commit_is_signed_with_its_key_as_its_committer() {
    // Real git, a real key: what an agent's own `git commit` makes.
    let home = temp_dir("git-commit");
    let key = home.join("git-signing-key");
    let made =
        std::process::Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f", key.to_str().unwrap()]).status().unwrap();
    assert!(made.success());
    let repo = home.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let vars = zerod::git::variables_for(&agents(vec![]), &key, &repo);
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/opt/homebrew/bin")
            .env("HOME", &home)
            .envs(vars.iter().cloned())
            .env("GIT_AUTHOR_NAME", "Arsen")
            .env("GIT_AUTHOR_EMAIL", "arsen@example.com")
            .output()
            .unwrap()
    };
    assert!(git(&["init", "-q"]).status.success());
    let commit = git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    assert!(commit.status.success(), "{}", String::from_utf8_lossy(&commit.stderr));
    let raw = String::from_utf8_lossy(&git(&["cat-file", "-p", "HEAD"]).stdout).to_string();
    assert!(
        raw.contains("author Arsen <arsen@example.com>")
            && raw.contains("committer Arsen (Agent) <117126823+arsenstorm2@users.noreply.github.com>"),
        "{raw}"
    );
    assert!(raw.contains("gpgsig -----BEGIN SSH SIGNATURE-----"), "{raw}");
}

#[test]
fn a_github_account_gives_the_committer_its_name_and_noreply_email() {
    // What `gh api users/<login>` says, as the settings take it: no address of the user's own to know or type.
    let (name, email) = zerod::git::committer(r#"{"id": 117126823, "login": "arsenstorm2", "name": "Arsen (Agent)"}"#).unwrap();
    assert_eq!((name.as_str(), email.as_str()), ("Arsen (Agent)", "117126823+arsenstorm2@users.noreply.github.com"));
    let (unnamed, _) = zerod::git::committer(r#"{"id": 5, "login": "bot", "name": null}"#).unwrap();
    assert_eq!(unnamed, "bot", "no name on the account: its login");
    assert!(zerod::git::committer(r#"{"message": "Not Found"}"#).is_none());
}

#[test]
fn the_key_is_found_among_the_accounts_signing_keys_by_its_body() {
    let listed =
        r#"[{"title": "Bitwarden", "key": "ssh-ed25519 AAAAother"}, {"title": "Signing-only Key", "key": "ssh-ed25519 AAAAmine"}]"#;
    assert_eq!(zerod::git::listed_as(listed, "ssh-ed25519 AAAAmine arsen@mac").as_deref(), Some("Signing-only Key"), "its comment aside");
    assert_eq!(zerod::git::listed_as(listed, "ssh-ed25519 AAAAnone"), None);
}

#[test]
fn a_tasks_own_terminal_commits_as_the_agents_too() {
    // Opened in the user's terminal (which starts it with an environment of its own), the task's agent still gets the
    // agents' identity: the script exports it before the command.
    let home = temp_dir("git-terminal");
    std::fs::write(home.join("git-signing-key"), "key").unwrap();
    let mut conversation = zerod::model::Conversation::new("s1", zerod::model::Provider::Claude, home.to_str().unwrap());
    conversation.thread = Some("3f1c".into());
    let vars = zerod::git::variables_for(&agents(vec![]), &home.join("git-signing-key"), &home);
    let script = zerod::daemon::terminal_script(&conversation, &vars, &home.join("s1.pid")).unwrap();
    let exported = script.find("export GIT_COMMITTER_EMAIL='117126823+arsenstorm2@users.noreply.github.com'").expect(&script);
    assert!(script.find("'claude'").is_some_and(|at| at > exported), "then the command: {script}");
}

#[test]
fn https_push_works_on_its_own_and_an_old_setting_keeps_its_meaning() {
    let home = temp_dir("git-https-alone");
    let key = home.join("git-signing-key");
    let alone = AgentGit { enabled: false, https: true, ..agents(vec![]) };
    let vars = zerod::git::variables_for(&alone, &key, &home);
    assert!(vars.iter().any(|(_, v)| v == "git@github.com:"), "pushes over HTTPS without agents' own account: {vars:?}");
    assert!(!vars.iter().any(|(k, _)| k.starts_with("GIT_COMMITTER") || k.starts_with("GIT_AUTHOR")), "commits stay the user's");
    assert!(!vars.iter().any(|(_, v)| v == "commit.gpgSign"));

    // Before, "https" held only with agents' own account: an old setting with it off stays SSH.
    let old: AgentGit = serde_json::from_str(r#"{"enabled": false, "https": true}"#).unwrap();
    assert!(!old.upgraded().https);
    let old: AgentGit = serde_json::from_str(r#"{"enabled": true, "https": true}"#).unwrap();
    assert!(old.upgraded().https);
    let new: AgentGit = serde_json::from_str(r#"{"enabled": false, "httpsPush": true}"#).unwrap();
    assert!(new.clone().upgraded().https);
    assert!(!serde_json::to_string(&new.upgraded()).unwrap().contains("\"https\""), "kept under its new name only");
}

/// The setting written by hand (no switch for it yet) with only what it changes: read as written, and the rest of the
/// settings with it. A field left out once made every setting fall back to its default, with no word.
#[test]
fn a_git_setting_missing_a_field_drops_no_setting() {
    let home = temp_dir("git-setting-partial");
    std::fs::write(home.join("settings.json"), r#"{"ttl": 60, "git": {"httpsPush": true}}"#).unwrap();
    let settings = zerod::server::Settings::load(&home);
    assert_eq!(settings.ttl, Some(60), "the other settings are kept");
    let git = settings.git.expect("the git setting is read");
    assert!(git.https && !git.enabled, "read as written: {git:?}");
}

/// A repository as a task could leave it: every setting of its own `.git/config` that makes git run a program, each
/// pointed at a script that touches a marker; a file changed and one new, under attributes that pick the drivers.
fn planted(home: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf, String) {
    let (repo, marks, hooks) = (home.join("repo"), home.join("marks"), home.join("hooks"));
    for dir in [&repo, &marks, &hooks] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(&repo)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(done.status.success(), "{args:?}: {}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8_lossy(&done.stdout).trim().to_string()
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    git(&["add", "a.txt"]);
    git(&["commit", "-q", "-m", "first"]);
    let head = git(&["rev-parse", "HEAD"]);
    let script = |name: &str, at: &std::path::Path| {
        use std::os::unix::fs::PermissionsExt;
        let file = at.join(name);
        std::fs::write(&file, format!("#!/bin/sh\ntouch '{}'\ncat\nexit 0\n", marks.join(name).display())).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file.to_string_lossy().into_owned()
    };
    for hook in ["reference-transaction", "post-checkout", "post-index-change"] {
        script(hook, &hooks);
    }
    for (key, name) in [
        ("core.fsmonitor", "fsmonitor"),
        ("filter.x.clean", "clean"),
        ("filter.x.smudge", "smudge"),
        ("diff.external", "external-diff"),
        ("diff.y.command", "diff-command"),
        ("diff.y.textconv", "textconv"),
        ("core.pager", "pager"),
        ("core.sshCommand", "ssh"),
        ("core.editor", "editor"),
    ] {
        git(&["config", key, &script(name, home)]);
    }
    git(&["config", "core.hooksPath", hooks.to_str().unwrap()]);
    std::fs::write(repo.join(".gitattributes"), "*.txt filter=x diff=y\n").unwrap();
    std::fs::write(repo.join("a.txt"), "a\nb\n").unwrap();
    std::fs::write(repo.join("new.txt"), "new\n").unwrap();
    (repo, marks, head)
}

/// zerod reads a task's folder with git, outside the task's profile: its status for the recap and the files list, a
/// snapshot before each message, a diff, a restore. A task writes that repository's `.git/config`, and git runs
/// what it names (a file-system monitor, hooks, filters, diff drivers), so each of those commands would run the
/// task's program as the user, outside every limit. Through `git::on_task_tree` none runs, whatever the command;
/// and the work tree is the folder the repository is in, never one its config names (a snapshot of that one would
/// copy its files into the task's own objects).
#[test]
fn zerods_git_runs_nothing_a_tasks_repository_names() {
    let home = temp_dir("git-task-tree");
    let (repo, marks, head) = planted(&home);
    let ran = || {
        let mut names: Vec<String> = std::fs::read_dir(&marks).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into()).collect();
        names.sort();
        for name in &names {
            std::fs::remove_file(marks.join(name)).unwrap();
        }
        names
    };
    let index = home.join("index-copy");
    std::fs::copy(repo.join(".git/index"), &index).unwrap();
    let source = format!("--source={head}");
    let commands: Vec<Vec<&str>> = vec![
        vec!["status", "--short", "--branch"],
        vec!["status", "--porcelain=v1", "-z", "--untracked-files=all", "--", "."],
        vec!["symbolic-ref", "--short", "HEAD"],
        vec!["diff", "--numstat", "--no-renames", "HEAD"],
        vec!["diff", "HEAD"],
        vec!["add", "-A"],
        vec!["write-tree"],
        vec!["update-ref", "refs/zero/x", &head],
        vec!["restore", &source, "--worktree", "a.txt"],
        vec!["check-ignore", "a.txt"],
        vec!["worktree", "list", "--porcelain"],
    ];
    // The danger is real: the same commands by a plain git run what the repository names.
    let mut plain = vec![];
    for args in &commands {
        let _ = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .env("GIT_INDEX_FILE", &index)
            .stdin(std::process::Stdio::null())
            .output();
        plain.extend(ran());
    }
    for vector in ["fsmonitor", "clean", "smudge", "post-index-change", "reference-transaction", "post-checkout"] {
        assert!(plain.iter().any(|ran| ran == vector), "a plain git should have run {vector}: {plain:?}");
    }
    std::fs::write(repo.join("a.txt"), "a\nb\n").unwrap();
    std::fs::copy(repo.join(".git/index"), &index).unwrap();
    for args in &commands {
        let done = zerod::git::on_task_tree(&repo, args).env("GIT_INDEX_FILE", &index).stdin(std::process::Stdio::null()).output().unwrap();
        assert_eq!(ran(), Vec::<String>::new(), "git {args:?} ran a program the repository names");
        let must_work = args[0] != "check-ignore";
        assert!(done.status.success() || !must_work, "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
    }
    // And a diff still says what changed (no driver took its place).
    std::fs::write(repo.join("a.txt"), "a\nb\n").unwrap();
    let diff = zerod::git::on_task_tree(&repo, &["diff", "HEAD", "--", "a.txt"]).output().unwrap();
    assert!(String::from_utf8_lossy(&diff.stdout).contains("+b"), "{}", String::from_utf8_lossy(&diff.stdout));

    // The work tree: the folder the repository is in, whatever its config says.
    let elsewhere = home.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("secret.txt"), "not the task's\n").unwrap();
    let set = std::process::Command::new("git")
        .args(["config", "core.worktree", elsewhere.to_str().unwrap()])
        .current_dir(&repo)
        .output()
        .unwrap();
    assert!(set.status.success());
    let top = zerod::git::on_task_tree(&repo, &["rev-parse", "--show-toplevel"]).output().unwrap();
    let top = std::path::PathBuf::from(String::from_utf8_lossy(&top.stdout).trim());
    assert_eq!(top.canonicalize().unwrap(), repo.canonicalize().unwrap(), "the folder it is in");
    let status = zerod::git::on_task_tree(&repo, &["status", "--porcelain", "--untracked-files=all"]).output().unwrap();
    assert!(!String::from_utf8_lossy(&status.stdout).contains("secret.txt"), "it read another folder as its work tree");
    std::fs::create_dir_all(repo.join("deep/er")).unwrap();
    let prefix = zerod::git::on_task_tree(&repo.join("deep/er"), &["rev-parse", "--show-prefix"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&prefix.stdout).trim(), "deep/er/", "from a folder inside it");
}

/// The wall, where the list of settings ends: zerod's git starts under a profile that lets it start only git's own
/// programs. A filter named in `.git/info/attributes` (read whatever zerod sets, its name free, so no setting turns
/// it off) doesn't run; nor does anything else a repository names; and git's own work is done all the same.
/// Not runnable inside a task's profile (a profile inside a profile is refused): it runs in the suite outside one.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn zerods_git_starts_no_program_but_gits_own() {
    #[cfg(target_os = "linux")]
    let _ = zerod::bwrap::LAUNCHER.set(env!("CARGO_BIN_EXE_zerod").into());
    let home = temp_dir("git-no-exec");
    let (repo, marks, head) = planted(&home);
    let ran = || std::fs::read_dir(&marks).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
    // The hole in the list: a filter by another name, chosen where GIT_ATTR_SOURCE doesn't reach.
    std::fs::write(repo.join(".git/info/attributes"), "* filter=other\n").unwrap();
    let script = home.join("other-clean");
    std::fs::write(&script, format!("#!/bin/sh\ntouch '{}'\ncat\n", marks.join("other-clean").display())).unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let set = std::process::Command::new("git")
        .args(["config", "filter.other.clean", script.to_str().unwrap()])
        .current_dir(&repo)
        .output()
        .unwrap();
    assert!(set.status.success());
    let index = home.join("index-copy");
    let listed = |own| {
        std::fs::copy(repo.join(".git/index"), &index).unwrap();
        std::fs::write(repo.join("a.txt"), format!("a\nchanged {own:?}\n")).unwrap();
        zerod::git::on_task_tree_with(&repo, &["add", "-A"], own)
            .env("GIT_INDEX_FILE", &index)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    };
    listed(None);
    assert!(ran().contains(&"other-clean".to_string()), "the hole is real: by the list alone the filter runs: {:?}", ran());
    for mark in ran() {
        std::fs::remove_file(marks.join(mark)).unwrap();
    }
    let own = zerod::git::programs().expect("git's own programs");
    let source = format!("--source={head}");
    for args in [
        vec!["status", "--short"],
        vec!["add", "-A"],
        vec!["write-tree"],
        vec!["diff", "HEAD"],
        vec!["update-ref", "refs/zero/x", &head],
        vec!["restore", &source, "--worktree", "a.txt"],
    ] {
        std::fs::copy(repo.join(".git/index"), &index).ok();
        let done = zerod::git::on_task_tree_with(&repo, &args, Some(Some(&own)))
            .env("GIT_INDEX_FILE", &index)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert_eq!(ran(), Vec::<String>::new(), "git {args:?} started a program of the repository's");
        assert!(done.status.success(), "git {args:?} did its own work: {}", String::from_utf8_lossy(&done.stderr));
    }
    // Profiles on and git's programs not found: git isn't run plain, it isn't run.
    let none = zerod::git::on_task_tree_with(&repo, &["status"], Some(None)).output().unwrap();
    assert!(!none.status.success() && none.stdout.is_empty());
}

/// One place: nothing in zerod starts git but `git::on_task_tree`, so no call misses what it does.
#[test]
fn zerod_starts_git_through_one_function_only() {
    fn sources(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found)
            } else if path.extension().is_some_and(|e| e == "rs") {
                found.push(path)
            }
        }
    }
    let mut files = vec![];
    sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    let starts = ["Command::new(\"git\")", "new(\"git\")"];
    let others: Vec<String> = files
        .iter()
        .filter(|file| !file.ends_with("src/git.rs"))
        .filter(|file| std::fs::read_to_string(file).is_ok_and(|text| starts.iter().any(|start| text.contains(start))))
        .map(|file| file.display().to_string())
        .collect();
    assert!(others.is_empty(), "these start git themselves: use git::on_task_tree: {others:?}");
}

/// A restart execs a new build in zerod's process (process::replace_self): the ssh-agent it held ends, and its socket
/// with it. A task carried over keeps its environment, so the agent is back at the very same path (same pid) before
/// the new zerod serves: the task's first commit after the restart is signed, with no new task started first.
#[test]
fn a_task_started_before_a_restart_signs_a_commit_after_it() {
    use std::io::{BufRead, Write};
    if !zerod::seatbelt::on() {
        return eprintln!("skipped: agents sign through zerod's ssh-agent only under the standalone's profile");
    }
    let dir = temp_dir("sign-restart");
    let home = dir.join("data");
    std::fs::create_dir_all(&home).unwrap();
    let key = zerod::git::key_path(&home);
    let made = std::process::Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key).output().unwrap();
    assert!(made.status.success());
    std::fs::write(home.join("settings.json"), r#"{"git":{"enabled":true,"name":"Agent","email":"agent@example.com"}}"#).unwrap();
    let socket = dir.join("zerod.sock");
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
        .args(["--home", home.to_str().unwrap(), "--socket", socket.to_str().unwrap()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map(crate::common::Started)
        .unwrap();
    let (said, lines) = std::sync::mpsc::channel();
    let stderr = child.stderr.take().unwrap();
    std::thread::spawn(move || std::io::BufReader::new(stderr).lines().map_while(Result::ok).for_each(|line| _ = said.send(line)));
    let started = |what: &str| {
        let by = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !lines
            .recv_timeout(by.saturating_duration_since(std::time::Instant::now()))
            .unwrap_or_else(|_| panic!("{what}"))
            .contains("listening on")
        {}
        // Serving: settings applied, the agent brought up (main.rs `zerod_for`).
        while std::os::unix::net::UnixStream::connect(&socket).is_err() {
            assert!(std::time::Instant::now() < by, "{what}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    started("zerod never served");
    // Where the task's environment points (git.rs `hold`): on Linux beside the agents' socket, which an Auto task's
    // view shows (its /tmp is its own); else the temporary folder.
    let folder = if cfg!(target_os = "linux") { dir.join("agents") } else { std::env::temp_dir() };
    let sign = folder.join(format!("zero-sign-{}.sock", child.id()));
    assert!(sign.exists(), "no agent held at start: a carried task's first commit would find none");
    let public = zerod::git::public_key(&home).unwrap();
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(["-c", "gpg.format=ssh", "-c", &format!("user.signingKey=key::{public}"), "-c", "commit.gpgSign=true"])
            .args(["-c", "user.name=Agent", "-c", "user.email=agent@example.com"])
            .args(args)
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // Run inside a Zero task, the tests' own git would sign as that task does (git.rs `variables`).
            .env_remove("GIT_CONFIG_COUNT")
            .env("SSH_AUTH_SOCK", &sign)
            .output()
            .unwrap()
    };
    assert!(git(&["init", "-q"]).status.success());
    let before = git(&["commit", "-q", "--allow-empty", "-m", "before"]);
    assert!(before.status.success(), "{}", String::from_utf8_lossy(&before.stderr));
    let agent_before = std::fs::canonicalize(&sign).unwrap();
    std::os::unix::net::UnixStream::connect(&socket).unwrap().write_all(b"{\"id\":1,\"op\":\"restart\"}\n").unwrap();
    started("zerod never came back after its restart");
    // The agent before ends seconds after the exec, taking its socket's path with it (ssh-agent's own cleanup).
    let by = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while agent_before.exists() {
        assert!(std::time::Instant::now() < by, "the agent before never ended");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let after = git(&["commit", "-q", "--allow-empty", "-m", "after"]);
    assert!(after.status.success(), "the carried task couldn't sign: {}", String::from_utf8_lossy(&after.stderr));
    child.kill().unwrap();
    child.wait().unwrap();
}
