//! The mesh link's paths (mesh/transport.rs): the relay's socket, many links on one by `{conn, open | data | close}`,
//! and a direct stream, each frame a 2-byte length. Each test is what a relay, or a stream's other end, tries. Only
//! fake secrets.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, watch};

use crate::mesh_log::network;
use zerod::images::{base64, unbase64};
use zerod::mesh::link::{Frames, Link, Members, answer, dial};
use zerod::mesh::transport::{KEEPALIVE, Lost, MOST_CONNS, MOST_FRAME, MOST_SHAKING, QUIET, STUCK, hand, relay, stream};
use zerod::mesh::{Identity, Machine};

const SECRET: &[u8] = b"fake-secret-0123456789";

fn members(machines: &[&Machine]) -> (watch::Sender<BTreeSet<Identity>>, Members) {
    watch::channel(network(machines).members())
}

/// The Mac's side of a relay socket, run by `relay`: its text frames in and out, and each link it opens.
struct Mac {
    to_mac: mpsc::Sender<String>,
    from_mac: mpsc::Receiver<String>,
    opened: mpsc::Receiver<Frames>,
}

fn mac() -> Mac {
    let (to_mac, from_relay) = mpsc::channel(64);
    let (to_relay, from_mac) = mpsc::channel(64);
    let (opens, opened) = mpsc::channel(8);
    tokio::spawn(relay(from_relay, to_relay, opens, Lost::default()));
    Mac { to_mac, from_mac, opened }
}

/// `b` answers every link the Mac's socket opens; each answered link goes to the receiver.
fn answering(b: &Machine, b_members: Members, mut opened: mpsc::Receiver<Frames>) -> mpsc::Receiver<Option<Link>> {
    let (done, links) = mpsc::channel(8);
    let key = b.noise.clone();
    tokio::spawn(async move {
        while let Some(frames) = opened.recv().await {
            let (key, b_members, done) = (key.clone(), b_members.clone(), done.clone());
            tokio::spawn(async move { done.send(answer(&key, b_members, |_| None, frames).await.ok()).await });
        }
    });
    links
}

/// A relay between dialers and the Mac's socket, one conn each. A dialer's frames reach the Mac as the conn
/// `route(its conn, how many it sent before)` gives; what the Mac sends a conn goes to that conn's dialer. Every byte
/// that passes, either way, is kept in `seen`.
fn relaying(mac: Mac, conns: &[&str], route: fn(&str, usize) -> String) -> (Vec<Frames>, Arc<Mutex<Vec<u8>>>, mpsc::Receiver<Frames>) {
    let Mac { to_mac, mut from_mac, opened } = mac;
    let seen = Arc::new(Mutex::new(vec![]));
    let (merged, mut from_dialers) = mpsc::channel::<(String, Vec<u8>)>(64);
    let mut to_dialers = HashMap::new();
    let mut dialers = vec![];
    for conn in conns {
        let (to_relay, mut from_dialer) = mpsc::channel::<Vec<u8>>(64);
        let (to_dialer, dialer_frames) = mpsc::channel(64);
        to_dialers.insert(conn.to_string(), to_dialer);
        dialers.push((to_relay, dialer_frames));
        let (conn, merged) = (conn.to_string(), merged.clone());
        tokio::spawn(async move {
            while let Some(frame) = from_dialer.recv().await {
                let _ = merged.send((conn.clone(), frame)).await;
            }
        });
    }
    let opens: Vec<String> = conns.iter().map(|conn| json!({"conn": conn, "open": true}).to_string()).collect();
    let tap = seen.clone();
    tokio::spawn(async move {
        for open in opens {
            to_mac.send(open).await.unwrap();
        }
        let mut sent: HashMap<String, usize> = HashMap::new();
        loop {
            tokio::select! {
                Some((conn, frame)) = from_dialers.recv() => {
                    let count = sent.entry(conn.clone()).or_default();
                    let as_conn = route(&conn, *count);
                    *count += 1;
                    tap.lock().unwrap().extend(&frame);
                    let _ = to_mac.send(json!({"conn": as_conn, "data": base64(&frame)}).to_string()).await;
                }
                text = from_mac.recv() => {
                    let Some(text) = text else { return };
                    let said: Value = serde_json::from_str(&text).unwrap();
                    let conn = said["conn"].as_str().unwrap().to_string();
                    if said["close"] == true {
                        to_dialers.remove(&conn);
                    } else if let (Some(to), Some(frame)) = (to_dialers.get(&conn), said["data"].as_str().and_then(unbase64)) {
                        tap.lock().unwrap().extend(&frame);
                        let _ = to.send(frame).await;
                    }
                }
            }
        }
    });
    (dialers, seen, opened)
}

fn holds(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w == what)
}

/// a dials b through the relay; they talk both ways, a message longer than a frame too. Nothing the relay passes
/// holds the secret.
#[tokio::test(start_paused = true)]
async fn the_relay_sees_only_ciphertext() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let (a, b) = (Machine::random(), Machine::random());
        let ((_a, a_members), (_b, b_members)) = (members(&[&a, &b]), members(&[&a, &b]));
        let (mut dialers, seen, opened) = relaying(mac(), &["1"], |conn, _| conn.to_string());
        let mut answered = answering(&b, b_members, opened);
        let mut from_a = dial(&a.noise, a_members, dialers.remove(0)).await.unwrap();
        let mut from_b = answered.recv().await.unwrap().unwrap();
        let long = [SECRET, &vec![7; 3 * MOST_FRAME]].concat();
        assert!(from_a.send(SECRET).await && from_a.send(&long).await);
        assert_eq!(from_b.recv().await.as_deref(), Some(SECRET));
        assert_eq!(from_b.recv().await, Some(long));
        assert!(from_b.send(SECRET).await);
        assert_eq!(from_a.recv().await.as_deref(), Some(SECRET));
        let seen = seen.lock().unwrap();
        assert!(seen.len() > 3 * MOST_FRAME);
        assert!(!holds(&seen, SECRET));
    })
    .await
    .expect("never ends");
}

/// Two links through one relay: once both are up, it sends each one's frames as the other's. Neither answerer takes
/// a message, and both links close.
#[tokio::test(start_paused = true)]
async fn a_relay_that_splices_two_links_gets_nothing_through() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
        let ((_a, a_members), (_b, b_members), (_c, c_members)) = (members(&[&a, &b, &c]), members(&[&a, &b, &c]), members(&[&a, &b, &c]));
        // The handshake's two frames each go as they should; every frame after them, to the other conn.
        let (mut dialers, _, opened) = relaying(mac(), &["1", "2"], |conn, sent| match (conn, sent) {
            (conn, 0 | 1) => conn.to_string(),
            ("1", _) => "2".into(),
            _ => "1".into(),
        });
        let mut answered = answering(&b, b_members, opened);
        let (from_a, from_c) = tokio::join!(dial(&a.noise, a_members, dialers.remove(0)), dial(&c.noise, c_members, dialers.remove(0)));
        let (mut from_a, mut from_c) = (from_a.unwrap(), from_c.unwrap());
        let mut at_b = vec![answered.recv().await.unwrap().unwrap(), answered.recv().await.unwrap().unwrap()];
        assert!(from_a.send(SECRET).await && from_c.send(SECRET).await);
        for link in &mut at_b {
            assert_eq!(tokio::time::timeout(Duration::from_secs(5), link.recv()).await, Ok(None));
        }
    })
    .await
    .expect("never ends");
}

/// What the relay says a conn sent is at most a Noise frame: a bigger one closes the conn, the frame not passed on.
/// One of exactly the most passes whole. A text past any frame's size isn't read at all.
#[tokio::test(start_paused = true)]
async fn the_relay_side_passes_no_frame_bigger_than_noises() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let Mac { to_mac, mut from_mac, mut opened } = mac();
        for conn in ["1", "2"] {
            to_mac.send(json!({"conn": conn, "open": true}).to_string()).await.unwrap();
        }
        let (_one_out, mut one) = opened.recv().await.unwrap();
        let (two_out, mut two) = opened.recv().await.unwrap();
        let padded = json!({"conn": "1", "data": base64(&[9]), "pad": "x".repeat(2 * MOST_FRAME)});
        to_mac.send(padded.to_string()).await.unwrap();
        to_mac.send(json!({"conn": "1", "data": base64(&vec![1; MOST_FRAME])}).to_string()).await.unwrap();
        assert_eq!(one.recv().await.map(|f| f.len()), Some(MOST_FRAME));
        to_mac.send(json!({"conn": "1", "data": base64(&vec![1; MOST_FRAME + 1])}).to_string()).await.unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&from_mac.recv().await.unwrap()).unwrap(),
            json!({"conn": "1", "close": true, "why": "A frame over 64 KB"})
        );
        assert_eq!(one.recv().await, None);
        // Nor does a link send one: conn 2 is closed, not sent it.
        assert!(two_out.send(vec![2; MOST_FRAME + 1]).await.is_ok());
        assert_eq!(
            serde_json::from_str::<Value>(&from_mac.recv().await.unwrap()).unwrap(),
            json!({"conn": "2", "close": true, "why": "A frame over 64 KB"})
        );
        assert_eq!(two.recv().await, None);
    })
    .await
    .expect("never ends");
}

/// Over loopback TCP: a and b link and talk, a message longer than a frame too.
#[tokio::test]
async fn two_members_link_over_a_direct_stream() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let (a, b) = (Machine::random(), Machine::random());
        let ((_a, a_members), (_b, b_members)) = (members(&[&a, &b]), members(&[&a, &b]));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let (dialing, answering) = tokio::join!(tokio::net::TcpStream::connect(at), listener.accept());
        let (from_a, from_b) = tokio::join!(
            dial(&a.noise, a_members, stream(dialing.unwrap())),
            answer(&b.noise, b_members, |_| None, stream(answering.unwrap().0))
        );
        let (mut from_a, mut from_b) = (from_a.unwrap(), from_b.unwrap());
        let long = [SECRET, &vec![7; 3 * MOST_FRAME]].concat();
        assert!(from_a.send(&long).await);
        assert_eq!(from_b.recv().await, Some(long));
        assert!(from_b.send(SECRET).await);
        assert_eq!(from_a.recv().await.as_deref(), Some(SECRET));
    })
    .await
    .expect("never ends");
}

/// A direct stream's frames: a frame of the most arrives whole; one bigger isn't written, and the stream closes.
#[tokio::test]
async fn a_direct_stream_writes_no_frame_bigger_than_noises() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let (ours, mut theirs) = tokio::io::duplex(4 * MOST_FRAME);
        let (send, mut frames) = stream(ours);
        theirs.write_all(&[&(MOST_FRAME as u16).to_be_bytes()[..], &vec![3; MOST_FRAME]].concat()).await.unwrap();
        assert_eq!(frames.recv().await.map(|f| f.len()), Some(MOST_FRAME));
        send.send(vec![4; MOST_FRAME + 1]).await.unwrap();
        let mut rest = vec![];
        theirs.read_to_end(&mut rest).await.unwrap();
        assert!(rest.is_empty(), "{} bytes written", rest.len());
        assert_eq!(frames.recv().await, None);
    })
    .await
    .expect("never ends");
}

fn said(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

async fn open(to_mac: &mpsc::Sender<String>, conn: &str) {
    to_mac.send(json!({"conn": conn, "open": true}).to_string()).await.unwrap();
}

/// A peer that reads but never says anything, not even a keepalive: dropped after QUIET, its link let go. Meanwhile
/// it was sent keepalives, empty frames.
#[tokio::test(start_paused = true)]
async fn a_direct_stream_drops_a_silent_peer() {
    tokio::time::timeout(QUIET * 2, async {
        let (ours, mut theirs) = tokio::io::duplex(1024);
        let (_send, mut frames) = stream(ours);
        let started = tokio::time::Instant::now();
        assert_eq!(frames.recv().await, None);
        assert!(started.elapsed() >= QUIET, "dropped after {:?}", started.elapsed());
        let mut heard = vec![];
        theirs.read_to_end(&mut heard).await.unwrap();
        assert!(!heard.is_empty() && heard.iter().all(|b| *b == 0), "{heard:?}");
    })
    .await
    .expect("never ends");
}

/// A peer that only sends keepalives stays, and they never reach the link: past QUIET many times over, the next
/// frame is its first.
#[tokio::test(start_paused = true)]
async fn a_direct_stream_keeps_a_peer_saying_only_keepalives() {
    tokio::time::timeout(QUIET * 10, async {
        let (ours, mut theirs) = tokio::io::duplex(1 << 16);
        let (_send, mut frames) = stream(ours);
        for _ in 0..6 {
            theirs.write_all(&[0, 0]).await.unwrap();
            tokio::time::sleep(KEEPALIVE).await;
        }
        theirs.write_all(&[0, 1, 7]).await.unwrap();
        assert_eq!(frames.recv().await, Some(vec![7]));
    })
    .await
    .expect("never ends");
}

/// A peer that says keepalives but takes nothing it's sent: dropped once a write has waited STUCK, long before QUIET.
#[tokio::test(start_paused = true)]
async fn a_direct_stream_drops_a_peer_that_takes_nothing() {
    tokio::time::timeout(QUIET * 2, async {
        let (ours, mut theirs) = tokio::io::duplex(1024);
        let (send, mut frames) = stream(ours);
        tokio::spawn(async move {
            loop {
                if theirs.write_all(&[0, 0]).await.is_err() {
                    return;
                }
                tokio::time::sleep(KEEPALIVE / 2).await;
            }
        });
        let started = tokio::time::Instant::now();
        for _ in 0..4 {
            let _ = send.send(vec![5; 4096]).await;
        }
        assert_eq!(frames.recv().await, None);
        assert!(started.elapsed() >= STUCK && started.elapsed() < QUIET, "dropped after {:?}", started.elapsed());
    })
    .await
    .expect("never ends");
}

/// Conns opened and never past their handshake: past MOST_SHAKING the oldest of them is closed for the next, and
/// the others carry on. One past its handshake (its link has said the handshake's frame and its first) is never the
/// one closed.
#[tokio::test(start_paused = true)]
async fn the_relay_side_caps_handshakes_waiting() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let Mac { to_mac, mut from_mac, mut opened } = mac();
        let mut links = vec![];
        for conn in 0..MOST_SHAKING {
            open(&to_mac, &conn.to_string()).await;
            links.push(opened.recv().await.unwrap());
        }
        for frame in [vec![2], vec![3]] {
            links[0].0.send(frame.clone()).await.unwrap();
            assert_eq!(said(&from_mac.recv().await.unwrap()), json!({"conn": "0", "data": base64(&frame)}));
        }
        open(&to_mac, "extra").await;
        links.push(opened.recv().await.unwrap());
        open(&to_mac, "more").await;
        assert_eq!(said(&from_mac.recv().await.unwrap()), json!({"conn": "1", "close": true, "why": "Too many links in their handshake"}));
        links.push(opened.recv().await.unwrap());
        assert_eq!(links[1].1.recv().await, None);
        to_mac.send(json!({"conn": "0", "data": base64(&[1])}).to_string()).await.unwrap();
        assert_eq!(links[0].1.recv().await, Some(vec![1]));
        to_mac.send(json!({"conn": "2", "data": base64(&[4])}).to_string()).await.unwrap();
        assert_eq!(links[2].1.recv().await, Some(vec![4]));
    })
    .await
    .expect("never ends");
}

/// Conns past their handshake: past MOST_CONNS the next is closed at once and the others carry on. One let go, and
/// another opens.
#[tokio::test(start_paused = true)]
async fn the_relay_side_caps_open_conns() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let Mac { to_mac, mut from_mac, mut opened } = mac();
        let mut links = vec![];
        for conn in 0..MOST_CONNS {
            open(&to_mac, &conn.to_string()).await;
            let link = opened.recv().await.unwrap();
            for _ in 0..2 {
                link.0.send(vec![1]).await.unwrap();
                from_mac.recv().await.unwrap();
            }
            links.push(link);
        }
        open(&to_mac, "extra").await;
        assert_eq!(said(&from_mac.recv().await.unwrap()), json!({"conn": "extra", "close": true, "why": "64 links at once at most"}));
        assert!(opened.try_recv().is_err());
        to_mac.send(json!({"conn": "0", "data": base64(&[9])}).to_string()).await.unwrap();
        assert_eq!(links[0].1.recv().await, Some(vec![9]));
        drop(links.pop());
        assert_eq!(
            said(&from_mac.recv().await.unwrap()),
            json!({"conn": (MOST_CONNS - 1).to_string(), "close": true, "why": "Ended by Zero"})
        );
        open(&to_mac, "again").await;
        assert!(opened.recv().await.is_some());
    })
    .await
    .expect("never ends");
}

/// The socket hands each conn's text on without waiting (the mux may be waiting on the socket). Past the queue, that
/// conn is closed, at the relay and here: never one frame dropped and the conn kept, which breaks its Noise stream
/// unseen. Its link gets the frames before the gap, in order, then its end.
#[tokio::test(start_paused = true)]
async fn a_full_queue_to_the_conns_closes_the_conn_and_drops_no_frame() {
    tokio::time::timeout(Duration::from_secs(60), async {
        let (to_conns, from_relay) = mpsc::channel(4);
        let (to_relay, mut from_mac) = mpsc::channel(1);
        let (opens, mut opened) = mpsc::channel(8);
        let lost = Lost::default();
        tokio::spawn(relay(from_relay, to_relay, opens, lost.clone()));
        assert_eq!(hand(&to_conns, &lost, "a", json!({"conn": "a", "open": true}).to_string()), None);
        let (link_says, mut link_hears) = opened.recv().await.unwrap();
        // The mux waits on the socket: one frame it holds, one it can't send.
        link_says.send(vec![1]).await.unwrap();
        link_says.send(vec![2]).await.unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        let data = |i: u8| json!({"conn": "a", "data": base64(&[i])}).to_string();
        let mut closes = vec![];
        for i in 0..8 {
            closes.extend(hand(&to_conns, &lost, "a", data(i)));
        }
        assert_eq!(closes.len(), 1, "closed once: {closes:?}");
        assert_eq!(said(&closes[0]), json!({"conn": "a", "close": true, "why": "Zero fell behind (its queue from the relay was full)"}));
        // The socket goes on: what the mux sends is read again.
        tokio::spawn(async move { while from_mac.recv().await.is_some() {} });
        let mut heard = vec![];
        while let Some(frame) = link_hears.recv().await {
            heard.push(frame[0]);
        }
        assert!(heard.iter().copied().eq(0..heard.len() as u8), "a frame missing and the conn kept: {heard:?}");
    })
    .await
    .expect("the conn was never closed");
}
