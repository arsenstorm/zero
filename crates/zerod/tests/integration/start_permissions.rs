//! An agent's `zero` (a socket peer that isn't Zero.app) starts or spawns no task freer than the one it speaks for:
//! Unrestricted only when the request's session is an Unrestricted task and the peer runs inside it (a descendant of its
//! CLI's process); otherwise the permissions asked are dropped, and the answer says `permissions: auto`. Zero.app gets
//! what it asks.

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
    // An Unrestricted task's id is only a claim: from a peer outside its process (by default, the real check: this
    // test isn't its CLI's descendant), a worker as Auto.
    let free = lead(&zerod, Permissions::Unrestricted);
    let spawned = call(&socket, ask("spawn", Some(&free))).await.unwrap();
    assert_eq!(permissions(&zerod, &spawned), Permissions::Auto, "an Unrestricted lead claimed from outside it");
    assert_eq!(spawned["permissions"], "auto", "{spawned}");
    let quiet = call(&socket, json!({"op": "spawn", "session": free, "provider": "claude", "cwd": cwd, "prompt": "hi"})).await.unwrap();
    assert_eq!(permissions(&zerod, &quiet), Permissions::Auto, "nor by asking nothing, to take the claimed lead's");
    let inside = free.clone();
    zerod.daemon.set_inside(Arc::new(move |_, session| session == inside));
    let spawned = call(&socket, ask("spawn", Some(&free))).await.unwrap();
    assert_eq!(permissions(&zerod, &spawned), Permissions::Unrestricted, "an Unrestricted lead's worker, from inside it");
    assert_eq!(spawned.get("permissions"), None, "{spawned}");
    let other = lead(&zerod, Permissions::Unrestricted);
    let spawned = call(&socket, ask("spawn", Some(&other))).await.unwrap();
    assert_eq!(permissions(&zerod, &spawned), Permissions::Auto, "another Unrestricted task's id, claimed from inside the first");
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

/// The real check: a process is inside a session when it descends from the session's CLI process.
#[cfg(target_os = "macos")]
#[test]
fn a_process_descends_from_its_parents_only() {
    let me = std::process::id() as i32;
    let parent = std::os::unix::process::parent_id() as i32;
    assert!(zerod::peer::descends_from(me, me));
    assert!(zerod::peer::descends_from(me, parent));
    assert!(zerod::peer::descends_from(me, 1), "every process descends from launchd");
    // Through another user's process too (root's `login` under a terminal, `sudo`): one of root's that launchd started.
    let found = std::process::Command::new("/usr/bin/pgrep").args(["-u", "0", "-P", "1"]).output().unwrap();
    let roots: i32 = String::from_utf8_lossy(&found.stdout).lines().next().expect("a process of root's").trim().parse().unwrap();
    assert!(zerod::peer::descends_from(roots, 1), "a parent is read of any user's process");
    let child = std::process::Command::new("/bin/sleep").arg("5").spawn().unwrap();
    assert!(!zerod::peer::descends_from(me, child.id() as i32), "not from its own child");
    assert!(zerod::peer::descends_from(child.id() as i32, me));
    let mut child = child;
    child.kill().unwrap();
    child.wait().unwrap();
}
