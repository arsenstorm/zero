//! A browser joining a Mac (web/PROTOCOL.md "Joining by the Secret Key or a member's approval"; accounts-plan.md 3c),
//! the crypto zerod's join.rs checks: the Mac's record, the admit key from the typed Secret Key, P, 3b's code and E.
//! The handshake hash never leaves the wasm before message 3, and then only as the code.

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// Message 1's payload for each way: by the Secret Key, by a member's approval.
pub const WAYS: [&[u8]; 2] = [b"zero join key v1", b"zero join ask v1"];

pub struct Join {
    network: [u8; 32],
    by_key: bool,
    ephemeral: [u8; 32],
    public: [u8; 32],
    admit: Option<[u8; 32]>,
    code: Option<String>,
}

impl Join {
    /// `public` the browser's static key, `ephemeral` the public half of message 1's.
    pub fn start(network: [u8; 32], way: u32, ephemeral: [u8; 32], public: [u8; 32]) -> Option<Join> {
        let by_key = match way {
            0 => true,
            1 => false,
            _ => return None,
        };
        Some(Join { network, by_key, ephemeral, public, admit: None, code: None })
    }

    /// Message 2's payload: the listed network, signed by it over the Mac's Noise key (`theirs`) and our ephemeral.
    pub fn machine(&self, payload: &[u8], theirs: [u8; 32]) -> Result<(), String> {
        let record: serde_json::Value = serde_json::from_slice(payload).map_err(|_| "Not the Mac's record")?;
        if record["network"].as_str() != Some(base64(&self.network).as_str()) {
            return Err("Not the listed network".into());
        }
        let signature = unbase64(record["machine"].as_str().unwrap_or_default())?;
        let body = fields(&[&base64(&theirs), &base64(&self.ephemeral)]);
        verify(&self.network, b"zero join machine", &self.network, &body, &signature)
    }

    /// Message 3's payload for `name`, at the handshake hash after message 2. By the Secret Key: `symbols` derive the
    /// admit key, which signs P and is dropped (zeroed) here; its public half stays for E.
    pub fn third(&mut self, name: &str, symbols: &[u8], hash: [u8; 32]) -> Result<Vec<u8>, String> {
        if !self.by_key {
            return Ok(serde_json::json!({"name": name}).to_string().into_bytes());
        }
        let admit = admit_key(symbols)?;
        let body = fields(&[&base64(&proof_input(hash)), &base64(&self.public), name]);
        let proof = signed(&admit, b"zero secret key join", &self.network, &body);
        self.admit = Some(admit.verifying_key().to_bytes());
        Ok(serde_json::json!({"name": name, "proof": base64(&proof)}).to_string().into_bytes())
    }

    /// Message 3 written, at the handshake hash after it: by a member's approval, the code, or the join fails.
    pub fn done(&mut self, hash: [u8; 32]) -> Result<(), String> {
        if !self.by_key {
            self.code = Some(code(hash).ok_or("No code")?);
        }
        Ok(())
    }

    pub fn code(&self) -> Option<&[u8]> {
        self.code.as_deref().map(str::as_bytes)
    }

    /// E, the Mac's first line's `endorsement`: by the admit key, over its public half, for the network.
    pub fn endorsed(&self, endorsement: &[u8]) -> Result<(), String> {
        let admit = self.admit.ok_or("Not joined by the Secret Key")?;
        verify(&admit, b"zero secret key", &self.network, &fields(&[&base64(&admit)]), endorsement)
    }
}

/// The admit key: Ed25519 from HKDF-SHA256 of the 26 symbols, salt `zero secret key v1`, info `admit` (section 2).
/// The seed is zeroized here; the key zeroizes itself when dropped (ed25519-dalek's `zeroize`).
pub fn admit_key(symbols: &[u8]) -> Result<SigningKey, String> {
    if symbols.len() != 26 {
        return Err("Not a Secret Key".into());
    }
    let mut seed = Zeroizing::new([0; 32]);
    hkdf::Hkdf::<Sha256>::new(Some(b"zero secret key v1"), symbols).expand(b"admit", &mut *seed).map_err(|_| "HKDF")?;
    Ok(SigningKey::from_bytes(&seed))
}

/// P's input: the hash after message 2 under a label of its own (zerod's join::proof_input).
pub fn proof_input(hash: [u8; 32]) -> [u8; 32] {
    Sha256::new().chain_update(b"zero join proof v1").chain_update(hash).finalize().into()
}

/// 3b's code (zerod's join::code): six unbiased digits of the hash after message 3 under a label of its own. None
/// when all eight u32s are above (about 1 in 10^29): the join fails, as on the Mac.
pub fn code(hash: [u8; 32]) -> Option<String> {
    let digest: [u8; 32] = Sha256::new().chain_update(b"zero join code v1").chain_update(hash).finalize().into();
    let n = digest.as_chunks::<4>().0.iter().map(|chunk| u32::from_be_bytes(*chunk)).find(|n| *n < 4_294_000_000)?;
    Some(format!("{:06}", n % 1_000_000))
}

/// zerod's signed bytes (mesh.rs): the context's length and the context, the network, the body.
fn message(context: &[u8], network: &[u8; 32], body: &[u8]) -> Vec<u8> {
    [&[context.len() as u8][..], context, network, body].concat()
}

pub fn signed(key: &SigningKey, context: &[u8], network: &[u8; 32], body: &[u8]) -> [u8; 64] {
    key.sign(&message(context, network, body)).to_bytes()
}

fn verify(key: &[u8; 32], context: &[u8], network: &[u8; 32], body: &[u8], signature: &[u8]) -> Result<(), String> {
    let key = VerifyingKey::from_bytes(key).map_err(|_| "Not a key")?;
    let signature = ed25519_dalek::Signature::from_slice(signature).map_err(|_| "Not a signature")?;
    key.verify_strict(&message(context, network, body), &signature).map_err(|_| "The signature doesn't check".into())
}

/// zerod's account::fields: each value's UTF-8 length (4 bytes, big-endian), then its bytes.
pub fn fields(values: &[&str]) -> Vec<u8> {
    values.iter().flat_map(|v| [&(v.len() as u32).to_be_bytes()[..], v.as_bytes()].concat()).collect()
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64, padded, as zerod's.
pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = u32::from(chunk[0]) << 16 | u32::from(*chunk.get(1).unwrap_or(&0)) << 8 | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

pub fn unbase64(text: &str) -> Result<Vec<u8>, String> {
    let mut bits = Vec::new();
    for c in text.trim_end_matches('=').bytes() {
        bits.push(ALPHABET.iter().position(|&a| a == c).ok_or("Not base64")? as u32);
    }
    let mut out = Vec::new();
    for group in bits.chunks(4) {
        let n = group.iter().enumerate().fold(0, |n, (i, b)| n | b << (18 - 6 * i));
        out.extend(&n.to_be_bytes()[1..group.len()]);
    }
    Ok(out)
}
