//! Sign-ins shared between linked machines (tunnel.rs `peerSignIns`): a key or a Claude Code token kept on one is
//! kept on every Mac it's linked to, with its value, over their link alone. A rotating login (a Claude /login, a Codex
//! ChatGPT login) is kept whole on every machine once its lease runs (lease.rs, shared_lease.rs), but only the lease's
//! holder's folder has its refresh token; the others' folders get its access token alone, each new one as it comes.
//! Before a lease runs (a machine linked to none, an older zerod), the login stays where it was made.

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

/// `login` held on `mac` as Claude Code keeps it: in the folder's Keychain item on a Mac (whatever build), in its
/// `.credentials.json` elsewhere.
fn hold(mac: &Mac, values: &Values, id: &str, login: &Value) {
    let folder = mac.zerod.daemon.signins.folder(Provider::Claude, id).unwrap();
    if cfg!(target_os = "macos") {
        let service = zerod::signins::claude_keychain(Some(&folder));
        let item = json!({"claudeAiOauth": login}).to_string();
        values.lock().unwrap().insert(format!("{service}|{}", zerod::signins::claude_user()), item);
    } else {
        mac.zerod.daemon.signins.set_claude_login(id, login).unwrap();
    }
}

/// A Claude login as Claude Code keeps it, its access token `access`.
fn login(access: &str) -> Value {
    let hours = |h: i64| json!(zerod::now() * 1000 + h * 3_600_000);
    json!({"accessToken": access, "refreshToken": "rt-held", "expiresAt": hours(8), "refreshTokenExpiresAt": hours(24 * 28),
           "scopes": ["user:inference", "user:profile"], "subscriptionType": "max"})
}

/// B's lease's round (lease.rs), its witness `witness`: B claims the login it made, and shares it at once.
async fn lease_round(b: &Mac, witness: &crate::shared_lease::Fake) {
    b.zerod.daemon.signins.set_me(&b.device());
    if zerod::lease::step(&b.zerod.daemon.signins, &b.device(), witness, true).await {
        let _ = b.zerod.notices.send("signins");
    }
}

#[tokio::test]
async fn a_claude_login_held_on_b_reaches_a_whole_its_folder_with_the_access_token_alone_and_each_new_token_follows() {
    let ((a, _), (b, b_values)) = (machine("shared-4a").await, machine("shared-4b").await);
    pair(&a, &b);
    let witness = crate::shared_lease::Fake::default();
    let id = keep(&b, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
    // Near its end (Claude Code renews it in its last minutes): what makes a usage read worth reading it again for.
    let mut ending = login("at-1");
    ending["expiresAt"] = json!(zerod::now() * 1000 + 10 * 60_000);
    hold(&b, &b_values, &id, &ending);
    // B's lease: it holds the login it made, and gives it whole, zerod to zerod.
    lease_round(&b, &witness).await;
    assert!(b.zerod.daemon.signins.holds(&id));
    // Each Mac keeps a link out to the other, as paired Macs do: B's own carries its new tokens at once.
    let (_ab, _ba) = (plug(&a, &b), plug(&b, &a));

    let list = listed(&a, |l| has(l, &id)).await;
    assert_eq!(list["machines"][&id].as_array().map(Vec::len), Some(2), "here and on B");
    let copy = a.zerod.daemon.signins.claude_login(&id).expect("a copy in A's folder");
    assert_eq!(copy["accessToken"], "at-1");
    assert_eq!((copy["subscriptionType"].as_str(), copy["scopes"].as_array().map(Vec::len)), (Some("max"), Some(2)));
    assert!(copy.get("refreshToken").is_none() && copy.get("refreshTokenExpiresAt").is_none(), "A's folder can't refresh: {copy}");
    assert!(!list.to_string().contains("rt-held"), "never on the socket");
    // A keeps it whole, to take the lease when B is away, and gives it on (a new holder's tokens reach the rest).
    let given = a.zerod.daemon.signins.shared();
    assert_eq!(given["logins"][0]["login"]["refreshToken"], "rt-held", "kept whole on A");
    assert_eq!(given["logins"][0]["lease"]["holder"], b.device());
    assert!(!a.zerod.daemon.signins.holds(&id));
    let env = a.zerod.daemon.signins.environment(&a.zerod.daemon.signins.get(&id).unwrap()).unwrap();
    assert!(env.iter().any(|(name, _)| name == "CLAUDE_CONFIG_DIR"), "A's tasks run as it, in a folder of their own");

    // B's Claude Code renews it: its lease's round sees the next generation, and it reaches A at once.
    hold(&b, &b_values, &id, &login("at-2"));
    lease_round(&b, &witness).await;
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

/// A Codex ChatGPT login as Codex keeps it in its home's auth.json, its access token `access`.
fn codex_login(access: &str) -> Value {
    json!({"auth_mode": "chatgpt", "OPENAI_API_KEY": null, "last_refresh": "2026-12-06T10:00:00Z",
           "tokens": {"id_token": "id-1", "access_token": access, "refresh_token": "rt-codex-held", "account_id": "acct-1"}})
}

#[tokio::test]
async fn a_codex_login_held_on_b_reaches_a_whole_its_home_without_the_refresh_token_and_each_new_token_follows() {
    let ((a, _), (b, _)) = (machine("shared-5a").await, machine("shared-5b").await);
    pair(&a, &b);
    let witness = crate::shared_lease::Fake::default();
    let id = keep(&b, signin(Provider::Codex, Kind::CodexHome, "me@example.com", None), None);
    b.zerod.daemon.signins.set_codex_login(&id, &codex_login("cat-1")).unwrap();
    lease_round(&b, &witness).await;
    let (_ab, _ba) = (plug(&a, &b), plug(&b, &a));

    let list = listed(&a, |l| has(l, &id)).await;
    assert_eq!(list["machines"][&id].as_array().map(Vec::len), Some(2), "here and on B");
    let copy = a.zerod.daemon.signins.codex_login(&id).expect("a copy in A's Codex home");
    assert_eq!((copy["tokens"]["access_token"].as_str(), copy["tokens"]["account_id"].as_str()), (Some("cat-1"), Some("acct-1")));
    // Codex refuses an auth.json without the field, so it's there, empty: nothing to renew it with.
    assert_eq!(copy["tokens"]["refresh_token"], "", "A's home can't refresh: {copy}");
    assert!(a.zerod.daemon.signins.is_copy(&id));
    assert_eq!(a.zerod.daemon.signins.shared()["logins"][0]["codex"]["tokens"]["refresh_token"], "rt-codex-held", "kept whole on A");

    b.zerod.daemon.signins.set_codex_login(&id, &codex_login("cat-2")).unwrap();
    lease_round(&b, &witness).await;
    for _ in 0..500 {
        if a.zerod.daemon.signins.codex_login(&id).is_some_and(|l| l["tokens"]["access_token"] == "cat-2") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(a.zerod.daemon.signins.codex_login(&id).unwrap()["tokens"]["access_token"], "cat-2");

    b.zerod.daemon.signins.delete(&id).unwrap();
    let _ = b.zerod.notices.send("signins");
    listed(&a, |l| !has(l, &id)).await;
    assert!(a.zerod.daemon.signins.codex_login(&id).is_none(), "its copy goes with it");
}

/// What a linked Mac gives of one Claude login it holds, as `shared` says it.
fn given_login(id: &str, label: &str, access: &str, changed: i64) -> Value {
    json!({"logins": [{"signin": {"id": id, "cli": "claude", "kind": "claudeHome", "label": label},
                       "login": {"accessToken": access, "expiresAt": zerod::now() * 1000 + 3_600_000}, "changed": changed}],
           "has": [id]})
}

#[tokio::test]
async fn a_copy_takes_its_token_its_name_and_its_removal_from_its_holder_alone() {
    let (a, _) = machine("shared-6").await;
    let signins = &a.zerod.daemon.signins;
    assert!(signins.take_shared("holder-key", &given_login("held", "me@example.com", "at-1", 1)));
    assert_eq!(signins.copy_token("held"), Some(json!("at-1")));

    // Another linked Mac: neither its token, nor a name, nor a removal of the copy is taken.
    assert!(!signins.take_shared("other-key", &given_login("held", "someone else", "at-other", zerod::now_ms())));
    assert_eq!(signins.copy_token("held"), Some(json!("at-1")), "the holder's token stays");
    assert_eq!(signins.get("held").unwrap().label, "me@example.com");
    assert!(!signins.take_shared("other-key", &json!({"removed": ["held"]})));
    assert!(signins.get("held").is_some(), "only its holder removes a copy");

    // Under a lease, a later generation's tokens come from any linked Mac (a new holder's), its name still not.
    let mut leased = given_login("held", "someone else", "at-leased", zerod::now_ms());
    leased["logins"][0]["login"]["refreshToken"] = json!("rt-leased");
    leased["logins"][0]["generation"] = json!(3);
    leased["logins"][0]["lease"] = json!({"epoch": 2, "holder": "other-signing", "generation": 3, "renewed": 1});
    assert!(signins.take_shared("other-key", &leased));
    assert_eq!(signins.copy_token("held"), Some(json!("at-leased")));
    assert!(signins.claude_login("held").unwrap().get("refreshToken").is_none(), "its folder: the access token alone");
    assert_eq!(signins.get("held").unwrap().label, "me@example.com");

    // Its holder: all three.
    assert!(signins.take_shared("holder-key", &given_login("held", "Work", "at-2", 2)));
    assert_eq!(signins.get("held").unwrap().label, "Work");
    assert!(signins.take_shared("holder-key", &json!({"removed": ["held"]})));
    assert!(signins.get("held").is_none());
}

#[tokio::test]
async fn a_change_dated_ahead_of_this_machines_clock_is_refused() {
    let (a, values) = machine("shared-7").await;
    let signins = &a.zerod.daemon.signins;
    let key = |label: &str, value: &str, changed: i64| json!({"signins": [{"signin": {"id": "key-1", "cli": "claude", "kind": "apiKey", "label": label}, "value": value, "changed": changed}]});
    // A day ahead: never kept, so it can't win every later exchange.
    assert!(!signins.take_shared("mac", &key("Ahead", "sk-ahead", zerod::now_ms() + 86_400_000)));
    assert!(signins.get("key-1").is_none());
    assert!(signins.take_shared("mac", &key("Console key", "sk-1", zerod::now_ms())));
    // A second ahead of this clock is a clock's skew: taken.
    assert!(signins.take_shared("mac", &key("Renamed", "sk-1", zerod::now_ms() + 1000)));
    assert_eq!(signins.get("key-1").unwrap().label, "Renamed");
    assert!(!signins.take_shared("mac", &key("Ahead", "sk-2", zerod::now_ms() + 86_400_000)), "nor over one kept");
    assert_eq!(value(&values, "key-1").as_deref(), Some("sk-1"));
}

#[tokio::test]
async fn the_mac_that_gives_its_sign_ins_to_another_for_the_first_time_leaves_a_note_naming_it() {
    let ((a, _), (b, _)) = (machine("shared-8a").await, machine("shared-8b").await);
    pair(&a, &b);
    let key = keep(&b, signin(Provider::Claude, Kind::ApiKey, "Console key", None), Some("sk-noted"));
    let (_ab, _ba) = (plug(&a, &b), plug(&b, &a));
    listed(&a, |l| has(l, &key)).await;
    let name = b.zerod.integrations.devices.list().into_iter().find(|d| d.kind == zerod::devices::Kind::Mac).unwrap().name;
    let notes =
        |mac: &Mac| mac.zerod.inbox.asks().into_iter().filter(|ask| ask.security && ask.body.contains("now has")).collect::<Vec<_>>();
    for _ in 0..250 {
        if !notes(&b).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let noted = notes(&b);
    assert_eq!(noted.len(), 1, "once: {noted:?}");
    assert!(noted[0].body.contains(&name) && noted[0].body.contains("API keys"), "{}", noted[0].body);
    assert!(!noted[0].body.contains("sk-noted"));
    // Given again (a tick, a change): no second note.
    keep(&b, signin(Provider::Opencode, Kind::ApiKey, "Kimi", Some("OPENCODE_API_KEY")), Some("sk-2"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(notes(&b).len(), 1);
    assert!(notes(&a).is_empty(), "A gave nothing: no note");
}

/// The one item a build without the Keychain reads there (signins.rs `set_claude_items`): the Claude Code item of an
/// account folder of its own, to give that login. Never any other item, and never a write before a lease is taken or
/// lost here (lease.rs, shared_lease.rs), but a copy's login into the item its Claude Code made.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn only_the_claude_code_item_of_its_own_account_folders_is_read_and_never_written() {
    let (a, _) = machine("shared-9").await;
    let signins = &a.zerod.daemon.signins;
    let id = keep(&a, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
    let read: Arc<Mutex<Vec<String>>> = Arc::default();
    let reading = read.clone();
    let soon = zerod::now() * 1000 + 3_600_000;
    let mcp = json!({
        "linear|ab12": {"accessToken": "mcp-access", "refreshToken": "mcp-refresh", "expiresAt": soon, "serverName": "linear"},
        "amie|cd34": {"accessToken": "amie-access", "serverName": "amie"},
        "copied|ef56": {"accessToken": "copied-access", "expiresAt": soon},
    });
    let item = json!({"claudeAiOauth": login("at-held"), "mcpOAuth": mcp}).to_string();
    signins.set_claude_items(Arc::new(move |service, _| {
        reading.lock().unwrap().push(service.to_string());
        Ok(Some(item.clone()))
    }));
    let written: Arc<Mutex<Vec<String>>> = Arc::default();
    let writing = written.clone();
    signins.set_store(Arc::new(move |service, _, _| {
        writing.lock().unwrap().push(service.to_string());
        Ok(())
    }));

    let shared = read_in_the_background(signins).await;
    let folder = a.home.join("claude-homes").join(&id);
    let own = zerod::signins::claude_keychain(Some(&folder));
    assert!(!read.lock().unwrap().is_empty(), "its own folder's item is read");
    assert!(read.lock().unwrap().iter().all(|service| *service == own), "nothing but its own folder's: {:?}", read.lock().unwrap());
    assert!(written.lock().unwrap().is_empty(), "never a write: {:?}", written.lock().unwrap());
    let given = &shared["logins"][0]["login"];
    assert_eq!(given["accessToken"], "at-held");
    assert!(!given.to_string().contains("mcp-access"), "the login's own part: not its MCP servers' sign-ins");
    // Its MCP servers' sign-ins beside it: a refreshed one's access alone (its refresh token stays here), one with no
    // refresh token whole, and one that is a copy itself (an access token that runs out, nothing to renew it) not at all.
    assert_eq!(shared["mcp"]["linear|ab12"]["accessToken"], "mcp-access");
    assert_eq!(shared["mcp"]["linear|ab12"]["expiresAt"], soon);
    assert_eq!(shared["mcp"]["amie|cd34"]["accessToken"], "amie-access");
    assert!(shared["mcp"]["copied|ef56"].is_null());
    assert!(!shared.to_string().contains("mcp-refresh"), "a refresh token never leaves");
    // A copy's login goes in its item, where Claude Code reads it. Without the Keychain, the item is read first to see
    // whether its Claude Code made one, as it does (seen 2026-12-25), never into a file it no longer reads then.
    read.lock().unwrap().clear();
    assert!(signins.take_shared("holder", &given_login("copied", "you@example.com", "at-copy", 1)));
    let copy = zerod::signins::claude_keychain(Some(&a.home.join("claude-homes").join("copied")));
    if cfg!(feature = "standalone") {
        assert!(read.lock().unwrap().contains(&copy), "its item looked for: {:?}", read.lock().unwrap());
    }
    assert_eq!(*written.lock().unwrap(), [copy], "the copy's login written there, and nothing else");
}

#[tokio::test]
async fn a_signins_file_that_doesnt_read_is_never_saved_over() {
    let home = crate::common::temp_dir("shared-10");
    let file = home.join("signins.json");
    // A shape this build doesn't read (an older or newer one): what's in it stays, whatever is saved.
    std::fs::write(&file, br#"{"signins": "not a list"}"#).unwrap();
    let signins = zerod::signins::SignIns::open(&home);
    assert!(signins.save(signin(Provider::Claude, Kind::Token, "CI token", None)).is_err(), "nothing saved over it");
    assert_eq!(std::fs::read(&file).unwrap(), br#"{"signins": "not a list"}"#);
}

#[tokio::test]
async fn copies_from_a_mac_no_longer_linked_go_without_a_trace_so_it_gives_them_again() {
    let (a, _) = machine("shared-11").await;
    let signins = &a.zerod.daemon.signins;
    assert!(signins.take_shared("old-key", &given_login("held", "me@example.com", "at-1", 1)));
    // Linked again, with a new key: copies of a key no longer linked go, and nothing remembers they were here.
    signins.drop_copies_not_of(&["new-key".to_string()]);
    assert!(signins.get("held").is_none());
    assert!(signins.take_shared("new-key", &given_login("held", "me@example.com", "at-2", 2)), "taken again");
    assert_eq!(signins.copy_token("held"), Some(json!("at-2")));
    signins.drop_copies_not_of(&["new-key".to_string()]);
    assert!(signins.get("held").is_some(), "its holder is still linked");
}

#[tokio::test]
async fn a_held_codex_login_near_its_end_has_its_cli_read_now_which_renews_it() {
    // A SignIns of its own: no usage reader of a zerod's takes the wake-up first.
    let home = crate::common::temp_dir("shared-12");
    let signins = zerod::signins::SignIns::open(&home);
    let own = home.join("dot-codex");
    std::fs::create_dir_all(&own).unwrap();
    signins.set_codex_dir(own);
    let id = signins.save(signin(Provider::Codex, Kind::CodexHome, "me@example.com", None)).unwrap().id;
    let jwt = |exp: i64| {
        let part = |v: Value| zerod::images::base64(v.to_string().as_bytes()).replace('+', "-").replace('/', "_").replace('=', "");
        format!("{}.{}.sig", part(json!({"alg": "none"})), part(json!({"exp": exp})))
    };
    let mut login = codex_login("");
    login["tokens"]["access_token"] = json!(jwt(zerod::now() + 5 * 86_400));
    signins.set_codex_login(&id, &login).unwrap();
    signins.shared();
    let quiet = tokio::time::timeout(Duration::from_millis(200), signins.read_now.notified()).await;
    assert!(quiet.is_err(), "five days left: nothing to do");
    login["tokens"]["access_token"] = json!(jwt(zerod::now() + 86_400));
    signins.set_codex_login(&id, &login).unwrap();
    signins.shared();
    tokio::time::timeout(Duration::from_secs(1), signins.read_now.notified()).await.expect("a day left: its usage read now, by its CLI");
}

/// The default reader (`vault::claude_item`, Security.framework in zerod's own process): the name Claude Code gives
/// an account folder's item alone, any other name refused before the Keychain is asked.
#[tokio::test]
async fn the_default_reader_reads_only_the_name_claude_code_gives_an_account_folders_item() {
    let named = zerod::signins::claude_keychain(Some(std::path::Path::new("/x/claude-homes/ab12cd")));
    assert!(zerod::vault::claude_folder_item(&named), "{named}");
    let user = zerod::signins::claude_user();
    for other in [
        "Zero integrations",
        "Claude Code-credentials",
        "Claude Code-credentials-zzzzzzzz",
        "Claude Code-credentials-0123456789",
        "Zero sign-ins",
    ] {
        assert!(!zerod::vault::claude_folder_item(other), "{other}");
        assert_eq!(zerod::vault::claude_item(other, &user), Ok(None), "{other}");
    }
    // Through SignIns as zerod opens it (no reader of a test's): an account folder of its own with no item reads none,
    // and nothing is asked of the user (no item, no prompt).
    let home = crate::common::temp_dir("shared-13");
    let signins = zerod::signins::SignIns::open(&home);
    let dot = home.join("dot-claude");
    std::fs::create_dir_all(&dot).unwrap();
    signins.set_claude_dir(dot);
    let id = signins.save(signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None)).unwrap().id;
    signins.folder(Provider::Claude, &id).unwrap();
    assert!(signins.claude_login(&id).is_none());
    assert!(signins.shared()["logins"].as_array().is_none_or(Vec::is_empty));
}

/// What `signins` gives once its Claude items' reads, in the background, are in: for up to ten seconds.
#[cfg(target_os = "macos")]
async fn read_in_the_background(signins: &zerod::signins::SignIns) -> Value {
    for _ in 0..500 {
        let shared = signins.shared();
        if shared["logins"].as_array().is_some_and(|l| !l.is_empty()) {
            return shared;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never read")
}

/// The Keychain's question can wait on the user for minutes: nothing that gives the sign-ins (a link's round, a
/// pairing, the page) waits with it. It's read on a thread of its own, the last value read given meanwhile, and once
/// it's in the links are told to give it at once.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn reading_a_claude_login_from_the_keychain_never_holds_up_whoever_gives_it() {
    let (a, _) = machine("shared-14").await;
    let signins = &a.zerod.daemon.signins;
    keep(&a, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
    let (answer, asked) = std::sync::mpsc::channel::<()>();
    let asked = Mutex::new(asked);
    let item = json!({"claudeAiOauth": login("at-held")}).to_string();
    signins.set_claude_items(Arc::new(move |_, _| {
        // The user, deciding.
        let _ = asked.lock().unwrap().recv_timeout(Duration::from_secs(10));
        Ok(Some(item.clone()))
    }));
    let mut told = signins.wanted();
    let started = std::time::Instant::now();
    let shared = signins.shared();
    assert!(started.elapsed() < Duration::from_millis(500), "not held: {:?}", started.elapsed());
    assert!(shared["logins"].as_array().is_none_or(Vec::is_empty), "nothing read yet");
    // What it shares is said by the accounts it has, read or not: the pairing's words don't wait on the Keychain.
    assert!(signins.shares().contains(&"Claude logins"), "said before it's read: {:?}", signins.shares());
    answer.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), told.changed()).await.expect("the links told once it's in").unwrap();
    assert_eq!(signins.shared()["logins"][0]["login"]["accessToken"], "at-held");
}

/// Deny in macOS's question: not asked again on every round, only once zerod starts again or the user asks for it
/// (`readClaudeLogins`, the page's).
#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_claude_login_the_user_wouldnt_let_zerod_read_is_asked_again_only_when_they_say() {
    let (a, _) = machine("shared-15").await;
    let signins = &a.zerod.daemon.signins;
    keep(&a, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counting = asked.clone();
    signins.set_claude_items(Arc::new(move |_, _| {
        counting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err(zerod::signins::Unread::Denied)
    }));
    for _ in 0..20 {
        signins.shared();
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "asked once");
    call(&a.socket, json!({"op": "readClaudeLogins"})).await.unwrap();
    for _ in 0..250 {
        if asked.load(std::sync::atomic::Ordering::SeqCst) == 2 {
            break;
        }
        signins.shared();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2, "asked again when the user said");
    // Once a minute at most: a second ask within it is answered so, and asks nothing.
    let again = call(&a.socket, json!({"op": "readClaudeLogins"})).await.unwrap_err();
    assert!(again.contains("a moment ago"), "{again}");
    // The page shows its button only where there's a Keychain to ask.
    assert_eq!(call(&a.socket, json!({"op": "signIns"})).await.unwrap()["keychain"], true);
}

/// Not a Deny (the Keychain locked, no one at the screen to ask, as over ssh): tried again later, not refused.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_keychain_that_couldnt_ask_now_is_tried_again_later_not_taken_for_a_deny() {
    let (a, _) = machine("shared-16").await;
    let signins = &a.zerod.daemon.signins;
    keep(&a, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counting = asked.clone();
    signins.set_claude_items(Arc::new(move |_, _| {
        counting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err(zerod::signins::Unread::NotNow)
    }));
    for _ in 0..10 {
        signins.shared();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "not every round: once a minute at most");
    // Its usage read (which renews it) reads it again: it was never refused.
    let id = signins.list()[0].id.clone();
    signins.read_again(&id);
    for _ in 0..250 {
        if asked.load(std::sync::atomic::Ordering::SeqCst) == 2 {
            break;
        }
        // A link's round: what reads it.
        signins.shared();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2);
}

/// A Mac linked to none: its Claude logins are never read from the Keychain, whatever reads their usage (its start,
/// every 15 minutes, the Accounts page): macOS asks nothing of a user who has nothing to share them with.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn with_no_linked_mac_a_usage_read_never_reads_a_claude_login_from_the_keychain() {
    let (a, _) = machine("shared-18").await;
    let signins = &a.zerod.daemon.signins;
    let id = keep(&a, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counting = asked.clone();
    signins.set_claude_items(Arc::new(move |_, _| {
        counting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(None)
    }));
    for _ in 0..5 {
        signins.read_again(&id);
        signins.shares();
        signins.keychain_note_due();
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0, "never asked");
}

/// An agent asks nothing of the Keychain: `readClaudeLogins` is the user's, refused on the agents' socket.
#[tokio::test]
async fn read_claude_logins_is_refused_on_the_agents_socket() {
    let home = crate::common::temp_dir("shared-17");
    let mut agents = crate::tunnel::zerod_in(&home);
    agents.peers = Arc::new(|_| false);
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(agents, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let refused = call(&socket, json!({"op": "readClaudeLogins"})).await.unwrap_err();
    assert!(refused.contains("only Zero.app"), "{refused}");
}

/// The MCP servers' sign-ins go over a link once, and again only when they change: a link through the relay doesn't
/// carry them every half minute. Both ways: the Mac that dials, and the one that answers.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn mcp_sign_ins_cross_a_link_only_when_they_change() {
    let ((a, a_values), (b, b_values)) = (machine("shared-mcp-once-a").await, machine("shared-mcp-once-b").await);
    pair(&a, &b);
    let big = "x".repeat(40_000);
    for (mac, values) in [(&a, &a_values), (&b, &b_values)] {
        let id = keep(mac, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
        let folder = mac.zerod.daemon.signins.folder(Provider::Claude, &id).unwrap();
        let service = zerod::signins::claude_keychain(Some(&folder));
        let item = json!({"claudeAiOauth": login("at-held"), "mcpOAuth": {"amie|cd34": {"accessToken": big}}});
        values.lock().unwrap().insert(format!("{service}|{}", zerod::signins::claude_user()), item.to_string());
        read_in_the_background(&mac.zerod.daemon.signins).await;
    }
    let (_plug, from_b, from_a) = crate::federation::counted_both(&a, &b, "relay");
    let both = || (from_a.load(std::sync::atomic::Ordering::SeqCst), from_b.load(std::sync::atomic::Ordering::SeqCst));
    for _ in 0..500 {
        if both().0 > 40_000 && both().1 > 40_000 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let first = both();
    assert!(first.0 > 40_000 && first.1 > 40_000, "each gave its own once: {first:?}");
    for _ in 0..5 {
        a.zerod.daemon.signins.want_fresh();
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let after = both();
    assert!(after.0 - first.0 < 40_000 && after.1 - first.1 < 40_000, "given again unchanged: {first:?} then {after:?}");
}

/// An MCP server's sign-in Claude Code renews in a held folder's item, ending before its login does: a usage read
/// reads the item again, so the linked Macs' copies follow.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn an_mcp_sign_in_ending_soon_has_its_held_item_read_again() {
    let (a, _) = machine("shared-mcp-read").await;
    let signins = &a.zerod.daemon.signins;
    let id = keep(&a, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counting = asked.clone();
    let soon = zerod::now() * 1000 + 5 * 60_000;
    let item = json!({
        "claudeAiOauth": login("at-held"),
        "mcpOAuth": {"betterstack|aa11": {"accessToken": "bs-access", "refreshToken": "bs-refresh", "expiresAt": soon}},
    })
    .to_string();
    signins.set_claude_items(Arc::new(move |_, _| {
        counting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Some(item.clone()))
    }));
    read_in_the_background(signins).await;
    signins.read_again(&id);
    for _ in 0..250 {
        if asked.load(std::sync::atomic::Ordering::SeqCst) == 2 {
            break;
        }
        signins.shared();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2, "the login has hours left, its MCP sign-in minutes");
}

/// A new /login in a held folder: its item is read again at the next link round, not only in its last 15 minutes.
/// Seen 2027-01-02: a Mac without the Keychain looked for the Claude Code item of a copy whose Claude Code never ran
/// there several times a second, a log line each time. A missing item is looked for again a minute on at most, or once
/// Claude Code starts there (which alone makes one).
#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_copys_missing_claude_code_item_is_looked_for_once_a_minute_at_most() {
    let (a, _) = machine("shared-missing-item").await;
    let signins = &a.zerod.daemon.signins;
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counting = asked.clone();
    signins.set_claude_items(Arc::new(move |_, _| {
        counting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(None)
    }));
    for n in 0..5 {
        signins.take_shared("holder", &given_login("copied", "you@example.com", &format!("at-{n}"), 1));
    }
    assert!(asked.load(std::sync::atomic::Ordering::SeqCst) <= 1, "looked for {} times", asked.load(std::sync::atomic::Ordering::SeqCst));
    if cfg!(feature = "standalone") {
        let before = asked.load(std::sync::atomic::Ordering::SeqCst);
        signins.environment(&signins.get("copied").unwrap()).unwrap();
        signins.take_shared("holder", &given_login("copied", "you@example.com", "at-started", 1));
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), before + 1, "looked for once Claude Code starts there");
    }
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_new_login_in_a_held_folder_is_read_at_the_next_round() {
    let (a, _) = machine("shared-19").await;
    let signins = &a.zerod.daemon.signins;
    let id = keep(&a, signin(Provider::Claude, Kind::ClaudeHome, "me@example.com", None), None);
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counting = asked.clone();
    let item = json!({"claudeAiOauth": login("at-held")}).to_string();
    signins.set_claude_items(Arc::new(move |_, _| {
        counting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Some(item.clone()))
    }));
    read_in_the_background(signins).await;
    let mut told = signins.wanted();
    signins.read_again(&id);
    signins.shared();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "hours left: a usage read doesn't read it again");
    signins.login_changed(&id);
    told.changed().await.unwrap();
    for _ in 0..250 {
        if asked.load(std::sync::atomic::Ordering::SeqCst) == 2 {
            break;
        }
        signins.shared();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2, "signed in anew: read at the next round");
}

/// A Claude login is read with `security find-generic-password -w`, the tool Claude Code writes it with and that its
/// item trusts: what that prints, by its exit status.
#[test]
fn a_claude_login_is_read_as_security_prints_it() {
    // Read through /usr/bin/security, as Claude Code writes it: macOS asks nothing (the user, 2026-12-07, on the
    // Keychain's question: "please use security to prevent this prompt").
    use zerod::signins::Unread;
    use zerod::vault::security_answer as answer;
    assert_eq!(answer(Some(0), b"{\"claudeAiOauth\":{}}\n"), Ok(Some("{\"claudeAiOauth\":{}}".to_string())), "its line, as printed");
    assert_eq!(answer(Some(44), b""), Ok(None), "no such item");
    assert_eq!(answer(Some(128), b""), Err(Unread::Denied), "the user said no");
    assert_eq!(answer(Some(51), b""), Err(Unread::NotNow), "anything else: not now");
    assert_eq!(answer(None, b""), Err(Unread::NotNow), "it didn't run or was killed");
    assert_eq!(answer(Some(0), &[0xff, 0xfe]), Ok(None), "not text: nothing");
}

#[tokio::test]
async fn an_older_answer_never_makes_a_sign_in_taken_from_a_mac_new_to_it() {
    let ((a, _), (b, _)) = (machine("shared-race-a").await, machine("shared-race-b").await);
    keep(&b, signin(Provider::Claude, Kind::ApiKey, "Console key", None), Some("sk-race"));
    let mut given = b.zerod.daemon.signins.shared();
    assert!(a.zerod.daemon.signins.take_shared("mac-b", &given));
    // An answer B gave before, come late over the other link: B had nothing then.
    (given["has"], given["signins"]) = (json!([]), json!([]));
    a.zerod.daemon.signins.take_shared("mac-b", &given);
    assert!(a.zerod.daemon.signins.shares_for(Some("mac-b")).is_empty(), "B's own key told B as new");
}

/// A Claude folder's `.credentials.json` on this machine.
#[cfg(feature = "standalone")]
fn credentials(mac: &Mac, id: &str) -> Value {
    serde_json::from_slice(&std::fs::read(mac.home.join("claude-homes").join(id).join(".credentials.json")).unwrap_or_default())
        .unwrap_or_default()
}

/// Where Claude Code reads a folder's sign-ins from a file (a copied login's folder on a Mac without Zero's Keychain,
/// every folder on Linux): the MCP servers' sign-ins another machine gave go there, never over the folder's own.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn a_copied_folder_gets_the_holders_mcp_sign_ins_but_never_over_its_own() {
    let (a, _) = machine("shared-mcp").await;
    let signins = &a.zerod.daemon.signins;
    // No Claude Code runs in the folder (one that does writes the file itself, and gets them at its next start).
    signins.set_in_use(Arc::new(|_: &std::path::Path| false));
    assert!(signins.take_shared("holder-key", &given_login("held", "me@example.com", "at-1", 1)));
    // One the folder's Claude Code signed in to itself.
    let file = a.home.join("claude-homes/held/.credentials.json");
    let mut item = credentials(&a, "held");
    let ours = json!({"accessToken": "own-access", "refreshToken": "own-refresh", "expiresAt": 1});
    item["mcpOAuth"] = json!({"linear|ab12": ours});
    std::fs::write(&file, item.to_string()).unwrap();
    let later = zerod::now() * 1000 + 3_600_000;
    let mut given = given_login("held", "me@example.com", "at-1", 1);
    given["mcp"] = json!({
        "betterstack|aa11": {"accessToken": "bs-access", "expiresAt": later},
        "amie|cd34": {"accessToken": "amie-access"},
        "linear|ab12": {"accessToken": "their-access", "expiresAt": later},
    });
    assert!(signins.take_shared("holder-key", &given));
    let mcp = &credentials(&a, "held")["mcpOAuth"];
    assert_eq!(mcp["betterstack|aa11"]["accessToken"], "bs-access");
    assert_eq!(mcp["amie|cd34"]["accessToken"], "amie-access");
    assert_eq!(mcp["linear|ab12"], ours, "the folder's own sign-in is never written over");
    // A new token for the login itself keeps them.
    let mut renewed = given.clone();
    renewed["logins"][0]["login"]["accessToken"] = json!("at-2");
    signins.take_shared("holder-key", &renewed);
    let item = credentials(&a, "held");
    assert_eq!(item["claudeAiOauth"]["accessToken"], "at-2");
    assert_eq!(item["mcpOAuth"]["amie|cd34"]["accessToken"], "amie-access");
    // One the holder no longer gives goes; the folder's own stays.
    renewed["mcp"] = json!({"betterstack|aa11": {"accessToken": "bs-access", "expiresAt": later}});
    signins.take_shared("holder-key", &renewed);
    let mcp = &credentials(&a, "held")["mcpOAuth"];
    assert!(mcp["amie|cd34"].is_null(), "{mcp}");
    assert_eq!(mcp["betterstack|aa11"]["accessToken"], "bs-access");
    assert_eq!(mcp["linear|ab12"], ours);
    // A refresh token a Mac gives (an older or wrong zerod) is never taken: the copy would pass for the folder's own.
    renewed["mcp"] =
        json!({"paper|ee55": {"accessToken": "p-access", "refreshToken": "p-refresh", "clientSecret": "p-secret", "expiresAt": later}});
    signins.take_shared("holder-key", &renewed);
    let paper = &credentials(&a, "held")["mcpOAuth"]["paper|ee55"];
    assert_eq!(paper["accessToken"], "p-access");
    assert!(paper["refreshToken"].is_null() && paper["clientSecret"].is_null(), "{paper}");
    // Given while Claude Code ran in the folder: written at its next task's start, but for the servers Zero gives
    // that task itself.
    signins.set_in_use(Arc::new(|_: &std::path::Path| true));
    renewed["mcp"] = json!({
        "paper|ee55": {"accessToken": "p-access-2", "expiresAt": later + 1},
        "agentmail|ff66": {"accessToken": "mail-access"},
    });
    signins.take_shared("holder-key", &renewed);
    assert!(credentials(&a, "held")["mcpOAuth"]["agentmail|ff66"].is_null(), "not while in use");
    let held = signins.list().into_iter().find(|s| s.id == "held").unwrap();
    signins.task_environment(&held, &["paper"]).unwrap();
    let mcp = &credentials(&a, "held")["mcpOAuth"];
    assert_eq!(mcp["agentmail|ff66"]["accessToken"], "mail-access");
    assert_eq!(mcp["paper|ee55"]["accessToken"], "p-access", "Zero gives the task its own paper");
}

/// `mac`'s sign-in values kept only once the test lets them (macOS's security tool waiting on a Keychain prompt):
/// whether one waits now, and the gate, dropped to let every one through.
fn slow_keychain(mac: &Mac) -> (Arc<std::sync::atomic::AtomicBool>, std::sync::mpsc::Sender<()>) {
    let (gate, held) = std::sync::mpsc::channel::<()>();
    let (waiting, held) = (Arc::new(std::sync::atomic::AtomicBool::new(false)), Mutex::new(held));
    let told = waiting.clone();
    mac.zerod.daemon.signins.set_store(Arc::new(move |_, _, _| {
        told.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = held.lock().unwrap().recv();
        Ok(())
    }));
    (waiting, gate)
}

/// `request` asked on `asker`'s socket for its linked Mac's task `id`: answered within 5 s, as it would be with nothing
/// else on the link.
async fn answered_beside(asker: &Mac, id: &str, waiting: &std::sync::atomic::AtomicBool) {
    let ready = async {
        loop {
            let list = call(&asker.socket, json!({"op": "list", "macs": true})).await.unwrap();
            if list.as_array().unwrap().iter().any(|s| s["id"] == id) && waiting.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await
        }
    };
    tokio::time::timeout(Duration::from_secs(15), ready).await.expect("listed there, and a sign-in's value waits on the Keychain");
    let asked = call(&asker.socket, json!({"op": "result", "session": id}));
    let answer = tokio::time::timeout(Duration::from_secs(5), asked).await.expect("answered while a sign-in waits on the Keychain");
    answer.unwrap();
}

/// A linked Mac's sign-ins given over its link while this Mac's Keychain keeps them waiting (a prompt no one answers):
/// the other Mac's requests on that link are answered meanwhile (`zero send`, a task opened), never "didn't answer".
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sign_ins_waiting_on_the_keychain_hold_up_no_request_from_the_mac_that_gave_them() {
    let ((a, _), (b, _)) = (machine("shared-slow-1a").await, machine("shared-slow-1b").await);
    pair(&a, &b);
    let task = a.task().await;
    let (waiting, gate) = slow_keychain(&a);
    // B's link out to A: B's sign-ins go to A on it, and B's requests for A's tasks.
    let _plug = plug(&b, &a);
    keep(&b, signin(Provider::Claude, Kind::Token, "CI token", None), Some("oat-slow"));
    answered_beside(&b, &format!("{task}@{}", a.short()), &waiting).await;
    drop(gate);
}

/// The same for the Mac that dialed: the other's sign-ins, its answer, kept while its Keychain waits hold up no answer
/// or event on its link out.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sign_ins_waiting_on_the_keychain_hold_up_no_answer_on_the_link_out() {
    let ((a, _), (b, _)) = (machine("shared-slow-2a").await, machine("shared-slow-2b").await);
    pair(&a, &b);
    let task = b.task().await;
    keep(&b, signin(Provider::Claude, Kind::Token, "CI token", None), Some("oat-slow"));
    let (waiting, gate) = slow_keychain(&a);
    // A's link out to B: B answers A's sign-ins with its own, which A keeps.
    let _plug = plug(&a, &b);
    answered_beside(&a, &format!("{task}@{}", b.short()), &waiting).await;
    drop(gate);
}
