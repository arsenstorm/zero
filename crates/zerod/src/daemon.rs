//! The daemon's sessions: started in a folder, kept under `<home>/sessions/<id>/`, loaded again at start-up,
//! and resumed with a new runtime process whenever one is wanted. A session can start others (a lead and its
//! workers): each worker's outcome is put to its lead as a message once the lead is between turns.

mod adopt;
mod archive;
mod heard;
mod moving;
pub(crate) use heard::users_own;
pub use moving::Moved;
mod inbox;
mod pause;
mod rewind;
mod send;
mod servers;
pub use servers::InUse;
mod start;
mod terminals;
mod watches;

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, UNIX_EPOCH};

use tokio::sync::broadcast;

use crate::model::{Attention, Change, Conversation, Event, ItemKind, Opened, Permissions, Provider, Queued, Status};
use crate::process;
use crate::session::{Message, ModelChoice, Session, Transport};
use crate::{claude, now, now_ms};

use archive::archived_with;
pub use heard::{clock, report};
pub use inbox::Sessions;
pub use rewind::Rewind;
use send::kept_pending;
pub use terminals::{Opener, default_terminal, open_args, quoted, set_terminal_wait, terminal_app, terminal_script};

/// Starts a session's runtime process: its conversation, its folder in the daemon's home, and the command line
/// its provider starts with.
pub type Runtime = Arc<dyn Fn(&Conversation, &Path, &[String]) -> io::Result<Transport> + Send + Sync>;

/// The real one: the provider's CLI in the session's folder, its errors in the session's stderr.log.
pub fn real_runtime() -> Runtime {
    Arc::new(|conversation, dir, argv| process::spawn(argv, Path::new(&conversation.cwd), &conversation.id, Some(&dir.join("stderr.log"))))
}

const PAUSED: &str = "paused-by-user.json";
const SAVED: &str = "saved-for-later.json";
/// Whether a task has a blocking ask open (the inbox knows).
pub type Blocked = Box<dyn Fn(&str) -> bool + Send + Sync>;

/// What's done for a task whose model is used up on every account: offered another (server.rs offer_models).
pub type Offer = Box<dyn Fn(&Conversation) + Send + Sync>;
/// A user's queued words as they go to the agent: the note on its open asks added then (the inbox's to say).
/// Whether a task's own note says who it waits on (board::says_who), from the inbox.
pub type SaysWho = Box<dyn Fn(&Conversation) -> bool + Send + Sync>;
/// Whether an ask (by its id) is open and made by one of these sessions, from the inbox.
pub type OpenAsk = Box<dyn Fn(&str, &[String]) -> bool + Send + Sync>;
/// What else hears a task's turn end (the inbox, keeping the agent's answer with the ask it answers).
pub type Ended = Box<dyn Fn(&Conversation) + Send + Sync>;
/// A turn's end told to the machines whose tasks wrote to it (federation::tell_ended): what became of it, and whether quietly.
pub type EndedElsewhere = Box<dyn Fn(&Conversation, &str, bool) + Send + Sync>;
/// Whether a task on a linked machine has the id or name a waiter waits on (federation::waits_elsewhere).
pub type WaitsElsewhere = Box<dyn Fn(&str) -> bool + Send + Sync>;
/// Gives a worker's report to its lead on another linked machine (`Conversation::reports_to`; federation.rs).
/// With whether it's an ask passed up (Inbox::pass_up) rather than a report.
pub type ReportsElsewhere = Box<dyn Fn(&Conversation, &str, bool) + Send + Sync>;
/// A lead's pause, unpause or archive (`op`) told its workers on linked machines (federation::team_elsewhere).
pub type TeamElsewhere = Box<dyn Fn(&str, &[String]) + Send + Sync>;
pub type Noted = Box<dyn Fn(&str, String) -> String + Send + Sync>;

/// The agents' processes one zerod hands the next across a restart (Daemon::hand_off, take_over).
const HANDOFF: &str = "handoff.json";
/// The models Claude Code said take no advisor, a JSON list kept across restarts (heard.rs drop_advisor).
const NO_ADVISOR: &str = "no-advisor.json";
/// Each task's reply the user has seen (its answer's item, and when), on any client: seen.json.
const SEEN: &str = "seen.json";
/// In an archived task's folder: when it went, and with whom (the lead it went with; none, it went on its own).
const ARCHIVED: &str = "archived.json";
/// In a session's folder: its queue waits for the user.
const HELD: &str = "held";

pub struct Daemon {
    home: PathBuf,
    sessions: Mutex<Vec<Session>>,
    /// Each task's next.json as last read or written (Daemon::next): the board reads every task's several times a
    /// second.
    nexts: Mutex<HashMap<String, Option<crate::model::Next>>>,
    events: broadcast::Sender<Event>,
    runtime: Runtime,
    /// Each session's attention as last seen, to tell when a worker stops working.
    attention: Mutex<HashMap<String, Attention>>,
    /// Word for a session that it hasn't been given yet (it was busy or offline), kept in its folder as pending.json:
    /// the user's queued messages and reports for it, in order.
    pending: Mutex<HashMap<String, Vec<Queued>>>,
    /// Sessions whose queue waits for the user's say (they stopped the agent): nothing goes until released.
    held: Mutex<HashSet<String>>,
    /// Sessions with a queued message on its way to the agent: a turn's end is heard as several events, and each
    /// would otherwise take the next message before the first had made the session busy.
    delivering: Mutex<HashSet<String>>,
    /// Pinged whenever a queue changes, for the board.
    queues: broadcast::Sender<()>,
    /// The limit resets already waited for, by session, so each is waited for once.
    resets: Mutex<HashMap<String, i64>>,
    /// The user's home, where Claude Code keeps its sessions.
    user: Mutex<PathBuf>,
    /// How a task's terminal script is opened in the user's terminal app (terminals.rs): `open -a`, a stand-in in tests.
    terminal_opener: Mutex<Opener>,
    /// Whether a zerod.sock peer runs inside a session (`peer_inside`); unset, the real check, a stand-in in tests.
    inside: Mutex<Option<Inside>>,
    /// zerod is about to become a new build: words wait for it, rather than starting turns the restart would cut. Set
    /// with `first_turns` held, so no task starts after it (start.rs first_turn).
    restarting: std::sync::atomic::AtomicBool,
    /// Tasks whose first turn hasn't begun: it begins once their folder is kept for rewind, which takes its time on a
    /// busy machine. A pause and a restart wait for them (pause.rs), so none begins after they've looked; each with
    /// whether the user stopped it meanwhile, so it's stopped as it begins (send.rs stop).
    first_turns: Mutex<HashMap<String, bool>>,
    /// While a restart waits: each turn it waits on, and the command it's letting finish.
    held_up: Mutex<HashMap<String, String>>,
    /// Tasks of their own an agent started (`zero spawn --lead`), with that agent, until their first turn ends: nothing
    /// else of theirs is its news, but one that fails before then is.
    spawners: Mutex<HashMap<String, String>>,
    /// The models Claude Code said take no advisor (`NO_ADVISOR`): their tasks start without one.
    no_advisor: Mutex<std::collections::BTreeSet<String>>,
    /// Tasks sent back to end their turn properly: their next ending is taken as it is, so it can't go round.
    sent_back: Mutex<std::collections::HashSet<String>>,
    /// Turns in a row each task's CLI ended on a server or network error, that Zero carried on.
    carried_on: Mutex<HashMap<String, u32>>,
    /// Each session's last answer counted for its account's activity (heard.rs): a turn counts once.
    counted: Mutex<HashMap<String, String>>,
    /// New Claude tasks without a name get one from a small model (naming.rs): zerod's, not the tests', which would spend.
    naming: std::sync::atomic::AtomicBool,
    /// Its agents are the fake (fake_agent.rs): Claude's models are its fixed list, no Claude Code started for them.
    fake: std::sync::atomic::AtomicBool,
    /// This machine has nothing to hold a task in (`has_no_sandbox`): tasks start at Full access only.
    no_sandbox: std::sync::atomic::AtomicBool,
    /// Whether a task has a blocking ask open (Ask::blocks), as the inbox says: its events and reports wait then.
    blocked: std::sync::OnceLock<Blocked>,
    offer: std::sync::OnceLock<Offer>,
    noted: std::sync::OnceLock<Noted>,
    /// What tasks follow (following.rs): the pull requests they open are followed, and a turn waiting on nothing told.
    following: std::sync::OnceLock<Arc<crate::following::Following>>,
    says_who: std::sync::OnceLock<SaysWho>,
    /// Whether a task has an ask open to the user, from the inbox: its answer wakes the task.
    asking: std::sync::OnceLock<Blocked>,
    /// What a turn's ending is checked against, from the inbox: the ask `[zero: asked <id>]` names, and a done confirmed.
    open_ask: std::sync::OnceLock<OpenAsk>,
    done_confirmed: std::sync::OnceLock<SaysWho>,
    ended: std::sync::OnceLock<Ended>,
    ended_elsewhere: std::sync::OnceLock<EndedElsewhere>,
    waits_elsewhere: std::sync::OnceLock<WaitsElsewhere>,
    reports_elsewhere: std::sync::OnceLock<ReportsElsewhere>,
    /// Reports for leads elsewhere made before `reports_elsewhere` was given (zerod's start, before it serves).
    unwired_reports: Mutex<Vec<(Conversation, String)>>,
    /// Whether a lead here has a worker on a linked machine under way (`zero spawn --on`).
    workers_elsewhere: std::sync::OnceLock<WaitsElsewhere>,
    team_elsewhere: std::sync::OnceLock<TeamElsewhere>,
    /// Each worker's last report to its lead on another machine: the same news isn't given twice.
    reported_elsewhere: Mutex<HashMap<String, String>>,
    /// Tasks told nothing wakes them: not again until something could (a follow, a background run, a note saying who).
    /// ponytail: in memory; a restart may tell one once more.
    told_nothing_wakes: Mutex<HashSet<String>>,
    /// Workers that ended done: each leaves its lead's tree (archived) once its report has been handed to the lead.
    leaving: Mutex<HashSet<String>>,
    /// Sessions being archived now: their end is the archiving, not news for their lead.
    archiving: Mutex<HashSet<String>>,
    /// Sessions whose process Zero stops to carry them on as another account: that stop is no news for their lead.
    switching: Mutex<HashSet<String>>,
    /// Tasks carried on as the same borrowed login once a linked Mac gave it after a refusal (heard.rs `renew_copy`), by
    /// id, with that login: refused again on it, before a turn that works, it's signed out.
    renewed: Mutex<HashMap<String, String>>,
    /// A worker's answer from the turn sent back for its ending: its report, with what the turn that ends it adds.
    kept_reports: Mutex<HashMap<String, String>>,
    /// What's in archive/, kept in archive.json: listing it read every archived folder (hundreds) each time.
    archive_index: Mutex<Option<Vec<archive::Archived>>>,
    /// (lead, ticket) → when Zero last reminded the lead to set that row: once, until the row is set again.
    reminded_rows: Mutex<HashMap<(String, String), i64>>,
    /// What's known of each account (`account`) from its tasks' last turns: found signed out (true), when Zero's words
    /// to any task on it wait; or working (false), when none waits, whatever its own last failure says.
    signed_out: Mutex<HashMap<String, bool>>,
    /// Workers whose lead was told their account signed out: told once per sign-out, until a turn of theirs works or they
    /// go on as another account.
    told_signed_out: Mutex<std::collections::HashSet<String>>,
    /// Whether turns must end on Zero's ending (zerod turns it on; tests of other things run agents without one).
    endings: std::sync::atomic::AtomicBool,
    /// The turns a restart has paused, shown as paused until the new zerod carries them on.
    updating: Mutex<std::collections::HashSet<String>>,
    /// Sessions the user put on hold: parked, and kept parked whatever arrives for them, until resumed. Kept in
    /// paused-by-user.json (the restart's paused.json is its own, and short-lived).
    paused: Mutex<HashSet<String>>,
    /// Tasks the user saved for later, whole: on hold and off the board, not archived, until resumed from Later. Kept
    /// in saved-for-later.json.
    saved: Mutex<HashSet<String>>,
    seen: Mutex<HashMap<String, (String, i64)>>,
    pub workspaces: crate::workspaces::Workspaces,
    /// What every paired machine shares (shared.rs): the workspaces' store writes into it.
    pub shared: Arc<crate::shared::Shared>,
    /// Each task's code and this machine's character (urls.rs): every session's address.
    pub codes: crate::urls::Codes,
    /// The MCP servers set up in Zero, each task's CLI given its workspace's as it starts.
    pub mcp_servers: crate::mcp_servers::McpServers,
    /// Sign-ins to MCP servers tasks' CLIs say need one (mcp_auth.rs).
    pub mcp_auth: Arc<crate::mcp_auth::McpAuth>,
    /// Zero's own sign-ins to its remote MCP servers (integrations/mcp_oauth.rs), once given.
    pub integrations: std::sync::OnceLock<Arc<crate::integrations::Integrations>>,
    /// The CLIs' sign-ins, handed to each as a task starts.
    pub signins: crate::signins::SignIns,
    /// A lock per session held while its agent starts (resume).
    resuming: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Files watched for tasks (watches.rs), by id.
    watches: Mutex<HashMap<String, crate::watches::Watch>>,
    /// The watches kept from before a restart, followed again at open (carried::check).
    carried_watches: Mutex<Vec<String>>,
    /// Tasks' dev servers (servers.rs).
    pub(crate) servers: crate::servers::Servers,
    /// zero.test: this machine's CA, and whether the user's setup is done (local_names.rs).
    pub names: crate::local_names::Names,
    /// Each task's scheduled wakes (schedules.rs).
    schedules: Mutex<Vec<crate::schedules::Schedule>>,
    /// What each running task's processes use (uses.rs), as last sent to clients.
    uses: tokio::sync::watch::Sender<crate::uses::Tasks>,
    /// What tasks left running (left.rs), as last sent to clients.
    left: tokio::sync::watch::Sender<crate::left::Tasks>,
    me: Weak<Daemon>,
}

/// What a turn paused for an update says, as it's paused, and once it's carried on.
pub const PAUSED_FOR_UPDATE: &str = "Paused for Zero's update: it carries on once Zero has restarted";
pub const CARRIED: &str = "Zero updated: carrying on where it left off";
/// What a turn a zerod that went down cut short says once the next one carries it on (Daemon::report_cut_short), or
/// why it doesn't.
pub const WENT_DOWN_CARRIED: &str = "Zero went down under this task: carrying on where it left off";
pub const WENT_DOWN_NOT_CARRIED: &str = "Zero went down under this task and couldn't carry it on";
pub const WENT_DOWN_AGAIN: &str = "Zero went down under this task again soon after carrying it on, so it isn't carried on \
again (its own work may be what brings Zero down): send it a message to carry on";
/// What a task is told when its turn ends without saying where it left the task (no Zero ending), or on a question to
/// the user it never asked: sent once, unseen in the conversation. Every agent gets it, whichever runs the task.
pub const END_YOUR_TURN_MARK: &str = "Zero can't tell where your turn left the task";
pub const END_YOUR_TURN: &str = "Zero can't tell where your turn left the task. End it with exactly one of these as its last line: \
[zero: done] (the work is finished end to end: merged and deployed, verified, or the user said so; and only after \
`zero done` confirmed it, its token, or the user's Done to zero done --ask), [zero: waiting] \
(the next move is someone else's, not the user's: a review, CI, a deploy, QA), [zero: working] (pausing between steps), or [zero: asked <id>] (an ask of yours still open). Anything you need from the user (a decision, a command for them to run, steps for them to take) \
goes through zero ask, zero run or zero approve with --async (or Zero's zero_ask and zero_run tools), and the turn ends [zero: asked <id>]: a question left in \
your words reaches no one. Don't repeat your answer; do what's missing and end.";
/// What a task is told when its turn ends [zero: done] with nothing confirming it (`zero done`'s token, the user's Done).
pub const DONE_UNCONFIRMED: &str = "Zero can't tell where your turn left the task: it ended [zero: done], but nothing \
confirmed the task done since the user last spoke. If it's finished end to end, run zero done \"what's done\" and confirm \
with its token. Unsure, run zero done \"what's done\" --ask and end [zero: asked <its id>]: the user's answer decides, \
and no answer isn't a yes. Otherwise end [zero: waiting] or [zero: working]. Don't repeat your answer; do what's missing and end.";
/// What a task is told when its turn ends [zero: asked <id>] on an ask that isn't open, or isn't its own.
pub fn asked_not_open(id: &str) -> String {
    format!(
        "Zero can't tell where your turn left the task: it ended [zero: asked {id}], but {id} isn't an open ask of yours \
(answered, withdrawn, expired, or another task's). If you need the user, ask with zero ask, zero run or zero approve \
--async and end [zero: asked <its id>]. Otherwise end [zero: done], [zero: waiting] or [zero: working]. Don't repeat \
your answer; do what's missing and end."
    )
}
/// What a worker is told when its turn ends without Zero's ending: as a task's, in a worker's terms. Its lead hears how
/// it ended, and a decision it can't make (its lead's or the user's) is blocked, red on its row, not a reply.
pub const END_A_WORKERS_TURN: &str = "Zero can't tell where your turn left the task. You're a worker: your lead hears how you end. End it with \
exactly one of these as its last line: [zero: done] (your part is finished: your lead takes it from here), [zero: waiting] \
(the next move is someone else's: CI, a review, another worker; [zero: waiting on <task>] when it's another task's, \
whose next turn ending wakes you), [zero: blocked] (you can't go on without a decision or \
access you don't have, your lead's or the user's: mark it first with `zero blocked \"what you need\"`, confirmed with its \
token, and say exactly what would unblock you; your lead takes it to the user), or [zero: working] (pausing between steps). \
Don't repeat your answer; do what's missing and end.";
/// What a task the user moved under a lead is told, after who its lead is: a spawned worker's terms.
pub const WORKER_NOW: &str = "You're a worker: your lead hears how you end, not the user. Your final answer is your report \
to it. Your asks (`zero ask`, `zero run`, `zero approve`) go to your lead as your messages, not to the user: it answers \
with `zero send`, and takes to the user what only they can do. A run Zero runs at once (the user's rule, or its reviewer) \
runs for you too. \
A worker's done is its lead's to judge: `zero done` marks it at once.";
/// What a worker the user detached from its lead is told: it's a task of its own, its endings a lead's.
pub const ON_YOUR_OWN: &str = "You answer to the user directly now: reach them through zero ask, zero run or zero note, and \
end your turns as a task's (a [zero: done] only once `zero done` has confirmed it with its token). Your own workers stay \
under you.";
/// What a turn paused for a restart is told once the new zerod is up. Zero's own words, not the user's: never shown as
/// a message (core.rs leaves its item out).
/// What a task is told when its turn ends waiting with nothing to wake it: once, its reply taken as it is.
pub const NOTHING_WAKES_MARK: &str = "Nothing will wake you";
pub const NOTHING_WAKES: &str = "Nothing will wake you: you follow nothing and have nothing running. Follow what you wait on \
(`zero follow <url>`), end [zero: waiting on <task>] for another task, or say who you're waiting on.";
/// NOTHING_WAKES for a turn that ended [zero: working]: the two ways on, never a bare "carry on" (most such turns had
/// left the next step to the user).
pub const NOTHING_WAKES_WORKING: &str = "Nothing will wake you: your turn ended [zero: working], but you follow nothing \
and have nothing running, so no next step comes by itself. Either do the next step now, or end with what is true: \
[zero: asked <id>] with a card if it needs the user, [zero: waiting on <who>] with what you wait on, or [zero: done].";
/// What a lead is told when a worker's report reached it and the issue's row wasn't set in that turn (`zero issue`).
pub const ISSUE_ROW_MARK: &str = "The issue's row wasn't set";
/// Under the user's words when the task has asks open: for the agent, never shown as the user's.
pub const OPEN_ASKS_MARK: &str = "(Zero: your asks still open:";
pub const CARRY_ON: &str = "Zero restarted while you were working: your turn was paused between steps, and what you had running in the background was stopped. Please carry on where you left off, starting again what you still need.";
/// What a task waiting on the user's answer (the provider's own question or approval) is told: that went with the restart.
pub const CARRY_ON_WAITING: &str = "Zero restarted while you were waiting on the user: your question to them (or the approval you wanted) went with it, unanswered. Please ask again if you still need it, and carry on.";
/// What a task between turns with a run in the background is told: the run went with the restart.
pub const CARRY_ON_BACKGROUND: &str = "Zero restarted between your turns, which stopped what you had running in the background. Please start again what you still need, and carry on.";
/// Every carry-on: Zero's words, never the user's.
/// A turn its CLI gave up on, at a server or network error, past its own retries.
/// How many turns in a row a server error is carried on, before it's the user's.
pub const CARRIES_AFTER_ERROR: u32 = 3;
pub const CARRY_ON_AFTER_ERROR: &str = "Your last turn ended on a server error from your provider. Please carry on where you left off.";
/// What a turn a zerod that went down cut short is told (no pause between steps: it was cut off mid-step).
pub const CARRY_ON_AFTER_DOWN: &str = "Zero went down while you were working (zerod or the machine stopped without warning): your turn was cut off mid-step, and everything you had running was stopped. Check what your last step left half done, then carry on where you left off, starting again what you still need.";
pub const CARRIES: [&str; 4] = [CARRY_ON, CARRY_ON_WAITING, CARRY_ON_BACKGROUND, CARRY_ON_AFTER_DOWN];
/// What a working session is told when the user pauses it, steering its turn to an end it can be picked up from.
pub const WRAP_UP: &str = "The user is pausing you (for the night, or while they're away): finish the step you're on, leave the work so it can \
be picked up again, say where you are and what comes next, and end your turn. Don't start anything new.";
/// What a session paused mid-work is told when it's resumed.
pub const RESUMED: &str = "The user paused you and has now resumed you: carry on from where you left off.";
/// How long a restart waits for a running command before pausing its turn anyway: long enough for a test run, not
/// so long that everything already paused sits idle with no sign of why (a deploy isn't an agent's to run unattended).
const COMMAND_WAIT: Duration = Duration::from_secs(2 * 60);

/// How long an agent waits between turns, with nothing open, before its process is stopped (parked): finished work
/// shouldn't hold memory, and resuming takes seconds. Words for it resume it.
pub const PARK_AFTER: Duration = Duration::from_secs(3 * 60);
/// An offline task whose conversation nobody has wanted for this long leaves memory, kept as a summary.
pub const UNLOAD_AFTER: Duration = Duration::from_secs(10 * 60);

/// How a lead starts a worker; anything left out comes from the lead.
#[derive(Default, Clone, Debug)]
pub struct Options {
    pub cwd: Option<String>,
    /// A worker's lead on another linked machine (`Conversation::reports_to`).
    pub reports_to: Option<String>,
    /// The workspace to put it in; none, and its folder decides (a worker goes with its lead).
    pub workspace: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// The model Claude Code consults mid-turn (`--advisor`).
    pub advisor: Option<String>,
    pub permissions: Option<Permissions>,
    pub label: Option<String>,
    pub ticket: Option<String>,
    /// Start even though the provider is at its usage limit.
    pub force: bool,
    /// Images with the first message, by their files.
    pub images: Vec<String>,
    /// The sign-in its CLI runs as; none, and the CLI's default.
    pub signin: Option<String>,
    /// Its lead, for a worker.
    pub parent: Option<String>,
    /// The caller's id for it (`claim_id`); none, and zerod makes one.
    pub id: Option<String>,
    /// The task that made it (an agent's spawn, start, adopt or migrate); none, the user's. Its start repository is
    /// believed only as far as its maker's (Daemon::believed_start).
    pub maker: Option<String>,
}

/// Parks what's been idle long enough, looked at every minute while the daemon lives.
fn park_every_minute(daemon: &Arc<Daemon>) {
    let parker = Arc::downgrade(daemon);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            match parker.upgrade() {
                Some(daemon) => daemon.park(),
                None => return,
            }
        }
    });
}

/// Each session's changes heard by the daemon as they happen, while it lives.
fn hear_sessions(daemon: &Arc<Daemon>) {
    let mut heard = daemon.events.subscribe();
    let weak: Weak<Daemon> = Arc::downgrade(daemon);
    tokio::spawn(async move {
        loop {
            match heard.recv().await {
                Ok(event) => match weak.upgrade() {
                    Some(daemon) => {
                        if let Change::Item { item } = &event.change {
                            // Recorded as it starts, before a poll can find what it did.
                            if let Some(following) = daemon.following.get() {
                                following.touched(&event.session, &item.kind)
                            }
                            if item.status == crate::model::ItemStatus::Done {
                                // Ended: what it did to things followed is read now, not a poll later.
                                if let Some(following) = daemon.following.get() {
                                    following.acted(&event.session, &item.kind)
                                }
                                if let Some(url) = crate::following::opened(&item.kind) {
                                    daemon.follow_opened(&event.session, &url)
                                }
                            }
                        }
                        daemon.heard(&event.session)
                    }
                    None => return,
                },
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return,
            }
        }
    });
}

/// Its turn over and nothing of the provider's waiting on the user (an approval, a question): what's queued can go,
/// however the turn ended, a question to the user in prose included (the user's queued words answer it). Out of usage,
/// it waits for the reset, which tells it to go on.
fn between_turns(conversation: &Conversation) -> bool {
    conversation.status == Status::Idle
        && conversation.approvals.is_empty()
        && conversation.questions.is_empty()
        && conversation.attention() != Attention::Limited
}

/// Its CLI says it isn't signed in.
fn signed_out(conversation: &Conversation) -> bool {
    conversation.failure.as_ref().is_some_and(|f| f.kind == crate::model::FailureKind::SignIn)
}

/// The account a task's CLI runs as: one of Zero's sign-ins, or the CLI's own (none).
fn account(conversation: &Conversation) -> String {
    format!("{:?}:{}", conversation.provider, conversation.signin.as_deref().unwrap_or(""))
}

fn busy(attention: Attention) -> bool {
    matches!(attention, Attention::Working | Attention::Starting)
}

/// Whether the zerod.sock peer with this audit token runs inside the session with this id.
pub type Inside = Arc<dyn Fn(Option<[u32; 8]>, &str) -> bool + Send + Sync>;

impl Daemon {
    pub fn set_inside(&self, inside: Inside) {
        *self.inside.lock().unwrap() = Some(inside)
    }

    /// Whether the peer runs inside the session: a descendant of its CLI's process, or of the terminal's shell it's
    /// open in (terminals.rs), so a task's own `zero`, never another's naming it (an id is only a claim).
    pub fn peer_inside(&self, token: Option<[u32; 8]>, session: &str) -> bool {
        if let Some(inside) = self.inside.lock().unwrap().clone() {
            return inside(token, session);
        }
        let (Some(token), Ok(session)) = (token, self.session(session)) else { return false };
        let terminal = session.summary().terminal.and_then(|open| self.terminal_pid(&session.id(), &open));
        [session.pid(), terminal].into_iter().flatten().any(|pid| crate::peer::descends_from(token[5] as i32, pid))
    }

    /// The task the peer runs inside (`peer_inside`), if any: whose tools a connection on the agents' socket speaks for.
    pub fn task_of(&self, token: Option<[u32; 8]>) -> Option<String> {
        self.sessions().into_iter().map(|s| s.id().to_string()).find(|id| self.peer_inside(token, id))
    }

    /// Whether `id` is `lead` or a task under it: its workers, theirs, and on.
    pub fn under(&self, lead: &str, id: &str) -> bool {
        let parents: HashMap<String, Option<String>> = self.list().into_iter().map(|c| (c.id, c.parent)).collect();
        let mut at = Some(id.to_string());
        for _ in 0..=parents.len() {
            match at {
                Some(now) if now == lead => return true,
                Some(now) => at = parents.get(&now).cloned().flatten(),
                None => return false,
            }
        }
        false
    }

    /// The task `reference` names, by its id or its name, that is `lead` or a task under it: on the board or put away
    /// (a finished worker is archived an hour after its report, and its lead still calls it by name). None: no such
    /// task of `lead`'s. It changes nothing, where `resolve` brings an archived task back.
    pub fn own(&self, lead: &str, reference: &str) -> Option<String> {
        let reference = reference.trim();
        let live = self.list();
        let archived = self.archived_leads();
        let parents: HashMap<&str, Option<&str>> = live
            .iter()
            .map(|c| (c.id.as_str(), c.parent.as_deref()))
            .chain(archived.iter().map(|(id, _, parent)| (id.as_str(), parent.as_deref())))
            .collect();
        let under = |id: &str| {
            let mut at = Some(id);
            for _ in 0..=parents.len() {
                match at {
                    Some(now) if now == lead => return true,
                    Some(now) => at = parents.get(now).copied().flatten(),
                    None => return false,
                }
            }
            false
        };
        let named = live
            .iter()
            .filter(|c| c.id == reference || crate::bridge::label(c).eq_ignore_ascii_case(reference))
            .map(|c| c.id.as_str())
            .chain(
                archived.iter().filter(|(id, name, _)| id == reference || name.eq_ignore_ascii_case(reference)).map(|(id, ..)| id.as_str()),
            );
        named.into_iter().find(|id| under(id)).map(String::from)
    }

    pub fn open(home: &Path, runtime: Runtime) -> io::Result<Arc<Daemon>> {
        let root = home.join("sessions");
        std::fs::create_dir_all(&root)?;
        // ponytail: 4096 changes of slack per subscriber; one that falls further behind gets fresh snapshots.
        let (events, _) = broadcast::channel(4096);
        let mut dirs: Vec<PathBuf> =
            std::fs::read_dir(&root)?.filter_map(|entry| entry.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
        dirs.sort(); // ids sort by when they were made
        let (mut sessions, mut attention, mut pending, mut held) = (vec![], HashMap::new(), HashMap::new(), HashSet::new());
        for dir in dirs {
            match Session::load(&dir, events.clone()) {
                Ok(session) => {
                    let conversation = session.summary();
                    attention.insert(conversation.id.clone(), conversation.attention());
                    let words = kept_pending(&dir);
                    if !words.is_empty() {
                        pending.insert(conversation.id.clone(), words);
                    }
                    if dir.join(HELD).exists() {
                        held.insert(conversation.id.clone());
                    }
                    sessions.push(session);
                }
                Err(error) => eprintln!("zerod: skipped {}: {error}", dir.display()),
            }
        }
        let shared = Arc::new(crate::shared::Shared::open(home));
        let daemon = Arc::new_cyclic(|me| Daemon {
            home: home.into(),
            sessions: Mutex::new(sessions),
            nexts: Default::default(),
            events,
            runtime,
            attention: Mutex::new(attention),
            pending: Mutex::new(pending),
            held: Mutex::new(held),
            delivering: Mutex::new(HashSet::new()),
            queues: broadcast::channel(64).0,
            resets: Mutex::new(HashMap::new()),
            me: me.clone(),
            user: Mutex::new(PathBuf::from(std::env::var("HOME").unwrap_or_default())),
            terminal_opener: Mutex::new(terminals::open_app()),
            inside: Mutex::new(None),
            restarting: Default::default(),
            first_turns: Mutex::default(),
            held_up: Mutex::default(),
            updating: Mutex::default(),
            spawners: Mutex::default(),
            no_advisor: Mutex::new(
                std::fs::read(home.join(NO_ADVISOR)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(),
            ),
            sent_back: Mutex::default(),
            carried_on: Mutex::default(),
            counted: Mutex::default(),
            reminded_rows: Mutex::default(),
            leaving: Mutex::default(),
            archiving: Mutex::default(),
            switching: Mutex::default(),
            renewed: Mutex::default(),
            kept_reports: Mutex::default(),
            archive_index: Mutex::default(),
            blocked: Default::default(),
            offer: Default::default(),
            noted: Default::default(),
            following: Default::default(),
            says_who: Default::default(),
            asking: Default::default(),
            open_ask: Default::default(),
            done_confirmed: Default::default(),
            ended: Default::default(),
            ended_elsewhere: Default::default(),
            waits_elsewhere: Default::default(),
            reports_elsewhere: Default::default(),
            unwired_reports: Mutex::default(),
            workers_elsewhere: Default::default(),
            team_elsewhere: Default::default(),
            reported_elsewhere: Mutex::default(),
            told_nothing_wakes: Mutex::default(),
            naming: Default::default(),
            fake: Default::default(),
            no_sandbox: Default::default(),
            signed_out: Mutex::default(),
            told_signed_out: Mutex::default(),
            endings: Default::default(),
            workspaces: crate::workspaces::Workspaces::open_with(home, shared.clone()),
            mcp_servers: crate::mcp_servers::McpServers::open_with(home, shared.clone()),
            mcp_auth: {
                let auth = crate::mcp_auth::McpAuth::new(crate::mcp_auth::runner());
                auth.keep_in(home.join("mcp-asks.json"));
                auth
            },
            integrations: Default::default(),
            signins: crate::signins::SignIns::open(home),
            shared,
            codes: crate::urls::Codes::open(home),
            resuming: Mutex::new(HashMap::new()),
            watches: Mutex::new(crate::watches::load(home).into_iter().map(|w| (w.id.clone(), w)).collect()),
            carried_watches: Mutex::default(),
            servers: crate::servers::Servers::open(home),
            names: crate::local_names::Names::open(home),
            schedules: Mutex::new(crate::schedules::load(home)),
            uses: tokio::sync::watch::channel(Default::default()).0,
            left: tokio::sync::watch::channel(Default::default()).0,
            paused: Mutex::new(
                std::fs::read(home.join(PAUSED)).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default(),
            ),
            saved: Mutex::new(std::fs::read(home.join(SAVED)).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()),
            seen: Mutex::new(std::fs::read(home.join(SEEN)).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()),
        });
        park_every_minute(&daemon);
        daemon.watch_terminals();
        hear_sessions(&daemon);
        daemon.carry_on_watches_and_wakes();
        daemon.carry_on_servers();
        daemon.stamp_all();
        Ok(daemon)
    }

    /// Where sessions and the daemon's own files are kept.
    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Pinged whenever a session's queue changes.
    pub fn subscribe_queues(&self) -> broadcast::Receiver<()> {
        self.queues.subscribe()
    }

    /// What each running task's processes use, now and whenever it changes enough to show.
    pub fn uses(&self) -> tokio::sync::watch::Receiver<crate::uses::Tasks> {
        self.uses.subscribe()
    }

    pub fn publish_uses(&self, tasks: crate::uses::Tasks) {
        self.uses.send_replace(tasks);
    }

    /// What tasks left running, now and whenever it changes enough to show.
    pub fn left(&self) -> tokio::sync::watch::Receiver<crate::left::Tasks> {
        self.left.subscribe()
    }

    pub fn publish_left(&self, tasks: crate::left::Tasks) {
        self.left.send_replace(tasks);
    }

    /// Every task, archived ones too, as left.rs looks for what each left running.
    pub fn left_roots(&self) -> Vec<crate::left::Task> {
        let mut tasks: Vec<crate::left::Task> = self
            .sessions()
            .iter()
            .map(|session| {
                let summary = session.summary();
                crate::left::Task {
                    label: crate::bridge::label(&summary),
                    pid: session.pid(),
                    idle: !matches!(summary.status, Status::Working | Status::Waiting | Status::Starting),
                    done: session.attention() == crate::model::Attention::Done,
                    last: summary.items.iter().filter_map(|i| i.at).max(),
                    archived: false,
                    id: summary.id,
                }
            })
            .collect();
        tasks.extend(self.archived_tasks().into_iter().map(|(id, label)| crate::left::Task {
            id,
            label,
            pid: None,
            idle: true,
            done: false,
            archived: true,
            last: None,
        }));
        tasks
    }

    /// Stops what `session` left running: the things named (all of them, with none), as last found. Nothing else.
    pub async fn stop_left(&self, session: &str, things: Option<&[String]>) -> Result<usize, String> {
        let left = self.left.borrow().get(session).map(|l| l.things.clone()).unwrap_or_default();
        let chosen: Vec<_> = left.into_iter().filter(|t| things.is_none_or(|ids| ids.contains(&t.id))).collect();
        if chosen.is_empty() {
            return Err("Nothing like that is left running for this task".into());
        }
        let mut failed = vec![];
        for thing in &chosen {
            if let Err(error) = crate::left::stop(thing).await {
                failed.push(error)
            }
        }
        // Gone from the list at once, not at the next look: anything that survived is found again then.
        self.left.send_modify(|tasks| {
            if let Some(left) = tasks.get_mut(session) {
                left.things.retain(|t| !chosen.iter().any(|c| c.id == t.id));
                if left.things.is_empty() {
                    tasks.remove(session);
                }
            }
        });
        if failed.is_empty() { Ok(chosen.len()) } else { Err(failed.join("; ")) }
    }

    pub fn sessions(&self) -> Vec<Session> {
        self.sessions.lock().unwrap().clone()
    }

    /// A session taken in, with its address (urls.rs).
    fn add(&self, session: Session) {
        self.stamp(std::slice::from_ref(&session));
        // Brought back or moved in with a next.json of its own: read again.
        self.nexts.lock().unwrap().remove(&session.id());
        self.sessions.lock().unwrap().push(session);
    }

    /// Every session given its address again: this machine's character changed.
    pub fn stamp_all(&self) {
        self.stamp(&self.sessions());
    }

    fn stamp(&self, sessions: &[Session]) {
        let ids: Vec<String> = sessions.iter().map(|s| s.id()).collect();
        for (session, (short, aliases)) in sessions.iter().zip(self.codes.urls(&ids)) {
            session.set_url(short, aliases);
        }
    }

    pub fn session(&self, id: &str) -> Result<Session, String> {
        self.sessions.lock().unwrap().iter().find(|s| s.is(id)).cloned().ok_or_else(|| format!("No session {id}"))
    }

    pub fn get(&self, id: &str) -> Option<Conversation> {
        self.session(id).ok().map(|s| s.snapshot())
    }

    /// A session without its conversation's items but its latest few (Session::summary): read without loading it.
    pub fn summary(&self, id: &str) -> Option<Conversation> {
        self.session(id).ok().map(|s| s.summary())
    }

    /// Every session without its items: enough for a list.
    pub fn list(&self) -> Vec<Conversation> {
        self.sessions().iter().map(|s| s.summary().with_items(vec![])).collect()
    }

    /// A table the agent hands to Zero to draw, as an item of its conversation where it stands in the turn.
    pub fn table(&self, id: &str, title: &str, columns: Vec<String>, rows: Vec<Vec<String>>) -> Result<(), String> {
        if columns.is_empty() {
            return Err("A table needs columns".into());
        }
        let session = self.session(id)?;
        let conversation = session.snapshot();
        let rows = rows
            .into_iter()
            .map(|mut row| {
                row.resize(columns.len(), String::new());
                row
            })
            .collect();
        session.change(Change::Item {
            item: crate::model::Item {
                at: None,
                id: format!("table-{}", conversation.seq + 1),
                turn: conversation.turn.clone(),
                kind: ItemKind::Table { title: title.into(), columns, rows },
                status: crate::model::ItemStatus::Done,
            },
        });
        Ok(())
    }

    /// Where the user's home is, for a test's own.
    pub fn place(&self, home: &Path) {
        *self.user.lock().unwrap() = home.into();
    }

    /// How tasks' terminals are opened, for a test's own.
    pub fn open_terminals_with(&self, opener: Opener) {
        *self.terminal_opener.lock().unwrap() = opener;
    }

    pub fn user_home(&self) -> PathBuf {
        self.user.lock().unwrap().clone()
    }

    /// Something its agent says about the task, by name (`zero attr PR <link>`); no value takes it back.
    pub fn set_attribute(&self, id: &str, name: &str, value: Option<&str>) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("An attribute needs a name".into());
        }
        let value = value.map(str::trim).filter(|v| !v.is_empty()).map(String::from);
        self.session(id)?.change(Change::Attribute { name: name.into(), value: value.clone() });
        if name.eq_ignore_ascii_case("PR")
            && let Some(url) = value
            && let Some(topic) = self.following.get().and_then(|f| f.adopt(id, &url))
        {
            self.say_following(id, &topic)
        }
        Ok(())
    }

    /// One of the issues the task drives, its row set (`zero issue`): its time in a state carries on while the state
    /// doesn't change, and its time on the user is kept as it moves on.
    pub fn set_issue(&self, id: &str, ticket: &str, state: crate::model::IssueState, text: &str) -> Result<(), String> {
        self.set_issue_with(id, ticket, state, text, &crate::model::IssueMore::default())
    }

    /// The row set with what it needs, its PR and the lead's own columns (`zero issue --needs --pr --field`).
    pub fn set_issue_with(
        &self, id: &str, ticket: &str, state: crate::model::IssueState, text: &str, more: &crate::model::IssueMore,
    ) -> Result<(), String> {
        let ticket = ticket.trim();
        if ticket.is_empty() {
            return Err("An issue needs its ticket".into());
        }
        let session = self.session(id)?;
        let previous = session.summary().issues.into_iter().find(|i| i.ticket == ticket);
        let mut issue = crate::model::Issue::set(previous.as_ref(), ticket, state, text.trim(), crate::now_ms());
        more.apply(&mut issue)?;
        session.change(Change::Issue { issue });
        let _ = self.queues.send(()); // the board, at once
        Ok(())
    }

    /// An ask about `ticket` (`zero ask --ticket`) answered at `at` (seconds): its row on the user moves to working, the
    /// agent setting what's next. A row in another state, or set again since, stays as it is.
    pub fn ticket_answered(&self, id: &str, ticket: &str, at: i64) {
        let Ok(session) = self.session(id) else { return };
        let on_you = |i: &crate::model::Issue| i.ticket == ticket && i.state == crate::model::IssueState::You && i.updated / 1000 <= at;
        if let Some(row) = session.summary().issues.into_iter().find(on_you) {
            let _ = self.set_issue(id, ticket, crate::model::IssueState::Working, &row.text);
        }
    }

    /// Which workspace a conversation is in: the one it was put in, else Zero.
    pub fn workspace_of(&self, conversation: &Conversation) -> String {
        self.workspaces.of(conversation.workspace.as_deref())
    }

    /// Puts a session in a workspace (none: back to Zero).
    pub fn place_in_workspace(&self, id: &str, workspace: Option<&str>) -> Result<(), String> {
        if let Some(workspace) = workspace
            && !self.workspaces.exists(workspace)
        {
            return Err(format!("No workspace {workspace}"));
        }
        self.session(id)?.change(Change::Placed { workspace: workspace.map(Into::into) });
        Ok(())
    }

    /// How to tell a task has a blocking ask open: the inbox's, given once (server::hold_while_blocked).
    pub fn hold_while(&self, blocked: Blocked) {
        let _ = self.blocked.set(blocked);
    }

    /// What's done for a task whose model is used up on every account, given once.
    pub fn offer_models_with(&self, offer: Offer) {
        let _ = self.offer.set(offer);
    }

    /// What tasks follow, given once (main.rs).
    pub fn set_following(&self, following: Arc<crate::following::Following>) {
        let _ = self.following.set(following);
    }

    /// How to tell a task's note says who it waits on, given once (server::know_what_wakes).
    pub fn know_who(&self, says_who: SaysWho, asking: Blocked) {
        let _ = self.says_who.set(says_who);
        let _ = self.asking.set(asking);
    }

    /// What a turn's ending is checked against, given once (server::know_endings).
    pub fn know_endings(&self, open_ask: OpenAsk, done_confirmed: SaysWho) {
        let _ = self.open_ask.set(open_ask);
        let _ = self.done_confirmed.set(done_confirmed);
    }

    /// What else hears a turn end, given once (server::link_asks).
    pub fn when_ended(&self, ended: Ended) {
        let _ = self.ended.set(ended);
    }

    /// Words for `worker`'s lead on another linked machine (`Conversation::reports_to`), over the link.
    pub fn tell_lead_elsewhere(&self, worker: &Conversation, text: &str) {
        if let Some(tell) = self.reports_elsewhere.get() {
            tell(worker, text, true)
        }
    }

    /// The leads `ids` paused, unpaused or put away (`op`): their workers on linked machines with them.
    pub(super) fn team_elsewhere(&self, op: &str, ids: &[String]) {
        if let Some(tell) = self.team_elsewhere.get().filter(|_| !ids.is_empty()) {
            tell(op, ids)
        }
    }

    /// Who hears, on other machines, of a turn's end that wakes waiters, and whether a waiter waits on a task there; a
    /// worker's report to its lead there, whether a lead here has a worker there, and its lead's pause or archive
    /// (federation::agents_across), given once.
    pub fn know_elsewhere(
        &self, ended: EndedElsewhere, waits: WaitsElsewhere, reports: ReportsElsewhere, workers: WaitsElsewhere, team: TeamElsewhere,
    ) {
        let _ = self.ended_elsewhere.set(ended);
        let _ = self.waits_elsewhere.set(waits);
        let _ = self.reports_elsewhere.set(reports);
        let _ = self.workers_elsewhere.set(workers);
        let _ = self.team_elsewhere.set(team);
        let unwired = std::mem::take(&mut *self.unwired_reports.lock().unwrap());
        if let Some(report) = self.reports_elsewhere.get() {
            for (worker, said) in unwired {
                report(&worker, &said, false)
            }
        }
    }

    /// A worker's report for its lead on another linked machine: kept until the link is wired, if it isn't yet.
    pub(super) fn report_elsewhere(&self, worker: &Conversation, said: &str) {
        // Held while asking, so a report can't fall between the check and know_elsewhere's taking what's kept.
        let mut unwired = self.unwired_reports.lock().unwrap();
        match self.reports_elsewhere.get() {
            Some(report) => report(worker, said, false),
            None => unwired.push((worker.clone(), said.to_string())),
        }
    }

    /// What's added to a user's queued words as they go to the agent.
    pub fn note_with(&self, noted: Noted) {
        let _ = self.noted.set(noted);
    }

    pub(crate) fn noted(&self, id: &str, text: String) -> String {
        match self.noted.get() {
            Some(noted) => noted(id, text),
            None => text,
        }
    }

    pub(crate) fn blocked_by_ask(&self, id: &str) -> bool {
        self.blocked.get().is_some_and(|blocked| blocked(id))
    }

    /// A task by its id, or by its name (as the sidebar shows it, whatever the case) when only one task has it. One
    /// archived (a finished worker put away, a task closed) comes back for what's sent to it, with its workers, as
    /// unarchiving brings them; a live task by that name comes first.
    pub fn resolve(&self, reference: &str) -> Result<String, String> {
        let reference = reference.trim();
        if self.session(reference).is_ok() {
            return Ok(reference.to_string());
        }
        let mut named: Vec<String> =
            self.list().into_iter().filter(|c| crate::bridge::label(c).eq_ignore_ascii_case(reference)).map(|c| c.id).collect();
        if named.is_empty() {
            named = if !reference.contains('/') && self.exists(reference) {
                vec![reference.to_string()]
            } else {
                self.archived_named(reference)
            };
            if let [one] = named.as_slice() {
                // Back with the lead it went with, if it went with one: its tree as it was.
                let root = archived_with(&self.home.join("archive").join(one)).unwrap_or_else(|| one.clone());
                self.unarchive(&root)?;
            }
        }
        match named.as_slice() {
            [one] => Ok(one.clone()),
            [] => Err(format!("No task {reference}")),
            several => Err(format!("{} tasks are called {reference}: say which by its id ({})", several.len(), several.join(", "))),
        }
    }

    /// The user asks two tasks to work together: each is told about the other (its name, folder and what it's on)
    /// and how to reach it.
    pub fn introduce(&self, a: &str, b: &str) -> Result<(), String> {
        if a == b {
            return Err("A task can't be introduced to itself".into());
        }
        let (first, second) = (self.get(a).ok_or_else(|| format!("No task {a}"))?, self.get(b).ok_or_else(|| format!("No task {b}"))?);
        self.tell(a, crate::model::from_line("zero", &introduction(&second)));
        self.tell(b, crate::model::from_line("zero", &introduction(&first)));
        Ok(())
    }

    /// Names a session and says what it's for.
    pub fn label(&self, id: &str, label: Option<&str>, ticket: Option<&str>) -> Result<(), String> {
        self.session(id)?.change(Change::Named { label: label.map(Into::into), ticket: ticket.map(Into::into) });
        Ok(())
    }

    /// Where the task runs, by name; none goes back to its folder.
    pub fn set_place(&self, id: &str, place: Option<&str>) -> Result<(), String> {
        self.session(id)?.change(Change::Place { place: place.map(Into::into).filter(|p: &String| !p.trim().is_empty()) });
        Ok(())
    }

    /// The sessions `lead` started.
    pub fn workers(&self, lead: &str) -> Vec<Conversation> {
        self.list().into_iter().filter(|c| c.parent.as_deref() == Some(lead)).collect()
    }

    pub fn last_answer(&self, id: &str) -> Option<String> {
        // Put away (a worker is, an hour after its report), as it was then.
        self.get(id).or_else(|| self.archived_summary(id))?.answer().map(String::from)
    }

    /// Waits until every one of `ids` (or, with `any`, one of them) has stopped working, whether finished, failed,
    /// stuck or waiting on the user, up to `timeout`; returns them as they are then.
    pub async fn wait(&self, ids: &[String], any: bool, timeout: Duration) -> Result<Vec<Conversation>, String> {
        let mut events = self.events.subscribe();
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            // Archived, it's found there as it was put away.
            let now: Vec<Conversation> = ids
                .iter()
                .map(|id| self.get(id).or_else(|| self.archived_summary(id)).ok_or_else(|| format!("No session {id}")))
                .collect::<Result<_, _>>()?;
            // Between turns with a run of its own in the background, it's carried on when that finishes: not settled.
            // Nor one a restart paused, until it's given the words to carry on (asked again on the new zerod).
            let settled = |c: &Conversation| !busy(c.attention()) && self.background(&c.id).is_none() && !self.carrying_on(&c.id);
            if if any { now.iter().any(settled) } else { now.iter().all(settled) } {
                return Ok(now);
            }
            if tokio::time::timeout_at(deadline, events.recv()).await.is_err() {
                return Err(format!("Still working after {} minutes", timeout.as_secs() / 60));
            }
        }
    }

    /// What a task left running in the background as its turn ended, which wakes it when it finishes (Session::background).
    pub fn background(&self, id: &str) -> Option<Vec<String>> {
        self.session(id).ok()?.background()
    }

    /// Whether a worker finished (its last turn ended on an answer, not waiting, asked or between steps) and its lead
    /// has had that report: a message from it in the lead's conversation since, not one still queued there.
    pub fn finished(&self, worker: &str) -> bool {
        if self.words_wait(worker) {
            return false;
        }
        // At work again (its lead's words woke it): not finished until that turn ends.
        let Some(conversation) = self.get(worker).filter(|c| {
            c.ended() == Attention::Done
                && !matches!(c.status, crate::model::Status::Working | crate::model::Status::Waiting | crate::model::Status::Starting)
        }) else {
            return false;
        };
        let answered =
            conversation.items.iter().rev().find(|i| matches!(i.kind, ItemKind::Agent { final_answer: true, .. })).and_then(|i| i.at);
        let (Some(answered), Some(lead)) = (answered, conversation.parent.as_deref().and_then(|lead| self.get(lead))) else { return false };
        let marked = crate::model::from_line(worker, "");
        lead.items
            .iter()
            .rev()
            .take_while(|i| i.at.is_none_or(|at| at >= answered))
            .any(|i| matches!(&i.kind, ItemKind::User { text, .. } if text.contains(&marked)))
    }

    /// A task there, live or archived: done and put away, it still follows things, and hears of them (`notify`).
    pub fn exists(&self, id: &str) -> bool {
        self.session(id).is_ok() || self.home.join("archive").join(id).join("meta.json").exists()
    }
}

impl Daemon {
    /// A task's CLI started in its folder `dir` in the daemon's home: its stderr.log measured first, so all the process
    /// writes there is its own (Session::ended), its words as it dies too, however late the session attaches it.
    fn start_cli(&self, conversation: &Conversation, dir: &Path, argv: &[String]) -> io::Result<Transport> {
        let from = crate::session::stderr_len(dir);
        Ok((self.runtime)(conversation, dir, argv)?.said_from(from))
    }

    /// The branch a task's folder is on now; none outside a repository or on a detached HEAD.
    pub fn branch_now(&self, id: &str) -> Result<Option<String>, String> {
        Ok(branch(Path::new(&self.get(id).ok_or("No such task")?.cwd)))
    }
}

/// The user's home, and zero-host's socket in Zero's folder there.
/// The branch a folder's repository has checked out; none outside a repository.
fn branch(folder: &Path) -> Option<String> {
    let output = crate::git::on_task_tree(folder, &["symbolic-ref", "--short", "HEAD"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string()).filter(|b| !b.is_empty())
}

/// A caller's id for a task, as `new_id` makes them: 16 lowercase hex, its milliseconds no more than a day behind
/// zerod's clock or a few minutes ahead (a clock a little off; none sorts years away).
fn caller_id(id: &str) -> Result<(), String> {
    const BEHIND: i64 = 24 * 60 * 60 * 1000;
    const AHEAD: i64 = 5 * 60 * 1000;
    let hex = id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let at = if hex { i64::from_str_radix(&id[..12], 16).ok() } else { None };
    at.filter(|at| (-BEHIND..=AHEAD).contains(&(at - crate::now_ms()))).map(|_| ()).ok_or_else(|| {
        "Not an id zerod makes: 16 lowercase hex, milliseconds since 1970 from a day ago to 5 minutes ahead, then a count".into()
    })
}

/// zerod's own id for a new task in `home`, held (`hold`): a folder made new for it in sessions/.
fn own_id(home: &Path) -> Result<String, String> {
    hold(&home.join("sessions"), &home.join("archive"), new_id)
}

/// A new task's id, held by its folder in `sessions` made new for it: the first `make` gives that no task has, live
/// (its folder) or archived. zerod's own can meet a caller's, claimed a little ahead of its clock (`claim_id`).
fn hold(sessions: &Path, archive: &Path, mut make: impl FnMut() -> String) -> Result<String, String> {
    std::fs::create_dir_all(sessions).map_err(|e| e.to_string())?;
    loop {
        let id = make();
        if archive.join(&id).exists() {
            continue;
        }
        match std::fs::create_dir(sessions.join(&id)) {
            Ok(()) => return Ok(id),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Sortable by creation: milliseconds since 1970, then a counter, in hex.
fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    format!("{:012x}{:04x}", now_ms(), COUNTER.fetch_add(1, Ordering::Relaxed) & 0xffff)
}

/// A snapshot taken as a message went, noted against that message: the latest of yours without one.
fn attach_snapshot(session: &Session, commit: String) {
    let conversation = session.snapshot();
    let Some(item) = conversation.items.iter().rev().find(|i| matches!(i.kind, ItemKind::User { .. })) else { return };
    if conversation.snapshots.contains_key(&item.id) {
        return;
    }
    session.change(Change::Snapshot { item: item.id.clone(), commit });
}

/// What a task is told of another it should work with: who it is, where, what it's on, and how to reach it.
/// What a task is told of `other`, to work with it.
pub(crate) fn introduction(other: &Conversation) -> String {
    let doing = other
        .answer()
        .or_else(|| {
            other.items.iter().find_map(|i| match &i.kind {
                ItemKind::User { text, .. } => Some(text.as_str()),
                _ => None,
            })
        })
        .and_then(|text| text.lines().map(str::trim).find(|l| !l.is_empty()))
        .map(|line| format!(" Its latest: \"{}\".", line.chars().take(200).collect::<String>()))
        .unwrap_or_default();
    format!(
        "The user wants you to work with another task: \"{}\" ({}), in {}.{doing} When your work touches its area, \
coordinate with it directly: `zero send {} \"…\"` (its name works too). Its replies come to you as messages from it. \
Keep the user out of what you two can settle; ask them only for what's theirs to decide.",
        crate::bridge::label(other),
        other.id,
        other.cwd,
        other.id
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_sort_in_the_order_they_were_made() {
        let ids: Vec<String> = (0..100).map(|_| super::new_id()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted);
        assert_eq!(ids[0].len(), 16);
    }

    /// zerod's own id passes over one a task has, live (its folder) or archived, as a caller may have claimed it ahead.
    #[test]
    fn a_new_tasks_id_is_held_by_a_folder_made_new() {
        let root = std::env::temp_dir().join(format!("zerod-hold-{}", std::process::id()));
        let (sessions, archive) = (root.join("sessions"), root.join("archive"));
        std::fs::create_dir_all(sessions.join("live")).unwrap();
        std::fs::create_dir_all(archive.join("archived")).unwrap();
        let mut ids = ["live", "archived", "free"].into_iter().map(String::from);
        assert_eq!(super::hold(&sessions, &archive, || ids.next().unwrap()), Ok("free".to_string()));
        assert!(sessions.join("free").is_dir() && !sessions.join("archived").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
