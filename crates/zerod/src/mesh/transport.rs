//! The mesh link's paths (link.rs's `Frames`): the relay's socket, many links on one, and a direct stream. Each frame
//! is at most Noise's (link.rs splits a message longer); a bigger one is never passed either way. Standalone: the
//! tunnel (tunnel.rs) keeps its own, and nothing here changes its wire.
//!
//! A dialer reaching a machine through the relay holds a socket whose binary frames are the frames themselves; only
//! the side that answers, holding the relay's `/mac/<id>` socket, needs `relay` below.

use std::collections::HashMap;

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

/// The answering side of the relay's socket, its text frames in and out: `{"conn", "open"}` gives a link's frames to
/// `opens`, `{"conn", "data"}` (base64) is a frame for that link, `{"conn", "close"}` ends it. A link's frames go back
/// as data, then a close once it lets go. A frame bigger than Noise's, or one more than its link has room for, closes
/// its conn instead. Ends once the socket does.
pub async fn relay(mut from_relay: mpsc::Receiver<String>, to_relay: mpsc::Sender<String>, opens: mpsc::Sender<Frames>) {
    let (out, mut outgoing) = mpsc::channel::<(String, Option<Vec<u8>>)>(QUEUE);
    let mut conns: HashMap<String, mpsc::Sender<Vec<u8>>> = HashMap::new();
    loop {
        let said = tokio::select! {
            text = from_relay.recv() => {
                let Some(text) = text else { return };
                let Some(said) = (text.len() <= MOST_TEXT).then(|| serde_json::from_str::<Value>(&text).ok()).flatten() else { continue };
                let Some(conn) = said["conn"].as_str().map(String::from) else { continue };
                if said["open"] == true && !conns.contains_key(&conn) {
                    let (frames_in, frames) = mpsc::channel(QUEUE);
                    let (sending, mut sent) = mpsc::channel::<Vec<u8>>(QUEUE);
                    if opens.send((sending, frames)).await.is_err() {
                        return;
                    }
                    conns.insert(conn.clone(), frames_in);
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
                    conns.remove(&conn);
                    continue;
                }
                let (Some(frames), Some(data)) = (conns.get(&conn), said["data"].as_str().and_then(unbase64)) else { continue };
                if data.len() <= MOST_FRAME && frames.try_send(data).is_ok() {
                    continue;
                }
                conns.remove(&conn);
                json!({"conn": conn, "close": true})
            }
            Some((conn, frame)) = outgoing.recv() => match frame {
                Some(frame) if frame.len() <= MOST_FRAME && conns.contains_key(&conn) => json!({"conn": conn, "data": base64(&frame)}),
                _ if conns.remove(&conn).is_some() => json!({"conn": conn, "close": true}),
                _ => continue,
            },
        };
        if to_relay.send(said.to_string()).await.is_err() {
            return;
        }
    }
}

/// A direct stream's frames: each a 2-byte length, then the frame. A frame too big to write ends the stream, and
/// either half ending ends the other, so the stream closes.
// ponytail: no keepalive or quiet timeout (tunnel.rs's `framed` has them); add when a mesh link runs over a real path.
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
                _ = &mut read_all => break,
            };
            let Ok(length) = u16::try_from(frame.len()) else { break };
            if write.write_all(&[&length.to_be_bytes()[..], &frame].concat()).await.is_err() {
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
                frame = read_frame(&mut read) => match frame { Some(frame) => frame, None => break },
            };
            if arrived.send(frame).await.is_err() {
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
