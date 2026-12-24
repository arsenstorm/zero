//! Dev servers Zero runs for tasks (`zero server`, build plan: saved-work/zero-dev-servers/PLAN.md). zerod owns each
//! one's lifetime, not the task's turn: started detached, as runs.rs starts the user's commands (a session of its own,
//! launchd's child), so a restart of zerod leaves it running and the next zerod adopts it by its pid. It runs under
//! its task's own limits (process::limits_of, the task's profile), so a server can do nothing its task can't: a task
//! writes the code it runs (its config, its package scripts). Restarted when it exits, failed after three exits in five
//! minutes, and stopped when asked or when its task is put away (daemon/servers.rs).
//!
//! What's here: a server's record, as clients see it and as `servers.json` keeps it; its port; and its start.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The ports Zero picks from when none is given: kept per server, so a restart keeps its link.
pub const PORTS: std::ops::Range<u16> = 41000..42000;
/// How often a server is looked at: whether it still runs, whether it listens yet.
pub const POLL: Duration = Duration::from_millis(500);
/// A server not listening this long after it started: its task is told, once.
pub const READY_WITHIN: Duration = Duration::from_secs(60);
/// The waits before each start again after an exit; a third exit within FAILED_WITHIN fails it.
pub const BACKOFF: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(5)];
pub const FAILED_WITHIN: Duration = Duration::from_secs(5 * 60);
/// Between asking a server to stop (SIGTERM, to its whole group) and making it.
pub const GRACE: Duration = Duration::from_secs(2);
/// The lines of its log a task is told with.
pub const TAIL: usize = 20;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Started, not listening yet.
    #[default]
    Starting,
    Running,
    /// Exited too often: left stopped until restarted.
    Failed,
    /// Being stopped or started again by an op: not the supervisor's to judge meanwhile.
    Stopping,
    /// A port Zero didn't start (`expose`): a name and a link, no process.
    Exposed,
}

/// What a task asks for: a name, a command and where it runs.
#[derive(Clone, Debug, Default)]
pub struct Spec {
    pub name: String,
    /// The command, through the task's login shell; `{port}` in it is the port.
    pub command: String,
    /// Its folder: the task's own unless given.
    pub cwd: Option<String>,
    pub port: Option<u16>,
    /// What says it's ready: a URL answering at all, else the port taking a connection.
    pub ready: Option<String>,
    /// Other names it's served under (zero.test, cut B).
    pub hosts: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: String,
    pub name: String,
    /// The task it's for, which may stop it, and whose being put away stops it.
    pub task: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub command: String,
    pub port: u16,
    #[serde(default)]
    pub ready: Option<String>,
    #[serde(default)]
    pub hosts: Vec<String>,
    pub state: State,
    /// Where the user opens it.
    pub link: String,
    /// Whether a task started it (under its limits) or the user (as they are).
    #[serde(default)]
    pub from_task: bool,
    /// Its process: the shell that waits on the command, and the group everything it started is in.
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub pgid: u32,
    /// When its process started (the kernel's seconds), so a pid used again after a reboot isn't taken for it.
    #[serde(default)]
    pub started: u64,
    /// Since when it runs, in milliseconds since 1970.
    #[serde(default)]
    pub since: i64,
    /// How many times it was started again after exiting.
    #[serde(default)]
    pub restarts: u32,
}

/// Every server this zerod runs, kept in `servers/servers.json` beside their logs.
pub struct Servers {
    dir: PathBuf,
    all: Mutex<Vec<Server>>,
}

impl Servers {
    pub fn open(home: &Path) -> Servers {
        let dir = home.join("servers");
        let all = std::fs::read(dir.join("servers.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        Servers { dir, all: Mutex::new(all) }
    }

    pub fn all(&self) -> Vec<Server> {
        self.all.lock().unwrap().clone()
    }

    pub fn get(&self, id: &str) -> Option<Server> {
        self.all.lock().unwrap().iter().find(|s| s.id == id).cloned()
    }

    pub fn named(&self, name: &str) -> Option<Server> {
        self.all.lock().unwrap().iter().find(|s| s.name == name).cloned()
    }

    /// Adds `server`, refused when its name is taken: names are this machine's, as its links are.
    pub fn add(&self, server: Server) -> Result<(), String> {
        server.hosts.iter().try_for_each(|host| checked_host(host))?;
        let mut all = self.all.lock().unwrap();
        for host in &server.hosts {
            let overlap = |h: &String| h == host || crate::local_names::matches(h, host) || crate::local_names::matches(host, h);
            if let Some(other) = all.iter().find(|s| s.hosts.iter().any(overlap)) {
                return Err(format!("{host} is {}'s name already: give yours another", other.name));
            }
        }
        if let Some(taken) = all.iter().find(|s| s.name == server.name) {
            return Err(if taken.task == server.task {
                format!("{} is already running: zero server restart {0}, or another name", server.name)
            } else {
                format!("{} is another task's server on this machine: give yours another name", server.name)
            });
        }
        all.push(server);
        self.keep(&all);
        Ok(())
    }

    /// Changes the server `id`, if it's still there: whether it was.
    pub fn update(&self, id: &str, change: impl FnOnce(&mut Server)) -> bool {
        let mut all = self.all.lock().unwrap();
        let Some(server) = all.iter_mut().find(|s| s.id == id) else { return false };
        change(server);
        self.keep(&all);
        true
    }

    pub fn remove(&self, id: &str) -> Option<Server> {
        let mut all = self.all.lock().unwrap();
        let at = all.iter().position(|s| s.id == id)?;
        let server = all.remove(at);
        self.keep(&all);
        let _ = std::fs::remove_file(self.exit_file(id));
        Some(server)
    }

    fn keep(&self, all: &[Server]) {
        let _ = std::fs::create_dir_all(&self.dir);
        let part = self.dir.join("servers.json.part");
        if std::fs::write(&part, serde_json::to_vec_pretty(all).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&part, self.dir.join("servers.json"));
        }
    }

    pub fn log_file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.log"))
    }

    fn exit_file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.exit"))
    }

    /// A port for a new server: `given` if it's free and no other server's, else refused with what holds it; none
    /// given, one of PORTS, the first free from a place its name picks.
    pub fn port_for(&self, name: &str, given: Option<u16>) -> Result<u16, String> {
        let taken: Vec<u16> = self.all.lock().unwrap().iter().map(|s| s.port).collect();
        if let Some(port) = given {
            if let Some(other) = self.all.lock().unwrap().iter().find(|s| s.port == port) {
                return Err(format!("Port {port} is in use by the server {}", other.name));
            }
            return if free(port) { Ok(port) } else { Err(format!("Port {port} is in use{}", holder(port))) };
        }
        let span = (PORTS.end - PORTS.start) as u64;
        let first = name.bytes().fold(5381u64, |h, b| h.wrapping_mul(33) ^ b as u64) % span;
        (0..span)
            .map(|step| PORTS.start + ((first + step) % span) as u16)
            .find(|port| !taken.contains(port) && free(*port))
            .ok_or_else(|| "No port free in 41000-41999".into())
    }

    /// Starts `argv` for the server `id` in `cwd` with `env`, detached from zerod: its pid, process group and when it
    /// started. What it prints is added to its log; how it ended lands in its exit file.
    #[cfg(unix)]
    pub fn launch(&self, id: &str, argv: &[String], cwd: &Path, env: &[(String, String)]) -> Result<(u32, u32, u64), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let (log, exit, pid) = (self.log_file(id), self.exit_file(id), self.dir.join(format!("{id}.pid")));
        let _ = std::fs::remove_file(&exit);
        let _ = std::fs::remove_file(&pid);
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&log) {
            use std::io::Write;
            let _ = writeln!(file, "--- started {} ---", now_ms());
        }
        // The command in the background of a shell that exits at once, as runs.rs: launchd takes it on. Its exit code
        // lands whole (written aside, then moved).
        let script = r#"( "$@" < /dev/null >> "$ZERO_LOG" 2>&1; echo $? > "$ZERO_EXIT.part"; mv "$ZERO_EXIT.part" "$ZERO_EXIT" ) & echo $! > "$ZERO_PID""#;
        let mut start = std::process::Command::new("/bin/sh");
        start
            .args(["-c", script, "sh"])
            .args(argv)
            .current_dir(cwd)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k, v)))
            .env("ZERO_LOG", &log)
            .env("ZERO_EXIT", &exit)
            .env("ZERO_PID", &pid)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        // A session and group of its own, so a stop reaches all it started (runs.rs).
        // Safety: setsid is async-signal-safe, and all the child does before exec.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut start, || {
                if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
            })
        };
        crate::process::expendable(&mut start);
        let mut starter = start.spawn().map_err(|e| format!("It didn't start: {e}"))?;
        let pgid = starter.id();
        if !starter.wait().is_ok_and(|s| s.success()) {
            return Err("It didn't start".into());
        }
        let pid: u32 = std::fs::read_to_string(&pid).ok().and_then(|p| p.trim().parse().ok()).ok_or("It didn't start")?;
        let _ = std::fs::remove_file(self.dir.join(format!("{id}.pid")));
        Ok((pid, pgid, crate::uses::info(pid as i32).map(|i| i.start_sec).unwrap_or(0)))
    }

    #[cfg(not(unix))]
    pub fn launch(&self, _: &str, _: &[String], _: &Path, _: &[(String, String)]) -> Result<(u32, u32, u64), String> {
        Err("Zero runs dev servers on macOS and Linux".into())
    }

    /// Whether the server's process still runs: no exit kept, and its pid the process it started as.
    pub fn alive(&self, server: &Server) -> bool {
        server.pid > 0
            && !self.exit_file(&server.id).exists()
            && crate::uses::info(server.pid as i32).is_some_and(|i| i.status != 5 && (server.started == 0 || i.start_sec == server.started))
    }

    /// The end of its log: `lines` lines, without Zero's own start lines unless `all`.
    pub fn tail(&self, id: &str, lines: usize, all: bool) -> String {
        let text = std::fs::read(self.log_file(id)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let kept: Vec<&str> = text.lines().filter(|l| all || !l.starts_with("--- started ")).collect();
        kept[kept.len().saturating_sub(lines)..].join("\n")
    }

    /// Stops its whole group: asked, then made to after GRACE.
    #[cfg(unix)]
    pub async fn stop(&self, server: &Server) {
        if server.pgid <= 1 || !self.alive(server) {
            return;
        }
        let group = -(server.pgid as i32);
        crate::sys::kill(group, crate::sys::SIGTERM);
        let until = tokio::time::Instant::now() + GRACE;
        while tokio::time::Instant::now() < until && self.alive(server) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        crate::sys::kill(group, crate::sys::SIGKILL);
        // Its waiting shell goes with the group; its exit is written by none, so it's gone when its pid is.
        for _ in 0..40 {
            if !self.alive(server) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    #[cfg(not(unix))]
    pub async fn stop(&self, _: &Server) {}

    /// How it ended, if it did and said.
    pub fn exit_code(&self, id: &str) -> Option<i32> {
        std::fs::read_to_string(self.exit_file(id)).ok()?.trim().parse().ok()
    }
}

/// Whether nothing listens on the port on loopback.
pub fn free(port: u16) -> bool {
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// What holds the port, as ` (pid 123, node)`, when lsof can say.
fn holder(port: u16) -> String {
    let Ok(out) = std::process::Command::new("lsof").args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-t"]).output() else {
        return String::new();
    };
    let Some(pid) = String::from_utf8_lossy(&out.stdout).lines().next().and_then(|p| p.trim().parse::<i32>().ok()) else {
        return String::new();
    };
    match crate::uses::info(pid) {
        Some(info) => format!(" (pid {pid}, {})", info.name()),
        None => format!(" (pid {pid})"),
    }
}

/// A name as part of a host name: lowercase letters, digits and hyphens, at most 40.
/// A `--host` name, or why it isn't one: a .test name (zero.test's are Zero's own), lower case, `*.` for every name
/// under one.
pub fn checked_host(host: &str) -> Result<(), String> {
    let bare = host.strip_prefix("*.").unwrap_or(host);
    let label = |l: &str| !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let zeros = bare == "zero.test" || bare.ends_with(".zero.test");
    match bare.ends_with(".test") && !zeros && bare.split('.').all(label) {
        true => Ok(()),
        false => Err(format!("{host} isn't a name Zero serves: give a .test name, such as app.test or *.app.test")),
    }
}

pub fn checked_name(name: &str) -> Result<String, String> {
    let ok = !name.is_empty()
        && name.len() <= 40
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-');
    if ok { Ok(name.to_string()) } else { Err(format!("`{name}` can't name a server: use lowercase letters, digits and hyphens")) }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Whether `ready` (a URL, else the port) answers: a connection taken, and for a URL any answer to a GET.
pub async fn ready(port: u16, ready: Option<&str>) -> bool {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (address, path, host) = match ready.and_then(parse_url) {
        Some((host, port, path)) => (format!("{host}:{port}"), path, host),
        None => (format!("127.0.0.1:{port}"), String::new(), String::new()),
    };
    let Ok(Ok(mut stream)) = tokio::time::timeout(Duration::from_secs(1), tokio::net::TcpStream::connect(&address)).await else {
        return false;
    };
    if ready.is_none() {
        return true;
    }
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).await.is_err() {
        return false;
    }
    let mut first = [0u8; 1];
    matches!(tokio::time::timeout(Duration::from_secs(2), stream.read(&mut first)).await, Ok(Ok(1)))
}

/// An http:// URL's host, port and path.
fn parse_url(url: &str) -> Option<(String, u16, String)> {
    let rest = url.strip_prefix("http://")?;
    let (authority, path) = rest.split_once('/').map_or((rest, "/".to_string()), |(a, p)| (a, format!("/{p}")));
    let (host, port) = authority.rsplit_once(':').map_or(Some((authority, 80)), |(h, p)| p.parse().ok().map(|p| (h, p)))?;
    Some((host.to_string(), port, path))
}
