//! A worker's asks go to its lead, not the user (build-dev/web/brief-worker-asks.md): an ask, run or approval a worker's
//! agent makes (`zero ask`, `zero run`, `zero approve`, Zero's zero_ask and zero_run) makes no card. zerod hands it to
//! its lead as a message from the worker, and tells the worker so as the command's result. Nothing a lead does counts
//! as the user's answer: it replies with `zero send`, runs what it can, or asks the user with its own ask.
//!
//! Which inbox.create callers are whose (agent-made ones pass to a live lead; the rest stay the user's, as before):
//! - agent-made: cli.rs `create` (`zero ask`, `zero run`, `zero approve`; notes keep their path), server/inbox.rs
//!   `agentAsk` (zero_ask, zero_run; zero_note keeps its path).
//! - the user's: server/inbox.rs `agentAsk` for zero_mcp (an MCP server only the user can approve), cli.rs `create`
//!   from Claude Code's hooks (its own question picker and tool permissions, which need the user's answer back),
//!   bridge.rs (the CLIs' own approvals and questions, secrets), server.rs offer_models and ask_codex_hook_trust, join.rs, mcp_auth.rs,
//!   server/desktop.rs (app grants), server/integrations.rs (permit's write approvals), integrations.rs and
//!   server/connection.rs (notes), inbox.rs (its own notes, `zero done --ask`, which a worker never makes), and
//!   server/inbox.rs `create` (a client's own ask on zerod's socket, outside any task).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use zerod::ask::AskKind;
use zerod::daemon::Options;
use zerod::model::{Change, ItemKind, Provider, Status};

use crate::common::{eventually, temp_dir};
use crate::endings::listening;

struct World {
    zerod: zerod::server::Zerod,
    lead: String,
    worker: String,
    /// The task the `zero` socket takes each connection for.
    speaker: Arc<Mutex<String>>,
    socket: PathBuf,
    home: PathBuf,
}

/// A lead and its worker, each between turns, and the `zero` socket answering as whichever task `speaker` names.
async fn world(name: &str) -> World {
    let home = temp_dir(name);
    let zerod = crate::tunnel::zerod_with(&home, listening(Arc::new(Mutex::new(String::new()))));
    zerod::server::know_workers(&zerod.daemon, &zerod.inbox);
    zerod::server::hold_while_blocked(&zerod.daemon, &zerod.inbox);
    let cwd = Options { cwd: Some(home.to_string_lossy().into_owned()), ..Default::default() };
    let lead = zerod.daemon.start(Provider::Claude, "lead", cwd).unwrap();
    let worker = zerod.daemon.spawn(&lead, Provider::Claude, "work", Default::default()).unwrap();
    for id in [&lead, &worker] {
        crate::common::attached(&zerod.daemon, id).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    for id in [&lead, &worker] {
        idle(&zerod, id).await
    }
    let speaker = Arc::new(Mutex::new(worker.clone()));
    let socket = home.join("zero.sock");
    let who = speaker.clone();
    tokio::spawn(zerod::cli::serve_for(zerod.inbox.clone(), socket.clone(), Arc::new(move |_| Some(who.lock().unwrap().clone())), false));
    while UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    World { zerod, lead, worker, speaker, socket, home }
}

async fn idle(zerod: &zerod::server::Zerod, id: &str) {
    zerod.daemon.session(id).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
}

/// An ask as the `zero` CLI sends it.
fn ask(kind: &str, title: &str, options: &[&str]) -> Value {
    json!({"id": "", "kind": kind, "title": title, "body": "", "options": options, "agent": {"name": "cli", "host": "mac"},
           "createdAt": "2026-10-26T12:00:00Z", "expiresAt": "2026-10-26T12:00:00Z", "state": "waiting", "output": ""})
}

/// `request` on the `zero` socket as `who`: zerod's first answer.
async fn said(w: &World, who: &str, request: Value) -> Value {
    *w.speaker.lock().unwrap() = who.to_string();
    let (read, mut write) = UnixStream::connect(&w.socket).await.unwrap().into_split();
    write.write_all(format!("{request}\n").as_bytes()).await.unwrap();
    let mut lines = BufReader::new(read).lines();
    let line = tokio::time::timeout(Duration::from_secs(10), lines.next_line()).await.expect("an answer").unwrap().unwrap();
    serde_json::from_str(&line).unwrap()
}

/// Whether `id` was given a message with `text` in it.
fn heard(w: &World, id: &str, text: &str) -> bool {
    w.zerod.daemon.get(id).is_some_and(|c| c.items.iter().any(|i| matches!(&i.kind, ItemKind::User { text: t, .. } if t.contains(text))))
}

/// The open asks, cards the user would see, from `id`.
fn cards(w: &World, id: &str) -> usize {
    w.zerod.inbox.open_asks().iter().filter(|a| a.agent.reference.as_deref() == Some(id)).count()
}

#[tokio::test]
async fn a_workers_ask_run_and_approval_go_to_its_lead_not_the_user() {
    let w = world("worker-asks-to-lead").await;
    let mut question = ask("choice", "Which branch?", &["main", "beta"]);
    question["detail"] = json!("main has the fix; beta is ahead.");
    let mut run = ask("run", "Run a command", &["Run", "Reject", "Something else…"]);
    (run["command"], run["cwd"], run["body"]) = (json!("make bench"), json!("/tmp/bench"), json!("To time the build."));
    let mut approval = ask("approve", "Push to origin?", &["Yes", "Reject", "Something else…"]);
    approval["command"] = json!("git push origin main");
    for (made, words) in [
        (question, ["Which branch?", "main has the fix"]),
        (run, ["make bench", "To time the build."]),
        (approval, ["Push to origin?", "git push origin main"]),
    ] {
        let answer = said(&w, &w.worker, json!({"op": "create", "ask": made, "wait": true})).await;
        assert_eq!(answer["op"], "passed", "{answer}");
        let told = answer["message"].as_str().unwrap();
        assert!(told.contains(&w.lead) && told.contains("[zero: waiting]"), "{told}");
        for said in words {
            eventually("the lead given the worker's ask", || heard(&w, &w.lead, said)).await;
        }
    }
    let to_lead = w.zerod.daemon.get(&w.lead).unwrap().items;
    let message = to_lead.iter().rev().find_map(|i| match &i.kind {
        ItemKind::User { text, .. } if text.contains("Which branch?") => Some(text.clone()),
        _ => None,
    });
    let message = message.unwrap();
    assert_eq!(zerod::model::from(&message), Some(w.worker.as_str()), "marked as the worker's: {message}");
    assert!(message.contains(&format!("zero send {}", w.worker)) && message.contains("main") && message.contains("beta"), "{message}");
    assert_eq!(cards(&w, &w.worker), 0, "no card for the user");
    // Whose call each is: a run the lead's own to judge, a go never the lead's to give for the user.
    assert!(heard(&w, &w.lead, "Decide as if the command were your own"));
    assert!(heard(&w, &w.lead, "You can't give the user's"));
    assert!(heard(&w, &w.lead, "Nothing you do counts as the user's answer"));
}

/// Notes, done and blocked keep their paths: a worker's note is a note, its done its lead's at once.
#[tokio::test]
async fn a_workers_note_and_done_keep_their_paths() {
    let w = world("worker-asks-notes").await;
    let note = said(&w, &w.worker, json!({"op": "create", "ask": ask("note", "Update", &[]), "wait": false})).await;
    assert_eq!(note["op"], "created");
    assert!(w.zerod.inbox.asks().iter().any(|a| a.kind == AskKind::Note && a.agent.reference.as_deref() == Some(w.worker.as_str())));
    let mut done = ask("note", "Update", &[]);
    done["body"] = json!("Fixed.");
    assert_eq!(said(&w, &w.worker, json!({"op": "done", "ask": done})).await["op"], "marked", "a worker's done, at once");
    // The lead's own ask is the user's, as ever.
    let mut ship = ask("question", "Ship it?", &[]);
    ship["linear"] = json!({"issue": "T-1"});
    let own = said(&w, &w.lead, json!({"op": "create", "ask": ship, "wait": false})).await;
    assert_eq!(own["op"], "created");
    assert_eq!(cards(&w, &w.lead), 1);
    let card = w.zerod.inbox.ask(own["id"].as_str().unwrap()).unwrap();
    assert!(card.linear.is_none(), "no Linear write drawn from an agent's word");
}

/// Claude Code's own question picker, asked through Zero's hook, needs the user's answer back: it stays a card.
#[tokio::test]
async fn a_workers_hook_question_stays_the_users() {
    let w = world("worker-asks-hook").await;
    let answer =
        said(&w, &w.worker, json!({"op": "create", "ask": ask("choice", "Which?", &["a", "b"]), "wait": false, "hook": true})).await;
    assert_eq!(answer["op"], "created");
    assert_eq!(cards(&w, &w.worker), 1);
    // `hook` is the client's word: a run or an approval saying so is still its lead's.
    for kind in ["run", "approve"] {
        let mut made = ask(kind, "Push?", &["Yes", "Reject"]);
        made["command"] = json!("git push");
        let answer = said(&w, &w.worker, json!({"op": "create", "ask": made, "wait": false, "hook": true})).await;
        assert_eq!(answer["op"], "passed", "{kind}: {answer}");
    }
    assert_eq!(cards(&w, &w.worker), 1);
}

/// A worker whose lead is gone (put away, and the worker with it) asks the user, as before; the lead stays put away.
#[tokio::test]
async fn a_worker_without_a_live_lead_asks_the_user() {
    let w = world("worker-asks-no-lead").await;
    w.zerod.daemon.archive(&w.lead).await.unwrap();
    let answer = said(&w, &w.worker, json!({"op": "create", "ask": ask("question", "Which?", &[]), "wait": false})).await;
    assert_eq!(answer["op"], "created", "{answer}");
    assert_eq!(cards(&w, &w.worker), 1);
    assert!(w.zerod.daemon.get(&w.lead).is_none(), "not brought back for it");
}

/// A lead the user holds (paused, or its queue held since they stopped it): nobody would see the worker's need there,
/// so it's the user's card, as when the lead is gone.
#[tokio::test]
async fn a_worker_whose_lead_the_user_holds_asks_the_user() {
    let w = world("worker-asks-paused-lead").await;
    w.zerod.daemon.pause(std::slice::from_ref(&w.lead), Duration::from_millis(10)).await;
    let answer = said(&w, &w.worker, json!({"op": "create", "ask": ask("question", "Which?", &[]), "wait": false})).await;
    assert_eq!(answer["op"], "created", "{answer}");
    assert_eq!(cards(&w, &w.worker), 1);

    let w = world("worker-asks-stopped-lead").await;
    let leading = w.zerod.daemon.session(&w.lead).unwrap();
    leading.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    w.zerod.daemon.queue(&w.lead, "and then this", &[]).unwrap();
    // The fake CLI never answers the interrupt; the queue is held before that wait.
    let _ = tokio::time::timeout(Duration::from_millis(300), w.zerod.daemon.interrupt(&w.lead)).await;
    assert!(w.zerod.daemon.queued(&w.lead).1, "its queue held: the user stopped it");
    let answer = said(&w, &w.worker, json!({"op": "create", "ask": ask("question", "Which?", &[]), "wait": false})).await;
    assert_eq!(answer["op"], "created", "{answer}");
    assert_eq!(cards(&w, &w.worker), 1);
}

/// A worker under a worker: its ask goes to its direct lead.
#[tokio::test]
async fn a_worker_under_a_worker_asks_its_direct_lead() {
    let w = world("worker-asks-nested").await;
    let under = w.zerod.daemon.spawn(&w.worker, Provider::Claude, "check", Default::default()).unwrap();
    crate::common::attached(&w.zerod.daemon, &under).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    idle(&w.zerod, &under).await;
    let answer = said(&w, &under, json!({"op": "create", "ask": ask("question", "Which file?", &[]), "wait": false})).await;
    assert_eq!(answer["op"], "passed", "{answer}");
    assert!(answer["message"].as_str().unwrap().contains(&w.worker));
    eventually("its direct lead given it", || heard(&w, &w.worker, "Which file?")).await;
    assert!(!heard(&w, &w.lead, "Which file?"), "not its lead's lead");
}

/// A lead held by its own blocking ask (`zero ask --block`): the worker's ask waits with its other messages, the worker
/// told why, and reaches the lead once the user answers.
#[tokio::test]
async fn a_lead_on_a_blocking_ask_hears_its_worker_once_answered() {
    let w = world("worker-asks-blocked").await;
    let mut blocking = ask("question", "Which account?", &[]);
    blocking["blocks"] = json!(true);
    let id = said(&w, &w.lead, json!({"op": "create", "ask": blocking, "wait": false})).await["id"].as_str().unwrap().to_string();
    let answer = said(&w, &w.worker, json!({"op": "create", "ask": ask("question", "Which file?", &[]), "wait": false})).await;
    assert_eq!(answer["op"], "passed");
    assert!(answer["message"].as_str().unwrap().contains("blocking ask"), "{answer}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!heard(&w, &w.lead, "Which file?"), "held while it waits on the user");
    w.zerod.inbox.reply(&id, "The work one");
    eventually("the answer past its take-back", || w.zerod.inbox.ask(&id).is_some_and(|a| a.state.is_final())).await;
    // The answer as zerod gives it to the lead (main.rs wires that; here, the same words between its turns).
    w.zerod.daemon.notify(&w.lead, "The user answered your ask: The work one").unwrap();
    eventually("the worker's ask once the user answered", || heard(&w, &w.lead, "Which file?")).await;
}

/// The worker ends its turn waiting, as it's told: its lead's turns don't wake it (Daemon::wake_waiters), only the
/// lead's answer does.
#[tokio::test]
async fn a_worker_waiting_on_its_ask_is_woken_by_the_answer_alone() {
    let w = world("worker-asks-waiting").await;
    let answer = said(&w, &w.worker, json!({"op": "create", "ask": ask("question", "Which file?", &[]), "wait": false})).await;
    assert_eq!(answer["op"], "passed");
    let (working, leading) = (w.zerod.daemon.session(&w.worker).unwrap(), w.zerod.daemon.session(&w.lead).unwrap());
    crate::endings::turn(&working, 1, "work", "Asked my lead which file.\n\n[zero: waiting]").await;
    crate::endings::turn(&leading, 1, "go", "Asked the user which file.\n\n[zero: asked abc234]").await;
    crate::endings::turn(&leading, 2, "go on", "Still on it.\n\n[zero: working]").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!heard(&w, &w.worker, "which you wait on"), "woken by its lead's turns");
    w.zerod.daemon.notify_from(&w.worker, &w.lead, "Take src/lib.rs.").unwrap();
    eventually("the lead's answer", || heard(&w, &w.worker, "Take src/lib.rs.")).await;
}

/// Zero's own zero_ask and zero_run tools (a task whose commands can't reach Zero's socket): the same.
#[tokio::test]
async fn a_workers_zero_ask_tool_goes_to_its_lead() {
    let w = world("worker-asks-tools").await;
    let agents = w.home.join("agents.sock");
    let mut zerod = w.zerod.clone();
    zerod.peers = Arc::new(|_| false);
    tokio::spawn(zerod::server::serve_agents(zerod, agents.clone()));
    while UnixStream::connect(&agents).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let worker = w.worker.clone();
    w.zerod.daemon.set_inside(Arc::new(move |_, session| session == worker));
    let call = |args: Value| crate::tunnel::call(&agents, json!({"op": "agentAsk", "args": args}));
    let asked = call(json!({"tool": "ask", "question": "Which?", "options": ["a", "b"]})).await.unwrap();
    assert!(asked["passed"].as_str().is_some_and(|t| t.contains(&w.lead)), "{asked}");
    let ran = call(json!({"tool": "run", "command": "make bench", "why": "To time it."})).await.unwrap();
    assert!(ran["passed"].is_string(), "{ran}");
    eventually("the lead given both", || heard(&w, &w.lead, "Which?") && heard(&w, &w.lead, "make bench")).await;
    assert_eq!(cards(&w, &w.worker), 0);
}

/// A lead's own ask, with no words to the user this turn: its card, and a hint for the agent, from `zero ask --async`
/// and the zero_ask tool alike (ask_links.rs has the cases).
#[tokio::test]
async fn an_ask_with_no_words_this_turn_is_made_with_a_hint() {
    let w = world("unsaid-hint").await;
    zerod::server::link_asks(&w.zerod.daemon, &w.zerod.inbox);
    let answer = said(&w, &w.lead, json!({"op": "create", "ask": ask("choice", "Bench 3 or 5?", &["3", "5"]), "wait": false})).await;
    assert_eq!(answer["op"], "created", "{answer}");
    let id = answer["id"].as_str().unwrap();
    assert!(answer["message"].as_str().is_some_and(|m| m.contains(&format!("[zero: asked {id}]"))), "{answer}");
    assert_eq!(cards(&w, &w.lead), 1, "a hint, never a refusal");

    let agents = w.home.join("agents.sock");
    let mut zerod = w.zerod.clone();
    zerod.peers = Arc::new(|_| false);
    tokio::spawn(zerod::server::serve_agents(zerod, agents.clone()));
    while UnixStream::connect(&agents).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let lead = w.lead.clone();
    w.zerod.daemon.set_inside(Arc::new(move |_, session| session == lead));
    let args = json!({"op": "agentAsk", "args": {"tool": "ask", "question": "Bench 3 or 5?", "options": ["3", "5"]}});
    let asked = crate::tunnel::call(&agents, args).await.unwrap();
    let id = asked["id"].as_str().unwrap();
    assert!(asked["hint"].as_str().is_some_and(|m| m.contains(&format!("[zero: asked {id}]"))), "{asked}");
    assert_eq!(cards(&w, &w.lead), 2);
}
