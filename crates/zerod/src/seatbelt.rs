//! The standalone's Claude agents inside a Seatbelt profile (build-dev/web/agent-safety.md, T3): an agent runs as the user,
//! so file modes stop nothing; the profile is what keeps it from Zero's own state. It refuses every Zero folder
//! (~/.zero, ~/.zero-dev, any other ~/.zero-* and this standalone's own) but the agent's own Claude folder, its environment
//! script and its skills; other processes' arguments and environments; a connection to the standalone's web port; and every
//! write outside the task's folder, its git folder, temporary folders and the toolchains' caches; an Unrestricted task
//! (the user's choice) writes anywhere but Zero's own (`profile`). A task on a token or an API
//! key reaches no Keychain either (F2); one on a Keychain sign-in (an account's /login folder, or the user's ~/.claude)
//! still does, as Claude Code reads its sign-in there and saves it when refreshed, until `KEYCHAIN_REFUSED` is turned on.

use std::path::{Path, PathBuf};

use crate::model::Permissions;

/// The program that applies a profile. Deprecated in its man page since 2017, still how Claude Code and Codex sandbox
/// commands on macOS.
pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// What a profile is made from: the user's HOME, the standalone's folder (~/.zero or the one it was given), its web
/// port when it serves one, and the program and `bin` an agent must not replace.
pub struct Places {
    pub home: PathBuf,
    pub beside: PathBuf,
    pub port: Option<u16>,
    pub exe: PathBuf,
    pub bin: PathBuf,
    /// zerod's own sockets (zerod.sock, zero.sock), when its agents have others that answer a task only instead
    /// (server::serve_agents, cli::serve_for).
    pub refused: Vec<PathBuf>,
    /// The folder zerod keeps git's signing key, hooks, credential helper and signer in (git.rs).
    pub git: PathBuf,
}

/// The path as the kernel names it (/tmp is /private/tmp), so the profile's rules match: Seatbelt checks real paths.
fn real(path: &Path) -> String {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned()
}

/// `path` as a string in the profile's language.
fn quoted(path: &str) -> String {
    format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The profile for a task with `permissions`. An Auto task writes only where its work is. An Unrestricted one (a mode only
/// the user gives: server/connection.rs) writes wherever the user can and runs what the user can, but for what guards Zero
/// itself: its folders, sockets, programs and web port, other processes' environments, the Keychain for a task on a token,
/// and launchd. For it that guard is a speed bump against accidents, not a wall: what it writes elsewhere (a shell start-up
/// file, a program on PATH) runs later outside the profile.
/// Its parameters come from the agent's start (`login_shell`): CWD, its task's folder; GIT, that
/// folder's git folder (a worktree's is in its main checkout); OWN, its account's Claude folder; KEY, HOOKS and
/// HELPER, its git's signing key, hooks folder and credential helper; SIGNER, its git's signing program (/dev/null when
/// none).
/// On Linux the profile is bubblewrap's and Landlock's instead (bwrap.rs), held to the same rules.
pub fn profile(places: &Places, permissions: Permissions) -> String {
    #[cfg(target_os = "linux")]
    return crate::bwrap::profile(places, permissions);
    #[allow(unreachable_code)]
    seatbelt_profile(places, permissions)
}

fn seatbelt_profile(places: &Places, permissions: Permissions) -> String {
    let home = real(&places.home);
    let at = |rest: &str| quoted(&format!("{home}/{rest}"));
    let beside = quoted(&real(&places.beside));
    let in_beside = |name: &str| quoted(&real(&places.beside.join(name)));
    // By the folder's real path: the files may not be there yet, and the start gives real paths.
    let in_git = |name: &str| quoted(&format!("{}/{name}", real(&places.git)));
    let port = match places.port {
        Some(port) => format!("(deny network-outbound (remote tcp \"localhost:{port}\"))\n"),
        None => String::new(),
    };
    // The files devices send (device_ops::uploads): every task reads them, none writes them, nor anything in the folder
    // every Zero's uploads are in (Zero Dev's task can't change the user's).
    let mine = crate::device_ops::uploads(&places.beside);
    let every_zeros = if mine.starts_with(&places.beside) { mine.clone() } else { mine.ancestors().nth(2).unwrap_or(&mine).to_path_buf() };
    let uploads = quoted(&real(&every_zeros));
    // The standalone's folder, its home, the uploads' and every folder they're in, themselves (what's in them is ruled on
    // below).
    let held: std::collections::BTreeSet<String> = [places.exe.parent().unwrap_or(Path::new("/")), places.beside.as_path(), &every_zeros]
        .iter()
        .flat_map(|folder| Path::new(&real(folder)).ancestors().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>())
        .filter(|folder| folder != "/")
        .collect();
    let held: Vec<String> = held.iter().map(|folder| format!("(literal {})", quoted(folder))).collect();
    let daemon: String = places
        .refused
        .iter()
        .map(|socket| format!("(deny network-outbound (remote unix-socket (path-literal {})))\n", quoted(&real(socket))))
        .collect();
    let held = held.join(" ");
    let writes = match permissions {
        Permissions::Auto => format!(
            r#"; Writes: the task's folders, temporary folders and the toolchains' caches (never their bin or toolchain folders: those
; run later outside); nothing that runs later outside.
; Hard links too, made only to what it may write: one to a file of the user's would be that file. (A clone is a copy of
; its own: Rust's std::fs::copy clones first, and fails rather than copy when refused.)
(deny file-write* file-link)
(allow file-write* file-link
  (subpath "/dev") (subpath "/private/tmp") (subpath "/private/var/folders")
  (subpath (param "CWD")) (subpath (param "GIT")) (subpath (param "OWN"))
  (subpath {claude})
  (subpath {cargo_registry}) (subpath {cargo_git}) (regex #"^{home_re}/\.cargo/\.(package|global)-cache")
  (subpath {bun_cache}) (subpath {npm}) (subpath {cache}) (subpath {caches})
  (subpath {bundle}) (subpath {gradle_caches}) (subpath {m2_repository}) (subpath {derived_data})
  (subpath {wrangler}))
; ~/.claude.json holds the MCP servers (their commands) the user's own Claude sessions start: written only by a task on
; the user's own ~/.claude, whose Claude Code keeps its state there. An account has one of its own, in its folder.
(if (equal? (param "OWN") {claude_real})
  (allow file-write* file-link (literal {claude_json}) (regex #"^{claude_json_more}\.[^/]*$")))
; Never Zero's folders, whatever the task's folder or its git folder are.
(deny file-write* file-link file-clone (literal {exe}) (subpath {bin}) (subpath {web}) (subpath {launch})
  (regex #"^{home_re}/\.zero[^/]*(/|$)") (subpath {beside}) (subpath {uploads}))
(allow file-write* file-link file-clone (subpath (param "OWN")))
; What runs later outside the profile, or holds the user's keys and git config, even for a task started in HOME or above
; it: shell start-up files, ~/.local/bin, LaunchAgents, ~/.ssh, git's config, and what the user's own Claude sessions run
; or follow (its settings' hooks, plugins, skills, commands, agents, CLAUDE.md), whatever folder links to it, and through
; no hard link or clone.
(deny file-write* file-link file-clone
  (regex #"^{home_re}/\.(zshenv|zprofile|zshrc|zlogin|zlogout|bashrc|bash_profile|bash_login|bash_logout|profile)$")
  (subpath {local_bin}) (subpath {launch_agents}) (subpath {ssh}) (literal {gitconfig}) (subpath {xdg_git})
  (regex #"^{claude_dir}/settings[^/]*\.json$") (subpath {claude_hooks}) (subpath {claude_plugins}) (subpath {claude_skills})
  (subpath {claude_commands}) (literal {claude_md}) (subpath {claude_agents}))
; The repository the task started in (START): what git runs from it at the user's next command there, a shell prompt's
; git status included (its config, its hooks, wherever its config keeps them), what points git to another config (a
; commondir, its worktree's own folder), and the .git itself, which a folder of the task's own would replace. Its
; objects, refs and index stay its to write.
(deny file-write* file-link file-clone
  (literal (param "DOT")) (literal (param "HERE")) (literal (param "REPO")) (subpath (param "TREEHOOKS"))
  (literal (string-append (param "REPO") "/config")) (literal (string-append (param "REPO") "/config.worktree"))
  (literal (string-append (param "REPO") "/commondir")) (subpath (string-append (param "REPO") "/hooks"))
  (literal (param "WORKTREE")) (literal (string-append (param "WORKTREE") "/commondir"))
  (literal (string-append (param "WORKTREE") "/config.worktree")))
; And what the user's OpenCode service, outside every profile, loads and runs: its config (plugins, MCP servers) and its
; data (sessions, automations) and its cache (the packages it installs), by no hard link or clone either.
(deny file-write* file-link file-clone {opencode_later})
; And the user's own Codex: its config, hooks, rules and skills, which it loads outside every profile.
(deny file-write* file-link file-clone {codex_later})
; The standalone's folder, its home and the folders they're in stay where they are: none moved away for a folder of
; the task's own to take its place.
(deny file-write* {held})
; Nothing of Zero's Unrestricted OpenCode tasks' folder, its terminals' service's socket included: it would run an Auto
; task's commands with Unrestricted's limits.
(deny file-read* file-write* file-link file-clone (subpath {opencode_unrestricted}))
(deny network-outbound (remote unix-socket (path-regex #"^{opencode_unrestricted_re}/")))
"#,
            opencode_unrestricted = quoted(&real(&opencode_folder(&places.beside).join(OPENCODE_UNRESTRICTED))),
            opencode_unrestricted_re = regex_escaped(&real(&opencode_folder(&places.beside).join(OPENCODE_UNRESTRICTED))),
            claude = at(".claude"),
            claude_json = at(".claude.json"),
            claude_json_more = regex_escaped(&format!("{home}/.claude.json")),
            cargo_registry = at(".cargo/registry"),
            cargo_git = at(".cargo/git"),
            bun_cache = at(".bun/install/cache"),
            bundle = at(".bundle"),
            gradle_caches = at(".gradle/caches"),
            m2_repository = at(".m2/repository"),
            derived_data = at("Library/Developer/Xcode/DerivedData"),
            npm = at(".npm"),
            cache = at(".cache"),
            caches = at("Library/Caches"),
            // wrangler's logs and its registry of the dev servers running (servers.rs): nothing runs from them.
            wrangler = at("Library/Preferences/.wrangler"),
            claude_dir = regex_escaped(&format!("{home}/.claude")),
            home_re = regex_escaped(&home),
            local_bin = at(".local/bin"),
            launch_agents = at("Library/LaunchAgents"),
            ssh = at(".ssh"),
            gitconfig = at(".gitconfig"),
            xdg_git = at(".config/git"),
            claude_hooks = at(".claude/hooks"),
            claude_plugins = at(".claude/plugins"),
            claude_skills = at(".claude/skills"),
            claude_commands = at(".claude/commands"),
            // Its instructions, and its agents, which name MCP servers to start.
            claude_md = at(".claude/CLAUDE.md"),
            claude_agents = at(".claude/agents"),
            // As START gives OWN: the real path, through a ~/.claude that links elsewhere.
            claude_real = quoted(&resolved(&places.home.join(".claude"))),
            opencode_later = opencode_folders(&places.home, &OPENCODE_LOADS)
                .iter()
                .chain(&[places.home.join(".opencode").to_string_lossy().into_owned(), resolved(&places.home.join(".opencode"))])
                .map(|folder| format!("(subpath {})", quoted(folder)))
                .collect::<Vec<_>>()
                .join(" "),
            codex_later =
                codex_folders(&places.home).iter().map(|folder| format!("(subpath {})", quoted(folder))).collect::<Vec<_>>().join(" "),
            exe = quoted(&real(&places.exe)),
            bin = quoted(&real(&places.bin)),
            // The page published beside it (web::published), which the standalone serves.
            web = quoted(&format!("{}/web", real(places.exe.parent().unwrap_or(Path::new("/"))))),
            // The launcher the LaunchAgent names (scripts/install-zerod.sh), started by launchd outside every profile.
            launch = quoted(&format!("{}/launch", real(places.exe.parent().unwrap_or(Path::new("/"))))),
        ),
        Permissions::Unrestricted | Permissions::Full => format!(
            r#"; Unrestricted: writes wherever the user can, but Zero's own folders and programs, and what launchd would start outside the
; profile. A speed bump, not a wall: what the task writes elsewhere (a shell start-up file, a program on PATH) runs later
; outside it.
(deny file-write* file-link file-clone (literal {exe}) (subpath {bin}) (subpath {web}) (subpath {launch})
  (regex #"^{home_re}/\.zero[^/]*(/|$)") (subpath {beside}) (subpath {uploads}))
(allow file-write* file-link file-clone (subpath (param "OWN")))
(deny file-write* file-link (subpath {launch_agents}) (subpath {launch_daemons}))
(deny file-write* {held})
"#,
            home_re = regex_escaped(&home),
            launch_agents = at("Library/LaunchAgents"),
            exe = quoted(&real(&places.exe)),
            bin = quoted(&real(&places.bin)),
            // The page published beside it (web::published), which the standalone serves.
            web = quoted(&format!("{}/web", real(places.exe.parent().unwrap_or(Path::new("/"))))),
            // The launcher the LaunchAgent names (scripts/install-zerod.sh), started by launchd outside every profile.
            launch = quoted(&format!("{}/launch", real(places.exe.parent().unwrap_or(Path::new("/"))))),
            launch_daemons = at("Library/LaunchDaemons"),
        ),
    };
    format!(
        r#"(version 1)
(allow default)
; Zero's state: every ~/.zero* folder (every build's, and copies of them) and this standalone's, but the agent's own Claude
; folder, environment and skills.
(deny file-read* file-write* file-link file-clone (regex #"^{home_re}/\.zero[^/]*(/|$)") (subpath {beside}))
(allow file-read* (literal {env}) (subpath {plugin}) (subpath {no_zero}) (subpath {sealed}))
; Where uploads were kept before they moved out (device_ops::move_uploads): a link to them, for paths messages name.
(allow file-read* (literal {old_uploads}))
(allow file-read* file-write* file-link file-clone (subpath (param "OWN")))
; The folders a Codex account's homes are in, their metadata alone (no listing, no reading): Codex makes CODEX_HOME a
; real path as it starts, a stat of each folder above it, and stops when one is refused.
(allow file-read-metadata (literal {beside}) (literal {zerod}) (literal {codex_homes}) (regex #"^{codex_homes_re}/[^/]+$"))
; Its git's signing key, hooks, credential helper and signer, where Zero keeps them (git.rs: in a Zero folder), each when
; its git's config names that very path: a config that names another (the user's global one is a task's to write when
; Unrestricted, and anyone's to get wrong) opens nothing of Zero's. The standalone's agents get no key file: they sign
; through zerod's ssh-agent (git.rs `through_agent`).
(if (equal? (param "KEY") {git_key}) (allow file-read* (literal {git_key}) (literal {git_key_pub})))
(if (equal? (param "HOOKS") {git_hooks}) (allow file-read* (subpath {git_hooks})))
(if (equal? (param "HELPER") {git_helper}) (allow file-read* (literal {git_helper})))
(if (equal? (param "SIGNER") {git_signer}) (allow file-read* (literal {git_signer})))
; Other processes' arguments and environments: other tasks' sign-in tokens and git token are in theirs (signins.rs,
; git.rs), and the secrets of whatever else the user runs.
(deny sysctl-read (sysctl-name-prefix "kern.procargs"))
; launchd starts jobs outside any profile.
(deny process-exec (literal "/bin/launchctl"))
; The standalone's web port: its pairing.
{port}; zerod's own sockets: its agents speak to it through the agents' sockets beside them, as their task (F1).
{daemon}{writes}; A task on a token or a key: no Keychain, neither its files nor the services the security command and the Security
; framework reach it through (F2): secd's (the data protection and iCloud keychains), the system keychain's, the
; stasher's, the keychain sharing ones, and the agent that would ask the user on screen. trustd and SecurityServer stay:
; Security.framework's TLS trust needs them (a Codex task had no HTTPS without SecurityServer), and SecurityServer
; decrypts only what a client reads from a keychain's file, which stays refused. A task on a Keychain sign-in writes there: the Security framework writes the keychain's files itself, and
; Claude Code saves its refreshed sign-in.
(if (equal? (param "KEYCHAIN") "open")
  (allow file-write* (subpath {keychains}))
  (begin
    (deny mach-lookup
      (global-name "com.apple.securityd.systemkeychain")
      (global-name "com.apple.securityd.xpc") (global-name "com.apple.securityd.general") (global-name "com.apple.securityd.ckks")
      (global-name "com.apple.securityd.sos") (global-name "com.apple.securityd.aps") (global-name "com.apple.security.octagon")
      (global-name "com.apple.security.kcsharing") (global-name "com.apple.security.escrow-update")
      (global-name "com.apple.security.KeychainStasher") (global-name "com.apple.security.cloudkeychainproxy3")
      (global-name "com.apple.keychainsharingmessagingd") (global-name "com.apple.security.agent"))
    (deny file-read* file-write* (subpath {keychains}))))
{opencode}{codex}"#,
        opencode = opencode_rules(&places.home),
        codex = codex_rules(&places.home, &places.beside),
        git_key = in_git("git-signing-key"),
        git_key_pub = in_git("git-signing-key.pub"),
        git_hooks = in_git("git-hooks"),
        git_helper = in_git("git-credential"),
        git_signer = in_git("git-sign"),
        env = in_beside("agent-env.sh"),
        plugin = in_beside("plugin"),
        no_zero = in_beside("no-zero"),
        sealed = in_beside("sealed"),
        old_uploads = quoted(&format!("{}/uploads", real(&places.beside))),
        zerod = quoted(&resolved(&places.beside.join("zerod"))),
        codex_homes = quoted(&resolved(&places.beside.join("zerod/codex-homes"))),
        codex_homes_re = regex_escaped(&resolved(&places.beside.join("zerod/codex-homes"))),
        home_re = regex_escaped(&home),
        keychains = at("Library/Keychains"),
    )
}

/// `path` as the kernel names it, as far as it exists: a folder that is a link (a dotfiles repository's `~/.config`)
/// is followed, and what isn't there yet is joined on as named.
pub(crate) fn resolved(path: &Path) -> String {
    let mut rest = vec![];
    let mut at = path;
    while !at.exists() {
        let (Some(parent), Some(name)) = (at.parent(), at.file_name()) else { return path.to_string_lossy().into_owned() };
        rest.push(name);
        at = parent;
    }
    let mut out = at.canonicalize().unwrap_or_else(|_| at.to_path_buf());
    out.extend(rest.iter().rev());
    out.to_string_lossy().into_owned()
}

/// The folders of Zero's OpenCode for Auto and Unrestricted tasks, and for zerod's lists of models, in `opencode_folder`:
/// short, as the terminals' service's socket is in them and a socket's path has a limit.
const OPENCODE_AUTO: &str = "a";
const OPENCODE_UNRESTRICTED: &str = "u";
const OPENCODE_MODELS: &str = "m";

/// Zero's own OpenCode folder beside the standalone's (its `zerod` folder, as the Claude accounts' are): inside Zero's,
/// so no other task reads its sessions or its terminals' service tokens, and outside the user's own OpenCode, whose
/// background service runs outside every profile.
pub fn opencode_folder(beside: &Path) -> PathBuf {
    beside.join("zerod/oc")
}

/// An OpenCode task's environment in the standalone (none in any other build): its own folder (ZERO_AGENT_HOME, its OWN:
/// `own_of`), one per mode, with all of OpenCode's XDG folders in it. One per mode, as what an Auto task writes there
/// (its config, the packages in its cache, its sessions' automations, its terminals' service) would otherwise run in an
/// Unrestricted one. Its config is the user's linked in, each of its files and folders but the background service's
/// (read, never written in Auto: the profile refuses writes to the user's OpenCode config). Made as it starts.
/// ponytail: the terminals' socket is ~/.zero/zerod/oc/u/opencode-pty-<uid>/<32 hex>.sock, 78 characters and the user
/// name's: the kernel's limit is 104, so a user name of 26 characters or more has no terminals for OpenCode. A task
/// whose mode changes starts a new OpenCode session there, the conversation going with it as context (send.rs).
/// A Full task has none: it runs OpenCode as the user does.
pub fn opencode_environment(permissions: Permissions) -> Vec<(String, String)> {
    let Some(beside) = crate::own::agent_env_file().and_then(|file| file.parent().map(Path::to_path_buf)).filter(|_| armed()) else {
        return vec![];
    };
    let home = opencode_folder(&beside).join(match permissions {
        Permissions::Auto => OPENCODE_AUTO,
        Permissions::Unrestricted => OPENCODE_UNRESTRICTED,
        // As in the user's own terminal: never a folder of Zero's a profiled task writes (an Unrestricted one's plugins
        // would run here with no profile).
        Permissions::Full => return vec![],
    });
    let config = home.join("config/opencode");
    let _ = std::fs::create_dir_all(&config);
    let user = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/opencode")).unwrap_or_default();
    for entry in std::fs::read_dir(&user).into_iter().flatten().flatten() {
        let name = entry.file_name();
        if name != "service.json" && config.join(&name).symlink_metadata().is_err() {
            #[cfg(unix)]
            let _ = std::os::unix::fs::symlink(entry.path(), config.join(&name));
        }
    }
    opencode_variables(&home)
}

/// OpenCode's folders in `home` (made as needed), as the variables that point it there, with `home` the agent's own.
fn opencode_variables(home: &Path) -> Vec<(String, String)> {
    let folders = [
        ("XDG_DATA_HOME", home.join("data")),
        ("XDG_CONFIG_HOME", home.join("config")),
        ("XDG_CACHE_HOME", home.join("cache")),
        ("XDG_STATE_HOME", home.join("state")),
        ("OPENCODE_PTY_SOCKET_DIR", home.to_path_buf()),
    ];
    for (_, folder) in &folders {
        let _ = std::fs::create_dir_all(folder);
    }
    std::iter::once(("ZERO_AGENT_HOME".to_string(), home.to_string_lossy().into_owned()))
        .chain(folders.into_iter().map(|(name, folder)| (name.to_string(), folder.to_string_lossy().into_owned())))
        .collect()
}

/// The folder zerod lists an account's models in (`agent_models`): its own, that no task writes, since that run holds
/// the key of whichever account is asked about, and what a task wrote where it runs (its config's plugins) would read
/// it. Of the user's config only which providers they turned on or off, copied, never linked: nothing of theirs that
/// runs code. None in a build that runs no profiles.
pub fn opencode_models_environment() -> Vec<(String, String)> {
    let Some(beside) = crate::own::agent_env_file().and_then(|file| file.parent().map(Path::to_path_buf)).filter(|_| armed()) else {
        return vec![];
    };
    let home = opencode_folder(&beside).join(OPENCODE_MODELS);
    let env = opencode_variables(&home);
    let user = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/opencode/opencode.json")).unwrap_or_default();
    let said = std::fs::read_to_string(&user).ok().map(|text| without_comments(&text));
    let said: serde_json::Value = said.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let kept: serde_json::Map<String, serde_json::Value> =
        ["enabled_providers", "disabled_providers"].iter().filter_map(|key| Some((key.to_string(), said.get(*key)?.clone()))).collect();
    let config = home.join("config/opencode/opencode.json");
    let _ = std::fs::create_dir_all(config.parent().unwrap_or(&home));
    let _ = std::fs::write(&config, serde_json::to_vec_pretty(&kept).unwrap_or_default());
    // Nor any `.opencode` in the folders above it (~/.opencode), which a task started in HOME could have written.
    env.into_iter().chain([("OPENCODE_DISABLE_PROJECT_CONFIG".to_string(), "1".to_string())]).collect()
}

/// JSON with comments and trailing commas, as OpenCode's config may be written, as plain JSON: comments out first (never
/// inside a string), then each comma that only white space parts from a } or ].
pub fn without_comments(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                plain.push(c);
                while let Some(c) = chars.next() {
                    plain.push(c);
                    match c {
                        '\\' => plain.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => while chars.next_if(|c| *c != '\n').is_some() {},
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '*' && chars.next_if_eq(&'/').is_some() {
                        break;
                    }
                }
            }
            _ => plain.push(c),
        }
    }
    let mut out = String::with_capacity(plain.len());
    let (mut in_string, mut escaped) = (false, false);
    for (at, c) in plain.char_indices() {
        if in_string {
            (escaped, in_string) = (!escaped && c == '\\', in_string && !((c == '"') && !escaped));
        } else if c == '"' {
            in_string = true;
        } else if c == ',' && plain[at + 1..].trim_start().starts_with(['}', ']']) {
            continue;
        }
        out.push(c);
    }
    out
}

/// Said when an OpenCode task has no key Zero can give it: OpenCode then offers no model at all.
pub const NO_OPENCODE_KEY: &str = "This task needs an OpenCode key: Settings › Agents › Add account › OpenCode";

/// An OpenCode task in the standalone starts only on a key Zero keeps (its folders are Zero's own: the user's own
/// OpenCode sign-in isn't there): `signin`, its own or OpenCode's default.
pub fn opencode_key_check(signin: Option<&crate::signins::SignIn>) -> Result<(), String> {
    match signin {
        Some(s) if s.cli == crate::model::Provider::Opencode && s.kind == crate::signins::Kind::ApiKey && !s.pending => Ok(()),
        _ => Err(NO_OPENCODE_KEY.into()),
    }
}

/// zerod's own run of OpenCode (its models, a session's import) in the folder `env` names (`opencode_environment`,
/// `opencode_models_environment`): under the profile for `permissions` with that folder its own, as its tasks run, since
/// what a task wrote in a mode's folder (its config's plugins) runs in whatever reads it. Its command line and
/// environment; none in a build that runs no profiles; refused where the profile can't be written.
pub fn opencode_run(
    args: &[&str], env: crate::process::Variables, permissions: Permissions,
) -> Result<Option<(Vec<String>, crate::process::Variables)>, String> {
    let Some(home) = env.iter().find(|(name, _)| name == "ZERO_AGENT_HOME").map(|(_, home)| PathBuf::from(home)) else {
        return Ok(None);
    };
    let Some(file) = under(armed(), profile_for(permissions))? else { return Ok(None) };
    Ok(Some((wrapped(&file, &(home, false), args), env)))
}

/// OpenCode's folders its service loads from: its config, data and cache.
const OPENCODE_LOADS: [(&str, &str); 3] = [("XDG_CONFIG_HOME", ".config"), ("XDG_DATA_HOME", ".local/share"), ("XDG_CACHE_HOME", ".cache")];

/// An XDG variable as the user's login shell sets it, which OpenCode sees and zerod (a LaunchAgent) may not: read once,
/// each by its name (a start-up file may print around them), and given up after 5 seconds (one that hangs never holds
/// a task's start: zerod's own environment is still read).
fn login_variable(name: &str) -> Option<PathBuf> {
    static SET: std::sync::LazyLock<Vec<(String, String)>> = std::sync::LazyLock::new(|| {
        let names = ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "CODEX_HOME"];
        let script = names.iter().map(|n| format!("printf 'ZERO_{n}=%s\\n' \"${n}\"")).collect::<Vec<_>>().join("; ");
        let (shell, flags) = crate::adapter::shell();
        let Ok(mut child) = std::process::Command::new(shell)
            .args([flags, &script])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
        else {
            return vec![];
        };
        let mut stdout = child.stdout.take();
        // Through a channel: a program the start-up files left running may hold the output open after the shell ends.
        let (send, said) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(out) = stdout.as_mut() {
                let _ = std::io::Read::read_to_string(out, &mut text);
            }
            let _ = send.send(text);
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while matches!(child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if matches!(child.try_wait(), Ok(None)) {
            let _ = child.kill();
            let _ = child.wait();
            return vec![];
        }
        let said = said.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).unwrap_or_default();
        said.lines()
            .filter_map(|line| line.strip_prefix("ZERO_")?.split_once('='))
            .filter(|(n, v)| names.contains(n) && !v.is_empty())
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect()
    });
    SET.iter().find(|(n, _)| n == name).map(|(_, v)| PathBuf::from(v))
}

/// OpenCode's `opencode` folder in each of its XDG roots (`roots`: the variable, and HOME's folder when it's unset), by
/// both the default and the variable zerod was given, each as named and as resolved: one path the profile misses is a
/// door.
pub(crate) fn opencode_folders(home: &Path, roots: &[(&str, &str)]) -> Vec<String> {
    let mut folders = std::collections::BTreeSet::new();
    for (variable, default) in roots {
        let given = [std::env::var_os(variable).map(PathBuf::from), login_variable(variable)];
        let given = given.into_iter().flatten().filter(|p| p.is_absolute());
        for root in [home.join(default)].into_iter().chain(given) {
            let folder = root.join("opencode");
            folders.insert(folder.to_string_lossy().into_owned());
            folders.insert(resolved(&folder));
        }
    }
    folders.into_iter().collect()
}

/// The rules that keep a task, Auto or Unrestricted, from OpenCode's background service and its terminals' service, which
/// run outside every profile for whoever has their password, token or socket: those files (no read, write, hard link or
/// clone), the folders above them (none moved away, which would take the files out from under these paths; created
/// still, as a new Mac has no ~/.cache), the socket's folder, and the programs OpenCode downloads and runs later outside.
/// Last in the profile, so no allow above opens them.
fn opencode_rules(home: &Path) -> String {
    let config = opencode_folders(home, &[("XDG_CONFIG_HOME", ".config")]);
    let state = opencode_folders(home, &[("XDG_STATE_HOME", ".local/state")]);
    let cache = opencode_folders(home, &[("XDG_CACHE_HOME", ".cache")]);
    let mut secrets = vec![];
    for folder in config.iter().chain(&state) {
        secrets.push(format!("(literal {})", quoted(&format!("{folder}/service.json"))));
    }
    for folder in &state {
        secrets.push(format!("(subpath {})", quoted(&format!("{folder}/pty"))));
    }
    let bins: Vec<String> = cache.iter().map(|folder| format!("(subpath {})", quoted(&format!("{folder}/bin")))).collect();
    let mut above = std::collections::BTreeSet::new();
    // And ~/.opencode, which OpenCode reads as a folder above any it runs in (Auto refuses writes in it).
    above.insert(format!("(literal {})", quoted(&home.join(".opencode").to_string_lossy())));
    let data = opencode_folders(home, &[("XDG_DATA_HOME", ".local/share")]);
    for folder in config.iter().chain(&state).chain(&cache).chain(&data) {
        for ancestor in Path::new(folder).ancestors().filter(|a| a.parent().is_some()) {
            above.insert(format!("(literal {})", quoted(&ancestor.to_string_lossy())));
        }
    }
    format!(
        r#"; OpenCode's background service and its terminals' service run outside every profile (opencode_rules).
(deny file-read* file-write* file-link file-clone {secrets})
(deny file-read* file-write* file-link file-clone (regex #"^/private/tmp/opencode-pty-[0-9]+(/|$)"))
(deny file-write* {bins})
(deny file-write-unlink {above})
(deny network-outbound (remote unix-socket (path-regex #"^(/private)?/tmp/opencode-pty-[0-9]+/")))
"#,
        secrets = secrets.join(" "),
        bins = bins.join(" "),
        above = above.into_iter().collect::<Vec<_>>().join(" "),
    )
}

/// The user's own Codex folder: ~/.codex, and CODEX_HOME as zerod and the login shell have it, each as named and as
/// resolved.
pub(crate) fn codex_folders(home: &Path) -> Vec<String> {
    let given = [std::env::var_os("CODEX_HOME").map(PathBuf::from), login_variable("CODEX_HOME")];
    let mut folders = std::collections::BTreeSet::new();
    for folder in [home.join(".codex")].into_iter().chain(given.into_iter().flatten().filter(|p| p.is_absolute())) {
        folders.insert(folder.to_string_lossy().into_owned());
        folders.insert(resolved(&folder));
    }
    folders.into_iter().collect()
}

/// The rules that keep a task, Auto or Unrestricted, from the user's own Codex, which runs outside every profile: its
/// sign-in (a refresh token Codex rotates, so a copy also signs the user out), its app's socket folder, and the folders
/// above them (none moved away, which would take the files out from under these paths). Last, so no allow opens them.
fn codex_rules(home: &Path, beside: &Path) -> String {
    let folders = codex_folders(home);
    let mut secrets = vec![];
    let mut sockets = vec![];
    let mut above = std::collections::BTreeSet::new();
    for folder in &folders {
        secrets.push(format!("(literal {}) (subpath {})", quoted(&format!("{folder}/auth.json")), quoted(&format!("{folder}/ipc"))));
        sockets.push(format!("(remote unix-socket (path-regex #\"^{}/ipc/\"))", regex_escaped(folder)));
        for ancestor in Path::new(folder).ancestors().filter(|a| a.parent().is_some()) {
            above.insert(format!("(literal {})", quoted(&ancestor.to_string_lossy())));
        }
    }
    // In any letter case: the disk's names are (APFS by default), so Codex opens `agents.md` as AGENTS.md.
    let loads = crate::signins::CODEX_LOADS.iter().map(|name| any_case(&regex_escaped(name))).collect::<Vec<_>>().join("|");
    format!(
        r#"; The user's own Codex runs outside every profile (codex_rules).
(deny file-read* file-write* file-link file-clone {secrets})
(deny file-write-unlink {above})
(deny network-outbound {sockets})
; The user's Codex app's browser sockets, in a folder of /tmp every Codex shares.
(deny file-read* file-write* file-link file-clone (subpath "/private/tmp/codex-browser-use"))
(deny network-outbound (remote unix-socket (path-regex #"^(/private)?/tmp/codex-browser-use/")))
; What Codex loads from an account's home and runs, linked to the user's (signins.rs): no task writes it there, through
; no link nor in its place. Every task on the account (Auto, Unrestricted) and zerod's own runs of Codex load it.
(deny file-write* file-link file-clone (regex #"^{homes}/[^/]+/[^/]+/({loads})(/|$)"))
; An account's sign-in and its locks, in its Auto home: written in place by Codex, never removed, moved, replaced or
; made by a task (zerod makes them, and Codex signs in outside the profile in a new home: server/signins.rs).
(deny file-write-create file-write-unlink file-link file-clone (regex #"^{homes}/[^/]+/a/(auth\.json|auth\.json\.lock|auth\.lock)$"))
"#,
        homes = regex_escaped(&resolved(&beside.join("zerod/codex-homes"))),
        secrets = secrets.join(" "),
        sockets = sockets.join(" "),
        above = above.into_iter().collect::<Vec<_>>().join(" "),
    )
}

/// A regex's letters matched in either case, each as a class of both (`[aA]`): the profile's regexes have no flag for it.
fn any_case(pattern: &str) -> String {
    pattern
        .chars()
        .map(|c| if c.is_ascii_alphabetic() { format!("[{}{}]", c.to_ascii_lowercase(), c.to_ascii_uppercase()) } else { c.to_string() })
        .collect()
}

/// `text` matched literally in a profile's raw regex (`#"…"`).
fn regex_escaped(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        if "\\.+*?()|[]{}^$".contains(c) {
            out.push('\\')
        }
        out.push(c);
        out
    })
}

/// The shell that starts an agent under the profile in `$0`: its parameters from where it starts and its account's
/// folder, both as real paths. Git's own answer for the git folder is the task's to steer (a `commondir` beside a `HEAD`
/// in any folder it writes, and git follows it into any repository), so it counts only when it is the `.git` of the
/// nearest folder above that has one, or a repository that names that folder its worktree in its own
/// `worktrees/*/gitdir`, which the task can't write; otherwise that `.git`, or with none above, the task's folder.
/// Where the `.git` is comes from the folders, not from git, whose `core.worktree` is the task's too.
/// ponytail: a git folder kept elsewhere any other way (a submodule's in its superproject's `modules`, `git init
/// --separate-git-dir`) isn't followed: a task started in one commits nothing until this reads its `core.worktree` back.
/// REPO, DOT, HERE, TREEHOOKS and WORKTREE name that repository's git folder, its `.git`, a `.git` in the task's folder,
/// the hooks folder the repository's config names and the task's worktree's folder in the git folder, as they were at the
/// start: the Auto profile refuses what git would run from them later (`/dev/null/none` with no repository).
/// Git's keys are read outside the task's repository: its config is the agent's to write,
/// zerod's environment and the user's global config aren't. A task given a token or a key in its environment (its
/// sign-in: Claude Code takes it over a Keychain one) gets the Keychain closed. Not CLAUDE_CODE_SUBPROCESS_ENV_SCRUB:
/// it forces Claude Code's permission mode to default (and its name patterns match GH_TOKEN, zerod's git helper's).
/// ZERO_SANDBOXED tells the agent's commands they run inside the profile (own.rs's `brew`). Its own folder and whether the
/// Keychain is open come as its first two arguments, from zerod (`own_of`): never from a variable, which the user's shell
/// set-up (a start-up file any Unrestricted task may write) would have the last word on.
macro_rules! start_values {
    () => {
        r#"real() { if [ -n "$1" ] && [ -e "$1" ]; then (cd "$(dirname "$1")" && printf %s/%s "$(pwd -P)" "$(basename "$1")"); else printf /dev/null; fi; }
own="$1"; keychain="$2"; shift 2; own="$(cd "$own" 2>/dev/null && pwd -P || printf %s "$own")"
git="$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null)"; git="$(cd "${git:-.}" && pwd -P)"
top="$(pwd -P)"; while [ "$top" != / ] && [ ! -e "$top/.git" ]; do top="$(dirname "$top")"; done
if [ -e "$top/.git" ]; then mine="$top/.git"; else mine="$(pwd -P)"; fi
tree=; if [ "$git" != "$mine" ]; then for f in "$git"/worktrees/*/gitdir; do [ "$(real "$(cat "$f" 2>/dev/null)")" = "$top/.git" ] && tree="$(dirname "$f")"; done
  [ -n "$tree" ] || git="$mine"; fi
none=/dev/null/none; repo=$none; dot=$none; here=$none; treehooks=$none
if [ -e "$top/.git" ]; then repo="$git"; dot="$top/.git"; here="$(pwd -P)/.git"
  treehooks="$(git config --local --type=path --get core.hooksPath 2>/dev/null)"
  case "$treehooks" in "") treehooks=$none;; /*) ;; *) treehooks="$top/$treehooks";; esac; fi
conf() { (cd / && git config "$@" 2>/dev/null); }
key="$(real "$(conf --get user.signingkey)")"; hooks="$(real "$(conf --get core.hooksPath)")"
helper="$(real "$(conf --get-all credential.helper | tail -n 1)")"; signer="$(real "$(conf --get gpg.ssh.program)")"
"#
    };
}
#[cfg(not(target_os = "linux"))]
const START: &str = concat!(
    start_values!(),
    r#"export ZERO_SANDBOXED=1; exec /usr/bin/sandbox-exec -D KEYCHAIN="$keychain" -D CWD="$(pwd -P)" -D GIT="$git" -D OWN="$own" -D KEY="$key" -D HOOKS="$hooks" -D HELPER="$helper" -D SIGNER="$signer" -D REPO="$repo" -D DOT="$dot" -D HERE="$here" -D TREEHOOKS="$treehooks" -D WORKTREE="${tree:-$none}" -f "$0" "$@""#
);
/// Linux: the same values to the profile's file, which hands them to `zerod sandbox` (bwrap.rs).
#[cfg(target_os = "linux")]
const START: &str = concat!(
    start_values!(),
    r#"export ZERO_SANDBOXED=1; exec /bin/sh "$0" "$keychain" "$(pwd -P)" "$git" "$own" "$key" "$hooks" "$helper" "$signer" "$repo" "$dot" "$here" "$treehooks" "${tree:-$none}" "$@""#
);

/// git's settings for an Auto task (`GIT_CONFIG_PARAMETERS`), which can't write its repository's config (`profile`): a
/// branch made from a remote one keeps no upstream, so `git switch <remote branch>` doesn't fail saving one.
/// And `git push` with no upstream pushes the branch to its name, as `git push -u` would have set it up.
pub const AUTO_GIT: &str = "'branch.autoSetupMerge=false' 'push.default=current'";

/// An agent's own folder (OWN) and whether its profile leaves the Keychain open (KEYCHAIN), as zerod gave them to its
/// session (process::SESSION_ENV): OpenCode's folder of Zero's own (`opencode_environment`), never the Keychain; a Claude
/// account's folder, or the user's ~/.claude, the Keychain closed for a token or a key (Claude Code takes it over a
/// Keychain one). A task that hasn't started since zerod did (a watch or a review run for it first) has none of it: no
/// folder of its own and no Keychain, never another agent's defaults.
pub fn own_of(id: &str) -> (PathBuf, bool) {
    let Some(env) = crate::process::SESSION_ENV.lock().unwrap().get(id).cloned() else {
        return (PathBuf::from("/dev/null"), false);
    };
    let given = |name: &str| env.iter().find(|(n, _)| n == name).map(|(_, value)| value.clone());
    if let Some(home) = given("ZERO_AGENT_HOME").or_else(|| given("CODEX_HOME")) {
        return (home.into(), false);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let folder = given("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home.join(".claude"));
    (folder, given("CLAUDE_CODE_OAUTH_TOKEN").is_none() && given("ANTHROPIC_API_KEY").is_none())
}

/// `args` started under the profile in `file` (after the user's shell set-up, as every agent is), with `own` its own
/// folder and the Keychain open or not (`own_of`).
pub fn wrapped(file: &Path, own: &(PathBuf, bool), args: &[&str]) -> Vec<String> {
    wrapped_task(file, own, "", args)
}

/// `wrapped`, for task `task`: on Linux its temporary folders are its own (bwrap::temporary).
pub fn wrapped_task(file: &Path, own: &(PathBuf, bool), task: &str, args: &[&str]) -> Vec<String> {
    crate::adapter::login_shell(&under_profile(file, own, task, args).iter().map(String::as_str).collect::<Vec<_>>())
}

/// `args` as START runs them under the profile in `file`, before the user's shell set-up is put round them. On Linux
/// the task goes with the Keychain's word, after a colon (bwrap::Params): zerod's word, as its own folder is.
fn under_profile(file: &Path, own: &(PathBuf, bool), task: &str, args: &[&str]) -> Vec<String> {
    let (file, folder) = (file.to_string_lossy(), own.0.to_string_lossy());
    let keychain = if own.1 { "open" } else { "closed" };
    let keychain = if cfg!(target_os = "linux") && !task.is_empty() { format!("{keychain}:{task}") } else { keychain.to_string() };
    let all = ["/bin/sh", "-c", START, &file, &folder, &keychain];
    all.iter().chain(args).map(|s| s.to_string()).collect()
}

/// A standalone Codex agent's command, for session `id`, as `login_shell` but through `adapter::codex_in_shell`: its
/// commands keep the PATH the standalone's set-up gives.
pub fn codex_shell(args: &[&str], permissions: Permissions, id: &str) -> Vec<String> {
    let env = crate::own::agent_env_file();
    match limits(permissions) {
        Ok(Some(file)) => {
            let all = under_profile(&file, &own_of(id), id, args);
            crate::adapter::codex_in_shell(env.as_deref(), &all.iter().map(String::as_str).collect::<Vec<_>>())
        }
        Ok(None) => crate::adapter::codex_in_shell(env.as_deref(), args),
        Err(why) => refusal(&why),
    }
}

/// zerod's own run of Codex in account home `home` (a sign-in, who it is, its usage, a server's sign-in): under the Auto
/// profile with that home its own, as its tasks run, since a task of the account's writes there. As given where this
/// zerod has no profiles; refused where it has and can't write one.
pub fn codex_own_run(argv: Vec<String>, home: &Path) -> Result<Vec<String>, String> {
    match under(armed(), standalone_profile(Permissions::Auto))? {
        Some(file) => Ok(wrapped(&file, &(home.to_path_buf(), false), &argv.iter().map(String::as_str).collect::<Vec<_>>())),
        None => Ok(argv),
    }
}

/// A command that only says why nothing runs: never with no limits where there should be some.
fn refusal(why: &str) -> Vec<String> {
    ["/bin/sh", "-c", "echo \"$1\" >&2; exit 78", "sh", why].map(String::from).to_vec()
}

/// A standalone Claude or OpenCode agent's command, for session `id`: under a profile written beside the standalone, made
/// fresh for its web port. Any other build's, or where the profile can't be written, as before.
pub fn login_shell(args: &[&str], permissions: Permissions, id: &str) -> Vec<String> {
    match limits(permissions) {
        Ok(Some(file)) => wrapped_task(&file, &own_of(id), id, args),
        Ok(None) => crate::adapter::login_shell(args),
        // A start is refused before this (daemon/start.rs); this is for any path that isn't.
        Err(why) => refusal(&why),
    }
}

/// Said when a task's profile can't be written: nothing of the task's runs until it can.
pub const NO_PROFILE: &str = "Zero couldn't write this task's profile (the file that limits what the task reaches), so it runs nothing \
                              for it. Check that Zero's folder can be written and the disk isn't full, then try again.";

/// The profile a task's process runs under: `profile` where this zerod has them (`on`), none where it doesn't; and
/// where it has them and the file couldn't be written, a refusal, never no limits.
pub fn under(on: bool, profile: Option<PathBuf>) -> Result<Option<PathBuf>, String> {
    match (on, profile) {
        (true, None) => Err(NO_PROFILE.into()),
        (true, profile) => Ok(profile),
        (false, _) => Ok(None),
    }
}

/// The profile a task with `permissions` runs under (`under`), written fresh; none for Full access, which the user gave it
/// to run as them with no limits.
pub fn limits(permissions: Permissions) -> Result<Option<PathBuf>, String> {
    match permissions {
        Permissions::Full => Ok(None),
        _ => under(armed(), profile_for(permissions)),
    }
}

/// Whether a task on a Keychain sign-in is refused (`keychain_check`). Off while the user's accounts are /login ones: turn
/// it on once they're tokens (`claude setup-token`), and a Claude task never reaches the Keychain.
pub const KEYCHAIN_REFUSED: bool = false;

/// Why a task on a Keychain sign-in can still reach the Keychain, and what to do about it: on the account's row.
pub const KEYCHAIN_OPEN: &str = "Its sign-in is in the Keychain, so its tasks can read the Keychain.";
pub const KEYCHAIN_CURE: &str = "Run claude setup-token and add the token.";

/// Whether a Claude task on `signin` (none: the user's ~/.claude) keeps its sign-in in the Keychain, which its profile
/// then leaves open: everything but a token or a key.
pub fn keychain_open(signin: Option<&crate::signins::SignIn>) -> bool {
    !signin.is_some_and(|s| matches!(s.kind, crate::signins::Kind::Token | crate::signins::Kind::ApiKey))
}

/// A Claude task's start on `signin`, refused when `refused` (KEYCHAIN_REFUSED) and it would reach the Keychain.
pub fn keychain_check(signin: Option<&crate::signins::SignIn>, refused: bool) -> Result<(), String> {
    match refused && keychain_open(signin) {
        true => Err(format!("{KEYCHAIN_OPEN} {KEYCHAIN_CURE}")),
        false => Ok(()),
    }
}

/// Said of a task below Full access on a machine with no sandbox (Daemon::unheld).
pub const NO_SANDBOX: &str = "This machine has no sandbox, so Zero can't hold a task to Auto or Unrestricted here: start it at Full access, which runs as you with no limits";

/// What holds this zerod's tasks in, for its pages (hello's `sandbox`): "seatbelt", the profile; "none", a standalone
/// with nothing to hold them in (`none`: Daemon::no_sandbox), where only Full access starts; "off", a build that never
/// held its tasks in (Zero's own, with its app).
pub fn sandbox(none: bool) -> &'static str {
    match (none, on()) {
        (true, _) => "none",
        (false, true) if cfg!(target_os = "macos") => "seatbelt",
        (false, true) => linux_kind().unwrap_or("none"),
        (false, false) => "off",
    }
}

/// Whether this zerod starts its agents under the profile: the standalone on macOS, and on Linux where bubblewrap makes
/// a task's view (bwrap::kind), unless `ZERO_NO_SEATBELT` is set.
pub fn on() -> bool {
    crate::own::STANDALONE && std::env::var_os("ZERO_NO_SEATBELT").is_none() && (cfg!(target_os = "macos") || linux_held())
}

fn linux_held() -> bool {
    linux_kind().is_some()
}

#[cfg(unix)]
fn linux_kind() -> Option<&'static str> {
    crate::bwrap::kind()
}

#[cfg(not(unix))]
fn linux_kind() -> Option<&'static str> {
    None
}

static ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// This zerod runs its Claude tasks under profiles from now on: said once by the real standalone as it starts
/// (main.rs), whether or not its folder could be set up. After it, a profile that can't be written is a refusal.
pub fn arm() {
    ARMED.store(true, std::sync::atomic::Ordering::SeqCst)
}

/// Whether this zerod runs its Claude tasks under profiles: armed (the real one), or given the folder its profiles
/// are written beside (`own::set_agent_env`: a check's daemon that set itself up as the real one does). Not `on()`
/// alone, which says only that this build can: a daemon that never set a folder up (a test's) has no profile to
/// write and none to miss.
pub fn armed() -> bool {
    on() && (ARMED.load(std::sync::atomic::Ordering::SeqCst) || crate::own::agent_env_file().is_some())
}

/// The profile's file for a task with `permissions`, written fresh; none where this zerod starts no agent under one.
pub fn profile_for(permissions: Permissions) -> Option<PathBuf> {
    standalone_profile(permissions)
}

fn standalone_profile(permissions: Permissions) -> Option<PathBuf> {
    if !on() {
        return None;
    }
    let beside = crate::own::agent_env_file()?.parent()?.to_path_buf();
    let exe = std::env::current_exe().and_then(|exe| exe.canonicalize()).ok()?;
    let bin = exe.parent()?.join("bin");
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let port = std::fs::read_to_string(crate::own::web_port_file(&beside)).ok().and_then(|p| p.trim().parse().ok());
    // Which file is zerod's choice, from the task's permissions: nothing in the agent's environment names it.
    let file = beside.join(match permissions {
        Permissions::Auto => "agent.sb",
        Permissions::Unrestricted => "agent-unrestricted.sb",
        Permissions::Full => return None,
    });
    let refused = crate::own::own_sockets().to_vec();
    let git = crate::git::folder().unwrap_or_else(|| beside.join("zerod"));
    let text = profile(&Places { home, beside: beside.clone(), port, exe, bin, refused, git }, permissions);
    // A name of its own per write: tasks given their servers at once write it together, and a shared name lost all but one.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let write = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temporary = file.with_extension(format!("sb.{}.{write}", std::process::id()));
    std::fs::write(&temporary, text).and_then(|_| std::fs::rename(&temporary, &file)).ok()?;
    Some(file)
}
