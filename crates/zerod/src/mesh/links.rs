//! The links this Mac keeps to the other members: where it's reached, written as a key of its own
//! (`machine/<k>/reach`, config.rs), and a link to each member whose signing key is higher than its own (the lower
//! dials, the other only answers: one link a pair), straight to its addresses on the user's networks first, then
//! through its relay, on the socket its phones reach it by (tunnel.rs). A link that ends is dialed again, sooner the
//! longer it was up.

use std::collections::HashMap;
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
    /// Its direct port on the user's networks.
    #[serde(default)]
    pub addresses: Vec<String>,
}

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

/// A link up this long was a good one: the next dial is at the next round.
const STAYED_UP: Duration = Duration::from_secs(30);
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// A member dialed: its link up (and the wait after it, if it ends soon), or the wait before the next dial.
enum Dialed {
    Up(JoinHandle<Duration>, Duration),
    Waiting(Instant, Duration),
}

pub async fn keep(zerod: Zerod) {
    let Some(node) = zerod.mesh.node() else { return };
    let mut links: HashMap<[u8; 32], Dialed> = HashMap::new();
    let mut tick = tokio::time::interval(ROUND);
    loop {
        tick.tick().await;
        let tunnel = &zerod.integrations.tunnel;
        let me = node.lock().unwrap().identity();
        if let Some(keys) = tunnel.keys().filter(|k| !k.relay.is_empty()) {
            let reach = Reach { relay: keys.relay, mac: keys.mac, addresses: crate::tunnel::addresses(tunnel) };
            let (key, reach) = (machine_key(&me.signing, REACH), serde_json::to_vec(&reach).unwrap_or_default());
            let mut node = node.lock().unwrap();
            if node.config.get(&node.log, &key).as_ref() != Some(&reach) {
                let _ = node.write(Write::Set, &key, &reach, crate::now_ms() as u64);
            }
        }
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
                Some(Dialed::Up(link, wait)) => {
                    let next = if link.await.unwrap_or_default() >= STAYED_UP { ROUND } else { (wait * 2).min(LONGEST_WAIT) };
                    links.insert(member, Dialed::Waiting(Instant::now() + next, next));
                    continue;
                }
                Some(Dialed::Waiting(until, wait)) if Instant::now() < until => {
                    links.insert(member, Dialed::Waiting(until, wait));
                    continue;
                }
                Some(Dialed::Waiting(_, wait)) => wait,
                None => ROUND,
            };
            let Some(reach) = reach else { continue };
            let node = node.clone();
            let link = tokio::spawn(async move {
                let started = Instant::now();
                dial(node, reach).await;
                started.elapsed()
            });
            links.insert(member, Dialed::Up(link, wait));
        }
    }
}

/// One link to a member, its addresses first: until it ends, or none could be made.
async fn dial(node: std::sync::Arc<std::sync::Mutex<node::Node>>, reach: Reach) {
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
