//! The standalone's side of the Zero account (build-dev/web/brief-accounts-2.md): what only this Mac can sign for the account
//! server, asked by a paired browser. A statement that attaches this Mac to an account (its keys and relay address, for
//! this e-mail and challenge), and the Secret Key's public half kept with its endorsement. A change of a sign-in method
//! is the website's own: this Mac signs none. The bytes are the account Worker's
//! (apps/account/src/sig.ts): mesh.rs's message, the origin's SHA-256 in the mesh id's place.

use std::path::Path;
use std::sync::Mutex;

use ed25519_dalek::SigningKey;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::images::{base64, unbase64};
use crate::mesh::{Context, sign, verify};
use crate::server::Zerod;

/// Values as signed: each its UTF-8 length (4 bytes, big-endian), then its bytes.
pub fn fields(values: &[&str]) -> Vec<u8> {
    values.iter().flat_map(|v| [&(v.len() as u32).to_be_bytes()[..], v.as_bytes()].concat()).collect()
}

/// What a signature is bound to: the account server's origin, hashed. One for a local server never checks on another.
pub fn scope(origin: &str) -> [u8; 32] {
    Sha256::digest(origin.as_bytes()).into()
}

/// The hosted console, or an account server on this machine (http, a port, nothing after it).
fn origin(asked: &Value) -> Result<&str, String> {
    let origin = asked["origin"].as_str().unwrap_or_default();
    let hosted = origin == "https://console.withzero.dev";
    let port = origin.strip_prefix("http://localhost:").or_else(|| origin.strip_prefix("http://127.0.0.1:"));
    let local = port.is_some_and(|p| {
        p.len() <= 5
            && !p.starts_with('0')
            && p.bytes().all(|b| b.is_ascii_digit())
            && p.parse::<u32>().is_ok_and(|p| (1..=65535).contains(&p))
    });
    (hosted || local).then_some(origin).ok_or_else(|| "Not an account server Zero signs for".into())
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

/// The Secret Key itself (its 26 symbols), when its page gave it (the lead, 2026-12-05): a file of its own, 600, beside
/// the standalone's other secrets; given back only to a browser at Work, for sealing with a passkey it holds.
fn key_file(home: &Path) -> std::path::PathBuf {
    home.join("account-key")
}

/// The kept Secret Key's symbols: never logged, never in an event.
pub fn kept_key(home: &Path) -> Option<String> {
    std::fs::read_to_string(key_file(home)).ok().filter(|symbols| !symbols.is_empty())
}

/// The admit key's public half a Secret Key gives (web/src/lib/secret-key.ts admitKey): Ed25519 from
/// HKDF-SHA256(symbols, "zero secret key v1", "admit").
pub fn admit_of(symbols: &str) -> String {
    base64(admit_key(symbols).verifying_key().as_bytes())
}

fn admit_key(symbols: &str) -> SigningKey {
    let mut seed = [0u8; 32];
    hkdf::Hkdf::<Sha256>::new(Some(b"zero secret key v1"), symbols.as_bytes()).expand(b"admit", &mut seed).expect("32 bytes is in range");
    SigningKey::from_bytes(&seed)
}

/// accountKey: the kept Secret Key, to a paired browser (one level: the user, 2026-12-05; the night's rule, the page
/// on this machine or a browser that joined with it, was a difference between devices and went with the others).
/// Each read is marked on the device, logged by its key's first characters and said in the inbox by its name: a
/// device that knows the key joins again with it once removed, until a new one is set.
fn read_key(zerod: &Zerod, device: &str) -> Result<Value, String> {
    let devices = &zerod.integrations.devices;
    let asking = devices.list().into_iter().find(|d| d.key == device);
    let symbols = kept_key(zerod.daemon.home());
    if symbols.is_some() {
        eprintln!("zerod: the Secret Key read by {}…", device.chars().take(6).collect::<String>());
        // Said in the inbox once per device (until a new key clears the mark), the rest only logged.
        if asking.as_ref().is_some_and(|d| d.read_key) {
            return Ok(json!({"secretKey": symbols}));
        }
        let name = asking.map_or("A device".into(), |d| d.name);
        zerod.integrations.change_device(device, |d| {
            d.read_key = true;
            Ok(())
        })?;
        notice(
            zerod,
            format!(
                "{name} read this Mac's Secret Key, to keep it sealed with a passkey. If that wasn't you, remove it in Devices and set a new Secret Key."
            ),
        );
    }
    Ok(json!({"secretKey": symbols}))
}

/// A device removed: whether it could know the Secret Key (joined with it, or read it), and then, with a key kept, the
/// inbox says to set a new one: it could otherwise join again with it.
pub fn removed(zerod: &Zerod, gone: &crate::devices::Device) -> bool {
    let knew = gone.by_key || gone.read_key;
    if knew && kept_secret_key(zerod.daemon.home()).is_some() {
        notice(
            zerod,
            format!(
                "{} was removed. It could know this Mac's Secret Key, so it can join again with it: set a new Secret Key in Settings › Account.",
                gone.named()
            ),
        );
    }
    knew
}

/// Keeps the symbols given with a kept pair; a pair kept without them drops any kept before (they open it no more).
fn keep_key(home: &Path, symbols: Option<&str>) -> Result<(), String> {
    match symbols {
        Some(symbols) => crate::integrations::write_private(&key_file(home), symbols.as_bytes()),
        None => match std::fs::remove_file(key_file(home)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        },
    }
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

/// Keeps the pair, in place of any kept before.
fn keep(home: &Path, pair: &Value) -> Result<(), String> {
    crate::integrations::write_private(&secret_key_file(home), pair.to_string().as_bytes())
}

/// The Secret Key for a linked machine (tunnel.rs `peerSignIns`, sealed end to end): its symbols, the account and when
/// it was set (ms), so every machine keeps the account's one key. None without the symbols. Never logged.
pub fn given(home: &Path) -> Value {
    match (kept_key(home), kept(home)) {
        (Some(symbols), Some(pair)) if pair["email"].is_string() => {
            json!({"symbols": symbols, "email": pair["email"], "at": pair["at"].as_i64().unwrap_or(0)})
        }
        _ => Value::Null,
    }
}

/// The Secret Key a linked machine gave (`given`), kept here endorsed for this machine's network: where none is kept,
/// or a newer one of the same account. Whether it was.
pub fn take(zerod: &Zerod, from: &str, given: &Value) -> Result<bool, String> {
    let home = zerod.daemon.home();
    let (Some(symbols), Some(email), Some(at)) = (given["symbols"].as_str(), given["email"].as_str(), given["at"].as_i64()) else {
        return Ok(false);
    };
    let admit = admit_of(symbols);
    let ours = kept(home);
    let newer = match &ours {
        None => true,
        Some(ours) => ours["email"].as_str() == Some(email) && ours["admit"] != admit && ours["at"].as_i64().unwrap_or(0) < at,
    };
    // A Secret Key's 26 symbols (web/src/lib/secret-key.ts), nothing else kept as one.
    if !newer || symbols.len() != 26 || !symbols.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()) {
        return Ok(false);
    }
    let network = signing(zerod)?.verifying_key().to_bytes();
    let endorsement = base64(&sign(&admit_key(symbols), Context::SecretKey, &network, &fields(&[&admit])));
    keep(home, &json!({"admit": admit, "endorsement": endorsement, "email": email, "at": at}))?;
    keep_key(home, Some(symbols))?;
    // The key before it admits no one now: every device's marks of it go.
    zerod.integrations.renewed_key("")?;
    let before = if ours.is_some() { " The one before it no longer admits anyone." } else { "" };
    notice(zerod, format!("{from} gave this Mac your Zero account's Secret Key.{before}"));
    Ok(true)
}

fn notice(zerod: &Zerod, text: String) {
    zerod.inbox.note_security("Your Zero account", text);
}

/// How long a member has to admit a browser that asks to join (join.rs).
pub const ALLOW_WITHIN: i64 = 5 * 60;
/// accountStatement, accountSecretKey, accountKept and accountKey, for a paired browser (connection.rs), wherever it
/// connects from: the page on the machine and the hosted console do the same, at once (the user, 2026-12-04), and
/// every paired browser as any other (one level: the user, 2026-12-05). `device` is its key, for the marks of who
/// knows the Secret Key; `by` names it, for the note each change leaves in the inbox.
pub async fn op(zerod: &Zerod, op: &str, asked: &Value, device: &str, by: &str) -> Result<Value, String> {
    let home = zerod.daemon.home();
    match op {
        // What a later Mac's page reads before it sets the Secret Key: whether one is kept, never its pair.
        "accountKey" => read_key(zerod, device),
        "accountKept" => {
            let mac = zerod.integrations.tunnel.keys().map(|keys| keys.mac);
            let name = crate::tunnel::mac_name();
            Ok(json!({"mac": mac, "name": name, "email": kept_account(home), "secretKey": kept_secret_key(home).is_some()}))
        }
        "accountStatement" => {
            let (origin, email, challenge) = (origin(asked)?, email(asked)?, hex64(asked, "challenge")?);
            // One account per Mac. Its first sign-up, and another account's, decide who is admitted: noted.
            let kept = kept_account(home);
            if kept.as_deref() != Some(email.as_str()) {
                let was = kept.map(|kept| format!(" It is in the Zero account {kept}.")).unwrap_or_default();
                notice(zerod, format!("{by} signed this Mac up for the Zero account {email}.{was}"));
            }
            let keys = zerod.integrations.tunnel.keys().ok_or("Zero isn't on a relay")?;
            let noise = base64(&keys.key().ok_or("Zero's tunnel has no key")?.public());
            let key = signing(zerod)?;
            let signing = base64(key.verifying_key().as_bytes());
            let body = fields(&[&email, challenge, &signing, &noise, &keys.relay, &keys.mac]);
            let signature = base64(&sign(&key, Context::AccountDevice, &scope(origin), &body));
            let mut statement = json!({"signing": signing, "noise": noise, "relay": keys.relay, "mac": keys.mac, "challenge": challenge, "signature": signature});
            // Its name, a label outside what it signs; left out when it has none (the account server takes none or text).
            if let Some(name) = crate::devices::plain_name(&crate::tunnel::mac_name()) {
                statement["name"] = name.into();
            }
            Ok(statement)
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
            // The key itself, with its pair: only the one that opens it.
            let symbols = asked["secretKey"].as_str();
            if symbols.is_some_and(|symbols| admit_of(symbols) != admit) {
                return Err("That Secret Key doesn't open its admit key".into());
            }
            // The key kept already (asked again after its answer was lost, or handed by a browser that joined with it):
            // the same admit key is the same Secret Key, whatever the endorsement's bytes (they can differ between
            // browsers). The one just checked is kept; nothing is new, so no mark goes and nothing is noted.
            if kept_secret_key(home).is_some_and(|(a, _)| a == admit) && kept_account(home).as_deref() == Some(&email) {
                let at = kept(home).and_then(|k| k["at"].as_i64()).unwrap_or(0);
                keep(home, &json!({"admit": admit, "endorsement": endorsement, "email": email, "at": at}))?;
                if symbols.is_some() {
                    keep_key(home, symbols)?;
                    // The device that sent the key itself knows it, as one that read it does.
                    zerod.integrations.change_device(device, |d| {
                        d.read_key = true;
                        Ok(())
                    })?;
                }
                return Ok(Value::Null);
            }
            let replaces = kept_secret_key(home).is_some();
            let pair = json!({"admit": admit, "endorsement": endorsement, "email": email, "at": crate::now_ms()});
            keep(home, &pair)?;
            keep_key(home, symbols)?;
            zerod.integrations.renewed_key(device)?;
            eprintln!("zerod: a new Secret Key kept");
            // The linked machines get it now, with the sign-ins (tunnel.rs `share_signins`).
            let _ = zerod.notices.send("signins");
            let before = if replaces { " The one before it no longer admits anyone." } else { "" };
            notice(zerod, format!("{by} set a new Secret Key for this Mac.{before}"));
            Ok(Value::Null)
        }
    }
}
