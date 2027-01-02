//! The other Macs' tasks, mirrored here. Over this Mac's link out to each paired Mac (tunnel.rs), zerod follows that
//! Mac's own sessions, board and asks, and serves them to its own clients that ask with `macs: true`: ids suffixed
//! `@<device>` (the first 4 bytes of its key, in hex), `device` set to its key. A Mac's link is answered with that
//! Mac's own only, so nothing goes round. A session's items are fetched only for a client that opened it (`recent`).
//! The last summaries are kept in `peers/<device>/sessions.json`, so a Mac's tasks show, offline, after a restart.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::devices::Level;
use crate::model::{Change, Conversation};
use crate::server::Zerod;

/// What changed in a mirror: each client's connection sends what it should of it (`serve`).
#[derive(Clone, Debug)]
pub enum Mirrored {
    /// A session: a change applied in order (its seq and the change), else anything else (a snapshot, offline).
    Session {
        device: String,
        id: String,
        change: Option<(u64, Value)>,
    },
    Board,
    /// The asks again, whole.
    Asks,
    /// One ask, new or changed, or gone, or its run's output: its id suffixed.
    Ask(Value),
    Removed(String),
    Output(String, Value),
    /// One of its notices a page reads its tasks' state again on: its browsers or its follows changed.
    Notice(&'static str),
    /// What its tasks left running, changed (`left`).
    Left,
    /// Files changed in a task's folder it watches for this Mac (`watch_files`): the `files` event, its id suffixed.
    Files(Value),
}

/// What a client here may ask of another Mac: its tasks' reads, steering them, answering their asks, its files and
/// what starting a task there needs. Never its setup (settings, sign-ins, MCP servers, restart): that's made there.
pub const FORWARD: &[&str] = &[
    "recent",
    "items",
    "window",
    "outline",
    "anchor",
    "get",
    "workers",
    "result",
    "send",
    "queue",
    "unqueue",
    "decide",
    "answer",
    "seen",
    "interrupt",
    "stop",
    "pause",
    "unpause",
    "archive",
    "unarchive",
    "label",
    "setPermissions",
    "choose",
    "answerAsk",
    "reply",
    "takeBack",
    "dismiss",
    "cancelRun",
    "runPassword",
    "image",
    "downloadPart",
    "upload",
    "uploadPart",
    "uploadDone",
    "name",
    "home",
    "projects",
    "models",
    "start",
    "workspaces",
    "placeInWorkspace",
    // A task's controls: its machine is only where it runs (the user, 2026-12-11).
    "setAdvisor",
    "switch",
    "restartAgent",
    "rewindPreview",
    "rewind",
    "unrewind",
    "branch",
    "stopCommand",
    "saveForLater",
    "resume",
    "setStatus",
    // The Move dialog's: the target machine's folders, and the folders the task's machine suggests it takes.
    "browseFolders",
    "moveFolders",
    // A task's dev servers there (servers.rs): their log, and restarting or stopping one.
    "serverLogs",
    "serverRestart",
    "serverStop",
    // Move itself, on a task there: made by the machine it runs on, to this one or a third (moving.rs).
    "move",
    // A task's folder read (devices::FILES): there only if that Mac grants them to this one, which the standalone alone
    // does; Zero itself refuses them to every device. Its watch is this Mac's link's there, its changes heard here
    // (`watch_files`).
    "taskChanges",
    "fileDiff",
    "folder",
    "file",
    // What "/" and "@" offer: the skills and files of the machine the task runs on.
    "commands",
    "files",
    "watchFiles",
    "unwatchFiles",
    // The task menu's and the page's, on a task of its (the user, 2026-12-16: "complete mesh parity"): its tree, its
    // words, its folder and account, what it left running and follows, its browsers and terminal, Later's Resume.
    "notify",
    "setParent",
    "introduce",
    "setCwd",
    "switchAccount",
    "stopLeft",
    "release",
    "branchNow",
    "following",
    "unfollow",
    "browsers",
    "browserControl",
    "browserPick",
    "closeTerminal",
    "resumeLater",
];

pub struct Federation {
    /// By device (short id); None until read from `peers/`.
    macs: Mutex<Option<HashMap<String, Mirror>>>,
    told: broadcast::Sender<Mirrored>,
    /// Clients here that ask with `macs` (`Watching`): only while there's one do the other Macs stream to this one.
    watchers: Mutex<usize>,
    /// What each Mac may send this one in a day (UTC) before it stops streaming: through the relay, its day's limit
    /// is shared with the phones.
    budget: std::sync::atomic::AtomicU64,
}

/// A day's bytes from one Mac: about two hours of a reply streaming, a tenth of the relay's day.
pub(crate) const BUDGET: u64 = 200 << 20;

impl Default for Federation {
    fn default() -> Federation {
        let budget = std::sync::atomic::AtomicU64::new(BUDGET);
        Federation { macs: Mutex::default(), told: broadcast::channel(1024).0, watchers: Mutex::default(), budget }
    }
}

/// A day's budget other than the default (tests).
pub fn daily_budget(zerod: &Zerod, bytes: u64) {
    zerod.integrations.tunnel.federation.budget.store(bytes, std::sync::atomic::Ordering::SeqCst)
}

/// Bytes from the Mac `key` on its link `via` the relay (a direct one costs the relay nothing): past the day's budget
/// it stops streaming here until 00:00 UTC, its tasks and its state saying so (`limitedUntil`), and its list is asked
/// for when one's wanted (`refresh`).
pub(crate) fn counted(zerod: &Zerod, key: &str, bytes: usize, via: &str, said: Option<&Value>) {
    if via != "relay" {
        return;
    }
    let asked = said.and_then(|said| said["id"].as_u64());
    let (budget, day) = (zerod.integrations.tunnel.federation.budget.load(std::sync::atomic::Ordering::SeqCst), crate::now() / 86_400);
    let device = short(key);
    let over = with(zerod, |macs| {
        let mirror = macs.get_mut(&device)?;
        if asked.and_then(|id| mirror.waiting.get(&id)).is_some_and(|w| w.download) {
            return None;
        }
        if mirror.spent.0 != day {
            mirror.spent = (day, 0);
        }
        mirror.spent.1 += charged(bytes);
        (mirror.spent.1 > budget && mirror.following).then(|| mirror.sessions.keys().cloned().collect::<Vec<_>>())
    });
    if let Some(ids) = over {
        follow(zerod);
        for id in ids {
            tell(zerod, Mirrored::Session { device: device.clone(), id, change: None })
        }
    }
}

/// A line as the relay charges it: each Noise piece it takes as a frame of at least 1 KB, sealed.
fn charged(bytes: usize) -> u64 {
    let pieces = bytes.div_ceil(crate::noise::PIECE).max(1);
    (bytes + 17 * pieces).max(1024 * pieces) as u64
}

/// When a Mac over its day's budget streams here again: the next 00:00 UTC, in seconds.
fn limited_until(zerod: &Zerod, mirror: &Mirror) -> Option<i64> {
    let budget = zerod.integrations.tunnel.federation.budget.load(std::sync::atomic::Ordering::SeqCst);
    let day = crate::now() / 86_400;
    (mirror.spent.0 == day && mirror.spent.1 > budget).then_some((day + 1) * 86_400)
}

/// The `devices` answer's word for the Mac `key`: until when it's limited, if it is.
pub fn limited(zerod: &Zerod, key: &str) -> Option<i64> {
    with(zerod, |macs| macs.get(&short(key)).and_then(|mirror| limited_until(zerod, mirror)))
}

/// A client here showing the other Macs' tasks, board or asks: they stream here while one is held.
pub struct Watching(Zerod);

pub fn watch(zerod: &Zerod) -> Watching {
    *zerod.integrations.tunnel.federation.watchers.lock().unwrap() += 1;
    follow(zerod);
    Watching(zerod.clone())
}

impl Drop for Watching {
    fn drop(&mut self) {
        *self.0.integrations.tunnel.federation.watchers.lock().unwrap() -= 1;
        follow(&self.0);
    }
}

/// Each linked Mac asked to stream here (subscribe, inbox, and its list) or to stop, as the watchers say. A line the
/// link has no room for now is tried again on the next tick.
fn follow(zerod: &Zerod) {
    let (budget, day) = (zerod.integrations.tunnel.federation.budget.load(std::sync::atomic::Ordering::SeqCst), crate::now() / 86_400);
    let mut moved = false;
    let started = with(zerod, |macs| {
        // Read under the mirrors' lock: a watcher leaving as another comes can't stop a stream the newcomer wants.
        let watched = *zerod.integrations.tunnel.federation.watchers.lock().unwrap() > 0;
        let mut started = vec![];
        for (device, mirror) in macs.iter_mut() {
            let want = watched && (mirror.spent.0 != day || mirror.spent.1 <= budget);
            if !mirror.online || mirror.following == want {
                continue;
            }
            let Some(link) = &mirror.link else { continue };
            let requests = match want {
                true => vec![json!({"id": "mirror", "op": "subscribe", "lazy": true}), json!({"id": "mirror", "op": "inbox"})],
                false => vec![json!({"id": "mirror", "op": "unsubscribe"})],
            };
            if link
                .try_reserve_many(requests.len())
                .map(|permits| permits.zip(requests).for_each(|(p, r)| p.send(r.to_string().into_bytes())))
                .is_err()
            {
                continue;
            }
            mirror.following = want;
            moved = true;
            if want {
                started.push(device.clone())
            } else if !watched {
                // No one left to show them; over its budget they stay wanted, fetched whole once it streams again.
                mirror.wanted.clear()
            }
        }
        started
    });
    // Limited, or back from it: the devices' states say so.
    if moved {
        let _ = zerod.notices.send("devices");
    }
    for device in started {
        let zerod = zerod.clone();
        tokio::spawn(async move {
            if let Ok(list) = ask(&zerod, &device, json!({"op": "list"})).await {
                listed(&zerod, &device, list);
            }
        });
    }
}

/// With nobody watching, the linked Macs' lists asked there and then, so a `list` with `macs` is as they are now. A
/// Mac slow to answer is shown as last listed, not waited for.
pub async fn refresh(zerod: &Zerod) {
    let quiet: Vec<String> = with(zerod, |macs| macs.iter().filter(|(_, m)| m.online && !m.following).map(|(d, _)| d.clone()).collect());
    for device in quiet {
        if let Ok(Ok(list)) = tokio::time::timeout(Duration::from_secs(3), ask(zerod, &device, json!({"op": "list"}))).await {
            listed(zerod, &device, list);
        }
    }
}

/// Where a request's answer goes.
type Answer = oneshot::Sender<Result<Value, String>>;

/// A request out: where its answer goes, the session a `recent` was for (stored as it's heard), and whether it's a
/// download a client asked for (the relay's to limit, never the mirror's budget).
struct Waiting {
    answer: Answer,
    recent: Option<String>,
    download: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Mirror {
    key: String,
    sessions: BTreeMap<String, Entry>,
    #[serde(skip)]
    online: bool,
    #[serde(skip)]
    asks: Vec<Value>,
    #[serde(skip)]
    board: Vec<Value>,
    /// What its tasks left running (left.rs), by their suffixed ids.
    #[serde(skip)]
    left: serde_json::Map<String, Value>,
    /// Its tasks whose folders this Mac's clients watch: how many watch each, and how often the first asked.
    #[serde(skip)]
    watched: HashMap<String, (usize, Option<u64>)>,
    #[serde(skip)]
    link: Option<mpsc::Sender<Vec<u8>>>,
    #[serde(skip)]
    /// Requests out, by id: each one's answer, and the session a `recent` was for (stored as it's heard).
    waiting: HashMap<u64, Waiting>,
    #[serde(skip)]
    next: u64,
    /// Sessions a client here opened: their items are kept, and fetched again when they fall behind.
    #[serde(skip)]
    wanted: HashSet<String>,
    #[serde(skip)]
    fetching: HashSet<String>,
    /// Sessions archived there, at the seq that archived them: a copy from then or before comes too late to keep.
    #[serde(skip)]
    archived: HashMap<String, u64>,
    #[serde(skip)]
    changed: bool,
    /// It's streaming here: asked to while a client watches (`follow`).
    #[serde(skip)]
    following: bool,
    /// The day (UTC) and the bytes it sent this one that day.
    #[serde(skip)]
    spent: (i64, u64),
    /// Linked, but its zerod doesn't say it honours `cap`: nothing goes to it.
    #[serde(skip)]
    older: bool,
    /// When its link last came up (`linked`).
    #[serde(skip)]
    linked_at: Option<std::time::Instant>,
    /// Archives taken here while it was away, in order, each the request it sends once it's back (`give_archives`).
    /// Kept with its summaries; until then those tasks and their workers show here as archived (`hidden`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    archiving: Vec<Archiving>,
    /// Its tasks whose archive it refused once back: why, on the task until it's archived again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    refused: BTreeMap<String, String>,
}

/// An archive waiting for its machine: the task, when it was asked, the request to send (the user's `archive`, or an
/// agent's `peerAgent` `archiveDone`, judged there) and the agent that asked, told if it's refused.
#[derive(Clone, Serialize, Deserialize)]
struct Archiving {
    session: String,
    at: i64,
    request: Value,
    #[serde(default)]
    by: Option<String>,
}

/// Whether `id` waits to be archived on its away machine, itself or under a lead that does: out of every list here.
fn hidden(mirror: &Mirror, id: &str) -> bool {
    let mut at = Some(id);
    // ponytail: a lead chain longer than 16 isn't followed; leads are a few deep.
    for _ in 0..16 {
        let Some(id) = at else { return false };
        if mirror.archiving.iter().any(|a| a.session == id) {
            return true;
        }
        at = mirror.sessions.get(id).and_then(|e| e.conversation.parent.as_deref());
    }
    false
}

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    conversation: Conversation,
    /// The other Mac's word for it, until its items are here to work it out.
    #[serde(default)]
    attention: Value,
    #[serde(default)]
    earlier: u64,
}

/// A device's short id: the first 4 bytes of its key, in hex (a push's collapse id too).
pub fn short_of(key: &[u8]) -> String {
    key.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn short(key: &str) -> String {
    short_of(&crate::images::unbase64(key).unwrap_or_default())
}

/// An id from a mirror, as its own id and its device's short id.
pub fn split(id: &str) -> Option<(&str, &str)> {
    id.rsplit_once('@')
}

fn with<T>(zerod: &Zerod, change: impl FnOnce(&mut HashMap<String, Mirror>) -> T) -> T {
    let federation = &zerod.integrations.tunnel.federation;
    let mut macs = federation.macs.lock().unwrap();
    change(macs.get_or_insert_with(|| read(zerod)))
}

fn read(zerod: &Zerod) -> HashMap<String, Mirror> {
    let peers = zerod.daemon.home().join("peers");
    let mut macs = HashMap::new();
    for dir in std::fs::read_dir(peers).into_iter().flatten().flatten() {
        let file = dir.path().join("sessions.json");
        if let Some(mirror) = std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice::<Mirror>(&bytes).ok()) {
            macs.insert(short(&mirror.key), mirror);
        }
    }
    macs
}

/// The summaries kept for after a restart, if they changed.
fn keep(zerod: &Zerod, device: &str, mirror: &mut Mirror) {
    if !std::mem::take(&mut mirror.changed) {
        return;
    }
    let sessions = mirror.sessions.iter().map(|(id, entry)| (id.clone(), summary_entry(entry))).collect();
    let (archiving, refused) = (mirror.archiving.clone(), mirror.refused.clone());
    let kept = Mirror { key: mirror.key.clone(), sessions, archiving, refused, ..Mirror::default() };
    let dir = zerod.daemon.home().join("peers").join(device);
    let (file, written) = (dir.join("sessions.json"), dir.join("sessions.json.new"));
    if std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&written, serde_json::to_vec(&kept).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(written, file);
    }
}

fn summary_entry(entry: &Entry) -> Entry {
    let conversation = Conversation { items: vec![], ..entry.conversation.clone() };
    Entry { conversation, attention: attention(entry), earlier: entry.earlier + entry.conversation.items.len() as u64 }
}

fn attention(entry: &Entry) -> Value {
    if entry.conversation.items.is_empty() && !entry.attention.is_null() {
        return entry.attention.clone();
    }
    json!(entry.conversation.attention())
}

fn tell(zerod: &Zerod, mirrored: Mirrored) {
    let _ = zerod.integrations.tunnel.federation.told.send(mirrored);
}

pub fn subscribe(zerod: &Zerod) -> broadcast::Receiver<Mirrored> {
    zerod.integrations.tunnel.federation.told.subscribe()
}

/// The link to `key` is up: its sessions, board and asks followed while a client here watches.
pub(crate) fn linked(zerod: &Zerod, key: &str, link: mpsc::Sender<Vec<u8>>) {
    with(zerod, |macs| {
        let mirror = macs.entry(short(key)).or_default();
        mirror.key = key.to_string();
        (mirror.online, mirror.following, mirror.link, mirror.older) = (true, false, Some(link), false);
        mirror.linked_at = Some(std::time::Instant::now());
    });
    follow(zerod);
    // Its tasks' folders watched here: watched there again, as the link's watches ended with it.
    let watched: Vec<(String, Option<u64>)> =
        with(zerod, |macs| macs.get(&short(key)).map(|m| m.watched.iter().map(|(id, (_, every))| (id.clone(), *every)).collect()))
            .unwrap_or_default();
    for (id, every) in watched {
        let (zerod, device) = (zerod.clone(), short(key));
        tokio::spawn(async move { watch_there(&zerod, &device, &id, every).await });
    }
    // Tasks here waiting for a browser there: told if one is connected there now.
    tokio::spawn(crate::server::browser_linked(zerod.clone(), key.to_string()));
    // Its leads' workers' reports it missed while away: given now.
    give_kept(zerod, &short(key));
    // The words and answers held for it.
    give_held(zerod, &short(key));
    // What its tasks' runs here came to, that couldn't reach them while it was away (Ask::origin): told now.
    for ask in zerod.inbox.asks() {
        if ask.delivery == Some(crate::ask::Delivery::Failed) && ask.origin.as_ref().is_some_and(|o| o["device"] == key) {
            zerod.inbox.deliver_answer(&ask.id)
        }
    }
}

/// `line` to each Mac linked now whose zerod answers it; its answer isn't waited for. A link with no room drops it.
pub(crate) fn tell_linked(zerod: &Zerod, line: &[u8]) {
    let links: Vec<_> = with(zerod, |macs| macs.values().filter(|m| !m.older).filter_map(|m| m.link.clone()).collect());
    for link in links {
        let _ = link.try_send(line.to_vec());
    }
}

/// The link to `key` is up, but its zerod is older: requests for it are refused, as it would run them at this Mac's
/// level and not at the asker's.
pub(crate) fn older(zerod: &Zerod, key: &str) {
    with(zerod, |macs| {
        let mirror = macs.entry(short(key)).or_default();
        mirror.key = key.to_string();
        mirror.older = true;
    });
}

/// The link to `key` is gone: its tasks offline, its questions kept and said away (`asks`), their answers held.
pub(crate) fn unlinked(zerod: &Zerod, key: &str) {
    let device = short(key);
    let ids = with(zerod, |macs| {
        let Some(mirror) = macs.get_mut(&device) else { return vec![] };
        (mirror.online, mirror.following, mirror.link, mirror.board) = (false, false, None, vec![]);
        mirror.left.clear();
        mirror.waiting.clear();
        mirror.fetching.clear();
        mirror.changed = true;
        keep(zerod, &device, mirror);
        mirror.sessions.keys().cloned().collect()
    });
    for id in ids {
        tell(zerod, Mirrored::Session { device: device.clone(), id, change: None })
    }
    tell(zerod, Mirrored::Board);
    tell(zerod, Mirrored::Asks);
}

/// Every half minute while linked: the summaries kept, if they changed, and a follow that found no room tried again.
pub(crate) fn tick(zerod: &Zerod, key: &str) {
    let device = short(key);
    with(zerod, |macs| {
        if let Some(mirror) = macs.get_mut(&device) {
            keep(zerod, &device, mirror)
        }
    });
    follow(zerod)
}

/// No longer paired: its mirror and what was kept of it gone.
pub(crate) fn forget(zerod: &Zerod, key: &str) {
    let device = short(key);
    let gone = with(zerod, |macs| macs.remove(&device));
    let _ = std::fs::remove_dir_all(zerod.daemon.home().join("peers").join(&device));
    if let Some(gone) = gone {
        for id in gone.sessions.into_keys() {
            tell(zerod, Mirrored::Session { device: device.clone(), id, change: None })
        }
        tell(zerod, Mirrored::Board);
        tell(zerod, Mirrored::Asks);
    }
}

/// A line from the other Mac on the link out: an answer to one of this Mac's requests, or one of its events.
pub(crate) fn heard(zerod: &Zerod, key: &str, said: Value) {
    let device = short(key);
    if let Some(id) = said["id"].as_u64() {
        let answer = if said["ok"] == true { Ok(said["result"].clone()) } else { Err(said["error"].as_str().unwrap_or("").to_string()) };
        let Some(Waiting { answer: waiting, recent, .. }) = with(zerod, |macs| macs.get_mut(&device).and_then(|m| m.waiting.remove(&id)))
        else {
            return;
        };
        // Stored here, in the link's order: a change read after it applies to it, never to an older summary.
        if let (Some(_), Ok(recent)) = (recent, &answer)
            && let Ok(conversation) = serde_json::from_value(recent["conversation"].clone())
        {
            snapshot(zerod, &device, conversation, recent["earlier"].as_u64().unwrap_or(0))
        }
        let _ = waiting.send(answer);
        return;
    }
    match said["event"].as_str().unwrap_or("") {
        "session" => {
            if let Ok(conversation) = serde_json::from_value(said["conversation"].clone()) {
                snapshot(zerod, &device, conversation, said["earlier"].as_u64().unwrap_or(0))
            }
        }
        "change" => changed(zerod, &device, said),
        "summary" => summarized(zerod, &device, said["conversation"].clone()),
        "board" => {
            let rows = said["rows"].as_array().cloned().unwrap_or_default();
            with(zerod, |macs| macs.get_mut(&device).map(|m| m.board = rows));
            tell(zerod, Mirrored::Board)
        }
        "asks" => {
            let asks = said["asks"].as_array().cloned().unwrap_or_default();
            with(zerod, |macs| macs.get_mut(&device).map(|m| m.asks = asks));
            tell(zerod, Mirrored::Asks)
        }
        "ask" => {
            let ask = said["ask"].clone();
            let key = with(zerod, |macs| {
                let mirror = macs.get_mut(&device)?;
                match mirror.asks.iter_mut().find(|a| a["id"] == ask["id"]) {
                    Some(kept) => *kept = ask.clone(),
                    None => mirror.asks.push(ask.clone()),
                }
                Some(mirror.key.clone())
            });
            if let Some(key) = key {
                tell(zerod, Mirrored::Ask(suffixed_ask(zerod, ask, &device, &key)))
            }
        }
        "removed" => {
            let id = said["ask"].as_str().unwrap_or("").to_string();
            with(zerod, |macs| macs.get_mut(&device).map(|m| m.asks.retain(|a| a["id"] != id.as_str())));
            tell(zerod, Mirrored::Removed(format!("{id}@{device}")))
        }
        "output" => tell(zerod, Mirrored::Output(format!("{}@{device}", said["ask"].as_str().unwrap_or("")), said["chunk"].clone())),
        "files" => {
            let mut files = said.clone();
            suffix(&mut files["session"], &device);
            tell(zerod, Mirrored::Files(files))
        }
        "browsers" => tell(zerod, Mirrored::Notice("browsers")),
        "following" => tell(zerod, Mirrored::Notice("following")),
        "left" => {
            let tasks = said["tasks"].as_object().into_iter().flatten().map(|(id, left)| (format!("{id}@{device}"), left.clone()));
            with(zerod, |macs| macs.get_mut(&device).map(|m| m.left = tasks.collect()));
            tell(zerod, Mirrored::Left)
        }
        // The rest of its feed (uses, its other notices) is its own Mac's business.
        _ => {}
    }
}

/// A session as it is there now, items and all: kept unless what's here is newer.
fn snapshot(zerod: &Zerod, device: &str, conversation: Conversation, earlier: u64) {
    let id = conversation.id.clone();
    let kept = with(zerod, |macs| {
        let mirror = macs.get_mut(device)?;
        mirror.fetching.remove(&id);
        if mirror.archived.get(&id).is_some_and(|&seq| conversation.seq <= seq) {
            return None;
        }
        let newer = mirror.sessions.get(&id).filter(|e| e.conversation.seq > conversation.seq);
        if newer.is_some_and(|e| !e.conversation.items.is_empty()) {
            return None;
        }
        // Only a summary is newer: this one's items kept, and fetched again to catch up.
        if newer.is_some() && mirror.fetching.insert(id.clone()) {
            fetch(zerod, device, &id)
        }
        mirror.sessions.insert(id.clone(), Entry { conversation, attention: Value::Null, earlier });
        mirror.changed = true;
        Some(())
    });
    if kept.is_some() {
        tell(zerod, Mirrored::Session { device: device.into(), id, change: None })
    }
}

/// A change to one of its sessions: applied in order, else the session fetched again.
fn changed(zerod: &Zerod, device: &str, said: Value) {
    let (id, seq) = (said["session"].as_str().unwrap_or("").to_string(), said["seq"].as_u64().unwrap_or(0));
    let Ok(change) = serde_json::from_value::<Change>(said["change"].clone()) else { return };
    let applied = with(zerod, |macs| {
        let mirror = macs.get_mut(device)?;
        match mirror.sessions.get(&id).map(|e| e.conversation.seq) {
            Some(known) if seq <= known => Some(false),
            // Archived there: gone from the list here too, whatever came between (a client is told as of one gone).
            Some(_) if change == Change::Archived => {
                mirror.archived.insert(id.clone(), seq);
                mirror.sessions.remove(&id);
                mirror.wanted.remove(&id);
                mirror.changed = true;
                Some(true)
            }
            Some(known) if seq == known + 1 => {
                let entry = mirror.sessions.get_mut(&id)?;
                // ponytail: items grow until the next snapshot; trim to RECENT if a long-open task's memory matters.
                entry.conversation.apply(change);
                entry.attention = Value::Null;
                mirror.changed = true;
                Some(true)
            }
            // New here, or one skipped: fetched whole, once at a time.
            _ => {
                if mirror.fetching.insert(id.clone()) {
                    fetch(zerod, device, &id)
                }
                Some(false)
            }
        }
    });
    if applied == Some(true) {
        tell(zerod, Mirrored::Session { device: device.into(), id, change: Some((seq, said["change"].clone())) })
    }
}

/// A task its Mac sends as its summary (one no client here opened): its row, without items. One opened here that
/// comes so is behind there, and fetched whole.
fn summarized(zerod: &Zerod, device: &str, summary: Value) {
    let Ok(conversation) = serde_json::from_value::<Conversation>(summary.clone()) else { return };
    let id = conversation.id.clone();
    let told = with(zerod, |macs| {
        let mirror = macs.get_mut(device)?;
        if mirror.archived.get(&id).is_some_and(|&seq| conversation.seq <= seq) {
            return None;
        }
        if mirror.wanted.contains(&id) {
            if mirror.fetching.insert(id.clone()) {
                fetch(zerod, device, &id)
            }
            return None;
        }
        if mirror.sessions.get(&id).is_some_and(|e| e.conversation.seq >= conversation.seq) {
            return None;
        }
        mirror.sessions.insert(id.clone(), Entry { conversation, attention: summary["attention"].clone(), earlier: 0 });
        mirror.changed = true;
        Some(())
    });
    if told.is_some() {
        tell(zerod, Mirrored::Session { device: device.into(), id, change: None })
    }
}

/// A session's latest items and how many came before, fetched from its Mac.
fn fetch(zerod: &Zerod, device: &str, id: &str) {
    let (zerod, device, id) = (zerod.clone(), device.to_string(), id.to_string());
    tokio::spawn(async move {
        // Stored as it's heard (`heard`); whatever came, it can be fetched again.
        let _ = ask(&zerod, &device, json!({"op": "recent", "session": id})).await;
        with(&zerod, |macs| macs.get_mut(&device).map(|m| m.fetching.remove(&id)));
    });
}

/// Its `list` as the link came up: every session's summary, and the ones opened here fetched again if behind.
fn listed(zerod: &Zerod, device: &str, list: Value) {
    let mut told = vec![];
    with(zerod, |macs| {
        let Some(mirror) = macs.get_mut(device) else { return };
        let mut sessions = BTreeMap::new();
        for summary in list.as_array().into_iter().flatten() {
            let Ok(conversation) = serde_json::from_value::<Conversation>(summary.clone()) else { continue };
            let id = conversation.id.clone();
            if mirror.archived.get(&id).is_some_and(|&seq| conversation.seq <= seq) {
                continue;
            }
            let kept = mirror.sessions.remove(&id);
            let behind = kept.as_ref().is_none_or(|e| e.conversation.seq < conversation.seq);
            let entry = match kept {
                Some(kept) if !behind => kept,
                Some(kept) if mirror.wanted.contains(&id) => {
                    if mirror.fetching.insert(id.clone()) {
                        fetch(zerod, device, &id)
                    }
                    kept
                }
                _ => Entry { conversation, attention: summary["attention"].clone(), earlier: 0 },
            };
            // Every one told: those that didn't move are online again (a client drops a summary it has already).
            told.push(id.clone());
            sessions.insert(id, entry);
        }
        told.extend(mirror.sessions.keys().cloned());
        mirror.sessions = sessions;
        mirror.changed = true;
    });
    for id in told {
        tell(zerod, Mirrored::Session { device: device.into(), id, change: None })
    }
}

/// A request to the Mac `device` over this Mac's link to it: its answer, or why there's none.
async fn ask(zerod: &Zerod, device: &str, request: Value) -> Result<Value, String> {
    ask_within(zerod, device, request, Duration::from_secs(30)).await
}

/// The linked Macs online now, each by its short id and its key, as this Mac lists them.
pub(crate) fn online(zerod: &Zerod) -> Vec<(String, String)> {
    let mut online = with(zerod, |macs| macs.iter().filter(|(_, m)| m.online).map(|(d, m)| (d.clone(), m.key.clone())).collect::<Vec<_>>());
    let order: Vec<String> = zerod.integrations.devices.list().into_iter().map(|d| d.key).collect();
    online.sort_by_key(|(_, key)| order.iter().position(|k| k == key));
    online
}

/// One of devices::PEER_OPS asked of the linked Mac `key`, over this Mac's link to it: its answer within `wait`.
pub(crate) async fn ask_peer(zerod: &Zerod, key: &str, op: &str, args: Value, wait: Duration) -> Result<Value, String> {
    ask_within(zerod, &short(key), json!({"op": op, "args": args}), wait).await
}

pub(crate) async fn ask_within(zerod: &Zerod, device: &str, request: Value, wait: Duration) -> Result<Value, String> {
    ask_answered(zerod, device, request, wait).await?
}

/// The same, its answer (a refusal among them) told apart from none (Err): not linked, gone, or silent within `wait`.
async fn ask_answered(zerod: &Zerod, device: &str, mut request: Value, wait: Duration) -> Result<Result<Value, String>, String> {
    let (answer, answered) = oneshot::channel();
    let asked = with(zerod, |macs| {
        let mirror = macs.get_mut(device).filter(|m| m.online)?;
        mirror.next += 1;
        request["id"] = json!(mirror.next);
        let recent = (request["op"] == "recent").then(|| request["session"].as_str().unwrap_or("").to_string());
        // A browser call's answer (a screenshot) or a server's page is a task's own work, never a mirror's stream: as a
        // download.
        let download = matches!(request["op"].as_str(), Some("downloadPart" | "image" | "peerBrowser" | "peerStream"));
        mirror.waiting.insert(mirror.next, Waiting { answer, recent, download });
        Some((mirror.next, mirror.link.clone()?))
    });
    let (id, link) = asked.ok_or_else(|| offline_now(zerod, device))?;
    link.send(request.to_string().into_bytes()).await.map_err(|_| offline_now(zerod, device))?;
    let name = || name(zerod, device);
    match tokio::time::timeout(wait, answered).await {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(_)) => Err(format!("{} went offline", name())),
        Err(_) => {
            with(zerod, |macs| macs.get_mut(device).map(|m| m.waiting.remove(&id)));
            Err(format!("{} didn't answer", name()))
        }
    }
}

/// Why a request for `device` can't go: not a Mac paired with this one, or offline since it was last seen. Not
/// queued: the user decides again once it's back.
fn offline_now(zerod: &Zerod, device: &str) -> String {
    let Some((key, older)) = with(zerod, |macs| macs.get(device).map(|m| (m.key.clone(), m.older))) else {
        return format!("Mac {device} isn't paired with this one");
    };
    if older {
        return format!("{} runs an older Zero: update it to steer its tasks from here", name(zerod, device));
    }
    match crate::device_state::of(zerod, &key)["lastSeen"].as_i64() {
        Some(seen) => format!("{} is offline since {}", name(zerod, device), clock(seen)),
        None => format!("{} is offline", name(zerod, device)),
    }
}

/// A time as the user's clock shows it: its hour and minute today, else its day too. std has no time zones: date has.
fn clock(at: i64) -> String {
    let format = if crate::now() - at < 20 * 3600 { "+%H:%M" } else { "+%-d %b %H:%M" };
    let shown = std::process::Command::new("/bin/date").args(["-r", &at.to_string(), format]).output();
    shown.ok().map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| {
        let minutes = (crate::now() - at) / 60;
        format!("{minutes} min ago")
    })
}

pub(crate) fn name(zerod: &Zerod, device: &str) -> String {
    let key = with(zerod, |macs| macs.get(device).map(|m| m.key.clone())).unwrap_or_default();
    named(zerod, &key).unwrap_or_else(|| "The other Mac".into())
}

/// What this Mac calls a paired Mac, by its key: its own record of it, so it stays named while that Mac is away.
fn named(zerod: &Zerod, key: &str) -> Option<String> {
    zerod.integrations.devices.list().into_iter().find(|d| d.key == key).map(|d| d.name)
}

/// A mirrored row's Mac: its key, and its name as this Mac knows it (a page has no other Macs' list through the relay).
fn mark(zerod: &Zerod, row: &mut Value, key: &str) {
    row["device"] = json!(key);
    if let Some(name) = named(zerod, key) {
        row["deviceName"] = json!(name)
    }
}

/// A request going to another Mac, with zerod's word on whether an agent asked (`agentAsked`): set from the socket it
/// came on, any such field the line carried dropped. The other Mac's task then believes no repository it finds.
pub fn mark_agent(request: &mut Value, agent: bool) {
    if let Some(fields) = request.as_object_mut() {
        fields.remove("agentAsked");
        if agent {
            fields.insert("agentAsked".into(), json!(true));
        }
    }
}

/// The paired Mac a client's request is for: the one whose session or ask it names by a suffixed id, or the one it
/// names as `device` (its short id or its key: a file there, a picture of one, its settings).
pub fn target(zerod: &Zerod, request: &Value) -> Option<String> {
    // Open in and Continue in Terminal on a task there open an app here, over SSH to that machine (`ssh_target`).
    if matches!(request["op"].as_str(), Some("openTargets" | "openIn" | "openTerminal")) {
        return None;
    }
    for field in ["session", "ask"] {
        if let Some((_, device)) = request[field].as_str().and_then(split) {
            return Some(device.to_string());
        }
    }
    // A pause or the page's Resume: its tasks in `sessions` alone, every one of one machine. Any other op with such a
    // list (the sidebar's order, an agent's wait) is this machine's.
    let paused = matches!(request["op"].as_str(), Some("pause" | "unpause"));
    let sessions: Vec<_> =
        request["sessions"].as_array().into_iter().flatten().map(|s| s.as_str().and_then(split).map(|(_, d)| d)).collect();
    if paused && let Some(Some(device)) = sessions.first().filter(|first| sessions.iter().all(|d| d == *first)) {
        return Some(device.to_string());
    }
    let named = request["device"].as_str()?;
    with(zerod, |macs| macs.iter().find(|(device, m)| *device == named || m.key == named).map(|(device, _)| device.clone()))
        .or_else(|| zerod.integrations.devices.list().into_iter().find(|d| d.key == named).map(|d| short(&d.key)))
}

/// The files a message names that were sent up here, sent up to `device` first, as that Mac takes only its own
/// (device_ops::uploaded): each named by where it's kept there. Others go as they are, for that Mac to judge.
async fn carry_files(zerod: &Zerod, device: &str, request: &mut Value) -> Result<(), String> {
    use std::io::Read;
    let Some(images) = request["images"].as_array_mut() else { return Ok(()) };
    for image in images {
        let Some(path) = image.as_str().filter(|p| crate::device_ops::uploaded(zerod, p)).map(std::path::PathBuf::from) else { continue };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        let mut file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
        let (upload, part) = (crate::claude::new_session_id(), crate::device_ops::PART);
        let mut at = 0;
        let kept = loop {
            let mut data = Vec::with_capacity(part);
            (&mut file).take(part as u64).read_to_end(&mut data).map_err(|e| e.to_string())?;
            // One line for a file that fits in one, parts for the rest.
            if at == 0 && data.len() < part {
                break ask(zerod, device, json!({"op": "upload", "data": crate::images::base64(&data), "name": name})).await?;
            }
            if data.is_empty() {
                break ask(zerod, device, json!({"op": "uploadDone", "upload": upload, "size": at, "name": name})).await?;
            }
            let line = json!({"op": "uploadPart", "upload": upload, "at": at, "data": crate::images::base64(&data)});
            ask(zerod, device, line).await?;
            at += data.len();
        };
        *image = kept;
    }
    Ok(())
}

/// A client's request made on the Mac `device`, at no more than `cap`: its ids without their suffix on the way, the
/// session in its answer with it on the way back. A session's latest items (`recent`) are kept here too, and wanted
/// from now on.
pub async fn forward(zerod: &Zerod, device: &str, mut request: Value, cap: Level) -> Result<Value, String> {
    let op = request["op"].as_str().unwrap_or("").to_string();
    let op = op.as_str();
    if !FORWARD.contains(&op) {
        return Err(format!("{op} isn't made on another Mac from here: make it on that Mac"));
    }
    for field in ["session", "ask"] {
        if let Some((id, _)) = request[field].as_str().and_then(split) {
            request[field] = json!(id);
        }
    }
    // An archive of its that waits here, taken back.
    if op == "unarchive"
        && let Some(back) = unheld(zerod, device, request["session"].as_str().unwrap_or(""))
    {
        return Ok(back);
    }
    // Paired but away: words and answers wait here, in order, and go once it's back (`give_held`); the rest fails now.
    if HELD.contains(&op) && away(zerod, device) {
        let original = request.clone();
        let device = device.to_string();
        kept_in(zerod.daemon.home(), "held.json", |kept| {
            if let Value::Array(held) = kept.entry(device.clone()).or_insert_with(|| json!([])) {
                held.push(json!({"request": original, "cap": cap}))
            }
        })?;
        return Ok(json!({"held": true, "text": format!("{} is away: this goes when it's back", name(zerod, &device))}));
    }
    unsuffixed(&mut request, device)?;
    // A task's browser as this machine lists it: one of that machine's is its own id there, one of this one's is suffixed.
    if matches!(op, "start" | "browserPick")
        && let Some(want) = request["browser"].as_str().filter(|b| !b.is_empty())
    {
        request["browser"] = json!(match split(want) {
            Some((id, on)) if on == device => id.to_string(),
            Some(_) => want.to_string(),
            None => format!("{want}@{}", own_short(zerod)),
        });
    }
    if let Some(request) = request.as_object_mut() {
        request.remove("id");
        // Answered there as its own: never forwarded on.
        request.remove("device");
        request.remove("macs");
    }
    request["cap"] = json!(cap);
    // An archive too, as it would go, the task out of every list here at once (`hold_archive`).
    if op == "archive" && away(zerod, device) {
        let session = request["session"].as_str().unwrap_or("").to_string();
        if let Some(held) = hold_archive(zerod, device, &session, request.clone(), None) {
            return Ok(held);
        }
    }
    carry_files(zerod, device, &mut request).await?;
    let (op, id) = (request["op"].as_str().unwrap_or("").to_string(), request["session"].as_str().unwrap_or("").to_string());
    if op == "recent" {
        // Wanted from now on (its items kept, its changes applied); the answer is stored as it's heard (`heard`).
        with(zerod, |macs| macs.get_mut(device).map(|m| m.wanted.insert(id.clone())));
    }
    // Move here: this machine by its key, as the task's machine knows it (the page has no key of its own to give).
    if op == "move" && request.pointer("/args/to") == Some(&json!("here")) {
        let own = zerod.integrations.tunnel.keys().and_then(|keys| keys.key()).ok_or("This machine's tunnel has no key")?;
        request["args"]["to"] = json!(crate::images::base64(&own.public()));
    }
    // A move copies its folders before it answers (moving::op): as long as a local one may take.
    let wait = if op == "move" { Duration::from_secs(60 * 60) } else { Duration::from_secs(30) };
    let mut answer = ask_within(zerod, device, request, wait).await?;
    // A task moved away from there: where it went, as that Mac says it.
    if answer.get("movedTo").is_some() {
        return Ok(answer);
    }
    let key = with(zerod, |macs| macs.get(device).map(|m| m.key.clone())).unwrap_or_default();
    if op == "recent" {
        suffix_conversation(zerod, &mut answer["conversation"], device, &key);
    } else if op == "get" {
        suffix_conversation(zerod, &mut answer, device, &key);
    } else if op == "workers" {
        answer.as_array_mut().into_iter().flatten().for_each(|worker| suffix_conversation(zerod, worker, device, &key));
    } else if op == "move" {
        // Where it went: this machine's own task, or that of the machine it went to.
        let to = short_of(&crate::images::unbase64(answer["device"].as_str().unwrap_or("")).unwrap_or_default());
        if to != own_short(zerod) {
            suffix(&mut answer["session"], &to);
        }
    } else if answer.get("session").is_some() {
        suffix(&mut answer["session"], device);
    }
    Ok(answer)
}

/// What waits for an away Mac (`forward`): words to its tasks and answers to their asks. Control fails at once.
const HELD: &[&str] = &["send", "answer", "decide", "choose", "answerAsk", "reply"];

/// Paired, but its link is down (and not to an older zerod): what's for it waits here.
fn away(zerod: &Zerod, device: &str) -> bool {
    with(zerod, |macs| macs.get(device).is_some_and(|m| !m.online && !m.older))
}

/// What was held for the Mac `device` while it was away (`forward`): given now, in order, then the archives that wait
/// for it (`give_archives`). A word refused (its ask closed, answered first elsewhere) is only logged.
fn give_held(zerod: &Zerod, device: &str) {
    let mut held = vec![];
    let taken = kept_in(zerod.daemon.home(), "held.json", |kept| {
        if let Some(Value::Array(requests)) = kept.remove(device) {
            held = requests
        }
    });
    let archiving = with(zerod, |macs| macs.get(device).is_some_and(|m| !m.archiving.is_empty()));
    if (taken.is_err() || held.is_empty()) && !archiving {
        return;
    }
    let (zerod, device) = (zerod.clone(), device.to_string());
    tokio::spawn(async move {
        for entry in held {
            let cap = serde_json::from_value(entry["cap"].clone()).unwrap_or(Level::Work);
            if let Err(why) = Box::pin(forward(&zerod, &device, entry["request"].clone(), cap)).await {
                eprintln!("zerod: a word held for {} not taken: {why}", name(&zerod, &device));
            }
        }
        give_archives(&zerod, &device).await
    });
}

/// `session`'s archive, asked while its machine `device` is away: kept (once) until it's back, and the task and its
/// workers out of every list here now, as archived. None: no task of its by that id.
fn hold_archive(zerod: &Zerod, device: &str, session: &str, request: Value, by: Option<&str>) -> Option<Value> {
    let ids = with(zerod, |macs| {
        let mirror = macs.get_mut(device).filter(|m| m.sessions.contains_key(session))?;
        if !mirror.archiving.iter().any(|a| a.session == session) {
            let by = by.map(String::from);
            mirror.archiving.push(Archiving { session: session.into(), at: crate::now_ms(), request, by });
            mirror.refused.remove(session);
            mirror.changed = true;
            keep(zerod, device, mirror);
        }
        Some(mirror.sessions.keys().cloned().collect::<Vec<_>>())
    })?;
    shown_again(zerod, device, ids);
    Some(json!({"held": true, "text": format!("{} is away: archived when it's back", name(zerod, device))}))
}

/// The user's Unarchive of a task whose archive waits for its away machine: out of the queue, listed again, as
/// `unarchive` answers (the tasks back). None: none waits (or it's back, and sending them): made there.
fn unheld(zerod: &Zerod, device: &str, session: &str) -> Option<Value> {
    let ids = with(zerod, |macs| {
        let mirror = macs.get_mut(device).filter(|m| !m.online)?;
        let at = mirror.archiving.iter().position(|a| a.session == session)?;
        mirror.archiving.remove(at);
        mirror.changed = true;
        keep(zerod, device, mirror);
        Some(mirror.sessions.keys().cloned().collect::<Vec<_>>())
    })?;
    shown_again(zerod, device, ids);
    Some(json!([format!("{session}@{device}")]))
}

/// Its tasks told again, as one may have gone from the lists or come back (a client drops a summary it has already).
fn shown_again(zerod: &Zerod, device: &str, ids: Vec<String>) {
    for id in ids {
        tell(zerod, Mirrored::Session { device: device.into(), id, change: None })
    }
    tell(zerod, Mirrored::Board);
    tell(zerod, Mirrored::Asks);
}

/// The archives that waited for `device`, sent now it's back, one at a time and in order, each settled by its own
/// answer: taken, the task is gone; refused, it's listed again with why, and the agent that asked is told. Away again
/// before one answers, it and the rest wait for the next time.
async fn give_archives(zerod: &Zerod, device: &str) {
    while let Some(next) = with(zerod, |macs| macs.get(device).filter(|m| m.online).and_then(|m| m.archiving.first().cloned())) {
        let answer = ask_within(zerod, device, next.request.clone(), AGENT_WAIT).await;
        if answer.is_err() && away(zerod, device) {
            return;
        }
        let session = next.session.clone();
        let ids = with(zerod, |macs| {
            let mirror = macs.get_mut(device)?;
            mirror.archiving.retain(|a| a.session != session);
            match &answer {
                // Gone as its archived change would take it, whichever comes first.
                Ok(_) => {
                    if let Some(entry) = mirror.sessions.remove(&session) {
                        mirror.archived.insert(session.clone(), entry.conversation.seq);
                    }
                }
                Err(why) => drop(mirror.refused.insert(session.clone(), why.clone())),
            }
            mirror.changed = true;
            keep(zerod, device, mirror);
            Some(mirror.sessions.keys().cloned().chain([session.clone()]).collect::<Vec<_>>())
        })
        .unwrap_or_default();
        shown_again(zerod, device, ids);
        if let (Err(why), Some(by)) = (&answer, &next.by) {
            let text = format!("{} is back and kept {session}@{device}, which you archived while it was away: {why}", name(zerod, device));
            if let Err(error) = zerod.daemon.notify_and_start(by, "zero", &text).await {
                eprintln!("zerod: {by} not told its archive of {session}@{device} was refused: {error}");
            }
        }
    }
}

/// The archives waiting for away machines, as `archived` lists them: their ids suffixed, with their machine.
pub fn archiving(zerod: &Zerod) -> Vec<Value> {
    with(zerod, |macs| {
        let mut rows = vec![];
        for (device, mirror) in macs.iter() {
            for waiting in &mirror.archiving {
                let conversation = mirror.sessions.get(&waiting.session).map(|e| &e.conversation);
                let task = conversation.and_then(|c| c.label.clone().or(c.title.clone())).unwrap_or_else(|| waiting.session.clone());
                let workers =
                    mirror.sessions.values().filter(|e| e.conversation.parent.as_deref() == Some(waiting.session.as_str())).count();
                let mut row = json!({"id": format!("{}@{device}", waiting.session), "task": task, "at": waiting.at,
                    "workspace": conversation.and_then(|c| c.workspace.clone()), "workers": workers, "parent": null, "held": true});
                mark(zerod, &mut row, &mirror.key);
                rows.push(row)
            }
        }
        rows
    })
}

/// The other tasks a request names (a pause's, a lead, one to introduce), as `device` knows them. Each must be one of
/// its own: a task of another machine there would be no task, and a pause naming none holds every task.
fn unsuffixed(request: &mut Value, device: &str) -> Result<(), String> {
    let session = request["session"].as_str().map(String::from);
    if matches!(request["op"].as_str(), Some("pause" | "unpause")) && request["sessions"].as_array().is_none_or(Vec::is_empty) {
        request["sessions"] = json!([session.as_deref().ok_or("Which of its tasks?")?]);
    }
    let own = |value: &mut Value| -> Result<(), String> {
        let Some(id) = value.as_str() else { return Ok(()) };
        match split(id) {
            Some((id, on)) if on == device => *value = json!(id),
            // Its session, made its own already.
            None if session.as_deref() == Some(id) => {}
            _ => return Err(format!("{id} isn't a task of that machine: this is made with tasks of one machine")),
        }
        Ok(())
    };
    request["sessions"].as_array_mut().into_iter().flatten().try_for_each(&own)?;
    ["/args/parent", "/args/other"].into_iter().try_for_each(|at| request.pointer_mut(at).map_or(Ok(()), own))
}

fn suffix(value: &mut Value, device: &str) {
    if let Some(id) = value.as_str().filter(|id| !id.is_empty()) {
        *value = json!(format!("{id}@{device}"))
    }
}

fn suffix_conversation(zerod: &Zerod, conversation: &mut Value, device: &str, key: &str) {
    suffix(&mut conversation["id"], device);
    if conversation.get("parent").is_some() {
        suffix(&mut conversation["parent"], device)
    }
    under_lead(zerod, conversation);
    mark(zerod, conversation, key);
}

/// A list row of a worker whose lead is on another machine (`zero spawn --on`): under it, as a local worker is under
/// its lead (`parent`), named as this machine names that lead.
pub fn under_lead(zerod: &Zerod, row: &mut Value) {
    if let Some(lead) = row["parent"].is_null().then(|| row["reportsTo"].as_str()).flatten() {
        row["parent"] = json!(lead_named(lead, &own_short(zerod)))
    }
}

/// A lead elsewhere (`id@machine`) as this machine names it: bare when it's this machine's.
fn lead_named(lead: &str, own: &str) -> String {
    split(lead).filter(|(_, at)| *at == own).map_or(lead, |(id, _)| id).to_string()
}

/// Each worker whose lead is on another machine (`zero spawn --on`) taken from its own row into its lead's team, as a
/// local worker is, wherever its lead's row is: `rows`, this machine's board and every linked machine's, each machine's
/// rows its own leads.
pub fn teamed(zerod: &Zerod, rows: &mut Vec<Value>) {
    let own = own_short(zerod);
    let mut leads: HashMap<String, String> =
        zerod.daemon.list().into_iter().filter_map(|c| Some((c.id, lead_named(c.reports_to.as_deref()?, &own)))).collect();
    with(zerod, |macs| {
        for (device, mirror) in macs.iter() {
            for (id, entry) in &mirror.sessions {
                if let Some(lead) = entry.conversation.reports_to.as_deref() {
                    leads.insert(format!("{id}@{device}"), lead_named(lead, &own));
                }
            }
        }
    });
    let holds =
        |row: &Value, lead: &str| row["session"] == lead || row["team"].as_array().is_some_and(|t| t.iter().any(|m| m["session"] == lead));
    let mut i = 0;
    while i < rows.len() {
        let lead = rows[i]["session"].as_str().and_then(|s| leads.get(s));
        // Not one whose lead is in its own team: it would go nowhere.
        let Some(at) = lead.and_then(|lead| rows.iter().position(|r| holds(r, lead))).filter(|at| *at != i) else {
            i += 1;
            continue;
        };
        let row = rows.remove(i);
        let lead = &mut rows[if at > i { at - 1 } else { at }];
        let mut moved = vec![member(&row)];
        moved.extend(row["team"].as_array().cloned().unwrap_or_default());
        lead["workers"] = json!(lead["workers"].as_u64().unwrap_or(0) + moved.len() as u64);
        // Online while any of its team runs, as a local team makes it (board::standing): its workers show by it.
        if row["online"] == true {
            lead["online"] = json!(true)
        }
        // Raised by a worker's state only when that needs attention, as a local worker raises it (board::standing).
        let state = |v: &Value| serde_json::from_value::<crate::board::State>(v.clone()).ok();
        let urgent = moved.iter().filter_map(|m| state(&m["state"])).filter(|s| *s <= crate::board::State::Working).min();
        if let Some(urgent) = urgent.filter(|u| state(&lead["state"]).is_none_or(|own| u < &own)) {
            lead["state"] = json!(urgent)
        }
        if let Some(team) = lead["team"].as_array_mut() {
            team.extend(moved)
        }
    }
}

/// A board row as a team member (board::Member), with its machine.
fn member(row: &Value) -> Value {
    let fields = [
        "session",
        "signin",
        "state",
        "place",
        "path",
        "now",
        "needs",
        "asks",
        "queued",
        "held",
        "pausedHeld",
        "next",
        "device",
        "deviceName",
    ];
    Value::Object(fields.iter().filter_map(|f| row.get(*f).map(|v| (f.to_string(), v.clone()))).collect())
}

fn suffixed_ask(zerod: &Zerod, mut ask: Value, device: &str, key: &str) -> Value {
    suffix(&mut ask["id"], device);
    if ask["agent"].get("session").is_some() {
        suffix(&mut ask["agent"]["session"], device)
    }
    mark(zerod, &mut ask, key);
    ask
}

/// A session as a client that hasn't opened it sees it: no items, offline since its Mac was last seen.
fn summary(zerod: &Zerod, mirror: &Mirror, device: &str, entry: &Entry) -> Value {
    let summary = summary_entry(entry);
    let mut shown = json!(summary.conversation);
    shown["attention"] = summary.attention;
    if let Some(why) = mirror.refused.get(&entry.conversation.id) {
        shown["archiveRefused"] = json!(why);
    }
    offline(zerod, mirror, &mut shown);
    suffix_conversation(zerod, &mut shown, device, &mirror.key);
    shown
}

/// A task of a Mac that isn't streaming here: offline since it was last seen, or limited until 00:00 UTC.
fn offline(zerod: &Zerod, mirror: &Mirror, conversation: &mut Value) {
    if !mirror.online {
        conversation["status"] = json!("offline");
        conversation["since"] = crate::device_state::of(zerod, &mirror.key)["lastSeen"].clone();
    } else if let Some(until) = limited_until(zerod, mirror) {
        conversation["limitedUntil"] = json!(until);
    }
}

/// Whether `a` and `b` are of two machines, one of them this one: an introduction made on both (`introduce`).
pub fn across(a: &str, b: &str) -> bool {
    split(a).is_some() != split(b).is_some()
}

/// A task here and one of a linked machine's introduced: each told of the other where it runs, by the id it reaches
/// it by (this one's suffixed as the other machine knows it).
pub async fn introduce(zerod: &Zerod, a: &str, b: &str, cap: Level) -> Result<Value, String> {
    let (here, there) = if split(a).is_none() { (a, b) } else { (b, a) };
    let (id, device) = split(there).ok_or("Introduce to which task?")?;
    let mut mine = zerod.daemon.get(here).ok_or_else(|| format!("No task {here}"))?;
    let mut theirs = with(zerod, |macs| macs.get(device).and_then(|m| m.sessions.get(id)).map(|e| e.conversation.clone()))
        .ok_or_else(|| format!("No task {there}"))?;
    mine.id = format!("{here}@{}", own_short(zerod));
    theirs.id = there.to_string();
    let words = json!({"op": "notify", "session": there, "text": crate::daemon::introduction(&mine), "from": "zero"});
    forward(zerod, device, words, cap).await?;
    zerod.daemon.tell_from_zero(here, &crate::daemon::introduction(&theirs));
    Ok(Value::Null)
}

/// The linked machine whose task `id` is (its own id, as that machine knows it).
pub fn holding(zerod: &Zerod, id: &str) -> Option<String> {
    with(zerod, |macs| macs.iter().find(|(_, mirror)| mirror.sessions.contains_key(id)).map(|(device, _)| device.clone()))
}

/// The machine and folder of `session`, a task of a linked machine (`id@device`), as its mirror here has it.
pub fn folder_there(zerod: &Zerod, session: &str) -> Option<(String, String)> {
    let (id, device) = split(session).filter(|(_, device)| *device != own_short(zerod))?;
    with(zerod, |macs| macs.get(device)?.sessions.get(id).map(|entry| (device.to_string(), entry.conversation.cwd.clone())))
}

/// How this machine reaches the linked machine `device` over SSH: the host the user set for it here (Settings ›
/// Devices), else its user and host name as it says them (device_ops `sshAddress`). An older machine says none.
pub async fn ssh_target(zerod: &Zerod, device: &str) -> Result<String, String> {
    let key = with(zerod, |macs| macs.get(device).map(|m| m.key.clone())).ok_or_else(|| format!("{device} isn't paired"))?;
    if let Some(set) = zerod.integrations.devices.list().into_iter().find(|d| d.key == key).and_then(|d| d.ssh) {
        return Ok(set);
    }
    let said = ask_within(zerod, device, json!({"op": "sshAddress"}), Duration::from_secs(10)).await?;
    let (user, host) = (said["user"].as_str().unwrap_or(""), said["host"].as_str().unwrap_or(""));
    let host = if user.is_empty() { host.to_string() } else { format!("{user}@{host}") };
    crate::open_in::ssh_host(&host).map(String::from)
}

/// Continue in Terminal on `session`, a task of a linked machine: its CLI made ready there (`openTerminalThere`), and
/// run in the user's terminal app here over SSH. That machine brings it back to Zero when the CLI ends, as its own.
pub async fn terminal_there(zerod: &Zerod, session: &str) -> Result<Value, String> {
    let (id, device) = split(session).ok_or("Which task?")?;
    let host = ssh_target(zerod, device).await?;
    let made =
        ask_within(zerod, device, json!({"op": "openTerminalThere", "session": id, "cap": Level::Work}), Duration::from_secs(60)).await?;
    let command = crate::open_in::ssh_run(&host, made["script"].as_str().unwrap_or(""))?;
    let file = zerod.daemon.home().join("open-in").join(format!("terminal-{id}.command"));
    std::fs::create_dir_all(file.parent().unwrap_or(zerod.daemon.home())).map_err(|e| e.to_string())?;
    std::fs::write(&file, format!("#!/bin/sh\nexec {command}\n")).map_err(|e| e.to_string())?;
    crate::sys::set_mode(&file, 0o700).map_err(|e| e.to_string())?;
    zerod.daemon.open_script(&file)?;
    Ok(json!({"terminal": null, "over": host}))
}

/// A client's watch of the folder of `session`, a task of a linked machine (`id@device`): one watch there for every
/// client here (its link's, which ends with it), its `files` events told to each (`Mirrored::Files`). Unwatched as the
/// last client here lets it go (`Watch`'s drop).
pub async fn watch_files(zerod: &Zerod, session: &str, every: Option<u64>) -> Result<Watch, String> {
    let (id, device) = split(session).ok_or("Which task?")?;
    let first = with(zerod, |macs| {
        let mirror = macs.get_mut(device)?;
        let watched = mirror.watched.entry(id.to_string()).or_insert((0, every));
        watched.0 += 1;
        Some(watched.0 == 1)
    })
    .ok_or_else(|| format!("{device} isn't paired"))?;
    let watch = Watch { zerod: zerod.clone(), device: device.to_string(), id: id.to_string() };
    if first {
        watch_there(zerod, device, id, every).await?;
    }
    Ok(watch)
}

async fn watch_there(zerod: &Zerod, device: &str, id: &str, every: Option<u64>) -> Result<Value, String> {
    ask(zerod, device, json!({"op": "watchFiles", "session": id, "every": every, "cap": Level::Work})).await
}

/// One client's watch of another machine's task's folder: let go, the watch there ends with the last.
pub struct Watch {
    zerod: Zerod,
    device: String,
    id: String,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let last = with(&self.zerod, |macs| {
            let watched = &mut macs.get_mut(&self.device)?.watched;
            let count = &mut watched.get_mut(&self.id)?.0;
            *count -= 1;
            (*count == 0).then(|| watched.remove(&self.id))
        });
        if last.is_some() {
            let (zerod, device, id) = (self.zerod.clone(), self.device.clone(), self.id.clone());
            tokio::spawn(async move { ask(&zerod, &device, json!({"op": "unwatchFiles", "session": id, "cap": Level::Work})).await });
        }
    }
}

/// What every linked machine's tasks left running, by their suffixed ids.
pub fn left(zerod: &Zerod) -> serde_json::Map<String, Value> {
    with(zerod, |macs| macs.values().flat_map(|m| m.left.clone()).collect())
}

/// Every mirror's sessions as summaries, for `list`.
pub fn list(zerod: &Zerod) -> Vec<Value> {
    with(zerod, |macs| {
        let mut list = vec![];
        for (device, mirror) in macs.iter() {
            let shown = mirror.sessions.iter().filter(|(id, _)| !hidden(mirror, id));
            list.extend(shown.map(|(_, entry)| summary(zerod, mirror, device, entry)))
        }
        list
    })
}

/// Every mirror's board rows, sessions suffixed.
pub fn board(zerod: &Zerod) -> Vec<Value> {
    with(zerod, |macs| {
        let mut rows = vec![];
        for (device, mirror) in macs.iter() {
            for row in mirror.board.iter().filter(|row| !hidden(mirror, row["session"].as_str().unwrap_or(""))) {
                let mut row = row.clone();
                suffix(&mut row["session"], device);
                for member in row["team"].as_array_mut().into_iter().flatten() {
                    suffix(&mut member["session"], device)
                }
                mark(zerod, &mut row, &mirror.key);
                rows.push(row)
            }
        }
        rows
    })
}

/// Every mirror's asks, ids suffixed.
pub fn asks(zerod: &Zerod) -> Vec<Value> {
    with(zerod, |macs| {
        let mut asks = vec![];
        for (device, mirror) in macs.iter() {
            let open = mirror.asks.iter().filter(|ask| !hidden(mirror, ask["agent"]["session"].as_str().unwrap_or("")));
            asks.extend(open.map(|ask| {
                let mut ask = suffixed_ask(zerod, ask.clone(), device, &mirror.key);
                // Its Mac away: shown as it was, an answer held for it (`forward`).
                if !mirror.online {
                    ask["away"] = json!(true);
                }
                ask
            }))
        }
        asks
    })
}

/// A session event for a client: its summary, or (opened) its whole latest, with its seq.
fn shown(zerod: &Zerod, device: &str, id: &str, whole: bool) -> Option<(Value, u64)> {
    with(zerod, |macs| {
        let mirror = macs.get(device)?;
        let entry = mirror.sessions.get(id).filter(|_| !hidden(mirror, id))?;
        let seq = entry.conversation.seq;
        if !whole {
            return Some((json!({"event": "session", "conversation": summary(zerod, mirror, device, entry), "earlier": 0}), seq));
        }
        let mut conversation = json!(entry.conversation);
        offline(zerod, mirror, &mut conversation);
        suffix_conversation(zerod, &mut conversation, device, &mirror.key);
        Some((json!({"event": "session", "conversation": conversation, "earlier": entry.earlier}), seq))
    })
}

/// The mirrors' sessions for one subscribed client: their summaries, then, for those it opened (`open`, their seq
/// as it has them), each change in order or a fresh snapshot when it would skip one; for the rest, a summary again
/// whenever it shows something new.
pub async fn serve(zerod: Zerod, out: mpsc::UnboundedSender<Value>, open: Arc<Mutex<HashMap<String, u64>>>) {
    let _watching = watch(&zerod);
    let mut told = subscribe(&zerod);
    let mut sent: HashMap<String, Value> = HashMap::new();
    let all = |zerod: &Zerod| {
        with(zerod, |macs| macs.iter().flat_map(|(d, m)| m.sessions.keys().map(|id| (d.clone(), id.clone()))).collect::<Vec<_>>())
    };
    let send = |device: &str, id: &str, sent: &mut HashMap<String, Value>| -> bool {
        let named = format!("{id}@{device}");
        let opened = open.lock().unwrap().contains_key(&named);
        // Gone (dropped from its Mac's list, or the Mac unpaired): cleared as an archived one is.
        let Some((event, seq)) = shown(&zerod, device, id, opened) else {
            let had = sent.remove(&named).is_some() | open.lock().unwrap().remove(&named).is_some();
            return !had || out.send(json!({"event": "change", "session": named, "seq": 0, "change": {"type": "archived"}})).is_ok();
        };
        if opened {
            open.lock().unwrap().insert(named, seq);
            return out.send(event).is_ok();
        }
        let mut seen = event["conversation"].clone();
        seen.as_object_mut().map(|c| c.remove("seq"));
        if sent.get(&named) == Some(&seen) {
            return true;
        }
        sent.insert(named, seen);
        out.send(event).is_ok()
    };
    for (device, id) in all(&zerod) {
        if !send(&device, &id, &mut sent) {
            return;
        }
    }
    loop {
        let going = match told.recv().await {
            Ok(Mirrored::Session { device, id, change }) => {
                let named = format!("{id}@{device}");
                let known = open.lock().unwrap().get(&named).copied();
                match (known, change) {
                    // 0: opened, nothing sent since (connection.rs): the next goes whole.
                    (Some(known), Some((seq, _))) if known > 0 && seq <= known => true,
                    (Some(known), Some((seq, change))) if known > 0 && seq == known + 1 => {
                        match change["type"] == "archived" {
                            true => drop((open.lock().unwrap().remove(&named), sent.remove(&named))),
                            false => drop(open.lock().unwrap().insert(named.clone(), seq)),
                        }
                        out.send(json!({"event": "change", "session": named, "seq": seq, "change": change})).is_ok()
                    }
                    _ => send(&device, &id, &mut sent),
                }
            }
            Ok(_) => true,
            Err(broadcast::error::RecvError::Lagged(_)) => {
                told = told.resubscribe();
                all(&zerod).iter().all(|(device, id)| send(device, id, &mut sent))
            }
            Err(broadcast::error::RecvError::Closed) => false,
        };
        if !going {
            return;
        }
    }
}

/// How long a task's words to another machine may take there: its start, if the words start it, within it.
const AGENT_WAIT: Duration = Duration::from_secs(40);

/// A task's words (`zero send` inside it, `from`) for a task on another machine: one named `id@machine`, or by an id
/// or name no task here has. None when they're for a task here (the socket's own `notify`).
pub fn words_elsewhere(zerod: &Zerod, to: &str) -> bool {
    let daemon = &zerod.daemon;
    let here = daemon.session(to).is_ok() || daemon.list().iter().any(|c| crate::bridge::label(c).eq_ignore_ascii_case(to));
    !here && zerod.integrations.devices.list().iter().any(|d| d.kind == crate::devices::Kind::Mac)
}

/// `words_elsewhere`'s words sent: to the machine the id names, else the one task by that id or name on a linked
/// machine (several: which, by their ids), else to a task put away here, as a send here finds it.
pub async fn send_words(zerod: &Zerod, from: Option<&str>, to: &str, text: &str) -> Result<Value, String> {
    let from = from.filter(|f| zerod.daemon.session(f).is_ok()).ok_or("Only a task's words go to a task on another machine")?;
    let suffixed = split(to).and_then(|(id, device)| Some((id.to_string(), with(zerod, |macs| macs.get(device).map(|m| m.key.clone()))?)));
    // A task that moved from here, by its old id: where it went, never its copy put away here.
    let moved =
        crate::moving::moved_to(zerod, to).and_then(|m| Some((m["session"].as_str()?.to_string(), m["device"].as_str()?.to_string())));
    let (id, key) = match suffixed.or(moved) {
        Some(found) => found,
        None => match found_elsewhere(zerod, to).await? {
            Some(found) => found,
            None => {
                let id = zerod.daemon.resolve(to)?;
                let held = zerod.daemon.notify_and_start(&id, from, text).await?;
                return Ok(held.map_or(Value::Null, |why| json!({"held": why})));
            }
        },
    };
    let name = zerod.daemon.summary(from).map(|c| crate::bridge::label(&c)).unwrap_or_default();
    let args = json!({"op": "notify", "task": from, "name": name, "session": id, "text": text});
    let answer = ask_peer(zerod, &key, "peerAgent", args, AGENT_WAIT).await;
    // Its machine's tasks known here, so the sender may wait on the one it wrote to (waits_elsewhere).
    tokio::spawn(refreshed(zerod.clone()));
    answer
}

async fn refreshed(zerod: Zerod) {
    refresh(&zerod).await
}

/// The one task on a linked machine by the id or name `to`, with that machine's key: none when no machine has one.
async fn found_elsewhere(zerod: &Zerod, to: &str) -> Result<Option<(String, String)>, String> {
    refresh(zerod).await;
    let mut found: Vec<(String, String)> = list(zerod)
        .into_iter()
        .filter_map(|row| {
            let suffixed = row["id"].as_str()?.to_string();
            let (id, _) = split(&suffixed)?;
            let conversation: Conversation = serde_json::from_value(row.clone()).ok()?;
            let named = id == to || crate::bridge::label(&conversation).eq_ignore_ascii_case(to);
            named.then(|| (id.to_string(), row["device"].as_str().unwrap_or("").to_string()))
        })
        .collect();
    found.dedup();
    match found.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(one.clone())),
        several => {
            let ids: Vec<String> = several.iter().map(|(id, key)| format!("{id}@{}", short(key))).collect();
            Err(format!("{} tasks are called {to}: say which by its id ({})", several.len(), ids.join(", ")))
        }
    }
}

/// What a linked machine `key` asks for one of its tasks (peerAgent): one of the agents' ops alone, checked here, made
/// as that task would make it on its own machine. Words to a task here, marked as its (`id@machine`, so a reply goes
/// back) and readable: its name with its machine's.
pub(crate) async fn agent_peer(zerod: &Zerod, key: &str, args: &Value) -> Result<Value, String> {
    if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
        return Err("No such device".into());
    }
    let op = args["op"].as_str().unwrap_or("");
    // `close`: `zero close` of one worker, apart from `archive` (its lead put away, its team with it), which a zerod
    // before it would take for the team.
    // `pauseNamed`/`unpauseNamed`: a lead's pause of named workers here, apart from `pause` (the lead paused, its team
    // with it), which a zerod before them would take for the team. The lead is `task` at this link's own key alone.
    if !crate::server::AGENT_OPS.contains(&op) && !matches!(op, "close" | "archiveDone" | "pauseNamed" | "unpauseNamed") {
        return Err(format!("{op} isn't one of the agents' ops"));
    }
    match op {
        "notify" => {
            let task = args["task"].as_str().filter(|t| !t.is_empty() && !t.contains('@')).ok_or("From which task?")?;
            let text = args["text"].as_str().ok_or("Notify with text")?;
            let session = args["session"].as_str().ok_or("To which task?")?;
            // Moved from here: where it went, for the writer to write there (to_lead), never its copy put away here.
            if let Some(moved) = crate::moving::moved_to(zerod, session)
                && let (Some(id), Some(device)) = (moved["session"].as_str(), moved["device"].as_str())
            {
                return Ok(json!({"movedTo": format!("{id}@{}", short(device))}));
            }
            let id = zerod.daemon.resolve(session)?;
            let machine = named(zerod, key).unwrap_or_else(|| "another machine".into());
            let name = args["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(task);
            let from = format!("{task}@{}", short(key));
            // A worker's ask passed up (Inbox::pass_up): its commands and folders are its machine's, run there.
            let there = if args["passed"] == true {
                format!(
                    "\nYour worker runs on {machine}: its commands and folders are that machine's. Run one there with zero run --on \
                     \"{machine}\", never on yours."
                )
            } else {
                String::new()
            };
            // The writer's machine's tasks known here, so a reply may wait on it (waits_elsewhere).
            tokio::spawn(refreshed(zerod.clone()));
            let held = zerod.daemon.notify_and_start(&id, &from, &format!("{name} on {machine}: {text}{there}")).await?;
            Ok(held.map_or(Value::Null, |why| json!({"held": why})))
        }
        // `zero run --on` here: a card for the user, never run by this machine's rules or reviewer, in a folder of this
        // machine's; what comes of it goes back to the task (answer_peer).
        "agentAsk" => {
            let task = args["task"].as_str().filter(|t| !t.is_empty() && !t.contains('@')).ok_or("From which task?")?;
            let asked = &args["args"];
            if asked["tool"] != "run" {
                return Err("Only a run is asked for a task on another machine (zero run --on)".into());
            }
            let text = |field: &str| asked[field].as_str().map(str::trim).filter(|t| !t.is_empty()).map(String::from);
            let here = crate::server::own_name(zerod);
            let cwd = match text("cwd") {
                Some(cwd) if std::path::Path::new(&cwd).is_dir() => cwd,
                Some(cwd) => return Err(format!("{cwd} isn't a folder on {here}")),
                None => zerod.daemon.user_folder().to_string_lossy().into_owned(),
            };
            let machine = named(zerod, key).unwrap_or_else(|| "another machine".into());
            let name = args["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(task);
            let from = format!("{task}@{}", short(key));
            let agent = crate::ask::AgentIdentity {
                name: format!("zerod-{from}"),
                host: machine.clone(),
                label: Some(format!("{name} on {machine}")),
                reference: Some(from),
                ..Default::default()
            };
            let ttl = crate::server::Settings::load(zerod.daemon.home()).ttl.unwrap_or(3600);
            let mut ask = crate::ask::Ask::new(crate::ask::AskKind::Run, "Run a command", agent, ttl);
            ask.body = text("why").ok_or("A run says why: what you need its output for, so the user knows what they're running")?;
            ask.command = Some(text("command").ok_or("Run what? command")?);
            ask.cwd = Some(cwd);
            ask.options = ["Run", "Reject", "Something else…"].map(String::from).to_vec();
            ask.waits = Some(false);
            ask.expect = text("expect").and_then(|span| crate::stuck::parse_span(&span));
            zerod.inbox.admit(&mut ask)?;
            let terms = format!(
                "Runs on {here}, as you, outside the task's limits, in {}. Its output goes to {name} on {machine}: that task can do and read what you can here.",
                ask.cwd.as_deref().unwrap_or("")
            );
            let made = zerod.inbox.create_elsewhere(ask, json!({"device": key, "task": task}), terms);
            Ok(json!({"id": made.id}))
        }
        // `zero spawn --on` here: a worker of that machine's task, reporting to it (`reports_to`), on what a spawn of that
        // lead gets there (its zerod says: the lead's, or what the lead asked within them), in a folder of this machine's.
        "spawn" => {
            let task = args["task"].as_str().filter(|t| !t.is_empty() && !t.contains('@')).ok_or("From which task?")?;
            let asked = &args["args"];
            let text = |field: &str| asked[field].as_str().map(str::trim).filter(|t| !t.is_empty()).map(String::from);
            let prompt = text("prompt").ok_or("Spawn with a brief")?;
            let here = crate::server::own_name(zerod);
            if let Some(cwd) = text("cwd").filter(|cwd| !std::path::Path::new(cwd).is_dir()) {
                return Err(format!("{cwd} isn't a folder on {here}"));
            }
            let provider = serde_json::from_value(asked["provider"].clone()).unwrap_or(crate::model::Provider::Claude);
            // As Daemon::spawn_as: Full is never inherited where there's a profile to be inside.
            let permissions = match serde_json::from_value(asked["permissions"].clone()).unwrap_or_default() {
                crate::model::Permissions::Full if !zerod.daemon.no_sandbox() => crate::model::Permissions::Unrestricted,
                permissions => permissions,
            };
            // A repository here believed as a local worker's would be: its lead believes one, and so does a task here
            // the user's trust reaches (one the user started, or an agent that believed it made), its maker as if.
            let maker = text("cwd")
                .filter(|_| asked["believes"] == true)
                .and_then(|cwd| {
                    let found = crate::run_rules::start_repo(&cwd);
                    let repo = matches!(found, crate::model::GitStart::Repo { .. });
                    zerod.daemon.list().into_iter().find(|c| repo && c.git_start.as_ref() == Some(&found)).map(|c| c.id)
                })
                .unwrap_or_else(|| crate::server::ANOTHER_MACS_AGENT.into());
            let workspace = text("workspace").filter(|w| zerod.daemon.workspaces.exists(w));
            let options = crate::daemon::Options {
                cwd: text("cwd"),
                workspace,
                reports_to: Some(format!("{task}@{}", short(key))),
                model: text("model"),
                effort: text("effort"),
                advisor: text("advisor"),
                permissions: Some(permissions),
                label: text("label"),
                ticket: text("ticket"),
                maker: Some(maker),
                ..Default::default()
            };
            let id = zerod.daemon.start(provider, &prompt, options)?;
            tokio::spawn(refreshed(zerod.clone()));
            Ok(json!({"session": id}))
        }
        // That machine's task's `zero result` and `zero wait` of its workers here (result_elsewhere, wait_elsewhere).
        "result" | "wait" => {
            let task = args["task"].as_str().filter(|t| !t.is_empty() && !t.contains('@')).ok_or("Which task?")?;
            let lead = format!("{task}@{}", short(key));
            let ids: Vec<String> = match op {
                "result" => vec![args["session"].as_str().unwrap_or("").to_string()],
                _ => serde_json::from_value(args["sessions"].clone()).unwrap_or_default(),
            };
            if ids.is_empty() || ids.iter().any(|id| !reports_to(zerod, id, &lead)) {
                return Err("An agent acts on its own task and the workers under it only".into());
            }
            if op == "result" {
                return Ok(json!({"answer": zerod.daemon.last_answer(&ids[0])}));
            }
            let timeout = Duration::from_secs(args["timeout"].as_u64().unwrap_or(30 * 60));
            let settled = zerod.daemon.wait(&ids, args["any"] == true, timeout).await?;
            Ok(json!(crate::server::settled_rows(&settled, &format!("@{}", own_short(zerod)))))
        }
        // That machine's task's `zero close` of its worker here (close_elsewhere): put away as a local close would.
        "close" => {
            let task = args["task"].as_str().filter(|t| !t.is_empty() && !t.contains('@')).ok_or("Which task?")?;
            let id = args["session"].as_str().unwrap_or("");
            if !reports_to(zerod, id, &format!("{task}@{}", short(key))) {
                return Err("An agent acts on its own task and the workers under it only".into());
            }
            if zerod.daemon.is_archived(id) {
                return Ok(Value::Null);
            }
            zerod.daemon.archive(id).await.map(|_| Value::Null)
        }
        // That machine's task's `zero archive` of a task here (archive_done_elsewhere): only once it's done.
        "archiveDone" => {
            let task = args["task"].as_str().filter(|t| !t.is_empty() && !t.contains('@')).ok_or("Which task?")?;
            let id = args["session"].as_str().unwrap_or("");
            if zerod.daemon.is_archived(id) {
                return Ok(Value::Null);
            }
            // Its own worker here goes at once, as its `zero close` would; another task only once it's done.
            let mine = reports_to(zerod, id, &format!("{task}@{}", short(key)));
            if let Some(why) = zerod.not_done(&zerod.board(), id).filter(|_| !mine) {
                return Err(why);
            }
            zerod.daemon.archive(id).await?;
            eprintln!("zerod: {task}@{} archived {id}", short(key));
            Ok(Value::Null)
        }
        // That machine's task's `zero pause` or `zero unpause` of its workers here by name (pause_elsewhere).
        "pauseNamed" | "unpauseNamed" => {
            let task = args["task"].as_str().filter(|t| !t.is_empty() && !t.contains('@')).ok_or("Which task?")?;
            let lead = format!("{task}@{}", short(key));
            let ids: Vec<String> = serde_json::from_value(args["sessions"].clone()).unwrap_or_default();
            if ids.is_empty() || ids.iter().any(|id| !reports_to(zerod, id, &lead)) {
                return Err("An agent acts on its own task and the workers under it only".into());
            }
            let acted = if op == "pauseNamed" {
                // On hold at once; a working one is given five minutes to wrap up, as a team's pause, off the link.
                let daemon = zerod.daemon.clone();
                let paused = ids.clone();
                tokio::spawn(async move { drop(daemon.pause(&paused, Duration::from_secs(5 * 60)).await) });
                ids
            } else {
                // Words held by what a lead can't lift (signed out, a limit) say why, as a local unpause does.
                let (resumed, why) = zerod.daemon.unpause_saying(&ids).await;
                if resumed.is_empty() && !why.is_empty() {
                    return Err(why.join("; "));
                }
                resumed
            };
            Ok(json!({"sessions": acted}))
        }
        // That machine's task paused, unpaused or put away: its workers here with it (team_elsewhere).
        "pause" | "unpause" | "archive" => {
            let task = args["task"].as_str().filter(|t| !t.is_empty() && !t.contains('@')).ok_or("Which task?")?;
            let lead = format!("{task}@{}", short(key));
            let workers: Vec<String> =
                zerod.daemon.list().into_iter().filter(|c| c.reports_to.as_deref() == Some(lead.as_str())).map(|c| c.id).collect();
            // None here: nothing to do (to pause and unpause, no ids is every task).
            if workers.is_empty() {
                return Ok(json!({"workers": 0}));
            }
            let (daemon, op, count) = (zerod.daemon.clone(), op.to_string(), workers.len());
            tokio::spawn(async move {
                match op.as_str() {
                    "pause" => drop(daemon.pause(&workers, Duration::from_secs(5 * 60)).await),
                    "unpause" => drop(daemon.unpause(&workers).await),
                    _ => {
                        for worker in workers {
                            if let Err(why) = daemon.archive(&worker).await {
                                eprintln!("zerod: couldn't put away {worker} with its lead: {why}");
                            }
                        }
                    }
                }
            });
            Ok(json!({"workers": count}))
        }
        other => Err(format!("{other} isn't made for a task on another machine yet: make it on that machine")),
    }
}

/// Whether `id` here is a worker of `lead` on another machine: on the board, or put away (a done worker is, once its lead
/// has its report), as a lead here still reads and closes its own.
fn reports_to(zerod: &Zerod, id: &str, lead: &str) -> bool {
    zerod.daemon.summary(id).or_else(|| zerod.daemon.archived_summary(id)).is_some_and(|c| c.reports_to.as_deref() == Some(lead))
}

/// Agents' tasks across machines: a turn's end here that wakes waiters told every linked machine (peerEnded), each at
/// once, so who waits on it there is woken; and a waiter here waiting on a task there has something to wake it.
pub fn agents_across(zerod: &Zerod) {
    let (told, known) = (zerod.clone(), zerod.clone());
    let ended = move |ended: &Conversation, what: &str, quiet: bool| {
        let args = json!({"task": ended.id, "name": crate::bridge::label(ended), "what": what, "quiet": quiet,
            "waits": ended.answer().and_then(crate::board::waits_on), "reportsTo": ended.reports_to});
        let linked = with(&told, |macs| macs.values().filter(|m| m.online).map(|m| m.key.clone()).collect::<Vec<_>>());
        for key in linked {
            let (zerod, args) = (told.clone(), args.clone());
            tokio::spawn(async move {
                let _ = ask_peer(&zerod, &key, "peerEnded", args, Duration::from_secs(30)).await;
            });
        }
    };
    let (reporting, working) = (zerod.clone(), zerod.clone());
    let report = move |worker: &Conversation, said: &str, passed: bool| report_elsewhere(&reporting, worker, said, passed);
    let workers = move |lead: &str| workers_elsewhere(&working, lead);
    let teams = zerod.clone();
    let team = move |op: &str, leads: &[String]| team_elsewhere(&teams, op, leads);
    zerod.daemon.know_elsewhere(
        Box::new(ended),
        Box::new(move |on| waits_elsewhere(&known, on)),
        Box::new(report),
        Box::new(workers),
        Box::new(team),
    );
    // What comes of a run asked for here by a task on another machine: back to it, over the link.
    let delivering = zerod.clone();
    zerod.inbox.deliver_elsewhere(Arc::new(move |ask| {
        let zerod = delivering.clone();
        Box::pin(async move {
            let key = ask.origin.as_ref().and_then(|o| o["device"].as_str()).ok_or("No machine to tell")?.to_string();
            // Named as the task knows it there: suffixed with this machine's id.
            let named = crate::ask::Ask { id: format!("{}@{}", ask.id, own_short(&zerod)), ..ask.clone() };
            let text = crate::inbox::Inbox::delivery_text(&named);
            ask_peer(&zerod, &key, "peerAnswer", json!({"ask": ask.id, "text": text}), Duration::from_secs(30)).await.map(|_| ())
        })
    }));
    let withdrawing = zerod.clone();
    zerod.inbox.withdraws_elsewhere(Arc::new(move |id, task, reason| {
        let zerod = withdrawing.clone();
        Box::pin(async move {
            let (ask, device) = split(&id).ok_or_else(|| format!("no such ask {id}"))?;
            let request = json!({"op": "peerWithdraw", "args": {"ask": ask, "task": task, "text": reason}});
            ask_within(&zerod, device, request, Duration::from_secs(30)).await?;
            asked_elsewhere(&zerod, |all| drop(all.remove(&format!("{device}:{ask}")))).map(|_| ())
        })
    }));
}

/// Whether a task on a linked machine, as this one last heard of its tasks, is `on`: by its id, suffixed with its
/// machine's or bare, or its name.
/// `lead`'s `zero spawn --on <machine>`: its worker started there on what a spawn here would give it (the lead's
/// provider, model and permissions unless it asked for others, its permissions already capped as here: connection.rs),
/// reporting to it. Its id comes back suffixed with that machine's.
pub async fn spawn_on(zerod: &Zerod, lead: &str, on: &str, mut asked: Value) -> Result<Value, String> {
    let conversation = zerod.daemon.get(lead).ok_or_else(|| format!("No session {lead} to lead it"))?;
    let (key, _) = machine_named(zerod, on)?.ok_or_else(|| format!("{on} is this machine: spawn with no --on"))?;
    let (prompt, _) = zerod.loops.expand(asked["prompt"].as_str().unwrap_or(""));
    asked["prompt"] = json!(prompt);
    if asked["provider"].is_null() {
        asked["provider"] = json!(conversation.provider);
    }
    if asked["permissions"].is_null() {
        asked["permissions"] = json!(conversation.permissions);
    }
    // As Daemon::spawn_as: in its lead's workspace unless it asked for another.
    if asked["workspace"].is_null() {
        asked["workspace"] = json!(zerod.daemon.workspace_of(&conversation));
    }
    // Whether its lead believes a repository (Daemon::believed_start), said by this zerod alone, never the agent.
    asked["believes"] = json!(matches!(conversation.git_start, Some(crate::model::GitStart::Repo { .. })));
    if asked["provider"] == json!(conversation.provider) {
        for (field, lead_has) in [("model", &conversation.model), ("effort", &conversation.effort), ("advisor", &conversation.advisor)] {
            if asked[field].is_null() {
                asked[field] = json!(lead_has);
            }
        }
    }
    let request = json!({"op": "spawn", "task": lead, "name": crate::bridge::label(&conversation), "args": asked});
    let made = ask_peer(zerod, &key, "peerAgent", request, AGENT_WAIT).await?;
    let id = made["session"].as_str().ok_or("That machine started no worker")?;
    tokio::spawn(refreshed(zerod.clone()));
    Ok(json!({"session": format!("{id}@{}", short(&key))}))
}

/// This machine's short id, as ids from it are suffixed elsewhere.
pub(crate) fn own_short(zerod: &Zerod) -> String {
    zerod.integrations.tunnel.keys().and_then(|keys| keys.key()).map(|k| short_of(&k.public())).unwrap_or_default()
}

/// A worker here's words (a report, an ask) for its lead on another linked machine (`zero spawn --on`), as agent_peer's
/// notify.
fn report_elsewhere(zerod: &Zerod, worker: &Conversation, said: &str, passed: bool) {
    let Some((lead, device)) = worker.reports_to.as_deref().and_then(split) else { return };
    let args =
        json!({"op": "notify", "task": worker.id, "name": crate::bridge::label(worker), "session": lead, "text": said, "passed": passed});
    let (zerod, device) = (zerod.clone(), device.to_string());
    tokio::spawn(async move { to_lead(&zerod, &device, json!({"op": "peerAgent", "args": args})).await });
}

/// A worker's words to its lead on the linked machine `device`. Given: a worker that ended done leaves, as one here does
/// once its lead has its report (Daemon::reported). Refused, linked (its lead put away or moved): the worker is told, as
/// a worker with no live lead asks the user itself. Not linked: kept, in order, and given when it's back (`linked`).
async fn to_lead(zerod: &Zerod, device: &str, mut request: Value) {
    let (mut device, worker) = (device.to_string(), request["args"]["task"].as_str().unwrap_or("").to_string());
    let asked_at = std::time::Instant::now();
    // Its lead moved while this machine was away (lead_moved told it nothing): it follows, a hop or two.
    let mut answer = ask_answered(zerod, &device, request.clone(), AGENT_WAIT).await;
    for _ in 0..3 {
        let Some(moved) = answer.as_ref().ok().and_then(|a| a.as_ref().ok()).and_then(|a| a["movedTo"].as_str()).map(String::from) else {
            break;
        };
        let Some((lead, at)) = split(&moved).map(|(l, a)| (l.to_string(), a.to_string())) else { break };
        report_to(zerod, &worker, &lead, &at);
        request["args"]["session"] = json!(lead);
        if at == own_short(zerod) {
            let text = request["args"]["text"].as_str().unwrap_or("");
            answer = Ok(zerod.daemon.notify_from(&lead, &worker, text).map(|_| Value::Null));
            break;
        }
        device = at;
        answer = ask_answered(zerod, &device, request.clone(), AGENT_WAIT).await;
    }
    let (device, worker, lead) = (device.as_str(), worker.as_str(), request["args"]["session"].as_str().unwrap_or(""));
    match answer {
        Ok(Ok(_)) => zerod.daemon.reported(worker).await,
        // Answered no (its lead put away): the worker is told, as a worker with no live lead asks the user itself.
        Ok(Err(why)) => {
            let told = format!(
                "Your lead ({lead}, on another machine) wasn't given what you said last: {why}. If it needs the user, ask \
                 them yourself (zero ask, zero run); otherwise go on."
            );
            let _ = zerod.daemon.notify_and_start(worker, "zero", &told).await;
        }
        // No answer (not linked, or the link went as it was asked): kept, in order, for when it's back.
        Err(_) => {
            to_leads(zerod, |kept| {
                if let Value::Array(words) = kept.entry(device.to_string()).or_insert_with(|| json!([])) {
                    words.push(request)
                }
            });
            // Linked again while it was asked (`linked` gave what was kept before this): given now.
            if with(zerod, |macs| macs.get(device).is_some_and(|m| m.online && m.linked_at.is_some_and(|at| at > asked_at))) {
                give_kept(zerod, device)
            }
        }
    }
}

/// Words of workers here kept for their leads on the machine `device` (to_lead): given now, in order.
fn give_kept(zerod: &Zerod, device: &str) {
    let mut missed = vec![];
    to_leads(zerod, |kept| {
        if let Some(Value::Array(words)) = kept.remove(device) {
            missed = words
        }
    });
    if !missed.is_empty() {
        let (zerod, device) = (zerod.clone(), device.to_string());
        tokio::spawn(async move {
            for request in missed {
                Box::pin(to_lead(&zerod, &device, request)).await;
            }
        });
    }
}

/// The leads here `leads` paused, unpaused or put away (`op`): told every linked machine, whose workers of theirs
/// (`zero spawn --on`) go with them. A lead put away as it moves isn't: its workers follow it to its new place.
/// ponytail: a machine not linked now isn't told; a queue as reports have, if that's missed.
fn team_elsewhere(zerod: &Zerod, op: &str, leads: &[String]) {
    let linked = with(zerod, |macs| macs.values().filter(|m| m.online).map(|m| m.key.clone()).collect::<Vec<_>>());
    for lead in leads.iter().filter(|lead| op != "archive" || crate::moving::moved_to(zerod, lead).is_none()) {
        for key in &linked {
            let request = json!({"op": "peerAgent", "args": {"op": op, "task": lead}});
            let (zerod, device) = (zerod.clone(), short(key));
            tokio::spawn(async move {
                let _ = ask_within(&zerod, &device, request, AGENT_WAIT).await;
            });
        }
    }
}

/// The tasks here `ids` (each old id to its new one) moved to the linked machine `to`: every linked machine told
/// (peerLeadMoved), whose workers of theirs report there now.
pub fn lead_moved(zerod: &Zerod, to: &str, ids: &std::collections::HashMap<String, String>) {
    let args = json!({"to": to, "ids": ids});
    for key in with(zerod, |macs| macs.values().filter(|m| m.online).map(|m| m.key.clone()).collect::<Vec<_>>()) {
        let (zerod, args) = (zerod.clone(), args.clone());
        tokio::spawn(async move {
            let _ = ask_peer(&zerod, &key, "peerLeadMoved", args, Duration::from_secs(30)).await;
        });
    }
}

/// Tasks on the linked machine `key` moved to `to` (peerLeadMoved): their workers here report there now, and where
/// `to` is this machine, are their new selves' workers here, as a local worker is.
pub(crate) fn lead_moved_peer(zerod: &Zerod, key: &str, args: &Value) -> Result<Value, String> {
    if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
        return Err("No such device".into());
    }
    let to = short(args["to"].as_str().ok_or("Moved where?")?);
    let ids: std::collections::HashMap<String, String> = serde_json::from_value(args["ids"].clone()).map_err(|e| e.to_string())?;
    for (old, new) in ids.iter().filter(|(old, new)| !old.contains('@') && !new.contains('@')) {
        let lead = format!("{old}@{}", short(key));
        for worker in zerod.daemon.list().into_iter().filter(|c| c.reports_to.as_deref() == Some(lead.as_str())) {
            report_to(zerod, &worker.id, new, &to);
        }
    }
    tokio::spawn(refreshed(zerod.clone()));
    Ok(Value::Null)
}

/// `worker` here reports to `lead` on the machine `at` from now on: a lead's worker here, as a local worker is, when
/// `at` is this machine.
fn report_to(zerod: &Zerod, worker: &str, lead: &str, at: &str) {
    let Ok(session) = zerod.daemon.session(worker) else { return };
    if at == own_short(zerod) {
        session.change(Change::ReportsTo { reports_to: None });
        if let Err(why) = zerod.daemon.set_parent(worker, Some(lead), None) {
            eprintln!("zerod: {worker} couldn't become {lead}'s worker here: {why}");
        }
    } else {
        session.change(Change::ReportsTo { reports_to: Some(format!("{lead}@{at}")) });
    }
}

/// This machine, then each one linked with it zerod to zerod, as `zero spawn --on`, `zero send` and `zero move` reach
/// them (machine_named): its name, its short id (what ids from it are suffixed with), whether it's linked now.
pub fn machines(zerod: &Zerod) -> Vec<Value> {
    let online: HashSet<String> = with(zerod, |macs| macs.iter().filter(|(_, m)| m.online).map(|(short, _)| short.clone()).collect());
    let me = json!({"name": crate::server::own_name(zerod), "id": own_short(zerod), "online": true, "me": true});
    let linked = zerod.integrations.devices.list().into_iter().filter(crate::moving::paired).map(|d| {
        let id = short(&d.key);
        let seen = crate::device_state::of(zerod, &d.key)["lastSeen"].clone();
        json!({"name": d.name, "online": online.contains(&id), "id": id, "me": false, "lastSeen": seen})
    });
    std::iter::once(me).chain(linked).collect()
}

/// `lead`'s workers on linked machines (`zero spawn --on`), as their machines last said: list rows, ids suffixed.
pub fn workers_of(zerod: &Zerod, lead: &str) -> Vec<Value> {
    let me = format!("{lead}@{}", own_short(zerod));
    list(zerod).into_iter().filter(|row| row["reportsTo"] == me.as_str()).collect()
}

/// Whether one of `ids` names a task on a linked machine: suffixed with its id, not this one's.
pub fn names_elsewhere<'a>(zerod: &Zerod, mut ids: impl Iterator<Item = &'a String>) -> bool {
    let own = own_short(zerod);
    ids.any(|id| split(id).is_some_and(|(_, at)| at != own))
}

/// `lead`'s worker on another machine that `reference` names: its `id@machine` (that machine says whether it's the
/// lead's), or the id or name of one mirrored here reporting to it. None when it's a task here, as a local one wins.
pub fn worker_elsewhere(zerod: &Zerod, lead: &str, reference: &str) -> Option<String> {
    let own = own_short(zerod);
    if names_elsewhere(zerod, std::iter::once(&reference.to_string())) {
        return Some(reference.to_string());
    }
    if zerod.daemon.own(lead, reference).is_some() {
        return None;
    }
    let reports_to = format!("{lead}@{own}");
    with(zerod, |macs| {
        macs.iter().find_map(|(device, mirror)| {
            mirror.sessions.iter().find_map(|(id, entry)| {
                let c = &entry.conversation;
                let named = id == reference.trim() || crate::bridge::label(c).eq_ignore_ascii_case(reference.trim());
                (named && c.reports_to.as_deref() == Some(reports_to.as_str())).then(|| format!("{id}@{device}"))
            })
        })
    })
}

/// `task`'s `zero close` of `id`, its worker on another machine (`id@machine`): put away there, which refuses another's.
pub async fn close_elsewhere(zerod: &Zerod, task: &str, id: &str) -> Result<Value, String> {
    let (bare, device) = split(id).ok_or_else(|| format!("No task {id}"))?;
    ask_within(zerod, device, json!({"op": "peerAgent", "args": {"op": "close", "task": task, "session": bare}}), AGENT_WAIT).await
}

/// `task`'s `zero archive` of `id`, another machine's task (`id@machine`): put away there if it's `task`'s worker, or
/// done there.
pub async fn archive_done_elsewhere(zerod: &Zerod, task: &str, id: &str) -> Result<Value, String> {
    let (bare, device) = split(id).ok_or_else(|| format!("No task {id}"))?;
    let request = json!({"op": "peerAgent", "args": {"op": "archiveDone", "task": task, "session": bare}});
    // Its machine away: judged there once it's back (`give_archives`), out of the lists here now.
    if away(zerod, device)
        && let Some(held) = hold_archive(zerod, device, bare, request.clone(), Some(task))
    {
        return Ok(held);
    }
    ask_within(zerod, device, request, AGENT_WAIT).await
}

/// `task`'s `zero result` of `id`, its worker on another machine (`id@machine`): read there, which refuses another's.
pub async fn result_elsewhere(zerod: &Zerod, task: &str, id: &str) -> Result<Value, String> {
    let (bare, device) = split(id).ok_or_else(|| format!("No task {id}"))?;
    let request = json!({"op": "peerAgent", "args": {"op": "result", "task": task, "session": bare}});
    ask_within(zerod, device, request, AGENT_WAIT).await
}

/// `task`'s `zero pause` or `zero unpause` (`op`) of `ids`, its workers here and on linked machines (`id@machine`): each
/// machine pauses its own, and says whether each is `task`'s. The ids paused or unpaused, as `task` names them.
pub async fn pause_elsewhere(zerod: &Zerod, task: &str, op: &str, ids: Vec<String>) -> Result<Value, String> {
    let own = own_short(zerod);
    let (mut here, mut there) = (vec![], BTreeMap::<String, Vec<String>>::new());
    for id in &ids {
        match split(id).filter(|(_, at)| *at != own) {
            Some((bare, at)) => there.entry(at.to_string()).or_default().push(bare.to_string()),
            None => here.push(split(id).map_or(id.as_str(), |(bare, _)| bare).to_string()),
        }
    }
    if here.iter().any(|id| !zerod.daemon.under(task, id)) {
        return Err("An agent acts on its own task and the workers under it only".into());
    }
    let mut acted: Vec<String> = vec![];
    for (device, bare) in there {
        let request = json!({"op": "peerAgent", "args": {"op": format!("{op}Named"), "task": task, "sessions": bare}});
        let answer = ask_within(zerod, &device, request, AGENT_WAIT).await?;
        acted.extend(answer["sessions"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|id| format!("{id}@{device}")));
    }
    if !here.is_empty() {
        acted.extend(match op {
            "pause" => zerod.daemon.pause(&here, Duration::from_secs(5 * 60)).await,
            _ => zerod.daemon.unpause(&here).await,
        });
    }
    Ok(json!(acted))
}

/// `task`'s `zero wait` on `ids`, its workers here and on linked machines: each machine waits on its own, and what
/// settles comes back as one list (`any`: the first machine's to settle).
pub async fn wait_elsewhere(zerod: &Zerod, task: &str, ids: Vec<String>, any: bool, timeout: u64) -> Result<Value, String> {
    let own = own_short(zerod);
    let (mut here, mut there) = (vec![], BTreeMap::<String, Vec<String>>::new());
    for id in &ids {
        match split(id).filter(|(_, at)| *at != own) {
            Some((bare, at)) => there.entry(at.to_string()).or_default().push(bare.to_string()),
            None => here.push(split(id).map_or(id.as_str(), |(bare, _)| bare).to_string()),
        }
    }
    if here.iter().any(|id| !zerod.daemon.under(task, id)) {
        return Err("An agent acts on its own task and the workers under it only".into());
    }
    let mut waits = tokio::task::JoinSet::new();
    if !here.is_empty() {
        let zerod = zerod.clone();
        waits.spawn(async move {
            let settled = zerod.daemon.wait(&here, any, Duration::from_secs(timeout)).await?;
            Ok::<_, String>(crate::server::settled_rows(&settled, ""))
        });
    }
    for (device, bare) in there {
        let (zerod, task) = (zerod.clone(), task.to_string());
        waits.spawn(async move {
            let request =
                json!({"op": "peerAgent", "args": {"op": "wait", "task": task, "sessions": bare, "any": any, "timeout": timeout}});
            let rows = ask_within(&zerod, &device, request, Duration::from_secs(timeout + 30)).await?;
            Ok(rows.as_array().cloned().unwrap_or_default())
        });
    }
    let mut rows = vec![];
    while let Some(done) = waits.join_next().await {
        rows.extend(done.map_err(|e| e.to_string())??);
        if any && !rows.is_empty() {
            waits.abort_all();
            break;
        }
    }
    Ok(json!(rows))
}

/// Whether `lead` has a worker on a linked machine (`zero spawn --on`) under way: it will report, as one here would.
fn workers_elsewhere(zerod: &Zerod, lead: &str) -> bool {
    let me = format!("{lead}@{}", own_short(zerod));
    list(zerod)
        .iter()
        .any(|row| row["reportsTo"] == me.as_str() && matches!(row["attention"].as_str(), Some("starting" | "working" | "needsYou")))
}

/// Whether `lead` has a worker on a machine linked now that's in a turn: one not linked can't say, and its words for its
/// lead follow it where it moves (to_lead).
pub fn working_elsewhere(zerod: &Zerod, lead: &str) -> bool {
    let online: HashSet<String> = with(zerod, |macs| macs.iter().filter(|(_, m)| m.online).map(|(short, _)| short.clone()).collect());
    workers_of(zerod, lead).iter().any(|row| {
        let linked = row["id"].as_str().and_then(split).is_some_and(|(_, at)| online.contains(at));
        linked && matches!(row["attention"].as_str(), Some("starting" | "working" | "needsYou"))
    })
}

fn waits_elsewhere(zerod: &Zerod, on: &str) -> bool {
    // A task here by that id or name is the one it waits on (Daemon::can_wake looks at those).
    if !on.contains('@') && zerod.daemon.list().iter().any(|c| c.id == on || crate::bridge::label(c).eq_ignore_ascii_case(on)) {
        return false;
    }
    list(zerod).iter().any(|row| {
        let id = row["id"].as_str().unwrap_or("");
        let named = || serde_json::from_value::<Conversation>(row.clone()).is_ok_and(|c| crate::bridge::label(&c).eq_ignore_ascii_case(on));
        id == on || split(id).is_some_and(|(bare, _)| bare == on) || named()
    })
}

/// A task on the linked machine `key` came to a turn's end (peerEnded): who waits on it here is woken.
pub(crate) fn ended_peer(zerod: &Zerod, key: &str, args: &Value) -> Result<Value, String> {
    if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
        return Err("No such device".into());
    }
    let task = args["task"].as_str().filter(|t| !t.is_empty() && !t.contains('@')).ok_or("Which task?")?;
    let label = args["name"].as_str().unwrap_or(task);
    let machine = named(zerod, key).unwrap_or_else(|| "another machine".into());
    let (id, name) = (format!("{task}@{}", short(key)), format!("{label} on {machine}"));
    let what = args["what"].as_str().unwrap_or("ended its turn");
    // Its lead here, if it's a worker of one (`zero spawn --on`): by its id, suffixed with this machine's.
    let lead = args["reportsTo"].as_str().and_then(split).filter(|(_, at)| *at == own_short(zerod)).map(|(lead, _)| lead);
    zerod.daemon.wake_waiting_elsewhere(&id, label, &name, what, args["quiet"] == true, args["waits"].as_str(), lead);
    Ok(Value::Null)
}

/// The linked machine `on` names (its name, key or short id), for `zero run --on`: none when it names nothing, or this
/// machine itself.
pub fn machine_named(zerod: &Zerod, on: &str) -> Result<Option<(String, String)>, String> {
    let on = on.trim();
    if on.is_empty() || on.eq_ignore_ascii_case(&crate::server::own_name(zerod)) {
        return Ok(None);
    }
    let device = crate::moving::machine(zerod, on)?;
    if !crate::moving::paired(&device) {
        return Err(format!("{} isn't a machine paired zerod to zerod", device.name));
    }
    Ok(Some((device.key, device.name)))
}

/// `zero run --on` for `conversation`'s task: its card made on the linked machine `key` (peerAgent agentAsk), the
/// card's id suffixed with that machine's, and kept, so what comes of it reaches this task (answer_peer).
pub async fn run_on(zerod: &Zerod, key: &str, conversation: &Conversation, args: &Value) -> Result<Value, String> {
    let mut asked = args.clone();
    if let Some(fields) = asked.as_object_mut() {
        fields.remove("on");
    }
    let request = json!({"op": "agentAsk", "task": conversation.id, "name": crate::bridge::label(conversation), "args": asked});
    let made = ask_peer(zerod, key, "peerAgent", request, AGENT_WAIT).await?;
    let id = made["id"].as_str().ok_or("The other machine made no card")?;
    asked_elsewhere(zerod, |asked| {
        asked.insert(format!("{}:{id}", short(key)), json!(conversation.id));
    })?;
    Ok(json!({"id": format!("{id}@{}", short(key)), "on": named(zerod, key)}))
}

/// The runs this machine's tasks asked for on others (`{"<machine>:<ask>": task}`), changed by `change`: kept on disk,
/// as a run's outcome may come after a restart.
fn asked_elsewhere(
    zerod: &Zerod, change: impl FnOnce(&mut serde_json::Map<String, Value>),
) -> Result<serde_json::Map<String, Value>, String> {
    asked_in(zerod.daemon.home(), change)
}

fn asked_in(
    home: &std::path::Path, change: impl FnOnce(&mut serde_json::Map<String, Value>),
) -> Result<serde_json::Map<String, Value>, String> {
    kept_in(home, "asked-elsewhere.json", change)
}

/// Words of workers here for their leads on linked machines (`to_lead`) a link couldn't carry, in order, by machine:
/// kept across a restart, given when it's back (`linked`).
fn to_leads(zerod: &Zerod, change: impl FnOnce(&mut serde_json::Map<String, Value>)) -> serde_json::Map<String, Value> {
    kept_in(zerod.daemon.home(), "to-leads.json", change).unwrap_or_else(|why| {
        eprintln!("zerod: couldn't keep words for leads elsewhere: {why}");
        Default::default()
    })
}

/// One change at a time, so two tasks asking at once both keep theirs.
static KEPT: Mutex<()> = Mutex::new(());

/// A file of this zerod's home, changed under one lock; written only when it changed.
fn kept_in(
    home: &std::path::Path, file: &str, change: impl FnOnce(&mut serde_json::Map<String, Value>),
) -> Result<serde_json::Map<String, Value>, String> {
    let _one = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let path = home.join(file);
    let mut all: serde_json::Map<String, Value> =
        std::fs::read(&path).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    let before = all.clone();
    change(&mut all);
    if all != before {
        let partial = path.with_extension("partial");
        std::fs::write(&partial, Value::Object(all.clone()).to_string())
            .and_then(|_| std::fs::rename(&partial, &path))
            .map_err(|e| e.to_string())?;
    }
    Ok(all)
}

/// What came of a run a task here asked for on the linked machine `key` (peerAnswer): told the task as Zero's words,
/// for a run this machine asked for there alone.
pub(crate) async fn answer_peer(zerod: &Zerod, key: &str, args: &Value) -> Result<Value, String> {
    if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
        return Err("No such device".into());
    }
    let asked = format!("{}:{}", short(key), args["ask"].as_str().unwrap_or(""));
    let task = asked_elsewhere(zerod, |_| {})?.get(&asked).and_then(Value::as_str).map(String::from).ok_or("No such ask")?;
    let text = args["text"].as_str().ok_or("Answer with text")?;
    zerod.daemon.notify_and_start(&task, "zero", text).await?;
    // Told: no longer an ask of the task's open on another machine (asked_open).
    asked_elsewhere(zerod, |all| drop(all.remove(&asked)))?;
    Ok(Value::Null)
}

/// A task on the machine `key` withdrew its run here (`zero withdraw <id>@<machine>`): a task's own only, as on one
/// machine; none, the user's own process there, any of that machine's.
pub(crate) fn withdraw_peer(zerod: &Zerod, key: &str, args: &Value) -> Result<Value, String> {
    if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
        return Err("No such device".into());
    }
    let id = args["ask"].as_str().unwrap_or("");
    let task = args["task"].as_str();
    let theirs = zerod
        .inbox
        .ask(id)
        .and_then(|ask| ask.origin)
        .is_some_and(|origin| origin["device"] == key && task.is_none_or(|task| origin["task"] == task));
    if !theirs {
        return Err(format!("no such ask {id}"));
    }
    zerod.inbox.withdraw(id, args["text"].as_str());
    Ok(Value::Null)
}

/// Whether ask `id` (suffixed with its machine's id) is one of `owners`' asks open on a linked machine (`zero run
/// --on`): an ending `[zero: asked <id>]` stands, and its answer will wake the task.
pub fn asked_open(home: &std::path::Path, id: &str, owners: &[String]) -> bool {
    let Some(wanted) = split(id).map(|(ask, device)| format!("{device}:{ask}")) else { return false };
    asked_in(home, |_| {}).is_ok_and(|all| all.get(&wanted).and_then(Value::as_str).is_some_and(|task| owners.iter().any(|o| o == task)))
}
