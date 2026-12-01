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

fn email(asked: &Value) -> Result<String, String> {
    normal_email(asked["email"].as_str().unwrap_or_default())
}

/// An e-mail as the account server keeps it: Unicode's default lowercase (JavaScript's toLowerCase, final sigma and
/// all), nothing else: no NFC, no trim. The vector both sides check is in account.rs's tests and the Worker's.
pub fn normal_email(email: &str) -> Result<String, String> {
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
    let kept = kept(home)?;
    Some((kept["admit"].as_str()?.to_string(), kept["endorsement"].as_str()?.to_string()))
}

/// The account this Mac is in: the e-mail kept with its Secret Key's pair.
pub fn kept_account(home: &Path) -> Option<String> {
    kept(home)?["email"].as_str().map(String::from)
}

fn kept(home: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(secret_key_file(home)).ok()?).ok()
}

/// Keeps the pair; `first` keeps it only when none is kept yet, answering whether it did. One at a time, so two asks
/// at once can't both be a first.
fn keep(home: &Path, pair: &Value, first: bool) -> Result<bool, String> {
    static KEEPING: Mutex<()> = Mutex::new(());
    let _keeping = KEEPING.lock().unwrap();
    if first && kept(home).is_some() {
        return Ok(false);
    }
    crate::integrations::write_private(&secret_key_file(home), pair.to_string().as_bytes())?;
    Ok(true)
}

fn notice(zerod: &Zerod, text: String) {
    let agent = crate::ask::AgentIdentity { name: "Zero".into(), ..Default::default() };
    let mut ask = crate::ask::Ask::new(crate::ask::AskKind::Note, "Your Zero account", agent, 0);
    ask.body = text;
    zerod.inbox.create(ask, false);
}

/// How long the user has to allow a change asked over the relay.
pub const ALLOW_WITHIN: i64 = 5 * 60;
const ANSWER_HERE: &str = "Answer it in zero-beta's page on its own machine";

/// What a device through the relay asks for, allowed only by the user on this machine (`Ask::on_this_machine`): an
/// ask in the inbox, `title` and what the device `asks`, open 5 minutes. Ok once the user picks Allow; a refusal or the
/// time running out is the op's error.
pub async fn allowed(zerod: &Zerod, device: &str, title: &str, asks: &str) -> Result<(), String> {
    let name = zerod.integrations.devices.list().into_iter().find(|d| d.key == device).map_or("A device".into(), |d| d.name);
    let agent = crate::ask::AgentIdentity { name: "Zero".into(), ..Default::default() };
    let mut ask = crate::ask::Ask::new(crate::ask::AskKind::Approve, title, agent, ALLOW_WITHIN);
    ask.body = format!("{name}, through the relay, {asks} Allow it only if you did this yourself. {ANSWER_HERE}.");
    ask.options = vec!["Allow".into(), "Don't allow".into()];
    let mut events = zerod.inbox.subscribe();
    let id = zerod.inbox.create_on_this_machine(ask).id;
    loop {
        if let Some(ask) = zerod.inbox.ask(&id).filter(|a| a.state.is_final()) {
            let allowed = ask.state == crate::ask::AskState::Answered && ask.choice == Some(0) && zerod.inbox.answered_here(&id);
            return match ask.state {
                _ if allowed => Ok(()),
                crate::ask::AskState::Expired => Err("no one allowed it on this Mac within 5 minutes".into()),
                _ => Err("not allowed on this Mac".into()),
            };
        }
        if events.recv().await.is_err_and(|e| matches!(e, tokio::sync::broadcast::error::RecvError::Closed)) {
            return Err("zero-beta's inbox closed".into());
        }
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The paths a device through the relay has signed at once: neither gives a network nor takes a way in away.
const AT_ONCE: [&str; 1] = ["/passkey/verify-registration"];

/// accountStatement, signAccountChange and accountSecretKey, for a paired browser (connection.rs): `device` its key,
/// `sealed` whether it asks on the loopback bridge. On the bridge all sign at once; through the relay, a change that
/// gives a network or takes a way in away waits for the user's Allow on this machine (`allowed`).
pub async fn op(zerod: &Zerod, op: &str, asked: &Value, device: &str, sealed: bool) -> Result<Value, String> {
    let home = zerod.daemon.home();
    match op {
        "accountStatement" => {
            let (origin, email, challenge) = (origin(asked)?, email(asked)?, hex64(asked, "challenge")?);
            let keys = zerod.integrations.tunnel.keys().ok_or("zero-beta isn't on a relay")?;
            let noise = base64(&keys.key().ok_or("zero-beta's tunnel has no key")?.public());
            // One account per Mac: another one's sign-up only with the user's Allow.
            if !sealed && let Some(kept) = kept_account(home).filter(|kept| *kept != email) {
                let asks = format!("asks to sign this Mac up for the Zero account {email}. This Mac is in the Zero account {kept}.");
                allowed(zerod, device, "Allow this Mac into another Zero account?", &asks)
                    .await
                    .map_err(|why| format!("This Mac is in another Zero account: {why}"))?;
            }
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
            // The account named to the user: the one this Mac is in; else the page's word for it, said as such.
            let page = asked.get("email").filter(|e| !e.is_null()).map(|_| email(asked)).transpose()?;
            let account = match (kept_account(home), page) {
                (Some(kept), _) => format!("{kept} at {origin}"),
                (None, Some(page)) => format!("{page} at {origin} (as the page says)"),
                (None, None) => format!("at {origin}"),
            };
            if !sealed && !AT_ONCE.contains(path) {
                let asks = format!("asks this Mac to sign {what} for the Zero account {account}.");
                allowed(zerod, device, &format!("Allow {what}?"), &asks).await.map_err(|why| format!("{}: {why}", capital(what)))?;
            }
            let key = signing(zerod)?;
            let signature = base64(&sign(&key, Context::AccountChange, &scope(origin), &fields(&[path, challenge, digest])));
            notice(zerod, format!("Your Zero account: {what} was signed by this Mac."));
            Ok(json!({"signer": base64(key.verifying_key().as_bytes()), "challenge": challenge, "signature": signature}))
        }
        _ => {
            let email = email(asked)?;
            let admit = asked["admit"].as_str().unwrap_or_default();
            let endorsement = asked["endorsement"].as_str().unwrap_or_default();
            let admit_key: [u8; 32] = unbase64(admit).and_then(|b| b.try_into().ok()).ok_or("Not an admit key")?;
            let endorsed: [u8; 64] = unbase64(endorsement).and_then(|b| b.try_into().ok()).ok_or("Not an endorsement")?;
            let network = signing(zerod)?.verifying_key().to_bytes();
            if !verify(&admit_key, Context::SecretKey, &network, &fields(&[admit]), &endorsed) {
                return Err("That Secret Key isn't endorsed for this Mac".into());
            }
            let pair = json!({"admit": admit, "endorsement": endorsement, "email": email});
            // Set once through the relay at once; a new one replaces a way in, so only with the user's Allow.
            if !keep(home, &pair, !sealed)? {
                let asks =
                    format!("asks to set a new Secret Key for the Zero account {email}. The one before it will no longer admit anyone.");
                allowed(zerod, device, "Allow a new Secret Key?", &asks).await.map_err(|why| format!("A new Secret Key: {why}"))?;
                keep(home, &pair, false)?;
            }
            notice(zerod, "A new Secret Key was set for this Mac. The one before it no longer admits anyone.".into());
            Ok(Value::Null)
        }
    }
}
