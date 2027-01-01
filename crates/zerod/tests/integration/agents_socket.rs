//! The standalone's agents' socket (F1, build-dev/web/agent-safety.md): the one door its agents have to zerod once their
//! profile refuses zerod.sock. A connection is answered as the task its peer runs inside (Daemon::peer_inside), with
//! the ops agents' tools send and nothing else; a peer inside no task (a process that left its task's tree) gets nothing.

use std::sync::Arc;

use serde_json::json;

use crate::common::temp_dir;
use crate::tunnel::{call, zerod_in};
use zerod::model::Provider;

async fn serving(name: &str) -> (std::path::PathBuf, zerod::server::Zerod) {
    let home = temp_dir(name);
    let mut zerod = zerod_in(&home);
    zerod.peers = Arc::new(|_| false);
    let socket = home.join("agents.sock");
    tokio::spawn(zerod::server::serve_agents(zerod.clone(), socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    (socket, zerod)
}

fn task(zerod: &zerod::server::Zerod, name: &str) -> String {
    zerod.daemon.start(Provider::Claude, name, Default::default()).unwrap()
}

#[tokio::test]
async fn the_agents_socket_answers_a_task_as_itself_and_nothing_else() {
    let (socket, zerod) = serving("agents-socket").await;
    let (own, other) = (task(&zerod, "own"), task(&zerod, "other"));
    // By default the real check: this test isn't inside any task's CLI, as a process that left its task's tree.
    let outside = call(&socket, json!({"op": "watches", "session": own})).await;
    assert!(outside.is_err(), "a peer inside no task was answered: {outside:?}");
    let inside = own.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    call(&socket, json!({"op": "watches", "session": own})).await.expect("its own task's op");
    call(&socket, json!({"op": "watches"})).await.expect("an op naming no task, as its own");
    let claimed = call(&socket, json!({"op": "label", "session": other, "text": "taken"})).await;
    assert!(claimed.is_err(), "it spoke for another task: {claimed:?}");
    assert_ne!(zerod.daemon.get(&other).unwrap().label.as_deref(), Some("taken"));
    for op in ["stop", "interrupt", "settings", "asDevice", "restartAgent"] {
        let answer = call(&socket, json!({"op": op, "session": own})).await;
        assert!(answer.is_err(), "{op}, not one of the agents' ops, was answered: {answer:?}");
    }
}

/// An agent acts on its own task and the workers under it (its tree), never on another task; it messages any task,
/// as itself.
#[tokio::test]
async fn an_agent_acts_on_its_own_tree_and_messages_any_task() {
    let (socket, zerod) = serving("agents-socket-tree").await;
    let (own, other) = (task(&zerod, "own"), task(&zerod, "other"));
    let spawn = |lead: &str| zerod.daemon.spawn(lead, Provider::Claude, "work", Default::default()).unwrap();
    let worker = spawn(&own);
    let under = spawn(&worker);
    let theirs = spawn(&other);
    let inside = own.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    for id in [&own, &worker, &under] {
        call(&socket, json!({"op": "result", "session": id})).await.expect("a task of its own tree");
    }
    call(&socket, json!({"op": "unpause", "sessions": [worker]})).await.expect("its own worker");
    call(&socket, json!({"op": "notify", "session": other, "text": "hi", "from": other})).await.expect("a message to any task");
    for id in [&other, &theirs] {
        for op in ["result", "archive", "openTerminal"] {
            let answer = call(&socket, json!({"op": op, "session": id})).await;
            assert!(answer.is_err(), "{op} on a task outside its tree was answered: {answer:?}");
        }
        for op in ["pause", "unpause", "wait"] {
            let answer = call(&socket, json!({"op": op, "sessions": [worker, id]})).await;
            assert!(answer.is_err(), "{op} on a task outside its tree was answered: {answer:?}");
        }
        let adopted = call(&socket, json!({"op": "adopt", "thread": id})).await;
        assert!(adopted.is_err(), "it adopted a task outside its tree: {adopted:?}");
        let detached = call(&socket, json!({"op": "detach", "thread": id})).await;
        assert!(detached.is_err(), "it detached a task outside its tree: {detached:?}");
    }
    assert!(zerod.daemon.get(&other).is_some(), "another task was archived");
    // Its own worker by the name it gave it, as a lead calls it (`zero close "Reviewer"`); and once more after it was
    // put away (Zero does that itself an hour after the report): done already, not another task's.
    zerod.daemon.label(&worker, Some("Reviewer"), None).unwrap();
    zerod.daemon.label(&theirs, Some("Theirs"), None).unwrap();
    call(&socket, json!({"op": "result", "session": "reviewer"})).await.expect("its own worker, by name");
    call(&socket, json!({"op": "archive", "session": "Reviewer"})).await.expect("closed by name");
    assert!(zerod.daemon.get(&worker).is_none(), "put away");
    call(&socket, json!({"op": "archive", "session": "Reviewer"})).await.expect("closed again: put away already");
    call(&socket, json!({"op": "archive", "session": worker})).await.expect("and by its id");
    let named = call(&socket, json!({"op": "archive", "session": "Theirs"})).await;
    assert!(named.is_err() && zerod.daemon.get(&theirs).is_some(), "another task's worker, by name: {named:?}");
}

/// A worker made one after it started (`zero adopt`, a session taken in, the user's move) and put away on its own, as
/// Zero does an hour after its report: still its lead's to read and close, as its lead is kept with it in the archive.
/// An index an older zerod wrote, the lead left out, is read again.
#[tokio::test]
async fn an_adopted_worker_put_away_is_still_its_leads_to_read_and_close() {
    use zerod::model::{Change, Item, ItemKind, ItemStatus};
    let (socket, zerod) = serving("agents-socket-adopted").await;
    let (lead, worker) = (task(&zerod, "lead"), task(&zerod, "design"));
    zerod.daemon.set_parent(&worker, Some(&lead), None).unwrap();
    let kind = ItemKind::Agent { text: "Designed it.".into(), final_answer: true };
    let item = Item { at: None, id: "w-a1".into(), turn: None, kind, status: ItemStatus::Done };
    zerod.daemon.session(&worker).unwrap().change(Change::Item { item });
    zerod.daemon.archive(&worker).await.unwrap();
    let inside = lead.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let read = call(&socket, json!({"op": "result", "session": worker})).await.expect("its worker, put away");
    assert_eq!(read["answer"], "Designed it.", "{read}");
    call(&socket, json!({"op": "archive", "session": worker})).await.expect("closed: put away already");

    let home = zerod.daemon.home().to_path_buf();
    let file = home.join("archive.json");
    let mut index: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for entry in index.as_array_mut().unwrap() {
        *entry = json!({"id": entry["id"], "task": entry["task"], "at": entry["at"], "workspace": null, "parent": null, "with": null});
    }
    std::fs::write(&file, index.to_string()).unwrap();
    let again = zerod::daemon::Daemon::open(&home, Arc::new(|_, _, _| Err(std::io::Error::other("not started")))).unwrap();
    assert_eq!(again.own(&lead, &worker).as_deref(), Some(worker.as_str()), "the older index is read again");
}

/// A task open in the user's terminal (daemon/terminals.rs): its CLI runs there, under the terminal's shell rather
/// than a process of zerod's, and its `zero` still speaks for the task.
#[tokio::test]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "linux")),
    ignore = "zerod knows a socket's peer by the kernel's word, on macOS and Linux (peer.rs)"
)]
async fn a_task_open_in_its_terminal_speaks_on_the_agents_socket() {
    let (socket, zerod) = serving("agents-socket-terminal").await;
    let id = task(&zerod, "own");
    let answer = socket.with_file_name("answer.json");
    let ask = format!(
        "import socket, sys; s = socket.socket(socket.AF_UNIX); s.connect('{}'); s.sendall(b'{{\"id\":1,\"op\":\"watches\"}}\\n'); open('{}', 'w').write(s.makefile().readline())",
        socket.display(),
        answer.display()
    );
    let shell: Arc<std::sync::Mutex<Option<std::process::Child>>> = Arc::default();
    let keep = shell.clone();
    // The terminal app as the test has it: a shell for the terminal's, whose child asks as the CLI's `zero` would.
    zerod.daemon.open_terminals_with(Arc::new(move |_: &str, script: &std::path::Path| {
        let terminal =
            std::process::Command::new("/bin/sh").args(["-c", "sleep 0.5; python3 -I -c \"$1\"; sleep 30", "sh", &ask]).spawn().unwrap();
        std::fs::write(script.with_extension("pid"), terminal.id().to_string()).unwrap();
        *keep.lock().unwrap() = Some(terminal);
        Ok(())
    }));
    zerod.daemon.open_terminal(&id).await.expect("open in its terminal");
    for _ in 0..100 {
        if std::fs::read_to_string(&answer).is_ok_and(|a| a.ends_with('\n')) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    if let Some(mut terminal) = shell.lock().unwrap().take() {
        let _ = terminal.kill();
        let _ = terminal.wait();
    }
    let answered: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&answer).unwrap_or_default()).unwrap_or_default();
    assert_eq!(answered["ok"], true, "the terminal's zero wasn't answered: {answered}");
}

/// A run is the user's to approve (build-dev/web/brief-approved-runs.md): a task asks for one on the agents' socket,
/// and answers none there, neither its own nor another task's; nor does it get the option that lets its next runs go
/// without a card.
#[tokio::test]
async fn a_task_asks_for_a_run_and_approves_none() {
    let (socket, zerod) = serving("agents-socket-runs").await;
    // In a folder given: a task's own profile refuses a test the folder ~/Zero makes for one started without.
    let folder = zerod.daemon.home().to_string_lossy().into_owned();
    let start =
        |name| zerod.daemon.start(Provider::Claude, name, zerod::daemon::Options { cwd: Some(folder.clone()), ..Default::default() });
    let (own, other) = (start("own").unwrap(), start("other").unwrap());
    let inside = own.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let run = json!({"tool": "run", "command": "cat notes.txt", "why": "To read it.", "allow": "cat "});
    let made = call(&socket, json!({"op": "agentAsk", "args": run})).await.expect("its own run, asked for");
    let mine = made["id"].as_str().unwrap().to_string();
    let asked = zerod.inbox.ask(&mine).unwrap();
    assert_eq!(asked.options, ["Run", "Reject", "Something else…"], "no option allows its kind for the task");
    assert_eq!(asked.agent.reference.as_deref(), Some(own.as_str()), "asked as its own task");
    let agent = zerod::ask::AgentIdentity { name: "other".into(), host: "mac".into(), session: Some(other), ..Default::default() };
    let mut theirs = zerod::ask::Ask::new(zerod::ask::AskKind::Run, "Run a command", agent, 3600);
    theirs.command = Some("true".into());
    let theirs = zerod.inbox.create(theirs, false).id;
    for id in [&mine, &theirs] {
        for op in ["choose", "answerAsk", "reply", "deliver", "takeBack", "cancelRun", "create", "asks"] {
            let answer = call(&socket, json!({"op": op, "ask": id, "option": 0, "text": "yes"})).await;
            assert!(answer.as_ref().is_err_and(|e| e.contains("isn't one of the agents' ops")), "{op}: {answer:?}");
        }
        assert_eq!(zerod.inbox.ask(id).unwrap().state, zerod::ask::AskState::Waiting);
    }
}

/// An Auto task raises neither itself nor a task it starts or spawns to Unrestricted through the agents' socket, its one
/// door to zerod: the mode is the user's to give, and it decides the profile the agent runs in (seatbelt.rs).
#[tokio::test]
async fn an_auto_task_makes_nothing_unrestricted() {
    use zerod::model::Permissions;
    let (socket, zerod) = serving("agents-socket-free").await;
    let cwd = socket.parent().unwrap().to_str().unwrap();
    let options = zerod::daemon::Options { cwd: Some(cwd.into()), ..Default::default() };
    let own = zerod.daemon.start(Provider::Claude, "own", options).unwrap();
    let inside = own.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let raised = call(&socket, json!({"op": "setPermissions", "permissions": "unrestricted"})).await;
    assert!(raised.is_err(), "an agent set its own permissions: {raised:?}");
    assert_eq!(zerod.daemon.get(&own).unwrap().permissions, Permissions::Auto);
    for op in ["start", "spawn"] {
        let made = call(&socket, json!({"op": op, "provider": "claude", "cwd": cwd, "prompt": "hi", "permissions": "unrestricted"}))
            .await
            .unwrap();
        let got = zerod.daemon.get(made["session"].as_str().unwrap()).unwrap().permissions;
        assert_eq!(got, Permissions::Auto, "{op} from an Auto task: {made}");
        assert_eq!(made["permissions"], "auto", "{op} says what it gave: {made}");
    }
    // A Claude Code session from outside Zero, taken in: its lead's worker, with none of the permissions asked.
    let user = socket.parent().unwrap().join("user");
    zerod.daemon.place(&user);
    let file = zerod::handoff::claude_folder(&user, cwd).join("9f00.jsonl");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let line = json!({"type": "user", "cwd": cwd, "uuid": "u1", "message": {"role": "user", "content": "hi"}});
    std::fs::write(&file, line.to_string() + "\n").unwrap();
    let adopted = call(&socket, json!({"op": "adopt", "thread": "9f00", "cwd": cwd, "permissions": "unrestricted"})).await.unwrap();
    let taken = zerod.daemon.get(adopted["session"].as_str().unwrap()).unwrap();
    assert_eq!((taken.permissions, taken.parent.as_deref()), (Permissions::Auto, Some(own.as_str())), "{adopted}");
    assert!(zerod.daemon.list().iter().all(|c| c.permissions == Permissions::Auto), "a task was made Unrestricted");
}

/// Full access is the user's alone: a task on the agents' socket, an Auto one or a Full one, sets it on nothing, and what
/// a Full task starts, spawns or adopts acts freely at most, inside its profile.
#[tokio::test]
async fn no_task_gives_full_access() {
    use zerod::model::Permissions;
    let (socket, zerod) = serving("agents-socket-full").await;
    let cwd = socket.parent().unwrap().to_str().unwrap();
    for mode in [Permissions::Auto, Permissions::Full] {
        let options = zerod::daemon::Options { cwd: Some(cwd.into()), permissions: Some(mode), ..Default::default() };
        let own = zerod.daemon.start(Provider::Claude, "own", options).unwrap();
        let inside = own.clone();
        zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
        let raised = call(&socket, json!({"op": "setPermissions", "permissions": "full"})).await;
        assert!(raised.is_err(), "{mode:?} set its own permissions: {raised:?}");
        for asked in [json!("full"), serde_json::Value::Null] {
            for op in ["start", "spawn"] {
                let request = json!({"op": op, "provider": "claude", "cwd": cwd, "prompt": "hi", "permissions": asked});
                let made = call(&socket, request).await.unwrap();
                let got = zerod.daemon.get(made["session"].as_str().unwrap()).unwrap().permissions;
                assert_ne!(got, Permissions::Full, "{op} asking {asked} from a {mode:?} task: {made}");
                assert!(mode == Permissions::Full || got == Permissions::Auto, "{op} from an Auto task: {got:?}");
            }
        }
        let user = socket.parent().unwrap().join(format!("user-{mode:?}"));
        zerod.daemon.place(&user);
        let thread = format!("9f0{}", mode as u8);
        let file = zerod::handoff::claude_folder(&user, cwd).join(format!("{thread}.jsonl"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let line = json!({"type": "user", "cwd": cwd, "uuid": "u1", "message": {"role": "user", "content": "hi"}});
        std::fs::write(&file, line.to_string() + "\n").unwrap();
        let adopted = call(&socket, json!({"op": "adopt", "thread": thread, "cwd": cwd, "permissions": "full"})).await.unwrap();
        assert_ne!(zerod.daemon.get(adopted["session"].as_str().unwrap()).unwrap().permissions, Permissions::Full, "{adopted}");
    }
    let full = zerod.daemon.list().iter().filter(|c| c.permissions == Permissions::Full).count();
    assert_eq!(full, 1, "only the one the test gave");
}

/// A lead's `zero unpause` naming its worker whose words can't go says why, and fails: held by what only the user
/// lifts (signed out, here), or its agent can't start. Never "unpaused" for words that went nowhere.
#[tokio::test]
async fn unpausing_a_worker_whose_words_cant_go_says_why() {
    let (socket, zerod) = serving("agents-socket-unpause-why").await;
    let own = task(&zerod, "own");
    let inside = own.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let parked = async |prompt: &str| {
        let worker = zerod.daemon.spawn(&own, Provider::Claude, prompt, Default::default()).unwrap();
        crate::common::attached(&zerod.daemon, &worker).await;
        let session = zerod.daemon.session(&worker).unwrap();
        session.stop();
        crate::common::eventually("the worker offline", || !session.is_attached()).await;
        (worker, session)
    };
    let (other, _) = parked("more work").await;
    let (worker, session) = parked("work").await;
    zerod.daemon.pause(std::slice::from_ref(&other), std::time::Duration::ZERO).await;
    zerod.daemon.notify_from(&other, &own, "go on").unwrap();
    zerod.daemon.has_no_sandbox();
    // None named (the app's Resume of every paused task): the list, never an error; the start's failure is logged.
    let all = call(&socket, json!({"op": "unpause", "sessions": []})).await.expect("none named");
    assert!(all.as_array().is_some_and(|a| a.contains(&json!(other))), "{all}");
    let why = call(&socket, json!({"op": "unpause", "sessions": [other]})).await.unwrap_err();
    assert!(why.contains(&format!("{other} can't start")), "{why}");

    let signed_out = zerod::model::Failure::of("Not logged in · Please run /login");
    session.change(zerod::model::Change::Failed { failure: Some(signed_out) });
    zerod.daemon.notify_from(&worker, &own, "go on").unwrap();
    let why = call(&socket, json!({"op": "unpause", "sessions": [worker]})).await.unwrap_err();
    assert!(why.contains(&worker) && why.contains("signed out"), "{why}");
}

/// Where `session` stands, as its agent said it: confirmed (`zero done` or `zero blocked` with its token, or the user's
/// own word), or a plain note (`zero note`).
fn noted(zerod: &zerod::server::Zerod, session: &str, status: &str, needs: Option<&str>, confirmed: bool) {
    let agent = zerod::ask::AgentIdentity { reference: Some(session.into()), ..Default::default() };
    if confirmed {
        return zerod.inbox.mark(&agent, status);
    }
    let mut note = zerod::ask::Ask::new(zerod::ask::AskKind::Note, "Update", agent, 0);
    (note.body, note.status, note.needs) = ("Where it is".into(), Some(status.into()), needs.map(String::from));
    zerod.inbox.create(note, false);
}

/// `zero archive`: another task, on the agent's word alone, only once it's done (confirmed, as `zero done` marks it);
/// any other state is the user's to archive, refused with it as the reason while the rest of the call goes on. Never
/// the agent's own lead, which would take the agent with it.
#[tokio::test]
async fn an_agent_archives_another_task_only_once_it_is_done() {
    let (socket, zerod) = serving("agents-socket-archive").await;
    let (own, done, blocked, over, idle) =
        (task(&zerod, "own"), task(&zerod, "done"), task(&zerod, "blocked"), task(&zerod, "over"), task(&zerod, "idle"));
    let lead = task(&zerod, "lead");
    zerod.daemon.set_parent(&own, Some(&lead), None).unwrap();
    // Another lead's worker, done, with a worker of its own still at work: that one would go with it.
    let (theirs, busy) = (task(&zerod, "theirs"), task(&zerod, "busy"));
    let (finished, running) = (task(&zerod, "finished"), task(&zerod, "running"));
    zerod.daemon.set_parent(&finished, Some(&theirs), None).unwrap();
    zerod.daemon.set_parent(&running, Some(&finished), None).unwrap();
    zerod.daemon.set_parent(&busy, Some(&theirs), None).unwrap();
    noted(&zerod, &finished, "done", None, true);
    // Each between turns, as a task that ended one.
    for id in [&done, &blocked, &over, &idle, &lead, &theirs, &finished] {
        let idle = zerod::model::Change::Status { status: zerod::model::Status::Idle, turn: None, error: None };
        zerod.daemon.session(id).unwrap().change(idle);
    }
    noted(&zerod, &done, "done", None, true);
    noted(&zerod, &lead, "done", None, true);
    noted(&zerod, &blocked, "blocked", None, true);
    noted(&zerod, &over, "done", Some("review and merge #12"), false);
    let inside = own.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let rows =
        call(&socket, json!({"op": "archiveTasks", "sessions": [blocked, done, over, idle, lead, finished]})).await.expect("answered");
    let row = |id: &str| rows.as_array().unwrap().iter().find(|r| r["task"] == id).cloned().unwrap_or_default();
    assert_eq!(row(&done)["archived"], true, "{rows}");
    assert!(zerod.daemon.get(&done).is_none(), "the done task is put away");
    for (id, why) in
        [(&blocked, "blocked"), (&over, "over to the user"), (&idle, "isn't done"), (&lead, "your lead"), (&finished, "working")]
    {
        assert_eq!(row(id)["archived"], false, "{rows}");
        assert!(row(id)["why"].as_str().unwrap_or("").contains(why), "{id}: {rows}");
        assert!(zerod.daemon.get(id).is_some(), "{id} stays");
    }
}

/// `zero archive` with no task, or its own: its own task, once its turn ends (its final answer must land first); its
/// own worker at once, as `zero close`.
#[tokio::test]
async fn an_agent_archives_itself_once_its_turn_ends_and_its_worker_at_once() {
    use zerod::model::{Change, Status};
    let (socket, zerod) = serving("agents-socket-self-archive").await;
    let own = task(&zerod, "own");
    // Its first words in, as a task that started: nothing of its start comes after the call.
    crate::common::until(&zerod.daemon.session(&own).unwrap(), |c| !c.items.is_empty()).await;
    let worker = zerod.daemon.spawn(&own, Provider::Claude, "work", Default::default()).unwrap();
    let inside = own.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let working = Change::Status { status: Status::Working, turn: Some("t1".into()), error: None };
    zerod.daemon.session(&own).unwrap().change(working);
    let rows = call(&socket, json!({"op": "archiveTasks", "sessions": [worker]})).await.expect("answered");
    assert_eq!(rows[0]["archived"], true, "{rows}");
    assert!(zerod.daemon.get(&worker).is_none(), "its worker, at once");
    let rows = call(&socket, json!({"op": "archiveTasks"})).await.expect("answered");
    assert_eq!((rows[0]["task"].as_str(), rows[0]["archived"].as_bool()), (Some(own.as_str()), Some(false)), "{rows}");
    assert!(rows[0]["why"].as_str().unwrap_or("").contains("turn ends"), "{rows}");
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(zerod.daemon.get(&own).is_some(), "not while its turn runs");
    zerod.daemon.session(&own).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    for _ in 0..200 {
        if zerod.daemon.get(&own).is_none() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    panic!("its own task wasn't put away once its turn ended");
}

/// A worker that archives itself: its report still reaches its lead, as its final answer must land first.
#[tokio::test]
async fn a_worker_archiving_itself_still_reports_to_its_lead() {
    use zerod::model::{Change, Item, ItemKind, ItemStatus, Status};
    let (socket, zerod) = serving("agents-socket-self-archive-report").await;
    let lead = task(&zerod, "lead");
    zerod.daemon.session(&lead).unwrap().change(Change::Status { status: Status::Idle, turn: None, error: None });
    let worker = zerod.daemon.spawn(&lead, Provider::Claude, "work", Default::default()).unwrap();
    crate::common::until(&zerod.daemon.session(&worker).unwrap(), |c| !c.items.is_empty()).await;
    let inside = worker.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let session = zerod.daemon.session(&worker).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some("w1".into()), error: None });
    call(&socket, json!({"op": "archiveTasks"})).await.expect("answered");
    let kind = ItemKind::Agent { text: "Built it.".into(), final_answer: true };
    session.change(Change::Item { item: Item { at: None, id: "w-a1".into(), turn: None, kind, status: ItemStatus::Done } });
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    drop(session);
    for _ in 0..300 {
        if zerod.daemon.get(&worker).is_none() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    assert!(zerod.daemon.get(&worker).is_none(), "the worker put itself away");
    let heard = zerod.daemon.session(&lead).unwrap().snapshot().items.iter().any(|i| match &i.kind {
        ItemKind::User { text, .. } => text.contains("Built it."),
        _ => false,
    }) || zerod.daemon.waiting_words(&lead).iter().any(|q| q.text.contains("Built it."));
    assert!(heard, "its lead has its report");
}

/// Asked in one turn, the archive is for that turn's end: words that reached it since (a next turn) keep it.
#[tokio::test]
async fn a_self_archive_asked_in_one_turn_never_ends_the_next() {
    use zerod::model::{Change, Status};
    let (socket, zerod) = serving("agents-socket-self-archive-next-turn").await;
    let own = task(&zerod, "own");
    crate::common::until(&zerod.daemon.session(&own).unwrap(), |c| !c.items.is_empty()).await;
    let inside = own.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let session = zerod.daemon.session(&own).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some("t1".into()), error: None });
    call(&socket, json!({"op": "archiveTasks"})).await.expect("answered");
    // The user's words, queued for after the turn, start the next one at once.
    let words = zerod::model::ItemKind::User { text: "one more thing".into(), images: vec![], delivery: None, sent: None };
    let item = zerod::model::Item { at: None, id: "u2".into(), turn: None, kind: words, status: zerod::model::ItemStatus::Done };
    session.change(Change::Item { item });
    session.change(Change::Status { status: Status::Working, turn: Some("t2".into()), error: None });
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(zerod.daemon.get(&own).is_some(), "archived after a turn it didn't ask in");
}
