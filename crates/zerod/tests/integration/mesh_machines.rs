//! Add machine (wiring phase 3, server/machines.rs): two zerods, each a network of one, join over the relay as their
//! users would: an invite on one, taken on the other, the check code confirmed on both, then linked on their own.
//! What fails leaves both networks as they were. Only fake secrets.
// Its tests of what the standalone lacks (phones, the direct path, the mesh, alerts) are left out of a standalone build, and
// the helpers only they use with them.
#![cfg_attr(feature = "standalone", allow(unused_imports, dead_code))]

use std::time::Duration;

use serde_json::{Value, json};

use crate::common::temp_dir;
use crate::mesh_wired::{Shared, holds, mesh_host_with, nodes, seeds};
use crate::tunnel::{Relay, call, code, relay};
use zerod::mesh::config::Write;
use zerod::mesh::home::Mesh;
use zerod::noise::{Handshake, Key};

/// A zerod with a network of one of its own, on `relay` as `mac`, once it has said where it's reached.
pub(crate) async fn host(relay: &Relay, mac: &str, links: bool) -> (std::path::PathBuf, Shared) {
    let [node]: [_; 1] = nodes(mac, &seeds(1)).try_into().ok().unwrap();
    let (socket, _, shared, _) = mesh_host_with(&temp_dir(mac), relay, mac, Mesh::with(node).links(links)).await;
    if links {
        until(&socket, |s| s["members"][0]["mac"].is_string()).await;
    }
    (socket, shared)
}

pub(crate) async fn machines(socket: &std::path::Path) -> Value {
    call(socket, json!({"op": "machines"})).await.unwrap()
}

/// Up to thirty seconds.
pub(crate) async fn until(socket: &std::path::Path, check: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..1500 {
        let status = machines(socket).await;
        if check(&status) {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("never got there: {}", machines(socket).await)
}

pub(crate) fn count(status: &Value) -> usize {
    status["members"].as_array().unwrap().len()
}

pub(crate) async fn invite(socket: &std::path::Path) -> String {
    call(socket, json!({"op": "machineInvite"})).await.unwrap()["link"].as_str().unwrap().to_string()
}

/// a takes b's invite; both users see the check code. The pairing's id on each side.
pub(crate) async fn take(a: &std::path::Path, b: &std::path::Path, link: &str) -> (Value, Value) {
    let took = call(a, json!({"op": "machineTake", "args": {"link": link}})).await.unwrap();
    let waiting = until(b, |s| s["pairings"].as_array().unwrap().len() == 1).await;
    let gave = waiting["pairings"][0].clone();
    assert_eq!(took["check"], gave["check"], "the same check code on both screens");
    assert!(took["check"].as_str().unwrap().len() == 6);
    (took["pairing"].clone(), gave["pairing"].clone())
}

pub(crate) async fn confirm(socket: &std::path::Path, pairing: &Value, ok: bool) -> Result<Value, String> {
    call(socket, json!({"op": "machineConfirm", "args": {"pairing": pairing, "ok": ok}})).await
}

// The mesh's Add machine: the standalone runs no mesh.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn two_macs_add_each_other_and_link() {
    let relay = relay().await;
    let ((a, at_a), (b, at_b)) = (host(&relay, "machines-add-a", true).await, host(&relay, "machines-add-b", true).await);
    let (at_a_side, at_b_side) = take(&a, &b, &invite(&b).await).await;
    let (took, gave) = tokio::join!(confirm(&a, &at_a_side, true), confirm(&b, &at_b_side, true));
    assert!(took.is_ok() && gave.is_ok(), "{took:?} {gave:?}");
    for socket in [&a, &b] {
        let status =
            until(socket, |s| count(s) == 2 && s["members"].as_array().unwrap().iter().all(|m| m["me"] == true || m["linked"] == true))
                .await;
        assert_eq!(status["pairings"], json!([]));
    }
    at_a.lock().unwrap().write(Write::Set, "theme", b"from-a", 1_800_000_000_000).unwrap();
    holds(&at_b, "theme", b"from-a").await;
}

/// A Mac both in the network and paired the old way is one Mac to the app: the member's tunnel Mac id (its reach's)
/// is the paired device's. One that hasn't said where it's reached has none.
// The mesh's Add machine: the standalone runs no mesh.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_member_paired_the_old_way_too_has_the_devices_mac_id() {
    let relay = relay().await;
    let ((a, _at_a), (b, _at_b)) = (host(&relay, "machines-old-a", true).await, host(&relay, "machines-old-b", true).await);
    let (at_a_side, at_b_side) = take(&a, &b, &invite(&b).await).await;
    let (took, gave) = tokio::join!(confirm(&a, &at_a_side, true), confirm(&b, &at_b_side, true));
    assert!(took.is_ok() && gave.is_ok(), "{took:?} {gave:?}");
    let (a_done, b_done) = crate::tunnel::pair(&a, &b, "owner", "owner", true, true).await;
    a_done.unwrap();
    b_done.unwrap();
    let status = until(&a, |s| count(s) == 2 && s["members"].as_array().unwrap().iter().all(|m| m["mac"].is_string())).await;
    let member = status["members"].as_array().unwrap().iter().find(|m| m["me"] == false).unwrap().clone();
    let devices = call(&a, json!({"op": "devices"})).await.unwrap();
    assert_eq!(devices.as_array().unwrap().len(), 1, "{devices}");
    assert_eq!((member["mac"].as_str(), devices[0]["mac"].as_str()), (Some("machines-old-b"), Some("machines-old-b")));
    let (alone, _) = host(&relay, "machines-old-c", false).await;
    assert_eq!(machines(&alone).await["members"][0]["mac"], Value::Null);
}

/// A wrong code, or one user's no: neither network changes, and nothing is left waiting.
// The mesh's Add machine: the standalone runs no mesh.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_wrong_code_or_a_no_leaves_both_networks_as_they_were() {
    let relay = relay().await;
    let ((a, _), (b, _)) = (host(&relay, "machines-no-a", true).await, host(&relay, "machines-no-b", true).await);
    let link = invite(&b).await;
    let code = link.split("code=").nth(1).unwrap().split('&').next().unwrap().to_string();
    let wrong = link.replace(&format!("code={code}"), &format!("code={}", if code == "000000" { "111111" } else { "000000" }));
    assert!(call(&a, json!({"op": "machineTake", "args": {"link": wrong}})).await.is_err());
    let (at_a_side, at_b_side) = take(&a, &b, &invite(&b).await).await;
    let (took, gave) = tokio::join!(confirm(&a, &at_a_side, true), confirm(&b, &at_b_side, false));
    assert!(took.is_err() && gave.is_err());
    for socket in [&a, &b] {
        let status = until(socket, |s| s["pairings"].as_array().unwrap().is_empty()).await;
        assert_eq!(count(&status), 1);
    }
}

/// Remove machine: the link closes at once on both, and the removed one is told.
// The mesh's Add machine: the standalone runs no mesh.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_removed_machine_is_unlinked_at_once_on_both() {
    let relay = relay().await;
    let ((a, _), (b, _)) = (host(&relay, "machines-rm-a", true).await, host(&relay, "machines-rm-b", true).await);
    let (at_a_side, at_b_side) = take(&a, &b, &invite(&b).await).await;
    let (took, gave) = tokio::join!(confirm(&a, &at_a_side, true), confirm(&b, &at_b_side, true));
    assert!(took.is_ok() && gave.is_ok());
    let linked = |s: &Value| count(s) == 2 && s["members"].as_array().unwrap().iter().all(|m| m["me"] == true || m["linked"] == true);
    let status = until(&a, linked).await;
    until(&b, linked).await;
    let other = status["members"].as_array().unwrap().iter().find(|m| m["me"] == false).unwrap()["machine"].clone();
    assert!(call(&a, json!({"op": "machineRemove", "args": {"machine": status["members"].as_array().unwrap().iter().find(|m| m["me"] == true).unwrap()["machine"]}})).await.is_err(), "removed itself");
    call(&a, json!({"op": "machineRemove", "args": {"machine": other}})).await.unwrap();
    assert_eq!(count(&machines(&a).await), 1);
    until(&b, |s| s["members"].as_array().unwrap().iter().all(|m| m["linked"] != true)).await;
}

/// What Add machine refuses, each leaving both networks as they were.
// The mesh's Add machine: the standalone runs no mesh.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn add_machine_refuses_what_isnt_a_new_machines_invite() {
    let relay = relay().await;
    let ((a, _), (b, _)) = (host(&relay, "machines-refuse-a", true).await, host(&relay, "machines-refuse-b", true).await);
    let take = |link: String| call(&a, json!({"op": "machineTake", "args": {"link": link}}));
    // A device's pair link, and a machine link given to Pair a device.
    assert!(take(code(&b, "work").await.link()).await.is_err());
    let link = invite(&b).await;
    let refused = call(&a, json!({"op": "pairWith", "args": {"link": link}})).await.unwrap_err();
    assert!(refused.contains("Add machine"), "{refused}");
    // This Mac's own invite.
    let refused = take(invite(&a).await).await.unwrap_err();
    assert!(refused.contains("own"), "{refused}");
    // A machine in this network already, linked.
    let (at_a_side, at_b_side) = self::take(&a, &b, &link).await;
    let (took, gave) = tokio::join!(confirm(&a, &at_a_side, true), confirm(&b, &at_b_side, true));
    assert!(took.is_ok() && gave.is_ok());
    until(&a, |s| s["members"].as_array().unwrap().iter().any(|m| m["linked"] == true)).await;
    assert!(take(invite(&b).await).await.is_err());
    // Links switched off: no invite, nothing taken.
    let (off, _) = host(&relay, "machines-refuse-off", false).await;
    assert!(call(&off, json!({"op": "machineInvite"})).await.is_err());
    assert!(call(&off, json!({"op": "machineTake", "args": {"link": invite(&b).await}})).await.is_err());
    assert_eq!((count(&machines(&a).await), count(&machines(&b).await)), (2, 2));
}

/// Two members not linked (as a pairing cut at its last frame leaves them, one side joined) pair again: nothing is
/// joined twice, and both are one network of two.
// The mesh's Add machine: the standalone runs no mesh.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn two_members_pairing_again_change_nothing() {
    let relay = relay().await;
    let ((a, at_a), (b, _)) = (host(&relay, "machines-again-a", true).await, host(&relay, "machines-again-b", true).await);
    let (at_a_side, at_b_side) = take(&a, &b, &invite(&b).await).await;
    let (took, gave) = tokio::join!(confirm(&a, &at_a_side, true), confirm(&b, &at_b_side, true));
    assert!(took.is_ok() && gave.is_ok());
    let ops = at_a.lock().unwrap().log.count();
    // b takes a's invite before they link (the lower key dials at the next round).
    let link = invite(&a).await;
    let took = call(&b, json!({"op": "machineTake", "args": {"link": link}})).await.expect("taken before the link");
    let waiting = until(&a, |s| s["pairings"].as_array().unwrap().len() == 1).await;
    let (again, other) = tokio::join!(confirm(&b, &took["pairing"], true), confirm(&a, &waiting["pairings"][0]["pairing"], true));
    assert!(again.is_ok() && other.is_ok(), "{again:?} {other:?}");
    assert_eq!(at_a.lock().unwrap().log.count(), ops, "joined twice");
    for socket in [&a, &b] {
        assert_eq!(count(&machines(socket).await), 2);
    }
}

/// A pairing's first message, with no code on offer: closed at once, the giver's record never said. With one on
/// offer, it's answered.
// The mesh's Add machine: the standalone runs no mesh.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_pairing_with_no_code_on_offer_is_closed_at_once() {
    let relay = relay().await;
    let (b, _) = host(&relay, "machines-closed-b", true).await;
    let first = |handshake: &mut Handshake| handshake.write(zerod::mesh::pair::PROLOGUE).unwrap();
    let dial = || async {
        let (send, mut frames) = zerod::tunnel::relay_frames(&relay.url, "machines-closed-b").await.unwrap();
        send.send(first(&mut Handshake::with_prologue(true, Key::random(), zerod::mesh::pair::PROLOGUE))).await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), frames.recv()).await.expect("never closed")
    };
    assert_eq!(dial().await, None);
    invite(&b).await;
    assert!(dial().await.is_some());
}

/// A pairing waiting on its users has said its handshake: a flood of silent conns on the socket doesn't close it.
// The mesh's Add machine: the standalone runs no mesh.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_pairing_waiting_on_its_users_outlives_a_flood() {
    let relay = relay().await;
    let ((a, _), (b, _)) = (host(&relay, "machines-flood-a", true).await, host(&relay, "machines-flood-b", true).await);
    let (at_a_side, at_b_side) = take(&a, &b, &invite(&b).await).await;
    let mut flood = vec![];
    for _ in 0..zerod::mesh::transport::MOST_SHAKING + 8 {
        flood.push(zerod::tunnel::relay_frames(&relay.url, "machines-flood-b").await.unwrap());
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (took, gave) = tokio::join!(confirm(&a, &at_a_side, true), confirm(&b, &at_b_side, true));
    assert!(took.is_ok() && gave.is_ok(), "{took:?} {gave:?}");
}

// The mesh's name for this machine: the standalone runs no mesh (its hello is standalone.rs's).
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn hello_names_this_machine_as_the_others_see_it() {
    let relay = relay().await;
    let (socket, _) = host(&relay, "machines-hello-name", true).await;
    let status = until(&socket, |s| s["members"].as_array().unwrap().iter().any(|m| m["me"] == true && m["name"].is_string())).await;
    let me = status["members"].as_array().unwrap().iter().find(|m| m["me"] == true).unwrap().clone();
    let hello = call(&socket, json!({"op": "hello"})).await.unwrap();
    assert_eq!(hello["name"], me["name"], "{hello}");
}
