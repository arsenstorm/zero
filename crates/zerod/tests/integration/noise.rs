//! zerod's Noise (noise.rs) against the apps' own (ZeroCore's Noise.swift): the handshake the Swift test wrote with fixed
//! keys (tests/fixtures/noise-xx.json) made again here byte for byte, from either side, and what's sealed after.

use serde_json::Value;
use zerod::images::unbase64;
use zerod::noise::{Handshake, Joiner, Key, open_note, pieces, seal_note};

fn fixture() -> Value {
    let path = format!("{}/tests/fixtures/noise-xx.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    unbase64(value.as_str().unwrap()).unwrap()
}

fn key(fixture: &Value, name: &str) -> Key {
    Key::from_bytes(bytes(&fixture["keys"][name]).try_into().unwrap())
}

fn frames(value: &Value) -> Vec<Vec<u8>> {
    value.as_array().unwrap().iter().map(bytes).collect()
}

#[test]
fn the_handshake_is_the_apps_byte_for_byte_from_either_side() {
    let f = fixture();
    let messages = frames(&f["messages"]);
    let hello = f["hello"].as_str().unwrap().as_bytes();
    let mac = key(&f, "mac");
    let phone = key(&f, "phone");

    // zerod as the Mac: it reads the phone's messages and writes the Mac's exactly as the app did.
    let mut responder = Handshake::with_ephemeral(false, mac.clone(), key(&f, "macEphemeral"));
    responder.read(&messages[0]).unwrap();
    assert_eq!(responder.write(&[]).unwrap(), messages[1]);
    assert_eq!(responder.read(&messages[2]).unwrap(), hello);
    assert_eq!(responder.remote(), Some(phone.public()));
    let mut to_phone = responder.split().unwrap();

    // zerod as the phone (a Mac joining another): its messages are the phone's.
    let mut initiator = Handshake::with_ephemeral(true, phone.clone(), key(&f, "phoneEphemeral"));
    assert_eq!(initiator.write(&[]).unwrap(), messages[0]);
    initiator.read(&messages[1]).unwrap();
    assert_eq!(initiator.remote(), Some(mac.public()));
    assert_eq!(initiator.write(hello).unwrap(), messages[2]);
    let mut to_mac = initiator.split().unwrap();

    // The lines after: each side seals as the app did, and opens what the app sealed, a long one in pieces.
    assert_eq!(pieces(f["up"]["plain"].as_str().unwrap().as_bytes(), &mut to_mac.send).unwrap(), frames(&f["up"]["frames"]));
    let mut joiner = Joiner::default();
    let down = frames(&f["down"]["frames"]);
    assert_eq!(joiner.add(&down[0], &mut to_mac.receive).unwrap().unwrap(), f["down"]["plain"].as_str().unwrap().as_bytes());
    assert_eq!(pieces(f["down"]["plain"].as_str().unwrap().as_bytes(), &mut to_phone.send).unwrap(), down);
    let long = frames(&f["long"]["frames"]);
    assert_eq!(long.len(), 2, "70 000 bytes are two pieces");
    let mut joiner = Joiner::default();
    let up = frames(&f["up"]["frames"]);
    assert_eq!(joiner.add(&up[0], &mut to_phone.receive).unwrap().unwrap(), f["up"]["plain"].as_str().unwrap().as_bytes());
    assert!(joiner.add(&long[0], &mut to_phone.receive).unwrap().is_none());
    assert_eq!(joiner.add(&long[1], &mut to_phone.receive).unwrap().unwrap(), vec![0x61; 70_000]);
}

/// A browser's static key stays in WebCrypto, never in the wasm (build-dev/web/remote.md): the handshake knows its
/// public half, and is given its one DH (`se`, message 3) from outside. Its messages are the app's all the same; with
/// no DH given, or before message 2, nothing is written.
#[test]
fn an_initiator_whose_key_is_kept_outside_makes_the_apps_handshake() {
    let f = fixture();
    let messages = frames(&f["messages"]);
    let hello = f["hello"].as_str().unwrap().as_bytes();
    let phone = key(&f, "phone");
    let mut outside = Handshake::outside(phone.public(), key(&f, "phoneEphemeral"));
    assert!(outside.give_se([0; 32]).is_err(), "before message 2 there is nothing to agree on");
    assert_eq!(outside.write(&[]).unwrap(), messages[0]);
    outside.read(&messages[1]).unwrap();
    assert_eq!(outside.remote(), Some(key(&f, "mac").public()));
    let re = outside.remote_ephemeral().expect("the Mac's ephemeral key, for the page's DH");
    assert_eq!(re, key(&f, "macEphemeral").public());
    let mut untold = Handshake::outside(phone.public(), key(&f, "phoneEphemeral"));
    untold.write(&[]).unwrap();
    untold.read(&messages[1]).unwrap();
    assert!(untold.write(hello).is_err(), "message 3 needs the DH");
    let se = x25519_dalek::StaticSecret::from(phone.bytes()).diffie_hellman(&x25519_dalek::PublicKey::from(re)).to_bytes();
    outside.give_se(se).unwrap();
    assert_eq!(outside.write(hello).unwrap(), messages[2]);
    let mut to_mac = outside.split().unwrap();
    assert_eq!(pieces(f["up"]["plain"].as_str().unwrap().as_bytes(), &mut to_mac.send).unwrap(), frames(&f["up"]["frames"]));
}

#[test]
fn a_tampered_or_replayed_frame_is_refused() {
    let f = fixture();
    let messages = frames(&f["messages"]);
    let mut responder = Handshake::with_ephemeral(false, key(&f, "mac"), key(&f, "macEphemeral"));
    responder.read(&messages[0]).unwrap();
    responder.write(&[]).unwrap();
    responder.read(&messages[2]).unwrap();
    let mut transport = responder.split().unwrap();
    let up = frames(&f["up"]["frames"]);
    let mut tampered = up[0].clone();
    tampered[0] ^= 1;
    assert!(Joiner::default().add(&tampered, &mut transport.receive.clone()).is_err());
    let mut joiner = Joiner::default();
    joiner.add(&up[0], &mut transport.receive).unwrap();
    assert!(joiner.add(&up[0], &mut transport.receive).is_err(), "a frame again fails: its nonce has passed");
}

#[test]
fn a_handshake_with_a_fresh_key_talks_and_learns_the_other() {
    let (phone, mac) = (Key::random(), Key::random());
    let mut i = Handshake::new(true, phone.clone());
    let mut r = Handshake::new(false, mac.clone());
    r.read(&i.write(&[]).unwrap()).unwrap();
    i.read(&r.write(&[]).unwrap()).unwrap();
    assert_eq!(r.read(&i.write(b"hi").unwrap()).unwrap(), b"hi");
    assert_eq!(i.remote(), Some(mac.public()));
    assert_eq!(r.remote(), Some(phone.public()));
    assert_ne!(Key::random().public(), Key::random().public());
}

#[test]
fn a_note_opens_only_on_its_phone_both_ways() {
    let f = fixture();
    let (mac, phone) = (key(&f, "mac"), key(&f, "phone"));
    let plain = f["note"]["plain"].as_str().unwrap().as_bytes();
    // The app's note opens here, so the key both derive is one.
    assert_eq!(open_note(&bytes(&f["note"]["sealed"]), &phone, &mac.public()).unwrap(), plain);
    // One sealed here, in CryptoKit's combined form (nonce, text, tag), opens on the phone and nowhere else.
    let sealed = seal_note(plain, &mac, &phone.public());
    assert_eq!(sealed.len(), 12 + plain.len() + 16);
    assert_eq!(open_note(&sealed, &phone, &mac.public()).unwrap(), plain);
    assert!(open_note(&sealed, &Key::random(), &mac.public()).is_err());
}
