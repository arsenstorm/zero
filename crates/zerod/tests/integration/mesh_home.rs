//! This Mac's mesh node as zerod opens it at start (wiring phase 1): its keys and its folder's record in a vault item
//! of their own, its folder `mesh` in the home. A start opens the node, or makes a network of one; it never makes a new
//! network over a folder that doesn't open. Only fake secrets: a file vault in a temp home, never the Keychain.

use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use crate::common::temp_dir;
use zerod::mesh::config::Write;
use zerod::mesh::home::Mesh;
use zerod::vault::Vault;

const NOW: u64 = 1_800_000_000_000;

fn start(home: &Path) -> Value {
    Mesh::start(home, Vault::File(home.join("mesh.json"))).status()
}

fn opened(status: &Value) -> bool {
    status["network"].is_string() && status["error"].is_null()
}

#[test]
fn two_starts_give_one_identity_and_one_network() {
    let home = temp_dir("mesh-home-two");
    let first = start(&home);
    assert!(opened(&first), "{first}");
    assert_eq!(first["members"], serde_json::json!([first["identity"]["signing"]]), "a network of one: {first}");
    let second = start(&home);
    assert_eq!(second, first, "the same keys and network after a restart");
}

#[test]
fn a_tampered_folder_refuses_and_makes_no_new_network() {
    let home = temp_dir("mesh-home-tampered");
    let first = start(&home);
    let log = home.join("mesh").join("log");
    let mut bytes = std::fs::read(&log).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&log, &bytes).unwrap();
    let item = std::fs::read(home.join("mesh.json")).unwrap();
    let refused = start(&home);
    assert!(refused["network"].is_null() && refused["error"].is_string(), "{refused}");
    assert_eq!(refused["identity"], first["identity"], "its keys are still said");
    assert_eq!(std::fs::read(&log).unwrap(), bytes, "the folder left as it was");
    assert_eq!(std::fs::read(home.join("mesh.json")).unwrap(), item, "and the item");
}

#[test]
fn a_crash_after_the_keys_makes_the_network_on_the_next_start() {
    let home = temp_dir("mesh-home-crash");
    // The folder can't be made: the keys are kept, and no record.
    std::fs::write(home.join("mesh"), b"").unwrap();
    let failed = start(&home);
    assert!(failed["network"].is_null() && failed["identity"]["signing"].is_string(), "{failed}");
    std::fs::remove_file(home.join("mesh")).unwrap();
    // The log can't be written: the record is kept (it's written before the files), and no log.
    std::fs::create_dir_all(home.join("mesh").join("log.next")).unwrap();
    let cut = start(&home);
    assert!(cut["network"].is_null(), "{cut}");
    std::fs::remove_dir(home.join("mesh").join("log.next")).unwrap();
    let made = start(&home);
    assert!(opened(&made), "{made}");
    assert_eq!(made["identity"], failed["identity"], "with the keys kept first");
    assert_eq!(start(&home), made, "and opened after");
}

#[test]
fn a_record_with_no_folder_refuses() {
    let home = temp_dir("mesh-home-no-folder");
    start(&home);
    std::fs::remove_dir_all(home.join("mesh")).unwrap();
    let refused = start(&home);
    assert!(refused["network"].is_null() && refused["error"].is_string(), "{refused}");
    assert!(!home.join("mesh").join("log").exists(), "no new network");
}

#[test]
fn a_folder_with_no_keys_refuses() {
    let home = temp_dir("mesh-home-no-keys");
    start(&home);
    std::fs::remove_file(home.join("mesh.json")).unwrap();
    let log = std::fs::read(home.join("mesh").join("log")).unwrap();
    let refused = start(&home);
    assert!(refused["network"].is_null() && refused["error"].is_string(), "{refused}");
    assert!(!home.join("mesh.json").exists(), "no new keys over a folder");
    assert_eq!(std::fs::read(home.join("mesh").join("log")).unwrap(), log);
}

/// The switch (`mesh.node` in settings.json, on unless set): off, today's zerod.
#[test]
fn switched_off_it_opens_and_makes_nothing() {
    let home = temp_dir("mesh-home-off");
    std::fs::write(home.join("settings.json"), br#"{"mesh": {"node": false}}"#).unwrap();
    let off = start(&home);
    assert_eq!(off["on"], false, "{off}");
    assert!(!home.join("mesh").exists() && !home.join("mesh.json").exists());
}

#[test]
fn an_item_cut_short_refuses_and_is_left_as_it_was() {
    let home = temp_dir("mesh-home-short");
    std::fs::write(home.join("mesh.json"), [7; 10]).unwrap();
    let refused = start(&home);
    assert!(refused["identity"].is_null() && refused["error"].is_string(), "{refused}");
    assert_eq!(std::fs::read(home.join("mesh.json")).unwrap(), [7; 10]);
    assert!(!home.join("mesh").exists());
}

/// As a locked Keychain at login: no new keys, no new network.
#[test]
fn an_item_that_cant_be_read_refuses() {
    let home = temp_dir("mesh-home-unread");
    std::fs::create_dir(home.join("mesh.json")).unwrap();
    let refused = start(&home);
    assert!(refused["identity"].is_null() && refused["error"].is_string(), "{refused}");
    assert!(!home.join("mesh").exists());
}

/// A restart: the zerod before stops its node before the next one has the home, and writes nothing after, so the
/// folder stays the one the next one's record names. (Unstopped, its write would put back a file under the next one.)
#[test]
fn a_stopped_node_writes_nothing_so_the_next_still_opens() {
    let home = temp_dir("mesh-home-stopped");
    let vault = || Vault::File(home.join("mesh.json"));
    let before = Mesh::start(&home, vault());
    before.stop();
    let next = Mesh::start(&home, vault());
    next.node().unwrap().lock().unwrap().rotate("fake/T1", b"fake-secret").unwrap();
    let late = before.node().unwrap().lock().unwrap().write(Write::Set, "theme", b"late", NOW);
    assert!(late.is_err(), "a stopped node saved");
    assert!(opened(&start(&home)), "the folder is the next one's");
}

/// Zero Dev's zerod has no tunnel (the app never hands it the Mac's keys). Asked to (`mesh.devRelay`), it makes a
/// relay id of its own on Zero's hosted relay, once, so two Zero Devs can link; unasked, it makes none.
#[test]
fn a_dev_zerod_makes_its_own_relay_id_only_when_asked() {
    let home = temp_dir("mesh-home-dev-relay");
    let integrations = zerod::integrations::Integrations::open(&home, Arc::new(zerod::integrations::Commands::default()));
    zerod::mesh::links::dev_relay(&home, &integrations);
    assert!(integrations.tunnel.keys().is_none(), "unasked");
    std::fs::write(home.join("settings.json"), br#"{"mesh": {"devRelay": true}}"#).unwrap();
    zerod::mesh::links::dev_relay(&home, &integrations);
    let keys = integrations.tunnel.keys().expect("made");
    assert_eq!(keys.relay, zerod::mesh::links::HOSTED);
    assert!(keys.mac.starts_with("dev-") && keys.token.len() >= 32, "{}", keys.mac);
    zerod::mesh::links::dev_relay(&home, &integrations);
    assert_eq!(integrations.tunnel.keys().unwrap().mac, keys.mac, "made once");
    let reopened = zerod::integrations::Integrations::open(&home, Arc::new(zerod::integrations::Commands::default()));
    assert_eq!(reopened.tunnel.keys().unwrap().mac, keys.mac, "kept");
}
