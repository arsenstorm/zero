//! The user's own agent files on every machine (the lead, 2026-12-12): Claude Code's CLAUDE.md, skills, agents and
//! commands, Codex's AGENTS.md and prompts, ~/.agents/skills, OpenCode's AGENTS.md, agents and commands. Each file is
//! `agentfile/<its path under the home>` in the shared state (shared.rs), its hash and whether it runs, or `link` for a
//! link into another of these folders (kept a link, never a second copy); its contents go over the link it came on
//! (`peerAgentFile`), never in shared.json, which is written whole on each change. Read through links. Written where
//! the machine has no file, or over one it has only as it last took it: never its own edit, never through a link of
//! its own, never the trash. Account folders link the user's (signins.rs `share`), so tasks read them there.
//! Claude Code's settings.json goes key by key (`claudesetting/<key>`), its portable keys alone, merged into each
//! machine's own file: its hooks and status line run that machine's programs.
// ponytail: no deletes go across; a file deleted on one machine stays on the others (the user deletes it there).

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::server::Zerod;

const KEY: &str = "agentfile/";
/// Under the user's home: what the CLIs read as the user's own instructions, skills, agents and commands.
const ROOTS: [&str; 12] = [
    ".claude/CLAUDE.md",
    ".claude/skills",
    ".claude/agents",
    ".claude/commands",
    ".codex/AGENTS.md",
    ".codex/prompts",
    ".agents/skills",
    ".config/opencode/AGENTS.md",
    ".config/opencode/agent",
    ".config/opencode/agents",
    ".config/opencode/command",
    ".config/opencode/commands",
];
const SETTING: &str = "claudesetting/";
/// Claude Code's settings that mean the same on every machine (the lead, 2026-12-12).
const PORTABLE: [&str; 8] =
    ["attribution", "model", "modelSettings", "permissions", "enabledPlugins", "extraKnownMarketplaces", "autoMode", "theme"];
const SETTINGS: &str = ".claude/settings.json";
const SKIPPED: [&str; 3] = [".trash", ".git", ".DS_Store"];
/// What `put` writes before it moves it over the file: one left by a stop isn't the user's.
const NEXT: &str = ".zero-next";
/// A file larger isn't shared: none of the user's is near it.
const MOST: u64 = 4 << 20;
/// How deep a folder goes, through links: a link back up stops here.
const DEEPEST: usize = 12;

/// What this machine last saw of each file, by path: unchanged files aren't read again, and `synced` tells a file
/// as Zero wrote it here from another machine (written over by a newer one) from one of the user's own here (kept).
#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Seen {
    len: u64,
    modified: u128,
    hash: String,
    synced: bool,
}

/// The same for each of Claude Code's portable settings: its value as last seen here.
#[derive(Serialize, Deserialize, Clone)]
struct SeenSetting {
    value: Value,
    synced: bool,
}

/// One sync at a time per zerod home: two (a scan and a take's fetch) would each read the other's half-written index.
type Running = std::sync::Mutex<BTreeMap<PathBuf, std::sync::Arc<tokio::sync::Mutex<()>>>>;
static RUNNING: Running = std::sync::Mutex::new(BTreeMap::new());

/// Scans the user's files into the shared state, then fetches what's newer from the linked machines: as a link comes
/// up, after a take, and every minute (`every_minute`).
pub async fn sync(zerod: &Zerod) {
    let (home, index) = (zerod.daemon.user_home(), index_file(zerod));
    // Zero's own folder is in the user's home (~/.zero): a zerod whose isn't (a test's on the system's temporary
    // folder, Zero Dev's) never reads or writes the home it'd otherwise take for the user's.
    if !zerod.daemon.home().starts_with(&home) {
        return;
    }
    let running = RUNNING.lock().unwrap().entry(zerod.daemon.home().to_path_buf()).or_default().clone();
    let _running = running.lock().await;
    let shared = zerod.daemon.shared.clone();
    let settings = zerod.daemon.home().join("agent-settings.json");
    let scanned = {
        let (shared, home, index, settings) = (shared.clone(), home.clone(), index.clone(), settings.clone());
        tokio::task::spawn_blocking(move || {
            scan(&shared, &home, &index);
            scan_settings(&shared, &home, &settings);
        })
        .await
    };
    if scanned.is_err() {
        return;
    }
    fetch(zerod, &home, &index).await;
    let _ = tokio::task::spawn_blocking(move || take_settings(&shared, &home, &settings)).await;
}

/// While a link is up: a change made with none goes as the next link comes up (shared.rs `ready`).
pub async fn every_minute(zerod: Zerod) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        if !zerod.integrations.tunnel.links.lock().unwrap().is_empty() {
            sync(&zerod).await;
        }
    }
}

fn index_file(zerod: &Zerod) -> PathBuf {
    zerod.daemon.home().join("agent-files.json")
}

fn load(index: &Path) -> BTreeMap<String, Seen> {
    std::fs::read(index).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()
}

fn keep(index: &Path, seen: &BTreeMap<String, Seen>) {
    let next = index.with_extension("json.next");
    if serde_json::to_vec(seen).ok().and_then(|data| std::fs::write(&next, data).ok()).is_some() {
        let _ = std::fs::rename(&next, index);
    }
}

fn modified(meta: &std::fs::Metadata) -> u128 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos())
}

fn hash(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn runs(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

/// A path under the home one of the roots holds, with no way out of it and nothing skipped on the way.
fn allowed(rel: &str) -> bool {
    let path = Path::new(rel);
    path.components().all(|c| matches!(c, Component::Normal(n) if !skipped(&n.to_string_lossy())))
        && ROOTS.iter().any(|root| path.starts_with(root))
}

fn skipped(name: &str) -> bool {
    SKIPPED.contains(&name) || name.ends_with(NEXT)
}

/// The roots that are folders (or files) here, not links themselves, each with where it really is.
fn real_roots(home: &Path) -> Vec<(&'static str, PathBuf)> {
    let real = |r: &str| std::fs::symlink_metadata(home.join(r)).is_ok_and(|m| !m.file_type().is_symlink());
    ROOTS.into_iter().filter(|r| real(r)).filter_map(|r| Some((r, home.join(r).canonicalize().ok()?))).collect()
}

/// Where a link may lead for what it points to to be shared: into the home, never a hidden folder of it but the roots
/// (a link a task planted under a root never takes ~/.ssh or Zero's own ~/.zero to the other machines).
fn safe(home: &Path, roots: &[(&str, PathBuf)], target: &Path) -> bool {
    let Ok(home) = home.canonicalize() else { return false };
    let hidden = target
        .strip_prefix(&home)
        .ok()
        .and_then(|under| under.components().next())
        .map(|first| first.as_os_str().to_string_lossy().starts_with('.'));
    match hidden {
        None => false,
        Some(hidden) => !hidden || roots.iter().any(|(_, root)| target.starts_with(root)),
    }
}

/// The files under the roots as this machine has them: each path with its entry (`hash` and `runs`, or `link`).
fn walk(home: &Path) -> Vec<(String, PathBuf, Option<String>)> {
    // The roots a link can point into.
    let roots = real_roots(home);
    let mut found = vec![];
    for root in ROOTS {
        visit(home, &roots, root.to_string(), 0, &mut found);
    }
    found
}

/// `rel` and below: a file as (path, its place, None), a link into another root as (path, its place, its target).
fn visit(home: &Path, roots: &[(&str, PathBuf)], rel: String, depth: usize, found: &mut Vec<(String, PathBuf, Option<String>)>) {
    let path = home.join(&rel);
    let Ok(link) = std::fs::symlink_metadata(&path) else { return };
    if link.file_type().is_symlink() && !path.canonicalize().is_ok_and(|target| safe(home, roots, &target)) {
        return;
    }
    if link.file_type().is_symlink()
        && let Ok(target) = path.canonicalize()
        && let Some((under, root)) = roots.iter().find(|(_, root)| target.starts_with(root))
    {
        let inside = target.strip_prefix(root).unwrap_or(Path::new(""));
        let to = Path::new(under).join(inside).to_string_lossy().into_owned();
        if allowed(&to) {
            found.push((rel, path, Some(to)));
        }
        return;
    }
    let Ok(meta) = std::fs::metadata(&path) else { return };
    if meta.is_file() {
        found.push((rel, path, None));
    } else if meta.is_dir() && depth < DEEPEST {
        for entry in std::fs::read_dir(&path).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !skipped(&name) {
                visit(home, roots, format!("{rel}/{name}"), depth + 1, found);
            }
        }
    }
}

/// Each file the shared state doesn't have as this machine does written into it: one it never had, or one edited here
/// since it last matched. One this machine had its own of before it ever took the state's (the first sync) stays its own.
fn scan(shared: &crate::shared::Shared, home: &Path, index: &Path) {
    let mut seen = load(index);
    let mut writes = vec![];
    for (rel, path, link) in walk(home) {
        let key = format!("{KEY}{rel}");
        let theirs = shared.get(&key);
        if let Some(to) = link {
            if theirs.is_none() {
                writes.push((key, Some(json!({"link": to}))));
            }
            continue;
        }
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        if meta.len() > MOST {
            continue;
        }
        let before = seen.get(&rel).cloned();
        let changed = before.as_ref().is_none_or(|s| s.len != meta.len() || s.modified != modified(&meta));
        let hash = match before.as_ref().filter(|_| !changed) {
            Some(s) => s.hash.clone(),
            None => match std::fs::read(&path) {
                Ok(data) => self::hash(&data),
                Err(_) => continue,
            },
        };
        let same = theirs.as_ref().is_some_and(|t| t["hash"] == hash);
        // Never had, or edited here since it was seen: this machine's change, shared with the one it replaces here
        // (`base`): a machine that has that one takes it; one with its own file of that name keeps its own.
        if !same && (theirs.is_none() || (changed && before.is_some())) {
            let base = before.as_ref().map_or(Value::Null, |s| json!(s.hash));
            writes.push((key, Some(json!({"hash": hash, "runs": runs(&meta), "base": base}))));
        }
        let synced = before.as_ref().is_some_and(|s| s.synced && !changed);
        seen.insert(rel, Seen { len: meta.len(), modified: modified(&meta), hash, synced });
    }
    let _ = shared.write_all(writes);
    keep(index, &seen);
}

/// Each entry this machine should write, fetched from a linked machine that has it, and written.
async fn fetch(zerod: &Zerod, home: &Path, index: &Path) {
    let mut seen = load(index);
    let mut linked: Vec<String> = zerod.integrations.tunnel.links.lock().unwrap().keys().cloned().collect();
    let mut wrote = false;
    for (key, entry, _) in zerod.daemon.shared.under(KEY) {
        let rel = key[KEY.len()..].to_string();
        if !allowed(&rel) || through_link(home, &rel) {
            continue;
        }
        let path = home.join(&rel);
        let local = std::fs::symlink_metadata(&path);
        if let Some(to) = entry["link"].as_str() {
            if local.is_err() && allowed(to) && !seen.contains_key(&rel) {
                let _ = std::fs::create_dir_all(path.parent().unwrap_or(home));
                let _ = std::os::unix::fs::symlink(home.join(to), &path);
            }
            continue;
        }
        let Some(hash) = entry["hash"].as_str() else { continue };
        let writable = match (&local, seen.get(&rel)) {
            // Deleted here: stays deleted.
            (Err(_), Some(_)) => false,
            (Err(_), None) => true,
            (Ok(meta), _) if !meta.is_file() => false,
            (Ok(meta), before) => {
                let unchanged = before.filter(|s| s.len == meta.len() && s.modified == modified(meta));
                let now = match unchanged {
                    Some(s) => Some(s.hash.clone()),
                    None => std::fs::read(&path).ok().map(|data| self::hash(&data)),
                };
                // As Zero wrote it, or the very one the newer replaced.
                now.as_deref() != Some(hash) && (unchanged.is_some_and(|s| s.synced) || now.as_deref() == entry["base"].as_str())
            }
        };
        if !writable {
            continue;
        }
        let Some(data) = ask(zerod, &mut linked, &rel, hash).await else { continue };
        if put(&path, &data, entry["runs"] == true).is_ok()
            && let Ok(meta) = std::fs::metadata(&path)
        {
            seen.insert(rel, Seen { len: meta.len(), modified: modified(&meta), hash: hash.to_string(), synced: true });
            wrote = true;
        }
    }
    if wrote {
        keep(index, &seen);
    }
}

/// Whether a folder on the way to `rel` (below the home) is a link here: what's written goes nowhere of the user's.
fn through_link(home: &Path, rel: &str) -> bool {
    let mut at = home.to_path_buf();
    let parts: Vec<_> = Path::new(rel).components().collect();
    parts[..parts.len().saturating_sub(1)].iter().any(|part| {
        at.push(part);
        std::fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink())
    })
}

/// The file `rel` as `hash`, from the first linked machine that has it. One that doesn't answer is asked nothing more
/// this pass: thousands of files don't each wait it out.
async fn ask(zerod: &Zerod, linked: &mut Vec<String>, rel: &str, hash: &str) -> Option<Vec<u8>> {
    for key in linked.clone() {
        let args = json!({"path": rel, "hash": hash});
        let wait = std::time::Duration::from_secs(30);
        let answer = match crate::federation::ask_peer(zerod, &key, "peerAgentFile", args, wait).await {
            Ok(answer) => answer,
            Err(why) if why.contains("didn't answer") || why.contains("offline") || why.contains("isn't paired") => {
                linked.retain(|k| *k != key);
                continue;
            }
            Err(_) => continue,
        };
        let data = answer["data"].as_str().and_then(crate::images::unbase64);
        if let Some(data) = data.filter(|d| self::hash(d) == hash) {
            return Some(data);
        }
    }
    None
}

/// Written beside it and moved over it, its parents made, running if it ran.
fn put(path: &Path, data: &[u8], runs: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("/")))?;
    let next = path.with_file_name(format!(".{}.zero-next", path.file_name().unwrap_or_default().to_string_lossy()));
    std::fs::write(&next, data)?;
    std::fs::set_permissions(&next, std::fs::Permissions::from_mode(if runs { 0o755 } else { 0o644 }))?;
    std::fs::rename(&next, path)
}

/// Claude Code's settings file here, as its keys: none when it's there and isn't JSON (left as it is).
fn settings_here(home: &Path) -> Option<serde_json::Map<String, Value>> {
    match std::fs::read(home.join(SETTINGS)) {
        Ok(data) => serde_json::from_slice(&data).ok(),
        Err(_) => Some(Default::default()),
    }
}

/// Each portable setting written into the shared state as files are (`scan`): never had, or changed here since.
fn scan_settings(shared: &crate::shared::Shared, home: &Path, index: &Path) {
    let Some(here) = settings_here(home) else { return };
    let mut seen: BTreeMap<String, SeenSetting> =
        std::fs::read(index).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    let mut writes = vec![];
    for name in PORTABLE {
        let Some(value) = here.get(name) else { continue };
        let key = format!("{SETTING}{name}");
        let theirs = shared.get(&key);
        let before = seen.get(name).cloned();
        let changed = before.as_ref().is_none_or(|s| s.value != *value);
        let same = theirs.as_ref().is_some_and(|t| t["value"] == *value);
        if !same && (theirs.is_none() || (changed && before.is_some())) {
            let base = before.as_ref().map_or(Value::Null, |s| s.value.clone());
            writes.push((key, Some(json!({"value": value, "base": base}))));
        }
        let synced = before.is_some_and(|s| s.synced && !changed);
        seen.insert(name.to_string(), SeenSetting { value: value.clone(), synced });
    }
    let _ = shared.write_all(writes);
    if let Ok(data) = serde_json::to_vec(&seen) {
        let _ = std::fs::write(index, data);
    }
}

/// The shared portable settings merged into this machine's own file, by the rule files go by (`fetch`): written where
/// it has none of that key, or over one as it last took it, or the very one the newer replaced. The rest of its file
/// stays; never through a link of its own.
fn take_settings(shared: &crate::shared::Shared, home: &Path, index: &Path) {
    let path = home.join(SETTINGS);
    if through_link(home, SETTINGS) || std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    let Some(mut here) = settings_here(home) else { return };
    let mut seen: BTreeMap<String, SeenSetting> =
        std::fs::read(index).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    let mut changed = false;
    for (key, entry, _) in shared.under(SETTING) {
        let name = &key[SETTING.len()..];
        if !PORTABLE.contains(&name) {
            continue;
        }
        let theirs = &entry["value"];
        let writable = match (here.get(name), seen.get(name)) {
            (None, Some(_)) => false,
            (None, None) => true,
            (Some(now), before) => now != theirs && (before.is_some_and(|s| s.synced && s.value == *now) || entry["base"] == *now),
        };
        if writable {
            here.insert(name.to_string(), theirs.clone());
            seen.insert(name.to_string(), SeenSetting { value: theirs.clone(), synced: true });
            changed = true;
        }
    }
    if changed && let Ok(data) = serde_json::to_vec_pretty(&here) {
        let next = path.with_file_name(format!("settings.json{NEXT}"));
        let _ = std::fs::create_dir_all(path.parent().unwrap_or(home));
        if std::fs::write(&next, data).and_then(|_| std::fs::rename(&next, &path)).is_ok()
            && let Ok(data) = serde_json::to_vec(&seen)
        {
            let _ = std::fs::write(index, data);
        }
    }
}

/// `peerAgentFile`: one of the user's agent files, read through links, for a linked machine fetching `hash` of it.
pub fn give(zerod: &Zerod, args: &Value) -> Result<Value, String> {
    let rel = args["path"].as_str().filter(|rel| allowed(rel)).ok_or("Not an agent file")?;
    let home = zerod.daemon.user_home();
    let path = home.join(rel);
    if !path.canonicalize().is_ok_and(|real| safe(&home, &real_roots(&home), &real)) {
        return Err("Not an agent file".into());
    }
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MOST {
        return Err("Not an agent file".into());
    }
    let data = std::fs::read(&path).map_err(|e| e.to_string())?;
    if args["hash"].as_str() != Some(hash(&data).as_str()) {
        return Err("Changed since".into());
    }
    Ok(json!({"data": crate::images::base64(&data)}))
}
