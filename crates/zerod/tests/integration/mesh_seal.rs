//! Sealed envelopes (mesh/seal.rs): HPKE against RFC 9180's vector, OpenSSL's and CryptoKit's, then what an
//! outsider, a removed member or another recipient tries with an envelope, and that it fails. Only fake secrets.

use crate::mesh_log::network;
use zerod::mesh::log::{BAD_SIGNATURE, NOT_A_MEMBER, Refused};
use zerod::mesh::seal::{DOESNT_OPEN, NOT_FOR_ME, Opened, hpke_open, hpke_seal, open, seal, seal_to_members};
use zerod::mesh::{Context, Identity, Machine, sign};
use zerod::noise::Key;

const SECRET: &[u8] = b"fake-token-not-a-real-one";

fn hex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}

fn key(text: &str) -> [u8; 32] {
    hex(text).try_into().unwrap()
}

/// RFC 9180, A.2.1: DHKEM(X25519, HKDF-SHA256), HKDF-SHA256, ChaCha20Poly1305, base mode, sequence 0.
#[test]
fn hpke_is_rfc_9180s_vector() {
    let ikm = key("909a9b35d3dc4713a5e72a4da274b55d3d3821a37e5d099e74a647db583a904b");
    let recipient = Key::from_bytes(key("8057991eef8f1f1af18f4a9491d16a1ce333f695d4db8e38da75975c4478e0fb"));
    assert_eq!(recipient.public(), key("4310ee97d88cc1f088a5576c77ab0cf5c3ac797f3d95139c6c84b5429c59662a"));
    let (info, aad) = (hex("4f6465206f6e2061204772656369616e2055726e"), hex("436f756e742d30"));
    let plain = hex("4265617574792069732074727574682c20747275746820626561757479");
    let sealed = hpke_seal(&recipient.public(), &info, &aad, &plain, ikm).unwrap();
    let expected = [
        hex("1afa08d3dec047a643885163f1180476fa7ddb54c6a8029ea33f95796bf2ac4a"),
        hex("1c5250d8034ec2b784ba2cfd69dbdb8af406cfe3ff938e131f0def8c8b60b4db21993c62ce81883d2dd1b51a28"),
    ]
    .concat();
    assert_eq!(sealed, expected);
    assert_eq!(hpke_open(&recipient, &info, &aad, &sealed), Some(plain));
}

/// Sealed by Python's `cryptography` (OpenSSL's HPKE, the same suite) to RFC 9180's recipient key, info
/// "zero mesh test info", no aad: it opens here.
#[test]
fn hpke_opens_what_openssl_sealed() {
    let recipient = Key::from_bytes(key("8057991eef8f1f1af18f4a9491d16a1ce333f695d4db8e38da75975c4478e0fb"));
    let sealed = hex(concat!(
        "6f2bb039eba6d3d72741c5130d1bfa926ec98a76ef02c2df616829dcb1cf2f4b",
        "8db541ea4076f498c4612f1a4a2e629f82d456316e07ba0227c90bc02d",
    ));
    assert_eq!(hpke_open(&recipient, b"zero mesh test info", &[], &sealed).as_deref(), Some(b"a fake secret".as_slice()));
    assert_eq!(hpke_open(&recipient, b"zero mesh test infO", &[], &sealed), None);
}

/// Sealed by CryptoKit's HPKE, as a phone will (tests/fixtures/mesh-seal-cryptokit.swift), to the same key and info:
/// it opens here.
#[test]
fn hpke_opens_what_cryptokit_sealed() {
    let recipient = Key::from_bytes(key("8057991eef8f1f1af18f4a9491d16a1ce333f695d4db8e38da75975c4478e0fb"));
    let sealed = hex(concat!(
        "caa03c4e0d6d251378f3e0cece132098c1c6dd12a9676ce795a2ed78e9fd671d",
        "dcc87f8cd8495be72ea8aef0602106db8b2f8e2cbe26b30ae75efce461",
    ));
    assert_eq!(hpke_open(&recipient, b"zero mesh test info", &[], &sealed).as_deref(), Some(b"a fake secret".as_slice()));
}

fn for_whom(sealed: &[(Identity, Vec<u8>)], whom: &Machine) -> Vec<u8> {
    sealed.iter().find(|(m, _)| *m == whom.public()).map(|(_, e)| e.clone()).unwrap()
}

#[test]
fn every_member_gets_one_that_only_it_opens() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let log = network(&[&a, &b, &c]);
    let sealed = seal_to_members(&a, &log, "slack/T1", 1, SECRET).unwrap();
    assert_eq!(sealed.iter().map(|(m, _)| *m).collect::<Vec<_>>().len(), 2);
    for member in [&b, &c] {
        let opened = open(member, &log, &for_whom(&sealed, member)).unwrap();
        assert_eq!(
            opened,
            Opened { sender: a.public(), name: "slack/T1".into(), generation: 1, value: SECRET.to_vec(), parents: log.heads() }
        );
    }
    // No envelope holds the secret's bytes.
    assert!(sealed.iter().all(|(_, e)| !e.windows(SECRET.len()).any(|w| w == SECRET)));
}

#[test]
fn a_tampered_envelope_fails() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let good = seal(&a, &log, &b.public(), "slack/T1", 1, SECRET).unwrap();
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert!(open(&b, &log, &bad).is_err(), "byte {at} changed and it opened");
    }
}

/// b's envelope pointed at c, with the signature as it was: the signature names b.
#[test]
fn a_re_targeted_envelope_fails() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let log = network(&[&a, &b, &c]);
    let mut envelope = seal(&a, &log, &b.public(), "slack/T1", 1, SECRET).unwrap();
    let at = envelope.windows(32).position(|w| w == b.public().noise).unwrap();
    envelope[at..at + 32].copy_from_slice(&c.public().noise);
    assert_eq!(open(&c, &log, &envelope), Err(Refused::Invalid(BAD_SIGNATURE)));
}

#[test]
fn an_envelope_replayed_to_another_recipient_fails() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let log = network(&[&a, &b, &c]);
    let envelope = seal(&a, &log, &b.public(), "slack/T1", 1, SECRET).unwrap();
    assert_eq!(open(&c, &log, &envelope), Err(Refused::Invalid(NOT_FOR_ME)));
}

#[test]
fn an_envelope_signed_by_a_non_member_fails() {
    let (a, b, stranger) = (Machine::random(), Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let envelope = seal(&stranger, &log, &b.public(), "slack/T1", 1, SECRET).unwrap();
    assert_eq!(open(&b, &log, &envelope), Err(Refused::Invalid(NOT_A_MEMBER)));
    // One from another network, after ops this log doesn't hold.
    let (x1, x2) = (Machine::random(), Machine::random());
    let x = network(&[&x1, &x2]);
    let envelope = seal(&x1, &x, &b.public(), "slack/T1", 1, SECRET).unwrap();
    assert_eq!(open(&b, &log, &envelope), Err(Refused::ParentsMissing));
}

#[test]
fn after_a_removal_a_rotation_seals_the_new_value_to_the_rest_and_none_to_the_removed() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let before = seal(&c, &log, &b.public(), "slack/T1", 1, SECRET).unwrap();
    log.add(&log.remove(&a, &log.heads(), &c.public().signing).unwrap()).unwrap();
    let rotated = seal_to_members(&a, &log, "slack/T1", 2, b"fake-token-rotated").unwrap();
    assert_eq!(rotated.iter().map(|(m, _)| *m).collect::<Vec<_>>(), vec![b.public()]);
    let opened = open(&b, &log, &rotated[0].1).unwrap();
    assert_eq!((opened.generation, opened.value), (2, b"fake-token-rotated".to_vec()));
    // The removed machine can't open b's, nor send one that's taken: what it sealed before is refused now.
    assert!(open(&c, &log, &rotated[0].1).is_err());
    assert_eq!(open(&b, &log, &before), Err(Refused::Invalid(NOT_A_MEMBER)));
}

/// A member takes an envelope, changes the header (the generation, here: a stale value passed off as the newest),
/// keeps the sealed bytes and signs it again as its own: the signature checks, but the HPKE info binds the header
/// it was sealed under, so it doesn't open.
#[test]
fn a_re_signed_envelope_with_a_changed_header_doesnt_open() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let envelope = seal(&a, &log, &b.public(), "slack/T1", 1, SECRET).unwrap();
    let name_at = 3 + 32 * usize::from(u16::from_be_bytes([envelope[1], envelope[2]])) + 64;
    let generation_at = name_at + 1 + usize::from(envelope[name_at]);
    let mut body = envelope[..envelope.len() - 64].to_vec();
    body[generation_at..generation_at + 8].copy_from_slice(&9u64.to_be_bytes());
    let id = log.id(&log.heads()).unwrap();
    let resigned = [body.clone(), sign(&a.signing, Context::Envelope, &id, &body).to_vec()].concat();
    assert_eq!(open(&b, &log, &resigned), Err(Refused::Invalid(DOESNT_OPEN)));
}

/// A rotation that can't seal to every member (here a name too long to write) is an error, never a list that leaves
/// members out.
#[test]
fn a_rotation_that_cant_seal_to_everyone_is_an_error() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let name = "n".repeat(256);
    assert!(seal_to_members(&a, &log, &name, 2, SECRET).is_err());
}
