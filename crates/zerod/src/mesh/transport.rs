//! The mesh link's paths (link.rs's `Frames`): the relay's socket, many links on one, and a direct stream. Each frame
//! is at most Noise's (link.rs splits a message longer); a bigger one is never passed either way. The relay's socket
//! is the tunnel's own (tunnel.rs's `host`): its conns are phones' and members' alike, told apart by their first frame
//! (link.rs's `marked`), and nothing here changes the tunnel's wire.
//!
//! A dialer reaching a machine through the relay holds a socket whose binary frames are the frames themselves; only
//! the side that answers, holding the relay's `/mac/<id>` socket, needs `relay` below.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

use super::link::Frames;
use crate::images::{base64, unbase64};

/// Noise's longest message: the most a frame holds.
pub const MOST_FRAME: usize = 65535;
/// The longest text the relay's socket gives that's read: a frame's base64 and its JSON around it.
const MOST_TEXT: usize = MOST_FRAME.div_ceil(3) * 4 + 256;
const QUEUE: usize = 64;
/// The frames a conn's link hasn't taken yet: past these, the conn is closed (a phone's burst, an image, fits).
const CONN_QUEUE: usize = 1024;
/// Conns on one relay socket at once, and of them still in their handshake (their link hasn't said its handshake
/// frame and its first after it, nor an empty frame, which an answerer whose first word may be long in coming says
/// instead: the tunnel's; never passed on): past either, the oldest still in its handshake is closed for the new one,
/// so conns held open by anyone (the relay's path needs no credential) can't shut a member or a phone out. With every
/// one past its handshake, the new one is closed at once.
pub const MOST_CONNS: usize = 64;
pub const MOST_SHAKING: usize = 32;
/// On a direct stream: an empty frame after KEEPALIVE with nothing said, the stream closed after QUIET with nothing
/// heard (a peer gone without closing), or once a write has waited STUCK (one that takes nothing). As the tunnel's.
pub const KEEPALIVE: Duration = Duration::from_secs(20);
pub const QUIET: Duration = Duration::from_secs(50);
pub const STUCK: Duration = Duration::from_secs(30);

/// Conns the socket closed as their text didn't fit in the mux's queue (`hand`): the mux lets their links go.
pub type Lost = Arc<Mutex<HashSet<String>>>;

/// A conn's text handed to the mux by the socket, never waiting (the mux may be waiting on the socket). Past the
/// queue that conn is closed, never one frame dropped and the conn kept, which would break its Noise stream unseen:
/// the close returned, for the socket to send, and the conn in `lost`, for the mux, which lets it go before it takes
/// any text handed after.
pub fn hand(to_conns: &mpsc::Sender<String>, lost: &Lost, conn: &str, text: String) -> Option<String> {
    match to_conns.try_send(text) {
        Ok(()) => None,
        Err(_) => lost
            .lock()
            .unwrap()
            .insert(conn.to_string())
            .then(|| closing(conn, "Zero fell behind (its queue from the relay was full)").to_string()),
    }
}

/// A conn closed here, told the relay with why (it closes the device's socket with those words), and said in zerod's log:
/// a link's own end line can only say its frames ended.
fn closing(conn: &str, why: &str) -> Value {
    eprintln!("zerod: relay conn {}… closed here: {why}", conn.chars().take(8).collect::<String>());
    json!({"conn": conn, "close": true, "why": why})
}

/// The answering side of the relay's socket, its text frames in and out: `{"conn", "open"}` gives a link's frames to
/// `opens`, `{"conn", "data"}` (base64) is a frame for that link, `{"conn", "close"}` ends it. A link's frames go back
/// as data, then a close once it lets go. A frame bigger than Noise's, or one more than its link has room for, closes
/// its conn instead. Past MOST_CONNS or MOST_SHAKING, see there. Ends once the socket does.
pub async fn relay(mut from_relay: mpsc::Receiver<String>, to_relay: mpsc::Sender<String>, opens: mpsc::Sender<Frames>, lost: Lost) {
    let (out, mut outgoing) = mpsc::channel::<(String, Option<Vec<u8>>)>(CONN_QUEUE);
    // Each conn's frames in, how many its link has sent, and when it opened (a count).
    let mut conns: HashMap<String, (mpsc::Sender<Vec<u8>>, usize, u64)> = HashMap::new();
    let mut opened = 0u64;
    loop {
        // Closed at the relay already: their links go, and what comes for them after is for no conn.
        for conn in lost.lock().unwrap().drain() {
            conns.remove(&conn);
        }
        let said = tokio::select! {
            text = from_relay.recv() => {
                let Some(text) = text else { return };
                let Some(said) = (text.len() <= MOST_TEXT).then(|| serde_json::from_str::<Value>(&text).ok()).flatten() else { continue };
                let Some(conn) = said["conn"].as_str().map(String::from) else { continue };
                if said["open"] == true && !conns.contains_key(&conn) {
                    let shaking = conns.values().filter(|(_, sent, _)| *sent < 2).count();
                    if conns.len() >= MOST_CONNS || shaking >= MOST_SHAKING {
                        let oldest = conns.iter().filter(|(_, (_, sent, _))| *sent < 2).min_by_key(|(_, (_, _, at))| *at).map(|(c, _)| c.clone());
                        let why = if oldest.is_some() { "Too many links in their handshake".to_string() } else { format!("{MOST_CONNS} links at once at most") };
                        let closed = oldest.unwrap_or_else(|| conn.clone());
                        conns.remove(&closed);
                        if to_relay.send(closing(&closed, &why).to_string()).await.is_err() {
                            return;
                        }
                        if closed == conn {
                            continue;
                        }
                    }
                    let (frames_in, frames) = mpsc::channel(CONN_QUEUE);
                    let (sending, mut sent) = mpsc::channel::<Vec<u8>>(CONN_QUEUE);
                    if opens.send((sending, frames)).await.is_err() {
                        return;
                    }
                    opened += 1;
                    conns.insert(conn.clone(), (frames_in, 0, opened));
                    let out = out.clone();
                    tokio::spawn(async move {
                        while let Some(frame) = sent.recv().await {
                            if out.send((conn.clone(), Some(frame))).await.is_err() {
                                return;
                            }
                        }
                        let _ = out.send((conn, None)).await;
                    });
                    continue;
                }
                if said["close"] == true {
                    // The relay's words for the device's end (its socket's close code and reason), when it gives them.
                    if conns.remove(&conn).is_some() {
                        eprintln!(
                            "zerod: relay conn {}… closed by the device or the relay: {} {:?}",
                            conn.chars().take(8).collect::<String>(),
                            said["code"].as_u64().map_or("-".to_string(), |c| c.to_string()),
                            said["reason"].as_str().unwrap_or_default().chars().take(123).collect::<String>(),
                        );
                    }
                    continue;
                }
                let (Some((frames, _, _)), Some(data)) = (conns.get(&conn), said["data"].as_str().and_then(unbase64)) else { continue };
                let why = if data.len() > MOST_FRAME {
                    "A frame over 64 KB"
                } else if frames.try_send(data).is_ok() {
                    continue;
                } else {
                    "The link fell behind (its queue was full)"
                };
                conns.remove(&conn);
                closing(&conn, why)
            }
            Some((conn, frame)) = outgoing.recv() => match (frame, conns.get_mut(&conn)) {
                (Some(frame), Some((_, sent, _))) if frame.is_empty() => {
                    *sent = (*sent).max(2);
                    continue;
                }
                (Some(frame), Some((_, sent, _))) if frame.len() <= MOST_FRAME => {
                    *sent += 1;
                    json!({"conn": conn, "data": base64(&frame)})
                }
                (frame, Some(_)) => {
                    conns.remove(&conn);
                    closing(&conn, if frame.is_some() { "A frame over 64 KB" } else { "Ended by Zero" })
                }
                (_, None) => continue,
            },
        };
        if to_relay.send(said.to_string()).await.is_err() {
            return;
        }
    }
}

/// A direct stream's frames: each a 2-byte length, then the frame, an empty one keeping a quiet link alive (never
/// passed on). A frame too big to write, QUIET with nothing heard or a write waiting STUCK ends the stream, and either
/// half ending ends the other, so the stream closes.
pub fn stream<S: AsyncRead + AsyncWrite + Send + 'static>(stream: S) -> Frames {
    let (mut read, mut write) = tokio::io::split(stream);
    let (frames_out, mut outgoing) = mpsc::channel::<Vec<u8>>(QUEUE);
    let (arrived, frames) = mpsc::channel(QUEUE);
    let (writing, mut wrote) = oneshot::channel::<()>();
    let (reading, mut read_all) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let _writing = writing;
        loop {
            let frame = tokio::select! {
                frame = outgoing.recv() => match frame { Some(frame) => frame, None => break },
                _ = tokio::time::sleep(KEEPALIVE) => vec![],
                _ = &mut read_all => break,
            };
            let Ok(length) = u16::try_from(frame.len()) else { break };
            let framed = [&length.to_be_bytes()[..], &frame].concat();
            if !matches!(tokio::time::timeout(STUCK, write.write_all(&framed)).await, Ok(Ok(()))) {
                break;
            }
        }
    });
    tokio::spawn(async move {
        let _reading = reading;
        loop {
            let frame = tokio::select! {
                _ = arrived.closed() => break,
                _ = &mut wrote => break,
                frame = tokio::time::timeout(QUIET, read_frame(&mut read)) => match frame { Ok(Some(frame)) => frame, _ => break },
            };
            if !frame.is_empty() && arrived.send(frame).await.is_err() {
                break;
            }
        }
    });
    (frames_out, frames)
}

async fn read_frame(read: &mut (impl AsyncRead + Unpin)) -> Option<Vec<u8>> {
    let mut length = [0; 2];
    read.read_exact(&mut length).await.ok()?;
    let mut frame = vec![0; u16::from_be_bytes(length) as usize];
    read.read_exact(&mut frame).await.ok()?;
    Some(frame)
}
