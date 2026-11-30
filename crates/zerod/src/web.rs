//! The web UI's bridge (zero-beta serve): on 127.0.0.1 only, the UI's static files, `POST /pair`, and one WebSocket
//! (`/ws`) carrying the same JSON ops and events as a device's connection (server/connection.rs). web/PROTOCOL.md is
//! the browser's side of it.
//!
//! A browser pairs once: it trades what `admit` accepts (a one-time code printed by `serve`) for a secret, and every
//! later connection proves that secret first. The browser is then a device of its own, a phone at Work (devices.rs):
//! the grants, scrubbing and close-on-removal are the device's. Every request's Host, and the pairing's and the
//! socket's Origin, must be this server's own, so neither another site nor a DNS-rebound name reaches it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use crate::server::Zerod;
use crate::websocket::{read_frame, server_frame};

/// Why `admit` refused: a wrong try, or nothing left to try (used, burnt or expired).
#[derive(Debug, PartialEq)]
pub enum Refused {
    Wrong,
    Gone,
}

/// The one check a browser passes to pair: given what it typed, whether it's in. A one-time code tonight (`code`); an
/// account's own proof can take its place without anything else changing.
pub type Admit = Arc<dyn Fn(&str) -> Result<(), Refused> + Send + Sync>;

/// Wrong tries a code takes before it's burnt.
pub const TRIES: u32 = 5;

/// A code that admits one browser, within `valid_for`, and burns after TRIES wrong tries. Spaces and dashes in what's
/// typed don't count.
pub fn code(code: &str, valid_for: Duration) -> Admit {
    let (code, until) = (code.to_string(), Instant::now() + valid_for);
    let state = Mutex::new(Some(0u32));
    Arc::new(move |typed: &str| {
        let mut state = state.lock().unwrap();
        let Some(wrong) = state.as_mut().filter(|_| Instant::now() < until) else { return Err(Refused::Gone) };
        let typed: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
        if typed == code {
            *state = None;
            return Ok(());
        }
        *wrong += 1;
        if *wrong >= TRIES {
            *state = None;
        }
        Err(Refused::Wrong)
    })
}

/// A fresh code: six digits.
pub fn new_code() -> String {
    let n = u32::from_le_bytes(crate::noise::random());
    format!("{:06}", n % 1_000_000)
}

/// web/dist, built into zero-beta (build.rs); empty in any other build.
pub static BUILT: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/web_files.rs"));

/// The UI's files: a folder (in development), or the ones built into the binary.
pub enum Files {
    Folder(PathBuf),
    Built(&'static [(&'static str, &'static [u8])]),
}

impl Files {
    fn get(&self, path: &str) -> Option<Vec<u8>> {
        match self {
            Files::Folder(folder) => std::fs::read(folder.join(path)).ok(),
            Files::Built(files) => files.iter().find(|(name, _)| *name == path).map(|(_, data)| data.to_vec()),
        }
    }
}

pub struct Web {
    pub zerod: Zerod,
    pub files: Files,
    pub admit: Admit,
}

/// Serves on `listener` (127.0.0.1) until it fails.
pub async fn serve(listener: TcpListener, web: Arc<Web>) -> std::io::Result<()> {
    let port = listener.local_addr()?.port();
    loop {
        let (stream, _) = listener.accept().await?;
        tokio::spawn(request(web.clone(), stream, port));
    }
}

/// The browser's device key for a secret: its SHA-256, so what's kept can't be used to connect.
pub fn key_of(secret: &str) -> String {
    format!("web-{}", crate::images::base64(&Sha256::digest(secret.as_bytes())))
}

struct Head {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
}

impl Head {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// The request's line and headers, within 16 KB.
async fn read_head<R: AsyncRead + Unpin>(read: &mut BufReader<R>) -> Option<Head> {
    let mut limited = read.take(16 << 10);
    let mut line = String::new();
    limited.read_line(&mut line).await.ok()?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next()?.to_string(), parts.next()?.to_string());
    let mut headers = vec![];
    loop {
        let mut line = String::new();
        if limited.read_line(&mut line).await.ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
    Some(Head { method, path, headers })
}

async fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\n\
         X-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body).await;
}

async fn refuse(stream: &mut TcpStream, status: &str, error: &str) {
    respond(stream, status, "application/json", json!({"error": error}).to_string().as_bytes()).await
}

/// Whether `value` (a Host, or an Origin less its scheme) names this server: 127.0.0.1 or localhost, on its port.
fn ours(value: Option<&str>, port: u16) -> bool {
    value.is_some_and(|v| v == format!("127.0.0.1:{port}") || v == format!("localhost:{port}"))
}

async fn request(web: Arc<Web>, mut stream: TcpStream, port: u16) {
    let mut read = BufReader::new(&mut stream);
    let Some(head) = read_head(&mut read).await else { return };
    // What the head's reader read beyond it: a request's body, or a socket's first frame.
    let early = read.buffer().to_vec();
    if !ours(head.header("host"), port) {
        return refuse(&mut stream, "403 Forbidden", "Not this server's name").await;
    }
    let origin = head.header("origin").and_then(|o| o.strip_prefix("http://"));
    let path = head.path.split('?').next().unwrap_or("/").to_string();
    match (head.method.as_str(), path.as_str()) {
        ("POST", "/pair") | ("GET", "/ws") if !ours(origin, port) => refuse(&mut stream, "403 Forbidden", "Not this page's origin").await,
        ("POST", "/pair") => pair(&web, &mut stream, &head, early).await,
        ("GET", "/ws") => socket(web, stream, &head, early).await,
        ("GET", _) => file(&web, &mut stream, &path).await,
        _ => refuse(&mut stream, "405 Method Not Allowed", "No such request").await,
    }
}

async fn pair(web: &Web, stream: &mut TcpStream, head: &Head, mut body: Vec<u8>) {
    let length: usize = head.header("content-length").and_then(|l| l.parse().ok()).unwrap_or(0);
    if length > 1024 {
        return refuse(stream, "413 Payload Too Large", "Too long").await;
    }
    if body.len() < length {
        let mut rest = vec![0; length - body.len()];
        if stream.read_exact(&mut rest).await.is_err() {
            return;
        }
        body.extend(rest);
    }
    let typed = serde_json::from_slice::<Value>(&body[..length.min(body.len())]).ok();
    let typed = typed.as_ref().and_then(|b| b["code"].as_str()).unwrap_or_default();
    match (web.admit)(typed) {
        Err(Refused::Wrong) => refuse(stream, "403 Forbidden", "That code isn't right.").await,
        Err(Refused::Gone) => {
            refuse(stream, "410 Gone", "That code was used or has expired. Start zero-beta serve again for a new one.").await
        }
        Ok(()) => {
            let secret: String = crate::noise::random::<32>().iter().map(|b| format!("{b:02x}")).collect();
            let device = crate::devices::Device {
                key: key_of(&secret),
                name: "Browser".into(),
                kind: crate::devices::Kind::Phone,
                level: crate::devices::Level::Work,
                added_at: crate::now(),
                relay: None,
                mac: None,
                push: None,
                addresses: vec![],
                trusted: false,
                theirs: None,
            };
            match web.zerod.integrations.save_device(device) {
                Ok(_) => respond(stream, "200 OK", "application/json", json!({"secret": secret}).to_string().as_bytes()).await,
                Err(error) => refuse(stream, "500 Internal Server Error", &error).await,
            }
        }
    }
}

async fn file(web: &Web, stream: &mut TcpStream, path: &str) {
    let path = path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    if path.split('/').any(|part| part == ".." || part.starts_with('.')) || path.contains('\\') {
        return refuse(stream, "404 Not Found", "No such file").await;
    }
    // A client route (no extension) is the app's own page.
    let (path, data) = match web.files.get(path) {
        Some(data) => (path, data),
        None if !path.rsplit('/').next().unwrap_or("").contains('.') => match web.files.get("index.html") {
            Some(data) => ("index.html", data),
            None => return refuse(stream, "404 Not Found", "No UI built: run bun run build in web/").await,
        },
        None => return refuse(stream, "404 Not Found", "No such file").await,
    };
    respond(stream, "200 OK", content_type(path), &data).await
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "txt" => "text/plain; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        _ => "application/octet-stream",
    }
}

/// The handshake's answer to a client's key (RFC 6455).
pub fn accept_key(key: &str) -> String {
    crate::images::base64(&sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()))
}

async fn socket(web: Arc<Web>, mut stream: TcpStream, head: &Head, early: Vec<u8>) {
    let upgrade = head.header("upgrade").is_some_and(|u| u.eq_ignore_ascii_case("websocket"));
    let Some(key) = head.header("sec-websocket-key").filter(|_| upgrade) else {
        return refuse(&mut stream, "400 Bad Request", "Not a WebSocket").await;
    };
    let answer = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        accept_key(key)
    );
    if stream.write_all(answer.as_bytes()).await.is_err() {
        return;
    }
    let (read, mut write) = stream.into_split();
    let mut read = std::io::Cursor::new(early).chain(read);
    // First, the secret, in a frame of no more than 4 KB: nothing larger is read from a connection not yet proved.
    let first = read_frame(&mut read, 4 << 10).await;
    let secret = first.and_then(|(_, _, data)| serde_json::from_slice::<Value>(&data).ok()).filter(|v| v["op"] == "auth");
    let secret = secret.as_ref().and_then(|v| v["secret"].as_str()).unwrap_or_default();
    let key = key_of(secret);
    if secret.is_empty() || web.zerod.integrations.devices.level(&key).is_none() {
        let refused = json!({"event": "refused", "error": "This browser isn't paired, or was removed: pair it again."});
        let _ = write.write_all(&server_frame(1, refused.to_string().as_bytes())).await;
        let _ = write.write_all(&server_frame(8, &[])).await;
        return;
    }
    if write.write_all(&server_frame(1, json!({"event": "authed"}).to_string().as_bytes())).await.is_err() {
        return;
    }
    // The device's connection on one end of a pipe; frames to lines on the other.
    let (ours, theirs) = tokio::io::duplex(1 << 20);
    tokio::spawn(crate::server::serve_device(web.zerod.clone(), theirs, key));
    let (lines_in, mut lines_out) = tokio::io::split(ours);
    let (frames, mut outgoing) = mpsc::unbounded_channel::<(u8, Vec<u8>)>();
    let writer = tokio::spawn(async move {
        while let Some((opcode, data)) = outgoing.recv().await {
            if write.write_all(&server_frame(opcode, &data)).await.is_err() || opcode == 8 {
                break;
            }
        }
    });
    let answers = frames.clone();
    let lines = tokio::spawn(async move {
        let mut lines = BufReader::new(lines_in).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if answers.send((1, line.into_bytes())).is_err() {
                return;
            }
        }
        let _ = answers.send((8, vec![]));
    });
    let mut message = vec![];
    while let Some((last, opcode, data)) = read_frame(&mut read, MESSAGE_CAP).await {
        match opcode {
            0..=2 => {
                // A message joined from fragments is held to the same cap: past it, the connection closes.
                if message.len() + data.len() > MESSAGE_CAP as usize {
                    break;
                }
                message.extend(data);
                if !last {
                    continue;
                }
                // One request a line: a message with newlines in it (pretty JSON) is made one line first.
                let mut line = std::mem::take(&mut message);
                if line.contains(&b'\n') {
                    line = serde_json::from_slice::<Value>(&line).map(|v| v.to_string().into_bytes()).unwrap_or_default();
                }
                line.push(b'\n');
                if lines_out.write_all(&line).await.is_err() {
                    break;
                }
            }
            8 => break,
            9 => {
                let _ = frames.send((10, data));
            }
            _ => {}
        }
    }
    let _ = frames.send((8, vec![]));
    lines.abort();
    let _ = writer.await;
}

/// SHA-1, for the handshake alone (RFC 3174).
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0)
    }
    message.extend((data.len() as u64 * 8).to_be_bytes());
    for block in message.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(block[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (h, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *h = h.wrapping_add(v)
        }
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes())
    }
    out
}

/// The most a browser's message may hold, whole or joined from its fragments.
pub const MESSAGE_CAP: u64 = 16 << 20;

/// How long a printed code stays good.
pub const CODE_LIFE: Duration = Duration::from_secs(10 * 60);
