//! An older zerod and this one, as processes in temp homes (HOME too: file vaults, nothing of the user's), linked as
//! members through the stand-in relay: they keep linking past the beacons, the older keeps the newer's ops and reopens
//! its log, and phones stay off while a member runs a build without them. At an install gate, build the installed
//! commit's zerod in a worktree of its own, then:
//! `ZEROD_OLD=<its target>/debug/zerod cargo test -p zerod --test integration -- --ignored mesh_versions --nocapture`
//! Without ZEROD_OLD it does nothing. With this build as ZEROD_OLD, it's the control.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::common::temp_dir;
use crate::mesh_machines::{confirm, count, invite, take, until as machines_until};
use crate::tunnel::{call, relay};
use zerod::images::base64;
use zerod::noise::Key;

struct Zerod {
    child: tokio::process::Child,
    bin: PathBuf,
    dir: PathBuf,
}

impl Zerod {
    fn socket(&self) -> PathBuf {
        self.dir.join("zero/zerod.sock")
    }
    fn pid(&self) -> u32 {
        self.child.id().unwrap()
    }
}

async fn start(bin: &Path, dir: &Path) -> Zerod {
    for folder in ["home", "zero/zerod"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    let log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("stderr.log")).unwrap();
    let zero = dir.join("zero");
    let child = tokio::process::Command::new(bin)
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("TMPDIR", dir.join("home"))
        .args(["--home", zero.join("zerod").to_str().unwrap(), "--socket", zero.join("zerod.sock").to_str().unwrap()])
        .args(["--cli-socket", zero.join("zero.sock").to_str().unwrap(), "--asks", zero.join("asks.jsonl").to_str().unwrap()])
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let zerod = Zerod { child, bin: bin.to_path_buf(), dir: dir.to_path_buf() };
    for _ in 0..1000 {
        if tokio::net::UnixStream::connect(zerod.socket()).await.is_ok() && call(&zerod.socket(), json!({"op": "mesh"})).await.is_ok() {
            return zerod;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("{} never served", bin.display())
}

async fn stop(mut zerod: Zerod) -> (PathBuf, PathBuf) {
    std::process::Command::new("kill").arg(zerod.pid().to_string()).status().unwrap();
    let exited = tokio::time::timeout(Duration::from_secs(20), zerod.child.wait()).await;
    eprintln!("stopped {} (SIGTERM): {exited:?}", zerod.bin.display());
    (zerod.bin.clone(), zerod.dir.clone())
}

async fn adopt(zerod: &Zerod, relay: &str, mac: &str) {
    let keys = json!({"key": base64(&Key::random().bytes()), "token": format!("token-{mac}"), "mac": mac, "relay": relay});
    assert_eq!(call(&zerod.socket(), json!({"op": "adoptTunnel", "args": keys})).await.unwrap()["adopted"], true);
}

fn both_linked(status: &Value) -> bool {
    count(status) == 2 && status["members"].as_array().unwrap().iter().all(|m| m["me"] == true || m["linked"] == true)
}

/// Every second for `seconds`: both sides' members, linked; panics at the first sample that isn't.
async fn sample(label: &str, a: &Zerod, b: &Zerod, seconds: u64) {
    let started = Instant::now();
    let mut samples = 0;
    while started.elapsed() < Duration::from_secs(seconds) {
        for (side, zerod) in [("old", a), ("new", b)] {
            let status = call(&zerod.socket(), json!({"op": "machines"})).await.unwrap();
            assert!(both_linked(&status), "{label}: {side} not linked after {:?}: {status}", started.elapsed());
        }
        samples += 1;
        tokio::time::sleep(Duration::from_secs(1)).await
    }
    eprintln!("{label}: linked on both at all {samples} samples over {seconds}s");
}

/// Up to three minutes, saying every five seconds where both are: their tunnels and links.
async fn relinked(label: &str, a: &Zerod, b: &Zerod) {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(180) {
        let (old, new) =
            (call(&a.socket(), json!({"op": "machines"})).await.unwrap(), call(&b.socket(), json!({"op": "machines"})).await.unwrap());
        if both_linked(&old) && both_linked(&new) {
            eprintln!("{label}: linked again after {:?}", started.elapsed());
            return;
        }
        if started.elapsed().as_millis() % 5000 < 1000 {
            let (sa, sb) = (a.socket(), b.socket());
            let (to, tn) = (call(&sa, json!({"op": "tunnel"})).await.unwrap(), call(&sb, json!({"op": "tunnel"})).await.unwrap());
            eprintln!(
                "{label} {:?}: old tunnel {} new tunnel {}; old sees new linked {}, new sees old linked {}",
                started.elapsed(),
                to["status"],
                tn["status"],
                old["members"].as_array().unwrap().iter().any(|m| m["me"] == false && m["linked"] == true),
                new["members"].as_array().unwrap().iter().any(|m| m["me"] == false && m["linked"] == true)
            );
        }
        tokio::time::sleep(Duration::from_secs(1)).await
    }
    panic!("{label}: never linked again in three minutes")
}

fn lsof(label: &str, zerod: &Zerod) {
    let out = std::process::Command::new("lsof").args(["-nP", "-i", "-a", "-p", &zerod.pid().to_string()]).output().unwrap();
    eprintln!("lsof {label} (pid {}):\n{}", zerod.pid(), String::from_utf8_lossy(&out.stdout));
}

fn unhex(text: &str) -> [u8; 32] {
    (0..32).map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<_>>().try_into().unwrap()
}

#[tokio::test]
#[ignore]
async fn an_older_member_keeps_linking() {
    let Some(old_bin) = std::env::var_os("ZEROD_OLD").map(PathBuf::from) else {
        eprintln!("ZEROD_OLD unset: no older zerod to run");
        return;
    };
    let new_bin = PathBuf::from(env!("CARGO_BIN_EXE_zerod"));
    let root = temp_dir("mesh-versions");
    let relay = relay().await;
    let (a, b) = (start(&old_bin, &root.join("old")).await, start(&new_bin, &root.join("new")).await);
    adopt(&a, &relay.url, "versions-old").await;
    adopt(&b, &relay.url, "versions-new").await;
    for zerod in [&a, &b] {
        machines_until(&zerod.socket(), |s| s["members"][0]["mac"].is_string()).await;
    }
    let (old_mesh, new_mesh) =
        (call(&a.socket(), json!({"op": "mesh"})).await.unwrap(), call(&b.socket(), json!({"op": "mesh"})).await.unwrap());
    eprintln!("old mesh: {old_mesh}\nnew mesh: {new_mesh}");

    let (at_old, at_new) = take(&a.socket(), &b.socket(), &invite(&b.socket()).await).await;
    let (sa, sb) = (a.socket(), b.socket());
    let (took, gave) = tokio::join!(confirm(&sa, &at_old, true), confirm(&sb, &at_new, true));
    assert!(took.is_ok() && gave.is_ok(), "{took:?} {gave:?}");
    for zerod in [&a, &b] {
        machines_until(&zerod.socket(), both_linked).await;
    }
    let dialer = if old_mesh["identity"]["signing"].as_str() < new_mesh["identity"]["signing"].as_str() { "old" } else { "new" };
    eprintln!("paired and linked; the {dialer} one dials (the lower signing key)");
    lsof("old", &a);
    lsof("new", &b);
    sample("after pairing (beacons every 5s)", &a, &b, 70).await;
    let seen = call(&a.socket(), json!({"op": "machines"})).await.unwrap();
    eprintln!("old's machines: {seen}");
    assert!(seen["members"].as_array().unwrap().iter().any(|m| m["mac"] == "versions-new"), "the old has the new's reach");
    let new_phones = call(&b.socket(), json!({"op": "mesh"})).await.unwrap()["phones"].clone();
    eprintln!("new's phones (default switch): {new_phones}");
    assert_eq!(new_phones["on"], false);
    let old_status = call(&a.socket(), json!({"op": "mesh"})).await.unwrap();
    eprintln!("old's mesh: {old_status}");
    let control = old_bin == new_bin;
    assert!(control || old_status.get("phones").is_none(), "the old knows no phones");

    // The old stopped: what it kept, a copy opened with this build: it folded the new's machine/<k>/phones.
    let (old_bin, old_dir) = stop(a).await;
    let copy = root.join("old-copy");
    std::fs::create_dir_all(&copy).unwrap();
    let home = old_dir.join("zero/zerod");
    std::process::Command::new("cp").args(["-R"]).arg(home.join("mesh")).arg(&copy).status().unwrap();
    std::fs::copy(home.join("mesh.json"), copy.join("mesh.json")).unwrap();
    let opened = zerod::mesh::home::Mesh::start(&copy, zerod::vault::Vault::File(copy.join("mesh.json")));
    let node = opened.node().expect("the old's log opens");
    let new_signing = unhex(new_mesh["identity"]["signing"].as_str().unwrap());
    {
        let node = node.lock().unwrap();
        let phones = node.config.get(&node.log, &zerod::mesh::config::machine_key(&new_signing, zerod::mesh::links::PHONES));
        eprintln!("old's log, machine/<new>/phones = {:?}; members {}", phones, node.log.members().len());
        assert_eq!(phones.as_deref(), Some(&b"1"[..]));
    }

    // The old again on the same home: its log reopens, the same identity, and it links again.
    let a = start(&old_bin, &old_dir).await;
    let again = call(&a.socket(), json!({"op": "mesh"})).await.unwrap();
    eprintln!("old's mesh after restart: {again}");
    assert_eq!(again["error"], Value::Null);
    assert_eq!(again["identity"], old_mesh["identity"]);
    assert_eq!(again["members"].as_array().unwrap().len(), 2);
    relinked("after the old's restart", &a, &b).await;
    sample("after the old's restart", &a, &b, 30).await;

    // The new again, first as it was, then with the phones switch on: still off, as the old doesn't know phones.
    let (new_bin, new_dir) = stop(b).await;
    let b = start(&new_bin, &new_dir).await;
    relinked("after the new's restart", &a, &b).await;
    sample("after the new's restart", &a, &b, 15).await;
    let (new_bin, new_dir) = stop(b).await;
    std::fs::write(new_dir.join("zero/zerod/settings.json"), r#"{"mesh":{"phones":true}}"#).unwrap();
    let b = start(&new_bin, &new_dir).await;
    let phones = call(&b.socket(), json!({"op": "mesh"})).await.unwrap()["phones"].clone();
    eprintln!("new's phones (switch on): {phones}");
    if !control {
        assert_eq!(phones["on"], false);
        assert!(phones["why"].as_str().unwrap().contains("older Zero"), "{phones}");
    }
    relinked("after the new's restart (switch on)", &a, &b).await;
    sample("after the new's restart (switch on)", &a, &b, 15).await;
    for zerod in [&a, &b] {
        eprintln!("{} stderr:\n{}", zerod.bin.display(), std::fs::read_to_string(zerod.dir.join("stderr.log")).unwrap());
    }
    stop(a).await;
    stop(b).await;
}
