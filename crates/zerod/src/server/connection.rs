//! The socket's connections: requests read and answered, and what a connection follows (sessions, the inbox, the
//! board and notices) pushed to it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc};

use super::{RECENT, Request, Zerod, handle};
use crate::daemon::Daemon;
use crate::inbox::InboxEvent;

/// Serves until the listener fails. The socket is the owner's only: whoever can write to it runs agents.
pub async fn serve(zerod: Zerod, socket: PathBuf) -> std::io::Result<()> {
    let inbox = Arc::downgrade(&zerod.inbox);
    zerod.daemon.note_with(Box::new(move |id, text| match inbox.upgrade() {
        Some(inbox) => inbox.with_open_asks(id, text),
        None => text,
    }));
    zerod.integrations.tell_damaged(&zerod.inbox);
    crate::moving::on_cards(&zerod);
    super::notes::on_loop_cards(&zerod);
    crate::federation::agents_across(&zerod);
    let starting = zerod.clone();
    zerod.browsers.set_zero_browser_starter(Arc::new(move || super::browser::start_zero_browser(&starting)));
    // The devices' tunnel (tunnel.rs), once the app hands it over. Zero Dev's and the standalone's have no devices' tunnel.
    if !crate::own::isolated() {
        tokio::spawn(crate::tunnel::run(zerod.clone()));
    }
    // The standalone pushes too (to the iPhone app's page, through its own relay); Zero Dev never to the user's phone.
    if !cfg!(feature = "dev") {
        tokio::spawn(crate::alerts::run(zerod.clone()));
    }
    let mut listener = crate::ipc::Listener::bind(&socket).await?;
    loop {
        let (stream, token) = next_connection(&mut listener).await;
        tokio::spawn(lines(zerod.clone(), stream, token, None, false, false, None));
    }
}

/// The next connection, however long that takes. A failed accept (out of descriptors, a client gone before it was
/// taken) passes: a listener that gave up on one left its socket on disk with nothing answering, until a restart.
pub(crate) async fn next_connection(listener: &mut crate::ipc::Listener) -> (crate::ipc::Stream, crate::ipc::Token) {
    loop {
        match listener.accept().await {
            Ok(accepted) => return accepted,
            Err(error) => {
                eprintln!("zerod: couldn't accept a connection: {error}");
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    }
}

/// One more connection, served as the listener's are: Zero Browser's end of its socket pair. A plain function, so a
/// request's handling can start one (an async one there would make the two futures' types depend on each other).
#[cfg(unix)]
pub(super) fn serve_one(zerod: Zerod, stream: tokio::net::UnixStream) {
    let token = crate::peer::audit_token(std::os::fd::AsRawFd::as_raw_fd(&stream));
    tokio::spawn(lines(zerod, stream, token, None, false, false, None));
}

/// The ops agents' tools send (the agents' `zero`, its MCP server): all the agents' socket answers.
pub(crate) const AGENT_OPS: &[&str] = &[
    // A commit signed by the linked machine with the agents' key (git.rs `sign_command`).
    "gitSign",
    "issue",
    "send",
    "notify",
    "start",
    "spawn",
    "label",
    "place",
    "table",
    "attr",
    "expect",
    "wait",
    "result",
    "archive",
    // `zero archive`: its own task once its turn ends, its workers, and another task only once it is done.
    "archiveTasks",
    // To another machine: a card for the user, whose Yes moves it (moving::propose).
    "move",
    "pause",
    "unpause",
    "workers",
    "adopt",
    "detach",
    "migrate",
    "openTerminal",
    "list",
    "board",
    "subscribe",
    "workspaces",
    "loops",
    "loop",
    "usage",
    "mesh",
    "machines",
    "follow",
    "unfollow",
    "following",
    "watch",
    "watchFile",
    "watches",
    "serverStart",
    // One heavy run at a time on this machine (heavy.rs): a place in line, and the line.
    "heavy",
    "heavyQueue",
    "serverExpose",
    "servers",
    "serverLogs",
    "serverRestart",
    "serverStop",
    "serverCa",
    "unwatch",
    "schedule",
    "schedules",
    "unschedule",
    "remind",
    "later",
    "browserCall",
    "agentAsk",
    "slack",
    "linear",
    "pad",
    "desktopCall",
    "login",
    "loginCode",
    "loginWait",
];

/// `request` as the agents' socket answers it for `task` (serve_agents): one of the agents' ops; a message to any task,
/// from itself; a task of its own tree (itself and the workers under it) where an op names another; otherwise as
/// itself.
fn as_agent(daemon: &Daemon, task: &str, request: &mut super::Request) -> Result<(), String> {
    let outside = || "An agent acts on its own task and the workers under it only".to_string();
    // What it has zerod run (a watch's command) runs within its own limits (process::limits_of).
    request.task = true;
    match request.op.as_str() {
        op if !AGENT_OPS.contains(&op) => return Err(format!("{op} isn't one of the agents' ops: ask the user (zero ask)")),
        "notify" => {
            request.from = Some(task.into());
            return Ok(());
        }
        // By its id or the name its lead gave it (`zero close "Reviewer"`), on the board or put away since.
        "result" | "archive" | "openTerminal" => {
            let named = request.session.clone().unwrap_or_else(|| task.into());
            request.session = Some(daemon.own(task, &named).ok_or_else(outside)?);
            return Ok(());
        }
        "pause" | "unpause" | "wait" if !request.sessions.iter().flatten().all(|id| daemon.under(task, id)) => return Err(outside()),
        "adopt" | "detach"
            if request.thread.as_deref().is_some_and(|thread| daemon.session(thread).is_ok() && !daemon.under(task, thread)) =>
        {
            return Err(outside());
        }
        _ => {}
    }
    if request.session.as_ref().is_some_and(|session| session != task) {
        return Err("An agent speaks for its own task only".into());
    }
    request.session = Some(task.into());
    Ok(())
}

/// The standalone's agents' socket (F1, build-dev/web/agent-safety.md): their one way to zerod, as their profile refuses
/// zerod.sock (seatbelt.rs). A connection speaks for the task its peer runs inside (Daemon::task_of), with the agents'
/// ops only; a peer inside no task, such as a process that left its task's tree, is answered nothing.
pub async fn serve_agents(zerod: Zerod, socket: PathBuf) -> std::io::Result<()> {
    let mut listener = crate::ipc::Listener::bind(&socket).await?;
    loop {
        let (mut stream, token) = next_connection(&mut listener).await;
        let zerod = zerod.clone();
        tokio::spawn(async move {
            match zerod.daemon.task_of(token) {
                Some(task) => lines(zerod, stream, token, None, false, false, Some(task)).await,
                None => {
                    // Its first request read before the answer, so the refusal isn't lost to a write on a closed socket.
                    let mut first = String::new();
                    let (read, mut write) = tokio::io::split(&mut stream);
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), BufReader::new(read).read_line(&mut first)).await;
                    let id = serde_json::from_str::<Value>(&first).ok().and_then(|v| v.get("id").cloned()).unwrap_or(Value::Null);
                    let error = "The agents' socket answers a Zero task's own tools, run inside it";
                    let _ = write.write_all(format!("{}\n", json!({"id": id, "ok": false, "error": error})).as_bytes()).await;
                }
            }
        });
    }
}

/// A device's link through the tunnel (tunnel.rs), its key known from the handshake: bound to it before its first
/// line, as asDevice binds one of the app's. `here`: the extension's link on this machine's loopback.
pub(crate) async fn serve_device<S: AsyncRead + AsyncWrite + Send + 'static>(zerod: Zerod, stream: S, key: String, here: bool) {
    // Through the tunnel: the relay's or the direct path's link, from a device elsewhere, or the extension's from here.
    lines(zerod, stream, None, Some(key), false, !here, None).await
}

/// A browser's socket on the web bridge (web.rs), its key proved: `sealed` when the bridge listens on loopback only,
/// so what the browser types never left this machine (devices::TYPED).
pub(crate) async fn serve_browser<S: AsyncRead + AsyncWrite + Send + 'static>(zerod: Zerod, stream: S, key: String, sealed: bool) {
    // The bridge's loopback listener is this Mac's page; its tailnet one (Tailscale Serve) a device elsewhere.
    lines(zerod, stream, None, Some(key), sealed, !sealed, None).await
}

/// What a connection started and attached: its tasks stopped and its browser, desktop and app let go when it's dropped,
/// at its loop's end or when the tunnel aborts it as a device's link ends (a dropped JoinHandle doesn't stop its task).
struct Held {
    zerod: Zerod,
    subscription: Option<tokio::task::JoinHandle<()>>,
    inbox: Option<tokio::task::JoinHandle<()>>,
    feed: Option<tokio::task::JoinHandle<()>>,
    mirrored: Option<tokio::task::JoinHandle<()>>,
    calls: Vec<tokio::task::JoinHandle<()>>,
    watching: HashMap<String, tokio::task::JoinHandle<()>>,
    browser: Option<String>,
    desktop: Option<u64>,
    serving: Option<u64>,
    /// Its place in the line of heavy runs (heavy.rs), given up as it closes.
    heavy: Option<crate::heavy::Ticket>,
}

impl Held {
    fn new(zerod: &Zerod) -> Held {
        Held {
            zerod: zerod.clone(),
            subscription: None,
            inbox: None,
            feed: None,
            mirrored: None,
            calls: vec![],
            watching: HashMap::new(),
            browser: None,
            desktop: None,
            serving: None,
            heavy: None,
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let tasks = [self.subscription.take(), self.inbox.take(), self.feed.take(), self.mirrored.take()];
        for task in tasks.into_iter().flatten().chain(self.calls.drain(..)).chain(self.watching.drain().map(|(_, t)| t)) {
            task.abort()
        }
        if let Some(browser) = self.browser.take() {
            self.zerod.browsers.detach(&browser)
        }
        if let Some(desktop) = self.desktop.take() {
            self.zerod.desktop.detach(desktop)
        }
        if let Some(serving) = self.serving.take() {
            self.zerod.integrations.tunnel.detach_app(serving)
        }
    }
}

async fn lines<S: AsyncRead + AsyncWrite + Send + 'static>(
    zerod: Zerod, stream: S, token: Option<[u32; 8]>, device: Option<String>, sealed: bool, remote: bool, task: Option<String>,
) {
    // Whether the peer may make the app's own ops: asked once, the first time it makes one.
    let mut app: Option<bool> = None;
    // The device this connection is for, by its key: the tunnel's, or the one Zero.app says (asDevice) before anything
    // else. Set once.
    let bound: Arc<std::sync::OnceLock<String>> = Arc::default();
    let mut first = device.is_none();
    // A link through the tunnel, its key proved by the handshake: the only connection a peer op is answered on.
    let linked = device.is_some();
    if let Some(key) = device {
        let _ = bound.set(key);
    }
    let mut devices = zerod.integrations.devices.subscribe();
    let (read, mut write) = tokio::io::split(stream);
    let (out, mut lines_out) = mpsc::unbounded_channel::<Value>();
    let (scrubbing, devices_now) = (bound.clone(), zerod.integrations.clone());
    let writer = tokio::spawn(async move {
        while let Some(mut message) = lines_out.recv().await {
            // A device's, by its level as it is now; a device gone is sent nothing more.
            if let Some(key) = scrubbing.get() {
                let Some(level) = devices_now.devices.level(key) else { break };
                crate::devices::scrub_event(level, &mut message)
            }
            let mut line = serde_json::to_vec(&message).unwrap_or_default();
            line.push(b'\n');
            if write.write_all(&line).await.is_err() {
                break;
            }
        }
    });
    // What it starts and attaches, let go however it ends (Held's drop).
    let mut held = Held::new(&zerod);
    // A Mac's link is answered with this Mac's own tasks only: nothing it mirrors goes round.
    let mac_link = linked
        && bound
            .get()
            .is_some_and(|key| zerod.integrations.devices.list().iter().any(|d| &d.key == key && d.kind == crate::devices::Kind::Mac));
    // A lazy subscription's sessions as it has them, by seq: one fetched whole (`recent`) counts as sent.
    let known: Arc<Mutex<HashMap<String, u64>>> = Arc::default();
    // The tasks this connection opened (`recent`) and hasn't left (`leave`).
    let opened: Arc<Mutex<std::collections::HashSet<String>>> = Arc::default();
    // The other Macs' sessions this client opened, by the seq it has (federation::serve).
    let open: Arc<Mutex<HashMap<String, u64>>> = Arc::default();
    let mut lines = BufReader::new(read).lines();
    // This connection, for the terminal it has (terminal.rs), and the passkey challenge it was last given, used once.
    let connection = crate::terminal::Connection::new(&zerod.terminals);
    let mut challenge = None;
    // The devices as this connection last knew them: one added or removed is told to every device's (the standalone).
    let mut paired = zerod.integrations.devices.list();
    // The shared state (shared.rs), told to a linked Mac as it changes here, once it gave its own whole (`peerState`
    // full): the Mac that dialed hears this side's too, as answers to a `peerState` it never asked. The seq it has.
    let mut state = zerod.daemon.shared.subscribe();
    let mut gave: Option<u64> = None;
    // A linked Mac's peer ops, answered in order off this loop (`peer_lane`): its sign-ins, and the rest.
    let mut lanes: (Option<PeerLane>, Option<PeerLane>) = (None, None);
    let give = |gave: &mut Option<u64>| {
        let (Some(since), Some(key)) = (*gave, bound.get()) else { return };
        let Some((parts, now)) = crate::tunnel::state_parts(&zerod, key, since) else { return };
        for entries in parts {
            let _ = out.send(json!({"id": "state", "ok": true, "result": entries}));
        }
        *gave = Some(now);
    };
    loop {
        let line = tokio::select! {
            line = lines.next_line() => match line { Ok(Some(line)) => line, _ => break },
            _ = state.changed(), if mac_link => {
                give(&mut gave);
                continue
            }
            // A device's level changed, or it's gone: removed, its connections close.
            changed = devices.changed(), if bound.get().is_some() => {
                if changed.is_err() || bound.get().is_some_and(|key| zerod.integrations.devices.level(key).is_none()) {
                    writer.abort();
                    break;
                }
                // In an isolated build for now: Zero itself tells its devices nothing new.
                if !crate::own::isolated() {
                    continue;
                }
                // Only what `devices` lists to this device: a browser's browsers and phones, and Macs on the page on this
                // machine (tunnel::browsers_pairing).
                let devices = &zerod.integrations.devices;
                let own = bound.get().map(|key| (devices.kind(key), devices.level(key)));
                let lists = matches!(own, Some((Some(crate::devices::Kind::Browser), Some(level))) if crate::devices::grants(crate::devices::Kind::Browser, level, "devices"));
                let now = devices.list();
                let told = |change: &str, d: &crate::devices::Device| json!({"event": "device", "change": change, "name": d.name, "kind": d.kind, "at": crate::now()});
                let shown = |_: &&crate::devices::Device| lists;
                for device in now.iter().filter(|d| !paired.iter().any(|k| k.key == d.key)).filter(shown) {
                    let _ = out.send(told("added", device));
                }
                for device in paired.iter().filter(|k| !now.iter().any(|d| d.key == k.key)).filter(shown) {
                    let _ = out.send(told("removed", device));
                }
                paired = now;
                continue
            }
        };
        // An unknown provider is refused here, as a bad request: zerod only starts what it has an adapter for. The
        // refusal keeps the request's id when there is one, so the client knows which request it was.
        let mut request: Request = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(error) => {
                let id = serde_json::from_str::<Value>(&line).ok().and_then(|v| v.get("id").cloned()).unwrap_or(Value::Null);
                let _ = out.send(json!({"id": id, "ok": false, "error": format!("Not a request: {error}")}));
                continue;
            }
        };
        // Who asks, by the kernel's word: `askpass` gives a password to sudo's helper alone (Runs::sudos_helper).
        request.peer = token;
        // That an agent asked is another Mac's zerod's word alone, over its link: never a client's own.
        if !mac_link {
            request.agent_asked = None
        }
        let was_first = std::mem::replace(&mut first, false);
        // A lead's worker on another machine (`zero spawn --on`), by its suffixed id (or its name, to read or close
        // it): read, waited on and closed there, which says whether it's that lead's.
        let worker = task
            .as_ref()
            .filter(|_| matches!(request.op.as_str(), "result" | "archive"))
            .and_then(|task| crate::federation::worker_elsewhere(&zerod, task, request.session.as_deref()?));
        if let Some(task) = task.clone()
            && (worker.is_some()
                || matches!(request.op.as_str(), "wait" | "pause" | "unpause")
                    && crate::federation::names_elsewhere(&zerod, request.session.iter().chain(request.sessions.iter().flatten())))
        {
            let (zerod, out, id) = (zerod.clone(), out.clone(), request.id.clone());
            tokio::spawn(async move {
                let worker = worker.unwrap_or_default();
                let answer = match request.op.as_str() {
                    "result" => crate::federation::result_elsewhere(&zerod, &task, &worker).await,
                    "archive" => crate::federation::close_elsewhere(&zerod, &task, &worker).await,
                    // Its workers on another machine paused or unpaused there, which says whether each is its own.
                    op @ ("pause" | "unpause") => {
                        crate::federation::pause_elsewhere(&zerod, &task, op, request.sessions.clone().unwrap_or_default()).await
                    }
                    _ => {
                        let (ids, any, timeout) = (request.sessions.unwrap_or_default(), request.any.unwrap_or(false), request.timeout);
                        crate::federation::wait_elsewhere(&zerod, &task, ids, any, timeout.unwrap_or(30 * 60)).await
                    }
                };
                let _ = out.send(match answer {
                    Ok(result) => json!({"id": id, "ok": true, "result": result}),
                    Err(error) => json!({"id": id, "ok": false, "error": error}),
                });
            });
            continue;
        }
        // The agents' socket (serve_agents): its task's own tools, as that task; a session named is only a claim.
        if let Some(task) = &task
            && let Err(error) = as_agent(&zerod.daemon, task, &mut request)
        {
            let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
            continue;
        }
        if mac_link {
            request.macs = None
        }
        if crate::devices::PEER_OPS.contains(&request.op.as_str()) {
            let mac = bound.get().filter(|key| {
                linked && zerod.integrations.devices.list().iter().any(|d| &&d.key == key && d.kind == crate::devices::Kind::Mac)
            });
            // A wait (`zero wait` of a lead's worker here) and a browser call (a page, the user's card) hold no link:
            // answered when they're done, off this loop.
            if let Some(key) = mac.cloned()
                && match request.op.as_str() {
                    "peerAgent" => request.args.as_ref().is_some_and(|args| args["op"] == "wait"),
                    other => matches!(other, "peerBrowser" | "peerStream"),
                }
            {
                let (zerod, out, id, args) = (zerod.clone(), out.clone(), request.id.clone(), request.args.clone().unwrap_or_default());
                let op = request.op.clone();
                tokio::spawn(async move {
                    let _ = out.send(match crate::tunnel::peer_op(&zerod, &key, &op, &args).await {
                        Ok(result) => json!({"id": id, "ok": true, "result": result}),
                        Err(error) => json!({"id": id, "ok": false, "error": error}),
                    });
                });
                continue;
            }
            let Some(key) = mac else {
                let error = format!("{} is between paired Macs, over their link", request.op);
                let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                continue;
            };
            // The rest in order, off this loop, which goes on reading the link: a sign-in slow to keep (macOS's
            // security tool) holds up its own lane alone, never a `zero send` or a task opened.
            if request.op != "peerState" {
                let lane = match request.op.as_str() {
                    "peerSignIns" => &mut lanes.0,
                    _ => &mut lanes.1,
                };
                let lane = lane.get_or_insert_with(|| peer_lane(&zerod, key, &out));
                let _ = lane.send((request.id.clone(), request.op.clone(), request.args.clone().unwrap_or_default()));
                continue;
            }
            let answer = crate::tunnel::peer_op(&zerod, key, &request.op, request.args.as_ref().unwrap_or(&Value::Null)).await;
            let _ = out.send(match answer {
                Ok(result) => json!({"id": request.id, "ok": true, "result": result}),
                Err(error) => json!({"id": request.id, "ok": false, "error": error}),
            });
            // The first gives the Mac this side's whole state, then what changed since.
            if request.args.as_ref().is_some_and(|a| a["full"] == true) {
                gave = Some(0);
            }
            give(&mut gave);
            continue;
        }
        // `zero login`: a link that pairs a browser with this machine, once, for five minutes, as serve prints, and its
        // console form; for whoever runs `zero` here, a task's agent too (the user, 2026-12-23). Answered to the caller
        // alone, never logged. A device's connection pairs browsers with pairBrowser instead.
        if request.op == "login" && bound.get().is_none() {
            let by = task.clone().or_else(|| zerod.daemon.task_of(token));
            let _ = out.send(match crate::tunnel::login(&zerod, by) {
                Ok(result) => json!({"id": request.id, "ok": true, "result": result}),
                Err(error) => json!({"id": request.id, "ok": false, "error": error}),
            });
            continue;
        }
        // `zero login`'s code, as `gh auth login` gives one (tunnel::login_code), and its wait (tunnel::login_wait): for
        // whoever runs `zero` here, as `login`. Both answered later (the account server, then a browser), off this loop.
        if (request.op == "loginCode" || request.op == "loginWait") && bound.get().is_none() {
            let by = task.clone().or_else(|| zerod.daemon.task_of(token));
            let (zerod, out, id, op) = (zerod.clone(), out.clone(), request.id.clone(), request.op.clone());
            let code = request.args.as_ref().and_then(|a| a["code"].as_str()).unwrap_or("").to_string();
            tokio::spawn(async move {
                let answer = match op.as_str() {
                    "loginCode" => crate::tunnel::login_code(&zerod, by).await,
                    _ => crate::tunnel::login_wait(&zerod, &code).await,
                };
                let _ = out.send(match answer {
                    Ok(result) => json!({"id": id, "ok": true, "result": result}),
                    Err(error) => json!({"id": id, "ok": false, "error": error}),
                });
            });
            continue;
        }
        // A code for Zero for Mac's page (web::BrowserCodes): its signature on this socket alone, never a device's
        // connection (asDevice, the relay's, a page's), whatever its level, nor Zero.app's or an agent's.
        if request.op == "browserCode" {
            let answer = match bound.get().is_none() && (zerod.browser_codes.mac_app)(token) {
                true => json!({"id": request.id, "ok": true, "result": {"code": zerod.browser_codes.mint()}}),
                false => json!({"id": request.id, "ok": false, "error": "Only Zero for Mac pairs its page this way"}),
            };
            let _ = out.send(answer);
            continue;
        }
        // A device's connection: its level as it is now, lowered by a forwarded request's cap, is the only check.
        let mut level = None;
        let mut saving = None;
        if let Some(key) = bound.get() {
            let Some(linked) = zerod.integrations.devices.level(key) else {
                writer.abort();
                break;
            };
            let level = *level.insert(request.cap.map_or(linked, |cap| cap.min(linked)));
            let kind = zerod.integrations.devices.kind(key).unwrap_or(crate::devices::Kind::Mac);
            if !crate::devices::grants_on(kind, level, &request.op) {
                let error = format!("{} isn't open to this device: its level is {level:?}, set on this Mac", request.op);
                let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                continue;
            }
            if let Some(error) = crate::devices::refused_args(&request.op, request.args.as_ref()) {
                let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                continue;
            }
            let browser = kind == crate::devices::Kind::Browser;
            // Who did it, in the note each change leaves: the device's name, where its page is, and the start of its
            // key, as a device names itself (a browser at Work renames itself).
            let by = || {
                let name = zerod.integrations.devices.list().into_iter().find(|d| d.key == *key).map_or("A device".into(), |d| d.name);
                let place = if sealed { "Zero's page on this Mac" } else { "through the relay" };
                format!("{name} ({place}, key {}…)", key.chars().take(6).collect::<String>())
            };
            let note = |text: String| zerod.inbox.note_security("Your devices", text);
            // A terminal on this Mac (terminal.rs): a browser's alone (grants_on), opened only through the relay with its
            // passkey; its output on this connection alone.
            if kind == crate::devices::Kind::Browser
                // Each op named as `request.op == "…"`: the ops-table test (devices.rs) reads them that way.
                && (request.op == "terminals"
                    || request.op == "terminalChallenge"
                    || request.op == "terminalAllow"
                    || request.op == "terminalApprove"
                    || request.op == "terminalForbid"
                    || request.op == "terminalOpen"
                    || request.op == "terminalInput"
                    || request.op == "terminalResize"
                    || request.op == "terminalAck"
                    || request.op == "terminalEnd")
            {
                let args: Value = serde_json::from_str(&line).unwrap_or_default();
                let answer =
                    crate::terminal::op(&zerod, &request.op, &args, key, &by(), remote, sealed, connection.number, &out, &mut challenge)
                        .await;
                let _ = out.send(match answer {
                    Ok(result) => json!({"id": request.id, "ok": true, "result": result}),
                    Err(error) => json!({"id": request.id, "ok": false, "error": error}),
                });
                continue;
            }
            // A note of who reaches this machine dismissed, as any device may: logged, and a line of who did it and
            // what it said is left in the inbox (a plain note: it ages out as any other).
            if request.op == "dismiss"
                && let Some(gone) = request.ask().ok().and_then(|id| zerod.inbox.ask(&id)).filter(|a| a.security)
            {
                let line = format!("{} dismissed the note: {}", by(), gone.body.chars().take(120).collect::<String>());
                eprintln!("zerod: {line}");
                let agent = crate::ask::AgentIdentity { name: "Zero".into(), ..Default::default() };
                let mut said = crate::ask::Ask::new(crate::ask::AskKind::Note, "Your devices", agent, 0);
                said.body = line;
                zerod.inbox.create(said, false);
            }
            // A value typed in (devices::TYPED): what it is for, never the value.
            if browser && request.op == "saveSignIn" && request.signin.as_ref().is_some_and(|s| !s["value"].is_null()) {
                let label = request.signin.as_ref().and_then(|s| s["label"].as_str()).and_then(crate::devices::plain_name);
                note(format!("{} saved a key for {}.", by(), label.unwrap_or("an account".into())));
            }
            if browser && request.op == "connectSlack" {
                note(format!("{} gave Zero a Slack token.", by()));
            }
            if browser && request.op == "claudeSignIn" {
                note(format!("{} started or finished a Claude sign-in on this Mac.", by()));
            }
            // An agent's MCP server approved, as one saved: by its first option, or by words with none (a typed
            // reply approves it too); never by an option that declines.
            if browser
                && matches!(request.op.as_str(), "choose" | "answerAsk" | "reply" | "deliver")
                && request.option.is_none_or(|option| option == 0)
                && let Some(server) = request
                    .ask()
                    .ok()
                    .and_then(|id| zerod.inbox.ask(&id))
                    .filter(|a| a.state == crate::ask::AskState::Waiting)
                    .and_then(|a| a.mcp)
            {
                let server = crate::devices::plain_name(&server.name).unwrap_or("one".into());
                note(format!("{} approved the MCP server {server} an agent proposed: it starts with every task from now on.", by()));
            }
            // An MCP server saved by a browser: noted once it is (below, after the op's answer).
            saving = (browser && request.op == "saveMcpServer").then(|| {
                (
                    request.server.as_ref().and_then(|s| s["name"].as_str()).and_then(crate::devices::plain_name).unwrap_or("one".into()),
                    by(),
                )
            });
            // Another standalone linked as a Mac, from the page on this machine (grants_on): spawned, as pairConfirm
            // waits for the other Mac's user. Never on to the app's own ops: no level but the page's.
            if kind == crate::devices::Kind::Browser && crate::devices::MAC_LINK.contains(&request.op.as_str()) {
                let (zerod, out, id, args) = (zerod.clone(), out.clone(), request.id.clone(), request.args.clone().unwrap_or_default());
                let op = request.op.clone();
                if op != "tunnel" && !(op == "pairConfirm" && args["ok"] != true) {
                    note(format!("{} is linking another Mac to this one ({op}).", by()));
                }
                tokio::spawn(async move {
                    let _ = out.send(match crate::tunnel::macs_pairing(&zerod, &op, &args).await {
                        Ok(result) => json!({"id": id, "ok": true, "result": result}),
                        Err(error) => json!({"id": id, "ok": false, "error": error}),
                    });
                });
                continue;
            }
            // An extension's Unpair: its own device, never another, on any connection (the check doesn't rest on `sealed`).
            if kind == crate::devices::Kind::Extension && request.op == "removeDevice" {
                let answer = if request.key.as_deref() == Some(key) {
                    crate::tunnel::browsers_pairing(&zerod, key, &request.op, Some(key), None)
                } else {
                    Err("An extension removes only itself: remove other devices in Zero's page".into())
                };
                let _ = out.send(match answer {
                    Ok(result) => json!({"id": request.id, "ok": true, "result": result}),
                    Err(error) => json!({"id": request.id, "ok": false, "error": error}),
                });
                continue;
            }
            // A browser's pairing is its own: browsers and phones, and Macs on the page on this machine.
            if kind == crate::devices::Kind::Browser
                && (request.op == "pairBrowser"
                    || request.op == "pairExtension"
                    || request.op == "devices"
                    || request.op == "removeDevice"
                    || request.op == "renameDevice"
                    || request.op == "deviceSsh")
            {
                let (asked, name) = (request.key.as_deref(), request.name.as_deref());
                let named = |key: &str| zerod.integrations.devices.list().into_iter().find(|d| d.key == key).map(|d| d.named());
                let gone = asked.filter(|_| request.op == "removeDevice").and_then(named);
                let answer = crate::tunnel::browsers_pairing(&zerod, key, &request.op, asked, name);
                match (answer.is_ok(), request.op.as_str()) {
                    (true, "pairBrowser") => drop(note(format!("{} made a link that adds a browser to this Mac.", by()))),
                    (true, "pairExtension") => drop(note(format!("{} made a link that adds Zero for Chrome to this Mac.", by()))),
                    (true, "removeDevice") => drop(note(format!("{} removed {}.", by(), gone.unwrap_or("a device".into())))),
                    _ => {}
                }
                let _ = out.send(match answer {
                    Ok(result) => json!({"id": request.id, "ok": true, "result": result}),
                    Err(error) => json!({"id": request.id, "ok": false, "error": error}),
                });
                continue;
            }
            // The standalone tells its page from the start whether it's on a relay and whether this is the loopback bridge.
            if request.op == "hello" && crate::own::isolated() {
                let relay = zerod.integrations.tunnel.keys().is_some();
                let sandbox = crate::seatbelt::sandbox(zerod.daemon.no_sandbox());
                let integrations = super::integrations::links(&zerod.integrations);
                let name = super::machines::own_name(&zerod);
                let said = json!({"version": super::VERSION, "pid": std::process::id(), "relay": relay, "bridge": sealed, "events": super::EVENTS,
                    "sandbox": sandbox, "integrations": integrations, "name": name});
                let _ = out.send(json!({"id": request.id, "ok": true, "result": said}));
                continue;
            }
            // What only this Mac signs for the Zero account: a paired browser's, never a socket's (account.rs).
            if kind == crate::devices::Kind::Browser
                // Each op named as `request.op == "…"`: the ops-table test (devices.rs) reads them that way.
                && (request.op == "accountStatement"
                    || request.op == "accountSecretKey"
                    || request.op == "accountKept"
                    || request.op == "accountKey")
            {
                let asked: Value = serde_json::from_str(&line).unwrap_or_default();
                let (zerod, out, key, id, by) = (zerod.clone(), out.clone(), key.clone(), request.id, by());
                tokio::spawn(async move {
                    // A linked Mac's statement or what it keeps, for attaching it too (tunnel.rs `peerAccount`); never
                    // its Secret Key.
                    let elsewhere = asked["device"].as_str().filter(|_| matches!(request.op.as_str(), "accountStatement" | "accountKept"));
                    let answered = match elsewhere {
                        Some(device) => {
                            let args = json!({"op": request.op, "asked": asked, "by": by});
                            crate::federation::ask_peer(&zerod, device, "peerAccount", args, std::time::Duration::from_secs(30)).await
                        }
                        None => crate::account::op(&zerod, &request.op, &asked, &key, &by).await,
                    };
                    let _ = out.send(match answered {
                        Ok(result) => json!({"id": id, "ok": true, "result": result}),
                        Err(error) => json!({"id": id, "ok": false, "error": error}),
                    });
                });
                continue;
            }
            // A browser that asks to join is admitted by any paired device, with the code its page shows (join.rs):
            // one level (the user, 2026-12-05).
            // Below the top of the table, a sign-in's value isn't given from a device: a key typed in waits for sealing
            // (signin-web.md). A browser reads as Work, so its page is refused on the machine and through the relay
            // alike; a linked Mac gives one, as before.
            if level < crate::devices::Level::Owner
                && request.op == "codexSignIn"
                && request.signin.as_ref().is_some_and(|s| !s["apiKey"].is_null())
            {
                let error = "A key isn't sent from a browser yet: type it on this Mac";
                let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                continue;
            }
            // A value typed in is a browser's alone (devices::TYPED), on the machine or through the relay: never
            // another Mac's or a phone's, whatever their level.
            if request.op == "saveSignIn"
                && kind != crate::devices::Kind::Browser
                && request.signin.as_ref().is_some_and(|s| !s["value"].is_null())
            {
                let error = "A key is typed in Zero's page, never sent by another device";
                let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                continue;
            }
            // A browser's /login starts a new account: a token switched to a folder (signin its id) is Zero.app's.
            if kind == crate::devices::Kind::Browser
                && request.op == "claudeSignIn"
                && request.signin.as_ref().is_some_and(Value::is_string)
            {
                let error = "A browser signs a new account in: switch a token to a browser sign-in in Zero.app";
                let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                continue;
            }
            // A browser types a value for an API key only, never over another kind of account (one's folder goes
            // when its kind changes).
            if kind == crate::devices::Kind::Browser && request.op == "saveSignIn" && !typed_key(&zerod, request.signin.as_ref()) {
                let error = "A browser saves an API key only: sign other accounts in by their CLI's own flow";
                let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                continue;
            }
            // Without the grant to set a task's permissions, a task started takes the default ones; below owner, an
            // agent's proposed MCP server (zero mcp add) isn't approved: it's the owner's to add.
            if !crate::devices::grants(kind, level, "setPermissions") {
                request.permissions = None;
            }
            // The standalone has no Zero.app: a browser at Work approves one, wherever its page is open. Any other build's
            // is the owner's to add.
            let page = kind == crate::devices::Kind::Browser && crate::own::isolated();
            if level < crate::devices::Level::Owner && !page {
                let answering = matches!(request.op.as_str(), "choose" | "answerAsk" | "reply" | "deliver");
                let ask = request.ask().ok().and_then(|id| zerod.inbox.ask(&id));
                if answering && ask.as_ref().is_some_and(|a| a.mcp.is_some()) {
                    let error = "An MCP server is the owner's to add: this device's level is lower, set on this Mac";
                    let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                    continue;
                }
                if answering && ask.is_some_and(|a| a.moving.is_some()) {
                    let error = "Moving a task is the owner's to say: this device's level is lower, set on this Mac";
                    let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                    continue;
                }
            }
        } else if super::APP_ONLY.contains(&request.op.as_str()) && !*app.get_or_insert_with(|| (zerod.peers)(token)) {
            let error = format!("{} is the user's to do, and only Zero.app does it: ask the user instead (zero ask)", request.op);
            let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
            continue;
        }
        // A heavy run's place in line (heavy.rs): taken on the first ask, the same one asked again.
        if request.op == "heavy" {
            let (who, command) = (request.session.clone(), request.command.clone().unwrap_or_default());
            let front = request.running == Some(true);
            let ticket = held.heavy.get_or_insert_with(|| zerod.heavy.join(who, command, front));
            let _ = out.send(json!({"id": request.id, "ok": true, "result": zerod.heavy.turn(ticket)}));
            continue;
        }
        // An agent's `zero` (a socket peer that isn't Zero.app) starts or spawns no task freer than the one it runs in:
        // Unrestricted only for an Unrestricted or Full task's request from inside that task (Daemon::peer_inside: the id
        // alone is only a claim); otherwise start takes the default, spawn its lead's. Full access is never a task's to
        // give: asked by one, it's Unrestricted at most.
        use crate::model::Permissions;
        if request.permissions == Some(Permissions::Full) && bound.get().is_none() && !*app.get_or_insert_with(|| (zerod.peers)(token)) {
            request.permissions = Some(Permissions::Unrestricted);
        }
        let unrestricted = |session: &str| zerod.daemon.summary(session).is_some_and(|s| s.permissions.free());
        // What it would get: what it asks, or for a worker that asks nothing, its lead's (Full taken as Unrestricted).
        let asked = match request.op.as_str() {
            "start" => request.permissions,
            "spawn" => request
                .permissions
                .or_else(|| request.session().ok().and_then(|lead| zerod.daemon.summary(&lead)).map(|l| l.permissions))
                .map(|p| if p == Permissions::Full { Permissions::Unrestricted } else { p }),
            _ => None,
        };
        let downgraded = asked == Some(Permissions::Unrestricted)
            && bound.get().is_none()
            && !*app.get_or_insert_with(|| (zerod.peers)(token))
            && !request.session().is_ok_and(|session| unrestricted(&session) && zerod.daemon.peer_inside(token, &session));
        if downgraded {
            request.permissions = Some(crate::model::Permissions::Auto);
        }
        // Zero.app says which device this connection is for, first thing; an unknown key gets nothing, not even a link.
        if request.op == "asDevice" {
            let key = request.key.clone().unwrap_or_default();
            let answer = if !was_first {
                Err("asDevice comes first on a connection, and once".to_string())
            } else if zerod.integrations.devices.level(&key).is_none() {
                Err(format!("{key} isn't a device paired with this Mac"))
            } else {
                let _ = bound.set(key);
                Ok(())
            };
            let refused = answer.is_err();
            let _ = out.send(match answer {
                Ok(()) => json!({"id": request.id, "ok": true, "result": null}),
                Err(error) => json!({"id": request.id, "ok": false, "error": error}),
            });
            if refused && was_first {
                break;
            }
            continue;
        }
        if request.op == "subscribe" {
            // Again (the app's copy fell behind, or lacks a task): started afresh, every session sent again.
            for running in [held.subscription.take(), held.mirrored.take()].into_iter().flatten() {
                tokio::task::JoinHandle::<()>::abort(&running)
            }
            known.lock().unwrap().clear();
            opened.lock().unwrap().clear();
            // A page that asks for it follows only the tasks it opened; the rest it hears of as a Mac's link does.
            let quiet = (request.summaries == Some(true)).then(|| opened.clone());
            // Which makes it lazy too: with every task's snapshot up front each would be known, and followed anyway.
            let lazy = request.lazy.unwrap_or(false) || quiet.is_some();
            let events = zerod.daemon.subscribe();
            held.subscription = Some(tokio::spawn(subscribe(zerod.clone(), events, out.clone(), lazy, mac_link, known.clone(), quiet)));
            let macs = request.macs == Some(true);
            if macs {
                open.lock().unwrap().clear();
                held.mirrored = Some(tokio::spawn(crate::federation::serve(zerod.clone(), out.clone(), open.clone())));
            }
            if held.feed.is_none() {
                held.feed = Some(tokio::spawn(self::feed(zerod.clone(), out.clone(), macs)))
            }
            let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            continue;
        }
        // The native host of a Chrome with Zero for Chrome, or the link build's link: calls for it go down this
        // connection, its answers come up it. An extension is named and known by its device, whatever it says.
        if request.op == "browserAttach" {
            // A socket's peer attaches only if the gate says it's a browser's (peer::may_attach_browser); a bound
            // device's link is held to its level instead.
            if bound.get().is_none()
                && let Err(why) = zerod.browsers.may_attach(token)
            {
                eprintln!("zerod: a browser's attach refused: {why}");
                let _ = out.send(json!({"id": request.id, "ok": false, "error": "Only a browser Zero set up may attach"}));
                continue;
            }
            let mut hello = request.browser.clone().unwrap_or(Value::Null);
            if let Some(device) = bound.get().and_then(|key| zerod.integrations.devices.list().into_iter().find(|d| &d.key == key)) {
                // Its kept Read only goes with it: it can only turn the switch on (Browsers::attach).
                hello = json!({"id": device.key, "name": device.name, "version": hello["version"], "lookOnly": hello["lookOnly"]});
            }
            held.browser = Some(zerod.browsers.attach(&hello, out.clone()));
            // Tasks whose browser call found Chrome gone are told it's back, as Zero's word between their turns: those
            // here, and the linked machines' (server/browser.rs).
            super::browser::connected_again(&zerod);
            // The version of Zero for Chrome this zerod ships: an older link build reloads itself from the folder
            // the install put it in (scripts/install-zerod.sh, apps/chrome-link/link.js).
            // And this Mac's tailnet name while Tailscale serves its bridge: a Chrome on another machine links there first.
            if request.id.is_some() {
                let mut result = json!({"version": crate::browser::EXTENSION_VERSION});
                if let Some(name) = zerod.integrations.tailscale.name() {
                    result["tailnet"] = json!(name);
                }
                let _ = out.send(json!({"id": request.id, "ok": true, "result": result}));
            }
            continue;
        }
        // Only on a connection that attached, for its own browser's calls (Browsers::answer).
        if request.op == "browserAnswer" {
            if let (Some(from), Some(answer)) = (&held.browser, &request.browser) {
                zerod.browsers.answer(from, answer)
            }
            if request.id.is_some() {
                let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            }
            continue;
        }
        // The popup's list, a tab given, and the page's Stop: for the browser attached here, worded by zerod.
        if request.op == "browserTasks"
            || request.op == "browserGiveTab"
            || request.op == "browserStop"
            || request.op == "browserHeld"
            || request.op == "browserHandBack"
            || request.op == "browserOpenTabs"
            || request.op == "browserLookOnlyOn"
            || request.op == "browserLinks"
        {
            let asked: Value = serde_json::from_str(&line).unwrap_or_default();
            let answer = match held.browser.as_deref() {
                Some(id) => super::browser::own_op(&zerod, id, &request.op, &asked, remote).await,
                None => Err("Attach the browser first (browserAttach)".into()),
            };
            let _ = out.send(match answer {
                Ok(result) => json!({"id": request.id, "ok": true, "result": result}),
                Err(error) => json!({"id": request.id, "ok": false, "error": error}),
            });
            continue;
        }
        // Zero.app as the desktop: the desktop_ tools' calls go down this connection, its answers come up it.
        if request.op == "desktopAttach" {
            held.desktop = Some(zerod.desktop.attach(out.clone()));
            let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            continue;
        }
        if request.op == "desktopAnswer" {
            zerod.desktop.answer(request.args.as_ref().unwrap_or(&Value::Null));
            continue;
        }
        // Zero.app answering the device ops only it can (tunnel.rs): asked down this connection, answered up it.
        if request.op == "serveDevices" {
            held.serving = Some(zerod.integrations.tunnel.attach_app(out.clone()));
            let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            continue;
        }
        if request.op == "deviceAnswer" {
            zerod.integrations.tunnel.app_answered(request.args.as_ref().unwrap_or(&Value::Null));
            continue;
        }
        // A task's files watched for this connection (files.rs), each task once; unwatched, or gone with it.
        if request.op == "watchFiles" || request.op == "unwatchFiles" {
            let session = request.session.clone().unwrap_or_default();
            if let Some(running) = held.watching.remove(&session) {
                running.abort()
            }
            // Another machine's task's: watched there, its changes heard here, as long as this connection's task runs.
            let answer = match (request.op == "watchFiles", crate::federation::split(&session).is_some() && !mac_link) {
                (true, true) => crate::federation::watch_files(&zerod, &session, request.every).await.map(|watch| {
                    let (mut told, out, watched) = (crate::federation::subscribe(&zerod), out.clone(), session.clone());
                    held.watching.insert(
                        session,
                        tokio::spawn(async move {
                            let _watch = watch;
                            loop {
                                match told.recv().await {
                                    Ok(crate::federation::Mirrored::Files(files)) if files["session"] == watched.as_str() => {
                                        if out.send(files).is_err() {
                                            return;
                                        }
                                    }
                                    Err(broadcast::error::RecvError::Closed) => return,
                                    _ => {}
                                }
                            }
                        }),
                    );
                }),
                (true, false) => crate::files::watch(&zerod, &session, request.every, out.clone()).await.map(|task| {
                    held.watching.insert(session, task);
                }),
                (false, _) => Ok(()),
            };
            let _ = out.send(match answer {
                Ok(()) => json!({"id": request.id, "ok": true, "result": null}),
                Err(error) => json!({"id": request.id, "ok": false, "error": error}),
            });
            continue;
        }
        // A page left a task: it follows it no longer (a summary again, for a subscriber that asked for those).
        if request.op == "leave" {
            if let Some(session) = &request.session {
                opened.lock().unwrap().remove(session);
                known.lock().unwrap().remove(session);
            }
            let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            continue;
        }
        // A task opened: followed from here on by a subscriber that hears only summaries of the rest.
        if request.op == "recent"
            && let Some(session) = &request.session
        {
            opened.lock().unwrap().insert(session.clone());
        }
        // Another Mac whose clients stopped watching this one's tasks: its subscription and inbox stop.
        if request.op == "unsubscribe" {
            for running in [held.subscription.take(), held.mirrored.take(), held.feed.take(), held.inbox.take()].into_iter().flatten() {
                tokio::task::JoinHandle::<()>::abort(&running)
            }
            known.lock().unwrap().clear();
            open.lock().unwrap().clear();
            let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            continue;
        }
        if request.op == "inbox" {
            if held.inbox.is_none() {
                held.inbox = Some(tokio::spawn(follow_inbox(zerod.clone(), out.clone(), request.macs == Some(true))))
            }
            let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            continue;
        }
        // A task's words for a task on another machine (federation::send_words): over this machine's link to it, once
        // the device's level let it through.
        if request.op == "notify"
            && !mac_link
            && request.from.as_deref().is_some_and(|from| from != "zero")
            && let Some(to) = request.session.clone().filter(|to| crate::federation::words_elsewhere(&zerod, to))
        {
            let (zerod, out, id, from, text) = (zerod.clone(), out.clone(), request.id.clone(), request.from.clone(), request.text.clone());
            tokio::spawn(async move {
                let answer = crate::federation::send_words(&zerod, from.as_deref(), &to, text.as_deref().unwrap_or("")).await;
                let _ = out.send(match answer {
                    Ok(result) => json!({"id": id, "ok": true, "result": result}),
                    Err(error) => json!({"id": id, "ok": false, "error": error}),
                });
            });
            continue;
        }
        // A worker on another machine (`zero spawn --on`; federation::spawn_on), on what a spawn here would give it. This
        // machine's own name spawns here, as with no --on.
        if request.op == "spawn"
            && !mac_link
            && let Some(on) = request
                .on
                .as_ref()
                .and_then(Value::as_str)
                .map(String::from)
                .filter(|on| !matches!(crate::federation::machine_named(&zerod, on), Ok(None)))
        {
            let (zerod, out, id) = (zerod.clone(), out.clone(), request.id.clone());
            let lead = request.session().map_err(String::from);
            let asked = json!({"prompt": request.prompt, "provider": request.provider, "permissions": request.permissions,
                "model": request.model, "effort": request.effort, "advisor": request.advisor, "label": request.label,
                "ticket": request.ticket, "cwd": request.cwd, "workspace": request.workspace_id()});
            tokio::spawn(async move {
                let answer = match lead {
                    Ok(lead) => crate::federation::spawn_on(&zerod, &lead, &on, asked).await,
                    Err(error) => Err(error),
                };
                let _ = out.send(match answer {
                    Ok(result) => json!({"id": id, "ok": true, "result": result}),
                    Err(error) => json!({"id": id, "ok": false, "error": error}),
                });
            });
            continue;
        }
        // Another Mac's session or ask, by its suffixed id, or a file or setting of its (`device`): asked on that Mac,
        // at no more than whoever asks here. Never for a Mac's own link: nothing goes on from it.
        let raw =
            (!mac_link && (line.contains('@') || line.contains("\"device\""))).then(|| serde_json::from_str::<Value>(&line).ok()).flatten();
        // Two tasks of two machines introduced (the dialog offers every machine's): told on both.
        let other = raw.as_ref().and_then(|raw| raw.pointer("/args/other")?.as_str().map(String::from));
        if let Some(other) =
            other.filter(|other| request.op == "introduce" && crate::federation::across(&request.session().unwrap_or_default(), other))
        {
            let cap = level.unwrap_or_else(|| match *app.get_or_insert_with(|| (zerod.peers)(token)) {
                true => crate::devices::Level::Owner,
                false => crate::devices::Level::Work,
            });
            let (zerod, out, id, session) = (zerod.clone(), out.clone(), request.id.clone(), request.session().unwrap_or_default());
            tokio::spawn(async move {
                let _ = out.send(match crate::federation::introduce(&zerod, &session, &other, cap).await {
                    Ok(result) => json!({"id": id, "ok": true, "result": result}),
                    Err(error) => json!({"id": id, "ok": false, "error": error}),
                });
            });
            continue;
        }
        if let Some((mut raw, device)) = raw.and_then(|raw| crate::federation::target(&zerod, &raw).map(|device| (raw, device))) {
            // Whether an agent asked is this zerod's word, from the socket it came on, never the line's own.
            crate::federation::mark_agent(&mut raw, request.task);
            // The user's own words to a linked machine's task (`id@machine`) whose browser is here: the browser they
            // stopped it in, here, may act for it again.
            if request.op == "send"
                && !request.task
                && users_own(&zerod, bound.get(), &request, linked, &mut app, token)
                && let Some(session) = raw["session"].as_str()
            {
                zerod.browsers.resume(session)
            }
            let cap = level.unwrap_or_else(|| match *app.get_or_insert_with(|| (zerod.peers)(token)) {
                true => crate::devices::Level::Owner,
                false => crate::devices::Level::Work,
            });
            let (zerod, out, open, id) = (zerod.clone(), out.clone(), open.clone(), request.id.clone());
            tokio::spawn(async move {
                let answer = crate::federation::forward(&zerod, &device, raw, cap).await;
                // Opened, at no seq yet, before the answer goes: from now on it's sent whole, its next change too
                // (federation::serve), as the client may not have stored this answer when a change reaches it.
                if let Some((session, _)) = answer.as_ref().ok().and_then(fetched) {
                    open.lock().unwrap().insert(session, 0);
                }
                let _ = out.send(match answer {
                    Ok(result) => json!({"id": id, "ok": true, "result": result}),
                    Err(error) => json!({"id": id, "ok": false, "error": error}),
                });
            });
            continue;
        }
        // zerod gives an image's bytes to the agent: a device names only what it sent up here (another Mac's task's, there).
        if bound.get().is_some() && request.images.iter().flatten().any(|path| !crate::device_ops::uploaded(&zerod, path)) {
            let error = "A message names only files sent up to this Mac";
            let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
            continue;
        }
        // The user's own message to a task (Zero.app, or their page or phone; never an agent's `zero`, nor another Mac's
        // forwarding) lets a browser they stopped it in act for it again. The strip's Stop, Take over and Hand back are
        // the user's alone: an agent lifts no Stop.
        if request.op == "send" || request.op == "browserControl" {
            let user = users_own(&zerod, bound.get(), &request, linked, &mut app, token);
            if request.op == "browserControl" && !user {
                let error = "Only the user stops, takes over or hands back a task's browser: in Zero, or on their page or phone";
                let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                continue;
            }
            if let Some(session) =
                (request.op == "send" && user).then(|| request.session().ok()).flatten().and_then(|s| zerod.daemon.resolve(&s).ok())
            {
                super::browser::resume(&zerod, &session)
            }
        }
        let (zerod, out) = (zerod.clone(), out.clone());
        let desktop_call = request.op == "desktopCall";
        let device = bound.get().cloned();
        let known = known.clone();
        // Counted while it's answered, for a restart to wait on (ipc::IN_FLIGHT): a wait, however long, isn't, nor a
        // sudo's askpass waiting on the user's typing (its helper asks again). ponytail: a desktop or browser call
        // waiting on its card holds a restart up to IN_FLIGHT_WAIT; leave those out too if that bites.
        let busy = (!matches!(request.op.as_str(), "wait" | "askpass")).then(|| crate::ipc::IN_FLIGHT.busy());
        let handling = tokio::spawn(async move {
            let (id, op) = (request.id.clone(), request.op.clone());
            let mut fetched_whole = None;
            let answer = match handle(&zerod, request).await {
                Ok(mut result) => {
                    // Only a Mac's link reads its answers and changes in order (tunnel::run_link); a phone stores what it
                    // opened after a change could reach it, so it gets the next change as a snapshot.
                    if op == "recent" && mac_link {
                        fetched_whole = fetched(&result);
                    }
                    // Noted before anything can end this answer early (the device gone since: the server is kept).
                    if let Some((server, by)) = saving {
                        let text = format!("{by} saved the MCP server {server}: it starts with every task from now on.");
                        zerod.inbox.note_security("Your devices", text);
                    }
                    if let (Some(key), Some(asked)) = (device, level) {
                        let Some(now) = zerod.integrations.devices.level(&key) else { return };
                        crate::devices::scrub_result(asked.min(now), &op, &mut result)
                    }
                    if downgraded {
                        result["permissions"] = json!("auto");
                    }
                    json!({"id": id, "ok": true, "result": result})
                }
                Err(error) => json!({"id": id, "ok": false, "error": error}),
            };
            let _ = out.send(answer);
            drop(busy);
            // A session fetched whole counts as sent to a lazy subscription, once the answer is on its way.
            if let Some((session, seq)) = fetched_whole {
                let mut known = known.lock().unwrap();
                let had = known.entry(session).or_insert(seq);
                *had = (*had).max(seq);
            }
        });
        // A desktop call ends with its caller: no action done for no one (its card stays, for the next call).
        if desktop_call {
            held.calls.retain(|c: &tokio::task::JoinHandle<()>| !c.is_finished());
            held.calls.push(handling)
        }
    }
    drop(held);
    drop(out);
    // Aborted (its device removed), it has closed the socket already.
    let _ = writer.await;
}

/// What isn't a session's change, pushed rather than polled for: the board whenever it changes (worked out at most
/// four times a second while sessions change, and every half minute for what changes on its own, places and clocks),
/// each notice ("pads"), and what tasks' processes use and what they left running, at once and whenever it changes
/// enough to show (uses.rs, left.rs).
async fn feed(zerod: Zerod, out: mpsc::UnboundedSender<Value>, macs: bool) {
    let (mut sessions, mut asks, mut notices, mut queues) =
        (zerod.daemon.subscribe(), zerod.inbox.subscribe(), zerod.notices.subscribe(), zerod.daemon.subscribe_queues());
    let mut mirrored = crate::federation::subscribe(&zerod);
    let (mut uses, mut left) = (zerod.daemon.uses(), zerod.daemon.left());
    // This machine's and, for a client that asks with `macs`, the linked ones' (by their suffixed ids).
    let lefts = |own: &crate::left::Tasks| {
        let mut tasks = json!(own);
        if let Some(tasks) = tasks.as_object_mut().filter(|_| macs) {
            tasks.extend(crate::federation::left(&zerod))
        }
        json!({"event": "left", "tasks": tasks})
    };
    // A linked machine's notice or `left` sent on; whether the client is still there.
    let relayed = |heard: crate::federation::Mirrored, own: &crate::left::Tasks| match heard {
        crate::federation::Mirrored::Notice(notice) => out.send(json!({"event": notice})).is_ok(),
        crate::federation::Mirrored::Left => out.send(lefts(own)).is_ok(),
        _ => true,
    };
    if out.send(json!({"event": "uses", "tasks": *uses.borrow_and_update()})).is_err()
        || out.send(lefts(&left.borrow_and_update())).is_err()
    {
        return;
    }
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
    let mut last: Option<Value> = None;
    // Woken with no settle (a queue, a notice): the board kept from just before may not have the change yet.
    // When: every feed hears it at once, and after a 5 ms settle the first to work the board out does it for them all
    // (each built its own, eight boards a notice).
    let mut fresh: Option<std::time::Instant> = None;
    loop {
        let rows = match fresh.take() {
            Some(woke) => {
                tokio::time::sleep_until((woke + std::time::Duration::from_millis(5)).into()).await;
                zerod.board_since(woke)
            }
            None => zerod.shared_board(),
        };
        let mut rows = json!(rows);
        if macs && let Some(rows) = rows.as_array_mut() {
            rows.extend(crate::federation::board(&zerod));
            crate::federation::teamed(&zerod, rows)
        }
        if last.as_ref() != Some(&rows) {
            if out.send(json!({"event": "board", "rows": rows})).is_err() {
                return;
            }
            last = Some(rows);
        }
        tokio::select! {
            heard = sessions.recv() => if matches!(heard, Err(broadcast::error::RecvError::Closed)) { return },
            heard = asks.recv() => if matches!(heard, Err(broadcast::error::RecvError::Closed)) { return },
            heard = mirrored.recv(), if macs => match heard {
                Err(broadcast::error::RecvError::Closed) => return,
                Ok(heard) => if !relayed(heard, &left.borrow()) { return },
                Err(_) => {}
            },
            // A queue changed by the user's hand (queued, taken out, sent): shown at once, not after the settle.
            heard = queues.recv() => match heard { Err(broadcast::error::RecvError::Closed) => return, _ => { fresh = Some(std::time::Instant::now()); continue } },
            notice = notices.recv() => match notice {
                Ok(notice) => { if out.send(json!({"event": notice})).is_err() { return } fresh = Some(std::time::Instant::now()); continue }
                Err(broadcast::error::RecvError::Closed) => return,
                Err(broadcast::error::RecvError::Lagged(_)) => { let _ = out.send(json!({"event": "pads"})); fresh = Some(std::time::Instant::now()); continue }
            },
            changed = uses.changed() => {
                if changed.is_err() || out.send(json!({"event": "uses", "tasks": *uses.borrow_and_update()})).is_err() { return }
                continue
            }
            changed = left.changed() => {
                if changed.is_err() || out.send(lefts(&left.borrow_and_update())).is_err() { return }
                continue
            }
            _ = tick.tick() => {}
        }
        // A burst (a turn streaming) settles before the board is worked out again.
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        while sessions.try_recv().is_ok() {}
        while asks.try_recv().is_ok() {}
        while queues.try_recv().is_ok() {}
        // Only to a client that asked for the linked Macs: a Mac's link sent them back where they came from, and round.
        while let Ok(heard) = mirrored.try_recv() {
            if macs && !relayed(heard, &left.borrow()) {
                return;
            }
        }
    }
}

/// Every session's snapshot, then each change after it; a session seen for the first time, or one whose changes
/// skipped ahead (the subscriber fell behind), gets a fresh snapshot instead.
// Listening (`events`) starts before the snapshots and the next request, so no change falls between; ones already in a
// snapshot are skipped.
async fn subscribe(
    zerod: Zerod, mut events: broadcast::Receiver<crate::model::Event>, out: mpsc::UnboundedSender<Value>, lazy: bool, summaries: bool,
    known: Arc<Mutex<HashMap<String, u64>>>, quiet: Option<Arc<Mutex<std::collections::HashSet<String>>>>,
) {
    // Told by its summary alone: any task not known yet, for a Mac's link; for a page that asked (`quiet`), one it
    // never opened.
    let summarized_only = |session: &str| summaries || quiet.as_ref().is_some_and(|opened| !opened.lock().unwrap().contains(session));
    // A Mac's link (`summaries`): a task it didn't open goes as its summary, and only when that changed (not its seq),
    // so a reply streaming on this Mac isn't sent word by word to a Mac that shows only the task's row.
    let daemon = &zerod.daemon;
    let mut summarized: HashMap<String, Value> = HashMap::new();
    let mut summary = |session: &crate::session::Session| {
        let mut summary = super::sessions::summary(&session.summary());
        // A page's row of a worker here whose lead is elsewhere: under it, as its `list` has it. A Mac's link gets it
        // as it is, and names the lead there.
        if !summaries {
            crate::federation::under_lead(&zerod, &mut summary)
        }
        let mut seen = summary.clone();
        seen.as_object_mut().map(|s| s.remove("seq"));
        if summarized.get(&session.id()) == Some(&seen) {
            return true;
        }
        summarized.insert(session.id(), seen);
        out.send(json!({"event": "summary", "conversation": summary})).is_ok()
    };
    // A snapshot carries a session's latest items and how many came before: the app asks for older pages as it needs them.
    let snapshot = |session: &crate::session::Session| {
        let (conversation, earlier) = session.recent(RECENT);
        known.lock().unwrap().insert(conversation.id.clone(), conversation.seq);
        out.send(json!({"event": "session", "conversation": conversation, "earlier": earlier})).is_ok()
    };
    for session in daemon.sessions() {
        if !lazy && !snapshot(&session) {
            return;
        }
    }
    loop {
        let sent = match events.recv().await {
            Ok(event) => match known_seq(&known, &event.session) {
                Some(seq) if event.seq <= seq => true,
                // An undone rewind brings back what clients let go of: they're sent the session afresh instead.
                Some(seq) if event.seq == seq + 1 && event.change != crate::model::Change::Unrewound => {
                    // Archived, it's gone from the app: brought back, it starts again at the number it was archived at,
                    // which would read as sent already. Forgotten, its return is sent afresh, as a new session is.
                    if event.change == crate::model::Change::Archived {
                        known.lock().unwrap().remove(&event.session);
                    } else {
                        known.lock().unwrap().insert(event.session.clone(), event.seq);
                    }
                    out.send(json!({"event": "change", "session": event.session, "seq": event.seq, "change": event.change})).is_ok()
                }
                // Archived, it's gone and has no snapshot: said even of one this lazy subscriber never fetched.
                _ if event.change == crate::model::Change::Archived => {
                    out.send(json!({"event": "change", "session": event.session, "seq": event.seq, "change": event.change})).is_ok()
                }
                _ => match daemon.session(&event.session) {
                    Ok(session) if summarized_only(&event.session) => summary(&session),
                    Ok(session) => snapshot(&session),
                    Err(_) => true,
                },
            },
            // Behind: what's left of the backlog skipped (the snapshots have it), and fresh snapshots of only what
            // changed since it was sent (a lazy subscriber has only some). Every session again, each with its whole
            // latest turn, took long enough during a burst to fall behind again, over and over.
            Err(broadcast::error::RecvError::Lagged(_)) => {
                events = events.resubscribe();
                let behind: Vec<_> = daemon
                    .sessions()
                    .into_iter()
                    .filter(|s| match known.lock().unwrap().get(&s.id()) {
                        Some(&seq) => s.seq() != seq,
                        None => !lazy || summaries || quiet.is_some(),
                    })
                    .collect();
                behind
                    .iter()
                    .all(|s| if summarized_only(&s.id()) && known_seq(&known, &s.id()).is_none() { summary(s) } else { snapshot(s) })
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if !sent {
            return;
        }
    }
}

/// The session a `recent` answer holds, and its seq.
fn fetched(recent: &Value) -> Option<(String, u64)> {
    Some((recent["conversation"]["id"].as_str()?.to_string(), recent["conversation"]["seq"].as_u64()?))
}

/// A session's seq as a subscription has it, the lock let go at once (the match after takes it again).
fn known_seq(known: &Mutex<HashMap<String, u64>>, session: &str) -> Option<u64> {
    known.lock().unwrap().get(session).copied()
}

/// The inbox's asks, then each change; one that falls behind gets a fresh snapshot. With `macs`, the paired Macs'
/// asks too, their ids suffixed (federation.rs).
async fn follow_inbox(zerod: Zerod, out: mpsc::UnboundedSender<Value>, macs: bool) {
    let _watching = macs.then(|| crate::federation::watch(&zerod));
    let inbox = zerod.inbox.clone();
    let (mut events, mut mirrored) = (inbox.subscribe(), crate::federation::subscribe(&zerod));
    let snapshot = || {
        let (offline, reachable) = inbox.agents();
        let mut asks = json!(inbox.asks());
        if macs {
            asks.as_array_mut().into_iter().for_each(|asks| asks.extend(crate::federation::asks(&zerod)))
        }
        out.send(json!({"event": "asks", "asks": asks, "offline": offline, "reachable": reachable})).is_ok()
    };
    if !snapshot() {
        return;
    }
    loop {
        let sent = tokio::select! {
            event = events.recv() => match event {
                Ok(InboxEvent::Ask(ask)) => out.send(json!({"event": "ask", "ask": ask})).is_ok(),
                Ok(InboxEvent::Output { id, chunk }) => out.send(json!({"event": "output", "ask": id, "chunk": chunk})).is_ok(),
                Ok(InboxEvent::Removed(id)) => out.send(json!({"event": "removed", "ask": id})).is_ok(),
                Ok(InboxEvent::Trimmed) => snapshot(),
                Ok(InboxEvent::Agents { offline, reachable }) => {
                    out.send(json!({"event": "agents", "offline": offline, "reachable": reachable})).is_ok()
                }
                Err(broadcast::error::RecvError::Lagged(_)) => snapshot(),
                Err(broadcast::error::RecvError::Closed) => return,
            },
            told = mirrored.recv(), if macs => match told {
                Ok(crate::federation::Mirrored::Asks) | Err(broadcast::error::RecvError::Lagged(_)) => snapshot(),
                Ok(crate::federation::Mirrored::Ask(ask)) => out.send(json!({"event": "ask", "ask": ask})).is_ok(),
                Ok(crate::federation::Mirrored::Removed(id)) => out.send(json!({"event": "removed", "ask": id})).is_ok(),
                Ok(crate::federation::Mirrored::Output(id, chunk)) => out.send(json!({"event": "output", "ask": id, "chunk": chunk})).is_ok(),
                Ok(_) => true,
                Err(broadcast::error::RecvError::Closed) => return,
            },
        };
        if !sent {
            return;
        }
    }
}

/// Whether `signin` is an API key: new (zerod gives its id: a sign-in's id names its folders), or one kept.
fn typed_key(zerod: &Zerod, signin: Option<&Value>) -> bool {
    let Some(signin) = signin else { return false };
    let id = signin["id"].as_str().unwrap_or_default();
    let api_key = |kind: crate::signins::Kind| kind == crate::signins::Kind::ApiKey;
    serde_json::from_value(signin["kind"].clone()).is_ok_and(api_key)
        && (id.is_empty() || zerod.daemon.signins.get(id).is_some_and(|kept| api_key(kept.kind)))
}

/// Whether `request` (a send, a browserControl) is the user's own: Zero.app, or their page or phone. A linked machine's
/// Stop, Take over or Hand back is its user's (no agent makes browserControl), unless its zerod marked it an agent's; its
/// forwarded words lift no Stop here.
fn users_own(
    zerod: &Zerod, bound: Option<&String>, request: &Request, linked: bool, app: &mut Option<bool>, token: Option<[u32; 8]>,
) -> bool {
    let users_device = bound.and_then(|key| zerod.integrations.devices.list().into_iter().find(|d| &d.key == key));
    match users_device {
        Some(device) => match device.kind {
            crate::devices::Kind::Browser | crate::devices::Kind::Phone => true,
            crate::devices::Kind::Mac => request.op == "browserControl" && request.agent_asked != Some(true),
            _ => false,
        },
        None => !linked && *app.get_or_insert_with(|| (zerod.peers)(token)),
    }
}

/// A linked Mac's peer ops for one lane: its request's id, op and args.
type PeerLane = mpsc::UnboundedSender<(Option<Value>, String, Value)>;

/// A lane of a Mac link's peer ops (tunnel.rs `peer_op`), answered one after another off the connection's loop. Its
/// sign-ins have one of their own, with the MCP sign-ins its answers gave last (tunnel.rs `mcp_once`). ponytail: a lane
/// stuck for good queues what comes after it unbounded; a sign-in only comes when one changes.
fn peer_lane(zerod: &Zerod, key: &str, out: &mpsc::UnboundedSender<Value>) -> PeerLane {
    let (lane, mut asked) = mpsc::unbounded_channel::<(Option<Value>, String, Value)>();
    let (zerod, key, out) = (zerod.clone(), key.to_string(), out.clone());
    tokio::spawn(async move {
        let mut mcp_gave = None;
        while let Some((id, op, args)) = asked.recv().await {
            let mut answer = crate::tunnel::peer_op(&zerod, &key, &op, &args).await;
            if let (Ok(given), "peerSignIns") = (&mut answer, op.as_str()) {
                crate::tunnel::mcp_once(given, &mut mcp_gave);
            }
            let _ = out.send(match answer {
                Ok(result) => json!({"id": id, "ok": true, "result": result}),
                Err(error) => json!({"id": id, "ok": false, "error": error}),
            });
        }
    });
    lane
}
