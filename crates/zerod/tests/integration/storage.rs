//! Settings › Storage (job 35): what the standalone keeps on disk, by kind, and a kind cleared from its page on its own
//! machine. A clear never takes what a live task needs, nor a snapshot another Zero on this Mac may own.
#![cfg(feature = "standalone")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use zerod::devices::{Kind, Level, grants_on};
use zerod::model::Provider;

use crate::standalone::isolated::{on_relay, task_repo, through_relay};
use crate::standalone::{Socket, paired, served_with};

/// The ops' answer once no walk runs: what the page shows when it settles.
async fn settled(local: &mut Socket, op: &str) -> Value {
    for _ in 0..500 {
        let answer = local.call(op, json!({})).await;
        if answer["result"]["walking"] == false {
            return answer["result"].clone();
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("{op} never settled: {}", local.call(op, json!({})).await)
}

fn row<'a>(storage: &'a Value, kind: &str) -> &'a Value {
    storage["kinds"].as_array().unwrap().iter().find(|k| k["kind"] == kind).unwrap_or_else(|| panic!("no {kind}: {storage}"))
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git").args(args).current_dir(dir).env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn refs(repo: &Path, task: &str) -> usize {
    let prefix = if task.is_empty() { "refs/zero/".to_string() } else { format!("refs/zero/{task}/") };
    git(repo, &["for-each-ref", "--format=%(refname)", &prefix]).lines().count()
}

/// A file of `size` bytes, its time a month back unless `new`.
fn file(path: &Path, size: usize, new: bool) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![b'x'; size]).unwrap();
    if !new {
        assert!(std::process::Command::new("touch").args(["-t", "202601010000"]).arg(path).status().unwrap().success());
    }
    path.to_path_buf()
}

#[test]
fn clearing_storage_is_a_browsers_at_work_wherever_it_is() {
    for op in ["storageClear", "worktreeRemove"] {
        assert!(grants_on(Kind::Browser, Level::Work, op), "{op}: a browser at Work, on the machine or through the relay");
        assert!(!grants_on(Kind::Browser, Level::Watch, op), "{op}: never at Watch");
        for kind in [Kind::Mac, Kind::Phone, Kind::Extension] {
            assert!(!grants_on(kind, Level::Owner, op), "{op}: never a {kind:?}");
        }
    }
    for op in ["storage", "worktrees"] {
        assert!(grants_on(Kind::Browser, Level::Work, op), "{op}");
        assert!(!grants_on(Kind::Phone, Level::Owner, op), "{op}: not a phone's");
    }
}

/// Every kind with its size and count, what a clear takes apart from what it keeps; clearing takes only what no live
/// task needs, and of the snapshots only this zerod's archived tasks'.
#[tokio::test]
async fn the_page_on_this_machine_lists_and_clears_what_zero_keeps() {
    let relay = crate::tunnel::relay().await;
    let (port, zerod) = served_with("storage", Arc::new(zerod::integrations::Commands::default())).await;
    let (mac, theirs) = on_relay(&zerod, &relay).await;
    let mut local = paired(port).await;
    let mut elsewhere = through_relay(&mut local, &relay, &mac, theirs, "Laptop").await;
    let (daemon, home) = (zerod.daemon.clone(), zerod.daemon.home().to_path_buf());
    let zero = home.parent().unwrap().to_path_buf();

    // A live task and an archived one in a repo, each with a snapshot; and one of another Zero's.
    let repo = task_repo("storage");
    let start = |prompt: &str| {
        let options = zerod::daemon::Options { cwd: Some(repo.to_string_lossy().into()), ..Default::default() };
        daemon.start(Provider::Claude, prompt, options).unwrap()
    };
    let (live, archived) = (start("live"), start("archived"));
    for task in [&live, &archived, &"another-zeros-task".to_string()] {
        git(&repo, &["update-ref", &format!("refs/zero/{task}/1"), "HEAD"]);
    }
    crate::common::until(&daemon.session(&archived).unwrap(), |c| !c.items.is_empty()).await;
    daemon.archive(&archived).await.unwrap();
    // Uploads (one named by the live task, one loose, one new, a part on its way) and pictures, the same.
    let uploads = zerod::device_ops::uploads(&zero).join("phone-1");
    let named = file(&uploads.join("ab12-named.png"), 100, false);
    let loose = file(&uploads.join("cd34-loose.png"), 200, false);
    let recent = file(&uploads.join("ef56-recent.png"), 300, true);
    let part = file(&zerod::device_ops::uploads(&zero).join("parts/phone-1/x1"), 50, false);
    let shown = file(&home.join("media/shown.png"), 10, false);
    let old_shot = file(&home.join("media/old.png"), 20, false);
    let sent = local.call("send", json!({"session": live, "text": "look at ab12-named.png and shown.png"})).await;
    assert_eq!(sent["ok"], true, "{sent}");
    // Logs: the live task's (held open), the archived task's, Zero's own old one and a new one.
    let live_log = file(&home.join("sessions").join(&live).join("stderr.log"), 7, false);
    let archived_log = file(&home.join("archive").join(&archived).join("stderr.log"), 8, false);
    let old_log = file(&home.join("zero-browser.log"), 9, false);
    let new_log = file(&home.join("other.log"), 10, true);

    let storage = settled(&mut local, "storage").await;
    let kinds: Vec<&str> = storage["kinds"].as_array().unwrap().iter().map(|k| k["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["transcripts", "archived", "snapshots", "uploads", "media", "logs"]);
    assert!(storage["walkedAt"].as_u64().is_some(), "{storage}");
    let transcripts = row(&storage, "transcripts");
    assert_eq!((&transcripts["count"], &transcripts["clear"]), (&json!(1), &Value::Null), "{transcripts}");
    assert!(transcripts["size"].as_u64().unwrap() > 0);
    assert_eq!(transcripts["keeps"]["why"], "Active tasks use them");
    assert_eq!((&row(&storage, "archived")["count"], &row(&storage, "archived")["clear"]), (&json!(1), &Value::Null));
    // Snapshots: counted, never sized; a clear takes the archived task's alone, and says rewind goes with them.
    let snapshots = row(&storage, "snapshots");
    let (all, theirs_now) = (refs(&repo, ""), refs(&repo, &archived));
    assert_eq!((&snapshots["count"], &snapshots["size"]), (&json!(all), &Value::Null), "{snapshots}");
    assert_eq!((&snapshots["clear"]["count"], &snapshots["clear"]["size"]), (&json!(theirs_now), &Value::Null), "{snapshots}");
    assert!(snapshots["clear"]["loses"].as_str().unwrap().contains("cannot rewind"), "{snapshots}");
    assert_eq!(snapshots["keeps"]["count"], json!(all - theirs_now));
    let uploads_row = row(&storage, "uploads");
    assert_eq!((&uploads_row["count"], &uploads_row["size"]), (&json!(3), &json!(600)), "parts aren't uploads yet: {uploads_row}");
    assert_eq!((&uploads_row["clear"]["count"], &uploads_row["clear"]["size"]), (&json!(1), &json!(200)), "{uploads_row}");
    assert_eq!(uploads_row["keeps"]["count"], 2);
    assert_eq!(uploads_row["clear"]["loses"], "Archived tasks lose these pictures and files", "{uploads_row}");
    let media = row(&storage, "media");
    assert_eq!((&media["count"], &media["clear"]["count"], &media["clear"]["size"]), (&json!(2), &json!(1), &json!(20)), "{media}");
    assert_eq!(media["clear"]["loses"], "Archived tasks lose these pictures and files", "{media}");
    let logs = row(&storage, "logs");
    assert_eq!((&logs["count"], &logs["clear"]["count"], &logs["clear"]["size"]), (&json!(4), &json!(2), &json!(17)), "{logs}");
    assert_eq!(logs["keeps"]["count"], 2);

    // Read and cleared through the relay too; never by an agent.
    let read = elsewhere.call(json!({"op": "storage"})).await.expect("read through the relay");
    assert!(read["kinds"].is_array(), "{read}");
    // Cleared through the relay as here (the user, 2026-12-04): the op answers, here that it knows no such kind.
    let answer = elsewhere.call(json!({"op": "storageClear", "kind": "no-such-kind"})).await;
    assert!(answer.as_ref().is_err_and(|e| !e.contains("isn't open to this device")), "answered by the op: {answer:?}");
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
    for _ in 0..200 {
        if socket.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let answer = crate::tunnel::call(&socket, json!({"op": "storageClear", "kind": "uploads"})).await;
    assert!(answer.as_ref().is_err_and(|e| e.contains("only Zero.app does it")), "an agent's: {answer:?}");
    assert!(loose.exists(), "nothing cleared by a refusal");

    for (kind, refused) in
        [("transcripts", "Active tasks use them"), ("archived", "from the archive"), ("cache", "There is no storage kind")]
    {
        let answer = local.call("storageClear", json!({"kind": kind})).await;
        assert!(answer["error"].as_str().is_some_and(|e| e.contains(refused)), "{kind}: {answer}");
    }
    let cleared = local.call("storageClear", json!({"kind": "uploads"})).await["result"].clone();
    assert_eq!((&cleared["cleared"]["count"], &cleared["cleared"]["size"], &cleared["kept"]["count"]), (&json!(1), &json!(200), &json!(2)));
    assert!(!loose.exists() && named.exists() && recent.exists() && part.exists(), "only the loose upload went");
    local.call("storageClear", json!({"kind": "media"})).await;
    assert!(!old_shot.exists() && shown.exists());
    local.call("storageClear", json!({"kind": "logs"})).await;
    assert!(!archived_log.exists() && !old_log.exists() && live_log.exists() && new_log.exists());
    let cleared = local.call("storageClear", json!({"kind": "snapshots"})).await["result"].clone();
    assert_eq!(cleared["cleared"]["count"], json!(theirs_now), "{cleared}");
    assert_eq!((refs(&repo, &archived), refs(&repo, &live), refs(&repo, "another-zeros-task")), (0, refs(&repo, &live), 1));
    assert!(refs(&repo, &live) >= 1, "the live task keeps its rewind");
    // A clear starts a new walk: the page reads what's left.
    let after = settled(&mut local, "storage").await;
    assert_eq!(row(&after, "uploads")["count"], 2, "{after}");
}

/// The worktrees in the repos this zerod's tasks ran in (job 36): each with its tasks, size, and work only it has.
/// Removed from the page on this machine only when an archived task of this Zero's worked in it, never while a live
/// one does, and with work only it has, only when asked with force. One no task of this Zero's works in may be
/// another Zero's, Claude Code's or the user's own: never removed from here.
#[tokio::test]
async fn the_page_on_this_machine_removes_only_an_archived_tasks_worktree() {
    let relay = crate::tunnel::relay().await;
    let (port, zerod) = served_with("worktrees", Arc::new(zerod::integrations::Commands::default())).await;
    let (mac, theirs) = on_relay(&zerod, &relay).await;
    let mut local = paired(port).await;
    let mut elsewhere = through_relay(&mut local, &relay, &mac, theirs, "Laptop").await;
    let daemon = zerod.daemon.clone();
    let repo = task_repo("worktrees");
    let beside = repo.parent().unwrap().to_path_buf();
    let add = |path: &Path, branch: &str| {
        git(&repo, &["worktree", "add", "-q", "-b", branch, &path.to_string_lossy()]);
        std::fs::canonicalize(path).unwrap()
    };
    let live_tree = add(&repo.join(".claude/worktrees/live"), "live");
    let agents = add(&repo.join(".claude/worktrees/agents"), "agents");
    let by_hand = add(&beside.join("by-hand"), "by-hand");
    let clean = add(&beside.join("clean"), "clean");
    let worked = add(&beside.join("worked"), "worked");
    // A branch with no commit yet: git can't read its HEAD, so what only it has is unknown.
    git(&repo, &["worktree", "add", "-q", "--orphan", "-b", "unborn", &beside.join("unborn").to_string_lossy()]);
    let unborn = std::fs::canonicalize(beside.join("unborn")).unwrap();
    let start = |cwd: &Path| {
        let options = zerod::daemon::Options { cwd: Some(cwd.to_string_lossy().into()), ..Default::default() };
        daemon.start(Provider::Claude, "hi", options).unwrap()
    };
    let live = start(&live_tree);
    for tree in [&clean, &worked, &unborn] {
        let id = start(tree);
        crate::common::until(&daemon.session(&id).unwrap(), |c| !c.items.is_empty()).await;
        daemon.archive(&id).await.unwrap();
    }
    // Work only `worked` has: a commit on its branch, and a file not committed.
    std::fs::write(worked.join("new.txt"), "new\n").unwrap();
    git(&worked, &["add", "new.txt"]);
    git(&worked, &["-c", "user.email=t@t", "-c", "user.name=T", "commit", "-qm", "work"]);
    std::fs::write(worked.join("draft.txt"), "draft\n").unwrap();

    let listed = settled(&mut local, "worktrees").await;
    let rows = listed["worktrees"].as_array().unwrap_or_else(|| panic!("{listed}"));
    let row =
        |path: &Path| rows.iter().find(|r| r["path"] == path.to_string_lossy().as_ref()).unwrap_or_else(|| panic!("{path:?}: {listed}"));
    assert_eq!(rows.len(), 6, "the main checkout isn't one: {listed}");
    let main = std::fs::canonicalize(&repo).unwrap();
    for tree in [&live_tree, &agents, &by_hand, &clean, &worked] {
        assert_eq!(row(tree)["project"], main.to_string_lossy().as_ref());
        assert!(row(tree)["size"].as_u64().is_some_and(|s| s > 0), "{}", row(tree));
    }
    let unborn_row = row(&unborn);
    assert_eq!(
        (&unborn_row["removable"], &unborn_row["force"], &unborn_row["dirty"], &unborn_row["unpushed"]),
        (&json!(true), &json!(true), &json!(false), &Value::Null),
        "a failed look is force: {unborn_row}"
    );
    assert!(unborn_row["why"].as_str().is_some_and(|w| w.starts_with("Zero cannot tell")), "{unborn_row}");
    let live_row = row(&live_tree);
    assert_eq!((&live_row["tasks"][0]["id"], &live_row["tasks"][0]["state"]), (&json!(live), &json!("live")), "{live_row}");
    assert_eq!((&live_row["removable"], &live_row["why"]), (&json!(false), &json!("An active task uses it")));
    for tree in [&agents, &by_hand] {
        let mine = row(tree);
        assert_eq!((&mine["tasks"], &mine["removable"]), (&json!([]), &json!(false)), "{mine}");
        assert!(mine["why"].as_str().is_some_and(|w| w.contains("No task of this Zero")), "{mine}");
    }
    let clean_row = row(&clean);
    assert_eq!(clean_row["tasks"][0]["state"], "archived", "{clean_row}");
    assert_eq!(
        (&clean_row["removable"], &clean_row["force"], &clean_row["dirty"], &clean_row["unpushed"]),
        (&json!(true), &json!(false), &json!(false), &json!(0))
    );
    assert_eq!(clean_row["branch"], "clean");
    let worked_row = row(&worked);
    assert_eq!(
        (&worked_row["removable"], &worked_row["force"], &worked_row["dirty"], &worked_row["unpushed"]),
        (&json!(true), &json!(true), &json!(true), &json!(1)),
        "{worked_row}"
    );

    // Never an agent's; refused for a live task's, one no task of this Zero's works in, the
    // main checkout and a folder that isn't one; work only it has, only with force.
    let remove = |path: &Path, force: bool| json!({"path": path.to_string_lossy(), "force": force});
    let mut asked = remove(&clean, false);
    asked["op"] = json!("worktreeRemove");
    // Through the relay as here (the user, 2026-12-04): the op answers, here that the folder is no worktree.
    let mut elsewhere_asks = remove(&zerod.daemon.home().join("not-a-worktree"), false);
    elsewhere_asks["op"] = json!("worktreeRemove");
    let answer = elsewhere.call(elsewhere_asks).await;
    assert!(answer.as_ref().is_err_and(|e| !e.contains("isn't open to this device")), "answered by the op: {answer:?}");
    let socket = zerod.daemon.home().join("zerod.sock");
    tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
    for _ in 0..200 {
        if socket.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let answer = crate::tunnel::call(&socket, asked).await;
    assert!(answer.as_ref().is_err_and(|e| e.contains("only Zero.app does it")), "an agent's: {answer:?}");
    for (path, force, refused) in [
        (&live_tree, true, "An active task uses it"),
        (&agents, true, "No task of this Zero"),
        (&by_hand, true, "No task of this Zero"),
        (&main, true, "is not a worktree"),
        (&beside, true, "is not a worktree"),
        (&worked, false, "not committed or not pushed"),
        (&unborn, false, "Zero cannot tell"),
    ] {
        let answer = local.call("worktreeRemove", remove(path, force)).await;
        assert!(answer["error"].as_str().is_some_and(|e| e.contains(refused)), "{path:?}: {answer}");
        assert!(path.exists(), "{path:?} stays");
    }
    let answer = local.call("worktreeRemove", remove(&clean, false)).await;
    assert_eq!(answer["ok"], true, "{answer}");
    let answer = local.call("worktreeRemove", remove(&worked, true)).await;
    assert_eq!(answer["ok"], true, "{answer}");
    let answer = local.call("worktreeRemove", remove(&unborn, true)).await;
    assert_eq!(answer["ok"], true, "{answer}");
    assert!(!clean.exists() && !worked.exists() && !unborn.exists());
    assert!(git(&repo, &["branch", "--list", "worked"]).contains("worked"), "its branch and commit stay");
    let after = settled(&mut local, "worktrees").await;
    assert_eq!(after["worktrees"].as_array().map(Vec::len), Some(3), "{after}");
}
