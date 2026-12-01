//! zerod's Noise_XX_25519_ChaChaPoly_SHA256 for a browser (build-dev/web/remote.md): noise.rs compiled as it is, and
//! the checks that it still is the apps' (CryptoKit's) byte for byte, run natively by `cargo test` and in a headless
//! browser from the .wasm (browser/run.mjs). The page calls the exports below through WebAssembly.instantiate.

pub mod join;
#[path = "../../../crates/zerod/src/noise.rs"]
pub mod noise;

use zeroize::Zeroize;
pub mod vectors;

#[cfg(target_arch = "wasm32")]
getrandom::register_custom_getrandom!(no_randomness);

/// Nothing here draws randomness in a browser: the page gives every random byte (remote.md).
#[cfg(target_arch = "wasm32")]
fn no_randomness(_: &mut [u8]) -> Result<(), getrandom::Error> {
    Err(getrandom::Error::UNSUPPORTED)
}

/// `len` bytes for the page to write into, kept until `release`.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut bytes = std::mem::ManuallyDrop::new(Vec::<u8>::with_capacity(len));
    bytes.as_mut_ptr()
}

/// # Safety
/// `ptr` and `len` as `alloc` gave them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn release(ptr: *mut u8, len: usize) {
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len) })
}

/// Checks a fixture the page wrote at `ptr` (`len` bytes of JSON): `kind` 0 is tests/fixtures/noise-xx.json (Noise,
/// as ZeroCore's Noise.swift made it), 1 tests/fixtures/mesh-vectors.json (5713364a: Ed25519 and HPKE, CryptoKit's).
/// 0 when it holds, else 1.
///
/// # Safety
/// `ptr` and `len` as `alloc` gave them, the bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn check(kind: u32, ptr: *const u8, len: usize) -> u32 {
    let json = unsafe { std::slice::from_raw_parts(ptr, len) };
    let fixture = serde_json::from_slice(json).unwrap_or_default();
    let held = match kind {
        0 => vectors::noise(&fixture),
        1 => vectors::mesh(&fixture),
        _ => Err("No such check".into()),
    };
    u32::from(held.is_err())
}

/// The page's one Noise session (an instance per connection): the handshake as the initiator, zero-beta's key pinned,
/// then the link's two ciphers. Ended by any failure: the page starts again.
struct Session {
    handshake: noise::Handshake,
    pinned: [u8; 32],
    transport: Option<(noise::Transport, noise::Joiner)>,
    join: Option<join::Join>,
}

static SESSION: std::sync::Mutex<Option<Session>> = std::sync::Mutex::new(None);
static OUT: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

/// Where the last export's output is: its length is what that export answered.
#[unsafe(no_mangle)]
pub extern "C" fn noise_out() -> *const u8 {
    OUT.lock().unwrap().as_ptr()
}

/// `bytes` kept for `noise_out`; its length, or -1 for none (and the session ended).
fn answer(bytes: Result<Vec<u8>, String>) -> i32 {
    match bytes {
        Ok(bytes) => {
            let len = i32::try_from(bytes.len()).unwrap_or(-1);
            *OUT.lock().unwrap() = bytes;
            len
        }
        Err(_) => {
            *SESSION.lock().unwrap() = None;
            -1
        }
    }
}

unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    unsafe { std::slice::from_raw_parts(ptr, len) }
}

unsafe fn key(ptr: *const u8) -> [u8; 32] {
    unsafe { bytes(ptr, 32) }.try_into().unwrap()
}

fn session<T>(step: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
    step(SESSION.lock().unwrap().as_mut().ok_or("No session")?)
}

/// A new session: the browser's static public key (its private half stays in WebCrypto), 32 random bytes from the
/// page for the ephemeral key, and the key zero-beta must have (from the pair link). Gives message 1.
///
/// # Safety
/// Each pointer at 32 bytes the page wrote.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn noise_start(public: *const u8, ephemeral: *const u8, pinned: *const u8) -> i32 {
    let ephemeral = noise::Key::from_bytes(unsafe { key(ephemeral) });
    let mut handshake = noise::Handshake::outside(unsafe { key(public) }, ephemeral);
    let first = handshake.write(&[]);
    *SESSION.lock().unwrap() = Some(Session { handshake, pinned: unsafe { key(pinned) }, transport: None, join: None });
    answer(first)
}

/// Message 2: refused (-1) unless it is from the pinned key. Gives zero-beta's ephemeral key, for the page's one DH.
///
/// # Safety
/// `ptr` and `len` as `alloc` gave them, the bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn noise_second(ptr: *const u8, len: usize) -> i32 {
    let message = unsafe { bytes(ptr, len) };
    answer(session(|s| {
        s.handshake.read(message)?;
        if s.handshake.remote() != Some(s.pinned) {
            return Err("Not the key in the pair link".into());
        }
        s.handshake.remote_ephemeral().map(Vec::from).ok_or_else(|| "No ephemeral key".into())
    }))
}

/// Message 3, with the page's DH (its static key with zero-beta's ephemeral one) and the hello; the link is up after.
///
/// # Safety
/// `se` at 32 bytes, `ptr` and `len` as `alloc` gave them, all written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn noise_third(se: *const u8, ptr: *const u8, len: usize) -> i32 {
    let (se, payload) = (unsafe { key(se) }, unsafe { bytes(ptr, len) });
    answer(session(|s| {
        s.handshake.give_se(se)?;
        let third = s.handshake.write(payload)?;
        s.transport = Some((s.handshake.split()?, noise::Joiner::default()));
        Ok(third)
    }))
}

/// A line sealed in pieces: each frame its 4-byte length (big-endian), then the frame.
///
/// # Safety
/// `ptr` and `len` as `alloc` gave them, the bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn noise_seal(ptr: *const u8, len: usize) -> i32 {
    let line = unsafe { bytes(ptr, len) };
    answer(session(|s| {
        let (transport, _) = s.transport.as_mut().ok_or("The handshake isn't done")?;
        let frames = noise::pieces(line, &mut transport.send)?;
        Ok(frames.iter().flat_map(|f| (f.len() as u32).to_be_bytes().into_iter().chain(f.iter().copied())).collect())
    }))
}

/// A frame from zero-beta: the whole line once its last piece is in, -2 before, -1 if it doesn't open.
///
/// # Safety
/// `ptr` and `len` as `alloc` gave them, the bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn noise_open(ptr: *const u8, len: usize) -> i32 {
    let frame = unsafe { bytes(ptr, len) };
    let opened = session(|s| {
        let (transport, joiner) = s.transport.as_mut().ok_or("The handshake isn't done")?;
        joiner.add(frame, &mut transport.receive)
    });
    match opened {
        Ok(None) => -2,
        Ok(Some(line)) => answer(Ok(line)),
        Err(error) => answer(Err(error)),
    }
}

/// A join's session (join.rs): as `noise_start`, with the network's key from the account's list, and `way` 0 by the
/// Secret Key or 1 by a member's approval. Gives message 1.
///
/// # Safety
/// Each pointer at 32 bytes the page wrote.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn noise_join_start(public: *const u8, ephemeral: *const u8, pinned: *const u8, network: *const u8, way: u32) -> i32 {
    let ephemeral = noise::Key::from_bytes(unsafe { key(ephemeral) });
    let Some(started) = join::Join::start(unsafe { key(network) }, way, ephemeral.public(), unsafe { key(public) }) else {
        return answer(Err("No such way".into()));
    };
    let mut handshake = noise::Handshake::outside(unsafe { key(public) }, ephemeral);
    let first = handshake.write(join::WAYS[way as usize]);
    let session = Session { handshake, pinned: unsafe { key(pinned) }, transport: None, join: Some(started) };
    *SESSION.lock().unwrap() = Some(session);
    answer(first)
}

/// A join's message 2: refused (-1) unless it is from the pinned key and its record checks for the network. Gives
/// the Mac's ephemeral key, for the page's one DH.
///
/// # Safety
/// `ptr` and `len` as `alloc` gave them, the bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn noise_join_second(ptr: *const u8, len: usize) -> i32 {
    let message = unsafe { bytes(ptr, len) };
    answer(session(|s| {
        let payload = s.handshake.read(message)?;
        if s.handshake.remote() != Some(s.pinned) {
            return Err("Not the listed key".into());
        }
        s.join.as_ref().ok_or("Not a join")?.machine(&payload, s.pinned)?;
        s.handshake.remote_ephemeral().map(Vec::from).ok_or_else(|| "No ephemeral key".into())
    }))
}

/// A join's message 3, with the page's DH and its name; by the Secret Key, also the typed key's symbols (26, as
/// `symbolsOf` gives them), from which the admit key is derived, signs P and is zeroed here. The link is up after.
///
/// # Safety
/// `se` at 32 bytes; each other pointer and length as `alloc` gave them, all written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn noise_join_third(se: *const u8, name: *const u8, name_len: usize, symbols: *const u8, symbols_len: usize) -> i32 {
    let se = unsafe { key(se) };
    let name = String::from_utf8(unsafe { bytes(name, name_len) }.to_vec());
    // The typed key's bytes: copied out and zeroized where the page wrote them, before anything can fail.
    let given = unsafe { std::slice::from_raw_parts_mut(symbols.cast_mut(), symbols_len) };
    let symbols = zeroize::Zeroizing::new(given.to_vec());
    given.zeroize();
    answer(session(|s| {
        let name = name.map_err(|_| "Not a name")?;
        let join = s.join.as_mut().ok_or("Not a join")?;
        let payload = join.third(&name, &symbols, s.handshake.hash())?;
        s.handshake.give_se(se)?;
        let third = s.handshake.write(&payload)?;
        join.done(s.handshake.hash())?;
        s.transport = Some((s.handshake.split()?, noise::Joiner::default()));
        Ok(third)
    }))
}

/// By a member's approval, once message 3 is written: the six digits the page shows; -1 before, the session kept.
#[unsafe(no_mangle)]
pub extern "C" fn noise_join_code() -> i32 {
    match session(|s| s.join.as_ref().and_then(join::Join::code).map(Vec::from).ok_or_else(|| "No code".to_string())) {
        Ok(code) => answer(Ok(code)),
        Err(_) => -1,
    }
}

/// By the Secret Key, the Mac's first line's `endorsement` (64 bytes): 0 when it checks under the admit key for the
/// network; else -1, and the session ends. Use nothing the Mac sent before it checks.
///
/// # Safety
/// `ptr` and `len` as `alloc` gave them, the bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn noise_join_endorsed(ptr: *const u8, len: usize) -> i32 {
    let endorsement = unsafe { bytes(ptr, len) };
    let held = session(|s| s.join.as_ref().ok_or("Not a join")?.endorsed(endorsement));
    answer(held.map(|()| vec![])).min(0)
}
