//! The mesh in zerod (wiring phase 2): links between members over the tunnel's own paths, the relay's socket and the
//! direct port, beside the phones. A conn's first frame says which it is (link.rs's marker); the two share the
//! socket's handshake budget, in which a flood of unfinished handshakes closes the oldest, never a member or a phone.
//! Two zerods in one test, through the stand-in relay. Only fake secrets.
// Its tests of what the standalone lacks (phones, the direct path, the mesh, alerts) are left out of a standalone build, and
// the helpers only they use with them.
#![cfg_attr(feature = "standalone", allow(unused_imports, dead_code))]

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use tokio::net::TcpStream;

use crate::common::temp_dir;
use crate::mesh_log::network;
use crate::tunnel::{Relay, call, code, phone, relay, until, zerod_in};
use zerod::images::base64;
use zerod::mesh::Machine;
use zerod::mesh::config::{Write, machine_key};
use zerod::mesh::home::Mesh;
use zerod::mesh::link::{HANDSHAKE, NotLinked};
use zerod::mesh::links::{self, LONGEST_WAIT, REACH, Reach, say_reach};
use zerod::mesh::node::{self, Node, ROUND};
use zerod::noise::Key;

const NOW: u64 = 1_800_000_000_000;

pub(crate) type Shared = Arc<Mutex<Node>>;

/// Nodes for `machines`, members all of one network, each in a folder of its own under `test`.
pub(crate) fn nodes(test: &str, machines: &[([u8; 32], [u8; 32])]) -> Vec<Node> {
    let keys: Vec<Machine> = machines.iter().map(|(s, n)| Machine::from_bytes(*s, *n)).collect();
    let log = network(&keys.iter().collect::<Vec<_>>());
    let root = temp_dir(&format!("mesh-wired-{test}"));
    machines
        .iter()
        .enumerate()
        .map(|(at, seeds)| {
            let machine = Machine::from_bytes(seeds.0, seeds.1);
            Node::create(&root.join(at.to_string()), machine, crate::mesh_log::copy(&log), crate::mesh_node::kept(seeds)).unwrap()
        })
        .collect()
}

pub(crate) fn seeds(count: usize) -> Vec<([u8; 32], [u8; 32])> {
    (0..count).map(|_| (zerod::noise::random(), zerod::noise::random())).collect()
}

/// A zerod with `node` as its mesh and the tunnel the app hands over, on `relay` as `mac`, connected: its socket,
/// itself, its node, and its tunnel key.
pub(crate) async fn mesh_host(
    home: &Path, relay: &Relay, mac: &str, node: Node,
) -> (std::path::PathBuf, zerod::server::Zerod, Shared, Key) {
    mesh_host_with(home, relay, mac, Mesh::with(node)).await
}

pub(crate) async fn mesh_host_with(
    home: &Path, relay: &Relay, mac: &str, mesh: Mesh,
) -> (std::path::PathBuf, zerod::server::Zerod, Shared, Key) {
    let mut zerod = zerod_in(home);
    let shared = mesh.node().unwrap();
    zerod.mesh = Arc::new(mesh);
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
    for _ in 0..200 {
        if tokio::net::UnixStream::connect(&socket).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let key = Key::random();
    let keys = json!({"key": base64(&key.bytes()), "token": format!("token-{mac}"), "mac": mac, "relay": relay.url});
    assert_eq!(call(&socket, json!({"op": "adoptTunnel", "args": keys})).await.unwrap()["adopted"], true);
    until(&socket, |s| s["status"] == "connected").await;
    (socket, zerod, shared, key)
}

/// Until "theme" is `value` at `node`.
async fn theme(node: &Shared, value: &[u8]) {
    holds(node, "theme", value).await
}

/// Up to thirty seconds: a dial made before the other's socket was up waits for the next.
pub(crate) async fn holds(node: &Shared, key: &str, value: &[u8]) {
    for _ in 0..1500 {
        let synced = {
            let held = node.lock().unwrap();
            held.config.get(&held.log, key).as_deref() == Some(value)
        };
        if synced {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("never held {key}")
}

/// a dials b through the relay, on the socket b's phones reach it by: a link, and a's write reaches b. A phone pairs
/// and is served on the same socket, as before.
// The mesh: the standalone runs none.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_member_links_through_the_relay_beside_a_phone() {
    let relay = relay().await;
    let machines = seeds(2);
    let [a, b]: [Node; 2] = nodes("relay", &machines).try_into().ok().unwrap();
    let (socket, _zerod, at_b, mac) = mesh_host(&temp_dir("mesh-wired-relay-b"), &relay, "mesh-b", b).await;
    let a = Arc::new(Mutex::new(a));
    a.lock().unwrap().write(Write::Set, "theme", b"dark", NOW).unwrap();
    let frames = zerod::tunnel::relay_frames(&relay.url, "mesh-b").await.unwrap();
    tokio::spawn(node::dial(a.clone(), frames));
    theme(&at_b, b"dark").await;
    let invite = code(&socket, "work").await;
    let mut paired = phone(&relay, "mesh-b", mac.public(), &Key::random(), json!({"name": "Phone", "code": invite.code})).await.unwrap();
    paired.call(json!({"op": "list"})).await.expect("the phone is served");
    // b says where it's reached, as a key of its own, for the others to dial it.
    let key = machine_key(&at_b.lock().unwrap().identity().signing, REACH);
    let reach = Reach { relay: relay.url.clone(), mac: "mesh-b".into(), addresses: vec![] };
    holds(&at_b, &key, &serde_json::to_vec(&reach).unwrap()).await;
}

/// The same straight to b's direct port.
// The mesh: the standalone runs none.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_member_links_through_the_direct_port() {
    let relay = relay().await;
    let machines = seeds(2);
    let [a, b]: [Node; 2] = nodes("direct", &machines).try_into().ok().unwrap();
    let (_, zerod, at_b, _) = mesh_host(&temp_dir("mesh-wired-direct-b"), &relay, "mesh-direct-b", b).await;
    let listening = zerod::tunnel::listen(zerod, "127.0.0.1:0").await.unwrap();
    let a = Arc::new(Mutex::new(a));
    a.lock().unwrap().write(Write::Set, "theme", b"dark", NOW).unwrap();
    let frames = zerod::mesh::transport::stream(TcpStream::connect(listening).await.unwrap());
    tokio::spawn(node::dial(a.clone(), frames));
    theme(&at_b, b"dark").await;
}

/// Past the socket's budget of handshakes under way, the oldest is closed for the new one: conns opened and left
/// silent (the relay's path needs no credential) don't shut out a member's link or a phone.
// The mesh: the standalone runs none.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_flood_of_silent_conns_shuts_out_neither_a_member_nor_a_phone() {
    let relay = relay().await;
    let machines = seeds(2);
    let [a, b]: [Node; 2] = nodes("flood", &machines).try_into().ok().unwrap();
    let (socket, _zerod, at_b, mac) = mesh_host(&temp_dir("mesh-wired-flood-b"), &relay, "mesh-flood-b", b).await;
    // A phone served before the flood: past its handshake, so never the one closed.
    let invite = code(&socket, "work").await;
    let mut before =
        phone(&relay, "mesh-flood-b", mac.public(), &Key::random(), json!({"name": "Before", "code": invite.code})).await.unwrap();
    before.call(json!({"op": "list"})).await.expect("served");
    let mut flood = vec![];
    for _ in 0..zerod::mesh::transport::MOST_SHAKING + 8 {
        flood.push(zerod::tunnel::relay_frames(&relay.url, "mesh-flood-b").await.unwrap());
    }
    let a = Arc::new(Mutex::new(a));
    a.lock().unwrap().write(Write::Set, "theme", b"dark", NOW).unwrap();
    tokio::spawn(node::dial(a.clone(), zerod::tunnel::relay_frames(&relay.url, "mesh-flood-b").await.unwrap()));
    theme(&at_b, b"dark").await;
    let invite = code(&socket, "work").await;
    let mut paired =
        phone(&relay, "mesh-flood-b", mac.public(), &Key::random(), json!({"name": "Phone", "code": invite.code})).await.unwrap();
    paired.call(json!({"op": "list"})).await.expect("the phone is served");
    before.call(json!({"op": "list"})).await.expect("the phone served before is still served");
}

/// Where `machine` is reached, written by it: what pairing carries to start with.
fn reach_of(node: &mut Node, relay: &Relay, mac: &str) -> Vec<u8> {
    let key = machine_key(&node.identity().signing, REACH);
    let reach = serde_json::to_vec(&Reach { relay: relay.url.clone(), mac: mac.into(), addresses: vec![] }).unwrap();
    node.write(Write::Set, &key, &reach, NOW).unwrap();
    node.config.ops().last().unwrap().to_vec()
}

/// Two zerods, members of one network, each knowing where the other is reached: the one with the lower signing key
/// dials, and the two sync both ways with no one's help.
// The mesh: the standalone runs none.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn two_members_link_on_their_own() {
    let relay = relay().await;
    let machines = seeds(2);
    let [mut a, mut b]: [Node; 2] = nodes("own", &machines).try_into().ok().unwrap();
    let (a_reach, b_reach) = (reach_of(&mut a, &relay, "mesh-own-a"), reach_of(&mut b, &relay, "mesh-own-b"));
    a.take_op(b_reach).unwrap();
    b.take_op(a_reach).unwrap();
    let (_, _, at_a, _) = mesh_host(&temp_dir("mesh-wired-own-a"), &relay, "mesh-own-a", a).await;
    let (_, _, at_b, _) = mesh_host(&temp_dir("mesh-wired-own-b"), &relay, "mesh-own-b", b).await;
    at_a.lock().unwrap().write(Write::Set, "theme", b"from-a", NOW + 1).unwrap();
    theme(&at_b, b"from-a").await;
    at_b.lock().unwrap().write(Write::Set, "theme", b"from-b", NOW + 2).unwrap();
    theme(&at_a, b"from-b").await;
}

/// Links switched off (`mesh.links`): today's zerod. A member's dial is answered as the tunnel's, which it can't read,
/// no reach is written, and the phones are served as before.
// The mesh: the standalone runs none.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn switched_off_links_are_todays_tunnel() {
    let relay = relay().await;
    let machines = seeds(2);
    let [a, b]: [Node; 2] = nodes("off", &machines).try_into().ok().unwrap();
    let (socket, _zerod, at_b, mac) = mesh_host_with(&temp_dir("mesh-wired-off-b"), &relay, "mesh-off-b", Mesh::with(b).links(false)).await;
    let a = Arc::new(Mutex::new(a));
    let frames = zerod::tunnel::relay_frames(&relay.url, "mesh-off-b").await.unwrap();
    let dialed = tokio::time::timeout(Duration::from_secs(30), node::dial(a, frames)).await;
    assert_eq!(dialed.expect("linked: the switch didn't hold"), Err(NotLinked::Refused(HANDSHAKE)));
    let invite = code(&socket, "work").await;
    let mut paired =
        phone(&relay, "mesh-off-b", mac.public(), &Key::random(), json!({"name": "Phone", "code": invite.code})).await.unwrap();
    paired.call(json!({"op": "list"})).await.expect("the phone is served");
    let held = at_b.lock().unwrap();
    assert_eq!(held.config.get(&held.log, &machine_key(&held.identity().signing, REACH)), None, "no reach written");
}

/// Where a Mac is reached is said again only when it changes: its addresses in any order are the same reach.
#[test]
fn an_unchanged_reach_writes_nothing() {
    let [mut a]: [Node; 1] = nodes("reach", &seeds(1)).try_into().ok().unwrap();
    let addresses = |order: [&str; 2]| order.iter().map(|a| a.to_string()).collect::<Vec<_>>();
    let reach = Reach::new("wss://relay".into(), "mac".into(), addresses(["192.168.1.2:47120", "10.0.0.2:47120"]));
    assert!(say_reach(&mut a, &reach, NOW), "said the first time");
    let reordered = Reach::new("wss://relay".into(), "mac".into(), addresses(["10.0.0.2:47120", "192.168.1.2:47120"]));
    let ops = a.config.ops().count();
    assert!(!say_reach(&mut a, &reordered, NOW + 1));
    assert_eq!(a.config.ops().count(), ops);
    let moved = Reach::new("wss://relay".into(), "mac".into(), addresses(["10.0.0.3:47120", "192.168.1.2:47120"]));
    assert!(say_reach(&mut a, &moved, NOW + 2), "said again once it moved");
}

/// When each keeper's dial was made: by which machine (its index), to which (the mac in its reach), at what time.
type Dials = Arc<Mutex<Vec<(usize, usize, tokio::time::Instant)>>>;

/// `count` members in the order of their signing keys, each knowing where every other is reached (its index as its
/// mac), each keeping its links with a dial that only records itself and holds its link up for `up(from, to, the
/// dial's number)`.
fn keepers(test: &str, count: usize, up: fn(usize, usize, usize) -> Duration) -> Dials {
    let mut members = nodes(test, &seeds(count));
    members.sort_by_key(|node| node.identity().signing);
    let reaches: Vec<Vec<u8>> = members.iter_mut().enumerate().map(|(at, node)| reach_of_mac(node, &at.to_string())).collect();
    for node in &mut members {
        for reach in &reaches {
            let _ = node.take_op(reach.clone());
        }
    }
    let dials = Dials::default();
    for (at, node) in members.into_iter().enumerate() {
        let dials = dials.clone();
        tokio::spawn(links::dialing(Arc::new(Mutex::new(node)), move |_, reach: Reach| {
            let dials = dials.clone();
            async move {
                let to = reach.mac.parse().unwrap();
                let made = {
                    let mut dials = dials.lock().unwrap();
                    dials.push((at, to, tokio::time::Instant::now()));
                    dials.len() - 1
                };
                tokio::time::sleep(up(at, to, made)).await
            }
        }));
    }
    dials
}

fn reach_of_mac(node: &mut Node, mac: &str) -> Vec<u8> {
    let reach = Reach::new("wss://relay.invalid".into(), mac.into(), vec![]);
    assert!(say_reach(node, &reach, NOW));
    node.config.ops().last().unwrap().to_vec()
}

/// Each pair of members gets one link, dialed by the lower signing key; the higher only answers. A link up is never
/// dialed again, and never holds up the dials to the others.
#[tokio::test(start_paused = true)]
async fn each_pair_is_dialed_by_its_lower_key_alone() {
    let dials = keepers("keep-pairs", 3, |from, to, _| if (from, to) == (0, 1) { Duration::from_secs(3600) } else { Duration::ZERO });
    tokio::time::sleep(Duration::from_secs(240)).await;
    let made: Vec<(usize, usize)> = dials.lock().unwrap().iter().map(|(from, to, _)| (*from, *to)).collect();
    let count = |pair| made.iter().filter(|made| **made == pair).count();
    assert!(made.iter().all(|(from, to)| from < to), "the higher key dialed: {made:?}");
    assert_eq!(count((0, 1)), 1, "a link up was dialed again: {made:?}");
    assert!(count((0, 2)) >= 3 && count((1, 2)) >= 3, "a link that ended wasn't dialed again: {made:?}");
}

/// A link that ends at once is dialed again later each time, up to LONGEST_WAIT apart; one that stayed up a while is
/// dialed again at once (the relay drops a Mac's socket every few hours: the other Mac's tasks come back with it).
#[tokio::test(start_paused = true)]
async fn a_link_that_ends_is_dialed_again_sooner_the_longer_it_was_up() {
    let dials = keepers("keep-again", 2, |_, _, made| if made == 6 { Duration::from_secs(40) } else { Duration::ZERO });
    tokio::time::sleep(Duration::from_secs(600)).await;
    let at: Vec<tokio::time::Instant> = dials.lock().unwrap().iter().map(|(_, _, at)| *at).collect();
    let gaps: Vec<Duration> = at.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.len() > 7, "{gaps:?}");
    assert!(gaps[..6].is_sorted() && gaps[0] <= ROUND * 3 && gaps[5] >= LONGEST_WAIT, "backing off: {gaps:?}");
    assert!(gaps[..6].iter().all(|gap| *gap <= LONGEST_WAIT + ROUND * 2), "at most LONGEST_WAIT apart: {gaps:?}");
    assert!(gaps[6] < Duration::from_secs(41), "up 40 s, dialed again at once: {gaps:?}");
    assert!(gaps[7] <= ROUND * 3, "and backing off from the start: {gaps:?}");
}
