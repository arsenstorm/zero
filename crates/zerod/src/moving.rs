//! Moving a task to another machine (`zero move`): its folders copied over the two zerods' own link (never ssh), a new
//! lead there picking up Zero's record of the conversation, and its MCP servers carried with their values. Zerod to
//! zerod alone, as `peerSignIns` (tunnel.rs): the peer ops are never in FORWARD, and the other machine takes a move only
//! from a Mac whose trust is in effect. The task here is put away only once the other machine has it; any failure
//! before that leaves it as it was, and its folders here are never touched.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::daemon::Moved;
use crate::mcp_servers::McpServer;
use crate::server::Zerod;

/// A folder's part on the way, before base64: small enough that a part crosses the relay well within its wait.
const PART: usize = 4 << 20;
/// The most a move copies, over any link: a task's folder can be a parent of many others' (ponytail: a fixed cap; the
/// other machine's free space is the real limit, asked there when that matters).
const MOST: u64 = 4 << 30;
/// How long the other machine has for each step: a part over a slow link, the last step's unpacking.
const STEP: Duration = Duration::from_secs(120);

/// A folder the task brings, as this machine has it: and the main repo of the worktree it is, if it is one.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Folder {
    from: String,
    #[serde(default)]
    main: Option<String>,
    /// Inside another folder that moves: copied with it, its place there under that one's.
    #[serde(default)]
    inside: bool,
    /// The commit its repo is at, when it's a repo: a clone there at the same one may be landed on (`reusable`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    head: Option<String>,
}

/// The move asked here: `session` to the linked Mac `args.to`, with `args.folders` (else its folder). `args.path` is
/// where the one folder lands, or with several the folder they land in; `args.into` (the page's) is always the folder
/// they land in; with neither, the same place under the home folder there.
/// A machine a task may move to or from: paired zerod to zerod (it shares sign-ins already). No trust switch: every
/// device is at one level (the user, 2026-12-05). Security note: such a machine gets the task's MCP values.
pub(crate) fn paired(device: &crate::devices::Device) -> bool {
    device.kind == crate::devices::Kind::Mac && device.mac.is_some()
}

pub async fn op(zerod: &Zerod, session: &str, args: &Value) -> Result<Value, String> {
    let id = zerod.daemon.resolve(session)?;
    let conversation = zerod.daemon.may_move(&id)?;
    let team: Vec<String> = zerod.daemon.team(&id).into_iter().map(|c| c.id).collect();
    if team.iter().any(|member| crate::federation::working_elsewhere(zerod, member)) {
        return Err("Its worker on another machine is working: move it once its workers are between turns".into());
    }
    let open = zerod.inbox.open_asks().into_iter().find(|a| {
        a.kind != crate::ask::AskKind::Note && a.moving.is_none() && a.agent.reference.as_ref().is_some_and(|r| team.contains(r))
    });
    if let Some(open) = open {
        return Err(format!("It has an open ask ({}): move it once that's answered", open.title));
    }
    let device = machine(zerod, args["to"].as_str().unwrap_or(""))?;
    if !paired(&device) {
        return Err(format!("{} isn't a machine paired zerod to zerod: add it in Devices as a machine to move a task there", device.name));
    }
    let via = crate::tunnel::link_via(zerod, &device.key).ok_or_else(|| format!("{} isn't linked now: move it once it is", device.name))?;
    let folders = folders(args, &conversation.cwd)?;
    let mut size = 0;
    for folder in folders.iter().filter(|f| !f.inside) {
        size += size_of(Path::new(&folder.from)).await;
    }
    if via == "relay" && size > crate::federation::BUDGET {
        return Err(format!(
            "Its folders are {}, more than the relay carries in a day ({}): name the folders the task needs with --folder, or move it while both machines reach each other directly",
            megabytes(size),
            megabytes(crate::federation::BUDGET)
        ));
    }
    if size > MOST {
        return Err(format!(
            "Its folders are {}, more than a move copies ({}): name the folders the task needs with --folder",
            megabytes(size),
            megabytes(MOST)
        ));
    }
    let held = zerod.daemon.hold_for_move(&id, true);
    let (session, ids, reused) = match send(zerod, &id, &device.key, &folders, &conversation, args).await {
        Ok(made) => made,
        Err(why) => {
            if !held {
                zerod.daemon.hold_for_move(&id, false);
            }
            return Err(why);
        }
    };
    // Put away here only now: the other machine has it, and what woke it here goes with it.
    zerod.daemon.notice(&id, &format!("Moved to {}: it carries on there.", device.name));
    for member in &team {
        zerod.following.unfollow(member, None);
        for schedule in zerod.daemon.schedules(Some(member)) {
            let _ = zerod.daemon.unschedule(&schedule.id);
        }
    }
    // Its old ids answer where they went (`moved_to`): the page opens the task there, never "gone".
    let _ = record_moved(zerod, &device.key, &ids);
    crate::federation::lead_moved(zerod, &device.key, &ids);
    zerod.daemon.archive(&id).await?;
    if !held {
        zerod.daemon.hold_for_move(&id, false);
    }
    let with = match team.len() - 1 {
        0 => String::new(),
        n => format!(" with its {n} worker(s)"),
    };
    let reused = match reused.is_empty() {
        true => String::new(),
        false => format!(", and reused {} there: the same repo at the same commit", reused.join(", ")),
    };
    Ok(json!({"session": session, "device": device.key, "said": format!("Moved to {}{with}{reused}", device.name)}))
}

/// Whether `to` names this machine: nothing, "here" (the page's), or its own key, short id or name (the name only when
/// no linked machine has it too).
pub(crate) fn here(zerod: &Zerod, to: &str) -> bool {
    let own = zerod.integrations.tunnel.keys().and_then(|keys| keys.key()).map(|key| key.public());
    to.is_empty()
        || to == "here"
        || own.is_some_and(|key| to == crate::images::base64(&key) || to == crate::federation::short_of(&key))
        || (to.eq_ignore_ascii_case(&crate::tunnel::mac_name()) && machine(zerod, to).is_err())
}

/// The linked machine `to` names: by its key, its short id or its name.
pub(crate) fn machine(zerod: &Zerod, to: &str) -> Result<crate::devices::Device, String> {
    if to.is_empty() {
        return Err("Move it to which machine?".into());
    }
    let short = |key: &str| crate::federation::short_of(&crate::images::unbase64(key).unwrap_or_default());
    zerod
        .integrations
        .devices
        .list()
        .into_iter()
        .filter(|d| d.kind == crate::devices::Kind::Mac)
        .find(|d| d.key == to || short(&d.key) == to || d.name.eq_ignore_ascii_case(to))
        .ok_or_else(|| format!("No machine {to} is linked with this one"))
}

/// The folders a move copies: those asked for (else the task's own), each a worktree's main repo with it.
fn folders(args: &Value, cwd: &str) -> Result<Vec<Folder>, String> {
    let asked: Vec<String> = match args["folders"].as_array() {
        Some(list) if !list.is_empty() => list.iter().filter_map(Value::as_str).map(String::from).collect(),
        _ => vec![cwd.to_string()],
    };
    let mut folders: Vec<Folder> = vec![];
    for from in asked {
        let from = match from.trim_end_matches('/') {
            "" => from,
            trimmed => trimmed.to_string(),
        };
        if !Path::new(&from).is_absolute() || !Path::new(&from).is_dir() {
            return Err(format!("{from} isn't a folder here"));
        }
        let (from, main) = (real(&from), main_repo(Path::new(&from)).map(|m| real(&m)));
        folders.push(Folder { from, main: main.clone(), inside: false, head: None });
        if let Some(main) = main {
            folders.push(Folder { from: main, main: None, inside: false, head: None });
        }
    }
    let mut seen = std::collections::HashSet::new();
    folders.retain(|f| seen.insert(f.from.clone()));
    let froms: Vec<String> = folders.iter().map(|f| f.from.clone()).collect();
    for folder in &mut folders {
        folder.inside = froms.iter().any(|other| *other != folder.from && Path::new(&folder.from).starts_with(other));
    }
    Ok(folders)
}

/// `path` with its links resolved, as git writes a worktree's: /var is /private/var on a Mac.
fn real(path: &str) -> String {
    std::fs::canonicalize(path).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| path.to_string())
}

/// The main repo of the worktree `folder` is: its `.git` a file naming `<main>/.git/worktrees/<name>`.
fn main_repo(folder: &Path) -> Option<String> {
    let pointer = std::fs::read_to_string(folder.join(".git")).ok()?;
    let gitdir = pointer.trim().strip_prefix("gitdir:")?.trim();
    let at = gitdir.find("/.git/worktrees/")?;
    Some(gitdir[..at].to_string())
}

async fn size_of(folder: &Path) -> u64 {
    let out = tokio::process::Command::new("du").arg("-sk").arg(folder).stdin(std::process::Stdio::null()).output().await;
    out.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1 << 20))
}

/// The move's three steps to the other machine: where each folder lands, the folders, then the task. Its new id, and
/// the folders there it landed on (`reusable`).
async fn send(
    zerod: &Zerod, id: &str, key: &str, folders: &[Folder], conversation: &crate::model::Conversation, args: &Value,
) -> Result<(String, HashMap<String, String>, Vec<String>), String> {
    let ask = |op: &'static str, args: Value| crate::federation::ask_peer(zerod, key, op, args, STEP);
    let mv = crate::noise::random::<8>().iter().map(|b| format!("{b:02x}")).collect::<String>();
    let home = zerod.daemon.user_folder();
    let folders: Vec<Folder> = folders.iter().cloned().map(|f| Folder { head: head_of(Path::new(&f.from)), ..f }).collect();
    let folders = &folders;
    let begin = json!({"move": mv, "folders": folders, "cwd": real(&conversation.cwd), "home": real(&home.to_string_lossy()),
        "path": args["path"], "into": args["into"]});
    let begun = ask("peerMoveBegin", begin).await?;
    let landed: Vec<String> =
        serde_json::from_value(begun["to"].clone()).map_err(|_| "The other machine didn't say where it puts the folders")?;
    // Each folder as tar packs it, a part at a time: nothing of it kept here, in memory or on disk.
    for (n, folder) in folders.iter().enumerate().filter(|(_, f)| !f.inside) {
        let mut tar = pack(Path::new(&folder.from))?;
        let mut out = tar.stdout.take().ok_or("tar gave no output")?;
        for part in 0.. {
            let chunk = read_part(&mut out).await.map_err(|e| format!("{} didn't pack: {e}", folder.from))?;
            if chunk.is_empty() && part > 0 {
                break;
            }
            ask("peerMovePart", json!({"move": mv, "folder": n, "part": part, "data": crate::images::base64(&chunk)})).await?;
            if chunk.len() < PART {
                break;
            }
        }
        let packed = tar.wait_with_output().await.map_err(|e| e.to_string())?;
        if !packed.status.success() {
            return Err(format!("{} didn't pack: {}", folder.from, String::from_utf8_lossy(&packed.stderr).trim()));
        }
    }
    // The lead first, each worker after the one it works for.
    let mut tasks = vec![];
    for member in zerod.daemon.team(id) {
        let follows: Vec<Value> = zerod
            .following
            .list(Some(&member.id))
            .into_iter()
            .map(|f| json!({"topic": f.follow.topic, "mine": f.follow.mine, "about": f.follow.about}))
            .collect();
        tasks.push(json!({
            "id": member.id, "parent": member.parent, "cwd": real(&member.cwd), "task": zerod.daemon.moving(&member.id)?,
            "follows": follows, "schedules": zerod.daemon.schedules(Some(&member.id)), "queued": zerod.daemon.waiting_words(&member.id),
            "memory": memory_of(&home, &member),
        }));
    }
    let finish = json!({
        "move": mv, "tasks": tasks, "servers": servers(zerod, conversation), "from": crate::tunnel::mac_name(), "landed": landed,
    });
    // Asked again once if no answer came: the other machine answers a move it finished with the same task.
    // Unpacking takes longer than a part: up to 4 GB on the other machine's disk.
    let finishing = |finish: Value| crate::federation::ask_peer(zerod, key, "peerMoveFinish", finish, STEP * 5);
    let done = match finishing(finish.clone()).await {
        Err(why) if why.ends_with("didn't answer") => finishing(finish).await?,
        other => other?,
    };
    let session = done["session"].as_str().map(String::from).ok_or("The other machine didn't say which task it made")?;
    let mut ids: HashMap<String, String> = serde_json::from_value(done["ids"].clone()).unwrap_or_default();
    ids.entry(id.to_string()).or_insert_with(|| session.clone());
    Ok((session, ids, serde_json::from_value(done["reused"].clone()).unwrap_or_default()))
}

/// Where `dir` is in its repo (its path from the repo's top folder, "" at the top) and the commit the repo is at. None
/// when it isn't in a repo, or the repo has no commit.
pub(crate) fn in_repo(dir: &Path) -> Option<(String, String)> {
    let out = crate::git::on_task_tree(dir, &["rev-parse", "--show-prefix", "HEAD"]).stdin(std::process::Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    let (prefix, head) = (lines.next()?, lines.next()?);
    (out.status.success() && !head.is_empty()).then(|| (prefix.to_string(), head.to_string()))
}

/// The commit `dir`'s repo is at, when `dir` is that repo's top folder: a folder inside a repo isn't one.
pub(crate) fn head_of(dir: &Path) -> Option<String> {
    in_repo(dir).filter(|(prefix, _)| prefix.is_empty()).map(|(_, head)| head)
}

/// The branch `dir`'s repo has checked out; "HEAD" when none is.
pub(crate) fn branch_of(dir: &Path) -> Option<String> {
    let out = crate::git::on_task_tree(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).stdin(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The paths git sees changed or new in `dir`, each file of a new folder (`git status`); None when it isn't a repo.
pub(crate) fn changed(dir: &Path) -> Option<std::collections::BTreeSet<String>> {
    let out = crate::git::on_task_tree(dir, &["status", "--porcelain=v1", "-z", "--untracked-files=all"])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let (mut paths, mut fields) = (std::collections::BTreeSet::new(), out.stdout.split(|b| *b == 0).filter(|f| !f.is_empty()));
    while let Some(entry) = fields.next() {
        paths.insert(String::from_utf8_lossy(entry.get(3..)?).into_owned());
        // A rename or copy names where it came from next.
        if entry[..2].iter().any(|c| matches!(c, b'R' | b'C'))
            && let Some(from) = fields.next()
        {
            paths.insert(String::from_utf8_lossy(from).into_owned());
        }
    }
    Some(paths)
}

/// Whether `folder` may land on a folder there that has something in it: a plain repo, no worktree of it or folder
/// inside it moving too (their links and places would need the folder there to be empty).
fn reusable(folders: &[Folder], folder: &Folder) -> bool {
    folder.head.is_some()
        && folder.main.is_none()
        && folders.iter().all(|o| o.main.as_deref() != Some(&folder.from) && !(o.inside && Path::new(&o.from).starts_with(&folder.from)))
}

/// Claude Code's memory of a Claude task's folder (`~/.claude/projects/<folder>/memory`), its files by their path in it:
/// it's kept by the folder's path, which the move changes. ponytail: whole, in the finish; up to a part's size.
pub(crate) fn memory_of(home: &Path, conversation: &crate::model::Conversation) -> Value {
    fn walk(dir: &Path, under: &Path, files: &mut serde_json::Map<String, Value>, room: &mut usize) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                walk(&entry.path(), &under.join(entry.file_name()), files, room);
            } else if let Some(data) = kind.is_file().then(|| std::fs::read(entry.path()).ok()).flatten().filter(|d| d.len() <= *room) {
                *room -= data.len();
                files.insert(under.join(entry.file_name()).to_string_lossy().into_owned(), json!(crate::images::base64(&data)));
            }
        }
    }
    if conversation.provider != crate::model::Provider::Claude {
        return Value::Null;
    }
    let mut files = serde_json::Map::new();
    walk(&crate::handoff::claude_folder(home, &conversation.cwd).join("memory"), Path::new(""), &mut files, &mut (PART / 2));
    Value::Object(files)
}

/// A moved task's memory (`memory_of`) written into `memory`, the folder's here: each file that isn't there already,
/// never one that is. A path that would leave it is refused.
pub(crate) fn take_memory(memory: &Path, files: &Value) -> Result<(), String> {
    for (path, data) in files.as_object().into_iter().flatten() {
        let inside = Path::new(path).components().all(|c| matches!(c, std::path::Component::Normal(_)));
        let data =
            data.as_str().and_then(crate::images::unbase64).filter(|_| inside).ok_or_else(|| format!("{path} isn't a file of it"))?;
        let file = memory.join(path);
        if file.symlink_metadata().is_err() {
            file.parent()
                .map(std::fs::create_dir_all)
                .transpose()
                .and_then(|_| std::fs::write(&file, data))
                .map_err(|e| format!("{path}: {e}"))?;
        }
    }
    Ok(())
}

fn moved_file(zerod: &Zerod) -> PathBuf {
    zerod.daemon.home().join("moved.json")
}

/// Each old id, where its task went: `{old: {device, session}}`, added to what earlier moves left.
fn record_moved(zerod: &Zerod, device: &str, ids: &HashMap<String, String>) -> Result<(), String> {
    let path = moved_file(zerod);
    let mut all: serde_json::Map<String, Value> =
        std::fs::read(&path).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    for (old, new) in ids {
        all.insert(old.clone(), json!({"device": device, "session": new}));
    }
    let partial = path.with_extension("partial");
    std::fs::write(&partial, Value::Object(all).to_string()).and_then(|_| std::fs::rename(&partial, &path)).map_err(|e| e.to_string())
}

/// Where the task `session` went, if it moved and isn't here: `{device, session}`.
pub fn moved_to(zerod: &Zerod, session: &str) -> Option<Value> {
    if session.is_empty() || zerod.daemon.session(session).is_ok() {
        return None;
    }
    let all: Value = serde_json::from_slice(&std::fs::read(moved_file(zerod)).ok()?).ok()?;
    all.get(session).cloned()
}

/// The folders a move of `session` would take: the git roots its team worked in (its commands' folders and the paths
/// in them, the files it read and changed), each with its size (null if too long to count), the biggest first. Not the
/// home folder, and none inside another.
pub async fn suggest(zerod: &Zerod, session: &str) -> Result<Value, String> {
    let id = zerod.daemon.resolve(session)?;
    let home = PathBuf::from(real(&zerod.daemon.user_folder().to_string_lossy()));
    let mut roots: Vec<String> = vec![];
    let mut known = HashMap::<PathBuf, Option<String>>::new();
    let mut folders = vec![home.clone()];
    for member in zerod.daemon.team(&id) {
        let Some(conversation) = zerod.daemon.get(&member.id) else { continue };
        folders.push(PathBuf::from(real(&conversation.cwd)));
        let own = (conversation.cwd.clone(), conversation.cwd.clone());
        for item in &conversation.items {
            for (path, cwd) in std::iter::once(own.clone()).chain(touched(&item.kind, &conversation.cwd)) {
                let path = match path.strip_prefix("~/") {
                    Some(rest) => home.join(rest),
                    None => Path::new(&cwd).join(&path),
                };
                if let Some(root) = root_of(&path, &home, &mut known)
                    && !roots.contains(&root)
                {
                    roots.push(root)
                }
            }
        }
    }
    // A repo in the home folder or the team's own folders, as a device may read them (files.rs: none of the home's
    // hidden folders, its Library, a Zero folder): not one a command merely ran from, such as a package manager's.
    let readable = |root: &str| {
        folders.iter().any(|base| {
            Path::new(root).strip_prefix(base).is_ok_and(|rel| crate::files::resolve(base, &home, &rel.to_string_lossy()).is_some())
        })
    };
    roots.retain(|r| readable(r));
    let outer: Vec<String> = roots.iter().filter(|r| !roots.iter().any(|o| o != *r && Path::new(r).starts_with(o))).cloned().collect();
    let mut sized = vec![];
    for root in outer {
        // Counted for a while at most: a huge repo has no size (null) rather than holding the dialog.
        let size = tokio::time::timeout(Duration::from_secs(10), size_of(Path::new(&root))).await.ok();
        sized.push((root, size));
    }
    sized.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
    Ok(json!(sized.into_iter().map(|(path, size)| json!({"path": path, "size": size})).collect::<Vec<_>>()))
}

/// The paths an item names, each with the folder a relative one is in: a command's folder and what it `cd`s to or
/// names whole, a tool's paths, a change's files.
fn touched(kind: &crate::model::ItemKind, task_cwd: &str) -> Vec<(String, String)> {
    use crate::model::ItemKind;
    let whole = |text: &str| -> Vec<String> {
        text.split(|c: char| c.is_whitespace() || "'\"`;|&()=,<>".contains(c))
            .map(|t| t.trim_end_matches([':', '.']))
            .filter(|t| t.len() > 1 && (t.starts_with('/') || t.starts_with("~/")))
            .map(String::from)
            .collect()
    };
    match kind {
        ItemKind::Command { command, cwd, .. } => {
            let cwd = if cwd.is_empty() { task_cwd } else { cwd };
            let tokens: Vec<&str> =
                command.split(|c: char| c.is_whitespace() || "'\"`;|&()".contains(c)).filter(|t| !t.is_empty()).collect();
            let moved_to = tokens.windows(2).filter(|w| w[0] == "cd").map(|w| w[1].to_string());
            std::iter::once(cwd.to_string()).chain(moved_to).chain(whole(command)).map(|p| (p, cwd.to_string())).collect()
        }
        ItemKind::Tool { detail, .. } => whole(detail).into_iter().map(|p| (p, task_cwd.to_string())).collect(),
        ItemKind::FileChange { changes } => changes
            .iter()
            .flat_map(|c| std::iter::once(c.path.clone()).chain(c.move_path.clone()))
            .map(|p| (p, task_cwd.to_string()))
            .collect(),
        _ => vec![],
    }
}

/// The git repo `path` is in (its nearest folder up with a `.git`), short of the home folder; each folder asked once.
fn root_of(path: &Path, home: &Path, known: &mut HashMap<PathBuf, Option<String>>) -> Option<String> {
    let mut dir = path.to_path_buf();
    while !dir.is_dir() {
        dir = dir.parent()?.to_path_buf();
    }
    let dir = std::fs::canonicalize(&dir).ok()?;
    if let Some(root) = known.get(&dir) {
        return root.clone();
    }
    let root = dir.ancestors().take_while(|d| *d != home).find(|d| d.join(".git").exists()).map(|d| d.to_string_lossy().into_owned());
    known.insert(dir, root.clone());
    root
}

/// `folder`'s whole tree, its repo too, packed by tar on its output: entries relative to it. macOS's tar adds no `._`
/// file for a file's extended attributes (COPYFILE_DISABLE): they'd land as untracked files on another system.
fn pack(folder: &Path) -> Result<tokio::process::Child, String> {
    tokio::process::Command::new("tar")
        .env("COPYFILE_DISABLE", "1")
        .arg("-cf")
        .arg("-")
        .arg("-C")
        .arg(folder)
        .arg(".")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("{} didn't pack: {e}", folder.display()))
}

/// The next part of `out`: PART bytes, fewer only at its end.
async fn read_part(out: &mut tokio::process::ChildStdout) -> std::io::Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let mut part = vec![0; PART];
    let mut filled = 0;
    while filled < PART {
        match out.read(&mut part[filled..]).await? {
            0 => break,
            n => filled += n,
        }
    }
    part.truncate(filled);
    Ok(part)
}

/// The MCP servers the task gets here, each with its values as the task is given them: kept in the file there (the
/// other machine may have no Keychain). A value its command fetches stays its command's.
fn servers(zerod: &Zerod, conversation: &crate::model::Conversation) -> Vec<McpServer> {
    let workspace = zerod.daemon.workspace_of(conversation);
    zerod.daemon.mcp_servers.for_workspace(&workspace).iter().map(crate::mcp_servers::shareable).collect()
}

/// A move's steps as the other machine asks them (tunnel::peer_op), from a machine paired zerod to zerod alone.
pub async fn peer(zerod: &Zerod, key: &str, op: &str, args: &Value) -> Result<Value, String> {
    let device = zerod.integrations.devices.list().into_iter().find(|d| d.key == key).ok_or("No such device")?;
    if !paired(&device) {
        return Err(format!("This machine takes a task only from a machine paired zerod to zerod, which {} isn't", device.name));
    }
    let mv = args["move"].as_str().filter(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("Which move?")?;
    let staging = zerod.daemon.home().join("moving").join(mv);
    match op {
        "peerMoveBegin" => begin(zerod, &staging, args),
        "peerMovePart" => {
            let n = args["folder"].as_u64().ok_or("Which folder?")?;
            let data = crate::images::unbase64(args["data"].as_str().unwrap_or("")).ok_or("Not base64")?;
            // Its first part starts the file again: what an earlier try left is gone.
            let first = args["part"].as_u64() == Some(0);
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(!first)
                .truncate(first)
                .open(staging.join(format!("{n}.tar")))
                .map_err(|_| "No such move: begin it first".to_string())?;
            std::io::Write::write_all(&mut file, &data).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "peerMoveFinish" => finish(zerod, &staging, args).await,
        other => Err(format!("Unknown peer op {other}")),
    }
}

/// Where each folder lands here, and the task's folder; refused when one is there with something in it, unless it's
/// a clone of the same repo at the same commit (`reusable`; `finish` checks it has no changes of its own).
fn begin(zerod: &Zerod, staging: &Path, args: &Value) -> Result<Value, String> {
    let folders: Vec<Folder> = serde_json::from_value(args["folders"].clone()).map_err(|e| format!("Not a move: {e}"))?;
    let given = |key: &str| args[key].as_str().filter(|p| !p.is_empty()).map(|p| Path::new(p).components().collect::<PathBuf>());
    let (home, path, into) = (args["home"].as_str().unwrap_or(""), given("path"), given("into"));
    let mut tops = folders.iter().filter(|f| !f.inside);
    let one = match (tops.next(), tops.next()) {
        (Some(only), None) => Some(only.from.clone()),
        _ => None,
    };
    let place = |from: &str| -> Result<PathBuf, String> {
        let parent = match (&path, &into) {
            (Some(path), _) if one.as_deref() == Some(from) => return Ok(path.clone()),
            // Beside the one folder, not inside it: the task's own place when it's outside that folder.
            (Some(path), _) if one.is_some() => path.parent().unwrap_or(path),
            (Some(dir), _) | (None, Some(dir)) => dir.as_path(),
            (None, None) => {
                let within = Path::new(from)
                    .strip_prefix(home)
                    .map_err(|_| format!("{from} is outside the home folder there: say where with --path"))?;
                return Ok(zerod.daemon.user_folder().join(within));
            }
        };
        let name = Path::new(from).file_name().ok_or_else(|| format!("{from} has no name to land as"))?;
        Ok(parent.join(name))
    };
    let mut to = vec![String::new(); folders.len()];
    let mut reuse = vec![false; folders.len()];
    for (n, folder) in folders.iter().enumerate().filter(|(_, f)| !f.inside) {
        let landing = place(&folder.from)?;
        if landing.components().any(|c| matches!(c, std::path::Component::ParentDir)) || !landing.is_absolute() {
            return Err(format!("{} isn't a place to put it", landing.display()));
        }
        if std::fs::read_dir(&landing).is_ok_and(|mut entries| entries.next().is_some()) || landing.is_file() {
            if !reusable(&folders, folder) || head_of(&landing) != folder.head {
                return Err(taken(&landing.to_string_lossy()));
            }
            reuse[n] = true;
        }
        if let Some(other) = to.iter().position(|t| !t.is_empty() && (landing.starts_with(t) || Path::new(t).starts_with(&landing))) {
            return Err(format!(
                "{} and {} would land in the same place there ({}): nothing moved. Move one at a time",
                folders[other].from,
                folder.from,
                landing.display()
            ));
        }
        to[n] = landing.to_string_lossy().into_owned();
    }
    for (n, folder) in folders.iter().enumerate().filter(|(_, f)| f.inside) {
        to[n] = within(&folders, &to, &folder.from).ok_or_else(|| format!("{} lands nowhere", folder.from))?;
    }
    // The task's own folder: where it landed with one of them, else its own place, made empty if it isn't there.
    let cwd = args["cwd"].as_str().unwrap_or("");
    let cwd_to = match within(&folders, &to, cwd) {
        Some(inside) => inside,
        None => place(cwd)?.to_string_lossy().into_owned(),
    };
    std::fs::create_dir_all(staging).map_err(|e| e.to_string())?;
    let begun = json!({"folders": folders, "to": to, "reuse": reuse, "cwd": cwd, "cwdTo": cwd_to});
    std::fs::write(staging.join("begun.json"), begun.to_string()).map_err(|e| e.to_string())?;
    Ok(json!({"to": to, "cwd": cwd_to}))
}

fn taken(landing: &str) -> String {
    format!(
        "{landing} is there already and has something in it: nothing moved. Pick another place with --path (a clone of the same \
         repo at the same commit with no changes of its own is taken)"
    )
}

/// The folders unpacked where they land, worktrees joined to their main repos again, and the task made: once. Asked
/// again, the task it made.
async fn finish(zerod: &Zerod, staging: &Path, args: &Value) -> Result<Value, String> {
    // One finish of a move at a time: asked again while the first unpacks, the second waits for its task.
    static FINISHING: LazyLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Default::default);
    let one = FINISHING.lock().unwrap().entry(staging.to_path_buf()).or_default().clone();
    let _one = one.lock().await;
    let done = staging.join("done.json");
    if let Some(made) = std::fs::read(&done).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) {
        return Ok(made);
    }
    let begun: Value = std::fs::read(staging.join("begun.json"))
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .ok_or("No such move: begin it first")?;
    let folders: Vec<Folder> = serde_json::from_value(begun["folders"].clone()).map_err(|e| e.to_string())?;
    let to: Vec<String> = serde_json::from_value(begun["to"].clone()).map_err(|e| e.to_string())?;
    let reuse: Vec<bool> = serde_json::from_value(begun["reuse"].clone()).unwrap_or_default();
    let to_all = to.clone();
    let landing = |from: &str| folders.iter().zip(&to_all).find(|(f, _)| f.from == from).map(|(_, to)| to.clone());
    // Each unpacked beside where it lands, then put there whole: a failure leaves no half a folder in its place.
    let (mut unpacked, mut onto, mut branches) = (vec![], vec![], vec![]);
    let gone = |all: &[(String, &String)], also: &[(String, &String, Vec<String>)]| {
        all.iter().map(|(beside, _)| beside).chain(also.iter().map(|(beside, _, _)| beside)).for_each(|b| drop(std::fs::remove_dir_all(b)))
    };
    for (n, (folder, to)) in folders.iter().zip(&to).enumerate().filter(|(_, (f, _))| !f.inside) {
        let reusing = reuse.get(n) == Some(&true);
        if !reusing && std::fs::read_dir(to).is_ok_and(|mut entries| entries.next().is_some()) {
            return Err(taken(to));
        }
        let beside = format!("{to}.moving-{}", staging.file_name().and_then(|n| n.to_str()).unwrap_or("move"));
        let _ = std::fs::remove_dir_all(&beside);
        std::fs::create_dir_all(&beside).map_err(|e| e.to_string())?;
        let out = tokio::process::Command::new("tar")
            .arg("-xf")
            .arg(staging.join(format!("{n}.tar")))
            .arg("-C")
            .arg(&beside)
            .stdin(std::process::Stdio::null())
            .output()
            .await
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let _ = std::fs::remove_dir_all(&beside);
            gone(&unpacked, &onto);
            return Err(format!("{} didn't unpack: {}", folder.from, String::from_utf8_lossy(&out.stderr).trim()));
        }
        if !reusing {
            unpacked.push((beside, to));
            continue;
        }
        // Landed on only while it's still at the same commit, its own changes all ones the move brings.
        let brought = changed(Path::new(&beside));
        let same = head_of(Path::new(to)).is_some_and(|h| head_of(Path::new(&beside)) == Some(h));
        let Some(brought) = brought.filter(|brought| same && changed(Path::new(to)).is_some_and(|own| own.is_subset(brought))) else {
            let _ = std::fs::remove_dir_all(&beside);
            gone(&unpacked, &onto);
            return Err(taken(to));
        };
        // The same commit can be on another branch: the task is told, before it commits there.
        let (theirs, ours) = (branch_of(Path::new(to)), branch_of(Path::new(&beside)));
        if theirs != ours {
            let (theirs, ours) = (theirs.unwrap_or_default(), ours.unwrap_or_default());
            branches.push(format!("{to} has {theirs} checked out, not {ours} as the task had: check out the branch you need."));
        }
        onto.push((beside, to, brought.into_iter().collect()));
    }
    for (beside, to, brought) in &onto {
        if let Err(why) = write_over(Path::new(beside), Path::new(to), brought) {
            gone(&unpacked, &onto);
            return Err(why);
        }
    }
    gone(&[], &onto);
    for (beside, to) in &unpacked {
        // An empty folder there is taken; rename puts the unpacked one in its place.
        let _ = std::fs::remove_dir(to);
        if let Some(parent) = Path::new(to).parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::rename(beside, to).map_err(|e| format!("{to} couldn't be put in place: {e}"))?;
    }
    // A worktree's links name its old place, both ways: its main repo, moved too, repairs them.
    for (folder, to) in folders.iter().zip(&to) {
        if let Some(main) = folder.main.as_deref().and_then(|m| landing(m).or_else(|| within(&folders, &to_all, m))) {
            let _ = crate::git::on_task_tree(Path::new(&main), &["worktree", "repair", to]).output();
        }
    }
    let cwd = begun["cwd"].as_str().unwrap_or("").to_string();
    let new_cwd = begun["cwdTo"].as_str().unwrap_or_default().to_string();
    let tasks = args["tasks"].as_array().filter(|t| !t.is_empty()).ok_or("Not a move: no task in it")?;
    // Each task made here, its worker's lead by its new id; a worker's folder where it landed, else its lead's.
    let (mut made_here, mut follows, mut missed) = (HashMap::<String, String>::new(), vec![], vec![]);
    for task in tasks {
        let moved: Moved = serde_json::from_value(task["task"].clone()).map_err(|e| format!("Not a task: {e}"))?;
        let parent = task["parent"].as_str().and_then(|p| made_here.get(p)).cloned();
        let here = match parent {
            None => new_cwd.clone(),
            Some(_) => within(&folders, &to, task["cwd"].as_str().unwrap_or("")).unwrap_or_else(|| new_cwd.clone()),
        };
        std::fs::create_dir_all(&here).map_err(|e| e.to_string())?;
        let label = moved.label.clone().unwrap_or_else(|| "a worker".into());
        let id = match zerod.daemon.take_moved(moved, &here, parent.as_deref()) {
            Ok(id) => id,
            // Its lead is here already: the move stands, and the lead hears what didn't come.
            Err(why) if parent.is_some() => {
                missed.push(format!(
                    "Its worker {label} didn't come: {why}. It's archived on {}.",
                    args["from"].as_str().unwrap_or("the other machine")
                ));
                continue;
            }
            Err(why) => return Err(why),
        };
        let memory = crate::handoff::claude_folder(&zerod.daemon.user_folder(), &here).join("memory");
        if let Err(why) = take_memory(&memory, &task["memory"]) {
            missed.push(format!("Claude Code's memory of the project didn't all come: {why}."));
        }
        for schedule in serde_json::from_value::<Vec<crate::schedules::Schedule>>(task["schedules"].clone()).unwrap_or_default() {
            let _ = zerod.daemon.schedule(&id, schedule.at, &schedule.text);
        }
        follows.extend(task["follows"].as_array().into_iter().flatten().map(|f| (id.clone(), f.clone())));
        zerod.daemon.carry_words(&id, serde_json::from_value(task["queued"].clone()).unwrap_or_default());
        made_here.insert(task["id"].as_str().unwrap_or("").to_string(), id);
    }
    let id = made_here.get(tasks[0]["id"].as_str().unwrap_or("")).cloned().ok_or("Not a move: its lead is missing")?;
    // Done once its tasks are: asked again, it answers with them and makes nothing more.
    let reused: Vec<String> = onto.iter().map(|(_, to, _)| to.to_string()).collect();
    let made = json!({"session": id, "workers": made_here.len() - 1, "ids": made_here, "reused": reused});
    std::fs::write(&done, made.to_string()).map_err(|e| e.to_string())?;
    // Its own workspace's servers stay its workspace's, by id, whether this machine has it yet or not.
    let workspace =
        zerod.daemon.summary(&id).map(|c| c.workspace.clone().unwrap_or_else(|| zerod.daemon.workspace_of(&c))).unwrap_or_default();
    let mut kept_here = vec![];
    let carried: Vec<McpServer> = serde_json::from_value(args["servers"].clone()).unwrap_or_default();
    for mut server in carried {
        if zerod.daemon.mcp_servers.list().iter().any(|s| s.name.eq_ignore_ascii_case(&server.name)) {
            kept_here.push(server.name);
            continue;
        }
        server.id = String::new();
        // Given to it now, in the workspace it reads as here, and still once its own comes (shared state).
        if !server.workspaces.is_empty() {
            server.workspaces = vec![workspace.clone()];
            if let Some(effective) = zerod.daemon.summary(&id).map(|c| zerod.daemon.workspace_of(&c)).filter(|w| *w != workspace) {
                server.workspaces.push(effective)
            }
        }
        let name = server.name.clone();
        if let Err(why) = zerod.daemon.mcp_servers.save(server) {
            missed.push(format!("Its MCP server {name} couldn't be added here: {why}."));
        }
    }
    for n in 0..folders.len() {
        let _ = std::fs::remove_file(staging.join(format!("{n}.tar")));
    }
    // After the answer: following reads each thing over the network, and a start can wait on a remote MCP server's
    // sign-in. The move is done once the tasks are.
    let (zerod, from) = (zerod.clone(), args["from"].as_str().unwrap_or("the other machine").to_string());
    let (lead, workers): (String, Vec<String>) = (id.clone(), made_here.into_values().filter(|w| *w != id).collect());
    tokio::spawn(async move {
        let mut not_followed = vec![];
        for (task, follow) in follows {
            let topic = follow["topic"].as_str().unwrap_or("");
            let about = serde_json::from_value(follow["about"].clone()).unwrap_or_default();
            if zerod.following.follow(&task, topic, follow["mine"] == true, about).await.is_err() {
                not_followed.push(topic.to_string())
            }
        }
        let mut first = first_words(&from, &folders, &to, &cwd, &new_cwd, &kept_here, &not_followed);
        for to in &reused {
            first.push_str(&format!(
                "\n{to} was here already, the same repo at the same commit: its changes and new files were written over it. \
                 Nothing there was deleted, and files it had ignored are this machine's own."
            ));
        }
        branches.iter().for_each(|line| first.push_str(&format!("\n{line}")));
        let first = [first].into_iter().chain(missed).collect::<Vec<_>>().join("\n");
        // Its workers told where their paths went, for when their lead next writes to them.
        for worker in &workers {
            let _ = zerod.daemon.notify(worker, &first);
        }
        if let Ok(Some(why)) | Err(why) = zerod.daemon.notify_and_start(&lead, "zero", &first).await {
            zerod.daemon.notice(&lead, &format!("Moved here; it didn't start: {why}"));
        }
    });
    Ok(made)
}

/// The move's changed and new files (`brought`, as git lists them in `beside`, its unpacked copy) written over `to`, a
/// clone of the same repo at the same commit. Nothing there is deleted, and a file there git ignores stays as it is.
/// ponytail: a failure part way leaves the files before it written; the folder was clean, so git shows each.
fn write_over(beside: &Path, to: &Path, brought: &[String]) -> Result<(), String> {
    let ignored = ignored_in(to, brought);
    for path in brought {
        let normal = Path::new(path).components().all(|c| matches!(c, std::path::Component::Normal(_)));
        let (from, there) = (beside.join(path), to.join(path));
        let file = from.symlink_metadata().is_ok_and(|m| !m.is_dir());
        if !normal || !file || (ignored.contains(path) && there.symlink_metadata().is_ok()) {
            continue;
        }
        there
            .parent()
            .map(std::fs::create_dir_all)
            .transpose()
            .and_then(|_| std::fs::rename(&from, &there))
            .map_err(|e| format!("{} couldn't be written over: {e}", there.display()))?;
    }
    Ok(())
}

/// Those of `paths` git ignores in `dir` (`git check-ignore`): a tracked file never is.
fn ignored_in(dir: &Path, paths: &[String]) -> std::collections::HashSet<String> {
    use std::io::Write;
    let child = crate::git::on_task_tree(dir, &["check-ignore", "-z", "--stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return Default::default() };
    // From a thread of its own: git answers as it reads, and a long list would fill both pipes.
    let (input, list) = (child.stdin.take(), paths.join("\0"));
    std::thread::spawn(move || input.map(|mut input| input.write_all(list.as_bytes())));
    let out = child.wait_with_output().map(|o| o.stdout).unwrap_or_default();
    out.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect()
}

/// `path` as it is here: under the folder it was in, where that folder landed.
fn within(folders: &[Folder], to: &[String], path: &str) -> Option<String> {
    folders.iter().zip(to).filter(|(f, _)| !f.inside).find_map(|(f, to)| {
        let rest = Path::new(path).strip_prefix(&f.from).ok()?;
        Some(Path::new(to).join(rest).to_string_lossy().trim_end_matches('/').to_string())
    })
}

/// What the new lead is told first: where it came from and where each path is now.
fn first_words(
    from: &str, folders: &[Folder], to: &[String], cwd: &str, new_cwd: &str, kept_here: &[String], not_followed: &[String],
) -> String {
    let mut lines = vec![format!("This task moved here from {from}. Its conversation carries on; its paths changed:")];
    if !folders.iter().any(|f| f.from == cwd) {
        lines.push(format!("- {cwd} is now {new_cwd}"));
    }
    for (folder, to) in folders.iter().zip(to) {
        lines.push(format!("- {} is now {to}", folder.from));
    }
    lines.push("Work in the new paths from now on. Anything outside them (other hosts' access, a browser) isn't here yet.".into());
    if !kept_here.is_empty() {
        lines.push(format!("This machine's own MCP servers of the same name were kept: {}.", kept_here.join(", ")));
    }
    if !not_followed.is_empty() {
        lines.push(format!("These couldn't be followed here; follow them again once they can: {}.", not_followed.join(", ")));
    }
    lines.join("\n")
}

/// A task asking to move (itself or another): a card for the user, whose Yes moves it (`on_cards`). Checked first, so a
/// move that would be refused now asks nothing.
pub fn propose(zerod: &Zerod, asker: &str, task: &str, args: &Value) -> Result<Value, String> {
    let id = zerod.daemon.resolve(task)?;
    if id != asker && !zerod.daemon.under(asker, &id) {
        return Err("An agent asks to move its own task or a worker under it only".into());
    }
    let conversation = zerod.daemon.get(&id).ok_or_else(|| format!("No session {id}"))?;
    let device = machine(zerod, args["to"].as_str().unwrap_or(""))?;
    let asking = zerod.daemon.get(asker).ok_or_else(|| format!("No session {asker}"))?;
    let agent = crate::bridge::identity(&asking, &crate::bridge::hostname());
    let ttl = crate::server::Settings::load(zerod.daemon.home()).ttl.unwrap_or(3600);
    let title = format!("Move {} to {}?", crate::bridge::label(&conversation), device.name);
    let mut ask = crate::ask::Ask::new(crate::ask::AskKind::Approve, &title, agent, ttl);
    let folders = folders(args, &conversation.cwd)?;
    let listed: Vec<&str> = folders.iter().map(|f| f.from.as_str()).collect();
    ask.body = format!(
        "Its conversation carries on there, its folders are copied ({}), and its MCP servers go with their values. It's put away here once {} has it.",
        listed.join(", "),
        device.name
    );
    ask.options = ["Move it", "Keep it here"].map(String::from).to_vec();
    ask.waits = Some(false);
    let moving = json!({"task": id, "to": device.key, "path": args["path"], "folders": listed});
    Ok(json!({"id": zerod.inbox.create_move(ask, moving).id}))
}

/// What the user's Yes on a move's card does: the move, its outcome the ask's answer.
pub fn on_cards(zerod: &Zerod) {
    let mover = zerod.clone();
    zerod.inbox.on_move(std::sync::Arc::new(move |ask| {
        let zerod = mover.clone();
        Box::pin(async move {
            let moving = ask.moving.clone().ok_or("no move in it")?;
            let moved = op(&zerod, moving["task"].as_str().unwrap_or(""), &moving).await?;
            Ok(moved["said"].as_str().unwrap_or("Moved").to_string())
        })
    }));
}
