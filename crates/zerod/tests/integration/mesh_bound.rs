//! Item 23, step 1 (build-dev/mesh/membership-spec.md): a removal that counts for nothing (made after its author's
//! removal) isn't sent, unless an op sent or named follows it. `#[ignore]`d until the code lands, after audit 4.

use zerod::mesh::Machine;

use crate::mesh_log::{keys, network, of};

/// b, removed by a, removes c after its removal: the removal counts for nothing anywhere, so a doesn't send it. b's
/// removal of c made before it heard (concurrent with its removal) counts, and is sent.
#[test]
#[ignore = "item 23 step 1, after audit 4"]
fn a_removal_that_counts_for_nothing_is_not_sent() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let before = log.heads();
    log.add(&log.remove(&a, &before, &b.public().signing).unwrap()).unwrap();
    let late = log.remove(&b, &log.heads(), &c.public().signing).unwrap();
    let concurrent = log.remove(&b, &before, &a.public().signing).unwrap();
    log.add(&late).unwrap();
    assert!(!log.ops().any(|op| op == late.as_slice()), "the late removal is sent");
    log.add(&concurrent).unwrap();
    assert!(log.ops().any(|op| op == concurrent.as_slice()), "the concurrent removal isn't sent");
    assert_eq!(keys(&log), of(&[&c]));
}

/// The same late removal, named by something sent with the ops (a config op or an envelope): sent, so the receiver
/// can check what names it.
#[test]
#[ignore = "item 23 step 1, after audit 4"]
fn a_removal_that_counts_for_nothing_is_sent_when_named() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    log.add(&log.remove(&a, &log.heads(), &b.public().signing).unwrap()).unwrap();
    let late = log.remove(&b, &log.heads(), &c.public().signing).unwrap();
    let hash = log.add(&late).unwrap();
    assert!(log.ops_naming(&[hash]).any(|op| op == late.as_slice()));
}

/// x, brought in by removed c's backdated admission, removes c: a removal that counts (every removal does) though
/// x is no member and the removal no head. It is sent, so every machine holds it (agreement).
#[test]
fn a_never_members_removal_is_sent() {
    let (a, c, x) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &c]);
    let mut at_c = crate::mesh_log::copy(&at_a);
    at_a.add(&at_a.remove(&a, &at_a.heads(), &c.public().signing).unwrap()).unwrap();
    let brings_x = crate::mesh_log::admission(&at_c, &c, &at_c.heads(), &x);
    let x_in = at_c.add(&brings_x).unwrap();
    let removal = at_c.remove(&x, &[x_in], &c.public().signing).unwrap();
    at_a.add(&brings_x).unwrap();
    at_a.add(&removal).unwrap();
    assert!(at_a.ops().any(|op| op == removal.as_slice()), "x's removal isn't sent");
}
