//! An agent's `zero` (a socket peer that isn't Zero.app) starts or spawns no task freer than the one it speaks for:
//! Unrestricted only when the request's session is an Unrestricted task; otherwise the permissions asked are dropped,
//! and the answer says `permissions: auto`. Zero.app gets what it asks.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::common::temp_dir;
use crate::tunnel::{call, zerod_in};
use zerod::model::{Permissions, Provider};

async fn serving(name: &str, app: bool) -> (std::path::PathBuf, zerod::server::Zerod) {
    let home = temp_dir(name);
    let mut zerod = zerod_in(&home);
    zerod.peers = Arc::new(move |_| app);
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await
    }
    (socket, zerod)
}

fn lead(zerod: &zerod::server::Zerod, permissions: Permissions) -> String {
    let options = zerod::daemon::Options { permissions: Some(permissions), ..Default::default() };
    zerod.daemon.start(Provider::Claude, "lead", options).unwrap()
}

fn permissions(zerod: &zerod::server::Zerod, answer: &Value) -> Permissions {
    zerod.daemon.get(answer["session"].as_str().unwrap()).unwrap().permissions
}

#[tokio::test]
async fn an_agent_starts_and_spawns_nothing_freer_than_itself() {
    let (socket, zerod) = serving("start-permissions-agent", false).await;
    let cwd = socket.parent().unwrap().to_str().unwrap();
    let ask = |op: &str, session: Option<&str>| {
        let mut request = json!({"op": op, "provider": "claude", "cwd": cwd, "prompt": "hi", "permissions": "unrestricted"});
        if let Some(session) = session {
            request["session"] = json!(session);
        }
        request
    };
    let auto = lead(&zerod, Permissions::Auto);
    let spawned = call(&socket, ask("spawn", Some(&auto))).await.unwrap();
    assert_eq!(permissions(&zerod, &spawned), Permissions::Auto, "an Auto lead's worker");
    assert_eq!(spawned["permissions"], "auto", "{spawned}");
    let free = lead(&zerod, Permissions::Unrestricted);
    let spawned = call(&socket, ask("spawn", Some(&free))).await.unwrap();
    assert_eq!(permissions(&zerod, &spawned), Permissions::Unrestricted, "an Unrestricted lead's worker");
    assert_eq!(spawned.get("permissions"), None, "{spawned}");
    let started = call(&socket, ask("start", None)).await.unwrap();
    assert_eq!(permissions(&zerod, &started), Permissions::Auto, "a start for no task");
    assert_eq!(started["permissions"], "auto", "{started}");
    let started = call(&socket, ask("start", Some(&auto))).await.unwrap();
    assert_eq!(permissions(&zerod, &started), Permissions::Auto, "a start for an Auto task");
}

#[tokio::test]
async fn zero_app_starts_and_spawns_what_it_asks() {
    let (socket, zerod) = serving("start-permissions-app", true).await;
    let cwd = socket.parent().unwrap().to_str().unwrap();
    let started = call(&socket, json!({"op": "start", "provider": "claude", "cwd": cwd, "prompt": "hi", "permissions": "unrestricted"}))
        .await
        .unwrap();
    assert_eq!(permissions(&zerod, &started), Permissions::Unrestricted);
    let auto = lead(&zerod, Permissions::Auto);
    let spawned = call(&socket, json!({"op": "spawn", "session": auto, "prompt": "hi", "permissions": "unrestricted"})).await.unwrap();
    assert_eq!(permissions(&zerod, &spawned), Permissions::Unrestricted);
}
