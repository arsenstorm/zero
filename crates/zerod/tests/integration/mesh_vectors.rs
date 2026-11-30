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
use zerod::noise::{Handshake, Key};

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

/// `machine`'s genesis with a fixed nonce, as `Log::genesis` makes one.
fn genesis(machine: &Machine, nonce: u8) -> (Vec<u8>, [u8; 32]) {
    let id: [u8; 32] =
        Sha256::new().chain_update(b"zero mesh genesis").chain_update(machine.public().signing).chain_update([nonce; 32]).finalize().into();
    let body = [&[1u8, 0][..], &[nonce; 32], &machine.identity(&id)].concat();
    ([body.clone(), sign(&machine.signing, Context::Op, &id, &body).to_vec()].concat(), id)
}

/// A finished handshake between two machines, its ephemeral keys fixed: the same hash each time.
fn shaken(initiator: &Machine, responder: &Machine, seed: u8) -> (Handshake, Handshake) {
    let key = |byte: u8| Key::from_bytes([byte; 32]);
    let mut i = Handshake::with_both(true, initiator.noise.clone(), key(seed), b"");
    let mut r = Handshake::with_both(false, responder.noise.clone(), key(seed + 1), b"");
    r.read(&i.write(&[]).unwrap()).unwrap();
    i.read(&r.write(&[]).unwrap()).unwrap();
    r.read(&i.write(&[]).unwrap()).unwrap();
    (i, r)
}

fn said(op: &[u8], id: &[u8; 32]) -> Value {
    json!({"op": b64(op), "id": b64(id)})
}

/// The Macs a, m and c, one network, made by zerod's own log with fixed keys: a's genesis, m admitted by a, c's
/// genesis joined by a join of a and c. Then scenarios as a phone hears them, each step what it then uses (X25519
/// keys), what it may only read, and whether it's out: both the phone app (MeshPhoneTests) and zerod's fake phone
/// replay them.
fn phone_vectors() -> Value {
    let [a, m, c, x, y, z, stranger] = [1u8, 3, 5, 7, 9, 11, 13].map(|s| Machine::from_bytes([s; 32], [s + 1; 32]));
    let (a_genesis, _) = genesis(&a, 21);
    let (c_genesis, _) = genesis(&c, 22);
    let mut log = Log::new(&a_genesis).unwrap();
    let heads = log.heads();
    let (_, admitter) = shaken(&m, &a, 31);
    log.add(&log.admit(&a, &heads, &m.identity(&log.id(&heads).unwrap()), &admitter).unwrap()).unwrap();
    let (a_heads, c_heads) = (log.heads(), vec![log.add(&c_genesis).unwrap()]);
    let (at_a, at_c) = shaken(&a, &c, 33);
    let body = Log::join_body(&a_heads, &c_heads, &a.public().signing, &c.public().signing, &at_a).unwrap();
    let join = Log::join(&body, &log.sign_join(&a, &body, &at_a).unwrap(), &log.sign_join(&c, &body, &at_c).unwrap());
    log.add(&join).unwrap();
    let members: Vec<[u8; 32]> = log.members().iter().map(|i| i.signing).collect();
    assert_eq!(members.len(), 3, "a, m and c");
    let (heads, mesh) = (log.heads(), log.id(&log.heads()).unwrap());
    let ops: Vec<Value> = log.introductions().iter().map(|(op, id)| said(op, id)).collect();
    assert_eq!(ops.len(), 4, "two geneses, an admission, a join");
    let remove = |by: &Machine, of: &Machine| said(&log.remove(by, &heads, &of.public().signing).unwrap(), &mesh);
    let named = |macs: &[&Machine]| -> Vec<Value> { macs.iter().map(|x| json!({"machine": hex(&x.public().signing)})).collect() };
    let event = |members: Vec<Value>, ops: Vec<Value>, removals: Vec<Value>| json!({"event": "network", "members": members, "ops": ops, "removals": removals});
    let keys = |macs: &[&Machine]| -> Vec<String> {
        let mut keys: Vec<String> = macs.iter().map(|x| b64(&x.public().noise)).collect();
        keys.sort();
        keys
    };
    let step = |admission: bool, event: Value, usable: &[&Machine], readable: &[&Machine], out: bool| json!({"admission": admission, "event": event, "usable": keys(usable), "readable": keys(readable), "out": out});
    // m's own: x's genesis and a join of m and x, both of which m signs (it holds x).
    let (x_genesis, x_id) = genesis(&x, 23);
    let (by_m, _) = shaken(&x, &m, 35);
    let mx = Log::join_body(&[[1; 32]], &[[2; 32]], &m.public().signing, &x.public().signing, &by_m).unwrap();
    let mx = Log::join(&mx, &sign(&m.signing, Context::Op, &[7; 32], &mx), &sign(&x.signing, Context::Op, &[7; 32], &mx));
    // a's signed admission of y's record, y's X25519 key of small order.
    let y_body = zerod::mesh::Identity { noise: [0; 32], ..y.public() }.body();
    let y_record = [&y_body[..], &sign(&y.signing, Context::Identity, &mesh, &y_body)].concat();
    let y_admit = [&[1u8, 1, 0, 1][..], &heads[0], &a.public().signing, &y_record, &[0; 32]].concat();
    let y_admit = [y_admit.clone(), sign(&a.signing, Context::Op, &mesh, &y_admit).to_vec()].concat();
    let (z_genesis, z_id) = genesis(&z, 24);
    // Joins of m and z that m signs both sides of: z's signature is m's, as taker or as giver.
    let (by_z, _) = shaken(&z, &m, 37);
    let half = |taker: &Machine, giver: &Machine| {
        let body = Log::join_body(&[[3; 32]], &[[4; 32]], &taker.public().signing, &giver.public().signing, &by_z).unwrap();
        let signature = sign(&m.signing, Context::Op, &[7; 32], &body);
        said(&Log::join(&body, &signature, &signature), &[7; 32])
    };
    let mut flipped = log.remove(&a, &heads, &c.public().signing).unwrap();
    *flipped.last_mut().unwrap() ^= 1;
    let mac = |x: &Machine, name: &str| json!({"name": name, "machine": hex(&x.public().signing), "key": b64(&x.public().noise), "record": b64(&x.identity(&mesh))});
    json!({
        "note": "Fake keys only. Network events as zerod's phone link starts, and what a phone then does by its rule.",
        "mesh": b64(&mesh),
        "macs": [mac(&a, "A"), mac(&m, "M"), mac(&c, "C")],
        "scenarios": [
            {"what": "admitted among a alone: m by a's admission, c by the join", "steps": [
                step(true, event(named(&[&a]), ops.clone(), vec![]), &[&a, &m, &c], &[], false),
            ]},
            {"what": "m tells of Macs it holds; then the removals", "steps": [
                step(true, event(named(&[&a, &m, &c]), ops.clone(), vec![]), &[&a, &m, &c], &[], false),
                step(false, event(named(&[&x]), vec![], vec![]), &[&a, &m, &c], &[], false),
                step(false, event(vec![], [ops.clone(), vec![said(&x_genesis, &x_id)]].concat(), vec![]), &[&a, &m, &c], &[], false),
                step(false, event(vec![], vec![said(&y_admit, &mesh), said(&z_genesis, &z_id), half(&m, &z), half(&z, &m)], vec![]), &[&a, &m, &c], &[], false),
                step(false, event(vec![], vec![said(&mx, &[7; 32])], vec![]), &[&a, &m, &c, &x], &[], false),
                step(false, event(vec![], vec![], vec![
                    remove(&a, &m),
                    said(&removal(&stranger, &heads, &c.public().signing, &mesh), &mesh),
                    said(&flipped, &mesh),
                    said(&log.remove(&a, &heads, &c.public().signing).unwrap(), &[6; 32]),
                ]), &[&a, &c], &[&m, &x], false),
                step(false, event(vec![], vec![], vec![remove(&m, &a)]), &[&c], &[&a, &m, &x], false),
                step(false, event(vec![], vec![], vec![remove(&a, &c)]), &[], &[&a, &m, &c, &x], true),
            ]},
            {"what": "the order of hearing: m's word first, then a's, read", "steps": [
                step(true, event(named(&[&a, &m, &c]), ops.clone(), vec![]), &[&a, &m, &c], &[], false),
                step(false, event(named(&[&m]), ops.clone(), vec![remove(&m, &a), remove(&m, &c)]), &[&m], &[&a, &c], false),
                step(false, event(named(&[&a, &c]), ops, vec![remove(&a, &m)]), &[], &[&a, &m, &c], true),
            ]},
        ],
    })
}

#[test]
fn the_phone_vectors_are_what_zerod_makes() {
    let made = phone_vectors();
    let sorted = |keys: std::collections::BTreeSet<[u8; 32]>| -> Value {
        keys.iter().map(|k| b64(k)).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>().into()
    };
    for scenario in made["scenarios"].as_array().unwrap() {
        let mut phone = crate::mesh_phones::FakePhone::new();
        for (at, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
            if step["admission"] == true {
                phone.admitted(&step["event"])
            } else {
                phone.hear(&step["event"])
            }
            let what = format!("{}, step {at}", scenario["what"]);
            assert_eq!(sorted(phone.usable()), step["usable"], "usable: {what}");
            assert_eq!(sorted(phone.readable()), step["readable"], "readable: {what}");
            assert_eq!(Value::from(phone.out()), step["out"], "out: {what}");
        }
    }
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
