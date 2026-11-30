//! The mesh's machine identities (mesh.rs): a record opens only when its signing key has signed it, in this mesh, for
//! this purpose, and is admitted only over a finished handshake on its X25519 key. Each test is what an attacker
//! tries, and that it fails.

use zerod::mesh::{Context, Identity, Machine, MeshId, RECORD, admitting, sign};
use zerod::noise::{Handshake, Key};

const MESH: MeshId = [7; 32];

fn hex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}

/// A record from its parts: what an attacker assembles.
fn record(identity: Identity, signature: [u8; 64]) -> Vec<u8> {
    [&identity.body()[..], &signature].concat()
}

/// Noise XX between two keys, as far as `messages` (3: finished): the initiator's handshake and the responder's.
fn shake(initiator: &Key, responder: &Key, messages: u8) -> (Handshake, Handshake) {
    let (mut i, mut r) = (Handshake::new(true, initiator.clone()), Handshake::new(false, responder.clone()));
    for step in 0..messages {
        match step % 2 {
            0 => r.read(&i.write(&[]).unwrap()).unwrap(),
            _ => i.read(&r.write(&[]).unwrap()).unwrap(),
        };
    }
    (i, r)
}

#[test]
fn a_machines_record_opens_to_its_keys() {
    let machine = Machine::random();
    let record = machine.identity(&MESH);
    assert_eq!(record.len(), RECORD);
    assert_eq!(Identity::open(&MESH, &record).unwrap(), machine.public());
}

#[test]
fn a_record_claiming_another_machines_signing_key_fails() {
    let (victim, attacker) = (Machine::random(), Machine::random());
    let claimed = Identity { signing: victim.public().signing, noise: attacker.public().noise, phone: false };
    let own = sign(&attacker.signing, Context::Identity, &MESH, &claimed.body());
    let copied: [u8; 64] = victim.identity(&MESH)[RECORD - 64..].try_into().unwrap();
    for signature in [own, copied] {
        assert!(Identity::open(&MESH, &record(claimed, signature)).is_err());
    }
}

/// Anyone can sign a record naming another machine's X25519 key: it opens, but no admitter takes it over a handshake
/// with any other key.
#[test]
fn a_record_claiming_another_machines_x25519_key_is_not_admitted_without_a_handshake_on_it() {
    let (victim, attacker, admitter) = (Machine::random(), Machine::random(), Machine::random());
    let claimed = Identity { signing: attacker.public().signing, noise: victim.public().noise, phone: false };
    let forged = record(claimed, sign(&attacker.signing, Context::Identity, &MESH, &claimed.body()));
    assert!(Identity::open(&MESH, &forged).is_ok());
    // The attacker can shake hands only with its own key, the admitter on either side.
    let (joining, admitting_side) = shake(&attacker.noise, &admitter.noise, 3);
    assert!(admitting(&MESH, &forged, &admitting_side).is_err());
    let (admitting_side, _) = shake(&admitter.noise, &attacker.noise, 3);
    assert!(admitting(&MESH, &forged, &admitting_side).is_err());
    drop(joining);
}

#[test]
fn an_unfinished_handshake_admits_no_one() {
    let (joining, admitter) = (Machine::random(), Machine::random());
    // After two messages the initiator knows the remote key, but the handshake isn't done.
    let (admitter_side, _) = shake(&admitter.noise, &joining.noise, 2);
    assert_eq!(admitter_side.remote(), Some(joining.public().noise));
    assert!(admitting(&MESH, &joining.identity(&MESH), &admitter_side).is_err());
}

#[test]
fn a_finished_handshake_on_the_records_key_admits_it_with_its_hash() {
    let (joining, admitter) = (Machine::random(), Machine::random());
    let record = joining.identity(&MESH);
    let (joining_side, admitter_side) = shake(&joining.noise, &admitter.noise, 3);
    assert_eq!(admitting(&MESH, &record, &admitter_side).unwrap(), (joining.public(), joining_side.hash()));
    let (admitter_side, joining_side) = shake(&admitter.noise, &joining.noise, 3);
    assert_eq!(admitting(&MESH, &record, &admitter_side).unwrap(), (joining.public(), joining_side.hash()));
}

#[test]
fn a_signature_made_for_another_purpose_fails() {
    let machine = Machine::random();
    let public = machine.public();
    assert!(Identity::open(&MESH, &record(public, sign(&machine.signing, Context::Identity, &MESH, &public.body()))).is_ok());
    assert!(Identity::open(&MESH, &record(public, sign(&machine.signing, Context::Op, &MESH, &public.body()))).is_err());
}

#[test]
fn a_record_from_another_mesh_fails() {
    assert!(Identity::open(&[8; 32], &Machine::random().identity(&MESH)).is_err());
}

#[test]
fn any_byte_changed_fails() {
    let good = Machine::random().identity(&MESH);
    // The X25519 key isn't under a signature of its own, but it's in the body the signing key signed.
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert!(Identity::open(&MESH, &bad).is_err(), "byte {at} changed and it still opened");
    }
    assert!(Identity::open(&MESH, &good[..RECORD - 1]).is_err());
    assert!(Identity::open(&MESH, &[&good[..], &[0]].concat()).is_err());
}

/// A weak signing key: the identity point, with a signature (R the identity point, s 0) that Ed25519's lax check takes
/// for any message. Only the strict check refuses it.
#[test]
fn a_weak_signing_key_fails() {
    let mut weak = [0u8; 32];
    weak[0] = 1;
    let mut signature = [0u8; 64];
    signature[0] = 1;
    let claimed = Identity { signing: weak, noise: Machine::random().public().noise, phone: false };
    assert!(Identity::open(&MESH, &record(claimed, signature)).is_err());
}

/// The record's X25519 key is the one RFC 7748 gives for its private key (section 6.1, Alice's).
#[test]
fn the_records_x25519_key_is_rfc_7748s() {
    let private: [u8; 32] = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a").try_into().unwrap();
    let public: [u8; 32] = hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a").try_into().unwrap();
    let machine = Machine::from_bytes([1; 32], private);
    assert_eq!(Identity::open(&MESH, &machine.identity(&MESH)).unwrap().noise, public);
}

/// Known answer: fixed keys and mesh give these exact bytes, so a change to the record, its context or its framing
/// shows here. Made independently with Python's `cryptography` (tests/fixtures/mesh-identity-kat.py checks a record
/// against it): both public keys derived there, and the signature made there byte for byte.
#[test]
fn the_record_is_its_known_answer() {
    let machine = Machine::from_bytes([1; 32], [2; 32]);
    let expected = concat!(
        "018a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5cce8d3ad1ccb633ec7b70c17814a5c7",
        "6ecd029685050d344745ba05870e587d590ce5b75e93b7c43796969cf8f1eb7651dd278d9df3683cc82fe4b484154dea",
        "f2b017e2dbbc929a5843a2f14ca806a913a23c85d821ebf314faab99d7f98fe705",
    );
    assert_eq!(machine.identity(&MESH).iter().map(|b| format!("{b:02x}")).collect::<String>(), expected);
}

/// A phone's record: the same keys, signed by CryptoKit's `Curve25519.Signing` (tests/fixtures/mesh-identity-
/// cryptokit.swift). CryptoKit's signatures are randomized, so not these bytes again, but the strict check takes them.
#[test]
fn a_record_cryptokit_signed_opens() {
    let record = hex(concat!(
        "018a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5cce8d3ad1ccb633ec7b70c17814a5c7",
        "6ecd029685050d344745ba05870e587d59d611f422adea750136994911feef08e78d6019ceab5b964af1e252a28543f9",
        "bed47754c79260175d76d0f3a6106cbc74f91b1005d3c1e0c55d107ef02940b90a",
    ));
    assert_eq!(Identity::open(&MESH, &record).unwrap(), Machine::from_bytes([1; 32], [2; 32]).public());
}

/// Every small-order X25519 point, in each encoding (libsodium's list: 0, 1, the two of order 8, and p - 1, p, p + 1):
/// a record naming one is refused, as a handshake on it proves no key is held.
#[test]
fn a_record_with_a_small_order_x25519_key_fails() {
    let mesh = [7u8; 32];
    for point in [
        "0000000000000000000000000000000000000000000000000000000000000000",
        "0100000000000000000000000000000000000000000000000000000000000000",
        "e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800",
        "5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157",
        "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
    ] {
        let noise: [u8; 32] =
            (0..32).map(|i| u8::from_str_radix(&point[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<_>>().try_into().unwrap();
        let machine = Machine::random();
        let body = Identity { signing: machine.public().signing, noise, phone: false }.body();
        let record = [&body[..], &sign(&machine.signing, Context::Identity, &mesh, &body)].concat();
        assert!(Identity::open(&mesh, &record).is_err(), "{point} was taken");
    }
    // A machine's own key still is.
    let machine = Machine::random();
    assert_eq!(Identity::open(&mesh, &machine.identity(&mesh)), Ok(machine.public()));
}
