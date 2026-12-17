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

fn server(name: &str, value: &str) -> zerod::mcp_servers::McpServer {
    serde_json::from_value(json!({
        "name": name, "command": "/bin/echo", "args": ["hi"],
        "env": [{"name": "TOKEN", "value": value, "from": "file"}],
    }))
    .unwrap()
}

fn servers_of(mac: &Mac) -> Vec<zerod::mcp_servers::McpServer> {
    servers(mac)
}

fn servers(mac: &Mac) -> Vec<zerod::mcp_servers::McpServer> {
    mac.zerod.daemon.mcp_servers.list()
}

fn value_of(mac: &Mac, name: &str) -> Option<String> {
    servers(mac).into_iter().find(|s| s.name == name)?.env.into_iter().find(|v| v.name == "TOKEN")?.value
}

#[tokio::test]
async fn an_mcp_server_reaches_the_other_machine_with_its_values_and_a_delete_follows() {
    let (a, b) = (mac("shared-mcp-a").await, mac("shared-mcp-b").await);
    pair(&a, &b);
    let _link = plug(&a, &b);
    let saved = a.zerod.daemon.mcp_servers.save(server("Tracker", "fake-1")).unwrap();
    until("B has it, value and all", || value_of(&b, "Tracker").as_deref() == Some("fake-1")).await;
    assert_eq!(servers(&b)[0].id, saved.id, "one id on both");
    // Its value is kept for the owner alone, as mcp-servers.json is.
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(b.home.join("shared.json")).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "shared.json holds values: the owner's alone");
    b.zerod.daemon.mcp_servers.delete(&saved.id).unwrap();
    until("the delete reached A", || servers(&a).is_empty()).await;
}

#[tokio::test]
async fn the_first_sync_keeps_both_machines_mcp_servers() {
    let (a, b) = (mac("shared-mcp-union-a").await, mac("shared-mcp-union-b").await);
    a.zerod.daemon.mcp_servers.save(server("Here", "fake-a")).unwrap();
    b.zerod.daemon.mcp_servers.save(server("There", "fake-b")).unwrap();
    pair(&a, &b);
    let _link = plug(&a, &b);
    until("both have both", || {
        [&a, &b].iter().all(|m| value_of(m, "Here").as_deref() == Some("fake-a") && value_of(m, "There").as_deref() == Some("fake-b"))
    })
    .await;
}

/// A home whose user set up MCP servers in Claude Code itself: two of the user's own, one a project's.
fn claude_code_servers(home: &std::path::Path) {
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    let config = json!({
        "mcpServers": {
            "remote-tracker": {"type": "http", "url": "https://mcp.example.com/mcp"},
            "local-tool": {"command": "/bin/echo", "args": ["x"], "env": {"TOKEN": "fake-cc"}},
        },
        "projects": {"/somewhere": {"mcpServers": {"project-only": {"command": "/bin/echo"}}}},
    });
    std::fs::write(home.join(".claude.json"), config.to_string()).unwrap();
}

/// A home with one Claude account folder of Zero's, whose Claude Code has one server of its own.
fn claude_folder(home: &std::path::Path) {
    let folder = home.join("claude-homes").join("acct");
    std::fs::create_dir_all(&folder).unwrap();
    let own = json!({"mcpServers": {"local-tool": {"command": "/bin/b-own"}}});
    std::fs::write(folder.join(".claude.json"), own.to_string()).unwrap();
}

fn folder_servers(mac: &Mac) -> Value {
    let file = mac.home.join("claude-homes").join("acct").join(".claude.json");
    serde_json::from_slice::<Value>(&std::fs::read(file).unwrap()).unwrap()["mcpServers"].clone()
}

#[tokio::test]
async fn claude_codes_own_mcp_servers_reach_the_other_machines_claude_folders() {
    let a = mac_with("shared-cc-a", claude_code_servers).await;
    let b = mac_with("shared-cc-b", claude_folder).await;
    pair(&a, &b);
    let _link = plug(&a, &b);
    until("B's Claude folder has the user's remote one", || folder_servers(&b)["remote-tracker"]["url"] == "https://mcp.example.com/mcp")
        .await;
    let servers = folder_servers(&b);
    assert_eq!(servers["local-tool"]["command"], "/bin/b-own", "B's own of that name kept: {servers}");
    assert!(servers["project-only"].is_null(), "a project's stays its machine's: {servers}");
    // Claude Code's own stay Claude Code's: Zero's list is untouched on both, so a sign-in Claude Code holds still holds.
    assert!(servers_of(&a).is_empty() && servers_of(&b).is_empty());
}

fn loop_text(mac: &Mac, name: &str) -> Option<String> {
    mac.zerod.loops.read(name).ok().map(|l| l.body)
}

#[tokio::test]
async fn a_loop_reaches_the_other_machine_and_a_delete_follows() {
    let (a, b) = (mac("shared-loop-a").await, mac("shared-loop-b").await);
    // One an older build left as a file.
    std::fs::create_dir_all(a.home.join("loops")).unwrap();
    std::fs::write(a.home.join("loops").join("kept-a.md"), "From A before").unwrap();
    b.zerod.loops.save("kept-b", "", "From B before").unwrap();
    pair(&a, &b);
    let _link = plug(&a, &b);
    until("the first sync keeps both", || {
        [&a, &b].iter().all(|m| loop_text(m, "kept-a").as_deref() == Some("From A before") && loop_text(m, "kept-b").is_some())
    })
    .await;
    call(&a.socket, json!({"op": "saveLoop", "name": "ship", "description": "Ship it", "body": "Do the release"})).await.unwrap();
    until("B has it", || loop_text(&b, "ship").as_deref() == Some("Do the release")).await;
    call(&b.socket, json!({"op": "deleteLoop", "name": "ship"})).await.unwrap();
    until("the delete reached A", || loop_text(&a, "ship").is_none()).await;
}

#[tokio::test]
async fn a_shared_loop_name_never_writes_outside_the_loops_folder() {
    let a = mac("shared-loop-escape").await;
    let entry = |text: &str| json!({"value": text, "wall": 1, "count": 0, "by": "peer"});
    let given = json!({"loop/../escaped": entry("out"), "loop/fine": entry("in")});
    assert!(zerod::shared::take(&a.zerod, &given, "peer"));
    assert_eq!(loop_text(&a, "fine").as_deref(), Some("in"));
    assert!(!a.home.join("escaped.md").exists(), "a peer's name left the loops folder");
}

async fn settings(mac: &Mac) -> Value {
    call(&mac.socket, json!({"op": "settings"})).await.unwrap()
}

#[tokio::test]
async fn shared_settings_reach_the_other_machine_and_each_keeps_its_own() {
    let (a, b) = (mac("shared-settings-a").await, mac("shared-settings-b").await);
    pair(&a, &b);
    let _link = plug(&a, &b);
    let git = json!({"enabled": true, "login": "agent-bot", "name": "Agent", "email": "a@example.com", "folders": ["/only/on/a"]});
    // Not "subagents": configure sets that process-wide, and other tests read it.
    let given = json!({"op": "configure", "ttl": 120, "plainAnswers": true, "terminal": "/Applications/Elsewhere.app", "places": "echo []", "git": git});
    call(&a.socket, given).await.unwrap();
    for _ in 0..500 {
        let theirs = settings(&b).await;
        if theirs["ttl"] == 120 && theirs["plainAnswers"] == true {
            assert!(theirs["terminal"].is_null(), "a machine's terminal is its own: {theirs}");
            assert!(theirs["places"].is_null(), "a machine's places command is its own: {theirs}");
            // Agents' git too (the lead, 2026-12-12): its key stays on A, which signs for B (`git/signer`).
            assert_eq!(theirs["git"]["login"], "agent-bot", "agents commit as the same account everywhere: {theirs}");
            call(&b.socket, json!({"op": "configure", "ttl": 60})).await.unwrap();
            until("A has B's change", || zerod::server::Settings::load(a.zerod.daemon.home()).ttl == Some(60)).await;
            let ours = settings(&a).await;
            assert_eq!(ours["git"]["login"], "agent-bot", "A's own git kept");
            assert_eq!(ours["terminal"], "/Applications/Elsewhere.app");
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("B never had A's settings: {}", settings(&b).await)
}

async fn pad_tool(mac: &Mac, tool: &str, args: Value) -> Value {
    call(&mac.socket, json!({"op": "pad", "tool": tool, "args": args})).await.unwrap()
}

#[tokio::test]
async fn a_pad_keeps_its_id_and_folder_on_the_other_machine_and_its_changes_follow() {
    let (a, b) = (mac("shared-pad-a").await, mac("shared-pad-b").await);
    pair(&a, &b);
    let _link = plug(&a, &b);
    let made = pad_tool(&a, "create", json!({"title": "Plan", "folder": "Work", "content": "# Plan\n\nFirst\n"})).await;
    let id = made["id"].as_str().unwrap().to_string();
    until("B has it under its id", || b.zerod.pads.read(&id, None).is_ok_and(|p| p.folder == "Work" && p.content.contains("First"))).await;
    pad_tool(&b, "write", json!({"pad": id, "content": "# Plan\n\nSecond\n"})).await;
    until("A has B's text", || a.zerod.pads.read(&id, None).is_ok_and(|p| p.content.contains("Second"))).await;
    pad_tool(&a, "delete", json!({"pad": id})).await;
    until("gone on B", || b.zerod.pads.read(&id, None).is_err()).await;
}

#[tokio::test]
async fn an_empty_folders_removal_reaches_the_other_machine_once_its_pads_moved_out() {
    let (a, b) = (mac("shared-unfold-a").await, mac("shared-unfold-b").await);
    pair(&a, &b);
    let _link = plug(&a, &b);
    let old = pad_tool(&a, "create", json!({"title": "Plan", "folder": "Old/Plans"})).await["id"].as_str().unwrap().to_string();
    let busy = pad_tool(&a, "create", json!({"title": "Notes", "folder": "Busy"})).await["id"].as_str().unwrap().to_string();
    until("B has both", || b.zerod.pads.folders() == ["Busy", "Old", "Old/Plans"]).await;
    // A file of B's own, never shared, keeps its folder there.
    std::fs::write(b.zerod.pads.root().join("Busy/sketch.png"), "").unwrap();
    for id in [&old, &busy] {
        pad_tool(&a, "move", json!({"pad": id, "folder": "New"})).await;
    }
    pad_tool(&a, "folder", json!({"folder": "Old", "remove": true})).await;
    pad_tool(&a, "folder", json!({"folder": "Busy", "remove": true})).await;
    assert_eq!(a.zerod.pads.folders(), ["New"]);
    until("B's emptied folder gone, its busy one kept", || b.zerod.pads.folders() == ["Busy", "New"]).await;
    assert!(b.zerod.pads.root().join("Busy/sketch.png").exists());
    // Made again and removed again, the second removal reaches B too.
    pad_tool(&a, "folder", json!({"folder": "Old"})).await;
    until("B has it again", || b.zerod.pads.folders().contains(&"Old".to_string())).await;
    pad_tool(&a, "folder", json!({"folder": "Old", "remove": true})).await;
    until("gone again on B", || !b.zerod.pads.folders().contains(&"Old".to_string())).await;
}

#[tokio::test]
async fn a_later_item_keeps_its_id_on_the_other_machine_and_its_changes_follow() {
    let (a, b) = (mac("shared-later-a").await, mac("shared-later-b").await);
    pair(&a, &b);
    let _link = plug(&a, &b);
    let saved =
        call(&a.socket, json!({"op": "later", "tool": "save", "args": {"note": "Read the paper", "artifact": "All of it"}})).await.unwrap();
    let id = saved["id"].as_str().unwrap().to_string();
    until("B has it", || {
        b.zerod.later.view(&id, None).is_ok_and(|i| i.note == "Read the paper" && i.artifact.as_deref() == Some("All of it"))
    })
    .await;
    call(&b.socket, json!({"op": "later", "tool": "edit", "args": {"item": id, "done": true}})).await.unwrap();
    until("A has it done", || a.zerod.later.view(&id, None).is_ok_and(|i| i.done)).await;
    call(&a.socket, json!({"op": "later", "tool": "delete", "args": {"item": id}})).await.unwrap();
    until("gone on B", || b.zerod.later.view(&id, None).is_err()).await;
}

#[tokio::test]
async fn an_edit_made_outside_zero_survives_an_unrelated_sync() {
    let (a, b) = (mac("shared-edit-a").await, mac("shared-edit-b").await);
    pair(&a, &b);
    let _link = plug(&a, &b);
    call(&a.socket, json!({"op": "saveLoop", "name": "kept", "body": "As saved"})).await.unwrap();
    let made = pad_tool(&a, "create", json!({"title": "Notes", "content": "As saved\n"})).await;
    let id = made["id"].as_str().unwrap().to_string();
    until("B has both", || loop_text(&b, "kept").is_some() && b.zerod.pads.read(&id, None).is_ok()).await;
    // An editor writes both files on A; then B changes something else.
    let pad_file = a.zerod.pads.root().join("Notes.md");
    std::fs::write(&pad_file, "Edited by hand\n").unwrap();
    std::fs::write(a.zerod.loops.root().join("kept.md"), "Edited by hand").unwrap();
    b.zerod.daemon.workspaces.save(workspace("", "Elsewhere")).unwrap();
    call(&b.socket, json!({"op": "saveLoop", "name": "other", "body": "B's"})).await.unwrap();
    until("A has B's changes", || a.zerod.daemon.workspaces.find("Elsewhere").is_ok() && loop_text(&a, "other").is_some()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(std::fs::read_to_string(&pad_file).unwrap(), "Edited by hand\n", "the pad's edit was put back");
    assert_eq!(loop_text(&a, "kept").as_deref(), Some("Edited by hand"), "the loop's edit was put back");
}

#[tokio::test]
async fn pads_cross_whole_in_parts_and_a_later_change_sends_only_itself() {
    let (a, b) = (mac("shared-large-a").await, mac("shared-large-b").await);
    // Parts of 50 KB: three pads of 40 KB take three (production's are 4 MB, too slow to fill in a debug build).
    b.zerod.daemon.shared.set_part(50_000);
    let text = "word ".repeat(8_000);
    let mut ids = vec![];
    for title in ["Big one", "Big two", "Big three"] {
        let made = pad_tool(&b, "create", json!({"title": title, "content": text})).await;
        ids.push(made["id"].as_str().unwrap().to_string());
    }
    assert!(b.zerod.daemon.shared.batches(0, "a machine").0.len() >= 3, "the first sync goes in parts");
    pair(&a, &b);
    let (_plug, from_b) = super::federation::counted(&a, &b);
    until("A has all of them", || ids.iter().all(|id| a.zerod.pads.read(id, None).is_ok_and(|p| p.content.len() == text.len()))).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = from_b.load(std::sync::atomic::Ordering::SeqCst);
    call(&b.socket, json!({"op": "saveLoop", "name": "small", "body": "A small change"})).await.unwrap();
    until("A has the loop", || loop_text(&a, "small").is_some()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let spent = from_b.load(std::sync::atomic::Ordering::SeqCst) - before;
    assert!(spent < 20_000, "a loop's change sent the pads again: {spent} bytes");
}

/// A home with Slack and Linear connected by an older build: their tokens in the files, moved into the vault as it opens.
fn connected_integrations(home: &std::path::Path) {
    let slack =
        json!([{"token": "xoxp-one", "team": {"id": "T1", "name": "Acme", "domain": "acme"}, "userId": "U1", "channels": {"eng": "C1"}}]);
    std::fs::write(home.join("slack.json"), slack.to_string()).unwrap();
    let linear = json!({"name": "Acme", "url_key": "acme", "access": "lin_access", "refresh": "lin_refresh", "expires": 9_999_999_999i64, "teams": ["ENG"]});
    std::fs::write(home.join("linear.json"), linear.to_string()).unwrap();
}

fn file(mac: &Mac, name: &str) -> String {
    std::fs::read_to_string(mac.home.join(name)).unwrap_or_default()
}

#[tokio::test]
async fn integrations_setup_reaches_the_other_machine_and_their_tokens_only_over_the_link() {
    let a = mac_with("shared-int-a", connected_integrations).await;
    let b = mac("shared-int-b").await;
    pair(&a, &b);
    let _link = plug(&a, &b);
    until("B has Slack and Linear with their tokens", || {
        b.zerod.integrations.slack_teams().len() == 1
            && b.zerod.integrations.linear_workspace().as_deref() == Some("Acme")
            && file(&b, "secrets.json").contains("xoxp-one")
            && file(&b, "secrets.json").contains("lin_access")
    })
    .await;
    assert_eq!(b.zerod.integrations.slack_state()[0]["channels"]["eng"], "C1");
    assert!(!file(&b, "secrets.json").contains("lin_refresh"), "Linear's refresh token stays where it was made");
    for mac in [&a, &b] {
        let shared = file(mac, "shared.json");
        assert!(!["xoxp-one", "lin_access", "lin_refresh"].iter().any(|t| shared.contains(t)), "a token in shared.json");
    }
    a.zerod.integrations.set_writes(Some(true), None).unwrap();
    until("the switch reached B", || b.zerod.integrations.writes().slack_posts).await;
    b.zerod.integrations.disconnect_slack("T1").unwrap();
    until("disconnected on A too", || a.zerod.integrations.slack_teams().is_empty() && !file(&a, "secrets.json").contains("xoxp-one"))
        .await;
    a.zerod.integrations.disconnect_linear().unwrap();
    until("Linear gone from B", || b.zerod.integrations.linear_workspace().is_none() && !file(&b, "secrets.json").contains("lin_access"))
        .await;
}

/// Zero's own sign-in to an MCP server: the machine that made it keeps its refresh token, the others get its access
/// token, never in shared.json; one that signed in itself keeps its own.
#[tokio::test]
async fn zeros_own_mcp_sign_in_reaches_the_other_machine_as_its_access_alone() {
    let url = "https://mcp.example.com/mcp";
    let vault = |access: &str, refresh: &str| {
        json!({"mcp": {"srv1": {"resource": url, "token_endpoint": "https://auth.example.com/token", "client_id": "c1",
                                "access": access, "refresh": refresh, "expires": 9_999_999_999i64}}})
        .to_string()
    };
    let held = vault("mcp-access", "mcp-refresh");
    let a = mac_with("shared-zmcp-a", |home| std::fs::write(home.join("secrets.json"), &held).unwrap()).await;
    let b = mac("shared-zmcp-b").await;
    pair(&a, &b);
    let _link = plug(&a, &b);
    until("B has A's access token", || b.zerod.integrations.mcp_access("srv1", url) == Some(Some("mcp-access".into()))).await;
    assert!(!file(&b, "secrets.json").contains("mcp-refresh"), "the refresh token stays where it was made");
    for mac in [&a, &b] {
        assert!(!file(mac, "shared.json").contains("mcp-access"), "a token in shared.json");
    }
    // One signed in on its own: a newer copy never goes over it.
    let own = vault("own-access", "own-refresh");
    let c = mac_with("shared-zmcp-c", |home| std::fs::write(home.join("secrets.json"), &own).unwrap()).await;
    let newer =
        json!({"mcp/srv1": {"value": {"resource": url, "access": "their-access", "expires": 9_999_999_999i64}, "at": zerod::now_ms()}});
    assert!(c.zerod.integrations.take_tokens(&newer).is_empty());
    assert_eq!(c.zerod.integrations.mcp_access("srv1", url), Some(Some("own-access".into())));
}

/// Agents' commits on a machine without the signing key are signed by the machine that has it, over their link: the
/// settings come along, the key never does. With no link the commit fails, never made unsigned.
#[tokio::test]
async fn agents_commits_are_signed_over_the_link_by_the_machine_with_the_key() {
    let settings = json!({"git": {"enabled": true, "name": "Agent", "email": "agent@example.com"}}).to_string();
    let a = mac_with("shared-sign-a", |home| {
        std::fs::write(home.join("settings.json"), &settings).unwrap();
        let made = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "agent", "-f"])
            .arg(zerod::git::key_path(home))
            .output()
            .unwrap();
        assert!(made.status.success());
    })
    .await;
    let b = mac("shared-sign-b").await;
    pair(&a, &b);
    // B asks A over its own link out to A (federation's asks go on the link the asker made).
    let links = [plug(&a, &b), plug(&b, &a)];
    until("B has the settings and who signs", || {
        zerod::server::Settings::load(&b.home).git.is_some_and(|g| g.enabled && g.email == "agent@example.com")
            && b.zerod.daemon.shared.get("git/signer").is_some()
    })
    .await;
    assert!(!zerod::git::key_path(&b.home).exists(), "the key stays where it is");
    for mac in [&a, &b] {
        assert!(!file(mac, "shared.json").contains("PRIVATE KEY"));
    }
    // A commit on B, in an agent's environment there.
    let public = b.zerod.daemon.shared.get("git/signer").unwrap()["public"].as_str().unwrap().to_string();
    // Through B's agents' socket, where an agent's git reaches it (ZERO_DAEMON): not Zero's.
    let mut agents = b.zerod.clone();
    agents.peers = std::sync::Arc::new(|_| false);
    let socket = b.home.join("agents.sock");
    tokio::spawn(zerod::server::serve(agents, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    let linked = zerod::git::Linked { public: public.clone(), zerod: env!("CARGO_BIN_EXE_zerod").into(), socket };
    let settings = zerod::server::Settings::load(&b.home).git.unwrap();
    let repo = b.home.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let vars = zerod::git::variables_for_linked(&settings, &zerod::git::key_path(&b.home), &repo, None, Some(&linked));
    // As a Mac's sandboxed task gets them: with no key here, the ssh-agent's signer doesn't replace the link's.
    let vars = zerod::git::through_agent(vars, &zerod::git::key_path(&b.home));
    assert!(std::fs::read_to_string(b.home.join("git-sign")).unwrap().contains("ZERO_GIT_SIGNER"));
    // Off the test's one thread, where both zerods answer: git waits on B's, which asks A's.
    let git = |args: &[&str]| {
        let mut git = tokio::process::Command::new("git");
        git.args(args)
            .current_dir(&repo)
            .env("HOME", &b.home)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Agent")
            .env("GIT_AUTHOR_EMAIL", "agent@example.com")
            .envs(vars.clone())
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true);
        async move { tokio::time::timeout(Duration::from_secs(60), git.output()).await.expect("git never waits for good").unwrap() }
    };
    assert!(git(&["init", "-q"]).await.status.success());
    let first = git(&["commit", "-q", "--allow-empty", "-m", "signed"]).await;
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let commit = String::from_utf8_lossy(&git(&["cat-file", "commit", "HEAD"]).await.stdout).into_owned();
    assert!(commit.contains("-----BEGIN SSH SIGNATURE-----"), "{commit}");
    let signers = b.home.join("allowed");
    std::fs::write(&signers, format!("agent@example.com {public}\n")).unwrap();
    let verified = git(&["-c", &format!("gpg.ssh.allowedSignersFile={}", signers.display()), "verify-commit", "HEAD"]).await;
    assert!(verified.status.success(), "{}", String::from_utf8_lossy(&verified.stderr));
    // Another process's environment made while no signer is known (git.rs holds it process-wide; CI ran a test beside
    // this one that cleared it): this process's commits still go through the link.
    let _ = zerod::git::variables_for_linked(&settings, &zerod::git::key_path(&b.home), &repo, None, None);
    let again = git(&["commit", "-q", "--allow-empty", "-m", "still signed"]).await;
    assert!(again.status.success(), "{}", String::from_utf8_lossy(&again.stderr));
    // The link gone: the commit fails, naming the machine with the key, which B still knows (the shared state keeps
    // it). Whether B has seen the link go yet or not: offline, gone offline or not answering, it isn't reachable.
    links.iter().for_each(|link| link.abort());
    let second = git(&["commit", "-q", "--allow-empty", "-m", "unsigned?"]).await;
    assert!(!second.status.success(), "made without a signature");
    let said = String::from_utf8_lossy(&second.stderr);
    assert!(said.contains("signing key is on") && said.contains("isn't reachable"), "{said}");
    let count = String::from_utf8_lossy(&git(&["rev-list", "--count", "HEAD"]).await.stdout).trim().to_string();
    assert_eq!(count, "2");
}

/// The agents' Git settings a machine took into its state with an older build, which didn't write them into its
/// settings.json, reach that file as its next link comes up; a change of another setting there first never deletes
/// them for every machine (compute, 2026-12-17: its tasks committed unsigned as the user).
#[tokio::test]
async fn shared_git_settings_an_older_build_took_reach_its_settings_and_survive_its_other_changes() {
    let git = json!({"enabled": true, "name": "Agent", "email": "agent@example.com", "agentsAuthor": true});
    let state = json!({"me": "b-machine", "entries": {"setting/git": {"value": git, "wall": 1, "count": 0, "by": "a-machine"}}});
    let b = mac_with("shared-gitset-b", |home| {
        std::fs::write(home.join("shared.json"), state.to_string()).unwrap();
        std::fs::write(home.join("settings.json"), r#"{"ttl": 60}"#).unwrap();
    })
    .await;
    // Another setting changed on B before any link.
    call(&b.socket, json!({"op": "configure", "ttl": 90})).await.unwrap();
    assert!(b.zerod.daemon.shared.get("setting/git").is_some(), "B's change of the TTL deleted the Git settings");
    let a = mac("shared-gitset-a").await;
    pair(&a, &b);
    let _link = plug(&a, &b);
    let has = |m: &Mac| {
        zerod::server::Settings::load(&m.home).git.is_some_and(|g| g.enabled && g.agents_author && g.email == "agent@example.com")
    };
    until("both have the Git settings", || has(&a) && has(&b)).await;
    assert_eq!(zerod::server::Settings::load(&b.home).ttl, Some(90), "B's own TTL is kept");
}

/// A loop a machine took into its state with an older build, which never wrote its file, reaches that file as its next
/// link comes up; a loop saved there first never deletes it for every machine.
#[tokio::test]
async fn a_loop_an_older_build_took_reaches_its_file_and_survives_its_other_changes() {
    let entry = json!({"value": "Kept everywhere", "wall": 1, "count": 0, "by": "a-machine"});
    let state = json!({"me": "b-machine", "entries": {"loop/kept": entry}});
    let b = mac_with("shared-oldloop-b", |home| std::fs::write(home.join("shared.json"), state.to_string()).unwrap()).await;
    call(&b.socket, json!({"op": "saveLoop", "name": "other", "body": "B's"})).await.unwrap();
    assert!(b.zerod.daemon.shared.get("loop/kept").is_some(), "B's save of another loop deleted it");
    let a = mac("shared-oldloop-a").await;
    pair(&a, &b);
    let _link = plug(&a, &b);
    until("both have both loops", || {
        [&a, &b].iter().all(|m| loop_text(m, "kept").as_deref() == Some("Kept everywhere") && loop_text(m, "other").is_some())
    })
    .await;
}

/// A write switch turned on before zerod shared them (no stamp yet) reaches a machine that never touched its own.
#[tokio::test]
async fn a_write_switch_set_before_sharing_reaches_a_machine_left_at_the_default() {
    let a = mac_with("shared-sw-a", |home| std::fs::write(home.join("secrets.json"), r#"{"slackPosts":true}"#).unwrap()).await;
    assert!(a.zerod.integrations.writes().slack_posts);
    let b = mac("shared-sw-b").await;
    pair(&a, &b);
    let _link = plug(&a, &b);
    until("the switch reached B", || b.zerod.integrations.writes().slack_posts).await;
    assert!(a.zerod.integrations.writes().slack_posts, "A keeps it");
}

#[tokio::test]
async fn the_latest_token_wins_on_both_machines_however_they_link() {
    let a = mac_with("shared-tok-a", connected_integrations).await;
    let b = mac_with("shared-tok-b", connected_integrations).await;
    // B's connected again since: a newer token (as if given by a third machine, stamped then).
    let newer = json!({"slack/T1": {"value": "xoxp-newer", "at": zerod::now_ms()}});
    assert!(!b.zerod.integrations.take_tokens(&newer).is_empty());
    pair(&a, &b);
    let (_ab, _ba) = (plug(&a, &b), plug(&b, &a));
    until("A has B's newer token", || file(&a, "secrets.json").contains("xoxp-newer")).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    for mac in [&a, &b] {
        assert!(file(mac, "secrets.json").contains("xoxp-newer") && !file(mac, "secrets.json").contains("xoxp-one"));
    }
}

/// The user's own agent files (agent_files.rs) on every machine: written where no file is, read through links, a link
/// into another of them kept a link, a change on one reaching the others. Never a file the machine has its own of,
/// never through a link of its own, never the trash.
#[tokio::test]
async fn the_users_agent_files_reach_every_machine_and_overwrite_none_of_theirs() {
    let write = |path: std::path::PathBuf, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let a = mac_with("shared-files-a", |home| {
        // CLAUDE.md a link into a folder of the user's own, outside every shared folder.
        write(home.join("rules/CLAUDE.md"), "the rules");
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::os::unix::fs::symlink(home.join("rules/CLAUDE.md"), home.join(".claude/CLAUDE.md")).unwrap();
        write(home.join(".claude/skills/own/SKILL.md"), "A's own");
        write(home.join(".claude/skills/.trash/old/SKILL.md"), "thrown away");
        write(home.join(".claude/commands/go.md"), "go");
        write(home.join(".agents/skills/both/SKILL.md"), "both v1");
        write(home.join(".agents/skills/both/run.sh"), "#!/bin/sh\n");
        std::fs::set_permissions(home.join(".agents/skills/both/run.sh"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("../../.agents/skills/both", home.join(".claude/skills/both")).unwrap();
        write(home.join(".codex/AGENTS.md"), "codex rules");
        write(home.join(".codex/skills/review/SKILL.md"), "codex skill");
        write(home.join(".codex/rules/default.rules"), "codex allow");
        // Codex's own skills, each install's: never shared.
        write(home.join(".codex/skills/.system/builtin/SKILL.md"), "codex's own");
        write(home.join(".config/opencode/skill/plan/SKILL.md"), "opencode skill");
        // A link a task could plant, to a hidden folder of the home: what it points to stays here.
        write(home.join(".ssh/id"), "secret");
        std::os::unix::fs::symlink(home.join(".ssh"), home.join(".claude/skills/leak")).unwrap();
    })
    .await;
    let b = mac_with("shared-files-b", |home| {
        write(home.join(".claude/skills/own/SKILL.md"), "B's own");
        write(home.join(".claude/agents/reviewer.md"), "B's reviewer");
        // Its commands folder a link elsewhere: nothing written through it.
        write(home.join("elsewhere/keep.md"), "keep");
        std::os::unix::fs::symlink(home.join("elsewhere"), home.join(".claude/commands")).unwrap();
    })
    .await;
    pair(&a, &b);
    let links = [plug(&a, &b), plug(&b, &a)];
    let read = |mac: &Mac, path: &str| std::fs::read_to_string(mac.home.join(path)).ok();
    until("B has A's files", || {
        read(&b, ".claude/CLAUDE.md").as_deref() == Some("the rules")
            && read(&b, ".agents/skills/both/SKILL.md").as_deref() == Some("both v1")
            && read(&b, ".codex/AGENTS.md").as_deref() == Some("codex rules")
            && read(&b, ".claude/skills/both/SKILL.md").is_some()
            && read(&b, ".codex/skills/review/SKILL.md").as_deref() == Some("codex skill")
            && read(&b, ".codex/rules/default.rules").as_deref() == Some("codex allow")
            && read(&b, ".config/opencode/skill/plan/SKILL.md").as_deref() == Some("opencode skill")
    })
    .await;
    until("A has B's", || read(&a, ".claude/agents/reviewer.md").as_deref() == Some("B's reviewer")).await;
    assert!(std::fs::symlink_metadata(b.home.join(".claude/skills/both")).unwrap().file_type().is_symlink(), "a link, not a copy");
    let mode = std::fs::metadata(b.home.join(".agents/skills/both/run.sh")).unwrap().permissions();
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&mode) & 0o111, 0o111, "still runs");
    assert_eq!(read(&b, ".claude/skills/own/SKILL.md").as_deref(), Some("B's own"), "B's own file stays");
    assert_eq!(read(&a, ".claude/skills/own/SKILL.md").as_deref(), Some("A's own"));
    assert!(!b.home.join(".claude/skills/.trash").exists(), "no trash");
    assert!(!b.home.join(".codex/skills/.system").exists(), "not Codex's own skills");
    assert!(!b.home.join("elsewhere/go.md").exists(), "nothing through B's link");
    assert!(std::fs::symlink_metadata(b.home.join(".claude/skills/leak")).is_err(), "nothing from a hidden folder");
    // Where a Claude task reads them: its account's folder, linked to the user's.
    b.zerod.daemon.signins.set_claude_dir(b.home.join(".claude"));
    let account = b
        .zerod
        .daemon
        .signins
        .save(crate::signins::signin(zerod::model::Provider::Claude, zerod::signins::Kind::ClaudeHome, "a@example.com"))
        .unwrap();
    let folder = b.zerod.daemon.signins.folder(zerod::model::Provider::Claude, &account.id).unwrap();
    assert_eq!(std::fs::read_to_string(folder.join("CLAUDE.md")).unwrap(), "the rules");
    assert_eq!(std::fs::read_to_string(folder.join("skills/both/SKILL.md")).unwrap(), "both v1");
    // A change on A reaches B; B's own file stays B's.
    tokio::time::sleep(Duration::from_millis(20)).await;
    std::fs::write(a.home.join(".agents/skills/both/SKILL.md"), "both v2, longer").unwrap();
    zerod::agent_files::sync(&a.zerod).await;
    until("B has the change", || read(&b, ".agents/skills/both/SKILL.md").as_deref() == Some("both v2, longer")).await;
    assert_eq!(read(&b, ".claude/skills/own/SKILL.md").as_deref(), Some("B's own"));
    // Each edits its own file of that name in turn: the other still keeps its own.
    let own = "agentfile/.claude/skills/own/SKILL.md";
    for (here, there, text, theirs) in [(&a, &b, "A's own, edited", "B's own"), (&b, &a, "B's own, edited", "A's own, edited")] {
        let before = there.zerod.daemon.shared.get(own);
        std::fs::write(here.home.join(".claude/skills/own/SKILL.md"), text).unwrap();
        zerod::agent_files::sync(&here.zerod).await;
        until("the edit's entry is there", || there.zerod.daemon.shared.get(own) != before).await;
        zerod::agent_files::sync(&there.zerod).await;
        assert_eq!(read(there, ".claude/skills/own/SKILL.md").as_deref(), Some(theirs), "its own stays");
        assert_eq!(read(here, ".claude/skills/own/SKILL.md").as_deref(), Some(text));
    }
    drop(links);
}

/// Claude Code's settings the user's machines share (agent_files.rs): the portable keys, merged into each machine's
/// own settings.json. Its hooks and status line run its own programs and stay; a key it has its own of stays its own;
/// a change on one reaches the others.
#[tokio::test]
async fn claude_codes_portable_settings_merge_into_each_machines_own_file() {
    let settings = |home: &std::path::Path, value: Value| {
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(home.join(".claude/settings.json"), serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    };
    let a = mac_with("shared-claude-settings-a", |home| {
        settings(
            home,
            json!({
                "attribution": {"commit": "", "pr": "", "sessionUrl": false},
                "model": "opus",
                "theme": "dark",
                "hooks": {"Stop": [{"command": "/Applications/A.app/notify"}]},
                "statusLine": {"command": "/Users/a/bin/line"},
            }),
        )
    })
    .await;
    let b = mac_with("shared-claude-settings-b", |home| settings(home, json!({"theme": "light", "hooks": {"Stop": []}, "verbose": true})))
        .await;
    pair(&a, &b);
    let links = [plug(&a, &b), plug(&b, &a)];
    let read = |mac: &Mac| -> Value {
        std::fs::read(mac.home.join(".claude/settings.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
    };
    until("B has A's attribution and model", || read(&b)["attribution"]["sessionUrl"] == false && read(&b)["model"] == "opus").await;
    let theirs = read(&b);
    assert_eq!(theirs["theme"], "light", "B's own stays");
    assert_eq!(theirs["hooks"], json!({"Stop": []}), "B's hooks stay B's");
    assert_eq!(theirs["verbose"], true, "the rest of B's file stays");
    assert!(theirs.get("statusLine").is_none(), "A's status line runs A's program");
    assert_eq!(read(&a)["theme"], "dark");
    assert!(read(&a).get("verbose").is_none(), "not a shared key");
    // A changes its attribution: B takes it.
    let key = "claudesetting/attribution";
    let before = b.zerod.daemon.shared.get(key);
    let mut mine = read(&a);
    mine["attribution"]["commit"] = json!("Made by the agents");
    settings(&a.home, mine);
    zerod::agent_files::sync(&a.zerod).await;
    until("the change's entry", || b.zerod.daemon.shared.get(key) != before).await;
    zerod::agent_files::sync(&b.zerod).await;
    assert_eq!(read(&b)["attribution"]["commit"], "Made by the agents");
    assert_eq!(read(&b)["theme"], "light");
    drop(links);
}

/// Claude Code's memory of a project (agent_files.rs) on every machine with a clone of it: keyed by the repository
/// (its origin), not the path, which differs from machine to machine. Another repository's stays its own.
#[tokio::test]
async fn project_memory_reaches_the_same_repository_at_another_path() {
    let clone = |home: &std::path::Path, at: &str, origin: &str| -> std::path::PathBuf {
        let repo = home.join(at);
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(
            repo.join(".git/config"),
            format!("[core]\n\tbare = false\n[remote \"origin\"]\n\turl = {origin}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n"),
        )
        .unwrap();
        repo
    };
    // A Claude Code session there, as it writes them: the folder it ran in, in its lines.
    let session = |home: &std::path::Path, repo: &std::path::Path| -> std::path::PathBuf {
        let folder = zerod::handoff::claude_folder(home, repo.to_str().unwrap());
        std::fs::create_dir_all(&folder).unwrap();
        let line = json!({"type": "user", "cwd": repo.canonicalize().unwrap(), "sessionId": "s1"});
        std::fs::write(folder.join("s1.jsonl"), format!("{line}\n")).unwrap();
        folder
    };
    let a = mac_with("shared-memory-a", |home| {
        let repo = clone(home, "work/app", "git@github.com:me/app.git");
        let folder = session(home, &repo);
        std::fs::create_dir_all(folder.join("memory")).unwrap();
        std::fs::write(folder.join("memory/MEMORY.md"), "- [Build](build.md) — one cargo at a time").unwrap();
        std::fs::write(folder.join("memory/build.md"), "one cargo at a time").unwrap();
        let other = clone(home, "work/other", "git@github.com:me/other.git");
        let folder = session(home, &other);
        std::fs::create_dir_all(folder.join("memory")).unwrap();
        std::fs::write(folder.join("memory/MEMORY.md"), "other's").unwrap();
    })
    .await;
    let b = mac_with("shared-memory-b", |home| {
        let repo = clone(home, "code/app-clone", "https://github.com/me/app");
        session(home, &repo);
        clone(home, "code/elsewhere", "https://github.com/me/elsewhere.git");
    })
    .await;
    pair(&a, &b);
    let links = [plug(&a, &b), plug(&b, &a)];
    let memory = |mac: &Mac, at: &str| zerod::handoff::claude_folder(&mac.home, mac.home.join(at).to_str().unwrap()).join("memory");
    until("B's clone has A's memory", || {
        std::fs::read_to_string(memory(&b, "code/app-clone").join("build.md")).ok().as_deref() == Some("one cargo at a time")
    })
    .await;
    assert!(memory(&b, "code/app-clone").join("MEMORY.md").exists());
    assert!(!memory(&b, "code/elsewhere").exists(), "another repository gets none");
    // B learns something there: A has it.
    std::fs::write(memory(&b, "code/app-clone").join("tests.md"), "targeted tests").unwrap();
    zerod::agent_files::sync(&b.zerod).await;
    until("A has B's", || std::fs::read_to_string(memory(&a, "work/app").join("tests.md")).ok().as_deref() == Some("targeted tests")).await;
    assert_eq!(std::fs::read_to_string(memory(&a, "work/other").join("MEMORY.md")).unwrap(), "other's");
    // A task started on B in a clone B has never run Claude Code in: its memory is there before the task's CLI starts.
    clone(&b.home, "code/fresh", "git@github.com:me/app.git");
    let fresh = b.home.join("code/fresh");
    let started =
        call(&b.socket, json!({"op": "start", "provider": "claude", "cwd": fresh.to_str().unwrap(), "prompt": "hi"})).await.unwrap();
    assert!(started["session"].is_string(), "{started}");
    assert_eq!(std::fs::read_to_string(memory(&b, "code/fresh").join("build.md")).ok().as_deref(), Some("one cargo at a time"));
    drop(links);
}

/// Claude Code's plugins (agent_files.rs): the marketplaces and the user's plugins on one machine installed on the
/// others by Claude Code itself, never copied, never with the user's confirmation taken for them (no -y). Each tried
/// once, not every minute.
#[tokio::test]
async fn claude_codes_plugins_are_installed_on_the_other_machine_by_claude_code() {
    let plugins = |home: &std::path::Path, markets: Value, installed: Value| {
        std::fs::create_dir_all(home.join(".claude/plugins")).unwrap();
        std::fs::write(home.join(".claude/plugins/known_marketplaces.json"), markets.to_string()).unwrap();
        std::fs::write(home.join(".claude/plugins/installed_plugins.json"), json!({"version": 2, "plugins": installed}).to_string())
            .unwrap();
    };
    // A stand-in claude: what it was asked, and in which home.
    let stand_in = |home: &std::path::Path| {
        let program = home.join("claude");
        // One that needs a command the user confirms: refused, as Claude Code refuses it without -y.
        let script = "#!/bin/sh\necho \"$HOME|$*\" >> \"$HOME/calls.txt\"\ncase \"$*\" in *risky@tools*) echo 'it runs a command: confirm it with -y' >&2; exit 1;; esac\n";
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        zerod::agent_files::use_claude(home, program);
    };
    let a = mac_with("shared-plugins-a", |home| {
        stand_in(home);
        plugins(
            home,
            json!({
                "tools": {"source": {"source": "github", "repo": "me/tools"}, "installLocation": "/Users/a/.claude/plugins/marketplaces/tools"},
                "local": {"source": {"source": "directory", "path": "/Users/a/nowhere/plugin"}},
            }),
            json!({
                "lint@tools": [{"scope": "user", "installPath": "/Users/a/.claude/plugins/cache/tools/lint"}],
                "risky@tools": [{"scope": "user", "installPath": "/x"}],
                "mine@tools": [{"scope": "project", "installPath": "/x"}],
                "both@tools": [{"scope": "user", "installPath": "/x"}],
            }),
        );
    })
    .await;
    let b = mac_with("shared-plugins-b", |home| {
        stand_in(home);
        plugins(home, json!({}), json!({"both@tools": [{"scope": "user", "installPath": "/y"}]}));
    })
    .await;
    pair(&a, &b);
    let links = [plug(&a, &b), plug(&b, &a)];
    let calls = || std::fs::read_to_string(b.home.join("calls.txt")).unwrap_or_default();
    until("B installs A's", || calls().contains("plugin install lint@tools")).await;
    let home = b.home.to_string_lossy();
    assert!(calls().contains(&format!("{home}|plugin marketplace add me/tools")), "{}", calls());
    assert!(calls().contains(&format!("{home}|plugin install lint@tools --scope user --json")), "{}", calls());
    // Its arguments, not the home's path before them (a test's temporary folder may be `zt-<pid>-y…`).
    let calls_now = calls();
    let mut args = calls_now.lines().filter_map(|line| line.split_once('|')).flat_map(|(_, args)| args.split_whitespace());
    assert!(!args.any(|a| a == "-y" || a == "--yes"), "the user confirms commands themselves: {calls_now}");
    assert!(!calls().contains("mine@tools"), "a project's plugin stays the project's");
    assert!(!calls().contains("both@tools"), "B has it");
    assert!(!calls().contains("nowhere"), "a folder B doesn't have");
    // The one that failed told the user, with the CLI's reason, once.
    let told = || b.zerod.inbox.asks().into_iter().filter(|a| a.title.contains("risky@tools")).collect::<Vec<_>>();
    until("B's user told", || told().len() == 1).await;
    assert!(told()[0].body.contains("confirm it with -y"), "{}", told()[0].body);
    assert!(!b.zerod.inbox.asks().iter().any(|a| a.title.contains("lint@tools")), "an install that worked tells no one");
    let before = calls();
    zerod::agent_files::sync(&b.zerod).await;
    assert_eq!(calls(), before, "tried once");
    assert_eq!(told().len(), 1, "told once");
    assert!(!a.home.join("calls.txt").exists(), "A has them all");
    assert!(!file(&b, "shared.json").contains("installPath"), "no paths of A's");
    drop(links);
}

/// Codex's config.toml and OpenCode's opencode.json go as Claude Code's settings do (agent_files.rs): their portable
/// keys merged into each machine's own file, its comments, tables, commands and paths kept.
#[tokio::test]
async fn codex_and_opencode_settings_merge_into_each_machines_own_file() {
    let write = |path: std::path::PathBuf, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let a = mac_with("shared-cli-settings-a", |home| {
        write(
            home.join(".codex/config.toml"),
            "# A's\nmodel = \"gpt-5.5\"\nmodel_reasoning_effort = \"high\"\nnotify = [\"/Applications/A.app/notify\"]\n\n[mcp_servers.x]\ncommand = \"/Users/a/bin/x\"\n",
        );
        write(
            home.join(".config/opencode/opencode.json"),
            &json!({"$schema": "https://opencode.ai/config.json", "model": "kimi", "enabled_providers": ["a", "b"], "plugin": ["/Users/a/p"]}).to_string(),
        );
    })
    .await;
    let b = mac_with("shared-cli-settings-b", |home| {
        write(home.join(".codex/config.toml"), "# B's own\nnotify = [\"/usr/bin/b\"]\nmodel_reasoning_effort = \"low\"\n\n[projects.\"/home/b/x\"]\ntrust_level = \"trusted\"\n");
    })
    .await;
    pair(&a, &b);
    let links = [plug(&a, &b), plug(&b, &a)];
    let read = |mac: &Mac, path: &str| std::fs::read_to_string(mac.home.join(path)).unwrap_or_default();
    until("B has A's model in both", || {
        read(&b, ".codex/config.toml").contains("model = \"gpt-5.5\"") && read(&b, ".config/opencode/opencode.json").contains("kimi")
    })
    .await;
    let codex = read(&b, ".codex/config.toml");
    assert!(codex.starts_with("# B's own\n"), "its comments stay: {codex}");
    assert!(codex.contains("model_reasoning_effort = \"low\""), "its own value stays: {codex}");
    assert!(codex.contains("notify = [\"/usr/bin/b\"]") && !codex.contains("A.app"), "its commands stay its own: {codex}");
    assert!(codex.contains("[projects.\"/home/b/x\"]\ntrust_level = \"trusted\"") && !codex.contains("mcp_servers"), "{codex}");
    assert!(codex.find("model = ").unwrap() < codex.find("[projects").unwrap(), "a top-level key, above the tables: {codex}");
    let opencode: Value = serde_json::from_str(&read(&b, ".config/opencode/opencode.json")).unwrap();
    assert_eq!(opencode["enabled_providers"], json!(["a", "b"]));
    assert!(opencode.get("plugin").is_none(), "A's plugin paths stay A's");
    // A changes its model: B's line is replaced, nothing else.
    let key = "codexsetting/model";
    let before = b.zerod.daemon.shared.get(key);
    write(a.home.join(".codex/config.toml"), &read(&a, ".codex/config.toml").replace("gpt-5.5", "gpt-6"));
    zerod::agent_files::sync(&a.zerod).await;
    until("the change's entry", || b.zerod.daemon.shared.get(key) != before).await;
    zerod::agent_files::sync(&b.zerod).await;
    let codex = read(&b, ".codex/config.toml");
    assert!(codex.contains("model = \"gpt-6\"") && !codex.contains("gpt-5.5"), "{codex}");
    assert_eq!(codex.matches("model = ").count(), 1, "{codex}");
    drop(links);
}

/// Zero's own sign-in to an MCP server, held where it was made: the other machine's copy reaches the tasks running
/// there, and a server their Claude Code marked as needing a sign-in (given it before the copy came, or after it ran
/// out) is tried again, as on the holder after its refresh. No sign-in per machine.
#[tokio::test]
async fn a_copy_of_zeros_mcp_sign_in_reaches_the_tasks_running_on_the_other_machine() {
    let url = "https://mcp.example/mcp";
    let a = mac_with("shared-mcp-copy-a", |home| {
        let token = json!({"resource": url, "access": "mcp-a1", "refresh": "mcp-r1", "expires": 9_999_999_999i64});
        std::fs::write(home.join("secrets.json"), json!({"mcp": {"docs": token}}).to_string()).unwrap();
    })
    .await;
    let b = mac("shared-mcp-copy-b").await;
    let cache = b.zerod.daemon.home().join("claude-homes/acct/mcp-needs-auth-cache.json");
    std::fs::create_dir_all(cache.parent().unwrap()).unwrap();
    std::fs::write(&cache, json!({"docs": {"timestamp": 1}, "other": {"timestamp": 1}}).to_string()).unwrap();
    pair(&a, &b);
    let _links = [plug(&a, &b), plug(&b, &a)];
    until("B has A's copy", || matches!(b.zerod.integrations.mcp_access("docs", url), Some(Some(_)))).await;
    until("B's Claude Code tries it again", || !std::fs::read_to_string(&cache).unwrap_or_default().contains("docs")).await;
    assert!(std::fs::read_to_string(&cache).unwrap().contains("other"), "another server's mark stays");
}
