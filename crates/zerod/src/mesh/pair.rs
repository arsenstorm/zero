//! Pairing (docs/mesh.md): two networks become one. The giver shows a code; the taker dials the giver's X25519 key
//! (from the invite, pinned) and says the code. Over that one Noise session, in this order:
//! 1. The handshake. Each side's identity record, and its network's id, is its own handshake payload (the giver's in
//!    the second message, the taker's with the code in the third), so the record bound is the one whose X25519 key
//!    the handshake proved: a middleman can't hand either side a record of its own.
//!    The taker's first message carries PROLOGUE as its payload (`marked`): what tells a pairing from a link or the
//!    tunnel on the socket they share (tunnel.rs).
//!    The giver says, empty, that it took the code: the taker's user is asked only then, never over a refused code.
//! 2. Both users confirm the check code (the handshake hash's six digits, the same on both screens only with no one
//!    between). No log byte crosses before both have.
//! 3. The logs, the taker's first, each with its machine's own config ops (where it's reached: the lower key dials
//!    the other as soon as both have joined). Each side checks the other's record is a member of the other's log.
//! 4. The join's signatures last, each over a body this side made from its own handshake: the taker's, then the
//!    giver's once the join it completes checks. The giver joins once its signature is sent: lost on the way, the
//!    giver has joined and the taker hasn't. Pairing again mends it: with either log holding the other machine
//!    already, the two are one network on one side, no new join is made, and each takes the other's ops.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use tokio::sync::mpsc;

use super::link::Frames;
use super::log::{Hash, Log, MOST_OP};
use super::{Identity, Machine, MeshId, RECORD};
use crate::noise::{Cipher, Handshake, Joiner, Transport, pieces};

/// How long a code is good for, and how long a pairing may take.
pub const CODE_LIFE: i64 = 5 * 60;
/// Wrong codes tried before every code on offer is burnt: six digits are otherwise guessable in five minutes.
const WRONG_TRIES: u32 = 5;
/// The most ops a side's log may hold here: far over a user's, so only a peer misbehaving reaches it.
pub const MOST_OPS: usize = 100_000;
/// Every pairing handshake's prologue: one made for another protocol (the mesh link, the tunnel) never completes one.
pub const PROLOGUE: &[u8] = b"zero mesh pair v1";

pub const WRONG_CODE: &str = "the code is wrong, used or expired";
pub const NOT_THEIRS: &str = "the record isn't the handshake's own key";
pub const NOT_THE_INVITE: &str = "that isn't the machine in the invite";
pub const CANCELLED: &str = "a user didn't confirm";
pub const BAD_LOG: &str = "their log doesn't hold their record";
pub const BAD_JOIN: &str = "the join doesn't check";
pub const CLOSED: &str = "the link closed";
pub const TOO_LONG: &str = "the pairing took too long";
pub const NOT_A_PAIRING: &str = "that isn't a pairing";
const WAIT: Duration = Duration::from_secs(10);
/// The most config ops a side sends with its log: its own few keys (reach, name).
const MOST_CONFIG: usize = 16;

/// What a code pairs: another Mac (Add device's link, then the check code on both screens), or a phone (its QR,
/// which pins this Mac's key and needs no check code). One never stands for the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Mac,
    Phone,
}

/// The codes on offer, each good once until its time, for what it was offered for.
#[derive(Default)]
pub struct Codes {
    offers: HashMap<String, (i64, Purpose)>,
    wrong: u32,
}

impl Codes {
    pub fn offer(&mut self, purpose: Purpose, now: i64) -> String {
        self.offers.retain(|_, (until, _)| *until > now);
        let code = loop {
            let code = format!("{:06}", u32::from_le_bytes(crate::noise::random()) % 1_000_000);
            if !self.offers.contains_key(&code) {
                break code;
            }
        };
        self.offers.insert(code.clone(), (now + CODE_LIFE, purpose));
        code
    }

    /// Whether a code for `purpose` is on offer: a first message is answered only then.
    pub fn offering(&self, now: i64, purpose: Purpose) -> bool {
        self.offers.values().any(|(until, p)| *until > now && *p == purpose)
    }

    /// Whether the code is on offer for `purpose`, spending it. One for another purpose is a wrong try, and stays.
    pub fn take(&mut self, code: &str, now: i64, purpose: Purpose) -> bool {
        match self.offers.get(code) {
            Some((_, p)) if *p == purpose => self.offers.remove(code).is_some_and(|(until, _)| until > now),
            _ => {
                self.wrong += 1;
                if self.wrong >= WRONG_TRIES {
                    self.offers.clear();
                    self.wrong = 0
                }
                false
            }
        }
    }
}

/// Six digits of the handshake's hash: what both screens show.
pub fn check(hash: &Hash) -> String {
    format!("{:06}", u32::from_le_bytes([hash[0], hash[1], hash[2], hash[3]]) % 1_000_000)
}

/// What a pairing gives each side: the other machine, its network's ops and its own config ops, and the join (none
/// when the two were one network on one side already), to take in that order: their ops, the join, their config.
#[derive(Debug)]
pub struct Paired {
    pub them: Identity,
    pub theirs: Vec<Vec<u8>>,
    pub config: Vec<Vec<u8>>,
    pub join: Option<Vec<u8>>,
}

/// Whether a first message is a pairing's: its 32-byte ephemeral key, then PROLOGUE.
pub fn marked(first: &[u8]) -> bool {
    first.get(32..) == Some(PROLOGUE)
}

const CONFIRM: u8 = 0;
const OP: u8 = 1;
const OPS_DONE: u8 = 2;
const SIGNATURE: u8 = 3;
const CONFIG: u8 = 4;
const ACCEPTED: u8 = 5;

struct Session {
    send: mpsc::Sender<Vec<u8>>,
    frames: mpsc::Receiver<Vec<u8>>,
    sealing: Cipher,
    opening: Cipher,
    joiner: Joiner,
}

impl Session {
    fn new((send, frames): Frames, transport: Transport) -> Session {
        Session { send, frames, sealing: transport.send, opening: transport.receive, joiner: Joiner::default() }
    }

    async fn say(&mut self, kind: u8, body: &[u8]) -> Result<(), &'static str> {
        for frame in pieces(&[&[kind][..], body].concat(), &mut self.sealing).map_err(|_| CLOSED)? {
            self.send.send(frame).await.map_err(|_| CLOSED)?
        }
        Ok(())
    }

    async fn hear(&mut self) -> Result<(u8, Vec<u8>), &'static str> {
        loop {
            let frame = self.frames.recv().await.ok_or(CLOSED)?;
            if let Some(message) = self.joiner.add(&frame, &mut self.opening).map_err(|_| CLOSED)? {
                let (&kind, body) = message.split_first().ok_or(CLOSED)?;
                return Ok((kind, body.to_vec()));
            }
        }
    }

    /// Both users' word: this one's said, the other's heard. Nothing else is read or said before it.
    /// The other's word is heard even when this one's couldn't be said: its no may be waiting, sent as it closed.
    async fn confirm(&mut self, ours: bool) -> Result<(), &'static str> {
        let said = self.say(CONFIRM, &[u8::from(ours)]).await;
        if !ours || self.hear().await != Ok((CONFIRM, vec![1])) {
            return Err(CANCELLED);
        }
        said
    }

    async fn send_log(&mut self, log: &Log, config: &[Vec<u8>]) -> Result<(), &'static str> {
        for op in log.ops() {
            self.say(OP, op).await?
        }
        for op in config {
            self.say(CONFIG, op).await?
        }
        self.say(OPS_DONE, &[]).await
    }

    async fn hear_log(&mut self) -> Result<(Vec<Vec<u8>>, Vec<Vec<u8>>), &'static str> {
        let (mut ops, mut config) = (vec![], vec![]);
        loop {
            match self.hear().await? {
                (OP, op) if ops.len() < MOST_OPS && op.len() <= MOST_OP => ops.push(op),
                (CONFIG, op) if config.len() < MOST_CONFIG && op.len() <= MOST_OP => config.push(op),
                (OPS_DONE, _) => return Ok((ops, config)),
                _ => return Err(BAD_LOG),
            }
        }
    }

    async fn hear_signature(&mut self) -> Result<[u8; 64], &'static str> {
        match self.hear().await? {
            (SIGNATURE, signature) => signature.try_into().map_err(|_| BAD_JOIN),
            _ => Err(BAD_JOIN),
        }
    }
}

/// A handshake payload: the network's id, then the record signed under it.
fn payload(me: &Machine, log: &Log) -> Vec<u8> {
    let id = log.id(&log.heads()).expect("a log's own heads are in it");
    [&id[..], &me.identity(&id)].concat()
}

/// The other side's payload: its id and identity, whose X25519 key must be the one the handshake proved.
fn theirs(payload: &[u8], remote: Option<[u8; 32]>) -> Result<(MeshId, Identity), &'static str> {
    if payload.len() != 32 + RECORD {
        return Err(NOT_THEIRS);
    }
    let id: MeshId = payload[..32].try_into().expect("32 bytes");
    let identity = Identity::open(&id, &payload[32..]).map_err(|_| NOT_THEIRS)?;
    if remote != Some(identity.noise) {
        return Err(NOT_THEIRS);
    }
    Ok((id, identity))
}

/// Their log, as they sent it, holding their identity at the id they said: a log of both, to sign the join from, and
/// whether either log holds the other machine already (one network on one side: no join to make).
fn both(me: &Identity, mine: &Log, ops: &[Vec<u8>], id: &MeshId, identity: &Identity) -> Result<(Log, Vec<Hash>, bool), &'static str> {
    let theirs = ops.split_first().and_then(|(genesis, rest)| {
        let mut log = Log::new(genesis).ok()?;
        rest.iter().try_for_each(|op| log.add(op).map(|_| ())).ok()?;
        Some(log)
    });
    let theirs = theirs.ok_or(BAD_LOG)?;
    if !theirs.members().contains(identity) || theirs.id(&theirs.heads()).ok() != Some(*id) {
        return Err(BAD_LOG);
    }
    let mut both = Log::new(mine.ops().next().expect("a log has its genesis")).map_err(|_| BAD_LOG)?;
    for op in mine.ops().skip(1).chain(ops.iter().map(Vec::as_slice)) {
        both.add(op).map_err(|_| BAD_LOG)?;
    }
    let one = mine.members().contains(identity) || theirs.members().contains(me);
    Ok((both, theirs.heads(), one))
}

/// A handshake message, within WAIT: one that never comes doesn't hold a handshake slot for the pairing's minutes.
async fn first(frames: &mut mpsc::Receiver<Vec<u8>>) -> Result<Vec<u8>, &'static str> {
    tokio::time::timeout(WAIT, frames.recv()).await.ok().flatten().filter(|f| f.len() <= 65535).ok_or(CLOSED)
}

async fn within<T>(pairing: impl Future<Output = Result<T, &'static str>>) -> Result<T, &'static str> {
    tokio::time::timeout(Duration::from_secs(CODE_LIFE as u64), pairing).await.map_err(|_| TOO_LONG)?
}

/// The taker: this machine took `code` for the giver whose X25519 key is `giver`. `confirm` shows the user the check
/// code and the other machine, and gives their word.
/// `config`: this machine's own config ops, sent with its log.
pub async fn take<F: Future<Output = bool>>(
    me: &Machine, log: &Log, config: &[Vec<u8>], giver: &[u8; 32], code: &str, confirm: impl FnOnce(String, Identity) -> F,
    (send, mut frames): Frames,
) -> Result<Paired, &'static str> {
    within(async {
        let mut handshake = Handshake::with_prologue(true, me.noise.clone(), PROLOGUE);
        send.send(handshake.write(PROLOGUE).map_err(|_| CLOSED)?).await.map_err(|_| CLOSED)?;
        let said = handshake.read(&first(&mut frames).await?).map_err(|_| CLOSED)?;
        if handshake.remote() != Some(*giver) {
            return Err(NOT_THE_INVITE);
        }
        let (their_id, them) = theirs(&said, handshake.remote())?;
        let mine = [code.as_bytes(), &payload(me, log)].concat();
        send.send(handshake.write(&mine).map_err(|_| CLOSED)?).await.map_err(|_| CLOSED)?;
        let mut session = Session::new((send, frames), handshake.split().map_err(|_| CLOSED)?);
        if session.hear().await != Ok((ACCEPTED, vec![])) {
            return Err(WRONG_CODE);
        }
        session.confirm(confirm(check(&handshake.hash()), them).await).await?;
        session.send_log(log, config).await?;
        let (ops, config) = session.hear_log().await?;
        let (mut both, their_heads, one) = both(&me.public(), log, &ops, &their_id, &them)?;
        if one {
            return Ok(Paired { them, theirs: ops, config, join: None });
        }
        let body = Log::join_body(&log.heads(), &their_heads, &me.public().signing, &them.signing, &handshake).map_err(|_| BAD_JOIN)?;
        let ours = both.sign_join(me, &body, &handshake).map_err(|_| BAD_JOIN)?;
        session.say(SIGNATURE, &ours).await?;
        let join = Log::join(&body, &ours, &session.hear_signature().await?);
        both.add(&join).map_err(|_| BAD_JOIN)?;
        Ok(Paired { them, theirs: ops, config, join: Some(join) })
    })
    .await
}

/// The giver: this machine showed a code, which `take_code` spends.
pub async fn give<F: Future<Output = bool>>(
    me: &Machine, log: &Log, config: &[Vec<u8>], take_code: impl FnOnce(&str) -> bool, confirm: impl FnOnce(String, Identity) -> F,
    (send, mut frames): Frames,
) -> Result<Paired, &'static str> {
    let opening = first(&mut frames).await?;
    give_after(me, log, config, take_code, confirm, &opening, (send, frames)).await
}

/// The same, its first frame read already (by a socket that tells a pairing from a link and the tunnel, `marked`).
pub async fn give_after<F: Future<Output = bool>>(
    me: &Machine, log: &Log, config: &[Vec<u8>], take_code: impl FnOnce(&str) -> bool, confirm: impl FnOnce(String, Identity) -> F,
    opening: &[u8], (send, mut frames): Frames,
) -> Result<Paired, &'static str> {
    within(async {
        let mut handshake = Handshake::with_prologue(false, me.noise.clone(), PROLOGUE);
        if opening.len() > 65535 || handshake.read(opening).map_err(|_| NOT_A_PAIRING)? != PROLOGUE {
            return Err(NOT_A_PAIRING);
        }
        send.send(handshake.write(&payload(me, log)).map_err(|_| CLOSED)?).await.map_err(|_| CLOSED)?;
        let said = handshake.read(&first(&mut frames).await?).map_err(|_| CLOSED)?;
        let (code, said) = said.split_at(said.len().min(6));
        if !take_code(std::str::from_utf8(code).unwrap_or("")) {
            return Err(WRONG_CODE);
        }
        let (their_id, them) = theirs(said, handshake.remote())?;
        let mut session = Session::new((send, frames), handshake.split().map_err(|_| CLOSED)?);
        session.say(ACCEPTED, &[]).await?;
        session.confirm(confirm(check(&handshake.hash()), them).await).await?;
        let (ops, their_config) = session.hear_log().await?;
        session.send_log(log, config).await?;
        let (mut both, their_heads, one) = both(&me.public(), log, &ops, &their_id, &them)?;
        if one {
            return Ok(Paired { them, theirs: ops, config: their_config, join: None });
        }
        let body = Log::join_body(&their_heads, &log.heads(), &them.signing, &me.public().signing, &handshake).map_err(|_| BAD_JOIN)?;
        let ours = both.sign_join(me, &body, &handshake).map_err(|_| BAD_JOIN)?;
        // Theirs first, checked in the join it completes: only then is ours released.
        let join = Log::join(&body, &session.hear_signature().await?, &ours);
        both.add(&join).map_err(|_| BAD_JOIN)?;
        session.say(SIGNATURE, &ours).await?;
        Ok(Paired { them, theirs: ops, config: their_config, join: Some(join) })
    })
    .await
}
