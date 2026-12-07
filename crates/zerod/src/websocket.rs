//! A WebSocket client: Firefox's remote control on 127.0.0.1 (text messages), and the devices' relay (relay.rs, over
//! TLS, binary and text). Pings answered; no extensions; a frame's size is whatever the peer sends.

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

/// Connects to `ws://{address}{path}`: what's sent goes as text messages, and the text messages that come arrive on
/// the receiver, which ends when the connection does.
pub async fn connect(address: &str, path: &str) -> Result<(mpsc::UnboundedSender<String>, mpsc::UnboundedReceiver<String>), String> {
    let stream = TcpStream::connect(address).await.map_err(|e| format!("Can't reach {address}: {e}"))?;
    let (send, mut receive) = over(stream, address, path, &[]).await?;
    let (texts, mut outgoing) = mpsc::unbounded_channel::<String>();
    let (arrived, received) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(text) = outgoing.recv().await {
            if send.send(Message::Text(text)).is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        while let Some(message) = receive.recv().await {
            let text = match message {
                Message::Text(text) => text,
                Message::Binary(data) => String::from_utf8_lossy(&data).into_owned(),
                _ => continue,
            };
            if arrived.send(text).is_err() {
                break;
            }
        }
    });
    Ok((texts, received))
}

/// A message either way. `Ping` sent asks the peer for a `Pong`, which arrives as one: a socket that says nothing for
/// long is one gone dead (the relay's, after the Mac slept).
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Text(String),
    Binary(Vec<u8>),
    Ping,
    Pong,
    /// The peer's close, as its code and its reason quoted (it can hold anything): the last message before the end.
    Closed(String),
}

/// The client's side of a WebSocket over `stream` (TCP, or TLS over it), to `path` on `host`, with `headers` (each a
/// full line, `Authorization: Bearer …`). Messages sent go out in order; those that come arrive on the receiver, which
/// ends when the connection does. Dropping the sender closes it.
pub async fn over<S: AsyncRead + AsyncWrite + Send + 'static>(
    stream: S, host: &str, path: &str, headers: &[String],
) -> Result<(mpsc::UnboundedSender<Message>, mpsc::UnboundedReceiver<Message>), String> {
    let (read, mut write) = tokio::io::split(stream);
    let mut read = BufReader::new(read);
    let extra: String = headers.iter().map(|h| format!("{h}\r\n")).collect();
    write
        .write_all(
            format!(
                "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n{extra}\r\n"
            )
            .as_bytes(),
        )
        .await
        .map_err(|e| e.to_string())?;
    let mut status = String::new();
    read.read_line(&mut status).await.map_err(|e| e.to_string())?;
    if !status.contains(" 101 ") {
        return Err(format!("{host} refused the connection: {}", status.trim()));
    }
    loop {
        let mut header = String::new();
        if read.read_line(&mut header).await.map_err(|e| e.to_string())? == 0 {
            return Err("Closed while connecting".into());
        }
        if header == "\r\n" {
            break;
        }
    }
    let (send, mut outgoing) = mpsc::unbounded_channel::<Message>();
    let (arrived, receive) = mpsc::unbounded_channel();
    let (pong, mut pongs) = mpsc::unbounded_channel::<Vec<u8>>();
    tokio::spawn(async move {
        loop {
            let (opcode, data) = tokio::select! {
                message = outgoing.recv() => match message {
                    Some(Message::Text(text)) => (1, text.into_bytes()),
                    Some(Message::Binary(data)) => (2, data),
                    Some(Message::Ping) => (9, vec![]),
                    Some(Message::Pong) => (10, vec![]),
                    Some(Message::Closed(_)) | None => (8, vec![]),
                },
                ping = pongs.recv() => match ping { Some(data) => (10, data), None => break },
            };
            if write.write_all(&frame(opcode, &data)).await.is_err() || opcode == 8 {
                break;
            }
        }
    });
    tokio::spawn(async move {
        let mut message = Vec::new();
        let mut binary = false;
        while let Some((last, opcode, data)) = read_frame(&mut read, MOST).await {
            match opcode {
                0..=2 => {
                    if opcode != 0 {
                        binary = opcode == 2
                    }
                    message.extend(data);
                    if last {
                        let whole = std::mem::take(&mut message);
                        let said =
                            if binary { Message::Binary(whole) } else { Message::Text(String::from_utf8_lossy(&whole).into_owned()) };
                        if arrived.send(said).is_err() {
                            break;
                        }
                    }
                }
                8 => {
                    let code = data.get(..2).map_or("-".to_string(), |c| u16::from_be_bytes([c[0], c[1]]).to_string());
                    let reason: String = String::from_utf8_lossy(data.get(2..).unwrap_or_default()).chars().take(123).collect();
                    let _ = arrived.send(Message::Closed(format!("{code} {reason:?}")));
                    break;
                }
                9 => {
                    let _ = pong.send(data);
                }
                10 if arrived.send(Message::Pong).is_err() => break,
                _ => {}
            }
        }
    });
    Ok((send, receive))
}

/// One frame from the client: final, masked (as a client's must be), its length as long as it needs.
pub fn frame(opcode: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | opcode];
    match data.len() {
        n if n < 126 => out.push(0x80 | n as u8),
        n if n <= u16::MAX as usize => {
            out.push(0x80 | 126);
            out.extend((n as u16).to_be_bytes())
        }
        n => {
            out.push(0x80 | 127);
            out.extend((n as u64).to_be_bytes())
        }
    }
    // A fresh mask each frame, as the protocol asks of a client (what's inside is Noise's already, or on this Mac).
    let mask: [u8; 4] = crate::noise::random();
    out.extend(mask);
    out.extend(data.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    out
}

/// The most a frame from the relay or Firefox may hold.
pub const MOST: u64 = 256 << 20;

/// One frame: whether it ends its message, its opcode, its data unmasked. None for one longer than `max`, refused at its
/// header, before anything is allocated for it.
pub async fn read_frame<R: AsyncRead + Unpin>(read: &mut R, max: u64) -> Option<(bool, u8, Vec<u8>)> {
    let mut head = [0u8; 2];
    read.read_exact(&mut head).await.ok()?;
    let length = match head[1] & 0x7f {
        126 => {
            let mut n = [0u8; 2];
            read.read_exact(&mut n).await.ok()?;
            u16::from_be_bytes(n) as u64
        }
        127 => {
            let mut n = [0u8; 8];
            read.read_exact(&mut n).await.ok()?;
            u64::from_be_bytes(n)
        }
        n => n as u64,
    };
    if length > max {
        return None;
    }
    let mut mask = [0u8; 4];
    if head[1] & 0x80 != 0 {
        read.read_exact(&mut mask).await.ok()?;
    }
    let mut data = vec![0u8; length as usize];
    read.read_exact(&mut data).await.ok()?;
    if head[1] & 0x80 != 0 {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= mask[i % 4]
        }
    }
    Some((head[0] & 0x80 != 0, head[0] & 0x0f, data))
}

/// What a server writes (unmasked), for tests that stand in for Firefox.
pub fn server_frame(opcode: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | opcode];
    match data.len() {
        n if n < 126 => out.push(n as u8),
        n if n <= u16::MAX as usize => {
            out.push(126);
            out.extend((n as u16).to_be_bytes())
        }
        n => {
            out.push(127);
            out.extend((n as u64).to_be_bytes())
        }
    }
    out.extend(data);
    out
}
