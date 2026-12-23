//! `zero login`: a one-time link that pairs a browser with this machine at Work, five minutes, as serve prints, and
//! its hosted console form, with a short code against phishing. Whoever runs `zero` here gets one, a task's agent too
//! (the user, 2026-12-23); a device's connection pairs a browser with pairBrowser instead. On a machine with something
//! to take (in an account, or with sign-ins), a browser that pairs with a task's link waits for the user's Allow
//! (add-machine PLAN.md 4.3); the user's own terminal never asks.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::common::temp_dir;
use crate::tunnel::{Relay, call, zerod_in};

const ASK: &str = "A browser asks to pair with this machine";

async fn up(socket: &std::path::Path) {
    while tokio::net::UnixStream::connect(socket).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
}

fn a_pair_link(given: &Value) {
    let link = given["link"].as_str().unwrap_or_else(|| panic!("{given}"));
    let invite = zerod::tunnel::Invite::parse(link).unwrap();
    assert_eq!(given["code"], json!(invite.code), "{given}");
    // The console's form for the hosted relay's links (remote.rs checks it); this one's relay isn't, so none.
    assert_eq!(given["console"], json!(zerod::tunnel::console_link(link)), "{given}");
    assert!(given["until"].as_i64().is_some_and(|until| until > zerod::now()), "{given}");
    // A short code against phishing: `zero login` prints it, and the console's Add screen shows it from the fragment.
    let check = given["check"].as_str().unwrap_or_else(|| panic!("{given}"));
    let plain = |c: char| "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(c);
    assert!(check.len() == 7 && check.chars().enumerate().all(|(i, c)| if i == 3 { c == '-' } else { plain(c) }), "{check}");
    assert!(link.ends_with(&format!("&check={check}")), "{link}");
}

/// A zerod with a tunnel and no relay, serving zerod.sock and the agents' socket, and a task started on it whose
/// agent is the only peer on the agents' socket.
async fn serving(name: &str) -> (zerod::server::Zerod, std::path::PathBuf, std::path::PathBuf, String) {
    let home = temp_dir(name);
    let mut zerod = zerod_in(&home);
    // The standalone's: no process on its socket is the app.
    zerod.peers = Arc::new(|_| false);
    zerod.inbox.configure(Duration::ZERO, 3600);
    let key = zerod::images::base64(&zerod::noise::Key::random().bytes());
    // No relay (as pairExtension leaves the tunnel): a link would reach nothing.
    zerod.integrations.adopt_tunnel(zerod::tunnel::Keys { key, token: "t".into(), mac: "m".into(), relay: String::new() }, vec![]).unwrap();
    let (socket, agents) = (home.join("zerod.sock"), home.join("agents.sock"));
    tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
    tokio::spawn(zerod::server::serve_agents(zerod.clone(), agents.clone()));
    up(&socket).await;
    up(&agents).await;
    let task = zerod.daemon.start(zerod::model::Provider::Claude, "agent", Default::default()).unwrap();
    let inside = task.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    (zerod, socket, agents, task)
}

#[tokio::test]
async fn zero_login_gives_a_pair_link_on_either_socket() {
    let (zerod, socket, agents, _) = serving("login").await;
    let refused = call(&socket, json!({"op": "login"})).await;
    assert_eq!(refused, Err("Zero isn't on a relay: start zerod with --relay to pair a browser elsewhere".into()));
    // A relay on this machine, so nothing is reached beyond it.
    zerod.integrations.set_relay("ws://127.0.0.1:9").unwrap();
    let first = call(&socket, json!({"op": "login"})).await.expect("a link on zerod.sock");
    a_pair_link(&first);
    let again = call(&agents, json!({"op": "login"})).await.expect("a link for a task's agent");
    a_pair_link(&again);
    assert_ne!(first["check"], again["check"], "each link its own code");
}

/// A browser through the relay pairing with `link`'s code, in the background: whether it is answered once paired.
fn pairing(relay: &Arc<Relay>, link: &Value) -> tokio::task::JoinHandle<bool> {
    let invite = zerod::tunnel::Invite::parse(link["link"].as_str().unwrap()).unwrap();
    let hello = json!({"name": "Firefox on Linux", "kind": "browser", "code": invite.code});
    let relay = relay.clone();
    tokio::spawn(async move {
        let Some(mut browser) = crate::tunnel::phone(&relay, &invite.mac, invite.key, &zerod::noise::Key::random(), hello).await else {
            return false;
        };
        browser.call(json!({"op": "list"})).await.is_ok()
    })
}

/// The pair ask open in the inbox, once it is.
async fn asked(zerod: &zerod::server::Zerod) -> zerod::ask::Ask {
    for _ in 0..500 {
        let open = zerod.inbox.open_asks().into_iter().find(|a| a.title == ASK && a.state == zerod::ask::AskState::Waiting);
        if let Some(ask) = open {
            return ask;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    panic!("no pair ask")
}

fn browsers(zerod: &zerod::server::Zerod) -> usize {
    zerod.integrations.devices.list().iter().filter(|d| d.kind == zerod::devices::Kind::Browser).count()
}

#[tokio::test]
async fn a_tasks_link_on_a_machine_in_an_account_pairs_only_after_the_users_allow() {
    let relay = Arc::new(crate::tunnel::relay().await);
    let (zerod, socket, agents, task) = serving("login-allow").await;
    zerod::tunnel::start_remote(&zerod, &relay.url).unwrap();
    while zerod::tunnel::op(&zerod, "tunnel", json!({})).await.unwrap()["status"] != "connected" {
        tokio::time::sleep(Duration::from_millis(20)).await
    }

    // A fresh machine (no account, no sign-ins): nothing on it to take, so a task's link pairs with no ask.
    let fresh = call(&agents, json!({"op": "login"})).await.unwrap();
    assert_eq!(fresh["allow"], json!(null), "{fresh}");
    assert!(pairing(&relay, &fresh).await.unwrap(), "a task's link on a fresh machine");
    assert!(zerod.inbox.open_asks().iter().all(|a| a.title != ASK));
    assert_eq!(browsers(&zerod), 1);

    // In an account (its Secret Key's pair kept): a task's link waits for the user's Allow, which names the browser
    // and the task.
    std::fs::write(zerod.daemon.home().join("account.json"), r#"{"admit":"a","endorsement":"e","email":"u@example.com"}"#).unwrap();
    let theirs = call(&agents, json!({"op": "login"})).await.unwrap();
    assert_eq!(theirs["allow"], json!(true), "{theirs}");
    let paired = pairing(&relay, &theirs);
    let ask = asked(&zerod).await;
    assert!(ask.body.contains("Firefox on Linux") && ask.body.contains(&task), "{}", ask.body);
    assert_eq!(ask.options, ["Allow", "Refuse"]);
    assert_eq!(browsers(&zerod), 1, "saved before the Allow");
    zerod.inbox.choose(&ask.id, 0);
    assert!(paired.await.unwrap(), "paired after the Allow");
    assert_eq!(browsers(&zerod), 2);

    // A refused Allow pairs nothing.
    let refused = call(&agents, json!({"op": "login"})).await.unwrap();
    let paired = pairing(&relay, &refused);
    zerod.inbox.choose(&asked(&zerod).await.id, 1);
    assert!(!paired.await.unwrap(), "paired after a Refuse");
    assert_eq!(browsers(&zerod), 2);

    // The user's own terminal (a peer inside no task) never asks.
    zerod.daemon.set_inside(Arc::new(|_, _| false));
    let own = call(&socket, json!({"op": "login"})).await.unwrap();
    assert_eq!(own["allow"], json!(null), "{own}");
    assert!(pairing(&relay, &own).await.unwrap(), "the user's own link");
    assert!(zerod.inbox.open_asks().iter().all(|a| a.title != ASK || a.state.is_final()));
    assert_eq!(browsers(&zerod), 3);
}
