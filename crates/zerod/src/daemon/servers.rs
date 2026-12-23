//! Tasks' dev servers (servers.rs): started under the task's limits, looked after while zerod runs, adopted by the
//! next one, and stopped when asked or when their task is put away.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::servers::{BACKOFF, FAILED_WITHIN, POLL, READY_WITHIN, Server, Spec, State, TAIL};

use super::Daemon;

impl Daemon {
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
        if from_task && !self.tree_folders(task).iter().any(|folder| real.starts_with(folder)) {
            return Err(format!("A task's server runs in its own folder or one of its workers' folders, not {}", cwd.display()));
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
        self.servers
            .update(id, |s| (s.pid, s.pgid, s.started, s.since, s.state) = (pid, pgid, started, crate::servers::now_ms(), State::Starting));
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
                // Started again by an op (restart): a fresh start.
                if pid != Some(server.pid) {
                    (pid, since, told) = (Some(server.pid), tokio::time::Instant::now(), false);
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
                } else {
                    drop(daemon);
                }
                tokio::time::sleep(POLL).await;
            }
        });
    }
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
