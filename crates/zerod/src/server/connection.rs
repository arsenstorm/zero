//! The socket's connections: requests read and answered, and what a connection follows (sessions, the inbox, the
//! board and notices) pushed to it.

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{broadcast, mpsc};

use super::{RECENT, Request, Zerod, handle};
use crate::daemon::Daemon;
use crate::inbox::{Inbox, InboxEvent};

/// Serves until the listener fails. The socket is the owner's only: whoever can write to it runs agents.
pub async fn serve(zerod: Zerod, socket: PathBuf) -> std::io::Result<()> {
    let inbox = Arc::downgrade(&zerod.inbox);
    zerod.daemon.note_with(Box::new(move |id, text| match inbox.upgrade() {
        Some(inbox) => inbox.with_open_asks(id, text),
        None => text,
    }));
    let starting = zerod.clone();
    zerod.browsers.set_zero_browser_starter(Arc::new(move || super::browser::start_zero_browser(&starting)));
    // The devices' tunnel (tunnel.rs), once the app hands it over. Zero Dev's zerod has no devices of its own.
    if !cfg!(feature = "dev") {
        tokio::spawn(crate::tunnel::run(zerod.clone()));
    }
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket)?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
    loop {
        let stream = next_connection(&listener).await;
        tokio::spawn(connection(zerod.clone(), stream));
    }
}

/// The next connection, however long that takes. A failed accept (out of descriptors, a client gone before it was
/// taken) passes: a listener that gave up on one left its socket on disk with nothing answering, until a restart.
pub(crate) async fn next_connection(listener: &UnixListener) -> UnixStream {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => return stream,
            Err(error) => {
                eprintln!("zerod: couldn't accept a connection: {error}");
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    }
}

/// One more connection, served as the listener's are: Zero Browser's end of its socket pair. A plain function, so a
/// request's handling can start one (an async one there would make the two futures' types depend on each other).
pub(super) fn serve_one(zerod: Zerod, stream: UnixStream) {
    tokio::spawn(connection(zerod, stream));
}

async fn connection(zerod: Zerod, stream: UnixStream) {
    let token = crate::peer::audit_token(std::os::fd::AsRawFd::as_raw_fd(&stream));
    lines(zerod, stream, token, None).await
}

/// A device's link through the tunnel (tunnel.rs), its key known from the handshake: bound to it before its first
/// line, as asDevice binds one of the app's.
pub(crate) async fn serve_device<S: AsyncRead + AsyncWrite + Send + 'static>(zerod: Zerod, stream: S, key: String) {
    lines(zerod, stream, None, Some(key)).await
}

async fn lines<S: AsyncRead + AsyncWrite + Send + 'static>(zerod: Zerod, stream: S, token: Option<[u32; 8]>, device: Option<String>) {
    // Whether the peer may make the app's own ops: asked once, the first time it makes one.
    let mut app: Option<bool> = None;
    // The device this connection is for, by its key: the tunnel's, or the one Zero.app says (asDevice) before anything
    // else. Set once.
    let bound: Arc<std::sync::OnceLock<String>> = Arc::default();
    let mut first = device.is_none();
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
    let (mut subscription, mut inbox, mut feed) = (None, None, None);
    let mut browser: Option<String> = None;
    let mut desktop: Option<u64> = None;
    let mut serving: Option<u64> = None;
    let mut calls = vec![];
    let mut lines = BufReader::new(read).lines();
    loop {
        let line = tokio::select! {
            line = lines.next_line() => match line { Ok(Some(line)) => line, _ => break },
            // A device's level changed, or it's gone: removed, its connections close.
            changed = devices.changed(), if bound.get().is_some() => {
                if changed.is_err() || bound.get().is_some_and(|key| zerod.integrations.devices.level(key).is_none()) {
                    writer.abort();
                    break;
                }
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
        let was_first = std::mem::replace(&mut first, false);
        if let Some(key) = bound.get() {
            // A device's connection: its level, as it is now, is the only check.
            let Some(level) = zerod.integrations.devices.level(key) else {
                writer.abort();
                break;
            };
            if !crate::devices::allows(level, &request.op) {
                let error = format!("{} isn't open to this device: its level is {level:?}, set on this Mac", request.op);
                let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                continue;
            }
            // Below owner, a task started takes the default permissions, and an agent's proposed MCP server (zero mcp
            // add) isn't approved: both are the owner's to set.
            if level < crate::devices::Level::Owner {
                request.permissions = None;
                let answering = matches!(request.op.as_str(), "choose" | "answerAsk" | "reply" | "deliver");
                if answering && request.ask().ok().and_then(|id| zerod.inbox.ask(&id)).is_some_and(|a| a.mcp.is_some()) {
                    let error = "An MCP server is the owner's to add: this device's level is lower, set on this Mac";
                    let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
                    continue;
                }
            }
        } else if super::APP_ONLY.contains(&request.op.as_str()) && !*app.get_or_insert_with(|| (zerod.peers)(token)) {
            let error = format!("{} is the user's to do, and only Zero.app does it: ask the user instead (zero ask)", request.op);
            let _ = out.send(json!({"id": request.id, "ok": false, "error": error}));
            continue;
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
            if let Some(running) = subscription.take() {
                tokio::task::JoinHandle::<()>::abort(&running)
            }
            subscription = Some(tokio::spawn(subscribe(zerod.daemon.clone(), out.clone(), request.lazy.unwrap_or(false))));
            if feed.is_none() {
                feed = Some(tokio::spawn(self::feed(zerod.clone(), out.clone())))
            }
            let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            continue;
        }
        // The native host of a Chrome with Zero for Chrome: calls for it go down this connection, its answers come up it.
        if request.op == "browserAttach" {
            browser = Some(zerod.browsers.attach(request.browser.as_ref().unwrap_or(&Value::Null), out.clone()));
            // Tasks whose browser call found Chrome gone are told it's back, as Zero's word between their turns.
            for session in zerod.browsers.take_waiting() {
                zerod.daemon.tell_from_zero(&session, "Zero for Chrome is connected again: carry on with the browser work.");
            }
            continue;
        }
        if request.op == "browserAnswer" {
            if let Some(answer) = &request.browser {
                zerod.browsers.answer(answer)
            }
            continue;
        }
        // Zero.app as the desktop: the desktop_ tools' calls go down this connection, its answers come up it.
        if request.op == "desktopAttach" {
            desktop = Some(zerod.desktop.attach(out.clone()));
            let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            continue;
        }
        if request.op == "desktopAnswer" {
            zerod.desktop.answer(request.args.as_ref().unwrap_or(&Value::Null));
            continue;
        }
        // Zero.app answering the device ops only it can (tunnel.rs): asked down this connection, answered up it.
        if request.op == "serveDevices" {
            serving = Some(zerod.integrations.tunnel.attach_app(out.clone()));
            let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            continue;
        }
        if request.op == "deviceAnswer" {
            zerod.integrations.tunnel.app_answered(request.args.as_ref().unwrap_or(&Value::Null));
            continue;
        }
        if request.op == "inbox" {
            if inbox.is_none() {
                inbox = Some(tokio::spawn(follow_inbox(zerod.inbox.clone(), out.clone())))
            }
            let _ = out.send(json!({"id": request.id, "ok": true, "result": null}));
            continue;
        }
        let (zerod, out) = (zerod.clone(), out.clone());
        let desktop_call = request.op == "desktopCall";
        let device = bound.get().cloned();
        let handling = tokio::spawn(async move {
            let (id, op) = (request.id.clone(), request.op.clone());
            let answer = match handle(&zerod, request).await {
                Ok(mut result) => {
                    if let Some(key) = device {
                        let Some(level) = zerod.integrations.devices.level(&key) else { return };
                        crate::devices::scrub_result(level, &op, &mut result)
                    }
                    json!({"id": id, "ok": true, "result": result})
                }
                Err(error) => json!({"id": id, "ok": false, "error": error}),
            };
            let _ = out.send(answer);
        });
        // A desktop call ends with its caller: no action done for no one (its card stays, for the next call).
        if desktop_call {
            calls.retain(|c: &tokio::task::JoinHandle<()>| !c.is_finished());
            calls.push(handling)
        }
    }
    for task in [subscription, inbox, feed].into_iter().flatten().chain(calls) {
        task.abort()
    }
    if let Some(browser) = browser {
        zerod.browsers.detach(&browser)
    }
    if let Some(desktop) = desktop {
        zerod.desktop.detach(desktop)
    }
    if let Some(serving) = serving {
        zerod.integrations.tunnel.detach_app(serving)
    }
    drop(out);
    // Aborted (its device removed), it has closed the socket already.
    let _ = writer.await;
}

/// What isn't a session's change, pushed rather than polled for: the board whenever it changes (worked out at most
/// four times a second while sessions change, and every half minute for what changes on its own, places and clocks),
/// each notice ("pads"), and what tasks' processes use and what they left running, at once and whenever it changes
/// enough to show (uses.rs, left.rs).
async fn feed(zerod: Zerod, out: mpsc::UnboundedSender<Value>) {
    let (mut sessions, mut asks, mut notices, mut queues) =
        (zerod.daemon.subscribe(), zerod.inbox.subscribe(), zerod.notices.subscribe(), zerod.daemon.subscribe_queues());
    let (mut uses, mut left) = (zerod.daemon.uses(), zerod.daemon.left());
    if out.send(json!({"event": "uses", "tasks": *uses.borrow_and_update()})).is_err()
        || out.send(json!({"event": "left", "tasks": *left.borrow_and_update()})).is_err()
    {
        return;
    }
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
    let mut last: Option<Value> = None;
    loop {
        let rows = json!(zerod.shared_board());
        if last.as_ref() != Some(&rows) {
            if out.send(json!({"event": "board", "rows": rows})).is_err() {
                return;
            }
            last = Some(rows);
        }
        tokio::select! {
            heard = sessions.recv() => if matches!(heard, Err(broadcast::error::RecvError::Closed)) { return },
            heard = asks.recv() => if matches!(heard, Err(broadcast::error::RecvError::Closed)) { return },
            // A queue changed by the user's hand (queued, taken out, sent): shown at once, not after the settle.
            heard = queues.recv() => match heard { Err(broadcast::error::RecvError::Closed) => return, _ => continue },
            notice = notices.recv() => match notice {
                Ok(notice) => { if out.send(json!({"event": notice})).is_err() { return } continue }
                Err(broadcast::error::RecvError::Closed) => return,
                Err(broadcast::error::RecvError::Lagged(_)) => { let _ = out.send(json!({"event": "pads"})); continue }
            },
            changed = uses.changed() => {
                if changed.is_err() || out.send(json!({"event": "uses", "tasks": *uses.borrow_and_update()})).is_err() { return }
                continue
            }
            changed = left.changed() => {
                if changed.is_err() || out.send(json!({"event": "left", "tasks": *left.borrow_and_update()})).is_err() { return }
                continue
            }
            _ = tick.tick() => {}
        }
        // A burst (a turn streaming) settles before the board is worked out again.
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        while sessions.try_recv().is_ok() {}
        while asks.try_recv().is_ok() {}
        while queues.try_recv().is_ok() {}
    }
}

/// Every session's snapshot, then each change after it; a session seen for the first time, or one whose changes
/// skipped ahead (the subscriber fell behind), gets a fresh snapshot instead.
async fn subscribe(daemon: Arc<Daemon>, out: mpsc::UnboundedSender<Value>, lazy: bool) {
    // Listening starts before the snapshots, so no change falls between the two; ones already in a snapshot are skipped.
    let mut events = daemon.subscribe();
    let mut known: HashMap<String, u64> = HashMap::new();
    // A snapshot carries a session's latest items and how many came before: the app asks for older pages as it needs them.
    let snapshot = |known: &mut HashMap<String, u64>, session: &crate::session::Session| {
        let (conversation, earlier) = session.recent(RECENT);
        known.insert(conversation.id.clone(), conversation.seq);
        out.send(json!({"event": "session", "conversation": conversation, "earlier": earlier})).is_ok()
    };
    for session in daemon.sessions() {
        if !lazy && !snapshot(&mut known, &session) {
            return;
        }
    }
    loop {
        let sent = match events.recv().await {
            Ok(event) => match known.get(&event.session).copied() {
                Some(seq) if event.seq <= seq => true,
                // An undone rewind brings back what clients let go of: they're sent the session afresh instead.
                Some(seq) if event.seq == seq + 1 && event.change != crate::model::Change::Unrewound => {
                    // Archived, it's gone from the app: brought back, it starts again at the number it was archived at,
                    // which would read as sent already. Forgotten, its return is sent afresh, as a new session is.
                    if event.change == crate::model::Change::Archived {
                        known.remove(&event.session);
                    } else {
                        known.insert(event.session.clone(), event.seq);
                    }
                    out.send(json!({"event": "change", "session": event.session, "seq": event.seq, "change": event.change})).is_ok()
                }
                _ => match daemon.session(&event.session) {
                    Ok(session) => snapshot(&mut known, &session),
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
                    .filter(|s| match known.get(&s.id()) {
                        Some(&seq) => s.seq() != seq,
                        None => !lazy,
                    })
                    .collect();
                behind.iter().all(|s| snapshot(&mut known, s))
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if !sent {
            return;
        }
    }
}

/// The inbox's asks, then each change; one that falls behind gets a fresh snapshot.
async fn follow_inbox(inbox: Arc<Inbox>, out: mpsc::UnboundedSender<Value>) {
    let mut events = inbox.subscribe();
    let snapshot = |inbox: &Inbox| {
        let (offline, reachable) = inbox.agents();
        out.send(json!({"event": "asks", "asks": inbox.asks(), "offline": offline, "reachable": reachable})).is_ok()
    };
    if !snapshot(&inbox) {
        return;
    }
    loop {
        let sent = match events.recv().await {
            Ok(InboxEvent::Ask(ask)) => out.send(json!({"event": "ask", "ask": ask})).is_ok(),
            Ok(InboxEvent::Output { id, chunk }) => out.send(json!({"event": "output", "ask": id, "chunk": chunk})).is_ok(),
            Ok(InboxEvent::Removed(id)) => out.send(json!({"event": "removed", "ask": id})).is_ok(),
            Ok(InboxEvent::Trimmed) => snapshot(&inbox),
            Ok(InboxEvent::Agents { offline, reachable }) => {
                out.send(json!({"event": "agents", "offline": offline, "reachable": reachable})).is_ok()
            }
            Err(broadcast::error::RecvError::Lagged(_)) => snapshot(&inbox),
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if !sent {
            return;
        }
    }
}
