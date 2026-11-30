//! The membership log's invariants over many small histories (mesh/log.rs): a seeded enumerator, no dependency. Each
//! history has 3-4 members; a removed member b's backdated ops (a join bringing in never-members, an admission, a
//! removal); the never-members' ops over them; and honest ops by members over what each replica holds. Replicas
//! take them in different orders, then sync. After that, at every replica and at one that takes every op shuffled:
//! the same members, heads, every member can admit and its admission counts, every member can be removed by another
//! and the removal counts, and a never-member changes nothing. Only fake machines; keys are random, the history's
//! shape is the seed's.

use std::collections::BTreeSet;

use crate::mesh_audit::forged_admission;
use crate::mesh_log::{admission, admit, copy, join, keys, network, shake, sync};
use crate::mesh_phones::{admit_phone, phone_record};
use zerod::mesh::Machine;
use zerod::mesh::log::{Log, Refused};

/// xorshift64: the history's shape from its seed.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

fn key(machine: &Machine) -> [u8; 32] {
    machine.public().signing
}

/// Every op of `from` into `to`, until nothing more comes in.
fn settle(logs: &mut [Log]) {
    loop {
        let before: Vec<usize> = logs.iter().map(Log::count).collect();
        for to in 0..logs.len() {
            for from in 0..logs.len() {
                if to != from {
                    let ops: Vec<Vec<u8>> = logs[from].ops().map(<[u8]>::to_vec).collect();
                    for op in ops {
                        logs[to].add(&op).unwrap();
                    }
                }
            }
        }
        if logs.iter().map(Log::count).collect::<Vec<_>>() == before {
            return;
        }
    }
}

/// `ops` into a copy of `base` shuffled, each retried until its parents are in.
fn shuffled(base: &Log, ops: &[Vec<u8>], rng: &mut Rng) -> Log {
    let mut log = copy(base);
    let mut order: Vec<&Vec<u8>> = ops.iter().collect();
    for at in (1..order.len()).rev() {
        order.swap(at, rng.below(at + 1));
    }
    while !order.is_empty() {
        let before = order.len();
        order.retain(|op| log.add(op) == Err(Refused::ParentsMissing));
        assert!(order.len() < before, "an op whose parents never arrive");
    }
    log
}

struct History {
    machines: Vec<Machine>,
    /// The machine removed: a member at none, at the end (it can't come back).
    b: [u8; 32],
    replicas: Vec<Log>,
    shuffled: Log,
    /// Never-members: brought in only by b's backdated join, or admitted by b or by one of them.
    never: BTreeSet<[u8; 32]>,
    /// The never-members' ops: none is a head anywhere.
    never_ops: Vec<Vec<u8>>,
    /// Who a never-member's removal names, and who an op by anyone else removes.
    never_removes: BTreeSet<[u8; 32]>,
    others_remove: BTreeSet<[u8; 32]>,
    /// Phones a member admitted, one b admitted backdated (never a phone here), and ops phones signed (each refused).
    phones: BTreeSet<[u8; 32]>,
    never_phones: BTreeSet<[u8; 32]>,
    phone_ops: Vec<Vec<u8>>,
    trace: Vec<String>,
}

fn history(seed: u64) -> History {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let count = 3 + rng.below(2);
    let mut machines: Vec<Machine> = (0..count).map(|_| Machine::random()).collect();
    let b = 1 + rng.below(count - 1);
    // b's backdated ops are over the whole start, or over the log as it was when b came in (so machines admitted
    // after it, which may remove it, are concurrent with them).
    let (mut base, mut cut) = (network(&[&machines[0]]), None);
    for at in 1..count {
        admit(&mut base, &machines[0], &machines[at]);
        if at == b {
            cut = Some(copy(&base));
        }
    }
    let early = rng.chance(50);
    let old = if early { cut.unwrap() } else { copy(&base) };
    let known = if early { b + 1 } else { count };
    let mut trace = vec![format!("{count} members, b = m{b}{}", if early { ", backdated to b's admission" } else { "" })];
    let (mut never, mut never_removes, mut others_remove) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut never_ops: Vec<Vec<u8>> = vec![];

    // b's backdated ops, over the log before anyone removed it, and the never-members' over those.
    let x = Machine::random();
    let at_x = network(&[&x]);
    let mut backdated = copy(&old);
    let mut attack: Vec<Vec<u8>> = at_x.ops().map(<[u8]>::to_vec).collect();
    sync(&mut backdated, &at_x);
    let joined = join(&machines[b], &old, &x, &at_x);
    backdated.add(&joined).unwrap();
    attack.push(joined);
    never.insert(key(&x));
    trace.push("b joins x".into());
    // x admits a record with the X25519 key of a member the backdated log doesn't hold yet (A4-1): no one needs that
    // key's private half to name it, and it must hide that member from no one. Then x removes someone other than m0,
    // who admitted that member, so it stays one (or b, when no one else is old enough).
    let forge = (early && b + 1 < count && rng.chance(60)).then(|| b + 1 + rng.below(count - b - 1));
    let t = match forge {
        Some(_) => (1..known).filter(|at| *at != b).nth(rng.below(known)).unwrap_or(b),
        None => (0..known).filter(|at| *at != b).nth(rng.below(known - 1)).unwrap(),
    };
    let removes_t = backdated.remove(&x, &backdated.heads(), &key(&machines[t])).unwrap();
    // Every removal counts, a never-member's too (fail safe, as b's own backdated ones): it can't make one a member.
    others_remove.insert(key(&machines[t]));
    trace.push(format!("x removes m{t}"));
    if rng.chance(50) {
        let z = Machine::random();
        let op = admission(&backdated, &x, &backdated.heads(), &z);
        never.insert(key(&z));
        trace.push("x admits z".into());
        never_ops.push(op.clone());
        attack.push(op);
    }
    if let Some(m) = forge {
        let op = forged_admission(&backdated, &x, &backdated.heads(), &Machine::random(), machines[m].public().noise);
        trace.push(format!("x admits a record with m{m}'s X25519 key"));
        never_ops.push(op.clone());
        attack.push(op);
    }
    never_ops.push(removes_t.clone());
    attack.push(removes_t.clone());
    if rng.chance(40) {
        let y = Machine::random();
        attack.push(admission(&old, &machines[b], &old.heads(), &y));
        never.insert(key(&y));
        trace.push("b admits y, backdated".into());
    }
    if known > 2 && rng.chance(30) {
        let u = (0..known).filter(|at| *at != b && *at != t).nth(rng.below(known - 2)).unwrap();
        attack.push(old.remove(&machines[b], &old.heads(), &key(&machines[u])).unwrap());
        others_remove.insert(key(&machines[u]));
        trace.push(format!("b removes m{u}, backdated"));
    }

    // Replicas, each taking steps over what it holds.
    let mut replicas: Vec<Log> = (0..2 + rng.below(2)).map(|_| copy(&base)).collect();
    let mut made: Vec<Vec<u8>> = attack.clone();
    let (mut attacked, mut b_removed) = (vec![false; replicas.len()], false);
    let remover = (0..count).filter(|at| *at != b).nth(rng.below(count - 1)).unwrap();
    for _ in 0..5 + rng.below(4) {
        let at = rng.below(replicas.len());
        let log = &mut replicas[at];
        let members = keys(log);
        match rng.below(5) {
            0 if !attacked[at] => {
                for op in &attack {
                    log.add(op).unwrap();
                }
                attacked[at] = true;
                trace.push(format!("r{at} takes b's ops"));
                // An honest op right over them, before b's removal is heard: its parents hold whatever b's side signed.
                let members = keys(log);
                let by: Vec<usize> = (0..machines.len()).filter(|m| *m != b && members.contains(&key(&machines[*m]))).collect();
                if !by.is_empty() && rng.chance(50) {
                    let by = by[rng.below(by.len())];
                    let fresh = Machine::random();
                    let op = admission(log, &machines[by], &log.heads(), &fresh);
                    log.add(&op).unwrap();
                    made.push(op);
                    trace.push(format!("r{at}: m{by} admits m{} over them", machines.len()));
                    machines.push(fresh);
                }
            }
            1 if !b_removed => {
                let live: Vec<usize> = (0..count).filter(|m| *m != b && members.contains(&key(&machines[*m]))).collect();
                let by = (!live.is_empty()).then(|| live[rng.below(live.len())]);
                if let (Some(by), true) = (by, members.contains(&key(&machines[b]))) {
                    // A removal after b's ops: they came first, so they count, x's removal too.
                    if log.ops().any(|op| op == attack[attack.len() - 1].as_slice() || op == removes_t.as_slice()) {
                        never.clear();
                        never_ops.clear();
                        others_remove.extend(never_removes.iter().copied());
                        never_removes.clear();
                    }
                    let op = log.remove(&machines[by], &log.heads(), &key(&machines[b])).unwrap();
                    log.add(&op).unwrap();
                    made.push(op);
                    b_removed = true;
                    others_remove.insert(key(&machines[b]));
                    trace.push(format!("r{at}: m{by} removes b"));
                }
            }
            2 => {
                let by: Vec<usize> = (0..machines.len()).filter(|m| *m != b && members.contains(&key(&machines[*m]))).collect();
                if !by.is_empty() {
                    let by = by[rng.below(by.len())];
                    let fresh = Machine::random();
                    let op = admission(log, &machines[by], &log.heads(), &fresh);
                    log.add(&op).unwrap();
                    made.push(op);
                    trace.push(format!("r{at}: m{by} admits m{}", machines.len()));
                    machines.push(fresh);
                }
            }
            3 if rng.chance(30) => {
                let live: Vec<usize> = (0..machines.len()).filter(|m| *m != b && members.contains(&key(&machines[*m]))).collect();
                if live.len() > 2 {
                    let (by, whom) = (live[rng.below(live.len())], live[rng.below(live.len())]);
                    if by != whom {
                        let op = log.remove(&machines[by], &log.heads(), &key(&machines[whom])).unwrap();
                        log.add(&op).unwrap();
                        made.push(op);
                        others_remove.insert(key(&machines[whom]));
                        trace.push(format!("r{at}: m{by} removes m{whom}"));
                    }
                }
            }
            _ => {
                let from = rng.below(replicas.len());
                if from != at {
                    let ops: Vec<Vec<u8>> = replicas[from].ops().map(<[u8]>::to_vec).collect();
                    for op in ops {
                        replicas[at].add(&op).unwrap();
                    }
                    trace.push(format!("r{at} takes r{from}'s"));
                }
            }
        }
    }
    // Phones (phase 8): one a live member admits over what a replica holds, which then signs an admission and a
    // removal; one b admits, backdated.
    let (mut phones, mut never_phones, mut phone_ops) = (BTreeSet::new(), BTreeSet::new(), vec![]);
    if rng.chance(60) {
        let at = rng.below(replicas.len());
        let members = keys(&replicas[at]);
        let by: Vec<usize> = (0..machines.len()).filter(|m| *m != b && members.contains(&key(&machines[*m]))).collect();
        if !by.is_empty() {
            let by = by[rng.below(by.len())];
            let phone = Machine::random();
            made.push(admit_phone(&mut replicas[at], &machines[by], &phone));
            let log = &replicas[at];
            phone_ops.push(admission(log, &phone, &log.heads(), &Machine::random()));
            phone_ops.push(log.remove(&phone, &log.heads(), &key(&machines[by])).unwrap());
            let mut probe = copy(log);
            assert!(phone_ops.iter().all(|op| probe.add(op) == Err(Refused::Invalid(zerod::mesh::log::PHONE_OP))));
            phones.insert(key(&phone));
            trace.push(format!("r{at}: m{by} admits a phone"));
        }
    }
    if rng.chance(40) {
        let phone = Machine::random();
        let heads = old.heads();
        let (_, admitter) = shake(&phone, &machines[b]);
        let op = old.admit(&machines[b], &heads, &phone_record(&phone, &old.id(&heads).unwrap()), &admitter).unwrap();
        replicas[0].add(&op).unwrap();
        made.push(op);
        never_phones.insert(key(&phone));
        trace.push("b admits a phone, backdated".into());
    }
    if !b_removed {
        let op = base.remove(&machines[remover], &base.heads(), &key(&machines[b])).unwrap();
        replicas[0].add(&op).unwrap();
        made.push(op);
        others_remove.insert(key(&machines[b]));
        trace.push(format!("r0: m{remover} removes b, over the start"));
    }
    if !attacked.iter().any(|a| *a) {
        for op in &attack {
            replicas[0].add(op).unwrap();
        }
        trace.push("r0 takes b's ops".into());
    }
    settle(&mut replicas);
    let shuffled = shuffled(&base, &made, &mut rng);
    let b = key(&machines[b]);
    History {
        machines: machines.into_iter().chain([x]).collect(),
        b,
        replicas,
        shuffled,
        never,
        never_ops,
        never_removes,
        others_remove,
        phones,
        never_phones,
        phone_ops,
        trace,
    }
}

fn phone_keys(log: &Log) -> BTreeSet<[u8; 32]> {
    log.phones().iter().map(|p| p.signing).collect()
}

/// What fails in one history, if anything.
fn broken(history: &History) -> Option<String> {
    let all: Vec<&Log> = history.replicas.iter().chain([&history.shuffled]).collect();
    let members = keys(all[0]);
    if let Some(at) = all.iter().position(|log| keys(log) != members) {
        let names = |log: &Log| -> Vec<String> {
            let k = keys(log);
            history.machines.iter().enumerate().filter(|(_, m)| k.contains(&key(m))).map(|(i, _)| format!("m{i}")).collect()
        };
        return Some(format!(
            "replica {at} has other members: {:?} vs {:?} (counts {:?})",
            names(all[at]),
            names(all[0]),
            all.iter().map(|l| l.count()).collect::<Vec<_>>()
        ));
    }
    if let Some(at) = all.iter().position(|log| log.heads().is_empty()) {
        return Some(format!("replica {at} has no heads"));
    }
    for (at, log) in all.iter().enumerate() {
        let mut probe = copy(log);
        let heads = log.heads();
        if history.never_ops.iter().any(|op| probe.add(op).is_ok_and(|hash| heads.contains(&hash))) {
            return Some(format!("replica {at} has a never-member's op as a head"));
        }
    }
    if members.contains(&history.b) {
        return Some("b, removed, is a member".into());
    }
    let phones = phone_keys(all[0]);
    if let Some(at) = all.iter().position(|log| phone_keys(log) != phones) {
        return Some(format!("replica {at} has other phones"));
    }
    if phones.iter().any(|p| members.contains(p)) || history.phones.iter().any(|p| members.contains(p)) {
        return Some("a phone is a member".into());
    }
    if !phones.is_subset(&history.phones) || history.never_phones.iter().any(|p| phones.contains(p)) {
        return Some("a phone no member admitted is a phone".into());
    }
    for (at, log) in all.iter().enumerate() {
        let mut probe = copy(log);
        // Refused where it was made (history); here its parents may be ops that went late since, never sent.
        if history.phone_ops.iter().any(|op| probe.add(op).is_ok()) {
            return Some(format!("replica {at} took an op a phone signed"));
        }
    }
    if let Some(never) = history.never.iter().find(|k| members.contains(*k)) {
        return Some(format!("a never-member is a member: {:?}", &never[..4]));
    }
    if history.never_removes.iter().any(|k| !members.contains(k) && !history.others_remove.contains(k)) {
        return Some("a never-member's removal removed a member".into());
    }
    let live: Vec<&Machine> = history.machines.iter().filter(|m| members.contains(&key(m))).collect();
    for (at, member) in live.iter().enumerate() {
        let remover = live[(at + 1) % live.len()];
        let mut log = copy(&history.replicas[0]);
        let fresh = Machine::random();
        if let Err(refused) = log.add(&admission(&log, member, &log.heads(), &fresh)) {
            return Some(format!("member {at} can't admit: {refused:?}"));
        }
        let removal = log.remove(remover, &log.heads(), &key(member)).unwrap();
        if let Err(refused) = log.add(&removal) {
            return Some(format!("member {at} can't be removed: {refused:?}"));
        }
        let expected: BTreeSet<[u8; 32]> = members.iter().copied().chain([key(&fresh)]).filter(|k| *k != key(member)).collect();
        if keys(&log) != expected {
            return Some(format!("member {at}'s admission or its removal by the next didn't count"));
        }
        let (mut log, phone) = (copy(&history.replicas[0]), Machine::random());
        admit_phone(&mut log, member, &phone);
        if keys(&log) != members || !phone_keys(&log).contains(&key(&phone)) {
            return Some(format!("member {at}'s admission of a phone didn't count as a phone's"));
        }
        log.add(&log.remove(remover, &log.heads(), &key(&phone)).unwrap()).unwrap();
        if phone_keys(&log).contains(&key(&phone)) {
            return Some(format!("a phone member {at} admitted wasn't removed by the next"));
        }
    }
    None
}

/// 60 histories by default; `ZERO_MESH_HISTORIES=160` (or more) for a longer run.
#[test]
fn every_history_keeps_the_membership_invariants() {
    let histories: u64 = std::env::var("ZERO_MESH_HISTORIES").ok().and_then(|n| n.parse().ok()).unwrap_or(60);
    let failures: Vec<String> = (0..histories)
        .filter_map(|seed| {
            let history = history(seed);
            broken(&history).map(|why| format!("seed {seed}: {why}\n  {}", history.trace.join("; ")))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {histories} histories break:\n{}",
        failures.len(),
        failures.iter().take(6).cloned().collect::<Vec<_>>().join("\n")
    );
}
