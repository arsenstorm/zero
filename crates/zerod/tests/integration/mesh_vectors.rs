//! CryptoKit interop vectors (build-dev/mesh/PLAN.md, item 25): a phone is a member, so it must check what members
//! sign and open what they seal. From fixed fake keys, zerod makes one of each signed thing (an identity record, a log
//! op, a config op, an envelope) into tests/fixtures/mesh-vectors.json, which ZeroCore's MeshVectorsTests checks with
//! CryptoKit. `ZERO_WRITE_FIXTURE=1` writes it; otherwise it must still be what this code makes, so a format change
//! fails here and on the Swift side.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zerod::mesh::config::{Config, Write};
use zerod::mesh::log::Log;
use zerod::mesh::seal::{hpke_seal, open};
use zerod::mesh::{Context, Machine, sign};

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mesh-vectors.json");
const NOW: u64 = 1_764_460_800_000;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The vectors, each checked by zerod's own code first.
fn vectors() -> Value {
    let (signer, recipient) = (Machine::from_bytes([1; 32], [2; 32]), Machine::from_bytes([3; 32], [4; 32]));
    let (nonce, ikm) = ([7u8; 32], [9u8; 32]);
    let signing = signer.public().signing;
    // A genesis op by hand, as `Log::genesis` makes one but with a fixed nonce: `Log::new` checks it.
    let mesh: [u8; 32] = Sha256::new().chain_update(b"zero mesh genesis").chain_update(signing).chain_update(nonce).finalize().into();
    let record = signer.identity(&mesh);
    let body = [&[1u8, 0][..], &nonce, &record].concat();
    let genesis = [body.clone(), sign(&signer.signing, Context::Op, &mesh, &body).to_vec()].concat();
    let log = Log::new(&genesis).expect("the genesis op checks");
    assert_eq!(log.id(&log.heads()).unwrap(), mesh, "the mesh id is the genesis id");

    let config_op = Config::default().make(&signer, &log, Write::Set, "fake.key", b"fake-value", NOW).unwrap();
    Config::default().add(&log, &config_op).expect("the config op checks");

    // An envelope by hand, as `seal::seal` makes one but with fixed keying material: `seal::open` checks it.
    let (name, generation, value) = ("fake-secret", 1u64, b"a fake secret value".as_slice());
    let header = [
        &[1u8][..],
        &1u16.to_be_bytes(),
        &log.root(),
        &signing,
        &recipient.public().noise,
        &[name.len() as u8],
        name.as_bytes(),
        &generation.to_be_bytes(),
    ]
    .concat();
    let info = [&b"zero mesh envelope"[..], &mesh, &header].concat();
    let body = [header.clone(), hpke_seal(&recipient.public().noise, &info, &[], value, ikm).unwrap()].concat();
    let envelope = [body.clone(), sign(&signer.signing, Context::Envelope, &mesh, &body).to_vec()].concat();
    let opened = open(&recipient, &log, &envelope).expect("the envelope opens");
    assert_eq!((opened.name.as_str(), opened.generation, opened.value.as_slice()), (name, generation, value));

    json!({
        "note": "Fake keys and values only. Each signed thing ends in its Ed25519 signature over: the context's length (one byte), the context, the mesh id, the rest.",
        "signingSeed": hex(&[1; 32]),
        "signingKey": hex(&signing),
        "genesisNonce": hex(&nonce),
        "mesh": hex(&mesh),
        "signed": [
            { "what": "identity record", "context": "zero mesh identity", "bytes": hex(&record) },
            { "what": "log op (genesis)", "context": "zero mesh op", "bytes": hex(&genesis) },
            { "what": "config op", "context": "zero mesh config", "bytes": hex(&config_op) },
            { "what": "envelope", "context": "zero mesh envelope", "bytes": hex(&envelope) },
        ],
        "envelope": {
            "recipientSecret": hex(&[4; 32]),
            "recipientKey": hex(&recipient.public().noise),
            "headerLength": header.len(),
            "value": String::from_utf8(value.to_vec()).unwrap(),
        },
    })
}

#[test]
fn the_cryptokit_vectors_are_what_zerod_makes() {
    let made = vectors();
    if std::env::var("ZERO_WRITE_FIXTURE").as_deref() == Ok("1") {
        std::fs::write(FIXTURE, serde_json::to_string_pretty(&made).unwrap() + "\n").unwrap();
    }
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(FIXTURE).expect("the fixture")).unwrap();
    assert_eq!(kept, made, "tests/fixtures/mesh-vectors.json isn't what zerod makes: ZERO_WRITE_FIXTURE=1 writes it");
}

// Phase 8: what a phone checks without the log (build-dev/mesh/phase8.md), and what it signs.

const PHONE_VECTORS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/phone-vectors.json");
const PHONE_XX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/phone-xx.json");

fn b64(bytes: &[u8]) -> String {
    zerod::images::base64(bytes)
}

/// A Remove op by `author` of `target`, after `parents`, signed under `id`: as `Log::remove` makes one.
fn removal(author: &Machine, parents: &[[u8; 32]], target: &[u8; 32], id: &[u8; 32]) -> Vec<u8> {
    let body = [&[1u8, 3][..], &(parents.len() as u16).to_be_bytes(), &parents.concat(), &author.public().signing, target].concat();
    [body.clone(), sign(&author.signing, Context::Op, id, &body).to_vec()].concat()
}

/// Three Macs (a, m, c), their records, and removals as zerod shows a phone them: a's of m and m's of a (mutual,
/// both kept: the phone uses neither), and three it must ignore (a stranger's, a's with its signature flipped, a's
/// signed under another network's id).
fn phone_vectors() -> Value {
    let (a, m, c, stranger) = (
        Machine::from_bytes([1; 32], [2; 32]),
        Machine::from_bytes([3; 32], [4; 32]),
        Machine::from_bytes([5; 32], [6; 32]),
        Machine::from_bytes([7; 32], [8; 32]),
    );
    let (mesh, other, parent) = ([5u8; 32], [6u8; 32], [9u8; 32]);
    // The layout is `Log::remove`'s: one made over a real log's heads is the same shape.
    let log = crate::mesh_log::network(&[&a, &m]);
    let heads = log.heads();
    assert_eq!(log.remove(&a, &heads, &m.public().signing).unwrap(), removal(&a, &heads, &m.public().signing, &log.id(&heads).unwrap()));
    let member = |x: &Machine, name: &str| json!({"machine": hex(&x.public().signing), "key": b64(&x.public().noise), "name": name, "record": b64(&x.identity(&mesh))});
    let said = |op: Vec<u8>, id: &[u8; 32]| json!({"op": b64(&op), "id": b64(id)});
    let mut flipped = removal(&a, &[parent], &c.public().signing, &mesh);
    *flipped.last_mut().unwrap() ^= 1;
    json!({
        "note": "Fake keys only. A network event as zerod's phone link starts, its removals the counted Remove ops.",
        "mesh": b64(&mesh),
        "network": {
            "event": "network",
            "members": [member(&a, "A"), member(&m, "M"), member(&c, "C")],
            "removals": [
                said(removal(&a, &[parent], &m.public().signing, &mesh), &mesh),
                said(removal(&m, &[parent], &a.public().signing, &mesh), &mesh),
                said(removal(&stranger, &[parent], &c.public().signing, &mesh), &mesh),
                said(flipped, &mesh),
                said(removal(&a, &[parent], &c.public().signing, &other), &mesh),
            ],
        },
        "usable": [b64(&c.public().noise)],
    })
}

#[test]
fn the_phone_vectors_are_what_zerod_makes() {
    let made = phone_vectors();
    if std::env::var("ZERO_WRITE_FIXTURE").as_deref() == Ok("1") {
        std::fs::write(PHONE_VECTORS, serde_json::to_string_pretty(&made).unwrap() + "\n").unwrap();
    }
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(PHONE_VECTORS).expect("the fixture")).unwrap();
    assert_eq!(kept, made, "tests/fixtures/phone-vectors.json isn't what zerod makes: ZERO_WRITE_FIXTURE=1 writes it");
}

/// The phone's record as ZeroCore makes it with CryptoKit (randomized signatures: written by MeshPhoneTests), and the
/// admission's handshake with fixed keys: zerod opens the record as a phone's, never a Mac's, and makes the Mac's
/// side of the handshake again byte for byte.
#[test]
fn zerod_takes_the_phone_apps_record_and_admission() {
    let f: Value = serde_json::from_str(&std::fs::read_to_string(PHONE_XX).expect("the fixture")).unwrap();
    let bytes = |v: &Value| zerod::images::unbase64(v.as_str().unwrap()).unwrap();
    let (mesh, record): ([u8; 32], Vec<u8>) = (bytes(&f["mesh"]).try_into().unwrap(), bytes(&f["record"]));
    let phone = Machine::from_bytes(bytes(&f["keys"]["signing"]).try_into().unwrap(), bytes(&f["keys"]["noise"]).try_into().unwrap());
    let opened = zerod::mesh::Identity::open_member(&mesh, &record).expect("the app's record opens");
    assert!(opened.phone);
    assert_eq!((opened.signing, opened.noise), (phone.public().signing, phone.public().noise), "CryptoKit's keys are zerod's");
    assert!(zerod::mesh::Identity::open(&mesh, &record).is_err(), "never a Mac's");
    for at in [0, 1, 40, record.len() - 1] {
        let mut bad = record.clone();
        bad[at] ^= 1;
        assert!(zerod::mesh::Identity::open_member(&mesh, &bad).is_err(), "byte {at} changed and it still opened");
    }
    let key = |name: &str| zerod::noise::Key::from_bytes(bytes(&f["keys"][name]).try_into().unwrap());
    let messages: Vec<Vec<u8>> = f["messages"].as_array().unwrap().iter().map(bytes).collect();
    let mut mac = zerod::noise::Handshake::with_both(false, key("mac"), key("macEphemeral"), zerod::mesh::phone::ADMIT);
    assert_eq!(mac.read(&messages[0]).unwrap(), zerod::mesh::phone::ADMIT);
    assert_eq!(mac.write(&bytes(&f["payloads"][1])).unwrap(), messages[1]);
    let third = mac.read(&messages[2]).unwrap();
    assert_eq!(third, bytes(&f["payloads"][2]));
    assert_eq!(mac.remote(), Some(phone.public().noise));
    assert_eq!(mac.hash().to_vec(), bytes(&f["hash"]));
    let (code, rest) = third.split_at(6);
    assert_eq!(code, b"123456");
    assert_eq!(&rest[..zerod::mesh::RECORD], record.as_slice(), "the third message carries the record");
    assert_eq!(zerod::mesh::admitting(&mesh, &rest[..zerod::mesh::RECORD], &mac).unwrap().0, opened);
}
