//! The daemon's socket: one JSON object per line each way. A request `{"id", "op", …}` gets `{"id", "ok",
//! "result"}` or `{"id", "ok": false, "error"}`; requests run concurrently, so answers can come out of order.
//! After `subscribe`, the connection also gets `{"event": "session", "conversation"}` (a snapshot) and
//! `{"event": "change", "session", "seq", "change"}`; a client applies a change only if its `seq` follows its copy.
//! After `inbox`, it gets `{"event": "asks", "asks", "offline", "reachable"}` (a snapshot), then `{"event": "ask", "ask"}`,
//! `{"event": "output", "ask", "chunk"}`, `{"event": "removed", "ask"}` and `{"event": "agents", "offline", "reachable"}`.

mod browser;
mod connection;
mod desktop;
mod inbox;
mod integrations;
pub(crate) mod machines;
mod notes;
mod servers;
mod sessions;
mod signins;
mod watches;

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::daemon::Daemon;
use crate::inbox::Inbox;
use crate::model::{Permissions, Provider};

pub(crate) use browser::{linked as browser_linked, peer as browser_peer};
pub(crate) use connection::{AGENT_OPS, next_connection, serve_browser, serve_device};
pub use connection::{serve, serve_agents};
pub use machines::own_name;
pub(crate) use sessions::{ANOTHER_MACS_AGENT, settled_rows};
pub use signins::{clis_found, follow_usage, name_accounts};

pub const VERSION: u64 = 1;

/// The events this zerod sends that an earlier one didn't, as `hello` says them: a page that finds one named here
/// reads on it and drops its timer for that. A new event's name goes here when it is first sent.
pub const EVENTS: &[&str] = &["browsers", "summary"];

#[derive(Deserialize)]
struct Request {
    id: Option<Value>,
    op: String,
    provider: Option<Provider>,
    permissions: Option<Permissions>,
    session: Option<String>,
    cwd: Option<String>,
    prompt: Option<String>,
    text: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    /// The model Claude Code consults; none (or left out), no advisor.
    advisor: Option<String>,
    /// Spawned as a task of its own (a lead beside the session), not its worker.
    #[serde(default)]
    own: bool,
    /// What's saved (a workspace, a loop) is new under the caller's id: refused if taken, not saved over.
    #[serde(default)]
    new: bool,
    /// `start`: the caller's id for the new task (`session` is the caller's own, on the agents' socket).
    #[serde(rename = "newSession")]
    new_session: Option<String>,
    approval: Option<String>,
    choice: Option<String>,
    question: Option<String>,
    answers: Option<crate::adapter::Answers>,
    /// "seen": the answer's item the user saw, and when (seconds since 1970).
    answer: Option<String>,
    at: Option<i64>,
    label: Option<String>,
    ticket: Option<String>,
    sessions: Option<Vec<String>>,
    /// The workspaces' ids in the user's order (reorderWorkspaces).
    order: Option<Vec<String>>,
    any: Option<bool>,
    /// Seconds.
    timeout: Option<u64>,
    command: Option<String>,
    /// Made by a task for itself, on the agents' socket (connection.rs `as_agent`): never read from the request.
    #[serde(skip)]
    task: bool,
    /// start: asked by an agent on the Mac that forwarded it, as that Mac's zerod said; taken only over a Mac's link
    /// (connection.rs), so a new task here believes no repository it finds (Daemon::believed_start).
    #[serde(rename = "agentAsked")]
    agent_asked: Option<bool>,
    /// `askpass`: the connection's peer, by its audit token (connection.rs): never read from the request.
    #[serde(skip)]
    peer: Option<[u32; 8]>,
    minutes: Option<u64>,
    force: Option<bool>,
    /// What kind of storage `storageClear` clears; any value, so another op's `kind` never fails to parse.
    kind: Option<Value>,
    /// An ask's id; for `create`, the ask itself.
    ask: Option<Value>,
    keep: Option<bool>,
    /// heavy: asked by a run whose command already runs (zerod restarted under it): it goes back to the front.
    running: Option<bool>,
    option: Option<usize>,
    /// An agent's name in the inbox.
    agent: Option<String>,
    stop: Option<bool>,
    /// A loop's description and body (loops.rs); its name is `name`.
    description: Option<String>,
    body: Option<String>,
    /// `table`: its title, columns and rows.
    title: Option<String>,
    columns: Option<Vec<String>>,
    rows: Option<Vec<Vec<String>>>,
    /// `pad`: a scratchpad tool (list, read, write…) and its arguments, as the MCP server's.
    tool: Option<String>,
    args: Option<Value>,
    /// A request another Mac forwards: the level of whoever asked there. A device's link runs it at no more.
    cap: Option<crate::devices::Level>,
    /// An MCP server to save, or the id of one to delete. A dev server (servers.rs): serverStart, serverExpose
    /// {name, command, cwd, port, ready, hosts}; serverLogs, serverRestart, serverStop {name, lines, all}.
    server: Option<Value>,
    /// A queued message, a command, or a schedule: its id.
    item: Option<Value>,
    /// Rewinding: the message of yours to go back to, and what to bring back (the conversation, the folder's code).
    message: Option<String>,
    /// `attr`: an attribute's name and value (none takes it back).
    name: Option<String>,
    value: Option<String>,
    /// issue: who has it now (you, working, waiting, parked, done); what it needs from the user, its PR, and the lead's
    /// own columns ("Name=value").
    state: Option<String>,
    needs: Option<String>,
    pr: Option<String>,
    fields: Option<Vec<String>>,
    conversation: Option<bool>,
    code: Option<bool>,
    /// unrewind: the folder as it was before the rewind (its `undo`).
    undo: Option<String>,
    /// rewind: how many messages its preview said would go.
    messages: Option<u64>,
    /// adopt: the provider's own session id, to take in as a task.
    thread: Option<String>,
    /// send: images with the words, by their files.
    images: Option<Vec<String>>,
    /// place: where the session runs, by name.
    place: Option<String>,
    /// connectSlack: the user token.
    token: Option<String>,
    /// A Slack workspace's team id: the one to disconnect.
    team: Option<String>,
    /// browserAttach: what the extension says of itself; browserAnswer: its answer to a call; saveBrowserSettings: them; start and browserPick: a
    /// task's browser, its key or name.
    browser: Option<Value>,
    /// browserControl: stop, hold or release, for the browser driving the task.
    action: Option<String>,
    /// subscribe: no snapshots up front (a phone, on a slow link): each session's comes once it changes, or `recent`.
    lazy: Option<bool>,
    /// subscribe: a task this connection never opened (`recent`) is told by its summary alone, when that changes.
    summaries: Option<bool>,
    /// With the paired Macs' tasks, board rows and asks too (federation.rs): list, subscribe and inbox.
    macs: Option<bool>,
    /// The linked machine a spawn starts its worker on, by name (`zero spawn --on`; federation::spawn_on). A Value:
    /// the browser's browserLookOnlyOn sends `on` as true or false, which a String field refused as no request.
    on: Option<Value>,
    /// start, spawn, placeInWorkspace: a workspace's id; saveWorkspace: the workspace itself.
    workspace: Option<Value>,
    /// follow: a topic or URL, what to hear of it (mine: the pull requests followed; about: words); unfollow: topics, or all.
    topic: Option<String>,
    topics: Option<Vec<String>>,
    mine: Option<bool>,
    about: Option<Vec<String>>,
    all: Option<bool>,
    /// locate: a task's address (urls.rs).
    short: Option<String>,
    /// items: the page of a session's items before this one, or all of them from `from`.
    before: Option<String>,
    from: Option<String>,
    // A task's files (files.rs): a path in its folder, the base of a diff, whether ignored files are listed, how often
    // its files are looked at.
    path: Option<String>,
    base: Option<String>,
    ignored: Option<bool>,
    every: Option<u64>,
    /// window: the page after this item.
    after: Option<String>,
    /// watchFile: {file, alerts, done, quiet}; unwatch: its id.
    watch: Option<Value>,
    /// start, spawn: the sign-in its CLI runs as, by id; saveSignIn: the sign-in; deleteSignIn: its id;
    /// defaultSignIn: {cli, id}.
    signin: Option<Value>,
    limit: Option<usize>,
    /// asDevice, removeDevice: a device's public key; saveDevice: the device; adoptDevices: the app's paired phones.
    key: Option<String>,
    device: Option<Value>,
    devices: Option<Value>,
    /// configure: the write switches, kept with the integrations' tokens rather than in settings.json.
    #[serde(rename = "slackPosts")]
    slack_posts: Option<bool>,
    #[serde(rename = "linearChanges")]
    linear_changes: Option<bool>,
    /// configure: the user's rules for runs (run_rules.rs), kept in the vault too.
    #[serde(rename = "runRules")]
    run_rules: Option<crate::run_rules::RunRules>,
    #[serde(flatten)]
    settings: Settings,
}

/// What an op needs from the request, refused with what's missing.
impl Request {
    fn ask(&self) -> Result<String, &'static str> {
        self.ask.as_ref().and_then(|a| a.as_str()).map(String::from).ok_or("Which ask?")
    }
    fn agent(&self) -> Result<String, &'static str> {
        self.agent.clone().ok_or("Which agent?")
    }
    fn option(&self) -> Result<usize, &'static str> {
        self.option.ok_or("Which option?")
    }
    fn session(&self) -> Result<String, &'static str> {
        self.session.clone().ok_or("Which session?")
    }
    /// The model and effort asked for; none, the session's own.
    fn choice(&self) -> crate::session::ModelChoice<'_> {
        crate::session::ModelChoice { model: self.model.as_deref(), effort: self.effort.as_deref() }
    }
    fn workspace_id(&self) -> Option<String> {
        self.workspace.as_ref().and_then(|w| w.as_str()).filter(|w| !w.is_empty()).map(String::from)
    }
}

/// What the app's settings say about the inbox; kept in zerod's home, so they hold before the app has connected.
#[derive(serde::Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Seconds an answer can be taken back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take_back: Option<f64>,
    /// Seconds an ask without its own expiry waits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl: Option<i64>,
    /// A command printing where tasks run by ticket, `[{"ticket", "place"}]`, rerun every minute (board.rs); empty for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub places: Option<String>,
    /// Seconds a done task stays before it's archived; 0 never, -1 once the user has read it. Unset, a day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive_completed: Option<i64>,
    /// The identity agents' Git commits and signs as (git.rs); unset, the user's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git: Option<crate::git::AgentGit>,
    /// Agents may use their CLI's own subagents; unset, they can't (adapter::subagents).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subagents: Option<bool>,
    /// Models the user added for a CLI, Zero-wide: the pickers list them with the CLI's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<CustomModel>>,
    /// The context size, in tokens, agents compact at; 0 or unset, the CLIs' own (adapter::compact_window).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_window: Option<u64>,
    /// Agents' builds share a compile cache (build_cache.rs); unset, they don't.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_cache: Option<bool>,
    /// What Zero does about commands that look stuck (stuck.rs); unset, it tells the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stuck: Option<crate::stuck::Settings>,
    /// The terminal app a task opens in (its name, or an .app's path); unset, Ghostty where installed, else Terminal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    /// Agents follow the answer rules (adapter::ANSWERS); unset, they do. A workspace can turn them off for its tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plain_answers: Option<bool>,
    /// This machine's mesh switches, by phase (mesh/home.rs: "node"); unset, on. Never synced to the others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mesh: Option<std::collections::BTreeMap<String, bool>>,
    /// What this zerod doesn't read (an older one's settings, such as drop folders' patterns), kept as it was.
    #[serde(flatten)]
    pub rest: serde_json::Map<String, Value>,
}

/// A model the user added: for which CLI, the id it's started with (`--model`), and the name the picker shows.
#[derive(serde::Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct CustomModel {
    pub cli: crate::model::Provider,
    pub id: String,
    pub name: String,
}

impl Settings {
    /// How long a done task stays before it's archived; none, never. Once read, at once (archive_once_read).
    pub fn archive_after(&self) -> Option<i64> {
        match self.archive_completed {
            None => Some(24 * 3600),
            Some(0) => None,
            Some(-1) => Some(0),
            Some(seconds) => Some(seconds.max(60)),
        }
    }

    /// Within what Claude Code takes (100k to 1M tokens), so Claude and Codex compact at the same size.
    pub fn compact_window(&self) -> Option<u64> {
        self.compact_window.filter(|&tokens| tokens > 0).map(|tokens| tokens.clamp(100_000, 1_000_000))
    }

    pub fn shares_build_cache(&self) -> bool {
        self.build_cache.unwrap_or(false)
    }

    pub fn plain_answers(&self) -> bool {
        self.plain_answers.unwrap_or(true)
    }

    pub fn mesh_on(&self, phase: &str) -> bool {
        self.mesh.as_ref().and_then(|m| m.get(phase).copied()).unwrap_or(true)
    }

    pub fn allows_subagents(&self) -> bool {
        self.subagents.unwrap_or(false)
    }

    /// A done task leaves once the user has read its last answer, as a done worker does once its lead has its report.
    pub fn archive_once_read(&self) -> bool {
        self.archive_completed == Some(-1)
    }

    pub fn load(home: &std::path::Path) -> Settings {
        let mut settings: Settings =
            std::fs::read(home.join("settings.json")).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        settings.git = settings.git.map(crate::git::AgentGit::upgraded);
        // Where an older zerod kept the write switches: anyone's to edit, so not read (vault.rs keeps them now).
        for key in ["slackPosts", "linearChanges"] {
            settings.rest.remove(key);
        }
        settings
    }

    /// Agents' processes started from here on commit and sign as the settings say.
    pub fn apply_git(&self, home: &std::path::Path) {
        crate::git::set(self.git.clone(), crate::git::key_path(home))
    }

    pub fn apply(&self, inbox: &Inbox) {
        inbox.configure(std::time::Duration::from_secs_f64(self.take_back.unwrap_or(2.0).max(0.0)), self.ttl.unwrap_or(3600));
        crate::adapter::allow_subagents(self.allows_subagents());
        crate::adapter::set_compact_window(self.compact_window());
        crate::build_cache::set(self.shares_build_cache());
        crate::stuck::set(self.stuck.clone().unwrap_or_default());
    }
}

/// What a connection reaches: the sessions, the inbox, and the rest zerod keeps.
#[derive(Clone)]
pub struct Zerod {
    pub daemon: Arc<Daemon>,
    pub inbox: Arc<Inbox>,
    pub integrations: Arc<crate::integrations::Integrations>,
    pub pads: Arc<crate::pads::Pads>,
    pub later: Arc<crate::later::Later>,
    pub loops: Arc<crate::loops::Loops>,
    pub following: Arc<crate::following::Following>,
    pub browsers: Arc<crate::browser::Browsers>,
    /// Zero.app as the desktop, for the desktop_ tools, and what the user allowed each task there.
    pub desktop: Arc<crate::desktop::Desktop>,
    pub places: Arc<crate::board::Places>,
    /// Changes that aren't a session's, for subscribers: "pads" when a scratchpad changes.
    pub notices: broadcast::Sender<&'static str>,
    /// Whether a connection's peer, by its audit token, may make the app's own ops (APP_ONLY): Zero.app's signature
    /// for the user's zerod (peer.rs).
    pub peers: Peers,
    /// Codes for Zero for Mac's page to pair with (`browserCode`), minted for Zero for Mac alone, by its signature.
    pub browser_codes: Arc<crate::web::BrowserCodes>,
    /// This machine's mesh node (mesh/home.rs), opened at start.
    pub mesh: Arc<crate::mesh::home::Mesh>,
    /// Terminals on this Mac opened from a browser elsewhere (terminal.rs).
    pub terminals: Arc<crate::terminal::Terminals>,
    /// One heavy run at a time on this machine (heavy.rs).
    pub heavy: Arc<crate::heavy::Queue>,
}

/// Who may make the app's own ops, by the peer's audit token (none when the kernel didn't say).
pub type Peers = Arc<dyn Fn(Option<[u32; 8]>) -> bool + Send + Sync>;

/// What only the user does, through Zero.app: answer asks and tasks' approvals and questions, speak to an agent as
/// them, change settings, permissions, sign-ins and connections. Agents' own commands never send these; from any
/// other process they're refused, so an agent can't approve itself or let itself write.
pub(crate) const APP_ONLY: &[&str] = &[
    "padPurge",
    "openIn",
    // A linked Mac's alone, over the link (federation::terminal_there): never a process here.
    "openTerminalThere",
    "choose",
    "setParent",
    "setCwd",
    "answerAsk",
    "reply",
    "takeBack",
    "dismiss",
    "cancelRun",
    "runPassword",
    "deliver",
    "message",
    "decide",
    "answer",
    "configure",
    "setPermissions",
    // Another account for a task: which one bills it is the user's to say.
    "switchAccount",
    "saveMcpServer",
    "deleteMcpServer",
    "reloadMcpServer",
    "saveWorkspace",
    "deleteWorkspace",
    "reorderWorkspaces",
    "arrangeTasks",
    "gitKey",
    "saveBrowserSettings",
    "zeroBrowser",
    "desktopAttach",
    "desktopAnswer",
    "desktopStop",
    "saveSignIn",
    "renameSignIn",
    "signInAtLimit",
    "codexSignIn",
    "codexSignInCallback",
    "claudeSignIn",
    "claudeToken",
    "signInCode",
    "deleteSignIn",
    "defaultSignIn",
    "readClaudeLogins",
    "connectSlack",
    "disconnectSlack",
    "connectLinear",
    "disconnectLinear",
    "asDevice",
    "devices",
    "saveDevice",
    "removeDevice",
    "renameDevice",
    "deviceSsh",
    "adoptDevices",
    "adoptTunnel",
    "tunnel",
    "setRelay",
    "pairCode",
    "pairBrowser",
    "accountStatement",
    "accountSecretKey",
    "accountKept",
    "accountKey",
    "storage",
    "storageClear",
    "worktrees",
    "worktreeRemove",
    "tailscale",
    "tailscaleServe",
    "tailscaleStop",
    "tailscaleCode",
    "machineInvite",
    "machineTake",
    "machineConfirm",
    "machineRemove",
    // A machine's memory budget and where its heavy work goes (budget.rs).
    "setMachineLimits",
    "pairWith",
    "pairConfirm",
    "push",
    "tellDevices",
    "appState",
    "presence",
    "trustDevice",
    "serveDevices",
    "deviceAnswer",
];

/// The board `shared_board` keeps, by daemon: when its build began, and its rows.
static KEPT: std::sync::Mutex<Option<(usize, std::time::Instant, Vec<crate::board::Row>)>> = std::sync::Mutex::new(None);
/// Held while the board is worked out: feeds woken together wait for the one build and share it.
static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Zerod {
    /// The board as every client sees it: each session as a summary (its latest answer for Now, not its whole
    /// conversation), paused tasks shown so.
    pub(crate) fn shared_board(&self) -> Vec<crate::board::Row> {
        // Worked out once for every client: each connection's feed asked for it after the same settle (6 ms each, up
        // to four times a second while a session streams). Kept 200 ms, under the feed's 250 ms settle, so a feed
        // that heard a change and settled never gets a board from before it (one woken with no settle asks `board_since` its wake). By daemon: tests run several in one process. Asked for directly (`zero board`), it's worked out fresh.
        let now = std::time::Instant::now();
        self.board_since(now.checked_sub(std::time::Duration::from_millis(200)).unwrap_or(now))
    }

    /// A board whose build began at `since` or later: the one kept, else worked out now, once however many ask. A feed
    /// woken with no settle (a queue, a notice) asks for one since it woke, which a board kept from just before the
    /// change would show nothing of.
    pub(crate) fn board_since(&self, since: std::time::Instant) -> Vec<crate::board::Row> {
        let key = Arc::as_ptr(&self.daemon) as usize;
        let kept = || match KEPT.lock().unwrap().as_ref() {
            Some((kept, at, rows)) if *kept == key && *at >= since => Some(rows.clone()),
            _ => None,
        };
        if let Some(rows) = kept() {
            return rows;
        }
        let _one = BUILDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(rows) = kept() {
            return rows;
        }
        let began = std::time::Instant::now();
        let rows = self.board();
        *KEPT.lock().unwrap() = Some((key, began, rows.clone()));
        rows
    }

    /// Why an agent may not archive `id`, another task's, on its word alone (`zero archive`): its state on the board,
    /// unless it's done (confirmed, as `zero done` marks it; a lead with its team) and no words wait for it. Every
    /// other state is the user's to archive. None: it may be.
    pub(crate) fn not_done(&self, rows: &[crate::board::Row], id: &str) -> Option<String> {
        use crate::board::State;
        // A worker's own workers go with it: not done while one of them isn't (a lead's row says it for its team).
        let state = rows.iter().find_map(|r| match r.session == id {
            true => Some(if r.own == State::Done { r.state } else { r.own }),
            false => r.team.iter().find(|m| m.session == id).map(|m| match m.state {
                State::Done => {
                    let under = |w: &&crate::board::Member| w.session != id && w.state != State::Done && self.daemon.under(id, &w.session);
                    r.team.iter().find(under).map_or(m.state, |w| w.state)
                }
                state => state,
            }),
        });
        let why = match state {
            None => return Some(format!("no task {id} here")),
            Some(State::Done) if self.daemon.words_wait(id) => "words wait for it",
            Some(State::Done) => return None,
            Some(State::NeedsYou) => "it needs the user (an open ask)",
            Some(State::Trouble) => "it is in trouble (failed, stuck or out of usage)",
            Some(State::Blocked) => "it is blocked",
            Some(State::Working) => "it is working",
            Some(State::InTerminal) => "it is open in the user's terminal",
            Some(State::Handed) => "it is over to the user",
            Some(State::Waiting) => "it is waiting",
            Some(State::Paused) => "the user paused it",
            Some(State::Answered | State::Read | State::Idle | State::Offline) => "it isn't done (zero done hasn't marked it)",
        };
        Some(why.into())
    }

    /// Whether a task (a lead, or a worker on one) is done, confirmed: the board's word.
    pub fn done(&self, id: &str) -> bool {
        self.board().iter().any(|r| {
            (r.session == id && r.own == crate::board::State::Done)
                || r.team.iter().any(|m| m.session == id && m.state == crate::board::State::Done)
        })
    }

    pub(crate) fn board(&self) -> Vec<crate::board::Row> {
        crate::urls::claim(self);
        let daemon = &self.daemon;
        let conversations: Vec<crate::model::Conversation> = daemon.sessions().iter().map(|s| s.summary()).collect();
        // Only the asks of tasks on the board: copying every one the inbox keeps (22,000, 60 MB) was most of a build.
        let on_board: std::collections::HashSet<&str> = conversations.iter().map(|c| c.id.as_str()).collect();
        let mut rows = crate::board::board_in(
            &conversations,
            &self.inbox.asks_of(|a| crate::board::made_by_one_of(a, &on_board)),
            &self.places.get(),
            &daemon.queues(),
            &|c| daemon.workspace_of(c),
        );
        crate::board::mark_read(&mut rows, &|id| daemon.has_read(id));
        crate::board::mark_background(&mut rows, &|id| daemon.background(id).is_some());
        crate::board::mark_paused(&mut rows, &|id| daemon.is_paused(id));
        // Saved for later: in Later until it's resumed from there.
        rows.retain(|r| !daemon.is_saved(&r.session));
        for row in rows.iter_mut() {
            row.wakes = daemon.wakes(&row.session);
            row.paused_held = daemon.held_while_paused(&row.session);
            for member in row.team.iter_mut() {
                member.paused_held = daemon.held_while_paused(&member.session);
                member.next = daemon.next(&member.session)
            }
            row.next = daemon.next(&row.session)
        }
        rows
    }
}

/// What a turn's ending is checked against (Daemon::check_ending): the ask `[zero: asked <id>]` names, open (not
/// answered, withdrawn or expired) and made by the task or a worker of its own; `[zero: done]`'s confirmed note.
pub fn know_endings(daemon: &Arc<Daemon>, inbox: &Arc<Inbox>) {
    let (asks, notes, home) = (Arc::downgrade(inbox), Arc::downgrade(inbox), daemon.home().to_path_buf());
    daemon.know_endings(
        Box::new(move |id, owners| {
            asks.upgrade().and_then(|inbox| inbox.ask(id)).is_some_and(|a| {
                !a.state.is_final()
                    && !matches!(a.kind, crate::ask::AskKind::Note | crate::ask::AskKind::Message)
                    && owners.iter().any(|o| a.agent.reference.as_deref() == Some(o) || a.agent.name == format!("zerod-{o}"))
            }) || crate::federation::asked_open(&home, id, owners)
        }),
        Box::new(move |conversation| notes.upgrade().is_some_and(|inbox| crate::board::done_confirmed(conversation, &inbox.asks()))),
    );
}

/// The inbox tells a worker (a task under a lead) by the daemon's sessions: its done is its lead's to judge, and its
/// asks its lead's to take (Inbox::pass_up), given to it as the worker's message while it's live. A lead put away (and
/// its workers with it) isn't brought back for one, nor is one the user holds (paused, stopped, signed out) left to sit
/// on it unseen: the ask is the user's, as before.
pub fn know_workers(daemon: &Arc<Daemon>, inbox: &Arc<Inbox>) {
    let (workers, leads) = (Arc::downgrade(daemon), Arc::downgrade(daemon));
    let session =
        |agent: &crate::ask::AgentIdentity| agent.reference.clone().or_else(|| agent.name.strip_prefix("zerod-").map(String::from));
    inbox.know_workers(Box::new(move |agent| {
        workers.upgrade().zip(session(agent)).and_then(|(daemon, id)| daemon.summary(&id)).is_some_and(|c| c.is_worker())
    }));
    inbox.know_leads(Box::new(move |agent, text| {
        let daemon = leads.upgrade()?;
        let worker = daemon.summary(&session(agent)?)?;
        // Its lead on another linked machine (`zero spawn --on`): given over the link, kept until it's back.
        if worker.parent.is_none()
            && let Some(lead) = worker.reports_to.clone()
        {
            daemon.tell_lead_elsewhere(&worker, text);
            return Some(format!(
                "Zero gave this to your lead ({lead}, on another machine), not the user: a worker's asks go to its lead. Nobody has \
                 answered it yet. Its answer comes to you as a message: end your turn [zero: waiting]."
            ));
        }
        let lead = daemon.summary(worker.parent.as_deref()?).filter(|lead| !daemon.held_by_user(&lead.id))?;
        // Held like its other messages while the lead waits on its own blocking ask: the worker's told why.
        let held = daemon.notify_from(&lead.id, &worker.id, text).ok()?;
        let id = &lead.id;
        let mut told = format!(
            "Zero gave this to your lead, {} ({id}), not the user: a worker's asks go to its lead. Nobody has answered it yet. \
             Its answer comes to you as a message: end your turn [zero: waiting].",
            crate::bridge::label(&lead)
        );
        if let Some(why) = held {
            told.push_str(&format!(" Your lead {why}."))
        }
        Some(told)
    }));
}

/// A run is decided before any card (Inbox::review): the user's rules, kept in the vault, then Zero's reviewer. Only a
/// Zero task's, with a folder: its workspace, folder and profile are what's judged; any other's is a card.
pub fn review_runs(daemon: &Arc<Daemon>, inbox: &Arc<Inbox>, integrations: &Arc<crate::integrations::Integrations>) {
    let (daemon, integrations) = (Arc::downgrade(daemon), Arc::downgrade(integrations));
    let reviews = Arc::new(crate::run_rules::Reviews::default());
    inbox.review_runs(Arc::new(move |ask| {
        let (daemon, integrations, reviews) = (daemon.upgrade(), integrations.upgrade(), reviews.clone());
        Box::pin(async move {
            use crate::inbox::Review;
            let (Some(daemon), Some(integrations)) = (daemon, integrations) else { return Review::None };
            let task = ask.agent.reference.as_deref().filter(|_| ask.agent.runtime.as_deref() == Some("zerod"));
            let Some(conversation) = task.and_then(|id| daemon.get(id)) else { return Review::None };
            // Judged and run in the one folder: a run without one would start in zerod's.
            let Some(cwd) = ask.cwd.clone() else { return Review::Card("No folder given: Zero asks you about these".into()) };
            let command = ask.command.clone().unwrap_or_default();
            let workspace = daemon.workspace_of(&conversation);
            let review = || review_run(&daemon, &conversation, &command, &cwd, &reviews);
            match crate::run_rules::decide(integrations.run_rules(), &command, &workspace, review).await {
                // Run in the folder judged, links followed, checked again as it starts (Inbox::run_within).
                // And its git pinned to the repository the task started in, so none it made is ever read.
                Review::Ran { by, line, .. } if by == "reviewer" => match crate::run_rules::inside(&cwd, &conversation.cwd) {
                    Some(judged) => {
                        let git = Some(conversation.git_start.clone().unwrap_or(crate::model::GitStart::None));
                        Review::Ran { by, line, folder: Some((judged, conversation.cwd.clone())), git }
                    }
                    None => Review::Card("Zero's reviewer: the folder changed while it judged".into()),
                },
                // A rule's git in a repository the task made in its folder: that repository's config is the task's.
                Review::Ran { by, .. }
                    if by == "rule"
                        && first_is_git(&command)
                        && crate::run_rules::made_repo(&cwd, &conversation.cwd, conversation.git_start.as_ref()) =>
                {
                    Review::Card("git in a repository the task made: Zero asks you about these".into())
                }
                // A rule's run in the task's folder is pinned too, so what it calls git for can't read a `.git` the task
                // made there; one in another project is the user's word, as it is.
                Review::Ran { by, line, folder, .. } if crate::run_rules::inside(&cwd, &conversation.cwd).is_some() => {
                    Review::Ran { by, line, folder, git: Some(conversation.git_start.clone().unwrap_or(crate::model::GitStart::None)) }
                }
                decided => decided,
            }
        })
    }));
}

/// Zero's reviewer on one command: only in the task's own folder, one at a time and a bounded number an hour for a
/// task, its verdict bound to this review's token.
async fn review_run(
    daemon: &Daemon, conversation: &crate::model::Conversation, command: &str, cwd: &str, reviews: &crate::run_rules::Reviews,
) -> Result<String, String> {
    if crate::run_rules::inside(cwd, &conversation.cwd).is_none() {
        return Err("it judges only commands in the task's own folder".into());
    }
    // Git only with a repository the task started in, kept on the task: its run is pinned to it (review_runs).
    if first_is_git(command) && !matches!(conversation.git_start, Some(crate::model::GitStart::Repo { .. })) {
        return Err("it judges git only in a repository the task started in".into());
    }
    let _reviewing = reviews.start(&conversation.id)?;
    let token: String = crate::noise::random::<16>().iter().map(|b| format!("{b:02x}")).collect();
    let (asker, asked) = asked(daemon, conversation);
    let limits = format!("{:?}", conversation.permissions);
    let prompt = crate::run_rules::review_prompt(asker, &asked, command, cwd, &limits, &token);
    let (exit, printed) = ask_reviewer(daemon, conversation, &prompt).await?;
    crate::run_rules::verdict(exit, &printed, &token)
}

/// Whether git starts the command, or any of its parts joined by ` && `.
fn first_is_git(command: &str) -> bool {
    command
        .split(" && ")
        .any(|part| part.split_whitespace().next().is_some_and(|w| w.rsplit('/').next().is_some_and(|p| p.eq_ignore_ascii_case("git"))))
}

/// What a reviewer is told the task was asked, and by whom: a worker's words are its lead's brief as much as the user's.
pub(crate) fn asked(daemon: &Daemon, conversation: &crate::model::Conversation) -> (&'static str, String) {
    let asker = if conversation.parent.is_some() { "its lead (another agent) or the user" } else { "the user" };
    (asker, browser::users_words(daemon, conversation))
}

/// Zero's reviewer asked `prompt`: what it printed and how it ended. A copy of Claude Code of zerod's own, verified as
/// Anthropic's, started bare (run_rules::reviewer) under a profile of its own that writes only its own folder, from an
/// empty folder of its own, its config folder zerod's: all under zerod's home, which every task's profile refuses. The
/// task's own account when it runs on Claude Code; none other is borrowed, as which account bills a task is the user's.
pub(crate) async fn ask_reviewer(
    daemon: &Daemon, conversation: &crate::model::Conversation, prompt: &str,
) -> Result<(Option<i32>, String), String> {
    // A dev zerod never starts an agent's CLI on its own: it would run under the dev home, or reach the user's account.
    if cfg!(feature = "dev") || !cfg!(target_os = "macos") {
        return Err("this Zero has no reviewer".into());
    }
    if conversation.provider != Provider::Claude {
        return Err(format!("it runs on Claude Code, and this task runs on {}", conversation.provider.title()));
    }
    let review = daemon.home().join("review");
    let hex = || crate::noise::random::<16>().iter().map(|b| format!("{b:02x}")).collect::<String>();
    /// Gone with the review, however it ends (its time running out drops it).
    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let folder = Folder(review.join(format!("work-{}", hex())));
    let config = review.join("claude");
    for made in [&folder.0, &config] {
        std::fs::create_dir_all(made).map_err(|e| format!("couldn't make its folder: {e}"))?;
    }
    let real = std::fs::canonicalize(&review).map_err(|e| e.to_string())?;
    let profile = review.join("reviewer.sb");
    std::fs::write(&profile, reviewer_profile(&real)).map_err(|e| e.to_string())?;
    let copy = tokio::task::spawn_blocking(move || claude_copy(&real)).await.map_err(|e| e.to_string())??;
    let account = crate::process::SESSION_ENV.lock().unwrap().get(&conversation.id).cloned().unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    let (argv, env) = crate::run_rules::reviewer(&copy, &config, &account, &home, &crate::signins::claude_user());
    let mut child = tokio::process::Command::new("/usr/bin/sandbox-exec")
        .arg("-f")
        .arg(&profile)
        .args(&argv)
        .current_dir(&folder.0)
        .env_clear()
        .envs(env)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("it didn't start: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        use tokio::io::AsyncWriteExt;
        stdin.write_all(prompt.as_bytes()).await.map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().await.map_err(|e| e.to_string())?;
    let printed = String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr);
    Ok((output.status.code(), printed))
}

/// The reviewer's profile: reads as the user can, writes only its own folder, devices and temporary files.
fn reviewer_profile(review: &std::path::Path) -> String {
    let quoted = serde_json::to_string(&review.to_string_lossy()).unwrap_or_default();
    format!(
        "(version 1)\n(allow default)\n(deny file-write* file-link)\n(allow file-write* file-link (subpath {quoted}) (subpath \"/dev\") \
         (subpath \"/private/var/folders\") (subpath \"/private/tmp\"))\n"
    )
}

/// Claude Code's code requirement: Anthropic's signature, as Apple's chain vouches for it.
#[cfg(target_os = "macos")]
const CLAUDE_CODE: &str =
    "anchor apple generic and identifier \"com.anthropic.claude-code\" and certificate leaf[subject.OU] = \"Q6L2SF6YDW\"";

/// The reviewer's own copy of the user's Claude Code, in `review`/bin: copied from where the login PATH finds it (a
/// clone on APFS), then checked as Anthropic's signed code, so neither a program a task put on PATH nor one it changed
/// in place is ever run as the reviewer. Checked once a zerod; older copies removed.
fn claude_copy(review: &std::path::Path) -> Result<std::path::PathBuf, String> {
    static CHECKED: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
    let found = crate::adapter::program_on(crate::adapter::login_path(), "claude").ok_or("Claude Code isn't installed")?;
    let real = std::fs::canonicalize(found).map_err(|e| e.to_string())?;
    let version = real.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let bin = review.join("bin");
    let copy = bin.join(format!("claude-{version}"));
    let mut checked = CHECKED.lock().unwrap();
    if checked.as_ref() == Some(&copy) && copy.exists() {
        return Ok(copy);
    }
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let part = bin.join(format!("claude-{version}.part"));
    let _ = std::fs::remove_file(&part);
    std::fs::copy(&real, &part).map_err(|e| format!("couldn't copy Claude Code: {e}"))?;
    std::fs::rename(&part, &copy).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    if !crate::peer::signed_as(&copy, CLAUDE_CODE) {
        let _ = std::fs::remove_file(&copy);
        return Err("the Claude Code found isn't signed by Anthropic".into());
    }
    for old in std::fs::read_dir(&bin).into_iter().flatten().flatten() {
        if old.path() != copy {
            let _ = std::fs::remove_file(old.path());
        }
    }
    *checked = Some(copy.clone());
    Ok(copy)
}

/// Asks linked to their task's conversation (about.rs): what each is about read from it, moved to the answer its turn
/// ends on, and the agent's answer to the user's words on one kept with it as its turn ends.
pub fn link_asks(daemon: &Arc<Daemon>, inbox: &Arc<Inbox>) {
    let weak = Arc::downgrade(daemon);
    inbox.know_conversations(Box::new(move |session, all| {
        let session = weak.upgrade()?.session(session).ok()?;
        // ponytail: an anchor copies the whole conversation to search it; index headings if that shows.
        Some(if all { session.items(None, None, usize::MAX) } else { session.recent(1).0.items })
    }));
    let inbox = Arc::downgrade(inbox);
    daemon.when_ended(Box::new(move |conversation| {
        if let Some(inbox) = inbox.upgrade() {
            inbox.answered(&conversation.id, &conversation.items);
            inbox.keep_reply(&conversation.items)
        }
    }));
}

/// An MCP server the user approves on an agent's ask (`zero mcp add`) is kept and given to the running tasks; the
/// ask's answer says what the asking task got.
pub fn apply_mcp_asks(daemon: &Arc<Daemon>, inbox: &Arc<Inbox>) {
    let daemon = Arc::downgrade(daemon);
    inbox.on_mcp(Arc::new(move |ask| {
        let daemon = daemon.upgrade();
        Box::pin(async move {
            let daemon = daemon.ok_or("zerod is stopping")?;
            let server = ask.mcp.clone().ok_or("no server in it")?;
            let asker = ask.agent.reference.clone().filter(|_| ask.agent.runtime.as_deref() == Some("zerod"));
            daemon.apply_mcp(server, asker.as_deref()).await
        })
    }));
}

/// Zero signs in to the remote MCP servers it keeps itself (integrations/mcp_oauth.rs), in place of a task's CLI: a
/// server signed in to is changed for the running tasks (its token their header), and its token is refreshed before it
/// runs out.
pub fn mcp_sign_ins(daemon: &Arc<Daemon>, integrations: &Arc<crate::integrations::Integrations>) {
    let _ = daemon.integrations.set(integrations.clone());
    let weak = Arc::downgrade(daemon);
    let remote = |daemon: &Daemon, id: &str| daemon.mcp_servers.list().into_iter().find(|s| s.id == id).and_then(|s| s.url);
    let owns: crate::mcp_auth::Owns = {
        let weak = weak.clone();
        Arc::new(move |server: &str| weak.upgrade().is_some_and(|d| remote(&d, server).is_some()))
    };
    let (tokens, signing) = (integrations.clone(), weak.clone());
    let run: crate::mcp_auth::Runner = Arc::new(move |job, page| {
        let (tokens, weak) = (tokens.clone(), signing.clone());
        Box::pin(async move {
            let daemon = weak.upgrade().ok_or("zerod is stopping")?;
            let url = remote(&daemon, &job.server).ok_or("it isn't at a URL")?;
            if tokens.mcp_access(&job.server, &url).is_none() {
                tokens.mcp_waiting(&job.server, &url)
            }
            tokens.mcp_sign_in(&job.server, &url, page).await?;
            daemon.mcp_changed(&job.server);
            daemon.push_mcp_everywhere();
            Ok(())
        })
    });
    daemon.mcp_auth.zero_signs_in(owns, run);
    // A task already running (taken over from the zerod before) may have been given its servers without Zero's tokens.
    daemon.push_mcp_everywhere();
    let tokens = integrations.clone();
    tokio::spawn(async move {
        loop {
            // At least 30 s: one not refreshed yet (offline) is due still, and tried again then, not every second.
            let wait = tokens.mcp_refresh_due().map_or(60, |due| (due - crate::now()).clamp(30, 60));
            tokio::time::sleep(std::time::Duration::from_secs(wait as u64)).await;
            let changed = tokens.refresh_mcp().await;
            let Some(daemon) = weak.upgrade() else { return };
            if !changed.is_empty() {
                daemon.push_mcp_everywhere()
            }
        }
    });
}

/// The user told once, in the inbox, when a Claude login made here ends within three days (signins.rs `end_warnings`):
/// Claude logins end about 30 days after their sign-in, and only a new one mends them. Looked at every ten minutes.
pub fn warn_login_ends(daemon: &Arc<Daemon>, inbox: &Arc<Inbox>) {
    let (daemon, inbox) = (Arc::downgrade(daemon), Arc::downgrade(inbox));
    tokio::spawn(async move {
        loop {
            let (Some(daemon), Some(inbox)) = (daemon.upgrade(), inbox.upgrade()) else { return };
            for (label, end) in daemon.signins.end_warnings(crate::now_ms()) {
                let agent = crate::ask::AgentIdentity { name: "Zero".into(), ..Default::default() };
                let mut note = crate::ask::Ask::new(crate::ask::AskKind::Note, &format!("{label} signs out on {}", day(end)), agent, 0);
                note.body = "Claude logins end about 30 days after you sign in. Sign in to it again in Settings › Agents before \
                             then: its tasks stay on it."
                    .into();
                inbox.create(note, false);
            }
            drop((daemon, inbox));
            tokio::time::sleep(std::time::Duration::from_secs(600)).await;
        }
    });
}

/// A day as "30 Jan" (UTC), from Unix ms.
fn day(ms: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (_, month, day) = crate::ask::civil(ms.div_euclid(86_400_000));
    format!("{day} {}", MONTHS[(month - 1) as usize])
}

/// A task whose model is used up on every account, with another model free: the user is asked whether it carries on
/// as that one (its history kept) or waits for the reset, once per limit; their choice carries it on.
pub fn offer_models(daemon: &Arc<Daemon>, inbox: &Arc<Inbox>) {
    // The open offers: ask → its task and the models offered.
    type Offers = std::sync::Mutex<std::collections::HashMap<String, (String, Vec<String>)>>;
    let offers: Arc<Offers> = Arc::default();
    let (weak, asks, made) = (Arc::downgrade(daemon), Arc::downgrade(inbox), offers.clone());
    daemon.offer_models_with(Box::new(move |conversation| {
        let (Some(daemon), Some(inbox)) = (weak.upgrade(), asks.upgrade()) else { return };
        if made.lock().unwrap().values().any(|(id, _)| *id == conversation.id) {
            return;
        }
        let models = daemon.models_instead(conversation);
        if models.is_empty() {
            return;
        }
        let label = crate::bridge::label(conversation);
        let used = conversation.model.as_deref().map_or("Its model".to_string(), crate::model::pretty);
        let reset = conversation
            .usage
            .as_ref()
            .and_then(|u| u.resets_at)
            .map_or(String::new(), |at| format!(" until {}", crate::ask::Time(at).iso()));
        let agent = crate::bridge::identity(conversation, &crate::bridge::hostname());
        let mut ask = crate::ask::Ask::new(crate::ask::AskKind::Approve, &format!("Carry {label} on with another model?"), agent, 0);
        ask.body = format!(
            "{used} is used up on every account{reset}. Zero can carry {label} on now as another model, its history kept, \
             or it waits for the reset."
        );
        ask.options = models.iter().map(|m| crate::model::pretty(m)).chain(["Wait for the reset".to_string()]).collect();
        let id = inbox.create(ask, false).id;
        made.lock().unwrap().insert(id, (conversation.id.clone(), models));
    }));
    let (mut events, weak) = (inbox.subscribe(), Arc::downgrade(daemon));
    tokio::spawn(async move {
        loop {
            let ask = match events.recv().await {
                Ok(crate::inbox::InboxEvent::Ask(ask)) if ask.state.is_final() => ask,
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => return,
            };
            let Some((task, models)) = offers.lock().unwrap().remove(&ask.id) else { continue };
            let chosen = ask.choice.filter(|_| ask.state == crate::ask::AskState::Answered).and_then(|i| models.get(i).cloned());
            let (Some(model), Some(daemon)) = (chosen, weak.upgrade()) else { continue };
            if let Err(error) = daemon.carry_on_as(&task, &model).await {
                eprintln!("zerod: couldn't carry {task} on as {model}: {error}")
            }
        }
    });
}

/// Codex runs Zero's check of its shell commands (codex::HOOK) only once it's trusted, an entry in the user's own
/// config.toml: the user is asked once per hash, and zerod writes it on their yes alone. "Not now" is kept (its hash in
/// `codex-hook.json`), so it isn't asked again; an ask left to lapse is asked again at a later start.
pub fn ask_codex_hook_trust(daemon: &Arc<Daemon>, inbox: &Arc<Inbox>) {
    let kept = daemon.home().join("codex-hook.json");
    let declined = move || -> Vec<String> { std::fs::read(&kept).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default() };
    let open: Arc<std::sync::Mutex<std::collections::HashMap<String, crate::codex::HookTrust>>> = Default::default();
    let (asks, made, said_no) = (Arc::downgrade(inbox), open.clone(), declined.clone());
    let weak = Arc::downgrade(daemon);
    crate::codex::ask_trust_with(Box::new(move |trust| {
        let (Some(inbox), Some(daemon)) = (asks.upgrade(), weak.upgrade()) else { return };
        if said_no().contains(&trust.hash) || made.lock().unwrap().values().any(|t| t.hash == trust.hash) {
            return;
        }
        let Some(conversation) = daemon.summary(&trust.task) else { return };
        let agent = crate::bridge::identity(&conversation, &crate::bridge::hostname());
        let mut ask = crate::ask::Ask::new(crate::ask::AskKind::Approve, "Let Zero check Codex's shell commands?", agent, 0);
        ask.body = format!(
            "Zero gives its Codex tasks a hook, `zero server check`, that refuses a dev server or watcher started by hand \
             and says to run it with `zero server` instead, so Zero can see, sleep and stop it. Codex runs a hook only once \
             you trust it. Trust adds one entry to {}: `[hooks.state.\"{}\"]` with `trusted_hash = \"{}\"`. It trusts that \
             exact hook and nothing else; if it ever changes, Codex stops running it until it's trusted again. Not now: Codex \
             tasks are only told to use `zero server`.",
            trust.config.display(),
            trust.key,
            trust.hash
        );
        ask.options = vec!["Trust it".into(), "Not now".into()];
        let id = inbox.create(ask, false).id;
        made.lock().unwrap().insert(id, trust);
    }));
    let (mut events, home, answers) = (inbox.subscribe(), daemon.home().to_path_buf(), Arc::downgrade(inbox));
    tokio::spawn(async move {
        loop {
            let ask = match events.recv().await {
                Ok(crate::inbox::InboxEvent::Ask(ask)) if ask.state.is_final() => ask,
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => return,
            };
            let Some(trust) = open.lock().unwrap().remove(&ask.id) else { continue };
            // The user's yes in Zero alone: an answer read back from asks.jsonl, which any process of theirs can write,
            // isn't one.
            let theirs = answers.upgrade().is_some_and(|inbox| inbox.answered_here(&ask.id));
            match ask.state {
                crate::ask::AskState::Answered if ask.choice == Some(0) && theirs => {
                    let written =
                        tokio::task::spawn_blocking(move || crate::codex::trust_hook(&trust.config, &trust.key, &trust.hash)).await;
                    if let Ok(Err(error)) | Err(error) = written.map_err(|e| e.to_string()) {
                        eprintln!("zerod: couldn't trust Zero's hook in Codex: {error}")
                    }
                }
                // Not now, or a reply that declines it.
                crate::ask::AskState::Declined => {
                    let mut no = declined();
                    no.push(trust.hash);
                    let _ = std::fs::write(home.join("codex-hook.json"), serde_json::to_vec(&no).unwrap_or_default());
                }
                _ => {}
            }
        }
    });
}

/// A task with a blocking ask open (`zero ask --block`) hears nothing else until it's answered, but urgent news
/// (following::Heard::Urgent): the inbox tells the daemon which tasks those are.
pub fn hold_while_blocked(daemon: &Arc<Daemon>, inbox: &Arc<Inbox>) {
    let inbox = Arc::downgrade(inbox);
    daemon.hold_while(Box::new(move |session| {
        inbox.upgrade().is_some_and(|inbox| {
            inbox
                .open_asks()
                .iter()
                .any(|a| a.blocks && (a.agent.reference.as_deref() == Some(session) || a.agent.name == format!("zerod-{session}")))
        })
    }));
}

/// What in the inbox wakes a task ending its turn waiting, so it isn't told nothing does: a note saying on whom
/// (`zero note --waiting`, `--needs`), and its workers' asks open to the user (the answer wakes the worker, whose
/// report wakes it).
pub fn know_what_wakes(daemon: &Arc<Daemon>, inbox: &Arc<Inbox>) {
    let (notes, asks) = (Arc::downgrade(inbox), Arc::downgrade(inbox));
    daemon.know_who(
        Box::new(move |conversation| notes.upgrade().is_some_and(|inbox| crate::board::says_who(conversation, &inbox.asks()))),
        Box::new(move |session| {
            asks.upgrade().is_some_and(|inbox| {
                inbox.open_asks().iter().any(|a| {
                    !matches!(a.kind, crate::ask::AskKind::Note | crate::ask::AskKind::Message)
                        && (a.agent.reference.as_deref() == Some(session) || a.agent.name == format!("zerod-{session}"))
                })
            })
        }),
    );
}

/// How long a finished worker stays after its answer before it's put away, in seconds.
const FINISHED_WORKER_AFTER: i64 = 3600;

/// Archives each task done for as long as the settings say (a day, unless the user changed it), or once the user has
/// read it, looked at every minute. Counted from when it said it was done, so a restart doesn't start it again.
pub async fn archive_completed(zerod: Zerod) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let settings = Settings::load(zerod.daemon.home());
        let asks = zerod.inbox.asks();
        // Its last answer, or its last note (`zero note --done`), whichever came later: when it said it was done.
        let said = |id: &str| -> Option<i64> {
            // The summary keeps the latest answer: the whole conversation needn't be copied, or a parked one loaded.
            let answered = zerod.daemon.summary(id).and_then(|c| {
                c.items.iter().rev().find(|i| matches!(i.kind, crate::model::ItemKind::Agent { final_answer: true, .. })).and_then(|i| i.at)
            });
            let noted = asks
                .iter()
                .filter(|a| a.kind == crate::ask::AskKind::Note && a.agent.reference.as_deref() == Some(id))
                .map(|a| a.created_at.0)
                .max();
            // Items are stamped in milliseconds, asks in seconds.
            answered.map(|ms| ms / 1000).max(noted)
        };
        let board = zerod.board();
        let due = crate::board::due_to_archive(&board, now, settings.archive_after(), &said);
        let due = due.into_iter().filter(|id| !zerod.daemon.words_wait(id));
        for id in due.filter(|id| !settings.archive_once_read() || zerod.daemon.has_read(id)) {
            if let Err(error) = zerod.daemon.archive(&id).await {
                eprintln!("zerod: couldn't archive completed {id}: {error}")
            }
        }
        // A worker that finished, its lead has its report and nothing of its own is open (no follow, watch or wake-up
        // either): put away a while after, a message to it brings it back (Daemon::resolve). Off with the setting off.
        if settings.archive_after().is_none() {
            continue;
        }
        let daemon = &zerod.daemon;
        for id in crate::board::finished_workers(&board, now, FINISHED_WORKER_AFTER, &said) {
            // Follows its lead shares (its pull requests, passed with its report) are the lead's to carry on with.
            let lead = daemon.summary(&id).and_then(|w| w.parent).unwrap_or_default();
            let open = zerod.following.unshared(&id, &lead) > 0 || !daemon.watches(Some(&id)).is_empty() || daemon.next_wake(&id).is_some();
            if !open
                && daemon.finished(&id)
                && let Err(error) = daemon.archive(&id).await
            {
                eprintln!("zerod: couldn't put away finished worker {id}: {error}")
            }
        }
    }
}

/// Each op to its topic's handler.
async fn handle(zerod: &Zerod, request: Request) -> Result<Value, String> {
    match request.op.as_str() {
        "integrations" | "linearTeams" | "connectLinear" | "disconnectLinear" | "connectSlack" | "disconnectSlack" | "refreshSlack"
        | "slack" | "linear" => integrations::handle(zerod, request).await,
        "pad" | "padPurge" | "later" | "loops" | "loop" | "saveLoop" | "deleteLoop" => notes::handle(zerod, request),
        "watch" | "watchFile" | "watches" | "unwatch" | "remind" | "schedule" | "schedules" | "unschedule" | "follow" | "unfollow"
        | "following" => watches::handle(zerod, request).await,
        "serverStart" | "serverExpose" | "servers" | "serverLogs" | "serverRestart" | "serverStop" | "serverCa" => {
            servers::handle(zerod, request).await
        }
        "start" | "spawn" | "adopt" | "detach" | "setParent" | "setCwd" | "move" | "migrate" | "archive" | "archiveTasks" | "unarchive"
        | "archived" | "saveForLater" | "resumeLater" | "restartStatus" | "restart" | "stopLeft" => {
            sessions::lifecycle(zerod, request).await
        }
        "release" | "resume" | "openTerminal" | "openTerminalThere" | "closeTerminal" | "rewindPreview" | "rewind" | "unrewind"
        | "branch" | "switch" | "interrupt" | "stop" | "restartAgent" | "pause" | "unpause" => sessions::control(zerod, request).await,
        "send" | "queue" | "unqueue" | "notify" | "decide" | "answer" | "seen" | "introduce" => sessions::messages(zerod, request).await,
        "label" | "setPermissions" | "setAdvisor" | "placeInWorkspace" | "setStatus" | "attr" | "issue" | "table" | "place" | "expect"
        | "stopCommand" => sessions::properties(zerod, request).await,
        "hello" | "selfCheck" | "list" | "get" | "workers" | "result" | "wait" | "usage" | "board" | "recent" | "items" | "window"
        | "outline" | "anchor" | "moveFolders" | "locate" => sessions::reads(zerod, request).await,
        // "Open in": the apps a task's folder opens in on this machine, and opening it in one (open_in.rs).
        "openTargets" | "openIn" => {
            // Another machine's task: its folder opened here over SSH (open_in::remote_targets). Offered once a host is
            // known; a failed open says what failed, with no check before.
            if let Some((device, folder)) = crate::federation::folder_there(zerod, &request.session()?) {
                let apps = crate::open_in::app_folders(&zerod.daemon.user_home());
                let host = crate::federation::ssh_target(zerod, &device).await;
                if request.op == "openTargets" {
                    return Ok(json!(host.and_then(|host| crate::open_in::remote_targets(&host, &folder, &apps)).unwrap_or_default()));
                }
                let target = request.name.as_deref().ok_or("Open it in which app?")?;
                let scratch = zerod.daemon.home().join("open-in");
                let argv = crate::open_in::remote_command(&host?, &folder, target, &apps, &scratch)?;
                let opened =
                    std::process::Command::new(&argv[0]).args(&argv[1..]).status().map_err(|e| format!("Couldn't open it: {e}"))?;
                return if opened.success() { Ok(Value::Null) } else { Err("The app didn't open it".into()) };
            }
            let folder = std::path::PathBuf::from(zerod.daemon.get(&request.session()?).ok_or("No such task")?.cwd);
            let apps = crate::open_in::app_folders(&crate::projects::user_home());
            if request.op == "openTargets" {
                return Ok(json!(crate::open_in::targets(&folder, &apps)));
            }
            let argv = crate::open_in::command(&folder, request.name.as_deref().ok_or("Open it in which app?")?, &apps)?;
            let opened = std::process::Command::new(&argv[0]).args(&argv[1..]).status().map_err(|e| format!("Couldn't open it: {e}"))?;
            if opened.success() { Ok(Value::Null) } else { Err("The app didn't open it".into()) }
        }
        // An agent's commit signed where the agents' key is, over the link (git.rs `sign_command`).
        "gitSign" => crate::tunnel::sign_over_link(zerod, request.args.as_ref().unwrap_or(&Value::Null)).await,
        // The branch a task's folder is on now (it may have moved since the task began); none off a repository.
        "branchNow" => Ok(json!({"branch": zerod.daemon.branch_now(&request.session()?)?})),
        // The relay link's state, keys left out: the user's own to read from a terminal (`tunnel` is the app's).
        "relayStatus" => Ok(zerod.integrations.tunnel.link_status()),
        "projectFolders" => Ok(json!(crate::projects::list(zerod.daemon.home()))),
        // With what Zero stopped for the memory budget lately (budget.rs), for the card.
        "memory" => Ok(crate::budget::shortage()),
        "heavyQueue" => Ok(zerod.heavy.list()),
        "machineLimits" | "setMachineLimits" => crate::budget::op(zerod, &request.op, request.args.as_ref().unwrap_or(&Value::Null)),
        "storage" => Ok(crate::storage::storage(&zerod.daemon, false)),
        "storageClear" => crate::storage::clear(&zerod.daemon, request.kind.as_ref().and_then(Value::as_str).unwrap_or("")).await,
        "worktrees" => Ok(crate::storage::worktrees(&zerod.daemon)),
        "tailscale" => Ok(zerod.integrations.tailscale.read().await),
        "tailscaleServe" => zerod.integrations.tailscale.serve().await,
        "tailscaleStop" => zerod.integrations.tailscale.stop().await,
        "tailscaleCode" => zerod.integrations.tailscale.code(),
        "worktreeRemove" => {
            let path = request.path.as_deref().ok_or("Which worktree?")?;
            crate::storage::remove(&zerod.daemon, path, request.force.unwrap_or(false)).await
        }
        "addProjectFolder" => {
            crate::projects::add(zerod.daemon.home(), request.cwd.as_deref().unwrap_or(""), request.name.as_deref()).map(|p| json!(p))
        }
        "switchAccount" => {
            let signin = request.signin.as_ref().and_then(Value::as_str).ok_or("Which account?")?;
            zerod.daemon.move_to_account(&request.session()?, signin).await.map(|_| Value::Null)
        }
        "browseFolders" => crate::projects::folders(&crate::projects::user_home(), request.cwd.as_deref()),
        "removeProjectFolder" => crate::projects::remove(zerod.daemon.home(), request.cwd.as_deref().unwrap_or("")).map(|p| json!(p)),
        "agentModels" => {
            crate::agent_models::list(&zerod.daemon, request.provider, crate::agent_models::signin_of(request.signin.as_ref())).await
        }
        "browserCall"
        | "browsers"
        | "browserState"
        | "checkSafari"
        | "openFirefox"
        | "firefox"
        | "browserSettings"
        | "saveBrowserSettings"
        | "browserPick"
        | "browserControl"
        | "extensionZip"
        | "extensionVersion"
        | "browserSetup"
        | "zeroBrowser" => browser::handle(zerod, request).await,
        "desktopCall" | "desktopStop" => desktop::handle(zerod, request).await,
        "signIns"
        | "saveSignIn"
        | "renameSignIn"
        | "signInAtLimit"
        | "codexSignIn"
        | "codexSignInCallback"
        | "claudeSignIn"
        | "claudeToken"
        | "signInCode"
        | "deleteSignIn"
        | "defaultSignIn"
        | "readUsage"
        | "readClaudeLogins"
        | "accountActivity"
        | "claudeModels" => signins::handle(zerod, request).await,
        "agentAsk" | "create" | "asks" | "choose" | "answerAsk" | "reply" | "takeBack" | "withdraw" | "dismiss" | "cancelRun"
        | "askpass" | "runPassword" | "deliver" | "message" | "close" | "switchModel" => inbox::handle(zerod, request).await,
        "gitAccount" | "gitCheck" | "gitTokenStatus" => git(zerod, request).await,
        "adoptTunnel" | "tunnel" | "setRelay" | "pairCode" | "pairWith" | "pairConfirm" | "push" | "tellDevices" | "appState"
        | "presence" | "trustDevice" => crate::tunnel::op(zerod, &request.op, request.args.unwrap_or_default()).await,
        "mcpSignIn" => mcp_sign_in(zerod, request).await,
        "taskChanges" | "fileDiff" | "folder" | "file" | "commands" | "files" => {
            let asked = crate::files::Asked {
                session: request.session.as_deref(),
                path: request.path.as_deref(),
                base: request.base.as_deref(),
                ignored: request.ignored == Some(true),
                at: request.at,
            };
            crate::files::op(zerod, &request.op, asked).await
        }
        "mcpServers" | "saveMcpServer" | "deleteMcpServer" | "reloadMcpServer" | "workspaces" | "saveWorkspace" | "deleteWorkspace"
        | "reorderWorkspaces" | "arrangeTasks" | "settings" | "configure" | "gitKey" | "devices" | "saveDevice" | "removeDevice"
        | "adoptDevices" => setup(zerod, request),
        "mesh" => Ok(zerod.mesh.status()),
        "machines" | "machineInvite" | "machineTake" | "machineConfirm" | "machineRemove" => {
            machines::op(zerod, &request.op, request.args.unwrap_or_default()).await
        }
        other => unknown(other),
    }
}

/// Settings › Agents › Git's lookups on GitHub, with the user's GitHub CLI: an account's committer, and whether the
/// agents' key is one of its signing keys.
async fn git(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let login = request.args.as_ref().and_then(|a| a["login"].as_str()).unwrap_or("").to_string();
    match request.op.as_str() {
        "gitAccount" => crate::git::account(&login)
            .await
            .map(|(name, email)| json!({"login": login.trim().trim_start_matches('@'), "name": name, "email": email})),
        "gitCheck" => Ok(json!({"title": crate::git::on_github(&login, zerod.daemon.home()).await})),
        "gitTokenStatus" => Ok(crate::git::token_status().await),
        other => unknown(other),
    }
}

/// Settings › MCP servers' Sign in, for a server of Claude Code's own: Claude's sign-in link (mcp_auth.rs), run as the
/// user's default Claude account, in the server's project for one of a project's.
async fn mcp_sign_in(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let args = request.args.unwrap_or_default();
    let server = args["server"].as_str().filter(|s| !s.is_empty()).ok_or("Which server?")?.to_string();
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    let cwd = args["cwd"].as_str().filter(|c| !c.is_empty()).unwrap_or(&home).to_string();
    let signins = &zerod.daemon.signins;
    let env = match signins.default_for(Provider::Claude) {
        Some(signin) => signins.environment(&signin)?,
        None => vec![],
    };
    let job = crate::mcp_auth::Job { server, provider: Provider::Claude, cwd, env, mcp: vec![] };
    Ok(json!({"page": zerod.daemon.mcp_auth.sign_in(job).await?}))
}

fn unknown(op: &str) -> Result<Value, String> {
    Err(format!("Unknown op {op}"))
}

/// Zero's own setup: MCP servers, workspaces, and the inbox's settings.
fn setup(zerod: &Zerod, request: Request) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    match request.op.as_str() {
        // MCP servers set up in Zero: each task's CLI gets its workspace's as it starts.
        "mcpServers" => Ok(json!(daemon.mcp_listed())),
        "saveMcpServer" => {
            let server =
                serde_json::from_value(request.server.clone().ok_or("Which server?")?).map_err(|e| format!("Not a server: {e}"))?;
            let saved = daemon.mcp_servers.save(server)?;
            let _ = zerod.notices.send("mcp");
            // As it is now, to the tasks running: not skipped for what it was.
            daemon.mcp_changed(&saved.id);
            let (daemon, server) = (daemon.clone(), saved.clone());
            tokio::spawn(async move {
                daemon.mcp_waits(&server).await;
                daemon.push_mcp_everywhere()
            });
            Ok(json!(saved))
        }
        "reloadMcpServer" => {
            daemon.mcp_servers.reload(request.server.as_ref().and_then(|s| s.as_str()).ok_or("Which server?")?);
            daemon.push_mcp_everywhere();
            Ok(Value::Null)
        }
        "deleteMcpServer" => {
            let id = request.server.as_ref().and_then(|s| s.as_str()).ok_or("Which server?")?;
            daemon.mcp_servers.delete(id)?;
            if let Some(integrations) = daemon.integrations.get() {
                integrations.forget_mcp(id)
            }
            let _ = zerod.notices.send("mcp");
            daemon.push_mcp_everywhere();
            Ok(Value::Null)
        }
        "saveWorkspace" => {
            let workspace = serde_json::from_value(request.workspace.clone().ok_or("Which workspace?")?)
                .map_err(|e| format!("Not a workspace: {e}"))?;
            let saved = daemon.workspaces.save_as(workspace, request.new)?;
            let _ = zerod.notices.send("workspaces");
            Ok(json!(saved))
        }
        "deleteWorkspace" => {
            daemon.workspaces.delete(&request.workspace_id().ok_or("Which workspace?")?)?;
            let _ = zerod.notices.send("workspaces");
            Ok(Value::Null)
        }
        "reorderWorkspaces" => {
            let ordered = daemon.workspaces.reorder(request.order.as_deref().ok_or("In which order?")?)?;
            let _ = zerod.notices.send("workspaces");
            Ok(json!(ordered))
        }
        // A workspace's tasks in the user's own order (the sidebar's Manual sort): its leads, and each one's workers in
        // the same list, kept here so every page shows the same. Only tasks there are: one gone, or an id that is
        // none's, is left out.
        "arrangeTasks" => {
            let workspace = request.workspace_id().ok_or("Which workspace?")?;
            let sessions = request.sessions.clone().ok_or("Which tasks, in which order?")?;
            // Another machine's tasks too, by their ids here (federation.rs): one order on every machine.
            let mirrored: std::collections::HashSet<String> =
                crate::federation::list(zerod).into_iter().filter_map(|s| s["id"].as_str().map(str::to_string)).collect();
            let known = sessions.into_iter().filter(|id| daemon.session(id).is_ok() || mirrored.contains(id)).collect();
            daemon.workspaces.arrange(&workspace, known, crate::shared::here(zerod).as_deref())?;
            let _ = zerod.notices.send("workspaces");
            Ok(Value::Null)
        }
        "workspaces" => Ok(json!(daemon.workspaces.list())),
        "devices" => {
            let devices = zerod.integrations.devices.list();
            let listed = devices.iter().map(|d| {
                let mut listed = json!(d);
                listed["inEffect"] = json!(d.in_effect());
                for (field, value) in crate::device_state::of(zerod, &d.key).as_object().into_iter().flatten() {
                    listed[field] = value.clone()
                }
                if let Some(until) = crate::federation::limited(zerod, &d.key) {
                    listed["limitedUntil"] = json!(until)
                }
                listed
            });
            Ok(json!(listed.collect::<Vec<_>>()))
        }
        "saveDevice" => {
            let device =
                serde_json::from_value(request.device.clone().ok_or("Which device?")?).map_err(|e| format!("Not a device: {e}"))?;
            let saved = zerod.integrations.save_device(device)?;
            let _ = zerod.notices.send("devices");
            Ok(json!(saved))
        }
        "adoptDevices" => {
            let devices =
                serde_json::from_value(request.devices.clone().ok_or("Which devices?")?).map_err(|e| format!("Not devices: {e}"))?;
            let adopted = zerod.integrations.adopt_devices(devices)?;
            if adopted {
                let _ = zerod.notices.send("devices");
            }
            Ok(json!({"adopted": adopted}))
        }
        "removeDevice" => {
            let key = request.key.as_deref().ok_or("Which device?")?;
            let gone = zerod.integrations.devices.list().into_iter().find(|d| d.key == key);
            // On zerod's socket (an app, or an agent's command): said so, as a page's removal names its device.
            eprintln!("zerod: {:?} removed by a client of zerod's socket", gone.as_ref().map(|d| d.name.as_str()));
            zerod.integrations.remove_device(key)?;
            let _ = zerod.notices.send("devices");
            if let Some(gone) = &gone {
                crate::account::removed(zerod, gone);
            }
            // A paired Mac is told, so it forgets this one too: either can then pair again from either side.
            if let Some(mac) = gone.filter(|d| d.kind == crate::devices::Kind::Mac && d.mac.is_some()) {
                tokio::spawn(crate::tunnel::tell_unpaired(zerod.clone(), mac));
            }
            Ok(Value::Null)
        }
        "settings" => {
            let mut settings = json!(Settings::load(daemon.home()));
            if let Some(key) = crate::git::public_key(daemon.home()) {
                settings["gitPublicKey"] = json!(key)
            }
            settings["buildCacheTools"] = crate::build_cache::tools(crate::build_cache::installed);
            settings["terminalApp"] = json!(crate::daemon::terminal_app(daemon.home()));
            // The user's models too say which Claude Code said take no advisor (`advisor: false`), for the picker.
            if let Some(models) = settings.get_mut("models") {
                *models = daemon.with_advisor(models.take())
            }
            let writes = zerod.integrations.writes();
            settings["slackPosts"] = json!(writes.slack_posts);
            settings["linearChanges"] = json!(writes.linear_changes);
            settings["runRules"] = json!(zerod.integrations.run_rules());
            Ok(settings)
        }
        // The agents' signing key, taken from a file the user chose: its public half back, for GitHub.
        "gitKey" => {
            let from = request.args.as_ref().and_then(|a| a["path"].as_str()).ok_or("Which key file?")?;
            let taken = crate::git::take_key(std::path::Path::new(from), daemon.home()).map(|key| json!({"publicKey": key}));
            crate::shared::share_settings(zerod, true);
            taken
        }
        "configure" => {
            zerod.integrations.set_writes(request.slack_posts, request.linear_changes)?;
            if let Some(rules) = request.run_rules {
                zerod.integrations.set_run_rules(rules)?;
            }
            configure(zerod, request.settings)
        }
        other => unknown(other),
    }
}

/// The settings given over the ones kept, applied and kept.
fn configure(zerod: &Zerod, given: Settings) -> Result<Value, String> {
    let daemon = &zerod.daemon;
    let mut settings = Settings::load(daemon.home());
    settings.take_back = given.take_back.or(settings.take_back);
    settings.ttl = given.ttl.or(settings.ttl);
    settings.places = given.places.or(settings.places);
    settings.archive_completed = given.archive_completed.or(settings.archive_completed);
    settings.git = given.git.map(crate::git::AgentGit::upgraded).or(settings.git);
    settings.subagents = given.subagents.or(settings.subagents);
    settings.models = given.models.or(settings.models);
    settings.compact_window = given.compact_window.or(settings.compact_window);
    settings.build_cache = given.build_cache.or(settings.build_cache);
    settings.stuck = given.stuck.or(settings.stuck);
    settings.terminal = given.terminal.or(settings.terminal);
    settings.plain_answers = given.plain_answers.or(settings.plain_answers);
    if let Some(given) = given.mesh {
        settings.mesh.get_or_insert_default().extend(given)
    }
    settings.apply_git(daemon.home());
    settings.apply(&zerod.inbox);
    // Running agents read the window only as they start: those started with another start again with it.
    let restarting = daemon.clone();
    tokio::spawn(async move { restarting.compact_window_changed().await });
    let _ = std::fs::write(daemon.home().join("settings.json"), serde_json::to_vec_pretty(&settings).unwrap_or_default());
    crate::shared::share_settings(zerod, true);
    Ok(Value::Null)
}

/// How many of a session's latest items a snapshot carries.
pub const RECENT: usize = 40;

#[cfg(test)]
mod tests {
    #[test]
    fn a_day_reads_as_the_user_reads_one() {
        assert_eq!(super::day(1_801_336_380_000), "30 Jan");
    }
}
