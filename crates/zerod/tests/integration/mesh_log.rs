//! The membership log (mesh/log.rs): who is a member, the same on every machine, whatever order ops arrive in. Each
//! refusal is one change to an op that is otherwise taken, and what it's refused for.

use std::collections::BTreeSet;

use zerod::mesh::log::{BAD_SIGNATURE, Hash, KEY_TWICE, Log, NOT_A_MEMBER, NOT_AN_OP, NOT_ONE_NETWORK, NOT_PROVED, ONE_NETWORK, Refused};
use zerod::mesh::{Context, Machine, sign};
use zerod::noise::Handshake;

/// A finished Noise XX handshake: the initiator's side and the responder's.
pub(crate) fn shake(initiator: &Machine, responder: &Machine) -> (Handshake, Handshake) {
    let (mut i, mut r) = (Handshake::new(true, initiator.noise.clone()), Handshake::new(false, responder.noise.clone()));
    r.read(&i.write(&[]).unwrap()).unwrap();
    i.read(&r.write(&[]).unwrap()).unwrap();
    r.read(&i.write(&[]).unwrap()).unwrap();
    (i, r)
}

/// `joining` admitted by `by` after `parents`, its record signed under their id, over their handshake.
pub(crate) fn admission(log: &Log, by: &Machine, parents: &[Hash], joining: &Machine) -> Vec<u8> {
    let record = joining.identity(&log.id(parents).unwrap());
    let (_, admitter) = shake(joining, by);
    log.admit(by, parents, &record, &admitter).unwrap()
}

pub(crate) fn admit(log: &mut Log, by: &Machine, joining: &Machine) -> Vec<u8> {
    let op = admission(log, by, &log.heads(), joining);
    log.add(&op).unwrap();
    op
}

/// A network: the first machine's genesis, the rest admitted by it.
pub(crate) fn network(machines: &[&Machine]) -> Log {
    let mut log = Log::new(&Log::genesis(machines[0])).unwrap();
    for machine in &machines[1..] {
        admit(&mut log, machines[0], machine);
    }
    log
}

pub(crate) fn sync(to: &mut Log, from: &Log) {
    for op in from.ops() {
        to.add(op).unwrap();
    }
}

pub(crate) fn copy(log: &Log) -> Log {
    let mut ops = log.ops();
    let mut copy = Log::new(ops.next().unwrap()).unwrap();
    for op in ops {
        copy.add(op).unwrap();
    }
    copy
}

pub(crate) fn keys(log: &Log) -> BTreeSet<[u8; 32]> {
    log.members().iter().map(|m| m.signing).collect()
}

pub(crate) fn of(machines: &[&Machine]) -> BTreeSet<[u8; 32]> {
    machines.iter().map(|m| m.public().signing).collect()
}

fn orders(count: usize) -> Vec<Vec<usize>> {
    if count == 0 {
        return vec![vec![]];
    }
    orders(count - 1).into_iter().flat_map(|order| (0..count).map(move |at| [&order[..at], &[count - 1], &order[at..]].concat())).collect()
}

/// `ops` added to a copy of `base` in every order, each one retried until its parents are in: the members each time.
pub(crate) fn members_in_every_order(base: &Log, ops: &[Vec<u8>]) -> BTreeSet<BTreeSet<[u8; 32]>> {
    orders(ops.len())
        .into_iter()
        .map(|order| {
            let mut log = copy(base);
            let mut waiting: Vec<&Vec<u8>> = order.iter().map(|at| &ops[*at]).collect();
            while !waiting.is_empty() {
                let before = waiting.len();
                waiting.retain(|op| log.add(op) == Err(Refused::ParentsMissing));
                assert!(waiting.len() < before, "an op whose parents never arrive");
            }
            keys(&log)
        })
        .collect()
}

#[test]
fn b_takes_c_on_as_admission_without_pairing_with_c() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b]);
    let mut at_b = copy(&at_a);
    admit(&mut at_a, &a, &c);
    sync(&mut at_b, &at_a);
    assert_eq!(keys(&at_b), of(&[&a, &b, &c]));
}

#[test]
fn b_refuses_c_without_that_admission() {
    let (a, b, c, stranger) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b]);
    assert!(!keys(&log).contains(&c.public().signing));
    // Admitted by a machine that isn't a member: refused, though its handshake with C is real.
    let op = admission(&log, &stranger, &log.heads(), &c);
    assert_eq!(log.add(&op), Err(Refused::Invalid(NOT_A_MEMBER)));
    assert_eq!(keys(&log), of(&[&a, &b]));
}

#[test]
fn an_admission_needs_a_finished_handshake_on_the_records_key() {
    let (a, c, other) = (Machine::random(), Machine::random(), Machine::random());
    let log = network(&[&a]);
    let record = c.identity(&log.id(&log.heads()).unwrap());
    let (_, with_other) = shake(&other, &a);
    assert_eq!(log.admit(&a, &log.heads(), &record, &with_other), Err(Refused::Invalid(NOT_PROVED)));
}

/// The join of the taker's network and the giver's, each side signing from a copy of its log that holds both.
pub(crate) fn join(taker: &Machine, at_taker: &Log, giver: &Machine, at_giver: &Log) -> Vec<u8> {
    let (mut t, mut g) = (copy(at_taker), copy(at_giver));
    let body_heads = (t.heads(), g.heads());
    sync(&mut t, at_giver);
    sync(&mut g, at_taker);
    let (taking, giving) = shake(taker, giver);
    let body = Log::join_body(&body_heads.0, &body_heads.1, &taker.public().signing, &giver.public().signing, &taking).unwrap();
    Log::join(&body, &t.sign_join(taker, &body, &taking).unwrap(), &g.sign_join(giver, &body, &giving).unwrap())
}

fn owned(log: &Log) -> Vec<Vec<u8>> {
    log.ops().map(<[u8]>::to_vec).collect()
}

/// Two networks of two, joined by a1 taking b1's code: each side's machines sign nothing but their own network's.
fn two_networks() -> ([Machine; 4], Log, Log, Vec<u8>, Vec<u8>) {
    let machines = [Machine::random(), Machine::random(), Machine::random(), Machine::random()];
    let [a1, a2, b1, b2] = &machines;
    let (mut at_a1, mut at_b1) = (network(&[a1, a2]), network(&[b1, b2]));
    let (taker, giver) = shake(a1, b1);
    let (a_heads, b_heads) = (at_a1.heads(), at_b1.heads());
    let (a_ops, b_ops) = (copy(&at_a1), copy(&at_b1));
    sync(&mut at_a1, &b_ops);
    sync(&mut at_b1, &a_ops);
    let body = Log::join_body(&a_heads, &b_heads, &a1.public().signing, &b1.public().signing, &taker).unwrap();
    let join = Log::join(&body, &at_a1.sign_join(a1, &body, &taker).unwrap(), &at_b1.sign_join(b1, &body, &giver).unwrap());
    (machines, at_a1, at_b1, body, join)
}

#[test]
fn after_two_networks_join_every_machine_of_each_takes_every_machine_of_the_other() {
    let ([a1, a2, b1, b2], mut at_a1, mut at_b1, _, join) = two_networks();
    at_a1.add(&join).unwrap();
    at_b1.add(&join).unwrap();
    for log in [&at_a1, &at_b1] {
        assert_eq!(keys(log), of(&[&a1, &a2, &b1, &b2]));
    }
    // A member of either admits, and the other network takes it.
    let c = Machine::random();
    let op = admit(&mut at_b1, &b2, &c);
    at_a1.add(&op).unwrap();
    assert_eq!(keys(&at_a1), of(&[&a1, &a2, &b1, &b2, &c]));
}

#[test]
fn a_join_signed_by_one_side_only_fails() {
    let (_, mut at_a1, _, body, join) = two_networks();
    let taker: [u8; 64] = join[body.len()..body.len() + 64].try_into().unwrap();
    assert_eq!(at_a1.add(&Log::join(&body, &taker, &taker)), Err(Refused::Invalid(BAD_SIGNATURE)));
    assert_eq!(at_a1.add(&[&body[..], &taker].concat()), Err(Refused::Invalid(NOT_AN_OP)));
}

#[test]
fn a_join_signed_under_one_sides_id_fails() {
    let ([a1, _, b1, _], mut at_a1, _, body, join) = two_networks();
    let a_heads = at_a1.heads();
    let one_side = at_a1.id(&a_heads).unwrap();
    let forged = Log::join(&body, &sign(&a1.signing, Context::Op, &one_side, &body), &sign(&b1.signing, Context::Op, &one_side, &body));
    assert_eq!(at_a1.add(&forged), Err(Refused::Invalid(BAD_SIGNATURE)));
    assert!(at_a1.add(&join).is_ok());
}

#[test]
fn a_join_is_signed_only_over_a_handshake_with_the_other_signer() {
    let ([a1, _, b1, _], at_a1, _, body, _) = two_networks();
    let (with_stranger, _) = shake(&a1, &Machine::random());
    assert_eq!(at_a1.sign_join(&a1, &body, &with_stranger), Err(Refused::Invalid(NOT_PROVED)));
    // The right handshake, but not finished.
    let mut unfinished = Handshake::new(true, a1.noise.clone());
    let mut other = Handshake::new(false, b1.noise.clone());
    other.read(&unfinished.write(&[]).unwrap()).unwrap();
    unfinished.read(&other.write(&[]).unwrap()).unwrap();
    assert_eq!(at_a1.sign_join(&a1, &body, &unfinished), Err(Refused::Invalid(NOT_PROVED)));
}

/// b's admission and removal after its own removal are kept (none waits on who is a member) and count for nothing.
#[test]
fn a_removed_machines_later_op_counts_for_nothing() {
    let (a, b, c, d) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let removal = log.remove(&a, &log.heads(), &b.public().signing).unwrap();
    log.add(&removal).unwrap();
    assert_eq!(keys(&log), of(&[&a, &c]));
    let after = log.heads();
    log.add(&admission(&log, &b, &after, &d)).unwrap();
    log.add(&log.remove(&b, &after, &c.public().signing).unwrap()).unwrap();
    assert_eq!(keys(&log), of(&[&a, &c]));
}

#[test]
fn a_removed_machines_backdated_admission_counts_for_nothing_in_any_order() {
    let (a, b, c, d) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let base = network(&[&a, &b, &c]);
    let before = base.heads();
    let removal = base.remove(&a, &before, &b.public().signing).unwrap();
    // Made after its removal, naming the ops before it: it looks concurrent, and counts for nothing.
    let backdated = admission(&base, &b, &before, &d);
    assert_eq!(members_in_every_order(&base, &[removal, backdated]), [of(&[&a, &c])].into());
}

#[test]
fn a_removed_machines_replayed_op_changes_nothing() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b]);
    let admitted_c = admit(&mut log, &b, &c);
    log.add(&log.remove(&a, &log.heads(), &b.public().signing).unwrap()).unwrap();
    let count = log.ops().count();
    assert!(log.add(&admitted_c).is_ok());
    assert_eq!(log.ops().count(), count);
    assert_eq!(keys(&log), of(&[&a, &c]));
    // Nor is the removed machine admitted again: its key stays removed.
    let readmission = admission(&log, &a, &log.heads(), &b);
    assert_eq!(log.add(&readmission), Err(Refused::Invalid(KEY_TWICE)));
}

#[test]
fn two_machines_removing_each_other_at_once_are_both_removed_in_any_order() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let base = network(&[&a, &b, &c]);
    let heads = base.heads();
    let a_removes_b = base.remove(&a, &heads, &b.public().signing).unwrap();
    let b_removes_a = base.remove(&b, &heads, &a.public().signing).unwrap();
    assert_eq!(members_in_every_order(&base, &[a_removes_b, b_removes_a]), [of(&[&c])].into());
}

#[test]
fn a_removal_and_the_removed_machines_concurrent_admission_resolve_the_same_in_any_order() {
    let (a, b, c, d, e) = (Machine::random(), Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let base = network(&[&a, &b, &c]);
    let heads = base.heads();
    let removal = base.remove(&a, &heads, &b.public().signing).unwrap();
    let by_b = admission(&base, &b, &heads, &d);
    // A member's own admission at the same time counts.
    let by_c = admission(&base, &c, &heads, &e);
    assert_eq!(members_in_every_order(&base, &[removal, by_b, by_c]), [of(&[&a, &c, &e])].into());
}

/// The trade-off the module names: with no clock, a removed machine's backdated removal is one made at the same time
/// as its own, and it takes effect.
#[test]
fn a_removed_machines_backdated_removal_still_removes() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let base = network(&[&a, &b, &c]);
    let before = base.heads();
    let removal = base.remove(&a, &before, &b.public().signing).unwrap();
    let backdated = base.remove(&b, &before, &c.public().signing).unwrap();
    assert_eq!(members_in_every_order(&base, &[removal, backdated]), [of(&[&a])].into());
}

#[test]
fn a_removed_machines_backdated_join_with_its_own_network_brings_in_no_one() {
    let (a, b, c, x1, x2) = (Machine::random(), Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let base = network(&[&a, &b, &c]);
    let before = base.heads();
    let removal = base.remove(&a, &before, &b.public().signing).unwrap();
    // b, removed, joins its old view of the network with one it controls.
    let (mut at_b, at_x) = (copy(&base), network(&[&x1, &x2]));
    sync(&mut at_b, &at_x);
    let (taker, giver) = shake(&b, &x1);
    let body = Log::join_body(&before, &at_x.heads(), &b.public().signing, &x1.public().signing, &taker).unwrap();
    let mut at_x1 = copy(&at_x);
    sync(&mut at_x1, &base);
    let join = Log::join(&body, &at_b.sign_join(&b, &body, &taker).unwrap(), &at_x1.sign_join(&x1, &body, &giver).unwrap());
    let ops: Vec<Vec<u8>> = at_x.ops().map(<[u8]>::to_vec).chain([removal, join]).collect();
    assert_eq!(members_in_every_order(&base, &ops), [of(&[&a, &c])].into());
}

#[test]
fn one_key_twice_is_refused() {
    let (a, b) = (Machine::random(), Machine::random());
    let mut log = network(&[&a, &b]);
    // B's X25519 key with a new signing key, and B's signing key with a new X25519 key: each proved by a handshake.
    let same_noise = Machine { signing: Machine::random().signing, noise: b.noise.clone() };
    let same_signing = Machine { signing: b.signing.clone(), noise: Machine::random().noise };
    for twin in [&same_noise, &same_signing] {
        let op = admission(&log, &a, &log.heads(), twin);
        assert_eq!(log.add(&op), Err(Refused::Invalid(KEY_TWICE)));
    }
    // A network that holds B's signing key too can't join this one.
    let twin = Machine { signing: b.signing.clone(), noise: Machine::random().noise };
    let mut theirs = network(&[&twin]);
    let (taker, giver) = shake(&a, &twin);
    let body = Log::join_body(&log.heads(), &theirs.heads(), &a.public().signing, &twin.public().signing, &taker).unwrap();
    let (ours_copy, theirs_copy) = (copy(&log), copy(&theirs));
    sync(&mut log, &theirs_copy);
    sync(&mut theirs, &ours_copy);
    let join = Log::join(&body, &log.sign_join(&a, &body, &taker).unwrap(), &theirs.sign_join(&twin, &body, &giver).unwrap());
    assert_eq!(log.add(&join), Err(Refused::Invalid(KEY_TWICE)));
}

#[test]
fn a_tampered_op_fails() {
    let (a, b) = (Machine::random(), Machine::random());
    let base = network(&[&a]);
    let op = admission(&base, &a, &base.heads(), &b);
    for at in 0..op.len() {
        let (mut log, mut bad) = (copy(&base), op.clone());
        bad[at] ^= 1;
        assert!(log.add(&bad).is_err(), "byte {at} changed and it was taken");
        assert_eq!(keys(&log), of(&[&a]));
    }
    let mut bad = op.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(copy(&base).add(&bad), Err(Refused::Invalid(BAD_SIGNATURE)));
}

#[test]
fn an_op_from_an_unrelated_network_fails() {
    let (a, x1, x2) = (Machine::random(), Machine::random(), Machine::random());
    let (mut log, x) = (network(&[&a]), network(&[&x1, &x2]));
    let x_ops: Vec<&[u8]> = x.ops().collect();
    assert_eq!(log.add(x_ops[1]), Err(Refused::ParentsMissing));
    // Its genesis is kept as bytes, and changes nothing until a join.
    assert!(log.add(x_ops[0]).is_ok());
    assert!(log.add(x_ops[1]).is_ok());
    assert_eq!(keys(&log), of(&[&a]));
    assert_eq!(log.heads().len(), 1);
}

#[test]
fn a_duplicate_is_taken_as_it_is() {
    let (a, b) = (Machine::random(), Machine::random());
    let mut log = network(&[&a]);
    let op = admit(&mut log, &a, &b);
    let count = log.ops().count();
    assert_eq!(log.add(&op), log.add(&op));
    assert_eq!(log.ops().count(), count);
}

#[test]
fn a_network_that_never_joined_cant_act_on_this_one() {
    let (a, b, x1) = (Machine::random(), Machine::random(), Machine::random());
    let (mut log, x) = (network(&[&a, &b]), network(&[&x1]));
    let both = [log.heads(), x.heads()].concat();
    sync(&mut log, &x);
    // x1 is a member of its own network, and a of this one: an op following both heads names them both.
    let removal = log.remove(&x1, &both, &a.public().signing).unwrap();
    assert_eq!(log.add(&removal), Err(Refused::Invalid(NOT_ONE_NETWORK)));
    let admission = admission(&log, &x1, &both, &Machine::random());
    assert_eq!(log.add(&admission), Err(Refused::Invalid(NOT_ONE_NETWORK)));
    assert_eq!(keys(&log), of(&[&a, &b]));
}

#[test]
fn a_network_cant_join_itself() {
    let (a1, a2) = (Machine::random(), Machine::random());
    let mut log = network(&[&a1, &a2]);
    let (taking, giving) = shake(&a1, &a2);
    let heads = log.heads();
    let body = Log::join_body(&heads, &heads, &a1.public().signing, &a2.public().signing, &taking).unwrap();
    let join = Log::join(&body, &log.sign_join(&a1, &body, &taking).unwrap(), &log.sign_join(&a2, &body, &giving).unwrap());
    assert_eq!(log.add(&join), Err(Refused::Invalid(ONE_NETWORK)));
}

/// A member that hasn't seen a join admits; an op then follows both. The same members on a log of either network,
/// whatever order the ops arrive in.
#[test]
fn an_op_after_a_join_and_an_admission_it_missed_counts_the_same_in_either_network() {
    let (a1, a2, b1, c, d) = (Machine::random(), Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let (at_a, at_b) = (network(&[&a1, &a2]), network(&[&b1]));
    let joined = join(&a1, &at_a, &b1, &at_b);
    let missed = admission(&at_a, &a2, &at_a.heads(), &c);
    let mut everything = copy(&at_a);
    sync(&mut everything, &at_b);
    everything.add(&joined).unwrap();
    everything.add(&missed).unwrap();
    assert_eq!(everything.heads().len(), 2);
    let after = admit(&mut everything, &a1, &d);
    let all = of(&[&a1, &a2, &b1, &c, &d]);
    let a_side = [owned(&at_b), vec![joined.clone(), missed.clone(), after.clone()]].concat();
    let b_side = [owned(&at_a), vec![joined, missed, after]].concat();
    assert_eq!(members_in_every_order(&at_a, &a_side), [all.clone()].into());
    assert_eq!(members_in_every_order(&at_b, &b_side), [all].into());
}

/// Two joins at once, each by a different member of one network; an op then follows both, under one id made of both.
#[test]
fn an_op_after_two_joins_at_once_counts_the_same_in_every_network() {
    let machines: Vec<Machine> = (0..5).map(|_| Machine::random()).collect();
    let [a1, a2, b1, c1, e] = &machines[..] else { unreachable!() };
    let (at_a, at_b, at_c) = (network(&[a1, a2]), network(&[b1]), network(&[c1]));
    let (with_b, with_c) = (join(a1, &at_a, b1, &at_b), join(a2, &at_a, c1, &at_c));
    let mut everything = copy(&at_a);
    sync(&mut everything, &at_b);
    sync(&mut everything, &at_c);
    everything.add(&with_b).unwrap();
    everything.add(&with_c).unwrap();
    assert_eq!(everything.heads().len(), 2);
    let after = admit(&mut everything, b1, e);
    let all = of(&[a1, a2, b1, c1, e]);
    let tail = vec![with_b, with_c, after];
    for (base, others) in [(&at_a, [&at_b, &at_c]), (&at_b, [&at_a, &at_c]), (&at_c, [&at_a, &at_b])] {
        let ops = [owned(others[0]), owned(others[1]), tail.clone()].concat();
        assert_eq!(members_in_every_order(base, &ops), [all.clone()].into());
    }
}

/// Wider: a machine a removed machine brings in by a join that doesn't count is never a member, but its removal
/// counts, as the removed machine's own backdated removal would (fail safe: it can wreck, never admit).
#[test]
fn a_machine_a_removed_machine_brings_in_is_no_member_but_its_removal_counts() {
    let (a, b, c, x1) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let (base, at_x) = (network(&[&a, &b, &c]), network(&[&x1]));
    let removal = base.remove(&a, &base.heads(), &b.public().signing).unwrap();
    // b's join names the heads before its removal: backdated.
    let joined = join(&b, &base, &x1, &at_x);
    let mut log = copy(&base);
    sync(&mut log, &at_x);
    // x1 removes a where the join is in the log, before the removal of b is heard.
    let mut at_x1 = copy(&log);
    let joined_hash = at_x1.add(&joined).unwrap();
    let removes_a = at_x1.remove(&x1, &[joined_hash], &a.public().signing).unwrap();
    log.add(&removal).unwrap();
    log.add(&joined).unwrap();
    assert_eq!(keys(&log), of(&[&a, &c]));
    log.add(&removes_a).unwrap();
    assert_eq!(keys(&log), of(&[&c]));
}

/// a, b and c, and the ops before a removes c: `(a, b, c, the log at a holding the removal, the log before it, its
/// heads then)`.
fn c_removed() -> (Machine, Machine, Machine, Log, Log, Vec<Hash>) {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let before = network(&[&a, &b, &c]);
    let mut at_a = copy(&before);
    let heads = before.heads();
    at_a.add(&at_a.remove(&a, &heads, &c.public().signing).unwrap()).unwrap();
    (a, b, c, at_a, before, heads)
}

/// c, removed, floods a with admissions backdated to before its removal: they change no member, none is sent on,
/// and each costs one entry in a's log, no more (the ceiling until a checkpoint bounds them). b's admission of d
/// over one of them, made before b heard, comes in at once.
#[test]
fn a_removed_machines_flood_never_changes_members_and_costs_an_entry_an_op() {
    const FLOOD: usize = 1024;
    let (a, b, c, mut at_a, before, heads) = c_removed();
    let held = at_a.ops().count();
    let mut at_b = copy(&before);
    let late = admission(&at_b, &c, &heads, &Machine::random());
    let late_hash = at_b.add(&late).unwrap();
    let d = Machine::random();
    let honest = admission(&at_b, &b, &[late_hash], &d);
    at_b.add(&honest).unwrap();
    let count = at_a.count();
    at_a.add(&late).unwrap();
    for _ in 0..FLOOD {
        at_a.add(&admission(&at_a, &c, &heads, &Machine::random())).unwrap();
    }
    assert_eq!((keys(&at_a), at_a.ops().count(), at_a.count() - count), (of(&[&a, &b]), held, FLOOD + 1));
    at_a.add(&honest).unwrap();
    assert_eq!(at_a.ops().count(), held + 2);
    assert_eq!(keys(&at_a), of(&[&a, &b, &d]));
}

/// The removal, c's backdated admission and b's admission of d over it, made before b heard: every order of the
/// three ends with the same members, d among them.
#[test]
fn an_honest_op_over_a_late_one_converges_in_every_order() {
    let (a, b, c, at_a, before, heads) = c_removed();
    let removal = at_a.ops().last().unwrap().to_vec();
    let mut at_b = copy(&before);
    let late = admission(&at_b, &c, &heads, &Machine::random());
    let late_hash = at_b.add(&late).unwrap();
    let d = Machine::random();
    let honest = admission(&at_b, &b, &[late_hash], &d);
    at_b.add(&honest).unwrap();
    assert_eq!(members_in_every_order(&before, &[removal, late, honest]), BTreeSet::from([of(&[&a, &b, &d])]));
}

/// b took c's two backdated admissions before it heard of the removal, and admitted d over one of them. Once it
/// hears, it sends on only the one b's op follows.
#[test]
fn a_late_op_is_sent_on_only_while_an_honest_op_follows_it() {
    let (_, b, c, at_a, before, heads) = c_removed();
    let mut at_b = copy(&before);
    let (followed, alone) = (admission(&at_b, &c, &heads, &Machine::random()), admission(&at_b, &c, &heads, &Machine::random()));
    let followed_hash = at_b.add(&followed).unwrap();
    at_b.add(&alone).unwrap();
    at_b.add(&admission(&at_b, &b, &[followed_hash], &Machine::random())).unwrap();
    sync(&mut at_b, &at_a);
    let sent: Vec<&[u8]> = at_b.ops().collect();
    assert!(sent.contains(&followed.as_slice()) && !sent.contains(&alone.as_slice()));
}

/// x1, brought in by removed b's backdated join, removes a. One member takes the join and x1's removal before it
/// hears of b's removal (lagging), one after (heard). Gives a, c, the log before (`others` members too), the two, and
/// the ops after the log before.
pub(crate) fn brought_in_removes_a(others: &[&Machine]) -> (Machine, Machine, Log, Log, Log, Vec<Vec<u8>>) {
    let (a, b, c, x1) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let (base, at_x) = (network(&[&[&a, &b, &c][..], others].concat()), network(&[&x1]));
    let removal = base.remove(&a, &base.heads(), &b.public().signing).unwrap();
    let joined = join(&b, &base, &x1, &at_x);
    let (mut lagging, mut heard) = (copy(&base), copy(&base));
    sync(&mut lagging, &at_x);
    sync(&mut heard, &at_x);
    let joined_hash = lagging.add(&joined).unwrap();
    let removes_a = lagging.remove(&x1, &[joined_hash], &a.public().signing).unwrap();
    for op in [&removes_a, &removal] {
        lagging.add(op).unwrap();
    }
    for op in [&removal, &joined, &removes_a] {
        heard.add(op).unwrap();
    }
    let ops = at_x.ops().map(<[u8]>::to_vec).chain([removal, joined, removes_a]).collect();
    (a, c, base, lagging, heard, ops)
}

/// They agree, in every order: x1 is no member, but its removal of a counts (fail safe), so c is left.
#[test]
fn two_members_agree_on_a_removal_by_a_machine_a_removed_one_brought_in() {
    let (_, c, base, lagging, mut heard, ops) = brought_in_removes_a(&[]);
    for op in lagging.ops().map(<[u8]>::to_vec).collect::<Vec<_>>() {
        heard.add(&op).unwrap();
    }
    assert_eq!((keys(&lagging), keys(&heard)), (of(&[&c]), of(&[&c])));
    assert_eq!(members_in_every_order(&base, &ops), BTreeSet::from([of(&[&c])]));
}

/// After x1's removal of a, a admits d anyway: both take it (the first pass checks only that a is known), and it
/// counts for nothing at both, as a is removed.
#[test]
fn a_machine_removed_by_one_a_removed_machine_brought_in_admits_no_one() {
    let (a, c, _, mut lagging, mut heard, _) = brought_in_removes_a(&[]);
    let d = Machine::random();
    let admits_d = admission(&heard, &a, &heard.heads(), &d);
    lagging.add(&admits_d).unwrap();
    heard.add(&admits_d).unwrap();
    assert_eq!((keys(&lagging), keys(&heard)), (of(&[&c]), of(&[&c])));
    assert_eq!(lagging.count(), heard.count(), "the same ops at both");
}

/// b, before it heard of c's removal, took a chain of admissions by c, each over the one before, and admitted d over
/// the last. At a, which heard first, c's chain is kept as it comes (it counts for nothing), and b's op over it comes
/// in: d is a member.
#[test]
fn a_members_op_over_a_long_chain_of_late_ones_comes_in() {
    const CHAIN: usize = 200;
    let (_, b, c, mut at_a, before, heads) = c_removed();
    let mut at_b = copy(&before);
    let mut parents = heads;
    let mut chain = vec![];
    for _ in 0..CHAIN {
        let op = admission(&at_b, &c, &parents, &Machine::random());
        parents = vec![at_b.add(&op).unwrap()];
        chain.push(op);
    }
    let d = Machine::random();
    let admitted = admission(&at_b, &b, &parents, &d);
    let held = at_a.count();
    for op in chain.iter().chain([&admitted]) {
        at_a.add(op).unwrap();
    }
    assert_eq!(at_a.count() - held, CHAIN + 1);
    assert!(keys(&at_a).contains(&d.public().signing));
}

/// b's admission over c's late one, its signature changed: refused, and the log is as it was.
#[test]
fn a_members_op_that_doesnt_check_changes_nothing() {
    let (_, b, c, mut at_a, before, heads) = c_removed();
    let mut at_b = copy(&before);
    let late = admission(&at_b, &c, &heads, &Machine::random());
    let late_hash = at_b.add(&late).unwrap();
    let mut forged = admission(&at_b, &b, &[late_hash], &Machine::random());
    *forged.last_mut().unwrap() ^= 1;
    at_a.add(&late).unwrap();
    let held = (at_a.count(), keys(&at_a));
    assert!(at_a.add(&forged).is_err());
    assert_eq!((at_a.count(), keys(&at_a)), held);
}

/// At the one that took x1's removal of a before it heard of b's removal, c admits e over it, and b's removal comes
/// after. Both replicas agree: a is removed (x1's removal counts), e is a member. a's op over the heads still passes
/// the first pass (a is known) and counts for nothing; c's removal of a, again, changes nothing.
#[test]
fn a_member_op_over_a_removal_by_a_machine_a_removed_one_brought_in_agrees() {
    let (a, b, c, x1) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let (base, at_x) = (network(&[&a, &b, &c]), network(&[&x1]));
    let removal = base.remove(&a, &base.heads(), &b.public().signing).unwrap();
    let joined = join(&b, &base, &x1, &at_x);
    let mut lagging = copy(&base);
    sync(&mut lagging, &at_x);
    let joined_hash = lagging.add(&joined).unwrap();
    lagging.add(&lagging.remove(&x1, &[joined_hash], &a.public().signing).unwrap()).unwrap();
    let admits_e = admission(&lagging, &c, &lagging.heads(), &Machine::random());
    lagging.add(&admits_e).unwrap();
    lagging.add(&removal).unwrap();
    let mut heard = copy(&base);
    heard.add(&removal).unwrap();
    sync(&mut heard, &lagging);
    let e = keys(&lagging).into_iter().find(|k| *k != c.public().signing).unwrap();
    assert_eq!((keys(&lagging), keys(&heard)), (BTreeSet::from([c.public().signing, e]), BTreeSet::from([c.public().signing, e])));
    lagging.add(&admission(&lagging, &a, &lagging.heads(), &Machine::random())).unwrap();
    lagging.add(&lagging.remove(&c, &lagging.heads(), &a.public().signing).unwrap()).unwrap();
    assert_eq!(keys(&lagging), BTreeSet::from([c.public().signing, e]));
}

/// x, brought in by removed b's backdated join, removes c; c, concurrently, admits e. x's removal counts, so c's
/// admission, concurrent with it, counts for nothing: e is no member, whichever order the ops came in.
#[test]
fn a_machine_admitted_beside_its_admitters_backdated_removal_is_no_member() {
    let (a, b, c, x, e) = (Machine::random(), Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let (base, at_x) = (network(&[&a, &b, &c]), network(&[&x]));
    let joined = join(&b, &base, &x, &at_x);
    let mut held = copy(&base);
    sync(&mut held, &at_x);
    let joined_hash = held.add(&joined).unwrap();
    let removes_c = held.remove(&x, &[joined_hash], &c.public().signing).unwrap();
    held.add(&removes_c).unwrap();
    let admits_e = admission(&base, &c, &base.heads(), &e);
    let removes_b = base.remove(&a, &base.heads(), &b.public().signing).unwrap();
    for op in [&admits_e, &removes_b] {
        held.add(op).unwrap();
    }
    let mut waiting = copy(&base);
    for op in [&admits_e, &removes_b] {
        waiting.add(op).unwrap();
    }
    sync(&mut waiting, &at_x);
    for op in [&joined, &removes_c] {
        waiting.add(op).unwrap();
    }
    assert_eq!((keys(&held), keys(&waiting)), (of(&[&a]), of(&[&a])));
}

/// Seed 129 of the enumerator (mesh_invariants.rs): L takes removed b's backdated join of x and x's removal of a
/// before it hears of b's removal. R, meanwhile: a admits d, then removes b. When ops waited on who was a member, a's
/// admission waited at L, and a's removal of b over it too, so L and R never agreed. Now both come in, and both have
/// c alone: x's removal of a counts, a's concurrent removal of b too, and a's admission of d, concurrent with a's
/// removal, counts for nothing.
#[test]
fn a_removal_that_undoes_an_attack_comes_in_behind_its_authors_late_op() {
    let (a, b, c, d, x) = (Machine::random(), Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let (base, at_x) = (network(&[&a, &b, &c]), network(&[&x]));
    let (mut at_l, mut at_r) = (copy(&base), copy(&base));
    sync(&mut at_l, &at_x);
    let joined = join(&b, &base, &x, &at_x);
    let joined_hash = at_l.add(&joined).unwrap();
    at_l.add(&at_l.remove(&x, &[joined_hash], &a.public().signing).unwrap()).unwrap();
    at_r.add(&admission(&at_r, &a, &at_r.heads(), &d)).unwrap();
    at_r.add(&at_r.remove(&a, &at_r.heads(), &b.public().signing).unwrap()).unwrap();
    let mut logs = [at_l, at_r];
    for _ in 0..2 {
        let ops: Vec<Vec<Vec<u8>>> = logs.iter().map(|log| log.ops().map(<[u8]>::to_vec).collect()).collect();
        for (to, from) in [(0, 1), (1, 0)] {
            for op in &ops[from] {
                logs[to].add(op).unwrap();
            }
        }
    }
    assert_eq!((keys(&logs[0]), keys(&logs[1])), (of(&[&c]), of(&[&c])));
    assert!(!keys(&logs[0]).contains(&d.public().signing));
}

/// Seed 69 of the enumerator: R0: a removes b, admits d, removes c. R1 holds a's removal of b, then b's backdated
/// removal of a (concurrent: both removed). When ops waited, a's admission of d waited at R1, and a's removal of c
/// over it too, while R0 counted it (a removed machine's concurrent removals count). Now both have c removed.
#[test]
fn a_removed_machines_concurrent_removal_over_its_late_op_counts_everywhere() {
    let (a, b, c, d, e) = (Machine::random(), Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let base = network(&[&a, &b, &c, &e]);
    let backdated = base.remove(&b, &base.heads(), &a.public().signing).unwrap();
    let mut at_0 = copy(&base);
    let removes_b = at_0.remove(&a, &at_0.heads(), &b.public().signing).unwrap();
    at_0.add(&removes_b).unwrap();
    at_0.add(&admission(&at_0, &a, &at_0.heads(), &d)).unwrap();
    at_0.add(&at_0.remove(&a, &at_0.heads(), &c.public().signing).unwrap()).unwrap();
    let mut at_1 = copy(&base);
    at_1.add(&removes_b).unwrap();
    at_1.add(&backdated).unwrap();
    sync(&mut at_1, &at_0);
    at_0.add(&backdated).unwrap();
    assert_eq!((keys(&at_0), keys(&at_1)), (of(&[&e]), of(&[&e])));
}

/// p starts, admits b, then a. a removes b. b signs a removal of p over its own admission (backdated): a's admission
/// is concurrent with it, so a never was a member, but a's removal of b still counts. All three are removed (fail
/// safe); b doesn't come back. (Under "a removal counts only when its author was a member", b alone stayed.)
#[test]
fn a_removed_machine_cant_come_back_by_removing_its_removers_admitter() {
    let (p, b, a) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&p, &b]);
    let b_admitted = log.heads();
    admit(&mut log, &p, &a);
    let at_b = copy(&log);
    log.add(&log.remove(&a, &log.heads(), &b.public().signing).unwrap()).unwrap();
    log.add(&at_b.remove(&b, &b_admitted, &p.public().signing).unwrap()).unwrap();
    assert_eq!(keys(&log), of(&[]));
}

/// Two identities with one X25519 key, admitted at once by two members: the fold has neither as a member, in any
/// order (the first pass reads signing keys alone, audit 4 A4-1, so this is the fold's alone).
#[test]
fn two_records_with_one_x25519_key_admitted_at_once_are_neither_members() {
    let (a, c, m) = (Machine::random(), Machine::random(), Machine::random());
    let base = network(&[&a, &c]);
    let other = Machine::random();
    let ops = vec![
        admission(&base, &a, &base.heads(), &m),
        crate::mesh_audit::forged_admission(&base, &c, &base.heads(), &other, m.public().noise),
    ];
    assert_eq!(members_in_every_order(&base, &ops), BTreeSet::from([of(&[&a, &c])]));
}
