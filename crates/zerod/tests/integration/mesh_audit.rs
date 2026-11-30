//! The mesh audits (build-dev/mesh/PLAN.md, items 6 and 13; build-dev/mesh/findings.md): each test is an attack an
//! audit found working. Item 6's are fixed; item 13's are `#[ignore]`d until they are.

use std::time::Duration;

use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, watch};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::mesh_link::pipe;
use crate::mesh_log::{admission, copy, keys, network, of};
use zerod::mesh::config::{Config, Write};
use zerod::mesh::link::{Frames, NotLinked, dial};
use zerod::mesh::log::MOST_OP;
use zerod::mesh::seal::{seal, seal_to_members};
use zerod::mesh::store::Store;
use zerod::mesh::{Context, Identity, Machine, admitting, sign};
use zerod::noise::{Cipher, Handshake, pieces};

async fn say(to: &mpsc::Sender<Vec<u8>>, sealing: &mut Cipher, message: &[u8]) -> bool {
    for frame in pieces(message, sealing).unwrap() {
        if to.send(frame).await.is_err() {
            return false;
        }
    }
    true
}

/// Answers a dial as `b`, a member in the dialer's log (a machine removed since, that the dialer hasn't heard of), and
/// says the dialer was removed: then the removal's "ops" are whatever b sends.
async fn answer_removed(b: &Machine, (to_dialer, mut from_dialer): Frames) -> (mpsc::Sender<Vec<u8>>, Cipher, mpsc::Receiver<Vec<u8>>) {
    let mut handshake = Handshake::with_prologue(false, b.noise.clone(), zerod::mesh::link::PROLOGUE);
    handshake.read(&from_dialer.recv().await.unwrap()).unwrap();
    to_dialer.send(handshake.write(&[]).unwrap()).await.unwrap();
    handshake.read(&from_dialer.recv().await.unwrap()).unwrap();
    let mut sealing = handshake.split().unwrap().send;
    assert!(say(&to_dialer, &mut sealing, &[1]).await);
    (to_dialer, sealing, from_dialer)
}

/// link.rs:176: once told REMOVED, dial reads ops until a 10-second gap, with no end. An answerer that keeps sending
/// one every few seconds holds the dial (and everything it reads) for ever.
#[tokio::test(start_paused = true)]
async fn a_dialer_stops_reading_a_removal_that_never_ends() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let (_members, members) = watch::channel(log.members());
    let (dialing, answering) = pipe();
    tokio::spawn(async move {
        let (to, mut sealing, _from) = answer_removed(&b, answering).await;
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if !say(&to, &mut sealing, b"op").await {
                return;
            }
        }
    });
    let dialed = tokio::time::timeout(Duration::from_secs(600), dial(&a.noise, members, dialing)).await;
    assert!(dialed.is_ok(), "the dial still reads the removal after ten minutes");
}

/// link.rs:177: each "op" of a removal is kept whatever its size (up to the joiner's 64 MiB): one answerer fills the
/// dialer's memory. None is kept bigger than an op can be (`MOST_OP`).
#[tokio::test]
async fn a_dialer_keeps_no_removal_op_bigger_than_an_op() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let (_members, members) = watch::channel(log.members());
    let (dialing, answering) = pipe();
    tokio::spawn(async move {
        let (to, mut sealing, _from) = answer_removed(&b, answering).await;
        say(&to, &mut sealing, &vec![0; MOST_OP + 1]).await;
    });
    if let Err(NotLinked::Removed(path)) = dial(&a.noise, members, dialing).await {
        let biggest = path.iter().map(Vec::len).max().unwrap_or(0);
        assert!(biggest <= MOST_OP, "kept a {biggest}-byte op");
    }
}

/// a, b and c; a removes b. b, removed, backdates 255 admissions to before its removal: each is taken (b was a
/// member there) and counts for nothing. Since audit 2 (A2-4) none is a head: a's log has its one.
fn past_255_heads() -> (Machine, Machine, zerod::mesh::log::Log) {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let before = at_a.heads();
    at_a.add(&at_a.remove(&a, &before, &b.public().signing).unwrap()).unwrap();
    for _ in 0..255 {
        let op = admission(&at_a, &b, &before, &Machine::random());
        at_a.add(&op).unwrap();
    }
    assert_eq!((keys(&at_a), at_a.heads().len()), (of(&[&a, &c]), 1));
    (a, c, at_a)
}

/// seal.rs:100: past 255 heads, `seal` gives None and `seal_to_members` drops each member without a word. The
/// rotation after b's removal seals the new value to no one, which looks the same as a network with no one else.
#[test]
fn a_removed_machines_backdated_ops_dont_stop_a_rotation() {
    let (a, c, at_a) = past_255_heads();
    let sealed = seal_to_members(&a, &at_a, "fake token", 2, b"fake value").unwrap();
    assert_eq!(sealed.iter().map(|(to, _)| *to).collect::<Vec<_>>(), vec![c.public()], "the rotation sealed to no one");
}

/// log.rs:131 writes an op's parent count as `len as u8`: past 255 heads every op a member makes over them is
/// unreadable, so no member admits, removes or joins again.
#[test]
fn a_removed_machines_backdated_ops_dont_stop_the_log() {
    let (a, _, mut at_a) = past_255_heads();
    let op = admission(&at_a, &a, &at_a.heads(), &Machine::random());
    assert_eq!(at_a.add(&op).map(|_| ()), Ok(()), "a's admission over its heads isn't an op");
}

fn hash(parts: &[&[u8]]) -> [u8; 32] {
    parts.iter().fold(Sha256::new(), |h, part| h.chain_update(part)).finalize().into()
}

fn hkdf(ck: &[u8; 32], ikm: &[u8]) -> ([u8; 32], [u8; 32]) {
    let mut out = [0u8; 64];
    Hkdf::<Sha256>::new(Some(ck), ikm).expand(&[], &mut out).unwrap();
    (out[..32].try_into().unwrap(), out[32..].try_into().unwrap())
}

fn aead(key: &[u8; 32], n: u64, ad: &[u8], data: &[u8], sealing: bool) -> Vec<u8> {
    let mut nonce = [0u8; 12];
    nonce[4..].copy_from_slice(&n.to_le_bytes());
    let (cipher, payload) = (ChaCha20Poly1305::new(key.into()), Payload { msg: data, aad: ad });
    if sealing { cipher.encrypt(&nonce.into(), payload) } else { cipher.decrypt(&nonce.into(), payload) }.unwrap()
}

/// mesh.rs:135 (`admitting`), and pair.rs:166 (`theirs`) the same way: a finished handshake is taken as proof that
/// the record's X25519 key is held. For a low-order key it proves nothing: the responder's `se` is all zeros, so
/// anyone finishes the handshake as that key with no private key at all. Here an initiator written by hand claims
/// the key 0. Hardening (low): it takes a user admitting or pairing the machine that sends such a record. Once
/// admitted, anyone could link as that member, the relay too (inferred: link.rs checks only the key).
#[test]
fn a_handshake_on_a_low_order_key_admits_no_one() {
    let mut responder = Handshake::new(false, Machine::random().noise);
    let e = StaticSecret::from(zerod::noise::random::<32>());
    let e_public = PublicKey::from(&e).to_bytes();
    let name = *b"Noise_XX_25519_ChaChaPoly_SHA256";
    let (mut ck, mut h) = (name, hash(&[&name, &[]]));
    // -> e, and its empty payload (no key yet: mixed in as it is)
    h = hash(&[&hash(&[&h, &e_public]), &[]]);
    responder.read(&e_public).unwrap();
    // <- e, ee, s, es
    let second = responder.write(&[]).unwrap();
    let re: [u8; 32] = second[..32].try_into().unwrap();
    h = hash(&[&h, &re]);
    let k;
    (ck, k) = hkdf(&ck, &e.diffie_hellman(&PublicKey::from(re)).to_bytes());
    let rs: [u8; 32] = aead(&k, 0, &h, &second[32..80], false).try_into().unwrap();
    h = hash(&[&h, &second[32..80]]);
    let k;
    (ck, k) = hkdf(&ck, &e.diffie_hellman(&PublicKey::from(rs)).to_bytes());
    aead(&k, 0, &h, &second[80..], false);
    h = hash(&[&h, &second[80..]]);
    // -> s, se: s is 0, so se is zeros, which this side needs no key to know.
    let s = aead(&k, 1, &h, &[0; 32], true);
    h = hash(&[&h, &s]);
    let (_, k) = hkdf(&ck, &[0; 32]);
    responder.read(&[s, aead(&k, 0, &h, &[], true)].concat()).unwrap();
    assert!(responder.done() && responder.remote() == Some([0; 32]));

    let (attacker, mesh) = (Machine::random(), [7u8; 32]);
    let body = Identity { signing: attacker.public().signing, noise: [0; 32] }.body();
    let record = [&body[..], &sign(&attacker.signing, Context::Identity, &mesh, &body)].concat();
    assert!(admitting(&mesh, &record, &responder).is_err(), "a key no one holds is admitted");
}

/// Audit 2, A2-1. store.rs:124-127 ranks a value by its generation first, and the generation is the sender's to pick;
/// store.rs:109 rotates to the kept generation + 1. a removes c; b hasn't heard (the relay holds a and b apart), so to
/// b, c is a member, and c seals b a value at generation u64::MAX. Once b hears, the value is stale, but nothing
/// replaces it: a's rotation (generation 2) is refused as OLDER, and b's own overflows (a panic here; in release it
/// wraps to 0, its own envelope is refused and the rotation fails). b keeps c's value for good. Below u64::MAX, b's
/// own rotation heals it; only a's are refused until then.
#[test]
fn a_removed_machines_generation_doesnt_outlast_the_rotation() {
    const NAME: &str = "fake/T1";
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let (mut at_b, at_c) = (copy(&at_a), copy(&at_a));
    let (mut kept_a, mut kept_b) = (Store::default(), Store::default());
    kept_a.take(&a, &at_a, &seal(&c, &at_a, &a.public(), NAME, 1, b"fake-1").unwrap()).unwrap();
    let removal = at_a.remove(&a, &at_a.heads(), &c.public().signing).unwrap();
    at_a.add(&removal).unwrap();
    // c, removed, to b, who hasn't heard.
    let _ = kept_b.take(&b, &at_b, &seal(&c, &at_c, &b.public(), NAME, u64::MAX, b"fake-from-c").unwrap());
    at_b.add(&removal).unwrap();
    let sent = kept_a.rotate(&a, &at_a, NAME, b"fake-2").unwrap();
    let _ = kept_b.take(&b, &at_b, &sent[0].1);
    if !kept_b.stale(&at_b).is_empty() {
        assert!(kept_b.rotate(&b, &at_b, NAME, b"fake-3").is_ok(), "b can't rotate");
    }
    let value = kept_b.get(NAME).map(|v| v.value.clone());
    assert!(kept_b.stale(&at_b).is_empty() && value != Some(b"fake-from-c".to_vec()), "b keeps c's value: {value:?}");
}

/// A config op by `by` after `parents`, at the clock `wall`, `count`, written byte by byte as config.rs:134 does.
pub(crate) fn config_op(
    by: &Machine, log: &zerod::mesh::log::Log, parents: &[[u8; 32]], wall: u64, count: u32, key: &str, value: &[u8],
) -> Vec<u8> {
    let body = [
        &[1u8, 0x10][..],
        &(parents.len() as u16).to_be_bytes(),
        &parents.concat(),
        &by.public().signing,
        &wall.to_be_bytes(),
        &count.to_be_bytes(),
        &[key.len() as u8],
        key.as_bytes(),
        &(value.len() as u32).to_be_bytes(),
        value,
    ]
    .concat();
    [body.clone(), sign(&by.signing, Context::Config, &log.id(parents).unwrap(), &body).to_vec()].concat()
}

/// a, b and c; a removes c. c's ops backdated to before its removal reach a through b, who hasn't heard (link.rs
/// refuses c itself at a): config.rs:165 takes each, c a member at the op's own parents.
fn backdated_by_c() -> (Machine, Machine, zerod::mesh::log::Log, Vec<[u8; 32]>) {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let before = log.heads();
    log.add(&log.remove(&a, &log.heads(), &c.public().signing).unwrap()).unwrap();
    (a, c, log, before)
}

/// Audit 2, A2-2. config.rs:169 moves this machine's clock to every op it takes, one that never counts too. c's op
/// at {u64::MAX, u32::MAX} pins a's clock: a's next write (config.rs:127, count + 1) overflows, a panic here. In
/// release the count wraps to 0, and each replay of c's op (taken again as it is) sends a's clock back to it, so a's
/// newer write gets the same clock as its older one and wins or loses by hash.
#[test]
fn a_removed_machines_backdated_clock_doesnt_stop_new_writes() {
    let (a, c, log, before) = backdated_by_c();
    let backdated = config_op(&c, &log, &before, u64::MAX, u32::MAX, "theme", b"dark");
    let mut at_a = Config::default();
    for n in 0..32u64 {
        let _ = at_a.add(&log, &backdated);
        let value = format!("fake-{n}");
        at_a.write(&a, &log, Write::Set, "theme", value.as_bytes(), 1_800_000_000_000 + n).unwrap();
        assert_eq!(at_a.get(&log, "theme"), Some(value.into_bytes()), "a's write {n} lost");
    }
}

/// Audit 2, A2-3. config.rs:170 keeps every op taken, for good, and `ops` sends each on to every member: c's
/// backdated ops never count (no one adopted them), yet a keeps and sends any number of them, and each read scans
/// them all (config.rs:182, O(ops²)). Zero is the strict form: a fix that keeps a bounded few unadopted ops in `ops`
/// loosens the assertion on purpose.
#[test]
fn a_removed_machines_backdated_ops_arent_kept_or_sent_on() {
    let (_, c, log, before) = backdated_by_c();
    let mut at_a = Config::default();
    for n in 0..1000u32 {
        let _ = at_a.add(&log, &config_op(&c, &log, &before, 1_800_000_000_000, n, "theme", b"dark"));
    }
    assert_eq!(at_a.ops().count(), 0, "a keeps and sends on c's ops");
}

/// a, b and c; a removes b. b, removed, backdates `count` admissions to before its removal (as `past_255_heads`).
fn past_heads(count: usize) -> (Machine, zerod::mesh::log::Log) {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let before = at_a.heads();
    at_a.add(&at_a.remove(&a, &before, &b.public().signing).unwrap()).unwrap();
    for _ in 0..count {
        at_a.add(&admission(&at_a, &b, &before, &Machine::random())).unwrap();
    }
    (a, at_a)
}

/// Audit 2, A2-4: item 6's `past_255_heads` again, past the new ceiling. Audit 1's fix widened the parent count to
/// u16 (log.rs:44, MOST_PARENTS), but every backdated admission was still a head, so 65,535 of them (a removed
/// machine's few seconds of work) put a's log past it: config.rs:125 refused every write (TOO_MANY_PARENTS), as
/// seal.rs:103 did every rotation and log.rs's `parents_bytes` every admission and removal. Now none is a head, so
/// the count doesn't grow with them: `HEADS` backdated admissions show it, short of the ceiling so the test stays fast.
#[test]
fn a_removed_machines_backdated_ops_dont_stop_a_write_past_the_most_heads() {
    const HEADS: usize = 300;
    let (a, at_a) = past_heads(HEADS);
    assert_eq!(at_a.heads().len(), 1);
    let written = Config::default().write(&a, &at_a, Write::Set, "theme", b"dark", 1_800_000_000_000);
    assert!(written.is_ok(), "a can't write: {written:?}");
}

/// A2-4's fix leaves the heads, never the log: b, before it hears of c's removal, admits d over c's backdated
/// admission. b's op stays a head at a, so d is a member and a can remove it.
#[test]
fn an_honest_op_after_a_backdated_one_still_counts() {
    let (a, b, c, d) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let mut at_b = copy(&at_a);
    let before = at_a.heads();
    let removal = at_a.remove(&a, &before, &c.public().signing).unwrap();
    at_a.add(&removal).unwrap();
    let backdated = admission(&at_b, &c, &before, &Machine::random());
    let backdated_hash = at_b.add(&backdated).unwrap();
    let admitted = admission(&at_b, &b, &[backdated_hash], &d);
    let admitted_hash = at_b.add(&admitted).unwrap();
    for op in [&backdated, &admitted] {
        at_a.add(op).unwrap();
    }
    assert_eq!(keys(&at_a), of(&[&a, &b, &d]));
    assert!(at_a.heads().contains(&admitted_hash));
    at_a.add(&at_a.remove(&a, &at_a.heads(), &d.public().signing).unwrap()).unwrap();
    assert_eq!(keys(&at_a), of(&[&a, &b]));
}
