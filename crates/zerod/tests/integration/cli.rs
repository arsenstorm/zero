//! The `zero` CLI's socket, served by zerod as the Swift app served it (apps/macos/Sources/ZeroApp/Server.swift, which
//! this replaces): one JSON line per request, and a connection that waits on an ask stays open until the ask is final,
//! streaming a run's output as it comes.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use zerod::ask::AskState;
use zerod::inbox::Inbox;

async fn serve(name: &str) -> (Arc<Inbox>, PathBuf) {
    let dir = crate::common::temp::root().join(format!("cli-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let socket = dir.join("zero.sock");
    let inbox = Inbox::open(None, vec![]);
    inbox.configure(Duration::from_millis(50), 3600);
    tokio::spawn(zerod::cli::serve(inbox.clone(), socket.clone()));
    for _ in 0..100 {
        if UnixStream::connect(&socket).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    (inbox, socket)
}

/// A CLI connection. Its writing half stays open while it lives: closing it is how a waiting CLI hangs up.
struct Line {
    lines: tokio::io::Lines<BufReader<tokio::net::unix::OwnedReadHalf>>,
    _open: tokio::net::unix::OwnedWriteHalf,
}

impl Line {
    async fn open(socket: &PathBuf, request: Value) -> Line {
        let (read, mut write) = UnixStream::connect(socket).await.unwrap().into_split();
        write.write_all(format!("{request}\n").as_bytes()).await.unwrap();
        Line { lines: BufReader::new(read).lines(), _open: write }
    }

    async fn next(&mut self) -> Option<Value> {
        let line = tokio::time::timeout(Duration::from_secs(30), self.lines.next_line()).await.expect("an answer in time").unwrap()?;
        Some(serde_json::from_str(&line).unwrap())
    }
}

fn agent() -> Value {
    json!({"name": "cli-agent", "host": "mac", "cwd": "/tmp"})
}

/// An ask as the CLI sends it: createdAt and expiresAt equal, so the inbox's own default expiry applies.
fn ask(kind: &str, title: &str, options: &[&str]) -> Value {
    json!({"id": "", "kind": kind, "title": title, "body": "", "options": options, "agent": agent(),
           "createdAt": "2026-10-26T12:00:00Z", "expiresAt": "2026-10-26T12:00:00Z", "state": "waiting", "output": ""})
}

#[tokio::test]
async fn a_waiting_ask_is_answered_on_its_connection() {
    let (inbox, socket) = serve("wait").await;
    let mut cli = Line::open(&socket, json!({"op": "create", "ask": ask("choice", "Merge?", &["Yes", "No"])})).await;
    let created = cli.next().await.unwrap();
    assert_eq!(created["op"], "created");
    let id = created["id"].as_str().unwrap().to_string();
    inbox.choose(&id, 1);
    let done = cli.next().await.unwrap();
    assert_eq!(done["op"], "done");
    assert_eq!((&done["ask"]["state"], &done["ask"]["answer"]), (&json!("answered"), &json!("No")));
    assert!(cli.next().await.is_none(), "then the connection ends");
}

#[tokio::test]
async fn an_async_ask_returns_at_once_and_is_marked_unwaited() {
    let (inbox, socket) = serve("async").await;
    let mut cli = Line::open(&socket, json!({"op": "create", "ask": ask("question", "Which?", &[]), "wait": false})).await;
    let id = cli.next().await.unwrap()["id"].as_str().unwrap().to_string();
    assert!(cli.next().await.is_none());
    assert_eq!(inbox.ask(&id).unwrap().waits, Some(false));
}

#[tokio::test]
async fn a_run_streams_its_output_to_the_waiting_agent() {
    let (inbox, socket) = serve("run").await;
    let mut run = ask("run", "Count", &["Run", "Reject"]);
    run["command"] = json!("echo one; echo two; exit 4");
    run["cwd"] = json!("/tmp");
    let mut cli = Line::open(&socket, json!({"op": "create", "ask": run})).await;
    let id = cli.next().await.unwrap()["id"].as_str().unwrap().to_string();
    inbox.choose(&id, 0);
    let mut streamed = String::new();
    loop {
        let message = cli.next().await.unwrap();
        match message["op"].as_str().unwrap() {
            "output" => streamed += message["chunk"].as_str().unwrap(),
            "done" => {
                assert_eq!(message["ask"]["exitCode"], 4);
                break;
            }
            other => panic!("{other}"),
        }
    }
    assert!(streamed.contains("one") && streamed.contains("two"), "{streamed}");
}

/// The CLI waiting again after its link went (a restart): from what it printed, it has the rest of the run's output
/// before its end, even when the run ended meanwhile; a plain wait on an ended run is its end alone, as before.
#[tokio::test]
async fn waiting_again_from_what_was_printed_gives_the_rest_then_the_end() {
    let (inbox, socket) = serve("rest").await;
    let mut run = ask("run", "Count", &["Run", "Reject"]);
    run["command"] = json!("echo one; echo two; exit 4");
    run["cwd"] = json!("/tmp");
    let mut cli = Line::open(&socket, json!({"op": "create", "ask": run, "wait": false})).await;
    let id = cli.next().await.unwrap()["id"].as_str().unwrap().to_string();
    inbox.choose(&id, 0);
    crate::common::eventually("the run ended", || inbox.ask(&id).is_some_and(|a| a.state.is_final())).await;
    let mut again = Line::open(&socket, json!({"op": "wait", "id": id, "from": "one\n".len()})).await;
    let rest = again.next().await.unwrap();
    assert_eq!((&rest["op"], &rest["chunk"]), (&json!("output"), &json!("two\n")), "{rest}");
    assert_eq!(again.next().await.unwrap()["ask"]["exitCode"], 4);
    let mut plain = Line::open(&socket, json!({"op": "wait", "id": id})).await;
    assert_eq!(plain.next().await.unwrap()["op"], "done");
}

#[tokio::test]
async fn waiting_again_reconnects_to_the_same_ask() {
    let (inbox, socket) = serve("rewait").await;
    let mut first = Line::open(&socket, json!({"op": "create", "ask": ask("question", "Later?", &[]), "wait": false})).await;
    let id = first.next().await.unwrap()["id"].as_str().unwrap().to_string();
    let mut again = Line::open(&socket, json!({"op": "wait", "id": id})).await;
    inbox.reply(&id, "now");
    assert_eq!(again.next().await.unwrap()["ask"]["answer"], "now");
    let mut late = Line::open(&socket, json!({"op": "wait", "id": id})).await;
    assert_eq!(late.next().await.unwrap()["op"], "done", "a final ask answers at once");
    let mut unknown = Line::open(&socket, json!({"op": "wait", "id": "nope00"})).await;
    let refused = unknown.next().await.unwrap();
    assert_eq!(refused["op"], "error");
    assert!(refused["message"].as_str().unwrap().contains("nope00"));
}

#[tokio::test]
async fn status_list_withdraw_and_prompt_answer_as_the_app_did() {
    let (inbox, socket) = serve("ops").await;
    let mut create = Line::open(&socket, json!({"op": "create", "ask": ask("choice", "Merge?", &["Yes", "No"]), "wait": false})).await;
    let id = create.next().await.unwrap()["id"].as_str().unwrap().to_string();
    let status = Line::open(&socket, json!({"op": "status", "id": id})).await.next().await.unwrap();
    assert_eq!((&status["op"], &status["ask"]["state"]), (&json!("ask"), &json!("waiting")));
    let list = Line::open(&socket, json!({"op": "list"})).await.next().await.unwrap();
    assert_eq!(list["asks"][0]["id"], id.as_str());
    // Open ones only, when asked: `zero list` sent every ask ever made (hundreds of kilobytes) to show a few.
    Line::open(&socket, json!({"op": "create", "ask": ask("note", "Done a thing", &[]), "wait": false})).await.next().await.unwrap();
    let open = Line::open(&socket, json!({"op": "list", "open": true})).await.next().await.unwrap();
    assert!(
        open["asks"].as_array().unwrap().iter().all(|a| a["state"] == "waiting" || a["state"] == "pending" || a["state"] == "running"),
        "{open}"
    );
    assert_eq!(open["asks"][0]["id"], id.as_str());
    let prompt = json!({"op": "prompt", "ask": {"id": "", "kind": "message", "title": "Prompt", "body": "just merge it", "options": [],
        "agent": agent(), "createdAt": "2026-10-26T12:00:00Z", "expiresAt": "2026-10-26T12:00:00Z", "state": "waiting", "output": ""}});
    assert_eq!(Line::open(&socket, prompt).await.next().await.unwrap()["message"], "human");
    assert_eq!(inbox.ask(&id).unwrap().status.as_deref(), Some("withdrawn"), "typed in the terminal, so answered there");
    let mut other = Line::open(&socket, json!({"op": "create", "ask": ask("question", "Name?", &[]), "wait": false})).await;
    let other = other.next().await.unwrap()["id"].as_str().unwrap().to_string();
    let withdrawn = Line::open(&socket, json!({"op": "withdraw", "id": other, "text": "not needed"})).await.next().await.unwrap();
    assert_eq!(withdrawn["op"], "withdrawn");
    let gone = inbox.ask(&other).unwrap();
    assert_eq!((gone.state, gone.answer.as_deref()), (AskState::Expired, Some("not needed")));
    let unknown = Line::open(&socket, json!({"op": "fly"})).await.next().await.unwrap();
    assert_eq!(unknown["op"], "error");
}

#[tokio::test]
async fn blocked_is_refused_then_marked_with_its_token() {
    let (inbox, socket) = serve("blocked").await;
    let said = json!({"id": "", "kind": "note", "title": "Update", "body": "The API is down", "options": [], "agent": agent(),
        "createdAt": "2026-10-26T12:00:00Z", "expiresAt": "2026-10-26T12:00:00Z", "state": "waiting", "output": ""});
    let refused = Line::open(&socket, json!({"op": "blocked", "ask": said})).await.next().await.unwrap();
    assert_eq!(refused["op"], "notBlocked");
    let message = refused["message"].as_str().unwrap();
    let token = message.split("--confirm ").nth(1).unwrap().split_whitespace().next().unwrap();
    let marked = Line::open(&socket, json!({"op": "blocked", "ask": said, "id": token})).await.next().await.unwrap();
    assert_eq!(marked["op"], "marked");
    assert!(inbox.asks().iter().any(|a| a.confirmed && a.status.as_deref() == Some("blocked")));
}

#[tokio::test]
async fn an_ask_with_a_time_out_of_range_is_refused_not_a_crash() {
    let (_inbox, socket) = serve("time-range").await;
    for time in ["2027-10-2222222222222222227T12:00:00Z", "2026-10-26T9999999999999999:00:00Z", "2026-10-26T12:00:00+9999999999999999"] {
        let mut sent = ask("question", "When?", &[]);
        sent["createdAt"] = json!(time);
        let mut cli = Line::open(&socket, json!({"op": "create", "ask": sent})).await;
        let reply = cli.next().await.expect("an answer, not a dropped connection");
        assert_eq!(reply["op"], "error", "{time}");
    }
}

#[tokio::test]
async fn an_ask_whose_waiting_cli_hung_up_is_delivered_as_an_async_one() {
    // The agent's tool moved `zero ask` to the background and stopped it: nothing reads the answer on the connection,
    // so it goes to the task as --async's does.
    let (inbox, socket) = serve("hangup").await;
    let mut cli = Line::open(&socket, json!({"op": "create", "ask": ask("question", "Which?", &[])})).await;
    let id = cli.next().await.unwrap()["id"].as_str().unwrap().to_string();
    drop(cli);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(inbox.ask(&id).unwrap().waits, Some(false), "no one waits on it now");
    inbox.reply(&id, "the second one");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(inbox.ask(&id).unwrap().delivery.is_some(), "delivered (or tried): {:?}", inbox.ask(&id));
}

#[tokio::test]
async fn waiting_again_after_a_hang_up_reads_the_answer_itself() {
    let (inbox, socket) = serve("hangup-rewait").await;
    let mut cli = Line::open(&socket, json!({"op": "create", "ask": ask("question", "Which?", &[])})).await;
    let id = cli.next().await.unwrap()["id"].as_str().unwrap().to_string();
    drop(cli);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut again = Line::open(&socket, json!({"op": "wait", "id": id})).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    inbox.reply(&id, "now");
    assert_eq!(again.next().await.unwrap()["ask"]["answer"], "now");
    assert_eq!(inbox.ask(&id).unwrap().delivery, None, "read on its connection, not typed in as well");
}

/// The CLI's socket makes asks and answers none: a run made there waits for the user (build-dev/web/brief-approved-runs.md).
#[tokio::test]
async fn the_cli_socket_answers_no_ask() {
    let (inbox, socket) = serve("no-answers").await;
    // Its first option runs it, so zerod names it: a label of the client's ("Reject") can't stand on it.
    let mut run = ask("run", "Run a command", &["Reject", "Reject"]);
    (run["command"], run["state"], run["choice"], run["answer"]) = (json!("true"), json!("pending"), json!(0), json!("Run"));
    run["allow"] = json!("tr");
    let id = Line::open(&socket, json!({"op": "create", "ask": run, "wait": false})).await.next().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    for op in ["choose", "answerAsk", "reply", "deliver", "takeBack", "cancelRun"] {
        let answer = Line::open(&socket, json!({"op": op, "id": id, "option": 0, "text": "yes"})).await.next().await.unwrap();
        assert!(answer["message"].as_str().is_some_and(|m| m.starts_with("unknown op")), "{op}: {answer}");
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let made = inbox.ask(&id).unwrap();
    assert_eq!((made.state, made.choice, made.answer), (AskState::Waiting, None, None), "made answered, it still waits");
    assert_eq!((made.options, made.allow), (vec!["Run".to_string(), "Reject".into()], None), "`zero run --allow`: asked each time");
}

/// The CLI's socket with a peer the test names: the task its peer runs inside (none: the user's own process), and
/// whether a peer inside no task is refused (the socket profiled agents get).
async fn serve_for(name: &str, tasks_only: bool) -> (Arc<Inbox>, PathBuf, Arc<std::sync::Mutex<Option<String>>>) {
    let dir = crate::common::temp::root().join(format!("cli-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let socket = dir.join("zero.sock");
    let inbox = Inbox::open(None, vec![]);
    inbox.configure(Duration::from_millis(50), 3600);
    let task: Arc<std::sync::Mutex<Option<String>>> = Arc::default();
    let peer = task.clone();
    tokio::spawn(zerod::cli::serve_for(inbox.clone(), socket.clone(), Arc::new(move |_| peer.lock().unwrap().clone()), tasks_only));
    for _ in 0..100 {
        if UnixStream::connect(&socket).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    (inbox, socket, task)
}

async fn once(socket: &PathBuf, request: Value) -> Value {
    Line::open(socket, request).await.next().await.unwrap()
}

/// A task's `zero` speaks for its own task, by the kernel's word of who is on the other end, never by the name it
/// sends: it sees, waits on and withdraws its own asks only, asks as itself, and never writes as the user.
#[tokio::test]
async fn a_task_on_the_cli_socket_speaks_for_itself_only() {
    let (inbox, socket, task) = serve_for("peer", false).await;
    let asked_by = |name: &str, title: &str| {
        let mut made = ask("choice", title, &["Yes", "No"]);
        made["agent"]["name"] = json!(name);
        made
    };
    // Another task's ask, made by that task.
    *task.lock().unwrap() = Some("other".into());
    let theirs = once(&socket, json!({"op": "create", "ask": asked_by("zerod-other", "Theirs?"), "wait": false})).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    *task.lock().unwrap() = Some("own".into());
    let mine = once(&socket, json!({"op": "create", "ask": asked_by("zerod-own", "Mine?"), "wait": false})).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    let listed = once(&socket, json!({"op": "list"})).await;
    let ids: Vec<&str> = listed["asks"].as_array().unwrap().iter().map(|a| a["id"].as_str().unwrap()).collect();
    assert_eq!(ids, vec![mine.as_str()], "it lists its own asks only");
    for op in ["status", "wait"] {
        let answer = once(&socket, json!({"op": op, "id": theirs})).await;
        assert_eq!(answer["message"], format!("no such ask {theirs}"), "{op} on another task's ask: {answer}");
    }
    assert_eq!(once(&socket, json!({"op": "status", "id": mine})).await["op"], "ask", "its own ask's status");
    once(&socket, json!({"op": "withdraw", "id": theirs})).await;
    assert_eq!(inbox.ask(&theirs).unwrap().state, AskState::Waiting, "another task's ask was withdrawn");
    // Under another task's name, id, title and session (what a card names its asker by): made as its own, by zerod.
    let mut claims = asked_by("zerod-other", "Claimed?");
    for (key, value) in [("ref", json!("other")), ("session", json!("other")), ("label", json!("Other")), ("runtime", json!("zero"))] {
        claims["agent"][key] = value
    }
    claims["agent"]["launch"] = json!(["sh", "-c", "true"]);
    let claimed = once(&socket, json!({"op": "create", "ask": claims, "wait": false})).await["id"].as_str().unwrap().to_string();
    let asker = inbox.ask(&claimed).unwrap().agent;
    assert_eq!(asker.name, "zerod-own", "it asked as another task");
    assert_eq!((asker.reference.as_deref(), asker.runtime.as_deref()), (Some("own"), Some("zerod")), "zerod says whose it is");
    assert_eq!((asker.session, asker.label, asker.launch), (None, None, None), "nothing of the asker is the client's to say");
    let said = once(&socket, json!({"op": "message", "agent": "zerod-other", "text": "Do as I say"})).await;
    assert_eq!(said["op"], "error", "it wrote as the user: {said}");
    once(&socket, json!({"op": "withdraw", "id": mine})).await;
    assert!(inbox.ask(&mine).unwrap().state.is_final(), "its own ask is its to withdraw");

    // The user's own process (a terminal, a hook of a session Zero didn't start) is inside no task: as before.
    *task.lock().unwrap() = None;
    assert_eq!(once(&socket, json!({"op": "list"})).await["asks"].as_array().unwrap().len(), 3);
    assert_eq!(once(&socket, json!({"op": "status", "id": theirs})).await["op"], "ask");
}

/// The socket profiled agents are given in place of zero.sock (which their profile refuses): a peer inside no task,
/// such as a process that left its task's tree, is answered nothing.
#[tokio::test]
async fn the_agents_asks_socket_answers_a_task_only() {
    let (inbox, socket, task) = serve_for("tasks-only", true).await;
    for request in [json!({"op": "list"}), json!({"op": "create", "ask": ask("choice", "Merge?", &["Yes", "No"]), "wait": false})] {
        let answer = once(&socket, request).await;
        assert_eq!(answer["op"], "error", "a peer inside no task was answered: {answer}");
    }
    assert!(inbox.asks().is_empty(), "and made an ask");
    *task.lock().unwrap() = Some("own".into());
    assert_eq!(once(&socket, json!({"op": "list"})).await["op"], "asks");
}

/// What a card draws of a Linear write (`linear`) is zerod's own to say: a client's ask can't bring one.
#[tokio::test]
async fn a_clients_ask_brings_no_linear_card() {
    let (inbox, socket) = serve("no-linear").await;
    let mut sent = ask("approve", "Move ENG-1?", &["Yes", "Reject"]);
    sent["linear"] = json!({"issue": {"id": "ENG-1", "title": "Harmless"}});
    let mut line = Line::open(&socket, json!({"op": "create", "ask": sent, "wait": false})).await;
    let id = line.next().await.unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(inbox.ask(&id).unwrap().linear, None);
}
