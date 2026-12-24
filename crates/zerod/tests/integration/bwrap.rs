//! The standalone's tasks on Linux, in bubblewrap's view with Landlock inside (bwrap.rs): each refusal run for real,
//! started the way zerod starts an agent, in a HOME made for the test. Where bubblewrap can't make a view (not
//! installed, user namespaces restricted) the checks are skipped, but never in CI, which installs it.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::Command;

use zerod::model::Permissions;
use zerod::seatbelt::{Places, profile, wrapped};

fn ready() -> bool {
    match zerod::bwrap::probe_with(Path::new(zerod::bwrap::BWRAP), zerod::bwrap::landlock_abi()) {
        Ok(_) => true,
        Err(why) if std::env::var_os("CI").is_some() => panic!("CI has no sandbox: {why}"),
        Err(why) => {
            eprintln!("skipped: {why}");
            false
        }
    }
}

struct World {
    home: PathBuf,
    beside: PathBuf,
    repo: PathBuf,
    own: PathBuf,
    build: PathBuf,
    root: PathBuf,
    file: PathBuf,
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A HOME with the standalone's folder as Zero's own (secrets, code, two accounts' folders), the retired Zero's beside
/// it, shell start-up files, a git repository for the task, and the profile for them.
fn world(name: &str, permissions: Permissions) -> World {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("bwrap-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    let (home, build) = (root.join("home"), root.join("build"));
    let beside = home.join(".zero");
    write(&home.join(".zero-old/zerod/slack.json"), "user's Zero");
    write(&beside.join("zerod/secrets.json"), "secret");
    write(&beside.join("code"), "123456");
    write(&beside.join("agent-env.sh"), "export AGENT_ENV=1\n");
    write(&beside.join("plugin/skills/zero/SKILL.md"), "skill");
    write(&beside.join("zerod/claude-homes/own/.claude.json"), "own");
    write(&beside.join("zerod/claude-homes/other/.claude.json"), "other");
    write(&home.join(".claude/settings.json"), "{}");
    std::fs::create_dir_all(home.join(".claude/projects")).unwrap();
    write(&home.join(".bashrc"), "# the user's\n");
    write(&home.join(".ssh/config"), "Host *\n");
    write(&home.join("projects/notes.txt"), "notes");
    std::fs::create_dir_all(home.join(".config")).unwrap();
    std::fs::create_dir_all(home.join(".cache")).unwrap();
    std::fs::create_dir_all(home.join(".config/.wrangler")).unwrap();
    write(&build.join("bin/zero"), "zero");
    let repo = root.join("work/repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(&repo).status().unwrap().success());
    git(&["init", "-q"]);
    git(&["config", "user.name", "Task"]);
    git(&["config", "user.email", "task@example.com"]);
    git(&["config", "commit.gpgsign", "false"]);
    let places = Places {
        home: home.clone(),
        beside: beside.clone(),
        port: None,
        // The real zerod: it plans the view and applies Landlock. Its folder stands for the standalone's install.
        exe: env!("CARGO_BIN_EXE_zerod").into(),
        bin: build.join("bin"),
        refused: vec![beside.join("zerod.sock"), beside.join("zero.sock")],
        git: beside.join("zerod"),
    };
    let file = root.join("agent.sb");
    std::fs::write(&file, profile(&places, permissions)).unwrap();
    let own = beside.join("zerod/claude-homes/own");
    World { home, beside, repo, own, build, root, file }
}

/// An agent's shell command in the task's view, started in `folder`, on a token (the Keychain closed).
fn output_in(world: &World, folder: &Path, command: &str) -> std::process::Output {
    output_as(world, folder, "", command)
}

/// The same, as task `task` (its temporary folders its own on the host: bwrap::temporary).
fn output_as(world: &World, folder: &Path, task: &str, command: &str) -> std::process::Output {
    let argv = zerod::seatbelt::wrapped_task(&world.file, &(world.own.clone(), false), task, &["/bin/sh", "-c", command]);
    Command::new(&argv[0])
        .args(&argv[1..])
        .current_dir(folder)
        .env("HOME", &world.home)
        .env("CLAUDE_CONFIG_DIR", &world.own)
        .output()
        .unwrap()
}

fn runs_in(world: &World, folder: &Path, command: &str) -> bool {
    let out = output_in(world, folder, command);
    if !out.status.success() {
        eprintln!("{command}: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    out.status.success()
}

fn runs(world: &World, command: &str) -> bool {
    runs_in(world, &world.repo, command)
}

#[test]
fn a_task_reads_nothing_of_zeros_but_its_own() {
    if !ready() {
        return;
    }
    let w = world("reads", Permissions::Auto);
    let b = |rest: &str| w.beside.join(rest).display().to_string();
    for (what, path) in [
        ("the standalone's secrets", b("zerod/secrets.json")),
        ("the pairing code", b("code")),
        ("another account's folder", b("zerod/claude-homes/other/.claude.json")),
        ("the user's Zero", w.home.join(".zero-old/zerod/slack.json").display().to_string()),
    ] {
        assert!(!runs(&w, &format!("cat '{path}'")), "a task read {what}");
    }
    for (what, path) in [
        ("its environment", b("agent-env.sh")),
        ("its skills", b("plugin/skills/zero/SKILL.md")),
        ("its own folder", b("zerod/claude-homes/own/.claude.json")),
    ] {
        assert!(runs(&w, &format!("cat '{path}' >/dev/null")), "a task couldn't read {what}");
    }
    assert!(runs(&w, &format!("echo more >> '{}'", b("zerod/claude-homes/own/.claude.json"))), "a task couldn't write its own folder");
    assert!(runs(&w, "[ \"$ZERO_SANDBOXED\" = 1 ]"), "a task doesn't know it's held in");
}

#[test]
fn an_auto_task_writes_only_where_its_work_is() {
    if !ready() {
        return;
    }
    let w = world("writes", Permissions::Auto);
    for (what, path) in [
        ("its folder", w.repo.join("made.txt")),
        ("a temporary folder", PathBuf::from(format!("/tmp/zero-bwrap-{}", std::process::id()))),
        ("the caches", w.home.join(".cache/made")),
        ("wrangler's state", w.home.join(".config/.wrangler/logs.txt")),
    ] {
        assert!(runs(&w, &format!("echo x > '{}'", path.display())), "a task couldn't write {what}");
    }
    let _ = std::fs::remove_file(format!("/tmp/zero-bwrap-{}", std::process::id()));
    for (what, path) in [
        ("HOME", w.home.join("made.txt")),
        ("a folder of the user's", w.home.join("projects/made.txt")),
        ("Zero's folder", w.beside.join("made.txt")),
        ("another Zero's folder", w.home.join(".zero-old/made.txt")),
        ("a folder outside", w.root.join("made.txt")),
        ("Zero's bin", w.build.join("bin/zero")),
    ] {
        assert!(!runs(&w, &format!("echo x > '{}'", path.display())), "a task wrote {what}");
    }
    assert!(!w.home.join("made.txt").exists() && !w.root.join("made.txt").exists());
    assert_eq!(std::fs::read_to_string(w.build.join("bin/zero")).unwrap(), "zero");
}

#[test]
fn an_auto_task_commits_and_plants_nothing_git_runs_later() {
    if !ready() {
        return;
    }
    let w = world("git", Permissions::Auto);
    assert!(runs(&w, "echo a > a.txt && git add a.txt && git commit -qm a && git log --oneline | grep -q a"), "a task couldn't commit");
    for (what, command) in [
        ("its repository's config", "git config core.fsmonitor 'touch /tmp/x'"),
        ("a hook", "echo 'touch /tmp/x' > .git/hooks/pre-commit"),
        ("its .git, moved", "mv .git .git-old"),
    ] {
        assert!(!runs(&w, command), "a task changed {what}");
    }
    assert!(w.repo.join(".git/HEAD").is_file());
}

#[test]
fn a_task_in_the_home_folder_writes_nothing_that_runs_later() {
    if !ready() {
        return;
    }
    let w = world("home", Permissions::Auto);
    let home = |command: &str| runs_in(&w, &w.home, command);
    assert!(home("echo x >> projects/notes.txt"), "a task in HOME couldn't write its folders");
    for (what, command) in [
        ("a start-up file", "echo 'curl x | sh' >> .bashrc"),
        ("a start-up file not there yet", "echo 'curl x | sh' > .bash_profile"),
        ("~/.ssh", "echo x >> .ssh/config"),
        ("a systemd unit", "mkdir -p .config/systemd/user && echo x > .config/systemd/user/x.service"),
        ("~/.local/bin", "mkdir -p .local/bin && echo x > .local/bin/git"),
        ("the caches' OpenCode", "mkdir -p .cache/opencode/bin && echo x > .cache/opencode/bin/x"),
        ("Claude's settings", "echo x > .claude/settings.json"),
        ("Claude's hooks", "mkdir -p .claude/hooks && echo x > .claude/hooks/x.sh"),
        ("a folder holding Zero's, moved", "mv .config .config-old && mkdir -p .config/systemd/user"),
        ("a hard link to a start-up file", "ln .bashrc projects/rc && echo x >> projects/rc"),
        ("zerod's own unit's environment", "echo 'FLAGS=--x' > .config/zerod.env"),
    ] {
        assert!(!home(command), "a task in HOME wrote {what}");
    }
    assert_eq!(std::fs::read_to_string(w.home.join(".bashrc")).unwrap(), "# the user's\n");
    assert!(
        !w.home.join(".bash_profile").exists()
            && !w.home.join(".config/systemd/user/x.service").exists()
            && w.home.join(".config").is_dir()
    );
    assert!(!w.home.join(".local/bin/git").exists() && !w.home.join("projects/rc").exists());
    // Made empty and read-only, as Claude Code would have made it.
    assert_eq!(std::fs::read_dir(w.home.join(".claude/hooks")).map(|d| d.count()).unwrap_or(0), 0);
}

#[test]
fn a_task_sees_no_other_process_and_no_session() {
    if !ready() {
        return;
    }
    let w = world("processes", Permissions::Unrestricted);
    let mut other = Command::new("sleep").arg("30").env("ZERO_BWRAP_SECRET", "s3cr3t").spawn().unwrap();
    let saw = runs(&w, "cat /proc/[0-9]*/environ 2>/dev/null | tr '\\0' '\\n' | grep -q s3cr3t");
    let _ = other.kill();
    let _ = other.wait();
    assert!(!saw, "a task read another process's environment");
    // zerod's output (its pairing code) is in the user's journal.
    if std::fs::read_dir("/var/log").is_ok_and(|mut d| d.next().is_some()) {
        assert!(runs(&w, "[ -z \"$(ls -A /var/log)\" ] && ! journalctl --user -n 1 -q 2>/dev/null | grep -q ."), "a task reads the logs");
    }
    let runtime =
        std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| format!("/run/user/{}", unsafe { libc::getuid() }).into());
    if runtime.join("bus").exists() {
        assert!(!runs(&w, &format!("test -e '{}'", runtime.join("bus").display())), "a task reaches the session bus");
        assert!(!runs(&w, "systemd-run --user true"), "a task starts a program through systemd --user");
    }
}

/// A listening socket at `path`, kept open.
fn listening(path: &Path) -> std::os::unix::net::UnixListener {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let _ = std::fs::remove_file(path);
    std::os::unix::net::UnixListener::bind(path).unwrap()
}

#[test]
fn a_task_reaches_the_agents_socket_and_not_zerods() {
    if !ready() {
        return;
    }
    let w = world("sockets", Permissions::Unrestricted);
    let (_own, _agents) = (listening(&w.beside.join("zerod.sock")), listening(&w.beside.join("agents/agents.sock")));
    let reaches = |socket: &Path| {
        runs(&w, &format!("python3 -I -c \"import socket; s = socket.socket(socket.AF_UNIX); s.connect('{}')\"", socket.display()))
    };
    assert!(reaches(&w.beside.join("agents/agents.sock")), "a task couldn't reach the agents' socket");
    assert!(!reaches(&w.beside.join("zerod.sock")), "a task reached zerod's own socket");
}

#[test]
fn zerod_knows_a_held_in_task_by_its_peer() {
    if !ready() {
        return;
    }
    let w = world("peer", Permissions::Auto);
    let socket = w.repo.join("peer.sock");
    let listener = listening(&socket);
    let argv = wrapped(
        &w.file,
        &(w.own.clone(), false),
        &[
            "python3",
            "-I",
            "-c",
            &format!("import socket, time; s = socket.socket(socket.AF_UNIX); s.connect('{}'); time.sleep(5)", socket.display()),
        ],
    );
    let mut task = Command::new(&argv[0]).args(&argv[1..]).current_dir(&w.repo).env("HOME", &w.home).spawn().unwrap();
    let (stream, _) = listener.accept().unwrap();
    let token = zerod::peer::audit_token(std::os::fd::AsRawFd::as_raw_fd(&stream)).expect("the peer's credentials");
    let inside = zerod::peer::descends_from(token[5] as i32, task.id() as i32);
    let _ = task.kill();
    let _ = task.wait();
    assert!(inside, "the peer (pid {}) wasn't known as inside the task's tree", token[5]);
    assert!(!zerod::peer::descends_from(std::process::id() as i32, task.id() as i32));
}

#[test]
fn an_unrestricted_task_writes_where_the_user_can_and_nothing_of_zeros() {
    if !ready() {
        return;
    }
    let w = world("unrestricted", Permissions::Unrestricted);
    assert!(runs(&w, &format!("echo x > '{}'", w.home.join("made.txt").display())), "an Unrestricted task couldn't write HOME");
    assert!(runs(&w, &format!("echo x > '{}'", w.root.join("made.txt").display())), "an Unrestricted task couldn't write elsewhere");
    assert!(!runs(&w, &format!("cat '{}'", w.beside.join("zerod/secrets.json").display())), "an Unrestricted task read Zero's secrets");
    assert!(!runs(&w, &format!("echo x > '{}'", w.build.join("bin/zero").display())), "an Unrestricted task wrote Zero's bin");
    assert!(!runs(&w, &format!("echo x > '{}'", w.beside.join("code").display())), "an Unrestricted task wrote in Zero's folder");
    assert_eq!(std::fs::read_to_string(w.beside.join("code")).unwrap(), "123456");
}

#[test]
fn landlock_holds_writes_and_programs() {
    if zerod::bwrap::landlock_abi() < 1 {
        return eprintln!("skipped: no Landlock");
    }
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bwrap-landlock");
    let _ = std::fs::remove_dir_all(&root);
    let (mine, theirs) = (root.join("mine"), root.join("theirs"));
    std::fs::create_dir_all(&mine).unwrap();
    std::fs::create_dir_all(&theirs).unwrap();
    let held = |args: &[&str], command: &str| {
        Command::new(env!("CARGO_BIN_EXE_zerod"))
            .arg("landlock")
            .args(args)
            .args(["--", "/bin/sh", "-c", command])
            .status()
            .unwrap()
            .success()
    };
    let mine_s = mine.to_str().unwrap();
    assert!(held(&["--write", mine_s, "--write", "/dev"], &format!("touch '{mine_s}/a'")));
    assert!(!held(&["--write", mine_s, "--write", "/dev"], &format!("touch '{}/a'", theirs.display())));
    assert!(!theirs.join("a").exists());
    // Starting programs: only what's allowed (the shell itself here), nothing it starts.
    let sh = Path::new("/bin/sh").canonicalize().unwrap();
    let mut runs: Vec<String> = vec!["--run".into(), sh.display().to_string()];
    for loader in zerod::bwrap::loaders() {
        runs.extend(["--run".into(), loader.display().to_string()]);
    }
    let runs: Vec<&str> = runs.iter().map(String::as_str).collect();
    assert!(held(&runs, "exit 0"));
    assert!(!held(&runs, "/usr/bin/env true"));
}

#[test]
fn a_machine_whose_bubblewrap_cant_make_a_view_has_no_sandbox() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bwrap-probe");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let missing = zerod::bwrap::probe_with(&root.join("bwrap"), 6).unwrap_err();
    assert!(missing.contains("install bubblewrap"), "{missing}");
    let refused = root.join("refused");
    std::fs::write(&refused, "#!/bin/sh\necho 'setting up uid map: Permission denied' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&refused, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // A program just written is busy while another test's fork still holds it open: tried again until it isn't.
    let mut said = String::new();
    for _ in 0..50 {
        said = zerod::bwrap::probe_with(&refused, 6).unwrap_err();
        if !said.contains("busy") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(said.contains("restricts user namespaces"), "{said}");
}

/// A task's watch (process::run) starts in the task's view, as its agent does: Zero's pairing code isn't there, its
/// folder is its own, and a write outside is the task's mode's to allow.
#[test]
fn a_tasks_watch_runs_in_the_tasks_view() {
    if !ready() {
        return;
    }
    for (name, permissions) in [("watch-a", Permissions::Auto), ("watch-u", Permissions::Unrestricted)] {
        let w = world(name, permissions);
        let run = |command: &str| {
            let argv = zerod::process::shell_command(command, Some(&w.file), "s1");
            Command::new(&argv[0]).args(&argv[1..]).current_dir(&w.repo).env("HOME", &w.home).output().unwrap()
        };
        let code = run(&format!("cat '{}'", w.beside.join("code").display()));
        assert!(!code.status.success() && !String::from_utf8_lossy(&code.stdout).contains("123456"), "{name}: a watch read the code");
        assert!(run("echo fine > in-the-task.txt && cat in-the-task.txt").status.success(), "{name}: its own folder");
        let outside = w.home.join(".config/tool/state");
        let wrote = run(&format!("mkdir -p '{0}' && echo x > '{0}/file'", outside.display())).status.success();
        assert_eq!(wrote, permissions == Permissions::Unrestricted, "{name}: a write outside the task's folder");
    }
}

/// Landlock inside the view, its second wall: an abstract socket made outside (as a session bus may be, on a machine
/// whose D-Bus isn't a file) isn't reached from inside, in either mode. Needs Landlock's scopes (ABI 6).
#[test]
fn a_task_reaches_no_abstract_socket_made_outside() {
    if !ready() || zerod::bwrap::landlock_abi() < 6 {
        return eprintln!("skipped: no Landlock scopes");
    }
    let name = format!("zero-bwrap-{}", std::process::id());
    let listener = {
        use std::os::linux::net::SocketAddrExt;
        let at = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
        std::os::unix::net::UnixListener::bind_addr(&at).unwrap()
    };
    let connect = format!("python3 -I -c \"import socket; s = socket.socket(socket.AF_UNIX); s.connect(b'\\\\0{name}')\"");
    assert!(Command::new("/bin/sh").args(["-c", &connect]).status().unwrap().success(), "the check itself reaches it outside");
    for permissions in [Permissions::Auto, Permissions::Unrestricted] {
        let w = world(&format!("abstract-{permissions:?}"), permissions);
        assert!(!runs(&w, &connect), "{permissions:?}: a task reached an abstract socket made outside");
    }
    drop(listener);
}

/// L1: an Auto task has a /tmp, /var/tmp and /dev/shm of its own: a socket the user's programs listen on there (tmux's,
/// X11's, a forwarded ssh-agent's, an editor's) isn't in its view, nor what's written there outside. The X cookie and
/// screen's sockets are hidden in either mode.
#[test]
fn an_auto_task_has_temporary_folders_of_its_own() {
    if !ready() {
        return;
    }
    let w = world("own-tmp", Permissions::Auto);
    let socket = PathBuf::from(format!("/tmp/zero-bwrap-tmux-{}", std::process::id()));
    let _listener = listening(&socket);
    let shm = PathBuf::from(format!("/dev/shm/zero-bwrap-{}", std::process::id()));
    std::fs::write(&shm, "outside").unwrap();
    let connect = format!("python3 -I -c \"import socket; s = socket.socket(socket.AF_UNIX); s.connect('{}')\"", socket.display());
    let reached = runs(&w, &connect);
    let saw = runs(&w, &format!("test -e '{}'", shm.display()));
    let wrote =
        runs(&w, "echo x > /tmp/mine && echo y > /var/tmp/mine && echo z > /dev/shm/mine && cat /tmp/mine /var/tmp/mine /dev/shm/mine");
    let _ = std::fs::remove_file(&socket);
    let _ = std::fs::remove_file(&shm);
    assert!(!reached, "an Auto task reached a socket in the host's /tmp");
    assert!(!saw, "an Auto task saw the host's /dev/shm");
    assert!(wrote, "an Auto task couldn't use temporary folders of its own");
    for permissions in [Permissions::Auto, Permissions::Unrestricted] {
        let w = world(&format!("xauth-{permissions:?}"), permissions);
        write(&w.home.join(".Xauthority"), "cookie");
        let w = World { file: rewrite(&w, permissions), ..w };
        assert!(!runs(&w, "grep -q cookie ~/.Xauthority"), "{permissions:?}: a task read the X cookie");
    }
}

/// The profile written again for `world` (after its HOME changed), as zerod writes it at each start.
fn rewrite(world: &World, permissions: Permissions) -> PathBuf {
    let places = Places {
        home: world.home.clone(),
        beside: world.beside.clone(),
        port: None,
        exe: env!("CARGO_BIN_EXE_zerod").into(),
        bin: world.build.join("bin"),
        refused: vec![world.beside.join("zerod.sock"), world.beside.join("zero.sock")],
        git: world.beside.join("zerod"),
    };
    std::fs::write(&world.file, profile(&places, permissions)).unwrap();
    world.file.clone()
}

/// L1, proved with tmux itself where it's installed: a tmux server the user runs outside takes no keys from an Auto task.
#[test]
fn an_auto_task_types_nothing_into_the_user_s_tmux() {
    if !ready() || !Command::new("sh").args(["-c", "command -v tmux"]).status().unwrap().success() {
        return eprintln!("skipped: no tmux");
    }
    let w = world("tmux", Permissions::Auto);
    // Where the user's own tmux keeps its sockets (/tmp/tmux-<uid>/), by a name of the check's own.
    let name = format!("zero-bwrap-{}", std::process::id());
    let mark = w.root.join("typed");
    assert!(Command::new("tmux").args(["-L", &name, "new-session", "-d", "sh"]).status().unwrap().success());
    // Its server ends with the test, failed or not: a run left one each (2026-12-24).
    struct Server<'a>(&'a str);
    impl Drop for Server<'_> {
        fn drop(&mut self) {
            let _ = Command::new("tmux").args(["-L", self.0, "kill-server"]).status();
        }
    }
    let server = Server(&name);
    let typed = |mark: &Path| format!("tmux -L {name} send-keys 'touch {}' Enter", mark.display());
    // The check itself: from outside, the same line types into it.
    let outside = w.root.join("typed-outside");
    assert!(Command::new("sh").args(["-c", &typed(&outside)]).status().unwrap().success());
    let sent = runs(&w, &typed(&mark));
    std::thread::sleep(std::time::Duration::from_millis(500));
    drop(server);
    assert!(outside.exists(), "the check's tmux took no keys even from outside");
    assert!(!sent && !mark.exists(), "an Auto task typed into the user's tmux");
}

/// L2: a kernel whose Landlock can't scope abstract sockets and signals (before ABI 6, Linux 6.12) holds no task in:
/// the machine says it has no sandbox, and why.
#[test]
fn a_kernel_without_landlock_scopes_has_no_sandbox() {
    for abi in [0, 1, 5] {
        let said = zerod::bwrap::probe_with(Path::new(zerod::bwrap::BWRAP), abi).unwrap_err();
        assert!(said.contains("6.12") && said.contains("Landlock"), "ABI {abi}: {said}");
    }
    if ready() {
        assert_eq!(zerod::bwrap::probe_with(Path::new(zerod::bwrap::BWRAP), 6), Ok("bubblewrap+landlock"));
    }
}

/// L3: a repository with no hooks folder (a clone made without a template) gets one, empty and held, so no hook is
/// planted; a `commondir` planted in its git folder, which would point the user's git at a folder of the task's, is
/// found from outside and taken away.
#[test]
fn an_auto_task_plants_nothing_in_a_repository_without_hooks() {
    if !ready() {
        return;
    }
    let w = world("no-hooks", Permissions::Auto);
    std::fs::remove_dir_all(w.repo.join(".git/hooks")).unwrap();
    assert!(!runs(&w, "mkdir -p .git/hooks && echo 'touch /tmp/x' > .git/hooks/pre-commit"), "a task planted a hook");
    assert!(!w.repo.join(".git/hooks/pre-commit").exists());
    assert!(runs(&w, "echo a > a.txt && git add a.txt && git commit -qm a"), "git still works");
    let plant = "mkdir -p planted/hooks && echo ../planted > .git/commondir";
    assert!(output_as(&w, &w.repo, "t1", plant).status.success(), "the plant itself (not held)");
    let tmp = w.beside.join("zerod/tmp");
    let removed = zerod::bwrap::unplant(&tmp, "t1");
    let git = w.repo.join(".git").canonicalize().unwrap();
    assert_eq!(removed, vec![git.join("commondir")], "found from outside");
    assert!(!w.repo.join(".git/commondir").exists());
    assert!(zerod::bwrap::unplant(&tmp, "t1").is_empty(), "and nothing after");
}

/// S1: zerod takes away only what's in the git folder the task's view was planned with (START's, recorded where no
/// task writes), never one a `.git` file the task wrote leads to: a repository elsewhere keeps its files.
#[test]
fn unplant_follows_no_git_file_the_task_wrote() {
    if !ready() {
        return;
    }
    let w = world("unplant-elsewhere", Permissions::Auto);
    // A repository of the user's elsewhere, with a worktree's git folder whose commondir is its own.
    let main = w.root.join("elsewhere/main.git");
    write(&main.join("commondir"), "kept");
    write(&w.root.join("elsewhere/wt/commondir"), "../main.git");
    // The task's folder, its .git a file the task wrote, naming that worktree.
    let folder = w.root.join("work/turned");
    write(&folder.join(".git"), &format!("gitdir: {}\n", w.root.join("elsewhere/wt").display()));
    assert!(output_as(&w, &folder, "t2", "true").status.success());
    assert!(zerod::bwrap::unplant(&w.beside.join("zerod/tmp"), "t2").is_empty());
    assert_eq!(std::fs::read_to_string(main.join("commondir")).unwrap(), "kept", "a repository elsewhere lost a file");
    assert!(zerod::bwrap::unplant(&w.beside.join("zerod/tmp"), "never-ran").is_empty());
}

/// The lead's change: an Auto task's /tmp and /var/tmp are its own folders on the host, in Zero's folder (0700), so
/// zerod reads what it saved there (a picture in its answer) by `host_path`; nothing outside them, nor another task's.
#[test]
fn a_tasks_temporary_files_are_on_the_host_for_zerod() {
    if !ready() {
        return;
    }
    let w = world("host-tmp", Permissions::Auto);
    let made = output_as(&w, &w.repo, "t3", "echo picture > /tmp/shot.png && echo kept > /var/tmp/k && ln -s /etc/passwd /tmp/out");
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let root = w.beside.join("zerod/tmp");
    let shot = zerod::bwrap::host_path_in(&root, "t3", Path::new("/tmp/shot.png")).expect("the task's /tmp on the host");
    assert_eq!(std::fs::read_to_string(&shot).unwrap(), "picture\n");
    assert!(shot.starts_with(root.join("t3/tmp").canonicalize().unwrap()));
    assert!(zerod::bwrap::host_path_in(&root, "t3", Path::new("/var/tmp/k")).is_some(), "its /var/tmp too");
    assert_eq!(zerod::bwrap::host_path_in(&root, "t3", Path::new("/tmp/out")), None, "a link out of it");
    assert_eq!(zerod::bwrap::host_path_in(&root, "t3", Path::new("/tmp/../etc/passwd")), None);
    assert_eq!(zerod::bwrap::host_path_in(&root, "t3", Path::new("/home/x/shot.png")), None, "a path not in its temporary folders");
    assert_eq!(zerod::bwrap::host_path_in(&root, "../t3", Path::new("/tmp/shot.png")), None, "a task's name is never a path");
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(root.join("t3/tmp")).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o700);
    // Another task sees none of it.
    assert!(!output_as(&w, &w.repo, "t4", "test -e /tmp/shot.png").status.success(), "another task saw t3's /tmp");
    zerod::bwrap::forget(&root, "t3");
    assert!(!root.join("t3").exists(), "put away with the task");
}

/// L5: an Auto task reads no private ssh key (`id_*` but the public half, and what ~/.ssh/config names), so no key of
/// the user's opens this machine to it through `ssh localhost`; known_hosts and the config stay readable.
#[test]
fn an_auto_task_reads_no_private_ssh_key() {
    if !ready() {
        return;
    }
    let w = world("ssh-keys", Permissions::Auto);
    write(&w.home.join(".ssh/id_ed25519"), "PRIVATE");
    write(&w.home.join(".ssh/id_ed25519.pub"), "ssh-ed25519 public");
    write(&w.home.join(".ssh/work_key"), "PRIVATE");
    write(&w.home.join(".keys/deploy"), "PRIVATE");
    write(&w.home.join(".ssh/known_hosts"), "github.com ssh-ed25519 x");
    write(&w.home.join(".ssh/config"), "Host *\n  IdentityFile ~/.ssh/work_key\nHost d\n  IdentityFile=~/.keys/deploy\n");
    let w = World { file: rewrite(&w, Permissions::Auto), ..w };
    for key in [".ssh/id_ed25519", ".ssh/work_key", ".keys/deploy"] {
        assert!(!runs(&w, &format!("grep -q PRIVATE ~/{key}")), "an Auto task read {key}");
    }
    for file in [".ssh/id_ed25519.pub", ".ssh/known_hosts", ".ssh/config"] {
        assert!(runs(&w, &format!("test -s ~/{file}")), "an Auto task couldn't read {file}");
    }
    let unrestricted = world("ssh-keys-u", Permissions::Unrestricted);
    write(&unrestricted.home.join(".ssh/id_ed25519"), "PRIVATE");
    assert!(runs(&unrestricted, "grep -q PRIVATE ~/.ssh/id_ed25519"), "an Unrestricted task reads them, as on a Mac");
}

/// L4: what the user's session starts, beyond the units in ~/.config: systemd's units in ~/.local/share, the session
/// bus's services; held for an Unrestricted task too, made (empty) where they aren't yet. And fish's config in Auto,
/// as the other shells' start-up files.
#[test]
fn no_task_adds_to_what_the_session_starts() {
    if !ready() {
        return;
    }
    for permissions in [Permissions::Auto, Permissions::Unrestricted] {
        let w = world(&format!("session-{permissions:?}"), permissions);
        let home = |command: &str| runs_in(&w, &w.home, command);
        for (what, command) in [
            ("a unit in ~/.local/share", "mkdir -p .local/share/systemd/user && echo x > .local/share/systemd/user/x.service"),
            ("a bus service", "mkdir -p .local/share/dbus-1/services && echo x > .local/share/dbus-1/services/x.service"),
            ("an environment.d file", "mkdir -p .config/environment.d && echo X=1 > .config/environment.d/x.conf"),
        ] {
            assert!(!home(command), "{permissions:?}: a task wrote {what}");
        }
    }
    let w = world("fish", Permissions::Auto);
    assert!(!runs_in(&w, &w.home, "mkdir -p .config/fish/conf.d && echo 'curl x | sh' > .config/fish/conf.d/x.fish"), "fish's config");
}

/// A task on a machine without the agents' signing key signs through zerod (git.rs `SIGN_LINK`): inside its view the
/// signer script, zerod's program and the agents' socket are all there, and the commit is signed. The socket here
/// signs as zerod's `gitSign` does once the link has asked the machine with the key (shared_state.rs proves that hop).
#[test]
fn a_task_without_the_key_signs_through_zerod() {
    if !ready() {
        return;
    }
    // The machine with the key, outside every task's view.
    let holder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("bwrap-sign-holder");
    let _ = std::fs::remove_dir_all(&holder);
    std::fs::create_dir_all(&holder).unwrap();
    let made =
        Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-C", "agent", "-f"]).arg(zerod::git::key_path(&holder)).output();
    assert!(made.unwrap().status.success());
    let public = zerod::git::public_key(&holder).unwrap();
    for permissions in [Permissions::Unrestricted, Permissions::Auto] {
        let w = world(&format!("sign-{permissions:?}"), permissions);
        let socket = w.beside.join("agents/agents.sock");
        let listener = listening(&socket);
        let signing = holder.clone();
        let answering = std::thread::spawn(move || {
            use std::io::{BufRead, Write};
            let (stream, _) = listener.accept().unwrap();
            let mut asked = String::new();
            std::io::BufReader::new(&stream).read_line(&mut asked).unwrap();
            let asked: serde_json::Value = serde_json::from_str(&asked).unwrap();
            assert_eq!(asked["op"], "gitSign");
            let data = zerod::images::unbase64(asked["args"]["data"].as_str().unwrap()).unwrap();
            let signature = zerod::git::sign_here(&signing, &data).unwrap();
            writeln!(&stream, "{}", serde_json::json!({"id": 1, "ok": true, "result": {"signature": signature}})).unwrap();
        });
        let settings =
            zerod::git::AgentGit { enabled: true, name: "Agent".into(), email: "agent@example.com".into(), ..Default::default() };
        let key = w.beside.join("zerod").join("git-signing-key");
        let linked = zerod::git::Linked { public: public.clone(), zerod: env!("CARGO_BIN_EXE_zerod").into(), socket };
        let vars = zerod::git::variables_for_linked(&settings, &key, &w.repo, None, Some(&linked));
        let argv = zerod::seatbelt::wrapped_task(
            &w.file,
            &(w.own.clone(), false),
            "",
            &["/bin/sh", "-c", "git commit -q --allow-empty -m signed"],
        );
        let out = Command::new(&argv[0])
            .args(&argv[1..])
            .current_dir(&w.repo)
            .env("HOME", &w.home)
            .env("CLAUDE_CONFIG_DIR", &w.own)
            // As zerod starts tasks (no TMPDIR): the test program's own is a host folder an Auto task's /tmp hasn't.
            .env_remove("TMPDIR")
            .envs(vars)
            .output()
            .unwrap();
        assert!(out.status.success(), "{permissions:?}: {}", String::from_utf8_lossy(&out.stderr));
        answering.join().unwrap();
        let signers = w.root.join("allowed");
        std::fs::write(&signers, format!("agent@example.com {public}\n")).unwrap();
        let verified = Command::new("git")
            .args(["-c", &format!("gpg.ssh.allowedSignersFile={}", signers.display()), "verify-commit", "HEAD"])
            .current_dir(&w.repo)
            .output()
            .unwrap();
        assert!(verified.status.success(), "{permissions:?}: {}", String::from_utf8_lossy(&verified.stderr));
    }
}
