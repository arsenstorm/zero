//! The apps' vectors, checked with the code a browser runs: zerod's integration tests check the same files against
//! zerod itself (noise.rs, mesh_vectors.rs), so a browser that passes these speaks as zerod and the apps do.

use serde_json::Value;

use crate::noise::{Handshake, Joiner, Key, pieces};

fn unbase64(text: &str) -> Result<Vec<u8>, String> {
    let digit = |c: u8| match c {
        b'A'..=b'Z' => Ok(c - b'A'),
        b'a'..=b'z' => Ok(c - b'a' + 26),
        b'0'..=b'9' => Ok(c - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err("Not base64".to_string()),
    };
    let (mut out, mut bits, mut held) = (vec![], 0u32, 0u32);
    for c in text.bytes().filter(|c| *c != b'=') {
        held = held << 6 | u32::from(digit(c)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    Ok(out)
}

fn unhex(text: &str) -> Result<Vec<u8>, String> {
    let digits = text.as_bytes().chunks(2).map(|pair| std::str::from_utf8(pair).ok().and_then(|p| u8::from_str_radix(p, 16).ok()));
    digits.collect::<Option<Vec<u8>>>().ok_or_else(|| "Not hex".to_string())
}

fn b64(value: &Value) -> Result<Vec<u8>, String> {
    unbase64(value.as_str().ok_or("Not a string")?)
}

fn hex(value: &Value) -> Result<Vec<u8>, String> {
    unhex(value.as_str().ok_or("Not a string")?)
}

fn key32(bytes: Vec<u8>) -> Result<[u8; 32], String> {
    bytes.try_into().map_err(|_| "Not 32 bytes".to_string())
}

fn same(what: &str, made: &[u8], kept: &[u8]) -> Result<(), String> {
    if made == kept { Ok(()) } else { Err(format!("{what} isn't the app's")) }
}

/// tests/fixtures/noise-xx.json: the handshake ZeroCore's Noise.swift wrote with fixed keys, made again from the
/// phone's side (a browser is one: it starts the handshake) and the Mac's, then the lines after, a long one in pieces.
pub fn noise(f: &Value) -> Result<(), String> {
    let key = |name: &str| b64(&f["keys"][name]).and_then(key32).map(Key::from_bytes);
    let messages = f["messages"].as_array().ok_or("No messages")?.iter().map(b64).collect::<Result<Vec<_>, _>>()?;
    let frames = |v: &Value| v.as_array().ok_or("No frames")?.iter().map(b64).collect::<Result<Vec<_>, String>>();
    let hello = f["hello"].as_str().ok_or("No hello")?.as_bytes();
    let plain = |name: &str| f[name]["plain"].as_str().map(str::as_bytes).ok_or_else(|| format!("No {name}"));
    if messages.len() != 3 {
        return Err("Three messages".into());
    }

    let mut phone = Handshake::with_ephemeral(true, key("phone")?, key("phoneEphemeral")?);
    same("message 1", &phone.write(&[])?, &messages[0])?;
    phone.read(&messages[1])?;
    same("the Mac's key", &phone.remote().ok_or("No key")?, &key("mac")?.public())?;
    same("message 3", &phone.write(hello)?, &messages[2])?;
    let mut to_mac = phone.split()?;

    let mut mac = Handshake::with_ephemeral(false, key("mac")?, key("macEphemeral")?);
    mac.read(&messages[0])?;
    same("message 2", &mac.write(&[])?, &messages[1])?;
    same("hello", &mac.read(&messages[2])?, hello)?;
    let mut to_phone = mac.split()?;

    same("up", &pieces(plain("up")?, &mut to_mac.send)?.concat(), &frames(&f["up"]["frames"])?.concat())?;
    let down = frames(&f["down"]["frames"])?;
    same("down", &Joiner::default().add(&down[0], &mut to_mac.receive)?.ok_or("Not whole")?, plain("down")?)?;
    same("down sealed", &pieces(plain("down")?, &mut to_phone.send)?.concat(), &down.concat())?;
    let up = frames(&f["up"]["frames"])?;
    same("up opened", &Joiner::default().add(&up[0], &mut to_phone.receive)?.ok_or("Not whole")?, plain("up")?)?;
    let long = frames(&f["long"]["frames"])?;
    let mut joiner = Joiner::default();
    if joiner.add(&long[0], &mut to_phone.receive)?.is_some() {
        return Err("The long one's first piece isn't all of it".into());
    }
    let whole = joiner.add(&long[1], &mut to_phone.receive)?.ok_or("The long one isn't whole")?;
    if whole != vec![0x61; 70_000] {
        return Err("The long one isn't 70 000 a's".into());
    }
    Ok(())
}

/// tests/fixtures/mesh-vectors.json (5713364a), as CryptoKit checks it: each signed thing's Ed25519 signature (over
/// the context's length, the context, the mesh id, the rest) by the signing key, strictly; the envelope opened by its
/// recipient (HPKE base mode, X25519, HKDF-SHA256, ChaCha20-Poly1305) to the value.
pub fn mesh(f: &Value) -> Result<(), String> {
    use ed25519_dalek::{Signature, VerifyingKey};
    let mesh = hex(&f["mesh"])?;
    let signing = VerifyingKey::from_bytes(&key32(hex(&f["signingKey"])?)?).map_err(|_| "Not a signing key")?;
    let signed = f["signed"].as_array().ok_or("Nothing signed")?;
    if signed.len() != 4 {
        return Err("Four signed things".into());
    }
    let mut envelope = None;
    for thing in signed {
        let bytes = hex(&thing["bytes"])?;
        let context = thing["context"].as_str().ok_or("No context")?.as_bytes();
        let (body, signature) = bytes.split_at(bytes.len().checked_sub(64).ok_or("Too short")?);
        let message = [&[context.len() as u8][..], context, &mesh, body].concat();
        let signature = Signature::from_bytes(signature.try_into().map_err(|_| "Not a signature")?);
        signing.verify_strict(&message, &signature).map_err(|_| format!("{} doesn't verify", thing["what"]))?;
        let mut flipped = message.clone();
        *flipped.last_mut().ok_or("Empty")? ^= 1;
        if signing.verify_strict(&flipped, &signature).is_ok() {
            return Err(format!("{} verifies changed", thing["what"]));
        }
        if context == b"zero mesh envelope" {
            envelope = Some(body.to_vec());
        }
    }
    let body = envelope.ok_or("No envelope")?;
    let header = &body[..f["envelope"]["headerLength"].as_u64().ok_or("No header length")? as usize];
    let info = [&b"zero mesh envelope"[..], &mesh, header].concat();
    let secret = key32(hex(&f["envelope"]["recipientSecret"])?)?;
    same("the recipient's key", &Key::from_bytes(secret).public(), &hex(&f["envelope"]["recipientKey"])?)?;
    let value = hpke_open(&secret, &info, &body[header.len()..]).ok_or("The envelope doesn't open")?;
    same("the value", &value, f["envelope"]["value"].as_str().ok_or("No value")?.as_bytes())
}

/// HPKE's OpenBase, sequence 0, as zerod's mesh/seal.rs: the encapsulated key, then the ciphertext.
fn hpke_open(secret: &[u8; 32], info: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    use hpke::{Deserializable, Kem, OpModeR, aead::ChaCha20Poly1305, kdf::HkdfSha256, kem::X25519HkdfSha256};
    let enc = <X25519HkdfSha256 as Kem>::EncappedKey::from_bytes(sealed.get(..32)?).ok()?;
    let key = <X25519HkdfSha256 as Kem>::PrivateKey::from_bytes(secret).ok()?;
    hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256>(&OpModeR::Base, &key, &enc, info, &sealed[32..], &[]).ok()
}
