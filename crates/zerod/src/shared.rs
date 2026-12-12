//! One state across the user's machines (build-dev/web/brief-shared-state.md): what every paired machine shares, kept
//! key by key in shared.json in zerod's home. The last writer wins per key, by a hybrid logical clock and then by the
//! writer's id; a delete is an entry with no value, kept so it stays deleted. Two paired machines give each other the
//! whole of it over their link (`peerState`, tunnel.rs), each taking what is newer: machines holding the same entries
//! read the same, whatever order they came in. The mesh's rules (mesh/config.rs) without its membership log: the
//! link's Noise session proves the peer, and every paired machine is trusted alike (the user, 2026-12-05).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::server::Zerod;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    /// None: deleted.
    pub value: Option<Value>,
    /// Milliseconds, and a count for writes within one: the hybrid logical clock.
    pub wall: u64,
    pub count: u32,
    /// The writing machine's id (`File::me`), for two equal clocks.
    pub by: String,
}

impl Entry {
    /// Whether this one wins over `other`: the later clock, then the higher id, then (one machine never writes two
    /// values at one clock) the higher value, so the choice is the same on every machine.
    fn beats(&self, other: &Entry) -> bool {
        let value = |e: &Entry| e.value.as_ref().map(Value::to_string);
        (self.wall, self.count, &self.by, value(self)) > (other.wall, other.count, &other.by, value(other))
    }
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    /// This machine's id: random, made once.
    me: String,
    entries: BTreeMap<String, Entry>,
}

pub struct Shared {
    path: PathBuf,
    file: Mutex<File>,
    /// The clock's last tick: never behind any entry seen.
    clock: Mutex<(u64, u32)>,
    /// Bumped on each change, from here or taken: the links give the state again.
    changed: tokio::sync::watch::Sender<u64>,
}

impl Shared {
    pub fn open(home: &Path) -> Shared {
        let path = home.join("shared.json");
        let mut file: File = std::fs::read(&path).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        if file.me.is_empty() {
            file.me = crate::noise::random::<8>().iter().map(|b| format!("{b:02x}")).collect();
        }
        let clock = file.entries.values().map(|e| (e.wall, e.count)).max().unwrap_or_default();
        Shared { path, file: Mutex::new(file), clock: Mutex::new(clock), changed: tokio::sync::watch::channel(0).0 }
    }

    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// A key's value, none once deleted or never written.
    pub fn get(&self, key: &str) -> Option<Value> {
        self.file.lock().unwrap().entries.get(key).and_then(|e| e.value.clone())
    }

    /// Whether the key was ever written, deleted or not.
    pub fn knows(&self, key: &str) -> bool {
        self.file.lock().unwrap().entries.contains_key(key)
    }

    /// The live keys under `prefix`, with their values and when they were written.
    pub fn under(&self, prefix: &str) -> Vec<(String, Value, (u64, u32))> {
        let file = self.file.lock().unwrap();
        let live = file.entries.range(prefix.to_string()..).take_while(|(k, _)| k.starts_with(prefix));
        live.filter_map(|(k, e)| Some((k.clone(), e.value.clone()?, (e.wall, e.count)))).collect()
    }

    /// Writes a key here (None deletes it), at the clock now. Nothing when it already holds that.
    pub fn write(&self, key: &str, value: Option<Value>) -> Result<(), String> {
        let mut file = self.file.lock().unwrap();
        if file.entries.get(key).is_some_and(|e| e.value == value) {
            return Ok(());
        }
        let (wall, count) = self.tick();
        let entry = Entry { value, wall, count, by: file.me.clone() };
        file.entries.insert(key.to_string(), entry);
        self.keep(&file)?;
        self.changed.send_modify(|n| *n += 1);
        Ok(())
    }

    /// The whole state, as given to a linked machine.
    pub fn all(&self) -> Value {
        json!(self.file.lock().unwrap().entries)
    }

    /// What a linked machine gave, taken where it wins. Whether anything changed.
    pub fn take(&self, given: &Value) -> bool {
        let Ok(given) = serde_json::from_value::<BTreeMap<String, Entry>>(given.clone()) else { return false };
        let mut file = self.file.lock().unwrap();
        let mut changed = false;
        for (key, theirs) in given {
            if file.entries.get(&key).is_none_or(|ours| theirs.beats(ours)) {
                let mut clock = self.clock.lock().unwrap();
                *clock = (*clock).max((theirs.wall, theirs.count));
                file.entries.insert(key, theirs);
                changed = true;
            }
        }
        // ponytail: an unsaved take is taken again at the next exchange; no retry here.
        if changed && self.keep(&file).is_ok() {
            self.changed.send_modify(|n| *n += 1);
        }
        changed
    }

    fn tick(&self) -> (u64, u32) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let mut clock = self.clock.lock().unwrap();
        *clock = if now > clock.0 { (now, 0) } else { (clock.0, clock.1 + 1) };
        *clock
    }

    /// Written whole to a file beside it, then moved over it: never half a state.
    fn keep(&self, file: &File) -> Result<(), String> {
        let next = self.path.with_extension("json.next");
        std::fs::write(&next, serde_json::to_vec(file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&next, &self.path).map_err(|e| e.to_string())
    }
}

/// This machine's short id as the others suffix its tasks' ids (federation.rs `short_of`): none before its tunnel keys.
pub fn here(zerod: &Zerod) -> Option<String> {
    zerod.integrations.tunnel.keys()?.key().map(|key| crate::federation::short_of(&key.public()))
}

/// Before the state leaves or comes in over a link: what this machine's own files say that the state doesn't yet (an
/// older build's, a hand edit, the first sync's whole union) written into it.
pub fn ready(zerod: &Zerod) {
    zerod.daemon.workspaces.import(here(zerod).as_deref());
}

/// A linked machine's state taken, and what changed of it projected into this machine's files. Whether it changed.
pub fn take(zerod: &Zerod, given: &Value) -> bool {
    if !zerod.daemon.shared.take(given) {
        return false;
    }
    zerod.daemon.workspaces.project(here(zerod).as_deref());
    let _ = zerod.notices.send("workspaces");
    true
}
