//! Three machines over in-memory mesh links (mesh/link.rs), every byte through a middleman that keeps it and may
//! drop, change, repeat or reorder frames; partitions are links never made. Each exchange sends the whole log
//! backwards and twice, so every op comes before its parents and again (mesh/sync.rs holds it until they come).
//! Membership converges; the middleman learns no op and no secret.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;

use crate::mesh_link::pipe;
use crate::mesh_log::{admit, copy, keys, network, of};
use zerod::mesh::config::{Config, Write, is_config};
use zerod::mesh::link::{Frames, Link, NotLinked, answer, dial};
use zerod::mesh::log::Log;
use zerod::mesh::seal::{open, seal};
use zerod::mesh::sync::Pending;
use zerod::mesh::{Identity, Machine};

const SECRET: &[u8] = b"fake-token-not-a-real-one";

struct Node {
    machine: Machine,
    log: Log,
    config: Config,
    members: watch::Sender<BTreeSet<Identity>>,
    pending: Pending,
}

impl Node {
    fn new(machine: Machine, log: Log) -> Node {
        let members = watch::Sender::new(log.members());
        Node { machine, log, config: Config::default(), members, pending: Pending::default() }
    }

    fn take(&mut self, op: Vec<u8>) {
        let (log, config) = (&mut self.log, &mut self.config);
        self.pending.add(op, |op| if is_config(op) { config.add(log, op).map(|_| ()) } else { log.add(op).map(|_| ()) });
        self.members.send_replace(self.log.members());
    }

    fn admit(&mut self, joining: &Machine) {
        admit(&mut self.log, &self.machine, joining);
        self.members.send_replace(self.log.members());
    }

    fn remove(&mut self, whom: &Machine) {
        let op = self.log.remove(&self.machine, &self.log.heads(), &whom.public().signing).unwrap();
        self.take(op);
    }

    fn ops(&self) -> BTreeSet<Vec<u8>> {
        self.log.ops().map(<[u8]>::to_vec).collect()
    }
}

/// Every frame the middleman carried, both ways.
type Wire = Arc<Mutex<Vec<Vec<u8>>>>;

/// The dialer's frames and the answerer's, through a middle that keeps each and passes on what `change` makes of
/// it: none (dropped), one, or more (repeated, or one held back and passed after the next).
fn through(mut change: impl FnMut(usize, Vec<u8>) -> Vec<Vec<u8>> + Send + 'static) -> (Frames, Frames, Wire) {
    let ((dialing, (to_dialer, mut from_dialer)), ((to_answerer, mut from_answerer), answering)) = (pipe(), pipe());
    let wire: Wire = Arc::default();
    let kept = wire.clone();
    tokio::spawn(async move {
        let mut count = 0;
        loop {
            let (from_dialer, frame) = tokio::select! {
                frame = from_dialer.recv() => (true, frame),
                frame = from_answerer.recv() => (false, frame),
            };
            let Some(frame) = frame else { break };
            kept.lock().unwrap().push(frame.clone());
            let to = if from_dialer { &to_answerer } else { &to_dialer };
            for frame in change(count, frame) {
                if to.send(frame).await.is_err() {
                    return;
                }
            }
            count += 1;
        }
    });
    (dialing, answering, wire)
}

fn clean() -> impl FnMut(usize, Vec<u8>) -> Vec<Vec<u8>> + Send + 'static {
    |_, frame| vec![frame]
}

/// Sends `messages`, then an empty one; hears the other side's until its empty one, the link closes, or nothing comes
/// for a while (a frame the middleman dropped).
async fn swap(link: &mut Link, messages: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    for message in messages.into_iter().chain([vec![]]) {
        if !link.send(&message).await {
            break;
        }
    }
    let mut heard = vec![];
    while let Ok(Some(message)) = tokio::time::timeout(Duration::from_secs(60), link.recv()).await {
        if message.is_empty() {
            break;
        }
        heard.push(message)
    }
    heard
}

/// The config's ops, then the log's backwards, all twice: every op before the log ops it names, and again.
fn scrambled(node: &Node) -> Vec<Vec<u8>> {
    let mut ops: Vec<Vec<u8>> = node.log.ops().chain(node.config.ops()).map(<[u8]>::to_vec).collect();
    ops.reverse();
    [ops.clone(), ops].concat()
}

/// `x` dials `y` through a middleman doing `change`; each sends the other its log, scrambled. A removed dialer is told
/// so and takes it.
async fn exchange(x: &mut Node, y: &mut Node, change: impl FnMut(usize, Vec<u8>) -> Vec<Vec<u8>> + Send + 'static) -> Wire {
    let (dialing, answering, wire) = through(change);
    let (dialed, answered) = tokio::join!(
        dial(&x.machine.noise, x.members.subscribe(), dialing),
        answer(&y.machine.noise, y.members.subscribe(), |key| y.log.removal(key), answering)
    );
    match (dialed, answered) {
        (Ok(mut x_side), Ok(mut y_side)) => {
            let (to_y, to_x) = (scrambled(x), scrambled(y));
            let (heard_by_x, heard_by_y) = tokio::join!(swap(&mut x_side, to_y), swap(&mut y_side, to_x));
            heard_by_x.into_iter().for_each(|op| x.take(op));
            heard_by_y.into_iter().for_each(|op| y.take(op));
        }
        (Err(NotLinked::Removed(path)), _) => path.into_iter().for_each(|op| x.take(op)),
        _ => {}
    }
    wire
}

fn three() -> (Node, Node, Node) {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let log = network(&[&a, &b, &c]);
    let (at_b, at_c) = (copy(&log), copy(&log));
    (Node::new(a, log), Node::new(b, at_b), Node::new(c, at_c))
}

/// Every pair, both ways, until nothing changes.
async fn heal(a: &mut Node, b: &mut Node, c: &mut Node) {
    for _ in 0..3 {
        exchange(a, b, clean()).await;
        exchange(b, c, clean()).await;
        exchange(c, a, clean()).await;
    }
}

/// Three new ops in a chain, sent newest first (and again) in one exchange: each is held until its parent comes, and
/// all go in.
#[tokio::test(start_paused = true)]
async fn ops_before_their_parents_are_held_until_they_come() {
    let (mut a, mut b, _) = three();
    for _ in 0..3 {
        a.admit(&Machine::random());
    }
    exchange(&mut a, &mut b, clean()).await;
    assert_eq!(b.ops(), a.ops());
}

#[tokio::test(start_paused = true)]
async fn membership_converges_after_a_partition() {
    let (mut a, mut b, mut c) = three();
    let (d, e, f) = (Machine::random(), Machine::random(), Machine::random());
    // c is cut off: a admits d and b admits e, each seeing only the other; c admits f alone.
    a.admit(&d);
    exchange(&mut a, &mut b, clean()).await;
    b.admit(&e);
    exchange(&mut b, &mut a, clean()).await;
    c.admit(&f);
    assert_eq!(keys(&a.log), of(&[&a.machine, &b.machine, &c.machine, &d, &e]));
    assert_eq!(a.ops(), b.ops());
    heal(&mut a, &mut b, &mut c).await;
    let everyone = of(&[&a.machine, &b.machine, &c.machine, &d, &e, &f]);
    for node in [&a, &b, &c] {
        assert_eq!(keys(&node.log), everyone);
        assert_eq!(node.ops(), a.ops());
    }
}

/// a removes c while c is away, and c admits g meanwhile: after the partition every member has c out, and g never
/// in; c hears its removal and links no more.
#[tokio::test(start_paused = true)]
async fn a_removal_in_a_partition_converges_and_reaches_the_removed() {
    let (mut a, mut b, mut c) = three();
    let g = Machine::random();
    a.remove(&c.machine);
    c.admit(&g);
    heal(&mut a, &mut b, &mut c).await;
    for node in [&a, &b] {
        assert_eq!(keys(&node.log), of(&[&a.machine, &b.machine]));
    }
    assert_eq!(a.ops(), b.ops());
    assert!(!keys(&c.log).contains(&c.machine.public().signing));
    // c's admission of g after its removal never reached a or b, nor does c send it on once it knows.
    assert!(c.ops().is_subset(&a.ops()));
    let before = a.ops();
    exchange(&mut c, &mut a, clean()).await;
    exchange(&mut b, &mut c, clean()).await;
    assert_eq!(a.ops(), before);
}

/// What the middleman makes of one frame.
type Fault = fn(Vec<u8>) -> Vec<Vec<u8>>;

/// The middleman drops, changes, repeats or reorders one frame, at each point of an exchange: the link fails there,
/// nothing it made gets in, and one clean exchange afterwards converges.
#[tokio::test(start_paused = true)]
async fn a_middleman_faulting_frames_gets_nothing_in() {
    let faults: [Fault; 3] = [
        |_| vec![],
        |mut frame| {
            *frame.last_mut().unwrap() ^= 1;
            vec![frame]
        },
        |frame| vec![frame.clone(), frame],
    ];
    for at in 0..24 {
        for (kind, fault) in faults.iter().enumerate() {
            let (mut a, mut b, _) = three();
            let d = Machine::random();
            a.admit(&d);
            let honest: BTreeSet<Vec<u8>> = a.ops().union(&b.ops()).cloned().collect();
            let fault = *fault;
            exchange(&mut a, &mut b, move |count, frame| if count == at { fault(frame) } else { vec![frame] }).await;
            for node in [&a, &b] {
                assert!(node.ops().is_subset(&honest), "fault {kind} at frame {at} got an op in");
            }
            exchange(&mut a, &mut b, clean()).await;
            assert_eq!((a.ops(), b.ops()), (honest.clone(), honest.clone()), "fault {kind} at frame {at}");
        }
        // Two frames swapped.
        let (mut a, mut b, _) = three();
        a.admit(&Machine::random());
        let honest = a.ops();
        let mut held = None;
        exchange(&mut a, &mut b, move |count, frame| match count {
            c if c == at => {
                held = Some(frame);
                vec![]
            }
            c if c == at + 1 => [Some(frame), held.take()].into_iter().flatten().collect(),
            _ => vec![frame],
        })
        .await;
        assert!(b.ops().is_subset(&honest), "a swap at frame {at} got an op in");
        exchange(&mut a, &mut b, clean()).await;
        assert_eq!(b.ops(), honest, "a swap at frame {at}");
    }
}

/// Every frame the middleman carried, in an exchange that moves ops and a sealed secret: no op's bytes (16 at a time)
/// and none of the secret's or its envelope's.
#[tokio::test(start_paused = true)]
async fn the_middlemans_bytes_hold_no_op_and_no_secret() {
    let (mut a, b, c) = three();
    a.admit(&Machine::random());
    a.remove(&c.machine);
    let envelope = seal(&a.machine, &a.log, &b.machine.public(), "slack/T1", 1, SECRET).unwrap();
    let (dialing, answering, wire) = through(|_, frame| vec![frame]);
    let (dialed, answered) = tokio::join!(
        dial(&a.machine.noise, a.members.subscribe(), dialing),
        answer(&b.machine.noise, b.members.subscribe(), |_| None, answering)
    );
    let (mut a_side, mut b_side) = (dialed.unwrap(), answered.unwrap());
    let to_b = [scrambled(&a), vec![envelope.clone()]].concat();
    let (_, heard) = tokio::join!(swap(&mut a_side, to_b), swap(&mut b_side, vec![]));
    let opened = heard.iter().find_map(|message| open(&b.machine, &a.log, message).ok()).unwrap();
    assert_eq!(opened.value, SECRET);
    let carried = wire.lock().unwrap().concat();
    assert!(!carried.windows(SECRET.len()).any(|w| w == SECRET));
    for bytes in a.log.ops().chain([envelope.as_slice()]) {
        assert!(bytes.windows(16).all(|piece| !carried.windows(16).any(|w| w == piece)));
    }
}

/// The harder order: b meets c first and takes c's admission of g before it hears of c's removal. Every member still
/// ends with c out and g never in, the same ops on each.
#[tokio::test(start_paused = true)]
async fn a_removal_converges_when_the_removed_machines_op_arrives_first() {
    let (mut a, mut b, mut c) = three();
    let g = Machine::random();
    a.remove(&c.machine);
    c.admit(&g);
    exchange(&mut b, &mut c, clean()).await;
    assert!(keys(&b.log).contains(&g.public().signing));
    exchange(&mut a, &mut b, clean()).await;
    for node in [&a, &b] {
        assert_eq!(keys(&node.log), of(&[&a.machine, &b.machine]));
    }
    assert_eq!(a.ops(), b.ops());
}

/// Config written on each side of a partition reaches every member, the same on each, through the middleman; its
/// bytes hold no value written and no config op.
#[tokio::test(start_paused = true)]
async fn config_converges_and_the_middleman_sees_no_value() {
    let (mut a, mut b, mut c) = three();
    let now = 1_800_000_000_000;
    let mut written = vec![];
    for (node, value) in [(&mut a, b"fake-value-from-a"), (&mut b, b"fake-value-from-b")] {
        let op = node.config.write(&node.machine, &node.log, Write::Set, "theme", value, now).unwrap();
        written.push((op, value.to_vec()));
    }
    let op = c.config.write(&c.machine, &c.log, Write::Add, "folders", b"fake-folder-from-c", now).unwrap();
    written.push((op, b"fake-folder-from-c".to_vec()));
    let mut wires = vec![];
    for _ in 0..2 {
        wires.push(exchange(&mut a, &mut b, clean()).await);
        wires.push(exchange(&mut b, &mut c, clean()).await);
        wires.push(exchange(&mut c, &mut a, clean()).await);
    }
    let ends: BTreeSet<_> = [&a, &b, &c].iter().map(|n| (n.config.get(&n.log, "theme"), n.config.members(&n.log, "folders"))).collect();
    assert_eq!(ends.len(), 1, "{ends:?}");
    let carried: Vec<u8> = wires.iter().flat_map(|w| w.lock().unwrap().concat()).collect();
    for (op, value) in &written {
        assert!(!carried.windows(value.len()).any(|w| w == value.as_slice()));
        assert!(op.windows(16).all(|piece| !carried.windows(16).any(|w| w == piece)));
    }
}
