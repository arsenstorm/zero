//! Each paired device's state (device_state.rs): online while a link to it or from it is up, and how; else offline
//! since it was last seen, which a restart keeps.

use std::path::Path;
use std::time::Duration;

use crate::common::temp_dir;
use crate::tunnel::{code, device, devices_until, direct_over, hello, host, phone, relay, zerod_in};
use serde_json::{Value, json};
use zerod::images::base64;
use zerod::noise::Key;

/// Until a `devices` notice comes, for up to five seconds.
async fn noticed(notices: &mut tokio::sync::broadcast::Receiver<&'static str>) {
    let told = async { while notices.recv().await.unwrap() != "devices" {} };
    tokio::time::timeout(Duration::from_secs(5), told).await.expect("the devices notice");
}

#[tokio::test]
async fn a_phone_through_the_relay_is_online_then_offline_since_it_dropped() {
    let (dir, relay) = (temp_dir("state-1"), relay().await);
    let (socket, zerod, mac) = host(&dir, &relay, "mac-state-1").await;
    let invite = code(&socket, "work").await;
    let key = Key::random();
    // A browser in the standalone, which serves no phone: its state is kept the same way.
    let mut paired = phone(&relay, "mac-state-1", mac.public(), &key, hello("iPhone", &invite.code)).await.unwrap();
    paired.call(json!({"op": "list"})).await.unwrap();
    let online = devices_until(&socket, |d| device(d, &key).is_some_and(|d| d["state"] == "online")).await;
    assert_eq!(device(&online, &key).unwrap()["via"], "relay");
    let mut notices = zerod.notices.subscribe();
    let dropped = zerod::now();
    drop(paired);
    let offline = devices_until(&socket, |d| device(d, &key).is_some_and(|d| d["state"] == "offline")).await;
    let gone = device(&offline, &key).unwrap();
    assert!(gone["lastSeen"].as_i64().unwrap() >= dropped, "{gone}");
    assert!(gone.get("via").is_none(), "{gone}");
    noticed(&mut notices).await;
}

/// A zerod at `home` with a tunnel of its own and no relay, and a Mac paired with it.
fn mac_at(home: &Path, mac: &Key, theirs: &Key) -> zerod::server::Zerod {
    let zerod = zerod_in(home);
    let keys = zerod::tunnel::Keys { key: base64(&mac.bytes()), token: "t".into(), mac: "m".into(), relay: String::new() };
    zerod.integrations.adopt_tunnel(keys, vec![]).unwrap();
    let paired = json!({"key": base64(&theirs.public()), "name": "Mac mini", "kind": "mac", "level": "owner"});
    zerod.integrations.save_device(serde_json::from_value(paired).unwrap()).unwrap();
    zerod
}

fn state(zerod: &zerod::server::Zerod, key: &Key) -> Value {
    zerod::device_state::of(zerod, &base64(&key.public()))
}

#[tokio::test]
async fn a_mac_on_the_direct_path_is_online_until_unplugged_and_a_restart_keeps_when() {
    let (home, mac, other, never) = (temp_dir("state-2"), Key::random(), Key::random(), Key::random());
    let zerod = mac_at(&home, &mac, &other);
    let unknown = json!({"key": base64(&never.public()), "name": "iPad", "kind": "phone", "level": "watch"});
    zerod.integrations.save_device(serde_json::from_value(unknown).unwrap()).unwrap();
    assert_eq!(state(&zerod, &never), json!({"state": "offline"}), "never connected: no lastSeen");
    // A plug between the Mac's end and the other's, pulled by aborting it.
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let (near, far) = tokio::io::duplex(1 << 16);
    tokio::spawn(zerod::tunnel::accept(zerod.clone(), theirs, "192.168.1.40".parse().unwrap()));
    let plug = tokio::spawn(async move {
        let (mut ours, mut near) = (ours, near);
        let _ = tokio::io::copy_bidirectional(&mut ours, &mut near).await;
    });
    let mut link = direct_over(far, mac.public(), &other, json!({"name": "Mac mini", "kind": "mac"})).await.unwrap();
    link.call(json!({"op": "list"})).await.unwrap();
    assert_eq!((state(&zerod, &other)["state"].as_str(), state(&zerod, &other)["via"].as_str()), (Some("online"), Some("direct")));
    let unplugged = zerod::now();
    plug.abort();
    for _ in 0..250 {
        if state(&zerod, &other)["state"] == "offline" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    let seen = state(&zerod, &other);
    assert_eq!(seen["state"], "offline", "{seen}");
    assert!(seen["lastSeen"].as_i64().unwrap() >= unplugged, "{seen}");
    drop(zerod);
    let again = zerod_in(&home);
    assert_eq!(state(&again, &other), seen, "a restart keeps when it was last seen");
    assert_eq!(state(&again, &never), json!({"state": "offline"}));
}

#[tokio::test(start_paused = true)]
async fn a_mac_pairing_is_dropped_after_five_minutes_with_nothing_saved() {
    let (home, mac, other) = (temp_dir("state-3"), Key::random(), Key::random());
    let zerod = zerod_in(&home);
    let keys = zerod::tunnel::Keys { key: base64(&mac.bytes()), token: "t".into(), mac: "m".into(), relay: String::new() };
    zerod.integrations.adopt_tunnel(keys, vec![]).unwrap();
    let offered = zerod::tunnel::op(&zerod, "pairCode", json!({"level": "owner"})).await.unwrap();
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    tokio::spawn(zerod::tunnel::accept(zerod.clone(), theirs, "192.168.1.41".parse().unwrap()));
    let hello = json!({"name": "Mac mini", "kind": "mac", "mac": "m-other", "code": offered["code"]});
    let mut link = direct_over(ours, mac.public(), &other, hello).await.unwrap();
    assert!(link.line().await.unwrap()["pairing"]["name"].is_string(), "the Mac says who it is, and waits");
    let pairings = || async { zerod::tunnel::op(&zerod, "tunnel", Value::Null).await.unwrap()["pairings"].as_array().unwrap().len() };
    assert_eq!(pairings().await, 1);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(20)).await;
            link.keepalive()
        }
    });
    tokio::time::sleep(Duration::from_secs(299)).await;
    assert_eq!(pairings().await, 1, "still waiting for both to say Pair");
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(pairings().await, 0, "five minutes, then dropped");
    assert!(zerod.integrations.devices.list().is_empty(), "nothing saved");
}
