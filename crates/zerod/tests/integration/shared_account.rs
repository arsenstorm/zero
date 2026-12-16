//! One Secret Key for the account, on every machine (the user, 2026-12-16: "each machine has the same secret key, just
//! like how 1password has one secret key"): a machine linked to one that keeps it gets it zerod to zerod, over their
//! link alone, and endorses it for its own network, so any machine lets a browser or phone join by it.

use std::time::Duration;

use serde_json::json;
use zerod::account::{admit_of, fields, kept_account, kept_key, kept_secret_key, signing};
use zerod::images::unbase64;
use zerod::mesh::{Context, verify};

use crate::federation::{Mac, mac, pair, plug};
use crate::tunnel::call;

const SYMBOLS: &str = "23456ABCDEFGHJKLMNPQRSTVWX";
const NEWER: &str = "23456ABCDEFGHJKLMNPQRSTVWY";

/// The Secret Key kept on `mac` as a browser that set it leaves it, `at` when (ms).
fn set(mac: &Mac, symbols: &str, email: &str, at: i64) {
    let home = mac.zerod.daemon.home();
    let pair = json!({"admit": admit_of(symbols), "endorsement": "", "email": email, "at": at});
    std::fs::write(home.join("account.json"), pair.to_string()).unwrap();
    std::fs::write(home.join("account-key"), symbols).unwrap();
}

/// `check` of `mac`, waited for up to ten seconds.
async fn until(mac: &Mac, check: impl Fn(&Mac) -> bool) {
    for _ in 0..500 {
        if check(mac) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never: {:?}", kept_secret_key(mac.zerod.daemon.home()));
}

/// Whether `mac` keeps `symbols` with an endorsement that checks for its own network, as a join checks it (join.rs).
fn keeps(mac: &Mac, symbols: &str) -> bool {
    let home = mac.zerod.daemon.home();
    let Some((admit, endorsement)) = kept_secret_key(home) else { return false };
    let network = signing(&mac.zerod).unwrap().verifying_key().to_bytes();
    let (Some(key), Some(signed)) = (unbase64(&admit), unbase64(&endorsement)) else { return false };
    let (Ok(key), Ok(signed)) = (<[u8; 32]>::try_from(key), <[u8; 64]>::try_from(signed)) else { return false };
    kept_key(home).as_deref() == Some(symbols)
        && admit == admit_of(symbols)
        && verify(&key, Context::SecretKey, &network, &fields(&[&admit]), &signed)
}

#[tokio::test]
async fn a_machine_linked_to_one_with_the_secret_key_keeps_it_endorsed_for_itself() {
    let (a, b) = (mac("account-share-1a").await, mac("account-share-1b").await);
    set(&b, SYMBOLS, "user@example.com", 1);
    pair(&a, &b);
    let _plug = plug(&a, &b);

    until(&a, |a| keeps(a, SYMBOLS)).await;
    assert_eq!(kept_account(a.zerod.daemon.home()).as_deref(), Some("user@example.com"));
    // Never in what the socket answers.
    let listed = call(&a.socket, json!({"op": "signIns"})).await.unwrap();
    assert!(!listed.to_string().contains(SYMBOLS));
}

#[tokio::test]
async fn a_new_secret_key_set_on_either_machine_reaches_the_other() {
    let (a, b) = (mac("account-share-2a").await, mac("account-share-2b").await);
    set(&a, SYMBOLS, "user@example.com", 1);
    set(&b, NEWER, "user@example.com", 2);
    pair(&a, &b);
    let (_ab, _ba) = (plug(&a, &b), plug(&b, &a));

    until(&a, |a| keeps(a, NEWER)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(kept_key(b.zerod.daemon.home()).as_deref(), Some(NEWER), "the older never comes back");
}

#[tokio::test]
async fn a_machine_in_another_account_keeps_its_own() {
    let (a, b) = (mac("account-share-3a").await, mac("account-share-3b").await);
    set(&a, SYMBOLS, "someone@example.com", 1);
    set(&b, NEWER, "user@example.com", 2);
    pair(&a, &b);
    let _plug = plug(&a, &b);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(kept_key(a.zerod.daemon.home()).as_deref(), Some(SYMBOLS));
    assert_eq!(kept_account(a.zerod.daemon.home()).as_deref(), Some("someone@example.com"));
}

/// A page on A attaches B to the account too: B's statement, asked through A over their link, is B's own, signed by
/// B's key (account.rs accountStatement). Nothing secret in it.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn a_page_gets_a_linked_machines_account_statement_through_its_own() {
    let (a, b) = (mac("account-share-4a").await, mac("account-share-4b").await);
    pair(&a, &b);
    let _plug = plug(&a, &b);
    let port = crate::standalone::web_on(&a.zerod, &a.home).await;
    let mut page = crate::standalone::paired(port).await;
    let asked = json!({
        "device": b.device(),
        "origin": "https://console.withzero.dev",
        "email": "user@example.com",
        "challenge": "000000000000000000000000000000000000000000000000000000000000002a",
    });
    // Asked again until the link is up: before it, B is away.
    let mut answer = json!(null);
    for _ in 0..500 {
        answer = page.call("accountStatement", asked.clone()).await;
        if answer["ok"] == true {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let statement = &answer["result"];
    let theirs = zerod::images::base64(signing(&b.zerod).unwrap().verifying_key().as_bytes());
    assert_eq!(statement["signing"], theirs, "{answer}");
    assert_eq!(statement["mac"], "account-share-4b", "B's own relay id: {answer}");
}
