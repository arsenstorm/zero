//! Signed config ops (mesh/config.rs): what a non-member, a removed machine or a backdated op tries, and that it
//! fails; last writer wins by HLC, sets by element; every arrival order ends the same.

use std::collections::BTreeSet;

use crate::mesh_log::{admission, copy, network};
use zerod::mesh::Machine;
use zerod::mesh::config::{Config, Write, is_config};
use zerod::mesh::log::{BAD_SIGNATURE, Log, NOT_A_MEMBER, Refused};
use zerod::mesh::sync::Pending;

const NOW: u64 = 1_800_000_000_000;

/// A write `by` a member, kept in `config` and given back to send.
fn set(config: &mut Config, by: &Machine, log: &Log, key: &str, value: &[u8], now: u64) -> Vec<u8> {
    config.write(by, log, Write::Set, key, value, now).unwrap()
}

#[test]
fn a_non_members_op_is_refused() {
    let (a, stranger) = (Machine::random(), Machine::random());
    let log = network(&[&a]);
    let op = Config::default().make(&stranger, &log, Write::Set, "theme", b"dark", NOW).unwrap();
    assert_eq!(Config::default().add(&log, &op), Err(Refused::Invalid(NOT_A_MEMBER)));
    // A member's op changed anywhere doesn't check.
    let good = set(&mut Config::default(), &a, &log, "theme", b"dark", NOW);
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert!(Config::default().add(&log, &bad).is_err(), "byte {at} changed and it was taken");
    }
    // One signed in another network names ops this log doesn't hold.
    let other = Machine::random();
    let elsewhere = set(&mut Config::default(), &other, &network(&[&other]), "theme", b"dark", NOW);
    assert_eq!(Config::default().add(&log, &elsewhere), Err(Refused::ParentsMissing));
}

#[test]
fn a_signature_over_another_body_is_refused() {
    let a = Machine::random();
    let log = network(&[&a]);
    let one = set(&mut Config::default(), &a, &log, "theme", b"dark", NOW);
    let two = set(&mut Config::default(), &a, &log, "theme", b"light", NOW);
    let spliced = [&two[..two.len() - 64], &one[one.len() - 64..]].concat();
    assert_eq!(Config::default().add(&log, &spliced), Err(Refused::Invalid(BAD_SIGNATURE)));
}

/// c is removed. Its op after the removal is refused; one backdated to before it (with a clock far ahead, to win) is
/// taken as checked but never counts; and neither do its earlier ones: a removed machine's writes all fall away.
#[test]
fn a_removed_machines_op_is_refused_and_its_backdated_op_never_wins() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let before = copy(&log);
    let mut at_a = Config::default();
    set(&mut at_a, &a, &log, "theme", b"light", NOW);
    let earlier = set(&mut Config::default(), &c, &log, "editor", b"vim", NOW);
    at_a.add(&log, &earlier).unwrap();
    assert_eq!(at_a.get(&log, "editor"), Some(b"vim".to_vec()));
    log.add(&log.remove(&a, &log.heads(), &c.public().signing).unwrap()).unwrap();
    let after = Config::default().make(&c, &log, Write::Set, "theme", b"dark", NOW).unwrap();
    assert_eq!(Config::default().add(&log, &after), Err(Refused::Invalid(NOT_A_MEMBER)));
    let backdated = Config::default().make(&c, &before, Write::Set, "theme", b"dark", NOW + 1_000_000_000).unwrap();
    at_a.add(&log, &backdated).unwrap();
    assert_eq!(at_a.get(&log, "theme"), Some(b"light".to_vec()));
    assert_eq!(at_a.get(&log, "editor"), None);
}

#[test]
fn the_last_writer_wins_by_its_clock_and_ties_go_by_signer() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let mut at_a = Config::default();
    let first = set(&mut at_a, &a, &log, "theme", b"light", NOW);
    let mut at_b = Config::default();
    at_b.add(&log, &first).unwrap();
    // b writes after seeing a's, its clock behind: its HLC still comes after.
    let second = set(&mut at_b, &b, &log, "theme", b"dark", NOW - 60_000);
    at_a.add(&log, &second).unwrap();
    assert_eq!((at_a.get(&log, "theme"), at_b.get(&log, "theme")), (Some(b"dark".to_vec()), Some(b"dark".to_vec())));
    // Two writes at one HLC: the higher signing key wins, on both.
    let (x, y) = (set(&mut Config::default(), &a, &log, "font", b"a", NOW), set(&mut Config::default(), &b, &log, "font", b"b", NOW));
    let winner = if a.public().signing > b.public().signing { b"a".to_vec() } else { b"b".to_vec() };
    for order in [[&x, &y], [&y, &x]] {
        let mut config = Config::default();
        order.iter().for_each(|op| config.add(&log, op).map(|_| ()).unwrap());
        assert_eq!(config.get(&log, "font"), Some(winner.clone()));
    }
}

fn orders(count: usize) -> Vec<Vec<usize>> {
    if count == 0 {
        return vec![vec![]];
    }
    orders(count - 1).into_iter().flat_map(|order| (0..count).map(move |at| [&order[..at], &[count - 1], &order[at..]].concat())).collect()
}

/// Writes to one key, a set's adds and removes at once, and a machine's op that names an admission the receiver
/// hasn't got (held until it comes): in every order of arrival, through Pending, every machine ends the same.
#[test]
fn every_machine_converges_in_every_arrival_order() {
    let (a, b, d) = (Machine::random(), Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let mut with_d = copy(&log);
    let admitted = admission(&with_d, &a, &with_d.heads(), &d);
    with_d.add(&admitted).unwrap();
    let ops = [
        set(&mut Config::default(), &a, &log, "theme", b"light", NOW),
        set(&mut Config::default(), &b, &log, "theme", b"dark", NOW + 5),
        Config::default().make(&a, &log, Write::Add, "folders", b"/work", NOW).unwrap(),
        Config::default().make(&b, &log, Write::Remove, "folders", b"/work", NOW).unwrap(),
        Config::default().make(&d, &with_d, Write::Add, "folders", b"/home", NOW + 1).unwrap(),
        admitted,
    ];
    let mut ends = BTreeSet::new();
    for order in orders(ops.len()) {
        let (mut at, mut config, mut pending) = (copy(&log), Config::default(), Pending::default());
        for &i in &order {
            pending.add(ops[i].clone(), |op| if is_config(op) { config.add(&at, op).map(|_| ()) } else { at.add(op).map(|_| ()) });
        }
        ends.insert((config.get(&at, "theme"), config.members(&at, "folders")));
    }
    assert_eq!(ends.len(), 1, "{ends:?}");
    let winner = if a.public().signing > b.public().signing { b"/work".to_vec() } else { vec![] };
    let (theme, folders) = ends.into_iter().next().unwrap();
    assert_eq!(theme, Some(b"dark".to_vec()));
    let expected: BTreeSet<Vec<u8>> = [b"/home".to_vec()].into_iter().chain((!winner.is_empty()).then_some(winner)).collect();
    assert_eq!(folders, expected);
}
