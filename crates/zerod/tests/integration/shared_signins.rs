//! Sign-ins shared between linked machines (tunnel.rs `peerSignIns`): a key or a Claude Code token kept on one is
//! kept on every Mac it's linked to, with its value, over their link alone. A login its CLI refreshes stays where it
//! was made (build-dev/mesh/signins-shared.md).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use zerod::model::Provider;
use zerod::signins::{Kind, SignIn};

use crate::federation::{Mac, mac, pair, plug};
use crate::tunnel::call;

type Values = Arc<Mutex<HashMap<String, String>>>;

/// A Mac whose sign-ins' values are kept in memory, never the Keychain.
async fn machine(name: &str) -> (Mac, Values) {
    let mac = mac(name).await;
    let values: Values = Arc::default();
    let (read, write) = (values.clone(), values.clone());
    mac.zerod.daemon.signins.set_secrets(Arc::new(move |_, id| read.lock().unwrap().get(id).cloned()));
    mac.zerod.daemon.signins.set_store(Arc::new(move |_, id, value| {
        let mut values = write.lock().unwrap();
        match value {
            Some(value) => values.insert(id.into(), value.into()),
            None => values.remove(id),
        };
        Ok(())
    }));
    (mac, values)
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
    assert_eq!(a_values.lock().unwrap().get(&key).map(String::as_str), Some("sk-shared"));
    assert_eq!(a_values.lock().unwrap().get(&token).map(String::as_str), Some("oat-shared"));
    let copied = list["signins"].as_array().unwrap().iter().find(|s| s["id"] == key).unwrap();
    assert_eq!((copied["label"].as_str(), copied["variable"].as_str()), (Some("Kimi"), Some("OPENCODE_API_KEY")));
    assert!(!has(&list, &login), "a login its CLI refreshes stays on the machine it was made on");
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
    assert!(!b_values.lock().unwrap().contains_key(&key), "its value goes with it");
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
