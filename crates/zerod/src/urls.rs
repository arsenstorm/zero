//! Task URLs: each machine of the user's a character, each task a code, the two one token (a task's `short`, as `mk7m2`)
//! that finds the task on any linked machine. The page's address is `/<workspace>/<short>/<name>`; the words are the
//! page's own, and only the short is read back.
//!
//! A machine's character is claimed in the shared state (shared.rs), under the machine's own key, so no two writes
//! race on one key. Two machines that claim one character before they are linked (two networks joining, two first
//! starts at once) both keep their claim until they hear of each other; then every machine reads the same winner, the
//! earlier claim by its clock (then the lower machine id), and the other takes the next free one, keeping the one it
//! lost in `was`, for the others to route to it. The shorts its tasks had then stay theirs (codes.json's aliases), and
//! a task made later has none under it. A character is never taken while another machine holds it or had
//! it, so a removed machine's stays its own.
//!
//! A task's code is given once, here, and kept in codes.json with every code this machine gave (archived and moved
//! tasks' too), so no task gets another's. A task moved here (moving.rs) keeps the shorts it had as aliases.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::server::Zerod;

/// A short's letters: no 0, 1, i, l or o, which read as each other.
pub const ALPHABET: &str = "23456789abcdefghjkmnpqrstuvwxyz";
const CODE: usize = 4;
/// Each machine's claim in the shared state: `machineChar/<its short id>`, `{"char": "m", "was": ["k"]}`.
const KEY: &str = "machineChar/";

#[derive(Serialize, Deserialize, Default)]
struct File {
    /// This machine's character as last claimed.
    #[serde(default)]
    char: Option<char>,
    /// Each task's code, by its id: never removed.
    #[serde(default)]
    codes: BTreeMap<String, String>,
    /// The shorts tasks here had before, by short: as they had them on a machine they moved from, and under this
    /// machine's earlier characters (only codes given before each change: a later one never had that short).
    #[serde(default)]
    aliases: BTreeMap<String, String>,
}

pub struct Codes {
    path: PathBuf,
    file: Mutex<File>,
}

impl Codes {
    pub fn open(home: &Path) -> Codes {
        let path = home.join("codes.json");
        let file = std::fs::read(&path).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        Codes { path, file: Mutex::new(file) }
    }

    /// Each task's short and aliases, a code given to each that has none (kept once for all of them).
    pub fn urls(&self, ids: &[String]) -> Vec<(Option<String>, Vec<String>)> {
        let mut file = self.file.lock().unwrap();
        let mut given = false;
        let urls = ids
            .iter()
            .map(|id| {
                let code = match file.codes.get(id) {
                    Some(code) => code.clone(),
                    None => {
                        given = true;
                        let code = fresh(&file.codes);
                        file.codes.insert(id.clone(), code.clone());
                        code
                    }
                };
                let earlier = file.aliases.iter().filter(|(_, of)| *of == id).map(|(short, _)| short.clone()).collect();
                (file.char.map(|c| format!("{c}{code}")), earlier)
            })
            .collect();
        if given {
            self.keep(&file);
        }
        urls
    }

    /// The task here `short` names: by its code under this machine's character, or a short it had before.
    pub fn find(&self, short: &str) -> Option<String> {
        let file = self.file.lock().unwrap();
        let mut chars = short.chars();
        let first = chars.next()?;
        let code = chars.as_str();
        let ours = file.char == Some(first);
        let by_code = ours.then(|| file.codes.iter().find(|(_, c)| *c == code).map(|(id, _)| id.clone())).flatten();
        by_code.or_else(|| file.aliases.get(short).cloned())
    }

    /// The shorts a task moved here had, kept as its own.
    pub fn alias(&self, shorts: &[String], id: &str) {
        let mut file = self.file.lock().unwrap();
        for short in shorts {
            file.aliases.insert(short.clone(), id.to_string());
        }
        self.keep(&file);
    }

    /// This machine's character: whether it changed. Its tasks' shorts under the one before are kept as theirs.
    fn set_char(&self, char: char) -> bool {
        let mut file = self.file.lock().unwrap();
        match file.char.replace(char) {
            Some(same) if same == char => return false,
            Some(old) => {
                let earlier: Vec<(String, String)> = file.codes.iter().map(|(id, code)| (format!("{old}{code}"), id.clone())).collect();
                file.aliases.extend(earlier);
            }
            None => {}
        }
        self.keep(&file);
        true
    }

    fn char(&self) -> Option<char> {
        self.file.lock().unwrap().char
    }

    // ponytail: a failed write loses codes given since the last one; they're given again, maybe others, at the next read.
    fn keep(&self, file: &File) {
        let next = self.path.with_extension("json.next");
        if std::fs::write(&next, serde_json::to_vec(file).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&next, &self.path);
        }
    }
}

/// A code none of `codes` is.
fn fresh(codes: &BTreeMap<String, String>) -> String {
    let taken: HashSet<&String> = codes.values().collect();
    let letters: Vec<char> = ALPHABET.chars().collect();
    loop {
        let code: String = crate::noise::random::<CODE>().iter().map(|b| letters[*b as usize % letters.len()]).collect();
        if !taken.contains(&code) {
            return code;
        }
    }
}

struct Claim {
    machine: String,
    char: char,
    was: Vec<char>,
    clock: (u64, u32),
}

fn claims(zerod: &Zerod) -> Vec<Claim> {
    let chars = |v: &Value| -> Vec<char> { v.as_array().into_iter().flatten().filter_map(|c| c.as_str()?.chars().next()).collect() };
    zerod
        .daemon
        .shared
        .under(KEY)
        .into_iter()
        .filter_map(|(key, value, clock)| {
            let machine = key.strip_prefix(KEY)?.to_string();
            Some(Claim { machine, char: value["char"].as_str()?.chars().next()?, was: chars(&value["was"]), clock })
        })
        .collect()
}

/// Whether `claim` holds its character: no earlier claim of it by another machine.
fn holds(claim: &Claim, all: &[Claim]) -> bool {
    !all.iter().any(|o| o.machine != claim.machine && o.char == claim.char && (o.clock, &o.machine) < (claim.clock, &claim.machine))
}

/// This machine's character, claimed if it has none or lost it, and its tasks given their shorts again when it
/// changed. Once its tunnel keys are made: its id is theirs.
pub fn claim(zerod: &Zerod) {
    let Some(me) = crate::shared::here(zerod) else { return };
    let all = claims(zerod);
    let mine = all.iter().find(|c| c.machine == me);
    let char = match mine {
        Some(mine) if holds(mine, &all) => mine.char,
        _ => {
            let taken: HashSet<char> =
                all.iter().filter(|c| c.machine != me).flat_map(|c| std::iter::once(c.char).chain(c.was.iter().copied())).collect();
            let name = zerod.integrations.tunnel.keys().map(|k| k.mac).filter(|n| !n.is_empty()).unwrap_or_else(crate::tunnel::mac_name);
            let name = name.to_lowercase();
            let named = zerod.daemon.codes.char().into_iter().chain(name.chars()).chain(ALPHABET.chars());
            // ponytail: with every character taken (31 machines), it has none: its tasks keep their /t/ addresses.
            let Some(char) = named.filter(|c| ALPHABET.contains(*c)).find(|c| !taken.contains(c)) else { return };
            let mut was = mine.map(|m| m.was.clone()).unwrap_or_default();
            was.extend(mine.map(|m| m.char).filter(|lost| *lost != char && !was.contains(lost)));
            let _ = zerod.daemon.shared.write(&format!("{KEY}{me}"), Some(json!({"char": char.to_string(), "was": was})));
            char
        }
    };
    if zerod.daemon.codes.set_char(char) {
        zerod.daemon.stamp_all();
    }
}

/// The task `short` names, on this machine or a linked one: its id as this machine names it (`<id>@<machine>` for
/// another's), and its short now. Its own first, then the linked machines' rows (theirs, and those moved to them), then
/// the machine holding that character, asked (its archived tasks aren't mirrored here).
pub async fn locate(zerod: &Zerod, short: &str) -> Result<Value, String> {
    let short = short.trim().to_lowercase();
    let missing = || format!("No task {short}");
    if short.chars().count() != CODE + 1 || !short.chars().all(|c| ALPHABET.contains(c)) {
        return Err(missing());
    }
    if let Some(id) = zerod.daemon.codes.find(&short) {
        if let Some(moved) = crate::moving::moved_to(zerod, &id) {
            let device = crate::federation::short(moved["device"].as_str().unwrap_or_default());
            return Ok(json!({"id": format!("{}@{device}", moved["session"].as_str().unwrap_or_default())}));
        }
        let now = zerod.daemon.codes.urls(std::slice::from_ref(&id)).remove(0).0;
        return Ok(json!({"id": id, "short": now}));
    }
    let rows = crate::federation::list(zerod);
    let named = |row: &&Value| row["short"] == short.as_str() || row["aliases"].as_array().is_some_and(|a| a.contains(&json!(short)));
    if let Some(row) = rows.iter().find(named) {
        return Ok(json!({"id": row["id"], "short": row["short"]}));
    }
    let first = short.chars().next();
    let me = crate::shared::here(zerod);
    let all: Vec<Claim> = claims(zerod).into_iter().filter(|c| Some(&c.machine) != me.as_ref()).collect();
    let holder = all.iter().find(|c| Some(c.char) == first).or_else(|| all.iter().find(|c| c.was.iter().any(|w| Some(*w) == first)));
    let Some(device) = holder.map(|c| c.machine.clone()) else { return Err(missing()) };
    if !crate::federation::online(zerod).iter().any(|(d, _)| *d == device) {
        return Err(missing());
    }
    // An older build there answers "Unknown op": not found, as nothing there has a short.
    let found = crate::federation::ask_within(zerod, &device, json!({"op": "locate", "short": short}), std::time::Duration::from_secs(5))
        .await
        .map_err(|_| missing())?;
    let id = found["id"].as_str().ok_or_else(missing)?;
    let id = match id.split_once('@') {
        Some((id, at)) if Some(at) == me.as_deref() => id.to_string(),
        Some(_) => id.to_string(),
        None => format!("{id}@{device}"),
    };
    Ok(json!({"id": id, "short": found["short"]}))
}
