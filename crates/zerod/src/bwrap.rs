//! The standalone's tasks on Linux (build-dev/web/brief-linux-sandbox.md): what seatbelt.rs's profile holds a task to on
//! macOS, here as two walls. bubblewrap gives the task its own view: the root read-only (an Unrestricted task's
//! writable), its folders writable, every Zero folder an empty one but what the task reads of it, its own PID
//! namespace (no other process's arguments or environment), and no /run/user (no systemd --user, no session bus:
//! Linux's launchd and Keychain). Landlock, inside that view, is the second: an Auto task writes nowhere but its
//! folders whatever a mount does, and no task reaches an abstract socket or signals a process outside.
//!
//! Seatbelt names paths, so it refuses what isn't there yet; a mount covers only what is. So the view is planned as
//! the task starts (`plan`): what it must not write is mounted read-only where it is, each folder above it inside a
//! writable one bound onto itself (a mount can't be moved, a folder holding one can), and a name it must not make,
//! not there yet, is made first when it's a folder (empty, as what reads it would have made it), or else has the
//! folder it would be in made read-only with what's in it still writable.
//! ponytail: a file not there yet in the task's repository's git folder isn't held (a `.git/commondir`), nor a `.git`
//! made in a subfolder of the repository, both of which git would follow later: making those folders read-only would
//! stop git itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::Permissions;
use crate::seatbelt::Places;

/// bubblewrap, by its path: never PATH's, which an Unrestricted task writes (~/.local/bin). Ubuntu's AppArmor profile
/// that lets it make namespaces is attached to this path too.
pub const BWRAP: &str = "/usr/bin/bwrap";

/// What a task's view is planned from, written by zerod as the task starts (`profile`) and read by `zerod sandbox`.
#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Profile {
    pub unrestricted: bool,
    /// zerod, which plans the view and applies Landlock inside it.
    pub exe: PathBuf,
    /// Empty in the task's view: Zero's folders and sockets, the secrets of what runs outside every task.
    pub hidden: Vec<PathBuf>,
    /// What the task reads of them.
    pub shown: Vec<PathBuf>,
    /// zerod's git's signing key (and its public half), hooks, credential helper and signer: each shown when the task's
    /// git names that very path.
    pub git: Vec<PathBuf>,
    /// Where an Auto task writes besides its own folders.
    pub writable: Vec<PathBuf>,
    /// What no task writes, moves or makes.
    pub denied: Vec<PathBuf>,
    /// Those of them that are folders: one not there yet is made empty, which changes nothing for what reads it.
    pub folders: Vec<PathBuf>,
    /// Folders no task moves away.
    pub held: Vec<PathBuf>,
    /// The session's folders (/run/user/<uid>, XDG_RUNTIME_DIR): hidden, but for the user's ssh-agent in them.
    pub runtime: Vec<PathBuf>,
    /// Temporary folders of the task's own, empty at its start (an Auto task's /tmp, /var/tmp, /dev/shm): what the
    /// user's programs listen on there (tmux, X11, a forwarded ssh-agent, an editor's server) isn't in its view.
    pub own_temporary: Vec<PathBuf>,
    /// The user's ~/.claude, and ~/.claude.json, which a task writes only when ~/.claude is its own.
    pub claude: PathBuf,
    pub claude_json: PathBuf,
    /// The Codex accounts' homes, and what Codex loads from one, which no task in it writes.
    pub codex_homes: PathBuf,
    pub codex_loads: Vec<String>,
    /// Where each task's temporary folders are kept on the host (`temporary`), in Zero's folder: no task sees another's.
    pub tmp_root: PathBuf,
}

/// What START gives `zerod sandbox`, in this order, after the profile's file.
#[derive(Default, Debug)]
pub struct Params {
    /// The task, as zerod names it (`seatbelt::wrapped_task`): empty for a run that is no task's.
    pub task: String,
    pub cwd: PathBuf,
    pub git: PathBuf,
    pub own: PathBuf,
    pub key: PathBuf,
    pub hooks: PathBuf,
    pub helper: PathBuf,
    pub signer: PathBuf,
    pub repo: PathBuf,
    pub dot: PathBuf,
    pub here: PathBuf,
    pub treehooks: PathBuf,
    pub worktree: PathBuf,
}

const PARAMS: usize = 13;

impl Params {
    /// START's values: first the Keychain's (which Linux has no use for: the session bus is never in the view) with the
    /// task after a colon, then the paths.
    fn from(values: &[String]) -> Params {
        let at = |i: usize| PathBuf::from(&values[i]);
        let task = values[0].split_once(':').map(|(_, task)| task).unwrap_or_default();
        Params {
            task: Some(task).filter(|t| is_task(t)).unwrap_or_default().to_string(),
            cwd: at(1),
            git: at(2),
            own: at(3),
            key: at(4),
            hooks: at(5),
            helper: at(6),
            signer: at(7),
            repo: at(8),
            dot: at(9),
            here: at(10),
            treehooks: at(11),
            worktree: at(12),
        }
    }
}

/// Whether `id` can name a task's folder: letters, digits, dashes and underscores, never a path.
fn is_task(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A task's own temporary folders on the host, in `root` (Profile::tmp_root): its /tmp and its /var/tmp, bound in
/// (zerod reads what the task saved there: `host_path`), and the record of the repository its view was planned with.
pub fn temporary(root: &Path, task: &str) -> Option<PathBuf> {
    is_task(task).then(|| root.join(task))
}

/// Where a task's own temporary folders are kept: in zerod's folder, beside its accounts' homes.
pub fn tmp_root() -> Option<PathBuf> {
    Some(crate::own::agent_env_file()?.parent()?.join("zerod/tmp"))
}

/// The host's file for `path` as task `task` named it (a picture in its answer, an attachment): one in its own /tmp or
/// /var/tmp, its real path inside that folder (no link out of it), where zerod reads it. None for any other path.
pub fn host_path(task: &str, path: &Path) -> Option<PathBuf> {
    host_path_in(&tmp_root()?, task, path)
}

/// `host_path`, with the tasks' temporary folders in `root`.
pub fn host_path_in(root: &Path, task: &str, path: &Path) -> Option<PathBuf> {
    let folder = temporary(root, task)?;
    let (inside, rest) =
        [("tmp", "/tmp"), ("var-tmp", "/var/tmp")].iter().find_map(|(name, at)| Some((folder.join(name), path.strip_prefix(at).ok()?)))?;
    let real = inside.join(rest).canonicalize().ok()?;
    real.starts_with(inside.canonicalize().ok()?).then_some(real)
}

/// A task's temporary folders taken away with it (when it's put away).
pub fn forget(root: &Path, task: &str) {
    if let Some(folder) = temporary(root, task) {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// The user's private ssh keys: each `id_*` in ~/.ssh but a public half, and each file ~/.ssh/config names in an
/// IdentityFile (~/, %d and absolute paths, and relative ones, as in ~/.ssh). known_hosts and the config stay readable.
/// ponytail: a config's Include, and keys named only on a command line, aren't followed.
fn private_keys(home: &Path) -> Vec<PathBuf> {
    let ssh = home.join(".ssh");
    let mut keys: Vec<PathBuf> = std::fs::read_dir(&ssh)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("id_")) && p.extension().is_none_or(|e| e != "pub"))
        .collect();
    let config = std::fs::read_to_string(ssh.join("config")).unwrap_or_default();
    for line in config.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once(|c: char| c.is_whitespace() || c == '=') else { continue };
        if !key.eq_ignore_ascii_case("IdentityFile") {
            continue;
        }
        let value = value.trim_start_matches(|c: char| c.is_whitespace() || c == '=').trim_matches('"');
        let path = match value.strip_prefix("~/").or_else(|| value.strip_prefix("%d/")) {
            Some(rest) => home.join(rest),
            None if value.starts_with('/') => PathBuf::from(value),
            None => ssh.join(value),
        };
        keys.push(path);
    }
    keys
}

/// The shell start-up files of the shells Linux has, which run later outside every task.
const START_UP: [&str; 10] =
    [".zshenv", ".zprofile", ".zshrc", ".zlogin", ".zlogout", ".bashrc", ".bash_profile", ".bash_login", ".bash_logout", ".profile"];

/// The profile's file for a task with `permissions`: a line of shell that hands the file to zerod (START runs it), then
/// what zerod plans the view from.
pub fn profile(places: &Places, permissions: Permissions) -> String {
    let home = &places.home;
    let at = |rest: &str| home.join(rest);
    let install = places.exe.parent().unwrap_or(Path::new("/")).to_path_buf();
    let uploads = crate::device_ops::uploads(&places.beside);
    let every_zeros =
        if uploads.starts_with(&places.beside) { uploads.clone() } else { uploads.ancestors().nth(2).unwrap_or(&uploads).to_path_buf() };
    // Every ~/.zero* (every build's, copies of them) and this standalone's.
    let mut hidden: Vec<PathBuf> = std::fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(".zero"))
        .map(|entry| entry.path())
        .collect();
    hidden.push(places.beside.clone());
    hidden.extend(places.refused.iter().cloned());
    // What runs outside every task for whoever reads it: OpenCode's services' passwords and sockets, the user's Codex's
    // sign-in and sockets, and the user's keyrings and session (systemd --user, D-Bus: Linux's launchd and Keychain).
    let config = crate::seatbelt::opencode_folders(home, &[("XDG_CONFIG_HOME", ".config")]);
    let state = crate::seatbelt::opencode_folders(home, &[("XDG_STATE_HOME", ".local/state")]);
    for folder in config.iter().chain(&state) {
        hidden.push(Path::new(folder).join("service.json"));
    }
    hidden.extend(state.iter().map(|folder| Path::new(folder).join("pty")));
    let codex = crate::seatbelt::codex_folders(home);
    for folder in &codex {
        hidden.extend([Path::new(folder).join("auth.json"), Path::new(folder).join("ipc")]);
    }
    let temporary = std::fs::read_dir("/tmp").into_iter().flatten().flatten().map(|entry| entry.path());
    hidden.extend(temporary.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("opencode-pty-"))));
    hidden.push("/tmp/codex-browser-use".into());
    hidden.push(at(".local/share/keyrings"));
    // The system's logs: the user's journal (and syslog, for the adm group) has zerod's output, a pairing code in it
    // (`zerod serve` prints it as it starts), which would pair a browser of the task's own with the web port.
    hidden.extend(["/var/log", "/run/log"].map(PathBuf::from));
    // The X server's cookie (a client with it types into the user's windows) and screen's sockets.
    hidden.push(at(".Xauthority"));
    hidden.extend(std::env::var_os("XAUTHORITY").map(PathBuf::from).filter(|p| p.is_absolute()));
    hidden.push("/run/screen".into());
    if permissions == Permissions::Auto {
        // The user's private ssh keys: with one that opens this machine (an sshd on it, the key in authorized_keys),
        // `ssh localhost` would be a shell outside. Git over ssh goes through the user's ssh-agent instead.
        hidden.extend(private_keys(home));
        // Docker's socket (its group is root through it) and the system bus: an Auto task needs neither.
        hidden.extend(["/run/docker.sock", "/var/run/docker.sock", "/run/dbus/system_bus_socket"].map(PathBuf::from));
    }
    // Safety: getuid can't fail.
    let uid = unsafe { libc::getuid() };
    let mut runtime = vec![PathBuf::from(format!("/run/user/{uid}"))];
    runtime.extend(std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()));
    hidden.extend(runtime.iter().cloned());
    let beside = |name: &str| places.beside.join(name);
    let mut shown =
        vec![beside("agent-env.sh"), beside("plugin"), beside("no-zero"), beside("sealed"), beside("uploads"), beside("agents")];
    // The agents' sockets' folder (main.rs), and the user's ssh-agent where the session's folder has it.
    shown.extend(crate::own::sockets().iter().filter_map(|(_, socket)| Path::new(socket).parent().map(Path::to_path_buf)));
    shown.retain(|p| !places.refused.iter().any(|r| p == r || r.starts_with(p)));
    let git = ["git-signing-key", "git-signing-key.pub", "git-hooks", "git-credential", "git-sign"].map(|n| places.git.join(n)).to_vec();
    let opencode_later = crate::seatbelt::opencode_folders(
        home,
        &[("XDG_CONFIG_HOME", ".config"), ("XDG_DATA_HOME", ".local/share"), ("XDG_CACHE_HOME", ".cache")],
    );
    let cache = crate::seatbelt::opencode_folders(home, &[("XDG_CACHE_HOME", ".cache")]);
    // Zero's own: its program, its `bin`, its page and launcher, the uploads every task reads; and what systemd starts
    // outside every task (the user's units, the desktop's autostart, their environment).
    let mut denied = vec![places.exe.clone(), places.bin.clone(), install.join("web"), install.join("launch"), every_zeros.clone()];
    // And zerod's own unit's environment (scripts/install-zerod.sh), its flags: install-zerod.sh makes it, so it's
    // there to be held for an Unrestricted task too.
    // What the user's session starts (systemd's units in either place, the desktop's autostart, the session bus's
    // services, their environment), held in either mode and made (empty) where it isn't yet.
    let session =
        [".config/systemd/user", ".local/share/systemd/user", ".config/autostart", ".local/share/dbus-1/services", ".config/environment.d"];
    denied.extend(session.iter().map(|rest| at(rest)));
    denied.push(at(".config/zerod.env"));
    let mut folders: Vec<PathBuf> = session.iter().map(|rest| at(rest)).collect();
    let mut writable = vec![];
    if permissions == Permissions::Auto {
        // What runs later outside, or holds the user's keys and git config, even for a task started in HOME: shell
        // start-up files, ~/.local/bin, ~/.ssh, git's config, what the user's own Claude sessions run or follow, and
        // what the user's OpenCode and Codex load.
        denied.extend(START_UP.iter().map(|name| at(name)));
        // fish's, a login shell on many Linux machines: its config, conf.d and functions.
        denied.extend([at(".local/bin"), at(".ssh"), at(".gitconfig"), at(".config/git"), at(".config/fish")]);
        let claude_settings = std::fs::read_dir(at(".claude")).into_iter().flatten().flatten().map(|e| e.path());
        denied.extend(claude_settings.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("settings"))));
        for name in ["settings.json", "settings.local.json", "hooks", "plugins", "skills", "commands", "CLAUDE.md", "agents"] {
            denied.push(at(".claude").join(name));
        }
        denied.extend(opencode_later.iter().map(PathBuf::from));
        denied.push(at(".opencode"));
        denied.extend(cache.iter().map(|folder| Path::new(folder).join("bin")));
        denied.extend(codex.iter().map(PathBuf::from));
        folders.extend([at(".local/bin"), at(".ssh"), at(".config/git"), at(".config/fish"), at(".opencode")]);
        folders.extend(["hooks", "plugins", "skills", "commands", "agents"].map(|n| at(".claude").join(n)));
        folders.extend(opencode_later.iter().map(PathBuf::from).chain(codex.iter().map(PathBuf::from)));
        folders.extend(cache.iter().map(|folder| Path::new(folder).join("bin")));
        // The toolchains' caches (never their bin or toolchain folders: those run later outside).
        writable.extend(
            [".claude", ".cargo/registry", ".cargo/git", ".cargo/.package-cache", ".cargo/.global-cache", ".bun/install/cache"]
                .iter()
                .chain(&[".npm", ".cache", ".bundle", ".gradle/caches", ".m2/repository", ".config/.wrangler"])
                .map(|rest| at(rest)),
        );
    }
    // The standalone's folder, its program's and the uploads', and every folder they're in, stay where they are.
    let held = [install.as_path(), places.beside.as_path(), every_zeros.as_path()]
        .iter()
        .flat_map(|folder| folder.ancestors().map(Path::to_path_buf).collect::<Vec<_>>())
        .filter(|folder| folder.parent().is_some())
        .collect();
    let profile = Profile {
        unrestricted: permissions != Permissions::Auto,
        exe: places.exe.clone(),
        hidden,
        shown,
        git,
        writable,
        denied,
        folders,
        held,
        runtime,
        own_temporary: if permissions == Permissions::Auto { ["/tmp", "/var/tmp", "/dev/shm"].map(PathBuf::from).to_vec() } else { vec![] },
        claude: at(".claude"),
        claude_json: at(".claude.json"),
        codex_homes: places.beside.join("zerod/codex-homes"),
        codex_loads: crate::signins::CODEX_LOADS.iter().map(|s| s.to_string()).collect(),
        tmp_root: places.beside.join("zerod/tmp"),
    };
    format!("exec {} sandbox \"$0\" \"$@\"\n{}\n", crate::own::quoted(&places.exe), serde_json::to_string(&profile).unwrap_or_default())
}

/// `path` with the folders it's in as the kernel names them, its own name as given: a link there is the name a task
/// would replace, its target another path.
fn named(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => PathBuf::from(crate::seatbelt::resolved(parent)).join(name),
        _ => path.to_path_buf(),
    }
}

/// A path START gave, or none (its `/dev/null` and `/dev/null/none` for what isn't there).
fn given(path: &Path) -> Option<PathBuf> {
    (path.is_absolute() && !path.starts_with("/dev/null")).then(|| PathBuf::from(crate::seatbelt::resolved(path)))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mount {
    ReadOnly,
    Writable,
    Empty,
    /// An empty folder of the task's own, writable.
    Own,
}

/// The view's mounts for a task (bubblewrap's arguments, the root and /dev, /proc first) and the folders Landlock lets an
/// Auto task write in.
pub fn plan(profile: &Profile, at: &Params) -> (Vec<String>, Vec<PathBuf>) {
    let mut mounts: BTreeMap<PathBuf, Mount> = BTreeMap::new();
    let exists = |p: &Path| p.symlink_metadata().is_ok();
    let own = given(&at.own);
    let claude = PathBuf::from(crate::seatbelt::resolved(&profile.claude));
    let own_claude = own.as_ref() == Some(&claude);
    let roots: Vec<PathBuf> = if profile.unrestricted {
        vec![PathBuf::from("/")]
    } else {
        let mut roots: Vec<PathBuf> = profile.writable.iter().map(|w| named(w)).collect();
        roots.extend([&at.cwd, &at.git].into_iter().filter_map(|p| given(p)).chain(own.clone()));
        if own_claude {
            roots.push(named(&profile.claude_json));
        }
        roots.retain(|root| exists(root));
        roots
    };
    for root in &roots {
        mounts.insert(root.clone(), Mount::Writable);
    }
    // Its repository's git folders and its own: never made read-only to hold a name not there yet (the module's
    // ponytail). Its folder may be: a task started in HOME makes nothing new at its top.
    let repo = given(&at.repo);
    let work: Vec<PathBuf> = [&at.repo, &at.worktree]
        .into_iter()
        .filter_map(|p| given(p))
        .chain(given(&at.git).filter(|_| repo.is_some()))
        .chain(own.clone().filter(|_| !own_claude))
        .collect();
    let mut folders: Vec<PathBuf> = profile.folders.iter().map(|f| named(f)).collect();
    let inside = |path: &Path| roots.iter().filter(|root| path.starts_with(root)).max_by_key(|root| root.components().count()).cloned();
    // Each folder between `root` and `path` bound onto itself: a mount can't be moved, a folder holding one can.
    let hold = |mounts: &mut BTreeMap<PathBuf, Mount>, root: &Path, path: &Path| {
        for folder in path.ancestors().skip(1).take_while(|a| a.starts_with(root) && *a != root) {
            mounts.entry(folder.to_path_buf()).or_insert(Mount::Writable);
        }
    };
    let mut denied: Vec<PathBuf> = profile.denied.iter().map(|d| named(d)).collect();
    if !profile.unrestricted {
        if !own_claude {
            denied.push(named(&profile.claude_json));
        }
        // What git runs from the repository the task started in, and what points it elsewhere.
        if let Some(repo) = &repo {
            denied.extend(["config", "config.worktree", "commondir", "hooks"].map(|n| repo.join(n)));
            folders.push(repo.join("hooks"));
        }
        if let Some(tree) = given(&at.worktree) {
            denied.extend(["commondir", "config.worktree"].map(|n| tree.join(n)));
        }
        denied.extend(given(&at.treehooks));
        folders.extend(given(&at.treehooks));
        // What Codex loads from an account's home, linked to the user's (signins.rs).
        if let Some(own) = own.as_ref().filter(|o| o.starts_with(crate::seatbelt::resolved(&profile.codex_homes))) {
            denied.extend(profile.codex_loads.iter().map(|name| own.join(name)));
        }
    }
    for path in &denied {
        let Some(root) = inside(path) else { continue };
        // A link is the name a task would replace: what it names is held too, and the folder it's in.
        let link = path.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
        if link
            && let Ok(target) = path.canonicalize()
            && let Some(root) = inside(&target)
        {
            mounts.insert(target.clone(), Mount::ReadOnly);
            hold(&mut mounts, &root, &target);
        }
        // A folder not there yet: made, empty, as what reads it would make it.
        if !exists(path) && folders.contains(path) {
            use std::os::unix::fs::DirBuilderExt;
            let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path);
        }
        if exists(path) && !link {
            mounts.insert(path.clone(), Mount::ReadOnly);
            hold(&mut mounts, &root, path);
        } else if !profile.unrestricted {
            let Some(folder) = path.ancestors().skip(1).find(|a| exists(a)).map(Path::to_path_buf) else { continue };
            if !folder.starts_with(&root) || work.contains(&folder) {
                continue;
            }
            mounts.insert(folder.clone(), Mount::ReadOnly);
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                if !entry.file_type().is_ok_and(|t| t.is_symlink()) {
                    mounts.entry(entry.path()).or_insert(Mount::Writable);
                }
            }
            hold(&mut mounts, &root, &folder);
        }
    }
    // Folders no task moves: zerod's, and the repository's git folder, its .git and its worktree's.
    let mut held: Vec<PathBuf> = profile.held.iter().map(|h| named(h)).collect();
    if !profile.unrestricted {
        held.extend([&at.repo, &at.dot, &at.here, &at.worktree].into_iter().filter_map(|p| given(p)));
    }
    for folder in held.iter().filter(|f| exists(f)) {
        if let Some(root) = inside(folder) {
            mounts.entry(folder.clone()).or_insert(Mount::Writable);
            hold(&mut mounts, &root, folder);
        }
    }
    // Hidden, whatever the task's folders: nothing planned inside them stays.
    let hidden: Vec<PathBuf> = profile.hidden.iter().map(|h| named(h)).filter(|h| exists(h)).collect();
    for folder in &hidden {
        mounts.retain(|path, _| !path.starts_with(folder));
        mounts.insert(folder.clone(), Mount::Empty);
    }
    let in_hidden = |p: &Path| hidden.iter().any(|h| p.starts_with(h) && p != h);
    let mut shown: Vec<PathBuf> = profile.shown.iter().map(|s| named(s)).collect();
    // The user's ssh-agent, as their login shell gave it, when it's in the session's folder (hidden): never anything
    // else that variable names, which the shell set-up has the last word on.
    let runtime: Vec<PathBuf> = profile.runtime.iter().map(|r| named(r)).collect();
    let agent = std::env::var_os("SSH_AUTH_SOCK").map(|s| named(Path::new(&s)));
    shown.extend(agent.filter(|a| runtime.iter().any(|r| a.starts_with(r) && a != r)));
    let params = [&at.key, &at.key, &at.hooks, &at.helper, &at.signer];
    for (file, param) in profile.git.iter().zip(params) {
        if given(param).is_some_and(|p| p.as_os_str() == crate::seatbelt::resolved(file).as_str()) {
            shown.push(named(file));
        }
    }
    for path in shown.iter().filter(|p| exists(p) && in_hidden(p)) {
        mounts.insert(path.clone(), Mount::ReadOnly);
    }
    if let Some(own) = own.as_ref().filter(|o| in_hidden(o) && exists(o)) {
        mounts.insert(own.clone(), Mount::Writable);
    }
    let root = mounts.remove(Path::new("/"));
    mounts.retain(|path, _| !path.starts_with("/dev") && !path.starts_with("/proc"));
    // Emptied before anything is bound in them (a task's folder in /tmp is bound after, from the host's).
    let mut sources: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    let task = temporary(&profile.tmp_root, &at.task);
    for folder in profile.own_temporary.iter().filter(|f| !f.starts_with("/dev")) {
        mounts.insert(folder.clone(), Mount::Own);
        // Kept on the host for a task's run (zerod reads them): /tmp as tmp, /var/tmp as var-tmp.
        let name = folder.to_string_lossy().trim_start_matches('/').replace('/', "-");
        if let Some(source) = task.as_ref().map(|t| t.join(name)).filter(|s| s.is_dir()) {
            sources.insert(folder.clone(), source);
        }
    }
    // --die-with-parent: bwrap's parent is `zerod sandbox`, which stays as its supervisor (`supervise`), never a thread of
    // zerod's, whose graceful restart (an exec) ends every thread but one and killed every held agent it handed over
    // (2026-12-24). Without it, a stop ended the outer bwrap and left the view, in a session of its own, running
    // (2026-12-25): its first process, which holds the pid namespace, dies with the outer, and the kernel ends the rest.
    let mut args: Vec<String> = ["--die-with-parent", "--new-session", "--unshare-pid"].map(String::from).to_vec();
    let top = if root == Some(Mount::Writable) { "--bind" } else { "--ro-bind" };
    args.extend([top, "/", "/", "--dev", "/dev", "--proc", "/proc"].map(String::from));
    for folder in profile.own_temporary.iter().filter(|f| f.starts_with("/dev")) {
        args.extend(["--tmpfs".into(), folder.to_string_lossy().into_owned()]);
    }
    let mut ordered: Vec<(&PathBuf, &Mount)> = mounts.iter().collect();
    ordered.sort_by_key(|(path, _)| (path.components().count(), path.to_path_buf()));
    for (path, mount) in ordered {
        if let (Mount::Own, Some(source)) = (mount, sources.get(path)) {
            args.extend(["--bind".into(), source.to_string_lossy().into_owned(), path.to_string_lossy().into_owned()]);
            continue;
        }
        let path = path.to_string_lossy().into_owned();
        let [flag, source] = match mount {
            Mount::ReadOnly => ["--ro-bind-try", path.as_str()],
            Mount::Writable => ["--bind-try", path.as_str()],
            Mount::Empty | Mount::Own if Path::new(&path).is_dir() => ["--tmpfs", ""],
            Mount::Own => continue,
            Mount::Empty => ["--ro-bind-try", "/dev/null"],
        };
        args.push(flag.into());
        if !source.is_empty() {
            args.push(source.into());
        }
        args.push(path.clone());
    }
    // Then Zero's folders read-only too, now that what's shown in them is mounted.
    for folder in hidden.iter().filter(|h| h.is_dir()) {
        args.extend(["--remount-ro".into(), folder.to_string_lossy().into_owned()]);
    }
    let writes = match profile.unrestricted {
        true => vec![],
        false => roots.into_iter().chain([PathBuf::from("/dev")]).chain(profile.own_temporary.iter().cloned()).collect(),
    };
    (args, writes)
}

/// `zerod sandbox <profile> <START's values> <command…>`: the command started in the task's view, Landlock applied
/// inside it. Never returns: it becomes bubblewrap, or ends saying why not (78, as every refusal).
pub fn sandbox(args: Vec<String>) -> ! {
    let refuse = |why: String| -> ! {
        eprintln!("zerod: {why}");
        std::process::exit(78)
    };
    if args.len() < 1 + PARAMS + 1 {
        refuse("usage: zerod sandbox <profile> <values…> <command…>".into())
    }
    let text = std::fs::read_to_string(&args[0]).unwrap_or_else(|e| refuse(format!("couldn't read the task's profile: {e}")));
    let json = text.split_once('\n').map(|(_, rest)| rest).unwrap_or_default();
    let profile: Profile = serde_json::from_str(json).unwrap_or_else(|e| refuse(format!("the task's profile isn't one: {e}")));
    let params = Params::from(&args[1..=PARAMS]);
    // The task's own temporary folders, made before its view is planned, and the repository the view is planned with,
    // which zerod alone reads (`unplant`).
    if let Some(folder) = temporary(&profile.tmp_root, &params.task) {
        use std::os::unix::fs::DirBuilderExt;
        let made = |path: &Path| std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path);
        let kept = ["tmp", "var-tmp"].iter().try_for_each(|name| made(&folder.join(name)));
        kept.unwrap_or_else(|e| refuse(format!("couldn't make the task's temporary folders in {}: {e}", folder.display())));
        let repo = given(&params.repo).map(|r| r.to_string_lossy().into_owned()).unwrap_or_default();
        let _ = std::fs::write(folder.join("repo"), repo);
    }
    let (mut view, writes) = plan(&profile, &params);
    view.push("--".into());
    // Always under Landlock's scope (abstract sockets, signals), and an Auto task's writes too: a kernel that can't is
    // refused there (`restrict`), never run with the view alone.
    view.extend([profile.exe.to_string_lossy().into_owned(), "landlock".into()]);
    for folder in &writes {
        view.extend(["--write".into(), folder.to_string_lossy().into_owned()]);
    }
    view.extend(["--scoped".into(), "--".into()]);
    view.extend(args[1 + PARAMS..].iter().cloned());
    supervise(BWRAP, &view)
}

/// bubblewrap started as this process's child, which this process waits for and exits as: bwrap dies with its parent
/// (--die-with-parent), and its view with it, whatever ends this process or bwrap (a stop's SIGKILL to the group, the
/// CLI exiting with its commands still running, an OOM kill). Started and waited for on the main thread, which lives
/// until the exit: the parent bwrap watches is that thread.
// ponytail: one idle `zerod sandbox` per view (a few MB); bwrap's own --json-status-fd if that ever counts.
#[cfg(unix)]
fn supervise(program: &str, args: &[String]) -> ! {
    use std::os::unix::process::ExitStatusExt;
    let status = std::process::Command::new(program).args(args).status();
    match status {
        Ok(status) => std::process::exit(status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0))),
        Err(error) => {
            eprintln!("zerod: couldn't start {program}: {error}");
            std::process::exit(78)
        }
    }
}

#[cfg(not(unix))]
fn supervise(program: &str, args: &[String]) -> ! {
    exec(program, args)
}

#[cfg(unix)]
fn exec(program: &str, args: &[String]) -> ! {
    use std::os::unix::process::CommandExt;
    let error = std::process::Command::new(program).args(args).exec();
    eprintln!("zerod: couldn't start {program}: {error}");
    std::process::exit(78)
}

#[cfg(not(unix))]
fn exec(program: &str, _: &[String]) -> ! {
    eprintln!("zerod: {program} runs on Linux only");
    std::process::exit(78)
}

/// The Landlock ABI this kernel has: 0 where it has none (or isn't Linux).
pub fn landlock_abi() -> i64 {
    #[cfg(target_os = "linux")]
    {
        // LANDLOCK_CREATE_RULESET_VERSION: the version, no ruleset.
        let abi = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, std::ptr::null::<u8>(), 0usize, 1u32) };
        abi.max(0)
    }
    #[cfg(not(target_os = "linux"))]
    0
}

/// `zerod landlock [--write PATH]… [--run PATH]… [--scoped] -- <command…>`: the command started under Landlock, writing
/// only beneath each `--write` (when one is given), starting only programs beneath each `--run` (when one is given),
/// and, `--scoped`, reaching no abstract socket nor signalling any process made outside. Refused (78), never run
/// plain, when the kernel can't.
pub fn landlock(args: Vec<String>) -> ! {
    let refuse = |why: String| -> ! {
        eprintln!("zerod: {why}");
        std::process::exit(78)
    };
    let (mut writes, mut runs, mut scoped) = (vec![], vec![], false);
    let mut rest = args.into_iter();
    loop {
        match rest.next().as_deref() {
            Some("--write") => writes.extend(rest.next()),
            Some("--run") => runs.extend(rest.next()),
            Some("--scoped") => scoped = true,
            Some("--") => break,
            _ => refuse("usage: zerod landlock [--write PATH]… [--run PATH]… [--scoped] -- <command…>".into()),
        }
    }
    let command: Vec<String> = rest.collect();
    if command.is_empty() {
        refuse("zerod landlock: no command".into())
    }
    if let Err(why) = restrict(&writes, &runs, scoped) {
        refuse(format!("couldn't hold the command in (Landlock): {why}"))
    }
    exec(&command[0], &command[1..])
}

#[cfg(target_os = "linux")]
fn restrict(writes: &[String], runs: &[String], scoped: bool) -> Result<(), String> {
    const EXECUTE: u64 = 1 << 0;
    const WRITE_FILE: u64 = 1 << 1;
    const READ_FILE: u64 = 1 << 2;
    // Remove dir and file, make char, dir, reg, sock, fifo, block, sym.
    const MAKE_AND_REMOVE: u64 = 0b1_1111_1111 << 4;
    const REFER: u64 = 1 << 13;
    const TRUNCATE: u64 = 1 << 14;
    const ABSTRACT_UNIX_SOCKET: u64 = 1 << 0;
    const SIGNAL: u64 = 1 << 1;
    #[repr(C)]
    struct Ruleset {
        fs: u64,
        net: u64,
        scoped: u64,
    }
    #[repr(C, packed)]
    struct Beneath {
        allowed: u64,
        parent: i32,
    }
    let abi = landlock_abi();
    let mut write = WRITE_FILE | MAKE_AND_REMOVE;
    if abi >= 2 {
        write |= REFER;
    }
    if abi >= 3 {
        write |= TRUNCATE;
    }
    let fs = if writes.is_empty() { 0 } else { write } | if runs.is_empty() { 0 } else { EXECUTE };
    let scopes = if scoped { ABSTRACT_UNIX_SOCKET | SIGNAL } else { 0 };
    if abi < 1 || (scoped && abi < 6) {
        return Err(format!("this kernel's Landlock (ABI {abi}) can't"));
    }
    let ruleset = Ruleset { fs, net: 0, scoped: scopes };
    // The struct's size by the ABI: the kernel refuses a field it doesn't know.
    let size = if abi >= 6 {
        24
    } else if abi >= 4 {
        16
    } else {
        8
    };
    let fd = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, &raw const ruleset, size as usize, 0u32) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let fd = fd as i32;
    let add = |path: &str, allowed: u64| -> Result<(), String> {
        let Ok(file) = std::fs::File::open(path).or_else(|_| {
            std::os::unix::fs::OpenOptionsExt::custom_flags(&mut std::fs::OpenOptions::new(), libc::O_PATH).read(true).open(path)
        }) else {
            // Not there: nothing beneath it to allow.
            return Ok(());
        };
        // A file takes only the rights a file has.
        let allowed =
            if file.metadata().is_ok_and(|m| m.is_dir()) { allowed } else { allowed & (EXECUTE | WRITE_FILE | READ_FILE | TRUNCATE) };
        let rule = Beneath { allowed, parent: std::os::fd::AsRawFd::as_raw_fd(&file) };
        // LANDLOCK_RULE_PATH_BENEATH.
        let added = unsafe { libc::syscall(libc::SYS_landlock_add_rule, fd, 1u32, &raw const rule, 0u32) };
        if added < 0 { Err(format!("{path}: {}", std::io::Error::last_os_error())) } else { Ok(()) }
    };
    let result = (|| {
        for path in writes {
            add(path, write)?;
        }
        for path in runs {
            add(path, EXECUTE)?;
        }
        if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0
            || unsafe { libc::syscall(libc::SYS_landlock_restrict_self, fd, 0u32) } != 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    })();
    unsafe { libc::close(fd) };
    result
}

#[cfg(not(target_os = "linux"))]
fn restrict(_: &[String], _: &[String], _: bool) -> Result<(), String> {
    Err("Landlock is Linux's".into())
}

/// The dynamic loaders a program may name: started by the kernel with the program, so a wall on what starts must let
/// them (by their real paths).
pub fn loaders() -> Vec<PathBuf> {
    [
        "/lib64/ld-linux-x86-64.so.2",
        "/lib/ld-linux-aarch64.so.1",
        "/lib/ld-linux-armhf.so.3",
        "/lib/ld-musl-x86_64.so.1",
        "/lib/ld-musl-aarch64.so.1",
    ]
    .iter()
    .filter_map(|p| Path::new(p).canonicalize().ok())
    .collect()
}

/// What holds this machine's tasks in, asked once (`kind`): bubblewrap where it starts a view as a task gets one, and
/// Landlock with its scopes (`abi`, the kernel's: 6, Linux 6.12, and later), without which a task reaches every abstract
/// socket (X11's, a session bus's); otherwise none, and why.
pub fn probe_with(bwrap: &Path, abi: i64) -> Result<&'static str, String> {
    if abi < 6 {
        return Err(format!(
            "this kernel's Landlock (ABI {abi}) can't keep a task from abstract sockets and other processes' signals: \
             it needs Linux 6.12 or later"
        ));
    }
    if !bwrap.is_file() {
        return Err(format!("{} isn't there: install bubblewrap (the distribution's package)", bwrap.display()));
    }
    let tried = std::process::Command::new(bwrap)
        .args([
            "--die-with-parent",
            "--new-session",
            "--unshare-pid",
            "--ro-bind",
            "/",
            "/",
            "--dev",
            "/dev",
            "--proc",
            "/proc",
            "--",
            "/bin/true",
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{} didn't start: {e}", bwrap.display()))?;
    if !tried.status.success() {
        let said = String::from_utf8_lossy(&tried.stderr).trim().to_string();
        return Err(format!(
            "{} can't make a task's namespaces ({said}): this machine restricts user namespaces. Allow bubblewrap (Ubuntu: \
             its AppArmor profile bwrap-userns-restrict, in the apparmor package)",
            bwrap.display()
        ));
    }
    Ok("bubblewrap+landlock")
}

/// Files a task may have planted in its repository's git folder that no mount could hold (bwrap.rs's ponytail), taken
/// away from outside, before a task starts and as each turn ends: a `commondir` in the repository's own git folder
/// (git keeps one only in a worktree's), which would point the user's git at a folder of the task's with its hooks and
/// config. Only in the git folder its view was last planned with (START's, recorded by `sandbox` where no task writes),
/// never one a `.git` file the task can write leads to. Which were taken.
pub fn unplant(root: &Path, task: &str) -> Vec<PathBuf> {
    let Some(repo) = temporary(root, task).and_then(|f| std::fs::read_to_string(f.join("repo")).ok()) else { return vec![] };
    let repo = PathBuf::from(repo.trim());
    if !repo.is_absolute() || !repo.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return vec![];
    }
    let planted = repo.join("commondir");
    let gone = planted.symlink_metadata().is_ok_and(|m| !m.is_dir()) && std::fs::remove_file(&planted).is_ok();
    if gone { vec![planted] } else { vec![] }
}

/// `probe` of BWRAP, once, on Linux; none elsewhere.
pub fn kind() -> Option<&'static str> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    static KIND: std::sync::OnceLock<Result<&'static str, String>> = std::sync::OnceLock::new();
    let kind = KIND.get_or_init(|| {
        let found = probe_with(Path::new(BWRAP), landlock_abi());
        if let Err(why) = &found {
            eprintln!("zerod: no sandbox: {why}");
        }
        found
    });
    kind.as_ref().ok().copied()
}

/// The program that starts `zerod landlock` (zerod's git wall): zerod itself, or what a check set.
pub fn launcher() -> PathBuf {
    LAUNCHER.get().cloned().unwrap_or_else(|| std::env::current_exe().unwrap_or_default())
}

pub static LAUNCHER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
