//! Each paired device's state: online while a link to it or from it is up (and how: straight here or through the
//! relay), else offline since it was last seen. When it was last seen is no secret: kept in `devices-seen.json` in
//! zerod's home, not the vault, so a restart still says it.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

use crate::server::Zerod;

const FILE: &str = "devices-seen.json";
/// A device's lines move `lastSeen` on, but the file is written at most this often (seconds).
const WRITTEN_EVERY: i64 = 60;

#[derive(Default)]
pub struct States {
    /// The links up, by device key: each one's id and how it goes.
    live: Mutex<HashMap<String, Vec<(u64, &'static str)>>>,
    /// When each device was last seen, in seconds: read from the file the first time.
    seen: Mutex<Option<HashMap<String, i64>>>,
    /// When the file was last written for a device's lines.
    written: Mutex<HashMap<String, i64>>,
    next: AtomicU64,
}

/// A link up with a device; it counts until it's dropped.
pub struct Live {
    zerod: Zerod,
    key: String,
    id: u64,
}

/// A link with `key` is up, through `via` ("direct" or "relay").
pub fn up(zerod: &Zerod, key: &str, via: &'static str) -> Live {
    let states = &zerod.integrations.tunnel.states;
    let id = states.next.fetch_add(1, Ordering::SeqCst);
    let first = {
        let mut live = states.live.lock().unwrap();
        let links = live.entry(key.to_string()).or_default();
        links.push((id, via));
        links.len() == 1
    };
    seen(zerod, key, true);
    if first {
        let _ = zerod.notices.send("devices");
    }
    Live { zerod: zerod.clone(), key: key.to_string(), id }
}

impl Drop for Live {
    fn drop(&mut self) {
        let states = &self.zerod.integrations.tunnel.states;
        let last = {
            let mut live = states.live.lock().unwrap();
            let links = live.entry(self.key.clone()).or_default();
            links.retain(|(id, _)| *id != self.id);
            let last = links.is_empty();
            if last {
                live.remove(&self.key);
            }
            last
        };
        if last {
            seen(&self.zerod, &self.key, true);
            let _ = self.zerod.notices.send("devices");
        }
    }
}

/// A line from the device: it's seen now, written down at most once a minute (so it's right after a crash).
pub fn heard(zerod: &Zerod, key: &str) {
    seen(zerod, key, false)
}

fn seen(zerod: &Zerod, key: &str, write: bool) {
    let states = &zerod.integrations.tunnel.states;
    let now = crate::now();
    let write = {
        let mut written = states.written.lock().unwrap();
        let due = write || written.get(key).is_none_or(|at| now - at >= WRITTEN_EVERY);
        if due {
            written.insert(key.to_string(), now);
        }
        due
    };
    let mut seen = states.seen.lock().unwrap();
    let seen = seen.get_or_insert_with(|| read(zerod));
    seen.insert(key.to_string(), now);
    if write {
        let (file, written) = (zerod.daemon.home().join(FILE), zerod.daemon.home().join("devices-seen.json.new"));
        if std::fs::write(&written, serde_json::to_vec(&seen).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(written, file);
        }
    }
}

fn read(zerod: &Zerod) -> HashMap<String, i64> {
    let file = zerod.daemon.home().join(FILE);
    std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// What the `devices` answer says of a device: `state`, and `via` while online, `lastSeen` once ever seen.
pub fn of(zerod: &Zerod, key: &str) -> Value {
    let states = &zerod.integrations.tunnel.states;
    let via =
        states.live.lock().unwrap().get(key).map(|links| if links.iter().any(|(_, via)| *via == "direct") { "direct" } else { "relay" });
    let last = states.seen.lock().unwrap().get_or_insert_with(|| read(zerod)).get(key).copied();
    let mut state = json!({"state": if via.is_some() { "online" } else { "offline" }});
    if let Some(via) = via {
        state["via"] = json!(via)
    }
    if let Some(last) = last {
        state["lastSeen"] = json!(last)
    }
    state
}
