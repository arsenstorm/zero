//! The standalone: zerod built with the `standalone` feature (build-dev/web/DIRECTION.md), which is Zero since the cut. It
//! keeps to ~/.zero and its own sockets, keeps its secrets in files there, and never touches the Keychain (but to read,
//! read-only, Claude Code's item of an account folder of its own: signins.rs `claude_items`) or launchd. It
//! listens on the devices' port (direct_path). `zerod serve` adds the web UI and its WebSocket bridge (web.rs).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// This build is the standalone.
pub const STANDALONE: bool = cfg!(feature = "standalone");

/// A build beside the user's Zero (Zero Dev's or the standalone): nothing of the user's own, no Keychain, no LaunchAgent.
pub const fn isolated() -> bool {
    cfg!(feature = "dev") || STANDALONE
}

/// The devices' direct path (tunnel.rs `listen`, `direct`): the user's own zerod's, the standalone's since it is Zero.
/// Never Zero Dev's, which would take the port from the user's Zero.
pub const fn direct_path() -> bool {
    !cfg!(feature = "dev")
}

/// Zero's folder in `home` for this build: ~/.zero, or Zero Dev's ~/.zero-dev. The standalone build is Zero now and keeps
/// the app's paths (~/.zero/zerod.sock, ~/.zero/zerod/zerod.lock): a zerod of the retired app that is started beside
/// it finds that socket answering or that lock held, and leaves (main.rs).
pub fn zero_dir(home: &Path) -> PathBuf {
    home.join(if cfg!(feature = "dev") { ".zero-dev" } else { ".zero" })
}

/// Whether `path` is in a Zero folder of any build, or one set aside (~/.zero, ~/.zero-dev, ~/.zero-old): what an
/// agent's shell sets CLAUDE_CONFIG_DIR or CODEX_HOME to, its account's folder there.
pub fn in_a_zero_folder(path: &Path) -> bool {
    path.components().any(|c| c.as_os_str().to_str().is_some_and(|name| name == ".zero" || name.starts_with(".zero-")))
}

/// Zero's folder in the account's HOME.
pub fn zero_home() -> PathBuf {
    zero_dir(Path::new(&std::env::var_os("HOME").unwrap_or_else(|| ".".into())))
}

/// The port `zerod serve` listens on unless told another.
pub const WEB_PORT: u16 = 47300;
/// Where `serve` notes the port it listens on: in its Zero folder (~/.zero, the parent of its zerod home), where
/// the user's Zero reads it so its browser tools keep off that console (browser::consoles).
pub fn web_port_file(zero_folder: &Path) -> PathBuf {
    zero_folder.join("web-port")
}

/// This machine's MagicDNS name while Tailscale serves the page (tailscale.rs), for browser::consoles.
pub fn web_tailnet_file(zero_folder: &Path) -> PathBuf {
    zero_folder.join("web-tailnet")
}

/// What `zerod serve` says when a Zero already runs on `socket`: how a browser pairs with that one (its page on this
/// Mac, at the port noted in `zero_folder` when there is one), never a dead end.
pub fn already_running(socket: &Path, zero_folder: &Path) -> String {
    let port = std::fs::read_to_string(web_port_file(zero_folder)).ok().and_then(|p| p.trim().parse::<u16>().ok());
    let page =
        port.map_or("Zero's page on this Mac".into(), |port| format!("Zero's page on this Mac (http://{}:{port})", crate::web::NAME));
    format!(
        "zerod: already running on {}. To pair a browser with it, open {page}, then Settings › Devices › Add device › Copy link, and open the link in that browser. It works once, for 5 minutes.",
        socket.display()
    )
}

static SOCKETS: OnceLock<[(String, String); 2]> = OnceLock::new();

/// The sockets this zerod serves, for its agents' `zero` (ZERO_SOCKET, ZERO_DAEMON): an isolated build's agents
/// would otherwise reach the user's own Zero. Set once, at start.
pub fn set_sockets(cli: &Path, daemon: &Path) {
    // Absolute: an agent runs in a folder of its own.
    let (cli, daemon) = (std::path::absolute(cli).unwrap_or(cli.into()), std::path::absolute(daemon).unwrap_or(daemon.into()));
    let _ = SOCKETS
        .set([("ZERO_SOCKET".into(), cli.to_string_lossy().into_owned()), ("ZERO_DAEMON".into(), daemon.to_string_lossy().into_owned())]);
}

static OWN_SOCKETS: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// zerod's own sockets, when its agents are given others that answer a task only (F1: the agents' socket,
/// server::serve_agents, and the agents' asks socket, cli::serve_for): what their profile refuses (seatbelt.rs). Set
/// once, at start.
pub fn set_own_sockets(sockets: &[&Path]) {
    let _ = OWN_SOCKETS.set(sockets.iter().map(|socket| std::path::absolute(socket).unwrap_or(socket.into())).collect());
}

/// What `set_own_sockets` set.
pub fn own_sockets() -> &'static [PathBuf] {
    OWN_SOCKETS.get().map(Vec::as_slice).unwrap_or_default()
}

/// What `set_sockets` set, for a session's environment (process.rs).
pub fn sockets() -> Vec<(String, String)> {
    SOCKETS.get().map(|s| s.to_vec()).unwrap_or_default()
}

/// The standalone's own Zero tools for its Claude agents (switch-audit.md 3.2, A1): the MCP server this binary serves on
/// this zerod's socket, and a plugin folder with the `zero@zero` plugin's skills alone. That plugin's own server is
/// the user's Zero's (`zerod mcp` on ~/.zero/zerod.sock), so its sessions turn it off (claude::settings).
#[derive(Clone, Debug)]
pub struct Tools {
    pub exe: String,
    pub socket: String,
    pub plugin: String,
    /// Its OpenCode agents' plugin package: the same check of shell commands as Claude's hook (`zero server check`).
    pub opencode: String,
}

static TOOLS: OnceLock<Tools> = OnceLock::new();

/// The tools for `exe` on `socket`, their plugin folder written in `folder`: skills only, no hooks, no MCP server.
pub fn tools_in(folder: &Path, exe: &Path, socket: &Path) -> std::io::Result<Tools> {
    let plugin = folder.join("plugin");
    let skills = [
        ("zero", include_str!("../../../plugin/skills/zero/SKILL.md")),
        ("merge-risk", include_str!("../../../plugin/skills/merge-risk/SKILL.md")),
    ];
    for (name, text) in skills {
        std::fs::create_dir_all(plugin.join("skills").join(name))?;
        std::fs::write(plugin.join("skills").join(name).join("SKILL.md"), text)?;
    }
    std::fs::create_dir_all(plugin.join(".claude-plugin"))?;
    let manifest = serde_json::json!({"name": "zero", "description": "Zero's skills for its agents", "skills": "./skills/"});
    std::fs::write(plugin.join(".claude-plugin/plugin.json"), manifest.to_string())?;
    // Inside the plugin folder, which the agents' profiles let them read (seatbelt.rs) and never write.
    let opencode = plugin.join("opencode");
    std::fs::create_dir_all(&opencode)?;
    std::fs::write(opencode.join("index.js"), include_str!("../../../plugin/opencode/index.js"))?;
    std::fs::write(opencode.join("package.json"), r#"{"name":"zero-servers","version":"1.0.0","type":"module","main":"index.js"}"#)?;
    let absolute = |path: &Path| std::path::absolute(path).unwrap_or(path.into()).to_string_lossy().into_owned();
    Ok(Tools { exe: absolute(exe), socket: absolute(socket), plugin: absolute(&plugin), opencode: absolute(&opencode) })
}

/// OpenCode's config on top of the user's, for the standalone's agents: its plugin (`Tools::opencode`), which OpenCode
/// adds to the user's own plugins. A config the user already gives in `OPENCODE_CONFIG_CONTENT` (`theirs`) is kept,
/// the plugin added to its "plugins" (comments and all, as OpenCode reads it); one that isn't a JSON object is left as it is, without the plugin, rather than
/// broken. None outside the standalone.
pub fn opencode_config(tools: Option<&Tools>, theirs: Option<&str>) -> Option<(String, String)> {
    let tools = tools?;
    let mut config: serde_json::Value = match theirs {
        Some(text) => serde_json::from_str(&crate::seatbelt::without_comments(text)).ok()?,
        None => serde_json::json!({}),
    };
    let plugins = config.as_object_mut()?.entry("plugins").or_insert_with(|| serde_json::json!([]));
    plugins.as_array_mut()?.push(tools.opencode.clone().into());
    Some(("OPENCODE_CONFIG_CONTENT".into(), config.to_string()))
}

/// Set once, at start.
pub fn set_tools(tools: Tools) {
    let _ = TOOLS.set(tools);
}

/// What `set_tools` set: none outside the standalone.
pub fn tools() -> Option<&'static Tools> {
    TOOLS.get()
}

static AGENT_ENV: OnceLock<String> = OnceLock::new();

/// The script a standalone's agents run after the user's shell set-up, which puts the installed `zero` first
/// (~/.local/bin): that one writes into ~/.zero. Claude Code is given it as CLAUDE_ENV_FILE and runs it ahead of every
/// Bash command; every agent's login shell runs it before the CLI starts (adapter::login_shell). It puts `bin`, where
/// the `zero` built from source beside the standalone is, first on PATH; with none there, a `zero` that refuses.
///
/// On Windows there is no shell set-up to run first and Claude Code's Bash is Git Bash, whose PATH is Windows' own: the
/// folder itself, put first on every agent's PATH (process::environment). Without a `zero.exe` in it, none.
#[cfg(windows)]
pub fn agent_env(_: &Path, bin: &Path) -> std::io::Result<PathBuf> {
    if bin.join("zero.exe").is_file() {
        Ok(bin.to_path_buf())
    } else {
        Err(std::io::Error::other(format!("no zero.exe in {}", bin.display())))
    }
}

#[cfg(unix)]
pub fn agent_env(folder: &Path, bin: &Path) -> std::io::Result<PathBuf> {
    let first = if bin.join("zero").is_file() {
        bin.to_path_buf()
    } else {
        let refusing = folder.join("no-zero");
        std::fs::create_dir_all(&refusing)?;
        let says = format!("#!/bin/sh\necho \"zerod: no zero built from source in \"{} >&2\nexit 127\n", quoted(bin));
        std::fs::write(refusing.join("zero"), says)?;
        crate::sys::set_mode(&refusing.join("zero"), 0o755)?;
        refusing
    };
    std::fs::create_dir_all(folder)?;
    let mut path = quoted(&first);
    if crate::seatbelt::on() && cfg!(target_os = "macos") {
        let sealed = folder.join("sealed");
        std::fs::create_dir_all(&sealed)?;
        for (name, script) in [("swift", SWIFT), ("brew", BREW)] {
            std::fs::write(sealed.join(name), script.replace("HERE", &quoted(&sealed)))?;
            crate::sys::set_mode(&sealed.join(name), 0o755)?;
        }
        path = format!("{path}:{}", quoted(&sealed));
    }
    let file = folder.join("agent-env.sh");
    std::fs::write(&file, format!("export PATH={path}:\"$PATH\"\n"))?;
    Ok(file)
}

/// `swift` for agents inside the standalone's profile (seatbelt.rs): SwiftPM sandboxes its manifests with `sandbox-exec`,
/// which can't start inside another profile, so its subcommands run with `--disable-sandbox`. Its own folder is named,
/// not found: the profile refuses the folders above it, so `pwd -P` can't.
#[cfg(unix)]
const SWIFT: &str = r#"#!/bin/sh
here=HERE
PATH=$(printf %s "$PATH" | tr ':' '\n' | grep -vxF "$here" | paste -sd: -)
case "$1" in
  build|test|run|package) sub=$1; shift; exec swift "$sub" --disable-sandbox "$@" ;;
esac
exec swift "$@"
"#;

/// `brew` for agents inside the profile (ZERO_SANDBOXED, from its start): Homebrew sandboxes its installs with
/// `sandbox-exec` too, and refuses to skip that in its default prefix, so an install fails with a dump that reads as no
/// network. It says what to do instead, with the command to give the user quoted as typed. Outside the profile (Codex and
/// OpenCode run this env file too), and for a dry run or help, it's Homebrew's.
#[cfg(unix)]
const BREW: &str = r#"#!/bin/sh
here=HERE
PATH=$(printf %s "$PATH" | tr ':' '\n' | grep -vxF "$here" | paste -sd: -)
q() { case "$1" in *[!A-Za-z0-9@%+=:,./_-]*|'') printf "'%s'" "$(printf %s "$1" | sed "s/'/'\\\\''/g")" ;; *) printf %s "$1" ;; esac; }
case "$1:$2" in bundle:|bundle:-*|bundle:install|bundle:upgrade) ;; bundle:*) exec brew "$@" ;; esac
case "$ZERO_SANDBOXED:$1" in
  1:install|1:instal|1:reinstall|1:upgrade|1:postinstall|1:post_install|1:bundle)
    for a in "$@"; do case "$a" in -n|--dry-run|-h|--help) exec brew "$@" ;; esac; done
    line=brew; for a in "$@"; do line="$line $(q "$a")"; done
    printf '%s\n' "brew $1 can't run inside a Zero task: Homebrew starts a sandbox of its own, and macOS refuses a sandbox inside another. The network isn't the cause. Ask the user to run it on their Mac: zero run $(q "$line") --why 'Homebrew installs fail inside a task'" >&2
    exit 69 ;;
esac
exec brew "$@"
"#;

/// `path` as one word in sh.
pub fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"))
}

/// The script `agent_env` wrote, for every session's environment. Set once, at start.
pub fn set_agent_env(file: &Path) {
    let _ = AGENT_ENV.set(file.to_string_lossy().into_owned());
}

/// What `set_agent_env` set, for every agent's login shell (adapter::login_shell).
pub fn agent_env_file() -> Option<PathBuf> {
    AGENT_ENV.get().filter(|_| cfg!(unix)).map(PathBuf::from)
}

/// What `set_agent_env` set, for a session's environment (process.rs).
pub fn agent_env_variable() -> Option<(String, String)> {
    AGENT_ENV.get().filter(|_| cfg!(unix)).map(|file| ("CLAUDE_ENV_FILE".into(), file.clone()))
}

/// Windows: the folder of the `zero` built beside the standalone, first on its agents' PATH (agent_env).
pub fn agent_bin() -> Option<PathBuf> {
    AGENT_ENV.get().filter(|_| cfg!(windows)).map(PathBuf::from)
}
