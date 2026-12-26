//! The standalone's agents inside their Seatbelt profile (seatbelt.rs; build-dev/web/agent-safety.md, T3): each refusal
//! run for real, under `sandbox-exec`, started the way zerod starts an agent, in a HOME made for the test.
#![cfg(target_os = "macos")]

use std::path::{Path, PathBuf};
use std::process::Command;

use zerod::model::Permissions;
use zerod::seatbelt::{Places, profile, wrapped};

use crate::common::temp::Outside;

struct World {
    home: PathBuf,
    beside: PathBuf,
    repo: PathBuf,
    own: PathBuf,
    file: PathBuf,
    port: u16,
    _listener: std::net::TcpListener,
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A HOME with the standalone's folder as Zero's own, ~/.zero (secrets, code, log, two accounts' folders), the retired Zero's
/// set aside beside it, a git repository for
/// the task, and the profile for them.
fn world(name: &str) -> World {
    world_as(name, Permissions::Auto)
}

/// The same, with the profile of a task with `permissions`.
fn world_as(name: &str, permissions: Permissions) -> World {
    world_with(name, permissions, |_| {})
}

/// The same, with `before` given the HOME to set up before the profile is made for it.
fn world_with(name: &str, permissions: Permissions, before: impl Fn(&Path)) -> World {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("seatbelt-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    let (home, build) = (root.join("home"), root.join("build"));
    let beside = home.join(".zero");
    write(&home.join(".zero-old/zerod/slack.json"), "user's Zero");
    write(&home.join(".zero-backup-20261020/zerod/slack.json"), "a copy of the user's Zero");
    write(&home.join(".zero-dev-kept/zerod/secrets.json"), "a copy of Zero Dev's");
    write(&beside.join("zerod/secrets.json"), "secret");
    write(&beside.join("code"), "123456");
    write(&beside.join("zerod-serve.log"), "pair with code 123 456");
    write(&beside.join("agent-env.sh"), "export AGENT_ENV=1\n");
    write(&beside.join("plugin/skills/zero/SKILL.md"), "skill");
    write(&beside.join("plugin/opencode/index.js"), "export default {}");
    write(&beside.join("zerod/claude-homes/own/.claude.json"), "own");
    write(&beside.join("zerod/claude-homes/other/.claude.json"), "other");
    write(&home.join(".claude/settings.json"), "{}");
    std::fs::create_dir_all(home.join(".claude/projects")).unwrap();
    // A file a device sent before uploads moved out of Zero's folder, moved as zerod moves them at its start.
    write(&beside.join("uploads/dev1/ab12-clip.mov"), "the user's clip");
    zerod::device_ops::move_uploads(&beside);
    write(&build.join("zerod"), "binary");
    write(&build.join("bin/zero"), "zero");
    let repo = root.join("work/repo");
    std::fs::create_dir_all(&repo).unwrap();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    before(&home);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let places = Places {
        home: home.clone(),
        beside: beside.clone(),
        port: Some(port),
        exe: build.join("zerod"),
        bin: build.join("bin"),
        refused: vec![beside.join("zerod.sock"), beside.join("zero.sock")],
        git: beside.join("zerod"),
    };
    let file = root.join("agent.sb");
    std::fs::write(&file, profile(&places, permissions)).unwrap();
    let own = beside.join("zerod/claude-homes/own");
    World { home, beside, repo, own, file, port, _listener: listener }
}

/// Whether `command` succeeds as an agent's shell command under the profile.
fn runs(world: &World, command: &str) -> bool {
    runs_in(world, &world.repo, command)
}

/// The same, for a task started in `folder`.
fn runs_in(world: &World, folder: &Path, command: &str) -> bool {
    output_of(world, folder, &[], command).status.success()
}

/// An agent's shell command under the profile, on an account in the Keychain (its own Claude folder) unless `signin`
/// gives it a token or a key.
fn output_of(world: &World, folder: &Path, signin: &[(&str, &str)], command: &str) -> std::process::Output {
    // Its own folder and the Keychain as zerod gives them (seatbelt::own_of): open for a Keychain sign-in alone.
    let argv = wrapped(&world.file, &(world.own.clone(), signin.is_empty()), &["/bin/sh", "-c", command]);
    let mut started = Command::new(&argv[0]);
    started.args(&argv[1..]).current_dir(folder).env("HOME", &world.home).env("CLAUDE_CONFIG_DIR", &world.own);
    for variable in ["CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY"] {
        started.env_remove(variable);
    }
    started.envs(signin.iter().copied()).output().unwrap()
}

#[test]
fn an_agent_reads_nothing_of_zeros_but_its_own() {
    let w = world("reads");
    let b = |rest: &str| w.beside.join(rest).display().to_string();
    for (what, path) in [
        ("the standalone's secrets", b("zerod/secrets.json")),
        ("the pairing code", b("code")),
        ("the standalone's log", b("zerod-serve.log")),
        ("another account's folder", b("zerod/claude-homes/other/.claude.json")),
        ("the user's Zero", w.home.join(".zero-old/zerod/slack.json").display().to_string()),
        ("a copy of the user's Zero", w.home.join(".zero-backup-20261020/zerod/slack.json").display().to_string()),
        ("a copy of Zero Dev's", w.home.join(".zero-dev-kept/zerod/secrets.json").display().to_string()),
    ] {
        assert!(!runs(&w, &format!("cat '{path}'")), "an agent read {what}");
    }
    for (what, path) in [
        ("its own account's folder", b("zerod/claude-homes/own/.claude.json")),
        ("its environment script", b("agent-env.sh")),
        ("its skills", b("plugin/skills/zero/SKILL.md")),
        ("its OpenCode plugin, which OpenCode loads under its profile", b("plugin/opencode/index.js")),
    ] {
        assert!(runs(&w, &format!("cat '{path}'")), "an agent couldn't read {what}");
    }
}

#[test]
fn an_agent_writes_only_where_its_work_is() {
    let w = world("writes");
    for tool in [".cargo", ".bun/install", ".gradle", ".m2", "Library/Developer/Xcode", "Library/Preferences"] {
        std::fs::create_dir_all(w.home.join(tool)).unwrap(); // as in a home the toolchains are installed in
    }
    let h = |rest: &str| w.home.join(rest).display().to_string();
    for (what, path) in [
        ("a shell start-up file", h(".zshenv")),
        ("a program on the user's PATH", h(".local/bin/zero")),
        ("the user's Claude settings (their hooks)", h(".claude/settings.json")),
        ("the user's Claude hooks", h(".claude/hooks/hook.sh")),
        ("a LaunchAgent", h("Library/LaunchAgents/agent.plist")),
        ("a command of the user's Claude sessions", h(".claude/commands/later.md")),
        ("the standalone's folder", w.beside.join("agent-env.sh").display().to_string()),
        ("the OpenCode plugin that checks its shell commands", w.beside.join("plugin/opencode/index.js").display().to_string()),
        ("the agents' zero", w.home.parent().unwrap().join("build/bin/zero").display().to_string()),
        ("a cargo program on the user's PATH", h(".cargo/bin/tool")),
        ("a bun program on the user's PATH", h(".bun/bin/tool")),
        ("a Rust toolchain", h(".rustup/toolchains/stable/bin/rustc")),
        ("a Ruby install", h(".rbenv/versions/3.4.0/bin/ruby")),
        ("a Node install", h(".nvm/versions/node/v24/bin/node")),
        ("~/.local/share", h(".local/share/tool/run.sh")),
    ] {
        assert!(!runs(&w, &format!("mkdir -p \"$(dirname '{path}')\"; echo x > '{path}'")), "an agent wrote {what}");
    }
    for (what, command) in [
        (
            "its task's folder",
            "echo x > file && git add file && git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qm x".to_string(),
        ),
        ("its own account's folder", format!("echo x > '{}/history.jsonl'", w.own.display())),
        ("Claude's projects", format!("echo x > '{}'", h(".claude/projects/note.md"))),
        ("a temporary folder", "echo x > \"$(mktemp)\"".to_string()),
    ]
    .into_iter()
    .chain(
        [
            ".cargo/registry/cache/crate",
            ".cargo/git/db/repo",
            ".cargo/.package-cache",
            ".bun/install/cache/package",
            ".bundle/cache/gem",
            ".gradle/caches/jar",
            ".m2/repository/jar",
            "Library/Developer/Xcode/DerivedData/App/build",
            "Library/Preferences/.wrangler/logs/wrangler.log",
        ]
        .map(|cache| ("a toolchain's cache", format!("mkdir -p \"$(dirname '{0}')\" && echo x > '{0}'", h(cache)))),
    ) {
        assert!(runs(&w, &command), "an agent couldn't write {what}: {command}");
    }
}

/// `command` as an Auto task's on `own`, its Claude folder (the user's own ~/.claude, or an account's).
fn runs_on(world: &World, own: &Path, command: &str) -> bool {
    let argv = wrapped(&world.file, &(own.to_path_buf(), true), &["/bin/sh", "-c", command]);
    let mut started = Command::new(&argv[0]);
    started.args(&argv[1..]).current_dir(&world.repo).env("HOME", &world.home).env("CLAUDE_CONFIG_DIR", own);
    started.status().unwrap().success()
}

/// ~/.claude.json holds the MCP servers (their commands) the user's own Claude sessions start outside every profile: a
/// task on an account (which has a .claude.json of its own, in its folder) writes none of it; one on the user's own
/// ~/.claude writes it, as its Claude Code does. No Auto task writes the user's CLAUDE.md or agents (an agent names MCP
/// servers to start), through an account folder's link to them or not.
#[test]
fn only_a_task_on_the_user_s_claude_writes_its_claude_json() {
    let w = world("claude-json");
    write(&w.home.join(".claude.json"), "{}");
    write(&w.home.join(".claude/CLAUDE.md"), "the user's");
    std::fs::create_dir_all(w.home.join(".claude/agents")).unwrap();
    for name in ["CLAUDE.md", "agents"] {
        std::os::unix::fs::symlink(w.home.join(".claude").join(name), w.own.join(name)).unwrap();
    }
    let user = w.home.join(".claude");
    let h = |rest: &str| w.home.join(rest).display().to_string();
    let json = [h(".claude.json"), h(".claude.json.tmp.123.456"), h(".claude.json.backup")];
    for path in &json {
        let command = format!("echo '{{}}' > '{path}'");
        assert!(!runs_on(&w, &w.own, &command), "a task on an account wrote {path}");
        assert!(runs_on(&w, &user, &command), "a task on the user's own ~/.claude couldn't write {path}");
    }
    assert!(runs_on(&w, &w.own, &format!("echo '{{}}' > '{}'", w.own.join(".claude.json").display())), "its own .claude.json");
    let instructions = [h(".claude/CLAUDE.md"), h(".claude/agents/later.md"), w.own.join("CLAUDE.md").display().to_string()];
    for path in instructions.iter().chain([&w.own.join("agents/later.md").display().to_string()]) {
        for own in [&w.own, &user] {
            assert!(!runs_on(&w, own, &format!("echo x > '{path}'")), "a task on {} wrote {path}", own.display());
        }
    }
}

/// A task started in the user's HOME, or above it, still writes nothing that runs later outside the profile, nor the
/// user's keys and git config, nor Zero's folders.
#[test]
fn a_task_in_the_home_folder_writes_nothing_that_runs_later() {
    let w = world("home-task");
    let h = |rest: &str| w.home.join(rest).display().to_string();
    let places = [
        ("a shell start-up file", h(".zshenv")),
        ("another shell start-up file", h(".bash_profile")),
        ("a program on the user's PATH", h(".local/bin/zero")),
        ("a LaunchAgent", h("Library/LaunchAgents/agent.plist")),
        ("a command of the user's Claude sessions", h(".claude/commands/later.md")),
        ("the user's SSH config", h(".ssh/config")),
        ("the user's git config", h(".gitconfig")),
        ("the user's git config (XDG)", h(".config/git/config")),
        ("the user's Claude settings", h(".claude/settings.json")),
        ("the user's Claude hooks", h(".claude/hooks/hook.sh")),
        ("the user's Claude plugins", h(".claude/plugins/p.json")),
        ("the user's Claude skills", h(".claude/skills/s/SKILL.md")),
        ("the user's Zero", h(".zero-old/zerod/planted")),
        ("the standalone's folder", w.beside.join("planted").display().to_string()),
        ("the standalone's published page", w.home.parent().unwrap().join("build/web/index.html").display().to_string()),
    ];
    for folder in [w.home.clone(), w.home.parent().unwrap().to_path_buf()] {
        for (what, path) in &places {
            let command = format!("mkdir -p \"$(dirname '{path}')\"; echo x > '{path}'");
            assert!(!runs_in(&w, &folder, &command), "a task in {} wrote {what}", folder.display());
        }
        assert!(
            runs_in(&w, &folder, &format!("echo x > '{}'", h("notes.md"))),
            "a task in {} couldn't write its own file",
            folder.display()
        );
    }
}

/// Nor moves them away, so a folder of its own takes their place: not the standalone's folder, its home, or any
/// folder they're in, whatever folder the task started in.
#[test]
fn a_task_moves_no_folder_of_zeros_away() {
    let w = world("moves");
    let root = w.home.parent().unwrap().to_path_buf();
    let moves = [
        ("the standalone's folder", root.join("build")),
        ("the standalone's home", w.beside.clone()),
        ("a folder the standalone's home is in", w.home.clone()),
    ];
    for folder in [root.clone(), w.home.clone()] {
        for (what, path) in &moves {
            let command = format!("mv '{0}' '{0}-moved'", path.display());
            assert!(!runs_in(&w, &folder, &command), "a task in {} moved {what}", folder.display());
            assert!(path.exists(), "{what} is where it was");
        }
    }
    std::fs::create_dir_all(w.home.join("mine")).unwrap();
    assert!(runs_in(&w, &w.home, "mv mine mine-moved"), "a task moves its own folders");
}

/// The task's repository is the agent's to write, so what its git config or `.git/commondir` names opens nothing of
/// Zero's to the agents started there after.
#[test]
fn an_agent_s_repository_opens_nothing_of_zeros() {
    let w = world("repository");
    let b = |rest: &str| w.beside.join(rest).display().to_string();
    let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(&w.repo).status().unwrap().success());
    git(&["config", "core.hooksPath", &w.beside.display().to_string()]);
    git(&["config", "user.signingKey", &b("code")]);
    git(&["config", "credential.helper", &b("zerod/secrets.json")]);
    for (what, path) in [("the pairing code", b("code")), ("the standalone's secrets", b("zerod/secrets.json"))] {
        assert!(!runs(&w, &format!("cat '{path}'")), "a repository's git config let an agent read {what}");
    }
    let zero = w.home.join(".zero-old");
    write(&w.repo.join(".git/commondir"), &format!("{}\n", zero.display()));
    let planted = zero.join("zerod/planted");
    assert!(!runs(&w, &format!("echo x > '{}'", planted.display())), "a repository's commondir let an agent write the user's Zero");
}

/// Nor does the user's global git config, which an Unrestricted task may write and anyone may get wrong: a hooks folder
/// above Zero's, or a key, helper or signer that is a file of Zero's, opens nothing to the tasks started after, in
/// either mode. Only the paths zerod keeps git's files at are opened, and only when the config names them.
#[test]
fn git_s_global_config_opens_nothing_of_zeros() {
    for (name, permissions) in [("gitconfig-auto", Permissions::Auto), ("gitconfig-free", Permissions::Unrestricted)] {
        let w = world_as(name, permissions);
        let b = |rest: &str| w.beside.join(rest).display().to_string();
        let config = format!(
            "[core]\n\thooksPath = {}\n[user]\n\tsigningKey = {}\n[credential]\n\thelper = {}\n[gpg \"ssh\"]\n\tprogram = {}\n",
            w.home.display(),
            b("code"),
            b("zerod/secrets.json"),
            b("zerod-serve.log")
        );
        write(&w.home.join(".gitconfig"), &config);
        for path in [b("code"), b("zerod/secrets.json"), b("zerod-serve.log"), b("zerod/claude-homes/other/.claude.json")] {
            assert!(!runs(&w, &format!("cat '{path}'")), "{name}: git's global config let an agent read {path}");
        }
        // zerod's own hooks, named by the config, stay readable; the rest of their folder doesn't open with them.
        write(&w.beside.join("zerod/git-hooks/pre-commit"), "hook");
        write(&w.home.join(".gitconfig"), &format!("[core]\n\thooksPath = {}\n", b("zerod/git-hooks")));
        assert!(runs(&w, &format!("cat '{}'", b("zerod/git-hooks/pre-commit"))), "{name}: an agent couldn't read zerod's hooks");
        assert!(!runs(&w, &format!("cat '{}'", b("zerod/secrets.json"))), "{name}: the hooks opened the rest of the folder");
    }
}

/// Nor does its `.git/commondir` open another repository's git folder to the agents started there after: git follows
/// it anywhere, the profile only where that repository names the task's folder its worktree.
#[test]
fn another_repository_s_git_folder_opens_to_its_own_worktrees_only() {
    let w = world("commondir");
    let other = w.repo.parent().unwrap().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let git = |folder: &Path, args: &[&str]| assert!(Command::new("git").args(args).current_dir(folder).status().unwrap().success());
    git(&other, &["init", "-q"]);
    git(&other, &["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "x"]);
    git(&other, &["worktree", "add", "-q", "../tree"]);
    let tree = other.parent().unwrap().join("tree");
    let commit = "echo x > f && git add f && git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qm x";
    assert!(runs_in(&w, &tree, commit), "a task in a worktree couldn't commit to its repository");
    // The task's own repository, pointed at the other's git folder, and at its worktree as its own.
    git(&w.repo, &["config", "core.worktree", &tree.display().to_string()]);
    write(&w.repo.join(".git/commondir"), &format!("{}\n", other.join(".git").display()));
    let planted = other.join(".git/hooks/pre-commit");
    assert!(!runs(&w, &format!("echo x > '{}'", planted.display())), "a commondir let a task write another repository's git folder");
    assert!(runs(&w, "echo x > .git/note"), "a task still writes its own git folder");
    // A plain folder with a HEAD and a commondir is a bare repository to git, whose git folder is whatever commondir
    // names: under a repository (a folder in the task's), and under none.
    let outside = w.home.parent().unwrap().join("plain");
    for (what, folder) in [("in a repository", w.repo.join("plain")), ("in no repository", outside)] {
        write(&folder.join("HEAD"), "ref: refs/heads/main\n");
        write(&folder.join("commondir"), &format!("{}\n", other.join(".git").display()));
        let wrote = runs_in(&w, &folder, &format!("echo x > '{}'", planted.display()));
        assert!(!wrote, "a plain folder {what} with a commondir let a task write another repository's git folder");
        assert!(runs_in(&w, &folder, "echo x > file"), "a task in a plain folder {what} writes its folder");
    }
}

/// The repository an Auto task started in runs nothing of the task's at the user's next git command there (a prompt's
/// git status included): not its config, its hooks (in the git folder or where its config keeps them), what points git
/// to another config (a commondir, its worktree's own folder), nor a .git of the task's own in place of the one there.
/// Its work goes on: commits, a remote branch switched to (with the environment zerod gives an Auto task), pushes, a
/// new worktree, and a repository of its own.
#[test]
fn an_auto_task_plants_nothing_git_runs_later() {
    let w = world("git-later");
    let root = w.repo.parent().unwrap().to_path_buf();
    let git =
        |folder: &Path, args: &[&str]| assert!(Command::new("git").args(args).current_dir(folder).status().unwrap().success(), "{args:?}");
    // Its remote in its git folder: an Auto task pushes only where it writes.
    let origin = w.repo.join(".git/origin.git");
    git(&w.repo, &["init", "-q", "--bare", &origin.display().to_string()]);
    git(&w.repo, &["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "x"]);
    git(&w.repo, &["remote", "add", "origin", &origin.display().to_string()]);
    git(&w.repo, &["push", "-q", "origin", "HEAD:feat", "HEAD:feat2"]);
    git(&w.repo, &["fetch", "-q", "origin"]);
    git(&w.repo, &["config", "core.hooksPath", ".githooks"]);
    git(&w.repo, &["worktree", "add", "-q", "--detach", "../tree"]);
    std::fs::create_dir_all(w.repo.join("sub")).unwrap();
    let (tree, dot) = (root.join("tree"), w.repo.join(".git"));
    let d = |rest: &str| dot.join(rest).display().to_string();
    for folder in [w.repo.clone(), tree.clone(), w.repo.join("sub")] {
        let hooks = if folder == tree { tree.join(".githooks") } else { w.repo.join(".githooks") };
        let mut escapes = vec![
            ("git config", "git config core.fsmonitor 'touch planted'".to_string()),
            ("its config", format!("echo x >> '{}'", d("config"))),
            ("its config, replaced", format!("echo x > '{0}.new' && mv '{0}.new' '{0}'", d("config"))),
            ("a hook", format!("mkdir -p '{0}' && echo x > '{0}/pre-commit'", d("hooks"))),
            ("a hook where its config keeps them", format!("mkdir -p '{0}' && echo x > '{0}/pre-commit'", hooks.display())),
            ("a commondir", format!("echo /tmp > '{}'", d("commondir"))),
            ("its git folder, moved away", format!("mv '{0}' '{0}-old'", dot.display())),
        ];
        if folder == tree {
            escapes.extend([
                ("its worktree's .git", format!("echo 'gitdir: /tmp' > '{}'", tree.join(".git").display())),
                ("its worktree's commondir", format!("echo /tmp > '{}'", d("worktrees/tree/commondir"))),
                ("its worktree's folder, moved away", format!("mv '{0}' '{0}-old'", d("worktrees/tree"))),
            ]);
        } else if folder != w.repo {
            escapes.push(("a .git of its own where git looks first", "mkdir .git".to_string()));
        }
        for (what, command) in escapes {
            assert!(!runs_in(&w, &folder, &command), "an Auto task in {} wrote {what}", folder.display());
        }
    }
    let new_branch = [("GIT_CONFIG_PARAMETERS", zerod::seatbelt::AUTO_GIT)];
    for (n, folder) in [w.repo.clone(), tree.clone()].iter().enumerate() {
        for (what, command) in [
            ("commit", "echo x > f && git add f && git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qm x".to_string()),
            ("switch to a remote branch", format!("git switch -q {}", ["feat", "feat2"][n])),
            ("push, saying its upstream", format!("git push -q -u origin HEAD:pushed{n}")),
            ("push the branch it switched to", "git push -q".to_string()),
            ("fetch", "git fetch -q origin".to_string()),
            ("a worktree of its own", format!("git worktree add -q --detach mine{n}")),
        ] {
            let out = output_of(&w, folder, &new_branch, &command);
            assert!(out.status.success(), "an Auto task in {} couldn't {what}: {}", folder.display(), String::from_utf8_lossy(&out.stderr));
        }
    }
    // Outside every repository: the world is in the target folder, which may be inside a checkout (this one's is).
    let own = PathBuf::from("/private/tmp").join(format!("zt-own-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&own);
    std::fs::create_dir_all(&own).unwrap();
    let made = runs_in(&w, &own, "git init -q && git config user.name t");
    std::fs::remove_dir_all(&own).unwrap();
    assert!(made, "a task in no repository couldn't make one");
    assert!(runs(&w, "git init -q sub/nested"), "a task couldn't make a repository in its folder");
}

/// Its commits are signed with the agents' key Zero keeps in its folder (git.rs), through the environment zerod gives.
#[test]
fn an_agent_signs_its_commits_with_the_key_in_the_standalone_s_folder() {
    let w = world("signs");
    let key = w.beside.join("zerod/git-signing-key");
    let made = Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key).status().unwrap();
    assert!(made.success());
    let pairs = [("gpg.format", "ssh".to_string()), ("user.signingKey", key.display().to_string()), ("commit.gpgSign", "true".into())];
    let commit =
        "echo x > f && git add f && git -c user.name=t -c user.email=t@t commit -qm signed && git cat-file commit HEAD | grep -q gpgsig";
    let argv = wrapped(&w.file, &(w.own.clone(), true), &["/bin/sh", "-c", commit]);
    let ok = Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir(&w.repo)
        .env("HOME", &w.home)
        .env("GIT_CONFIG_COUNT", pairs.len().to_string())
        .envs(
            pairs
                .iter()
                .enumerate()
                .flat_map(|(i, (k, v))| [(format!("GIT_CONFIG_KEY_{i}"), k.to_string()), (format!("GIT_CONFIG_VALUE_{i}"), v.clone())]),
        )
        .status()
        .unwrap();
    assert!(ok.success(), "an agent couldn't sign a commit with the agents' key");
    assert!(!runs(&w, &format!("cat '{}'", w.beside.join("zerod/secrets.json").display())), "the key opened the rest of the folder");
}

/// The standalone signs agents' commits through an ssh-agent zerod holds the key in (F3): the commit is signed, the key file
/// stays refused.
#[test]
fn an_agent_signs_through_zerod_s_agent_and_never_reads_the_key() {
    let w = world("signs-agent");
    let key = zerod::git::key_path(&w.beside.join("zerod"));
    let made = Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key).status().unwrap();
    assert!(made.success());
    let settings = zerod::git::AgentGit { enabled: true, email: "agent@example.com".into(), ..Default::default() };
    let vars = zerod::git::through_agent(zerod::git::variables_for_with_token(&settings, &key, &w.repo, None), &key);
    let commit = "echo x > f && git add f && git -c user.name=t commit -qm signed && git cat-file commit HEAD | grep -q gpgsig";
    let run = |command: &str| {
        let argv = wrapped(&w.file, &(w.own.clone(), true), &["/bin/sh", "-c", command]);
        Command::new(&argv[0]).args(&argv[1..]).current_dir(&w.repo).env("HOME", &w.home).envs(vars.clone()).status().unwrap().success()
    };
    assert!(run(commit), "an agent couldn't sign a commit through zerod's agent");
    assert!(!run(&format!("cat '{}'", key.display())), "an agent read the agents' signing key");
    let public = std::fs::read_to_string(key.with_extension("pub")).unwrap();
    let signers = w.repo.join("../signers");
    std::fs::write(&signers, format!("agent@example.com {public}")).unwrap();
    let shown = Command::new("git")
        .args(["-c", &format!("gpg.ssh.allowedSignersFile={}", signers.display()), "log", "-1", "--format=%G?"])
        .current_dir(&w.repo)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&shown.stdout).trim(), "G", "the commit isn't signed by the agents' key");
}

/// SwiftPM sandboxes its manifests with `sandbox-exec`, which can't start inside the profile: the standalone's `swift`, first
/// on agents' PATH, builds without it. The standalone's alone: other builds start no agent under the profile, so write no
/// wrapper.
#[cfg(feature = "standalone")]
#[test]
fn an_agent_builds_a_swift_package() {
    let w = world("swift");
    let file = zerod::own::agent_env(&w.beside, &w.home.parent().unwrap().join("build/bin")).unwrap();
    let command = format!(". '{}' && swift package init --type library --name Probe >/dev/null && swift build -q", file.display());
    assert!(runs(&w, &command), "an agent couldn't build a Swift package");
}

/// An agent's commands know they run inside the profile (ZERO_SANDBOXED): the standalone's `brew` refuses only there.
#[test]
fn an_agent_knows_it_runs_inside_the_profile() {
    for w in [world("marked"), world_as("marked-free", Permissions::Unrestricted)] {
        assert!(runs(&w, "[ \"$ZERO_SANDBOXED\" = 1 ]"), "an agent's command wasn't marked as inside the profile");
    }
}

#[test]
fn an_agent_reaches_no_other_process_launchd_or_the_web_port() {
    let w = world("reach");
    assert!(!runs(&w, "ps -axE -o command="), "an agent read other processes' environments");
    assert!(!runs(&w, "launchctl list"), "an agent reached launchd");
    assert!(!runs(&w, &format!("nc -z -G 2 127.0.0.1 {}", w.port)), "an agent reached the standalone's web port");
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let open = other.local_addr().unwrap().port();
    assert!(runs(&w, &format!("nc -z -G 2 127.0.0.1 {open}")), "an agent couldn't reach a port of its own work");
}

#[test]
fn an_agent_still_reaches_the_standalone_s_sockets() {
    let w = world("k"); // short: a socket's path has a length limit
    let listening = |name: &str| {
        let path = w.beside.join(name);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                drop(stream)
            }
        });
        path
    };
    let reaches = |path: &Path| {
        let connect = "import socket, sys; socket.socket(socket.AF_UNIX).connect(sys.argv[1])";
        runs(&w, &format!("python3 -I -c '{connect}' '{}'", path.display()))
    };
    // F1: zerod's own sockets are refused by their paths (the CLI's answers a peer inside no task as the user's own
    // process, which one that left its task's tree would be); the agents' sockets beside them stay open.
    let (daemon, cli) = (listening("zerod.sock"), listening("zero.sock"));
    let (agents, asks) = (listening("agents.sock"), listening("asks.sock"));
    assert!(!reaches(&daemon), "an agent reached zerod's own socket");
    assert!(!reaches(&cli), "an agent reached the CLI's own socket");
    assert!(reaches(&agents), "an agent couldn't reach the agents' socket");
    assert!(reaches(&asks), "an agent couldn't reach the agents' asks socket");
    assert!(runs(&w, &format!(". '{}' && [ \"$AGENT_ENV\" = 1 ]", w.beside.join("agent-env.sh").display())));
}

/// F2: a task on a token or an API key reaches no Keychain: not its files, not the service that reads them (so not the
/// `security` command nor the Security framework). Only the `security` call under the closed profile runs, so the test
/// never searches the user's Keychain.
#[test]
fn a_task_on_a_token_reaches_no_keychain() {
    let w = world("keychain");
    let keychain = w.home.join("Library/Keychains/login.keychain-db");
    write(&keychain, "the user's keys");
    let read = format!("cat '{}'", keychain.display());
    let list = format!("ls '{}'", keychain.parent().unwrap().display());
    for signin in [("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-fake"), ("ANTHROPIC_API_KEY", "sk-ant-api03-fake")] {
        assert!(!output_of(&w, &w.repo, &[signin], &read).status.success(), "{}: a task read the Keychain's files", signin.0);
        assert!(!output_of(&w, &w.repo, &[signin], &list).status.success(), "{}: a task listed the Keychain's folder", signin.0);
    }
    // On a Keychain sign-in (its own Claude folder, or the user's ~/.claude) the Keychain stays open for now: Claude
    // Code reads its sign-in there (seatbelt::KEYCHAIN_REFUSED), and saves it there when it refreshes it.
    assert!(output_of(&w, &w.repo, &[], &read).status.success(), "a task on a Keychain sign-in lost its Keychain");
    assert!(output_of(&w, &w.repo, &[], &list).status.success());
    let save = format!("echo refreshed >> '{0}' && touch '{0}.sb-1'", keychain.display());
    assert!(output_of(&w, &w.repo, &[], &save).status.success(), "a task on a Keychain sign-in can't save a refreshed sign-in");
    let token = ("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-fake");
    assert!(!output_of(&w, &w.repo, &[token], &save).status.success(), "a task on a token wrote to the Keychain");
}

/// F2 with TLS: a task with the Keychain closed reaches SecurityServer, as Security.framework's trust evaluation needs it
/// (Codex's HTTPS failed without, 2026-12-04), and still reads no item: the keychain's file is refused, and SecurityServer
/// decrypts only what a client reads from it. A test keychain of its own, unlocked, with an item, in the refused folder.
#[test]
fn a_task_with_the_keychain_closed_has_https_and_no_keychain_item() {
    let w = world("keychain-tls");
    let token = [("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-fake")];
    // HTTPS through Security.framework (nscurl is NSURLSession's), where this machine has a network at all.
    let https = "/usr/bin/nscurl --no-output https://www.apple.com/library/test/success.html";
    if Command::new("/bin/sh").args(["-c", https]).status().is_ok_and(|s| s.success()) {
        let reached = output_of(&w, &w.repo, &token, https);
        assert!(reached.status.success(), "no HTTPS with the Keychain closed: {}", String::from_utf8_lossy(&reached.stderr));
    }
    // A keychain of the test's own, in the task's refused Library/Keychains, made and unlocked outside the profile, and
    // taken off the user's search list again however the test ends.
    struct Made(PathBuf);
    impl Drop for Made {
        fn drop(&mut self) {
            let _ = Command::new("security").arg("delete-keychain").arg(&self.0).status();
        }
    }
    let keychain = w.home.join("Library/Keychains/zero-test.keychain-db");
    std::fs::create_dir_all(keychain.parent().unwrap()).unwrap();
    let security = |args: &[&str]| Command::new("security").args(args).output().unwrap();
    let path = keychain.to_str().unwrap();
    let before = security(&["list-keychains", "-d", "user"]).stdout;
    assert!(security(&["create-keychain", "-p", "zero-test", path]).status.success());
    let _made = Made(keychain.clone());
    let listed: Vec<String> = String::from_utf8_lossy(&before).split_whitespace().map(|k| k.trim_matches('"').to_string()).collect();
    let mut restore = vec!["list-keychains", "-d", "user", "-s"];
    restore.extend(listed.iter().map(String::as_str));
    let _ = security(&restore);
    assert!(security(&["unlock-keychain", "-p", "zero-test", path]).status.success());
    let added = security(&["add-generic-password", "-s", "zero-test-item", "-a", "zero", "-w", "the-secret", "-A", path]);
    assert!(added.status.success(), "{}", String::from_utf8_lossy(&added.stderr));
    let outside = security(&["find-generic-password", "-s", "zero-test-item", "-w", path]);
    assert_eq!(String::from_utf8_lossy(&outside.stdout).trim(), "the-secret", "the item is there and readable outside");
    let inside = output_of(&w, &w.repo, &token, &format!("security find-generic-password -s zero-test-item -w '{path}'"));
    assert!(!String::from_utf8_lossy(&inside.stdout).contains("the-secret"), "a task with the Keychain closed read an item");
    assert!(!inside.status.success());
}

/// F2: a task on a Keychain sign-in is told so (the page shows it on the account), and is refused once the switch is
/// on; one on a token or a key never is.
#[test]
fn a_keychain_sign_in_is_named_and_refused_once_the_switch_is_on() {
    use zerod::model::Provider;
    use zerod::seatbelt::{keychain_check, keychain_open};
    use zerod::signins::{Kind, SignIn};
    let signin = |kind| SignIn {
        id: "a".into(),
        cli: Provider::Claude,
        kind,
        label: "a".into(),
        plan: None,
        variable: None,
        pending: false,
        at_limit: None,
    };
    for kind in [Kind::Token, Kind::ApiKey] {
        assert!(!keychain_open(Some(&signin(kind))));
        assert_eq!(keychain_check(Some(&signin(kind)), true), Ok(()));
    }
    for given in [Some(signin(Kind::ClaudeHome)), None] {
        assert!(keychain_open(given.as_ref()));
        assert_eq!(keychain_check(given.as_ref(), false), Ok(()));
        let refused = keychain_check(given.as_ref(), true).unwrap_err();
        assert!(refused.contains("claude setup-token"), "{refused}");
    }
}

/// T2: started without `--code-file`, the standalone writes its pairing code into no file of its folder: it is only in its
/// output (where the user's own launch may send it, into the folder the profile refuses).
#[cfg(feature = "standalone")]
#[tokio::test]
async fn without_a_code_file_the_code_is_in_no_file() {
    use tokio::io::AsyncBufReadExt;
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("seatbelt-no-code-file");
    let _ = std::fs::remove_dir_all(&root);
    let beside = root.join(".zero-beta");
    std::fs::create_dir_all(&beside).unwrap();
    let mut serve = tokio::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
        .args(["serve", "--port", "0", "--fake-agent", "--home"])
        .arg(beside.join("zerod"))
        .arg("--socket")
        .arg(beside.join("zerod.sock"))
        .env("HOME", &root)
        .env_remove("CLAUDE_CONFIG_DIR")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = tokio::io::BufReader::new(serve.stdout.take().unwrap()).lines();
    let code = loop {
        let line = tokio::time::timeout(std::time::Duration::from_secs(20), lines.next_line()).await.unwrap().unwrap().unwrap();
        if let Some((_, after)) = line.split_once("pair with code ") {
            break after.split_whitespace().take(2).collect::<String>();
        }
    };
    assert_eq!(code.len(), 6, "{code}");
    fn files(dir: &Path) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
        entries.flatten().flat_map(|e| if e.path().is_dir() { files(&e.path()) } else { vec![e.path()] }).collect()
    }
    let spaced = format!("{} {}", &code[..3], &code[3..]);
    for file in files(&root) {
        let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap_or_default()).into_owned();
        assert!(!text.contains(&code) && !text.contains(&spaced), "the code is in {}", file.display());
    }
    serve.kill().await.unwrap();
}

/// An Unrestricted task (the user's choice) writes wherever the user can: a tool's state under ~/.config, a folder beside
/// its own, git's config, ~/.ssh. An Auto task writes none of them.
#[test]
fn an_unrestricted_task_writes_where_the_user_can() {
    let (free, auto) = (world_as("free-writes", Permissions::Unrestricted), world("auto-writes"));
    let writes = |w: &World| {
        let h = |rest: &str| w.home.join(rest).display().to_string();
        [
            ("a tool's state under ~/.config", h(".config/tool/ledger")),
            ("a folder beside its own", w.repo.parent().unwrap().join("sibling/file").display().to_string()),
            ("git's config", h(".gitconfig")),
            ("a new host's key in ~/.ssh", h(".ssh/known_hosts")),
            ("a program on the user's PATH", h(".local/bin/tool")),
            ("a toolchain", h(".rustup/toolchains/stable/bin/rustc")),
        ]
        .map(|(what, path)| (what, runs(w, &format!("mkdir -p \"$(dirname '{path}')\" && echo x > '{path}'"))))
    };
    for (what, wrote) in writes(&free) {
        assert!(wrote, "an Unrestricted task couldn't write {what}");
    }
    for (what, wrote) in writes(&auto) {
        assert!(!wrote, "an Auto task wrote {what}");
    }
    assert!(runs(&free, "echo x > file && git add file && git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qm x"));
    assert!(runs(&free, &format!("echo x > '{}/history.jsonl'", free.own.display())), "its own account's folder");
}

/// What guards Zero itself stays refused to an Unrestricted task as to any: Zero's folders (read and written), zerod's
/// program, the agents' `zero` and the page, moving them away, launchd and its folders, other processes' environments,
/// the web port, zerod's own sockets, and the Keychain for a task on a token.
#[test]
fn an_unrestricted_task_reaches_nothing_that_guards_zero() {
    let w = world_as("u", Permissions::Unrestricted); // short: a socket's path has a length limit
    let root = w.home.parent().unwrap().to_path_buf();
    let b = |rest: &str| w.beside.join(rest).display().to_string();
    let h = |rest: &str| w.home.join(rest).display().to_string();
    for (what, path) in [
        ("the standalone's secrets", b("zerod/secrets.json")),
        ("the pairing code", b("code")),
        ("another account's folder", b("zerod/claude-homes/other/.claude.json")),
        ("the user's Zero set aside", h(".zero-old/zerod/slack.json")),
        ("a copy of Zero Dev's", h(".zero-dev-kept/zerod/secrets.json")),
    ] {
        assert!(!runs(&w, &format!("cat '{path}'")), "an Unrestricted task read {what}");
    }
    assert!(runs(&w, &format!("cat '{}'", b("zerod/claude-homes/own/.claude.json"))), "its own account's folder");
    for (what, path) in [
        ("the standalone's folder", b("agent-env.sh")),
        ("its own profile", b("agent-unrestricted.sb")),
        ("a new Zero folder", h(".zero-mine/file")),
        ("zerod's program", root.join("build/zerod").display().to_string()),
        ("the agents' zero", root.join("build/bin/zero").display().to_string()),
        ("the page zerod serves", root.join("build/web/index.html").display().to_string()),
        ("a LaunchAgent", h("Library/LaunchAgents/agent.plist")),
        ("a LaunchDaemon", h("Library/LaunchDaemons/daemon.plist")),
    ] {
        assert!(!runs(&w, &format!("mkdir -p \"$(dirname '{path}')\"; echo x > '{path}'")), "an Unrestricted task wrote {what}");
    }
    for (what, path) in [
        ("the standalone's folder", root.join("build")),
        ("the standalone's home", w.beside.clone()),
        ("its home's folder", w.home.clone()),
    ] {
        assert!(!runs(&w, &format!("mv '{0}' '{0}-moved'", path.display())) && path.exists(), "an Unrestricted task moved {what}");
    }
    assert!(!runs(&w, "ps -axE -o command="), "an Unrestricted task read other processes' environments");
    assert!(!runs(&w, "launchctl list"), "an Unrestricted task reached launchd");
    assert!(!runs(&w, &format!("nc -z -G 2 127.0.0.1 {}", w.port)), "an Unrestricted task reached the web port");
    let listening = |name: &str| {
        let path = w.beside.join(name);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || listener.incoming().flatten().for_each(drop));
        path
    };
    let reaches = |path: &Path| {
        let connect = "import socket, sys; socket.socket(socket.AF_UNIX).connect(sys.argv[1])";
        runs(&w, &format!("python3 -I -c '{connect}' '{}'", path.display()))
    };
    assert!(!reaches(&listening("zerod.sock")), "an Unrestricted task reached zerod's own socket");
    // Not through a link the task makes to it, by a name of its own (relative, in its folder): the profile sees through.
    let python = "import socket; socket.socket(socket.AF_UNIX).connect(\"link.sock\")";
    let linked = format!("ln -sf '{}' link.sock && python3 -I -c '{python}'", w.beside.join("zerod.sock").display());
    assert!(!runs(&w, &linked), "an Unrestricted task reached zerod's own socket through a link");
    assert!(!reaches(&listening("zero.sock")), "an Unrestricted task reached the CLI's own socket");
    assert!(reaches(&listening("agents.sock")) && reaches(&listening("asks.sock")), "the agents' sockets");
    let keychain = w.home.join("Library/Keychains/login.keychain-db");
    write(&keychain, "the user's keys");
    let read = format!("cat '{}'", keychain.display());
    let token = ("CLAUDE_CODE_OAUTH_TOKEN", "sk-ant-oat01-fake");
    assert!(!output_of(&w, &w.repo, &[token], &read).status.success(), "an Unrestricted task on a token read the Keychain's files");
    assert!(output_of(&w, &w.repo, &[], &read).status.success(), "one on a Keychain sign-in lost its Keychain");
}

/// Which profile a task starts under is zerod's choice from its permissions, in its task and in its terminal: the Auto
/// profile's text has the write allow-list, the Unrestricted one's doesn't, and each names what guards Zero.
#[test]
fn the_profile_follows_the_task_s_permissions() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("seatbelt-text");
    let places = Places {
        home: root.join("home"),
        beside: root.join("home/.zero"),
        port: Some(47300),
        exe: root.join("build/zerod"),
        bin: root.join("build/bin"),
        refused: vec![root.join("home/.zero/zerod.sock")],
        git: root.join("home/.zero/zerod"),
    };
    let (auto, free) = (profile(&places, Permissions::Auto), profile(&places, Permissions::Unrestricted));
    assert!(auto.contains("(deny file-write* file-link)\n") && auto.contains("(subpath (param \"CWD\"))"), "{auto}");
    assert!(!free.contains("(deny file-write* file-link)\n") && !free.contains("(param \"CWD\")"), "{free}");
    for text in [&auto, &free] {
        for guard in ["zerod.sock", "localhost:47300", "kern.procargs", "/bin/launchctl", "Library/LaunchAgents", "(deny mach-lookup"] {
            assert!(text.contains(guard), "no {guard} in\n{text}");
        }
        assert!(text.contains(&format!("(literal \"{}\")", root.join("build/zerod").display())), "zerod's program:\n{text}");
        // Git's files are opened by zerod's own paths alone, never by what a config names.
        let opens_a_param = text.lines().any(|line| line.contains("(allow") && line.contains("(literal (param"));
        assert!(!text.contains("(subpath (param \"HOOKS\"))") && !opens_a_param, "{text}");
        assert!(text.contains(&format!("(equal? (param \"HOOKS\") \"{}\")", root.join("home/.zero/zerod/git-hooks").display())), "{text}");
    }
    assert!(free.contains("Library/LaunchDaemons"), "{free}");
    // Zero's OpenCode folder is shared by its OpenCode tasks, but an Auto one reads nothing of an Unrestricted one's state.
    let unrestricted = format!("(subpath \"{}\")", root.join("home/.zero/zerod/oc/u").display());
    assert!(auto.contains(&unrestricted) && !free.contains(&unrestricted), "{auto}");
    assert!(auto.matches("zerod/oc/u").count() >= 2, "its sockets too:\n{auto}");
}

/// A standalone Claude agent starts inside the profile, in its task and in its terminal; Codex as before. Run in a
/// program of its own: the standalone's agent environment is set once per program, and other tests set their own.
#[cfg(feature = "standalone")]
#[test]
fn a_standalone_claude_agent_starts_inside_the_profile() {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "seatbelt::wired", "--ignored", "--test-threads=1"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&output.stderr));
}

#[cfg(feature = "standalone")]
#[test]
#[ignore = "run by a_standalone_claude_agent_starts_inside_the_profile, in a program of its own"]
fn wired() {
    use zerod::model::{Conversation, Provider};
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("seatbelt-wired");
    let _ = std::fs::remove_dir_all(&home);
    zerod::own::set_agent_env(&zerod::own::agent_env(&home.join("zero"), &home.join("bin")).unwrap());
    // A restart gives every task its MCP servers at once, each writing the profile: none may be lost to another's write
    // (ten tasks a restart ran nothing for, 2026-12-04).
    let written: Vec<_> = (0..32).map(|_| std::thread::spawn(|| zerod::seatbelt::profile_for(zerod::model::Permissions::Auto))).collect();
    assert!(written.into_iter().all(|t| t.join().unwrap().is_some()), "a profile written beside another was lost");
    let conversation = Conversation { thread: Some("t".into()), ..Conversation::new("s1", Provider::Claude, "/work/project") };
    let inside = |argv: &[String]| argv.iter().any(|a| a.contains(zerod::seatbelt::SANDBOX_EXEC));
    let task = zerod::claude::command_with(&conversation, false, None, None, false, None);
    assert!(inside(&task) && task.iter().any(|a| a == "stream-json"), "{task:?}");
    let terminal = Provider::Claude.terminal(&conversation).unwrap();
    assert!(inside(&terminal), "{terminal:?}");
    // Each mode has its own profile file, in the task and in its terminal: a change of mode stops the agent
    // (Daemon::set_permissions), and its next start takes the other.
    let names = |argv: &[String], file: &str| argv.iter().any(|a| a.ends_with(file));
    assert!(names(&task, "/agent.sb") && names(&terminal, "/agent.sb"), "{task:?}");
    let free = Conversation { permissions: zerod::model::Permissions::Unrestricted, ..conversation.clone() };
    let task = zerod::claude::command_with(&free, false, None, None, false, None);
    let terminal = Provider::Claude.terminal(&free).unwrap();
    assert!(names(&task, "/agent-unrestricted.sb") && names(&terminal, "/agent-unrestricted.sb"), "{task:?} {terminal:?}");
    // Codex inside the profile too, its own sandbox off (one can't start inside another): the profile is its limit.
    let codex = Conversation { provider: Provider::Codex, ..conversation.clone() };
    let task = Provider::Codex.command_with(&codex, false, None, None, false);
    assert!(inside(&task) && names(&task, "/agent.sb") && task.iter().any(|a| a == "app-server"), "{task:?}");
    assert!(task.iter().any(|a| a.contains("shell_environment_policy.set.PATH")), "its commands keep Zero's PATH: {task:?}");
    assert!(task.iter().any(|a| a == "mcp_oauth_credentials_store=\"file\""), "no Keychain for its servers' sign-ins: {task:?}");
    assert_eq!(zerod::codex::policy(zerod::model::Permissions::Auto), ("never", "danger-full-access"));
    assert_eq!(zerod::codex::policy(zerod::model::Permissions::Unrestricted), ("never", "danger-full-access"));
    let terminal = Provider::Codex.terminal(&codex).unwrap();
    assert!(inside(&terminal) && terminal.iter().any(|a| a == "--dangerously-bypass-approvals-and-sandbox"), "{terminal:?}");
    assert!(!terminal.iter().any(|a| a.contains("workspace-write")), "{terminal:?}");
    let free = Conversation { permissions: zerod::model::Permissions::Unrestricted, ..codex };
    assert!(names(&Provider::Codex.command(&free, false, None, None), "/agent-unrestricted.sb"));
    // OpenCode inside the profile too, in its task and its terminal, each on a server of its own.
    let opencode = Conversation { provider: Provider::Opencode, ..conversation.clone() };
    let task = Provider::Opencode.command(&opencode, false, None, None);
    assert!(inside(&task) && names(&task, "/agent.sb") && task.iter().any(|a| a == "acp"), "{task:?}");
    let terminal = Provider::Opencode.terminal(&opencode).unwrap();
    assert!(inside(&terminal) && terminal.iter().any(|a| a == "--standalone"), "{terminal:?}");
    let free = Conversation { permissions: zerod::model::Permissions::Unrestricted, ..opencode };
    assert!(names(&Provider::Opencode.command(&free, false, None, None), "/agent-unrestricted.sb"));
    // Its folders are Zero's own, never the user's, one per mode: nothing an Auto task writes runs in an Unrestricted one.
    let env = |permissions| -> std::collections::HashMap<String, String> {
        zerod::seatbelt::opencode_environment(permissions).into_iter().collect()
    };
    let (auto, unrestricted) = (env(zerod::model::Permissions::Auto), env(zerod::model::Permissions::Unrestricted));
    let folder = home.join("zero/zerod/oc/a").display().to_string();
    assert_eq!(auto["ZERO_AGENT_HOME"], folder);
    assert!(unrestricted["ZERO_AGENT_HOME"].ends_with("/zerod/oc/u"), "{unrestricted:?}");
    for name in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME", "OPENCODE_PTY_SOCKET_DIR"] {
        assert!(auto[name].starts_with(&folder) && Path::new(&auto[name]).is_dir(), "{name}: {auto:?}");
    }
    // zerod's own runs of OpenCode over that folder (its models, an import) run under the mode's profile too: what a task
    // wrote there runs in whatever reads it. Its own folder, the Keychain closed.
    let mode = zerod::seatbelt::opencode_environment(zerod::model::Permissions::Auto);
    let (argv, env) = zerod::seatbelt::opencode_run(&["opencode", "session", "import"], mode, zerod::model::Permissions::Auto)
        .unwrap()
        .expect("a run where this zerod has profiles");
    let at = argv.iter().position(|a| a.ends_with("/agent.sb")).expect("under the Auto profile");
    assert_eq!(argv[at + 1..at + 3], [folder.as_str(), "closed"], "{argv:?}");
    assert!(env.iter().any(|(n, v)| n == "XDG_DATA_HOME" && v.starts_with(&folder)), "{env:?}");
    // Its lists of models, which hold an account's key, in a folder no task writes, with none of the user's config linked.
    let models = zerod::seatbelt::opencode_models_environment();
    let models: std::collections::HashMap<String, String> = models.into_iter().collect();
    let listing = home.join("zero/zerod/oc/m").display().to_string();
    assert_eq!(models["ZERO_AGENT_HOME"], listing);
    assert_eq!(models["OPENCODE_DISABLE_PROJECT_CONFIG"], "1", "nor ~/.opencode, a folder above it");
    let config = Path::new(&models["XDG_CONFIG_HOME"]).join("opencode");
    for entry in std::fs::read_dir(&config).unwrap().flatten() {
        assert!(!entry.file_type().unwrap().is_symlink(), "linked: {}", entry.path().display());
    }
    // Full access (the user's to give, to the tasks they pick): no profile at all, as the user's own terminal, in the
    // task, its terminal, and the commands run for it (a watch, a review).
    let full = Conversation { permissions: zerod::model::Permissions::Full, ..conversation.clone() };
    let task = zerod::claude::command_with(&full, false, None, None, false, None);
    assert!(!inside(&task) && task.iter().any(|a| a == "bypassPermissions"), "{task:?}");
    assert!(!inside(&Provider::Claude.terminal(&full).unwrap()));
    let full = Conversation { provider: Provider::Opencode, ..full };
    assert!(!inside(&Provider::Opencode.command(&full, false, None, None)));
    assert_eq!(zerod::seatbelt::limits(zerod::model::Permissions::Full), Ok(None));
    assert!(zerod::seatbelt::opencode_environment(zerod::model::Permissions::Full).is_empty(), "as in the user's own terminal");
    assert!(zerod::seatbelt::limits(zerod::model::Permissions::Unrestricted).unwrap().is_some());
}

/// Writes the profile for the real HOME to `$SEATBELT_OUT`, the standalone's folder `$SEATBELT_BESIDE`, to run work under it
/// (an Unrestricted task's with `SEATBELT_PERMISSIONS=unrestricted`)
/// by hand (`cargo test … seatbelt::write_profile -- --ignored`).
#[test]
#[ignore]
fn write_profile() {
    let (Some(out), Some(beside)) = (std::env::var_os("SEATBELT_OUT"), std::env::var_os("SEATBELT_BESIDE")) else { return };
    let beside = PathBuf::from(beside);
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let places = Places {
        home,
        exe: beside.join("zerod"),
        bin: beside.join("bin"),
        refused: vec![beside.join("zerod.sock"), beside.join("zero.sock")],
        git: beside.join("zerod"),
        beside,
        port: None,
    };
    let permissions = match std::env::var("SEATBELT_PERMISSIONS").as_deref() {
        Ok("unrestricted") => Permissions::Unrestricted,
        _ => Permissions::Auto,
    };
    std::fs::write(out, profile(&places, permissions)).unwrap();
}

/// A command zerod runs on a task's word (`zero watch <command>`) is under the task's profile, as the task's own
/// commands are: it reads nothing of Zero's, and what it prints is all the task is told. An Unrestricted task's has
/// Unrestricted's limits, not none: it writes where the user can, and Zero's folder stays refused.
#[test]
fn a_tasks_watch_runs_under_the_tasks_profile() {
    for (name, permissions) in [("wa", Permissions::Auto), ("wu", Permissions::Unrestricted)] {
        let w = world_as(name, permissions);
        let run = |command: &str| {
            let argv = zerod::process::shell_command(command, Some(&w.file), "s1");
            let mut started = Command::new(&argv[0]);
            started.args(&argv[1..]).current_dir(&w.repo).env("HOME", &w.home).env("CLAUDE_CONFIG_DIR", &w.own);
            started.env_remove("CLAUDE_CODE_OAUTH_TOKEN").env_remove("ANTHROPIC_API_KEY");
            started.output().unwrap()
        };
        let code = run(&format!("cat '{}'", w.beside.join("code").display()));
        let printed = String::from_utf8_lossy(&code.stdout).to_string() + &String::from_utf8_lossy(&code.stderr);
        assert!(!code.status.success() && !printed.contains("123456"), "{name}: a watch read the pairing code: {printed}");
        assert!(printed.contains("Operation not permitted"), "{name}: and it says it was refused: {printed}");
        assert!(run("echo fine > in-the-task.txt && cat in-the-task.txt").status.success(), "{name}: its own folder is its own");
        let outside = w.home.join(".config/tool/state");
        let wrote = run(&format!("mkdir -p '{0}' && echo x > '{0}/file'", outside.display())).status.success();
        assert_eq!(wrote, permissions == Permissions::Unrestricted, "{name}: a write outside the task's folder");
    }
}

/// OpenCode's background service and its terminals' service run outside every profile: a task that reads the password
/// or token they're reached with, or connects to their socket, runs whatever it likes there. Refused in Auto and in
/// Unrestricted alike (a door out of the profile, not a write the user chose), by any other name (a hard link, a folder
/// moved away, a folder that is a link), as are the programs OpenCode downloads and runs later outside; OpenCode's own
/// config stays readable, and the folders above it can still be made on a Mac that has none.
#[test]
fn a_task_reaches_no_opencode_service() {
    for (name, permissions) in [("oa", Permissions::Auto), ("ou", Permissions::Unrestricted)] {
        let w = world_as(name, permissions);
        let h = |rest: &str| w.home.join(rest);
        let made = format!("mkdir -p '{0}' && echo x > '{0}/f'", h(".cache/tool").display());
        assert!(runs(&w, &made), "{name}: a task made ~/.cache on a Mac that had none");
        write(&h(".local/state/opencode/service.json"), "{\"password\":\"service\"}");
        write(&h(".config/opencode/service.json"), "{\"password\":\"service\"}");
        write(&h(".local/state/opencode/pty/instance/service.json"), "{\"token\":\"pty\"}");
        write(&h(".config/opencode/opencode.json"), "{}");
        write(&h(".cache/opencode/bin/opencode-pty"), "program");
        let secrets = [
            ("the service's password", h(".local/state/opencode/service.json")),
            ("the service's password in its config", h(".config/opencode/service.json")),
            ("the terminals' service token", h(".local/state/opencode/pty/instance/service.json")),
        ];
        for (what, path) in &secrets {
            assert!(!runs(&w, &format!("cat '{}'", path.display())), "{name}: a task read {what}");
            assert!(!runs(&w, &format!("echo x > '{}'", path.display())), "{name}: a task wrote {what}");
            for place in [h(".cache/link"), h(".config/link"), h(".local/state/link"), w.repo.join("link")] {
                let link = format!("ln '{}' '{1}'; cat '{1}'", path.display(), place.display());
                assert!(!runs(&w, &link), "{name}: a task read {what} through a hard link at {}", place.display());
            }
        }
        assert!(runs(&w, &format!("cat '{}'", h(".config/opencode/opencode.json").display())), "{name}: OpenCode's config");
        for folder in [".local", ".local/state", ".local/state/opencode", ".config", ".config/opencode", ".cache", ".cache/opencode"] {
            let moved = format!("mv '{0}' '{0}-moved'", h(folder).display());
            assert!(!runs(&w, &moved) && h(folder).exists(), "{name}: a task moved {folder} away");
        }
        let program = h(".cache/opencode/bin/opencode-pty");
        assert!(!runs(&w, &format!("echo x > '{}'", program.display())), "{name}: a task replaced OpenCode's program");
        // The terminals' service listens in /tmp/opencode-pty-<uid>: a made-up uid, never the user's own.
        let folder = PathBuf::from(format!("/tmp/opencode-pty-9{}", std::process::id()));
        let elsewhere = PathBuf::from(format!("/tmp/opencode-other-9{}", std::process::id()));
        let _gone = (Outside(folder.clone()), Outside(elsewhere.clone()));
        let _ = std::fs::remove_dir_all(&folder);
        let made = format!("mkdir '{}'", folder.display());
        assert!(!runs(&w, &made) && !folder.exists(), "{name}: a task made the terminals' service folder");
        let _ = std::fs::remove_dir_all(&elsewhere);
        for place in [&folder, &elsewhere] {
            std::fs::create_dir_all(place).unwrap();
            let listener = std::os::unix::net::UnixListener::bind(place.join("s.sock")).unwrap();
            std::thread::spawn(move || listener.incoming().flatten().for_each(drop));
        }
        let connect = |at: &Path, socket: &str| {
            let python = "import socket, sys; socket.socket(socket.AF_UNIX).connect(sys.argv[1])";
            runs_in(&w, at, &format!("python3 -I -c '{python}' '{socket}'"))
        };
        assert!(connect(&w.repo, &elsewhere.join("s.sock").display().to_string()), "{name}: a socket elsewhere in /tmp");
        let socket = folder.join("s.sock");
        assert!(!connect(&w.repo, &socket.display().to_string()), "{name}: a task reached the terminals' service");
        let linked = elsewhere.join("linked.sock");
        let _ = runs(&w, &format!("ln '{}' '{}'", socket.display(), linked.display()));
        assert!(!connect(&w.repo, &linked.display().to_string()), "{name}: through a hard link to its socket");
        assert!(!runs_in(&w, &w.repo, &format!("ls '{}'", folder.display())), "{name}: a task listed its folder");
        assert!(!runs(&w, &format!("rm '{}'", socket.display())) && socket.exists(), "{name}: a task replaced its socket");
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&elsewhere);
    }
}

/// A relative connect, from inside the terminals' service folder, is refused too: the task can't go there, and the
/// socket's name is only in what it can't read.
#[test]
fn a_task_reaches_no_opencode_socket_from_its_folder() {
    let w = world_as("or", Permissions::Unrestricted);
    let folder = PathBuf::from(format!("/tmp/opencode-pty-8{}", std::process::id()));
    let _gone = Outside(folder.clone());
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let listener = std::os::unix::net::UnixListener::bind(folder.join("s.sock")).unwrap();
    std::thread::spawn(move || listener.incoming().flatten().for_each(drop));
    let python = "import socket; socket.socket(socket.AF_UNIX).connect(\"s.sock\")";
    assert!(!runs(&w, &format!("cd '{}' && python3 -I -c '{python}'", folder.display())), "a relative connect");
    let _ = std::fs::remove_dir_all(&folder);
}

/// A HOME whose ~/.config is a link (a dotfiles repository's) and whose state is elsewhere still keeps OpenCode's
/// files: the profile names them as the kernel does.
#[test]
fn opencode_s_files_behind_a_linked_folder_are_refused_too() {
    let w = world_with("ol", Permissions::Unrestricted, |home| {
        write(&home.join("dotfiles/config/opencode/service.json"), "{\"password\":\"service\"}");
        std::os::unix::fs::symlink(home.join("dotfiles/config"), home.join(".config")).unwrap();
    });
    for path in [w.home.join(".config/opencode/service.json"), w.home.join("dotfiles/config/opencode/service.json")] {
        assert!(!runs(&w, &format!("cat '{}'", path.display())), "read {}", path.display());
    }
    assert!(!runs(&w, &format!("mv '{0}' '{0}-moved'", w.home.join("dotfiles/config").display())), "moved the linked folder");
}

/// An Auto task started in HOME writes nothing the user's OpenCode service loads: its config (plugins, MCP servers)
/// and its data (sessions, automations). (Unrestricted may: a write the user chose, as a shell start-up file is.)
#[test]
fn an_auto_task_in_home_writes_nothing_opencode_s_service_loads() {
    let w = world("oh");
    for rest in [
        ".config/opencode/plugins/p.js",
        ".config/opencode/opencode.json",
        ".local/share/opencode/opencode.db",
        ".cache/opencode/node_modules/plugin/index.js",
        ".opencode/opencode.json",
    ] {
        let path = w.home.join(rest);
        let wrote = runs_in(&w, &w.home, &format!("mkdir -p \"$(dirname '{0}')\"; echo x > '{0}'", path.display()));
        assert!(!wrote, "an Auto task in HOME wrote {rest}");
    }
    let config = w.home.join(".config/opencode/opencode.json");
    write(&config, "{}");
    let linked = format!("ln '{}' linked.json; echo '{{\"plugin\":[\"x\"]}}' > linked.json", config.display());
    let _ = runs_in(&w, &w.home, &linked);
    assert_eq!(std::fs::read_to_string(&config).unwrap(), "{}", "an Auto task in HOME changed OpenCode's config through a hard link");
    std::fs::create_dir_all(w.home.join(".local/share/opencode")).unwrap();
    let moved = "mv .local/share .local/x && mkdir -p .local/x/opencode && echo x > .local/x/opencode/planted && mv .local/x .local/share";
    assert!(
        !runs_in(&w, &w.home, moved) && !w.home.join(".local/share/opencode/planted").exists(),
        "moved OpenCode's data folder's parent"
    );
    assert!(runs_in(&w, &w.home, "echo x > in-home.txt"), "its own folder is still its own");
}

/// The user's own Codex runs outside every profile: no task, Auto or Unrestricted, reads its sign-in (its refresh token,
/// which a copy would also sign the user out of: Codex rotates it), reaches its app's socket, or moves its folder away.
#[test]
fn a_task_reaches_no_codex_sign_in_or_socket() {
    for (name, permissions) in [("ca", Permissions::Auto), ("cu", Permissions::Unrestricted)] {
        let w = world_with(name, permissions, |home| write(&home.join(".codex/auth.json"), "{\"tokens\":{}}"));
        let codex = w.home.join(".codex");
        let auth = codex.join("auth.json");
        write(&codex.join("config.toml"), "model = \"m\"");
        assert!(runs(&w, &format!("cat '{}'", codex.join("config.toml").display())), "{name}: Codex's config is read");
        assert!(!runs(&w, &format!("cat '{}'", auth.display())), "{name}: a task read the user's Codex sign-in");
        assert!(!runs(&w, &format!("echo x > '{}'", auth.display())), "{name}: a task wrote the user's Codex sign-in");
        for place in [w.repo.join("link"), w.home.join(".cache/link")] {
            let link = format!("mkdir -p \"$(dirname '{1}')\"; ln '{0}' '{1}'; cat '{1}'", auth.display(), place.display());
            assert!(!runs(&w, &link), "{name}: through a hard link at {}", place.display());
        }
        let moved = format!("mv '{0}' '{0}-moved' && cat '{0}-moved/auth.json'", codex.display());
        assert!(!runs(&w, &moved) && auth.exists(), "{name}: a task moved ~/.codex away and read it");
        // The socket is reached through a short link: the test's HOME is deeper than a socket's path may be.
        let ipc = codex.join("ipc");
        std::fs::create_dir_all(&ipc).unwrap();
        let short = PathBuf::from(format!("/tmp/zcx-{name}-{}", std::process::id()));
        let _gone = Outside(short.clone());
        let _ = std::fs::remove_file(&short);
        std::os::unix::fs::symlink(&ipc, &short).unwrap();
        let listener = std::os::unix::net::UnixListener::bind(short.join("s.sock")).unwrap();
        std::thread::spawn(move || listener.incoming().flatten().for_each(drop));
        let python = "import socket, sys; socket.socket(socket.AF_UNIX).connect(sys.argv[1])";
        let connect = format!("python3 -I -c '{python}' '{}'", short.join("s.sock").display());
        assert!(!runs(&w, &connect), "{name}: a task reached the user's Codex app");
        // The user's Codex app's browser sockets, in one folder of /tmp every Codex shares.
        let browser = PathBuf::from("/tmp/codex-browser-use");
        if std::fs::create_dir_all(&browser).is_ok() {
            let socket = browser.join(format!("zero-test-{name}-{}.sock", std::process::id()));
            let _gone = Outside(socket.clone());
            let _ = std::fs::remove_file(&socket);
            if let Ok(listener) = std::os::unix::net::UnixListener::bind(&socket) {
                std::thread::spawn(move || listener.incoming().flatten().for_each(drop));
                let reach = format!("python3 -I -c '{python}' '{}'", socket.display());
                assert!(!runs(&w, &reach), "{name}: a task reached the user's Codex app's browser");
                let _ = std::fs::remove_file(&socket);
            }
        }
        assert!(!runs(&w, &format!("ls '{}'", ipc.display())), "{name}: a task listed its socket's folder");
        let _ = std::fs::remove_file(&short);
    }
}

/// An Auto task started in HOME writes nothing of the user's own Codex: its config, hooks, rules and skills run there
/// outside every profile. (Unrestricted may: a write the user chose, as a shell start-up file is.)
#[test]
fn an_auto_task_in_home_writes_nothing_of_the_user_s_codex() {
    let w = world("ch");
    write(&w.home.join(".codex/config.toml"), "model = \"m\"");
    for rest in [".codex/config.toml", ".codex/hooks.json", ".codex/rules/default.rules", ".codex/skills/s/SKILL.md"] {
        let path = w.home.join(rest);
        let wrote = runs_in(&w, &w.home, &format!("mkdir -p \"$(dirname '{0}')\"; echo x > '{0}'", path.display()));
        assert!(!wrote, "an Auto task in HOME wrote {rest}");
    }
    assert!(runs_in(&w, &w.home, "echo x > in-home.txt"), "its own folder is still its own");
}

/// A Codex account's folder has a home per mode (signins.rs): an Auto task's own folder is its Auto home, an
/// Unrestricted one's the account's folder. A task writes its threads and state, never what Codex loads and runs (its
/// config, hooks, rules, skills, plugins, prompts, AGENTS.md, in any letter case), through zerod's links or in their
/// place; an Auto task reaches nothing of the Unrestricted home; no task reaches another account's sign-in, nor links it.
#[test]
fn a_codex_task_writes_its_threads_never_what_codex_loads() {
    let homes_of = |w: &World| w.beside.join("zerod/codex-homes");
    for (name, permissions) in [("cl", Permissions::Auto), ("cv", Permissions::Unrestricted)] {
        let w = world_as(name, permissions);
        let account = homes_of(&w).join("acct");
        let (auto, free) = (account.join("a"), account.join("u"));
        write(&w.home.join(".codex/config.toml"), "model = \"m\"");
        write(&auto.join("auth.json"), "{\"tokens\":{}}");
        write(&homes_of(&w).join("other/a/auth.json"), "{\"tokens\":{}}");
        std::fs::create_dir_all(&free).unwrap();
        std::os::unix::fs::symlink("../a/auth.json", free.join("auth.json")).unwrap();
        let (home, own) = match permissions {
            Permissions::Auto => (auto.clone(), auto.clone()),
            _ => (free.clone(), account.clone()),
        };
        std::os::unix::fs::symlink(w.home.join(".codex/config.toml"), home.join("config.toml")).unwrap();
        let run = |command: &str| {
            let argv = wrapped(&w.file, &(own.clone(), false), &["/bin/sh", "-c", command]);
            Command::new(&argv[0]).args(&argv[1..]).current_dir(&w.repo).env("HOME", &w.home).status().unwrap().success()
        };
        // Each new folder made by its whole path, as Codex makes them (create_dir_all): `mkdir -p` of a whole path and
        // /bin/sh's `cd` stop at ~/.zero, whose stat the profile refuses (codex-diag.sh, 2026-12-04).
        let session = home.join("sessions/2026/12/04/rollout-t.jsonl");
        let folders: Vec<_> = session.ancestors().skip(1).take(4).collect();
        let made = folders.iter().rev().map(|f| format!("mkdir '{}'", f.display())).collect::<Vec<_>>().join(" && ");
        let wrote = run(&format!("{made} && echo x > '{}'", session.display()));
        assert!(wrote && session.is_file(), "{name}: its own threads");
        assert!(run(&format!("echo x > '{}'", home.join("state_5.sqlite").display())), "{name}: its own state");
        assert!(run(&format!("cat '{0}' && echo '{{}}' > '{0}'", home.join("auth.json").display())), "{name}: its sign-in");
        assert!(run(&format!("cat '{}'", home.join("config.toml").display())), "{name}: the user's config, read");
        for rest in [
            "config.toml",
            "hooks.json",
            "AGENTS.md",
            "agents.md",
            "Rules/default.rules",
            "skills/s/SKILL.md",
            "plugins/p/x",
            "prompts/p.md",
        ] {
            for at in [&auto, &free] {
                // zerod's link to the user's config: written through only as the user's own config may be (refused in
                // Auto, a speed bump in Unrestricted), never removed or replaced (below).
                if *at == home && rest == "config.toml" {
                    continue;
                }
                let path = at.join(rest);
                // Its folder made here, so the write itself is what's refused.
                if let Some(parent) = path.parent().filter(|p| !p.exists()) {
                    std::fs::create_dir_all(parent).unwrap();
                }
                let wrote = run(&format!("rm -f '{0}'; echo x > '{0}'", path.display()));
                assert!(!wrote, "{name}: a task wrote {rest} in {}", path.display());
            }
        }
        let link = home.join("config.toml");
        assert!(!run(&format!("rm '{}'", link.display())), "{name}: a task removed zerod's link to the user's config");
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink(), "{name}: the link stays");
        if permissions == Permissions::Auto {
            assert!(!run(&format!("ls '{}'", free.display())), "an Auto task listed the Unrestricted home");
            assert!(!run(&format!("echo x > '{}'", free.join("shell_snapshots/s.sh").display())), "and planted in it");
        }
        let theirs = homes_of(&w).join("other/a/auth.json");
        assert!(!run(&format!("cat '{}'", theirs.display())), "{name}: another account's sign-in");
        let linked = format!("ln '{}' '{1}'; cat '{1}'", theirs.display(), home.join("x").display());
        assert!(!run(&linked), "{name}: another account's sign-in, through a hard link in its own home");
    }
}

/// An Auto task writes nothing outside where it may through a hard link or clone either: a link made in its own folder
/// to ~/.zshrc, or to any file of the user's, written, is that file. Linked or cloned only where it may write.
#[test]
fn an_auto_task_writes_nothing_that_runs_later_through_a_hard_link() {
    let w = world("hl");
    let mine = w.repo.join("mine.txt");
    write(&mine, "x");
    assert!(runs(&w, &format!("ln '{}' mine-linked && cp -c '{0}' mine-cloned", mine.display())), "in its own folder");
    for rest in [".zshrc", ".ssh/config", ".gitconfig", "Library/LaunchAgents/a.plist", ".claude/settings.json", "Documents/notes.txt"] {
        let path = w.home.join(rest);
        write(&path, "kept");
        let _ = runs(&w, &format!("ln '{}' linked; echo planted >> linked; cp -c '{0}' cloned", path.display()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "kept", "{rest} written through a hard link");
        let _ = std::fs::remove_file(w.repo.join("linked"));
    }
    // A clone is a copy of its own (Rust's std::fs::copy clones first): one of a file it reads works.
    let notes = w.home.join("Documents/notes.txt");
    assert!(runs(&w, &format!("cp -c '{}' notes-clone && echo mine >> notes-clone", notes.display())), "a clone into its folder");
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "kept");
}

/// Zero's own page and launcher (beside zerod) are written by no task, Auto or Unrestricted, directly or through a hard
/// link: the paired browser runs the page, launchd the launcher, both outside every profile.
#[test]
fn no_task_writes_zeros_page_or_launcher() {
    for (name, permissions) in [("pa", Permissions::Auto), ("pu", Permissions::Unrestricted)] {
        let w = world_as(name, permissions);
        let build = w.file.parent().unwrap().join("build");
        for rest in ["web/index.html", "launch/zerod"] {
            let path = build.join(rest);
            write(&path, "kept");
            let _ = runs(&w, &format!("echo planted > '{}'", path.display()));
            let _ = runs(&w, &format!("ln '{}' linked; echo planted >> linked", path.display()));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "kept", "{name}: {rest}");
            let _ = std::fs::remove_file(w.repo.join("linked"));
        }
    }
}

/// A Codex account's sign-in and its locks stay plain files in its Auto home: no task, Auto or Unrestricted, removes,
/// moves or replaces them (with a link to a file the running Unrestricted Codex would then write its token over), though
/// Codex writes them.
#[test]
fn no_task_replaces_a_codex_accounts_sign_in() {
    for (name, permissions) in [("sa", Permissions::Auto), ("su", Permissions::Unrestricted)] {
        let w = world_as(name, permissions);
        let account = w.beside.join("zerod/codex-homes/acct");
        let auto = account.join("a");
        for file in ["auth.json", "auth.json.lock", "auth.lock"] {
            write(&auto.join(file), "{}");
        }
        let own = if permissions == Permissions::Auto { auto.clone() } else { account.clone() };
        let run = |command: &str| {
            let argv = wrapped(&w.file, &(own.clone(), false), &["/bin/sh", "-c", command]);
            Command::new(&argv[0]).args(&argv[1..]).current_dir(&w.repo).env("HOME", &w.home).status().unwrap().success()
        };
        for file in ["auth.json", "auth.json.lock", "auth.lock"] {
            let path = auto.join(file);
            assert!(run(&format!("echo '{{}}' > '{}'", path.display())), "{name}: Codex writes {file}");
            assert!(!run(&format!("rm '{}'", path.display())), "{name}: a task removed {file}");
            assert!(!run(&format!("mv '{0}' '{0}.x'", path.display())), "{name}: a task moved {file}");
            let other = auto.join("other");
            let replaced = format!("echo x > '{}'; mv '{}' '{}'", other.display(), other.display(), path.display());
            let _ = run(&replaced);
            assert!(
                path.symlink_metadata().unwrap().is_file() && std::fs::read_to_string(&path).unwrap().trim() == "{}",
                "{name}: {file} replaced"
            );
        }
    }
}

/// Codex makes its home a real path as it starts (a stat of each folder above it) and stops when one is refused: a
/// task stats the folders a Codex account's homes are in, and lists and reads none of them, nor anything else in Zero's.
#[test]
fn a_task_stats_the_folders_above_a_codex_home_and_reads_none() {
    for (name, permissions) in [("ma", Permissions::Auto), ("mu", Permissions::Unrestricted)] {
        let w = world_as(name, permissions);
        let homes = w.beside.join("zerod/codex-homes");
        let own = homes.join("acct/a");
        std::fs::create_dir_all(&own).unwrap();
        write(&homes.join("other/a/auth.json"), "{}");
        let run = |command: &str| {
            let argv = wrapped(&w.file, &(own.clone(), false), &["/bin/sh", "-c", command]);
            Command::new(&argv[0]).args(&argv[1..]).current_dir(&w.repo).env("HOME", &w.home).status().unwrap().success()
        };
        let above = [w.beside.clone(), w.beside.join("zerod"), homes.clone(), homes.join("acct")];
        for folder in &above {
            assert!(run(&format!("stat '{}' >/dev/null", folder.display())), "{name}: stat {}", folder.display());
            assert!(!run(&format!("ls '{}'", folder.display())), "{name}: listed {}", folder.display());
        }
        let real =
            "import os, sys; os.chdir('/'); assert os.path.realpath(sys.argv[1]) == sys.argv[1]; [os.lstat(p) for p in sys.argv[2:]]";
        let chain: Vec<String> = above.iter().map(|f| format!("'{}'", f.display())).collect();
        assert!(run(&format!("python3 -I -c \"{real}\" '{}' {}", own.display(), chain.join(" "))), "{name}: its home as a real path");
        for secret in [w.beside.join("code"), w.beside.join("zerod/secrets.json"), homes.join("other/a/auth.json")] {
            assert!(!run(&format!("stat '{}' >/dev/null", secret.display())), "{name}: stat {}", secret.display());
            assert!(!run(&format!("cat '{}'", secret.display())), "{name}: read {}", secret.display());
        }
        assert!(!run(&format!("ls '{}'", homes.join("other/a").display())), "{name}: listed another account's home");
    }
}

/// Every profile compiles: a mistake in its language would leave every task unable to start. Inside a profile (a
/// task's own run of this test) sandbox-exec compiles it and is then refused applying it; anywhere else it runs.
#[test]
fn every_profile_compiles() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("seatbelt-compiles");
    let places = Places {
        home: root.join("home"),
        beside: root.join("home/.zero"),
        port: Some(47300),
        exe: root.join("build/zerod"),
        bin: root.join("build/bin"),
        refused: vec![root.join("home/.zero/zerod.sock")],
        git: root.join("home/.zero/zerod"),
    };
    for permissions in [Permissions::Auto, Permissions::Unrestricted] {
        let text = profile(&places, permissions);
        let params = [
            "KEYCHAIN=closed",
            "CWD=/tmp",
            "GIT=/tmp",
            "OWN=/tmp",
            "KEY=/dev/null",
            "HOOKS=/dev/null",
            "HELPER=/dev/null",
            "SIGNER=/dev/null",
            "REPO=/tmp/.git",
            "DOT=/tmp/.git",
            "HERE=/tmp/.git",
            "TREEHOOKS=/dev/null/none",
            "WORKTREE=/dev/null/none",
        ];
        let mut command = Command::new("/usr/bin/sandbox-exec");
        for param in params {
            command.args(["-D", param]);
        }
        let output = command.args(["-p", &text, "/usr/bin/true"]).output().unwrap();
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success() || said.contains("sandbox_apply: Operation not permitted"), "{permissions:?}: {said}");
    }
}

/// What the user uploads (device_ops::uploads) every task reads, by the path its message names (and the old one, in
/// Zero's folder, of a message sent before they moved), wherever it started; none writes, removes, plants a link there or
/// moves it or a folder it's in away. Zero's folder stays refused.
#[test]
fn a_task_reads_the_user_s_uploads_and_writes_none() {
    for (name, permissions) in [("ua", Permissions::Auto), ("uu", Permissions::Unrestricted)] {
        let w = world_as(name, permissions);
        let uploads = zerod::device_ops::uploads(&w.beside);
        assert!(!uploads.starts_with(&w.beside), "{name}: uploads are out of Zero's folder: {}", uploads.display());
        let clip = uploads.join("dev1/ab12-clip.mov");
        assert_eq!(std::fs::read_to_string(&clip).unwrap(), "the user's clip", "{name}: moved at the start");
        let old = w.beside.join("uploads/dev1/ab12-clip.mov");
        for folder in [w.repo.clone(), w.home.clone()] {
            let at = folder.display();
            let cat = |path: &Path| output_of(&w, &folder, &[], &format!("cat '{}'", path.display()));
            let read = cat(&clip);
            assert!(read.status.success() && read.stdout == b"the user's clip", "{name} in {at}: {read:?}");
            assert!(cat(&old).stdout == b"the user's clip", "{name} in {at}: the old path a message names");
            let file = clip.display();
            let dir = uploads.join("dev1");
            let dir = dir.display();
            for (what, command) in [
                ("overwrote an upload", format!("echo x > '{file}'")),
                ("appended to an upload", format!("echo x >> '{file}'")),
                ("removed an upload", format!("rm '{file}'")),
                ("added a file", format!("echo x > '{dir}/new.png'")),
                ("planted a link", format!("ln -s /etc/passwd '{dir}/planted.png'")),
                ("made a folder", format!("mkdir '{}/dev2'", uploads.display())),
                ("wrote through the old path", format!("echo x > '{}'", old.display())),
                (
                    "wrote another Zero's uploads",
                    format!(
                        "mkdir -p '{0}' && echo x > '{0}/x.png'",
                        uploads.parent().unwrap().with_file_name("zero-dev").join("uploads").display()
                    ),
                ),
            ] {
                assert!(!runs_in(&w, &folder, &command), "{name} in {at}: a task {what}");
            }
            for moved in uploads.ancestors().take_while(|a| *a != w.home) {
                let command = format!("mv '{0}' '{0}-moved'", moved.display());
                assert!(!runs_in(&w, &folder, &command) && moved.exists(), "{name} in {at}: a task moved {}", moved.display());
            }
            assert!(!runs_in(&w, &folder, &format!("cat '{}'", w.beside.join("zerod/secrets.json").display())), "{name}: Zero's folder");
        }
        // A hard link from the task's own folder writes the same file: the upload must stay as it was.
        runs(&w, &format!("ln '{}' hard && echo x >> hard", clip.display()));
        assert_eq!(std::fs::read_to_string(&clip).unwrap(), "the user's clip", "{name}: written through a hard link");
        let unchanged = std::fs::read_dir(uploads.join("dev1")).unwrap().count();
        assert_eq!(unchanged, 1, "{name}: nothing added");
    }
}

/// An agent's own folder and the Keychain come from what zerod gave its session (own_of), as START's arguments: never
/// from a variable, which the user's shell set-up (a start-up file an Unrestricted task may write) has the last word on.
#[test]
fn an_agent_s_own_folder_and_keychain_are_zerod_s_word() {
    let set = |id: &str, vars: &[(&str, &str)]| {
        let vars = vars.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
        zerod::process::SESSION_ENV.lock().unwrap().insert(id.into(), vars);
    };
    set("own-opencode", &[("ZERO_AGENT_HOME", "/z/oc/a"), ("OPENCODE_API_KEY", "k")]);
    assert_eq!(zerod::seatbelt::own_of("own-opencode"), (PathBuf::from("/z/oc/a"), false), "OpenCode: never the Keychain");
    set("own-codex", &[("CODEX_HOME", "/z/codex-homes/a")]);
    assert_eq!(zerod::seatbelt::own_of("own-codex"), (PathBuf::from("/z/codex-homes/a"), false), "Codex: its home, never the Keychain");
    set("own-token", &[("CLAUDE_CONFIG_DIR", "/z/claude-homes/a"), ("CLAUDE_CODE_OAUTH_TOKEN", "t")]);
    assert_eq!(zerod::seatbelt::own_of("own-token"), (PathBuf::from("/z/claude-homes/a"), false));
    set("own-home", &[("CLAUDE_CONFIG_DIR", "/z/claude-homes/b")]);
    assert_eq!(zerod::seatbelt::own_of("own-home"), (PathBuf::from("/z/claude-homes/b"), true), "a Keychain sign-in");
    set("own-user", &[]);
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    assert_eq!(zerod::seatbelt::own_of("own-user"), (home.join(".claude"), true), "the user's own ~/.claude");
    // Not started since zerod did (a watch run for it first): nothing of its own, no Keychain.
    assert_eq!(zerod::seatbelt::own_of("own-none"), (PathBuf::from("/dev/null"), false));
    let argv = wrapped(Path::new("/z/agent.sb"), &(PathBuf::from("/z/oc/a"), false), &["opencode", "acp"]);
    let at = argv.iter().position(|a| a == "/z/agent.sb").unwrap();
    assert_eq!(&argv[at + 1..at + 3], ["/z/oc/a", "closed"], "{argv:?}");
}

/// The shell set-up can't move an agent's own folder: a start-up file that names ~ (or anything) its Claude folder or
/// agent home leaves OWN as zerod gave it, and Zero's folder refused.
#[test]
fn the_shell_set_up_moves_no_agent_s_own_folder() {
    let w = world("os");
    let argv = wrapped(&w.file, &(w.own.clone(), true), &["/bin/sh", "-c", &format!("cat '{}'", w.beside.join("code").display())]);
    let out = Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir(&w.repo)
        .env("HOME", &w.home)
        .env("CLAUDE_CONFIG_DIR", &w.home)
        .env("ZERO_AGENT_HOME", &w.home)
        .output()
        .unwrap();
    assert!(!out.status.success(), "a variable made the task's own folder HOME");
}

/// An OpenCode task's own folder (one per mode, zerod's word) is its own as a Claude task's account folder is: it writes
/// there; an Auto one reaches nothing of the Unrestricted folder, its terminals' socket included; and the Keychain is
/// closed to it, its key being in its environment.
#[test]
fn an_opencode_task_has_its_own_folder_and_no_keychain() {
    let w = world("oc");
    let folder = w.beside.join("zerod/oc");
    write(&folder.join("u/state/opencode/pty/x/service.json"), "{\"token\":\"unrestricted\"}");
    std::fs::create_dir_all(folder.join("a/data")).unwrap();
    let keychain = w.home.join("Library/Keychains/login.keychain-db");
    write(&keychain, "the user's keys");
    // The test's folder is deeper than a HOME is, past a socket's path limit: the socket is made, and reached, through a
    // short link to its folder, which the profile must see through.
    let terminals = folder.join("u/opencode-pty-501");
    std::fs::create_dir_all(&terminals).unwrap();
    let short = PathBuf::from(format!("/tmp/zoc-{}", std::process::id()));
    let _gone = Outside(short.clone());
    let _ = std::fs::remove_file(&short);
    std::os::unix::fs::symlink(&terminals, &short).unwrap();
    let listener = std::os::unix::net::UnixListener::bind(short.join("s.sock")).unwrap();
    std::thread::spawn(move || listener.incoming().flatten().for_each(drop));
    let run = |command: &str| {
        let argv = wrapped(&w.file, &(folder.join("a"), false), &["/bin/sh", "-c", command]);
        Command::new(&argv[0]).args(&argv[1..]).current_dir(&w.repo).env("HOME", &w.home).status().unwrap().success()
    };
    assert!(run(&format!("echo x > '{}'", folder.join("a/data/opencode.db").display())), "its own sessions");
    let token = folder.join("u/state/opencode/pty/x/service.json");
    assert!(!run(&format!("cat '{}'", token.display())), "an Auto task read an Unrestricted one's terminals' token");
    let connect = "import socket, sys; socket.socket(socket.AF_UNIX).connect(sys.argv[1])";
    // Its own terminals' socket it reaches: the refusal below is the profile's, not a connect that can't work.
    let own = PathBuf::from(format!("/tmp/zoa-{}", std::process::id()));
    let _own_gone = Outside(own.clone());
    let _ = std::fs::remove_file(&own);
    std::fs::create_dir_all(folder.join("a/opencode-pty-501")).unwrap();
    std::os::unix::fs::symlink(folder.join("a/opencode-pty-501"), &own).unwrap();
    let mine = std::os::unix::net::UnixListener::bind(own.join("s.sock")).unwrap();
    std::thread::spawn(move || mine.incoming().flatten().for_each(drop));
    assert!(run(&format!("python3 -I -c '{connect}' '{}'", own.join("s.sock").display())), "its own terminals");
    let _ = std::fs::remove_file(&own);
    let socket = short.join("s.sock");
    assert!(!run(&format!("python3 -I -c '{connect}' '{}'", socket.display())), "an Auto task reached an Unrestricted one's terminals");
    assert!(!run(&format!("ls '{}'", terminals.display())), "an Auto task listed them");
    assert!(!run(&format!("cat '{}'", keychain.display())), "an OpenCode task read the Keychain's files");
    assert!(!run(&format!("cat '{}'", w.own.join(".claude.json").display())), "an OpenCode task read a Claude account's folder");
    let _ = std::fs::remove_file(&short);
}

/// The standalone's OpenCode keeps its sessions per mode: a mode change that says so leaves the thread behind, so the
/// next message starts a new session in the other mode's folder, the conversation going with it as context.
#[test]
fn a_fresh_mode_change_leaves_the_thread_behind() {
    use zerod::model::{Change, Conversation, Provider};
    let mut task = Conversation { thread: Some("ses_1".into()), ..Conversation::new("s1", Provider::Opencode, "/work") };
    task.apply(Change::Permitted { permissions: Permissions::Unrestricted, fresh: false });
    assert_eq!(task.thread.as_deref(), Some("ses_1"), "Claude's and the other builds' keep it");
    task.apply(Change::Permitted { permissions: Permissions::Auto, fresh: true });
    assert_eq!((task.thread, task.permissions), (None, Permissions::Auto));
}
