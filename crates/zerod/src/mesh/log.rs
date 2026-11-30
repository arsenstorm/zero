//! The membership log (docs/mesh.md, Membership): ops that each name the hashes of the ops they follow, each signed
//! by the member that made it. A network starts with a genesis; a member admits a machine over a finished handshake
//! on its key; two networks become one by a join both pairing machines sign; any member removes any member.
//!
//! Members are folded in two passes, the second never feeding the first:
//! 1. When an op is added: its parents must be one network, its signatures check, and its signer (a removal's target
//!    too) is known as its own ancestors have it: admitted, removed or not. Every op that passes is kept, whoever
//!    made it and whatever this machine had heard when it came (none waits on who is a member), so two machines that
//!    hold the same ops read the same members, whatever order they came in.
//! 2. When members are read: a removal counts unless it follows a removal of its author that counts (made after its
//!    author's removal). An admission or join counts only if its signer is a member through ops that count, and the
//!    op comes before every removal of its signer that counts. One concurrent with its signer's removal, or
//!    backdated past it, counts for nothing, so a removed machine admits and joins no one. Members are those of the
//!    network that holds this log's own genesis: another network's ops are bytes kept until a join that counts
//!    connects them.
//!
//! What it can't tell apart: with no clock, a removal backdated by a removed machine looks like one made at the same
//! time as its own removal. Two machines removing each other at once are both removed, so a removed machine can
//! still remove others by backdating, and so can machines it brings in by an admission or join that doesn't count.
//! It fails safe (docs/mesh.md): they can wreck the network, never admit, join or read anything new, and never
//! bring a removed machine back.
//!
//! What it doesn't bound yet: every op that checks is kept, so a removed machine's ops sent through a member that
//! hasn't heard of its removal are kept for good (a link refuses it once the member has). A checkpoint will.
//!
//! Each op is signed under its network's id, a function of its parents: a genesis's own id, a join's hash for the
//! ops after it, and one id made of several when an op follows heads of more than one (a member that hasn't seen a
//! join yet, two joins at once). A join is signed under one id made of both sides'.

use std::collections::{BTreeSet, HashMap, HashSet};

use sha2::{Digest, Sha256};

use super::{Context, Identity, Machine, MeshId, RECORD, admitting, sign, verify};
use crate::noise::Handshake;

pub type Hash = [u8; 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// An op it follows isn't here yet: not refused for good, it can be added once they are.
    ParentsMissing,
    Invalid(&'static str),
}

use Refused::Invalid;

pub const NOT_AN_OP: &str = "not an op";
pub const TOO_MANY_PARENTS: &str = "more heads than an op can follow";

/// The most parents an op names, and so the most heads a log may have and still be followed.
pub const MOST_PARENTS: usize = u16::MAX as usize;
/// The biggest op can be (a join's: two parent lists, three keys, two signatures): what a peer sends of a log is
/// refused bigger than this.
pub const MOST_OP: usize = 2 + 2 * (2 + 32 * MOST_PARENTS) + 3 * 32 + 2 * 64;
pub const BAD_SIGNATURE: &str = "a signature that doesn't check";
pub const BAD_RECORD: &str = "an identity record that doesn't check";
pub const NOT_A_MEMBER: &str = "not a member";
pub const KEY_TWICE: &str = "a key already in the network";
pub const ONE_NETWORK: &str = "both sides of the join are one network";
pub const NOT_ONE_NETWORK: &str = "its parents are in networks that never joined";
pub const NOT_PROVED: &str = "no finished handshake proved that key";
pub const PHONE_OP: &str = "a phone signs no op";

const VERSION: u8 = 1;
const GENESIS: u8 = 0;
const ADMIT: u8 = 1;
const JOIN: u8 = 2;
const REMOVE: u8 = 3;

fn sha256(parts: &[&[u8]]) -> Hash {
    parts.iter().fold(Sha256::new(), |hash, part| hash.chain_update(part)).finalize().into()
}

fn genesis_id(signing: &[u8; 32], nonce: &[u8; 32]) -> MeshId {
    sha256(&[b"zero mesh genesis", signing, nonce])
}

fn join_id(taker: &MeshId, giver: &MeshId) -> MeshId {
    sha256(&[b"zero mesh join", taker, giver])
}

/// An op's body as read: its fixed layout only, to find the keys that sign it. Nothing in it is acted on before its
/// signatures check.
enum Parsed<'a> {
    Genesis { nonce: [u8; 32], record: &'a [u8] },
    Admit { parents: Vec<Hash>, author: [u8; 32], record: &'a [u8] },
    Remove { parents: Vec<Hash>, author: [u8; 32], target: [u8; 32] },
    Join { taker_parents: Vec<Hash>, giver_parents: Vec<Hash>, taker: [u8; 32], giver: [u8; 32], handshake: Hash },
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], Refused> {
        let piece = self.bytes.get(self.at..self.at + count).ok_or(Invalid(NOT_AN_OP))?;
        self.at += count;
        Ok(piece)
    }

    fn key(&mut self) -> Result<[u8; 32], Refused> {
        Ok(self.take(32)?.try_into().expect("32 bytes"))
    }

    /// At least one, in ascending order with none twice: one way to write a set, so one op has one hash.
    fn parents(&mut self) -> Result<Vec<Hash>, Refused> {
        let count = u16::from_be_bytes(self.take(2)?.try_into().expect("2 bytes")) as usize;
        let parents = (0..count).map(|_| self.key()).collect::<Result<Vec<_>, _>>()?;
        if count == 0 || parents.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(Invalid(NOT_AN_OP));
        }
        Ok(parents)
    }
}

/// The body read, its length, and how many signatures follow it.
fn read(bytes: &[u8]) -> Result<(Parsed<'_>, usize, usize), Refused> {
    let mut r = Reader { bytes, at: 0 };
    if r.take(1)?[0] != VERSION {
        return Err(Invalid(NOT_AN_OP));
    }
    let (parsed, signers) = match r.take(1)?[0] {
        GENESIS => (Parsed::Genesis { nonce: r.key()?, record: r.take(RECORD)? }, 1),
        ADMIT => {
            let (parents, author, record) = (r.parents()?, r.key()?, r.take(RECORD)?);
            // The handshake's hash: the admitter's word that it proved the key, under its signature.
            r.key()?;
            (Parsed::Admit { parents, author, record }, 1)
        }
        REMOVE => (Parsed::Remove { parents: r.parents()?, author: r.key()?, target: r.key()? }, 1),
        JOIN => {
            let (taker_parents, giver_parents) = (r.parents()?, r.parents()?);
            (Parsed::Join { taker_parents, giver_parents, taker: r.key()?, giver: r.key()?, handshake: r.key()? }, 2)
        }
        _ => return Err(Invalid(NOT_AN_OP)),
    };
    Ok((parsed, r.at, signers))
}

/// The parents as an op writes them, or none past MOST_PARENTS (a count that would wrap).
fn parents_bytes(parents: &[Hash]) -> Result<Vec<u8>, Refused> {
    let mut parents = parents.to_vec();
    parents.sort();
    parents.dedup();
    let count = u16::try_from(parents.len()).map_err(|_| Invalid(TOO_MANY_PARENTS))?;
    Ok([count.to_be_bytes().to_vec(), parents.concat()].concat())
}

/// What a network's members are, as some ops have it: every identity admitted, and every key removed.
#[derive(Clone, Default, Debug, PartialEq)]
struct View {
    ids: BTreeSet<Identity>,
    removed: BTreeSet<[u8; 32]>,
}

impl View {
    fn union(&mut self, other: &View) {
        self.ids.extend(other.ids.iter().copied());
        self.removed.extend(other.removed.iter().copied());
    }

    fn shares_key(&self, identity: &Identity) -> bool {
        self.ids.iter().any(|i| i.signing == identity.signing || i.noise == identity.noise)
    }

    /// A member, as the fold has it: known, the one identity with its X25519 key too (two admitted at once with one
    /// key are neither), not removed.
    fn member(&self, key: &[u8; 32]) -> Option<Identity> {
        self.known(key).filter(|identity| self.ids.iter().filter(|i| i.noise == identity.noise).count() == 1 && !self.removed.contains(key))
    }

    /// The one identity with signing key `key`, removed or not: the first pass's standing. Not read by X25519 key: a
    /// record naming another machine's X25519 key needs only its own signing key, so a machine never a member could
    /// make one, and here it would hide that machine (audit 4, A4-1). A signing key only its holder can put in a record.
    fn known(&self, key: &[u8; 32]) -> Option<Identity> {
        let mut with = self.ids.iter().filter(|i| i.signing == *key);
        let identity = *with.next()?;
        with.next().is_none().then_some(identity)
    }

    fn members(&self) -> BTreeSet<Identity> {
        self.ids.iter().filter(|i| self.member(&i.signing).is_some()).copied().collect()
    }
}

/// One network as the second pass has it: the genesis ops it holds, and its view.
#[derive(Clone, Debug)]
struct Group {
    roots: BTreeSet<Hash>,
    view: View,
}

/// Groups that share a genesis are one network: one group.
fn merge(groups: impl IntoIterator<Item = Group>) -> Vec<Group> {
    let mut out: Vec<Group> = vec![];
    for mut group in groups {
        let (same, rest): (Vec<Group>, Vec<Group>) = out.into_iter().partition(|g| !g.roots.is_disjoint(&group.roots));
        for g in same {
            group.roots.extend(g.roots);
            group.view.union(&g.view);
        }
        out = rest;
        out.push(group);
    }
    out
}

enum Effect {
    Genesis(Identity),
    Admit { author: [u8; 32], identity: Identity },
    Remove { author: [u8; 32], target: [u8; 32] },
    Join { taker: [u8; 32], giver: [u8; 32], taker_parents: Vec<Hash>, giver_parents: Vec<Hash> },
}

struct Op {
    hash: Hash,
    bytes: Vec<u8>,
    effect: Effect,
    parents: Vec<Hash>,
    /// Every op it follows, and itself.
    ancestors: HashSet<Hash>,
    /// The latest genesis and join ops it follows (or is), none of them before another.
    frontier: BTreeSet<Hash>,
    /// A genesis's id, a join's hash: the id of the ops after it.
    id: MeshId,
    /// The genesis ops of its network, as the first pass has it.
    roots: BTreeSet<Hash>,
    /// The first pass's view once it's taken.
    view: View,
}

/// One machine's copy of the log. ponytail: every op keeps its ancestors and a view, and members() folds the whole
/// log again: quadratic, fine for the tens of machines and hundreds of ops a user has; an index when it isn't.
pub struct Log {
    ops: Vec<Op>,
    index: HashMap<Hash, usize>,
    root: Hash,
    /// The removals that count (`counts`), worked out once per change to the log.
    counted: std::sync::OnceLock<HashSet<Hash>>,
    /// The second pass's view (`fold`), worked out once per change to the log.
    folded: std::sync::OnceLock<View>,
}

impl Log {
    /// A new network of one: its genesis op.
    pub fn genesis(machine: &Machine) -> Vec<u8> {
        let nonce: [u8; 32] = crate::noise::random();
        let id = genesis_id(&machine.public().signing, &nonce);
        let body = [&[VERSION, GENESIS][..], &nonce, &machine.identity(&id)].concat();
        [body.clone(), sign(&machine.signing, Context::Op, &id, &body).to_vec()].concat()
    }

    /// A machine's log, from its own network's genesis: whose members it reads.
    pub fn new(genesis: &[u8]) -> Result<Log, Refused> {
        let mut log = Log { ops: vec![], index: HashMap::new(), root: [0; 32], counted: Default::default(), folded: Default::default() };
        log.root = log.add(genesis)?;
        Ok(log)
    }

    /// Its own network's genesis op: which network it is.
    pub fn root(&self) -> Hash {
        self.root
    }

    fn op(&self, hash: &Hash) -> Result<&Op, Refused> {
        self.index.get(hash).map(|at| &self.ops[*at]).ok_or(Refused::ParentsMissing)
    }

    fn view_of(&self, parents: &[Hash]) -> Result<View, Refused> {
        let mut view = View::default();
        for parent in parents {
            view.union(&self.op(parent)?.view)
        }
        Ok(view)
    }

    fn ancestors_of(&self, parents: &[Hash]) -> Result<HashSet<Hash>, Refused> {
        let mut ancestors = HashSet::new();
        for parent in parents {
            ancestors.extend(self.op(parent)?.ancestors.iter().copied())
        }
        Ok(ancestors)
    }

    /// The genesis ops of the one network `parents` are in: networks become one only by a join, so parents in two that
    /// never joined are refused (an op there would let one network's members act on the other's).
    fn network_of(&self, parents: &[Hash]) -> Result<BTreeSet<Hash>, Refused> {
        let mut networks: Vec<BTreeSet<Hash>> = vec![];
        for parent in parents {
            let mut roots = self.op(parent)?.roots.clone();
            let (same, rest): (Vec<_>, Vec<_>) = networks.into_iter().partition(|n| !n.is_disjoint(&roots));
            same.into_iter().for_each(|n| roots.extend(n));
            networks = rest;
            networks.push(roots);
        }
        match networks.len() {
            1 => Ok(networks.pop().expect("one")),
            _ => Err(Invalid(NOT_ONE_NETWORK)),
        }
    }

    fn frontier(&self, parents: &[Hash]) -> Result<BTreeSet<Hash>, Refused> {
        let mut all = BTreeSet::new();
        for parent in parents {
            all.extend(self.op(parent)?.frontier.iter().copied())
        }
        let before = |d: &Hash, e: &Hash| d != e && self.ops[self.index[e]].ancestors.contains(d);
        Ok(all.iter().filter(|d| !all.iter().any(|e| before(d, e))).copied().collect())
    }

    /// The id an op after `parents` is signed under.
    pub fn id(&self, parents: &[Hash]) -> Result<MeshId, Refused> {
        let mut ids: Vec<MeshId> = self.frontier(parents)?.iter().map(|d| self.ops[self.index[d]].id).collect();
        ids.sort();
        Ok(match ids.as_slice() {
            [one] => *one,
            many => sha256(&[&b"zero mesh ids"[..], &many.concat()]),
        })
    }

    /// Whether a removal counts: no removal of its author that counts comes before it (one made after its author's
    /// removal counts for nothing, as an admission then admits no one). Every other op counts here; whether an
    /// admission or join does is the fold's.
    fn counts(&self, op: &Op) -> bool {
        !matches!(op.effect, Effect::Remove { .. }) || self.counted().contains(&op.hash)
    }

    fn counted(&self) -> &HashSet<Hash> {
        self.counted.get_or_init(|| self.counting())
    }

    /// The removals that count: each op after the ops it follows, so whether an earlier removal of its author counts
    /// is known.
    fn counting(&self) -> HashSet<Hash> {
        let mut counted: Vec<(&Op, [u8; 32])> = vec![];
        for op in &self.ops {
            if let Effect::Remove { author, target } = op.effect
                && !counted.iter().any(|(r, t)| *t == author && op.ancestors.contains(&r.hash))
            {
                counted.push((op, target));
            }
        }
        counted.into_iter().map(|(op, _)| op.hash).collect()
    }

    /// A removal of `target` that counts, if one is here.
    fn removal_of(&self, target: &[u8; 32]) -> Option<&Op> {
        self.ops.iter().find(|op| matches!(op.effect, Effect::Remove { target: t, .. } if t == *target) && self.counts(op))
    }

    /// Whether a removal of `signer` that counts is here, and doesn't follow `op` (an op not yet here follows none).
    fn removed_after(&self, signer: &[u8; 32], op: Option<&Hash>) -> bool {
        self.ops.iter().any(|r| {
            matches!(r.effect, Effect::Remove { target, .. } if target == *signer)
                && op.is_none_or(|op| !r.ancestors.contains(op))
                && self.counts(r)
        })
    }

    /// Whether an op counts for nothing, for good: an admission or a join by one removed here whose removal doesn't
    /// follow it, or by one never a member (`never`), as more ops only remove more; a removal that doesn't count
    /// (`counts`), which reads only its own ancestors. A removed machine's removals concurrent with its removal count.
    fn late(&self, op: &Op) -> bool {
        let off = |signer: &[u8; 32]| self.removed_after(signer, Some(&op.hash)) || self.never(signer);
        match &op.effect {
            Effect::Admit { author, .. } => off(author),
            Effect::Join { taker, giver, .. } => off(taker) || off(giver),
            Effect::Remove { .. } => !self.counts(op),
            Effect::Genesis(_) => false,
        }
    }

    /// Whether `signer` was never a member here (not in the fold's ids): one only a removed machine brought in, whose
    /// ops are no more heads than the removed machine's (audit 4, A4-1). Another network's ops before a join that
    /// counts are no one's here either; a join sends them, as ops it follows.
    fn never(&self, signer: &[u8; 32]) -> bool {
        !self.fold().ids.iter().any(|i| i.signing == *signer)
    }

    /// The latest ops of this log's own network: what a new op follows. Not an op by a machine never a member here
    /// (`never`), nor by a machine removed here that its removal doesn't follow: it counts for nothing, a removal by it too (the removal counts, being in the log), and a
    /// removed machine could make any number of them, each one more head for every op after to name. Nor a removal
    /// that doesn't count (`counts`): an op over it would have its target removed in the first pass, not in the fold. An op a member
    /// made after one is a head as any, and an op only such late ops follow is still one: two machines that remove
    /// each other leave their removals' parents as the heads.
    pub fn heads(&self) -> Vec<Hash> {
        let late = |op: &Op| match &op.effect {
            Effect::Remove { author, .. } => self.removed_after(author, Some(&op.hash)) || self.never(author) || !self.counts(op),
            _ => self.late(op),
        };
        let counting: Vec<&Op> = self.ops.iter().filter(|op| !late(op)).collect();
        let followed: HashSet<&Hash> = counting.iter().flat_map(|op| &op.parents).collect();
        let mut heads: Vec<Hash> =
            counting.iter().filter(|op| !followed.contains(&op.hash) && op.ancestors.contains(&self.root)).map(|op| op.hash).collect();
        heads.sort();
        heads
    }

    /// What an envelope is sealed after (seal.rs): the heads, and one removal of each machine removed here that the
    /// heads don't follow a removal of (a removed machine's late removal of a member, which no head follows). So an
    /// envelope says every removal its sealer knew of, and a value is stale only for one it didn't (`removed_since`).
    pub fn sealed_after(&self) -> Vec<Hash> {
        let mut parents = self.heads();
        let covered = self.covered(&parents).unwrap_or_default();
        for target in self.removed() {
            if !covered.contains(&target)
                && let Some(removal) = self.removal_of(&target)
            {
                parents.push(removal.hash)
            }
        }
        parents.sort();
        parents
    }

    /// Every machine removed here that was ever a member as the second pass has it. One a removed machine admitted
    /// after its removal, or brought in by a join that doesn't count, never was, nor read anything a member sealed.
    fn removed(&self) -> BTreeSet<[u8; 32]> {
        let view = self.fold();
        view.ids.iter().map(|i| i.signing).filter(|key| view.removed.contains(key)).collect()
    }

    /// The machines a removal (one that counts) of which the ops `parents` follow.
    fn covered(&self, parents: &[Hash]) -> Result<BTreeSet<[u8; 32]>, Refused> {
        let known = self.ancestors_of(parents)?;
        Ok(known
            .iter()
            .map(|hash| &self.ops[self.index[hash]])
            .filter_map(|op| match op.effect {
                Effect::Remove { target, .. } if self.counts(op) => Some(target),
                _ => None,
            })
            .collect())
    }

    /// Every op, as it travels, each after the ops it follows. Not one that counts for nothing (`late`), unless an op
    /// sent follows it: one this machine took before it heard of the removal, which a member's op then named.
    pub fn ops(&self) -> impl Iterator<Item = &[u8]> {
        self.ops_naming(&[])
    }

    /// `ops`, and the ops `named` (by a config op or an envelope this machine sends with them) and those before.
    pub fn ops_naming(&self, named: &[Hash]) -> impl Iterator<Item = &[u8]> {
        let named = named.iter().filter_map(|hash| self.op(hash).ok());
        let sent: HashSet<Hash> =
            self.ops.iter().filter(|op| !self.late(op)).chain(named).flat_map(|op| op.ancestors.iter().copied()).collect();
        self.ops.iter().filter(move |op| sent.contains(&op.hash)).map(|op| op.bytes.as_slice())
    }

    /// Drops the ops added since the log held `count` of them: a change its node couldn't save, undone (node.rs).
    pub fn truncate(&mut self, count: usize) {
        for op in self.ops.drain(count.max(1)..) {
            self.index.remove(&op.hash);
        }
        self.counted = Default::default();
        self.folded = Default::default();
    }

    /// How many ops the log holds.
    pub fn count(&self) -> usize {
        self.ops.len()
    }

    /// An op, kept once its signatures and the first pass check, whoever made it and whenever: none waits on who is a
    /// member, so whether an op is here never turns on what this machine had heard when it came. The second pass alone
    /// decides what counts. One already here is taken again as it is.
    pub fn add(&mut self, bytes: &[u8]) -> Result<Hash, Refused> {
        let (_, length, _) = read(bytes)?;
        let hash = sha256(&[&bytes[..length]]);
        if !self.index.contains_key(&hash) {
            self.insert(bytes, hash)?;
        }
        Ok(hash)
    }

    /// Every op held, late ones too, each after the ops it follows: what a node keeps (`ops` is what it sends).
    pub fn all(&self) -> impl Iterator<Item = &[u8]> {
        self.ops.iter().map(|op| op.bytes.as_slice())
    }

    fn insert(&mut self, bytes: &[u8], hash: Hash) -> Result<(), Refused> {
        let (parsed, length, signers) = read(bytes)?;
        let (body, signatures) = bytes.split_at(length);
        if signatures.len() != 64 * signers {
            return Err(Invalid(NOT_AN_OP));
        }
        let signature = |at: usize| -> [u8; 64] { signatures[64 * at..64 * (at + 1)].try_into().expect("64 bytes") };
        let checks = |key: &[u8; 32], id: &MeshId, at: usize| verify(key, Context::Op, id, body, &signature(at));
        let (effect, parents, view, frontier, id, roots) = match parsed {
            Parsed::Genesis { nonce, record } => {
                let id = genesis_id(record[1..33].try_into().expect("32 bytes"), &nonce);
                let identity = Identity::open(&id, record).map_err(|_| Invalid(BAD_RECORD))?;
                if !checks(&identity.signing, &id, 0) {
                    return Err(Invalid(BAD_SIGNATURE));
                }
                let view = View { ids: [identity].into(), removed: BTreeSet::new() };
                (Effect::Genesis(identity), vec![], view, BTreeSet::from([hash]), id, BTreeSet::from([hash]))
            }
            Parsed::Admit { parents, author, record } => {
                let (mut view, id, roots) = (self.view_of(&parents)?, self.id(&parents)?, self.network_of(&parents)?);
                if !checks(&author, &id, 0) {
                    return Err(Invalid(BAD_SIGNATURE));
                }
                let identity = Identity::open_member(&id, record).map_err(|_| Invalid(BAD_RECORD))?;
                match view.known(&author) {
                    None => return Err(Invalid(NOT_A_MEMBER)),
                    Some(author) if author.phone => return Err(Invalid(PHONE_OP)),
                    Some(_) => {}
                }
                if view.shares_key(&identity) {
                    return Err(Invalid(KEY_TWICE));
                }
                view.ids.insert(identity);
                let frontier = self.frontier(&parents)?;
                (Effect::Admit { author, identity }, parents, view, frontier, [0; 32], roots)
            }
            Parsed::Remove { parents, author, target } => {
                let (view, id, roots) = (self.view_of(&parents)?, self.id(&parents)?, self.network_of(&parents)?);
                if !checks(&author, &id, 0) {
                    return Err(Invalid(BAD_SIGNATURE));
                }
                if view.known(&author).is_none() || view.known(&target).is_none() {
                    return Err(Invalid(NOT_A_MEMBER));
                }
                if view.known(&author).is_some_and(|a| a.phone) {
                    return Err(Invalid(PHONE_OP));
                }
                let frontier = self.frontier(&parents)?;
                (Effect::Remove { author, target }, parents, view, frontier, [0; 32], roots)
            }
            Parsed::Join { taker_parents, giver_parents, taker, giver, .. } => {
                let (taking, giving) = (self.view_of(&taker_parents)?, self.view_of(&giver_parents)?);
                let (taking_roots, giving_roots) = (self.network_of(&taker_parents)?, self.network_of(&giver_parents)?);
                let id = join_id(&self.id(&taker_parents)?, &self.id(&giver_parents)?);
                if !checks(&taker, &id, 0) || !checks(&giver, &id, 1) {
                    return Err(Invalid(BAD_SIGNATURE));
                }
                if !taking_roots.is_disjoint(&giving_roots) {
                    return Err(Invalid(ONE_NETWORK));
                }
                let (taker_is, giver_is) = (taking.known(&taker), giving.known(&giver));
                if taker_is.is_none() || giver_is.is_none() {
                    return Err(Invalid(NOT_A_MEMBER));
                }
                if taker_is.is_some_and(|t| t.phone) || giver_is.is_some_and(|g| g.phone) {
                    return Err(Invalid(PHONE_OP));
                }
                if taking.ids.iter().any(|i| giving.shares_key(i)) {
                    return Err(Invalid(KEY_TWICE));
                }
                let mut view = taking;
                view.union(&giving);
                let parents: Vec<Hash> = taker_parents.iter().chain(&giver_parents).copied().collect::<BTreeSet<_>>().into_iter().collect();
                let roots = taking_roots.union(&giving_roots).copied().collect();
                (Effect::Join { taker, giver, taker_parents, giver_parents }, parents, view, BTreeSet::from([hash]), hash, roots)
            }
        };
        let mut ancestors = self.ancestors_of(&parents)?;
        ancestors.insert(hash);
        self.index.insert(hash, self.ops.len());
        self.ops.push(Op { hash, bytes: bytes.to_vec(), effect, parents, ancestors, frontier, id, roots, view });
        self.counted = Default::default();
        self.folded = Default::default();
        Ok(())
    }

    /// The Macs of this log's own network, the second pass: what links, config, secrets and pairing read. Never a
    /// phone (`phones`).
    pub fn members(&self) -> BTreeSet<Identity> {
        self.fold().members().into_iter().filter(|m| !m.phone).collect()
    }

    /// The phones of this log's own network, the second pass: light members, served at a phone's grant.
    pub fn phones(&self) -> BTreeSet<Identity> {
        self.fold().members().into_iter().filter(|m| m.phone).collect()
    }

    /// The removals that count, each as it travels with the id it's signed under (its parents'), and its target: what
    /// a phone is shown (mesh/phone.rs), which checks each against the members' keys it holds, with no log.
    pub fn removals(&self) -> Vec<([u8; 32], Vec<u8>, MeshId)> {
        let ever = self.ever();
        (self.ops.iter())
            .filter(|op| self.counts(op) && matches!(op.effect, Effect::Remove { author, target } if ever(&author) && ever(&target)))
            .filter_map(|op| match op.effect {
                Effect::Remove { target, .. } => Some((target, op.bytes.clone(), self.id(&op.parents).ok()?)),
                _ => None,
            })
            .collect()
    }

    /// Whether a signing key is one of a machine ever a member here, either side of every join.
    fn ever(&self) -> impl Fn(&[u8; 32]) -> bool + '_ {
        let ids = &self.fold().ids;
        move |key| ids.iter().any(|i| i.signing == *key)
    }

    /// The ops that brought this network's Macs in, each with the id it's signed under: every genesis and admission
    /// of a Mac, every join, of the machines ever members here. What a phone takes a Mac it's told of by (mesh/phone.rs):
    /// its keys from its own signed record, and a signed link to a Mac it holds already. Never a phone's admission.
    pub fn introductions(&self) -> Vec<(Vec<u8>, MeshId)> {
        let ever = self.ever();
        (self.ops.iter())
            .filter_map(|op| {
                let id = match &op.effect {
                    Effect::Genesis(identity) if ever(&identity.signing) => op.id,
                    Effect::Admit { author, identity } if !identity.phone && ever(author) && ever(&identity.signing) => {
                        self.id(&op.parents).ok()?
                    }
                    Effect::Join { taker, giver, taker_parents, giver_parents } if ever(taker) && ever(giver) => {
                        join_id(&self.id(taker_parents).ok()?, &self.id(giver_parents).ok()?)
                    }
                    _ => return None,
                };
                Some((op.bytes.clone(), id))
            })
            .collect()
    }

    /// Every Mac and phone that was a member here and is removed: what a phone is told, and whose old tunnel
    /// pairing goes (mesh/phone.rs).
    pub fn removed_members(&self) -> BTreeSet<Identity> {
        let view = self.fold();
        view.ids.iter().filter(|i| view.removed.contains(&i.signing)).copied().collect()
    }

    /// The second pass: this log's own network, every machine that was ever a member and the removals.
    fn fold(&self) -> &View {
        self.folded.get_or_init(|| self.folding())
    }

    fn folding(&self) -> View {
        let counted = self.counted();
        let counts = |op: &Op| counted.contains(&op.hash);
        // Whether an op by `signer` comes before every removal of it.
        let before_removals = |signer: &[u8; 32], op: &Hash| {
            self.ops
                .iter()
                .all(|r| !matches!(r.effect, Effect::Remove { target, .. } if target == *signer) || r.ancestors.contains(op) || !counts(r))
        };
        let mut groups: Vec<Vec<Group>> = Vec::with_capacity(self.ops.len());
        for op in &self.ops {
            let after = |parents: &[Hash]| merge(parents.iter().flat_map(|p| groups[self.index[p]].iter().cloned()));
            let mut next = after(&op.parents);
            match &op.effect {
                Effect::Genesis(identity) => {
                    next.push(Group { roots: [op.hash].into(), view: View { ids: [*identity].into(), removed: BTreeSet::new() } })
                }
                Effect::Admit { author, identity } => {
                    if before_removals(author, &op.hash) {
                        next.iter_mut().filter(|g| g.view.member(author).is_some()).for_each(|g| {
                            g.view.ids.insert(*identity);
                        })
                    }
                }
                Effect::Remove { target, .. } => {
                    if counts(op) {
                        next.iter_mut().for_each(|g| {
                            g.view.removed.insert(*target);
                        })
                    }
                }
                Effect::Join { taker, giver, taker_parents, giver_parents } => {
                    if before_removals(taker, &op.hash) && before_removals(giver, &op.hash) {
                        let taking: Vec<Group> = after(taker_parents).into_iter().filter(|g| g.view.member(taker).is_some()).collect();
                        let giving: Vec<Group> = after(giver_parents).into_iter().filter(|g| g.view.member(giver).is_some()).collect();
                        if !taking.is_empty() && !giving.is_empty() {
                            // One group holding both sides' genesis ops: merged in, the two networks are one.
                            let mut joined = Group { roots: BTreeSet::new(), view: View::default() };
                            for g in taking.into_iter().chain(giving) {
                                joined.roots.extend(g.roots);
                                joined.view.union(&g.view);
                            }
                            next = merge(next.into_iter().chain([joined]));
                        }
                    }
                }
            }
            groups.push(next);
        }
        let all = merge(groups.into_iter().flatten());
        all.into_iter().find(|g| g.roots.contains(&self.root)).map(|g| g.view).unwrap_or_default()
    }

    /// The member with signing key `key` as the ops `parents` name have it (the first pass): what a signed thing
    /// outside the log (an envelope, a config op) is checked against, by the log ops it names.
    pub fn member_at(&self, parents: &[Hash], key: &[u8; 32]) -> Result<Option<Identity>, Refused> {
        Ok(self.view_of(parents)?.known(key).filter(|m| !m.phone))
    }

    /// Whether this log holds the removal of a machine that was a member, and the ops `parents` follow no removal of
    /// it: something sealed after `parents` reached every member then, and one of them, or one admitted since and
    /// given it, may be removed now. One that never was a member (a removed machine admitted it late) read nothing.
    pub fn removed_since(&self, parents: &[Hash]) -> Result<bool, Refused> {
        let covered = self.covered(parents)?;
        Ok(self.removed().iter().any(|target| !covered.contains(target)))
    }

    /// How many machines that were members and are removed here the ops `parents` follow a removal of: an envelope
    /// sealed after more of them (store.rs) is newer than one sealed after fewer, whatever their generations. A
    /// removed machine's removals of machines it admitted late count for nothing.
    pub fn removals_before(&self, parents: &[Hash]) -> Result<usize, Refused> {
        let covered = self.covered(parents)?;
        Ok(self.removed().intersection(&covered).count())
    }

    /// What a machine removed from this network is told when it comes back (link.rs): the removals of it and every op
    /// before them, so it can check them. From those it may learn the public keys of members added since it left;
    /// nothing after its removal. None for a member, or a key this network never removed. The machine is found by the
    /// signing key of a record the fold admitted with its X25519 key, never a record no counted admission holds (anyone
    /// can sign one naming that key, audit 4).
    pub fn removal(&self, noise: &[u8; 32]) -> Option<Vec<Vec<u8>>> {
        if self.members().iter().any(|m| m.noise == *noise) {
            return None;
        }
        let view = self.fold();
        // Not a phone's: one holds no log, and is told its removal on its own link (mesh/phone.rs).
        let signing: BTreeSet<[u8; 32]> =
            (view.ids.iter()).filter(|i| !i.phone && i.noise == *noise && view.removed.contains(&i.signing)).map(|i| i.signing).collect();
        let removals: Vec<&Op> = self
            .ops
            .iter()
            .filter(|op| {
                op.ancestors.contains(&self.root) && matches!(op.effect, Effect::Remove { target, .. } if signing.contains(&target))
            })
            .collect();
        if removals.is_empty() {
            return None;
        }
        Some(self.ops.iter().filter(|op| removals.iter().any(|r| r.ancestors.contains(&op.hash))).map(|op| op.bytes.clone()).collect())
    }

    /// An admission of `record` by `me`, over the finished handshake that proved its key.
    pub fn admit(&self, me: &Machine, parents: &[Hash], record: &[u8], handshake: &Handshake) -> Result<Vec<u8>, Refused> {
        let id = self.id(parents)?;
        let (_, shaken) = admitting(&id, record, handshake).map_err(|_| Invalid(NOT_PROVED))?;
        let body = [&[VERSION, ADMIT][..], &parents_bytes(parents)?, &me.public().signing, record, &shaken].concat();
        Ok([body.clone(), sign(&me.signing, Context::Op, &id, &body).to_vec()].concat())
    }

    pub fn remove(&self, me: &Machine, parents: &[Hash], target: &[u8; 32]) -> Result<Vec<u8>, Refused> {
        let id = self.id(parents)?;
        let body = [&[VERSION, REMOVE][..], &parents_bytes(parents)?, &me.public().signing, target].concat();
        Ok([body.clone(), sign(&me.signing, Context::Op, &id, &body).to_vec()].concat())
    }

    /// What both pairing machines sign to join their networks: the taker's (the machine that took the code) heads,
    /// the giver's, their signing keys, and their handshake's hash. Made the same on both sides.
    pub fn join_body(
        taker_parents: &[Hash], giver_parents: &[Hash], taker: &[u8; 32], giver: &[u8; 32], handshake: &Handshake,
    ) -> Result<Vec<u8>, Refused> {
        let (taking, giving) = (parents_bytes(taker_parents)?, parents_bytes(giver_parents)?);
        Ok([&[VERSION, JOIN][..], &taking, &giving, taker, giver, &handshake.hash()].concat())
    }

    /// `me`'s signature on a join, once this log holds both networks: only over the finished handshake named in it,
    /// whose remote key is the other signer's X25519 key in the other network.
    pub fn sign_join(&self, me: &Machine, body: &[u8], handshake: &Handshake) -> Result<[u8; 64], Refused> {
        let (Parsed::Join { taker_parents, giver_parents, taker, giver, handshake: named }, length, _) = read(body)? else {
            return Err(Invalid(NOT_AN_OP));
        };
        if length != body.len() || !handshake.done() || named != handshake.hash() {
            return Err(Invalid(NOT_PROVED));
        }
        let mine = me.public().signing;
        let (other, side) = if mine == taker {
            (giver, &giver_parents)
        } else if mine == giver {
            (taker, &taker_parents)
        } else {
            return Err(Invalid(NOT_A_MEMBER));
        };
        let other = self.view_of(side)?.known(&other).ok_or(Invalid(NOT_A_MEMBER))?;
        if handshake.remote() != Some(other.noise) {
            return Err(Invalid(NOT_PROVED));
        }
        let id = join_id(&self.id(&taker_parents)?, &self.id(&giver_parents)?);
        Ok(sign(&me.signing, Context::Op, &id, body))
    }

    pub fn join(body: &[u8], taker: &[u8; 64], giver: &[u8; 64]) -> Vec<u8> {
        [body, taker, giver].concat()
    }
}
