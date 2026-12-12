//! One state across the user's machines (shared.rs): what two paired zerods share over their link (`peerState`, beside
//! `peerSignIns`), last writer wins per key, deletes kept. Workspaces first. Two zerods joined over plugs, as in
//! federation.rs.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use zerod::workspaces::Workspace;

use crate::federation::{Mac, mac, mac_with, pair, plug};
use crate::tunnel::call;

fn workspace(id: &str, name: &str) -> Workspace {
    Workspace { id: id.into(), name: name.into(), glyph: String::new(), color: String::new(), plain_answers: None, tasks: vec![] }
}

/// Its workspaces as (id, name), in its order.
fn named(mac: &Mac) -> Vec<(String, String)> {
    mac.zerod.daemon.workspaces.list().into_iter().map(|w| (w.id, w.name)).collect()
}

fn tasks_of(mac: &Mac, id: &str) -> Vec<String> {
    mac.zerod.daemon.workspaces.list().into_iter().find(|w| w.id == id).map(|w| w.tasks).unwrap_or_default()
}

/// Until `check` holds, for up to ten seconds.
async fn until(what: &str, check: impl Fn() -> bool) {
    for _ in 0..500 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("never: {what}")
}

/// A home with a workspaces.json an older build wrote: these names, no shared state yet.
fn older(names: &'static [&'static str]) -> impl FnOnce(&std::path::Path) {
    move |home| {
        let list: Vec<Value> =
            names.iter().map(|n| json!({"id": n.to_lowercase().replace(' ', "-"), "name": n, "glyph": "", "color": ""})).collect();
        std::fs::write(home.join("workspaces.json"), serde_json::to_vec(&list).unwrap()).unwrap();
    }
}

#[tokio::test]
async fn the_first_sync_is_a_union_and_loses_neither_side() {
    let a = mac_with("shared-union-a", older(&["Personal", "Better Stack", "Design", "Site", "Research"])).await;
    let b = mac_with("shared-union-b", older(&["Garden"])).await;
    pair(&a, &b);
    let _link = plug(&a, &b);
    until("both have all seven", || named(&a).len() == 7 && named(&b).len() == 7).await;
    let sorted = |mut list: Vec<(String, String)>| {
        list.sort();
        list
    };
    assert_eq!(sorted(named(&a)), sorted(named(&b)));
    assert!(named(&b).contains(&("garden".into(), "Garden".into())), "B's own workspace was lost: {:?}", named(&b));
    assert!(named(&b).contains(&("better-stack".into(), "Better Stack".into())), "A's came over under its id: {:?}", named(&b));
    // One order on both.
    until("one order", || named(&a) == named(&b)).await;
}

#[tokio::test]
async fn a_delete_stays_deleted_and_a_rename_on_both_converges_after_a_reconnect() {
    let (a, b) = (mac("shared-delete-a").await, mac("shared-delete-b").await);
    pair(&a, &b);
    a.zerod.daemon.workspaces.save_as(workspace("old", "Old"), true).unwrap();
    a.zerod.daemon.workspaces.save_as(workspace("both", "Both"), true).unwrap();
    let link = plug(&a, &b);
    until("B has both", || b.zerod.daemon.workspaces.exists("old") && b.zerod.daemon.workspaces.exists("both")).await;
    link.abort();
    tokio::time::sleep(Duration::from_millis(200)).await;

    // Apart: B deletes one; both rename the other, B later.
    b.zerod.daemon.workspaces.delete("old").unwrap();
    a.zerod.daemon.workspaces.save(workspace("both", "Renamed on A")).unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    b.zerod.daemon.workspaces.save(workspace("both", "Renamed on B")).unwrap();
    // A still has the one B deleted, and offers it again once linked.
    assert!(a.zerod.daemon.workspaces.exists("old"));

    let _link = plug(&a, &b);
    until("the delete reached A", || !a.zerod.daemon.workspaces.exists("old")).await;
    until("the later rename on both", || {
        let name = |m: &Mac| m.zerod.daemon.workspaces.list().into_iter().find(|w| w.id == "both").map(|w| w.name);
        name(&a).as_deref() == Some("Renamed on B") && name(&b).as_deref() == Some("Renamed on B")
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!b.zerod.daemon.workspaces.exists("old"), "the delete came back on B");
}

#[tokio::test]
async fn a_machine_offline_catches_up_when_its_link_returns() {
    let (a, b) = (mac("shared-offline-a").await, mac("shared-offline-b").await);
    pair(&a, &b);
    let link = plug(&a, &b);
    tokio::time::sleep(Duration::from_millis(200)).await;
    link.abort();
    b.zerod.daemon.workspaces.save_as(workspace("made-apart", "Made apart"), true).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!a.zerod.daemon.workspaces.exists("made-apart"), "it crossed with no link");
    let _link = plug(&a, &b);
    until("A caught up", || a.zerod.daemon.workspaces.exists("made-apart")).await;
}

#[tokio::test]
async fn an_agent_can_neither_save_a_workspace_nor_pass_as_a_peer() {
    let (mut a, b) = (mac("shared-agent-a").await, mac("shared-agent-b").await);
    pair(&a, &b);
    let _link = plug(&a, &b);
    a.zerod.peers = Arc::new(|_| false);
    let socket = a.home.join("agents.sock");
    tokio::spawn(zerod::server::serve_agents(a.zerod.clone(), socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let task = a.task().await;
    let inside = task.clone();
    a.zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let saved = call(&socket, json!({"op": "saveWorkspace", "session": task, "workspace": {"id": "", "name": "Agent's"}})).await;
    assert!(saved.is_err(), "an agent saved a workspace: {saved:?}");
    let state = json!({"workspace/evil": {"value": {"id": "evil", "name": "Evil"}, "wall": u64::MAX / 2, "count": 0, "by": "x"}});
    for socket in [&socket, &a.socket] {
        let peer = call(socket, json!({"op": "peerState", "session": task, "args": state})).await;
        assert!(peer.is_err(), "peerState off a link was taken: {peer:?}");
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    for m in [&a, &b] {
        assert!(m.zerod.daemon.workspaces.list().iter().all(|w| w.name != "Agent's" && w.id != "evil"));
    }
}

#[tokio::test]
async fn a_task_on_the_other_machine_lists_in_the_same_workspace() {
    let (a, b) = (mac("shared-home-a").await, mac("shared-home-b").await);
    pair(&a, &b);
    let _link = plug(&a, &b);
    let saved = b.zerod.daemon.workspaces.save(workspace("", "Better Stack")).unwrap();
    until("A has it", || a.zerod.daemon.workspaces.exists(&saved.id)).await;
    let task = b.task().await;
    b.zerod.daemon.place_in_workspace(&task, Some(&saved.id)).unwrap();
    for _ in 0..500 {
        let list = call(&a.socket, json!({"op": "list", "macs": true})).await.unwrap();
        let theirs = list.as_array().unwrap().iter().find(|s| s["id"].as_str().is_some_and(|id| id.starts_with(&format!("{task}@"))));
        if let Some(theirs) = theirs
            && theirs["workspace"] == saved.id.as_str()
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("B's task never listed on A in {}", saved.id)
}

#[tokio::test]
async fn the_manual_sort_is_one_order_on_every_machine() {
    let (a, b) = (mac("shared-sort-a").await, mac("shared-sort-b").await);
    pair(&a, &b);
    let _link = plug(&a, &b);
    let saved = a.zerod.daemon.workspaces.save(workspace("", "Work")).unwrap();
    until("B has it", || b.zerod.daemon.workspaces.exists(&saved.id)).await;
    let (here, there) = (a.task().await, b.task().await);
    // A's page lists B's task by its id on A: suffixed with B's short id.
    let mirrored = loop {
        let list = call(&a.socket, json!({"op": "list", "macs": true})).await.unwrap();
        if let Some(id) = list.as_array().unwrap().iter().filter_map(|s| s["id"].as_str()).find(|id| id.starts_with(&format!("{there}@"))) {
            break id.to_string();
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    };
    call(&a.socket, json!({"op": "arrangeTasks", "workspace": saved.id, "sessions": [mirrored, here]})).await.unwrap();
    assert_eq!(tasks_of(&a, &saved.id), vec![mirrored.clone(), here.clone()]);
    // On B the same order, each id as B knows it: its own bare, A's suffixed.
    until("B has A's order", || {
        let order = tasks_of(&b, &saved.id);
        order.len() == 2 && order[0] == there && order[1].starts_with(&format!("{here}@"))
    })
    .await;
}
