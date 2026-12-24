//! The `zero` CLI's socket (~/.zero/zero.sock), as the Swift app served it: one JSON object per line. `create` and `wait`
//! keep the connection open until the ask is final, sending a run's output as `output` lines and one `done` at the end;
//! the CLI reconnects with `wait` if the connection drops, since open asks outlive it.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

type OwnedWriteHalf = tokio::io::WriteHalf<crate::ipc::Stream>;
type OwnedReadHalf = tokio::io::ReadHalf<crate::ipc::Stream>;
use tokio::sync::broadcast;

use crate::ask::{Ask, AskKind};
use crate::inbox::{Inbox, InboxEvent};

#[derive(Deserialize)]
struct Request {
    op: String,
    ask: Option<Ask>,
    id: Option<String>,
    wait: Option<bool>,
    agent: Option<String>,
    text: Option<String>,
    /// For `list`: only the asks still open.
    open: Option<bool>,
    /// For `create`: asked by Claude Code's hooks (its own question picker, a tool's permission), whose answer goes
    /// back to the CLI: the user's, even from a worker.
    hook: Option<bool>,
    /// For `wait`: how much of a run's output (bytes) the client printed on its connection before (one a restart of
    /// zerod closed): only the rest is sent, never what it has twice.
    from: Option<usize>,
}

#[derive(Serialize, Default)]
struct Response {
    op: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ask: Option<Ask>,
    #[serde(skip_serializing_if = "Option::is_none")]
    asks: Option<Vec<Ask>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chunk: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

/// The task a connection's peer runs inside, from the kernel's word of who it is (Daemon::task_of); none for a
/// process of the user's own.
pub type Peer = Arc<dyn Fn(Option<[u32; 8]>) -> Option<String> + Send + Sync>;

/// The socket with no word on its peers: every connection as the user's own.
pub async fn serve(inbox: Arc<Inbox>, socket: PathBuf) -> std::io::Result<()> {
    serve_for(inbox, socket, Arc::new(|_| None), false).await
}

/// The socket answering each connection as the task its peer runs inside: its own asks, under its own name, whatever
/// it sends (a name is only a claim). A peer inside no task is the user's own process, answered as ever; with
/// `tasks_only` (the socket profiled agents get, their profile refusing the other) it is answered nothing, as a
/// process that left its task's tree is still inside its profile.
pub async fn serve_for(inbox: Arc<Inbox>, socket: PathBuf, peer: Peer, tasks_only: bool) -> std::io::Result<()> {
    let mut listener = crate::ipc::Listener::bind(&socket).await?;
    loop {
        let (stream, token) = crate::server::next_connection(&mut listener).await;
        let (inbox, peer) = (inbox.clone(), peer.clone());
        tokio::spawn(async move {
            let task = peer(token);
            connection(inbox, stream, task, tasks_only).await
        });
    }
}

async fn send(out: &mut OwnedWriteHalf, response: Response) -> bool {
    let mut line = serde_json::to_vec(&response).unwrap_or_default();
    line.push(b'\n');
    out.write_all(&line).await.is_ok()
}

fn error(message: String) -> Response {
    Response { op: "error", message: Some(message), ..Default::default() }
}

/// The name a task's asks go by (bridge::identity).
fn name_of(task: &str) -> String {
    format!("zerod-{task}")
}

/// `ask` as `task`'s own, whoever it says it is from: what names its asker on a card (its task, title, session,
/// how to start it) is zerod's to say, as for its own asks (bridge::identity); what zerod knows of the task fills
/// the rest (Inbox::create).
fn as_task(ask: &mut Ask, task: Option<&str>) {
    if let Some(task) = task {
        let agent = &mut ask.agent;
        agent.name = name_of(task);
        (agent.runtime, agent.reference) = (Some("zerod".into()), Some(task.into()));
        (agent.session, agent.label, agent.launch) = (None, None, None);
    }
}

async fn connection(inbox: Arc<Inbox>, stream: crate::ipc::Stream, task: Option<String>, tasks_only: bool) {
    let (read, mut out) = tokio::io::split(stream);
    let mut lines = BufReader::new(read).lines();
    // Its request read before any refusal, so the answer isn't lost to a write on a closed socket.
    let Ok(Some(line)) = lines.next_line().await else { return };
    if tasks_only && task.is_none() {
        send(&mut out, error("This socket answers a Zero task's own `zero`, run inside it".into())).await;
        return;
    }
    let mut request: Request = match serde_json::from_str(&line) {
        Ok(request) => request,
        Err(e) => {
            send(&mut out, error(format!("not a request: {e}"))).await;
            return;
        }
    };
    // Counted until it's answered, for a restart to wait on (ipc::IN_FLIGHT); an ask waited on after is not.
    let busy = crate::ipc::IN_FLIGHT.busy();
    let task = task.as_deref();
    if let Some(ask) = request.ask.as_mut() {
        as_task(ask, task)
    }
    // Another task's ask is no ask of this one's: not there, as far as it is told.
    let own = |ask: &Ask| task.is_none_or(|task| ask.agent.name == name_of(task));
    if let (Some(id), "wait" | "status" | "withdraw") = (&request.id, request.op.as_str())
        && inbox.ask(id).is_some_and(|ask| !own(&ask))
    {
        send(&mut out, error(format!("no such ask {id}"))).await;
        return;
    }
    match request.op.as_str() {
        "create" => {
            let Some(mut incoming) = request.ask else {
                send(&mut out, error("create needs an ask".into())).await;
                return;
            };
            // An anchor that isn't there (`--about "#plan"`) is the agent's to fix: told, and nothing asked.
            if let Err(message) = inbox.admit(&mut incoming) {
                send(&mut out, error(message)).await;
                return;
            }
            // A worker's ask is its lead's (Inbox::pass_up): no card, the worker told where it went.
            // `hook` is the client's word: taken only for what the hooks ask (a permission, a question picker).
            let hook = request.hook == Some(true) && matches!(incoming.kind, AskKind::Permission | AskKind::Question | AskKind::Choice);
            // A run is decided first, a worker's too (Inbox::review): one run now goes to no card and no lead.
            let review = inbox.review(&incoming).await;
            let ran = matches!(review, crate::inbox::Review::Ran { .. });
            if !hook
                && !ran
                && let Some(told) = inbox.pass_up(&incoming)
            {
                send(&mut out, Response { op: "passed", message: Some(told), ..Default::default() }).await;
                return;
            }
            let waits = request.wait.unwrap_or(true);
            if !waits {
                incoming.waits = Some(false)
            }
            // Listening starts before the ask exists, so not even an instant answer slips past.
            let events = inbox.subscribe();
            let ask = inbox.create_reviewed(incoming, review);
            // A hook's ask is the CLI's own picker, not the agent's words to make.
            let message = if hook { None } else { inbox.unsaid(&ask) };
            if !send(&mut out, Response { op: "created", id: Some(ask.id.clone()), message, ..Default::default() }).await || !waits {
                return;
            }
            drop(busy);
            park(&inbox, events, &ask.id, None, out, lines).await;
        }
        "wait" => {
            let Some(id) = request.id else {
                send(&mut out, error("wait needs an id".into())).await;
                return;
            };
            let events = inbox.subscribe();
            drop(busy);
            park(&inbox, events, &id, request.from, out, lines).await;
        }
        "status" => {
            let id = request.id.unwrap_or_default();
            let response = match inbox.ask(&id) {
                Some(ask) => Response { op: "ask", ask: Some(ask), ..Default::default() },
                None => error(format!("no such ask {id}")),
            };
            send(&mut out, response).await;
        }
        // `zero done`: said, refused with what done means and a token; with the token, done; --ask, the user's word.
        "done" => {
            let Some(said) = request.ask else {
                send(&mut out, error("done needs the agent and what's done".into())).await;
                return;
            };
            // A worker's `--ask` asks no one: its done is its lead's to judge (Inbox::done).
            let reply = if request.text.as_deref() == Some("ask") && !inbox.is_worker(&said.agent) {
                Response { op: "created", id: Some(inbox.ask_done(&said.agent, &said.body).id), ..Default::default() }
            } else {
                match inbox.done(&said.agent, &said.body, request.id.as_deref()) {
                    Ok(()) => Response { op: "marked", ..Default::default() },
                    Err(why) => Response { op: "notDone", message: Some(why), ..Default::default() },
                }
            };
            send(&mut out, reply).await;
        }
        // `zero blocked`: as done, refused with what blocked means and a token; with the token, blocked.
        "blocked" => {
            let Some(said) = request.ask else {
                send(&mut out, error("blocked needs the agent and what blocks it".into())).await;
                return;
            };
            let reply = match inbox.blocked(&said.agent, &said.body, request.id.as_deref()) {
                Ok(()) => Response { op: "marked", ..Default::default() },
                Err(why) => Response { op: "notBlocked", message: Some(why), ..Default::default() },
            };
            send(&mut out, reply).await;
        }
        "withdraw" => {
            let Some(id) = request.id else {
                send(&mut out, error("withdraw needs an id".into())).await;
                return;
            };
            // One on a linked machine (`zero run --on`), by its suffixed id: withdrawn there.
            if inbox.ask(&id).is_none()
                && id.contains('@')
                && let Err(why) = inbox.withdraw_elsewhere(&id, task, request.text.as_deref()).await
            {
                send(&mut out, error(why)).await;
                return;
            }
            inbox.withdraw(&id, request.text.as_deref());
            send(&mut out, Response { op: "withdrawn", id: Some(id), ..Default::default() }).await;
        }
        "prompt" => {
            // The plugin's prompt hook: who typed what just arrived in the agent's session.
            let Some(ask) = request.ask else {
                send(&mut out, error("prompt needs the agent and its text".into())).await;
                return;
            };
            let source = inbox.prompted(&ask.agent, &ask.body);
            send(&mut out, Response { op: "prompt", message: Some(source.into()), ..Default::default() }).await;
        }
        "list" => {
            let mut asks = if request.open == Some(true) { inbox.open_asks() } else { inbox.asks() };
            asks.retain(own);
            send(&mut out, Response { op: "asks", asks: Some(asks), ..Default::default() }).await;
        }
        // The user's words are the user's: a task writes to another as itself (`zero send`).
        "message" if task.is_some() => {
            send(&mut out, error("Only the user writes as the user: zero send <task> \"…\"".into())).await;
        }
        "message" => {
            let (Some(agent), Some(text)) = (request.agent, request.text) else {
                send(&mut out, error("message needs an agent and text".into())).await;
                return;
            };
            tokio::spawn(async move {
                let _ = inbox.message(&text, &agent).await;
            });
            send(&mut out, Response { op: "created", ..Default::default() }).await;
        }
        other => {
            send(&mut out, error(format!("unknown op {other}"))).await;
        }
    }
}

/// Holds the connection until the ask is final, streaming a run's output. A client that hangs up first (or can't be
/// told) isn't waiting any more: the answer goes to its task as an --async one does (Inbox::on_the_line).
async fn park(
    inbox: &Inbox, events: broadcast::Receiver<InboxEvent>, id: &str, from: Option<usize>, mut out: OwnedWriteHalf,
    lines: tokio::io::Lines<BufReader<OwnedReadHalf>>,
) {
    if !wait_on(inbox, events, id, from, &mut out, lines).await {
        inbox.on_the_line(id, false)
    }
}

/// Whether the client read the ask's end on its connection.
async fn wait_on(
    inbox: &Inbox, mut events: broadcast::Receiver<InboxEvent>, id: &str, from: Option<usize>, out: &mut OwnedWriteHalf,
    mut lines: tokio::io::Lines<BufReader<OwnedReadHalf>>,
) -> bool {
    let Some(ask) = inbox.ask(id) else {
        send(out, error(format!("no such ask {id}"))).await;
        return true;
    };
    // Waiting again (`from`: what the client printed before its link went, a restart's say), it has the rest first,
    // the run ended meanwhile or not. ponytail: an output Zero kept only the end of, or an offset inside a character,
    // is sent whole again.
    let rest = ask.output.get(from.unwrap_or(0)..).unwrap_or(&ask.output).to_string();
    let rest_first = (from.is_some() || !ask.state.is_final()) && !rest.is_empty();
    if rest_first && !send(out, Response { op: "output", id: Some(id.into()), chunk: Some(rest), ..Default::default() }).await {
        return false;
    }
    if ask.state.is_final() {
        return send(out, Response { op: "done", ask: Some(ask), ..Default::default() }).await;
    }
    inbox.on_the_line(id, true);
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Ok(InboxEvent::Output { id: of, chunk }) if of == id => {
                    if !send(out, Response { op: "output", id: Some(of), chunk: Some(chunk), ..Default::default() }).await { return false }
                }
                Ok(InboxEvent::Ask(ask)) if ask.id == id && ask.state.is_final() => {
                    return send(out, Response { op: "done", ask: Some(*ask), ..Default::default() }).await;
                }
                Ok(_) => {}
                // Fell behind: the ask as it is now settles it.
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    if let Some(ask) = inbox.ask(id).filter(|a| a.state.is_final()) {
                        return send(out, Response { op: "done", ask: Some(ask), ..Default::default() }).await;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => return false,
            },
            // The client hung up (or wrote something): either way it's no longer waiting here.
            _ = lines.next_line() => return false,
        }
    }
}
