//! Noise_XX_25519_ChaChaPoly_SHA256 (noiseprotocol.org, revision 34), the devices' tunnel: the same protocol, framing
//! and notes as the apps' (ZeroCore's Noise.swift and Tunnel.seal), so a phone or another Mac can't tell this zerod from
//! the app that ended the tunnel before. tests/integration/noise.rs checks it against a handshake the Swift tests made.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

/// A device's key: an X25519 private key, as CryptoKit's `Curve25519.KeyAgreement.PrivateKey` keeps it (32 bytes).
#[derive(Clone)]
pub struct Key(StaticSecret);

impl Key {
    pub fn from_bytes(bytes: [u8; 32]) -> Key {
        Key(StaticSecret::from(bytes))
    }

    pub fn random() -> Key {
        Key::from_bytes(random())
    }

    pub fn bytes(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    pub fn public(&self) -> [u8; 32] {
        PublicKey::from(&self.0).to_bytes()
    }

    fn dh(&self, theirs: &[u8; 32]) -> [u8; 32] {
        self.0.diffie_hellman(&PublicKey::from(*theirs)).to_bytes()
    }
}

/// Bytes from the system's generator: zerod's one source of randomness, keys and ids alike. None to be had is a panic,
/// never bytes that only look random.
pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    #[cfg(unix)]
    {
        use std::io::Read;
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes)).expect("no /dev/urandom");
    }
    // Windows has no /dev/urandom: the system's preferred generator.
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
        // Safety: a buffer of the length given; no algorithm handle with the system's preferred generator.
        let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), N as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        assert!(status >= 0, "no random bytes from the system: {status:#x}");
    }
    bytes
}

/// What one direction's messages are sealed with after the handshake: a key, and a counter that is each message's
/// nonce, so a message replayed or dropped fails to open. No key: messages pass as they are (the handshake's start).
#[derive(Clone, Default)]
pub struct Cipher {
    key: Option<[u8; 32]>,
    n: u64,
}

impl Cipher {
    fn nonce(&self) -> Nonce {
        let mut bytes = [0u8; 12];
        bytes[4..].copy_from_slice(&self.n.to_le_bytes());
        bytes.into()
    }

    fn encrypt(&mut self, plain: &[u8], ad: &[u8]) -> Result<Vec<u8>, String> {
        let Some(key) = self.key else { return Ok(plain.to_vec()) };
        let sealed = ChaCha20Poly1305::new(&key.into())
            .encrypt(&self.nonce(), Payload { msg: plain, aad: ad })
            .map_err(|_| "Couldn't seal".to_string())?;
        self.n += 1;
        Ok(sealed)
    }

    fn decrypt(&mut self, sealed: &[u8], ad: &[u8]) -> Result<Vec<u8>, String> {
        let Some(key) = self.key else { return Ok(sealed.to_vec()) };
        let plain = ChaCha20Poly1305::new(&key.into())
            .decrypt(&self.nonce(), Payload { msg: sealed, aad: ad })
            .map_err(|_| "A frame that doesn't open".to_string())?;
        self.n += 1;
        Ok(plain)
    }

    pub fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>, String> {
        self.encrypt(plain, &[])
    }

    pub fn open(&mut self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        self.decrypt(sealed, &[])
    }
}

/// The two directions once the handshake is done.
#[derive(Clone)]
pub struct Transport {
    pub send: Cipher,
    pub receive: Cipher,
}

/// A handshake's static key: its own, or one kept outside (a browser's non-extractable WebCrypto key, remote.md),
/// known here by its public half and the one DH it is used in as the initiator (`se`, message 3), given from outside.
#[derive(Clone)]
enum Static {
    Own(Key),
    Outside([u8; 32], Option<[u8; 32]>),
}

impl Static {
    fn public(&self) -> [u8; 32] {
        match self {
            Static::Own(key) => key.public(),
            Static::Outside(public, _) => *public,
        }
    }

    fn dh(&self, theirs: &[u8; 32]) -> Result<[u8; 32], String> {
        match self {
            Static::Own(key) => Ok(key.dh(theirs)),
            Static::Outside(_, Some(se)) => Ok(*se),
            Static::Outside(_, None) => Err("The key kept outside hasn't given its DH".into()),
        }
    }
}

pub struct Handshake {
    initiator: bool,
    key: Static,
    ephemeral: Key,
    remote_ephemeral: Option<[u8; 32]>,
    remote: Option<[u8; 32]>,
    ck: [u8; 32],
    h: [u8; 32],
    cipher: Cipher,
    /// Messages written or read so far: XX has three, the initiator writing the first and third.
    step: u8,
}

/// HKDF with `ck` as its salt and two outputs: Noise's HKDF, which is RFC 5869's with no info.
fn hkdf(ck: &[u8; 32], ikm: &[u8]) -> ([u8; 32], [u8; 32]) {
    let mut out = [0u8; 64];
    Hkdf::<Sha256>::new(Some(ck), ikm).expand(&[], &mut out).expect("64 bytes is in range");
    (out[..32].try_into().unwrap(), out[32..].try_into().unwrap())
}

impl Handshake {
    pub fn new(initiator: bool, key: Key) -> Handshake {
        Handshake::with_ephemeral(initiator, key, Key::random())
    }

    /// With the ephemeral key given: only tests, to make a handshake again byte for byte.
    pub fn with_ephemeral(initiator: bool, key: Key, ephemeral: Key) -> Handshake {
        Handshake::started(initiator, key, ephemeral, &[])
    }

    /// With the ephemeral key and a prologue given: only tests, to make a mesh handshake again byte for byte.
    pub fn with_both(initiator: bool, key: Key, ephemeral: Key, prologue: &[u8]) -> Handshake {
        Handshake::started(initiator, key, ephemeral, prologue)
    }

    /// With a prologue both sides must give alike, or the handshake fails: what keeps one protocol's handshakes
    /// (the mesh's link, its pairing) from completing another's. The tunnel's has none (`new`).
    pub fn with_prologue(initiator: bool, key: Key, prologue: &[u8]) -> Handshake {
        Handshake::started(initiator, key, Key::random(), prologue)
    }

    /// An initiator whose static key is kept outside: `public` is its public half, and `give_se` its DH with the
    /// responder's ephemeral key (`remote_ephemeral`, once message 2 is read) before message 3 is written.
    pub fn outside(public: [u8; 32], ephemeral: Key) -> Handshake {
        Handshake::from_static(true, Static::Outside(public, None), ephemeral, &[])
    }

    /// The outside key's DH with `remote_ephemeral`, for message 3.
    pub fn give_se(&mut self, se: [u8; 32]) -> Result<(), String> {
        match &mut self.key {
            Static::Outside(_, given) if self.initiator && self.step == 2 => {
                *given = Some(se);
                Ok(())
            }
            _ => Self::out_of_turn(),
        }
    }

    /// The other side's ephemeral key, once it has been sent.
    pub fn remote_ephemeral(&self) -> Option<[u8; 32]> {
        self.remote_ephemeral
    }

    fn started(initiator: bool, key: Key, ephemeral: Key, prologue: &[u8]) -> Handshake {
        Handshake::from_static(initiator, Static::Own(key), ephemeral, prologue)
    }

    fn from_static(initiator: bool, key: Static, ephemeral: Key, prologue: &[u8]) -> Handshake {
        // The protocol's name is exactly 32 bytes: it is the hash's starting value as it is.
        let h: [u8; 32] = *b"Noise_XX_25519_ChaChaPoly_SHA256";
        let mut handshake =
            Handshake { initiator, key, ephemeral, remote_ephemeral: None, remote: None, ck: h, h, cipher: Cipher::default(), step: 0 };
        handshake.mix_hash(prologue);
        handshake
    }

    /// The other side's static key, once it has been sent.
    pub fn remote(&self) -> Option<[u8; 32]> {
        self.remote
    }

    /// The handshake hash: the same on both sides once it's done, so a pairing's check code (both screens show it)
    /// proves no one sits between them.
    pub fn hash(&self) -> [u8; 32] {
        self.h
    }

    pub fn done(&self) -> bool {
        self.step == 3
    }

    fn mix_hash(&mut self, data: &[u8]) {
        self.h = Sha256::new().chain_update(self.h).chain_update(data).finalize().into();
    }

    fn mix_key(&mut self, ikm: &[u8; 32]) {
        let (ck, k) = hkdf(&self.ck, ikm);
        self.ck = ck;
        self.cipher = Cipher { key: Some(k), n: 0 };
    }

    fn encrypt_and_hash(&mut self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let h = self.h;
        let sealed = self.cipher.encrypt(plain, &h)?;
        self.mix_hash(&sealed);
        Ok(sealed)
    }

    fn decrypt_and_hash(&mut self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        let h = self.h;
        let plain = self.cipher.decrypt(sealed, &h)?;
        self.mix_hash(sealed);
        Ok(plain)
    }

    fn out_of_turn<T>() -> Result<T, String> {
        Err("A handshake message out of turn".into())
    }

    /// The next message, with `payload` (encrypted from the second message on).
    pub fn write(&mut self, payload: &[u8]) -> Result<Vec<u8>, String> {
        if self.initiator != self.step.is_multiple_of(2) || self.step >= 3 {
            return Self::out_of_turn();
        }
        let mut out = vec![];
        match self.step {
            // -> e
            0 => {
                let e = self.ephemeral.public();
                out.extend(e);
                self.mix_hash(&e);
            }
            // <- e, ee, s, es
            1 => {
                let Some(re) = self.remote_ephemeral else { return Self::out_of_turn() };
                let e = self.ephemeral.public();
                out.extend(e);
                self.mix_hash(&e);
                self.mix_key(&self.ephemeral.dh(&re));
                out.extend(self.encrypt_and_hash(&self.key.public())?);
                self.mix_key(&self.key.dh(&re)?);
            }
            // -> s, se
            _ => {
                let Some(re) = self.remote_ephemeral else { return Self::out_of_turn() };
                let se = self.key.dh(&re)?;
                out.extend(self.encrypt_and_hash(&self.key.public())?);
                self.mix_key(&se);
            }
        }
        out.extend(self.encrypt_and_hash(payload)?);
        self.step += 1;
        Ok(out)
    }

    /// The other side's next message; gives its payload.
    pub fn read(&mut self, message: &[u8]) -> Result<Vec<u8>, String> {
        if self.initiator == self.step.is_multiple_of(2) || self.step >= 3 {
            return Self::out_of_turn();
        }
        let mut rest = message;
        let mut take = |count: usize| -> Result<Vec<u8>, String> {
            if rest.len() < count {
                return Err("A handshake message too short".into());
            }
            let (head, tail) = rest.split_at(count);
            rest = tail;
            Ok(head.to_vec())
        };
        let key32 = |bytes: Vec<u8>| -> Result<[u8; 32], String> { bytes.try_into().map_err(|_| "Not a key".to_string()) };
        match self.step {
            0 => {
                let re = key32(take(32)?)?;
                self.remote_ephemeral = Some(re);
                self.mix_hash(&re);
            }
            1 => {
                let re = key32(take(32)?)?;
                self.remote_ephemeral = Some(re);
                self.mix_hash(&re);
                self.mix_key(&self.ephemeral.dh(&re));
                let s = key32(self.decrypt_and_hash(&take(48)?)?)?;
                self.remote = Some(s);
                self.mix_key(&self.ephemeral.dh(&s));
            }
            _ => {
                let s = key32(self.decrypt_and_hash(&take(48)?)?)?;
                self.remote = Some(s);
                self.mix_key(&self.ephemeral.dh(&s));
            }
        }
        let payload = self.decrypt_and_hash(rest)?;
        self.step += 1;
        Ok(payload)
    }

    /// The handshake's two ciphers: the initiator sends with the first, the responder with the second.
    pub fn split(&self) -> Result<Transport, String> {
        if !self.done() {
            return Self::out_of_turn();
        }
        let (one, two) = hkdf(&self.ck, &[]);
        let (first, second) = (Cipher { key: Some(one), n: 0 }, Cipher { key: Some(two), n: 0 });
        Ok(if self.initiator { Transport { send: first, receive: second } } else { Transport { send: second, receive: first } })
    }
}

/// A Noise message is at most 65535 bytes: a longer one goes in pieces, each sealed on its own, its first plain byte
/// saying whether more follow (0) or it's the last (1).
pub(crate) const PIECE: usize = 65535 - 16 - 1;

pub fn pieces(message: &[u8], cipher: &mut Cipher) -> Result<Vec<Vec<u8>>, String> {
    let mut out = vec![];
    let mut at = 0;
    loop {
        let end = (at + PIECE).min(message.len());
        let mut plain = vec![u8::from(end == message.len())];
        plain.extend(&message[at..end]);
        out.push(cipher.seal(&plain)?);
        at = end;
        if at >= message.len() {
            return Ok(out);
        }
    }
}

/// Pieces back into messages.
#[derive(Default)]
pub struct Joiner {
    partial: Vec<u8>,
}

/// The most a message may be in pieces before the link is dropped: far over any line zerod sends (a page of a
/// conversation, a video's part), so only a peer misbehaving reaches it.
const MOST: usize = 64 << 20;

impl Joiner {
    /// A piece; gives the message once its last piece is in.
    pub fn add(&mut self, sealed: &[u8], cipher: &mut Cipher) -> Result<Option<Vec<u8>>, String> {
        let plain = cipher.open(sealed)?;
        let (&last, rest) = plain.split_first().ok_or("An empty piece")?;
        self.partial.extend(rest);
        if self.partial.len() > MOST {
            return Err("A message too long".into());
        }
        Ok((last == 1).then(|| std::mem::take(&mut self.partial)))
    }
}

/// The key a note between two static keys is sealed with: as Tunnel.noteKey makes it.
fn note_key(mine: &Key, theirs: &[u8; 32]) -> [u8; 32] {
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(b"zero note"), &mine.dh(theirs)).expand(&[], &mut key).expect("32 bytes is in range");
    key
}

/// A note only the holder of `theirs` can read (a push's words, carried by Apple), in CryptoKit's combined form: the
/// nonce, the text, the tag.
pub fn seal_note(plain: &[u8], mine: &Key, theirs: &[u8; 32]) -> Vec<u8> {
    let nonce: [u8; 12] = random();
    let sealed = ChaCha20Poly1305::new(&note_key(mine, theirs).into()).encrypt(&nonce.into(), plain).expect("sealing doesn't fail");
    [nonce.to_vec(), sealed].concat()
}

pub fn open_note(sealed: &[u8], mine: &Key, theirs: &[u8; 32]) -> Result<Vec<u8>, String> {
    if sealed.len() < 28 {
        return Err("A note too short".into());
    }
    let (nonce, rest) = sealed.split_at(12);
    ChaCha20Poly1305::new(&note_key(mine, theirs).into())
        .decrypt(Nonce::from_slice(nonce), rest)
        .map_err(|_| "A note that doesn't open".to_string())
}
