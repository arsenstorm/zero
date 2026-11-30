//! Signed config ops (docs/mesh.md, Config): a key's value, or an element added to or removed from a set, written by a
//! member. Each op names the membership log's heads it was made after (its parents), is signed under their id like a
//! log op, and is taken only from a member as those ops have it (`Log::member_at`). It stays apart from the log: a
//! removed machine is told its removal and the log ops before it, never a config op.
//!
//! The last writer wins, by its hybrid logical clock (HLC), and by signing key when two clocks are equal; a set is the
//! same per element. Every machine holding the same ops reads the same, whatever order they came in.
//!
//! Only ops by members now count. With no clock to trust, an op a removed machine backdates looks like one it made
//! while a member, so all its ops fall away at its removal, the earlier ones too: like the log, this fails safe, and a
//! member writes again what it wants kept.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use super::log::{BAD_SIGNATURE, Hash, Log, NOT_A_MEMBER, NOT_AN_OP, Refused};
use super::{Context, Machine, sign, verify};

use Refused::Invalid;

const VERSION: u8 = 1;
/// The kinds, past the log's own (log.rs): a byte at the same place tells the two apart.
const SET: u8 = 0x10;
const ADD: u8 = 0x11;
const REMOVE: u8 = 0x12;

/// What an op writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    /// The key's value.
    Set,
    /// An element into the key's set.
    Add,
    /// An element out of the key's set.
    Remove,
}

/// Whether `op` is a config op, not a log op.
pub fn is_config(op: &[u8]) -> bool {
    op.len() > 1 && op[0] == VERSION && (SET..=REMOVE).contains(&op[1])
}

/// A hybrid logical clock: milliseconds, and a count for writes within one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hlc {
    pub wall: u64,
    pub count: u32,
}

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
        _ => return Err(malformed),
    };
    let count = take(1)?[0] as usize;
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
    // Nothing between the value and the signature.
    if !rest.is_empty() {
        return Err(malformed);
    }
    Ok((Op { write, parents, signer, hlc, key, value, bytes: bytes.to_vec() }, body))
}

/// A machine's config: every op it has taken, and its clock.
#[derive(Default)]
pub struct Config {
    ops: BTreeMap<Hash, Op>,
    clock: Hlc,
}

impl Config {
    /// An op by `me` after this log's heads, its clock after every op seen here and `now` (Unix milliseconds). Not
    /// kept: `write` keeps it.
    pub fn make(&mut self, me: &Machine, log: &Log, write: Write, key: &str, value: &[u8], now: u64) -> Result<Vec<u8>, Refused> {
        let mut parents = log.heads();
        parents.sort();
        let id = log.id(&parents)?;
        let key_length = u8::try_from(key.len()).map_err(|_| Invalid(NOT_AN_OP))?;
        let value_length = u32::try_from(value.len()).map_err(|_| Invalid(NOT_AN_OP))?;
        self.clock = if now > self.clock.wall { Hlc { wall: now, count: 0 } } else { Hlc { count: self.clock.count + 1, ..self.clock } };
        let kind = match write {
            Write::Set => SET,
            Write::Add => ADD,
            Write::Remove => REMOVE,
        };
        let body = [
            &[VERSION, kind, parents.len() as u8][..],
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
    /// its signer a member as they have it. One already held is taken as it is.
    pub fn add(&mut self, log: &Log, bytes: &[u8]) -> Result<Hash, Refused> {
        let (op, body) = parse(bytes)?;
        let id = log.id(&op.parents)?;
        if !verify(&op.signer, Context::Config, &id, &bytes[..body], bytes[body..].try_into().expect("64 bytes")) {
            return Err(Invalid(BAD_SIGNATURE));
        }
        if log.member_at(&op.parents, &op.signer)?.is_none() {
            return Err(Invalid(NOT_A_MEMBER));
        }
        let hash: Hash = Sha256::digest(bytes).into();
        self.clock = self.clock.max(op.hlc);
        self.ops.entry(hash).or_insert(op);
        Ok(hash)
    }

    /// Every op held, to send.
    pub fn ops(&self) -> impl Iterator<Item = &[u8]> {
        self.ops.values().map(|op| op.bytes.as_slice())
    }

    /// The ops that count for `key`, of the kinds `writes`: by members now.
    fn counting<'a>(&'a self, log: &Log, key: &'a str, writes: &'a [Write]) -> impl Iterator<Item = &'a Op> {
        let members: BTreeSet<[u8; 32]> = log.members().into_iter().map(|m| m.signing).collect();
        self.ops.values().filter(move |op| op.key == key && writes.contains(&op.write) && members.contains(&op.signer))
    }

    /// The key's value: the last write, by clock then signer.
    pub fn get(&self, log: &Log, key: &str) -> Option<Vec<u8>> {
        self.counting(log, key, &[Write::Set]).max_by_key(|op| (op.hlc, op.signer)).map(|op| op.value.clone())
    }

    /// The key's set: each element whose last add or remove, by clock then signer, is an add.
    pub fn members(&self, log: &Log, key: &str) -> BTreeSet<Vec<u8>> {
        let mut last: BTreeMap<&[u8], &Op> = BTreeMap::new();
        for op in self.counting(log, key, &[Write::Add, Write::Remove]) {
            let entry = last.entry(&op.value).or_insert(op);
            if (op.hlc, op.signer) > (entry.hlc, entry.signer) {
                *entry = op;
            }
        }
        last.into_iter().filter(|(_, op)| op.write == Write::Add).map(|(element, _)| element.to_vec()).collect()
    }
}
