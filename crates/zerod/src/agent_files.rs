//! The user's own agent files on every machine (the lead, 2026-12-12): Claude Code's CLAUDE.md, skills, agents and
//! commands, Codex's AGENTS.md, prompts, skills (not its own `.system`) and rules, ~/.agents/skills, OpenCode's
//! AGENTS.md, agents, commands and skills. Each file is
//! `agentfile/<its path under the home>` in the shared state (shared.rs), its hash and whether it runs, or `link` for a
//! link into another of these folders (kept a link, never a second copy); its contents go over the link it came on
//! (`peerAgentFile`), never in shared.json, which is written whole on each change. Read through links. Written where
//! the machine has no file, or over one it has only as it last took it: never its own edit, never through a link of
//! its own, never the trash. Account folders link the user's (signins.rs `share`), so tasks read them there.
//! Claude Code's settings.json, Codex's config.toml and OpenCode's opencode.json go key by key (`claudesetting/<key>`,
//! `codexsetting/`, `opencodesetting/`), their portable keys alone, merged into each machine's own file: their hooks,
//! commands and paths run that machine's programs.
//! Claude Code's memory of a project (~/.claude/projects/<folder>/memory) goes by the repository, not the path, which
//! differs from machine to machine: `agentfile/memory/<repository>/<file>`, the repository its origin (else its first
//! commit), written into the memory of each folder here that is a clone of it and that Claude Code or a task of Zero's
//! ran in. Claude Code's plugins are installed by Claude Code on each machine (`take_plugins`).
// ponytail: no deletes go across; a file deleted on one machine stays on the others (the user deletes it there).

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::server::Zerod;

const KEY: &str = "agentfile/";
/// Under KEY: a project's memory, by repository.
const MEMORY: &str = "memory/";
/// Under the user's home: what the CLIs read as the user's own instructions, skills, agents and commands.
const ROOTS: [&str; 16] = [
    ".claude/CLAUDE.md",
    ".claude/skills",
    ".claude/agents",
    ".claude/commands",
    ".codex/AGENTS.md",
    ".codex/prompts",
    ".codex/skills",
    ".codex/rules",
    ".agents/skills",
    ".config/opencode/AGENTS.md",
    ".config/opencode/agent",
    ".config/opencode/agents",
    ".config/opencode/command",
    ".config/opencode/commands",
    ".config/opencode/skill",
    ".config/opencode/skills",
];
/// Under the roots but each CLI's own, written by its install: Codex's bundled skills.
const LEFT_OUT: [&str; 1] = [".codex/skills/.system"];
/// A CLI's settings file whose portable keys go key by key (`<prefix><key>`), merged into each machine's own file.
struct SettingsFile {
    prefix: &'static str,
    path: &'static str,
    /// The keys that mean the same on every machine (the lead, 2026-12-12): never a command or a path of one.
    keys: &'static [&'static str],
    /// TOML (Codex's): its top-level one-line keys alone, edited in place, its comments and tables kept.
    toml: bool,
    /// What this machine last saw of them, in zerod's home.
    index: &'static str,
}

const SETTINGS_FILES: [SettingsFile; 3] = [
    SettingsFile {
        prefix: "claudesetting/",
        path: ".claude/settings.json",
        keys: &["attribution", "model", "modelSettings", "permissions", "enabledPlugins", "extraKnownMarketplaces", "autoMode", "theme"],
        toml: false,
        index: "agent-settings.json",
    },
    SettingsFile {
        prefix: "codexsetting/",
        path: ".codex/config.toml",
        keys: &[
            "model",
            "model_reasoning_effort",
            "model_reasoning_summary",
            "model_verbosity",
            "service_tier",
            "approval_policy",
            "sandbox_mode",
        ],
        toml: true,
        index: "agent-settings-codex.json",
    },
    SettingsFile {
        prefix: "opencodesetting/",
        path: ".config/opencode/opencode.json",
        keys: &["model", "small_model", "enabled_providers", "disabled_providers", "theme"],
        toml: false,
        index: "agent-settings-opencode.json",
    },
];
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

/// The same for each of a CLI's portable settings: its value as last seen here.
#[derive(Serialize, Deserialize, Clone)]
struct SeenSetting {
    value: Value,
    synced: bool,
}

/// Each repository with a clone here, by its id (`repository`): the Claude Code project folders of its clones.
type Repos = BTreeMap<String, Vec<PathBuf>>;
/// As the last scan found them, by home: what `give` looks a project's memory up in.
static REPOS: std::sync::Mutex<BTreeMap<PathBuf, Repos>> = std::sync::Mutex::new(BTreeMap::new());

/// One sync at a time per zerod home: two (a scan and a take's fetch) would each read the other's half-written index.
/// With how many syncs have begun: one asked while another waited is done by that one (`sync`).
type Running = std::sync::Mutex<BTreeMap<PathBuf, std::sync::Arc<(tokio::sync::Mutex<()>, std::sync::atomic::AtomicU64)>>>;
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
    // Asked while one waits its turn: that one, begun after this was asked, saw all this would, and this returns once
    // it's done. Every share heard from a linked Mac and every minute asked for a whole walk of the user's files, one
    // after another, a core kept busy (30 Dec 2026).
    let asked = running.1.load(std::sync::atomic::Ordering::SeqCst);
    let _running = running.0.lock().await;
    if running.1.load(std::sync::atomic::Ordering::SeqCst) > asked {
        return;
    }
    running.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let shared = zerod.daemon.shared.clone();
    let own = zerod.daemon.home().to_path_buf();
    let tasks: Vec<String> =
        zerod.daemon.list().into_iter().filter(|c| c.provider == crate::model::Provider::Claude).map(|c| c.cwd).collect();
    let scanned = {
        let (shared, home, index, own) = (shared.clone(), home.clone(), index.clone(), own.clone());
        tokio::task::spawn_blocking(move || {
            let repos = repositories(&home, &tasks);
            REPOS.lock().unwrap().insert(home.clone(), repos.clone());
            scan(&shared, &home, &index, &repos);
            for file in &SETTINGS_FILES {
                scan_settings(&shared, &home, &own.join(file.index), file);
            }
            scan_plugins(&shared, &home);
            repos
        })
        .await
    };
    let Ok(repos) = scanned else { return };
    fetch(zerod, &home, &index, &repos, KEY).await;
    let plugins = zerod.daemon.home().join("agent-plugins.json");
    let failed = tokio::task::spawn_blocking(move || {
        for file in &SETTINGS_FILES {
            take_settings(&shared, &home, &own.join(file.index), file);
        }
        take_plugins(&shared, &home, &plugins)
    })
    .await;
    tell_failed(zerod, failed.unwrap_or_default());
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

/// Before a task starts here in `cwd`, a repository Claude Code hasn't run in here yet: its memory from the shared
/// state first, waited on a few seconds at the most (a longer fetch carries on after the task starts). Nothing to wait
/// for (no link up, no repository, one known here, no memory of it anywhere): no wait.
pub async fn before_start(zerod: &Zerod, cwd: Option<&str>) {
    let (Some(cwd), home) = (cwd, zerod.daemon.user_home()) else { return };
    if !zerod.daemon.home().starts_with(&home) || zerod.integrations.tunnel.links.lock().unwrap().is_empty() {
        return;
    }
    let folder = crate::handoff::claude_folder(&home, cwd);
    let at = PathBuf::from(cwd);
    let Ok(Some(repo)) = tokio::task::spawn_blocking(move || repository(&at)).await else { return };
    if REPOS.lock().unwrap().get(&home).and_then(|repos| repos.get(&repo)).is_some_and(|folders| folders.contains(&folder)) {
        return;
    }
    let only = format!("{KEY}{MEMORY}{repo}/");
    if zerod.daemon.shared.under(&only).is_empty() {
        return;
    }
    let (zerod, index, repos) = (zerod.clone(), index_file(zerod), Repos::from([(repo, vec![folder])]));
    let fetching = tokio::spawn(async move {
        let running = RUNNING.lock().unwrap().entry(zerod.daemon.home().to_path_buf()).or_default().clone();
        let _running = running.0.lock().await;
        fetch(&zerod, &home, &index, &repos, &only).await
    });
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), fetching).await;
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

#[cfg(unix)]
fn runs(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn runs(_: &std::fs::Metadata) -> bool {
    false
}

/// A path under the home one of the roots holds, with no way out of it and nothing skipped on the way.
fn allowed(rel: &str) -> bool {
    let path = Path::new(rel);
    path.components().all(|c| matches!(c, Component::Normal(n) if !skipped(&n.to_string_lossy())))
        && ROOTS.iter().any(|root| path.starts_with(root))
        && !LEFT_OUT.iter().any(|out| path.starts_with(out))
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

/// Each project's memory files here: as `memory/<repository>/<file>`, from each clone's folder. Through no link.
fn memories(repos: &Repos) -> Vec<(String, PathBuf, Option<String>)> {
    fn files(dir: &Path, rel: &str, depth: usize, found: &mut Vec<(String, PathBuf)>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            let under = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if skipped(&name) || kind.is_symlink() {
                continue;
            } else if kind.is_file() {
                found.push((under, entry.path()));
            } else if kind.is_dir() && depth < DEEPEST {
                files(&entry.path(), &under, depth + 1, found);
            }
        }
    }
    let mut found = vec![];
    for (id, folders) in repos {
        for folder in folders {
            let mut here = vec![];
            files(&folder.join("memory"), "", 0, &mut here);
            found.extend(here.into_iter().map(|(rel, path)| (format!("{MEMORY}{id}/{rel}"), path, None)));
        }
    }
    found
}

/// Where the entry `rel` is on this machine: under the home for the user's files, in each clone's memory for a
/// project's. None for a name that leads out.
fn places(home: &Path, repos: &Repos, rel: &str) -> Vec<PathBuf> {
    let Some(memory) = rel.strip_prefix(MEMORY) else {
        return if allowed(rel) { vec![home.join(rel)] } else { vec![] };
    };
    let Some((id, file)) = memory.split_once('/') else { return vec![] };
    let plain = Path::new(file).components().all(|c| matches!(c, Component::Normal(n) if !skipped(&n.to_string_lossy())));
    match repos.get(id) {
        Some(folders) if plain && !file.is_empty() => folders.iter().map(|folder| folder.join("memory").join(file)).collect(),
        _ => vec![],
    }
}

/// A path's name in the index: under the home, as the user's files' entries are.
fn local(home: &Path, path: &Path) -> String {
    path.strip_prefix(home).unwrap_or(path).to_string_lossy().into_owned()
}

/// The repositories with a clone here that Claude Code ran in (a folder of its projects, by the folder its sessions
/// say) or a Claude task of Zero's runs in (`tasks`), each with its project folders.
fn repositories(home: &Path, tasks: &[String]) -> Repos {
    let mut repos = Repos::new();
    let mut add = |cwd: &Path, folder: PathBuf| {
        if let Some(id) = repository(cwd) {
            let folders = repos.entry(id).or_default();
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
    };
    for entry in std::fs::read_dir(home.join(".claude/projects")).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|k| k.is_dir())
            && let Some(cwd) = session_folder(&entry.path())
        {
            add(&cwd, entry.path());
        }
    }
    for cwd in tasks {
        add(Path::new(cwd), crate::handoff::claude_folder(home, cwd));
    }
    repos
}

/// The folder a Claude Code project's sessions ran in, as their lines say.
fn session_folder(project: &Path) -> Option<PathBuf> {
    use std::io::BufRead;
    for entry in std::fs::read_dir(project).ok()?.flatten() {
        if !entry.file_name().to_string_lossy().ends_with(".jsonl") {
            continue;
        }
        let Ok(file) = std::fs::File::open(entry.path()) else { continue };
        for line in std::io::BufReader::new(file).lines().take(20).map_while(Result::ok) {
            if let Some(cwd) = serde_json::from_str::<Value>(&line).ok().and_then(|v| v["cwd"].as_str().map(PathBuf::from)) {
                return Some(cwd);
            }
        }
    }
    None
}

/// A repository's id, the same on every machine: its origin's address (an SSH or HTTPS form of it alike), else its
/// first commit. None outside a repository.
fn repository(cwd: &Path) -> Option<String> {
    let top = cwd.ancestors().find(|dir| dir.join(".git").exists())?;
    let dot = top.join(".git");
    // A worktree's .git names its folder in the repository's, whose commondir names the repository's own.
    let git = match std::fs::read_to_string(&dot) {
        Ok(text) => {
            let tree = top.join(text.trim().strip_prefix("gitdir:")?.trim());
            std::fs::read_to_string(tree.join("commondir")).map_or(tree.clone(), |c| tree.join(c.trim()))
        }
        Err(_) => dot,
    };
    let config = std::fs::read_to_string(git.join("config")).unwrap_or_default();
    let mut origin = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            origin = line == "[remote \"origin\"]";
        } else if origin && let Some(url) = line.strip_prefix("url").map(str::trim_start).and_then(|l| l.strip_prefix('=')) {
            return Some(format!("o{}", &hash(normal(url.trim()).as_bytes())[..16]));
        }
    }
    first_commit(top).map(|commit| format!("r{}", &commit[..16.min(commit.len())]))
}

/// An origin's address as host/path, whichever form it's in: git@github.com:me/app.git and https://github.com/me/app
/// are one.
fn normal(url: &str) -> String {
    let url = url.trim_end_matches('/').trim_end_matches(".git");
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest.to_string(),
        None => url.replacen(':', "/", 1),
    };
    let rest = rest.rsplit_once('@').map_or(rest.as_str(), |(_, after)| after);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.split(':').next().unwrap_or(host);
    format!("{}/{path}", host.to_lowercase())
}

/// A repository's first commit, asked of git once per run.
fn first_commit(top: &Path) -> Option<String> {
    static FOUND: std::sync::Mutex<BTreeMap<PathBuf, Option<String>>> = std::sync::Mutex::new(BTreeMap::new());
    if let Some(found) = FOUND.lock().unwrap().get(top) {
        return found.clone();
    }
    let out = crate::git::on_task_tree(top, &["rev-list", "--max-parents=0", "HEAD"]).stdin(std::process::Stdio::null()).output().ok();
    let found = out.filter(|o| o.status.success()).and_then(|o| String::from_utf8_lossy(&o.stdout).lines().last().map(str::to_string));
    FOUND.lock().unwrap().insert(top.to_path_buf(), found.clone());
    found
}

/// `rel` and below: a file as (path, its place, None), a link into another root as (path, its place, its target).
fn visit(home: &Path, roots: &[(&str, PathBuf)], rel: String, depth: usize, found: &mut Vec<(String, PathBuf, Option<String>)>) {
    if LEFT_OUT.iter().any(|out| Path::new(&rel).starts_with(out)) {
        return;
    }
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
fn scan(shared: &crate::shared::Shared, home: &Path, index: &Path, repos: &Repos) {
    let mut seen = load(index);
    let mut writes = vec![];
    for (rel, path, link) in walk(home).into_iter().chain(memories(repos)) {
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
        let at = local(home, &path);
        let before = seen.get(&at).cloned();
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
        seen.insert(at, Seen { len: meta.len(), modified: modified(&meta), hash, synced });
    }
    let _ = shared.write_all(writes);
    keep(index, &seen);
}

/// Each entry this machine should write, fetched from a linked machine that has it, and written.
/// The shared entries `under` (KEY: all of them) taken in where they're writable here.
async fn fetch(zerod: &Zerod, home: &Path, index: &Path, repos: &Repos, under: &str) {
    let mut seen = load(index);
    let mut linked: Vec<String> = zerod.integrations.tunnel.links.lock().unwrap().keys().cloned().collect();
    let mut wrote = false;
    for (key, entry, _) in zerod.daemon.shared.under(under) {
        let rel = key[KEY.len()..].to_string();
        for path in places(home, repos, &rel) {
            let at = local(home, &path);
            if through_link(home, &at) {
                continue;
            }
            let local = std::fs::symlink_metadata(&path);
            if let Some(to) = entry["link"].as_str() {
                if local.is_err() && allowed(to) && allowed(&rel) && !seen.contains_key(&at) {
                    let _ = std::fs::create_dir_all(path.parent().unwrap_or(home));
                    #[cfg(unix)]
                    let _ = std::os::unix::fs::symlink(home.join(to), &path);
                }
                continue;
            }
            let Some(hash) = entry["hash"].as_str() else { continue };
            let writable = match (&local, seen.get(&at)) {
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
                seen.insert(at, Seen { len: meta.len(), modified: modified(&meta), hash: hash.to_string(), synced: true });
                wrote = true;
            }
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
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("/")))?;
    let next = path.with_file_name(format!(".{}.zero-next", path.file_name().unwrap_or_default().to_string_lossy()));
    std::fs::write(&next, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&next, std::fs::Permissions::from_mode(if runs { 0o755 } else { 0o644 }))?;
    }
    #[cfg(not(unix))]
    let _ = runs;
    std::fs::rename(&next, path)
}

/// A settings file here, as its portable keys' values: none when it's there and can't be read as its kind (left as it
/// is). TOML's are the text of each top-level one-line value, compared and written as they are.
fn settings_here(home: &Path, file: &SettingsFile) -> Option<serde_json::Map<String, Value>> {
    let text = match std::fs::read_to_string(home.join(file.path)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Default::default()),
        Err(_) => return None,
    };
    if !file.toml {
        return serde_json::from_str(&text).ok();
    }
    Some(top_level(&text).into_iter().map(|(_, name, value)| (name, Value::String(value))).collect())
}

/// A TOML file's top-level keys written on one line each (before its first table): (line, key, value's text).
// ponytail: one-line values alone; a key whose value spans lines (a long array, a """string""") stays each machine's.
fn top_level(text: &str) -> Vec<(usize, String, String)> {
    let mut found = vec![];
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('[') {
            break;
        }
        let Some((name, value)) = line.split_once('=') else { continue };
        let (name, value) = (name.trim(), value.trim());
        let balanced = value.matches('[').count() == value.matches(']').count() && value.matches('{').count() == value.matches('}').count();
        let plain = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if plain && balanced && !value.is_empty() && !value.starts_with("\"\"\"") && !value.starts_with("'''") {
            found.push((n, name.to_string(), value.to_string()));
        }
    }
    found
}

/// `changes` written into a TOML file's text: a key it has, on its line; one it hasn't, above its first table.
fn toml_with(text: &str, changes: &[(String, String)]) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let have = top_level(text);
    for (name, value) in changes {
        match have.iter().find(|(_, n, _)| n == name) {
            Some((n, _, _)) => lines[*n] = format!("{name} = {value}"),
            None => {
                let table = lines.iter().position(|l| l.trim().starts_with('[')).unwrap_or(lines.len());
                let mut at = table;
                while at > 0 && lines[at - 1].trim().is_empty() {
                    at -= 1;
                }
                lines.insert(at, format!("{name} = {value}"));
            }
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// Each portable setting written into the shared state as files are (`scan`): never had, or changed here since.
fn scan_settings(shared: &crate::shared::Shared, home: &Path, index: &Path, file: &SettingsFile) {
    let Some(here) = settings_here(home, file) else { return };
    let mut seen: BTreeMap<String, SeenSetting> =
        std::fs::read(index).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    let mut writes = vec![];
    for name in file.keys {
        let Some(value) = here.get(*name) else { continue };
        let key = format!("{}{name}", file.prefix);
        let theirs = shared.get(&key);
        let before = seen.get(*name).cloned();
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
fn take_settings(shared: &crate::shared::Shared, home: &Path, index: &Path, file: &SettingsFile) {
    let path = home.join(file.path);
    if through_link(home, file.path) || std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    let Some(mut here) = settings_here(home, file) else { return };
    let mut seen: BTreeMap<String, SeenSetting> =
        std::fs::read(index).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    let mut changes = vec![];
    for (key, entry, _) in shared.under(file.prefix) {
        let name = &key[file.prefix.len()..];
        let theirs = &entry["value"];
        if !file.keys.contains(&name) || (file.toml && !theirs.is_string()) {
            continue;
        }
        let writable = match (here.get(name), seen.get(name)) {
            (None, Some(_)) => false,
            (None, None) => true,
            (Some(now), before) => now != theirs && (before.is_some_and(|s| s.synced && s.value == *now) || entry["base"] == *now),
        };
        if writable {
            here.insert(name.to_string(), theirs.clone());
            seen.insert(name.to_string(), SeenSetting { value: theirs.clone(), synced: true });
            changes.push((name.to_string(), theirs.as_str().unwrap_or_default().to_string()));
        }
    }
    if changes.is_empty() {
        return;
    }
    let data = match file.toml {
        true => toml_with(&std::fs::read_to_string(&path).unwrap_or_default(), &changes).into_bytes(),
        false => match serde_json::to_vec_pretty(&here) {
            Ok(data) => data,
            Err(_) => return,
        },
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let next = path.with_file_name(format!("{name}{NEXT}"));
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(home));
    if std::fs::write(&next, data).and_then(|_| std::fs::rename(&next, &path)).is_ok()
        && let Ok(data) = serde_json::to_vec(&seen)
    {
        let _ = std::fs::write(index, data);
    }
}

/// Claude Code's plugins (~/.claude/plugins): the marketplaces the user added (`pluginmarket/<name>`, its source) and
/// the plugins installed for the user (`plugin/<id>`), installed on each machine by Claude Code itself
/// (`claude plugin marketplace add`, `claude plugin install`), which fetches them: never the files, whose paths are
/// each machine's own. A plugin that runs a command to install asks the user: Zero doesn't accept it for them (no -y).
const MARKET: &str = "pluginmarket/";
const PLUGIN: &str = "plugin/";

/// The `claude` a home's plugins are installed with: the login PATH's, or a test's own.
static CLAUDE: std::sync::Mutex<BTreeMap<PathBuf, PathBuf>> = std::sync::Mutex::new(BTreeMap::new());

pub fn use_claude(home: &Path, program: PathBuf) {
    CLAUDE.lock().unwrap().insert(home.to_path_buf(), program);
}

fn plugins_here(home: &Path) -> (serde_json::Map<String, Value>, Vec<String>) {
    let read = |name: &str| -> Value {
        std::fs::read(home.join(".claude/plugins").join(name)).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
    };
    let markets = read("known_marketplaces.json").as_object().cloned().unwrap_or_default();
    let installed = read("installed_plugins.json")["plugins"]
        .as_object()
        .map(|plugins| {
            plugins
                .iter()
                .filter(|(_, installs)| installs.as_array().is_some_and(|i| i.iter().any(|i| i["scope"] == "user")))
                .map(|(id, _)| id.clone())
                .collect()
        })
        .unwrap_or_default();
    (markets, installed)
}

/// This machine's marketplaces and user plugins the state never had, written into it.
fn scan_plugins(shared: &crate::shared::Shared, home: &Path) {
    let (markets, installed) = plugins_here(home);
    let mut writes = vec![];
    for (name, market) in &markets {
        let key = format!("{MARKET}{name}");
        if !shared.knows(&key) && market["source"].is_object() {
            writes.push((key, Some(json!({"source": market["source"]}))));
        }
    }
    for id in installed {
        let key = format!("{PLUGIN}{id}");
        if !shared.knows(&key) {
            writes.push((key, Some(json!({}))));
        }
    }
    let _ = shared.write_all(writes);
}

/// What `claude plugin marketplace add` takes for a source, on this machine: a folder's path under this home.
fn source_argument(home: &Path, source: &Value) -> Option<String> {
    match source["source"].as_str()? {
        "github" => source["repo"].as_str().map(str::to_string),
        "git" | "url" => source["url"].as_str().map(str::to_string),
        "directory" | "file" => {
            let path = source["path"].as_str()?;
            let under = ["/Users/", "/home/"].iter().find_map(|top| path.strip_prefix(top)).and_then(|rest| rest.split_once('/'));
            let here = under.map_or_else(|| PathBuf::from(path), |(_, rest)| home.join(rest));
            here.exists().then(|| here.to_string_lossy().into_owned())
        }
        _ => None,
    }
}

/// The shared marketplaces and plugins this machine lacks, added by Claude Code. Each tried once per entry as it
/// stands (`agent-plugins.json`), not every minute: one that fails waits for the entry to change. What failed, each
/// with Claude Code's reason, for the user (`tell_failed`).
fn take_plugins(shared: &crate::shared::Shared, home: &Path, index: &Path) -> Vec<(String, String)> {
    let program = CLAUDE.lock().unwrap().get(home).cloned().or_else(|| crate::adapter::program_on(crate::adapter::login_path(), "claude"));
    let Some(program) = program else { return vec![] };
    let mut tried: BTreeMap<String, Value> = std::fs::read(index).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    let (out, err) = (index.with_extension("out"), index.with_extension("err"));
    // Two minutes each: one that hangs (a prompt it waits on) is stopped, never the whole sync held. Its output in
    // files, which a pipe left unread would fill and stop it on.
    let run = |args: &[&str]| -> Result<(), String> {
        let (Ok(stdout), Ok(stderr)) = (std::fs::File::create(&out), std::fs::File::create(&err)) else {
            return Err("Zero couldn't keep its output".into());
        };
        let mut command = std::process::Command::new(&program);
        command.args(args).env("HOME", home).env_remove("CLAUDE_CONFIG_DIR");
        command.stdin(std::process::Stdio::null()).stdout(stdout).stderr(stderr);
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if std::time::Instant::now() > deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("it didn't finish in two minutes".into());
                }
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
                Err(e) => return Err(e.to_string()),
            }
        };
        if status.success() {
            return Ok(());
        }
        let last = |path: &Path| {
            std::fs::read_to_string(path).ok().and_then(|t| t.lines().rev().find(|l| !l.trim().is_empty()).map(str::to_string))
        };
        let said = last(&out)
            .and_then(|line| serde_json::from_str::<Value>(&line).ok())
            .and_then(|v| v["error"].as_str().or(v["message"].as_str()).map(str::to_string));
        Err(last(&err).or(said).unwrap_or_else(|| format!("it ended with {status}")))
    };
    let mut failed = vec![];
    let (markets, _) = plugins_here(home);
    for (key, entry, _) in shared.under(MARKET) {
        let name = &key[MARKET.len()..];
        if markets.contains_key(name) || tried.get(&key) == Some(&entry) {
            continue;
        }
        if let Some(source) = source_argument(home, &entry["source"])
            && let Err(why) = run(&["plugin", "marketplace", "add", &source])
        {
            failed.push((format!("Claude Code's plugin marketplace {name}"), why));
        }
        tried.insert(key, entry);
    }
    let (_, installed) = plugins_here(home);
    for (key, entry, _) in shared.under(PLUGIN) {
        let id = &key[PLUGIN.len()..];
        if installed.iter().any(|i| i == id) || tried.get(&key) == Some(&entry) {
            continue;
        }
        if let Err(why) = run(&["plugin", "install", id, "--scope", "user", "--json"]) {
            failed.push((format!("Claude Code's plugin {id}"), why));
        }
        tried.insert(key, entry);
    }
    let _ = (std::fs::remove_file(&out), std::fs::remove_file(&err));
    if let Ok(data) = serde_json::to_vec(&tried) {
        let _ = std::fs::write(index, data);
    }
    failed
}

/// Each plugin or marketplace Claude Code couldn't add here, told the user once (its entry is tried once).
fn tell_failed(zerod: &Zerod, failed: Vec<(String, String)>) {
    for (what, why) in failed {
        let agent = crate::ask::AgentIdentity { name: "Zero".into(), ..Default::default() };
        let mut note = crate::ask::Ask::new(crate::ask::AskKind::Note, &format!("{what} wasn't added on this machine"), agent, 0);
        note.body = format!("Another of your machines has it. Claude Code said: {why}");
        zerod.inbox.create(note, false);
    }
}

/// `peerAgentFile`: one of the user's agent files, read through links, for a linked machine fetching `hash` of it.
pub fn give(zerod: &Zerod, args: &Value) -> Result<Value, String> {
    let rel = args["path"].as_str().ok_or("Not an agent file")?;
    let home = zerod.daemon.user_home();
    let repos = REPOS.lock().unwrap().get(&home).cloned().unwrap_or_default();
    let roots = real_roots(&home);
    for path in places(&home, &repos, rel) {
        // The user's files read through links, to where they may lead; a project's memory through none.
        let readable = match rel.starts_with(MEMORY) {
            true => std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()),
            false => path.canonicalize().is_ok_and(|real| safe(&home, &roots, &real)),
        };
        let Some(data) = std::fs::metadata(&path)
            .ok()
            .filter(|meta| readable && meta.is_file() && meta.len() <= MOST)
            .and_then(|_| std::fs::read(&path).ok())
        else {
            continue;
        };
        if args["hash"].as_str() == Some(hash(&data).as_str()) {
            return Ok(json!({"data": crate::images::base64(&data)}));
        }
    }
    Err("Not an agent file here, or changed since".into())
}
