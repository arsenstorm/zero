//! Settings › Agents › Git: process-local Git identity, signing, and optional GitHub credentials for agents. The
//! default keeps the user's author identity and GitHub CLI sign-in. Opt-in settings make agents authors with a coauthor trailer and
//! give them a separate scoped GitHub token. The user's own terminal and Git config stay as they are.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};

use crate::process::Variables;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
// Any field left out takes its default: settings.json is written by hand too, and a field missing here once made
// `Settings::load` drop every setting.
#[serde(rename_all = "camelCase", default)]
pub struct AgentGit {
    pub enabled: bool,
    /// The GitHub account that commits and signs, by its login; its name and noreply email come from GitHub.
    #[serde(default)]
    pub login: String,
    /// The committer, whose GitHub account has the signing key: its name and (noreply) email.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    /// GitHub over HTTPS, with the GitHub CLI's sign-in, in place of SSH (which may be behind the user's own agent); on
    /// its own, with or without agents' own account.
    #[serde(default, rename = "httpsPush")]
    pub https: bool,
    /// The older "https", which held only with agents' own account: read once into `https` (`upgraded`), never kept.
    #[serde(default, rename = "https", skip_serializing)]
    pub old_https: Option<bool>,
    /// Only agents working in these folders (or under them); none, every folder.
    #[serde(default)]
    pub folders: Vec<String>,
    /// Make the agent the author too, with the user named in a coauthor trailer.
    #[serde(default)]
    pub agents_author: bool,
    /// Overrides for the user's identity; empty means the repository's Git config.
    #[serde(default)]
    pub coauthor_name: String,
    #[serde(default)]
    pub coauthor_email: String,
    /// Give agents a separate GitHub token from the Keychain.
    #[serde(default)]
    pub scoped_token: bool,
}

impl AgentGit {
    /// An older setting's "https" as it held: only with agents' own account on.
    pub fn upgraded(mut self) -> Self {
        if let Some(old) = self.old_https.take() {
            self.https = old && self.enabled;
        }
        self
    }
}

pub const TOKEN_SERVICE: &str = "Zero GitHub token";
pub const TOKEN_ACCOUNT: &str = "agents";

const HOOKS: &[&str] = &[
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-merge-commit",
    "post-merge",
    "pre-rebase",
    "post-checkout",
    "post-rewrite",
    "pre-push",
    "pre-auto-gc",
    "reference-transaction",
    "push-to-checkout",
    "pre-receive",
    "update",
    "post-receive",
    "post-update",
    "proc-receive",
    "sendemail-validate",
];

const HOOK: &str = r##"#!/bin/sh
hook=${0##*/}
# Ignore only Zero's process-local override; preserve the repository, global, and system hook setting.
original=$(GIT_CONFIG_COUNT=0 git config --path --get core.hooksPath 2>/dev/null) || original=
if [ -z "$original" ]; then
  original="$(git rev-parse --git-common-dir)/hooks"
fi
case "$original" in /*) ;; *) original="$PWD/$original" ;; esac
if [ -x "$original/$hook" ] && [ "$original/$hook" != "$0" ]; then
  "$original/$hook" "$@" || exit $?
fi
if [ "$hook" != commit-msg ] || [ -z "$ZERO_GIT_AUTHOR_EMAIL" ]; then exit 0; fi
if [ "$GIT_AUTHOR_EMAIL" != "$ZERO_GIT_AUTHOR_EMAIL" ]; then exit 0; fi
name=${ZERO_GIT_COAUTHOR_NAME:-$(GIT_CONFIG_COUNT=0 git config user.name)}
email=${ZERO_GIT_COAUTHOR_EMAIL:-$(GIT_CONFIG_COUNT=0 git config user.email)}
if [ -z "$name" ] || [ -z "$email" ]; then
  echo 'Zero needs the user name and email for the coauthor trailer (set them in Git config or Settings > Git).' >&2
  exit 1
fi
if grep -i '^Co-authored-by:' "$1" | grep -Fq "<$email>"; then exit 0; fi
git interpret-trailers --in-place --trailer "Co-authored-by: $name <$email>" "$1"
"##;

const CREDENTIAL: &str = r#"#!/bin/sh
[ "$1" = get ] || exit 0
protocol= host=
while IFS='=' read -r key value; do
  case "$key" in protocol) protocol=$value ;; host) host=$value ;; esac
done
if [ "$protocol" = https ] && [ "$host" = github.com ] && [ -n "$GH_TOKEN" ]; then
  printf 'username=x-access-token\npassword=%s\n' "$GH_TOKEN"
fi
"#;

fn script(path: &Path, contents: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).ok().as_deref() != Some(contents) {
        std::fs::write(path, contents)?;
    }
    crate::sys::set_mode(path, 0o700)
}

fn install_helpers(home: &Path) -> std::io::Result<(PathBuf, PathBuf)> {
    let hooks = home.join("git-hooks");
    std::fs::create_dir_all(&hooks)?;
    for hook in HOOKS {
        script(&hooks.join(hook), HOOK)?;
    }
    let credential = home.join("git-credential");
    script(&credential, CREDENTIAL)?;
    Ok((hooks, credential))
}

/// Where Zero keeps the agents' signing key, readable by the user alone.
pub fn key_path(home: &Path) -> PathBuf {
    home.join("git-signing-key")
}

/// The folder the key, the hooks, the credential helper and the signer are kept in, once `set`: what an agent's
/// profile opens of them (seatbelt.rs).
pub fn folder() -> Option<PathBuf> {
    CURRENT.lock().unwrap().as_ref().and_then(|(_, key)| key.parent().map(Path::to_path_buf))
}

static CURRENT: LazyLock<Mutex<Option<(AgentGit, PathBuf)>>> = LazyLock::new(Default::default);

/// What agents' processes get from here on (the settings as saved, and the key's place).
pub fn set(settings: Option<AgentGit>, key: PathBuf) {
    *CURRENT.lock().unwrap() = settings.map(|s| (s, key));
}

/// git as zerod itself runs it in `dir`, a folder a task writes in. zerod is under no task's profile, and a task
/// writes its repository's `.git/config` and attributes; git runs what those name (a file-system monitor, hooks,
/// filters, diff drivers, a pager, an ssh command), so a plain `git status` there would run the task's program as
/// the user. Every git zerod starts comes through here, with each of those made harmless:
/// - no attributes of the repository's are read (`GIT_ATTR_SOURCE`, the empty tree), so no filter, diff or merge
///   driver is chosen, whatever it is called;
/// - `core.fsmonitor`, `core.hooksPath`, the pager, editor, ssh, gpg, credential and proxy programs are overridden;
/// - a diff takes no external program (`--no-ext-diff --no-textconv`);
/// - the work tree is the folder the repository is in (`GIT_WORK_TREE`), never one `core.worktree` names.
///
/// The list has a known hole (the review, git 2.54): `.git/info/attributes` is read whatever `GIT_ATTR_SOURCE` says,
/// and a filter's name is free, so a filter named there would still run. No switch closes that. The wall is
/// `NO_OTHER_PROGRAM`: where tasks run under profiles, zerod's git is started under one that lets it start only
/// git's own programs.
/// ponytail: a list of the settings git runs as of 2.54, not a wall: a git that learns a new one is open until it
/// is added here. Complete is running these under the task's own profile; that needs the task at every call (the
/// calls have a folder), and is not done. `GIT_ATTR_SOURCE` is git 2.40's: an older git ignores it and its filters run.
pub fn on_task_tree(dir: &Path, args: &[&str]) -> std::process::Command {
    // Where tasks run under profiles, zerod's git starts nothing but git: the wall the list below is not.
    let own = crate::seatbelt::armed().then(programs);
    on_task_tree_with(dir, args, own.as_ref().map(|found| found.as_ref()))
}

/// git's own programs on this machine: the real `git` and the folder of its helpers (`git --exec-path`), as real
/// paths. Asked once. None: git isn't here, or didn't say.
pub fn programs() -> Option<(PathBuf, PathBuf)> {
    static FOUND: Mutex<Option<(PathBuf, PathBuf)>> = Mutex::new(None);
    let mut found = FOUND.lock().unwrap();
    // Asked again when the kept one is gone (git upgraded under a running zerod), rather than failing every call.
    if !found.as_ref().is_some_and(|(program, helpers)| program.is_file() && helpers.is_dir()) {
        *found = (|| {
            let said = std::process::Command::new("git").arg("--exec-path").stdin(std::process::Stdio::null()).output().ok()?;
            let helpers = PathBuf::from(String::from_utf8_lossy(&said.stdout).trim()).canonicalize().ok()?;
            Some((helpers.join("git").canonicalize().ok()?, helpers))
        })();
        if found.is_none() {
            eprintln!("zerod: git's own programs weren't found (git --exec-path): zerod runs no git until they are");
        }
    }
    found.clone()
}

/// git under a profile that lets it start only its own programs (PROGRAMS). Whatever a repository names to be run
/// (a hook, a filter by any name, a monitor, an upload-pack, a pager), by a setting known here or not, doesn't start.
#[cfg(not(target_os = "linux"))]
const NO_OTHER_PROGRAM: &str = r#"(version 1)
(allow default)
(deny process-exec)
(allow process-exec (literal (param "GIT")) (subpath (param "HELPERS")))"#;

/// `on_task_tree`, under `own` (`Some(Some(git, helpers))`: started by sandbox-exec, allowed those programs alone;
/// `Some(None)`: profiles are on and git's programs weren't found, so git isn't run at all; `None`: no profile).
pub fn on_task_tree_with(dir: &Path, args: &[&str], own: Option<Option<&(PathBuf, PathBuf)>>) -> std::process::Command {
    const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    const HARMLESS: [&str; 12] = [
        // No attributes file of the user's or the repository's choosing; no bare repository found by walking into one.
        "core.attributesFile=/dev/null",
        "safe.bareRepository=explicit",
        "core.fsmonitor=false",
        "core.hooksPath=/dev/null",
        "core.pager=cat",
        "core.editor=true",
        "core.sshCommand=false",
        "core.gitProxy=",
        "core.alternateRefsCommand=",
        "gpg.program=false",
        "credential.helper=",
        "protocol.ext.allow=never",
    ];
    let mut git = match own {
        None => std::process::Command::new("git"),
        // Linux: under Landlock, starting nothing but git's own programs and the loader the kernel starts them with.
        #[cfg(target_os = "linux")]
        Some(Some((program, helpers))) => {
            let mut started = std::process::Command::new(crate::bwrap::launcher());
            started.args(["landlock", "--run"]).arg(program).arg("--run").arg(helpers);
            for loader in crate::bwrap::loaders() {
                started.arg("--run").arg(loader);
            }
            started.arg("--").arg(program);
            started
        }
        #[cfg(not(target_os = "linux"))]
        Some(Some((program, helpers))) => {
            let mut started = std::process::Command::new(crate::seatbelt::SANDBOX_EXEC);
            started.args(["-D", &format!("GIT={}", program.display()), "-D", &format!("HELPERS={}", helpers.display())]);
            started.args(["-p", NO_OTHER_PROGRAM]).arg(program);
            started
        }
        // Never plain where it should be walled: a command that only fails.
        Some(None) => std::process::Command::new("/usr/bin/false"),
    };
    git.arg("--no-pager");
    for setting in HARMLESS {
        git.args(["-c", setting]);
    }
    // After the subcommand, wherever the caller's own options before it end.
    let diff = args.iter().position(|arg| *arg == "diff");
    for (at, arg) in args.iter().enumerate() {
        git.arg(arg);
        if Some(at) == diff {
            git.args(["--no-ext-diff", "--no-textconv"]);
        }
    }
    // No object fetched from a promisor remote on a read (that starts the remote's programs).
    git.current_dir(dir).env("GIT_ATTR_SOURCE", EMPTY_TREE).env("GIT_TERMINAL_PROMPT", "0").env("GIT_NO_LAZY_FETCH", "1");
    git.env_remove("GIT_EXTERNAL_DIFF");
    // The folder the repository is in: the nearest above `dir` that holds a `.git`; with none above, `dir` itself,
    // so a folder made to look like a git folder is never taken for one with a work tree elsewhere.
    // (`init` makes the repository: git refuses a work tree named with no git folder yet.)
    let top = dir.ancestors().find(|folder| folder.join(".git").exists());
    if top.is_some() || !args.contains(&"init") {
        git.env("GIT_WORK_TREE", top.unwrap_or(dir));
    }
    git
}

/// The environment for an agent's process working in `cwd`, as the settings stand.
pub fn variables(cwd: &Path) -> Variables {
    let Some((settings, key)) = CURRENT.lock().unwrap().clone() else { return vec![] };
    let token = if settings.scoped_token { crate::mcp_servers::keychain(TOKEN_SERVICE, TOKEN_ACCOUNT) } else { None };
    let socket = crate::own::sockets().into_iter().find(|(name, _)| name == "ZERO_DAEMON").map(|(_, socket)| PathBuf::from(socket));
    let linked =
        LINKED.lock().unwrap().clone().and_then(|public| Some(Linked { public, zerod: std::env::current_exe().ok()?, socket: socket? }));
    let vars = variables_for_linked(&settings, &key, cwd, token, linked.as_ref());
    // Under the standalone's profile the key file is refused to agents (seatbelt.rs): they sign through zerod's ssh-agent.
    if crate::seatbelt::on() { through_agent(vars, &key) } else { vars }
}

/// Git's signer for agents that can't read the key: ssh-keygen with the ssh-agent zerod holds it in.
const SIGN: &str = "#!/bin/sh\nSSH_AUTH_SOCK=\"$ZERO_GIT_SIGN_SOCK\" exec ssh-keygen \"$@\"\n";

struct Held {
    key: PathBuf,
    changed: Option<std::time::SystemTime>,
    socket: PathBuf,
    /// What tasks are given: a link to `socket` that outlives a restart, or `socket` where it couldn't be made.
    handed: PathBuf,
    child: std::process::Child,
}

/// The socket of an ssh-agent holding `key`, started (or restarted when the key changed) as zerod's child. It ends
/// with zerod: its command reads zerod's pipe, and ssh-agent exits when its command does.
///
/// Handed out as `zero-sign-<pid>.sock`, a link to the agent's own socket: a restart execs the new build in this
/// process (process::replace_self), so a task carried over still names it, and the new build's agent is linked there.
/// Never the agent's own path: the one before unlinks its socket as it ends, seconds after the exec.
fn hold(key: &Path) -> Option<PathBuf> {
    use std::process::{Command, Stdio};
    static HELD: Mutex<Option<Held>> = Mutex::new(None);
    static STARTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let changed = std::fs::metadata(key).and_then(|m| m.modified()).ok();
    let mut held = HELD.lock().unwrap();
    if let Some(h) = held.as_ref()
        && h.key == key
        && h.changed == changed
        && h.socket.exists()
    {
        return Some(h.handed.clone());
    }
    if let Some(mut old) = held.take() {
        let _ = old.child.kill();
        let _ = old.child.wait();
    }
    let n = STARTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // On Linux beside the agents' sockets, which a task's view shows: an Auto task's /tmp is its own (bwrap.rs).
    let agents = crate::own::sockets().into_iter().find(|(name, _)| name == "ZERO_DAEMON").map(|(_, socket)| PathBuf::from(socket));
    let folder = match agents.as_ref().and_then(|a| a.parent()).filter(|_| cfg!(target_os = "linux")) {
        Some(folder) if folder.ends_with("agents") => folder.to_path_buf(),
        _ => std::env::temp_dir(),
    };
    // Unique across this process's builds too (`n` starts again after an exec): the one before's may not be gone yet.
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let socket = folder.join(format!("zero-sign-{}-{n}-{since}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);
    let child = Command::new("ssh-agent")
        .arg("-a")
        .arg(&socket)
        .args(["/bin/sh", "-c", "exec cat >/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    for _ in 0..100 {
        if socket.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut held_now = Held { key: key.to_path_buf(), changed, socket: socket.clone(), handed: socket.clone(), child };
    let added = Command::new("ssh-add").arg("-q").arg(key).env("SSH_AUTH_SOCK", &socket).stdin(Stdio::null()).output();
    if !added.is_ok_and(|a| a.status.success()) {
        // Not kept: the next call tries again rather than handing out an agent with no key.
        let _ = held_now.child.kill();
        let _ = held_now.child.wait();
        return None;
    }
    // Repointed in one step (a rename), never missing for a commit under way; relative, so it holds in a task's view.
    #[cfg(unix)]
    {
        let link = folder.join(format!("zero-sign-{}.sock", std::process::id()));
        let staged = link.with_extension("sock.new");
        let _ = std::fs::remove_file(&staged);
        let name = socket.file_name().unwrap_or_default();
        if std::os::unix::fs::symlink(name, &staged).and_then(|_| std::fs::rename(&staged, &link)).is_ok() {
            held_now.handed = link;
        }
    }
    let handed = held_now.handed.clone();
    *held = Some(held_now);
    Some(handed)
}

/// The agents' ssh-agent brought up as zerod starts, when they sign through it: a task carried over a restart signs
/// through it before any new task's environment would have started it.
pub fn hold_now() {
    let Some((settings, key)) = CURRENT.lock().unwrap().clone() else { return };
    if crate::seatbelt::on() && settings.enabled && !settings.email.trim().is_empty() && key.exists() {
        hold(&key);
    }
}

/// `vars` with commits signed through zerod's ssh-agent: the signing key named by its public half, git's signer the
/// script that points ssh-keygen at the agent. As they were when there's no key or no agent.
pub fn through_agent(mut vars: Variables, key: &Path) -> Variables {
    // No key here: a linked machine's signer (`SIGN_LINK`) may be in `git-sign`, and stays.
    let Some(home) = key.parent().filter(|_| key.exists()) else { return vars };
    let named = |vars: &Variables, name: &str| {
        vars.iter().find(|(k, v)| k.starts_with("GIT_CONFIG_KEY_") && v == name).map(|(k, _)| k.replacen("KEY", "VALUE", 1))
    };
    let (Some(program), Some(signing)) = (named(&vars, "gpg.ssh.program"), named(&vars, "user.signingKey")) else { return vars };
    let sign = home.join("git-sign");
    let (Some(public), Ok(()), Some(socket)) = (public_key(home), script(&sign, SIGN), hold(key)) else { return vars };
    for (name, value) in vars.iter_mut() {
        if *name == program {
            *value = sign.to_string_lossy().into_owned();
        } else if *name == signing {
            *value = format!("key::{public}");
        }
    }
    vars.push(("ZERO_GIT_SIGN_SOCK".into(), socket.to_string_lossy().into_owned()));
    vars
}

/// The environment `settings` give an agent working in `cwd`; signing and token use are independent opt-ins.
pub fn variables_for(settings: &AgentGit, key: &Path, cwd: &Path) -> Variables {
    let token = if settings.scoped_token { crate::mcp_servers::keychain(TOKEN_SERVICE, TOKEN_ACCOUNT) } else { None };
    variables_for_with_token(settings, key, cwd, token)
}

/// The same environment with a supplied token, so tests never read the user's Keychain.
pub fn variables_for_with_token(settings: &AgentGit, key: &Path, cwd: &Path, token: Option<String>) -> Variables {
    variables_for_linked(settings, key, cwd, token, None)
}

/// A machine without the agents' signing key, whose linked machine with it signs (tunnel.rs `peerSign`): that key's
/// public half, this zerod's program, and the socket its agents reach it on.
pub struct Linked {
    pub public: String,
    pub zerod: PathBuf,
    pub socket: PathBuf,
}

/// The public half of the key a linked machine signs with (shared.rs `git/signer`), where this one has none.
static LINKED: Mutex<Option<String>> = Mutex::new(None);

pub fn set_linked(public: Option<String>) {
    *LINKED.lock().unwrap() = public;
}

/// Git's signer on a machine without the key: zerod's `git-sign` (`sign_command`), through the machine that has it,
/// when the agent's environment names one (`ZERO_GIT_SIGNER`); else no machine has the key, and agents' commits fail
/// rather than go unsigned (the lead, 2026-12-12). One script either way: what it does is each process's own
/// environment, never the file, so a write for one process can't change another's.
const SIGN_LINK: &str = "#!/bin/sh\n[ -n \"$ZERO_GIT_SIGNER\" ] && exec \"$ZERO_GIT_SIGNER\" git-sign \"$@\"\necho \"no machine has the agents' signing key: not signed, not committed\" >&2\nexit 1\n";

/// The same, signing through `linked` where there's no key here: commits still signed (and fail when it can't be).
pub fn variables_for_linked(settings: &AgentGit, key: &Path, cwd: &Path, token: Option<String>, linked: Option<&Linked>) -> Variables {
    let inside = settings.folders.is_empty() || settings.folders.iter().any(|f| cwd.starts_with(expand(f)));
    if !inside {
        return vec![];
    }
    let home = key.parent().unwrap_or_else(|| Path::new("/"));
    let signer = linked.filter(|_| !key.exists());
    let identity = settings.enabled && !settings.email.trim().is_empty();
    let mut config = Vec::new();
    if identity {
        let (program, signing) = if key.exists() {
            ("ssh-keygen".to_string(), key.to_string_lossy().to_string())
        } else {
            // The name the sandboxes already show a task whose git names it (bwrap.rs, seatbelt.rs `SIGNER`):
            // with no key here, `through_agent` leaves it.
            let sign = home.join("git-sign");
            let _ = script(&sign, SIGN_LINK);
            (sign.to_string_lossy().into_owned(), signer.map_or("key::none".to_string(), |linked| format!("key::{}", linked.public)))
        };
        config.extend([
            ("gpg.format", "ssh".to_string()),
            ("gpg.ssh.program", program),
            ("user.signingKey", signing),
            ("commit.gpgSign", "true".to_string()),
            ("tag.gpgSign", "true".to_string()),
        ]);
    }
    let token = token.filter(|_| settings.scoped_token);
    if settings.https || token.is_some() {
        config.push(("url.https://github.com/.insteadOf", "git@github.com:".to_string()));
        config.push(("url.https://github.com/.insteadOf", "ssh://git@github.com/".to_string()));
    }
    let helpers = if (identity && settings.agents_author) || settings.scoped_token { install_helpers(home).ok() } else { None };
    if identity
        && settings.agents_author
        && let Some((hooks, _)) = &helpers
    {
        config.push(("core.hooksPath", hooks.to_string_lossy().to_string()));
    }
    if token.is_some()
        && let Some((_, credential)) = &helpers
    {
        // Empty helper clears inherited helpers; the next one answers for github.com only.
        config.push(("credential.helper", String::new()));
        config.push(("credential.helper", credential.to_string_lossy().to_string()));
    }
    if config.is_empty() {
        return vec![];
    }
    let mut vars: Variables = Vec::new();
    if identity {
        vars.extend([
            ("GIT_COMMITTER_NAME".into(), if settings.name.trim().is_empty() { settings.email.clone() } else { settings.name.clone() }),
            ("GIT_COMMITTER_EMAIL".into(), settings.email.clone()),
        ]);
    }
    vars.push(("GIT_CONFIG_COUNT".into(), config.len().to_string()));
    if identity && settings.agents_author && helpers.is_some() {
        let name = if settings.name.trim().is_empty() { &settings.email } else { &settings.name };
        vars.extend([
            ("GIT_AUTHOR_NAME".into(), name.clone()),
            ("GIT_AUTHOR_EMAIL".into(), settings.email.clone()),
            ("ZERO_GIT_AUTHOR_EMAIL".into(), settings.email.clone()),
            ("ZERO_GIT_COAUTHOR_NAME".into(), settings.coauthor_name.clone()),
            ("ZERO_GIT_COAUTHOR_EMAIL".into(), settings.coauthor_email.clone()),
        ]);
    }
    if let Some(token) = token {
        vars.push(("GH_TOKEN".into(), token));
    }
    if let Some(linked) = signer.filter(|_| identity) {
        vars.push(("ZERO_GIT_SIGNER".into(), linked.zerod.to_string_lossy().into_owned()));
        vars.push(("ZERO_GIT_SIGN_ZEROD".into(), linked.socket.to_string_lossy().into_owned()));
    }
    for (i, (key, value)) in config.into_iter().enumerate() {
        vars.push((format!("GIT_CONFIG_KEY_{i}"), key.to_string()));
        vars.push((format!("GIT_CONFIG_VALUE_{i}"), value));
    }
    vars
}

/// A folder as the user wrote it, "~/" as their home. One under another machine's home (the settings are shared:
/// /Users/<name>/… on a Mac, /home/<name>/… elsewhere) is the same place under this one's.
fn expand(folder: &str) -> PathBuf {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let other = ["/Users/", "/home/"].iter().find_map(|root| folder.strip_prefix(root)?.split_once('/').map(|(_, rest)| rest));
    match folder.strip_prefix("~/").or(other.filter(|_| !Path::new(folder).starts_with(&home))) {
        Some(rest) => home.join(rest),
        None => PathBuf::from(folder),
    }
}

/// `zerod git-sign <ssh-keygen's arguments>`: git's signer on a machine without the agents' key (`SIGN_LINK`). A
/// signature (`-Y sign -n git <file>`) is asked of this zerod (`gitSign`), which asks the machine with the key, and
/// written to `<file>.sig` as ssh-keygen writes it; anything else (verifying) is ssh-keygen's own. Its exit code.
pub fn sign_command(args: &[String]) -> i32 {
    if !args.windows(2).any(|w| w[0] == "-Y" && w[1] == "sign") {
        return std::process::Command::new("ssh-keygen").args(args).status().ok().and_then(|s| s.code()).unwrap_or(1);
    }
    let fail = |why: &str| {
        eprintln!("zerod git-sign: {why}");
        1
    };
    if !args.windows(2).any(|w| w[0] == "-n" && w[1] == "git") {
        return fail("only git's signatures are signed this way");
    }
    let Some(file) = args.last() else { return fail("nothing to sign") };
    let Ok(data) = std::fs::read(file) else { return fail("can't read what to sign") };
    let Some(socket) = std::env::var_os("ZERO_GIT_SIGN_ZEROD") else { return fail("no zerod to ask") };
    #[cfg(not(unix))]
    {
        let _ = data;
        fail(&format!("{} has no Unix socket to reach zerod by", socket.to_string_lossy()))
    }
    #[cfg(unix)]
    {
        use std::io::{BufRead, Write};
        let Ok(mut stream) = std::os::unix::net::UnixStream::connect(&socket) else { return fail("zerod isn't running") };
        // zerod asks the other machine for 15 seconds at most (tunnel.rs `sign_over_link`): a commit never waits for good.
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(30)));
        let request = serde_json::json!({"id": 1, "op": "gitSign", "args": {"data": crate::images::base64(&data)}});
        let mut answer = String::new();
        if writeln!(stream, "{request}").is_err() || std::io::BufReader::new(&stream).read_line(&mut answer).is_err() {
            return fail("zerod didn't answer");
        }
        let answer: serde_json::Value = serde_json::from_str(&answer).unwrap_or_default();
        match answer["result"]["signature"].as_str() {
            Some(signature) if answer["ok"] == true => match std::fs::write(format!("{file}.sig"), signature) {
                Ok(()) => 0,
                Err(e) => fail(&e.to_string()),
            },
            _ => fail(answer["error"].as_str().unwrap_or("not signed")),
        }
    }
}

/// `data` signed as git signs a commit (`ssh-keygen -Y sign -n git`) with the agents' key in `home`: what a linked
/// machine without it asks (tunnel.rs `peerSign`). Only git's namespace, so it signs nothing else (no ssh sign-in).
pub fn sign_here(home: &Path, data: &[u8]) -> Result<String, String> {
    let key = key_path(home);
    if !key.exists() {
        return Err("No agents' signing key on this machine".into());
    }
    let dir = std::env::temp_dir().join(format!(
        "zero-sign-{}-{}",
        std::process::id(),
        crate::noise::random::<4>().iter().map(|b| format!("{b:02x}")).collect::<String>()
    ));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("buffer");
    let signed = std::fs::write(&file, data).map_err(|e| e.to_string()).and_then(|_| {
        let out = std::process::Command::new("ssh-keygen")
            .args(["-Y", "sign", "-n", "git", "-f"])
            .arg(&key)
            .arg(&file)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("ssh-keygen didn't sign: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        std::fs::read_to_string(dir.join("buffer.sig")).map_err(|e| e.to_string())
    });
    let _ = std::fs::remove_dir_all(&dir);
    signed
}

/// Takes the private key at `from` as the agents' signing key: checked to be one ssh-keygen can sign with (no
/// passphrase, since no one is there to type it), copied where Zero keeps it, readable by the user alone. Gives its
/// public half.
pub fn take_key(from: &Path, home: &Path) -> Result<String, String> {
    let public = std::process::Command::new("ssh-keygen").args(["-y", "-P", "", "-f"]).arg(from).output().map_err(|e| e.to_string())?;
    if !public.status.success() {
        return Err("That isn't a private key Zero can sign with: it needs one without a passphrase".into());
    }
    let to = key_path(home);
    std::fs::copy(from, &to).map_err(|e| format!("Couldn't keep the key: {e}"))?;
    crate::sys::set_mode(&to, 0o600).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&public.stdout).trim().to_string())
}

/// The key's public half, when there is one.
pub fn public_key(home: &Path) -> Option<String> {
    // Kept until the key file changes: `settings` asks for it on every call (ssh-keygen each time, ~4 ms).
    static KEPT: Mutex<Option<(PathBuf, std::time::SystemTime, Option<String>)>> = Mutex::new(None);
    let path = key_path(home);
    let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    if let Some((kept, at, key)) = KEPT.lock().unwrap().as_ref()
        && *kept == path
        && *at == changed
    {
        return key.clone();
    }
    let output = std::process::Command::new("ssh-keygen").args(["-y", "-P", "", "-f"]).arg(&path).output().ok()?;
    let key = output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string());
    *KEPT.lock().unwrap() = Some((path, changed, key.clone()));
    key
}

/// The committer an account's `gh api users/<login>` answer gives: its name (else its login) and its noreply email.
pub fn committer(user: &str) -> Option<(String, String)> {
    let user: serde_json::Value = serde_json::from_str(user).ok()?;
    let (id, login) = (user["id"].as_i64()?, user["login"].as_str()?);
    let name = user["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(login);
    Some((name.to_string(), format!("{id}+{login}@users.noreply.github.com")))
}

/// The title a signing key has among an account's (`gh api users/<login>/ssh_signing_keys`), matched by its key, not
/// its comment.
pub fn listed_as(keys: &str, public: &str) -> Option<String> {
    let body = |key: &str| key.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
    let keys: Vec<serde_json::Value> = serde_json::from_str(keys).ok()?;
    keys.iter()
        .find(|k| k["key"].as_str().map(body) == Some(body(public)))
        .map(|k| k["title"].as_str().unwrap_or("Signing key").to_string())
}

/// `gh api <path>`, with the user's own GitHub CLI and sign-in.
async fn gh(path: &str) -> Result<String, String> {
    let argv = crate::adapter::on_login_path(&["gh", "api", path]);
    let output = tokio::process::Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// The committer for GitHub account `login`, as GitHub has it.
pub async fn account(login: &str) -> Result<(String, String), String> {
    let login = login.trim().trim_start_matches('@');
    if login.is_empty() || !login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("That isn't a GitHub username".into());
    }
    committer(&gh(&format!("users/{login}")).await.map_err(|_| format!("GitHub has no account {login}"))?)
        .ok_or_else(|| format!("GitHub has no account {login}"))
}

/// Whether the agents' key is one of `login`'s signing keys, by its title there; none when it isn't, or GitHub can't say.
pub async fn on_github(login: &str, home: &Path) -> Option<String> {
    let public = public_key(home)?;
    listed_as(&gh(&format!("users/{login}/ssh_signing_keys")).await.ok()?, &public)
}

/// Only the GitHub CLI checks a saved token. Return public account and expiry metadata, never the token or gh's stderr.
pub async fn token_status() -> serde_json::Value {
    let Some(token) = crate::mcp_servers::keychain(TOKEN_SERVICE, TOKEN_ACCOUNT) else {
        return serde_json::json!({"configured": false});
    };
    let argv = crate::adapter::on_login_path(&["gh", "api", "--include", "user"]);
    let output = tokio::process::Command::new(&argv[0])
        .args(&argv[1..])
        .env("GH_TOKEN", token)
        .env("GH_HOST", "github.com")
        .stdin(std::process::Stdio::null())
        .output()
        .await;
    let Ok(output) = output else { return serde_json::json!({"configured": true, "error": "Couldn't check the token with GitHub"}) };
    if !output.status.success() {
        return serde_json::json!({"configured": true, "error": "GitHub didn't accept this token"});
    }
    let response = String::from_utf8_lossy(&output.stdout);
    let user = response.find('{').and_then(|start| serde_json::from_str::<serde_json::Value>(&response[start..]).ok());
    let login = user.as_ref().and_then(|user| user["login"].as_str()).unwrap_or("");
    let expiry = response.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("github-authentication-token-expiration").then(|| value.trim())
    });
    serde_json::json!({"configured": true, "login": login, "expires": expiry})
}

/// The repository `path` is in, as its git folder (a worktree's, the main one's it shares): two folders with the same
/// are one repository's. A worktree counts only with the repository's link back to it, as git checks, so a `.git` file
/// that only claims a repository isn't taken for one of its worktrees.
pub fn common_dir(path: &Path) -> Option<PathBuf> {
    let top = path.ancestors().find(|dir| dir.join(".git").exists())?;
    let dot = top.join(".git");
    if dot.is_dir() {
        return dot.canonicalize().ok();
    }
    let pointer = std::fs::read_to_string(&dot).ok()?;
    let tree = top.join(pointer.trim().strip_prefix("gitdir:")?.trim());
    let back = std::fs::read_to_string(tree.join("gitdir")).ok()?;
    if Path::new(back.trim()).canonicalize().ok()? != dot.canonicalize().ok()? {
        return None;
    }
    let common = std::fs::read_to_string(tree.join("commondir")).ok()?;
    tree.join(common.trim()).canonicalize().ok()
}
