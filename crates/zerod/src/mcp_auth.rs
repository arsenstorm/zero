//! Signing in to remote MCP servers a task's CLI says need it (their OAuth), the CLI's own servers and Zero's alike. The
//! CLI signs in, never Zero: a short-lived CLI of Zero's (claude -p, codex app-server) is asked for its sign-in link
//! and hears the callback itself, so it doesn't matter whether the task that wanted it is still running. Once per
//! server per zerod: its link goes to the user in the inbox (one ask, whichever tasks want it) and in each task that
//! wants it; the ask is taken back once the server connects, and the tasks reconnect it. Across restarts, once a day
//! at most, and never again after Not now until a sign-in or a change to the server (`Asked`). Settings' Sign in
//! starts one whenever the user asks.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use serde_json::json;

use crate::ask::{Ask, AskKind};
use crate::inbox::Inbox;
use crate::model::{Change, Conversation, Item, ItemKind, ItemStatus, Provider};

/// How long a sign-in waits for the user in the browser before it's let go.
pub const SIGN_IN_TIME: Duration = Duration::from_secs(15 * 60);

/// A sign-in to run: the server, and the CLI it's for as the task that wanted it runs (its folder, which has its
/// project's servers, its account's environment, Zero's servers).
#[derive(Clone)]
pub struct Job {
    pub server: String,
    pub provider: Provider,
    pub cwd: String,
    pub env: Vec<(String, String)>,
    pub mcp: Vec<crate::mcp_servers::Resolved>,
}

/// Runs a sign-in: its link to `page` as soon as there is one, then done once the server has signed in. A stand-in in
/// tests.
pub type Runner = Arc<dyn Fn(Job, tokio::sync::oneshot::Sender<String>) -> crate::inbox::Fut<'static, Result<(), String>> + Send + Sync>;

/// What a task that wanted a server hears of its sign-in.
#[derive(Debug)]
pub enum News<'a> {
    Link(&'a str),
    SignedIn,
    /// A claude.ai connector, connected in claude.ai's settings rather than here.
    Connector,
}

/// Tells a task (by id) about a server's sign-in.
pub type Tell = Box<dyn Fn(&str, &str, News) + Send + Sync>;

#[derive(Default)]
struct Attempt {
    /// The tasks that wanted it, to tell.
    sessions: Vec<String>,
    url: Option<String>,
    /// The inbox's ask for it, while open.
    ask: Option<String>,
    /// Ended (signed in, failed or let go): not started again unless the user asks.
    over: bool,
    /// The sign-in running, stopped once a linked machine's arrives (`arrived`).
    running: Option<tokio::task::AbortHandle>,
}

/// What the user was asked of a server, kept across restarts (`keep_in`): one ask a day at most, none once they said
/// Not now, until a sign-in (Settings') or a change to the server.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Default)]
struct Asked {
    at: i64,
    not_now: bool,
}

const ASKED_AGAIN_AFTER: i64 = 24 * 60 * 60;

/// Whether a server is one Zero signs in to itself.
pub type Owns = Arc<dyn Fn(&str) -> bool + Send + Sync>;

pub struct McpAuth {
    run: Runner,
    /// Zero's own sign-in, for the servers it's for (the remote ones the user keeps in Zero).
    zero: OnceLock<(Owns, Runner)>,
    inbox: OnceLock<(Arc<Inbox>, Tell)>,
    attempts: Mutex<HashMap<String, Attempt>>,
    /// The claude.ai connectors the user has been told about.
    connectors: Mutex<std::collections::HashSet<String>>,
    /// The URLs of CLIs' own servers Zero found it can't sign in to itself: not asked again.
    declined: Mutex<std::collections::HashSet<String>>,
    /// Where `asked` is kept, and what it holds.
    kept: OnceLock<std::path::PathBuf>,
    asked: Mutex<HashMap<String, Asked>>,
    me: Weak<McpAuth>,
}

impl McpAuth {
    pub fn new(run: Runner) -> Arc<McpAuth> {
        Arc::new_cyclic(|me| McpAuth {
            run,
            zero: OnceLock::new(),
            inbox: OnceLock::new(),
            attempts: Mutex::default(),
            connectors: Mutex::default(),
            declined: Mutex::default(),
            kept: OnceLock::new(),
            asked: Mutex::default(),
            me: me.clone(),
        })
    }

    /// Where what the user was asked is kept (`file`), read from it now: given once.
    pub fn keep_in(&self, file: std::path::PathBuf) {
        let read = std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok());
        *self.asked.lock().unwrap() = read.unwrap_or_default();
        let _ = self.kept.set(file);
    }

    /// Whether the user was asked to sign in to `server` (and since, nothing signed in to it), and said Not now.
    pub fn asked(&self, server: &str) -> Option<bool> {
        self.asked.lock().unwrap().get(server).map(|a| a.not_now)
    }

    fn keep_asked(&self, change: impl FnOnce(&mut HashMap<String, Asked>)) {
        let mut asked = self.asked.lock().unwrap();
        change(&mut asked);
        if let Some(file) = self.kept.get()
            && let Err(error) =
                serde_json::to_vec(&*asked).map_err(|e| e.to_string()).and_then(|data| crate::integrations::write_private(file, &data))
        {
            eprintln!("zerod: couldn't keep what the user was asked of MCP sign-ins: {error}")
        }
    }

    /// Where its asks go, and how tasks are told: given once. Not now on one of its asks is kept.
    pub fn attach(&self, inbox: Arc<Inbox>, tell: Tell) {
        let mut events = inbox.subscribe();
        let _ = self.inbox.set((inbox, tell));
        let me = self.me.clone();
        tokio::spawn(async move {
            loop {
                let ask = match events.recv().await {
                    Ok(crate::inbox::InboxEvent::Ask(ask)) if ask.state == crate::ask::AskState::Declined => ask,
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => return,
                };
                let Some(me) = me.upgrade() else { return };
                let server =
                    me.attempts.lock().unwrap().iter().find(|(_, a)| a.ask.as_deref() == Some(ask.id.as_str())).map(|(s, _)| s.clone());
                if let Some(server) = server {
                    me.keep_asked(|asked| asked.entry(server).or_default().not_now = true)
                }
            }
        });
    }

    /// A task's CLI says `job.server` needs signing in: signed in to the first time this zerod hears of it; a task that
    /// wants one under way is shown its link.
    pub fn wanted(&self, conversation: &Conversation, job: Job) {
        let server = job.server.clone();
        let link = {
            let mut attempts = self.attempts.lock().unwrap();
            let fresh = !attempts.contains_key(&server);
            let attempt = attempts.entry(server.clone()).or_default();
            if attempt.over {
                return;
            }
            if !attempt.sessions.contains(&conversation.id) {
                attempt.sessions.push(conversation.id.clone())
            }
            // Said Not now, or asked today already (before a restart): Settings' Sign in is there.
            let held = self.asked.lock().unwrap().get(&server).is_some_and(|a| a.not_now || crate::now() - a.at < ASKED_AGAIN_AFTER);
            if fresh && held {
                attempt.over = true;
                return;
            }
            if fresh {
                drop(attempts);
                let agent = crate::bridge::identity(conversation, &crate::bridge::hostname());
                self.start(job, Some(agent));
                return;
            }
            attempt.url.clone()
        };
        if let (Some(url), Some((_, tell))) = (link, self.inbox.get()) {
            tell(&conversation.id, &server, News::Link(&url))
        }
    }

    /// Zero's own sign-in, run in place of a CLI's for the servers `owns` says: given once.
    pub fn zero_signs_in(&self, owns: Owns, run: Runner) {
        let _ = self.zero.set((owns, run));
    }

    /// Whether Zero signs in to `server` itself.
    pub fn zero_owns(&self, server: &str) -> bool {
        self.zero.get().is_some_and(|(owns, _)| owns(server))
    }

    /// Whether a sign-in to `server` is under way.
    pub fn under_way(&self, server: &str) -> bool {
        self.attempts.lock().unwrap().get(server).is_some_and(|a| !a.over)
    }

    /// Zero found it can't sign in to the server at `url` itself.
    pub fn decline(&self, url: &str) {
        self.declined.lock().unwrap().insert(url.into());
    }

    pub fn declined(&self, url: &str) -> bool {
        self.declined.lock().unwrap().contains(url)
    }

    /// A server's config changed: a sign-in that ended for the old one no longer stops a new one.
    pub fn forget(&self, server: &str) {
        {
            let mut attempts = self.attempts.lock().unwrap();
            if attempts.get(server).is_some_and(|a| a.over) {
                attempts.remove(server);
            }
        }
        self.keep_asked(|asked| {
            asked.remove(server);
        });
    }

    /// A task's Claude says claude.ai connector `server` needs connecting: told once per zerod, in the first task.
    pub fn connector(&self, conversation: &Conversation, server: &str) {
        if self.connectors.lock().unwrap().insert(server.into())
            && let Some((_, tell)) = self.inbox.get()
        {
            tell(&conversation.id, server, News::Connector)
        }
    }

    /// Settings' Sign in: the link of the sign-in under way, else a new one's (the user is there: no ask).
    pub async fn sign_in(&self, job: Job) -> Result<String, String> {
        {
            let mut attempts = self.attempts.lock().unwrap();
            let attempt = attempts.entry(job.server.clone()).or_default();
            if !attempt.over
                && let Some(url) = &attempt.url
            {
                return Ok(url.clone());
            }
            *attempt = Attempt::default();
        }
        let server = job.server.clone();
        self.start(job, None);
        for _ in 0..300 {
            {
                let attempts = self.attempts.lock().unwrap();
                let attempt = attempts.get(&server);
                if let Some(url) = attempt.and_then(|a| a.url.clone()) {
                    return Ok(url);
                }
                if attempt.is_some_and(|a| a.over) {
                    return Err(format!("{server} didn't give a sign-in link"));
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Err(format!("{server} didn't give a sign-in link"))
    }

    /// Runs a sign-in: its link to the user (an ask for `agent`'s, none from Settings) and the tasks; its end takes the
    /// ask back and tells them.
    fn start(&self, job: Job, agent: Option<crate::ask::AgentIdentity>) {
        let (me, server) = (self.me.clone(), job.server.clone());
        let (page, opened) = tokio::sync::oneshot::channel();
        let run = match self.zero.get() {
            Some((owns, run)) if owns(&job.server) => run.clone(),
            _ => self.run.clone(),
        };
        let running = run(job, page);
        let linked = me.clone();
        let named = server.clone();
        tokio::spawn(async move {
            if let (Ok(url), Some(me)) = (opened.await, linked.upgrade()) {
                me.linked(&named, &url, agent)
            }
        });
        let named = server.clone();
        let running = tokio::spawn(async move {
            let outcome = tokio::time::timeout(SIGN_IN_TIME, running).await.unwrap_or_else(|_| Err("the sign-in wasn't finished".into()));
            if let Some(me) = me.upgrade() {
                me.ended(&server, outcome)
            }
        });
        self.attempts.lock().unwrap().entry(named).or_default().running = Some(running.abort_handle());
    }

    /// A linked machine's sign-in to `server` came: one under way here stops, its ask taken back (`why`), and the tasks
    /// that wanted it are told it's signed in when `ready` (it reaches them now, not at their next start).
    pub fn arrived(&self, server: &str, why: &str, ready: bool) {
        let (ask, sessions) = {
            let mut attempts = self.attempts.lock().unwrap();
            let Some(attempt) = attempts.get_mut(server).filter(|a| !a.over) else { return };
            attempt.over = true;
            if let Some(running) = attempt.running.take() {
                running.abort()
            }
            (attempt.ask.take(), attempt.sessions.clone())
        };
        self.keep_asked(|asked| {
            asked.remove(server);
        });
        let Some((inbox, tell)) = self.inbox.get() else { return };
        if let Some(id) = ask {
            inbox.withdraw(&id, Some(why))
        }
        if ready {
            for session in &sessions {
                tell(session, server, News::SignedIn)
            }
        }
    }

    fn linked(&self, server: &str, url: &str, agent: Option<crate::ask::AgentIdentity>) {
        let sessions = {
            let mut attempts = self.attempts.lock().unwrap();
            let attempt = attempts.entry(server.into()).or_default();
            attempt.url = Some(url.into());
            attempt.sessions.clone()
        };
        let Some((inbox, tell)) = self.inbox.get() else { return };
        if let Some(agent) = agent {
            let mut ask = Ask::new(AskKind::Approve, &format!("Sign in to {server}?"), agent, SIGN_IN_TIME.as_secs() as i64);
            ask.body = format!(
                "Tasks can't use {server}'s tools until you sign in to it on this Mac: [open its sign-in page]({url}). \
                 This goes once it's signed in."
            );
            ask.options = vec!["Open the sign-in page".into(), "Not now".into()];
            ask.link = Some(url.into());
            let id = inbox.create(ask, false).id;
            self.attempts.lock().unwrap().entry(server.into()).or_default().ask = Some(id);
            self.keep_asked(|asked| *asked.entry(server.into()).or_default() = Asked { at: crate::now(), not_now: false });
        }
        for session in &sessions {
            tell(session, server, News::Link(url))
        }
    }

    fn ended(&self, server: &str, outcome: Result<(), String>) {
        let (ask, sessions) = {
            let mut attempts = self.attempts.lock().unwrap();
            let attempt = attempts.entry(server.into()).or_default();
            attempt.over = true;
            attempt.running = None;
            (attempt.ask.take(), attempt.sessions.clone())
        };
        // Signed in (from the ask or Settings): asked again if it's ever lost.
        if outcome.is_ok() {
            self.keep_asked(|asked| {
                asked.remove(server);
            })
        }
        let Some((inbox, tell)) = self.inbox.get() else { return };
        if let Some(id) = ask {
            let reason = match &outcome {
                Ok(()) => "Signed in".to_string(),
                Err(error) => format!("Couldn't sign in: {error}"),
            };
            inbox.withdraw(&id, Some(&reason))
        }
        // Signed in, each task reconnects it. Not, the tasks aren't told: every task's CLI reports the server, whether
        // it uses it or not, and an error in each was noise; the ask said it to the user.
        if outcome.is_ok() {
            for session in &sessions {
                tell(session, server, News::SignedIn)
            }
        }
    }
}

impl Job {
    /// The sign-in of `server` for `conversation`'s account, run in `own`, a folder of zerod's: never the task's
    /// folder, whose own settings (hooks) and MCP files the CLI would read there, under no profile. For the same
    /// reason it is given the task's servers at an address alone, never one that is a command: the CLI would start
    /// it as the user, outside the profile its task runs it in.
    pub fn of(conversation: &Conversation, server: String, env: Vec<(String, String)>, own: &std::path::Path) -> Job {
        let mcp = conversation.mcp.iter().filter(|server| server.command.is_none()).cloned().collect();
        Job { server, provider: conversation.provider, cwd: own.to_string_lossy().into_owned(), env, mcp }
    }
}

/// The real sign-ins: the task's CLI, run by Zero for as long as the sign-in takes.
pub fn runner() -> Runner {
    Arc::new(|job: Job, page| {
        Box::pin(async move {
            match job.provider {
                Provider::Claude => {
                    // The values in this run's environment alone: it runs no agent, so nothing reads them back.
                    let (config, values) = crate::claude::mcp_config(&job.mcp).unzip();
                    let command = crate::claude_login::mcp_command(config.as_deref());
                    let env = [job.env, values.unwrap_or_default()].concat();
                    crate::claude_login::mcp_sign_in(&command, &env, &job.cwd, &job.server, page, Duration::from_secs(3)).await
                }
                Provider::Codex => {
                    // Zero's servers at a URL, as Codex is given them (their headers aren't for the command line).
                    let mut args = vec!["codex".to_string(), "app-server".to_string()];
                    if crate::seatbelt::armed() {
                        args.extend(crate::adapter::CODEX_IN_PROFILE.iter().map(|a| a.to_string()));
                    }
                    for server in job.mcp.iter().filter(|s| s.command.is_none()) {
                        if let Some(url) = &server.url {
                            args.extend(["-c".into(), format!("mcp_servers.{}.url={}", server.id, json!(url))])
                        }
                    }
                    let argv = crate::adapter::login_shell(&args.iter().map(String::as_str).collect::<Vec<_>>());
                    // Under the profile, in the account's home, its own: zerod's folder is refused to it.
                    let given = |name: &str| job.env.iter().find(|(n, _)| n == name).map(|(_, value)| std::path::PathBuf::from(value));
                    let home = given("CODEX_HOME");
                    let profiled = crate::seatbelt::armed() && home.is_some();
                    // The task's own folder (an Unrestricted one's is its account's: its sign-in is in the Auto home).
                    let own = given("ZERO_AGENT_HOME").or_else(|| home.clone()).unwrap_or_else(|| "/dev/null".into());
                    let argv = crate::seatbelt::codex_own_run(argv, &own)?;
                    let cwd = home.filter(|_| profiled).unwrap_or_else(|| job.cwd.clone().into());
                    let mut child = tokio::process::Command::new(&argv[0])
                        .args(&argv[1..])
                        .envs(job.env.iter().cloned())
                        .current_dir(&cwd)
                        .stdin(std::process::Stdio::piped())
                        .stdout(std::process::Stdio::piped())
                        .stderr(std::process::Stdio::null())
                        .kill_on_drop(true)
                        .spawn()
                        .map_err(|e| format!("Couldn't start Codex: {e}"))?;
                    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
                        return Err("Codex has no stdio".into());
                    };
                    crate::codex_login::mcp_sign_in(output, input, &job.server, page).await
                }
                Provider::Opencode => Err("OpenCode signs in to a server with `opencode mcp auth`, in a terminal".into()),
            }
        })
    })
}

/// Follows the daemon's tasks: each server one says needs signing in is signed in to (once), and the tasks that wanted
/// it are told how that goes (a notice; reconnected, for Claude, once signed in).
pub fn start(daemon: Arc<crate::daemon::Daemon>, inbox: Arc<Inbox>) {
    let auth = daemon.mcp_auth.clone();
    let weak = Arc::downgrade(&daemon);
    // Each task's line for a server's sign-in: its link, then the outcome in its place.
    let lines: Mutex<HashMap<(String, String), String>> = Mutex::default();
    auth.attach(
        inbox,
        Box::new(move |session, server, news| {
            let Some(session) = weak.upgrade().and_then(|d| d.session(session).ok()) else { return };
            let key = (session.summary().id.clone(), server.to_string());
            let line = match news {
                News::Link(_) => {
                    let id = format!("mcp-auth-{}", session.summary().seq + 1);
                    lines.lock().unwrap().insert(key, id.clone());
                    id
                }
                News::SignedIn => {
                    lines.lock().unwrap().remove(&key).unwrap_or_else(|| format!("mcp-auth-{}", session.summary().seq + 1))
                }
                News::Connector => format!("mcp-auth-{}", session.summary().seq + 1),
            };
            let (text, error) = match news {
                News::Link(url) => (
                    format!("{server} needs you to sign in on your Mac before this task can use it: [open its sign-in page]({url}) (asked in Zero's inbox too)"),
                    false,
                ),
                News::SignedIn => (format!("Signed in to {server}"), false),
                News::Connector => (format!("{server} needs connecting in claude.ai's connector settings before tasks can use it."), false),
            };
            notice(&session, &line, &text, error);
            // Claude skipped the server when it started: it connects now, with what the sign-in kept. (Its folder, with
            // Claude running in it, isn't written: another account's folder gets the sign-in at its next start.)
            // Zero's own sign-in gives the CLIs its token instead (a changed server, restarted with it).
            let zeros = weak.upgrade().is_some_and(|d| d.mcp_auth.zero_owns(server));
            if matches!(news, News::SignedIn) && !zeros && session.summary().provider == Provider::Claude && session.is_attached() {
                let _ = session.write(json!({"type": "control_request", "request_id": format!("mcp-reconnect-{server}"),
                                             "request": {"subtype": "mcp_reconnect", "serverName": server}}));
            }
        }),
    );
    let mut events = daemon.subscribe();
    let weak = Arc::downgrade(&daemon);
    // A server's sign-ins handled one at a time (taking it over first can take seconds), apart from the loop, which
    // would miss events while it waited.
    let turns: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = Arc::default();
    tokio::spawn(async move {
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => return,
            };
            let Change::McpSignIn { server, connector } = event.change else { continue };
            let Some(daemon) = weak.upgrade() else { return };
            let Some(conversation) = daemon.get(&event.session) else { continue };
            if connector {
                daemon.mcp_auth.connector(&conversation, &server);
                continue;
            }
            let turn = turns.lock().unwrap().entry(server.clone()).or_default().clone();
            tokio::spawn(async move {
                let _turn = turn.lock().await;
                // Whether a linked machine set the server up, before this task's own widens it here (`adopt_mcp`).
                let from_link = daemon.shared.written_elsewhere(&format!("{}{server}", crate::mcp_servers::SHARED));
                // The CLI's own server: Zero's to sign in to from now on, when it can be.
                daemon.adopt_mcp(&event.session, &server).await;
                // Zero has its token (the task started without it, or with its CLI's own): given it, no sign-in.
                if daemon.mcp_signed_in(&server) {
                    return daemon.push_mcp_everywhere();
                }
                // Zero keeps it off, or for other workspaces than this task's: not this task's to ask for.
                let workspace = daemon.workspace_of(&conversation);
                let kept = daemon.mcp_servers.list().into_iter().any(|s| s.id == server);
                if kept && !daemon.mcp_servers.for_workspace(&workspace).iter().any(|s| s.id == server) {
                    return;
                }
                // A linked Mac's Claude Code is signed in to the CLI's own server: its copy reaches this machine's
                // Claude tasks as they start (never one of Zero's, which Zero gives in its place).
                if !kept && conversation.provider == Provider::Claude && daemon.signins.mcp_from_linked(&server) {
                    return;
                }
                // Zero's, set up on a linked machine and signed in to on none: held until it is there (its copy comes)
                // or here from Settings, never asked for on every machine.
                if from_link && daemon.hold_mcp(&server) {
                    return daemon.push_mcp_everywhere();
                }
                let env = crate::process::SESSION_ENV.lock().unwrap().get(&conversation.id).cloned().unwrap_or_default();
                let job = Job::of(&conversation, server, env, daemon.home());
                daemon.mcp_auth.wanted(&conversation, job);
            });
        }
    });
}

/// A line in a task, as Zero says it.
fn notice(session: &crate::session::Session, id: &str, text: &str, error: bool) {
    let item = Item { at: None, id: id.into(), turn: None, kind: ItemKind::Notice { text: text.into(), error }, status: ItemStatus::Done };
    session.change(Change::Item { item });
}
