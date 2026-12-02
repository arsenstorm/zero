//! zero-beta's agents' socket (F1, build-dev/web/agent-safety.md): the one door its agents have to zerod once their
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
}
