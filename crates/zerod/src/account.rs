//! zero-beta's side of the Zero account (build-dev/web/accounts-1b.md): what only this Mac can sign for the account
//! server, asked by a paired browser. A statement for sign-up (this Mac, its keys and relay address, for this e-mail
//! and challenge), a signature for each change of a sign-in method (with a notice, so one the user didn't ask for is
//! seen), and the Secret Key's public half kept with its endorsement. The bytes are the account Worker's
//! (apps/account/src/sig.ts): mesh.rs's message, the origin's SHA-256 in the mesh id's place.

use std::path::Path;
use std::sync::Mutex;

use ed25519_dalek::SigningKey;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::images::{base64, unbase64};
use crate::mesh::{Context, sign, verify};
use crate::server::Zerod;

/// A change's path, and what the notice calls it.
const PATHS: [(&str, &str); 8] = [
    ("/change-password", "a new password"),
    ("/change-email", "a new e-mail"),
    ("/delete-user", "deleting the account"),
    ("/passkey/verify-registration", "a new passkey"),
    ("/passkey/delete-passkey", "removing a passkey"),
    ("/zero/devices/add", "adding a machine"),
    ("/zero/devices/remove", "removing a machine"),
    ("/zero/replace-password", "replacing a lost password"),
];

/// Values as signed: each its UTF-8 length (4 bytes, big-endian), then its bytes.
pub fn fields(values: &[&str]) -> Vec<u8> {
    values.iter().flat_map(|v| [&(v.len() as u32).to_be_bytes()[..], v.as_bytes()].concat()).collect()
}

/// What a signature is bound to: the account server's origin, hashed. One for a local server never checks on another.
pub fn scope(origin: &str) -> [u8; 32] {
    Sha256::digest(origin.as_bytes()).into()
}

/// The hosted consoles, or an account server on this machine (http, a port, nothing after it).
fn origin(asked: &Value) -> Result<&str, String> {
    let origin = asked["origin"].as_str().unwrap_or_default();
    let hosted = ["https://local.console.withzero.dev", "https://console.withzero.dev"].contains(&origin);
    let port = origin.strip_prefix("http://localhost:").or_else(|| origin.strip_prefix("http://127.0.0.1:"));
    let local = port.is_some_and(|p| {
        p.len() <= 5
            && !p.starts_with('0')
            && p.bytes().all(|b| b.is_ascii_digit())
            && p.parse::<u32>().is_ok_and(|p| (1..=65535).contains(&p))
    });
    (hosted || local).then_some(origin).ok_or_else(|| "Not an account server zero-beta signs for".into())
}

/// 64 lowercase hex characters: a challenge, a digest.
fn hex64<'a>(asked: &'a Value, field: &str) -> Result<&'a str, String> {
    let value = asked[field].as_str().unwrap_or_default();
    let hex = value.len() == 64 && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    hex.then_some(value).ok_or_else(|| format!("Not a {field}: 64 lowercase hex characters"))
}

/// An e-mail as the server keeps it: lowercased.
fn email(asked: &Value) -> Result<String, String> {
    let email = asked["email"].as_str().unwrap_or_default();
    let count = email.chars().count();
    let fits = (3..=254).contains(&count) && email.matches('@').count() == 1 && !email.chars().any(|c| c.is_whitespace() || c.is_control());
    fits.then(|| email.to_lowercase()).ok_or_else(|| "Not an e-mail".into())
}

/// This Mac's signing key: the mesh's own (the first 32 bytes of its keys in the home's mesh vault), made as the mesh
/// makes them when there are none yet, so it's the same key once the mesh is on. Never the tunnel's, never shown.
pub fn signing(zerod: &Zerod) -> Result<SigningKey, String> {
    static MAKING: Mutex<()> = Mutex::new(());
    let _making = MAKING.lock().unwrap();
    let vault = crate::vault::for_home(zerod.daemon.home(), false).1;
    let keys = match vault.read()? {
        Some(keys) if keys.len() >= 64 => keys,
        Some(_) => return Err("This Mac's mesh keys are cut short".into()),
        None => {
            let keys: [u8; 64] = crate::noise::random();
            vault.write(&keys)?;
            keys.to_vec()
        }
    };
    Ok(SigningKey::from_bytes(&keys[..32].try_into().expect("32 bytes")))
}

fn secret_key_file(home: &Path) -> std::path::PathBuf {
    home.join("account.json")
}

/// The Secret Key's admit key and its endorsement, as kept.
pub fn kept_secret_key(home: &Path) -> Option<(String, String)> {
    let kept: Value = serde_json::from_slice(&std::fs::read(secret_key_file(home)).ok()?).ok()?;
    Some((kept["admit"].as_str()?.to_string(), kept["endorsement"].as_str()?.to_string()))
}

fn notice(zerod: &Zerod, text: String) {
    let agent = crate::ask::AgentIdentity { name: "Zero".into(), ..Default::default() };
    let mut ask = crate::ask::Ask::new(crate::ask::AskKind::Note, "Your Zero account", agent, 0);
    ask.body = text;
    zerod.inbox.create(ask, false);
}

/// accountStatement, signAccountChange and accountSecretKey, for a paired browser (connection.rs).
pub fn op(zerod: &Zerod, op: &str, asked: &Value) -> Result<Value, String> {
    match op {
        "accountStatement" => {
            let (origin, email, challenge) = (origin(asked)?, email(asked)?, hex64(asked, "challenge")?);
            let keys = zerod.integrations.tunnel.keys().ok_or("zero-beta isn't on a relay")?;
            let noise = base64(&keys.key().ok_or("zero-beta's tunnel has no key")?.public());
            let key = signing(zerod)?;
            let signing = base64(key.verifying_key().as_bytes());
            let body = fields(&[&email, challenge, &signing, &noise, &keys.relay, &keys.mac]);
            let signature = base64(&sign(&key, Context::AccountDevice, &scope(origin), &body));
            Ok(
                json!({"signing": signing, "noise": noise, "relay": keys.relay, "mac": keys.mac, "challenge": challenge, "signature": signature}),
            )
        }
        "signAccountChange" => {
            let origin = origin(asked)?;
            let path = asked["path"].as_str().unwrap_or_default();
            let (path, what) = PATHS.iter().find(|(p, _)| *p == path).ok_or("Not a change zero-beta signs")?;
            let (challenge, digest) = (hex64(asked, "challenge")?, hex64(asked, "digest")?);
            let key = signing(zerod)?;
            let signature = base64(&sign(&key, Context::AccountChange, &scope(origin), &fields(&[path, challenge, digest])));
            notice(zerod, format!("Your Zero account: {what} was signed by this Mac."));
            Ok(json!({"signer": base64(key.verifying_key().as_bytes()), "challenge": challenge, "signature": signature}))
        }
        _ => {
            let admit = asked["admit"].as_str().unwrap_or_default();
            let endorsement = asked["endorsement"].as_str().unwrap_or_default();
            let admit_key: [u8; 32] = unbase64(admit).and_then(|b| b.try_into().ok()).ok_or("Not an admit key")?;
            let endorsed: [u8; 64] = unbase64(endorsement).and_then(|b| b.try_into().ok()).ok_or("Not an endorsement")?;
            let network = signing(zerod)?.verifying_key().to_bytes();
            if !verify(&admit_key, Context::SecretKey, &network, &fields(&[admit]), &endorsed) {
                return Err("That Secret Key isn't endorsed for this Mac".into());
            }
            let kept = json!({"admit": admit, "endorsement": endorsement}).to_string();
            crate::integrations::write_private(&secret_key_file(zerod.daemon.home()), kept.as_bytes())?;
            notice(zerod, "A new Secret Key was set for this Mac. The one before it no longer admits anyone.".into());
            Ok(Value::Null)
        }
    }
}
