//! Agents' Zero commands across linked machines, as if every task were on one (build-dev/web/brief-cross-machine-agents.md):
//! a task's `zero send` reaches a task on another machine by its id, its name or its `id@machine`, the reply comes
//! back the same way, a turn's end there wakes who waits on it here, and `zero tasks` lists every machine's tasks.
//! Two zerods linked both ways over plugs, as in federation.rs.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use zerod::model::{Change, Item, ItemKind, ItemStatus, Status};

use crate::federation::{Mac, mac, pair, plug};
use crate::tunnel::call;

/// Two Macs paired zerod to zerod, each linked out to the other (an agent's words go over the sender's own link).
async fn linked_pair(name: &str) -> (Mac, Mac, Vec<tokio::task::JoinHandle<()>>) {
    let (a, b) = (mac(&format!("{name}-a")).await, mac(&format!("{name}-b")).await);
    pair(&a, &b);
    for (here, there) in [(&a, &b), (&b, &a)] {
        here.zerod
            .integrations
            .change_device(&there.device(), |d| {
                d.mac = Some("plugged".into());
                Ok(())
            })
            .unwrap();
    }
    let links = vec![plug(&a, &b), plug(&b, &a)];
    for (here, there) in [(&a, &b), (&b, &a)] {
        let up = async {
            while call(&here.socket, json!({"op": "home", "device": there.device()})).await.is_err() {
                tokio::time::sleep(Duration::from_millis(20)).await
            }
        };
        tokio::time::timeout(Duration::from_secs(10), up).await.expect("the Macs never linked");
    }
    (a, b, links)
}

/// A Mac's agents' socket, answering as whichever task `inside` names now.
async fn agents(mac: &Mac) -> (PathBuf, Arc<Mutex<String>>) {
    let socket = mac.home.join("agents.sock");
    tokio::spawn(zerod::server::serve_agents(mac.zerod.clone(), socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let inside = Arc::new(Mutex::new(String::new()));
    let now = inside.clone();
    mac.zerod.daemon.set_inside(Arc::new(move |_, session| *now.lock().unwrap() == session));
    (socket, inside)
}

/// `zero send` from inside `task`, through its Mac's agents' socket.
async fn send(socket: &Path, inside: &Mutex<String>, task: &str, to: &str, text: &str) -> Result<Value, String> {
    *inside.lock().unwrap() = task.into();
    call(socket, json!({"op": "notify", "session": to, "text": text, "from": task})).await
}

/// Its conversation's words and what's queued for it.
fn texts(mac: &Mac, id: &str) -> String {
    let conversation = mac.zerod.daemon.session(id).map(|s| s.snapshot()).unwrap();
    let said = conversation.items.iter().filter_map(|item| match &item.kind {
        ItemKind::User { text, .. } | ItemKind::Agent { text, .. } | ItemKind::Notice { text, .. } => Some(text.clone()),
        _ => None,
    });
    said.chain(mac.zerod.daemon.waiting_words(id).into_iter().map(|q| q.text)).collect::<Vec<_>>().join("\n")
}

async fn until_said(mac: &Mac, id: &str, words: &str) -> String {
    for _ in 0..250 {
        let said = texts(mac, id);
        if said.contains(words) {
            return said;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("{id} never heard {words:?}: {}", texts(mac, id))
}

async fn named(mac: &Mac, label: &str) -> String {
    let id = mac.task().await;
    mac.zerod.daemon.label(&id, Some(label), None).unwrap();
    id
}

/// A turn of `id`'s that ends saying `answer`.
async fn turn(mac: &Mac, id: &str, n: usize, answer: &str) {
    let session = mac.zerod.daemon.session(id).unwrap();
    session.change(Change::Status { status: Status::Working, turn: Some(format!("t{n}")), error: None });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let item = |id: String, kind| Change::Item { item: Item { at: None, id, turn: None, kind, status: ItemStatus::Done } };
    session.change(item(format!("a{n}"), ItemKind::Agent { text: answer.into(), final_answer: true }));
    session.change(Change::Status { status: Status::Idle, turn: None, error: None });
}

#[tokio::test]
async fn a_task_messages_a_task_on_another_machine_by_its_id_or_name_and_the_reply_comes_back() {
    let (a, b, _links) = linked_pair("cross-send").await;
    let (lead, worker) = (named(&a, "Lead").await, named(&b, "Builder").await);
    let ((a_agents, a_inside), (b_agents, b_inside)) = (agents(&a).await, agents(&b).await);

    // By its bare id, as the live failure had it ("No task …").
    send(&a_agents, &a_inside, &lead, &worker, "by id").await.expect("a task on B by its id");
    let heard = until_said(&b, &worker, "by id").await;
    // Marked as the lead's words, by an id that routes back, and readable: its name with its machine.
    assert!(heard.contains(&format!("<!-- from: {lead}@{} -->", a.short())), "{heard}");
    assert!(heard.contains(&format!("Lead on Mac {}", a.short())), "{heard}");
    // By its name.
    send(&a_agents, &a_inside, &lead, "builder", "by name").await.expect("a task on B by its name");
    until_said(&b, &worker, "by name").await;
    // The reply, to the id its from-line gave ("notify isn't made on another Mac from here").
    send(&b_agents, &b_inside, &worker, &format!("{lead}@{}", a.short()), "the reply").await.expect("the reply to A");
    let back = until_said(&a, &lead, "the reply").await;
    assert!(back.contains(&format!("<!-- from: {worker}@{} -->", b.short())), "{back}");
    // A task no machine has.
    let nowhere = send(&a_agents, &a_inside, &lead, "Nobody", "lost").await;
    assert!(nowhere.as_ref().is_err_and(|e| e.contains("No task")), "{nowhere:?}");
}

#[tokio::test]
async fn a_task_waiting_on_one_on_another_machine_is_woken_when_its_turn_ends() {
    let (a, b, _links) = linked_pair("cross-wake").await;
    // A turn's ending checked, as Zero checks it: a wait nothing will end is told so.
    a.zerod.daemon.require_endings();
    a.zerod.daemon.set_following(a.zerod.following.clone());
    let (lead, worker) = (named(&a, "Lead").await, named(&b, "Builder").await);
    let (a_agents, a_inside) = agents(&a).await;
    // By the id its from-line gives, as a reply goes: nothing on A asked for B's tasks before.
    send(&a_agents, &a_inside, &lead, &format!("{worker}@{}", b.short()), "build it").await.unwrap();
    until_said(&b, &worker, "build it").await;
    let waits = format!("[zero: waiting on {worker}@{}]", b.short());
    turn(&a, &lead, 1, &format!("Asked Builder.\n\n{waits}")).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!texts(&a, &lead).contains(zerod::daemon::NOTHING_WAKES_MARK), "a task on another machine wakes it: {}", texts(&a, &lead));
    turn(&b, &worker, 1, "Built it.").await;
    let woken = until_said(&a, &lead, "Built it.").await;
    assert!(woken.contains("Builder on Mac"), "{woken}");
    // A task no linked machine has is nothing that wakes a task waiting on it.
    let other = named(&a, "Other").await;
    turn(&a, &other, 1, &format!("[zero: waiting on 01a2000000000099@{}]", b.short())).await;
    until_said(&a, &other, zerod::daemon::NOTHING_WAKES_MARK).await;
}

#[tokio::test]
async fn words_to_a_task_that_moved_away_reach_it_where_it_went_not_its_copy_put_away() {
    let (a, b, _links) = linked_pair("cross-moved").await;
    let (lead, old) = (named(&a, "Lead").await, named(&a, "Builder").await);
    let moved = named(&b, "Builder").await;
    a.zerod.daemon.archive(&old).await.unwrap();
    let record = json!({&old: {"device": b.device(), "session": moved}});
    std::fs::write(a.zerod.daemon.home().join("moved.json"), record.to_string()).unwrap();
    let (a_agents, a_inside) = agents(&a).await;
    send(&a_agents, &a_inside, &lead, &old, "by its old id").await.expect("the moved task, by its old id");
    until_said(&b, &moved, "by its old id").await;
    assert!(a.zerod.daemon.get(&old).is_none(), "its copy here stays put away");
}

#[tokio::test]
async fn an_agents_task_list_has_every_machines_tasks_with_where_each_runs() {
    let (a, b, _links) = linked_pair("cross-tasks").await;
    let (lead, worker) = (named(&a, "Lead").await, named(&b, "Builder").await);
    let (a_agents, a_inside) = agents(&a).await;
    *a_inside.lock().unwrap() = lead.clone();
    let list = call(&a_agents, json!({"op": "list", "macs": true})).await.unwrap();
    let rows = list.as_array().unwrap();
    assert!(rows.iter().any(|t| t["id"] == lead.as_str()), "{list}");
    let there = rows.iter().find(|t| t["id"] == format!("{worker}@{}", b.short())).unwrap_or_else(|| panic!("B's task: {list}"));
    assert_eq!(there["deviceName"], format!("Mac {}", b.short()));
}

#[tokio::test]
async fn a_name_on_both_machines_is_the_task_here_to_a_waiter_here() {
    let (a, b, _links) = linked_pair("cross-same-name").await;
    let (lead, here) = (named(&a, "Lead").await, named(&a, "Reviewer").await);
    let there = named(&b, "Reviewer").await;
    let (b_agents, b_inside) = agents(&b).await;
    // B's Reviewer has written to A, so A knows of it.
    send(&b_agents, &b_inside, &there, &format!("{lead}@{}", a.short()), "hello").await.unwrap();
    until_said(&a, &lead, "hello").await;
    turn(&a, &lead, 1, "[zero: waiting on Reviewer]").await;
    turn(&b, &there, 1, "Reviewed the other one.").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!texts(&a, &lead).contains("Reviewed the other one."), "B's Reviewer woke A's waiter on its own: {}", texts(&a, &lead));
    turn(&a, &here, 1, "Reviewed it.").await;
    until_said(&a, &lead, "Reviewed it.").await;
}
