//! What one Mac's zerod says to another's over their link (devices.rs PEER_OPS), never on the socket, and the trust
//! two Macs give each other: in effect only with both switches on and Owner both ways.

use std::path::Path;

use crate::common::temp_dir;
use crate::tunnel::{call, devices_until, host, pair, phone, relay, until, zerod_at};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use zerod::images::base64;
use zerod::noise::Key;

const HELLO: &str = r#"{"op": "peerHello", "args": {"level": "owner", "trusted": true}}"#;

/// Requests in order on one connection of the socket: each one's result or error.
async fn calls(socket: &Path, requests: &[Value]) -> Vec<Result<Value, String>> {
    let stream = tokio::net::UnixStream::connect(socket).await.unwrap();
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    let mut answers = vec![];
    for (id, request) in requests.iter().enumerate() {
        let mut request = request.clone();
        request["id"] = json!(id);
        write.write_all(format!("{request}\n").as_bytes()).await.unwrap();
        loop {
            let line = tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line()).await.unwrap().unwrap().unwrap();
            let answer: Value = serde_json::from_str(&line).unwrap();
            if answer["id"] == id {
                answers.push(if answer["ok"] == true {
                    Ok(answer["result"].clone())
                } else {
                    Err(answer["error"].as_str().unwrap().into())
                });
                break;
            }
        }
    }
    answers
}

async fn save(socket: &Path, key: &Key, kind: &str, level: &str) {
    let mut device = json!({"key": base64(&key.public()), "name": "Mac mini", "kind": kind, "level": level});
    if kind == "mac" {
        // Paired zerod to zerod: where its link goes.
        device["mac"] = json!("mac-elsewhere")
    }
    call(socket, json!({"op": "saveDevice", "device": device})).await.unwrap();
}

fn hello() -> Value {
    serde_json::from_str(HELLO).unwrap()
}

fn on<'a>(devices: &'a Value, key: &Key) -> &'a Value {
    devices.as_array().unwrap().iter().find(|d| d["key"] == base64(&key.public())).expect("listed")
}

#[tokio::test]
async fn a_peer_op_is_refused_on_the_socket_for_every_caller() {
    let (socket, _zerod) = zerod_at(&temp_dir("peers-1")).await;
    let refused = |answer: Result<Value, String>| assert!(answer.unwrap_err().contains("between paired Macs"));
    refused(call(&socket, hello()).await);
    let mac = Key::random();
    save(&socket, &mac, "mac", "owner").await;
    let mut bound = calls(&socket, &[json!({"op": "asDevice", "key": base64(&mac.public())}), hello()]).await;
    bound.remove(0).unwrap();
    refused(bound.remove(0));

    let home = temp_dir("peers-2");
    let mut agents = crate::tunnel::zerod_in(&home);
    agents.peers = std::sync::Arc::new(|_| false);
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(agents, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    refused(call(&socket, hello()).await);
}

#[tokio::test]
async fn a_peer_op_is_answered_over_a_macs_link_and_refused_over_a_phones() {
    let relay = relay().await;
    let (socket, _zerod, key) = host(&temp_dir("peers-3"), &relay, "mac-peers-3").await;
    let (mac, iphone) = (Key::random(), Key::random());
    save(&socket, &mac, "mac", "owner").await;
    // A phone in Zero, a browser in the standalone (it serves no phone): either is refused a Mac's peer op.
    save(&socket, &iphone, crate::tunnel::kind(), "owner").await;
    let mut link = phone(&relay, "mac-peers-3", key.public(), &mac, json!({"name": "Mac mini", "kind": "mac"})).await.unwrap();
    link.call(hello()).await.unwrap();
    let devices = call(&socket, json!({"op": "devices"})).await.unwrap();
    assert_eq!(on(&devices, &mac)["theirs"], json!({"level": "owner", "trusted": true}), "its view of this Mac, kept");
    let greeting = json!({"name": "iPhone", "kind": crate::tunnel::kind()});
    let mut theirs = phone(&relay, "mac-peers-3", key.public(), &iphone, greeting).await.unwrap();
    assert!(theirs.call(hello()).await.unwrap_err().contains("between paired Macs"));
    // Nor a lead's pause of its workers here (federation.rs `pauseNamed`): the lead is the Mac link's own key.
    for op in ["pauseNamed", "unpauseNamed"] {
        let paused = json!({"op": "peerAgent", "args": {"op": op, "task": "lead", "sessions": ["worker"]}});
        assert!(theirs.call(paused).await.unwrap_err().contains("between paired Macs"), "{op}");
    }
}

#[tokio::test]
async fn trust_is_in_effect_with_both_switches_on_and_owner_both_ways() {
    let relay = relay().await;
    let (a, _a, a_key) = host(&temp_dir("peers-4"), &relay, "mac-peers-4").await;
    let (b, _b, b_key) = host(&temp_dir("peers-5"), &relay, "mac-peers-5").await;
    let (a_done, b_done) = pair(&a, &b, "owner", "owner", true, true).await;
    a_done.unwrap();
    b_done.unwrap();
    until(&a, |s| s["links"][base64(&b_key.public())].is_string()).await;
    until(&b, |s| s["links"][base64(&a_key.public())].is_string()).await;
    let (b_on_a, a_on_b) = (base64(&b_key.public()), base64(&a_key.public()));
    let trust = |socket: &Path, key: &str, trusted: bool| {
        let (socket, key) = (socket.to_path_buf(), key.to_string());
        async move { call(&socket, json!({"op": "trustDevice", "args": {"key": key, "trusted": trusted}})).await.unwrap() }
    };
    trust(&a, &b_on_a, true).await;
    let seen = devices_until(&b, |d| on(d, &a_key)["theirs"]["trusted"] == true).await;
    assert_eq!(on(&seen, &a_key)["inEffect"], false, "B's own switch is off");
    trust(&b, &a_on_b, true).await;
    devices_until(&a, |d| on(d, &b_key)["inEffect"] == true).await;
    devices_until(&b, |d| on(d, &a_key)["inEffect"] == true).await;
    trust(&b, &a_on_b, false).await;
    devices_until(&a, |d| on(d, &b_key)["inEffect"] == false).await;
    assert_eq!(on(&call(&b, json!({"op": "devices"})).await.unwrap(), &a_key)["inEffect"], false);
}

#[tokio::test]
async fn work_one_way_is_never_trust_in_effect() {
    let relay = relay().await;
    let (a, _a, a_key) = host(&temp_dir("peers-6"), &relay, "mac-peers-6").await;
    let (b, _b, b_key) = host(&temp_dir("peers-7"), &relay, "mac-peers-7").await;
    let (a_done, b_done) = pair(&a, &b, "owner", "work", true, true).await;
    a_done.unwrap();
    b_done.unwrap();
    let (b_on_a, a_on_b) = (base64(&b_key.public()), base64(&a_key.public()));
    call(&a, json!({"op": "trustDevice", "args": {"key": b_on_a, "trusted": true}})).await.unwrap();
    // B gives A Work, so B refuses to trust it: that one can't be switched on.
    let refused = call(&b, json!({"op": "trustDevice", "args": {"key": a_on_b, "trusted": true}})).await;
    assert!(refused.unwrap_err().contains("Owner"));
    let seen = devices_until(&a, |d| on(d, &b_key)["theirs"]["level"] == "work").await;
    assert_eq!(on(&seen, &b_key)["inEffect"], false);
}

#[tokio::test]
async fn only_a_mac_at_owner_is_trusted_and_only_by_the_app() {
    let (socket, zerod) = zerod_at(&temp_dir("peers-8")).await;
    let (mac, iphone, worker) = (Key::random(), Key::random(), Key::random());
    save(&socket, &mac, "mac", "owner").await;
    save(&socket, &iphone, "phone", "owner").await;
    save(&socket, &worker, "mac", "work").await;
    let trust = |key: &Key| json!({"op": "trustDevice", "args": {"key": base64(&key.public()), "trusted": true}});
    assert!(call(&socket, trust(&iphone)).await.unwrap_err().contains("A phone"));
    assert!(call(&socket, trust(&worker)).await.unwrap_err().contains("Owner"));
    assert!(call(&socket, trust(&Key::random())).await.is_err(), "not a device here");
    let joined = Key::random();
    let device = json!({"key": base64(&joined.public()), "name": "Mac", "kind": "mac", "level": "owner"});
    call(&socket, json!({"op": "saveDevice", "device": device})).await.unwrap();
    assert!(call(&socket, trust(&joined)).await.unwrap_err().contains("pair it again"), "a Mac joined before zerod paired Macs");
    let trusted = call(&socket, trust(&mac)).await.unwrap();
    assert_eq!(trusted["trusted"], true);
    // The app saving its name and level again keeps the switch.
    save(&socket, &mac, "mac", "owner").await;
    assert_eq!(on(&call(&socket, json!({"op": "devices"})).await.unwrap(), &mac)["trusted"], true);
    // Trust comes only through trustDevice: never with a device saved or adopted, nor kept below Owner.
    let (fresh, adopted) = (Key::random(), Key::random());
    let claimed = |key: &Key| {
        let peer = json!({"level": "owner", "trusted": true});
        json!({"key": base64(&key.public()), "name": "Mac", "kind": "mac", "level": "owner", "trusted": true, "theirs": peer})
    };
    call(&socket, json!({"op": "saveDevice", "device": claimed(&fresh)})).await.unwrap();
    call(&socket, json!({"op": "adoptDevices", "devices": [claimed(&adopted)]})).await.unwrap();
    call(&socket, json!({"op": "saveDevice", "device": claimed(&worker)})).await.unwrap();
    save(&socket, &mac, "mac", "work").await;
    save(&socket, &mac, "mac", "owner").await;
    let devices = call(&socket, json!({"op": "devices"})).await.unwrap();
    for key in [&fresh, &adopted, &worker, &mac] {
        assert_eq!((&on(&devices, key)["trusted"], on(&devices, key).get("theirs")), (&json!(false), None), "{}", on(&devices, key));
    }
    drop(zerod);

    let home = temp_dir("peers-9");
    let mut agents = crate::tunnel::zerod_in(&home);
    agents.peers = std::sync::Arc::new(|_| false);
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(agents, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    assert!(call(&socket, trust(&mac)).await.unwrap_err().contains("only Zero.app"));
}

/// A level refusal, not some other error.
fn level_refused(answer: Result<Value, String>) -> bool {
    answer.is_err_and(|error| error.contains("isn't open to this device"))
}

#[tokio::test]
async fn a_forwarded_request_runs_at_the_lower_of_its_cap_and_the_links_level() {
    let relay = relay().await;
    let (socket, _zerod, key) = host(&temp_dir("peers-10"), &relay, "mac-peers-10").await;
    let (owner, worker) = (Key::random(), Key::random());
    save(&socket, &owner, "mac", "owner").await;
    save(&socket, &worker, "mac", "work").await;
    let hello = json!({"name": "Mac mini", "kind": "mac"});
    let mut at_owner = phone(&relay, "mac-peers-10", key.public(), &owner, hello.clone()).await.unwrap();
    at_owner.call(json!({"op": "signIns"})).await.unwrap();
    // A Mac saved at Owner is level with every device (one level: the user, 2026-12-05): no settings from it.
    assert!(level_refused(at_owner.call(json!({"op": "configure", "ttl": 60})).await));
    assert!(!level_refused(at_owner.call(json!({"op": "send", "session": "none", "text": "hi", "cap": "work"})).await));
    assert!(level_refused(at_owner.call(json!({"op": "send", "session": "none", "text": "hi", "cap": "watch"})).await));
    // The same for the ops the tunnel answers itself (device_ops.rs).
    let part = json!({"op": "uploadPart", "upload": "not-one"});
    let mut capped = part.clone();
    capped["cap"] = json!("watch");
    assert!(at_owner.call(capped).await.unwrap_err().contains("level doesn't allow"));
    assert!(!at_owner.call(part).await.unwrap_err().contains("level doesn't allow"), "refused for its id, not its level");
    // A cap only ever lowers.
    let mut at_work = phone(&relay, "mac-peers-10", key.public(), &worker, hello).await.unwrap();
    assert!(level_refused(at_work.call(json!({"op": "configure", "ttl": 60, "cap": "owner"})).await));
    assert!(level_refused(at_work.call(json!({"op": "signIns", "cap": "watch"})).await));
    // The socket's connections aren't devices: a cap there is nothing.
    call(&socket, json!({"op": "signIns", "cap": "watch"})).await.unwrap();
}
