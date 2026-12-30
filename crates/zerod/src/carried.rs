//! The check a graceful restart makes of itself (`zerod restart`): what was live as zerod became the new build, recorded
//! just before the exec; and once the new one is up, whatever of that it didn't carry over, judged by the processes
//! themselves where there are any (on 2026-12-24 a restart said "5 process(es) handed over" as every agent died).

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ask::{AskKind, AskState};
use crate::daemon::Daemon;
use crate::inbox::Inbox;

/// What was live, as the zerod before left it.
const RECORD: &str = "restart-live.json";
/// The check of it, once made.
const CHECKED: &str = "restart-checked.json";

#[derive(Serialize, Deserialize, Default)]
pub struct Live {
    /// The restart's own id: the pid is the same before and after.
    pub id: String,
    /// Each agent handed over: its task and pid.
    pub agents: Vec<(String, i32)>,
    /// Each run under way: its ask.
    pub runs: Vec<String>,
    /// Each watch, of a command or a file.
    pub watches: Vec<String>,
    /// Each dev server running.
    pub servers: Vec<String>,
    /// Each listening socket left open across the exec (ipc::handed).
    pub listeners: Vec<String>,
}

/// Just before the exec: what's live, for the new zerod to check.
pub fn record(daemon: &Daemon, inbox: &Inbox, id: &str, handed: &[String]) {
    let live = Live {
        id: id.into(),
        agents: handed.iter().filter_map(|task| Some((task.clone(), daemon.session(task).ok()?.pid()?))).collect(),
        runs: inbox
            .open_asks()
            .into_iter()
            .filter(|a| a.kind == AskKind::Run && a.state == AskState::Running && a.run.is_some())
            .map(|a| a.id)
            .collect(),
        watches: daemon.watches(None).into_iter().map(|w| w.id).collect(),
        servers: daemon.servers.all().into_iter().filter(|s| daemon.servers.alive(s)).map(|s| s.id).collect(),
        #[cfg(unix)]
        listeners: crate::ipc::handed::names(),
        #[cfg(not(unix))]
        listeners: vec![],
    };
    let _ = std::fs::remove_file(daemon.home().join(CHECKED));
    let _ = std::fs::write(daemon.home().join(RECORD), serde_json::to_vec(&live).unwrap_or_default());
}

/// Once the new zerod is up: what the one before recorded, each judged carried over or not. None when nothing was
/// recorded (no restart, or a build from before this check).
pub fn check(daemon: &Daemon, inbox: &Inbox) -> Option<Value> {
    let file = daemon.home().join(RECORD);
    let live: Live = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
    let _ = std::fs::remove_file(&file);
    let name = |task: &str| daemon.summary(task).map(|c| crate::bridge::label(&c)).unwrap_or_else(|| task.to_string());
    let mut lost = vec![];
    for (task, pid) in &live.agents {
        // Attached here to the very process it had, and that process alive: taken over, not started again.
        let session = daemon.session(task).ok();
        // A zombie (status 5) is no agent: it ended unreaped.
        let running = crate::uses::info(*pid).is_some_and(|i| i.status != 5);
        let kept = session.as_ref().is_some_and(|s| s.is_attached() && s.pid() == Some(*pid)) && running;
        if !kept {
            lost.push(format!("{}'s agent (pid {pid}) wasn't taken over", name(task)))
        }
    }
    for id in &live.runs {
        match inbox.ask(id) {
            Some(ask) if ask.status.as_deref() != Some("lost") => {}
            _ => lost.push(format!("the run {id} was lost")),
        }
    }
    let followed = daemon.carried_watches();
    for id in live.watches.iter().filter(|id| !followed.contains(id)) {
        lost.push(format!("the watch {id} isn't followed"))
    }
    for id in &live.servers {
        if !daemon.servers.get(id).is_some_and(|s| daemon.servers.alive(&s)) {
            lost.push(format!("the dev server {id} isn't running"))
        }
    }
    #[cfg(unix)]
    let adopted = crate::ipc::handed::adopted();
    #[cfg(not(unix))]
    let adopted: Vec<String> = vec![];
    for name in live.listeners.iter().filter(|n| !adopted.contains(n)) {
        lost.push(format!("{name} was opened again, not carried over: connections to it were refused meanwhile"))
    }
    let checked = json!({
        "id": live.id, "state": "done", "lost": lost,
        "agents": live.agents.len(), "runs": live.runs.len(), "watches": live.watches.len(),
        "servers": live.servers.len(), "listeners": live.listeners.len(),
    });
    let _ = std::fs::write(daemon.home().join(CHECKED), serde_json::to_vec(&checked).unwrap_or_default());
    Some(checked)
}

/// The last restart's check, for `restartStatus`: done, pending (recorded, not yet checked), or null.
pub fn last(home: &Path) -> Value {
    if let Some(checked) = std::fs::read(home.join(CHECKED)).ok().and_then(|d| serde_json::from_slice(&d).ok()) {
        return checked;
    }
    std::fs::read(home.join(RECORD))
        .ok()
        .and_then(|d| serde_json::from_slice::<Live>(&d).ok())
        .map_or(Value::Null, |live| json!({"id": live.id, "state": "pending"}))
}

/// `zerod restart`: the graceful restart, then its check printed once the new build has made it. 0 when everything
/// was carried over, 2 when something wasn't, 1 when no check came.
#[cfg(unix)]
pub async fn restart(socket: &Path) -> i32 {
    let Some(answer) = ask(socket, "restart") else {
        eprintln!("zerod: no zerod answers on {}", socket.display());
        return 1;
    };
    let Some(id) = answer["check"].as_str().map(String::from) else {
        println!("zerod: restarting; this build records nothing to check (it's from before the check).");
        return 0;
    };
    // A turn's running command is waited for up to COMMAND_WAIT before the exec.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    while std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let Some(status) = ask(socket, "restartStatus") else { continue };
        let last = &status["last"];
        if last["id"] != id.as_str() || last["state"] != "done" {
            continue;
        }
        let counts = ["agents", "runs", "watches", "servers", "listeners"].map(|k| format!("{} {k}", last[k].as_u64().unwrap_or(0)));
        let lost: Vec<&str> = last["lost"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if lost.is_empty() {
            println!("zerod: restarted; carried over everything: {}.", counts.join(", "));
            return 0;
        }
        println!("zerod: restarted, but not everything was carried over (of {}):", counts.join(", "));
        for line in lost {
            println!("- {line}")
        }
        return 2;
    }
    eprintln!("zerod: the restart wasn't checked within 5 minutes; is zerod up? (journalctl or ~/.zero/zerod/zerod.log)");
    1
}

/// One request on zerod's socket, its result.
#[cfg(unix)]
fn ask(socket: &Path, op: &str) -> Option<Value> {
    use std::io::{BufRead, Write};
    let mut stream = std::os::unix::net::UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(10))).ok()?;
    writeln!(stream, "{}", json!({"id": 1, "op": op})).ok()?;
    let lines = std::io::BufReader::new(stream).lines();
    lines
        .map_while(Result::ok)
        .find_map(|line| serde_json::from_str::<Value>(&line).ok().filter(|v| v["id"] == 1))
        .map(|v| v["result"].clone())
}
