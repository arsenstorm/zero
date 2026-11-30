//! Signed config ops (docs/mesh.md, Config): a key's value, or an element added to or removed from a set, written by a
//! member. Each op names the membership log's heads it was made after (its parents), is signed under their id like a
//! log op, and is taken only from a member as those ops have it (`Log::member_at`). It stays apart from the log: a
//! removed machine is told its removal and the log ops before it, never a config op.
//!
//! The last writer wins, by its hybrid logical clock (HLC), and by signing key when two clocks are equal; a set is the
//! same per element. Every machine holding the same ops reads the same, whatever order they came in.
//!
//! Only ops by members now count. With no clock to trust, an op a removed machine backdates looks like one it made
//! while a member, so its ops fall away at its removal. What it set is kept by the member that removes it: in the same
//! step it adopts (`adopt`) each winning op that would stop counting, an op of its own naming the adopted op's hash.
//! An adopted op counts while an adopter is a member, and still ranks by its own clock and signer, so the winners are
//! the same as before the removal. A backdated op the remover never saw is never adopted, and never counts. Two
//! members removing one machine at once adopt the same ops: no conflict.
//!
//! An op by a machine that isn't a member now, and that no member's adoption names, is neither kept nor sent on: it
//! waits, a bounded few, for an adoption that may come after it. Nor does any op move this machine's clock but
//! those that count, and none whose wall clock is past MOST_SKEW from now.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use sha2::{Digest, Sha256};

use super::log::{BAD_SIGNATURE, Hash, Log, NOT_A_MEMBER, NOT_AN_OP, Refused, TOO_MANY_PARENTS};
use super::{Context, Machine, sign, verify};

use Refused::Invalid;

const VERSION: u8 = 1;
/// The kinds, past the log's own (log.rs): a byte at the same place tells the two apart.
const SET: u8 = 0x10;
const ADD: u8 = 0x11;
const REMOVE: u8 = 0x12;
const ADOPT: u8 = 0x13;
/// Ops by machines not members now, waiting for an adoption, at most, and their bytes: past either the oldest go
/// first (the adopter, which sends its adoption with the removal, sends the op again with each full send, on a change
/// and every REFRESH rounds, node.rs; an adoption that comes first lets the op in as it comes). Bytes too, as one op
/// can be big (a pad is one key).
const MOST_WAITING: usize = 1024;
const MOST_WAITING_BYTES: usize = 1 << 20;
/// How far past now an op's wall clock may be and still move this machine's clock (milliseconds).
pub const MOST_SKEW: u64 = 60_000;

pub const LAST_CLOCK: &str = "the clock can't go further";
pub const NOT_ITS_MACHINE: &str = "another machine's own key";

/// A key of one machine's own (its name, where it's reached, whether it runs agents): `machine/<its signing key in
/// hex>/<name>`. Only that machine writes it (`checked`); its remover's adoption keeps its last value, as any key's.
pub fn machine_key(signing: &[u8; 32], name: &str) -> String {
    format!("machine/{}/{name}", signing.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// What an op writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    /// The key's value.
    Set,
    /// An element into the key's set.
    Add,
    /// An element out of the key's set.
    Remove,
    /// Another op kept counting (its hash the value) after its signer's removal.
    Adopt,
}

/// Whether `op` is a config op, not a log op.
pub fn is_config(op: &[u8]) -> bool {
    op.len() > 1 && op[0] == VERSION && (SET..=ADOPT).contains(&op[1])
}

/// A hybrid logical clock: milliseconds, and a count for writes within one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hlc {
    pub wall: u64,
    pub count: u32,
}

/// Each key's winning op (`None`) and each set element's (`Some`), with its hash.
type Winners<'a> = BTreeMap<(&'a str, Option<&'a [u8]>), (&'a Hash, &'a Op)>;

#[derive(Clone)]
struct Op {
    write: Write,
    parents: Vec<Hash>,
    signer: [u8; 32],
    hlc: Hlc,
    key: String,
    value: Vec<u8>,
    bytes: Vec<u8>,
}

fn parse(bytes: &[u8]) -> Result<(Op, usize), Refused> {
    let malformed = Invalid(NOT_AN_OP);
    let body = bytes.len().checked_sub(64).ok_or(malformed)?;
    let mut rest = &bytes[..body];
    let mut take = |count: usize| -> Result<&[u8], Refused> {
        let (piece, after) = rest.split_at_checked(count).ok_or(malformed)?;
        rest = after;
        Ok(piece)
    };
    let [version, kind] = take(2)?.try_into().expect("2 bytes");
    let write = match kind {
        SET if version == VERSION => Write::Set,
        ADD if version == VERSION => Write::Add,
        REMOVE if version == VERSION => Write::Remove,
        ADOPT if version == VERSION => Write::Adopt,
        _ => return Err(malformed),
    };
    let count = u16::from_be_bytes(take(2)?.try_into().expect("2 bytes")) as usize;
    let parents: Vec<Hash> = take(32 * count)?.chunks(32).map(|p| p.try_into().expect("32 bytes")).collect();
    // One way to write the parents: some, each once, in order.
    if count == 0 || parents.windows(2).any(|w| w[0] >= w[1]) {
        return Err(malformed);
    }
    let signer: [u8; 32] = take(32)?.try_into().expect("32 bytes");
    let wall = u64::from_be_bytes(take(8)?.try_into().expect("8 bytes"));
    let hlc = Hlc { wall, count: u32::from_be_bytes(take(4)?.try_into().expect("4 bytes")) };
    let key_length = take(1)?[0] as usize;
    let key = std::str::from_utf8(take(key_length)?).map_err(|_| malformed)?.to_string();
    let value_length = u32::from_be_bytes(take(4)?.try_into().expect("4 bytes")) as usize;
    let value = take(value_length)?.to_vec();
    if write == Write::Adopt && value.len() != 32 {
        return Err(malformed);
    }
    // Nothing between the value and the signature.
    if !rest.is_empty() {
        return Err(malformed);
    }
    Ok((Op { write, parents, signer, hlc, key, value, bytes: bytes.to_vec() }, body))
}

/// A machine's config: every op it has taken, the ops waiting for an adoption, and its clock.
#[derive(Clone, Default)]
pub struct Config {
    ops: BTreeMap<Hash, Op>,
    /// Oldest first.
    waiting: VecDeque<(Hash, Op)>,
    clock: Hlc,
    edits: u64,
}

impl Config {
    /// An op by `me` after this log's heads, its clock after every op seen here and `now` (Unix milliseconds). Not
    /// kept: `write` keeps it.
    pub fn make(&mut self, me: &Machine, log: &Log, write: Write, key: &str, value: &[u8], now: u64) -> Result<Vec<u8>, Refused> {
        let mut parents = log.heads();
        parents.sort();
        let id = log.id(&parents)?;
        let key_length = u8::try_from(key.len()).map_err(|_| Invalid(NOT_AN_OP))?;
        let count = u16::try_from(parents.len()).map_err(|_| Invalid(TOO_MANY_PARENTS))?;
        let value_length = u32::try_from(value.len()).map_err(|_| Invalid(NOT_AN_OP))?;
        let members = Self::current(log);
        let seen = self
            .ops
            .iter()
            .filter(|(hash, op)| op.hlc.wall <= now.saturating_add(MOST_SKEW) && self.counts(hash, op, &members))
            .map(|(_, op)| op.hlc)
            .fold(self.clock, Hlc::max);
        self.clock = match (now > seen.wall, seen.count.checked_add(1), seen.wall.checked_add(1)) {
            (true, _, _) => Hlc { wall: now, count: 0 },
            (false, Some(count), _) => Hlc { count, ..seen },
            (false, None, Some(wall)) => Hlc { wall, count: 0 },
            (false, None, None) => return Err(Invalid(LAST_CLOCK)),
        };
        let kind = match write {
            Write::Set => SET,
            Write::Add => ADD,
            Write::Remove => REMOVE,
            Write::Adopt => ADOPT,
        };
        let body = [
            &[VERSION, kind][..],
            &count.to_be_bytes(),
            &parents.concat(),
            &me.public().signing,
            &self.clock.wall.to_be_bytes(),
            &self.clock.count.to_be_bytes(),
            &[key_length],
            key.as_bytes(),
            &value_length.to_be_bytes(),
            value,
        ]
        .concat();
        Ok([body.clone(), sign(&me.signing, Context::Config, &id, &body).to_vec()].concat())
    }

    /// An op by `me`, kept here: what it sends the others.
    pub fn write(&mut self, me: &Machine, log: &Log, write: Write, key: &str, value: &[u8], now: u64) -> Result<Vec<u8>, Refused> {
        let op = self.make(me, log, write, key, value, now)?;
        self.add(log, &op)?;
        Ok(op)
    }

    /// An op from anyone, checked before anything in it is used: its log ops held here, its signature under their id,
    /// its signer a member as they have it. One already held is taken as it is. One whose signer isn't a member now
    /// waits for an adoption (none past MOST_WAITING or MOST_WAITING_BYTES); an adoption by a member brings in the op it names.
    pub fn add(&mut self, log: &Log, bytes: &[u8]) -> Result<Hash, Refused> {
        let (hash, op) = Self::checked(log, bytes)?;
        if self.ops.contains_key(&hash) {
            return Ok(hash);
        }
        let members = Self::current(log);
        if !self.counts(&hash, &op, &members) {
            if !self.waiting.iter().any(|(waiting, _)| *waiting == hash) {
                self.waiting.push_back((hash, op));
            }
            while self.waiting.len() > MOST_WAITING || self.waiting.iter().map(|(_, op)| op.bytes.len()).sum::<usize>() > MOST_WAITING_BYTES
            {
                self.waiting.pop_front();
            }
            return Ok(hash);
        }
        if op.write == Write::Adopt
            && let Ok(adopted) = Hash::try_from(op.value.as_slice())
            && let Some(at) = self.waiting.iter().position(|(waiting, _)| *waiting == adopted)
            && let Some((_, waited)) = self.waiting.remove(at)
        {
            self.ops.insert(adopted, waited);
        }
        self.ops.insert(hash, op);
        self.compact();
        // Dropped at once (its signer's later op held), it changed nothing.
        if self.ops.contains_key(&hash) {
            self.edits += 1;
        }
        Ok(hash)
    }

    /// Drops each op its signer replaced: a later op of theirs held for the same key (the same element, in a set).
    /// Never an adoption, nor an op one names, so what a remover kept stays whole. The winners stay as they were: of
    /// two ops by one signer the later wins wherever both count, and neither counts where neither is adopted. An op
    /// dropped here before its adoption came is taken again from the adopter's next full send (node.rs).
    pub fn compact(&mut self) {
        let adopted: BTreeSet<&[u8]> = self.ops.values().filter(|op| op.write == Write::Adopt).map(|op| op.value.as_slice()).collect();
        let slot = |op: &Op| (op.signer, op.key.clone(), (op.write != Write::Set).then(|| op.value.clone()));
        let mut latest: BTreeMap<_, Hlc> = BTreeMap::new();
        for op in self.ops.values().filter(|op| op.write != Write::Adopt) {
            let at = latest.entry(slot(op)).or_insert(op.hlc);
            *at = (*at).max(op.hlc);
        }
        let replaced: Vec<Hash> = (self.ops.iter())
            .filter(|(hash, op)| op.write != Write::Adopt && !adopted.contains(hash.as_slice()) && latest[&slot(op)] > op.hlc)
            .map(|(hash, _)| *hash)
            .collect();
        for hash in replaced {
            self.ops.remove(&hash);
        }
    }

    /// How many ops `add` kept: one that replaces another leaves the count of ops held as it was.
    pub fn edits(&self) -> u64 {
        self.edits
    }

    /// An op this machine held before (a node's folder, node.rs), checked as `add` does, kept whether it counts
    /// now or not: never left waiting.
    pub fn keep(&mut self, log: &Log, bytes: &[u8]) -> Result<Hash, Refused> {
        let (hash, op) = Self::checked(log, bytes)?;
        self.ops.entry(hash).or_insert(op);
        Ok(hash)
    }

    fn checked(log: &Log, bytes: &[u8]) -> Result<(Hash, Op), Refused> {
        let (op, body) = parse(bytes)?;
        let id = log.id(&op.parents)?;
        if !verify(&op.signer, Context::Config, &id, &bytes[..body], bytes[body..].try_into().expect("64 bytes")) {
            return Err(Invalid(BAD_SIGNATURE));
        }
        if log.member_at(&op.parents, &op.signer)?.is_none() {
            return Err(Invalid(NOT_A_MEMBER));
        }
        if op.write != Write::Adopt && op.key.starts_with("machine/") && !op.key.starts_with(&machine_key(&op.signer, "")) {
            return Err(Invalid(NOT_ITS_MACHINE));
        }
        Ok((Sha256::digest(bytes).into(), op))
    }

    /// The signer an op says it's by, and the log ops it names, unchecked: what a node sends with the op
    /// (`Log::ops_naming`, node.rs), so the receiver can check it.
    pub fn named(bytes: &[u8]) -> Option<([u8; 32], Vec<Hash>)> {
        parse(bytes).ok().map(|(op, _)| (op.signer, op.parents))
    }

    /// The ops winning for `signing`'s own keys (`machine/<k>/…`): what a machine says of itself as it pairs.
    pub fn own(&self, log: &Log, signing: &[u8; 32]) -> Vec<Vec<u8>> {
        let prefix = machine_key(signing, "");
        let winners = self.winners(&Self::current(log));
        winners.into_iter().filter(|((key, _), _)| key.starts_with(&prefix)).map(|(_, (_, op))| op.bytes.clone()).collect()
    }

    /// Every op held, to send.
    pub fn ops(&self) -> impl Iterator<Item = &[u8]> {
        self.ops.values().map(|op| op.bytes.as_slice())
    }

    /// Whether an op counts with `members`: its signer one, or an adopter of it one.
    // ponytail: scans every op for adoptions, O(ops²) per read; index adoptions by hash if configs grow.
    fn counts(&self, hash: &Hash, op: &Op, members: &BTreeSet<[u8; 32]>) -> bool {
        members.contains(&op.signer) || self.ops.values().any(|a| a.write == Write::Adopt && a.value == hash && members.contains(&a.signer))
    }

    /// The winning op for each key's value (`None`) and each set element (`Some`), among those that count with
    /// `members`: the last by clock, then signer.
    fn winners(&self, members: &BTreeSet<[u8; 32]>) -> Winners<'_> {
        let mut winners = Winners::new();
        for (hash, op) in &self.ops {
            if op.write == Write::Adopt || !self.counts(hash, op, members) {
                continue;
            }
            let slot = (op.key.as_str(), (op.write != Write::Set).then_some(op.value.as_slice()));
            let winner = winners.entry(slot).or_insert((hash, op));
            if (op.hlc, op.signer) > (winner.1.hlc, winner.1.signer) {
                *winner = (hash, op);
            }
        }
        winners
    }

    fn current(log: &Log) -> BTreeSet<[u8; 32]> {
        log.members().into_iter().map(|m| m.signing).collect()
    }

    /// The key's value.
    pub fn get(&self, log: &Log, key: &str) -> Option<Vec<u8>> {
        self.winners(&Self::current(log)).get(&(key, None)).map(|(_, op)| op.value.clone())
    }

    /// Each key under `prefix` that holds a value, with it (the prefix taken off).
    pub fn values(&self, log: &Log, prefix: &str) -> BTreeMap<String, Vec<u8>> {
        (self.winners(&Self::current(log)).into_iter())
            .filter(|((_, element), _)| element.is_none())
            .filter_map(|((key, _), (_, op))| Some((key.strip_prefix(prefix)?.to_string(), op.value.clone())))
            .collect()
    }

    /// The key's set: each element whose winning op is an add.
    pub fn members(&self, log: &Log, key: &str) -> BTreeSet<Vec<u8>> {
        self.winners(&Self::current(log))
            .into_iter()
            .filter(|((k, element), (_, op))| *k == key && element.is_some() && op.write == Write::Add)
            .map(|(_, (_, op))| op.value.clone())
            .collect()
    }

    /// The adoptions `me` makes as it removes `removed`, kept here, to send with the removal: one for each op winning
    /// before it that stops counting after. `log` may hold the removal already, or not yet (a node makes them first,
    /// after the heads before it, so a crash before the removal is saved can't lose them).
    pub fn adopt(&mut self, me: &Machine, log: &Log, removed: &[u8; 32], now: u64) -> Result<Vec<Vec<u8>>, Refused> {
        let after: BTreeSet<[u8; 32]> = Self::current(log).into_iter().filter(|member| member != removed).collect();
        let before: BTreeSet<[u8; 32]> = after.iter().copied().chain([*removed]).collect();
        let adopting: Vec<(String, Hash)> = self
            .winners(&before)
            .into_values()
            .filter(|(hash, op)| !self.counts(hash, op, &after))
            .map(|(hash, op)| (op.key.clone(), *hash))
            .collect();
        adopting.into_iter().map(|(key, hash)| self.write(me, log, Write::Adopt, &key, &hash, now)).collect()
    }
}
