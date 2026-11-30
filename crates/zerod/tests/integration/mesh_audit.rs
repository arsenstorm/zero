//! The mesh audits (build-dev/mesh/PLAN.md, items 6, 13 and 19; build-dev/mesh/findings.md): each test is an attack
//! an audit found working. Items 6 and 13's are fixed; item 19's are `#[ignore]`d until they are.

use std::time::Duration;

use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, watch};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::common::temp_dir;
use crate::mesh_link::pipe;
use crate::mesh_log::{admission, copy, keys, network, of};
use crate::mesh_node::kept;
use zerod::mesh::config::{Config, Write};
use zerod::mesh::link::{Frames, NotLinked, dial};
use zerod::mesh::log::MOST_OP;
use zerod::mesh::node::Node;
use zerod::mesh::seal::{seal, seal_to_members};
use zerod::mesh::store::Store;
use zerod::mesh::transport::{MOST_SHAKING, relay};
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
    let body = Identity { signing: attacker.public().signing, noise: [0; 32], phone: false }.body();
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

// Audit 3 (items 12, 16-18; build-dev/mesh/findings.md): each test below is `#[ignore]`d until its finding is fixed.

const NAME: &str = "fake/T1";
const NOW: u64 = 1_800_000_000_000;

fn twin(seeds: &([u8; 32], [u8; 32])) -> Machine {
    Machine::from_bytes(seeds.0, seeds.1)
}

fn seeds() -> ([u8; 32], [u8; 32]) {
    (zerod::noise::random(), zerod::noise::random())
}

/// Every file of `from` copied over the one of that name in `to`.
fn copy_files(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, to.join(path.file_name().unwrap())).unwrap();
    }
}

/// Audit 3, A3-1. store.rs:137-139 ranks a value by `removals_before` its parents, and log.rs:551-553 counts every
/// removal there, a removed machine's late ones too, which log.rs:326-331 keeps out of every head: no honest op ever
/// follows them. To b, who hasn't heard of c's removal, c admits and removes two throwaway machines, then seals b a
/// value over them (2 removals). b hears; a's rotation follows 1 removal (c's), so b refuses it as OLDER, and b's own
/// rotation (also 1) is refused the same way: b keeps c's value for good. A2-1's fix moved the pin from the generation
/// to the removal count.
#[test]
fn a_removed_machines_late_removals_dont_outrank_the_rotation() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let (mut at_b, mut at_c) = (copy(&at_a), copy(&at_a));
    for _ in 0..2 {
        let d = Machine::random();
        let admitted = admission(&at_c, &c, &at_c.heads(), &d);
        at_c.add(&admitted).unwrap();
        let removed = at_c.remove(&c, &at_c.heads(), &d.public().signing).unwrap();
        at_c.add(&removed).unwrap();
        for op in [&admitted, &removed] {
            at_b.add(op).unwrap();
        }
    }
    let mut kept_b = Store::default();
    kept_b.take(&b, &at_b, &seal(&c, &at_c, &b.public(), NAME, 1, b"fake-from-c").unwrap()).unwrap();
    let removal = at_a.remove(&a, &at_a.heads(), &c.public().signing).unwrap();
    at_a.add(&removal).unwrap();
    at_b.add(&removal).unwrap();
    let sent = Store::default().rotate(&a, &at_a, NAME, b"fake-2").unwrap();
    let to_b = sent.iter().find(|(to, _)| *to == b.public()).unwrap();
    assert_eq!(kept_b.take(&b, &at_b, &to_b.1), Ok(()), "b refuses a's rotation");
    if !kept_b.stale(&at_b).is_empty() {
        assert!(kept_b.rotate(&b, &at_b, NAME, b"fake-3").is_ok(), "b can't rotate");
    }
    let value = kept_b.get(NAME).map(|v| v.value.clone());
    assert!(kept_b.stale(&at_b).is_empty() && value != Some(b"fake-from-c".to_vec()), "b keeps c's value: {value:?}");
}

/// Audit 3, A3-1 too. log.rs:544-546 flags a value stale while the log holds any removal its parents don't follow, a
/// removed machine's late one too, which no head ever follows (log.rs:326-331). c, removed, removes itself over the
/// heads before its removal (it reaches a through b, who hadn't heard): every value a rotates from then on is stale
/// the moment it's made, on every member, for good. Two honest machines removing at once (a removes c while c
/// removes another) leave the same.
#[test]
fn a_removed_machines_late_removal_doesnt_leave_every_rotation_stale() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let at_c = copy(&at_a);
    let before = at_a.heads();
    at_a.add(&at_a.remove(&a, &before, &c.public().signing).unwrap()).unwrap();
    at_a.add(&at_c.remove(&c, &before, &c.public().signing).unwrap()).unwrap();
    let mut kept_a = Store::default();
    kept_a.rotate(&a, &at_a, NAME, b"fake-2").unwrap();
    assert!(kept_a.stale(&at_a).is_empty(), "a's rotation after the removal is stale: {:?}", kept_a.stale(&at_a));
}

/// Audit 3, A3-2. node.rs:100-121 opens whatever the folder holds, if each op and envelope checks: nothing binds the
/// folder to the newest state this machine saved. A local attacker that can write the folder (not the Keychain) puts
/// back a copy from before a removed c: a opens with c a member again, so c links, gets a's config and every secret
/// a rotates (sealed to `log.members()`), until a hears of the removal again (the relay can hold that off).
#[test]
fn a_folder_put_back_from_before_a_removal_doesnt_open() {
    let seeds = seeds();
    let (a, b, c) = (twin(&seeds), Machine::random(), Machine::random());
    let root = temp_dir("mesh-audit-rollback");
    let folder = root.join("a");
    let mut node = Node::create(&folder, twin(&seeds), network(&[&a, &b, &c]), kept(&seeds)).unwrap();
    node.rotate(NAME, b"fake-1").unwrap();
    copy_files(&folder, &root.join("saved"));
    node.remove(&c.public().signing, NOW).unwrap();
    node.rotate(NAME, b"fake-2").unwrap();
    drop(node);
    copy_files(&root.join("saved"), &folder);
    if let Ok(node) = Node::open(&folder, twin(&seeds), kept(&seeds)) {
        let value = node.store.get(NAME).map(|v| v.value.clone());
        assert!(!keys(&node.log).contains(&c.public().signing), "c is a member again; the secret is {value:?}");
    }
}

/// Audit 3, A3-2 too. node.rs:100-104 takes any genesis as the folder's: another network's whole folder (made by the
/// attacker's machine x, with x's config) opens as a's, and a reads x's settings as its own.
#[test]
fn another_networks_folder_doesnt_open() {
    let (seeds, x_seeds) = (seeds(), seeds());
    let (a, x) = (twin(&seeds), twin(&x_seeds));
    let root = temp_dir("mesh-audit-swapped");
    drop(Node::create(&root.join("a"), twin(&seeds), network(&[&a, &Machine::random()]), kept(&seeds)).unwrap());
    let mut theirs = Node::create(&root.join("x"), twin(&x_seeds), network(&[&x]), kept(&x_seeds)).unwrap();
    theirs.write(Write::Set, "theme", b"from-x", NOW).unwrap();
    drop(theirs);
    copy_files(&root.join("x"), &root.join("a"));
    let opened = Node::open(&root.join("a"), twin(&seeds), kept(&seeds));
    let read = opened.as_ref().ok().map(|node| node.config.get(&node.log, "theme"));
    assert!(opened.is_err(), "x's folder opens as a's: its theme is {read:?}");
}

/// Audit 3, A3-2 too: the envelope file alone put back, from before the rotation that followed c's removal. a opens
/// with the old value, which c knows (flagged stale, but no one sends a its own rotation again).
#[test]
fn an_envelope_file_put_back_from_before_a_rotation_doesnt_open() {
    let seeds = seeds();
    let (a, b, c) = (twin(&seeds), Machine::random(), Machine::random());
    let root = temp_dir("mesh-audit-rollback-envelopes");
    let folder = root.join("a");
    let mut node = Node::create(&folder, twin(&seeds), network(&[&a, &b, &c]), kept(&seeds)).unwrap();
    node.rotate(NAME, b"fake-1").unwrap();
    std::fs::copy(folder.join("envelopes"), root.join("envelopes")).unwrap();
    node.remove(&c.public().signing, NOW).unwrap();
    node.rotate(NAME, b"fake-2").unwrap();
    drop(node);
    std::fs::copy(root.join("envelopes"), folder.join("envelopes")).unwrap();
    if let Ok(node) = Node::open(&folder, twin(&seeds), kept(&seeds)) {
        let value = node.store.get(NAME).map(|v| v.value.clone());
        assert_eq!(value, Some(b"fake-2".to_vec()), "a reads the value from before its rotation");
    }
}

/// a, b and c, and a's log after it removed c, with the heads before.
fn removed_c() -> (Machine, Machine, Machine, zerod::mesh::log::Log, zerod::mesh::log::Log, Vec<[u8; 32]>) {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let at_c = copy(&at_a);
    let before = at_a.heads();
    at_a.add(&at_a.remove(&a, &before, &c.public().signing).unwrap()).unwrap();
    (a, b, c, at_a, at_c, before)
}

/// Audit 3, A3-3. c, removed, chains its late admissions, each over the one before. Since option (c) (item 22) no op
/// waits on who is a member, so a keeps every one, in memory and in its folder, and `members`, `heads` and
/// `ops_naming` are O(ops²) over them: the flood has no end until a checkpoint bounds it (item 23). What holds: no
/// member changes, none is sent on, and each costs one entry, no more than c sent.
#[test]
fn a_removed_machines_chained_admissions_change_no_member_and_cost_what_was_sent() {
    const FLOOD: usize = 1032;
    let (_, _, c, mut at_a, mut at_c, mut parents) = removed_c();
    let (held, sent, members) = (at_a.count(), at_a.ops().count(), keys(&at_a));
    let (bytes, mut sent_bytes) = (at_a.all().map(<[u8]>::len).sum::<usize>(), 0);
    for _ in 0..FLOOD {
        let op = admission(&at_c, &c, &parents, &Machine::random());
        parents = vec![at_c.add(&op).unwrap()];
        sent_bytes += op.len();
        at_a.add(&op).unwrap();
    }
    // Every op that checks is kept (none waits on who is a member), until a checkpoint bounds them: the ceiling is
    // one entry per op c sent, none sent on, and no member changed.
    assert_eq!((at_a.count() - held, at_a.ops().count(), keys(&at_a)), (FLOOD, sent, members));
    assert!(at_a.all().map(<[u8]>::len).sum::<usize>() - bytes <= sent_bytes, "a keeps more than c sent");
}

/// Audit 3, A3-3 too. c's removals backdated to before its own removal count (concurrent with it), so each is kept
/// and sent on for good. c needs no new machine for them: each set of the ops before its removal is another parent
/// list, another op. `EXTRA` ops before give 2^EXTRA of them. What holds until a checkpoint bounds them (item 23):
/// none changes a member (c is removed already), and each costs one entry.
#[test]
fn a_removed_machines_backdated_removals_change_no_member_and_cost_an_entry_each() {
    const EXTRA: usize = 11;
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let c_admitted = at_a.heads()[0];
    let extra: Vec<[u8; 32]> = (0..EXTRA).map(|_| at_a.add(&admission(&at_a, &a, &at_a.heads(), &Machine::random())).unwrap()).collect();
    let at_c = copy(&at_a);
    at_a.add(&at_a.remove(&a, &at_a.heads(), &c.public().signing).unwrap()).unwrap();
    let (held, sent, members) = (at_a.count(), at_a.ops().count(), keys(&at_a));
    for set in 0..1usize << EXTRA {
        let mut parents: Vec<[u8; 32]> = (0..EXTRA).filter(|at| set & (1 << at) != 0).map(|at| extra[at]).collect();
        parents.push(c_admitted);
        parents.sort();
        at_a.add(&at_c.remove(&c, &parents, &c.public().signing).unwrap()).unwrap();
    }
    // Each counts (concurrent with c's removal) and is kept and sent on: the ceiling is one entry per op c sent, and
    // none changes a member, as c is removed already.
    assert_eq!((at_a.count() - held, at_a.ops().count() - sent, keys(&at_a)), (1 << EXTRA, 1 << EXTRA, members));
}

/// Audit 3, A3-4. config.rs:191-193 bounds the ops waiting for an adoption by count (1,024), not by size, and a
/// config op's value has no cap but the link's message (64 MiB, noise.rs:296): up to 64 GiB at a member that holds c's
/// removal, from c's backdated ops carried by a member that hasn't heard (sync.rs's `Pending`, 100,000 ops, is the
/// same). Shown by adopting each op after: every one was held. `SIZE` and `BUDGET` are small to keep the test fast;
/// a fix with another budget changes `BUDGET`.
#[test]
fn a_removed_machines_waiting_config_ops_hold_at_most_a_budget() {
    const SIZE: usize = 16 << 10;
    const BUDGET: usize = 1 << 20;
    let (_, b, c, log, _, before) = removed_c();
    let mut at_a = Config::default();
    let value = vec![7; SIZE];
    let waiting: Vec<Vec<u8>> = (0..BUDGET / SIZE * 4).map(|n| config_op(&c, &log, &before, NOW, n as u32, "theme", &value)).collect();
    for op in &waiting {
        at_a.add(&log, op).unwrap();
    }
    let mut adopting = Config::default();
    for op in &waiting {
        let hash: [u8; 32] = Sha256::digest(op).into();
        at_a.add(&log, &adopting.write(&b, &log, Write::Adopt, "theme", &hash, NOW).unwrap()).unwrap();
    }
    let held: usize = at_a.ops().filter(|op| waiting.iter().any(|w| w.as_slice() == *op)).map(<[u8]>::len).sum();
    assert!(held <= BUDGET, "a held {held} bytes of c's ops waiting for an adoption");
}

/// Audit 3, A3-5. node.rs:183-191: an envelope that brings a log op in from waiting is saved by the store
/// (store.rs:91) before the log is (node.rs:188), in files of their own. A crash between the two (here: the log's
/// write fails) leaves an envelope file naming a log op the log file lacks, and the folder never opens again
/// (store.rs:78, ParentsMissing). Every write is also unsynced (node.rs:81-82): the rename can outlive the data.
#[test]
fn a_folder_saved_halfway_still_opens() {
    let seeds = seeds();
    let (a, b, c) = (twin(&seeds), Machine::random(), Machine::random());
    let log = network(&[&a, &b, &c]);
    let mut at_b = copy(&log);
    let late = admission(&log, &c, &log.heads(), &Machine::random());
    at_b.add(&late).unwrap();
    let removal = log.remove(&a, &log.heads(), &c.public().signing).unwrap();
    let envelope = seal(&b, &at_b, &a.public(), NAME, 1, b"fake-from-b").unwrap();
    let folder = temp_dir("mesh-audit-halfway").join("a");
    let mut node = Node::create(&folder, twin(&seeds), log, kept(&seeds)).unwrap();
    node.take_op(removal).unwrap();
    node.take_op(late).unwrap();
    std::fs::create_dir(folder.join("log.next")).unwrap();
    let _ = node.take_envelope(&envelope);
    std::fs::remove_dir(folder.join("log.next")).unwrap();
    drop(node);
    let opened = Node::open(&folder, twin(&seeds), kept(&seeds));
    assert!(opened.is_ok(), "the folder doesn't open: {:?}", opened.err());
}

/// Audit 3, A3-6. node.rs:184-185 (and node.rs:173 for a config op) brings log ops in for the sender an envelope
/// says it's from (seal.rs:156-160, `named`), unchecked: the signature is checked after (store.rs:88). An envelope
/// naming b as its sender, c's late admission as its parents and no valid signature is refused, yet the admission is
/// in a's log by then. Such bytes reach a from b's outbox, which node.rs:114-120 reads from the folder unchecked.
#[test]
fn an_envelope_that_doesnt_check_brings_in_nothing() {
    let seeds = seeds();
    let (a, b, c) = (twin(&seeds), Machine::random(), Machine::random());
    let log = network(&[&a, &b, &c]);
    let late = admission(&log, &c, &log.heads(), &Machine::random());
    let late_hash = copy(&log).add(&late).unwrap();
    let removal = log.remove(&a, &log.heads(), &c.public().signing).unwrap();
    let mut node = Node::create(&temp_dir("mesh-audit-named").join("a"), twin(&seeds), log, kept(&seeds)).unwrap();
    node.take_op(removal).unwrap();
    node.take_op(late).unwrap();
    let held = node.log.count();
    let forged = [&[1u8][..], &1u16.to_be_bytes(), &late_hash, &b.public().signing, &[0; 128]].concat();
    assert!(node.take_envelope(&forged).is_err());
    assert_eq!(node.log.count(), held, "an envelope that doesn't check brought c's admission in");
}

/// Audit 3, A3-7. transport.rs:48-53 refuses a new conn once MOST_SHAKING are in their handshake, whoever holds
/// them. Anyone who knows the machine's relay id (a removed machine does) opens that many and never finishes: each
/// is let go after link.rs's WAIT, and opened again at once. A member's dial over the relay is then closed before
/// its first frame, for as long as the flood goes on.
#[tokio::test(start_paused = true)]
async fn a_flood_of_unfinished_handshakes_doesnt_shut_a_member_out() {
    let (to_mac, from_relay) = mpsc::channel(64);
    let (to_relay, _from_mac) = mpsc::channel(64);
    let (opens, mut opened) = mpsc::channel(64);
    tokio::spawn(relay(from_relay, to_relay, opens, Default::default()));
    let mut flood = vec![];
    for conn in 0..MOST_SHAKING {
        to_mac.send(serde_json::json!({"conn": conn.to_string(), "open": true}).to_string()).await.unwrap();
        flood.push(opened.recv().await.unwrap());
    }
    to_mac.send(serde_json::json!({"conn": "member", "open": true}).to_string()).await.unwrap();
    let member = tokio::time::timeout(Duration::from_secs(1), opened.recv()).await;
    assert!(matches!(member, Ok(Some(_))), "the member's conn was closed at once");
}

// Audit 4 (audit 3's fixes, option (c), every removal counts; build-dev/mesh/findings.md): each test below is
// `#[ignore]`d until its finding is fixed.

/// An admission by `by` after `parents` of a record naming `noise`, signed by `signing`'s key alone: made without the
/// X25519 key's private half (no handshake), as any machine can, since the admitter's word is all that proves it.
pub(crate) fn forged_admission(
    log: &zerod::mesh::log::Log, by: &Machine, parents: &[[u8; 32]], signing: &Machine, noise: [u8; 32],
) -> Vec<u8> {
    let id = log.id(parents).unwrap();
    let body = Identity { signing: signing.public().signing, noise, phone: false }.body();
    let record = [&body[..], &sign(&signing.signing, Context::Identity, &id, &body)].concat();
    let mut sorted = parents.to_vec();
    sorted.sort();
    let parents_bytes = [(sorted.len() as u16).to_be_bytes().to_vec(), sorted.concat()].concat();
    let op = [&[1u8, 1][..], &parents_bytes, &by.public().signing, &record, &[0; 32]].concat();
    [op.clone(), sign(&by.signing, Context::Op, &id, &op).to_vec()].concat()
}

/// a, c and m members, a's log after it removed c; c's backdated admission of x (over the log before m came in), and
/// x's admission of a record with m's X25519 key over it: what b, which hadn't heard of c's removal, took and sent on.
/// Also x, and c's log with x in.
fn never_member_dupes(a: &Machine, c: &Machine, m: &Machine) -> (zerod::mesh::log::Log, Vec<u8>, Vec<u8>, Machine, zerod::mesh::log::Log) {
    let mut at_a = network(&[a, c]);
    let mut at_c = copy(&at_a);
    at_a.add(&admission(&at_a, a, &at_a.heads(), m)).unwrap();
    at_a.add(&at_a.remove(a, &at_a.heads(), &c.public().signing).unwrap()).unwrap();
    let x = Machine::random();
    let brings_x = admission(&at_c, c, &at_c.heads(), &x);
    let x_in = at_c.add(&brings_x).unwrap();
    let dupe = forged_admission(&at_c, &x, &[x_in], &Machine::random(), m.public().noise);
    (at_a, brings_x, dupe, x, at_c)
}

/// Audit 4, A4-1. log.rs:361-367 (`late`) and log.rs:375-386 (`heads`) leave out only ops by a machine removed here,
/// but x, brought in by removed c's backdated admission, was never removed: its ops are heads and sent on everywhere.
/// x admits a record naming m's X25519 key (log.rs:493 checks only x's own parents), so every honest op's parents see
/// two identities with m's key, and log.rs:174-181 (`known`) knows neither: a's removal of m is refused
/// (log.rs:505), and so is every log op and config op m makes (config.rs:228). No one can remove m, ever.
#[test]
fn a_never_members_record_with_a_members_key_doesnt_make_it_unremovable() {
    let (a, c, m) = (Machine::random(), Machine::random(), Machine::random());
    let (mut at_a, brings_x, dupe, _, _) = never_member_dupes(&a, &c, &m);
    at_a.add(&brings_x).unwrap();
    at_a.add(&dupe).unwrap();
    assert!(keys(&at_a).contains(&m.public().signing));
    let removal = at_a.remove(&a, &at_a.heads(), &m.public().signing).unwrap();
    assert_eq!(at_a.add(&removal).map(|_| ()), Ok(()), "a can't remove m");
    assert_eq!(keys(&at_a), of(&[&a]));
}

/// Audit 4, A4-1 too. m, a member as `Log::members` has it, seals a a value after its heads, which follow x's record
/// with m's key; a takes it (seal.rs `open` reads `members`). After a restart, store.rs:82 checks it again by
/// `open_kept` (seal.rs:151-152, `member_at`: the first pass, which knows no m there), and node.rs:148 refuses the
/// whole folder: a's node never opens again.
#[test]
fn a_never_members_record_with_a_members_key_doesnt_stop_a_node_reopening() {
    let seeds = seeds();
    let (a, c, m) = (twin(&seeds), Machine::random(), Machine::random());
    let (log, brings_x, dupe, _, _) = never_member_dupes(&a, &c, &m);
    let folder = temp_dir("mesh-audit-dupe").join("a");
    let mut node = Node::create(&folder, twin(&seeds), copy(&log), kept(&seeds)).unwrap();
    let mut at_m = copy(&log);
    for op in [brings_x, dupe] {
        at_m.add(&op).unwrap();
        node.take_op(op).unwrap();
    }
    node.take_envelope(&seal(&m, &at_m, &a.public(), NAME, 1, b"fake-from-m").unwrap()).unwrap();
    drop(node);
    let opened = Node::open(&folder, twin(&seeds), kept(&seeds));
    assert!(opened.is_ok(), "a's folder doesn't open: {:?}", opened.err());
}

/// Audit 4, A4-1 too: the heads. log.rs:375-386 keeps no op of a removed machine as a head (A2-4's fix), but x's ops
/// are, at a machine that holds c's removal: x's admissions of throwaway machines, each over c's backdated admission
/// of x, are each a head. At 65,535 of them (`MOST_PARENTS`) no config write, rotation or removal can be made (A2-4).
#[test]
fn a_never_members_ops_arent_heads() {
    const FLOOD: usize = 8;
    let (a, c, m) = (Machine::random(), Machine::random(), Machine::random());
    let (mut at_a, brings_x, _, x, at_c) = never_member_dupes(&a, &c, &m);
    let x_in = at_a.add(&brings_x).unwrap();
    let heads = at_a.heads().len();
    for _ in 0..FLOOD {
        at_a.add(&admission(&at_c, &x, &[x_in], &Machine::random())).unwrap();
    }
    assert_eq!(at_a.heads().len(), heads, "x's ops are heads");
}

/// Audit 4, A4-1, the first pass's half (the heads alone don't fix it): b, which hasn't heard of c's removal, takes
/// x's record with m's X25519 key, and a admits f over it. Once c's removal (made before it) comes, x's ops aren't heads, but f's
/// admission is, and its parents hold the record: m must still be known there, make ops, and be removable.
#[test]
fn a_never_members_record_under_an_honest_op_hides_no_one() {
    let (a, c, m, f, g) = (Machine::random(), Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut lagging = network(&[&a, &c]);
    let mut at_c = copy(&lagging);
    lagging.add(&admission(&lagging, &a, &lagging.heads(), &m)).unwrap();
    let removes_c = lagging.remove(&a, &lagging.heads(), &c.public().signing).unwrap();
    let x = Machine::random();
    let brings_x = admission(&at_c, &c, &at_c.heads(), &x);
    let x_in = at_c.add(&brings_x).unwrap();
    let dupe = forged_admission(&at_c, &x, &[x_in], &Machine::random(), m.public().noise);
    lagging.add(&brings_x).unwrap();
    lagging.add(&dupe).unwrap();
    lagging.add(&admission(&lagging, &a, &lagging.heads(), &f)).unwrap();
    lagging.add(&removes_c).unwrap();
    assert!(lagging.member_at(&lagging.heads(), &m.public().signing).unwrap().is_some(), "m isn't known over the heads");
    assert_eq!(lagging.add(&admission(&lagging, &m, &lagging.heads(), &g)).map(|_| ()), Ok(()), "m's op is refused");
    let removal = lagging.remove(&a, &lagging.heads(), &m.public().signing).unwrap();
    assert_eq!(lagging.add(&removal).map(|_| ()), Ok(()), "a can't remove m");
    assert_eq!(keys(&lagging), of(&[&a, &f, &g]));
}

/// Audit 4, A4-1 too: x's removal (of c, removed already, so the members stay) is no head, as a removed machine's
/// isn't.
#[test]
fn a_never_members_removal_isnt_a_head() {
    let (a, c, m) = (Machine::random(), Machine::random(), Machine::random());
    let (mut at_a, brings_x, _, x, at_c) = never_member_dupes(&a, &c, &m);
    let x_in = at_a.add(&brings_x).unwrap();
    let heads = at_a.heads();
    at_a.add(&at_c.remove(&x, &[x_in], &c.public().signing).unwrap()).unwrap();
    assert_eq!(at_a.heads(), heads, "x's removal is a head");
    assert_eq!(keys(&at_a), of(&[&a, &m]));
}

/// Audit 4, A4-2. node.rs:230-236 adds the removal to the log in memory, then saves it; when the save fails
/// (node.rs:193; here a local attacker put a folder at `log.next`) `remove` says so, but the node goes on with the
/// removal in memory: c's links close and its rounds send the removal. On disk the record keeps both digests
/// (node.rs:190), so the next open takes the log from before: after a restart, c is a member of a again.
#[test]
fn a_removal_that_isnt_saved_isnt_live() {
    let seeds = seeds();
    let (a, b, c) = (twin(&seeds), Machine::random(), Machine::random());
    let folder = temp_dir("mesh-audit-unsaved").join("a");
    let mut node = Node::create(&folder, twin(&seeds), network(&[&a, &b, &c]), kept(&seeds)).unwrap();
    std::fs::create_dir(folder.join("log.next")).unwrap();
    let (round, log_ops) = (node.round(&b.public()).len(), node.log.count());
    assert!(node.remove(&c.public().signing, NOW).is_err());
    let live = keys(&node.log).contains(&c.public().signing);
    assert!(node.members().borrow().iter().any(|i| i.signing == c.public().signing), "the links were told c is out");
    assert_eq!(node.log.count(), log_ops, "the removal is in the log in memory");
    // The adoptions were saved before the removal (node.rs `remove`): a round sends them, and nothing else new.
    assert_eq!(node.round(&b.public()).len(), round + node.config.ops().count(), "a round sends the removal");
    drop(node);
    std::fs::remove_dir(folder.join("log.next")).unwrap();
    let reopened = Node::open(&folder, twin(&seeds), kept(&seeds)).unwrap();
    assert_eq!(live, keys(&reopened.log).contains(&c.public().signing), "c is out in memory and a member on disk");
}

/// Audit 4, A4-2 too: the outbox. c's envelope waits in a's outbox; a's removal of c isn't saved, so the envelope
/// still waits (it's for a member, as far as a's saved log goes).
#[test]
fn a_removal_that_isnt_saved_keeps_the_outbox() {
    let seeds = seeds();
    let (a, b, c) = (twin(&seeds), Machine::random(), Machine::random());
    let folder = temp_dir("mesh-audit-unsaved-outbox").join("a");
    let mut node = Node::create(&folder, twin(&seeds), network(&[&a, &b, &c]), kept(&seeds)).unwrap();
    node.rotate(NAME, b"fake-value").unwrap();
    std::fs::create_dir(folder.join("log.next")).unwrap();
    assert!(node.remove(&c.public().signing, NOW).is_err());
    assert!(node.outbox_for(&c.public(), NAME).is_some(), "c's envelope is gone from the outbox");
}

/// Audit 4, A4-2 too: a removal from a link. When the save fails, the log is as it was, so the removal is taken
/// (and saved) when it comes again.
#[test]
fn a_taken_removal_that_isnt_saved_is_taken_again() {
    let seeds = seeds();
    let (a, b, c) = (twin(&seeds), Machine::random(), Machine::random());
    let folder = temp_dir("mesh-audit-unsaved-taken").join("a");
    let log = network(&[&a, &b, &c]);
    let removal = log.remove(&b, &log.heads(), &c.public().signing).unwrap();
    let mut node = Node::create(&folder, twin(&seeds), log, kept(&seeds)).unwrap();
    let count = node.log.count();
    std::fs::create_dir(folder.join("log.next")).unwrap();
    assert!(node.take_op(removal.clone()).is_err());
    assert_eq!(node.log.count(), count, "the removal is in the log in memory");
    std::fs::remove_dir(folder.join("log.next")).unwrap();
    node.take_op(removal).unwrap();
    drop(node);
    let reopened = Node::open(&folder, twin(&seeds), kept(&seeds)).unwrap();
    assert!(!keys(&reopened.log).contains(&c.public().signing), "the removal wasn't saved when it came again");
}

/// Audit 4, A4-2's residual: a save that fails at a later file (the outbox here) writes no file before it, so a
/// restart opens what memory holds: c a member at both.
#[test]
fn a_removal_whose_outbox_isnt_saved_leaves_disk_as_memory() {
    let seeds = seeds();
    let (a, b, c) = (twin(&seeds), Machine::random(), Machine::random());
    let folder = temp_dir("mesh-audit-unsaved-later").join("a");
    let mut node = Node::create(&folder, twin(&seeds), network(&[&a, &b, &c]), kept(&seeds)).unwrap();
    node.rotate(NAME, b"fake-value").unwrap();
    std::fs::create_dir(folder.join("outbox.next")).unwrap();
    assert!(node.remove(&c.public().signing, NOW).is_err());
    let live = keys(&node.log).contains(&c.public().signing);
    drop(node);
    std::fs::remove_dir(folder.join("outbox.next")).unwrap();
    let reopened = Node::open(&folder, twin(&seeds), kept(&seeds)).unwrap();
    assert_eq!((live, keys(&reopened.log).contains(&c.public().signing)), (true, true), "memory and disk differ");
}

/// Audit 4's note on `Log::removal`: a forged record with m's X25519 key, taken before m's admission, is no machine
/// m's removal is found by. m, removed, is told its removal (by its signing key).
#[test]
fn a_removed_machine_is_told_its_removal_past_a_forged_record_with_its_key() {
    let (a, c, m) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &c]);
    let mut at_c = copy(&log);
    let x = Machine::random();
    let brings_x = admission(&at_c, &c, &at_c.heads(), &x);
    let x_in = at_c.add(&brings_x).unwrap();
    let base = log.heads();
    log.add(&brings_x).unwrap();
    log.add(&forged_admission(&at_c, &x, &[x_in], &Machine::random(), m.public().noise)).unwrap();
    log.add(&admission(&log, &a, &base, &m)).unwrap();
    let removal = log.remove(&a, &log.heads(), &m.public().signing).unwrap();
    log.add(&removal).unwrap();
    let told = log.removal(&m.public().noise);
    assert!(told.is_some_and(|ops| ops.contains(&removal)), "m isn't told its removal");
}

/// Audit 4, shapes mesh_invariants.rs never makes (sound): two removed machines, each backdating a removal of its
/// own remover. Every order of the four removals gives one member set, and neither removed machine is in it.
#[test]
fn two_removed_machines_backdating_their_removers_agree_and_stay_out() {
    let (p, a, b, c, d) = (Machine::random(), Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let base = network(&[&p, &a, &b, &c, &d]);
    let before = base.heads();
    let ops = vec![
        base.remove(&a, &before, &b.public().signing).unwrap(),
        base.remove(&b, &before, &a.public().signing).unwrap(),
        base.remove(&p, &before, &c.public().signing).unwrap(),
        base.remove(&c, &before, &p.public().signing).unwrap(),
    ];
    let sets = crate::mesh_log::members_in_every_order(&base, &ops);
    assert_eq!(sets.len(), 1, "orders disagree: {sets:?}");
    assert!(sets.iter().all(|set| !set.contains(&b.public().signing) && !set.contains(&c.public().signing)));
}

/// Audit 4, a shape mesh_invariants.rs never makes (sound): x, brought in by removed c's backdated admission, signs a
/// join with another network's y. Every order gives one member set, without x or y.
#[test]
fn a_never_members_join_brings_no_one_in() {
    let (a, b, c, x, y) = (Machine::random(), Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let base = network(&[&a, &b, &c]);
    let mut at_c = copy(&base);
    let brings_x = admission(&at_c, &c, &at_c.heads(), &x);
    at_c.add(&brings_x).unwrap();
    let at_y = network(&[&y]);
    let joined = crate::mesh_log::join(&x, &at_c, &y, &at_y);
    let ops = vec![base.remove(&a, &base.heads(), &c.public().signing).unwrap(), brings_x, at_y.ops().next().unwrap().to_vec(), joined];
    let sets = crate::mesh_log::members_in_every_order(&base, &ops);
    assert_eq!(sets, [of(&[&a, &b])].into(), "x's join brought someone in, or orders disagree");
}
