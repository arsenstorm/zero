//! The direct path (tunnel.rs `listen`, `dial`) in the user's own zerod, the standalone's too: what it admits is what
//! the relay admits, linked Macs say their addresses as they change (peerHello), and two zerods dial each other
//! straight, the relay kept as the fallback. Run in both builds; Zero Dev (`dev`) has no direct path.

use std::time::Duration;

use crate::common::temp_dir;
use crate::tunnel::{Phone, call, connect_from, direct_over, host, phone, relay, until};
use serde_json::{Value, json};
use zerod::devices::{Device, Kind, Level};
use zerod::images::base64;
use zerod::noise::Key;

/// Whether a link was served: one refused is closed after its handshake (a forgotten line at most before that).
async fn served(link: Option<Phone>) -> bool {
    let Some(mut link) = link else { return false };
    !matches!(link.call(json!({"op": "list"})).await, Err(error) if error == "closed")
}

fn save(zerod: &zerod::server::Zerod, key: &str, kind: Kind, mac: Option<&str>, relay: Option<&str>, addresses: Vec<String>) {
    let device = Device {
        key: key.into(),
        name: format!("{kind:?}"),
        kind,
        level: Level::Work,
        added_at: 0,
        relay: relay.map(String::from),
        mac: mac.map(String::from),
        push: None,
        addresses,
        trusted: false,
        theirs: None,
        by_key: false,
        read_key: false,
        terminal: None,
        ssh: None,
        note: None,
    };
    zerod.integrations.save_device(device).unwrap();
}

/// The user's own zerod, the standalone's too, dials a linked Mac on the user's own networks first; never elsewhere,
/// nor this machine's other processes.
#[test]
fn the_users_own_zerod_dials_its_networks_straight() {
    for address in ["192.168.1.5", "10.0.0.2", "100.64.0.1", "fe80::1", "fd7a:115c:a1e0::5"] {
        assert!(zerod::tunnel::direct(address.parse().unwrap()), "{address}");
    }
    for address in ["127.0.0.1", "::1", "8.8.8.8", "100.200.0.1"] {
        assert!(!zerod::tunnel::direct(address.parse().unwrap()), "{address}");
    }
}

/// A linked Mac's addresses are dialled on the direct path's port alone, on the user's own networks: a Mac never
/// picks a port to probe, nor this machine.
#[tokio::test]
async fn only_the_direct_paths_port_is_dialled() {
    let (zerod, _) = crate::tunnel::direct_only("direct-dials");
    let dials = |address: &str| zerod.integrations.tunnel.dials(address.parse().unwrap());
    assert!(dials("192.168.1.5:47120") && dials("[fd7a:115c:a1e0::5]:47120"));
    for refused in ["192.168.1.5:22", "100.64.0.1:8080", "127.0.0.1:47120", "8.8.8.8:47120"] {
        assert!(!dials(refused), "{refused}");
    }
}

/// Each kind of device, through the relay and straight here: let in or refused the same either way. Browsers by
/// their pairing, Macs by their keys; the standalone serves no phone either way.
#[tokio::test]
async fn the_direct_path_admits_what_the_relay_admits() {
    let (dir, relay) = (temp_dir("direct-admits"), relay().await);
    let (socket, zerod, mac) = host(&dir, &relay, "direct-admits").await;
    // Straight here as `listen` lets one in, each from an address of its own: the links served stay open, and one
    // address has PER_ADDRESS at most.
    let mut addresses = 0..;
    let mut from = || connect_from(&zerod, &format!("10.9.0.{}", addresses.next().unwrap()));
    let theirs = mac.public();
    let browser_code = || crate::remote::browser_code(&socket);
    let phone_code = || async {
        let offered = call(&socket, json!({"op": "pairCode", "args": {"level": "work", "kind": "phone"}})).await.unwrap();
        zerod::tunnel::Invite::parse(offered["link"].as_str().unwrap()).unwrap().code
    };
    let (known_mac, known_phone, paired_browser) = (Key::random(), Key::random(), Key::random());
    save(&zerod, &base64(&known_mac.public()), Kind::Mac, Some("m-known"), None, vec![]);
    save(&zerod, &base64(&known_phone.public()), Kind::Phone, None, None, vec![]);
    let mut first =
        phone(&relay, "direct-admits", theirs, &paired_browser, crate::remote::hello(Some(&browser_code().await.code))).await.unwrap();
    first.call(json!({"op": "list"})).await.expect("a browser pairs by its code");
    let standalone = zerod::own::STANDALONE;
    // Each row: who connects, saying what, and whether it's served.
    let rows: Vec<(&str, Key, Value, bool)> = vec![
        ("a paired browser", paired_browser.clone(), crate::remote::hello(None), true),
        ("an unknown browser", Key::random(), crate::remote::hello(None), false),
        ("a known Mac", known_mac.clone(), json!({"name": "Mac mini", "kind": "mac"}), true),
        ("an unknown Mac", Key::random(), json!({"name": "Mac mini", "kind": "mac"}), false),
        ("a saved phone", known_phone.clone(), json!({"name": "Phone"}), !standalone),
    ];
    for (who, key, hello, admitted) in rows {
        let relayed = served(phone(&relay, "direct-admits", theirs, &key, hello.clone()).await).await;
        let straight = served(direct_over(from(), theirs, &key, hello).await).await;
        assert_eq!((relayed, straight), (admitted, admitted), "{who}: through the relay, then direct");
    }
    // Codes are spent once: one each way.
    for way in ["relay", "direct"] {
        let (browser, phone_key) = (Key::random(), Key::random());
        let browser_hello = crate::remote::hello(Some(&browser_code().await.code));
        let phone_hello = json!({"name": "Phone", "code": phone_code().await});
        let (by_code, phone_by_code) = match way {
            "relay" => (
                served(phone(&relay, "direct-admits", theirs, &browser, browser_hello).await).await,
                served(phone(&relay, "direct-admits", theirs, &phone_key, phone_hello).await).await,
            ),
            _ => (
                served(direct_over(from(), theirs, &browser, browser_hello).await).await,
                served(direct_over(from(), theirs, &phone_key, phone_hello).await).await,
            ),
        };
        // Straight here, a pair code pairs a Mac alone in the standalone: a page can't reach the port.
        assert_eq!(by_code, way == "relay" || !standalone, "a browser by a browser's code, {way}");
        assert_eq!(phone_by_code, !standalone, "a phone by a phone's code, {way}");
    }
}

/// A loopback port nothing listens on.
async fn closed_port() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().to_string()
}

async fn linked_by(socket: &std::path::Path, key: &Key, via: &str) -> Value {
    let key = base64(&key.public());
    until(socket, |s| s["links"][&key] == via).await
}

/// Two zerods linked through the relay say their direct addresses to each other (peerHello), and each then dials the
/// other straight.
#[tokio::test]
async fn two_linked_zerods_learn_each_others_addresses_and_dial_straight() {
    let relay = relay().await;
    let (a_dir, b_dir) = (temp_dir("direct-a"), temp_dir("direct-b"));
    let (a, a_zerod, a_key) = host(&a_dir, &relay, "direct-a").await;
    let (b, b_zerod, b_key) = host(&b_dir, &relay, "direct-b").await;
    let a_address = zerod::tunnel::listen(a_zerod.clone(), "127.0.0.1:0").await.unwrap();
    let b_address = zerod::tunnel::listen(b_zerod.clone(), "127.0.0.1:0").await.unwrap();
    // Paired before either listened, as the Macs paired over the relay were: no addresses kept.
    save(&a_zerod, &base64(&b_key.public()), Kind::Mac, Some("direct-b"), Some(&relay.url), vec![]);
    save(&b_zerod, &base64(&a_key.public()), Kind::Mac, Some("direct-a"), Some(&relay.url), vec![]);
    linked_by(&a, &b_key, "direct").await;
    linked_by(&b, &a_key, "direct").await;
    let kept = |zerod: &zerod::server::Zerod, key: &Key| {
        zerod.integrations.devices.list().into_iter().find(|d| d.key == base64(&key.public())).unwrap().addresses
    };
    assert_eq!(kept(&a_zerod, &b_key), vec![b_address.to_string()]);
    assert_eq!(kept(&b_zerod, &a_key), vec![a_address.to_string()]);
}

/// A Mac whose port is closed is linked through the relay, and stays so: no redial loop.
#[tokio::test]
async fn a_closed_port_falls_back_to_the_relay() {
    let relay = relay().await;
    let (a_dir, b_dir) = (temp_dir("direct-c"), temp_dir("direct-d"));
    let (a, a_zerod, a_key) = host(&a_dir, &relay, "direct-c").await;
    let (b, b_zerod, b_key) = host(&b_dir, &relay, "direct-d").await;
    zerod::tunnel::listen(a_zerod.clone(), "127.0.0.1:0").await.unwrap();
    save(&a_zerod, &base64(&b_key.public()), Kind::Mac, Some("direct-d"), Some(&relay.url), vec![closed_port().await]);
    save(&b_zerod, &base64(&a_key.public()), Kind::Mac, Some("direct-c"), Some(&relay.url), vec![]);
    linked_by(&a, &b_key, "relay").await;
    linked_by(&b, &a_key, "relay").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(call(&a, json!({"op": "tunnel"})).await.unwrap()["links"][base64(&b_key.public())], "relay");
}

/// The log line of a Mac's link up says which way it went.
#[test]
fn a_links_line_says_its_way() {
    assert!(zerod::tunnel::link_line("Mac mini", "abcdefgh", "direct", "is up").ends_with("direct is up"));
    assert!(zerod::tunnel::link_line("Mac mini", "abcdefgh", "relay", "is up").ends_with("through the relay is up"));
}
