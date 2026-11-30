//! Sealed envelopes (docs/mesh.md, Security): a secret for one member, sealed to its X25519 key and signed by the
//! member that sends it, so the relay and any machine but the recipient see nothing of it, and no one outside the
//! network can make one. Every member gets its own (no levels); after a removal, a rotation seals the new value to
//! the members left.
//!
//! The seal is HPKE (RFC 9180), base mode, single shot: DHKEM(X25519, HKDF-SHA256), HKDF-SHA256, ChaCha20Poly1305,
//! CryptoKit's `HPKE.Ciphersuite.Curve25519_SHA256_ChachaPoly`, so a phone opens one natively. It's the `hpke`
//! crate's (on the same x25519-dalek and chacha20poly1305 as noise.rs); its tests check it against the RFC's own
//! vector (A.2.1), one sealed by OpenSSL and one sealed by CryptoKit.
//!
//! An envelope names the log ops it was sealed after (the sender's heads, and the removals they don't follow:
//! `Log::sealed_after`): it's signed under their id, and only a
//! machine whose log holds them takes it. Checked in order before anything in it is used: the signature, the sender
//! a member now, this machine the recipient; then it's opened, its HPKE info binding the header (mesh id, sender,
//! recipient, the secret's name and generation) once more.

use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::rand_core::{CryptoRng, RngCore, impls};
use hpke::{Deserializable, Kem, OpModeR, OpModeS, Serializable, single_shot_open, single_shot_seal};

use super::log::{BAD_SIGNATURE, Hash, Log, NOT_A_MEMBER, Refused};
use super::{Context, Identity, Machine, MeshId, sign, verify};
use crate::noise;

use Refused::Invalid;

pub const NOT_AN_ENVELOPE: &str = "not an envelope";
pub const NOT_FOR_ME: &str = "an envelope for another machine";
pub const DOESNT_OPEN: &str = "an envelope that doesn't open";
pub const NOT_SEALED: &str = "an envelope that couldn't be sealed (too many heads, or a name too long)";

type Dhkem = X25519HkdfSha256;

/// The keying material of a seal's ephemeral key, handed to HPKE as its RNG: its encapsulation draws exactly these
/// 32 bytes once (`Kem::gen_keypair`, then DeriveKeyPair), so a known-answer test can give RFC 9180's own. Any other
/// draw (an `hpke` that draws differently) gets zeros and marks the seal wrong, and the seal is thrown away.
struct Ikm {
    bytes: Option<[u8; 32]>,
    wrong: bool,
}

impl RngCore for Ikm {
    fn next_u32(&mut self) -> u32 {
        impls::next_u32_via_fill(self)
    }

    fn next_u64(&mut self) -> u64 {
        impls::next_u64_via_fill(self)
    }

    fn fill_bytes(&mut self, out: &mut [u8]) {
        match self.bytes.take() {
            Some(bytes) if out.len() == bytes.len() => out.copy_from_slice(&bytes),
            _ => {
                out.fill(0);
                self.wrong = true
            }
        }
    }
}

impl CryptoRng for Ikm {}

/// HPKE's SealBase, sequence 0: the encapsulated key, then the ciphertext. `ikm` is new for every seal
/// (`noise::random`); only a test gives its own.
pub fn hpke_seal(recipient: &[u8; 32], info: &[u8], aad: &[u8], plain: &[u8], ikm: [u8; 32]) -> Option<Vec<u8>> {
    let recipient = <Dhkem as Kem>::PublicKey::from_bytes(recipient).ok()?;
    let mut ikm = Ikm { bytes: Some(ikm), wrong: false };
    let (enc, sealed) =
        single_shot_seal::<ChaCha20Poly1305, HkdfSha256, Dhkem, _>(&OpModeS::Base, &recipient, info, plain, aad, &mut ikm).ok()?;
    // Drawn exactly once, as it should be: otherwise the ephemeral key isn't the one given.
    (!ikm.wrong && ikm.bytes.is_none()).then(|| [&enc.to_bytes()[..], &sealed].concat())
}

/// HPKE's OpenBase, sequence 0.
pub fn hpke_open(me: &noise::Key, info: &[u8], aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    let enc = <Dhkem as Kem>::EncappedKey::from_bytes(sealed.get(..32)?).ok()?;
    let key = <Dhkem as Kem>::PrivateKey::from_bytes(&me.bytes()).ok()?;
    single_shot_open::<ChaCha20Poly1305, HkdfSha256, Dhkem>(&OpModeR::Base, &key, &enc, info, &sealed[32..], aad).ok()
}

const VERSION: u8 = 1;

/// A secret as its recipient has it, once its envelope checks and opens.
#[derive(Debug, PartialEq)]
pub struct Opened {
    pub sender: Identity,
    pub name: String,
    /// Each rotation's one more than the last: the newest is the value.
    pub generation: u64,
    pub value: Vec<u8>,
    /// The log's heads it was sealed after: a removal they don't follow may have left with it (store.rs, `stale`).
    pub parents: Vec<Hash>,
}

/// The envelope's header: what the signature and the HPKE info both bind.
fn header(parents: &[Hash], sender: &[u8; 32], recipient: &[u8; 32], name: &str, generation: u64) -> Option<Vec<u8>> {
    let name_length = u8::try_from(name.len()).ok()?;
    let mut parents = parents.to_vec();
    parents.sort();
    parents.dedup();
    let count = u16::try_from(parents.len()).ok().filter(|c| *c > 0)?;
    Some(
        [
            &[VERSION][..],
            &count.to_be_bytes(),
            &parents.concat(),
            sender,
            recipient,
            &[name_length],
            name.as_bytes(),
            &generation.to_be_bytes(),
        ]
        .concat(),
    )
}

fn info(id: &MeshId, header: &[u8]) -> Vec<u8> {
    [&b"zero mesh envelope"[..], id, header].concat()
}

/// `value`, the secret `name` at `generation`, for the member `to`, after this log's heads.
pub fn seal(me: &Machine, log: &Log, to: &Identity, name: &str, generation: u64, value: &[u8]) -> Option<Vec<u8>> {
    let parents = log.sealed_after();
    let id = log.id(&parents).ok()?;
    let header = header(&parents, &me.public().signing, &to.noise, name, generation)?;
    let body = [header.clone(), hpke_seal(&to.noise, &info(&id, &header), &[], value, noise::random())?].concat();
    Some([body.clone(), sign(&me.signing, Context::Envelope, &id, &body).to_vec()].concat())
}

/// One envelope for each member but this one: what a new secret, or a rotation after a removal, sends. None if one
/// can't be sealed: never some members left out without a word.
pub fn seal_to_members(me: &Machine, log: &Log, name: &str, generation: u64, value: &[u8]) -> Result<Vec<(Identity, Vec<u8>)>, Refused> {
    let mine = me.public();
    log.members()
        .into_iter()
        .filter(|m| *m != mine)
        .map(|m| Ok((m, seal(me, log, &m, name, generation, value).ok_or(Invalid(NOT_SEALED))?)))
        .collect()
}

/// An envelope for this machine, checked against its log: its sender a member now.
pub fn open(me: &Machine, log: &Log, envelope: &[u8]) -> Result<Opened, Refused> {
    opened(me, log, envelope, |sender, _| log.members().into_iter().find(|m| m.signing == *sender))
}

/// An envelope this machine took before (store.rs's file): its sender a member as the ops it names have it, so a value
/// from a member removed since still opens, until it's rotated.
pub fn open_kept(me: &Machine, log: &Log, envelope: &[u8]) -> Result<Opened, Refused> {
    opened(me, log, envelope, |sender, parents| log.member_at(parents, sender).ok().flatten())
}

/// The sender an envelope says it's from, and the log ops it names, unchecked: what a node sends with the envelope
/// (`Log::ops_naming`, node.rs), so the receiver can check it.
pub fn named(envelope: &[u8]) -> Option<([u8; 32], Vec<Hash>)> {
    let count = u16::from_be_bytes(envelope.get(1..3)?.try_into().ok()?) as usize;
    let parents = envelope.get(3..3 + 32 * count)?.chunks(32).map(|p| p.try_into().expect("32 bytes")).collect();
    Some((envelope.get(3 + 32 * count..35 + 32 * count)?.try_into().ok()?, parents))
}

/// An envelope this machine sealed (a node's outbox, in its folder), checked: its signature, and this machine its
/// sender. Its recipient's X25519 key and the secret's name.
pub fn sent(me: &Machine, log: &Log, envelope: &[u8]) -> Result<([u8; 32], String), Refused> {
    let checked = checked(log, envelope)?;
    if checked.sender != me.public().signing {
        return Err(Invalid(NOT_A_MEMBER));
    }
    Ok((checked.recipient, checked.name))
}

/// An envelope's header read, written back the one way, and its signature checked under its log ops' id.
struct Checked<'a> {
    parents: Vec<Hash>,
    sender: [u8; 32],
    recipient: [u8; 32],
    name: String,
    generation: u64,
    id: MeshId,
    header: &'a [u8],
    sealed: &'a [u8],
}

fn checked<'a>(log: &Log, envelope: &'a [u8]) -> Result<Checked<'a>, Refused> {
    let malformed = Invalid(NOT_AN_ENVELOPE);
    let (body, signature) = envelope.split_at_checked(envelope.len().checked_sub(64).ok_or(malformed)?).ok_or(malformed)?;
    let take = |at: usize, count: usize| body.get(at..at + count).ok_or(malformed);
    if take(0, 1)?[0] != VERSION {
        return Err(malformed);
    }
    let count = u16::from_be_bytes(take(1, 2)?.try_into().expect("2 bytes")) as usize;
    let parents: Vec<Hash> = take(3, 32 * count)?.chunks(32).map(|p| p.try_into().expect("32 bytes")).collect();
    let mut at = 3 + 32 * count;
    let sender: [u8; 32] = take(at, 32)?.try_into().expect("32 bytes");
    let recipient: [u8; 32] = take(at + 32, 32)?.try_into().expect("32 bytes");
    at += 64;
    let name_length = take(at, 1)?[0] as usize;
    let name = std::str::from_utf8(take(at + 1, name_length)?).map_err(|_| malformed)?.to_string();
    at += 1 + name_length;
    let generation = u64::from_be_bytes(take(at, 8)?.try_into().expect("8 bytes"));
    at += 8;
    // One way to write each: the header made again from what was read is the same bytes.
    if count == 0 || header(&parents, &sender, &recipient, &name, generation).as_deref() != Some(&body[..at]) {
        return Err(malformed);
    }
    let id = log.id(&parents)?;
    if !verify(&sender, Context::Envelope, &id, body, signature.try_into().expect("64 bytes")) {
        return Err(Invalid(BAD_SIGNATURE));
    }
    Ok(Checked { parents, sender, recipient, name, generation, id, header: &body[..at], sealed: &body[at..] })
}

fn opened(
    me: &Machine, log: &Log, envelope: &[u8], member: impl FnOnce(&[u8; 32], &[Hash]) -> Option<Identity>,
) -> Result<Opened, Refused> {
    let Checked { parents, sender, recipient, name, generation, id, header, sealed } = checked(log, envelope)?;
    let sender = member(&sender, &parents).ok_or(Invalid(NOT_A_MEMBER))?;
    if recipient != me.noise.public() {
        return Err(Invalid(NOT_FOR_ME));
    }
    let value = hpke_open(&me.noise, &info(&id, header), &[], sealed).ok_or(Invalid(DOESNT_OPEN))?;
    Ok(Opened { sender, name, generation, value, parents })
}
