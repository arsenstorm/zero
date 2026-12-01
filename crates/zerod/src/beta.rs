//! zero-beta: zerod built with the `beta` feature, run beside the user's Zero (build-dev/web/DIRECTION.md). It keeps
//! to ~/.zero-beta and its own sockets, keeps its secrets in files there, and never touches the Keychain, launchd, the
//! devices' port or the relay. `zero-beta serve` adds the web UI and its WebSocket bridge (web.rs).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// This build is zero-beta.
pub const ON: bool = cfg!(feature = "beta");

/// A build beside the user's Zero (Zero Dev's or zero-beta): nothing of the user's own, no Keychain, no LaunchAgent,
/// no devices' port.
pub const fn isolated() -> bool {
    cfg!(feature = "dev") || ON
}

/// Zero's folder in `home` for this build: ~/.zero, ~/.zero-dev or ~/.zero-beta.
pub fn zero_dir(home: &Path) -> PathBuf {
    home.join(if ON {
        ".zero-beta"
    } else if cfg!(feature = "dev") {
        ".zero-dev"
    } else {
        ".zero"
    })
}

/// Whether `path` is in a Zero folder of any build (~/.zero, ~/.zero-dev, ~/.zero-beta): what an agent's shell sets
/// CLAUDE_CONFIG_DIR or CODEX_HOME to, its account's folder there.
pub fn in_a_zero_folder(path: &Path) -> bool {
    path.components().any(|c| [".zero", ".zero-dev", ".zero-beta"].iter().any(|name| c.as_os_str() == *name))
}

/// Zero's folder in the account's HOME.
pub fn zero_home() -> PathBuf {
    zero_dir(Path::new(&std::env::var_os("HOME").unwrap_or_else(|| ".".into())))
}

/// The port `zero-beta serve` listens on unless told another.
pub const WEB_PORT: u16 = 47300;
/// Where `serve` notes the port it listens on: in its Zero folder (~/.zero-beta, the parent of its zerod home), where
/// the user's Zero reads it so its browser tools keep off that console (browser::consoles).
pub fn web_port_file(zero_folder: &Path) -> PathBuf {
    zero_folder.join("web-port")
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

/// What `set_sockets` set, for a session's environment (process.rs).
pub fn sockets() -> Vec<(String, String)> {
    SOCKETS.get().map(|s| s.to_vec()).unwrap_or_default()
}

static AGENT_ENV: OnceLock<String> = OnceLock::new();

/// The script a zero-beta's agents run after the user's shell set-up, which puts the installed `zero` first
/// (~/.local/bin): that one writes into ~/.zero. Claude Code is given it as CLAUDE_ENV_FILE and runs it ahead of every
/// Bash command; every agent's login shell runs it before the CLI starts (adapter::login_shell). It puts `bin`, where
/// the `zero` built from source beside zero-beta is, first on PATH; with none there, a `zero` that refuses.
pub fn agent_env(folder: &Path, bin: &Path) -> std::io::Result<PathBuf> {
    let first = if bin.join("zero").is_file() {
        bin.to_path_buf()
    } else {
        let refusing = folder.join("no-zero");
        std::fs::create_dir_all(&refusing)?;
        let says = format!("#!/bin/sh\necho \"zero-beta: no zero built from source in \"{} >&2\nexit 127\n", quoted(bin));
        std::fs::write(refusing.join("zero"), says)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(refusing.join("zero"), std::fs::Permissions::from_mode(0o755))?;
        refusing
    };
    std::fs::create_dir_all(folder)?;
    let file = folder.join("agent-env.sh");
    std::fs::write(&file, format!("export PATH={}:\"$PATH\"\n", quoted(&first)))?;
    Ok(file)
}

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
    AGENT_ENV.get().map(PathBuf::from)
}

/// What `set_agent_env` set, for a session's environment (process.rs).
pub fn agent_env_variable() -> Option<(String, String)> {
    AGENT_ENV.get().map(|file| ("CLAUDE_ENV_FILE".into(), file.clone()))
}
