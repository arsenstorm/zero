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
