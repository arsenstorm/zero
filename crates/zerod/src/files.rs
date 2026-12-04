//! A task's folder for a device (build-dev/web/brief-files.md): its changes against git's HEAD and against the folder
//! at its last message (snapshots.rs), a file's diff, the folder level by level, a file in parts, and which files
//! change as the agent works. Read only. Every path is the task's own: resolved (links followed) inside its folder,
//! never into .git, a Zero folder or a store of credentials, nor the home's hidden folders when the task works in the
//! home. In isolated builds only, for now (the direction task, 2026-12-01).

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;

use serde_json::{Value, json};

use crate::server::Zerod;

const REFUSED: &str = "Not a file a device may read";
/// Folders of credentials, wherever they are in a task's folder.
const CREDENTIALS: &[&str] =
    &[".ssh", ".gnupg", ".aws", ".azure", ".kube", ".docker", ".password-store", ".netrc", ".git-credentials", ".pypirc", "Keychains"];
/// The most rows of changes, or entries of a folder, in one answer.
const ROWS: usize = 2000;
const ENTRIES: usize = 1000;
/// A file's part, and the most a diff or a part may take in its answer (escaped): under the relay's 128 KB frames.
const PART: usize = 64 * 1024;
const ANSWER: usize = 96 * 1024;
/// A diff's sides given whole up to this each (Web Files: diffs.com draws a whole file's diff better).
const SIDE: usize = 48 * 1024;
/// git's tree with nothing in it: the base of a repository with no commit yet.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// What a device asks of a task's folder.
pub struct Asked<'a> {
    pub session: Option<&'a str>,
    pub path: Option<&'a str>,
    pub base: Option<&'a str>,
    pub ignored: bool,
    pub at: Option<i64>,
}

/// `path` (relative to the task's `folder`) as it is on disk, if a device may read it: inside the folder once links and
/// `..` are resolved; not in .git, a Zero folder or a folder of credentials; and, when the folder is `home` or holds
/// it, none of the home's hidden folders nor its Library. A path that is gone (a deleted file's diff) is checked by
/// its folder. `""` is the folder itself.
pub fn resolve(folder: &Path, home: &Path, path: &str) -> Option<PathBuf> {
    let root = root(folder)?;
    let given = Path::new(path);
    if path.contains('\0') || given.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    let joined = root.join(given);
    let resolved = match joined.canonicalize() {
        Ok(resolved) => resolved,
        Err(_) => joined.parent()?.canonicalize().ok()?.join(joined.file_name()?),
    };
    allowed(&root, home, resolved.strip_prefix(&root).ok()?).then_some(resolved)
}

/// A task's folder as a device may read in it: one that exists, not the whole disk, not a Zero folder.
fn root(folder: &Path) -> Option<PathBuf> {
    let root = folder.canonicalize().ok().filter(|r| r.is_dir())?;
    (root.parent().is_some() && !crate::own::in_a_zero_folder(&root)).then_some(root)
}

/// Whether `inside` (a path in `root`, as git or the disk names it) is a device's to read. The whole path is judged,
/// the task's folder too (a task may work in ~/.ssh), and names in any case: the disk ignores it.
fn allowed(root: &Path, home: &Path, inside: &Path) -> bool {
    let full = root.join(inside);
    let named = |c: Component| {
        c.as_os_str()
            .to_str()
            .is_none_or(|name| name.eq_ignore_ascii_case(".git") || CREDENTIALS.iter().any(|n| name.eq_ignore_ascii_case(n)))
    };
    if crate::own::in_a_zero_folder(&full) || full.components().any(named) {
        return false;
    }
    // In the home: none of its hidden folders, nor its Library (a task in ~/.codex/worktrees too, for now).
    let home = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
    full.strip_prefix(&home).ok().and_then(|under| under.components().next()).is_none_or(|first| {
        let name = first.as_os_str().to_string_lossy();
        !name.starts_with('.') && !name.eq_ignore_ascii_case("Library")
    })
}

/// The task's folder, and the snapshot of its last message that has one (its id and commit).
fn task(zerod: &Zerod, session: Option<&str>) -> Result<(PathBuf, Option<(String, String)>), String> {
    if !crate::own::isolated() {
        return Err("A task's files are read in Zero's page only, for now".into());
    }
    let conversation = zerod.daemon.get(session.ok_or("Which session?")?).ok_or("No such task")?;
    // The folder held to the rule as a whole: a task may work in one no device may read.
    let folder = resolve(Path::new(&conversation.cwd), &crate::projects::user_home(), "").ok_or(REFUSED)?;
    let snapshot = conversation
        .items
        .iter()
        .rev()
        .find_map(|item| conversation.snapshots.get(&item.id).map(|commit| (item.id.clone(), commit.clone())));
    Ok((folder, snapshot))
}

/// taskChanges, fileDiff, folder and file: git and the disk read off the runtime's threads.
pub async fn op(zerod: &Zerod, op: &str, asked: Asked<'_>) -> Result<Value, String> {
    let (folder, snapshot) = task(zerod, asked.session)?;
    let home = crate::projects::user_home();
    let (op, path, base, ignored, at) =
        (op.to_string(), asked.path.unwrap_or_default().to_string(), asked.base.map(String::from), asked.ignored, asked.at);
    tokio::task::spawn_blocking(move || match op.as_str() {
        "taskChanges" => Ok(changes(&folder, &home, snapshot)),
        "fileDiff" => file_diff(&folder, &home, &path, base.as_deref(), snapshot),
        "folder" => list(&folder, &home, &path, ignored, at),
        "commands" => Ok(json!(commands(&home.join(".claude"), &folder, &home))),
        "files" => Ok(json!(file_list(&folder, &home, FILES_MOST))),
        _ => file(&folder, &home, &path, at),
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The most files "@" is offered.
const FILES_MOST: usize = 20_000;

/// Claude Code's own slash commands, offered after "/" with skills and custom commands.
const BUILT_IN: [(&str, &str); 24] = [
    ("add-dir", "Add a working directory"),
    ("agents", "Manage subagents"),
    ("clear", "Clear the conversation"),
    ("compact", "Summarise the conversation to free context"),
    ("config", "Open settings"),
    ("context", "Show context use"),
    ("cost", "Show usage and cost"),
    ("doctor", "Check the installation"),
    ("effort", "Set reasoning effort"),
    ("export", "Export the conversation"),
    ("help", "List commands"),
    ("hooks", "Manage hooks"),
    ("init", "Write a CLAUDE.md"),
    ("login", "Sign in"),
    ("logout", "Sign out"),
    ("mcp", "Manage MCP servers"),
    ("memory", "Edit memory files"),
    ("model", "Switch model"),
    ("permissions", "Manage permissions"),
    ("plugin", "Manage plugins"),
    ("resume", "Resume an earlier session"),
    ("review", "Review a pull request"),
    ("rewind", "Rewind the conversation"),
    ("status", "Show status"),
];

/// The longest name "/" offers.
const NAME: usize = 64;

/// What "/" offers for a task in `folder`: Claude Code's own commands, then the skills and custom commands of the
/// user's Claude folder (`claude`), of the folder's own `.claude`, and of installed plugins as `plugin:name`. Each
/// `{name, description?, source}`, a name once (the first wins). Files are read, never run; and only where a device
/// may read: the folder's own through `resolve` (a link out of the folder, or into its .git or credentials, is no
/// skill), the user's and a plugin's wherever they link but never in a Zero folder or a folder of credentials.
pub fn commands(claude: &Path, folder: &Path, home: &Path) -> Vec<Value> {
    let mut all: Vec<Value> =
        BUILT_IN.iter().map(|(name, description)| json!({"name": name, "description": description, "source": "builtin"})).collect();
    let users = |path: &Path| path.canonicalize().ok().filter(|real| !sensitive(real));
    let in_folder = |path: &Path| resolve(folder, home, &path.to_string_lossy());
    all.extend(offered(&claude.join("skills"), &claude.join("commands"), "", "user", &users));
    all.extend(offered(Path::new(".claude/skills"), Path::new(".claude/commands"), "", "project", &in_folder));
    let installed: Option<Value> = users(&claude.join("plugins/installed_plugins.json"))
        .and_then(|file| top_of(&file))
        .and_then(|text| serde_json::from_str(&text).ok());
    let plugins = installed.as_ref().and_then(|i| i["plugins"].as_object());
    let mut keys: Vec<&String> = plugins.into_iter().flat_map(|plugins| plugins.keys()).collect();
    keys.sort();
    for key in keys {
        let Some(path) = plugins.and_then(|p| p[key][0]["installPath"].as_str()) else { continue };
        let prefix = format!("{}:", key.split('@').next().unwrap_or(key));
        all.extend(offered(&Path::new(path).join("skills"), &Path::new(path).join("commands"), &prefix, "plugin", &users));
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|command| {
        let name = command["name"].as_str().unwrap_or_default();
        !name.is_empty() && name.chars().count() <= NAME && !name.chars().any(char::is_control) && seen.insert(name.to_string())
    });
    all
}

/// Whether a path names a Zero folder or a folder of credentials anywhere in it.
fn sensitive(path: &Path) -> bool {
    crate::own::in_a_zero_folder(path)
        || path.components().any(|c| c.as_os_str().to_str().is_none_or(|name| CREDENTIALS.iter().any(|n| name.eq_ignore_ascii_case(n))))
}

/// The skills in `skills` and the custom commands in `commands`, each path read only as `real` gives it (the file
/// on disk a device may read, or none).
fn offered(skills: &Path, commands: &Path, prefix: &str, source: &str, real: &dyn Fn(&Path) -> Option<PathBuf>) -> Vec<Value> {
    let entry = |name: String, described: HashMap<String, String>| json!({"name": format!("{prefix}{name}"), "description": described.get("description").map(|d| first_sentence(d)), "source": source});
    let mut found = vec![];
    for name in real(skills).map(|dir| names(&dir)).unwrap_or_default() {
        let Some(text) = real(&skills.join(&name).join("SKILL.md")).and_then(|file| top_of(&file)) else { continue };
        let meta = frontmatter(&text);
        found.push(entry(meta.get("name").cloned().unwrap_or(name), meta))
    }
    for file in real(commands).map(|dir| names(&dir)).unwrap_or_default() {
        let Some(name) = file.strip_suffix(".md") else { continue };
        let text = real(&commands.join(&file)).and_then(|file| top_of(&file)).unwrap_or_default();
        found.push(entry(name.to_string(), frontmatter(&text)))
    }
    found
}

/// The names in `dir`, in order; none if it can't be read.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into()).collect();
    names.sort();
    names
}

/// The start of a text file (a skill's or a command's frontmatter is at its top); none past a megabyte or unreadable.
fn top_of(file: &Path) -> Option<String> {
    let size = std::fs::metadata(file).ok().filter(|m| m.is_file())?.len();
    (size <= 1 << 20).then(|| std::fs::read_to_string(file).ok()).flatten()
}

/// A Markdown file's frontmatter as keys and values: quotes taken off, a folded or literal block (`>-`, `|`) joined
/// from its indented lines. Not YAML in full: what a skill's `name` and `description` need.
fn frontmatter(text: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    if !text.starts_with("---") {
        return found;
    }
    let mut folding: Option<String> = None;
    for line in text.lines().skip(1) {
        if line.starts_with("---") {
            break;
        }
        if let Some(key) = folding.as_ref().filter(|_| line.starts_with([' ', '\t'])) {
            let value: &mut String = found.entry(key.clone()).or_default();
            if !value.is_empty() {
                value.push(' ')
            }
            value.push_str(line.trim());
            continue;
        }
        folding = None;
        let Some((key, value)) = line.split_once(':') else { continue };
        let (key, mut value) = (key.trim().to_string(), value.trim());
        if [">", ">-", "|", "|-"].contains(&value) {
            found.insert(key.clone(), String::new());
            folding = Some(key);
            continue;
        }
        if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
            value = &value[1..value.len() - 1]
        }
        found.insert(key, value.to_string());
    }
    found
}

/// A description's first sentence, 90 characters at most.
fn first_sentence(text: &str) -> String {
    let cut = text.split_once(". ").map_or(text, |(first, _)| first);
    if cut.chars().count() > 90 { cut.chars().take(89).collect::<String>() + "…" } else { cut.to_string() }
}

/// What "@" offers for a task in `folder`: its files by their paths in it, `most` at most, and only those a device
/// may read there (`allowed`: none in .git, a Zero folder or a folder of credentials, nor, for a task in the home, its
/// hidden folders and Library). git's view in a repository (tracked and new, none ignored), else a walk that leaves
/// hidden and build folders out, follows no link, and stops at `most`.
pub fn file_list(folder: &Path, home: &Path, most: usize) -> Vec<String> {
    let may = |path: &str| allowed(folder, home, Path::new(path));
    if let Some(listed) = git(folder, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]) {
        return listed.split('\0').filter(|path| !path.is_empty() && may(path)).take(most).map(String::from).collect();
    }
    let mut files = vec![];
    walk(folder, Path::new(""), most, &may, &mut files);
    files
}

/// The files under `inside`, in order, until there are `most`.
fn walk(folder: &Path, inside: &Path, most: usize, may: &dyn Fn(&str) -> bool, files: &mut Vec<String>) {
    const SKIPPED: [&str; 7] = ["node_modules", ".build", "build", "dist", "DerivedData", "Pods", "vendor"];
    for name in names(&folder.join(inside)) {
        if files.len() >= most {
            return;
        }
        let path = inside.join(&name);
        let shown = path.to_string_lossy().into_owned();
        if name.starts_with('.') || SKIPPED.contains(&name.as_str()) || !may(&shown) {
            continue;
        }
        match std::fs::symlink_metadata(folder.join(&path)) {
            Ok(entry) if entry.is_dir() => walk(folder, &path, most, may, files),
            Ok(entry) if entry.is_file() => files.push(shown),
            _ => {}
        }
    }
}

/// git in `dir`, taking no lock the agent's git could meet, reading pathspecs as they are and no filters of the
/// user's: its output, if it succeeded.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let mut all = vec!["--literal-pathspecs", "-c", "core.quotePath=false"];
    all.extend(args);
    let output =
        crate::git::on_task_tree(dir, &all).env("GIT_OPTIONAL_LOCKS", "0").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn top(folder: &Path) -> Option<PathBuf> {
    git(folder, &["rev-parse", "--show-toplevel"]).map(|top| PathBuf::from(top.trim_end()))
}

fn head(folder: &Path) -> Option<String> {
    git(folder, &["rev-parse", "--verify", "-q", "HEAD^{commit}"]).map(|head| head.trim_end().to_string())
}

/// One changed file: its path in the folder, what happened to it, where it moved from, its lines added and removed.
#[derive(Clone)]
struct Row {
    path: String,
    status: &'static str,
    from: Option<String>,
    insertions: u64,
    deletions: u64,
    binary: bool,
}

impl Row {
    fn json(&self) -> Value {
        let mut row = json!({"path": self.path, "status": self.status, "insertions": self.insertions,
                             "deletions": self.deletions, "binary": self.binary});
        if let Some(from) = &self.from {
            row["from"] = json!(from);
        }
        row
    }
}

/// The folder's files now as a tree (its ignored ones aside), written through a copy of the index: the agent's index
/// is left as it is. Changed files' contents go into the repository's objects, as a snapshot's do.
fn now(folder: &Path) -> Option<String> {
    crate::snapshots::tree(folder, &top(folder)?)
}

/// How the folder's files differ from `base` to `now`, inside the folder only, renames found.
fn rows(folder: &Path, home: &Path, base: &str, now: &str) -> Option<Vec<Row>> {
    let diff = |what: &str| git(folder, &["diff", "--relative", "--no-ext-diff", "--no-textconv", "-M", "-z", what, base, now]);
    let (names, numbers) = (diff("--name-status")?, diff("--numstat")?);
    let mut counts: HashMap<String, (u64, u64, bool)> = HashMap::new();
    let mut fields = numbers.split('\0');
    while let Some(field) = fields.next().filter(|f| !f.is_empty()) {
        let mut parts = field.splitn(3, '\t');
        let (added, removed, path) = (parts.next().unwrap_or("-"), parts.next().unwrap_or("-"), parts.next().unwrap_or_default());
        // A move's paths come after: from, then to.
        let path = if path.is_empty() { fields.nth(1).unwrap_or_default() } else { path };
        let binary = added == "-";
        counts.insert(path.to_string(), (added.parse().unwrap_or(0), removed.parse().unwrap_or(0), binary));
    }
    let root = folder.canonicalize().ok()?;
    let mut rows = vec![];
    let mut fields = names.split('\0');
    while let Some(code) = fields.next().filter(|f| !f.is_empty()) {
        let moved = code.starts_with('R') || code.starts_with('C');
        let from = if moved { fields.next().map(String::from) } else { None };
        let Some(path) = fields.next() else { break };
        if !allowed(&root, home, Path::new(path)) || from.as_deref().is_some_and(|f| !allowed(&root, home, Path::new(f))) {
            continue;
        }
        let status = match code.chars().next() {
            Some('A') => "added",
            Some('D') => "deleted",
            Some('R') => "renamed",
            Some('C') => "copied",
            Some('T') => "typechange",
            _ => "modified",
        };
        let (insertions, deletions, binary) = counts.get(path).copied().unwrap_or_default();
        rows.push(Row { path: path.to_string(), status, from, insertions, deletions, binary });
    }
    Some(rows)
}

fn listed(rows: Vec<Row>) -> (Vec<Value>, bool) {
    let more = rows.len() > ROWS;
    (rows.iter().take(ROWS).map(Row::json).collect(), more)
}

fn changes(folder: &Path, home: &Path, snapshot: Option<(String, String)>) -> Value {
    let (Some(_), Some(now)) = (top(folder), now(folder)) else { return json!({"repo": false, "folder": folder}) };
    let head = head(folder);
    let (files, more) = listed(rows(folder, home, head.as_deref().unwrap_or(EMPTY_TREE), &now).unwrap_or_default());
    let turn = snapshot.and_then(|(item, commit)| {
        let (files, more) = listed(rows(folder, home, &commit, &now)?);
        Some(json!({"item": item, "files": files, "more": more}))
    });
    json!({"repo": true, "folder": folder, "head": head.map(|h| h[..7.min(h.len())].to_string()),
           "files": files, "more": more, "turn": turn})
}

/// One file's unified diff against `base` (head or turn: never a commit a device names), or that it's binary or too
/// large to send.
fn file_diff(folder: &Path, home: &Path, path: &str, base: Option<&str>, snapshot: Option<(String, String)>) -> Result<Value, String> {
    resolve(folder, home, path).ok_or(REFUSED)?;
    let base = match base {
        Some("head") => head(folder).unwrap_or_else(|| EMPTY_TREE.into()),
        Some("turn") => snapshot.ok_or("This task has no message kept to compare with")?.1,
        _ => return Err("A base is head or turn".into()),
    };
    let now = now(folder).ok_or("The task's folder isn't in git")?;
    let rows = rows(folder, home, &base, &now).ok_or("git couldn't compare the folder")?;
    let Some(row) = rows.into_iter().find(|row| row.path == path) else { return Ok(json!({"path": path, "patch": ""})) };
    let mut answer = row.json();
    if row.binary {
        return Ok(answer);
    }
    // Each side as git has it (no filter of the user's), when both fit; an added file's old side and a deleted one's
    // new side are empty.
    let side = |rev: &str, path: &str| -> Option<String> {
        let spec = format!("{rev}:./{path}");
        let size: usize = git(folder, &["cat-file", "-s", &spec])?.trim().parse().ok()?;
        (size <= SIDE).then(|| git(folder, &["cat-file", "blob", &spec])).flatten()
    };
    let old = if row.status == "added" { Some(String::new()) } else { side(&base, row.from.as_deref().unwrap_or(path)) };
    let new = if row.status == "deleted" { Some(String::new()) } else { side(&now, path) };
    if let (Some(old), Some(new)) = (old, new) {
        answer["oldText"] = json!(old);
        answer["newText"] = json!(new);
        return Ok(answer);
    }
    let mut args = vec!["diff", "--relative", "--no-ext-diff", "--no-textconv", "-M", base.as_str(), now.as_str(), "--"];
    args.extend(row.from.as_deref());
    args.push(path);
    let patch = git(folder, &args).ok_or("git couldn't diff the file")?;
    if json!(patch).to_string().len() > ANSWER {
        answer["tooLarge"] = json!(true);
    } else {
        answer["patch"] = json!(patch);
    }
    Ok(answer)
}

/// One level of a folder: its folders first, then its files, by name; .git and what a device may not read left out,
/// and what git ignores unless `ignored` (then marked). `at` is where the last answer's `more` left off.
fn list(folder: &Path, home: &Path, path: &str, ignored: bool, at: Option<i64>) -> Result<Value, String> {
    let dir = resolve(folder, home, path).filter(|d| d.is_dir()).ok_or(REFUSED)?;
    let root = folder.canonicalize().map_err(|_| REFUSED)?;
    let inside = dir.strip_prefix(&root).map_err(|_| REFUSED)?.to_path_buf();
    let mut entries: Vec<(String, &'static str, u64)> = std::fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let meta = entry.path().symlink_metadata().ok()?;
            let kind = if meta.file_type().is_symlink() {
                "link"
            } else if meta.is_dir() {
                "dir"
            } else {
                "file"
            };
            allowed(&root, home, &inside.join(&name)).then_some((name, kind, if kind == "file" { meta.len() } else { 0 }))
        })
        .collect();
    let ignores = top(&dir).map(|_| check_ignore(&dir, &entries)).unwrap_or_default();
    entries.retain(|(name, _, _)| ignored || !ignores.contains(name));
    entries.sort_by_key(|(name, kind, _)| (*kind != "dir", name.to_lowercase()));
    let start = at.unwrap_or(0).max(0) as usize;
    let page: Vec<Value> = entries
        .iter()
        .skip(start)
        .take(ENTRIES)
        .map(|(name, kind, size)| {
            let mut entry = json!({"name": name, "kind": kind, "size": size});
            if ignores.contains(name) {
                entry["ignored"] = json!(true);
            }
            entry
        })
        .collect();
    let more = (entries.len() > start + ENTRIES).then_some(start + ENTRIES);
    Ok(json!({"path": path, "entries": page, "more": more}))
}

/// Which of a folder's entries git ignores, asked of git once for them all.
fn check_ignore(dir: &Path, entries: &[(String, &'static str, u64)]) -> std::collections::HashSet<String> {
    use std::io::Write;
    // Names from the disk, as git takes them here (check-ignore has no --literal-pathspecs).
    let Ok(mut child) = crate::git::on_task_tree(dir, &["check-ignore", "-z", "--stdin"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Default::default();
    };
    // A folder as `name/`, so a pattern for folders only matches it.
    let asked: Vec<String> = entries.iter().map(|(name, kind, _)| if *kind == "dir" { format!("{name}/") } else { name.clone() }).collect();
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(asked.join("\0").as_bytes());
    }
    let output = child.wait_with_output().map(|o| o.stdout).unwrap_or_default();
    String::from_utf8_lossy(&output).split('\0').filter(|p| !p.is_empty()).map(|p| p.trim_end_matches('/').to_string()).collect()
}

/// A text file from byte `at`, about PART at a time, cut after a line where it can be; `more` is where the next part
/// starts. A file with a NUL byte is binary: no text.
fn file(folder: &Path, home: &Path, path: &str, at: Option<i64>) -> Result<Value, String> {
    use std::io::{Read, Seek, SeekFrom};
    let file = resolve(folder, home, path).filter(|f| f.is_file()).ok_or(REFUSED)?;
    let mut opened = std::fs::File::open(&file).map_err(|_| REFUSED)?;
    let size = opened.metadata().map_err(|e| e.to_string())?.len();
    let at = (at.unwrap_or(0).max(0) as u64).min(size);
    let mut bytes = Vec::with_capacity(PART);
    opened.seek(SeekFrom::Start(at)).and_then(|_| opened.take(PART as u64).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes.contains(&0) {
        return Ok(json!({"path": path, "size": size, "at": at, "binary": true}));
    }
    let mut end = bytes.len();
    loop {
        let rest = at + (end as u64) < size;
        if rest && let Some(line) = bytes[..end].iter().rposition(|b| *b == b'\n') {
            end = line + 1;
        }
        let text = match std::str::from_utf8(&bytes[..end]) {
            Ok(text) => text,
            // Cut mid-character: up to it.
            Err(e) if e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or_default(),
            Err(_) => return Ok(json!({"path": path, "size": size, "at": at, "binary": true})),
        };
        if json!(text).to_string().len() <= ANSWER || text.len() < 1024 {
            let next = at + text.len() as u64;
            return Ok(json!({"path": path, "size": size, "at": at, "text": text, "more": (next < size).then_some(next)}));
        }
        // Escaped past what a frame takes: half as much.
        end = text.len() / 2;
    }
}

/// What the watch of a task's files compares: each file git sees as changed, by its path in the folder, with its
/// status and when and how it was last written.
type Seen = HashMap<String, (String, Option<std::time::SystemTime>, u64)>;

fn seen(folder: &Path, home: &Path) -> Seen {
    let (Some(top), Some(prefix)) = (top(folder), git(folder, &["rev-parse", "--show-prefix"])) else { return Seen::new() };
    let Some(status) = git(folder, &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--", "."]) else { return Seen::new() };
    let root = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    let mut seen = Seen::new();
    let mut fields = status.split('\0');
    while let Some(field) = fields.next().filter(|f| f.len() > 3) {
        let (code, path) = field.split_at(3);
        // A move's old path comes after its new one.
        if code.starts_with('R') || code.starts_with('C') {
            fields.next();
        }
        let Some(inside) = path.strip_prefix(prefix.trim_end()) else { continue };
        if !allowed(&root, home, Path::new(inside)) {
            continue;
        }
        let meta = top.join(path).symlink_metadata().ok();
        seen.insert(inside.to_string(), (code.to_string(), meta.as_ref().and_then(|m| m.modified().ok()), meta.map_or(0, |m| m.len())));
    }
    seen
}

/// The task's files watched for this connection: every `every` ms (250 to 5000, a second unless asked), the files
/// whose git status, size or time changed since, sent as a `files` event. Until it's stopped or the connection goes.
/// The folder is first looked at before this answers, so a change made after the answer is heard.
// ponytail: git status each tick, a folder outside git isn't watched; an FSEvents watcher if many pages watch at once.
pub async fn watch(
    zerod: &Zerod, session: &str, every: Option<u64>, out: tokio::sync::mpsc::UnboundedSender<Value>,
) -> Result<tokio::task::JoinHandle<()>, String> {
    let (folder, _) = task(zerod, Some(session))?;
    let (zerod, session, home) = (zerod.clone(), session.to_string(), crate::projects::user_home());
    // The messages' snapshots (from the board's cached summary, not the whole conversation) and HEAD: when either
    // moves, taskChanges' answer does, files changed or not.
    let snapshots = |zerod: &Zerod, session: &str| zerod.daemon.summary(session).map_or(0, |c| c.snapshots.len());
    let every = std::time::Duration::from_millis(every.unwrap_or(1000).clamp(250, 5000));
    let look = |folder: PathBuf, home: PathBuf| async move {
        tokio::task::spawn_blocking(move || (seen(&folder, &home), head(&folder))).await.unwrap_or_default()
    };
    let (mut last, head) = look(folder.clone(), home.clone()).await;
    let mut based = (head, snapshots(&zerod, &session));
    Ok(tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            let (now, head) = look(folder.clone(), home.clone()).await;
            let rebased = (head, snapshots(&zerod, &session));
            let mut paths: Vec<&String> = now.iter().filter(|(path, seen)| last.get(*path) != Some(seen)).map(|(path, _)| path).collect();
            paths.extend(last.keys().filter(|path| !now.contains_key(*path)));
            if !paths.is_empty() || rebased != based {
                paths.sort();
                // The page asks again for what changed: a list past a thousand says no more.
                paths.truncate(ENTRIES);
                if out.send(json!({"event": "files", "session": session, "paths": paths})).is_err() {
                    return;
                }
            }
            (last, based) = (now, rebased);
        }
    }))
}
