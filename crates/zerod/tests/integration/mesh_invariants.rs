//! The membership log's invariants over many small histories (mesh/log.rs): a seeded enumerator, no dependency. Each
//! history has 3-4 members; a removed member b's backdated ops (a join bringing in never-members, an admission, a
//! removal); the never-members' ops over them; and honest ops by members over what each replica holds. Replicas
//! take them in different orders, then sync. After that, at every replica and at one that takes every op shuffled:
//! the same members, heads, every member can admit and its admission counts, every member can be removed by another
//! and the removal counts, and a never-member changes nothing. Only fake machines; keys are random, the history's
//! shape is the seed's.

use std::collections::BTreeSet;

use crate::mesh_log::{admission, copy, join, keys, network, sync};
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
    replicas: Vec<Log>,
    shuffled: Log,
    /// Never-members: brought in only by b's backdated join, or admitted by b or by one of them.
    never: BTreeSet<[u8; 32]>,
    /// Who a never-member's removal names, and who an op by anyone else removes.
    never_removes: BTreeSet<[u8; 32]>,
    others_remove: BTreeSet<[u8; 32]>,
    trace: Vec<String>,
}

fn history(seed: u64) -> History {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let count = 3 + rng.below(2);
    let mut machines: Vec<Machine> = (0..count).map(|_| Machine::random()).collect();
    let base = network(&machines.iter().collect::<Vec<_>>());
    let b = 1 + rng.below(count - 1);
    let mut trace = vec![format!("{count} members, b = m{b}")];
    let (mut never, mut never_removes, mut others_remove) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());

    // b's backdated ops, over the log before anyone removed it, and the never-members' over those.
    let x = Machine::random();
    let at_x = network(&[&x]);
    let mut backdated = copy(&base);
    let mut attack: Vec<Vec<u8>> = at_x.ops().map(<[u8]>::to_vec).collect();
    sync(&mut backdated, &at_x);
    let joined = join(&machines[b], &base, &x, &at_x);
    backdated.add(&joined).unwrap();
    attack.push(joined);
    never.insert(key(&x));
    trace.push("b joins x".into());
    let t = (0..count).filter(|at| *at != b).nth(rng.below(count - 1)).unwrap();
    let removes_t = backdated.remove(&x, &backdated.heads(), &key(&machines[t])).unwrap();
    never_removes.insert(key(&machines[t]));
    trace.push(format!("x removes m{t}"));
    if rng.chance(50) {
        let z = Machine::random();
        let op = admission(&backdated, &x, &backdated.heads(), &z);
        never.insert(key(&z));
        trace.push("x admits z".into());
        attack.push(op);
    }
    attack.push(removes_t.clone());
    if rng.chance(40) {
        let y = Machine::random();
        attack.push(admission(&base, &machines[b], &base.heads(), &y));
        never.insert(key(&y));
        trace.push("b admits y, backdated".into());
    }
    if rng.chance(30) {
        let u = (0..count).filter(|at| *at != b && *at != t).nth(rng.below(count - 2)).unwrap();
        attack.push(base.remove(&machines[b], &base.heads(), &key(&machines[u])).unwrap());
        others_remove.insert(key(&machines[u]));
        trace.push(format!("b removes m{u}, backdated"));
    }

    // Replicas, each taking steps over what it holds.
    let mut replicas: Vec<Log> = (0..2 + rng.below(2)).map(|_| copy(&base)).collect();
    let mut made: Vec<Vec<u8>> = attack.clone();
    let (mut attacked, mut b_removed) = (vec![false; replicas.len()], false);
    let remover = (0..count).find(|at| *at != b).unwrap();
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
            }
            1 if !b_removed => {
                let by = (0..count).find(|m| *m != b && members.contains(&key(&machines[*m])));
                if let (Some(by), true) = (by, members.contains(&key(&machines[b]))) {
                    // A removal after b's ops: they came first, so they count, x's removal too.
                    if log.ops().any(|op| op == attack[attack.len() - 1].as_slice() || op == removes_t.as_slice()) {
                        never.clear();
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
    History { machines: machines.into_iter().chain([x]).collect(), replicas, shuffled, never, never_removes, others_remove, trace }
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
