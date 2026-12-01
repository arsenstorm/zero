//! zero-beta's side of the Zero account (build-dev/web/accounts-1b.md): a statement that this Mac signs a sign-up,
//! a signature for each change of a sign-in method, and the Secret Key's public half kept with its endorsement. Only
//! a paired browser asks them, on the loopback bridge or over the relay; never an agent, never the local socket.
#![cfg(feature = "beta")]

use std::sync::Arc;

use serde_json::{Value, json};
use zerod::account::{fields, kept_secret_key, scope};
use zerod::images::{base64, unbase64};
use zerod::mesh::Context;
use zerod::noise::Key;

use crate::common::temp_dir;
use crate::remote::{browser_code, hello};
use crate::tunnel::{Phone, call, phone, relay, until, zerod_at, zerod_in};

const ORIGIN: &str = "https://local.console.withzero.dev";
const CHALLENGE: &str = "000000000000000000000000000000000000000000000000000000000000002a";
const DIGEST: &str = "2a8dbbeddc03b2394ddc2b97601952e89248bdc0fd10a088dd0e1f2c8c780ca3";

/// The vector's signing key: seed bytes 1 to 32.
fn seed() -> [u8; 32] {
    std::array::from_fn(|n| n as u8 + 1)
}

fn key(text: &str) -> [u8; 32] {
    unbase64(text).unwrap().try_into().unwrap()
}

fn signature(text: &str) -> [u8; 64] {
    unbase64(text).unwrap().try_into().unwrap()
}

/// A zero-beta on a relay of this machine's, and a browser paired with it over that relay; its home given the
/// vector's signing key first (as the mesh keeps it: signing key, then X25519 key) when `vector`.
async fn browser(name: &str, vector: bool) -> (zerod::server::Zerod, std::path::PathBuf, Phone, crate::tunnel::Relay) {
    let relay = relay().await;
    let home = temp_dir(name);
    if vector {
        std::fs::write(home.join("mesh.json"), [seed(), [9; 32]].concat()).unwrap();
    }
    let (socket, zerod) = zerod_at(&home).await;
    zerod::tunnel::start_remote(&zerod, &relay.url).expect("a relay on this machine");
    let status = until(&socket, |s| s["status"] == "connected").await;
    let (mac, theirs) = (status["mac"].as_str().unwrap().to_string(), key(status["key"].as_str().unwrap()));
    let invite = browser_code(&socket).await;
    let browser = phone(&relay, &mac, theirs, &Key::random(), hello(Some(&invite.code))).await.unwrap();
    (zerod, socket, browser, relay)
}

fn notices(zerod: &zerod::server::Zerod) -> Vec<String> {
    zerod.inbox.asks().iter().filter(|a| a.kind == zerod::ask::AskKind::Note).map(|a| a.body.clone()).collect()
}

#[test]
fn the_vectors_sign_as_the_account_worker_checks() {
    let signing = ed25519_dalek::SigningKey::from_bytes(&seed());
    assert_eq!(base64(signing.verifying_key().as_bytes()), "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=");
    let scoped = scope(ORIGIN);
    assert_eq!(
        scoped.iter().map(|b| format!("{b:02x}")).collect::<String>(),
        "a61ec84b88eeb4e50329829e3156a415cdc43fe4e9b4b5c5a103d349f75e3353"
    );
    let statement = fields(&[
        "user@example.com",
        CHALLENGE,
        "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=",
        "//79/Pv6+fj39vX08/Lx8O/u7ezr6uno5+bl5OPi4eA=",
        "wss://beta-relay.withzero.dev",
        "0123456789abcdef0123456789abcdef",
    ]);
    let signed = zerod::mesh::sign(&signing, Context::AccountDevice, &scoped, &statement);
    assert_eq!(base64(&signed), "35eH5qS8dJXZgP9nzdy1unC8knB/lVykvtxmQ+w0uU8TfBfDHxAAuyQ8erKXP4LLHHMfx5I7K57zAwQQhQvHDQ==");
    let change = fields(&["/change-password", CHALLENGE, DIGEST]);
    let signed = zerod::mesh::sign(&signing, Context::AccountChange, &scoped, &change);
    assert_eq!(base64(&signed), "tiCz/KyZXUnSJpXy9Hse2ZZVr722ELpZMtttwhAPN1y7yWIUevQkh5YJwmX0C1opBFCMLqKQicEM3wDA8s3SBQ==");
    // The Secret Key's endorsement: by the admit key, over the network (this Mac's signing key) and the admit key.
    let (admit, network) = ("otlCGjU9TFhrZbmLBFBnysTLQeK1Vnhw2eorBtSQrcg=", key("ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ="));
    let endorsement = signature("STqvBGZCwz2E+Nhdvp+u0eidD5CTGLtOle1G5SafMAsd8MIl52c7lvkN+2YFagQPtcsmkFNseBTslN3SG6MeAw==");
    assert!(zerod::mesh::verify(&key(admit), Context::SecretKey, &network, &fields(&[admit]), &endorsement));
    // An e-mail as both sides normalize it: Unicode's default lowercase (a final sigma), nothing else.
    let email = zerod::account::normal_email("Ünïcödé.ΟΔΥΣΣΕΑΣ@Example.COM").unwrap();
    assert_eq!(
        email.bytes().map(|b| format!("{b:02x}")).collect::<String>(),
        "c3bc6ec3af63c3b664c3a92ecebfceb4cf85cf83cf83ceb5ceb1cf82406578616d706c652e636f6d"
    );
    let statement = fields(&[
        &email,
        CHALLENGE,
        "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=",
        "//79/Pv6+fj39vX08/Lx8O/u7ezr6uno5+bl5OPi4eA=",
        "wss://beta-relay.withzero.dev",
        "0123456789abcdef0123456789abcdef",
    ]);
    let signed = zerod::mesh::sign(&signing, Context::AccountDevice, &scoped, &statement);
    assert_eq!(base64(&signed), "WBvHNmXglmHv8lcbbB09qYJDuX3wZQfdV4LHfnXxg/pnCGcqyDzc0n4IzAQDJyWxwDGPj/o7cKAATcuFSHXfDA==");
}

/// The refusal that matters: no connection without a proved device key gets a signature, the app's socket and an
/// agent's alike, and nothing is posted.
#[tokio::test]
async fn an_agents_socket_gets_no_account_statement_nor_signature() {
    let home = temp_dir("account-socket");
    let (socket, zerod) = zerod_at(&home).await;
    // An agent's: a socket whose peer isn't the app.
    let agents = home.join("agents.sock");
    let agent = zerod::server::Zerod { peers: Arc::new(|_| false), ..zerod_in(&home) };
    tokio::spawn(zerod::server::serve(agent, agents.clone()));
    for _ in 0..200 {
        if agents.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    let asks = [
        json!({"op": "accountStatement", "origin": ORIGIN, "email": "user@example.com", "challenge": CHALLENGE}),
        json!({"op": "signAccountChange", "origin": ORIGIN, "path": "/change-password", "challenge": CHALLENGE, "digest": DIGEST}),
        json!({"op": "accountSecretKey", "admit": "otlCGjU9TFhrZbmLBFBnysTLQeK1Vnhw2eorBtSQrcg=", "endorsement": "x"}),
    ];
    for ask in asks {
        // The app's own socket doesn't know them (no device key, no op); an agent's is told only Zero.app does it.
        for (path, words) in [(&socket, "Unknown op"), (&agents, "only Zero.app does it")] {
            let answer = call(path, ask.clone()).await;
            assert!(answer.as_ref().is_err_and(|e| e.contains(words)), "{ask} on {}: {answer:?}", path.display());
        }
    }
    assert!(notices(&zerod).is_empty());
    assert_eq!(kept_secret_key(&home), None);
}

#[tokio::test]
async fn an_account_statement_is_refused_without_a_relay_for_another_origin_with_a_bad_email_or_challenge() {
    let (zerod, _, mut browser, _relay) = browser("account-refused", false).await;
    let good = json!({"op": "accountStatement", "origin": ORIGIN, "email": "user@example.com", "challenge": CHALLENGE});
    assert!(browser.call(good.clone()).await.is_ok(), "the control");
    let with = |field: &str, value: &str| {
        let mut ask = good.clone();
        ask[field] = json!(value);
        ask
    };
    for ask in [
        with("origin", "https://localhost"),
        with("origin", "https://console.withzero.dev/"),
        with("origin", "https://console.withzero.dev.evil.example"),
        with("origin", "http://localhost:0"),
        with("origin", "http://localhost:65536"),
        with("origin", "http://localhost:8787/"),
        with("origin", "http://localhost:"),
        with("origin", "http://example.com:8787"),
        with("email", "a@"),
        with("email", "no-at.example.com"),
        with("email", "two@@example.com"),
        with("email", "sp ace@example.com"),
        with("email", "tab\t@example.com"),
        with("challenge", &CHALLENGE[1..]),
        with("challenge", &CHALLENGE.replace('a', "A")),
        with("challenge", &format!("{}g", &CHALLENGE[1..])),
    ] {
        let answer = browser.call(ask.clone()).await;
        assert!(answer.is_err(), "{ask}: {answer:?}");
    }
    let mut long = "a".repeat(250);
    long.push_str("@b.co");
    assert!(browser.call(with("email", &long)).await.is_err(), "over 254 characters");
    // Off the relay, there's no address for the account server to keep.
    let alone = zerod_in(&temp_dir("account-no-relay"));
    let answer = zerod::account::op(&alone, "accountStatement", &good, "", true).await;
    assert!(answer.as_ref().is_err_and(|e| e.contains("zero-beta isn't on a relay")), "{answer:?}");
    drop(zerod);
}

#[tokio::test]
async fn sign_account_change_is_refused_off_its_paths_for_a_bad_challenge_or_digest_or_another_origin() {
    let (zerod, _, mut browser, _relay) = browser("account-change-refused", false).await;
    // A new passkey: signed through the relay at once (beta.rs isolated has the changes that wait for an Allow).
    let good = json!({"op": "signAccountChange", "origin": ORIGIN, "path": "/passkey/verify-registration", "challenge": CHALLENGE, "digest": DIGEST});
    assert!(browser.call(good.clone()).await.is_ok(), "the control");
    let posted = notices(&zerod).len();
    let with = |field: &str, value: &str| {
        let mut ask = good.clone();
        ask[field] = json!(value);
        ask
    };
    for ask in [
        with("path", "/sign-in"),
        with("path", "/change-password/"),
        with("email", "not an e-mail"),
        with("path", ""),
        with("challenge", "2a"),
        with("digest", &DIGEST[2..]),
        with("digest", &DIGEST.to_uppercase()),
        with("origin", "https://withzero.dev"),
    ] {
        let answer = browser.call(ask.clone()).await;
        assert!(answer.is_err(), "{ask}: {answer:?}");
    }
    assert_eq!(notices(&zerod).len(), posted, "a refusal posts nothing");
}

/// The statement a browser takes to the account server checks under this Mac's signing key, over the bytes the
/// server rebuilds; its keys and address are the pair link's.
#[tokio::test]
async fn a_paired_browsers_statement_verifies() {
    let (zerod, socket, mut browser, _relay) = browser("account-statement", false).await;
    let ask = json!({"op": "accountStatement", "origin": "http://127.0.0.1:8787", "email": "User@Example.COM", "challenge": CHALLENGE});
    let made = browser.call(ask).await.unwrap();
    let link = browser_code(&socket).await;
    assert_eq!((made["noise"].as_str().unwrap(), made["mac"].as_str().unwrap()), (base64(&link.key).as_str(), link.mac.as_str()), "{made}");
    assert_eq!(made["relay"], link.relay.as_str());
    assert_eq!(made["challenge"], CHALLENGE);
    assert_ne!(made["signing"], made["noise"], "not the tunnel's key");
    let values = ["user@example.com", CHALLENGE, made["signing"].as_str().unwrap(), &base64(&link.key), &link.relay, &link.mac];
    let body = fields(&values);
    let signed = signature(made["signature"].as_str().unwrap());
    assert!(zerod::mesh::verify(
        &key(made["signing"].as_str().unwrap()),
        Context::AccountDevice,
        &scope("http://127.0.0.1:8787"),
        &body,
        &signed
    ));
    assert!(notices(&zerod).is_empty(), "a sign-up's statement posts nothing");
}

#[tokio::test]
async fn a_paired_browsers_change_signature_verifies_and_posts_a_notice() {
    let (zerod, _, mut browser, _relay) = browser("account-change", true).await;
    // The vector's change, as the loopback bridge asks it: at once.
    let ask = json!({"op": "signAccountChange", "origin": ORIGIN, "path": "/change-password", "challenge": CHALLENGE, "digest": DIGEST});
    let made = zerod::account::op(&zerod, "signAccountChange", &ask, "", true).await.unwrap();
    assert_eq!(made["signer"], "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=", "the vector's key, kept as the mesh keeps it");
    assert_eq!(made["challenge"], CHALLENGE);
    assert_eq!(made["signature"], "tiCz/KyZXUnSJpXy9Hse2ZZVr722ELpZMtttwhAPN1y7yWIUevQkh5YJwmX0C1opBFCMLqKQicEM3wDA8s3SBQ==");
    assert_eq!(notices(&zerod), ["Your Zero account: a new password was signed by this Mac."]);
    let ask = json!({"op": "signAccountChange", "origin": ORIGIN, "path": "/passkey/verify-registration", "challenge": CHALLENGE, "digest": DIGEST});
    let made = browser.call(ask).await.unwrap();
    assert_eq!(made["signer"], "ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=");
    assert!(notices(&zerod).contains(&"Your Zero account: a new passkey was signed by this Mac.".to_string()));
}

#[tokio::test]
async fn the_signing_key_survives_a_restart_and_isnt_the_tunnel_key() {
    let (zerod, _, mut browser, _relay) = browser("account-restart", false).await;
    let ask = json!({"op": "signAccountChange", "origin": ORIGIN, "path": "/passkey/verify-registration", "challenge": CHALLENGE, "digest": DIGEST});
    let first = browser.call(ask).await.unwrap()["signer"].clone();
    let home = zerod.daemon.home().to_path_buf();
    // The key as the mesh keeps it: its first 32 bytes; the same on a zerod opened again on that home.
    let kept = std::fs::read(home.join("mesh.json")).unwrap();
    let again = ed25519_dalek::SigningKey::from_bytes(&kept[..32].try_into().unwrap());
    assert_eq!(first, base64(again.verifying_key().as_bytes()));
    let tunnel = zerod::tunnel::op(&zerod, "tunnel", json!({})).await.unwrap()["key"].clone();
    assert!(tunnel.is_string() && first != tunnel, "{tunnel}");
    let reopened = zerod_in(&home);
    assert_eq!(zerod::account::signing(&reopened).unwrap().verifying_key().as_bytes(), again.verifying_key().as_bytes());
}

/// The Secret Key's public half, kept only with an endorsement that checks for this Mac's network, and the account's
/// e-mail.
#[tokio::test]
async fn account_secret_key_keeps_a_pair_whose_endorsement_checks_and_posts_the_notice() {
    let (zerod, _, mut browser, _relay) = browser("account-secret", true).await;
    let home = zerod.daemon.home().to_path_buf();
    let (admit, endorsement) = (
        "otlCGjU9TFhrZbmLBFBnysTLQeK1Vnhw2eorBtSQrcg=",
        "STqvBGZCwz2E+Nhdvp+u0eidD5CTGLtOle1G5SafMAsd8MIl52c7lvkN+2YFagQPtcsmkFNseBTslN3SG6MeAw==",
    );
    // Refused: an endorsement that doesn't check, one over another admit key, not base64.
    let flipped = {
        let mut bytes = signature(endorsement);
        bytes[0] ^= 1;
        base64(&bytes)
    };
    for (a, e) in [(admit, flipped.as_str()), ("ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=", endorsement), (admit, "not base64")] {
        let answer = browser.call(json!({"op": "accountSecretKey", "admit": a, "endorsement": e, "email": "user@example.com"})).await;
        assert!(answer.is_err(), "{a} {e}: {answer:?}");
    }
    assert_eq!(kept_secret_key(&home), None);
    assert!(notices(&zerod).is_empty());

    // Without the account's e-mail, nothing: the pair is kept with the account it's for (one account per Mac).
    let answer = browser.call(json!({"op": "accountSecretKey", "admit": admit, "endorsement": endorsement})).await;
    assert!(answer.as_ref().is_err_and(|e| e.contains("Not an e-mail")), "{answer:?}");
    let set = json!({"op": "accountSecretKey", "admit": admit, "endorsement": endorsement, "email": "User@Example.com"});
    assert_eq!(browser.call(set).await.unwrap(), Value::Null);
    assert_eq!(kept_secret_key(&home), Some((admit.to_string(), endorsement.to_string())));
    assert_eq!(zerod::account::kept_account(&home).as_deref(), Some("user@example.com"));
    assert_eq!(notices(&zerod), ["A new Secret Key was set for this Mac. The one before it no longer admits anyone."]);

    // A second replaces it: through the relay only with the user's Allow on this machine (beta.rs isolated).
}

/// The vector's endorsement names the vector's network: on a Mac with another signing key it doesn't check.
#[tokio::test]
async fn an_endorsement_for_another_network_is_refused_and_keeps_nothing() {
    let (zerod, _, mut browser, _relay) = browser("account-secret-other", false).await;
    let ask = json!({
        "op": "accountSecretKey",
        "admit": "otlCGjU9TFhrZbmLBFBnysTLQeK1Vnhw2eorBtSQrcg=",
        "endorsement": "STqvBGZCwz2E+Nhdvp+u0eidD5CTGLtOle1G5SafMAsd8MIl52c7lvkN+2YFagQPtcsmkFNseBTslN3SG6MeAw==",
        "email": "user@example.com",
    });
    assert!(browser.call(ask).await.is_err());
    assert_eq!(kept_secret_key(zerod.daemon.home()), None);
    assert!(notices(&zerod).is_empty());
}

/// A change through the relay that no one allows on this Mac: its ask closes after 5 minutes, and the op says so.
#[tokio::test(start_paused = true)]
async fn a_change_no_one_allows_expires_in_five_minutes() {
    let zerod = zerod_in(&temp_dir("account-expires"));
    let waiting = zerod::account::allowed(&zerod, "phone-key", "deleting the account", "user@example.com at https://console.withzero.dev");
    let answer = waiting.await;
    assert!(answer.as_ref().is_err_and(|e| e.contains("No one allowed deleting the account on this Mac within 5 minutes")), "{answer:?}");
    let ask = zerod.inbox.asks().into_iter().find(|a| a.kind == zerod::ask::AskKind::Approve).unwrap();
    assert_eq!(ask.expires_at.0 - ask.created_at.0, zerod::account::ALLOW_WITHIN);
    assert_eq!(ALLOW_WITHIN_IS, zerod::account::ALLOW_WITHIN);
    assert_eq!(ask.state, zerod::ask::AskState::Expired);
    assert!(ask.on_this_machine);
}

const ALLOW_WITHIN_IS: i64 = 300;
