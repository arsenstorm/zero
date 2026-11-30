//! Signed config ops (mesh/config.rs): what a non-member, a removed machine or a backdated op tries, and that it
//! fails; last writer wins by HLC, sets by element; every arrival order ends the same.

use std::collections::BTreeSet;

use sha2::Digest;

use crate::mesh_log::{admission, copy, network};
use zerod::mesh::Machine;
use zerod::mesh::config::{Config, NOT_ITS_MACHINE, Write, is_config, machine_key};
use zerod::mesh::log::{BAD_SIGNATURE, Log, NOT_A_MEMBER, Refused};
use zerod::mesh::sync::{MOST_HELD_BYTES, Pending};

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

/// `by` removes `whom` from `log`, adopting in `config` what would stop counting: the removal, then the adoptions.
fn remove(log: &mut Log, config: &mut Config, by: &Machine, whom: &Machine, now: u64) -> Vec<Vec<u8>> {
    let removal = log.remove(by, &log.heads(), &whom.public().signing).unwrap();
    log.add(&removal).unwrap();
    [vec![removal], config.adopt(by, log, &whom.public().signing, now).unwrap()].concat()
}

/// c is removed. Its op after the removal, and one backdated to before it with a clock far ahead to win, are taken as
/// checked but never count: the remover never saw them, so never adopted them. What c set before is kept.
#[test]
fn a_removed_machines_later_and_backdated_ops_never_win() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let before = copy(&log);
    let mut at_a = Config::default();
    set(&mut at_a, &a, &log, "theme", b"light", NOW);
    let earlier = set(&mut Config::default(), &c, &log, "editor", b"vim", NOW);
    at_a.add(&log, &earlier).unwrap();
    remove(&mut log, &mut at_a, &a, &c, NOW + 10);
    let after = Config::default().make(&c, &log, Write::Set, "theme", b"dark", NOW).unwrap();
    at_a.add(&log, &after).unwrap();
    let backdated = Config::default().make(&c, &before, Write::Set, "theme", b"dark", NOW + 1_000_000_000).unwrap();
    at_a.add(&log, &backdated).unwrap();
    assert_eq!(at_a.get(&log, "theme"), Some(b"light".to_vec()));
    assert_eq!(at_a.get(&log, "editor"), Some(b"vim".to_vec()));
}

/// What c set and still wins (a value, a set's element) wins on every machine after a removes it, whichever order
/// the removal, the adoptions and c's own ops reach them. b's write after c's, that a hadn't seen, still wins over c's
/// even though a's adoption came later: an adoption ranks as the op it adopts, not by its own clock.
#[test]
fn after_a_removal_the_removed_machines_winning_values_still_win_everywhere() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let start = copy(&log);
    let mut at_a = Config::default();
    let mut ops = vec![set(&mut at_a, &a, &log, "theme", b"light", NOW), set(&mut at_a, &a, &log, "font", b"mono", NOW)];
    for op in [
        set(&mut Config::default(), &c, &log, "theme", b"dark", NOW + 5),
        set(&mut Config::default(), &c, &log, "font", b"sans", NOW + 5),
        Config::default().make(&c, &log, Write::Add, "folders", b"/c", NOW + 5).unwrap(),
    ] {
        at_a.add(&log, &op).unwrap();
        ops.push(op);
    }
    let unseen = set(&mut Config::default(), &b, &log, "font", b"serif", NOW + 7);
    ops.extend(remove(&mut log, &mut at_a, &a, &c, NOW + 10));
    ops.push(unseen);
    for order in [ops.clone(), ops.iter().rev().cloned().collect()] {
        let (mut at, mut config, mut pending) = (copy(&start), Config::default(), Pending::default());
        for op in order {
            pending.add(op, |op| if is_config(op) { config.add(&at, op).map(|_| ()) } else { at.add(op).map(|_| ()) });
        }
        assert_eq!(config.get(&at, "theme"), Some(b"dark".to_vec()));
        assert_eq!(config.members(&at, "folders"), BTreeSet::from([b"/c".to_vec()]));
        assert_eq!(config.get(&at, "font"), Some(b"serif".to_vec()));
    }
}

/// a and b remove c at once, each adopting what c set: on both, every op taken, the same values win, and nothing
/// conflicts.
#[test]
fn two_members_removing_the_same_machine_at_once_adopt_the_same_values() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let log = network(&[&a, &b, &c]);
    let set_by_c = [
        set(&mut Config::default(), &c, &log, "theme", b"dark", NOW),
        Config::default().make(&c, &log, Write::Add, "folders", b"/c", NOW).unwrap(),
    ];
    let (mut at_a, mut at_b) = (copy(&log), copy(&log));
    let (mut config_a, mut config_b) = (Config::default(), Config::default());
    for op in &set_by_c {
        config_a.add(&log, op).unwrap();
        config_b.add(&log, op).unwrap();
    }
    let by_a = remove(&mut at_a, &mut config_a, &a, &c, NOW + 10);
    let by_b = remove(&mut at_b, &mut config_b, &b, &c, NOW + 10);
    assert_eq!((by_a.len(), by_b.len()), (3, 3));
    for (log, config, theirs) in [(&mut at_a, &mut config_a, &by_b), (&mut at_b, &mut config_b, &by_a)] {
        let mut pending = Pending::default();
        for op in theirs {
            pending.add(op.clone(), |op| if is_config(op) { config.add(log, op).map(|_| ()) } else { log.add(op).map(|_| ()) });
        }
        assert_eq!(config.get(log, "theme"), Some(b"dark".to_vec()));
        assert_eq!(config.members(log, "folders"), BTreeSet::from([b"/c".to_vec()]));
    }
    assert_eq!(config_a.ops().collect::<BTreeSet<_>>(), config_b.ops().collect::<BTreeSet<_>>());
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

/// An adoption counts only while its adopter is a member. c adopting its own op keeps nothing after its removal; a
/// adopts c's value as it removes c, then b removes a: without b adopting in turn it falls away, with it, it stays.
#[test]
fn an_adoption_counts_only_while_its_adopter_is_a_member() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let mut config = Config::default();
    set(&mut config, &b, &log, "theme", b"light", NOW);
    let dark = set(&mut config, &c, &log, "theme", b"dark", NOW + 5);
    let hash: [u8; 32] = sha2::Sha256::digest(&dark).into();
    config.write(&c, &log, Write::Adopt, "theme", &hash, NOW + 6).unwrap();
    let mut alone = Config::default();
    config.ops().for_each(|op| alone.add(&log, op).map(|_| ()).unwrap());
    let removal = log.remove(&b, &log.heads(), &c.public().signing).unwrap();
    log.add(&removal).unwrap();
    assert_eq!(alone.get(&log, "theme"), Some(b"light".to_vec()));
    // a removes c, adopting; then b removes a.
    config.adopt(&a, &log, &c.public().signing, NOW + 10).unwrap();
    assert_eq!(config.get(&log, "theme"), Some(b"dark".to_vec()));
    let mut without = Config::default();
    config.ops().for_each(|op| without.add(&log, op).map(|_| ()).unwrap());
    log.add(&log.remove(&b, &log.heads(), &a.public().signing).unwrap()).unwrap();
    assert_eq!(without.get(&log, "theme"), Some(b"light".to_vec()));
    config.adopt(&b, &log, &a.public().signing, NOW + 20).unwrap();
    assert_eq!(config.get(&log, "theme"), Some(b"dark".to_vec()));
}

/// m holds c's removal, then c's winning op comes before a's adoption of it: it waits, neither counted nor sent on,
/// and the adoption brings it in.
#[test]
fn an_adopted_op_that_comes_before_its_adoption_waits_for_it() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let mut at_a = Config::default();
    let theirs = set(&mut Config::default(), &c, &log, "theme", b"dark", NOW);
    at_a.add(&log, &theirs).unwrap();
    let sent = remove(&mut log, &mut at_a, &a, &c, NOW + 10);
    let mut at_m = Config::default();
    at_m.add(&log, &theirs).unwrap();
    assert_eq!((at_m.get(&log, "theme"), at_m.ops().count()), (None, 0));
    for op in &sent[1..] {
        at_m.add(&log, op).unwrap();
    }
    assert_eq!(at_m.get(&log, "theme"), Some(b"dark".to_vec()));
    assert_eq!(at_m.ops().count(), 2);
}

/// The wall clock an op says, as config.rs writes it: after the kind, the count and parents, and the signer.
fn wall(op: &[u8]) -> u64 {
    let parents = u16::from_be_bytes([op[2], op[3]]) as usize;
    u64::from_be_bytes(op[36 + 32 * parents..44 + 32 * parents].try_into().unwrap())
}

/// A member's clock a few seconds ahead moves a's, so a's next write comes after it; one an hour ahead doesn't.
#[test]
fn only_an_op_within_the_skew_moves_the_clock() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let mut at_a = Config::default();
    at_a.add(&log, &set(&mut Config::default(), &b, &log, "x", b"1", NOW + 5_000)).unwrap();
    assert_eq!(wall(&set(&mut at_a, &a, &log, "y", b"1", NOW)), NOW + 5_000);
    at_a.add(&log, &set(&mut Config::default(), &b, &log, "x", b"2", NOW + 3_600_000)).unwrap();
    assert_eq!(wall(&set(&mut at_a, &a, &log, "y", b"2", NOW + 6_000)), NOW + 6_000);
}

/// A member's op at the last count in a millisecond, a second ahead: a's next write goes to the millisecond after,
/// never past the count (no overflow).
#[test]
fn a_write_after_the_last_count_goes_to_the_next_millisecond() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let mut at_a = Config::default();
    at_a.add(&log, &crate::mesh_audit::config_op(&b, &log, &log.heads(), NOW + 1_000, u32::MAX, "x", b"1")).unwrap();
    let written = set(&mut at_a, &a, &log, "x", b"2", NOW);
    assert_eq!(wall(&written), NOW + 1_001);
    assert_eq!(at_a.get(&log, "x"), Some(b"2".to_vec()));
}

/// Ops held for their log ops cost at most MOST_HELD_BYTES (audit 3, A3-4): past it the oldest go (the sender sends
/// them again each round). Each held op is offered again as the next comes; counting the offers counts what's held.
#[test]
fn ops_held_for_their_log_ops_cost_at_most_a_budget() {
    let mut pending = Pending::default();
    for n in 0..8 {
        pending.add(vec![n; MOST_HELD_BYTES / 4], |_| Err(Refused::ParentsMissing));
    }
    let (mut held, mut kinds) = (0, BTreeSet::new());
    pending.add(vec![], |held_op| {
        held += held_op.len();
        kinds.extend(held_op.first().copied());
        Err(Refused::ParentsMissing)
    });
    assert!(held <= MOST_HELD_BYTES, "{held} bytes held");
    assert_eq!(kinds, (4..8).collect(), "the oldest weren't the ones to go");
}

/// c removed; ops c made before it, `count` of them with `size`-byte values, all waiting at a (none adopted yet). Then
/// which of the first and the last an adoption by b still finds waiting.
fn adopted_of_waiting(count: usize, size: usize) -> (bool, bool) {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let before = log.heads();
    log.add(&log.remove(&a, &before, &c.public().signing).unwrap()).unwrap();
    let mut at_a = Config::default();
    let ops: Vec<Vec<u8>> =
        (0..count).map(|n| crate::mesh_audit::config_op(&c, &log, &before, 1_800_000_000_000, n as u32, "theme", &vec![7; size])).collect();
    for op in &ops {
        at_a.add(&log, op).unwrap();
    }
    let mut adopting = Config::default();
    let mut found = |op: &Vec<u8>| {
        let hash: [u8; 32] = sha2::Sha256::digest(op).into();
        at_a.add(&log, &adopting.write(&b, &log, Write::Adopt, "theme", &hash, 1_800_000_000_000).unwrap()).unwrap();
        at_a.ops().any(|kept| kept == op.as_slice())
    };
    (found(&ops[0]), found(&ops[count - 1]))
}

/// Past the count or the bytes ops may wait for an adoption (audit 3, A3-4), the oldest go, not the newest.
#[test]
fn waiting_config_ops_past_the_count_or_the_bytes_drop_the_oldest() {
    assert_eq!(adopted_of_waiting(1030, 1), (false, true));
    assert_eq!(adopted_of_waiting(80, 16 << 10), (false, true));
}

/// A key under `machine/<k>/` is that machine's to write (its name, where it's reached, whether it runs agents): an
/// op there by any other member is refused. An adoption of its op by its remover still counts, as for any key.
#[test]
fn a_machines_own_keys_are_its_alone() {
    let (a, b) = (Machine::random(), Machine::random());
    let mut log = network(&[&a, &b]);
    let (a_reach, b_reach) = (machine_key(&a.public().signing, "reach"), machine_key(&b.public().signing, "reach"));
    let forged = Config::default().make(&a, &log, Write::Set, &b_reach, b"a's relay", NOW).unwrap();
    assert_eq!(Config::default().add(&log, &forged), Err(Refused::Invalid(NOT_ITS_MACHINE)));
    let added = Config::default().make(&a, &log, Write::Add, &b_reach, b"a's relay", NOW).unwrap();
    assert_eq!(Config::default().add(&log, &added), Err(Refused::Invalid(NOT_ITS_MACHINE)), "nor an element");
    let unnamed = Config::default().make(&a, &log, Write::Set, "machine/nobody/reach", b"x", NOW).unwrap();
    assert_eq!(Config::default().add(&log, &unnamed), Err(Refused::Invalid(NOT_ITS_MACHINE)), "nor a key naming no one");
    let mut config = Config::default();
    set(&mut config, &a, &log, &a_reach, b"a's own", NOW);
    set(&mut config, &b, &log, &b_reach, b"b's own", NOW);
    assert_eq!(config.get(&log, &a_reach).as_deref(), Some(&b"a's own"[..]));
    remove(&mut log, &mut config, &b, &a, NOW + 1);
    assert_eq!(config.get(&log, &a_reach).as_deref(), Some(&b"a's own"[..]), "kept by its remover's adoption");
}

/// A machine's later write of a key replaces its earlier op: the earlier one is dropped, as it is when it comes after
/// the later one. Per element for a set. Where it's reached, written at each network change, keeps one op a machine.
#[test]
fn a_machines_later_write_of_a_key_replaces_its_earlier_op() {
    let a = Machine::random();
    let log = network(&[&a]);
    let reach = machine_key(&a.public().signing, "reach");
    let mut config = Config::default();
    let ops: Vec<Vec<u8>> = (0..3).map(|i| set(&mut config, &a, &log, &reach, format!("reach {i}").as_bytes(), NOW + i)).collect();
    assert_eq!((config.ops().count(), config.get(&log, &reach)), (1, Some(b"reach 2".to_vec())));
    let mut late = Config::default();
    late.add(&log, &ops[2]).unwrap();
    let edits = late.edits();
    late.add(&log, &ops[0]).unwrap();
    assert_eq!((late.ops().count(), late.get(&log, &reach)), (1, Some(b"reach 2".to_vec())));
    assert_eq!(late.edits(), edits, "a replaced op sent again is nothing new: no save each round");
    for (write, element, at) in [(Write::Add, "/work", 10), (Write::Remove, "/work", 11), (Write::Add, "/home", 12)] {
        config.write(&a, &log, write, "folders", element.as_bytes(), NOW + at).unwrap();
    }
    assert_eq!(config.ops().count(), 3, "one op for /work, one for /home, one for reach");
    assert_eq!(config.members(&log, "folders"), BTreeSet::from([b"/home".to_vec()]));
}

/// Another machine's later write replaces nothing of this one's: both ops are held, and the later wins.
#[test]
fn another_machines_later_write_drops_nothing() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let mut config = Config::default();
    set(&mut config, &a, &log, "theme", b"light", NOW);
    set(&mut config, &b, &log, "theme", b"dark", NOW + 5);
    assert_eq!((config.ops().count(), config.get(&log, "theme")), (2, Some(b"dark".to_vec())));
}

/// m held c's two writes of a key, so only the later. a, which had only c's first, removes c and adopts it. At m the
/// adoption alone sets nothing (the op it names was dropped); the adopted op sent again (the adopter's next full send)
/// is kept, never dropped for c's later one, and wins: m ends as a does.
#[test]
fn an_adopted_op_is_never_dropped_for_its_signers_later_one() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let first = set(&mut Config::default(), &c, &log, "theme", b"dark", NOW);
    let later = set(&mut Config::default(), &c, &log, "theme", b"light", NOW + 5);
    let mut at_a = Config::default();
    at_a.add(&log, &first).unwrap();
    let mut at_m = Config::default();
    at_m.add(&log, &first).unwrap();
    at_m.add(&log, &later).unwrap();
    assert_eq!(at_m.ops().count(), 1);
    let sent = remove(&mut log, &mut at_a, &a, &c, NOW + 10);
    for op in &sent[1..] {
        at_m.add(&log, op).unwrap();
    }
    assert_eq!(at_m.get(&log, "theme"), None, "c's later op counts no more, and the adopted one isn't held");
    at_m.add(&log, &first).unwrap();
    assert_eq!(at_m.get(&log, "theme"), Some(b"dark".to_vec()));
    assert_eq!(at_m.get(&log, "theme"), at_a.get(&log, "theme"));
    assert!(at_m.ops().any(|op| op == first.as_slice()));
}
