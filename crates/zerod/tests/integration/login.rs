//! `zero login`: a one-time link that pairs a browser with this machine at Work, five minutes, as serve prints, and
//! its hosted console form. Whoever runs `zero` here gets one, a task's agent too (the user, 2026-12-23); a device's
//! connection pairs a browser with pairBrowser instead.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::common::temp_dir;
use crate::tunnel::{call, zerod_in};

async fn up(socket: &std::path::Path) {
    while tokio::net::UnixStream::connect(socket).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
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

#[tokio::test]
async fn zero_login_gives_a_pair_link_on_either_socket() {
    let home = temp_dir("login");
    let mut zerod = zerod_in(&home);
    // The standalone's: no process on its socket is the app.
    zerod.peers = Arc::new(|_| false);
    let key = zerod::images::base64(&zerod::noise::Key::random().bytes());
    // No relay (as pairExtension leaves the tunnel): a link would reach nothing.
    zerod.integrations.adopt_tunnel(zerod::tunnel::Keys { key, token: "t".into(), mac: "m".into(), relay: String::new() }, vec![]).unwrap();
    let (socket, agents) = (home.join("zerod.sock"), home.join("agents.sock"));
    tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
    tokio::spawn(zerod::server::serve_agents(zerod.clone(), agents.clone()));
    up(&socket).await;
    up(&agents).await;

    let refused = call(&socket, json!({"op": "login"})).await;
    assert_eq!(refused, Err("Zero isn't on a relay: start zerod with --relay to pair a browser elsewhere".into()));
    // A relay on this machine, so nothing is reached beyond it.
    zerod.integrations.set_relay("ws://127.0.0.1:9").unwrap();
    let first = call(&socket, json!({"op": "login"})).await.expect("a link on zerod.sock");
    a_pair_link(&first);

    let task = zerod.daemon.start(zerod::model::Provider::Claude, "agent", Default::default()).unwrap();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == task));
    let again = call(&agents, json!({"op": "login"})).await.expect("a link for a task's agent");
    a_pair_link(&again);
    assert_ne!(first["check"], again["check"], "each link its own code");
}
