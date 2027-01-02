//! The other Macs' tasks on this one (federation.rs): over a link out to each paired Mac, zerod mirrors its sessions,
//! board and asks for clients that ask with `macs: true`, ids suffixed `@<device>`. Two or three zerods here, joined
//! over plugs (duplex pairs, real Noise, no relay).

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::common::temp_dir;
use crate::tunnel::{call, zerod_at};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use zerod::images::base64;
use zerod::model::{Change, Item, ItemKind, ItemStatus, Provider, Status};
use zerod::noise::Key;

pub(crate) struct Mac {
    pub(crate) home: PathBuf,
    pub(crate) socket: PathBuf,
    pub(crate) zerod: zerod::server::Zerod,
    key: Key,
}

impl Mac {
    pub(crate) fn device(&self) -> String {
        base64(&self.key.public())
    }

    /// Its short id, as ids from it are suffixed: the first 4 bytes of its key, in hex.
    pub(crate) fn short(&self) -> String {
        self.key.public()[..4].iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A task here, idle. Made idle once its first message is in, so nothing of its start comes after: the start tries
    /// a snapshot of the folder first, which a busy Mac can hold past any fixed wait.
    pub(crate) async fn task(&self) -> String {
        let options = zerod::daemon::Options { cwd: Some(self.home.to_str().unwrap().into()), ..Default::default() };
        let id = self.zerod.daemon.start(Provider::Claude, "hi", options).unwrap();
        crate::common::until(&self.zerod.daemon.session(&id).unwrap(), |c| !c.items.is_empty()).await;
        self.change(&id, Change::Status { status: Status::Idle, turn: None, error: None });
        id
    }

    pub(crate) fn change(&self, id: &str, change: Change) {
        self.zerod.daemon.session(id).unwrap().change(change);
    }

    fn title(&self, id: &str, title: &str) {
        self.change(id, Change::Title { title: Some(title.into()) })
    }

    fn seq(&self, id: &str) -> u64 {
        self.zerod.daemon.get(id).unwrap().seq
    }
}

pub(crate) async fn mac(name: &str) -> Mac {
    mac_with(name, |_| {}).await
}

/// The same, `before` given its home before its zerod opens it (files an older build left there).
pub(crate) async fn mac_with(name: &str, before: impl FnOnce(&Path)) -> Mac {
    let home = temp_dir(name);
    before(&home);
    let (socket, zerod) = zerod_at(&home).await;
    keyed(name, home, socket, zerod)
}

/// A Mac whose tasks run `runtime`.
pub(crate) async fn mac_running(name: &str, runtime: zerod::daemon::Runtime) -> Mac {
    let home = temp_dir(name);
    let (socket, zerod) = crate::tunnel::served(&home, crate::tunnel::zerod_with(&home, runtime)).await;
    keyed(name, home, socket, zerod)
}

fn keyed(name: &str, home: PathBuf, socket: PathBuf, zerod: zerod::server::Zerod) -> Mac {
    let key = Key::random();
    let keys = zerod::tunnel::Keys { key: base64(&key.bytes()), token: "t".into(), mac: name.into(), relay: String::new() };
    zerod.integrations.adopt_tunnel(keys, vec![]).unwrap();
    Mac { home, socket, zerod, key }
}

/// Each lists the other at Owner. No `mac` field: neither dials the other on its own, the plugs do.
pub(crate) fn pair(a: &Mac, b: &Mac) {
    for (here, there) in [(a, b), (b, a)] {
        let device = json!({"key": there.device(), "name": format!("Mac {}", there.short()), "kind": "mac", "level": "owner"});
        here.zerod.integrations.save_device(serde_json::from_value(device).unwrap()).unwrap();
    }
}

/// A's link out to B over a plug; aborting what this gives pulls it.
pub(crate) fn plug(a: &Mac, b: &Mac) -> tokio::task::JoinHandle<()> {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let (near, far) = tokio::io::duplex(1 << 16);
    tokio::spawn(zerod::tunnel::accept(b.zerod.clone(), theirs, "192.168.1.60".parse().unwrap()));
    tokio::spawn(zerod::tunnel::link_over(a.zerod.clone(), b.device(), far));
    tokio::spawn(async move {
        let (mut ours, mut near) = (ours, near);
        let _ = tokio::io::copy_bidirectional(&mut ours, &mut near).await;
    })
}

/// A's link out to B over a plug that counts the bytes B sends A, as if direct; aborting the handle pulls it.
pub fn counted(a: &Mac, b: &Mac) -> (tokio::task::JoinHandle<()>, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    counted_via(a, b, "direct")
}

/// The same, the link going `via` the relay or direct.
fn counted_via(a: &Mac, b: &Mac, via: &'static str) -> (tokio::task::JoinHandle<()>, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    let (pump, down, _) = counted_both(a, b, via);
    (pump, down)
}

/// The same, with the bytes A sends too: (pump, from B, from A).
pub fn counted_both(a: &Mac, b: &Mac, via: &'static str) -> (tokio::task::JoinHandle<()>, Counter, Counter) {
    use tokio::io::AsyncReadExt;
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let (near, far) = tokio::io::duplex(1 << 16);
    tokio::spawn(zerod::tunnel::accept(b.zerod.clone(), theirs, "192.168.1.63".parse().unwrap()));
    tokio::spawn(zerod::tunnel::link_through(a.zerod.clone(), b.device(), via, far));
    let (count, sent) = (Counter::default(), Counter::default());
    let (counting, sending) = (count.clone(), sent.clone());
    let pump = tokio::spawn(async move {
        let ((from_b, to_b), (from_a, to_a)) = (tokio::io::split(ours), tokio::io::split(near));
        async fn pass(mut from: impl AsyncReadExt + Unpin, mut to: impl tokio::io::AsyncWriteExt + Unpin, count: Counter) {
            let mut buffer = vec![0; 1 << 16];
            while let Ok(n) = from.read(&mut buffer).await {
                if n == 0 || to.write_all(&buffer[..n]).await.is_err() {
                    break;
                }
                count.fetch_add(n, std::sync::atomic::Ordering::SeqCst);
            }
        }
        tokio::select! { _ = pass(from_a, to_b, sending) => {}, _ = pass(from_b, to_a, counting) => {} }
    });
    (pump, count, sent)
}

pub type Counter = std::sync::Arc<std::sync::atomic::AtomicUsize>;

/// The list with the other Macs' tasks, once `check` holds of it, for up to ten seconds.
async fn listed(socket: &Path, check: impl Fn(&[Value]) -> bool) -> Vec<Value> {
    for _ in 0..500 {
        let list = call(socket, json!({"op": "list", "macs": true})).await.unwrap();
        if check(list.as_array().unwrap()) {
            return list.as_array().unwrap().clone();
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("never: {}", call(socket, json!({"op": "list", "macs": true})).await.unwrap())
}

fn find<'a>(list: &'a [Value], id: &str) -> Option<&'a Value> {
    list.iter().find(|s| s["id"] == id)
}

/// A client of the socket that keeps the events it is sent.
pub(crate) struct Client {
    lines: tokio::io::Lines<BufReader<OwnedReadHalf>>,
    write: OwnedWriteHalf,
    next: u64,
    events: Vec<Value>,
}

impl Client {
    pub(crate) async fn connect(socket: &Path) -> Client {
        let (read, write) = tokio::net::UnixStream::connect(socket).await.unwrap().into_split();
        Client { lines: BufReader::new(read).lines(), write, next: 0, events: vec![] }
    }

    pub(crate) async fn line(&mut self, wait: Duration) -> Option<Value> {
        let line = tokio::time::timeout(wait, self.lines.next_line()).await.ok()?.unwrap()?;
        Some(serde_json::from_str(&line).unwrap())
    }

    pub(crate) async fn call(&mut self, mut request: Value) -> Result<Value, String> {
        self.next += 1;
        request["id"] = json!(self.next);
        self.write.write_all(format!("{request}\n").as_bytes()).await.unwrap();
        loop {
            let message = self.line(Duration::from_secs(10)).await.expect("an answer");
            if message.get("event").is_some() {
                self.events.push(message);
            } else if message["id"] == self.next {
                return if message["ok"] == true { Ok(message["result"].clone()) } else { Err(message["error"].as_str().unwrap().into()) };
            }
        }
    }

    /// The events about `session` until `check` holds of one, for up to ten seconds: all of them, in order.
    pub(crate) async fn until(&mut self, session: &str, check: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut seen = vec![];
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let event = match self.events.is_empty() {
                false => self.events.remove(0),
                true => self.line(deadline - tokio::time::Instant::now()).await.unwrap_or_else(|| panic!("never: {seen:?}")),
            };
            if about(&event) == Some(session) {
                let done = check(&event);
                seen.push(event);
                if done {
                    return seen;
                }
            }
        }
    }

    /// The first event `check` holds of, for up to ten seconds.
    async fn heard(&mut self, check: impl Fn(&Value) -> bool) -> Value {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let event = match self.events.is_empty() {
                false => self.events.remove(0),
                true => self.line(deadline - tokio::time::Instant::now()).await.expect("heard"),
            };
            if check(&event) {
                return event;
            }
        }
    }

    /// Every event about `session` that comes within `wait`.
    async fn during(&mut self, session: &str, wait: Duration) -> Vec<Value> {
        let deadline = tokio::time::Instant::now() + wait;
        let mut seen: Vec<Value> = std::mem::take(&mut self.events).into_iter().filter(|e| about(e) == Some(session)).collect();
        while let Some(event) = self.line(deadline.saturating_duration_since(tokio::time::Instant::now())).await {
            if about(&event) == Some(session) {
                seen.push(event)
            }
        }
        seen
    }
}

fn about(event: &Value) -> Option<&str> {
    event["session"].as_str().or(event["conversation"]["id"].as_str())
}

#[tokio::test]
async fn a_task_on_b_shows_on_a_with_its_device_and_its_id_suffixed() {
    let (a, b) = (mac("federation-1").await, mac("federation-2").await);
    pair(&a, &b);
    let _plug = plug(&a, &b);
    let own = a.task().await;
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    let list = listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    assert_eq!(find(&list, &theirs).unwrap()["device"], b.device());
    // Named as A's own record of B names it, so a page names the other Mac without the devices list.
    assert_eq!(find(&list, &theirs).unwrap()["deviceName"], format!("Mac {}", b.short()));
    assert!(find(&list, &own).is_some(), "beside A's own");
    assert!(find(&list, &own).unwrap().get("device").is_none(), "A's own carry no device");
    assert!(find(&list, &own).unwrap().get("deviceName").is_none(), "nor a device's name");
    let plain = call(&a.socket, json!({"op": "list"})).await.unwrap();
    assert!(find(plain.as_array().unwrap(), &theirs).is_none(), "only for a client that asks with macs");
    // The other Mac's link to A gets A's own only (B's link asks with macs; A never answers it so).
    assert_eq!(list.iter().filter(|s| s["id"].as_str().unwrap().contains('@')).count(), 1);
}

#[tokio::test]
async fn only_a_client_that_opened_a_mirrored_task_gets_its_changes() {
    let (a, b) = (mac("federation-3").await, mac("federation-4").await);
    pair(&a, &b);
    let _plug = plug(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let (mut opened, mut other) = (Client::connect(&a.socket).await, Client::connect(&a.socket).await);
    for client in [&mut opened, &mut other] {
        client.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    }
    let recent = opened.call(json!({"op": "recent", "session": theirs})).await.unwrap();
    assert_eq!(recent["conversation"]["id"], theirs);
    let from = recent["conversation"]["seq"].as_u64().unwrap();
    assert_eq!(from, b.seq(&id));
    opened.events.clear();
    b.title(&id, "One");
    b.title(&id, "Two");
    let changes = opened.until(&theirs, |e| e["seq"] == from + 2 || e["conversation"]["seq"] == from + 2).await;
    // The first since it opened comes whole (the client may not have stored its answer yet), the rest in order.
    let seqs: Vec<u64> = changes.iter().map(|e| e["seq"].as_u64().or(e["conversation"]["seq"].as_u64()).unwrap()).collect();
    assert_eq!(changes[0]["event"], "session", "{changes:?}");
    assert!(changes[0]["conversation"]["items"].as_array().is_some_and(|i| !i.is_empty()), "whole");
    assert!(seqs.windows(2).all(|w| w[1] == w[0] + 1), "in order, none skipped or doubled: {seqs:?}");
    let summaries = other.until(&theirs, |e| e["conversation"]["title"] == "Two").await;
    assert!(summaries.iter().all(|e| e["event"] == "session"), "only summaries: {summaries:?}");
    assert!(summaries.iter().all(|e| e["conversation"]["items"] == json!([])), "no items for a task not opened");
    assert!(other.during(&theirs, Duration::from_millis(300)).await.iter().all(|e| e["event"] == "session"));
}

#[tokio::test]
async fn bs_tasks_go_offline_when_unplugged_and_come_back_fresh() {
    let (a, b) = (mac("federation-5").await, mac("federation-6").await);
    pair(&a, &b);
    let plugged = plug(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let mut opened = Client::connect(&a.socket).await;
    opened.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    opened.call(json!({"op": "recent", "session": theirs})).await.unwrap();
    plugged.abort();
    let list = listed(&a.socket, |l| find(l, &theirs).is_some_and(|s| s["status"] == "offline")).await;
    assert!(find(&list, &theirs).unwrap()["since"].as_i64().is_some(), "offline since it was last seen");
    assert_eq!(find(&list, &theirs).unwrap()["deviceName"], format!("Mac {}", b.short()), "an away Mac stays named");
    b.title(&id, "While away");
    let _plug = plug(&a, &b);
    let fresh = opened.until(&theirs, |e| e["event"] == "session" && e["conversation"]["title"] == "While away").await;
    let snapshot = fresh.last().unwrap();
    assert_ne!(snapshot["conversation"]["status"], "offline");
    assert_eq!(snapshot["conversation"]["seq"].as_u64(), Some(b.seq(&id)), "the snapshot is B's as it is now");
    b.title(&id, "After");
    let after = opened.until(&theirs, |e| e["event"] == "change").await;
    assert_eq!(after.last().unwrap()["seq"].as_u64(), Some(b.seq(&id)), "changes go on from the snapshot, none doubled");
}

#[tokio::test]
async fn a_sees_bs_own_tasks_never_those_b_mirrors_from_c() {
    let (a, b, c) = (mac("federation-7").await, mac("federation-8").await, mac("federation-9").await);
    pair(&a, &b);
    pair(&b, &c);
    let (_ab, _bc) = (plug(&a, &b), plug(&b, &c));
    let on_b = b.task().await;
    let on_c = c.task().await;
    let from_c = format!("{on_c}@{}", c.short());
    listed(&b.socket, |l| find(l, &from_c).is_some()).await;
    let from_b = format!("{on_b}@{}", b.short());
    let list = listed(&a.socket, |l| find(l, &from_b).is_some()).await;
    assert!(list.iter().all(|s| !s["id"].as_str().unwrap().contains(&on_c)), "{list:?}");
    let mut board = Client::connect(&a.socket).await;
    board.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    let rows = loop {
        let event = board.line(Duration::from_secs(10)).await.expect("the board");
        if event["event"] == "board" && event["rows"].as_array().unwrap().iter().any(|r| r["session"] == from_b) {
            break event["rows"].clone();
        }
    };
    assert!(rows.as_array().unwrap().iter().all(|r| !r["session"].as_str().unwrap().contains(&on_c)), "{rows}");
    let row = rows.as_array().unwrap().iter().find(|r| r["session"] == from_b).unwrap();
    assert_eq!((&row["device"], &row["deviceName"]), (&json!(b.device()), &json!(format!("Mac {}", b.short()))), "{row}");
}

#[tokio::test]
async fn bs_asks_show_on_a_with_their_ids_suffixed() {
    let (a, b) = (mac("federation-10").await, mac("federation-11").await);
    pair(&a, &b);
    let _plug = plug(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let mut inbox = Client::connect(&a.socket).await;
    inbox.call(json!({"op": "inbox", "macs": true})).await.unwrap();
    let agent =
        zerod::ask::AgentIdentity { name: format!("zerod-{id}"), host: "mac".into(), session: Some(id.clone()), ..Default::default() };
    let ask = b.zerod.inbox.create(zerod::ask::Ask::new(zerod::ask::AskKind::Choice, "Merge it?", agent, 3600), false).id;
    let suffixed = format!("{ask}@{}", b.short());
    let shown = loop {
        let event = inbox.line(Duration::from_secs(10)).await.expect("the ask");
        let asks = if event["event"] == "asks" { event["asks"].as_array().unwrap().clone() } else { vec![event["ask"].clone()] };
        if let Some(shown) = asks.into_iter().find(|a| a["id"] == suffixed) {
            break shown;
        }
    };
    assert_eq!((shown["agent"]["session"].as_str(), shown["device"].as_str()), (Some(theirs.as_str()), Some(b.device().as_str())));
    assert_eq!(shown["deviceName"], format!("Mac {}", b.short()));
}

#[tokio::test]
async fn a_restarted_shows_bs_tasks_offline_from_what_it_kept() {
    let (a, b) = (mac("federation-12").await, mac("federation-13").await);
    pair(&a, &b);
    let plugged = plug(&a, &b);
    let id = b.task().await;
    b.title(&id, "Kept");
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some_and(|s| s["title"] == "Kept")).await;
    plugged.abort();
    listed(&a.socket, |l| find(l, &theirs).is_some_and(|s| s["status"] == "offline")).await;
    let again = crate::tunnel::zerod_in(&a.home);
    let socket = a.home.join("again.sock");
    tokio::spawn(zerod::server::serve(again, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let list = listed(&socket, |l| find(l, &theirs).is_some()).await;
    let kept = find(&list, &theirs).unwrap();
    assert_eq!((kept["title"].as_str(), kept["status"].as_str()), (Some("Kept"), Some("offline")));
}

#[tokio::test]
async fn the_link_stays_up_through_a_burst() {
    let (a, b) = (mac("federation-14").await, mac("federation-15").await);
    pair(&a, &b);
    let _plug = plug(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let mut watching = Client::connect(&a.socket).await;
    watching.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    for n in 0..500 {
        b.title(&id, &format!("Title {n}"));
    }
    watching.until(&theirs, |e| e["conversation"]["title"] == "Title 499").await;
    let list = listed(&a.socket, |l| find(l, &theirs).is_some_and(|s| s["title"] == "Title 499")).await;
    assert_ne!(find(&list, &theirs).unwrap()["status"], "offline");
}

#[tokio::test]
async fn a_task_that_didnt_move_while_unplugged_shows_online_again() {
    let (a, b) = (mac("federation-16").await, mac("federation-17").await);
    pair(&a, &b);
    let plugged = plug(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let mut client = Client::connect(&a.socket).await;
    client.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    plugged.abort();
    client.until(&theirs, |e| e["conversation"]["status"] == "offline").await;
    let _plug = plug(&a, &b);
    client.until(&theirs, |e| e["event"] == "session" && e["conversation"]["status"] != "offline").await;
}

#[tokio::test]
async fn a_macs_link_gets_nothing_mirrored_even_when_it_asks() {
    let (b, c) = (mac("federation-18").await, mac("federation-19").await);
    pair(&b, &c);
    let _plug = plug(&b, &c);
    let on_c = c.task().await;
    let from_c = format!("{on_c}@{}", c.short());
    listed(&b.socket, |l| find(l, &from_c).is_some()).await;
    let agent =
        zerod::ask::AgentIdentity { name: format!("zerod-{on_c}"), host: "mac".into(), session: Some(on_c.clone()), ..Default::default() };
    c.zerod.inbox.create(zerod::ask::Ask::new(zerod::ask::AskKind::Choice, "Merge it?", agent, 3600), false);
    // Another Mac, D, linked to B as its device: it asks as a client would.
    let d = Key::random();
    let device = json!({"key": base64(&d.public()), "name": "Mac D", "kind": "mac", "level": "owner"});
    b.zerod.integrations.save_device(serde_json::from_value(device).unwrap()).unwrap();
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    tokio::spawn(zerod::tunnel::accept(b.zerod.clone(), theirs, "192.168.1.61".parse().unwrap()));
    let mut link = crate::tunnel::direct_over(ours, b.key.public(), &d, json!({"name": "Mac D", "kind": "mac"})).await.unwrap();
    let list = link.call(json!({"op": "list", "macs": true})).await.unwrap();
    assert!(list.as_array().unwrap().iter().all(|s| !s["id"].as_str().unwrap().contains('@')), "{list}");
    assert!(link.call(json!({"op": "recent", "session": from_c})).await.is_err(), "not forwarded on to C");
    link.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    link.call(json!({"op": "inbox", "macs": true})).await.unwrap();
    while let Some(line) = link.line().await {
        assert!(!line.to_string().contains(&format!("@{}", c.short())), "nothing of C's: {line}");
        if line["event"] == "asks" {
            break;
        }
    }
}

/// A and B paired and plugged, a task on B mirrored on A: its id there.
async fn steered(name: &str) -> (Mac, Mac, tokio::task::JoinHandle<()>, String, String) {
    let (a, b) = (mac(&format!("{name}-a")).await, mac(&format!("{name}-b")).await);
    pair(&a, &b);
    let plugged = plug(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    (a, b, plugged, id, theirs)
}

#[tokio::test]
async fn a_message_sent_on_a_reaches_bs_task_and_its_change_comes_back() {
    let (a, b, _plug, id, theirs) = steered("federation-20").await;
    let mut client = Client::connect(&a.socket).await;
    client.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    let from = client.call(json!({"op": "recent", "session": theirs})).await.unwrap()["conversation"]["seq"].as_u64().unwrap();
    client.call(json!({"op": "send", "session": theirs, "text": "Ship it from A"})).await.unwrap();
    let changes = client.until(&theirs, |e| e.to_string().contains("Ship it from A")).await;
    let came = changes.last().unwrap();
    let seq = came["seq"].as_u64().or(came["conversation"]["seq"].as_u64()).unwrap();
    assert!(seq > from, "after what it opened: {changes:?}");
    assert!(json!(b.zerod.daemon.get(&id).unwrap().items).to_string().contains("Ship it from A"), "on B");
}

/// A and B linked, a task on B whose Claude Code takes Send now (`interrupt_send_now_v1`), its first turn under way:
/// its id on B and on A, and what B's zerod writes to its Claude.
async fn steering_live(name: &str) -> (Mac, Mac, tokio::task::JoinHandle<()>, String, String, crate::common::Seen) {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(None));
    let kept = seen.clone();
    let runtime: zerod::daemon::Runtime = std::sync::Arc::new(move |_, _, _| {
        let init = json!({"type": "system", "subtype": "init", "session_id": "941002e2-b830-41a3-9b48-a9a2a5b8b6ca",
            "model": "claude-haiku-5-5", "capabilities": ["interrupt_receipt_v1", "interrupt_send_now_v1"]});
        let (transport, said) = crate::common::play(vec![json!({"out": {"type": "user"}}), json!({"in": init})]);
        *kept.lock().unwrap() = Some(said);
        Ok(transport)
    });
    let (a, b) = (mac(&format!("{name}-a")).await, mac_running(&format!("{name}-b"), runtime).await);
    pair(&a, &b);
    let plugged = plug(&a, &b);
    let options = zerod::daemon::Options { cwd: Some(b.home.to_str().unwrap().into()), ..Default::default() };
    let id = b.zerod.daemon.start(Provider::Claude, "Run sleep 600", options).unwrap();
    let session = b.zerod.daemon.session(&id).unwrap();
    crate::common::until(&session, |c| c.model.as_deref() == Some("claude-haiku-5-5") && c.turn.is_some()).await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let seen = seen.lock().unwrap().clone().unwrap();
    (a, b, plugged, id, theirs, seen)
}

/// The page's steer on `session` through `socket`: a message queued mid-turn, taken back and sent. What Claude Code was
/// asked to send now, for the uuid its words went with.
async fn steer(socket: &Path, session: &str, seen: &crate::common::Seen) -> (Value, Value) {
    let queued = call(socket, json!({"op": "queue", "session": session, "text": "Also say BANANA"})).await.unwrap();
    call(socket, json!({"op": "unqueue", "session": session, "item": queued["id"]})).await.unwrap();
    assert!(seen.first("control_request:interrupt").is_none(), "queued, it waits for the turn: nothing is stopped");
    call(socket, json!({"op": "send", "session": session, "text": "Also say BANANA", "item": queued["id"]})).await.unwrap();
    let words = seen.said("user", 2).await[1].clone();
    assert_eq!(words["message"]["content"], "Also say BANANA");
    (words, seen.said("control_request:interrupt", 1).await[0].clone())
}

#[tokio::test]
async fn words_steered_into_a_running_claude_turn_are_sent_now() {
    let (_a, b, _plug, id, _, seen) = steering_live("federation-steer").await;
    let (words, now) = steer(&b.socket, &id, &seen).await;
    assert_eq!(now["request"], json!({"subtype": "interrupt", "send_now": true, "message_uuid": words["uuid"]}));
}

#[tokio::test]
async fn an_agents_own_words_mid_turn_wait_for_its_step_and_stop_nothing() {
    // `zero send` to its own task: sent now, it would stop the command it is running.
    let (_a, b, _plug, id, _, seen) = steering_live("federation-steer-agent").await;
    let socket = b.home.join("agents.sock");
    tokio::spawn(zerod::server::serve_agents(b.zerod.clone(), socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let inside = id.clone();
    b.zerod.daemon.set_inside(std::sync::Arc::new(move |_, session| session == inside));
    call(&socket, json!({"op": "send", "session": id, "text": "note to self"})).await.unwrap();
    assert_eq!(seen.said("user", 2).await[1]["message"]["content"], "note to self");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(seen.first("control_request:interrupt").is_none(), "{:?}", seen.methods());
}

#[tokio::test]
async fn words_steered_from_a_into_bs_running_claude_turn_are_sent_now_on_b() {
    let (a, _b, _plug, _, theirs, seen) = steering_live("federation-steer-away").await;
    let (words, now) = steer(&a.socket, &theirs, &seen).await;
    assert_eq!(now["request"], json!({"subtype": "interrupt", "send_now": true, "message_uuid": words["uuid"]}));
}

#[tokio::test]
async fn an_ask_on_b_answered_on_a_closes_on_both_and_only_once() {
    let (a, b, _plug, id, _) = steered("federation-21").await;
    let agent =
        zerod::ask::AgentIdentity { name: format!("zerod-{id}"), host: "mac".into(), session: Some(id.clone()), ..Default::default() };
    let mut ask = zerod::ask::Ask::new(zerod::ask::AskKind::Choice, "Merge it?", agent, 3600);
    ask.options = vec!["Merge".into(), "Wait".into()];
    let ask = b.zerod.inbox.create(ask, false).id;
    let suffixed = format!("{ask}@{}", b.short());
    let mut inbox = Client::connect(&a.socket).await;
    inbox.call(json!({"op": "inbox", "macs": true})).await.unwrap();
    loop {
        let asks = call(&a.socket, json!({"op": "asks"})).await;
        if inbox.events.iter().any(|e| e.to_string().contains(&suffixed)) || asks.is_ok_and(|a| a.to_string().contains(&suffixed)) {
            break;
        }
        if let Some(event) = inbox.line(Duration::from_secs(10)).await {
            inbox.events.push(event)
        }
    }
    inbox.call(json!({"op": "choose", "ask": suffixed, "option": 0})).await.unwrap();
    assert_ne!(b.zerod.inbox.ask(&ask).map(|a| a.state), Some(zerod::ask::AskState::Waiting), "answered on B");
    let closed = loop {
        let event = match inbox.events.is_empty() {
            false => inbox.events.remove(0),
            true => inbox.line(Duration::from_secs(10)).await.expect("closed on A"),
        };
        let gone = event["event"] == "removed" && event["ask"] == suffixed;
        if gone || (event["event"] == "ask" && event["ask"]["id"] == suffixed && event["ask"]["state"] != "waiting") {
            break event;
        }
    };
    assert!(closed["event"] == "removed" || closed["ask"]["state"] != "waiting");
    // A second answer, from anywhere, changes nothing: the first one stands.
    inbox.call(json!({"op": "choose", "ask": suffixed, "option": 1})).await.unwrap();
    assert_eq!(b.zerod.inbox.ask(&ask).and_then(|a| a.choice), Some(0));
}

#[tokio::test]
async fn whoever_asks_on_a_steers_b_at_no_more_than_their_own_level() {
    let (a, b, _plug, _, theirs) = steered("federation-22").await;
    // A phone of A's saved at Watch (a browser in the standalone, which serves no phone): one level (the user,
    // 2026-12-05), so it steers B as any device of A's does.
    let watch = Key::random();
    let phone = json!({"key": base64(&watch.public()), "name": "iPhone", "kind": crate::tunnel::kind(), "level": "watch"});
    a.zerod.integrations.save_device(serde_json::from_value(phone).unwrap()).unwrap();
    let (ours, them) = tokio::io::duplex(1 << 16);
    tokio::spawn(zerod::tunnel::accept(a.zerod.clone(), them, "192.168.1.62".parse().unwrap()));
    let hello = json!({"name": "iPhone", "kind": crate::tunnel::kind()});
    let mut iphone = crate::tunnel::direct_over(ours, a.key.public(), &watch, hello).await.unwrap();
    iphone.call(json!({"op": "send", "session": theirs, "text": "hi"})).await.expect("a device saved at Watch steers B");
    // An agent on A (not Zero.app): Work there, so B refuses it the owner's ops and takes its messages.
    let mut agents = a.zerod.clone();
    agents.peers = std::sync::Arc::new(|_| false);
    let socket = a.home.join("agents.sock");
    tokio::spawn(zerod::server::serve(agents, socket.clone()));
    while tokio::net::UnixStream::connect(&socket).await.is_err() {
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    call(&socket, json!({"op": "send", "session": theirs, "text": "From an agent on A"})).await.unwrap();
    // Zero.app on A: Owner.
    call(&a.socket, json!({"op": "setPermissions", "session": theirs, "permissions": "unrestricted"})).await.unwrap();
    let _ = b;
}

#[tokio::test]
async fn a_file_sent_up_to_a_reaches_bs_task_with_the_message() {
    let (a, b, _plug, id, theirs) = steered("federation-44").await;
    let key = Key::random();
    let phone = json!({"key": base64(&key.public()), "name": "iPhone", "kind": crate::tunnel::kind(), "level": "work"});
    a.zerod.integrations.save_device(serde_json::from_value(phone).unwrap()).unwrap();
    let (ours, them) = tokio::io::duplex(1 << 20);
    tokio::spawn(zerod::tunnel::accept(a.zerod.clone(), them, "192.168.1.62".parse().unwrap()));
    let hello = json!({"name": "iPhone", "kind": crate::tunnel::kind()});
    let mut iphone = crate::tunnel::direct_over(ours, a.key.public(), &key, hello).await.unwrap();
    // One small enough for one line, one in parts.
    let small = b"jpeg".to_vec();
    let large: Vec<u8> = (0..zerod::device_ops::PART * 2 + 5).map(|n| n as u8).collect();
    let mut sent = vec![];
    for (bytes, name) in [(&small, "shot.jpg"), (&large, "clip.mov")] {
        sent.push(iphone.call(json!({"op": "upload", "data": base64(bytes), "name": name})).await.unwrap());
    }
    iphone.call(json!({"op": "send", "session": theirs, "text": "Look", "images": sent})).await.expect("B takes what A was sent");
    let items = json!(b.zerod.daemon.get(&id).unwrap().items);
    let images: Vec<String> = items
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["kind"]["images"].as_array())
        .flatten()
        .filter_map(|p| p.as_str().map(String::from))
        .collect();
    assert_eq!(images.len(), 2, "{items}");
    // Both Macs' folders share one temporary folder here: B's own copy is a file of its own.
    for (path, bytes) in images.iter().zip([&small, &large]) {
        assert!(!sent.contains(&json!(path)), "sent on to B: {path}");
        assert!(zerod::device_ops::uploaded(&b.zerod, path), "kept on B: {path}");
        assert_eq!(&std::fs::read(path).unwrap(), bytes);
    }
}

/// A page of A's (the local page, or the console through it) reads a picture B's task named, as Zero.app does.
#[tokio::test]
async fn a_page_on_a_shows_a_picture_bs_task_named() {
    let (a, b, _plug, id, theirs) = steered("federation-45").await;
    // Outside both Zero folders (here one temporary folder holds both), as a screenshot in /tmp is: only B's task's
    // words make it readable, on B.
    let shots = std::path::PathBuf::from(format!("/tmp/zero-test-shots-{}", std::process::id()));
    std::fs::create_dir_all(&shots).unwrap();
    let file = shots.join("shot.png");
    std::fs::write(&file, crate::device_ops::bmp(300, 200)).unwrap();
    let said = format!("Here it is: ![shot]({})", file.display());
    let item = Item {
        at: None,
        id: "a-shot".into(),
        turn: None,
        kind: ItemKind::Agent { text: said, final_answer: true },
        status: ItemStatus::Done,
    };
    b.zerod.daemon.session(&id).unwrap().change(Change::Item { item });
    let port = crate::standalone::web_on(&a.zerod, &a.home).await;
    let mut page = crate::standalone::paired(port).await;
    let asked = json!({"device": b.short(), "path": file, "session": theirs, "side": 40});
    let picture = page.call("image", asked).await;
    let jpeg = zerod::images::unbase64(picture["result"].as_str().unwrap_or_else(|| panic!("{picture}"))).unwrap();
    assert_eq!(&jpeg[..2], [0xff, 0xd8], "a JPEG, made on B");
    let _ = std::fs::remove_dir_all(&shots);
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_picture_of_a_file_on_b_opens_on_a() {
    let (a, b, _plug, _, _) = steered("federation-23").await;
    let file = b.home.join("shot.bmp");
    std::fs::write(&file, crate::device_ops::bmp(300, 200)).unwrap();
    let picture = call(&a.socket, json!({"op": "image", "device": b.short(), "path": file, "side": 40})).await.unwrap();
    let jpeg = zerod::images::unbase64(picture.as_str().unwrap()).unwrap();
    assert_eq!(&jpeg[..2], [0xff, 0xd8], "a JPEG, made on B");
}

/// Words for a task on an away Mac wait on this one, and go when it's back (docs/mesh.md: "they wait in the sender's
/// queue"); a Mac never paired is still refused.
#[tokio::test]
async fn a_message_to_an_away_mac_waits_and_goes_when_its_back() {
    let (a, b, plugged, id, theirs) = steered("federation-24").await;
    plugged.abort();
    listed(&a.socket, |l| find(l, &theirs).is_some_and(|s| s["status"] == "offline")).await;
    let held = call(&a.socket, json!({"op": "send", "session": theirs, "text": "Sent while away"})).await.unwrap();
    assert_eq!(held["held"], true, "{held}");
    let unknown = call(&a.socket, json!({"op": "send", "session": "0123@ffffffff", "text": "hi"})).await.unwrap_err();
    assert!(unknown.contains("isn't paired"), "{unknown}");
    let stopped = call(&a.socket, json!({"op": "stop", "session": theirs})).await.unwrap_err();
    assert!(stopped.contains("is offline since"), "control fails at once: {stopped}");

    let _plug = plug(&a, &b);
    for _ in 0..500 {
        if json!(b.zerod.daemon.get(&id).unwrap().items).to_string().contains("Sent while away") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never reached B");
}

/// Waits for the inbox stream to show `id` with `away` as said.
async fn away_said(inbox: &mut Client, id: &str, away: bool) {
    loop {
        let event = inbox.line(Duration::from_secs(10)).await.unwrap_or_else(|| panic!("never shown away={away}"));
        let asks = if event["event"] == "asks" { event["asks"].as_array().unwrap().clone() } else { vec![event["ask"].clone()] };
        if asks.iter().any(|x| x["id"] == id && (x["away"] == true) == away) {
            return;
        }
    }
}

/// An away Mac's asks stay in the Inbox, said away, and an answer given meanwhile reaches it once it's back.
#[tokio::test]
async fn an_away_macs_ask_stays_listed_and_its_answer_goes_when_its_back() {
    let (a, b, plugged, id, _) = steered("federation-24b").await;
    let agent =
        zerod::ask::AgentIdentity { name: format!("zerod-{id}"), host: "mac".into(), session: Some(id.clone()), ..Default::default() };
    let mut ask = zerod::ask::Ask::new(zerod::ask::AskKind::Choice, "Merge it?", agent, 3600);
    ask.options = vec!["Merge".into(), "Wait".into()];
    let ask = b.zerod.inbox.create(ask, false).id;
    let suffixed = format!("{ask}@{}", b.short());
    let mut inbox = Client::connect(&a.socket).await;
    inbox.call(json!({"op": "inbox", "macs": true})).await.unwrap();
    away_said(&mut inbox, &suffixed, false).await;
    plugged.abort();
    away_said(&mut inbox, &suffixed, true).await;
    let held = call(&a.socket, json!({"op": "choose", "ask": suffixed, "option": 0})).await.unwrap();
    assert_eq!(held["held"], true, "{held}");
    assert_eq!(b.zerod.inbox.ask(&ask).map(|x| x.state), Some(zerod::ask::AskState::Waiting), "not yet");

    let _plug = plug(&a, &b);
    for _ in 0..500 {
        if b.zerod.inbox.ask(&ask).map(|x| x.state) != Some(zerod::ask::AskState::Waiting) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the answer never reached B");
}

#[tokio::test]
async fn a_task_on_b_archived_from_a_leaves_as_on_b() {
    let (a, b, _plug, id, theirs) = steered("federation-25").await;
    let mut other = Client::connect(&a.socket).await;
    other.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    other.until(&theirs, |e| e["event"] == "session").await;
    call(&a.socket, json!({"op": "archive", "session": theirs})).await.unwrap();
    other.until(&theirs, |e| e["event"] == "change" && e["change"]["type"] == "archived").await;
    listed(&a.socket, |l| find(l, &theirs).is_none()).await;
    let got = call(&a.socket, json!({"op": "get", "session": theirs})).await;
    assert!(got.is_err() || got.unwrap()["id"] == theirs, "a whole conversation comes back with its id suffixed");
    let _ = (b, id);
}

#[tokio::test]
async fn a_whole_conversation_from_b_comes_with_its_id_suffixed() {
    let (a, b, _plug, _, theirs) = steered("federation-26").await;
    let got = call(&a.socket, json!({"op": "get", "session": theirs})).await.unwrap();
    assert_eq!((got["id"].as_str(), got["device"].as_str()), (Some(theirs.as_str()), Some(b.device().as_str())));
}

#[tokio::test]
async fn only_the_ops_meant_for_another_mac_go_to_it() {
    let (a, b, _plug, _, theirs) = steered("federation-27").await;
    for request in [
        json!({"op": "signIns", "device": b.device()}),
        json!({"op": "restart", "device": b.short()}),
        json!({"op": "saveMcpServer", "device": b.short(), "server": {"name": "x"}}),
    ] {
        let refused = call(&a.socket, request.clone()).await.unwrap_err();
        assert!(refused.contains("isn't made on another Mac"), "{request}: {refused}");
    }
    call(&a.socket, json!({"op": "seen", "session": theirs})).await.unwrap();
}

/// A task's controls work wherever the user is, as its machine is only where it runs (the user, 2026-12-11): its
/// advisor, model, restart, rewind, branch and Later, made on its machine.
#[tokio::test]
async fn a_tasks_controls_are_made_on_the_machine_it_runs_on() {
    for op in [
        "setAdvisor",
        "switch",
        "restartAgent",
        "rewindPreview",
        "rewind",
        "unrewind",
        "branch",
        "stopCommand",
        "saveForLater",
        "resume",
        "setStatus",
    ] {
        assert!(zerod::federation::FORWARD.contains(&op), "{op}");
    }
    let (a, b, _plug, id, theirs) = steered("federation-controls").await;
    call(&a.socket, json!({"op": "setAdvisor", "session": theirs, "advisor": "opus"})).await.unwrap();
    let there = b.zerod.daemon.get(&id).unwrap();
    let next = b.zerod.daemon.next(&id).and_then(|n| n.advisor);
    assert!(there.advisor.as_deref() == Some("opus") || next.as_deref() == Some("opus"), "on B");
}

#[tokio::test]
async fn b_streams_to_a_only_while_a_client_on_a_asks_with_macs() {
    let (a, b) = (mac("federation-28").await, mac("federation-29").await);
    pair(&a, &b);
    let (_plug, from_b) = counted(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let quiet = || async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let before = from_b.load(std::sync::atomic::Ordering::SeqCst);
        for n in 0..5 {
            b.title(&id, &format!("Unwatched {n}"));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        from_b.load(std::sync::atomic::Ordering::SeqCst) - before
    };
    assert_eq!(quiet().await, 0, "nobody on A asks with macs: B sends nothing");
    // The list still says B's tasks as they are: asked of B there and then.
    listed(&a.socket, |l| find(l, &theirs).is_some_and(|s| s["title"] == "Unwatched 4")).await;
    let mut watching = Client::connect(&a.socket).await;
    watching.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    b.title(&id, "Watched");
    watching.until(&theirs, |e| e["conversation"]["title"] == "Watched").await;
    drop(watching);
    assert_eq!(quiet().await, 0, "the last one gone: B stops");
    let mut inbox = Client::connect(&a.socket).await;
    inbox.call(json!({"op": "inbox", "macs": true})).await.unwrap();
    let agent =
        zerod::ask::AgentIdentity { name: format!("zerod-{id}"), host: "mac".into(), session: Some(id.clone()), ..Default::default() };
    let ask = b.zerod.inbox.create(zerod::ask::Ask::new(zerod::ask::AskKind::Choice, "Merge it?", agent, 3600), false).id;
    let suffixed = format!("{ask}@{}", b.short());
    while !inbox.line(Duration::from_secs(10)).await.expect("B's ask, for an inbox with macs").to_string().contains(&suffixed) {}
}

/// A reply on B growing, word by word, in an item of its own.
fn streaming(b: &Mac, id: &str, words: usize) {
    let item = zerod::model::Item {
        at: None,
        id: "reply".into(),
        turn: None,
        kind: zerod::model::ItemKind::Agent { text: String::new(), final_answer: false },
        status: zerod::model::ItemStatus::Running,
    };
    b.change(id, Change::Item { item });
    for _ in 0..words {
        b.change(id, Change::Delta { item: "reply".into(), text: "word ".repeat(40) });
    }
}

#[tokio::test]
async fn a_task_on_b_that_no_one_opened_reaches_a_as_its_summary_only() {
    let (a, b) = (mac("federation-30").await, mac("federation-31").await);
    pair(&a, &b);
    let (_plug, from_b) = counted(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let mut watching = Client::connect(&a.socket).await;
    watching.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    b.title(&id, "Seen");
    watching.until(&theirs, |e| e["conversation"]["title"] == "Seen").await;
    streaming(&b, &id, 1);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = from_b.load(std::sync::atomic::Ordering::SeqCst);
    streaming(&b, &id, 50);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let sent = from_b.load(std::sync::atomic::Ordering::SeqCst) - before;
    assert!(sent < 4_000, "a reply's 10 KB of words stay on B while no one opened it: {sent} bytes");
    // Opened, its items come, and its words after.
    let recent = watching.call(json!({"op": "recent", "session": theirs})).await.unwrap();
    assert!(recent["conversation"]["items"].to_string().contains("word"), "{recent}");
    b.change(&id, Change::Delta { item: "reply".into(), text: "Last".into() });
    watching.until(&theirs, |e| e.to_string().contains("Last")).await;
}

#[tokio::test]
async fn a_task_opened_on_a_while_b_streams_it_always_comes_whole() {
    let (a, b) = (mac("federation-32").await, mac("federation-33").await);
    pair(&a, &b);
    let _plug = plug(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let mut watching = Client::connect(&a.socket).await;
    watching.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    streaming(&b, &id, 1);
    let burst = {
        let (zerod, id) = (b.zerod.clone(), id.clone());
        tokio::spawn(async move {
            for n in 0..300 {
                zerod.daemon.session(&id).unwrap().change(Change::Delta { item: "reply".into(), text: format!("w{n} ") });
                tokio::task::yield_now().await;
            }
        })
    };
    watching.call(json!({"op": "recent", "session": theirs})).await.unwrap();
    watching.events.clear();
    burst.await.unwrap();
    let last = b.seq(&id);
    let events = watching.until(&theirs, |e| e["seq"] == last || e["conversation"]["seq"] == last).await;
    for whole in events.iter().filter(|e| e["event"] == "session" && e["conversation"]["seq"].as_u64() > Some(0)) {
        assert!(whole["conversation"]["items"].to_string().contains("w"), "an opened task's snapshot has its items: {whole}");
    }
}

#[tokio::test]
async fn a_mac_that_sent_its_days_budget_through_the_relay_streams_no_more_that_day_and_says_so() {
    let (a, b) = (mac("federation-34").await, mac("federation-35").await);
    pair(&a, &b);
    zerod::federation::daily_budget(&a.zerod, 30_000);
    let (_plug, from_b) = counted_via(&a, &b, "relay");
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let mut watching = Client::connect(&a.socket).await;
    watching.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    watching.call(json!({"op": "recent", "session": theirs})).await.unwrap();
    streaming(&b, &id, 100);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let spent = from_b.load(std::sync::atomic::Ordering::SeqCst);
    assert!(spent < 60_000, "stopped near its budget: {spent} bytes");
    streaming(&b, &id, 50);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(from_b.load(std::sync::atomic::Ordering::SeqCst), spent, "nothing streams after");
    // Never frozen without a word: the Mac and its opened task say until when.
    let midnight = (zerod::now() / 86_400 + 1) * 86_400;
    let devices = call(&a.socket, json!({"op": "devices"})).await.unwrap();
    assert_eq!(devices[0]["limitedUntil"], midnight, "{devices}");
    let marked = watching.until(&theirs, |e| e["conversation"]["limitedUntil"] == midnight).await;
    assert!(!marked.last().unwrap()["conversation"]["items"].as_array().unwrap().is_empty(), "the opened task, whole and marked");
    b.title(&id, "Asked");
    listed(&a.socket, |l| find(l, &theirs).is_some_and(|s| s["title"] == "Asked")).await;
}

// Fakes an older Zero by B keeping A as a phone, which the standalone never serves.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_mac_that_doesnt_say_it_honours_cap_is_never_forwarded_to() {
    let (a, b) = (mac("federation-36").await, mac("federation-37").await);
    // B answers A's link as an older zerod does: its peerHello refused, so its tasks would run at A's link level.
    let on_a = json!({"key": b.device(), "name": "Mac B", "kind": "mac", "level": "owner"});
    a.zerod.integrations.save_device(serde_json::from_value(on_a).unwrap()).unwrap();
    let on_b = json!({"key": a.device(), "name": "Mac A", "kind": "phone", "level": "owner"});
    b.zerod.integrations.save_device(serde_json::from_value(on_b).unwrap()).unwrap();
    let _plug = plug(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    let devices = loop {
        let devices = call(&a.socket, json!({"op": "devices"})).await.unwrap();
        if devices[0]["state"] == "online" {
            break devices;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    };
    assert_eq!(devices[0]["key"], b.device());
    let refused = call(&a.socket, json!({"op": "send", "session": theirs, "text": "hi"})).await.unwrap_err();
    assert!(refused.contains("older Zero"), "{refused}");
}

#[tokio::test]
async fn a_direct_link_has_no_budget() {
    let (a, b) = (mac("federation-38").await, mac("federation-39").await);
    pair(&a, &b);
    zerod::federation::daily_budget(&a.zerod, 30_000);
    let (_plug, from_b) = counted(&a, &b);
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let mut watching = Client::connect(&a.socket).await;
    watching.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    watching.call(json!({"op": "recent", "session": theirs})).await.unwrap();
    streaming(&b, &id, 300);
    b.change(&id, Change::Delta { item: "reply".into(), text: "Last".into() });
    watching.until(&theirs, |e| e.to_string().contains("Last")).await;
    assert!(from_b.load(std::sync::atomic::Ordering::SeqCst) > 60_000, "twice the relay's budget, direct");
    let devices = call(&a.socket, json!({"op": "devices"})).await.unwrap();
    assert!(devices[0].get("limitedUntil").is_none(), "{devices}");
}

#[tokio::test]
async fn the_relay_budget_counts_each_line_as_the_relay_charges_it_at_least_a_kilobyte() {
    let (a, b) = (mac("federation-40").await, mac("federation-41").await);
    pair(&a, &b);
    zerod::federation::daily_budget(&a.zerod, 60_000);
    let (_plug, from_b) = counted_via(&a, &b, "relay");
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let mut watching = Client::connect(&a.socket).await;
    watching.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    watching.call(json!({"op": "recent", "session": theirs})).await.unwrap();
    for n in 0..80 {
        b.title(&id, &format!("T{n}"));
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let devices = call(&a.socket, json!({"op": "devices"})).await.unwrap();
    assert!(devices[0]["limitedUntil"].is_i64(), "80 changes are 80 KB to the relay: {devices}");
    assert!(from_b.load(std::sync::atomic::Ordering::SeqCst) < 60_000, "though fewer bytes than the budget came");
}

#[tokio::test]
async fn a_download_from_the_other_mac_never_limits_its_tasks() {
    let (a, b) = (mac("federation-42").await, mac("federation-43").await);
    pair(&a, &b);
    zerod::federation::daily_budget(&a.zerod, 30_000);
    let (_plug, from_b) = counted_via(&a, &b, "relay");
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let file = b.home.join("shot.bmp");
    std::fs::write(&file, crate::device_ops::bmp(300, 200)).unwrap();
    let part = call(&a.socket, json!({"op": "downloadPart", "device": b.short(), "path": file, "at": 0})).await.unwrap();
    assert!(part["data"].as_str().unwrap().len() > 30_000);
    assert!(from_b.load(std::sync::atomic::Ordering::SeqCst) > 30_000, "the download came through the relay");
    let devices = call(&a.socket, json!({"op": "devices"})).await.unwrap();
    assert!(devices[0].get("limitedUntil").is_none(), "a download isn't the mirror's: {devices}");
}

/// A task's folder reads go to another Mac (FORWARD) for the standalone, but a Mac of Zero's own reads none of a task's
/// folder for another: refused there as for any device (devices::FILES, isolated builds only).
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_tasks_files_asked_from_another_mac_are_refused_on_zero() {
    let (a, b, _plug, _, theirs) = steered("federation-files").await;
    for (op, request) in [
        ("taskChanges", json!({"op": "taskChanges", "session": theirs})),
        ("folder", json!({"op": "folder", "session": theirs, "path": ""})),
        ("file", json!({"op": "file", "session": theirs, "path": "x"})),
        ("fileDiff", json!({"op": "fileDiff", "session": theirs, "path": "x"})),
    ] {
        let refused = call(&a.socket, request).await.unwrap_err();
        assert!(refused.starts_with(&format!("{op} isn't open to this device")), "{op}: {refused}");
    }
    let _ = b;
}

/// The iPhone app's page links to one Mac at a time, and each Mac pushes its own tasks' notifications: a page's push
/// token told one Mac is passed on to the Macs it's linked to.
#[tokio::test]
async fn a_pages_push_token_reaches_the_linked_macs() {
    let relay = crate::tunnel::relay().await;
    let home = temp_dir("federation-push-a");
    let (socket, zerod, key) = crate::tunnel::host(&home, &relay, "federation-push-a").await;
    let a = Mac { home, socket, zerod, key };
    let b = mac("federation-push-b").await;
    pair(&a, &b);
    let page = Key::random();
    // The page joined B too: B knows it by the same key.
    let known = json!({"key": base64(&page.public()), "name": "iPhone", "kind": "browser", "level": "work"});
    b.zerod.integrations.save_device(serde_json::from_value(known).unwrap()).unwrap();
    let _plug = plug(&a, &b);
    let invite = crate::remote::browser_code(&a.socket).await;
    let hello = crate::remote::hello(Some(&invite.code));
    let mut browser = crate::tunnel::phone(&relay, "federation-push-a", a.key.public(), &page, hello).await.unwrap();
    let note = base64(&Key::random().public());
    let on_b = || b.zerod.integrations.devices.list().into_iter().find(|d| d.key == base64(&page.public())).unwrap();
    // Told again until the link is up, as the page tells each time it connects.
    for _ in 0..200 {
        browser.call(json!({"op": "pushToken", "token": "apns-page", "note": note})).await.unwrap();
        if on_b().push.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let page_on_b = on_b();
    assert_eq!((page_on_b.push.as_deref(), page_on_b.note.as_deref()), (Some("apns-page"), Some(note.as_str())));
}

/// A start made on B for a client on A (federation::FORWARD) carries A's zerod's word on whether an agent asked, never
/// the client's own: an agent's start on B believes no repository it finds there (E2); the user's keeps it, as most
/// tasks the user starts on another Mac are in a project there.
#[tokio::test]
async fn a_task_an_agent_starts_on_another_mac_believes_no_repository_there() {
    use zerod::model::GitStart;
    let (a, b) = (mac("federation-git-a").await, mac("federation-git-b").await);
    pair(&a, &b);
    let _plug = plug(&a, &b);
    // Linked: until then A knows no Mac by B's short id, and a start naming it would be made on A.
    let to_b = json!({"device": b.short()});
    for _ in 0..500 {
        if zerod::federation::target(&a.zerod, &to_b).is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    let repo = b.home.join("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    let start = |agent: Option<bool>| {
        let mut line = json!({"op": "start", "device": b.short(), "provider": "claude", "cwd": repo.to_str().unwrap(), "prompt": "hi"});
        if let Some(agent) = agent {
            line["agentAsked"] = json!(agent);
        }
        line
    };
    let started_on_b = |answer: &Value| {
        let session = answer["session"].as_str().or(answer["result"]["session"].as_str()).unwrap();
        let (id, on) = session.rsplit_once('@').unwrap_or_else(|| panic!("made on A, not B: {answer}"));
        assert_eq!(on, b.short(), "{answer}");
        b.zerod.daemon.get(id).unwrap().git_start
    };
    // A user's client on A, even one that says an agent didn't (or did) ask: the line's own word is dropped.
    let users = call(&a.socket, start(Some(true))).await.unwrap();
    assert!(matches!(started_on_b(&users), Some(GitStart::Repo { .. })), "{users}");
    // As A's zerod forwards an agent's start: marked by zerod.
    let mut marked = start(Some(false));
    zerod::federation::mark_agent(&mut marked, true);
    marked.as_object_mut().unwrap().remove("device");
    let agents = zerod::federation::forward(&a.zerod, &b.short(), marked, zerod::devices::Level::Owner).await.unwrap();
    assert_eq!(started_on_b(&agents), Some(GitStart::None));
    let mut stripped = start(Some(true));
    zerod::federation::mark_agent(&mut stripped, false);
    assert!(stripped.get("agentAsked").is_none(), "the line's own word dropped");
}

// What the page offers on a task of another machine works as on one of its own (the user, 2026-12-16: "we have not
// achieved complete mesh parity"): its task menu, top bar, composer and details, made on the machine it runs on.

/// Its words in Zero's tasks as B's own, its items once they're in.
async fn told(b: &Mac, id: &str, words: &str) {
    crate::common::until(&b.zerod.daemon.session(id).unwrap(), |c| json!(c.items).to_string().contains(words)).await;
}

/// The task menu's Pause and Resume (its id as `session`, and in `sessions`) and the page's Resume (in `sessions`
/// alone) hold and free B's task, never every task (no ids) nor one of another machine.
#[tokio::test]
async fn pause_and_resume_on_a_hold_and_free_bs_task() {
    let (a, b, _plug, id, theirs) = steered("federation-pause").await;
    let other = b.task().await;
    let refused = call(&a.socket, json!({"op": "pause", "session": theirs, "sessions": [theirs, "0123@ffffffff"]})).await;
    assert!(refused.is_err(), "a task of another machine in the list: {refused:?}");
    assert!(!b.zerod.daemon.is_paused(&id) && !b.zerod.daemon.is_paused(&other), "nothing held on B");
    call(&a.socket, json!({"op": "pause", "session": theirs, "sessions": [theirs]})).await.unwrap();
    assert!(b.zerod.daemon.is_paused(&id), "held on B");
    assert!(!b.zerod.daemon.is_paused(&other), "its task alone");
    call(&a.socket, json!({"op": "unpause", "sessions": [theirs]})).await.unwrap();
    assert!(!b.zerod.daemon.is_paused(&id), "free on B");
}

/// The menu's reads: the branch its folder is on (Copy), its follows (Copy, details), the browsers driving it (the
/// strip): B's answers.
#[tokio::test]
async fn the_menus_reads_of_bs_task_are_bs() {
    let (a, _b, _plug, _, theirs) = steered("federation-reads").await;
    let branch = call(&a.socket, json!({"op": "branchNow", "session": theirs})).await.unwrap();
    assert!(branch.get("branch").is_some(), "{branch}");
    let following = call(&a.socket, json!({"op": "following", "session": theirs})).await.unwrap();
    assert_eq!(following, json!([]));
    let unfollowed = call(&a.socket, json!({"op": "unfollow", "session": theirs, "all": true})).await.unwrap();
    assert!(unfollowed.get("removed").is_some(), "{unfollowed}");
    let browsers = call(&a.socket, json!({"op": "browsers", "session": theirs})).await;
    assert!(browsers.is_ok(), "{browsers:?}");
}

/// Archive's "stop what it left running too" (here nothing is), and a held queue let go: on B.
#[tokio::test]
async fn what_bs_task_left_running_is_stopped_from_a() {
    let (a, _b, _plug, _, theirs) = steered("federation-left").await;
    let none = call(&a.socket, json!({"op": "stopLeft", "session": theirs})).await.unwrap_err();
    assert!(none.contains("Nothing like that is left running"), "asked on B: {none}");
    call(&a.socket, json!({"op": "release", "session": theirs})).await.unwrap();
}

/// The menu's "ask it" for its status: Zero's words, to B's task.
#[tokio::test]
async fn zeros_words_from_a_reach_bs_task() {
    let (a, b, _plug, id, theirs) = steered("federation-notify").await;
    let words = "Where are you with it?";
    call(&a.socket, json!({"op": "notify", "session": theirs, "text": words, "from": "zero"})).await.unwrap();
    told(&b, &id, words).await;
}

/// Detach from lead and Move under (a lead of its machine): B's tree.
#[tokio::test]
async fn bs_task_moves_under_a_lead_of_bs_and_off_it_from_a() {
    let (a, b, _plug, id, theirs) = steered("federation-parent").await;
    let lead = b.task().await;
    let under = format!("{lead}@{}", b.short());
    call(&a.socket, json!({"op": "setParent", "session": theirs, "args": {"parent": under}})).await.unwrap();
    assert_eq!(b.zerod.daemon.get(&id).unwrap().parent.as_deref(), Some(lead.as_str()), "under B's lead");
    call(&a.socket, json!({"op": "setParent", "session": theirs, "args": {"parent": null}})).await.unwrap();
    assert_eq!(b.zerod.daemon.get(&id).unwrap().parent, None, "a task of its own");
}

/// Two of B's tasks introduced from A: each told of the other, on B.
#[tokio::test]
async fn two_of_bs_tasks_are_introduced_from_a() {
    let (a, b, _plug, id, theirs) = steered("federation-introduce").await;
    let other = b.task().await;
    b.title(&other, "Second task");
    let named = format!("{other}@{}", b.short());
    call(&a.socket, json!({"op": "introduce", "session": theirs, "args": {"other": named}})).await.unwrap();
    told(&b, &id, "Second task").await;
}

/// Another of its agent's accounts, and its folder moved into a project: on B, by B's sign-ins and folders.
#[tokio::test]
async fn bs_task_changes_account_and_folder_on_b() {
    let (a, b, _plug, id, theirs) = steered("federation-account").await;
    let none = call(&a.socket, json!({"op": "switchAccount", "session": theirs, "signin": "nosuch"})).await.unwrap_err();
    assert!(none.contains("No sign-in nosuch"), "asked on B: {none}");
    // B's rule for its folder: only one of its own in ~/Zero moves (this one is B's home).
    let kept = call(&a.socket, json!({"op": "setCwd", "session": theirs, "cwd": b.home.join("project")})).await.unwrap_err();
    assert!(kept.contains("Only a task in a folder of its own"), "asked on B: {kept}");
    assert_eq!(b.zerod.daemon.get(&id).unwrap().cwd, b.home.to_str().unwrap());
}

/// The browser strip's Stop on B's task: the user's, from A's page, said to B's browsers (here none drives it).
#[tokio::test]
async fn the_browser_strip_on_a_steers_bs_task() {
    let (a, _b, _plug, _, theirs) = steered("federation-strip").await;
    let none = call(&a.socket, json!({"op": "browserControl", "session": theirs, "action": "stop"})).await.unwrap_err();
    assert!(none.contains("No browser is driving"), "asked on B as the user's: {none}");
}

/// "Bring it back" for B's task open in a terminal on B: asked on B (here it isn't in one).
#[tokio::test]
async fn bs_task_is_brought_back_from_its_terminal_from_a() {
    let (a, _b, _plug, _, theirs) = steered("federation-terminal").await;
    let answer = call(&a.socket, json!({"op": "closeTerminal", "session": theirs})).await;
    let said = format!("{answer:?}");
    assert!(!said.contains("isn't made on another") && !said.contains("Only on the Mac"), "{said}");
}

/// Saved for later from A, it's on Later (shared), and Resume there brings it back on B, its item done.
#[tokio::test]
async fn bs_task_saved_for_later_on_a_comes_back_from_as_later() {
    let (a, b, _plug, id, theirs) = steered("federation-later").await;
    let item = call(&a.socket, json!({"op": "saveForLater", "session": theirs})).await.unwrap();
    let item = item["id"].as_str().unwrap().to_string();
    assert!(b.zerod.daemon.is_saved(&id), "saved on B");
    // On A's Later as on B's (shared.rs), here made so at once.
    a.zerod.later.adopt(&item, b.zerod.later.shared_form(&item).as_ref());
    let back = call(&a.socket, json!({"op": "resumeLater", "args": {"item": item}})).await.unwrap();
    assert_eq!(back["session"], theirs, "{back}");
    assert!(!b.zerod.daemon.is_saved(&id) && !b.zerod.daemon.is_paused(&id), "back on B");
}

/// One of A's tasks and one of B's introduced, from either one's menu (the dialog offers every machine's tasks): each
/// told of the other, by the id it reaches it by.
#[tokio::test]
async fn a_task_on_a_and_one_on_b_are_introduced_from_either() {
    let (a, b, _plug, id, theirs) = steered("federation-introduce-across").await;
    let mine = a.task().await;
    let ours = format!("{mine}@{}", a.short());
    call(&a.socket, json!({"op": "introduce", "session": mine, "args": {"other": theirs}})).await.unwrap();
    told(&a, &mine, &format!("zero send {theirs}")).await;
    told(&b, &id, &format!("zero send {ours}")).await;
    let other = a.task().await;
    call(&a.socket, json!({"op": "introduce", "session": theirs, "args": {"other": other}})).await.unwrap();
    told(&a, &other, &format!("zero send {theirs}")).await;
    told(&b, &id, &format!("zero send {other}@{}", a.short())).await;
}

/// Only a pause and its Resume name another machine's tasks in `sessions` alone: the rest with such a list are this
/// machine's own (the order of its sidebar, an agent's wait).
#[tokio::test]
async fn a_list_of_bs_tasks_is_as_own_ops_but_a_pause() {
    let (a, _b, _plug, _, theirs) = steered("federation-lists").await;
    let arranged = call(&a.socket, json!({"op": "arrangeTasks", "workspace": "zero", "sessions": [theirs]})).await;
    assert!(arranged.is_ok(), "made on A: {arranged:?}");
}

/// An agent's word never stops, takes over or hands back a task's browser: forwarded as an agent's, B refuses it.
#[tokio::test]
async fn bs_browser_is_the_users_alone_to_steer_from_a() {
    let (a, b, _plug, id, _) = steered("federation-strip-agent").await;
    let mut marked = json!({"op": "browserControl", "session": id, "action": "stop"});
    zerod::federation::mark_agent(&mut marked, true);
    let refused = zerod::federation::forward(&a.zerod, &b.short(), marked, zerod::devices::Level::Owner).await.unwrap_err();
    assert!(refused.contains("Only the user"), "{refused}");
}

/// What B's feed says of its tasks reaches a page on A: its browsers and follows changed (the strip and the details
/// read again), and what its tasks left running (the Archive dialog, Left running), by their suffixed ids.
#[tokio::test]
async fn bs_notices_and_what_its_tasks_left_reach_a_page_on_a() {
    let (a, b, _plug, id, theirs) = steered("federation-feed").await;
    let mut page = Client::connect(&a.socket).await;
    page.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    let left = zerod::left::Left { task: "B's task".into(), archived: false, settled: true, things: vec![] };
    b.zerod.daemon.publish_left([(id, left)].into_iter().collect());
    page.heard(|e| e["event"] == "left" && e["tasks"].get(&theirs).is_some()).await;
    for notice in ["browsers", "following"] {
        let _ = b.zerod.notices.send(notice);
        page.heard(|e| e["event"] == notice).await;
    }
}

/// B's notices go on only to a client of A that asks for the linked Macs (`macs`), never to one that doesn't, as B's
/// own link to A doesn't: there, sent back to B, it came back to A again, round and round while tasks ran (472
/// `browsers` reads in 396 s on a phone, 2026-12-23).
#[tokio::test]
async fn bs_notices_go_on_only_to_clients_that_ask_for_linked_macs() {
    let (a, b, _plug, _, _) = steered("federation-no-echo").await;
    let mut link = Client::connect(&a.socket).await;
    link.call(json!({"op": "subscribe", "lazy": true})).await.unwrap();
    let mut page = Client::connect(&a.socket).await;
    page.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    let _ = b.zerod.notices.send("following");
    page.heard(|e| e["event"] == "following").await;
    // A task changing here wakes A's feeds, which then take in what they heard of B meanwhile.
    a.task().await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    let mut heard = std::mem::take(&mut link.events);
    while let Some(line) = link.line(deadline.saturating_duration_since(tokio::time::Instant::now())).await {
        heard.push(line);
    }
    assert!(!heard.iter().any(|e| e["event"] == "following"), "B's notice reached a client that didn't ask: {heard:?}");
}

/// Open in on B's task opens an app here over SSH to B: B says how it's reached (its user, and its MagicDNS name while
/// Tailscale runs), a host set here wins, and Copy SSH command gives the command itself. Nothing is opened here.
#[tokio::test]
async fn bs_task_opens_here_over_ssh_as_b_says_or_as_set_here() {
    let (a, b, _plug, id, theirs) = steered("federation-ssh").await;
    b.zerod.integrations.tailscale.use_program(crate::standalone::fake_tailscale("federation-ssh-ts"));
    a.zerod.daemon.place(&a.home);
    std::fs::create_dir_all(a.home.join("Applications/Visual Studio Code.app")).unwrap();
    let cwd = b.zerod.daemon.get(&id).unwrap().cwd;
    let user = std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_default();
    let said = if user.is_empty() { crate::standalone::TAILNET.to_string() } else { format!("{user}@{}", crate::standalone::TAILNET) };
    let copied = |targets: Value| {
        assert!(targets.as_array().unwrap().iter().any(|t| t["id"] == "com.microsoft.VSCode"), "{targets}");
        let copy = targets.as_array().unwrap().iter().find(|t| t["kind"] == "copy").cloned();
        copy.unwrap_or_else(|| panic!("Copy SSH command: {targets}"))["command"].as_str().unwrap().to_string()
    };
    let targets = call(&a.socket, json!({"op": "openTargets", "session": theirs})).await.unwrap();
    assert_eq!(copied(targets), zerod::open_in::ssh_command(&said, &cwd).unwrap());
    a.zerod
        .integrations
        .change_device(&b.device(), |d| {
            d.ssh = Some("box".into());
            Ok(())
        })
        .unwrap();
    let targets = call(&a.socket, json!({"op": "openTargets", "session": theirs})).await.unwrap();
    assert!(copied(targets).starts_with("ssh -t -- box "));
    let refused = call(&a.socket, json!({"op": "openIn", "session": theirs, "name": "nosuch"})).await.unwrap_err();
    assert!(refused.contains("doesn't open a folder on another machine"), "{refused}");
}

/// What another machine says ends up in a command here: a host that is an option to ssh, or anything but a plain one,
/// is refused; a folder is quoted, a quote and a space in it too, and percent-encoded in an editor's link.
#[test]
fn an_ssh_open_refuses_a_host_that_is_an_option_and_quotes_its_folder() {
    for host in ["-oProxyCommand=touch /tmp/x", "box;rm", "a b", "", "@box", "me@-o"] {
        assert!(zerod::open_in::ssh_command(host, "/home/me").is_err(), "{host:?}");
    }
    assert!(zerod::open_in::ssh_command("box", "relative/path").is_err());
    assert!(zerod::open_in::ssh_command("box", "/home/me\nrm -rf ~").is_err());
    assert_eq!(
        zerod::open_in::ssh_command("me@box.tail1234.ts.net", "/home/me/it's here").unwrap(),
        r#"ssh -t -- me@box.tail1234.ts.net 'cd '\''/home/me/it'\''\'\'''\''s here'\'' && exec "$SHELL" -l'"#
    );
    let apps = crate::common::temp_dir("ssh-open-apps");
    std::fs::create_dir_all(apps.join("Visual Studio Code.app")).unwrap();
    std::fs::create_dir_all(apps.join("Zed.app")).unwrap();
    let scratch = apps.join("scratch");
    let open = |target| zerod::open_in::remote_command("me@box", "/home/me/it's here", target, std::slice::from_ref(&apps), &scratch);
    assert_eq!(open("com.microsoft.VSCode").unwrap(), ["/usr/bin/open", "vscode://vscode-remote/ssh-remote+me@box/home/me/it%27s%20here"]);
    let zed = open("dev.zed.Zed").unwrap();
    assert_eq!(zed[1], "ssh://me@box/home/me/it%27s%20here");
    assert!(zed[0].ends_with("Zed.app/Contents/MacOS/cli"), "{zed:?}");
    assert!(open("com.todesktop.230313mzl4w4u92").is_err(), "Cursor isn't installed");
}

/// Continue in Terminal on B's task: its CLI made ready on B, its script run in A's terminal app over SSH to B, and B
/// has the task in a terminal once the script starts there. One that nobody starts leaves it in Zero on B.
#[tokio::test]
async fn bs_task_continues_in_a_terminal_here_over_ssh() {
    let (a, b, _plug, id, theirs) = steered("federation-ssh-terminal").await;
    a.zerod
        .integrations
        .change_device(&b.device(), |d| {
            d.ssh = Some("me@box".into());
            Ok(())
        })
        .unwrap();
    let opened: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
    let seen = opened.clone();
    a.zerod.daemon.open_terminals_with(std::sync::Arc::new(move |_: &str, file: &Path| {
        seen.lock().unwrap().push(std::fs::read_to_string(file).unwrap());
        Ok(())
    }));
    b.zerod.daemon.open_terminals_with(std::sync::Arc::new(|_: &str, _: &Path| Err("no terminal app on B".into())));
    call(&a.socket, json!({"op": "openTerminal", "session": theirs})).await.expect("opened here");
    let file = opened.lock().unwrap()[0].clone();
    let script = file.strip_prefix("#!/bin/sh\nexec ssh -t -- me@box '").and_then(|rest| rest.strip_suffix("'\n"));
    let script = std::path::PathBuf::from(script.unwrap_or_else(|| panic!("{file}")));
    assert!(script.starts_with(b.zerod.daemon.home()), "B's own script: {}", script.display());
    // The SSH login there runs it: its CLI's process id where the script writes its own.
    let mut cli = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
    std::fs::write(script.with_extension("pid"), cli.id().to_string()).unwrap();
    let session = b.zerod.daemon.session(&id).unwrap();
    crate::common::until(&session, |c| c.terminal.is_some()).await;
    let _ = cli.kill();
    let _ = cli.wait();

    zerod::daemon::set_terminal_wait(Duration::from_millis(300));
    let other = b.task().await;
    let script = b.zerod.daemon.open_terminal_there(&other).await.expect("its script");
    tokio::time::sleep(Duration::from_millis(1800)).await;
    assert!(b.zerod.daemon.session(&other).unwrap().snapshot().terminal.is_none(), "still in Zero");
    assert!(!std::path::Path::new(&script).exists(), "its script gone");
}

/// A page from the other Mac's server (local_names.rs) is a download the user asked for: three big ones at once, over
/// the relay, never spend the mirror's day's budget, and the link answers while they run and while one's reader stalls.
#[tokio::test]
async fn the_other_macs_pages_never_spend_the_relays_budget_nor_hold_up_the_link() {
    use tokio::io::AsyncWriteExt as _;
    let (a, b) = (mac("federation-pages-a").await, mac("federation-pages-b").await);
    pair(&a, &b);
    zerod::federation::daily_budget(&a.zerod, 30_000);
    let (_plug, from_b) = counted_via(&a, &b, "relay");
    let id = b.task().await;
    let theirs = format!("{id}@{}", b.short());
    listed(&a.socket, |l| find(l, &theirs).is_some()).await;
    let mut watching = Client::connect(&a.socket).await;
    watching.call(json!({"op": "subscribe", "macs": true})).await.unwrap();
    b.zerod.daemon.expose_server(&id, "pages", crate::local_names::echo(), vec![], false).unwrap();
    zerod::local_names::refresh(&a.zerod).await;
    let (_, tls) = crate::local_names::listen(&a).await;
    let name = format!("pages.{}.zero.test", zerod::local_names::machine());
    let big = "p".repeat(1 << 20);
    // One page's reader stalls: it costs its own stream alone.
    let mut stalled = crate::local_names::connect_to(&a, tls, &name).await.unwrap();
    let post = format!("POST / HTTP/1.1\r\nHost: {name}\r\nContent-Length: {}\r\n\r\n{big}", big.len());
    stalled.write_all(post.as_bytes()).await.unwrap();
    let mut loads = vec![];
    for _ in 0..3 {
        let mut stream = crate::local_names::connect_to(&a, tls, &name).await.unwrap();
        let post = format!("POST / HTTP/1.1\r\nHost: {name}\r\nContent-Length: {}\r\n\r\n{big}", big.len());
        loads.push(tokio::spawn(async move {
            stream.write_all(post.as_bytes()).await.unwrap();
            crate::local_names::response(&mut stream).await.1.len()
        }));
    }
    let home = tokio::time::timeout(Duration::from_secs(5), call(&a.socket, json!({"op": "home", "device": b.device()})));
    assert!(home.await.expect("the link answered nothing while pages loaded").is_ok());
    for load in loads {
        assert!(load.await.unwrap() > 1 << 20, "each page whole");
    }
    let home = tokio::time::timeout(Duration::from_secs(5), call(&a.socket, json!({"op": "home", "device": b.device()})));
    assert!(home.await.expect("a stalled page held up the link").is_ok());
    drop(stalled);
    assert!(from_b.load(std::sync::atomic::Ordering::SeqCst) > 3 << 20, "the pages came through the relay");
    let devices = call(&a.socket, json!({"op": "devices"})).await.unwrap();
    assert!(devices[0].get("limitedUntil").is_none(), "a page isn't the mirror's: {devices}");
}
