//! Rotation on removal (mesh/store.rs): a removed machine held every secret (no levels), so each value it could have
//! is flagged stale until a new one, sealed to the members left, replaces it. Only fake secrets.

use std::collections::BTreeSet;

use crate::mesh_log::{copy, network, never_counted};
use zerod::mesh::log::Log;
use zerod::mesh::seal::seal;
use zerod::mesh::store::Store;
use zerod::mesh::{Identity, Machine};

const NAME: &str = "slack/T1";

fn remove(log: &mut Log, by: &Machine, whom: &Machine) -> Vec<u8> {
    let op = log.remove(by, &log.heads(), &whom.public().signing).unwrap();
    log.add(&op).unwrap();
    op
}

/// Every machine's store with generation 1, sealed by `from` while all were members.
fn stores(from: &Machine, log: &Log, machines: &[&Machine]) -> Vec<Store> {
    machines
        .iter()
        .map(|m| {
            let mut store = Store::default();
            store.take(m, log, &seal(from, log, &m.public(), NAME, 1, b"fake-1").unwrap()).unwrap();
            store
        })
        .collect()
}

#[test]
fn a_removal_flags_every_value_and_a_rotation_reaches_only_the_members_left() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let mut kept = stores(&a, &log, &[&a, &b, &c]);
    assert!(kept[0].stale(&log).is_empty());
    remove(&mut log, &a, &c);
    assert_eq!(kept[0].stale(&log), vec![NAME.to_string()]);
    let sent = kept[0].rotate(&a, &log, NAME, b"fake-2").unwrap();
    // One for b, none for c; a kept its own.
    assert_eq!(sent.iter().map(|(to, _)| *to).collect::<Vec<Identity>>(), vec![b.public()]);
    assert!(kept[0].stale(&log).is_empty());
    kept[1].take(&b, &log, &sent[0].1).unwrap();
    for store in &kept[..2] {
        assert_eq!(store.get(NAME).map(|v| (v.generation, v.value.clone())), Some((2, b"fake-2".to_vec())));
    }
    // c keeps only what it had; nothing new was sealed to it.
    assert_eq!(kept[2].get(NAME).map(|v| v.generation), Some(1));
    // Nor does b's open for c.
    assert!(kept[2].take(&c, &log, &sent[0].1).is_err());
}

/// b rotates after c's removal while a, not yet hearing it, removes d and rotates too: b's value went to d. Each
/// rotates what it still sees stale, the envelopes cross, and both end with one value, sealed to neither c nor d
/// after either knew of their removal.
#[test]
fn a_rotation_racing_a_second_removal_converges() {
    let (a, b, c, d) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c, &d]);
    let mut kept = stores(&a, &at_a, &[&a, &b]);
    let first = remove(&mut at_a, &a, &c);
    let mut at_b = copy(&at_a);
    let second = remove(&mut at_a, &a, &d);
    let (mut at_a_kept, mut at_b_kept) = (kept.remove(0), kept.remove(0));
    let mut to_a = at_b_kept.rotate(&b, &at_b, NAME, b"fake-from-b").unwrap();
    let mut to_b = at_a_kept.rotate(&a, &at_a, NAME, b"fake-from-a").unwrap();
    let mut sent_to = BTreeSet::new();
    let mut round = 0;
    loop {
        sent_to.extend(to_a.iter().chain(&to_b).map(|(to, _)| to.signing));
        // b hears of d's removal; each takes what came for it.
        if at_b.add(&second).is_err() || at_b.add(&first).is_err() {
            unreachable!()
        }
        for (to, envelope) in to_b.drain(..).chain(to_a.drain(..)) {
            let (store, me, log) = if to == a.public() { (&mut at_a_kept, &a, &at_a) } else { (&mut at_b_kept, &b, &at_b) };
            let _ = store.take(me, log, &envelope);
        }
        let (a_stale, b_stale) = (!at_a_kept.stale(&at_a).is_empty(), !at_b_kept.stale(&at_b).is_empty());
        if !a_stale && !b_stale {
            break;
        }
        round += 1;
        assert!(round < 5, "never settles");
        if a_stale {
            to_b = at_a_kept.rotate(&a, &at_a, NAME, &[b"fake-a-".as_slice(), &[round]].concat()).unwrap();
        }
        if b_stale {
            to_a = at_b_kept.rotate(&b, &at_b, NAME, &[b"fake-b-".as_slice(), &[round]].concat()).unwrap();
        }
    }
    let (on_a, on_b) = (at_a_kept.get(NAME).unwrap(), at_b_kept.get(NAME).unwrap());
    assert_eq!((on_a.generation, &on_a.value), (on_b.generation, &on_b.value));
    assert!(!sent_to.contains(&c.public().signing));
    // d got b's first rotation, sent before b knew; the value both end with is a later one.
    assert!(on_a.generation > 2 || on_a.value == b"fake-from-a");
}

/// d joins after the value's first generation and is given it; its removal flags the value too, though the value was
/// sealed before d was a member.
#[test]
fn a_member_admitted_after_a_value_and_removed_flags_it() {
    let (a, b, d) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b]);
    let mut at_a = Store::default();
    at_a.take(&a, &log, &seal(&b, &log, &a.public(), NAME, 1, b"fake-1").unwrap()).unwrap();
    let admission = crate::mesh_log::admission(&log, &a, &log.heads(), &d);
    log.add(&admission).unwrap();
    assert!(at_a.stale(&log).is_empty());
    remove(&mut log, &b, &d);
    assert_eq!(at_a.stale(&log), vec![NAME.to_string()]);
}

/// d, not yet hearing of c's removal, seals a its own rotation at generation 9: it reached c, so a's rotation after
/// the removal (generation 2) wins over it, whichever comes first.
#[test]
fn an_envelope_from_before_a_removal_loses_to_one_after_it_whatever_its_generation() {
    let (a, b, c, d) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c, &d]);
    let before = copy(&log);
    let mut kept = stores(&a, &log, &[&a]).remove(0);
    let from_d = seal(&d, &before, &a.public(), NAME, 9, b"fake-from-d").unwrap();
    remove(&mut log, &a, &c);
    kept.rotate(&a, &log, NAME, b"fake-2").unwrap();
    assert!(kept.take(&a, &log, &from_d).is_err());
    assert_eq!(kept.get(NAME).map(|v| v.value.clone()), Some(b"fake-2".to_vec()));
    assert!(kept.stale(&log).is_empty());
}

/// b keeps c's value at the last generation there is, then hears of c's removal: its own rotation still goes, the
/// removal making it the newer.
#[test]
fn a_rotation_past_the_last_generation_after_a_removal_goes() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let mut at_b = Store::default();
    at_b.take(&b, &log, &seal(&c, &log, &b.public(), NAME, u64::MAX, b"fake-from-c").unwrap()).unwrap();
    remove(&mut log, &a, &c);
    assert!(at_b.rotate(&b, &log, NAME, b"fake-from-b").is_ok());
    assert_eq!(at_b.get(NAME).map(|v| v.value.clone()), Some(b"fake-from-b".to_vec()));
    assert!(at_b.stale(&log).is_empty());
}

/// a removes c while c removes a: both are removed ("both removed"), and each removal is late to the other. b holds
/// both and a value c sealed it at the last generation: b can still make ops, and its rotation replaces c's value.
#[test]
fn after_two_machines_remove_each_other_a_rotation_still_replaces_the_value() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_b = network(&[&a, &b, &c]);
    let before = at_b.heads();
    let mut kept = Store::default();
    kept.take(&b, &at_b, &seal(&c, &at_b, &b.public(), NAME, u64::MAX, b"fake-from-c").unwrap()).unwrap();
    for (by, whom) in [(&a, &c), (&c, &a)] {
        at_b.add(&at_b.remove(by, &before, &whom.public().signing).unwrap()).unwrap();
    }
    assert!(!at_b.heads().is_empty(), "b has no heads to make an op over");
    assert_eq!(kept.stale(&at_b), vec![NAME.to_string()]);
    let sent = kept.rotate(&b, &at_b, NAME, b"fake-2");
    assert_eq!(sent.map(|s| s.len()), Ok(0), "b's rotation is refused");
    assert_eq!(kept.get(NAME).map(|v| v.value.clone()), Some(b"fake-2".to_vec()));
    assert!(kept.stale(&at_b).is_empty());
}

/// a removes c while c, not yet knowing, removes d: d is removed too, by a removal no member's op can follow (it's
/// late: c's own removal doesn't follow it). A value from before stays stale; a's rotation, sealed to b alone, isn't.
#[test]
fn after_a_late_removal_of_a_member_a_rotation_isnt_stale() {
    let (a, b, c, d) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c, &d]);
    let mut kept = stores(&a, &at_a, &[&a]).remove(0);
    let before = at_a.heads();
    for (by, whom) in [(&a, &c), (&c, &d)] {
        at_a.add(&at_a.remove(by, &before, &whom.public().signing).unwrap()).unwrap();
    }
    assert_eq!(kept.stale(&at_a), vec![NAME.to_string()]);
    let sent = kept.rotate(&a, &at_a, NAME, b"fake-2").unwrap();
    assert_eq!(sent.iter().map(|(to, _)| *to).collect::<Vec<Identity>>(), vec![b.public()]);
    assert!(kept.stale(&at_a).is_empty(), "a's rotation after both removals is stale");
}

/// A value sealed after x1's removal of a, which doesn't count (x1 never was a member): it names that removal, but
/// that is no removal of a. When c removes a for real, the value is stale.
#[test]
fn a_value_sealed_after_a_removal_that_doesnt_count_is_stale_after_one_that_does() {
    let (a, c, _, mut lagging, _, _) = never_counted(&[]);
    let kept = stores(&c, &lagging, &[&c]).remove(0);
    assert!(kept.stale(&lagging).is_empty());
    remove(&mut lagging, &c, &a);
    assert_eq!(kept.stale(&lagging), vec![NAME.to_string()]);
}

/// m, removed by c, removes a before it hears: a late removal, which counts. a was removed already by x1's, which
/// doesn't: m's removal goes in (it isn't the same effect), and a value sealed after it names it, so isn't stale.
#[test]
fn a_late_removal_of_a_machine_removed_only_by_one_that_doesnt_count_goes_in() {
    let m = Machine::random();
    let (_, c, _, mut lagging, _, _) = never_counted(&[&m]);
    let before = lagging.heads();
    let a = lagging.members().into_iter().find(|i| i.signing != c.public().signing && i.signing != m.public().signing).unwrap();
    lagging.add(&lagging.remove(&c, &before, &m.public().signing).unwrap()).unwrap();
    lagging.add(&lagging.remove(&m, &before, &a.signing).unwrap()).unwrap();
    assert_eq!(lagging.members().into_iter().map(|i| i.signing).collect::<BTreeSet<_>>(), BTreeSet::from([c.public().signing]));
    let kept = stores(&c, &lagging, &[&c]).remove(0);
    assert!(kept.stale(&lagging).is_empty());
}
