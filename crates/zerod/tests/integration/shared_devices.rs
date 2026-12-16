//! Browsers and phones shared between linked machines (tunnel.rs `peerSignIns`, its `devices`): one paired with any
//! machine is known to every machine it's linked to, so its one pairing reaches whichever is up. A removal on any of
//! them reaches the others, and none brings it back.

use std::time::Duration;

use serde_json::json;
use zerod::devices::{Device, Kind, Level};

use crate::federation::{Mac, mac, pair, plug};

fn device(key: &str, name: &str, kind: Kind) -> Device {
    serde_json::from_value(json!({"key": key, "name": name, "kind": kind, "level": "work"})).unwrap()
}

fn kept(mac: &Mac, key: &str) -> Option<Device> {
    mac.zerod.integrations.devices.list().into_iter().find(|d| d.key == key)
}

/// `check` of `mac`'s devices, waited for up to ten seconds.
async fn until(mac: &Mac, check: impl Fn(&Mac) -> bool) {
    for _ in 0..500 {
        if check(mac) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never: {:?}", mac.zerod.integrations.devices.list());
}

#[tokio::test]
async fn a_browser_and_a_phone_paired_on_b_are_known_on_a_and_macs_and_extensions_stay_where_they_are() {
    let (a, b) = (mac("devices-1a").await, mac("devices-1b").await);
    pair(&a, &b);
    let mut phone = device("phone-key", "iPhone", Kind::Phone);
    phone.push = Some("push-token".into());
    for d in [
        device("browser-key", "Chrome", Kind::Browser),
        phone,
        device("extension-key", "Zero for Chrome", Kind::Extension),
        device("third-mac-key", "Third Mac", Kind::Mac),
    ] {
        b.zerod.integrations.save_device(d).unwrap();
    }
    let _plug = plug(&a, &b);

    until(&a, |a| kept(a, "browser-key").is_some() && kept(a, "phone-key").is_some()).await;
    let browser = kept(&a, "browser-key").unwrap();
    assert_eq!((browser.kind, browser.name.as_str()), (Kind::Browser, "Chrome"));
    assert_eq!(a.zerod.integrations.devices.level("browser-key"), Some(Level::Work), "served by its key alone");
    assert_eq!(kept(&a, "phone-key").unwrap().push.as_deref(), Some("push-token"), "its pushes can come from A too");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(kept(&a, "extension-key").is_none(), "Zero for Chrome links to its own machine alone");
    assert!(kept(&a, "third-mac-key").is_none(), "a Mac pairs zerod to zerod, never by another's word");
    assert!(!a.zerod.integrations.devices.list().iter().any(|d| d.key == a.device()), "never itself");
}

#[tokio::test]
async fn a_browser_removed_on_either_machine_goes_from_the_other_for_good() {
    let (a, b) = (mac("devices-2a").await, mac("devices-2b").await);
    pair(&a, &b);
    let (_ab, _ba) = (plug(&a, &b), plug(&b, &a));
    b.zerod.integrations.save_device(device("browser-key", "Chrome", Kind::Browser)).unwrap();
    until(&a, |a| kept(a, "browser-key").is_some()).await;

    a.zerod.integrations.remove_device("browser-key").unwrap();
    until(&b, |b| kept(b, "browser-key").is_none()).await;
    // Gone for good: neither gives it back to the other.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(kept(&a, "browser-key").is_none() && kept(&b, "browser-key").is_none());
}

#[tokio::test]
async fn a_machine_not_linked_gives_no_browser() {
    let (a, b) = (mac("devices-3a").await, mac("devices-3b").await);
    // B lists A, A doesn't list B: A serves B's link as no device's, and takes nothing from it.
    let listed = json!({"key": a.device(), "name": "A", "kind": "mac", "level": "owner"});
    b.zerod.integrations.save_device(serde_json::from_value(listed).unwrap()).unwrap();
    b.zerod.integrations.save_device(device("browser-key", "Chrome", Kind::Browser)).unwrap();
    let _plug = plug(&b, &a);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(kept(&a, "browser-key").is_none());
}

/// A machine that carried a browser and was away while it was removed never brings it back: the removal is weighed
/// against when the browser was paired, not when a machine heard of it.
#[tokio::test]
async fn a_browser_removed_while_a_carrier_was_away_doesnt_come_back_through_it() {
    let (a, b, c) = (mac("devices-4a").await, mac("devices-4b").await, mac("devices-4c").await);
    for (x, y) in [(&a, &b), (&a, &c), (&b, &c)] {
        pair(x, y);
    }
    b.zerod.integrations.save_device(device("browser-key", "Chrome", Kind::Browser)).unwrap();
    let cb = plug(&c, &b);
    until(&c, |c| kept(c, "browser-key").is_some()).await;
    cb.abort();
    // A second later than it was paired anywhere, so a copy stamped when it was taken would look newer.
    tokio::time::sleep(Duration::from_millis(1100)).await;

    b.zerod.integrations.remove_device("browser-key").unwrap();
    // A hears of it from C first, a second after the removal, then meets B.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let _ac = plug(&a, &c);
    until(&a, |a| kept(a, "browser-key").is_some()).await;
    let _ab = plug(&a, &b);
    until(&a, |a| kept(a, "browser-key").is_none()).await;
    until(&c, |c| kept(c, "browser-key").is_none()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(kept(&b, "browser-key").is_none(), "B never takes it back");
    assert!(kept(&a, "browser-key").is_none(), "nor A");
}

/// A browser that joined B and hasn't linked to B again yet stays B's alone: B removes one that never does (join.rs
/// sweep), and its removal mustn't reach machines that never had it.
#[tokio::test]
async fn a_joined_browser_not_back_yet_stays_where_it_joined() {
    let b = crate::federation::mac_with("devices-5b", |home| {
        std::fs::write(home.join("joined-waiting.json"), json!({"joined-key": 4_000_000_000i64}).to_string()).unwrap()
    })
    .await;
    let a = mac("devices-5a").await;
    pair(&a, &b);
    b.zerod.integrations.save_device(device("joined-key", "Joined", Kind::Browser)).unwrap();
    b.zerod.integrations.save_device(device("browser-key", "Chrome", Kind::Browser)).unwrap();
    let _plug = plug(&a, &b);
    until(&a, |a| kept(a, "browser-key").is_some()).await;
    assert!(kept(&a, "joined-key").is_none());
}
