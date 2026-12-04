//! Devices: another Zero (a Mac, an iPhone) reaching this zerod through Zero.app, which says which device a connection
//! is for (`asDevice`). From then on every op on it is checked against the level the user gave that device.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::common::{fixture, play, temp_dir};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};

/// zerod on a home of its own; `app` says whether the next connection is Zero.app's.
async fn zerod(name: &str) -> (PathBuf, Arc<zerod::inbox::Inbox>, Arc<AtomicBool>) {
    zerod_at(temp_dir(name)).await
}

async fn zerod_at(home: PathBuf) -> (PathBuf, Arc<zerod::inbox::Inbox>, Arc<AtomicBool>) {
    let (socket, inbox, app, _) = serve_at(home).await;
    (socket, inbox, app)
}

/// The same, with its daemon.
async fn serve_at(home: PathBuf) -> (PathBuf, Arc<zerod::inbox::Inbox>, Arc<AtomicBool>, Arc<zerod::daemon::Daemon>) {
    // Every task started plays a recorded Claude start.
    let runtime: zerod::daemon::Runtime = Arc::new(|_, _, _| Ok(play(fixture("claude-command")).0));
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    inbox.configure(std::time::Duration::ZERO, 3600);
    let commands = || Arc::new(zerod::integrations::Commands::default());
    let integrations = zerod::integrations::Integrations::open(&home, commands());
    let app = Arc::new(AtomicBool::new(true));
    let peers: zerod::server::Peers = {
        let app = app.clone();
        Arc::new(move |_| app.load(Ordering::SeqCst))
    };
    let socket = home.join("zerod.sock");
    let daemon = zerod::daemon::Daemon::open(&home, runtime).unwrap();
    tokio::spawn(zerod::server::serve(
        zerod::server::Zerod {
            daemon: daemon.clone(),
            inbox: inbox.clone(),
            integrations: integrations.clone(),
            following: zerod::following::Following::open(&home, commands(), integrations),
            pads: Arc::new(zerod::pads::Pads::open(&home.join("scratchpads"))),
            later: Arc::new(zerod::later::Later::open(&home.join("later"))),
            loops: Arc::new(zerod::loops::Loops::open(&home.join("loops"))),
            browsers: zerod::browser::Browsers::open(&home),
            desktop: Default::default(),
            places: Default::default(),
            notices: tokio::sync::broadcast::channel(64).0,
            peers,
            mesh: Default::default(),
        },
        socket.clone(),
    ));
    for _ in 0..100 {
        if UnixStream::connect(&socket).await.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    (socket, inbox, app, daemon)
}

/// One connection, held across its requests.
struct Client {
    lines: tokio::io::Lines<BufReader<OwnedReadHalf>>,
    write: OwnedWriteHalf,
    next: u64,
    /// Every line read, events and answers.
    seen: Vec<String>,
}

impl Client {
    async fn connect(socket: &Path) -> Client {
        let (read, write) = UnixStream::connect(socket).await.unwrap().into_split();
        Client { lines: BufReader::new(read).lines(), write, next: 0, seen: vec![] }
    }

    /// A connection Zero.app opened for a device, bound to it.
    async fn device(socket: &Path, key: &str) -> Client {
        let mut client = Client::connect(socket).await;
        client.call(json!({"op": "asDevice", "key": key})).await.unwrap();
        client
    }

    async fn call(&mut self, mut request: Value) -> Result<Value, String> {
        self.next += 1;
        request["id"] = json!(self.next);
        self.write.write_all(format!("{request}\n").as_bytes()).await.unwrap();
        loop {
            let line = tokio::time::timeout(std::time::Duration::from_secs(5), self.lines.next_line())
                .await
                .expect("an answer")
                .unwrap()
                .expect("the connection open");
            self.seen.push(line.clone());
            let reply: Value = serde_json::from_str(&line).unwrap();
            if reply["id"] == json!(self.next) {
                return if reply["ok"] == true { Ok(reply["result"].clone()) } else { Err(reply["error"].as_str().unwrap().to_string()) };
            }
        }
    }

    /// Whether zerod closed the connection (nothing more to read), within a few seconds.
    async fn closed(&mut self) -> bool {
        let reading = async {
            loop {
                match self.lines.next_line().await {
                    Ok(Some(_)) => continue,
                    _ => return true,
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(5), reading).await.unwrap_or(false)
    }
}

async fn add(socket: &Path, key: &str, level: &str) {
    let device = json!({"key": key, "name": format!("{level} phone"), "kind": "phone", "level": level});
    Client::connect(socket).await.call(json!({"op": "saveDevice", "device": device})).await.unwrap();
}

fn ask(inbox: &zerod::inbox::Inbox) -> String {
    let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
    let mut ask = zerod::ask::Ask::new(zerod::ask::AskKind::Approve, "Ship it?", agent, 3600);
    ask.options = vec!["Yes".into(), "No".into()];
    inbox.create(ask, false).id
}

fn refused_for_level(result: Result<Value, String>, op: &str) {
    let error = result.expect_err(op);
    assert!(error.contains("this device"), "{op}: {error}");
}

#[tokio::test]
async fn the_app_keeps_devices_by_their_key() {
    let (socket, _, _) = zerod("devices-store").await;
    add(&socket, "a2V5LW9uZQ==", "watch").await;
    let mut app = Client::connect(&socket).await;
    let listed = app.call(json!({"op": "devices"})).await.unwrap();
    assert_eq!(listed[0]["key"], "a2V5LW9uZQ==");
    assert_eq!(listed[0]["kind"], "phone");
    assert_eq!(listed[0]["level"], "watch");
    let added = listed[0]["addedAt"].as_i64().unwrap();
    // Saved again: its level and name change, the rest stays.
    let changed = json!({"key": "a2V5LW9uZQ==", "name": "Phone", "kind": "phone", "level": "owner"});
    app.call(json!({"op": "saveDevice", "device": changed})).await.unwrap();
    let listed = app.call(json!({"op": "devices"})).await.unwrap();
    assert_eq!((listed.as_array().unwrap().len(), &listed[0]["level"], &listed[0]["name"]), (1, &json!("owner"), &json!("Phone")));
    assert_eq!(listed[0]["addedAt"].as_i64().unwrap(), added);
    let never = json!({"key": "a2V5LXR3bw==", "name": "x", "kind": "phone", "level": "never"});
    assert!(app.call(json!({"op": "saveDevice", "device": never})).await.is_err(), "never isn't a device's level");
    app.call(json!({"op": "removeDevice", "key": "a2V5LW9uZQ=="})).await.unwrap();
    assert_eq!(app.call(json!({"op": "devices"})).await.unwrap(), json!([]));
}

#[tokio::test]
async fn only_zero_app_manages_devices_or_says_which_one_a_connection_is() {
    let (socket, _, app) = zerod("devices-app-only").await;
    add(&socket, "d2F0Y2g=", "owner").await;
    app.store(false, Ordering::SeqCst);
    let mut agent = Client::connect(&socket).await;
    for request in [
        json!({"op": "asDevice", "key": "d2F0Y2g="}),
        json!({"op": "devices"}),
        json!({"op": "saveDevice", "device": {"key": "bWluZQ==", "name": "x", "kind": "mac", "level": "owner"}}),
        json!({"op": "removeDevice", "key": "d2F0Y2g="}),
    ] {
        let refused = agent.call(request.clone()).await.unwrap_err();
        assert!(refused.contains("only Zero.app"), "{request}: {refused}");
    }
    // Agents' own commands carry on as ever.
    let hello = agent.call(json!({"op": "hello"})).await.unwrap();
    assert_eq!(hello["version"], 1);
    // And the events it sends that an older zerod didn't, by name: a page reads on those and polls only for the rest.
    assert_eq!(hello["events"], json!(zerod::server::EVENTS));
    assert!(zerod::server::EVENTS.contains(&"browsers"));
}

#[tokio::test]
async fn an_unknown_key_gets_nothing() {
    let (socket, _, _) = zerod("devices-unknown").await;
    let mut stranger = Client::connect(&socket).await;
    assert!(stranger.call(json!({"op": "asDevice", "key": "bm9ib2R5"})).await.unwrap_err().contains("isn't a device"));
    assert!(stranger.closed().await, "closed at once");
}

#[tokio::test]
async fn a_connection_is_one_device_said_first_and_once() {
    let (socket, _, _) = zerod("devices-once").await;
    add(&socket, "b25l", "owner").await;
    let mut app = Client::connect(&socket).await;
    app.call(json!({"op": "hello"})).await.unwrap();
    assert!(app.call(json!({"op": "asDevice", "key": "b25l"})).await.unwrap_err().contains("first"));
    let mut phone = Client::device(&socket, "b25l").await;
    refused_for_level(phone.call(json!({"op": "asDevice", "key": "b25l"})).await, "asDevice again");
    // Even an owner device doesn't manage devices: that's this Mac's alone.
    refused_for_level(phone.call(json!({"op": "devices"})).await, "devices");
    refused_for_level(phone.call(json!({"op": "saveDevice", "device": {"key": "b25l", "level": "owner"}})).await, "saveDevice");
}

#[tokio::test]
async fn a_watch_device_reads_but_doesnt_answer() {
    let (socket, inbox, _) = zerod("devices-watch").await;
    add(&socket, "d2F0Y2g=", "watch").await;
    let id = ask(&inbox);
    let mut phone = Client::device(&socket, "d2F0Y2g=").await;
    phone.call(json!({"op": "board"})).await.unwrap();
    phone.call(json!({"op": "list"})).await.unwrap();
    assert_eq!(phone.call(json!({"op": "asks"})).await.unwrap()[0]["id"], json!(id));
    phone.call(json!({"op": "subscribe", "lazy": true})).await.unwrap();
    phone.call(json!({"op": "inbox"})).await.unwrap();
    refused_for_level(phone.call(json!({"op": "answerAsk", "ask": id, "option": 0, "text": "yes"})).await, "answerAsk");
    refused_for_level(phone.call(json!({"op": "choose", "ask": id, "option": 0})).await, "choose");
    refused_for_level(phone.call(json!({"op": "send", "session": "0123456789abcdef", "text": "go"})).await, "send");
    assert_eq!(inbox.ask(&id).unwrap().state, zerod::ask::AskState::Waiting);
}

#[tokio::test]
async fn a_work_device_answers_but_doesnt_change_settings() {
    let (socket, inbox, _) = zerod("devices-work").await;
    add(&socket, "d29yaw==", "work").await;
    let id = ask(&inbox);
    let mut phone = Client::device(&socket, "d29yaw==").await;
    phone.call(json!({"op": "answerAsk", "ask": id, "option": 0, "text": "yes"})).await.unwrap();
    assert_ne!(inbox.ask(&id).unwrap().state, zerod::ask::AskState::Waiting, "answered");
    refused_for_level(phone.call(json!({"op": "configure", "ttl": 60})).await, "configure");
    let server = json!({"name": "x", "command": "/bin/echo"});
    refused_for_level(phone.call(json!({"op": "saveMcpServer", "server": server})).await, "saveMcpServer");
    refused_for_level(
        phone.call(json!({"op": "saveSignIn", "signin": {"cli": "claude", "kind": "token", "label": "x"}})).await,
        "saveSignIn",
    );
}

/// A phone's grant is Work at most: one saved at Owner (before levels went, or by an old app) is refused what only an
/// Owner may do, a Watch phone stays at Watch, and a Mac paired the old way at Owner keeps its Owner ops.
#[tokio::test]
async fn no_phone_makes_an_owner_op() {
    let (socket, inbox, _) = zerod("devices-no-owner-phone").await;
    add(&socket, "b3duZXI=", "owner").await;
    add(&socket, "d2F0Y2g=", "watch").await;
    let mac = json!({"key": "bWFj", "name": "Mac mini", "kind": "mac", "level": "owner"});
    Client::connect(&socket).await.call(json!({"op": "saveDevice", "device": mac})).await.unwrap();
    let id = ask(&inbox);
    let mut phone = Client::device(&socket, "b3duZXI=").await;
    // Settings, MCP writes, workspaces, sign-in writes, connections and the network's writes; and an op no one has
    // classified yet.
    for request in [
        json!({"op": "configure", "ttl": 60}),
        json!({"op": "saveMcpServer", "server": {"name": "x", "command": "/bin/echo"}}),
        json!({"op": "deleteMcpServer", "name": "x"}),
        json!({"op": "saveWorkspace", "workspace": {"name": "Design"}}),
        json!({"op": "saveSignIn", "signin": {"cli": "claude", "kind": "token", "label": "x"}}),
        json!({"op": "deleteSignIn", "id": "x"}),
        json!({"op": "connectLinear", "args": {"token": "fake"}}),
        json!({"op": "machineInvite"}),
        json!({"op": "machineRemove", "args": {"machine": "00"}}),
        json!({"op": "somethingNew"}),
    ] {
        refused_for_level(phone.call(request.clone()).await, &request.to_string());
    }
    phone.call(json!({"op": "answerAsk", "ask": id, "option": 0, "text": "yes"})).await.unwrap();
    let mut watching = Client::device(&socket, "d2F0Y2g=").await;
    refused_for_level(watching.call(json!({"op": "send", "session": "0123456789abcdef", "text": "go"})).await, "send");
    let mut old_mac = Client::device(&socket, "bWFj").await;
    old_mac.call(json!({"op": "configure", "ttl": 60})).await.unwrap();
}

/// What a phone makes beyond Work: the accounts' use and the MCP servers read (values hidden), a task's permissions
/// set, and a task started with its own. A Watch phone none of them. An MCP server an agent proposes stays a Mac's.
#[tokio::test]
async fn a_phone_reads_use_and_servers_and_sets_a_tasks_permissions() {
    let (socket, inbox, _) = zerod("devices-phone-grant").await;
    add(&socket, "d29yaw==", "work").await;
    add(&socket, "d2F0Y2g=", "watch").await;
    let mut app = Client::connect(&socket).await;
    let server = json!({"name": "api", "command": "/bin/echo", "env": [{"name": "TOKEN", "value": "s3cret", "from": "file"}]});
    app.call(json!({"op": "saveMcpServer", "server": server})).await.unwrap();
    let mut phone = Client::device(&socket, "d29yaw==").await;
    phone.call(json!({"op": "signIns"})).await.unwrap();
    let listed = phone.call(json!({"op": "mcpServers"})).await.unwrap();
    assert_eq!(listed[0]["name"], "api");
    assert!(!listed.to_string().contains("s3cret"), "{listed}");
    let cwd = socket.parent().unwrap().to_str().unwrap();
    let started =
        phone.call(json!({"op": "start", "provider": "claude", "cwd": cwd, "prompt": "hi", "permissions": "unrestricted"})).await.unwrap();
    let session = started["session"].as_str().map(String::from).unwrap_or_else(|| started.as_str().unwrap_or_default().to_string());
    let listed = app.call(json!({"op": "list"})).await.unwrap();
    assert_eq!(listed[0]["permissions"], "unrestricted", "{listed}");
    phone.call(json!({"op": "setPermissions", "session": session, "permissions": "auto"})).await.unwrap();
    let mut watching = Client::device(&socket, "d2F0Y2g=").await;
    for request in
        [json!({"op": "signIns"}), json!({"op": "mcpServers"}), json!({"op": "setPermissions", "session": session, "permissions": "auto"})]
    {
        refused_for_level(watching.call(request.clone()).await, &request.to_string());
    }
    let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
    let mut proposal = zerod::ask::Ask::new(zerod::ask::AskKind::Approve, "Add api?", agent, 3600);
    proposal.options = vec!["Add".into(), "Don't".into()];
    proposal.mcp = Some(serde_json::from_value(json!({"name": "docs", "command": "/bin/echo"})).unwrap());
    let id = inbox.create(proposal, false).id;
    refused_for_level(phone.call(json!({"op": "choose", "ask": id, "option": 0})).await, "choose an MCP ask");
}

#[tokio::test]
async fn an_owner_configures_but_never_reads_a_secret() {
    let (socket, inbox, _) = zerod("devices-owner").await;
    let mac = json!({"key": "b3duZXI=", "name": "Mac mini", "kind": "mac", "level": "owner"});
    Client::connect(&socket).await.call(json!({"op": "saveDevice", "device": mac})).await.unwrap();
    let mut phone = Client::device(&socket, "b3duZXI=").await;
    phone.call(json!({"op": "configure", "ttl": 60})).await.unwrap();
    // A value kept in the file goes to its server, never back to a device: not listed, not echoed by a save.
    let server = json!({"name": "api", "command": "/bin/echo", "env": [{"name": "TOKEN", "value": "s3cret", "from": "file"}]});
    let saved = phone.call(json!({"op": "saveMcpServer", "server": server})).await.unwrap();
    assert!(!saved.to_string().contains("s3cret"), "{saved}");
    let listed = phone.call(json!({"op": "mcpServers"})).await.unwrap();
    assert_eq!(listed[0]["env"][0]["name"], "TOKEN");
    assert!(!listed.to_string().contains("s3cret"), "{listed}");
    // Saved back as it was shown, the value stays.
    let resaved = phone.call(json!({"op": "saveMcpServer", "server": listed[0].clone()})).await.unwrap();
    assert!(!resaved.to_string().contains("s3cret"));
    let mut app = Client::connect(&socket).await;
    assert!(app.call(json!({"op": "mcpServers"})).await.unwrap().to_string().contains("s3cret"), "Zero.app still sees it");
    // Nor in an agent's proposed server, on its ask.
    let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
    let mut proposal = zerod::ask::Ask::new(zerod::ask::AskKind::Approve, "Add api?", agent, 3600);
    proposal.mcp = Some(serde_json::from_value(server).unwrap());
    inbox.create(proposal, false);
    assert!(!phone.call(json!({"op": "asks"})).await.unwrap().to_string().contains("s3cret"));
    phone.call(json!({"op": "inbox"})).await.unwrap();
    // What drives the Mac or acts with the user's tokens isn't a device's, whatever its level.
    for request in [
        json!({"op": "slack", "args": {"method": "conversations.list"}}),
        json!({"op": "linear", "args": {"query": "{viewer{id}}"}}),
        json!({"op": "gitKey", "args": {"path": "/tmp/key"}}),
        json!({"op": "browserCall", "session": "s", "tool": "browser_tabs"}),
        json!({"op": "desktopAttach"}),
        json!({"op": "agentAsk"}),
    ] {
        refused_for_level(phone.call(request.clone()).await, &request.to_string());
    }
    // An op no one has classified yet is refused, not let through.
    refused_for_level(phone.call(json!({"op": "somethingNew"})).await, "somethingNew");
}

#[tokio::test]
async fn the_inbox_feed_to_a_device_carries_no_secret() {
    let (socket, inbox, _) = zerod("devices-feed").await;
    add(&socket, "d2F0Y2g=", "watch").await;
    let mut phone = Client::device(&socket, "d2F0Y2g=").await;
    let propose = || {
        let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
        let mut proposal = zerod::ask::Ask::new(zerod::ask::AskKind::Approve, "Add api?", agent, 3600);
        let server = json!({"name": "api", "command": "/bin/echo", "headers": [{"name": "X-Key", "value": "s3cret", "from": "file"}]});
        proposal.mcp = Some(serde_json::from_value(server).unwrap());
        inbox.create(proposal, false);
    };
    // One in the snapshot, one pushed after it.
    propose();
    phone.call(json!({"op": "inbox"})).await.unwrap();
    propose();
    let mut snapshot = false;
    loop {
        let line = tokio::time::timeout(std::time::Duration::from_secs(5), phone.lines.next_line()).await.unwrap().unwrap().unwrap();
        assert!(!line.contains("s3cret"), "{line}");
        let event: Value = serde_json::from_str(&line).unwrap();
        if event["event"] == "asks" {
            assert_eq!(event["asks"][0]["mcp"]["headers"][0]["name"], "X-Key");
            snapshot = true
        }
        if event["event"] == "ask" {
            assert_eq!(event["ask"]["mcp"]["headers"][0]["name"], "X-Key");
            break;
        }
    }
    assert!(snapshot);
}

#[tokio::test]
async fn below_owner_a_device_sets_no_permissions_and_adds_no_mcp_server() {
    let (socket, inbox, _) = zerod("devices-below-owner").await;
    let mac = json!({"key": "d29yaw==", "name": "Mac mini", "kind": "mac", "level": "work"});
    Client::connect(&socket).await.call(json!({"op": "saveDevice", "device": mac})).await.unwrap();
    let mut phone = Client::device(&socket, "d29yaw==").await;
    let cwd = socket.parent().unwrap().to_str().unwrap();
    phone.call(json!({"op": "start", "provider": "claude", "cwd": cwd, "prompt": "hi", "permissions": "unrestricted"})).await.unwrap();
    let listed = Client::connect(&socket).await.call(json!({"op": "list"})).await.unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed[0]["permissions"], "auto", "{listed}");
    // An agent's proposed server is an owner's to approve.
    let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
    let mut proposal = zerod::ask::Ask::new(zerod::ask::AskKind::Approve, "Add api?", agent, 3600);
    proposal.options = vec!["Add".into(), "Don't".into()];
    proposal.mcp = Some(serde_json::from_value(json!({"name": "api", "command": "/bin/echo"})).unwrap());
    let id = inbox.create(proposal, false).id;
    refused_for_level(phone.call(json!({"op": "choose", "ask": id, "option": 0})).await, "choose an MCP ask");
    refused_for_level(phone.call(json!({"op": "answerAsk", "ask": id, "option": 0, "text": ""})).await, "answer an MCP ask");
    assert_eq!(inbox.ask(&id).unwrap().state, zerod::ask::AskState::Waiting);
}

#[tokio::test]
async fn a_device_in_the_vault_at_never_is_no_device() {
    let home = temp_dir("devices-never");
    let device = json!({"key": "bmV2ZXI=", "name": "x", "kind": "phone", "level": "never", "addedAt": 0});
    // A zerod on a home of its own keeps its vault in secrets.json (vault.rs); the user's, in its Keychain item.
    std::fs::write(home.join("secrets.json"), json!({"devices": [device]}).to_string()).unwrap();
    let (socket, _, _) = zerod_at(home).await;
    let mut phone = Client::connect(&socket).await;
    assert!(phone.call(json!({"op": "asDevice", "key": "bmV2ZXI="})).await.unwrap_err().contains("isn't a device"));
    assert!(phone.closed().await);
}

#[tokio::test]
async fn devices_are_kept_in_the_vault_and_nowhere_anyone_edits() {
    let home = temp_dir("devices-vault");
    // Written where any of the user's processes can (an older devices.json, the settings): no device for it.
    let device = json!({"key": "Zm9yZ2Vk", "name": "x", "kind": "phone", "level": "owner", "addedAt": 0});
    std::fs::write(home.join("devices.json"), json!([device]).to_string()).unwrap();
    std::fs::write(home.join("settings.json"), json!({"devices": [device]}).to_string()).unwrap();
    let (socket, _, _) = zerod_at(home.clone()).await;
    let mut forged = Client::connect(&socket).await;
    assert!(forged.call(json!({"op": "asDevice", "key": "Zm9yZ2Vk"})).await.unwrap_err().contains("isn't a device"));
    assert_eq!(Client::connect(&socket).await.call(json!({"op": "devices"})).await.unwrap(), json!([]));
    // Added by the app: in the vault, with the integrations' tokens.
    add(&socket, "a2VwdA==", "work").await;
    let vault: Value = serde_json::from_slice(&std::fs::read(home.join("secrets.json")).unwrap()).unwrap();
    assert_eq!((&vault["devices"][0]["key"], &vault["devices"][0]["level"]), (&json!("a2VwdA=="), &json!("work")), "{vault}");
    let kept = std::fs::read_to_string(home.join("devices.json")).unwrap();
    assert!(!kept.contains("a2VwdA=="), "not written where anyone edits it: {kept}");
    // Connected again (as after a restart), the vault's devices hold.
    let reopened = zerod::integrations::Integrations::open(&home, Arc::new(zerod::integrations::Commands::default()));
    assert_eq!(reopened.devices.level("a2VwdA=="), Some(zerod::devices::Level::Work));
    assert_eq!(reopened.devices.level("Zm9yZ2Vk"), None);
}

#[tokio::test]
async fn a_level_changed_or_a_device_removed_holds_on_its_live_connections() {
    let (socket, inbox, _) = zerod("devices-live").await;
    add(&socket, "bGl2ZQ==", "watch").await;
    let id = ask(&inbox);
    let mut phone = Client::device(&socket, "bGl2ZQ==").await;
    phone.call(json!({"op": "subscribe", "lazy": true})).await.unwrap();
    refused_for_level(phone.call(json!({"op": "choose", "ask": id, "option": 0})).await, "choose as watch");
    add(&socket, "bGl2ZQ==", "work").await;
    phone.call(json!({"op": "choose", "ask": id, "option": 0})).await.unwrap();
    Client::connect(&socket).await.call(json!({"op": "removeDevice", "key": "bGl2ZQ=="})).await.unwrap();
    assert!(phone.closed().await, "a removed device's connection closes");
    let mut again = Client::connect(&socket).await;
    assert!(again.call(json!({"op": "asDevice", "key": "bGl2ZQ=="})).await.is_err());
}

/// Whether this machine's memory is short, and the user's other apps holding it: read at Work, refused at Watch.
#[tokio::test]
async fn memory_is_read_at_work_and_refused_to_a_watching_device() {
    let (socket, _, _) = zerod("devices-memory").await;
    add(&socket, "bWVtb3J5", "watch").await;
    let mut phone = Client::device(&socket, "bWVtb3J5").await;
    refused_for_level(phone.call(json!({"op": "memory"})).await, "memory as watch");
    add(&socket, "bWVtb3J5", "work").await;
    let now = phone.call(json!({"op": "memory"})).await.unwrap();
    assert!(now.is_null() || now["groups"].is_array(), "{now}");
}

/// Every op zerod answers has a level in the one table (devices.rs), or is another Mac's (PEER_OPS): one added without is refused for devices, and
/// this fails until someone says what level it is. Ops reach their handlers only through `handle`'s match, or are
/// answered by the connection itself (`request.op == …`).
#[test]
fn every_op_zerod_answers_has_a_level() {
    let server = include_str!("../../src/server.rs");
    let body = &server[server.find("async fn handle(").unwrap()..];
    let body = &body[..body.find("other => unknown(other)").unwrap()];
    let connection = include_str!("../../src/server/connection.rs");
    let mut dispatched: Vec<String> = quoted(body);
    dispatched.extend(connection.split("request.op == ").skip(1).filter_map(|rest| quoted(rest).into_iter().next()));
    let tunnel = include_str!("../../src/tunnel.rs");
    let peer = &tunnel[tunnel.find("async fn peer_op(").unwrap()..];
    let arms = peer[..peer.find("other => Err(").unwrap()].lines().filter(|line| line.trim_start().starts_with('"'));
    let peered: Vec<String> = arms.flat_map(|arm| quoted(arm).into_iter().take(1)).collect();
    let table: Vec<&str> = zerod::devices::LEVELS.iter().map(|(op, _)| *op).collect();
    let both: Vec<&&str> = zerod::devices::PEER_OPS.iter().filter(|op| table.contains(op)).collect();
    assert!(both.is_empty(), "an op is a device's (LEVELS) or another Mac's (PEER_OPS), never both: {both:?}");
    assert_eq!(peered, zerod::devices::PEER_OPS, "PEER_OPS are the ops tunnel::peer_op answers");
    let missing: Vec<&String> = dispatched.iter().filter(|op| !table.contains(&op.as_str())).collect();
    assert!(missing.is_empty(), "give these a level in devices::LEVELS: {missing:?}");
    let stale: Vec<&&str> = table.iter().filter(|op| !dispatched.contains(&op.to_string())).collect();
    assert!(stale.is_empty(), "no longer dispatched, take them out of devices::LEVELS: {stale:?}");
    assert!(dispatched.len() > 100, "found {} ops: the scan has gone wrong", dispatched.len());
}

/// The "…" literals in some source, in order.
fn quoted(source: &str) -> Vec<String> {
    source
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(String::from)
        .collect()
}

#[tokio::test]
async fn the_apps_paired_phones_are_adopted_once_only() {
    let home = temp_dir("devices-adopt");
    let (socket, _, app) = zerod_at(home.clone()).await;
    let phone = |key: &str| json!({"key": key, "name": "Phone", "kind": "phone", "level": "owner"});
    let mut client = Client::connect(&socket).await;
    let adopted = client.call(json!({"op": "adoptDevices", "devices": [phone("b25l"), phone("dHdv")]})).await.unwrap();
    assert_eq!(adopted, json!({"adopted": true}));
    let listed = client.call(json!({"op": "devices"})).await.unwrap();
    assert_eq!((listed.as_array().unwrap().len(), &listed[0]["level"]), (2, &json!("owner")), "{listed}");
    // Asked again (the app's defaults edited to hold another phone), nothing is saved: zerod decided once.
    let again = client.call(json!({"op": "adoptDevices", "devices": [phone("Zm9yZ2Vk")]})).await.unwrap();
    assert_eq!(again, json!({"adopted": false}));
    assert_eq!(client.call(json!({"op": "devices"})).await.unwrap().as_array().unwrap().len(), 2);
    // Every device removed since, it stays adopted: the mark is in the vault, not read off the list.
    client.call(json!({"op": "removeDevice", "key": "b25l"})).await.unwrap();
    client.call(json!({"op": "removeDevice", "key": "dHdv"})).await.unwrap();
    assert_eq!(client.call(json!({"op": "adoptDevices", "devices": [phone("Zm9yZ2Vk")]})).await.unwrap(), json!({"adopted": false}));
    let vault: Value = serde_json::from_slice(&std::fs::read(home.join("secrets.json")).unwrap()).unwrap();
    assert_eq!(vault["devicesAdopted"], true, "{vault}");
    // The app's alone.
    app.store(false, Ordering::SeqCst);
    let refused = Client::connect(&socket).await.call(json!({"op": "adoptDevices", "devices": []})).await.unwrap_err();
    assert!(refused.contains("only Zero.app"), "{refused}");
}

#[tokio::test]
async fn a_vault_that_has_devices_already_counts_as_adopted() {
    let home = temp_dir("devices-adopted-before");
    let device = json!({"key": "a2VwdA==", "name": "Mac", "kind": "mac", "level": "work", "addedAt": 0});
    std::fs::write(home.join("secrets.json"), json!({"devices": [device]}).to_string()).unwrap();
    let (socket, _, _) = zerod_at(home).await;
    let mut client = Client::connect(&socket).await;
    let phone = json!({"key": "b25l", "name": "Phone", "kind": "phone", "level": "owner"});
    assert_eq!(client.call(json!({"op": "adoptDevices", "devices": [phone]})).await.unwrap(), json!({"adopted": false}));
    assert_eq!(client.call(json!({"op": "devices"})).await.unwrap().as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_watch_device_sees_no_command_lines_nor_run_output() {
    let (socket, inbox, _, daemon) = serve_at(temp_dir("devices-watch-blank")).await;
    add(&socket, "d2F0Y2g=", "watch").await;
    add(&socket, "d29yaw==", "work").await;
    let (mut watch, mut work) = (Client::device(&socket, "d2F0Y2g=").await, Client::device(&socket, "d29yaw==").await);
    for phone in [&mut watch, &mut work] {
        phone.call(json!({"op": "subscribe", "lazy": true})).await.unwrap();
        phone.call(json!({"op": "inbox"})).await.unwrap();
    }
    // A process a task left running, by its command line.
    let hints = [(
        "s1".to_string(),
        0,
        zerod::left::Hint::Container { runtime: zerod::left::Runtime::Docker, id: Some("ab".repeat(32)), name: None },
    )];
    let ps = format!(r#"{{"ID":"{}","Names":"db","Labels":"","State":"running"}}"#, "ab".repeat(32));
    let mut thing = zerod::left::containers(zerod::left::Runtime::Docker, &ps, &Default::default(), &hints).remove("s1").unwrap().remove(0);
    (thing.kind, thing.name) = (zerod::left::Kind::Process, "curl -H 'Authorization: s3cret-line' api".into());
    let left = zerod::left::Left { task: "s1".into(), archived: false, settled: false, things: vec![thing] };
    daemon.publish_left([("s1".to_string(), left)].into());
    // A zero run, run and streamed.
    let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
    let mut run = zerod::ask::Ask::new(zerod::ask::AskKind::Run, "Run", agent, 3600);
    (run.options, run.command, run.cwd) = (vec!["Run".into(), "Decline".into()], Some("printf s3cret-out".into()), Some("/tmp".into()));
    let id = inbox.create(run, false).id;
    inbox.choose(&id, 0);
    // A work device sees both, as Zero.app does.
    let seen = |client: &Client, what: &str| client.seen.iter().any(|l| l.contains(what));
    // Waited on, 30 s at most each: a busy Mac takes longer; the asserts after say what was seen.
    let deadline = || std::time::Instant::now() + std::time::Duration::from_secs(30);
    let until = deadline();
    while std::time::Instant::now() < until {
        if seen(&work, "s3cret-line") && seen(&work, r#""event":"output""#) && inbox.ask(&id).unwrap().exit_code.is_some() {
            break;
        }
        work.call(json!({"op": "hello"})).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await
    }
    assert!(seen(&work, "s3cret-line") && seen(&work, "s3cret-out"), "{:#?}", work.seen);
    assert!(work.call(json!({"op": "asks"})).await.unwrap().to_string().contains("s3cret-out"));
    // A watch device was told the same, without them: its events travel apart from the work device's.
    let until = deadline();
    while std::time::Instant::now() < until {
        if seen(&watch, r#""event":"left""#) && seen(&watch, r#""event":"output""#) {
            break;
        }
        watch.call(json!({"op": "hello"})).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await
    }
    let asks = watch.call(json!({"op": "asks"})).await.unwrap();
    assert_eq!(asks[0]["command"], "printf s3cret-out", "what was asked stays: {asks}");
    assert_eq!(asks[0]["output"], "", "{asks}");
    assert!(seen(&watch, r#""event":"left""#) && seen(&watch, r#""event":"output""#), "{:#?}", watch.seen);
    for line in &watch.seen {
        assert!(!line.replace(r#""command":"printf s3cret-out""#, "").contains("s3cret"), "{line}");
    }
}

/// A page that asks for `summaries` hears of a task it never opened by its summary alone (its row: name, status), and
/// only when that changes: never the task's whole conversation and then every word it streams, for good. A task it
/// opens (`recent`) it follows as before, change by change; and one it leaves (`leave`) is a summary again.
#[tokio::test]
async fn a_page_follows_the_tasks_it_opened_and_hears_only_a_summary_of_the_rest() {
    let (socket, _, _, daemon) = serve_at(temp_dir("devices-summaries")).await;
    add(&socket, "cGFnZQ==", "work").await;
    let mut page = Client::device(&socket, "cGFnZQ==").await;
    // `summaries` alone: it is lazy by that (no snapshot of every task up front, which would make each one followed).
    page.call(json!({"op": "subscribe", "summaries": true})).await.unwrap();
    assert!(!page.seen.iter().any(|line| line.contains("\"event\":\"session\"")), "no snapshot up front: {:?}", page.seen);
    let cwd = socket.parent().unwrap().to_str().unwrap().to_string();
    let id = daemon.start(zerod::model::Provider::Claude, "hi", zerod::daemon::Options { cwd: Some(cwd), ..Default::default() }).unwrap();
    let session = daemon.session(&id).unwrap();
    let says = |n: usize| {
        let item = zerod::model::Item {
            at: None,
            id: format!("said-{n}"),
            turn: None,
            kind: zerod::model::ItemKind::Agent { text: format!("word {n}"), final_answer: false },
            status: zerod::model::ItemStatus::Done,
        };
        session.change(zerod::model::Change::Item { item })
    };
    // Its events for a moment: the op that ends the wait is answered after everything sent before it.
    async fn heard(page: &mut Client) -> Vec<Value> {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let from = page.seen.len();
        page.call(json!({"op": "hello"})).await.unwrap();
        page.seen[from..].iter().map(|line| serde_json::from_str::<Value>(line).unwrap()).filter(|m| m["event"].is_string()).collect()
    }
    let of = |events: &[Value], kind: &str| {
        events.iter().filter(|e| e["event"] == kind && (e["session"] == id.as_str() || e["conversation"]["id"] == id.as_str())).count()
    };

    for n in 0..5 {
        says(n)
    }
    let events = heard(&mut page).await;
    assert_eq!((of(&events, "session"), of(&events, "change")), (0, 0), "a task it never opened: no conversation, no words: {events:?}");
    assert!(of(&events, "summary") >= 1, "its summary, for the row: {events:?}");
    let summary = events.iter().find(|e| e["event"] == "summary").unwrap();
    assert_eq!(summary["conversation"]["items"], json!([]), "a summary carries no items: {summary}");

    // Opened, it is followed: the conversation once, then each change.
    page.call(json!({"op": "recent", "session": id})).await.unwrap();
    says(5);
    let events = heard(&mut page).await;
    assert_eq!((of(&events, "session"), of(&events, "summary")), (1, 0), "its conversation, at its next change: {events:?}");
    says(6);
    let events = heard(&mut page).await;
    assert_eq!((of(&events, "session"), of(&events, "change")), (0, 1), "then each change: {events:?}");

    // Left, it is a row again.
    page.call(json!({"op": "leave", "session": id})).await.unwrap();
    for n in 7..12 {
        says(n)
    }
    let events = heard(&mut page).await;
    assert_eq!((of(&events, "session"), of(&events, "change")), (0, 0), "left: no more of its words: {events:?}");

    // A subscriber that doesn't ask for summaries is fed as before: the conversation at its first change.
    let mut old = Client::device(&socket, "cGFnZQ==").await;
    old.call(json!({"op": "subscribe", "lazy": true})).await.unwrap();
    says(12);
    let events = heard(&mut old).await;
    assert_eq!(of(&events, "session"), 1, "as before for one that didn't ask: {events:?}");
}
