//! The page's Noise session, through the C-ABI exports as the page calls them, against zerod's own responder: the
//! browser's static key outside the wasm (only its public half and its DH go in), zero-beta's key pinned inside it.
//! One test: the exports keep one session, so these steps run in order.

use zero_noise::noise::{Handshake, Joiner, Key, pieces};

fn give(bytes: &[u8]) -> (*mut u8, usize) {
    let at = zero_noise::alloc(bytes.len().max(1));
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len()) };
    (at, bytes.len())
}

/// What an export answered: its length, then the bytes at `noise_out`.
fn out(len: i32) -> Option<Vec<u8>> {
    let len = usize::try_from(len).ok()?;
    Some(unsafe { std::slice::from_raw_parts(zero_noise::noise_out(), len) }.to_vec())
}

fn start(public: [u8; 32], ephemeral: [u8; 32], pinned: [u8; 32]) -> Option<Vec<u8>> {
    let (public, ephemeral, pinned) = (give(&public).0, give(&ephemeral).0, give(&pinned).0);
    out(unsafe { zero_noise::noise_start(public, ephemeral, pinned) })
}

fn second(message: &[u8]) -> Option<Vec<u8>> {
    let (at, len) = give(message);
    out(unsafe { zero_noise::noise_second(at, len) })
}

fn third(se: [u8; 32], payload: &[u8]) -> Option<Vec<u8>> {
    let (se, (at, len)) = (give(&se).0, give(payload));
    out(unsafe { zero_noise::noise_third(se, at, len) })
}

/// The frames `noise_seal` gave, each a 4-byte length then the frame; none once the session has ended.
fn seal(line: &[u8]) -> Option<Vec<Vec<u8>>> {
    let (at, len) = give(line);
    let mut all = out(unsafe { zero_noise::noise_seal(at, len) })?;
    let mut frames = vec![];
    while !all.is_empty() {
        let n = u32::from_be_bytes(all[..4].try_into().unwrap()) as usize;
        frames.push(all[4..4 + n].to_vec());
        all.drain(..4 + n);
    }
    Some(frames)
}

fn open(frame: &[u8]) -> i32 {
    let (at, len) = give(frame);
    unsafe { zero_noise::noise_open(at, len) }
}

fn dh(secret: &Key, theirs: [u8; 32]) -> [u8; 32] {
    x25519_dalek::StaticSecret::from(secret.bytes()).diffie_hellman(&x25519_dalek::PublicKey::from(theirs)).to_bytes()
}

#[test]
fn a_browser_shakes_hands_with_zerod_through_the_exports_and_pins_its_key() {
    let (browser, mac) = (Key::random(), Key::random());
    let hello = br#"{"name":"Browser","kind":"browser","code":"123456"}"#;

    // Another key than the one pinned: refused at message 2, and nothing (the code) is ever written after.
    let mut stranger = Handshake::new(false, Key::random());
    let first = start(browser.public(), Key::random().bytes(), mac.public()).expect("message 1");
    stranger.read(&first).unwrap();
    assert_eq!(second(&stranger.write(&[]).unwrap()), None, "not the pinned key");
    assert_eq!(third(dh(&browser, [9; 32]), hello), None, "no message 3 once refused");

    // The pinned key, but a wrong DH: zerod refuses message 3.
    let mut zerod = Handshake::new(false, mac.clone());
    zerod.read(&start(browser.public(), Key::random().bytes(), mac.public()).unwrap()).unwrap();
    second(&zerod.write(&[]).unwrap()).expect("the Mac's ephemeral key");
    assert!(zerod.read(&third([7; 32], hello).unwrap()).is_err(), "a DH not the browser's key's");

    // The pinned key and its DH: the handshake, the browser's key used only through that DH.
    let mut zerod = Handshake::new(false, mac.clone());
    zerod.read(&start(browser.public(), Key::random().bytes(), mac.public()).unwrap()).unwrap();
    let message = zerod.write(&[]).unwrap();
    let re: [u8; 32] = second(&message).unwrap().try_into().unwrap();
    assert_eq!(re[..], message[..32], "message 2 starts with zerod's ephemeral key");
    let third_message = third(dh(&browser, re), hello).expect("message 3");
    assert_eq!(zerod.read(&third_message).unwrap(), hello);
    assert_eq!(zerod.remote(), Some(browser.public()), "zerod sees the browser's own key");
    let mut transport = zerod.split().unwrap();

    // Lines both ways, a long one in pieces.
    let mut joiner = Joiner::default();
    let line = br#"{"id":1,"op":"list"}"#;
    let frames = seal(line).unwrap();
    assert_eq!(joiner.add(&frames[0], &mut transport.receive).unwrap().unwrap(), line);
    let long = vec![b'a'; 70_000];
    let frames = seal(&long).unwrap();
    assert_eq!(frames.len(), 2);
    assert!(joiner.add(&frames[0], &mut transport.receive).unwrap().is_none());
    assert_eq!(joiner.add(&frames[1], &mut transport.receive).unwrap().unwrap(), long);
    let answer = vec![b'b'; 70_000];
    let down = pieces(&answer, &mut transport.send).unwrap();
    assert_eq!(open(&down[0]), -2, "not whole yet");
    assert_eq!(out(open(&down[1])).unwrap(), answer);
    let mut tampered = pieces(b"{}", &mut transport.send).unwrap().remove(0);
    tampered[3] ^= 1;
    assert_eq!(open(&tampered), -1, "a frame that doesn't open ends the session");
    assert_eq!(seal(b"{}"), None, "nothing sealed after");
}
