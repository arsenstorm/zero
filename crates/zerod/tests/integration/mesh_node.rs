//! A machine's whole mesh state (mesh/node.rs) kept in a folder, opened again after a restart, and synced over links
//! through a relay (transport.rs). Three nodes through a fake relay that cuts and heals them, restarts them mid-sync,
//! and sees every byte. Each test is what a partition, a restart, a removed machine or the relay tries. Only fake
//! secrets.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

use crate::common::temp_dir;
use crate::mesh_log::{keys, network, of};
use zerod::images::{base64, unbase64};
use zerod::mesh::Machine;
use zerod::mesh::config::Write;
use zerod::mesh::link::NotLinked;
use zerod::mesh::node::{self, Node, ROUND};
use zerod::mesh::transport::relay;

const NOW: u64 = 1_800_000_000_000;
const SECRET: &str = "fake/T1";

type Shared = Arc<Mutex<Node>>;
/// A node's members, log ops, "theme" and secret (generation, value): what two converged nodes hold alike.
type State = (BTreeSet<[u8; 32]>, BTreeSet<Vec<u8>>, Option<Vec<u8>>, Option<(u64, Vec<u8>)>);

/// Each node's side of the relay: the socket `relay` reads, and the dialers of each conn on it.
struct Socket {
    to_mac: mpsc::Sender<String>,
    dialers: Arc<Mutex<HashMap<String, mpsc::Sender<Vec<u8>>>>>,
}

/// A fake relay, as apps/relay does it: each node holds a socket, and the others' dials reach it as conns. `cut`
/// closes every conn of a node and refuses new ones until `heal`. Every byte that passes is kept in `seen`.
struct Relay {
    sockets: HashMap<String, Socket>,
    tasks: HashMap<String, JoinSet<()>>,
    cut: watch::Sender<BTreeSet<String>>,
    seen: Arc<Mutex<Vec<u8>>>,
    conns: u64,
}

impl Relay {
    fn new() -> Relay {
        Relay { sockets: HashMap::new(), tasks: HashMap::new(), cut: watch::channel(BTreeSet::new()).0, seen: Arc::default(), conns: 0 }
    }

    /// `name`'s socket, answering every conn with its node: what it had before (a restart) is let go first.
    fn hold(&mut self, name: &str, node: &Shared) {
        self.tasks.remove(name);
        let mut tasks = JoinSet::new();
        let (to_mac, from_relay) = mpsc::channel(64);
        let (to_relay, mut from_mac) = mpsc::channel::<String>(64);
        let (opens, mut opened) = mpsc::channel(8);
        tasks.spawn(relay(from_relay, to_relay, opens));
        let answering = node.clone();
        tasks.spawn(async move {
            let mut answers = JoinSet::new();
            while let Some(frames) = opened.recv().await {
                answers.spawn({
                    let node = answering.clone();
                    async move {
                        let _ = node::answer(node, frames).await;
                    }
                });
            }
        });
        let dialers: Arc<Mutex<HashMap<String, mpsc::Sender<Vec<u8>>>>> = Arc::default();
        let (to_dialers, seen) = (dialers.clone(), self.seen.clone());
        tasks.spawn(async move {
            while let Some(text) = from_mac.recv().await {
                let said: Value = serde_json::from_str(&text).unwrap();
                let conn = said["conn"].as_str().unwrap().to_string();
                if said["close"] == true {
                    to_dialers.lock().unwrap().remove(&conn);
                } else if let Some(frame) = said["data"].as_str().and_then(unbase64) {
                    seen.lock().unwrap().extend(&frame);
                    let to = to_dialers.lock().unwrap().get(&conn).cloned();
                    if let Some(to) = to {
                        let _ = to.send(frame).await;
                    }
                }
            }
        });
        self.sockets.insert(name.to_string(), Socket { to_mac, dialers });
        self.tasks.insert(name.to_string(), tasks);
    }

    /// Everything `name` runs stopped, as a restart does.
    fn stop(&mut self, name: &str) {
        self.tasks.remove(name);
        self.sockets.remove(name);
    }

    /// `from` dials `to` through a new conn: none while either is cut. Gives how the dial ended.
    fn connect(&mut self, from: &str, node: &Shared, to: &str) -> tokio::sync::oneshot::Receiver<Result<(), NotLinked>> {
        let (ended, how) = tokio::sync::oneshot::channel();
        let Some(socket) = self.sockets.get(to) else { return how };
        if self.cut.borrow().contains(from) || self.cut.borrow().contains(to) {
            return how;
        }
        self.conns += 1;
        let conn = self.conns.to_string();
        let (to_relay, mut from_dialer) = mpsc::channel::<Vec<u8>>(64);
        let (to_dialer, dialer_frames) = mpsc::channel(64);
        socket.dialers.lock().unwrap().insert(conn.clone(), to_dialer);
        let (to_mac, dialers, seen, mut cut) = (socket.to_mac.clone(), socket.dialers.clone(), self.seen.clone(), self.cut.subscribe());
        let (from, to) = (from.to_string(), to.to_string());
        let tasks = self.tasks.get_mut(&from).expect("the dialer holds its socket");
        tasks.spawn(async move {
            if to_mac.send(json!({"conn": conn, "open": true}).to_string()).await.is_err() {
                return;
            }
            loop {
                let frame = tokio::select! {
                    frame = from_dialer.recv() => frame,
                    _ = cut.changed() => None,
                };
                let parted = cut.borrow().contains(&from) || cut.borrow().contains(&to);
                let Some(frame) = frame.filter(|_| !parted) else { break };
                seen.lock().unwrap().extend(&frame);
                if to_mac.send(json!({"conn": conn, "data": base64(&frame)}).to_string()).await.is_err() {
                    break;
                }
            }
            dialers.lock().unwrap().remove(&conn);
            let _ = to_mac.send(json!({"conn": conn, "close": true}).to_string()).await;
        });
        let node = node.clone();
        tasks.spawn(async move {
            let _ = ended.send(node::dial(node, (to_relay, dialer_frames)).await);
        });
        how
    }
}

/// A machine's keys again from its seeds: what a restart reads back from the Keychain.
fn keys_of(seeds: &([u8; 32], [u8; 32])) -> Machine {
    Machine::from_bytes(seeds.0, seeds.1)
}

/// A test's network: each machine's keys (as seeds), folder and node, and the relay between them.
struct Mesh {
    machines: HashMap<String, Machine>,
    seeds: HashMap<String, ([u8; 32], [u8; 32])>,
    folders: HashMap<String, PathBuf>,
    nodes: HashMap<String, Shared>,
    relay: Relay,
}

impl Mesh {
    /// a, b and c, members all, each node in a folder of its own, linked to the others.
    fn three(test: &str) -> Mesh {
        let seeds: HashMap<String, ([u8; 32], [u8; 32])> =
            ["a", "b", "c"].iter().map(|n| (n.to_string(), (zerod::noise::random(), zerod::noise::random()))).collect();
        let machines: HashMap<String, Machine> = seeds.iter().map(|(n, s)| (n.clone(), keys_of(s))).collect();
        let log = network(&[&machines["a"], &machines["b"], &machines["c"]]);
        let mut mesh = Mesh { machines, seeds: seeds.clone(), folders: HashMap::new(), nodes: HashMap::new(), relay: Relay::new() };
        let root = temp_dir(&format!("mesh-node-{test}"));
        for (name, seed) in &seeds {
            let folder = root.join(name);
            let node = Node::create(&folder, keys_of(seed), crate::mesh_log::copy(&log)).unwrap();
            mesh.folders.insert(name.clone(), folder);
            mesh.nodes.insert(name.clone(), Arc::new(Mutex::new(node)));
        }
        for name in ["a", "b", "c"] {
            mesh.relay.hold(name, &mesh.nodes[name].clone());
        }
        mesh
    }

    fn node(&self, name: &str) -> std::sync::MutexGuard<'_, Node> {
        self.nodes[name].lock().unwrap()
    }

    /// Every pair linked again, the first named dialing.
    fn link(&mut self, pairs: &[(&str, &str)]) {
        for (from, to) in pairs {
            let node = self.nodes[*from].clone();
            drop(self.relay.connect(from, &node, to));
        }
    }

    /// `name` stopped and opened again from its folder, as after a restart: its socket held anew.
    fn restart(&mut self, name: &str) {
        self.relay.stop(name);
        let reopened = Node::open(&self.folders[name], keys_of(&self.seeds[name])).unwrap();
        let node = Arc::new(Mutex::new(reopened));
        self.nodes.insert(name.to_string(), node.clone());
        self.relay.hold(name, &node);
    }

    fn cut(&self, name: &str) {
        self.relay.cut.send_modify(|cut| {
            cut.insert(name.to_string());
        });
    }

    fn heal(&self) {
        self.relay.cut.send_modify(BTreeSet::clear);
    }

    /// What `name` holds: its members, its log's ops, a config key and its secret's value.
    fn state(&self, name: &str) -> State {
        let node = self.node(name);
        (
            keys(&node.log),
            node.log.ops().map(<[u8]>::to_vec).collect(),
            node.config.get(&node.log, "theme"),
            node.store.get(SECRET).map(|v| (v.generation, v.value.clone())),
        )
    }
}

async fn rounds(count: u32) {
    tokio::time::sleep(ROUND * count).await;
}

/// No file in `folder` holds `what`.
fn holds_nowhere(folder: &Path, what: &[u8]) -> bool {
    std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| std::fs::read(entry.unwrap().path()).unwrap())
        .all(|bytes| !bytes.windows(what.len()).any(|w| w == what))
}

/// a writes a setting and a secret; the three sync through the relay, which sees neither.
#[tokio::test(start_paused = true)]
async fn three_nodes_sync_through_the_relay_which_sees_no_secret() {
    tokio::time::timeout(Duration::from_secs(600), async {
        let mut mesh = Mesh::three("sync");
        mesh.link(&[("a", "b"), ("b", "c"), ("c", "a")]);
        mesh.node("a").write(Write::Set, "theme", b"dark", NOW).unwrap();
        mesh.node("a").rotate(SECRET, b"fake-secret-1").unwrap();
        rounds(3).await;
        let a = mesh.state("a");
        assert_eq!(a.2, Some(b"dark".to_vec()));
        assert_eq!(a.3, Some((1, b"fake-secret-1".to_vec())));
        for name in ["b", "c"] {
            assert_eq!(mesh.state(name), a, "{name}");
        }
        // b, restarted with every link cut, holds what it synced.
        mesh.cut("a");
        mesh.cut("c");
        mesh.restart("b");
        assert_eq!(mesh.state("b"), a);
        assert!(!mesh.relay.seen.lock().unwrap().windows(13).any(|w| w == b"fake-secret-1"));
        for folder in mesh.folders.values() {
            assert!(holds_nowhere(folder, b"fake-secret-1"), "{folder:?} holds the secret");
        }
    })
    .await
    .expect("never ends");
}

/// c is cut off. a removes c and rotates the secret; b is restarted mid-sync; c writes meanwhile. Once healed, a and b
/// hold the same state, c out, its write not counting; c learns it was removed, and never got the new value.
#[tokio::test(start_paused = true)]
async fn a_removal_through_a_partition_and_a_restart_converges() {
    tokio::time::timeout(Duration::from_secs(600), async {
        let mut mesh = Mesh::three("removal");
        mesh.link(&[("a", "b"), ("b", "c"), ("c", "a")]);
        mesh.node("a").rotate(SECRET, b"fake-secret-1").unwrap();
        mesh.node("c").write(Write::Set, "theme", b"from-c", NOW).unwrap();
        rounds(3).await;
        mesh.cut("c");
        rounds(1).await;
        let c = mesh.machines["c"].public().signing;
        mesh.node("a").remove(&c, NOW + 10).unwrap();
        mesh.node("a").rotate(SECRET, b"fake-secret-2").unwrap();
        mesh.node("c").write(Write::Set, "theme", b"from-c-later", NOW + 20).unwrap();
        // b restarts while a's removal is on its way.
        tokio::time::sleep(ROUND / 2).await;
        mesh.restart("b");
        mesh.link(&[("b", "a")]);
        rounds(3).await;
        mesh.heal();
        mesh.link(&[("c", "a"), ("c", "b"), ("a", "b")]);
        rounds(3).await;
        let (a, b) = (mesh.state("a"), mesh.state("b"));
        assert_eq!(a, b);
        assert_eq!(a.0, of(&[&mesh.machines["a"], &mesh.machines["b"]]));
        // c's write before its removal is adopted; its later one never counts.
        assert_eq!(a.2, Some(b"from-c".to_vec()));
        assert_eq!(a.3.as_ref().map(|v| v.1.clone()), Some(b"fake-secret-2".to_vec()));
        let at_c = mesh.state("c");
        assert!(!at_c.0.contains(&c), "c never learnt it was removed");
        assert_eq!(at_c.3.map(|v| v.1), Some(b"fake-secret-1".to_vec()));
    })
    .await
    .expect("never ends");
}

/// After c's removal, a restarts: it still refuses c's link, an envelope c sealed it before, replayed, and an older
/// value's, as it did before the restart.
#[tokio::test(start_paused = true)]
async fn a_restarted_node_refuses_what_it_refused_before() {
    tokio::time::timeout(Duration::from_secs(600), async {
        let mut mesh = Mesh::three("refuses");
        mesh.link(&[("a", "b"), ("b", "c"), ("c", "a")]);
        mesh.node("c").rotate(SECRET, b"fake-secret-1").unwrap();
        rounds(3).await;
        mesh.node("a").rotate(SECRET, b"fake-secret-2").unwrap();
        let old = mesh.node("c").outbox_for(&mesh.machines["a"].public(), SECRET).unwrap();
        let c = mesh.machines["c"].public().signing;
        mesh.node("a").remove(&c, NOW + 10).unwrap();
        mesh.restart("a");
        assert!(mesh.node("a").take_envelope(&old).is_err());
        let ended = mesh.relay.connect("c", &mesh.nodes["c"].clone(), "a");
        assert!(matches!(ended.await, Ok(Err(NotLinked::Removed(_)))));
        assert!(!keys(&mesh.node("c").log).contains(&c));
        assert_eq!(mesh.node("a").store.get(SECRET).map(|v| v.value.clone()), Some(b"fake-secret-2".to_vec()));
    })
    .await
    .expect("never ends");
}

/// A folder changed on disk doesn't open: a node never runs on state it can't check.
#[test]
fn a_tampered_folder_doesnt_open() {
    let seeds = (zerod::noise::random(), zerod::noise::random());
    let (a, b) = (keys_of(&seeds), Machine::random());
    let folder = temp_dir("mesh-node-tampered").join("a");
    let mut node = Node::create(&folder, keys_of(&seeds), network(&[&a, &b])).unwrap();
    node.write(Write::Set, "theme", b"dark", NOW).unwrap();
    drop(node);
    assert!(Node::open(&folder, keys_of(&seeds)).is_ok());
    assert!(Node::create(&folder, keys_of(&seeds), network(&[&a])).is_err(), "made over an existing node");
    let log = folder.join("log");
    let mut bytes = std::fs::read(&log).unwrap();
    let at = bytes.len() / 2;
    bytes[at] ^= 1;
    std::fs::write(&log, bytes).unwrap();
    assert!(Node::open(&folder, keys_of(&seeds)).is_err());
    // A node with no config op: its log's last op, its signature changed, is refused by the log's own check.
    let folder = temp_dir("mesh-node-tampered-op").join("a");
    drop(Node::create(&folder, keys_of(&seeds), network(&[&a, &b])).unwrap());
    let log = folder.join("log");
    let mut bytes = std::fs::read(&log).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&log, bytes).unwrap();
    assert!(Node::open(&folder, keys_of(&seeds)).is_err());
}

/// a's node and b's, each in a folder, with a, b and c members; and the log heads before a removes c, with c's
/// backdated admission over them.
fn a_and_b(test: &str) -> (Mesh2, Vec<u8>, Vec<u8>) {
    let seeds: Vec<([u8; 32], [u8; 32])> = (0..3).map(|_| (zerod::noise::random(), zerod::noise::random())).collect();
    let (a, b, c) = (keys_of(&seeds[0]), keys_of(&seeds[1]), keys_of(&seeds[2]));
    let log = network(&[&a, &b, &c]);
    let root = temp_dir(&format!("mesh-node-{test}"));
    let at_a = Node::create(&root.join("a"), keys_of(&seeds[0]), crate::mesh_log::copy(&log)).unwrap();
    let at_b = Node::create(&root.join("b"), keys_of(&seeds[1]), crate::mesh_log::copy(&log)).unwrap();
    let late = crate::mesh_log::admission(&log, &c, &log.heads(), &Machine::random());
    let removing = crate::mesh_log::copy(&log);
    let removal = removing.remove(&a, &log.heads(), &c.public().signing).unwrap();
    (Mesh2 { seeds, root, at_a, at_b }, late, removal)
}

struct Mesh2 {
    seeds: Vec<([u8; 32], [u8; 32])>,
    root: PathBuf,
    at_a: Node,
    at_b: Node,
}

impl Mesh2 {
    fn reopen_b(&mut self) -> Result<(), String> {
        self.at_b = Node::open(&self.root.join("b"), keys_of(&self.seeds[1]))?;
        Ok(())
    }
}

/// b, before it hears of c's removal, takes c's backdated admission, then writes a setting and rotates a secret
/// over it (its heads name it). b then hears: it reopens after a restart with both. a, which heard first, takes b's
/// write and b's envelope: a member's op names c's, so a brings it in.
#[test]
fn a_members_write_and_envelope_over_a_late_op_reopen_and_reach_the_others() {
    let (mut mesh, late, removal) = a_and_b("late-parent");
    mesh.at_a.take_op(removal.clone()).unwrap();
    mesh.at_b.take_op(late.clone()).unwrap();
    mesh.at_b.write(Write::Set, "theme", b"from-b", NOW).unwrap();
    mesh.at_b.rotate(SECRET, b"fake-secret-b").unwrap();
    mesh.at_b.take_op(removal).unwrap();
    let a = mesh.at_a.identity();
    let (write, envelope) = (mesh.at_b.config.ops().last().unwrap().to_vec(), mesh.at_b.outbox_for(&a, SECRET).unwrap());
    mesh.reopen_b().unwrap();
    assert_eq!(mesh.at_b.config.get(&mesh.at_b.log, "theme"), Some(b"from-b".to_vec()));
    assert_eq!(mesh.at_b.store.get(SECRET).map(|v| v.value.clone()), Some(b"fake-secret-b".to_vec()));
    // The envelope first: it brings c's admission in by itself.
    mesh.at_a.take_op(late).unwrap();
    mesh.at_a.take_envelope(&envelope).unwrap();
    mesh.at_a.take_op(write).unwrap();
    assert_eq!(mesh.at_a.config.get(&mesh.at_a.log, "theme"), Some(b"from-b".to_vec()));
    assert_eq!(mesh.at_a.store.get(SECRET).map(|v| v.value.clone()), Some(b"fake-secret-b".to_vec()));
}

/// b took more of c's backdated admissions than ever wait, before it heard, and admitted d over the first. After
/// hearing and a restart, b's log is as it was: reopening never puts an op it held in a bounded wait.
#[test]
fn a_node_reopens_with_every_log_op_it_held() {
    let (mut mesh, late, removal) = a_and_b("many-late");
    let c = keys_of(&mesh.seeds[2]);
    let before = mesh.at_b.log.heads();
    mesh.at_b.take_op(late.clone()).unwrap();
    let late_hash = mesh.at_b.log.heads();
    // Straight into b's log: through the node, each would save the folder again.
    for _ in 0..zerod::mesh::log::MOST_WAITING {
        let op = crate::mesh_log::admission(&mesh.at_b.log, &c, &before, &Machine::random());
        mesh.at_b.log.add(&op).unwrap();
    }
    let d = Machine::random();
    let honest = crate::mesh_log::admission(&mesh.at_b.log, &keys_of(&mesh.seeds[1]), &late_hash, &d);
    mesh.at_b.take_op(honest).unwrap();
    mesh.at_b.take_op(removal).unwrap();
    let held = mesh.at_b.log.count();
    mesh.reopen_b().unwrap();
    assert_eq!(mesh.at_b.log.count(), held);
    assert!(keys(&mesh.at_b.log).contains(&d.public().signing));
}

/// c sets a value twice and a removes it, adopting the winner: a restart gives a the same config ops, the loser
/// kept as before, so nothing it held goes to a bounded wait.
#[test]
fn a_node_reopens_with_every_config_op_it_held() {
    let (mut mesh, _, _) = a_and_b("config-ops");
    let c = keys_of(&mesh.seeds[2]);
    let mut at_c = zerod::mesh::config::Config::default();
    for (value, at) in [(b"one".as_slice(), NOW), (b"two".as_slice(), NOW + 1)] {
        let op = at_c.write(&c, &mesh.at_b.log, Write::Set, "theme", value, at).unwrap();
        mesh.at_b.take_op(op).unwrap();
    }
    mesh.at_b.remove(&c.public().signing, NOW + 10).unwrap();
    let held: BTreeSet<Vec<u8>> = mesh.at_b.config.ops().map(<[u8]>::to_vec).collect();
    mesh.reopen_b().unwrap();
    assert_eq!(mesh.at_b.config.ops().map(<[u8]>::to_vec).collect::<BTreeSet<_>>(), held);
    assert_eq!(mesh.at_b.config.get(&mesh.at_b.log, "theme"), Some(b"two".to_vec()));
}

/// b restarts between a's removal of c and a's adoptions: once they come, c's value is the winner on b.
#[test]
fn a_restart_between_a_removal_and_its_adoptions_converges() {
    let (mut mesh, _, _) = a_and_b("between");
    let c = keys_of(&mesh.seeds[2]);
    let op = zerod::mesh::config::Config::default().write(&c, &mesh.at_a.log, Write::Set, "theme", b"from-c", NOW).unwrap();
    mesh.at_a.take_op(op.clone()).unwrap();
    mesh.at_b.take_op(op).unwrap();
    let before: BTreeSet<Vec<u8>> = mesh.at_a.config.ops().map(<[u8]>::to_vec).collect();
    mesh.at_a.remove(&c.public().signing, NOW + 10).unwrap();
    let removal = mesh.at_a.log.ops().last().unwrap().to_vec();
    let adoptions: Vec<Vec<u8>> = mesh.at_a.config.ops().map(<[u8]>::to_vec).filter(|op| !before.contains(op)).collect();
    mesh.at_b.take_op(removal).unwrap();
    mesh.reopen_b().unwrap();
    for adoption in adoptions {
        mesh.at_b.take_op(adoption).unwrap();
    }
    assert_eq!(mesh.at_b.config.get(&mesh.at_b.log, "theme"), Some(b"from-c".to_vec()));
}

/// After a restart, b refuses a member's envelope it took before, replayed, and an older one of that member's.
#[test]
fn a_restarted_node_refuses_a_members_replayed_or_older_envelope() {
    let (mut mesh, _, _) = a_and_b("replayed");
    let b = mesh.at_b.identity();
    mesh.at_a.rotate(SECRET, b"fake-secret-1").unwrap();
    let older = mesh.at_a.outbox_for(&b, SECRET).unwrap();
    mesh.at_a.rotate(SECRET, b"fake-secret-2").unwrap();
    let newer = mesh.at_a.outbox_for(&b, SECRET).unwrap();
    mesh.at_b.take_envelope(&newer).unwrap();
    mesh.reopen_b().unwrap();
    assert_eq!(mesh.at_b.take_envelope(&newer), Err(zerod::mesh::log::Refused::Invalid(zerod::mesh::store::REPLAYED)));
    assert_eq!(mesh.at_b.take_envelope(&older), Err(zerod::mesh::log::Refused::Invalid(zerod::mesh::store::OLDER)));
}

/// As above, but a gets c's admission only from b's rounds: b sends it, as b's write and envelope name it, though no
/// log op does.
#[test]
fn a_late_op_a_members_write_names_is_sent_with_it() {
    let (mut mesh, late, removal) = a_and_b("late-sent");
    mesh.at_a.take_op(removal.clone()).unwrap();
    mesh.at_b.take_op(late).unwrap();
    mesh.at_b.write(Write::Set, "theme", b"from-b", NOW).unwrap();
    mesh.at_b.rotate(SECRET, b"fake-secret-b").unwrap();
    mesh.at_b.take_op(removal).unwrap();
    for message in mesh.at_b.round(&mesh.at_a.identity()) {
        mesh.at_a.hear(&message);
    }
    assert_eq!(mesh.at_a.config.get(&mesh.at_a.log, "theme"), Some(b"from-b".to_vec()));
    assert_eq!(mesh.at_a.store.get(SECRET).map(|v| v.value.clone()), Some(b"fake-secret-b".to_vec()));
}

/// c, removed, signs a config op over its own backdated admission: a, which knows the removal, doesn't bring the
/// admission in for it. It costs a no log op.
#[test]
fn a_removed_machines_op_brings_in_nothing() {
    let (mut mesh, late, removal) = a_and_b("removed-names");
    let c = keys_of(&mesh.seeds[2]);
    let mut at_c = crate::mesh_log::copy(&mesh.at_b.log);
    at_c.add(&late).unwrap();
    let named = zerod::mesh::config::Config::default().write(&c, &at_c, Write::Set, "theme", b"from-c", NOW).unwrap();
    mesh.at_a.take_op(removal).unwrap();
    mesh.at_a.take_op(late).unwrap();
    let held = mesh.at_a.log.count();
    mesh.at_a.take_op(named).unwrap();
    assert_eq!((mesh.at_a.log.count(), mesh.at_a.log.waiting()), (held, 1));
}
