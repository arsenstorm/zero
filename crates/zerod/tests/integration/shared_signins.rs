//! Sign-ins shared between linked machines (tunnel.rs `peerSignIns`): a key or a Claude Code token kept on one is
//! kept on every Mac it's linked to, with its value, over their link alone. A Claude login stays held where it was
//! made, its refresh token never leaving; the others get its access token alone, each new one as it comes
//! (build-dev/mesh/signins-shared.md).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use zerod::model::Provider;
use zerod::signins::{Kind, SignIn};

use crate::federation::{Mac, mac, pair, plug};
use crate::tunnel::call;

type Values = Arc<Mutex<HashMap<String, String>>>;

/// A Mac whose Keychain is in memory, by service and account, and whose own Claude Code folder is its own.
async fn machine(name: &str) -> (Mac, Values) {
    let mac = mac(name).await;
    let values: Values = Arc::default();
    let (read, write) = (values.clone(), values.clone());
    let signins = &mac.zerod.daemon.signins;
    signins.set_secrets(Arc::new(move |service, account| read.lock().unwrap().get(&format!("{service}|{account}")).cloned()));
    signins.set_store(Arc::new(move |service, account, value| {
        let mut values = write.lock().unwrap();
        match value {
            Some(value) => values.insert(format!("{service}|{account}"), value.into()),
            None => values.remove(&format!("{service}|{account}")),
        };
        Ok(())
    }));
    let own = mac.home.join("dot-claude");
    std::fs::create_dir_all(&own).unwrap();
    signins.set_claude_dir(own);
    (mac, values)
}

/// A sign-in's value as `mac` keeps it.
fn value(values: &Values, id: &str) -> Option<String> {
    values.lock().unwrap().get(&format!("{}|{id}", zerod::signins::KEYCHAIN)).cloned()
}

fn signin(cli: Provider, kind: Kind, label: &str, variable: Option<&str>) -> SignIn {
    SignIn {
        id: String::new(),
        cli,
        kind,
        label: label.into(),
        plan: None,
        variable: variable.map(Into::into),
        pending: false,
        at_limit: None,
    }
}

/// Kept on `mac` with its value, as `saveSignIn` keeps one.
fn keep(mac: &Mac, signin: SignIn, value: Option<&str>) -> String {
    let saved = mac.zerod.daemon.signins.save(signin).unwrap();
    if let Some(value) = value {
        mac.zerod.daemon.signins.keep_value(&saved.id, Some(value)).unwrap();
    }
    let _ = mac.zerod.notices.send("signins");
    saved.id
}

/// The `signIns` answer on `mac` once `check` holds of it, for up to ten seconds.
async fn listed(mac: &Mac, check: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..500 {
        let list = call(&mac.socket, json!({"op": "signIns"})).await.unwrap();
        if check(&list) {
            return list;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never: {}", call(&mac.socket, json!({"op": "signIns"})).await.unwrap())
}

fn has(list: &Value, id: &str) -> bool {
    list["signins"].as_array().unwrap().iter().any(|s| s["id"] == id)
}

#[tokio::test]
async fn a_key_and_a_token_kept_on_b_are_kept_on_a_with_their_values_and_both_machines_named() {
    let ((a, a_values), (b, _)) = (machine("shared-1a").await, machine("shared-1b").await);
    pair(&a, &b);
    let key = keep(&b, signin(Provider::Opencode, Kind::ApiKey, "Kimi", Some("OPENCODE_API_KEY")), Some("sk-shared"));
    let token = keep(&b, signin(Provider::Claude, Kind::Token, "CI token", None), Some("oat-shared"));
    let login = keep(&b, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
    let _plug = plug(&a, &b);

    let list = listed(&a, |l| has(l, &key) && has(l, &token)).await;
    assert_eq!(value(&a_values, &key).as_deref(), Some("sk-shared"));
    assert_eq!(value(&a_values, &token).as_deref(), Some("oat-shared"));
    let copied = list["signins"].as_array().unwrap().iter().find(|s| s["id"] == key).unwrap();
    assert_eq!((copied["label"].as_str(), copied["variable"].as_str()), (Some("Kimi"), Some("OPENCODE_API_KEY")));
    assert!(!has(&list, &login), "a login with no sign-in in its folder yet has nothing to give");
    assert!(list.to_string().find("sk-shared").is_none(), "a value is never in the list");
    let machines = list["machines"][&key].as_array().expect("the machines that have it");
    assert_eq!(machines.len(), 2, "this Mac and B: {machines:?}");
}

#[tokio::test]
async fn a_rename_and_a_removal_on_either_machine_reach_the_other() {
    let ((a, _), (b, b_values)) = (machine("shared-2a").await, machine("shared-2b").await);
    pair(&a, &b);
    let (_ab, _ba) = (plug(&a, &b), plug(&b, &a));
    let key = keep(&a, signin(Provider::Claude, Kind::ApiKey, "Console key", None), Some("sk-ant-shared"));
    listed(&b, |l| has(l, &key)).await;

    b.zerod.daemon.signins.rename(&key, "Work key").unwrap();
    let _ = b.zerod.notices.send("signins");
    let renamed = |l: &Value| l["signins"].as_array().unwrap().iter().any(|s| s["id"] == key && s["label"] == "Work key");
    listed(&a, renamed).await;

    a.zerod.daemon.signins.delete(&key).unwrap();
    let _ = a.zerod.notices.send("signins");
    listed(&b, |l| !has(l, &key)).await;
    assert!(value(&b_values, &key).is_none(), "its value goes with it");
    // Gone for good: neither brings it back to the other.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!has(&call(&a.socket, json!({"op": "signIns"})).await.unwrap(), &key));
}

#[tokio::test]
async fn peer_sign_ins_are_never_answered_on_the_socket() {
    let (a, _) = machine("shared-3").await;
    keep(&a, signin(Provider::Claude, Kind::Token, "CI token", None), Some("oat-secret"));
    let refused = call(&a.socket, json!({"op": "peerSignIns"})).await.unwrap_err();
    assert!(refused.contains("between paired Macs"), "{refused}");
}

/// A Claude login as Claude Code keeps it, its access token `access`.
fn login(access: &str) -> Value {
    let hours = |h: i64| json!(zerod::now() * 1000 + h * 3_600_000);
    json!({"accessToken": access, "refreshToken": "rt-held", "expiresAt": hours(8), "refreshTokenExpiresAt": hours(24 * 28),
           "scopes": ["user:inference", "user:profile"], "subscriptionType": "max"})
}

#[tokio::test]
async fn a_claude_login_held_on_b_reaches_a_as_its_access_alone_and_each_new_token_follows() {
    let ((a, _), (b, _)) = (machine("shared-4a").await, machine("shared-4b").await);
    pair(&a, &b);
    let id = keep(&b, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
    b.zerod.daemon.signins.set_claude_login(&id, &login("at-1")).unwrap();
    // Each Mac keeps a link out to the other, as paired Macs do: B's own carries its new tokens at once.
    let (_ab, _ba) = (plug(&a, &b), plug(&b, &a));

    let list = listed(&a, |l| has(l, &id)).await;
    assert_eq!(list["machines"][&id].as_array().map(Vec::len), Some(2), "here and on B");
    let copy = a.zerod.daemon.signins.claude_login(&id).expect("a copy in A's folder");
    assert_eq!(copy["accessToken"], "at-1");
    assert_eq!((copy["subscriptionType"].as_str(), copy["scopes"].as_array().map(Vec::len)), (Some("max"), Some(2)));
    assert!(copy.get("refreshToken").is_none() && copy.get("refreshTokenExpiresAt").is_none(), "the refresh token stays on B: {copy}");
    assert!(!b.zerod.daemon.signins.shared().to_string().contains("rt-held"), "B never gives it");
    assert!(a.zerod.daemon.signins.shared()["logins"].as_array().is_none_or(Vec::is_empty), "a copy is given on by no one");
    let env = a.zerod.daemon.signins.environment(&a.zerod.daemon.signins.get(&id).unwrap()).unwrap();
    assert!(env.iter().any(|(name, _)| name == "CLAUDE_CONFIG_DIR"), "A's tasks run as it, in a folder of their own");

    // B's Claude Code renews it: the new token reaches A at once.
    b.zerod.daemon.signins.set_claude_login(&id, &login("at-2")).unwrap();
    let _ = b.zerod.notices.send("signins");
    for _ in 0..500 {
        if a.zerod.daemon.signins.claude_login(&id).is_some_and(|l| l["accessToken"] == "at-2") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(a.zerod.daemon.signins.claude_login(&id).unwrap()["accessToken"], "at-2");

    // Removed on B, where it's held: gone from A, its copy with it.
    b.zerod.daemon.signins.delete(&id).unwrap();
    let _ = b.zerod.notices.send("signins");
    listed(&a, |l| !has(l, &id)).await;
    assert!(a.zerod.daemon.signins.claude_login(&id).is_none(), "its copy goes with it");
}
