//! A browser's join through the exports as the page calls them, against a Mac answering as zerod's join.rs does, and
//! the known-answer vector zerod's tests check too (standalone.rs `the_join_vector_is_the_pages`). One session test: the
//! exports keep one session, so its steps run in order.

use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use zero_noise::join::{admit_key, base64, code, fields, proof_input, signed};
use zero_noise::noise::{Handshake, Key};

const SYMBOLS: &[u8] = b"23456ABCDEFGHJKLMNPQRSTVWX";

#[test]
fn the_join_vector_is_zerods() {
    let admit = admit_key(SYMBOLS).unwrap();
    let public = base64(admit.verifying_key().as_bytes());
    assert_eq!(public, "otlCGjU9TFhrZbmLBFBnysTLQeK1Vnhw2eorBtSQrcg=", "secret-key.test.ts's, WebCrypto's");
    let machine = SigningKey::from_bytes(&[6; 32]);
    let network = machine.verifying_key().to_bytes();
    let (browser, mac) = (Key::from_bytes([3; 32]), Key::from_bytes([4; 32]));
    let mut b = Handshake::with_ephemeral(true, browser.clone(), Key::from_bytes([5; 32]));
    let mut m = Handshake::with_ephemeral(false, mac.clone(), Key::from_bytes([7; 32]));
    let first = b.write(b"zero join key v1").unwrap();
    m.read(&first).unwrap();
    let record = signed(&machine, b"zero join machine", &network, &fields(&[&base64(&mac.public()), &base64(&first[..32])]));
    let second = format!(r#"{{"network":"{}","machine":"{}"}}"#, base64(&network), base64(&record));
    b.read(&m.write(second.as_bytes()).unwrap()).unwrap();
    let h2 = b.hash();
    let body = fields(&[&base64(&proof_input(h2)), &base64(&browser.public()), "Laptop"]);
    let signed_bytes = [&[20u8][..], b"zero secret key join", &network, &body].concat();
    let proof = signed(&admit, b"zero secret key join", &network, &body);
    let third = format!(r#"{{"name":"Laptop","proof":"{}"}}"#, base64(&proof));
    m.read(&b.write(third.as_bytes()).unwrap()).unwrap();
    let endorsement = signed(&admit, b"zero secret key", &network, &fields(&[&public]));
    let made = [
        base64(&network),
        base64(&record),
        base64(&h2),
        base64(&signed_bytes),
        base64(&proof),
        base64(&b.hash()),
        base64(&endorsement),
        code(b.hash()).unwrap(),
    ];
    let vector = [
        "iodf/x6zhFFXes1a/uQFRWVo3XyJ4JCGOgVXvHr0nxc=",
        "Wgcy+UMN6hURcUdqBCnOaR//6QIKrHe80m/1tLKYYzxJpp6z2mY5qxVsjRk7HsNC0R8aTiCSWA+jD0WU40zmBw==",
        "75HvkgJuMwtsK/QxnZ6P+N4TfAiFGFEEyzpcs0CwCeY=",
        "FHplcm8gc2VjcmV0IGtleSBqb2luiodf/x6zhFFXes1a/uQFRWVo3XyJ4JCGOgVXvHr0nxcAAAAsc1RIUTVjRTJOSFBVNVZRdVJsSHNtSWhYR1g1V1JJVHVmdkh1R25tQU92bz0AAAAsWGY3ZE8ydlVmMitpanVGZGxwMWJzT3BUZDAxSWk5cjUzeHh1QVNTejd5ST0AAAAGTGFwdG9w",
        "9i6BumCRMxtoyzGKS2K9Ozo98TMQrcE6AkgNY1QIFPKAxXTPOZwtA8pvrMUlBkXFDIztNJe1ydfrE4OiQ4tOAg==",
        "gghRnHmcL6JOOKwHX9NtG77jRy7XUKrfMWiBFBFn4+E=",
        "I6YfiDpaO8vT7ix3AW6Fe0V4CB167VqMrF+HdpIAKcCoF31PRbM97xeibl7ILq5FjnQSj2XLaSReKNBwtVlaBQ==",
        "477307",
    ];
    assert_eq!(made, vector);
    assert!(admit_key(&SYMBOLS[1..]).is_err(), "26 symbols only");
}

fn give(bytes: &[u8]) -> (*mut u8, usize) {
    let at = zero_noise::alloc(bytes.len().max(1));
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len()) };
    (at, bytes.len())
}

fn out(len: i32) -> Option<Vec<u8>> {
    let len = usize::try_from(len).ok()?;
    Some(unsafe { std::slice::from_raw_parts(zero_noise::noise_out(), len) }.to_vec())
}

fn start(browser: &Key, mac: &Key, network: [u8; 32], way: u32) -> Option<Vec<u8>> {
    let keys = [give(&browser.public()).0, give(&Key::random().bytes()).0, give(&mac.public()).0, give(&network).0];
    out(unsafe { zero_noise::noise_join_start(keys[0], keys[1], keys[2], keys[3], way) })
}

fn second(message: &[u8]) -> Option<Vec<u8>> {
    let (at, len) = give(message);
    out(unsafe { zero_noise::noise_join_second(at, len) })
}

fn third(se: [u8; 32], name: &str, symbols: &[u8]) -> Option<Vec<u8>> {
    let ((n, n_len), (s, s_len)) = (give(name.as_bytes()), give(symbols));
    out(unsafe { zero_noise::noise_join_third(give(&se).0, n, n_len, s, s_len) })
}

fn endorsed(endorsement: &[u8]) -> i32 {
    let (at, len) = give(endorsement);
    unsafe { zero_noise::noise_join_endorsed(at, len) }
}

fn dh(secret: &Key, theirs: [u8; 32]) -> [u8; 32] {
    x25519_dalek::StaticSecret::from(secret.bytes()).diffie_hellman(&x25519_dalek::PublicKey::from(theirs)).to_bytes()
}

/// The Mac's side to message 2, as zerod's join.rs: its record over its Noise key and message 1's ephemeral key.
fn answered(mac: &Key, machine: &SigningKey, network: [u8; 32], first: &[u8]) -> (Handshake, Vec<u8>, [u8; 32]) {
    let mut handshake = Handshake::new(false, mac.clone());
    handshake.read(first).unwrap();
    let record = signed(machine, b"zero join machine", &network, &fields(&[&base64(&mac.public()), &base64(&first[..32])]));
    let payload = serde_json::json!({"network": base64(&network), "machine": base64(&record)});
    let second = handshake.write(payload.to_string().as_bytes()).unwrap();
    let after_second = handshake.hash();
    (handshake, second, after_second)
}

#[test]
fn a_browser_joins_through_the_exports_and_checks_the_mac_first() {
    let (browser, mac) = (Key::random(), Key::random());
    let machine = SigningKey::from_bytes(&[6; 32]);
    let network = machine.verifying_key().to_bytes();

    // A record for another network, or signed by another key: refused at message 2, no message 3.
    for (signer, listed) in [(SigningKey::from_bytes(&[8; 32]), network), (machine.clone(), [1; 32])] {
        let first = start(&browser, &mac, listed, 0).unwrap();
        let (_, message, _) = answered(&mac, &signer, signer.verifying_key().to_bytes(), &first);
        assert_eq!(second(&message), None, "the record doesn't check");
        assert_eq!(third([9; 32], "Laptop", SYMBOLS), None);
    }
    assert_eq!(start(&browser, &mac, network, 2), None, "no third way");

    // By the Secret Key: P checks under the admit key over the hash after message 2; then E.
    let first = start(&browser, &mac, network, 0).unwrap();
    assert_eq!(&first[32..], b"zero join key v1");
    let (mut zerod, message, after_second) = answered(&mac, &machine, network, &first);
    let re: [u8; 32] = second(&message).unwrap().try_into().unwrap();
    let payload: serde_json::Value =
        serde_json::from_slice(&zerod.read(&third(dh(&browser, re), "Laptop", SYMBOLS).unwrap()).unwrap()).unwrap();
    assert_eq!(zerod.remote(), Some(browser.public()));
    let admit = admit_key(SYMBOLS).unwrap();
    let body = fields(&[&base64(&proof_input(after_second)), &base64(&browser.public()), "Laptop"]);
    let proof: [u8; 64] = zero_noise::join::unbase64(payload["proof"].as_str().unwrap()).unwrap().try_into().unwrap();
    let signed_bytes = [&[20u8][..], b"zero secret key join", &network, &body].concat();
    VerifyingKey::from_bytes(admit.verifying_key().as_bytes())
        .unwrap()
        .verify_strict(&signed_bytes, &Signature::from_bytes(&proof))
        .expect("P checks");
    assert_eq!(payload["name"], "Laptop");
    assert_eq!(out(zero_noise::noise_join_code()), None, "no code by the Secret Key");
    let endorsement = signed(&admit, b"zero secret key", &network, &fields(&[&base64(admit.verifying_key().as_bytes())]));
    let first = start(&browser, &mac, network, 0).unwrap();
    let (mut zerod, message, _) = answered(&mac, &machine, network, &first);
    let re: [u8; 32] = second(&message).unwrap().try_into().unwrap();
    zerod.read(&third(dh(&browser, re), "Laptop", SYMBOLS).unwrap()).unwrap();
    let elsewhere = signed(&admit, b"zero secret key", &[1; 32], &fields(&[&base64(admit.verifying_key().as_bytes())]));
    assert_eq!(endorsed(&elsewhere), -1, "E for another Mac's network ends the session");
    let first = start(&browser, &mac, network, 0).unwrap();
    let (mut zerod, message, _) = answered(&mac, &machine, network, &first);
    let re: [u8; 32] = second(&message).unwrap().try_into().unwrap();
    zerod.read(&third(dh(&browser, re), "Laptop", SYMBOLS).unwrap()).unwrap();
    assert_eq!(endorsed(&endorsement), 0, "E checks");
    assert_eq!(endorsed(&[0; 64]), -1, "another E ends the session");
    assert_eq!(endorsed(&endorsement), -1, "ended");

    // By a member's approval: no proof, and the code is the Mac's.
    let first = start(&browser, &mac, network, 1).unwrap();
    assert_eq!(&first[32..], b"zero join ask v1");
    let (mut zerod, message, _) = answered(&mac, &machine, network, &first);
    let re: [u8; 32] = second(&message).unwrap().try_into().unwrap();
    assert_eq!(out(zero_noise::noise_join_code()), None, "no code before message 3");
    let payload = zerod.read(&third(dh(&browser, re), "Laptop", &[]).unwrap()).unwrap();
    assert_eq!(payload, br#"{"name":"Laptop"}"#);
    assert_eq!(out(zero_noise::noise_join_code()).unwrap(), code(zerod.hash()).unwrap().as_bytes());

    // The typed key's bytes are zeroized where the page wrote them, joined or not.
    for listed in [network, [1; 32]] {
        let first = start(&browser, &mac, network, 0).unwrap();
        let (_, message, _) = answered(&mac, &machine, network, &first);
        let re: [u8; 32] = second(&message).unwrap().try_into().unwrap();
        let ((n, n_len), (at, len)) = (give(b"Laptop"), give(if listed == network { SYMBOLS } else { &SYMBOLS[1..] }));
        unsafe { zero_noise::noise_join_third(give(&dh(&browser, re)).0, n, n_len, at, len) };
        assert!(unsafe { std::slice::from_raw_parts(at, len) }.iter().all(|b| *b == 0), "zeroized");
    }
}
