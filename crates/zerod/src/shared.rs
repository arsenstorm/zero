//! One state across the user's machines (build-dev/web/brief-shared-state.md): what every paired machine shares, kept
//! key by key in shared.json in zerod's home. The last writer wins per key, by a hybrid logical clock and then by the
//! writer's id; a delete is an entry with no value, kept so it stays deleted. Two paired machines give each other the
//! state over their link (`peerState`, tunnel.rs), each taking what is newer: machines holding the same entries
//! read the same, whatever order they came in. A link gives the whole of it once as it comes up, then only what changed
//! since (`batches`), and never back what came over it. The mesh's rules (mesh/config.rs) without its membership log: the
//! link's Noise session proves the peer, and every paired machine is trusted alike (the user, 2026-12-05).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::server::Zerod;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    /// None: deleted.
    pub value: Option<Value>,
    /// Milliseconds, and a count for writes within one: the hybrid logical clock.
    pub wall: u64,
    pub count: u32,
    /// The writing machine's id (`File::me`), for two equal clocks.
    pub by: String,
    /// When it changed here, in this run's count (`Shared::seq`): what a link gave already, it doesn't give again.
    #[serde(skip)]
    seq: u64,
    /// The linked machine it came from, which has it: none for one written here.
    #[serde(skip)]
    from: Option<String>,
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
    /// The last change's seq, bumped on each change from here or taken: the links give what changed since.
    changed: tokio::sync::watch::Sender<u64>,
    /// About how many bytes a part of `batches` holds: 4 MB, well inside one sealed message (noise.rs); less in tests.
    part: std::sync::atomic::AtomicUsize,
}

impl Shared {
    pub fn open(home: &Path) -> Shared {
        let path = home.join("shared.json");
        let mut file: File = std::fs::read(&path).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        if file.me.is_empty() {
            file.me = crate::noise::random::<8>().iter().map(|b| format!("{b:02x}")).collect();
        }
        let clock = file.entries.values().map(|e| (e.wall, e.count)).max().unwrap_or_default();
        file.entries.values_mut().for_each(|e| e.seq = 1);
        let part = (4 << 20).into();
        Shared { path, file: Mutex::new(file), clock: Mutex::new(clock), changed: tokio::sync::watch::channel(1).0, part }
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

    /// Whether the key's last write was another machine's.
    pub fn written_elsewhere(&self, key: &str) -> bool {
        let file = self.file.lock().unwrap();
        file.entries.get(key).is_some_and(|e| e.by != file.me)
    }

    /// The live keys under `prefix`, with their values and when they were written.
    pub fn under(&self, prefix: &str) -> Vec<(String, Value, (u64, u32))> {
        let file = self.file.lock().unwrap();
        let live = file.entries.range(prefix.to_string()..).take_while(|(k, _)| k.starts_with(prefix));
        live.filter_map(|(k, e)| Some((k.clone(), e.value.clone()?, (e.wall, e.count)))).collect()
    }

    /// Writes a key here (None deletes it), at the clock now. Nothing when it already holds that.
    pub fn write(&self, key: &str, value: Option<Value>) -> Result<(), String> {
        self.write_all(vec![(key.to_string(), value)])
    }

    /// Writes several, the file kept once: a first scan of many files (agent_files.rs) rewrites it once, not per file.
    pub fn write_all(&self, writes: Vec<(String, Option<Value>)>) -> Result<(), String> {
        let mut file = self.file.lock().unwrap();
        let seq = *self.changed.borrow() + 1;
        let mut wrote = false;
        for (key, value) in writes {
            if file.entries.get(&key).is_some_and(|e| e.value == value) {
                continue;
            }
            let (wall, count) = self.tick();
            let entry = Entry { value, wall, count, by: file.me.clone(), seq, from: None };
            file.entries.insert(key, entry);
            wrote = true;
        }
        if wrote {
            self.keep(&file)?;
            self.changed.send_replace(seq);
        }
        Ok(())
    }

    /// The entries changed here since `since` (a seq), for the linked machine `to`, none of those it gave: in parts
    /// of about `part` bytes. The seq they reach.
    pub fn batches(&self, since: u64, to: &str) -> (Vec<Value>, u64) {
        let part = self.part.load(std::sync::atomic::Ordering::Relaxed);
        let file = self.file.lock().unwrap();
        let mut parts = vec![serde_json::Map::new()];
        let mut size = 0;
        for (key, entry) in file.entries.iter().filter(|(_, e)| e.seq > since && e.from.as_deref() != Some(to)) {
            let value = json!(entry);
            let length = key.len() + value.to_string().len();
            if size + length > part && size > 0 {
                parts.push(serde_json::Map::new());
                size = 0;
            }
            size += length;
            parts.last_mut().unwrap().insert(key.clone(), value);
        }
        let parts = parts.into_iter().filter(|p| !p.is_empty()).map(Value::Object).collect();
        (parts, *self.changed.borrow())
    }

    /// What the linked machine `from` gave, taken where it wins. The keys that changed.
    pub fn take(&self, given: &Value, from: &str) -> Vec<String> {
        let Ok(given) = serde_json::from_value::<BTreeMap<String, Entry>>(given.clone()) else { return vec![] };
        let mut file = self.file.lock().unwrap();
        let seq = *self.changed.borrow() + 1;
        let mut changed = vec![];
        for (key, mut theirs) in given {
            if file.entries.get(&key).is_none_or(|ours| theirs.beats(ours)) {
                let mut clock = self.clock.lock().unwrap();
                *clock = (*clock).max((theirs.wall, theirs.count));
                (theirs.seq, theirs.from) = (seq, Some(from.to_string()));
                file.entries.insert(key.clone(), theirs);
                changed.push(key);
            }
        }
        // ponytail: an unsaved take is lost here until the machine that gave it gives it again (its next link).
        if !changed.is_empty() && self.keep(&file).is_ok() {
            self.changed.send_replace(seq);
        }
        changed
    }

    /// Parts of about `bytes` (a test's, so a few small pads make several).
    pub fn set_part(&self, bytes: usize) {
        self.part.store(bytes, std::sync::atomic::Ordering::Relaxed)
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
        // MCP servers' values are in it: the owner's alone, as mcp-servers.json.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&next, &self.path).map_err(|e| e.to_string())
    }
}

/// This machine's short id as the others suffix its tasks' ids (federation.rs `short_of`): none before its tunnel keys.
pub fn here(zerod: &Zerod) -> Option<String> {
    zerod.integrations.tunnel.keys()?.key().map(|key| crate::federation::short_of(&key.public()))
}

/// As a link comes up: what this machine's own files have that the state never had (an older build's, the first sync's
/// whole union) written into it. A file edited by hand under a key the state has is never shared.
// ponytail: hand edits stay on their machine until Zero writes that key again; compare files to the state if it matters.
pub fn ready(zerod: &Zerod) {
    zerod.integrations.share_into(zerod.daemon.shared.clone());
    zerod.daemon.workspaces.import(here(zerod).as_deref());
    import_folder(&zerod.daemon.shared, LOOP, zerod.loops.root());
    let missing = missing_files(&zerod.daemon.shared, LOOP, zerod.loops.root());
    if project_folder(
        &zerod.daemon.shared,
        LOOP,
        &missing.iter().map(String::as_str).collect::<Vec<_>>(),
        zerod.loops.root(),
        crate::loops::named,
    ) {
        let _ = zerod.notices.send("loops");
    }
    project_settings(zerod, &missing_settings(zerod));
    share_settings(zerod, false);
    for id in zerod.pads.ids() {
        if !zerod.daemon.shared.knows(&format!("{PAD}{id}")) {
            pad_written(zerod, &id);
        }
    }
    for id in zerod.later.ids() {
        if !zerod.daemon.shared.knows(&format!("{LATER}{id}")) {
            later_written(zerod, &id);
        }
    }
    zerod.daemon.mcp_servers.import();
    import_claude_servers(zerod);
    let keys: Vec<String> = zerod.daemon.shared.under(CLAUDE_MCP).into_iter().map(|(k, _, _)| k).collect();
    give_claude_servers(zerod, &keys);
    let zerod = zerod.clone();
    tokio::spawn(async move { crate::agent_files::sync(&zerod).await });
}

/// Claude Code's own MCP servers, the user's (~/.claude.json `mcpServers`): `claude-mcp/<name>`, its entry as Claude
/// Code has it. They stay Claude Code's, not Zero's (the sign-in an HTTP one has is Claude Code's, kept on this machine
/// alone): given to every Claude account folder of Zero's on the others that has none of that name. A project's stay
/// that project's.
const CLAUDE_MCP: &str = "claude-mcp/";

/// Each of the user's Claude Code servers the shared state never had, written into it.
// ponytail: a server's later change or removal in ~/.claude.json stays on its machine; share edits if the user asks.
fn import_claude_servers(zerod: &Zerod) {
    let config = std::fs::read(zerod.daemon.signins.claude_json()).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok());
    for (name, entry) in config.as_ref().and_then(|c| c["mcpServers"].as_object()).into_iter().flatten() {
        let key = format!("{CLAUDE_MCP}{name}");
        if !zerod.daemon.shared.knows(&key) {
            let _ = zerod.daemon.shared.write(&key, Some(entry.clone()));
        }
    }
}

/// The servers under `keys` written into each of Zero's Claude account folders that lacks them by name.
fn give_claude_servers(zerod: &Zerod, keys: &[String]) {
    let servers = claude_servers(&zerod.daemon.shared, keys);
    if servers.is_empty() {
        return;
    }
    for folder in std::fs::read_dir(zerod.daemon.home().join("claude-homes")).into_iter().flatten().flatten() {
        into_folder(&folder.path(), &servers);
    }
}

/// Every shared Claude Code server written into the Claude folder `folder`, a task's as it starts, where it lacks one by
/// that name.
pub fn give_claude_servers_into(shared: &Shared, folder: &Path) {
    let keys: Vec<String> = shared.under(CLAUDE_MCP).into_iter().map(|(k, _, _)| k).collect();
    into_folder(folder, &claude_servers(shared, &keys));
}

fn claude_servers(shared: &Shared, keys: &[String]) -> Vec<(String, Value)> {
    let server = |k: &String| Some((k.strip_prefix(CLAUDE_MCP)?.to_string(), shared.get(k).filter(Value::is_object)?));
    keys.iter().filter_map(server).collect()
}

/// `servers` written into the `.claude.json` in `folder` where it lacks one by that name: never over one it has, and
/// never into a folder without one (the user's own ~/.claude.json is never a folder here).
// ponytail: a Claude Code running there may write its .claude.json back without them; the next link or task start gives them again.
fn into_folder(folder: &Path, servers: &[(String, Value)]) {
    let file = folder.join(".claude.json");
    let Some(mut config) = std::fs::read(&file).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) else { return };
    if servers.is_empty() || !config.is_object() {
        return;
    }
    if !config["mcpServers"].is_object() {
        config["mcpServers"] = json!({});
    }
    let mut added = false;
    for (name, entry) in servers {
        if config["mcpServers"].get(name).is_none() {
            config["mcpServers"][name] = entry.clone();
            added = true;
        }
    }
    if added {
        let _ = crate::integrations::write_private(&file, &serde_json::to_vec_pretty(&config).unwrap_or_default());
    }
}

/// Every task given the servers as they are now.
fn mcp_changed(zerod: &Zerod) {
    zerod.daemon.push_mcp_everywhere();
    let _ = zerod.notices.send("mcp");
}

/// The linked machine `from`'s state taken, and what changed of it, and only that, projected into this machine's files:
/// a file edited here outside Zero stays as it is until that key changes elsewhere. Whether anything changed.
pub fn take(zerod: &Zerod, given: &Value, from: &str) -> bool {
    let keys = zerod.daemon.shared.take(given, from);
    if keys.iter().any(|k| k.starts_with("machineChar/")) {
        crate::urls::claim(zerod);
    }
    let under = |prefix: &str| -> Vec<&str> { keys.iter().filter_map(|k| k.strip_prefix(prefix)).collect() };
    if keys.iter().any(|k| k.starts_with("workspace")) {
        zerod.daemon.workspaces.project(here(zerod).as_deref());
        let _ = zerod.notices.send("workspaces");
    }
    if !under("mcp/").is_empty() && zerod.daemon.mcp_servers.project() {
        mcp_changed(zerod);
    }
    let claude: Vec<String> = keys.iter().filter(|k| k.starts_with(CLAUDE_MCP)).cloned().collect();
    give_claude_servers(zerod, &claude);
    if project_folder(&zerod.daemon.shared, LOOP, &under(LOOP), zerod.loops.root(), crate::loops::named) {
        let _ = zerod.notices.send("loops");
    }
    project_settings(zerod, &under(SETTING));
    if keys.iter().any(|k| k == SIGNER) {
        apply_signer(&zerod.daemon.shared, &zerod.integrations);
    }
    let adopt = |prefix: &str, adopt: &dyn Fn(&str, Option<&Value>) -> bool| {
        under(prefix).into_iter().fold(false, |changed, id| adopt(id, zerod.daemon.shared.get(&format!("{prefix}{id}")).as_ref()) | changed)
    };
    // Folders after pads: a folder their moves emptied is removed in the same take.
    let pads = adopt(PAD, &|id, value| zerod.pads.adopt(id, value));
    let folders = under(PAD_FOLDER).into_iter().fold(false, |changed, folder| {
        zerod.daemon.shared.get(&format!("{PAD_FOLDER}{folder}")).is_some_and(|v| zerod.pads.adopt_folder(folder, &v)) | changed
    });
    if pads || folders {
        let _ = zerod.notices.send("pads");
    }
    if adopt(LATER, &|id, value| zerod.later.adopt(id, value)) {
        let _ = zerod.notices.send("later");
    }
    zerod.integrations.adopt_setup(&keys);
    if keys.iter().any(|k| {
        k.starts_with("agentfile/")
            || k.starts_with("claudesetting/")
            || k.starts_with("codexsetting/")
            || k.starts_with("opencodesetting/")
            || k.starts_with("plugin")
    }) {
        let zerod = zerod.clone();
        tokio::spawn(async move { crate::agent_files::sync(&zerod).await });
    }
    !keys.is_empty()
}

/// Pads (pads.rs) and Later (later.rs): `pad/<id>`, `later/<id>`, each one's shared form.
const PAD: &str = "pad/";
/// A pads' folder made or removed by name: `padFolder/<path>`, {"made": ms} or {"removed": ms}, the latest winning.
const PAD_FOLDER: &str = "padFolder/";
const LATER: &str = "later/";

/// A pad changed here (written, moved, placed, deleted, restored): shared as it now is.
pub fn pad_written(zerod: &Zerod, id: &str) {
    let _ = zerod.daemon.shared.write(&format!("{PAD}{id}"), zerod.pads.shared_form(id));
}

/// A pads' folder made or removed here, by its clean name. One a pad's move made or emptied goes with the pad alone.
// ponytail: folders left empty before this build aren't shared until made or removed again.
pub fn pad_folder_written(zerod: &Zerod, folder: &str, removed: bool) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let mut value = json!({});
    value[if removed { "removed" } else { "made" }] = json!(now);
    let _ = zerod.daemon.shared.write(&format!("{PAD_FOLDER}{folder}"), Some(value));
}

/// A Later item changed here: shared as it now is.
pub fn later_written(zerod: &Zerod, id: &str) {
    let _ = zerod.daemon.shared.write(&format!("{LATER}{id}"), zerod.later.shared_form(id));
}

/// Settings (server.rs `Settings`), `setting/<name>` each, as settings.json names them. Not shared: `terminal` and
/// `places` (a path, a command this machine runs) and `mesh` (this machine's switches). `git` is: its folders are read
/// under each machine's home (git.rs `expand`), and its signing key stays where it is, signing for the others
/// (`SIGNER`).
const SETTING: &str = "setting/";
const SETTINGS: &[&str] =
    &["takeBack", "ttl", "archiveCompleted", "subagents", "models", "compactWindow", "buildCache", "stuck", "plainAnswers", "git"];

/// The machine with the agents' signing key, which signs their commits for the others (tunnel.rs `peerSign`): its
/// device key, name and the key's public half. Never the key.
pub const SIGNER: &str = "git/signer";

/// This machine said as the signer while its agents commit as Zero's with a key here; taken back when it no longer is.
fn share_signer(zerod: &Zerod) {
    let home = zerod.daemon.home();
    let own = zerod.integrations.tunnel.key().map(|key| crate::images::base64(&key.public()));
    let enabled = crate::server::Settings::load(home).git.is_some_and(|git| git.enabled);
    let public = crate::git::public_key(home).filter(|_| enabled && crate::git::key_path(home).exists());
    let said = zerod.daemon.shared.get(SIGNER);
    match (public, &own) {
        (Some(public), Some(own)) => {
            let signer = json!({"public": public, "device": own, "name": crate::tunnel::mac_name()});
            if said.as_ref() != Some(&signer) {
                let _ = zerod.daemon.shared.write(SIGNER, Some(signer));
            }
        }
        _ if said.is_some_and(|s| own.is_some() && s["device"].as_str() == own.as_deref()) => {
            let _ = zerod.daemon.shared.write(SIGNER, None);
        }
        _ => {}
    }
    apply_signer(&zerod.daemon.shared, &zerod.integrations);
}

/// Agents here sign through the signer (git.rs `set_linked`) when it's another machine.
pub fn apply_signer(shared: &Shared, integrations: &crate::integrations::Integrations) {
    let own = integrations.tunnel.key().map(|key| crate::images::base64(&key.public()));
    let signer = shared.get(SIGNER).filter(|s| s["device"].as_str() != own.as_deref());
    crate::git::set_linked(signer.and_then(|s| s["public"].as_str().map(String::from)));
}

/// This machine's settings written into the shared state: all of them after a change here (`configure`), or only
/// those it never had (`ready`: the first sync's union). One it lacks is never a delete: `configure` can't unset one,
/// so lacking it means its file is behind the state, and a delete would take it from every machine.
pub fn share_settings(zerod: &Zerod, changed: bool) {
    share_signer(zerod);
    let settings = json!(crate::server::Settings::load(zerod.daemon.home()));
    for name in SETTINGS {
        let key = format!("{SETTING}{name}");
        let value = settings.get(*name).filter(|v| !v.is_null()).cloned();
        if value.is_some() && (changed || !zerod.daemon.shared.knows(&key)) {
            let _ = zerod.daemon.shared.write(&key, value);
        }
    }
}

/// The settings the state has that this machine's settings.json lacks: taken by an older build that didn't write
/// them there (`git` before 2026-12-12), and never changed since, so no take writes them.
fn missing_settings(zerod: &Zerod) -> Vec<&'static str> {
    let settings = json!(crate::server::Settings::load(zerod.daemon.home()));
    let lacks = |name: &&str| settings.get(*name).is_none_or(Value::is_null);
    SETTINGS.iter().copied().filter(lacks).filter(|name| zerod.daemon.shared.get(&format!("{SETTING}{name}")).is_some()).collect()
}

/// The settings `names` changed elsewhere made so in settings.json, this machine's own kept, and applied.
fn project_settings(zerod: &Zerod, names: &[&str]) {
    let home = zerod.daemon.home();
    let mut settings = json!(crate::server::Settings::load(home));
    let before = settings.clone();
    for name in names.iter().filter(|n| SETTINGS.contains(n)) {
        match zerod.daemon.shared.get(&format!("{SETTING}{name}")) {
            Some(value) => settings[*name] = value,
            None => {
                if let Some(object) = settings.as_object_mut() {
                    object.remove(*name);
                }
            }
        }
    }
    if settings == before {
        return;
    }
    let Ok(parsed) = serde_json::from_value::<crate::server::Settings>(settings) else { return };
    if std::fs::write(home.join("settings.json"), serde_json::to_vec_pretty(&parsed).unwrap_or_default()).is_ok() {
        parsed.apply(&zerod.inbox);
        if names.contains(&"git") {
            parsed.apply_git(home);
        }
        // Running agents read the window only as they start (configure, server.rs).
        if names.contains(&"compactWindow") {
            let daemon = zerod.daemon.clone();
            tokio::spawn(async move { daemon.compact_window_changed().await });
        }
        let _ = zerod.notices.send("settings");
    }
}

/// Loops (loops.rs): `loop/<name>`, its file's whole text.
const LOOP: &str = "loop/";

/// A loop saved or deleted here: shared as its file now is.
pub fn loop_written(zerod: &Zerod, name: &str) {
    let text = std::fs::read_to_string(zerod.loops.root().join(format!("{name}.md"))).ok();
    let _ = zerod.daemon.shared.write(&format!("{LOOP}{name}"), text.map(Value::String));
}

/// Each `<name>.md` in `dir` the shared state never had, written into it (the first sync's union, an older build's).
fn import_folder(shared: &Shared, prefix: &str, dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".md")) else { continue };
        let key = format!("{prefix}{name}");
        if !shared.knows(&key)
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            let _ = shared.write(&key, Some(Value::String(text)));
        }
    }
}

/// The live keys under `prefix` with no `<name>.md` in `dir`: taken by an older build that never wrote them, and never
/// changed since, so no take writes them. One deleted by hand comes back: the state has it.
fn missing_files(shared: &Shared, prefix: &str, dir: &Path) -> Vec<String> {
    let names = shared.under(prefix).into_iter().filter_map(|(key, _, _)| key.strip_prefix(prefix).map(String::from));
    names.filter(|name| !dir.join(format!("{name}.md")).exists()).collect()
}

/// The files `names` made what the shared state says: each written elsewhere written here, each deleted elsewhere
/// gone. A name `named` refuses is never a file here (no path out of the folder). Whether anything changed.
fn project_folder(shared: &Shared, prefix: &str, names: &[&str], dir: &Path, named: fn(&str) -> bool) -> bool {
    let mut changed = false;
    for name in names.iter().filter(|name| named(name)) {
        let value = shared.get(&format!("{prefix}{name}"));
        let path = dir.join(format!("{name}.md"));
        let now = std::fs::read_to_string(&path).ok();
        match value.as_ref().and_then(Value::as_str) {
            Some(text) if now.as_deref() != Some(text) => {
                let _ = std::fs::create_dir_all(dir);
                changed |= std::fs::write(&path, text).is_ok();
            }
            None if now.is_some() => changed |= std::fs::remove_file(&path).is_ok(),
            _ => {}
        }
    }
    changed
}
