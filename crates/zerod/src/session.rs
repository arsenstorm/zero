//! One agent session: a runtime process speaking JSON lines, the conversation its provider's adapter makes of what
//! it says, and a transcript on disk of every line each way. A session outlives its process: when the process
//! ends the session goes offline, keeps its conversation, and `resume` gives it a new process on the same
//! conversation. After a restart of the daemon, `load` rebuilds it from the transcript.

mod pages;
mod process;
mod turns;

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::time::Instant;

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::process::Child;
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::core::Core;
use crate::model::{Change, ChoiceKind, Conversation, Event, Item, ItemKind, ItemStatus, Permissions, Provider, Status};
use crate::{acp, claude, codex, now_ms};

use pages::turn_start;
pub use process::{Handoff, Transport, stderr_len};
pub(crate) use process::{ZOMBIE, end_tree};
pub use turns::{Message, ModelChoice};

/// Its state; its id, read without the lock, as every lookup of a session by id reads every session's; and the lock
/// its replays take (Session::loaded).
#[derive(Clone)]
pub struct Session(Arc<Mutex<Inner>>, Arc<str>, Arc<Mutex<()>>);

struct Inner {
    /// The MCP servers its CLI is started with (Conversation::mcp), set by zerod before each start.
    mcp: Vec<crate::mcp_servers::Resolved>,
    /// Whether its CLI is told the answer rules (Conversation::plain_answers), set with `mcp`.
    plain_answers: bool,
    /// The compact window its process started with (adapter::compact_window), which the CLIs read only then.
    compact: Option<u64>,
    /// The conversation, replayed; None while parked.
    core: Option<Core>,
    /// What's kept of a parked session: its summary and latest items, until something needs the rest.
    parked: Option<Parked>,
    /// The loaded conversation's summary as of its sequence number: the board asks for every session's several
    /// times a second while a turn streams.
    summary: Option<(u64, Conversation)>,
    /// Where it's kept, to load from and park to.
    dir: Option<PathBuf>,
    /// Lines in its transcript, so a park file can tell whether it's caught up.
    lines: u64,
    /// The numbers kept ahead in its transcript (`reserve`): read back, it starts no lower than this.
    reserved: u64,
    /// zerod is ending its process itself (`stop`): that end is asked for, and nothing to say of.
    stopping: bool,
    /// How its process last ended by itself (`ended`): what zerod's log said of it.
    last_end: Option<String>,
    /// When its conversation was last wanted: one left offline and unwanted is parked again.
    touched: Instant,
    events: broadcast::Sender<Event>,
    transcript: Option<File>,
    /// Its transcript's last write failed (a full disk): said once, until a write works again.
    unwritten: bool,
    /// Lines to the runtime; None while offline.
    out: Option<mpsc::UnboundedSender<Value>>,
    child: Option<Child>,
    /// Its process's pid and pipes (stdin, stdout), which a restart hands to the next zerod; how to stop its reading for
    /// that, and its writer, to let finish first.
    pid: Option<i32>,
    fds: Option<(i32, i32)>,
    stop_reading: Option<oneshot::Sender<oneshot::Sender<Vec<u8>>>>,
    writing: Option<tokio::task::JoinHandle<()>>,
    /// Zero's requests waiting for an answer, by id.
    waiting: HashMap<String, oneshot::Sender<Result<Value, String>>>,
    /// Approvals already answered, so a second answer (from another client, say) is refused.
    answered: HashSet<String>,
    next: u64,
    /// Bumped by each attach, so the end of an old process doesn't take a resumed session offline.
    generation: u64,
    /// When the runtime last said anything, and when each command still running started.
    heard: Instant,
    /// Whether the process attached last has said anything: one that ends without a word never read what it was sent.
    spoke: bool,
    /// How long its stderr.log was as that process attached: what's after is that process's (`ended`).
    said_from: u64,
    running: HashMap<String, Instant>,
    /// What's watched of those commands, to tell a stuck one (stuck.rs).
    commands: process::Commands,
    /// Claude's last init recorded (its hash), without what changes every time: the same again isn't recorded.
    init: Option<u64>,
    /// The streamed pieces of the message under way, not in the transcript yet (process.rs `keep_pieces`).
    pieces: Vec<Value>,
    /// What the zerod before cut short going down under it (killed, crashed, the machine restarted), found as it loads.
    cut: Option<Cut>,
    /// Its address and the ones it had (Conversation::short, aliases), set by zerod (urls.rs): put on what it hands out.
    url: (Option<String>, Vec<String>),
}

/// What a zerod going down cut short of a session: its turn, or between turns a run it left going in the background
/// (to wake it when done).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Cut {
    /// Its turn; else, between turns, its runs in the background.
    pub turn: bool,
    /// The commands it had running, each's first line: read before its process's end marks them ended (Core::offline).
    pub runs: Vec<String>,
}

/// A session not in memory, as parked.json keeps it: enough for the board, a list and a snapshot's latest items.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Parked {
    /// Its transcript's lines when parked: a transcript with more is replayed instead.
    lines: u64,
    summary: Conversation,
    tail: Vec<Item>,
    total: usize,
    /// Its rail (Session::outline); none in a parked.json from before it was kept.
    #[serde(default)]
    outline: Option<Value>,
}

/// How many of the latest items a parked session keeps: a snapshot's worth.
const TAIL: usize = 40;

#[derive(serde::Serialize, serde::Deserialize)]
struct Meta {
    id: String,
    provider: Provider,
    cwd: String,
    #[serde(default)]
    permissions: Permissions,
    #[serde(default)]
    parent: Option<String>,
    /// Its lead on another linked machine (`zero spawn --on`), set as it starts: kept, as a restart replays from here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reports_to: Option<String>,
    #[serde(default)]
    branch: Option<String>,
    /// The provider's conversation id when Zero chose it (Claude's `--session-id`), before the runtime said anything.
    thread: Option<String>,
    /// The repository it started in, as found when it was made (model::GitStart).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    git_start: Option<crate::model::GitStart>,
    /// The sign-in it started as (a later one is a SignedIn change in its transcript): replayed, it runs as it again,
    /// not as its CLI's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signin: Option<String>,
    /// Whether `signin` says it: false for a task from before Zero kept it, whose account memory alone had.
    #[serde(default)]
    signin_kept: bool,
}

impl Session {
    /// A new session; with `dir`, its metadata and transcript are kept there.
    pub fn new(conversation: Conversation, dir: Option<PathBuf>, events: broadcast::Sender<Event>) -> io::Result<Session> {
        let transcript = match &dir {
            Some(dir) => {
                std::fs::create_dir_all(dir)?;
                let meta = Meta {
                    id: conversation.id.clone(),
                    provider: conversation.provider,
                    cwd: conversation.cwd.clone(),
                    permissions: conversation.permissions,
                    parent: conversation.parent.clone(),
                    reports_to: conversation.reports_to.clone(),
                    branch: conversation.branch.clone(),
                    thread: conversation.thread.clone(),
                    git_start: conversation.git_start.clone(),
                    signin: conversation.signin.clone(),
                    signin_kept: true,
                };
                std::fs::write(dir.join("meta.json"), serde_json::to_vec(&meta)?)?;
                Some(append(dir)?)
            }
            None => None,
        };
        let session = Session::with(Core::new(conversation), transcript, events, 1);
        session.lock().dir = dir;
        Ok(session)
    }

    /// The session kept in `dir`, offline and parked: from parked.json when it's caught up with the transcript, else
    /// replayed once and parked.
    pub fn load(dir: &Path, events: broadcast::Sender<Event>) -> io::Result<Session> {
        let lines = count_lines(&dir.join("transcript.jsonl"));
        let parked: Option<Parked> = std::fs::read(dir.join("parked.json")).ok().and_then(|data| serde_json::from_slice(&data).ok());
        if let Some(parked) = parked.filter(|p| p.lines == lines) {
            let id = parked.summary.id.as_str().into();
            let session = Session(
                Arc::new(Mutex::new(Inner {
                    mcp: vec![],
                    plain_answers: false,
                    compact: None,
                    core: None,
                    parked: Some(parked),
                    summary: None,
                    dir: Some(dir.into()),
                    lines,
                    reserved: 0,
                    stopping: false,
                    last_end: None,
                    touched: Instant::now(),
                    events,
                    transcript: None,
                    unwritten: false,
                    out: None,
                    child: None,
                    pid: None,
                    fds: None,
                    stop_reading: None,
                    writing: None,
                    waiting: HashMap::new(),
                    answered: HashSet::new(),
                    next: lines + 1,
                    generation: 0,
                    heard: Instant::now(),
                    spoke: false,
                    said_from: 0,
                    running: HashMap::new(),
                    commands: Default::default(),
                    init: None,
                    pieces: vec![],
                    cut: None,
                    url: Default::default(),
                })),
                id,
                Default::default(),
            );
            return Ok(session);
        }
        let (mut core, lines, reserved, cut) = replay(dir, false)?;
        core.number_from(reserved);
        let session = Session::with(core, None, events, lines + 1);
        {
            let mut inner = session.lock();
            inner.dir = Some(dir.into());
            inner.lines = lines;
            inner.cut = cut;
        }
        session.unload();
        Ok(session)
    }

    /// Takes over the process the zerod before handed over (Daemon::hand_off): the conversation replayed as it stood,
    /// mid-turn and all (not offline, as a load leaves it), and the process attached where the other zerod left off.
    pub fn adopt(&self, handoff: Handoff) -> io::Result<()> {
        let dir = self.lock().dir.clone().ok_or_else(|| io::Error::other("a session kept nowhere has nothing to take over"))?;
        let (mut core, lines, reserved, _) = replay(&dir, true)?;
        core.number_from(reserved);
        let transport = Transport::adopt(handoff)?;
        {
            let mut inner = self.lock();
            inner.core = Some(core);
            inner.parked = None;
            inner.summary = None;
            inner.lines = lines;
            inner.next = inner.next.max(lines + 1);
        }
        self.attach(transport);
        Ok(())
    }

    /// Whether its sign-in is kept with it (meta.json): false for a task from before Zero kept it.
    pub fn signin_kept(&self) -> bool {
        self.meta().is_none_or(|(_, meta)| meta.signin_kept)
    }

    /// Its sign-in kept with it from now on (meta.json), as a task's start keeps it.
    pub fn keep_signin(&self, signin: Option<String>) {
        let Some((file, mut meta)) = self.meta() else { return };
        (meta.signin, meta.signin_kept) = (signin, true);
        if let Ok(data) = serde_json::to_vec(&meta) {
            let _ = std::fs::write(file, data);
        }
    }

    fn meta(&self) -> Option<(PathBuf, Meta)> {
        let file = self.lock().dir.as_ref()?.join("meta.json");
        let meta = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
        Some((file, meta))
    }

    /// Whether its conversation is in memory.
    pub fn is_loaded(&self) -> bool {
        self.lock().core.is_some()
    }

    /// Parks it: its summary and latest items to parked.json, its conversation out of memory. Not while it runs.
    pub fn unload(&self) -> bool {
        let mut inner = self.lock();
        let Some(core) = inner.core.as_ref() else { return true };
        if inner.out.is_some() || core.conversation().terminal.is_some() {
            return false;
        }
        let Some(dir) = inner.dir.clone() else { return false };
        let conversation = core.conversation();
        let start = turn_start(&conversation.items, conversation.items.len().saturating_sub(TAIL));
        let parked = Parked {
            lines: inner.lines,
            summary: summarize(conversation),
            tail: conversation.items[start..].to_vec(),
            total: conversation.items.len(),
            outline: Some(pages::outline(&conversation.items)),
        };
        if std::fs::write(dir.join("parked.json"), serde_json::to_vec(&parked).unwrap_or_default()).is_err() {
            return false;
        }
        inner.core = None;
        inner.parked = Some(parked);
        // Opened again by its next line: zerod keeps every task it lists, and a descriptor each ran it out.
        inner.transcript = None;
        true
    }

    /// What the zerod before cut short of it going down, once.
    pub fn take_cut(&self) -> Option<Cut> {
        self.lock().cut.take()
    }

    /// Offline, how long since its conversation was last wanted.
    pub fn unwanted_for(&self) -> Option<Duration> {
        let inner = self.lock();
        (inner.out.is_none() && inner.core.is_some()).then(|| inner.touched.elapsed())
    }

    fn with(core: Core, transcript: Option<File>, events: broadcast::Sender<Event>, next: u64) -> Session {
        let id = core.conversation().id.as_str().into();
        Session(
            Arc::new(Mutex::new(Inner {
                mcp: vec![],
                plain_answers: false,
                compact: None,
                core: Some(core),
                parked: None,
                summary: None,
                dir: None,
                lines: 0,
                reserved: 0,
                stopping: false,
                last_end: None,
                touched: Instant::now(),
                events,
                transcript,
                unwritten: false,
                out: None,
                child: None,
                pid: None,
                fds: None,
                stop_reading: None,
                writing: None,
                waiting: HashMap::new(),
                answered: HashSet::new(),
                next,
                generation: 0,
                heard: Instant::now(),
                spoke: false,
                said_from: 0,
                running: HashMap::new(),
                commands: Default::default(),
                init: None,
                pieces: vec![],
                cut: None,
                url: Default::default(),
            })),
            id,
            Default::default(),
        )
    }

    pub fn snapshot(&self) -> Conversation {
        let mut inner = self.loaded();
        let mut conversation = inner.core().conversation().clone();
        conversation.mcp = inner.mcp.clone();
        conversation.plain_answers = inner.plain_answers;
        inner.stamp(conversation)
    }

    /// Its address, and the ones it had, from now on (urls.rs).
    pub fn set_url(&self, short: Option<String>, aliases: Vec<String>) {
        self.lock().url = (short, aliases);
    }

    /// What its CLI is to be started with, from now on: `conversation`'s MCP servers and answer rules.
    pub fn prepare(&self, conversation: &Conversation) {
        self.set_mcp(conversation.mcp.clone());
        self.lock().plain_answers = conversation.plain_answers;
    }

    /// The MCP servers its CLI was last given.
    pub fn mcp(&self) -> Vec<crate::mcp_servers::Resolved> {
        self.lock().mcp.clone()
    }

    /// The MCP servers its CLI is to be started with, from now on.
    pub fn set_mcp(&self, servers: Vec<crate::mcp_servers::Resolved>) {
        let mut inner = self.lock();
        inner.mcp = servers.clone();
        if let Some(core) = inner.core.as_mut() {
            core.set_mcp(servers)
        }
    }

    /// The conversation without its items but its latest answer and last item: what a list and the board need.
    pub fn summary(&self) -> Conversation {
        // Read without touching it: the board reading every task mustn't keep them all in memory.
        let mut inner = self.lock();
        if let Some(core) = &inner.core {
            let conversation = core.conversation();
            if let Some((seq, kept)) = &inner.summary
                && *seq == conversation.seq
            {
                return inner.stamp(kept.clone());
            }
            let made = summarize(conversation);
            inner.summary = Some((conversation.seq, made.clone()));
            return inner.stamp(made);
        }
        match &inner.parked {
            Some(parked) => inner.stamp(parked.summary.clone()),
            None => Conversation::new("", Provider::Claude, ""),
        }
    }

    /// How it's doing, worked out where it is: nothing copied.
    pub fn attention(&self) -> crate::model::Attention {
        if let Some(core) = &self.lock().core {
            return core.conversation().attention();
        }
        self.summary().attention()
    }

    /// How many changes it has had, without loading it.
    pub fn seq(&self) -> u64 {
        if let Some(core) = &self.lock().core {
            return core.conversation().seq;
        }
        self.summary().seq
    }

    /// Its id, without loading it.
    /// Its CLI's process, while it runs.
    pub fn pid(&self) -> Option<i32> {
        self.lock().pid
    }

    pub fn id(&self) -> String {
        self.1.to_string()
    }

    /// Whether it's the session `id`: without its lock, which a replay or a turn's change may hold.
    pub fn is(&self, id: &str) -> bool {
        *self.1 == *id
    }

    /// Locked with its conversation in memory. A parked one is replayed from its transcript first, outside the lock:
    /// a big transcript takes seconds, and the board, the list and its summary would wait them out (opening a 300 MB
    /// task froze the app, 30 Dec 2026). One replay at a time per session; a line written meanwhile makes it stale,
    /// and it's loaded under the lock instead, as before.
    fn loaded(&self) -> MutexGuard<'_, Inner> {
        let _one = self.2.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (dir, lines) = {
            let inner = self.lock();
            match (&inner.core, &inner.dir) {
                (None, Some(dir)) => (dir.clone(), inner.lines),
                _ => return inner,
            }
        };
        let replayed = replay(&dir, false).ok().map(|(core, ..)| core);
        let mut inner = self.lock();
        if inner.core.is_none() && inner.lines == lines && replayed.is_some() {
            inner.install(replayed)
        }
        inner.core();
        inner
    }

    /// Its replays held off, after one under way and the write it let in are done: while its folder moves (an
    /// archive), which a write replaying outside the lock would otherwise find gone, its line lost.
    pub fn settled(&self) -> MutexGuard<'_, ()> {
        let replays = self.2.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        drop(self.lock());
        replays
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock leaves the conversation as it was after the last full change.
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn provider(&self) -> Provider {
        self.summary().provider
    }

    /// A command of its turn still running: what pausing for a restart waits for.
    pub fn running_command(&self) -> bool {
        let inner = self.lock();
        !inner.running.is_empty()
            || inner.core.as_ref().is_some_and(|core| {
                core.conversation()
                    .items
                    .iter()
                    .rev()
                    .take(50)
                    .any(|i| matches!(i.kind, ItemKind::Command { .. }) && i.status == ItemStatus::Running)
            })
    }

    /// Between turns with work of its own still running in the background (a command Claude started with
    /// `run_in_background`, a subagent), which its CLI wakes it for when it finishes: what runs, as far as its steps say
    /// (a command's first line, a tool's name). None when nothing does. Only Claude has such work (adapter `stops`).
    pub fn background(&self) -> Option<Vec<String>> {
        let inner = self.lock();
        let core = inner.core.as_ref()?;
        let conversation = core.conversation();
        if inner.out.is_none() || conversation.status != crate::model::Status::Idle || core.stops().is_empty() {
            return None;
        }
        let runs = conversation.items.iter().rev().take(200).filter(|i| i.status == ItemStatus::Running).filter_map(|i| match &i.kind {
            ItemKind::Command { command, .. } => command.lines().next().map(String::from),
            ItemKind::Tool { name, .. } => Some(name.clone()),
            _ => None,
        });
        Some(runs.collect())
    }

    /// What Stop sends to stop the provider's background work.
    pub fn stops(&self) -> Vec<Value> {
        self.lock().core.as_ref().map(|c| c.stops()).unwrap_or_default()
    }

    /// The compact window its process started with.
    pub fn compact_window(&self) -> Option<u64> {
        self.lock().compact
    }

    /// True while a runtime process is connected.
    pub fn is_attached(&self) -> bool {
        self.lock().out.is_some()
    }

    /// What its process said so far isn't counted as a word on what it's sent next: a check that it runs was.
    pub fn hush(&self) {
        self.lock().spoke = false;
    }

    /// Waits for the process attached last to say something (true) or end without a word (false), up to `within`.
    pub async fn speaks(&self, within: Duration) -> bool {
        let began = Instant::now();
        loop {
            let (spoke, attached) = {
                let inner = self.lock();
                (inner.spoke, inner.out.is_some())
            };
            if spoke || !attached {
                return spoke;
            }
            if began.elapsed() > within {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// While its process runs between turns with nothing open (no approval, question or command), how long since the
    /// runtime last said anything.
    pub fn idle_for(&self) -> Option<Duration> {
        let inner = self.lock();
        // Parked, it has no process.
        let conversation = inner.core.as_ref()?.conversation();
        // Idle, done, waiting on someone (what it follows wakes it) or on the user's answer (it comes as a message), not
        // limited: a limited one is waiting to carry on its turn once the limit resets. Not an approval or question its
        // CLI holds open either, which would die with it, nor anything of its own running in the background.
        use crate::model::Attention;
        let held = !conversation.approvals.is_empty() || !conversation.questions.is_empty();
        let idle = inner.out.is_some()
            && match conversation.attention() {
                Attention::Idle | Attention::Answered | Attention::Done | Attention::Blocked => true,
                Attention::NeedsYou => !held,
                _ => false,
            }
            && conversation.turn.is_none()
            && inner.running.is_empty()
            && inner.core.as_ref().is_some_and(|core| core.stops().is_empty());
        idle.then(|| inner.heard.elapsed())
    }

    /// Tells subscribers the session exists, before its runtime has said anything.
    pub fn announce(&self) {
        let conversation = self.snapshot();
        self.change(Change::Status { status: conversation.status, turn: None, error: None });
    }

    /// Shows an error the runtime didn't report itself, such as a start that never finished.
    pub fn report(&self, text: &str) {
        let mut inner = self.loaded();
        let changes = inner.core().report(text);
        for change in &changes {
            inner.record(json!({"change": change}));
        }
        inner.broadcast(changes);
    }

    /// The user's message shown as theirs at once, before its process can take it (Core::shown).
    pub fn shown(&self, message: &Message, sent: &str) {
        let mut inner = self.loaded();
        inner.core().at(now_ms());
        let changes = inner.core().shown(message.text, message.images, sent);
        for change in &changes {
            inner.record(json!({"change": change}));
        }
        inner.broadcast(changes);
    }

    /// The user's message `sent` never reached the model: its send failed after it was shown.
    pub fn lost(&self, sent: &str) {
        let Some(mut item) =
            self.snapshot().items.into_iter().rev().find(|i| matches!(&i.kind, ItemKind::User { sent: Some(s), .. } if s == sent))
        else {
            return;
        };
        let ItemKind::User { delivery, .. } = &mut item.kind else { return };
        let now = now_ms();
        match delivery {
            Some(d) if d.received.is_some() || d.lost.is_some() => return,
            Some(d) => d.lost = Some(now),
            None => *delivery = Some(crate::model::Delivery { written: now, received: None, lost: Some(now) }),
        }
        self.change(Change::Item { item });
    }

    /// A change Zero makes itself (a model switched, a label given), kept in the transcript so a restart replays it.
    /// Its turn is being paused for Zero's update: the agent's note of the stop says so.
    pub fn pause_for_update(&self) {
        self.loaded().core().pausing(true)
    }

    /// Its process, started now by this zerod, says when its model receives each message (Core::echoing).
    pub(crate) fn echoing(&self) {
        let mut inner = self.loaded();
        let at = now_ms();
        inner.core().at(at);
        inner.record(json!({"echoes": true, "at": at}));
        let changes = inner.core().echoing();
        inner.broadcast(changes);
    }

    pub fn change(&self, change: Change) {
        let mut inner = self.loaded();
        inner.core().at(now_ms());
        // Kept as applied, so an item's time comes back with it.
        let change = inner.core().change(change);
        inner.record(json!({"change": change}));
        inner.broadcast(vec![change]);
    }
}

impl Inner {
    /// `conversation` with its address on it.
    fn stamp(&self, mut conversation: Conversation) -> Conversation {
        (conversation.short, conversation.aliases) = self.url.clone();
        conversation
    }

    /// An unrestricted session's agent asked anyway (OpenCode can't be told per session): allowed once, never
    /// "always", so no rule outlives the session, and noted in the conversation.
    fn allow(&mut self, approval: &crate::model::Approval) {
        let Some(choice) =
            [ChoiceKind::Allow, ChoiceKind::AllowSession].iter().find_map(|kind| approval.choices.iter().find(|c| c.kind == *kind))
        else {
            return;
        };
        let Ok(line) = self.core().answer(&approval.id, &choice.id) else { return };
        if self.send(line).is_err() {
            return;
        }
        self.answered.insert(approval.id.clone());
        // Settled now, not when the runtime says so: until then it would read as waiting on the user, and nobody is.
        let resolved = Change::Resolved { approval: approval.id.clone() };
        self.record(json!({"change": resolved}));
        let resolved = self.core().change(resolved);
        self.broadcast(vec![resolved]);
        let conversation = self.core().conversation();
        let item = Item {
            at: None,
            id: format!("notice-{}", conversation.seq + 1),
            turn: conversation.turn.clone(),
            kind: ItemKind::Notice { text: format!("Allowed without asking: {}", approval.title), error: false },
            status: ItemStatus::Done,
        };
        let change = Change::Item { item };
        self.record(json!({"change": change}));
        let change = self.core().change(change);
        self.broadcast(vec![change]);
    }

    /// ponytail: written under the session's lock, a line at a time; buffer if transcripts get hot.
    /// The conversation, replayed from the transcript first if the session is parked.
    fn core(&mut self) -> &mut Core {
        self.touched = Instant::now();
        if self.core.is_none() {
            let loaded = self.dir.as_deref().and_then(|dir| replay(dir, false).ok()).map(|(core, ..)| core);
            self.install(loaded)
        }
        self.core.as_mut().unwrap()
    }

    /// Its conversation in memory, as replayed (none: as parked).
    fn install(&mut self, loaded: Option<Core>) {
        let parked = self.parked.as_ref().map_or(0, |p| p.summary.seq);
        let mut core = loaded.unwrap_or_else(|| {
            Core::new(self.parked.as_ref().map(|p| p.summary.clone()).unwrap_or_else(|| Conversation::new("", Provider::Claude, "")))
        });
        // Numbered on from where clients saw it parked: its streamed pieces aren't in the transcript, so the replay
        // counts fewer changes, and clients dropped what came next as already seen (a page froze until it caught up).
        core.number_from(parked);
        core.set_mcp(self.mcp.clone());
        self.core = Some(core);
        self.parked = None;
    }

    fn record(&mut self, mut entry: Value) {
        // What the runtime said or was sent goes with the conversation's number as it stood: a replay counts fewer
        // changes than the live session made (streamed pieces aren't kept), and a message's id is made from that
        // number, so read back it starts each record from the same one (replay_entry).
        if (entry.get("in").is_some() || entry.get("out").is_some() || entry.get("offline").is_some())
            && entry.get("seq").is_none()
            && let Some(core) = self.core.as_ref()
        {
            entry["seq"] = json!(core.conversation().seq)
        }
        self.lines += 1;
        if self.transcript.is_none() {
            self.transcript = self.dir.as_deref().and_then(|dir| append(dir).ok());
        }
        if let Some(file) = self.transcript.as_mut() {
            let mut line = serde_json::to_vec(&entry).unwrap_or_default();
            line.push(b'\n');
            let id = self
                .core
                .as_ref()
                .map(|c| c.conversation().id.clone())
                .or_else(|| self.parked.as_ref().map(|p| p.summary.id.clone()))
                .unwrap_or_default();
            if let Some(said) = unwritten(&mut self.unwritten, file.write_all(&line), &id) {
                eprintln!("{said}")
            }
        }
    }

    /// Keeps a block of numbers ahead in the transcript as the conversation's number enters it. A session read back
    /// counts fewer changes than the live one made (a reply's pieces as they stream and zerod's own changes aren't
    /// kept), so it would start below the number its clients hold, and they would take what comes next for old news:
    /// read back, it starts at the end of the block instead (`replay`), above every number given. A line for each
    /// AHEAD numbers, not for each change.
    fn reserve(&mut self) {
        let Some(seq) = self.core.as_ref().map(|core| core.conversation().seq) else { return };
        if seq > self.reserved {
            self.reserved = (seq / AHEAD + 1) * AHEAD;
            self.record(json!({"reserved": self.reserved}));
        }
    }

    /// Sends changes the core has already applied, numbered after the ones before them.
    fn broadcast(&mut self, changes: Vec<Change>) {
        self.reserve();
        // Changes come from a loaded conversation.
        let Some(core) = self.core.as_ref() else { return };
        let conversation = core.conversation();
        let first = conversation.seq + 1 - changes.len() as u64;
        for (offset, change) in changes.into_iter().enumerate() {
            // Nobody listening is fine: the conversation has the change either way.
            let _ = self.events.send(Event { session: conversation.id.clone(), seq: first + offset as u64, change });
        }
    }
}

/// Without its items but its latest answer (the board's) and its last item (how it's doing).
fn summarize(conversation: &Conversation) -> Conversation {
    // The first message too: it names the task on the board when nothing else does.
    let asked = conversation.items.iter().find(|i| matches!(i.kind, ItemKind::User { .. }));
    let answer = conversation.items.iter().rev().find(|i| matches!(i.kind, ItemKind::Agent { final_answer: true, .. }));
    // The user's latest word of their own: until they speak again, done or merged stands (board.rs).
    let spoke =
        conversation.items.iter().rev().find(|i| matches!(&i.kind, ItemKind::User { text, .. } if !text.starts_with(crate::model::FROM)));
    let mut items: Vec<Item> = Vec::new();
    // And its latest message of any kind: whether its last turn was the user's or Zero's (board.rs `quiet`).
    let latest = conversation.items.iter().rev().find(|i| matches!(i.kind, ItemKind::User { .. }));
    for item in asked.into_iter().chain(spoke).chain(latest).chain(answer).chain(conversation.items.last()) {
        if !items.iter().any(|kept| kept.id == item.id) {
            items.push(item.clone())
        }
    }
    conversation.with_items(items)
}

/// What to log of a transcript write, if anything: its failure, once, until a write works again. A session rebuilds
/// from its transcript, so a line lost is lost on the next start.
pub fn unwritten(failing: &mut bool, written: std::io::Result<()>, id: &str) -> Option<String> {
    let said = match &written {
        Err(error) if !*failing => Some(format!("zerod: {id}'s transcript: {error}; lines are being lost")),
        _ => None,
    };
    *failing = written.is_err();
    said
}

/// Newlines in a file, read a piece at a time: transcripts run to tens of megabytes.
fn count_lines(path: &Path) -> u64 {
    let Ok(mut file) = File::open(path) else { return 0 };
    let (mut buffer, mut lines) = (vec![0u8; 64 * 1024], 0);
    while let Ok(read) = io::Read::read(&mut file, &mut buffer)
        && read > 0
    {
        lines += buffer[..read].iter().filter(|b| **b == b'\n').count() as u64
    }
    lines
}

fn append(dir: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(dir.join("transcript.jsonl"))
}
/// How many numbers a session keeps ahead in its transcript at a time (Inner::reserve).
const AHEAD: u64 = 1024;

/// The session in `dir` replayed from its transcript, with how many lines it read: offline, unless its process is
/// still `running` (taken over across a restart).
/// With the numbers it kept ahead (Inner::reserve): zerod started again, it numbers on from there (`Core::number_from`),
/// never below a number the live session gave. A session woken in the same zerod numbers on from where it was parked
/// instead, which it knows exactly.
/// And what its transcript, ending with no end of its process, says a zerod that went down under it cut short.
fn replay(dir: &Path, running: bool) -> io::Result<(Core, u64, u64, Option<Cut>)> {
    let meta: Meta = serde_json::from_slice(&std::fs::read(dir.join("meta.json"))?)?;
    let mut conversation = Conversation::new(&meta.id, meta.provider, &meta.cwd);
    conversation.thread = meta.thread;
    conversation.permissions = meta.permissions;
    conversation.parent = meta.parent;
    conversation.reports_to = meta.reports_to;
    conversation.branch = meta.branch;
    conversation.git_start = meta.git_start;
    conversation.signin = meta.signin;
    let mut core = Core::new(conversation);
    let (mut lines, mut ended, mut reserved) = (0, false, 0);
    if let Ok(file) = File::open(dir.join("transcript.jsonl")) {
        for line in io::BufReader::new(file).lines() {
            lines += 1;
            // A line cut short by a crash is the last one; everything before it still counts.
            let Ok(entry) = serde_json::from_str::<Value>(&line?) else { continue };
            // The numbers kept ahead (Inner::reserve): no change of the conversation's, and no end of it.
            if let Some(ahead) = entry["reserved"].as_u64() {
                reserved = reserved.max(ahead);
                continue;
            }
            replay_entry(&mut core, &entry);
            ended = entry.get("offline").is_some();
        }
    }
    let cut = if ended { None } else { cut(core.conversation()) };
    if !running {
        // Said again of a session whose last record was its end, it changes nothing a client hasn't seen: not counted.
        let seq = core.conversation().seq;
        core.offline();
        if ended {
            core.number_at(seq)
        }
    }
    Ok((core, lines, reserved, cut))
}

/// What stopping `conversation`'s process now cuts short: its turn, or a command it left running in the background.
pub fn cut(conversation: &Conversation) -> Option<Cut> {
    let runs: Vec<String> = conversation
        .items
        .iter()
        .rev()
        .take(200)
        .filter(|i| i.status == ItemStatus::Running)
        .filter_map(|i| match &i.kind {
            ItemKind::Command { command, .. } => command.lines().next().map(String::from),
            _ => None,
        })
        .collect();
    match conversation.status {
        Status::Working | Status::Waiting | Status::Starting => Some(Cut { turn: true, runs }),
        Status::Idle if !runs.is_empty() => Some(Cut { turn: false, runs }),
        _ => None,
    }
}

/// One record of a transcript, read back into its session.
pub fn replay_entry(core: &mut Core, entry: &Value) {
    if let Some(at) = entry["at"].as_i64() {
        core.at(at)
    }
    // Numbered as it was when this was recorded (Inner::record); a transcript from before has none, and counts on.
    if let Some(seq) = entry["seq"].as_u64() {
        core.number_at(seq)
    }
    if let Some(images) = entry["attach"].as_array() {
        core.attach(images.iter().filter_map(|i| i.as_str().map(String::from)).collect())
    }
    if let Some(sent) = entry["sent"].as_str() {
        core.mark(Some(sent.into()))
    }
    if entry.get("echoes").is_some() {
        core.echoing();
    }
    if let Some(message) = entry.get("out") {
        core.sent(message);
    }
    if let Some(message) = entry.get("in") {
        core.receive(message);
    }
    if entry.get("offline").is_some() {
        core.offline();
    }
    if let Some(change) = entry.get("change").and_then(|c| serde_json::from_value(c.clone()).ok()) {
        core.change(change);
    }
}
