//! Tasks' dev servers (servers.rs): started under the task's limits, looked after while zerod runs, adopted by the
//! next one, and stopped when asked or when their task is put away.
//!
//! One unused for a while sleeps (the user, 2026-12-24: compute ran out of memory with ~63 dev servers agents left
//! running): no connection to its zero.test name (here or from a linked machine) and no turn in its task's tree for
//! the idle time (Settings › Machines, 15 minutes unless set), and it's stopped, its name and port kept. The next
//! connection to its name starts it again and waits for it to listen, so a first load is slow, not an error; a turn
//! starting in its tree starts it too, as its agent may reach it on its port. A request straight to its port outside
//! a turn isn't Zero's to see, so it finds it asleep: `zero server start --keep-alive` is for a server used that way.
//! Until names resolve here (`zero server setup`), a server's link is its port, so none sleeps.
//!
//! A server that ignores $PORT and listens on one it picks (vite's 5173) is found there while it starts: its port and
//! link become that one, read from its tree's listening sockets in its first minute. Its own port answering within
//! that minute takes it back (one slow to take $PORT that listened elsewhere first).
//!
//! A server an agent started on its own (`bun run dev &`) is taken in (`adopt_servers`): a process left running with
//! its task's ZERO_SESSION in its own environment (left.rs; launchd's child, so its tree leads nowhere) that listens
//! on a TCP port. It's reached on its port, never its name, so a connection open to it counts as use, names or not.
//! Its sleep is a stop; the next wake starts its command again in its folder under its task's limits, Zero's own from
//! then on, when that folder is its task's or a worker's; elsewhere it's forgotten and the task shows it was stopped.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, RwLock};

use tokio::time::Instant;

use crate::servers::{BACKOFF, FAILED_WITHIN, POLL, READY_WITHIN, Server, Spec, State, TAIL};

use super::Daemon;

/// How often a starting server's sockets are looked at for a port it picked itself (lsof, on macOS).
const PICKED_EVERY: std::time::Duration = std::time::Duration::from_secs(5);
/// How long a server goes unused before it sleeps, unless the user set it (Settings › Machines).
const IDLE: u64 = 15;
/// What the user set (budget.rs follows it): none, the default; 0, never.
static IDLE_MINUTES: RwLock<Option<u64>> = RwLock::new(None);
/// Connections to each port through its name (local_names.rs): how many are open, and when the last opened or closed.
static IN_USE: LazyLock<Mutex<HashMap<u16, (usize, Instant)>>> = LazyLock::new(Default::default);

/// A connection to a server's port, counted while it's open: one open (a page's live reload) keeps it awake.
pub struct InUse(u16);

impl InUse {
    fn new(port: u16) -> InUse {
        let mut all = IN_USE.lock().unwrap();
        let entry = all.entry(port).or_insert((0, Instant::now()));
        *entry = (entry.0 + 1, Instant::now());
        InUse(port)
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        if let Some(entry) = IN_USE.lock().unwrap().get_mut(&self.0) {
            *entry = (entry.0.saturating_sub(1), Instant::now());
        }
    }
}

/// Since when nothing used `port` (none open, the last closed then), or `ran` if that's later: none while one is open.
fn unused_since(port: u16, ran: Instant) -> Option<Instant> {
    match IN_USE.lock().unwrap().get(&port) {
        Some((open, _)) if *open > 0 => None,
        Some((_, last)) => Some((*last).max(ran)),
        None => Some(ran),
    }
}

/// `port` in use now: what's open to it read from its sockets (a server taken in, reached on its port).
fn used_now(port: u16) {
    IN_USE.lock().unwrap().entry(port).or_insert((0, Instant::now())).1 = Instant::now();
}

impl Daemon {
    /// The idle time the user set for servers here (minutes; 0, never), or the default for none.
    // ponytail: one setting per process, as one zerod runs per machine; per daemon if tests ever need two at once.
    pub fn set_server_idle_minutes(minutes: Option<u64>) {
        *IDLE_MINUTES.write().unwrap() = minutes
    }

    fn server_idle() -> Option<std::time::Duration> {
        let minutes = IDLE_MINUTES.read().unwrap().unwrap_or(IDLE);
        (minutes > 0).then(|| std::time::Duration::from_secs(minutes * 60))
    }

    /// A connection to the server on `port` (local_names.rs: a request to its name here, or from a linked machine),
    /// counted while what's given back is held. One asleep is started first and waited for until it listens.
    pub async fn reach_server(&self, port: u16) -> InUse {
        let in_use = InUse::new(port);
        let Some(mut server) = self.servers.all().into_iter().find(|s| s.port == port && s.state != State::Exposed) else { return in_use };
        let until = Instant::now() + READY_WITHIN;
        // Going to sleep (or restarted) as it came: woken once it's down.
        while server.state == State::Stopping && Instant::now() < until {
            tokio::time::sleep(POLL / 5).await;
            let Some(now) = self.servers.get(&server.id) else { return in_use };
            server = now;
        }
        self.wake_server(&server, "a request to its name");
        while Instant::now() < until && self.servers.get(&server.id).is_some_and(|s| s.state == State::Starting) {
            tokio::time::sleep(POLL / 5).await;
        }
        in_use
    }

    /// Starts the server again if it's asleep. Many at once (a page's first load): the first to find it asleep starts it.
    /// A tool's daemon or an agent CLI's service is never started again: forgotten instead.
    fn wake_server(&self, server: &Server, why: &str) {
        if server.asleep && runs_tool(server) {
            self.servers.remove(&server.id);
            return;
        }
        let mut woke = false;
        self.servers.update(&server.id, |s| woke = std::mem::replace(&mut s.asleep, false));
        if woke && let Err(error) = self.launch_server(&server.id) {
            self.servers.update(&server.id, |s| s.state = State::Failed);
            self.tell_from_zero(&server.task, &format!("The server {} didn't start again for {why}: {error}", server.name));
        }
    }

    /// Whether a turn is under way in `task`'s tree (its lead's, its workers', theirs).
    fn tree_turning(&self, task: &str) -> bool {
        let list = self.list();
        let parents: HashMap<String, Option<String>> = list.iter().map(|c| (c.id.clone(), c.parent.clone())).collect();
        let root = root_of(&parents, task);
        list.iter()
            .any(|c| matches!(c.status, crate::model::Status::Working | crate::model::Status::Waiting) && root_of(&parents, &c.id) == root)
    }

    /// Stops the server `id` for going unused: its process and all it started, its record kept, asleep. One taken in
    /// that Zero can't start again is forgotten, and its task shows it was stopped.
    pub async fn sleep_server(&self, id: &str) {
        let Some(server) = self.servers.get(id) else { return };
        self.servers.update(id, |s| s.state = State::Stopping);
        self.servers.stop(&server).await;
        if server.adopted && !self.may_start_again(&server) {
            self.servers.remove(id);
            self.notice(
                &server.task,
                &format!(
                    "Zero stopped {}, a server on port {} this task started on its own in {}, after it went unused. Zero can't start it again from there: `zero server start` runs one it can.",
                    server.name, server.port, server.cwd
                ),
            );
            return;
        }
        self.servers.update(id, |s| (s.asleep, s.state) = (true, State::Starting));
    }

    /// The port a starting server listens on instead of its own (`vite` keeps its 5173 whatever $PORT says): the lowest
    /// its tree listens on that no other server here has, if it doesn't listen on its own. Taken for the first minute
    /// only provisionally (supervise): its own answering later wins.
    fn picked_port(&self, server: &Server) -> Option<u16> {
        let pids: Vec<i32> = crate::left::tree(server.pid as i32).into_iter().map(|(p, _)| p).collect();
        let ports: Vec<u16> = crate::servers::listening(&pids).into_iter().map(|(_, port)| port).collect();
        let others: Vec<u16> = self.servers.all().iter().filter(|s| s.id != server.id).map(|s| s.port).collect();
        if ports.contains(&server.port) {
            return None;
        }
        ports.into_iter().filter(|port| !others.contains(port)).min()
    }

    /// Whether `task` may run a server in folder `real` (canonical): a folder of its tree, or a worktree of a repository
    /// one of them is in (`git worktree add ../wt`). Anywhere for a Full access task, which runs anything anywhere already.
    pub fn runs_in_tree(&self, task: &str, real: &Path) -> bool {
        if self.get(task).is_some_and(|c| c.permissions == crate::model::Permissions::Full) {
            return true;
        }
        let repository = crate::git::common_dir(real);
        let ours = |folder: &PathBuf| real.starts_with(folder) || repository.is_some() && crate::git::common_dir(folder) == repository;
        self.tree_folders(task).iter().any(ours)
    }

    /// Whether a server taken in may be started again by Zero: its command known, in a folder where a task's
    /// `zero server start` may run one (`runs_in_tree`).
    fn may_start_again(&self, server: &Server) -> bool {
        let real = Path::new(&server.cwd).canonicalize();
        !server.command.is_empty() && !runs_tool(server) && real.is_ok_and(|real| self.runs_in_tree(&server.task, &real))
    }

    /// Takes in as their tasks' servers the processes in `found` (left.rs: what each task left running) that an
    /// agent's command let go to launchd with the task's ZERO_SESSION in their own environment (a process group
    /// shared with one isn't enough to stop it unasked), and that listen on a TCP port (theirs or one they started).
    /// What's a server, or holds one, leaves `found`: shown with the task's servers, not as left running. The sockets
    /// are looked at only when `look` (one look for them all, every few looks: it's lsof on macOS).
    pub fn adopt_servers(&self, found: &mut std::collections::BTreeMap<String, Vec<crate::left::Thing>>, look: bool) {
        let all = self.servers.all();
        let pids: std::collections::HashSet<i32> =
            all.iter().filter(|s| s.pid > 0 && !s.asleep && self.servers.alive(s)).map(|s| s.pid as i32).collect();
        // A server, or what one taken in runs under (a shell waiting on it).
        let holds =
            |thing: &crate::left::Thing| thing.pid().is_some_and(|pid| crate::left::tree(pid).iter().any(|(p, _)| pids.contains(p)));
        if !pids.is_empty() {
            found.values_mut().for_each(|things| things.retain(|thing| !holds(thing)));
        }
        let candidates: Vec<Candidate> = if look {
            found.iter().flat_map(|(task, things)| things.iter().flat_map(|thing| candidates(task, thing))).collect()
        } else {
            vec![]
        };
        if !candidates.is_empty() {
            self.adopt_candidates(candidates, &all, found);
        }
        found.retain(|_, things| !things.is_empty());
    }

    /// Takes in each of `candidates` that listens, on a port no server here has, and takes what it's found under out
    /// of `found`.
    fn adopt_candidates(
        &self, candidates: Vec<Candidate>, all: &[Server], found: &mut std::collections::BTreeMap<String, Vec<crate::left::Thing>>,
    ) {
        let listening = crate::servers::listening(&candidates.iter().flat_map(|c| c.tree.iter().copied()).collect::<Vec<_>>());
        for c in candidates {
            // ponytail: the lowest port its tree listens on (vite's 5173 before workerd's 8787); a choice per server if
            // one listens on several that matter.
            let Some(port) = listening.iter().filter(|(pid, _)| c.tree.contains(pid)).map(|(_, port)| *port).min() else { continue };
            if all.iter().any(|s| s.port == port) {
                continue;
            }
            let cwd = crate::servers::folder_of(c.pid).unwrap_or_default();
            let server = Server {
                id: crate::ask::new_id(),
                name: adopted_name(&cwd, port),
                task: c.task.clone(),
                command: c.args.iter().map(|a| super::terminals::quoted(a)).collect::<Vec<_>>().join(" "),
                cwd,
                port,
                state: State::Running,
                link: format!("http://localhost:{port}"),
                from_task: true,
                pid: c.pid as u32,
                pgid: if c.group { c.pid as u32 } else { 0 },
                started: c.started,
                since: c.started as i64 * 1000,
                adopted: true,
                ..Default::default()
            };
            if self.servers.add(server.clone()).is_ok() {
                self.supervise(server.id);
                if let Some(things) = found.get_mut(&c.task) {
                    things.retain(|t| t.pid() != Some(c.thing));
                }
            }
        }
    }

    /// Starts `spec` for `task`: in its folder or one of its workers' when a task asks (`from_task`), under its
    /// limits. Its record, starting.
    pub fn start_server(&self, task: &str, spec: Spec, from_task: bool) -> Result<Server, String> {
        let conversation = self.get(task).ok_or_else(|| format!("No session {task}"))?;
        let name = crate::servers::checked_name(spec.name.trim())?;
        if spec.command.trim().is_empty() {
            return Err("Start it with which command? zero server start NAME -- command".into());
        }
        let cwd = PathBuf::from(spec.cwd.clone().unwrap_or_else(|| conversation.cwd.clone()));
        let real = cwd.canonicalize().map_err(|_| format!("Its folder isn't there: {}", cwd.display()))?;
        if from_task && !self.runs_in_tree(task, &real) {
            return Err(format!(
                "A task's server runs in its own folder, one of its workers' folders or a worktree of their repositories, not {}",
                cwd.display()
            ));
        }
        if self.servers.named(&name).is_some() {
            return Err(format!("{name} is already a server on this machine: zero server restart {name}, or another name"));
        }
        let port = self.servers.port_for(&name, spec.port)?;
        let server = Server {
            id: crate::ask::new_id(),
            name,
            task: task.to_string(),
            cwd: real.to_string_lossy().into_owned(),
            command: spec.command,
            port,
            ready: spec.ready,
            hosts: spec.hosts,
            link: format!("http://localhost:{port}"),
            from_task,
            keep_alive: spec.keep_alive,
            ..Default::default()
        };
        self.servers.add(server.clone())?;
        if let Err(why) = self.launch_server(&server.id) {
            self.servers.remove(&server.id);
            return Err(why);
        }
        self.supervise(server.id.clone());
        Ok(self.linked(self.servers.get(&server.id).unwrap_or(server)))
    }

    /// Gives a port Zero didn't start a name and a link (`zero server expose`): the user's, or a Full-access task's.
    pub fn expose_server(&self, task: &str, name: &str, port: u16, hosts: Vec<String>, from_task: bool) -> Result<Server, String> {
        let conversation = self.get(task).ok_or_else(|| format!("No session {task}"))?;
        if from_task && conversation.permissions != crate::model::Permissions::Full {
            return Err("Only the user, or a task with Full access, exposes a port Zero didn't start".into());
        }
        if crate::local_names::zeros(port) {
            return Err(format!("Port {port} is Zero's own"));
        }
        let name = crate::servers::checked_name(name.trim())?;
        let server = Server {
            id: crate::ask::new_id(),
            name,
            task: task.to_string(),
            port,
            hosts,
            state: State::Exposed,
            link: format!("http://localhost:{port}"),
            from_task,
            since: crate::servers::now_ms(),
            ..Default::default()
        };
        self.servers.add(server.clone())?;
        self.supervise(server.id.clone());
        Ok(self.linked(server))
    }

    /// The servers `task`'s tree has (its lead's, its own, its workers'), or every one.
    pub fn servers(&self, task: Option<&str>) -> Vec<Server> {
        let all = self.servers.all().into_iter().map(|s| self.linked(s));
        let Some(task) = task else { return all.collect() };
        let parents = self.parents();
        let root = root_of(&parents, task);
        all.filter(|s| root_of(&parents, &s.task) == root).collect()
    }

    /// The port of the server here that has `name` (its own, `<server>.<machine>.zero.test`, or one of its hosts).
    pub fn server_at(&self, name: &str) -> Option<u16> {
        let machine = crate::local_names::machine();
        let own = |s: &Server| format!("{}.{machine}.zero.test", s.name);
        let all = self.servers.all();
        all.iter().find(|s| own(s) == name || s.hosts.iter().any(|h| crate::local_names::matches(h, name))).map(|s| s.port)
    }

    /// `server` with its link as it is now: its name once names resolve here.
    fn linked(&self, mut server: Server) -> Server {
        let name = format!("{}.{}.zero.test", server.name, crate::local_names::machine());
        server.link = self.names.link(&name, server.port);
        server
    }

    /// The end of its log.
    pub fn server_logs(&self, task: &str, name: &str, lines: usize, all: bool) -> Result<String, String> {
        let server = self.server_named(task, name, true)?;
        Ok(self.servers.tail(&server.id, lines, all))
    }

    /// Starts it again now, its exits forgotten.
    pub async fn restart_server(&self, task: &str, name: &str, from_task: bool) -> Result<Server, String> {
        let server = self.controlled(task, name, from_task)?;
        if server.state == State::Exposed {
            return Err(format!("{name} isn't Zero's to start: it only names port {}", server.port));
        }
        self.servers.update(&server.id, |s| s.state = State::Stopping);
        self.servers.stop(&server).await;
        self.servers.update(&server.id, |s| s.restarts = 0);
        self.launch_server(&server.id)?;
        Ok(self.servers.get(&server.id).unwrap_or(server))
    }

    /// Stops it, everything it started, and forgets it. An exposed port is only forgotten: its process isn't Zero's.
    pub async fn stop_server(&self, task: &str, name: &str, from_task: bool) -> Result<(), String> {
        let server = self.controlled(task, name, from_task)?;
        self.servers.update(&server.id, |s| s.state = State::Stopping);
        if server.state != State::Exposed {
            self.servers.stop(&server).await;
        }
        self.servers.remove(&server.id);
        Ok(())
    }

    /// Every server kept, looked after again: as zerod starts, those still running adopted, those not started again
    /// (a reboot), those whose task is gone stopped.
    pub(super) fn carry_on_servers(&self) {
        for server in self.servers.all() {
            self.supervise(server.id);
        }
    }

    /// The server `name` that `task`'s tree sees (any, for the user).
    fn server_named(&self, task: &str, name: &str, from_task: bool) -> Result<Server, String> {
        self.servers
            .named(name.trim())
            .filter(|s| !from_task || self.servers(Some(task)).iter().any(|seen| seen.id == s.id))
            .ok_or_else(|| format!("No server {name}: zero server list"))
    }

    /// The server `name`, if `task` may stop or restart it: its own or a worker's (any, for the user).
    fn controlled(&self, task: &str, name: &str, from_task: bool) -> Result<Server, String> {
        let server = self.server_named(task, name, from_task)?;
        if from_task && !self.under(task, &server.task) {
            return Err(format!("{name} is another task's server: that task, or the user, stops it"));
        }
        Ok(server)
    }

    /// The real folders of `task` and the tasks under it.
    fn tree_folders(&self, task: &str) -> Vec<PathBuf> {
        let list = self.list();
        list.iter().filter(|c| self.under(task, &c.id)).filter_map(|c| Path::new(&c.cwd).canonicalize().ok()).collect()
    }

    fn parents(&self) -> HashMap<String, Option<String>> {
        self.list().into_iter().map(|c| (c.id, c.parent)).collect()
    }

    /// Starts the server `id`'s command under its task's limits: its record, starting.
    fn launch_server(&self, id: &str) -> Result<(), String> {
        let server = self.servers.get(id).ok_or("It's gone")?;
        let conversation = self.get(&server.task).ok_or_else(|| format!("No session {}", server.task))?;
        let profile = match crate::process::limits_of(&conversation, server.from_task).map(crate::seatbelt::limits) {
            Some(Err(why)) => return Err(why),
            Some(Ok(profile)) => profile,
            None => None,
        };
        let command = server.command.replace("{port}", &server.port.to_string());
        let argv = crate::process::shell_command(&command, profile.as_deref(), &server.task);
        let cwd = PathBuf::from(&server.cwd);
        let mut env = crate::process::environment(std::env::vars(), &server.task);
        env.extend(crate::git::variables(&cwd));
        env.extend([
            ("PORT".to_string(), server.port.to_string()),
            ("ZERO_SERVER_PORT".to_string(), server.port.to_string()),
            ("ZERO_SERVER".to_string(), server.name.clone()),
            // vite refuses a Host it doesn't know (6.0.9 and later read this): its zero.test names are its own.
            ("__VITE_ADDITIONAL_SERVER_ALLOWED_HOSTS".to_string(), ".zero.test".to_string()),
        ]);
        let (pid, pgid, started) = self.servers.launch(id, &argv, &cwd, &env)?;
        self.servers.update(id, |s| {
            (s.pid, s.pgid, s.started, s.since, s.state, s.asleep) = (pid, pgid, started, crate::servers::now_ms(), State::Starting, false);
            s.adopted = false;
        });
        Ok(())
    }

    /// Looks after the server `id` while zerod runs: started again when it exits (failed after the third exit within
    /// FAILED_WITHIN), running once it listens, its task told once if it doesn't within READY_WITHIN, and stopped
    /// once its task is put away.
    fn supervise(&self, id: String) {
        let me = self.me.clone();
        tokio::spawn(async move {
            let mut exits: Vec<tokio::time::Instant> = vec![];
            let (mut pid, mut since, mut told) = (None, tokio::time::Instant::now(), false);
            // When its sockets were last looked at for a port it picked itself, and its own port while it's on that one.
            let (mut probed, mut own) = (tokio::time::Instant::now(), None);
            // When a turn last ran in its task's tree, or names last didn't resolve here: unused counts from then.
            let mut turned = tokio::time::Instant::now();
            // Taken in by a zerod before its kind was known as no dev server (TOOL_DAEMONS, AGENT_CLIS), or started again
            // by a wake as a server of Zero's from such a record: forgotten, left running, never started again.
            let process = |server: &Server| crate::uses::arguments(server.pid as i32).is_some_and(|(args, _)| tool_daemon(&args));
            if let Some(daemon) = me.upgrade()
                && let Some(server) = daemon.servers.get(&id)
                && (runs_tool(&server) || server.adopted && process(&server))
            {
                daemon.servers.remove(&id);
                return;
            }
            loop {
                let Some(daemon) = me.upgrade() else { return };
                let Some(server) = daemon.servers.get(&id) else { return };
                // Put away (or gone), or left half stopped by a zerod that ended: stopped and forgotten.
                if daemon.session(&server.task).is_err() || (pid.is_none() && server.state == State::Stopping) {
                    if server.state != State::Exposed {
                        daemon.servers.stop(&server).await;
                    }
                    daemon.servers.remove(&id);
                    return;
                }
                // Taken in, it ended on its own (its agent stopped it): forgotten, not started again.
                if server.adopted && !server.asleep && server.state != State::Stopping && !daemon.servers.alive(&server) {
                    daemon.servers.remove(&id);
                    return;
                }
                let turning = daemon.tree_turning(&server.task);
                // Names don't resolve here: its link is localhost, whose use Zero doesn't see and which can't wake it,
                // so it counts as used, and once they resolve it has the idle time from then. One taken in is reached
                // on its port either way, its use read from its sockets below.
                if turning || (!daemon.names.resolving() && !server.adopted) {
                    turned = tokio::time::Instant::now();
                }
                // Asleep: a request to its name (reach_server) or a turn in its tree starts it, a fresh start below.
                if server.asleep {
                    if turning {
                        daemon.wake_server(&server, "a turn of its task's");
                    }
                    drop(daemon);
                    tokio::time::sleep(POLL).await;
                    continue;
                }
                // Started again by an op (restart): a fresh start.
                if pid != Some(server.pid) {
                    (pid, since, told, probed, own) =
                        (Some(server.pid), tokio::time::Instant::now(), false, tokio::time::Instant::now(), None);
                    exits.clear();
                }
                if matches!(server.state, State::Exposed | State::Failed | State::Stopping) {
                    drop(daemon);
                    tokio::time::sleep(POLL).await;
                    continue;
                }
                if !daemon.servers.alive(&server) {
                    let now = tokio::time::Instant::now();
                    exits.retain(|at| now.duration_since(*at) < FAILED_WITHIN);
                    exits.push(now);
                    if exits.len() > BACKOFF.len() {
                        daemon.servers.update(&id, |s| s.state = State::Failed);
                        let code = daemon.servers.exit_code(&id).map(|c| format!(" (last exit {c})")).unwrap_or_default();
                        daemon.tell_from_zero(
                            &server.task,
                            &format!(
                                "The server {} exited {} times in five minutes{code}, so Zero stopped starting it. Its log ends:\n{}\nFix it, then `zero server restart {0}`.",
                                server.name,
                                exits.len(),
                                daemon.servers.tail(&id, TAIL, false)
                            ),
                        );
                        continue;
                    }
                    drop(daemon);
                    tokio::time::sleep(BACKOFF[exits.len() - 1]).await;
                    let Some(daemon) = me.upgrade() else { return };
                    // Stopped or started again meanwhile: the op's.
                    if daemon.servers.get(&id).is_none_or(|s| s.state == State::Stopping || Some(s.pid) != pid) {
                        continue;
                    }
                    daemon.servers.update(&id, |s| s.restarts += 1);
                    if let Err(why) = daemon.launch_server(&id) {
                        daemon.servers.update(&id, |s| s.state = State::Failed);
                        daemon.tell_from_zero(&server.task, &format!("The server {} didn't start again: {why}", server.name));
                    }
                    pid = daemon.servers.get(&id).map(|s| s.pid);
                    continue;
                }
                if server.state == State::Starting {
                    drop(daemon);
                    let ready = crate::servers::ready(server.port, server.ready.as_deref()).await;
                    let Some(daemon) = me.upgrade() else { return };
                    if ready {
                        daemon.servers.update(&id, |s| s.state = State::Running);
                    } else if probed.elapsed() >= PICKED_EVERY
                        && since.elapsed() < READY_WITHIN
                        && let Some(port) = {
                            probed = tokio::time::Instant::now();
                            daemon.picked_port(&server)
                        }
                    {
                        own = own.or(Some(server.port));
                        daemon.servers.update(&id, |s| (s.port, s.link) = (port, format!("http://localhost:{port}")));
                    } else if !told && since.elapsed() >= READY_WITHIN {
                        told = true;
                        let what = server.ready.clone().unwrap_or_else(|| format!("port {}", server.port));
                        daemon.tell_from_zero(
                            &server.task,
                            &format!(
                                "The server {} isn't ready after a minute: nothing answers on {what}. Its log ends:\n{}",
                                server.name,
                                daemon.servers.tail(&id, TAIL, false)
                            ),
                        );
                    }
                } else if let Some(given) = own {
                    // On a port it picked: until READY_WITHIN, its own port answering wins (one slow to take $PORT that
                    // listened elsewhere first, an asset server); after that, the picked one is its port.
                    drop(daemon);
                    if since.elapsed() >= READY_WITHIN {
                        own = None;
                    } else if crate::servers::ready(given, None).await {
                        own = None;
                        let Some(daemon) = me.upgrade() else { return };
                        daemon.servers.update(&id, |s| (s.port, s.link) = (given, format!("http://localhost:{given}")));
                    }
                } else if !server.keep_alive
                    && !turning
                    && let Some(idle) = Self::server_idle()
                    && unused_since(server.port, since.max(turned)).is_some_and(|at| at.elapsed() >= idle)
                {
                    // Taken in: a connection open to its port (a page's live reload) is use, the idle time again from now.
                    if server.adopted && crate::servers::connected(server.port) {
                        used_now(server.port);
                    } else {
                        daemon.sleep_server(&id).await;
                        continue;
                    }
                } else {
                    drop(daemon);
                }
                tokio::time::sleep(POLL).await;
            }
        });
    }
}

/// Background services a build or tool starts for itself (sccache's compile server, which Zero's shared build cache
/// routes Rust builds through; adb's; Gradle's and Kotlin's daemons; watchman): long-running and listening, but every
/// build's, not a task's dev server. Matched on any word of the command: its name (`sccache`) or its last dotted part
/// (a Java main class).
const TOOL_DAEMONS: [&str; 5] = ["sccache", "adb", "GradleDaemon", "KotlinCompileDaemon", "watchman"];
/// The agent CLIs Zero runs: a command can start one's own background service (`opencode serve --service`), which
/// outlives it and is the user's, not a task's dev server. Matched on the program only (or the script an interpreter
/// runs, `node …/bin/opencode`), so a server with a folder of that name in its arguments isn't taken for one.
const AGENT_CLIS: [&str; 3] = ["opencode", "codex", "claude"];

/// Whether `args` run one of TOOL_DAEMONS or AGENT_CLIS.
fn tool_daemon(args: &[String]) -> bool {
    let words = |arg: &String| {
        let name = arg.rsplit('/').next().unwrap_or(arg).to_string();
        [name.split('.').next().unwrap_or_default().to_string(), name.rsplit('.').next().unwrap_or_default().to_string()]
    };
    args.iter().flat_map(words).any(|w| TOOL_DAEMONS.contains(&w.as_str()))
        || args.iter().take(2).flat_map(words).any(|w| AGENT_CLIS.contains(&w.as_str()))
}

/// Whether a server's recorded command runs one of TOOL_DAEMONS or AGENT_CLIS.
fn runs_tool(server: &Server) -> bool {
    tool_daemon(&crate::left::words(&server.command))
}

/// A process left running that may be its task's server, before its sockets are looked at.
struct Candidate {
    task: String,
    /// The thing left running it's found under: itself, or a shell waiting on it.
    thing: i32,
    pid: i32,
    started: u64,
    group: bool,
    args: Vec<String>,
    /// It and everything it started: any of them may be what listens (`bun run dev`, its node, its workerd).
    tree: Vec<i32>,
}

/// What in `thing` may be `task`'s server: `thing` itself when launchd has it and its own environment has the task's
/// ZERO_SESSION, and isn't one of Zero's own detached commands (a watch, a run: they keep an exit file) or servers,
/// nor a tool's daemon. macOS keeps Apple's own programs' environments to themselves, so a shell or another of
/// theirs waiting on the server (`sh -c 'cd wt && bun run dev'`) is looked through, to the first processes under it
/// whose environment can be read: those are what's taken in and stopped, never the shell, whose own isn't known. A
/// shell only: anything else hidden (Terminal, which runs the user's login and a task's CLI under it) is no one's.
fn candidates(task: &str, thing: &crate::left::Thing) -> Vec<Candidate> {
    let Some(root) = thing.pid() else { return vec![] };
    if crate::uses::info(root).is_none_or(|i| i.ppid != 1) {
        return vec![];
    }
    let marker = format!("ZERO_SESSION={task}");
    let (mut found, mut stack) = (vec![], vec![(root, 0)]);
    while let Some((pid, depth)) = stack.pop() {
        let Some((args, env)) = crate::uses::arguments(pid) else { continue };
        if env.is_empty() {
            if depth < 4 && crate::left::shell(&args) {
                stack.extend(crate::uses::children(pid).into_iter().map(|child| (child, depth + 1)));
            }
            continue;
        }
        let zeros = env.iter().any(|v| v.starts_with("ZERO_EXIT=") || v.starts_with("ZERO_SERVER="));
        if !env.contains(&marker) || zeros || tool_daemon(&args) {
            continue;
        }
        let Some(info) = crate::uses::info(pid) else { continue };
        let tree = crate::left::tree(pid).into_iter().map(|(p, _)| p).collect();
        found.push(Candidate {
            task: task.to_string(),
            thing: root,
            pid,
            started: info.start_sec,
            group: info.pgid == pid as u32,
            args,
            tree,
        });
    }
    found
}

/// A name for a server taken in: its folder's, made a server name, and its port (`kk-review-3212`).
fn adopted_name(cwd: &str, port: u16) -> String {
    let folder = Path::new(cwd).file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut name: String = folder.chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { '-' }).take(30).collect();
    name = name.trim_matches('-').to_string();
    if name.is_empty() { format!("server-{port}") } else { format!("{name}-{port}") }
}

/// The top of `id`'s tree: its lead's lead, and on.
fn root_of(parents: &HashMap<String, Option<String>>, id: &str) -> String {
    let mut at = id.to_string();
    for _ in 0..=parents.len() {
        match parents.get(&at).cloned().flatten() {
            Some(lead) => at = lead,
            None => break,
        }
    }
    at
}
