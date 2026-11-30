//! The mesh audit (build-dev/mesh/PLAN.md, item 6): each test is an attack that works today, so each is ignored until
//! its fault is fixed. Run them with `cargo test -p zerod --test integration mesh_audit -- --ignored`.

use std::time::Duration;

use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, watch};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::mesh_link::pipe;
use crate::mesh_log::{admission, keys, network, of};
use zerod::mesh::link::{Frames, NotLinked, dial};
use zerod::mesh::seal::seal_to_members;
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
    let mut handshake = Handshake::new(false, b.noise.clone());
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
#[ignore = "audit: dial reads a removal's ops with no total deadline (link.rs:176)"]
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

/// link.rs:177: each "op" of a removal is kept whatever its size (up to the joiner's 64 MiB), though no op is more
/// than a few KiB: one answerer fills the dialer's memory.
#[tokio::test]
#[ignore = "audit: dial keeps removal ops of any size (link.rs:177)"]
async fn a_dialer_keeps_no_removal_op_bigger_than_an_op() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let (_members, members) = watch::channel(log.members());
    let (dialing, answering) = pipe();
    tokio::spawn(async move {
        let (to, mut sealing, _from) = answer_removed(&b, answering).await;
        say(&to, &mut sealing, &vec![0; 1 << 20]).await;
    });
    if let Err(NotLinked::Removed(path)) = dial(&a.noise, members, dialing).await {
        let biggest = path.iter().map(Vec::len).max().unwrap_or(0);
        assert!(biggest <= 65535, "kept a {biggest}-byte op");
    }
}

/// log.rs:131 writes an op's parent count as `len as u8`, and seal.rs:100 gives no envelope past 255. b, removed,
/// backdates 255 admissions to before its removal: each is taken (b was a member there) and counts for nothing, but
/// each is a head. Now no member's op over its heads is readable, and a rotation after the removal seals to no one.
#[test]
#[ignore = "audit: 256 heads make every new op unreadable and every seal fail (log.rs:131, seal.rs:100)"]
fn a_removed_machines_backdated_ops_dont_stop_the_network() {
    let (a, b, c, d) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let before = at_a.heads();
    at_a.add(&at_a.remove(&a, &before, &b.public().signing).unwrap()).unwrap();
    for _ in 0..255 {
        let op = admission(&at_a, &b, &before, &Machine::random());
        at_a.add(&op).unwrap();
    }
    assert_eq!(keys(&at_a), of(&[&a, &c]));
    assert_eq!(seal_to_members(&a, &at_a, "fake token", 2, b"fake value").len(), 1, "the rotation sealed to no one");
    let op = admission(&at_a, &a, &at_a.heads(), &d);
    assert!(at_a.add(&op).is_ok(), "a's admission over its heads isn't an op");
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

/// mesh.rs:141 (`admitting`), and pair.rs:166 (`theirs`) the same way: a finished handshake is taken as proof that
/// the record's X25519 key is held. For a low-order key it proves nothing: the responder's `se` is all zeros, so
/// anyone finishes the handshake as that key with no private key at all. Here an initiator written by hand claims
/// the key 0; admitted, that member is anyone's to be on a link (the relay's too), which only checks the key.
#[test]
#[ignore = "audit: a low-order X25519 key passes the handshake's proof of possession (mesh.rs:141, pair.rs:166)"]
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
