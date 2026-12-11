//! Moving a task to another machine (`zero move`): its folders copied over the two zerods' own link (never ssh), a new
//! lead there picking up Zero's record of the conversation, and its MCP servers carried with their values. Zerod to
//! zerod alone, as `peerSignIns` (tunnel.rs): the peer ops are never in FORWARD, and the other machine takes a move only
//! from a Mac whose trust is in effect. The task here is put away only once the other machine has it; any failure
//! before that leaves it as it was, and its folders here are never touched.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::daemon::Moved;
use crate::mcp_servers::{McpServer, Source};
use crate::server::Zerod;

/// A folder's part on the way, before base64: small enough that a part crosses the relay well within its wait.
const PART: usize = 4 << 20;
/// How long the other machine has for each step: a part over a slow link, the last step's unpacking.
const STEP: Duration = Duration::from_secs(120);

/// A folder the task brings, as this machine has it: and the main repo of the worktree it is, if it is one.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Folder {
    from: String,
    #[serde(default)]
    main: Option<String>,
}

/// The move asked here: `session` to the linked Mac `args.to`, with `args.folders` (else its folder), each landing in
/// `args.path` (else the same place under the home folder there).
pub async fn op(zerod: &Zerod, session: &str, args: &Value) -> Result<Value, String> {
    let id = zerod.daemon.resolve(session)?;
    let conversation = zerod.daemon.may_move(&id)?;
    let team: Vec<String> = zerod.daemon.team(&id).into_iter().map(|c| c.id).collect();
    let open = zerod.inbox.open_asks().into_iter().find(|a| {
        a.kind != crate::ask::AskKind::Note && a.moving.is_none() && a.agent.reference.as_ref().is_some_and(|r| team.contains(r))
    });
    if let Some(open) = open {
        return Err(format!("It has an open ask ({}): move it once that's answered", open.title));
    }
    let device = machine(zerod, args["to"].as_str().unwrap_or(""))?;
    if !device.in_effect() {
        return Err(format!("{} takes a task only when trust is in effect: trust each machine on the other (Devices)", device.name));
    }
    let via = crate::tunnel::link_via(zerod, &device.key).ok_or_else(|| format!("{} isn't linked now: move it once it is", device.name))?;
    let folders = folders(args, &conversation.cwd)?;
    let size = folders.iter().map(|f| size_of(Path::new(&f.from))).sum::<u64>();
    if via == "relay" && size > crate::federation::BUDGET {
        return Err(format!(
            "Its folders are {}, more than the relay carries in a day ({}): name the folders the task needs with --folder, or move it while both machines reach each other directly",
            megabytes(size),
            megabytes(crate::federation::BUDGET)
        ));
    }
    let held = zerod.daemon.hold_for_move(&id, true);
    let moved = send(zerod, &id, &device.key, &folders, &conversation, args).await;
    if !held {
        zerod.daemon.hold_for_move(&id, false);
    }
    let session = moved?;
    // Put away here only now: the other machine has it, and what woke it here goes with it.
    zerod.daemon.notice(&id, &format!("Moved to {}: it carries on there.", device.name));
    for member in &team {
        zerod.following.unfollow(member, None);
        for schedule in zerod.daemon.schedules(Some(member)) {
            let _ = zerod.daemon.unschedule(&schedule.id);
        }
    }
    zerod.daemon.archive(&id).await?;
    let with = match team.len() - 1 {
        0 => String::new(),
        n => format!(" with its {n} worker(s)"),
    };
    Ok(json!({"session": session, "device": device.key, "said": format!("Moved to {}{with}", device.name)}))
}

/// The linked machine `to` names: by its key, its short id or its name.
fn machine(zerod: &Zerod, to: &str) -> Result<crate::devices::Device, String> {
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
        if !Path::new(&from).is_absolute() || !Path::new(&from).is_dir() {
            return Err(format!("{from} isn't a folder here"));
        }
        let main = main_repo(Path::new(&from));
        folders.push(Folder { from, main: main.clone() });
        let inside = |main: &str| folders.iter().any(|f| Path::new(main).starts_with(&f.from));
        if let Some(main) = main.filter(|m| !inside(m)) {
            folders.push(Folder { from: main, main: None });
        }
    }
    Ok(folders)
}

/// The main repo of the worktree `folder` is: its `.git` a file naming `<main>/.git/worktrees/<name>`.
fn main_repo(folder: &Path) -> Option<String> {
    let pointer = std::fs::read_to_string(folder.join(".git")).ok()?;
    let gitdir = pointer.trim().strip_prefix("gitdir:")?.trim();
    let at = gitdir.find("/.git/worktrees/")?;
    Some(gitdir[..at].to_string())
}

fn size_of(folder: &Path) -> u64 {
    let out = std::process::Command::new("du").arg("-sk").arg(folder).output();
    out.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1 << 20))
}

/// The move's three steps to the other machine: where each folder lands, the folders, then the task. Its new id.
async fn send(
    zerod: &Zerod, id: &str, key: &str, folders: &[Folder], conversation: &crate::model::Conversation, args: &Value,
) -> Result<String, String> {
    let ask = |op: &'static str, args: Value| crate::federation::ask_peer(zerod, key, op, args, STEP);
    let mv = crate::noise::random::<8>().iter().map(|b| format!("{b:02x}")).collect::<String>();
    let home = zerod.daemon.user_folder();
    let begun =
        ask("peerMoveBegin", json!({"move": mv, "folders": folders, "cwd": conversation.cwd, "home": home, "path": args["path"]})).await?;
    let landed: Vec<String> =
        serde_json::from_value(begun["to"].clone()).map_err(|_| "The other machine didn't say where it puts the folders")?;
    let staging = zerod.daemon.home().join("moving").join(&mv);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let sent = async {
        for (n, folder) in folders.iter().enumerate() {
            let tar = staging.join(format!("{n}.tar"));
            pack(Path::new(&folder.from), &tar)?;
            let data = std::fs::read(&tar).map_err(|e| e.to_string())?;
            for (part, chunk) in data.chunks(PART).enumerate() {
                ask("peerMovePart", json!({"move": mv, "folder": n, "part": part, "data": crate::images::base64(chunk)})).await?;
            }
            if data.is_empty() {
                ask("peerMovePart", json!({"move": mv, "folder": n, "part": 0, "data": ""})).await?;
            }
        }
        Ok::<(), String>(())
    }
    .await;
    let _ = std::fs::remove_dir_all(&staging);
    sent?;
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
            "id": member.id, "parent": member.parent, "cwd": member.cwd, "task": zerod.daemon.moving(&member.id)?,
            "follows": follows, "schedules": zerod.daemon.schedules(Some(&member.id)), "queued": zerod.daemon.waiting_words(&member.id),
        }));
    }
    let finish = json!({
        "move": mv, "tasks": tasks, "servers": servers(zerod, conversation), "from": crate::tunnel::mac_name(), "landed": landed,
    });
    // Asked again once if no answer came: the other machine answers a move it finished with the same task.
    let done = match ask("peerMoveFinish", finish.clone()).await {
        Err(why) if why.ends_with("didn't answer") => ask("peerMoveFinish", finish).await?,
        other => other?,
    };
    done["session"].as_str().map(String::from).ok_or_else(|| "The other machine didn't say which task it made".into())
}

/// `folder`'s whole tree, its repo too, as a tar file: entries relative to it.
fn pack(folder: &Path, tar: &Path) -> Result<(), String> {
    let out = std::process::Command::new("tar").arg("-cf").arg(tar).arg("-C").arg(folder).arg(".").output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("{} didn't pack: {}", folder.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

/// The MCP servers the task gets here, each with its values as the task is given them: kept in the file there (the
/// other machine may have no Keychain). A value its command fetches stays its command's.
fn servers(zerod: &Zerod, conversation: &crate::model::Conversation) -> Vec<McpServer> {
    let workspace = zerod.daemon.workspace_of(conversation);
    zerod
        .daemon
        .mcp_servers
        .for_workspace(&workspace)
        .into_iter()
        .map(|mut server| {
            let resolved = server.resolve(&crate::mcp_servers::keychain);
            for (values, given) in [(&mut server.env, &resolved.env), (&mut server.headers, &resolved.headers)] {
                for value in values.iter_mut().filter(|v| v.from != Source::Command) {
                    value.value = given.iter().find(|(name, _)| *name == value.name).map(|(_, v)| v.clone());
                    value.from = Source::File;
                }
            }
            server
        })
        .collect()
}

/// A move's steps as the other machine asks them (tunnel::peer_op), from the linked Mac `key` alone, and only while
/// trust between the two is in effect.
pub async fn peer(zerod: &Zerod, key: &str, op: &str, args: &Value) -> Result<Value, String> {
    let device = zerod.integrations.devices.list().into_iter().find(|d| d.key == key).ok_or("No such device")?;
    if !device.in_effect() {
        return Err(format!(
            "This machine takes a task from {} only when trust is in effect: trust each machine on the other (Devices)",
            device.name
        ));
    }
    let mv = args["move"].as_str().filter(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("Which move?")?;
    let staging = zerod.daemon.home().join("moving").join(mv);
    match op {
        "peerMoveBegin" => begin(zerod, &staging, args),
        "peerMovePart" => {
            let n = args["folder"].as_u64().ok_or("Which folder?")?;
            let data = crate::images::unbase64(args["data"].as_str().unwrap_or("")).ok_or("Not base64")?;
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(staging.join(format!("{n}.tar")))
                .map_err(|_| "No such move: begin it first".to_string())?;
            std::io::Write::write_all(&mut file, &data).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "peerMoveFinish" => finish(zerod, &staging, args).await,
        other => Err(format!("Unknown peer op {other}")),
    }
}

/// Where each folder lands here, and the task's folder; refused when one is there with something in it.
fn begin(zerod: &Zerod, staging: &Path, args: &Value) -> Result<Value, String> {
    let folders: Vec<Folder> = serde_json::from_value(args["folders"].clone()).map_err(|e| format!("Not a move: {e}"))?;
    let (home, path) = (args["home"].as_str().unwrap_or(""), args["path"].as_str().filter(|p| !p.is_empty()));
    let place = |from: &str| -> Result<PathBuf, String> {
        if let Some(path) = path {
            let name = Path::new(from).file_name().ok_or_else(|| format!("{from} has no name to land as"))?;
            return Ok(Path::new(path).join(name));
        }
        let within =
            Path::new(from).strip_prefix(home).map_err(|_| format!("{from} is outside the home folder there: say where with --path"))?;
        Ok(zerod.daemon.user_folder().join(within))
    };
    let mut to = vec![];
    for folder in &folders {
        let landing = place(&folder.from)?;
        if landing.components().any(|c| matches!(c, std::path::Component::ParentDir)) || !landing.is_absolute() {
            return Err(format!("{} isn't a place to put it", landing.display()));
        }
        if std::fs::read_dir(&landing).is_ok_and(|mut entries| entries.next().is_some()) || landing.is_file() {
            return Err(format!(
                "{} is there already and has something in it: nothing moved. Pick another place with --path",
                landing.display()
            ));
        }
        to.push(landing.to_string_lossy().into_owned());
    }
    std::fs::create_dir_all(staging).map_err(|e| e.to_string())?;
    std::fs::write(staging.join("begun.json"), json!({"folders": folders, "to": to, "cwd": args["cwd"]}).to_string())
        .map_err(|e| e.to_string())?;
    Ok(json!({"to": to}))
}

/// The folders unpacked where they land, worktrees joined to their main repos again, and the task made: once. Asked
/// again, the task it made.
async fn finish(zerod: &Zerod, staging: &Path, args: &Value) -> Result<Value, String> {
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
    let to_all = to.clone();
    let landing = |from: &str| folders.iter().zip(&to_all).find(|(f, _)| f.from == from).map(|(_, to)| to.clone());
    for (n, (folder, to)) in folders.iter().zip(&to).enumerate() {
        if std::fs::read_dir(to).is_ok_and(|mut entries| entries.next().is_some()) {
            return Err(format!("{to} is there already and has something in it: nothing moved. Pick another place with --path"));
        }
        std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
        let out = std::process::Command::new("tar")
            .arg("-xf")
            .arg(staging.join(format!("{n}.tar")))
            .arg("-C")
            .arg(to)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("{} didn't unpack: {}", folder.from, String::from_utf8_lossy(&out.stderr).trim()));
        }
    }
    // A worktree's links name its old place, both ways: its main repo, moved too, repairs them.
    for (folder, to) in folders.iter().zip(&to) {
        if let Some(main) = folder.main.as_deref().and_then(|m| landing(m).or_else(|| within(&folders, &to_all, m))) {
            let _ = crate::git::on_task_tree(Path::new(&main), &["worktree", "repair", to]).output();
        }
    }
    let cwd = begun["cwd"].as_str().unwrap_or("");
    let new_cwd = within(&folders, &to, cwd).unwrap_or_else(|| to.first().cloned().unwrap_or_default());
    let tasks = args["tasks"].as_array().filter(|t| !t.is_empty()).ok_or("Not a move: no task in it")?;
    // Each task made here, its worker's lead by its new id; a worker's folder where it landed, else its lead's.
    let (mut made_here, mut not_followed) = (std::collections::HashMap::<String, String>::new(), vec![]);
    for task in tasks {
        let moved: Moved = serde_json::from_value(task["task"].clone()).map_err(|e| format!("Not a task: {e}"))?;
        let parent = task["parent"].as_str().and_then(|p| made_here.get(p)).cloned();
        let here = match parent {
            None => new_cwd.clone(),
            Some(_) => within(&folders, &to, task["cwd"].as_str().unwrap_or("")).unwrap_or_else(|| new_cwd.clone()),
        };
        std::fs::create_dir_all(&here).map_err(|e| e.to_string())?;
        let id = zerod.daemon.take_moved(moved, &here, parent.as_deref())?;
        for schedule in serde_json::from_value::<Vec<crate::schedules::Schedule>>(task["schedules"].clone()).unwrap_or_default() {
            let _ = zerod.daemon.schedule(&id, schedule.at, &schedule.text);
        }
        for follow in task["follows"].as_array().into_iter().flatten() {
            let topic = follow["topic"].as_str().unwrap_or("");
            let about = serde_json::from_value(follow["about"].clone()).unwrap_or_default();
            if zerod.following.follow(&id, topic, follow["mine"] == true, about).await.is_err() {
                not_followed.push(topic.to_string())
            }
        }
        zerod.daemon.carry_words(&id, serde_json::from_value(task["queued"].clone()).unwrap_or_default());
        made_here.insert(task["id"].as_str().unwrap_or("").to_string(), id);
    }
    let id = made_here.get(tasks[0]["id"].as_str().unwrap_or("")).cloned().ok_or("Not a move: its lead is missing")?;
    let workspace = zerod.daemon.get(&id).map(|c| zerod.daemon.workspace_of(&c)).unwrap_or_default();
    let mut kept_here = vec![];
    let carried: Vec<McpServer> = serde_json::from_value(args["servers"].clone()).unwrap_or_default();
    for mut server in carried {
        if zerod.daemon.mcp_servers.list().iter().any(|s| s.name.eq_ignore_ascii_case(&server.name)) {
            kept_here.push(server.name);
            continue;
        }
        server.id = String::new();
        if !server.workspaces.is_empty() {
            server.workspaces = vec![workspace.clone()]
        }
        zerod.daemon.mcp_servers.save(server)?;
    }
    let made = json!({"session": id, "workers": made_here.len() - 1});
    std::fs::write(&done, made.to_string()).map_err(|e| e.to_string())?;
    for n in 0..folders.len() {
        let _ = std::fs::remove_file(staging.join(format!("{n}.tar")));
    }
    let first = first_words(args["from"].as_str().unwrap_or("the other machine"), &folders, &to, cwd, &new_cwd, &kept_here, &not_followed);
    // Its workers told where their paths went, for when their lead next writes to them.
    for worker in made_here.values().filter(|w| **w != id) {
        let _ = zerod.daemon.notify(worker, &first);
    }
    // Started after the answer: a start can wait on a remote MCP server's sign-in, and the move is done once the task is.
    let (starting, task) = (zerod.clone(), id.clone());
    tokio::spawn(async move { starting.daemon.notify_and_start(&task, "zero", &first).await });
    Ok(made)
}

/// `path` as it is here: under the folder it was in, where that folder landed.
fn within(folders: &[Folder], to: &[String], path: &str) -> Option<String> {
    folders.iter().zip(to).find_map(|(f, to)| {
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
