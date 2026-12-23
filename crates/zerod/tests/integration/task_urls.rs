//! Task URLs (urls.rs): each machine a character, each task a short code, the two one token (`short`) that finds the
//! task on any linked machine, kept across a rename, a move between workspaces, a restart and a move between machines.

use std::time::Duration;

use serde_json::{Value, json};
use zerod::model::{Change, Provider, Status};
use zerod::workspaces::Workspace;

use crate::federation::{Mac, mac, pair, plug};
use crate::tunnel::call;

const ALPHABET: &str = "23456789abcdefghjkmnpqrstuvwxyz";

/// An idle task here.
async fn task(mac: &Mac) -> String {
    let id = mac.zerod.daemon.start(Provider::Claude, "hi", Default::default()).unwrap();
    crate::common::until(&mac.zerod.daemon.session(&id).unwrap(), |c| !c.items.is_empty()).await;
    mac.change(&id, Change::Status { status: Status::Idle, turn: None, error: None });
    id
}

async fn list(mac: &Mac, macs: bool) -> Vec<Value> {
    call(&mac.socket, json!({"op": "list", "macs": macs})).await.unwrap().as_array().cloned().unwrap()
}

/// The task's short as the list says it (its id as the list names it): empty when it has none.
async fn short(mac: &Mac, id: &str, macs: bool) -> String {
    let rows = list(mac, macs).await;
    let row = rows.iter().find(|r| r["id"] == id).unwrap_or_else(|| panic!("no row {id} in {rows:?}"));
    row["short"].as_str().unwrap_or_default().to_string()
}

async fn locate(mac: &Mac, short: &str) -> Result<Value, String> {
    call(&mac.socket, json!({"op": "locate", "short": short})).await
}

/// Until `check` holds, for up to ten seconds.
async fn until(what: &str, check: impl AsyncFn() -> bool) {
    for _ in 0..500 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("never: {what}")
}

fn well_formed(short: &str) {
    assert_eq!(short.len(), 5, "{short}");
    assert!(short.chars().all(|c| ALPHABET.contains(c)), "{short}");
}

#[tokio::test]
async fn a_tasks_short_is_unique_and_survives_a_rename_a_workspace_move_a_restart_and_archiving() {
    let a = mac("urls-unique").await;
    let ids = [task(&a).await, task(&a).await, task(&a).await];
    let mut shorts = vec![];
    for id in &ids {
        shorts.push(short(&a, id, false).await);
    }
    for s in &shorts {
        well_formed(s);
        assert!(s.starts_with('u'), "the machine's character from its name's first letter: {s}");
    }
    assert_eq!(shorts.iter().collect::<std::collections::HashSet<_>>().len(), 3, "{shorts:?}");
    let board = call(&a.socket, json!({"op": "board"})).await.unwrap();
    let row = board.as_array().unwrap().iter().find(|r| r["session"] == ids[0].as_str()).unwrap().clone();
    assert_eq!(row["short"], shorts[0].as_str(), "the board's row says it too");

    a.zerod.daemon.label(&ids[0], Some("Renamed"), None).unwrap();
    let space = Workspace {
        id: "else".into(),
        name: "Else".into(),
        glyph: String::new(),
        color: String::new(),
        plain_answers: None,
        tasks: vec![],
    };
    a.zerod.daemon.workspaces.save(space).unwrap();
    a.zerod.daemon.place_in_workspace(&ids[1], Some("else")).unwrap();
    assert_eq!(short(&a, &ids[0], false).await, shorts[0], "a rename keeps it");
    assert_eq!(short(&a, &ids[1], false).await, shorts[1], "a workspace move keeps it");
    for (id, s) in ids.iter().zip(&shorts) {
        assert_eq!(locate(&a, s).await.unwrap()["id"], id.as_str());
        assert_eq!(locate(&a, &s.to_uppercase()).await.unwrap()["id"], id.as_str(), "read in any case");
    }

    // Started again on its home: the same shorts, before anything is asked of it.
    let again = crate::tunnel::zerod_in(&a.home);
    for (id, s) in ids.iter().zip(&shorts) {
        assert_eq!(again.daemon.get(id).unwrap().short.as_deref(), Some(s.as_str()), "kept across a restart");
    }

    call(&a.socket, json!({"op": "archive", "session": ids[2]})).await.unwrap();
    assert_eq!(locate(&a, &shorts[2]).await.unwrap()["id"], ids[2].as_str(), "an archived task still answers");
    let fourth = task(&a).await;
    assert!(!shorts.contains(&short(&a, &fourth, false).await), "never another task's");
    assert!(locate(&a, "u2222").await.unwrap_err().contains("No task"), "a short no task has");
}

/// Two machines with the same first letter, each claiming it before they are linked: once linked, the one that claimed
/// it first keeps it, the other takes another, and both say the same. The later one's old shorts still answer.
#[tokio::test]
async fn machines_claiming_one_character_at_once_end_with_two_and_agree() {
    let (a, b) = (mac("urls-clash-a").await, mac("urls-clash-b").await);
    let on_a = task(&a).await;
    let a_short = short(&a, &on_a, false).await;
    tokio::time::sleep(Duration::from_millis(5)).await;
    let on_b = task(&b).await;
    let b_old = short(&b, &on_b, false).await;
    assert!(a_short.starts_with('u') && b_old.starts_with('u'), "apart, both claim u: {a_short} {b_old}");

    pair(&a, &b);
    let _link = plug(&a, &b);
    let b_there = format!("{on_b}@{}", b.short());
    until("B takes another character", async || !short(&b, &on_b, false).await.starts_with('u')).await;
    let b_new = short(&b, &on_b, false).await;
    well_formed(&b_new);
    assert_eq!(b_new[1..], b_old[1..], "its tasks keep their codes");
    assert_eq!(short(&a, &on_a, false).await, a_short, "the first to claim keeps it");
    until("A shows B's task by its new short", async || short(&a, &b_there, true).await == b_new).await;

    // Found from either machine, by the new short and by the old.
    assert_eq!(locate(&a, &b_new).await.unwrap()["id"], b_there.as_str());
    assert_eq!(locate(&b, &b_new).await.unwrap()["id"], on_b.as_str());
    assert_eq!(locate(&b, &b_old).await.unwrap()["id"], on_b.as_str(), "its old short answers where it is");
    assert_eq!(locate(&a, &b_old).await.unwrap()["id"], b_there.as_str(), "and on the other machine");
    let later = task(&b).await;
    let rows = list(&b, false).await;
    let row = rows.iter().find(|r| r["id"] == later.as_str()).unwrap();
    assert!(row.get("aliases").is_none(), "a task made after the change never had the old character: {row}");

    // B's own link out to A: its rows of A's tasks, and A asked for what it doesn't mirror (an archived task).
    let _back = plug(&b, &a);
    let a_there = format!("{on_a}@{}", a.short());
    until("B lists A's task", async || list(&b, true).await.iter().any(|r| r["id"] == a_there.as_str())).await;
    assert_eq!(locate(&b, &a_short).await.unwrap()["id"], a_there.as_str(), "a short of the other machine's");
    let put_away = task(&a).await;
    let put_away_short = short(&a, &put_away, false).await;
    call(&a.socket, json!({"op": "archive", "session": put_away})).await.unwrap();
    let found = locate(&b, &put_away_short).await.unwrap();
    assert_eq!(found["id"], format!("{put_away}@{}", a.short()), "asked of the machine holding its character");
    // B's task by the short it had before the change, once archived: A holds that character now, so B, which had
    // it, is asked.
    call(&b.socket, json!({"op": "archive", "session": on_b})).await.unwrap();
    let found = locate(&a, &b_old).await.unwrap();
    assert_eq!(found["id"], b_there.as_str(), "asked of the machine that had its character");
}

/// A task moved to another machine gets a short there, and its old one answers on both machines.
#[tokio::test]
async fn a_moved_task_answers_on_its_old_short() {
    let (a, b, _link) = crate::moving::trusted_pair("urls-move").await;
    let project = a.home.join("work/defense");
    crate::moving::repo(&project);
    let id = crate::moving::task_in(&a, &project).await;
    // Both named u: once both have claimed and heard each other, one of them changed, its tasks' shorts kept.
    until("two characters, on both", async || {
        let (_, _) = (list(&a, false).await, list(&b, false).await);
        let chars = |mac: &Mac| -> Vec<Value> {
            mac.zerod.daemon.shared.under("machineChar/").into_iter().map(|(_, claim, _)| claim["char"].clone()).collect()
        };
        let (on_a, on_b) = (chars(&a), chars(&b));
        on_a.len() == 2 && on_a[0] != on_a[1] && on_a == on_b
    })
    .await;
    let old = short(&a, &id, false).await;

    let moved =
        call(&a.socket, json!({"op": "move", "session": id, "args": {"to": b.device(), "path": b.home.join("landing")}})).await.unwrap();

    let new = moved["session"].as_str().unwrap().to_string();
    let rows = list(&b, false).await;
    let row = rows.iter().find(|r| r["id"] == new.as_str()).unwrap();
    well_formed(row["short"].as_str().unwrap());
    assert_eq!(row["aliases"], json!([old]), "its old short goes with it");
    assert_eq!(locate(&b, &old).await.unwrap()["id"], new.as_str());
    let there = format!("{new}@{}", b.short());
    assert_eq!(locate(&a, &old).await.unwrap()["id"], there.as_str(), "where it went, from where it was");
    // Its old id, as an old /t/ link has it, still says where it went.
    let got = call(&a.socket, json!({"op": "get", "session": id})).await.unwrap();
    assert_eq!(got["movedTo"]["session"], new.as_str(), "{got}");
}
