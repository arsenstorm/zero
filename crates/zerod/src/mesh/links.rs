//! The links this Mac keeps to the other members: where it's reached, written as a key of its own
//! (`machine/<k>/reach`, config.rs), and a link to each member whose signing key is higher than its own (the lower
//! dials, the other only answers: one link a pair), straight to its addresses on the user's networks first, then
//! through its relay, on the socket its phones reach it by (tunnel.rs). A link that ends is dialed again, sooner the
//! longer it was up.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::config::{Write, machine_key};
use super::node::{self, ROUND};
use crate::server::Zerod;

/// The key under `machine/<k>/` that says where it's reached.
pub const REACH: &str = "reach";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Reach {
    /// Its relay, and its id there: the tunnel's.
    pub relay: String,
    pub mac: String,
    /// Its direct port on the user's networks, in order: the same addresses are the same reach.
    #[serde(default)]
    pub addresses: Vec<String>,
}

impl Reach {
    pub fn new(relay: String, mac: String, mut addresses: Vec<String>) -> Reach {
        addresses.sort();
        addresses.dedup();
        Reach { relay, mac, addresses }
    }
}

/// The key under `machine/<k>/` that says its name (the Mac's, System Settings › Sharing).
pub const NAME: &str = "name";

/// The key under `machine/<k>/` that says it runs a build that knows a phone's record (phase 8): until every Mac says
/// so, no phone is admitted or served (`Node::phones_on`).
pub const PHONES: &str = "phones";

/// `reach` written as this machine's, unless it's what it says already: each write is an op kept for good and sent
/// to every member. Whether it was written.
pub fn say_reach(node: &mut node::Node, reach: &Reach, now: u64) -> bool {
    say(node, REACH, &serde_json::to_vec(reach).unwrap_or_default(), now)
}

fn say(node: &mut node::Node, name: &str, value: &[u8], now: u64) -> bool {
    let key = machine_key(&node.identity().signing, name);
    node.config.get(&node.log, &key).as_deref() != Some(value) && node.write(Write::Set, &key, value, now).is_ok()
}

/// How often this Mac's addresses are read again (ifconfig, off the async threads).
const ADDRESSES: u32 = 12;

/// Zero's hosted relay: where a dev zerod's own relay id is (`dev_relay`).
pub const HOSTED: &str = "wss://relay.withzero.dev";

/// Zero Dev's zerod has no tunnel: the app never hands it the Mac's keys. Asked to (`mesh.devRelay` in its settings),
/// it makes a relay id of its own on the hosted relay (the first token for an id is the one the relay keeps), once,
/// kept in its vault: two Zero Devs, here and on another Mac, then link as members do. Unasked, none, so a test run
/// registers nothing.
pub fn dev_relay(home: &std::path::Path, integrations: &crate::integrations::Integrations) {
    let settings = crate::server::Settings::load(home);
    if settings.mesh.as_ref().and_then(|m| m.get("devRelay")) != Some(&true) || integrations.tunnel.keys().is_some() {
        return;
    }
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let keys = crate::tunnel::Keys {
        key: crate::images::base64(&crate::noise::random::<32>()),
        token: hex(&crate::noise::random::<32>()),
        mac: format!("dev-{}", hex(&crate::noise::random::<8>())),
        relay: HOSTED.into(),
    };
    if let Err(error) = integrations.adopt_tunnel(keys, vec![]) {
        eprintln!("zerod: no relay id of its own: {error}")
    }
}

/// A link up this long was a good one: it's dialed again at once.
const STAYED_UP: Duration = Duration::from_secs(30);
pub const LONGEST_WAIT: Duration = Duration::from_secs(60);

type Shared = Arc<Mutex<node::Node>>;

/// A member dialed: its link up (and the wait after it, if it ends soon), or the wait before the next dial.
enum Dialed {
    Up(JoinHandle<Duration>, Duration),
    Waiting(Instant, Duration),
}

pub async fn keep(zerod: Zerod) {
    let Some(node) = zerod.mesh.linking() else { return };
    tokio::join!(say_where(&zerod, &node), dialing(node.clone(), dial), phones(&zerod, &node));
}

/// The network's phones as this Mac's devices (devices.rs), its live connections told at each change of the log; and
/// a removed phone's old tunnel pairing gone, a phone's alone (any member may write `phone/<k>/tunnel`).
async fn phones(zerod: &Zerod, node: &Shared) {
    let (mut changes, served) = {
        let node = node.lock().unwrap();
        (node.members(), node.phones())
    };
    let devices = &zerod.integrations.devices;
    devices.follow_phones(served.clone());
    let mut last = None;
    loop {
        // A tunnel key a phone of the network's holds now is never revoked: the same phone, added again.
        let revoked: Vec<String> = {
            let node = node.lock().unwrap();
            let tunnel = |m: &super::Identity| node.config.get(&node.log, &node::phone_key(&m.signing, node::PHONE_TUNNEL));
            let held: Vec<Vec<u8>> = node.log.phones().iter().filter_map(tunnel).collect();
            (node.log.removed_members().iter().filter(|m| m.phone))
                .filter_map(tunnel)
                .filter(|key| !held.contains(key))
                .map(|key| crate::images::base64(&key))
                .collect()
        };
        let gone = devices.list().into_iter().filter(|d| d.kind == crate::devices::Kind::Phone && revoked.contains(&d.key));
        for device in gone {
            if zerod.integrations.remove_device(&device.key).is_ok() {
                let _ = zerod.notices.send("devices");
            }
        }
        // Live connections check their grant again only when the phones served change.
        let now = Some(served.borrow().clone());
        if now != last {
            devices.touch();
            last = now;
        }
        if changes.changed().await.is_err() {
            return;
        }
    }
}

/// Where this Mac is reached and its name, said each round they change; its addresses read every ADDRESSES rounds.
async fn say_where(zerod: &Zerod, node: &Shared) {
    let mut tick = tokio::time::interval(ROUND);
    let (mut rounds, mut addresses) = (0u32, vec![]);
    loop {
        tick.tick().await;
        if rounds.is_multiple_of(ADDRESSES) {
            let integrations = zerod.integrations.clone();
            addresses = tokio::task::spawn_blocking(move || crate::tunnel::addresses(&integrations.tunnel)).await.unwrap_or_default();
        }
        rounds += 1;
        let name = crate::tunnel::mac_name();
        let mut node = node.lock().unwrap();
        if let Some(keys) = zerod.integrations.tunnel.keys().filter(|k| !k.relay.is_empty()) {
            say_reach(&mut node, &Reach::new(keys.relay, keys.mac, addresses.clone()), crate::now_ms() as u64);
        }
        say(&mut node, NAME, name.as_bytes(), crate::now_ms() as u64);
        say(&mut node, PHONES, b"1", crate::now_ms() as u64);
    }
}

/// A link by `dial` to each member whose signing key is higher than this machine's, where it says it's reached: one
/// that ends is dialed again, at once if it was up STAYED_UP, else after a wait doubled each time.
pub async fn dialing<D, F>(node: Shared, dial: D)
where
    D: Fn(Shared, Reach) -> F,
    F: Future<Output = ()> + Send + 'static,
{
    let mut links: HashMap<[u8; 32], Dialed> = HashMap::new();
    let mut tick = tokio::time::interval(ROUND);
    // A link's end wakes the loop, so one that was up is dialed again at once, not at the next round.
    let ended = Arc::new(tokio::sync::Notify::new());
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = ended.notified() => {}
        }
        let me = node.lock().unwrap().identity();
        let members: Vec<([u8; 32], Option<Reach>)> = {
            let node = node.lock().unwrap();
            let higher = node.log.members().into_iter().filter(|m| m.signing > me.signing);
            higher
                .map(|m| (m.signing, node.config.get(&node.log, &machine_key(&m.signing, REACH))))
                .map(|(k, reach)| (k, reach.and_then(|r| serde_json::from_slice(&r).ok())))
                .collect()
        };
        for (member, reach) in members {
            let wait = match links.remove(&member) {
                Some(Dialed::Up(link, wait)) if !link.is_finished() => {
                    links.insert(member, Dialed::Up(link, wait));
                    continue;
                }
                // Up a while: dialed again now, and backing off from the start if that one ends soon.
                Some(Dialed::Up(link, wait)) => {
                    if link.await.unwrap_or_default() >= STAYED_UP {
                        ROUND
                    } else {
                        let next = (wait * 2).min(LONGEST_WAIT);
                        links.insert(member, Dialed::Waiting(Instant::now() + next, next));
                        continue;
                    }
                }
                Some(Dialed::Waiting(until, wait)) if Instant::now() < until => {
                    links.insert(member, Dialed::Waiting(until, wait));
                    continue;
                }
                Some(Dialed::Waiting(_, wait)) => wait,
                None => ROUND,
            };
            let Some(reach) = reach else { continue };
            let linked = dial(node.clone(), reach);
            let ended = ended.clone();
            let link = tokio::spawn(async move {
                let started = Instant::now();
                linked.await;
                ended.notify_one();
                started.elapsed()
            });
            links.insert(member, Dialed::Up(link, wait));
        }
    }
}

/// One link to a member, its addresses first: until it ends, or none could be made.
async fn dial(node: Shared, reach: Reach) {
    let addresses = reach.addresses.iter().filter_map(|a| a.parse::<std::net::SocketAddr>().ok());
    for address in addresses.filter(|a| crate::tunnel::near(a.ip())) {
        if let Ok(Ok(stream)) = tokio::time::timeout(Duration::from_secs(3), tokio::net::TcpStream::connect(address)).await
            && node::dial(node.clone(), super::transport::stream(stream)).await.is_ok()
        {
            return;
        }
    }
    if let Ok(frames) = crate::tunnel::relay_frames(&reach.relay, &reach.mac).await {
        let _ = node::dial(node, frames).await;
    }
}
