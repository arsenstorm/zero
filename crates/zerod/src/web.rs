//! The web UI's bridge (zerod serve): on 127.0.0.1 only, the UI's static files, `POST /pair`, and one WebSocket
//! (`/ws`) carrying the same JSON ops and events as a device's connection (server/connection.rs). web/PROTOCOL.md is
//! the browser's side of it.
//!
//! A browser pairs once: it gives what `admit` accepts (a one-time code printed by `serve`) with the public half of a
//! key it made and can't export (WebCrypto, ECDSA P-256). Every later connection is sent a fresh challenge first, and
//! proves that key by signing it, bound to this use and the page's origin: nothing secret ever leaves the browser, and
//! nothing zerod keeps lets anyone connect. The browser is then a device of its own, a phone at Work (devices.rs):
//! the grants, scrubbing and close-on-removal are the device's. Every request's Host, and the pairing's and the
//! socket's Origin, must be this server's own, so neither another site nor a DNS-rebound name reaches it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::Digest;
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

/// How long a code Zero for Mac minted (`browserCode`) stays good.
pub const BROWSER_CODE_LIFE: Duration = Duration::from_secs(60);

/// Codes minted for Zero for Mac's page (`browserCode`), so it pairs with no code typed: each admits one browser at the
/// local page within BROWSER_CODE_LIFE, and burns after TRIES wrong tries. `mac_app` says, by a socket peer's audit
/// token, whether it's Zero for Mac (peer::is_mac_app): a code minted on request is no other process's to have.
pub struct BrowserCodes {
    pub mac_app: crate::server::Peers,
    minted: Mutex<Vec<Minted>>,
}

struct Minted {
    code: String,
    until: tokio::time::Instant,
    wrong: u32,
    used: bool,
}

impl Default for BrowserCodes {
    /// No peer is Zero for Mac.
    fn default() -> BrowserCodes {
        BrowserCodes::new(Arc::new(|_| false))
    }
}

impl BrowserCodes {
    pub fn new(mac_app: crate::server::Peers) -> BrowserCodes {
        BrowserCodes { mac_app, minted: Mutex::default() }
    }

    /// A fresh code. Those past their life by as long again are forgotten: till then, a try of one is told it's gone.
    pub fn mint(&self) -> String {
        let mut minted = self.minted.lock().unwrap();
        let now = tokio::time::Instant::now();
        minted.retain(|m| now < m.until + BROWSER_CODE_LIFE);
        let code = loop {
            let code = new_code();
            if !minted.iter().any(|m| m.code == code) {
                break code;
            }
        };
        minted.push(Minted { code: code.clone(), until: now + BROWSER_CODE_LIFE, wrong: 0, used: false });
        code
    }

    /// What the page typed: one of these codes (in, or gone when used, burnt or expired), else `start`'s to judge. A
    /// miss is a wrong try on each code still good, the start code used or not. Spaces and dashes don't count.
    pub fn admit(&self, typed: &str, start: &(dyn Fn(&str) -> Result<(), Refused> + Sync)) -> Result<(), Refused> {
        let mut minted = self.minted.lock().unwrap();
        let now = tokio::time::Instant::now();
        let typed: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
        let good = |m: &Minted| !m.used && m.wrong < TRIES && now < m.until;
        if let Some(code) = minted.iter_mut().find(|m| m.code == typed) {
            let admitted = good(code);
            code.used = true;
            return if admitted { Ok(()) } else { Err(Refused::Gone) };
        }
        let judged = start(&typed);
        if judged.is_err() {
            minted.iter_mut().filter(|m| good(m)).for_each(|m| m.wrong += 1);
        }
        judged
    }
}

/// A fresh code: six digits.
pub fn new_code() -> String {
    let n = u32::from_le_bytes(crate::noise::random());
    format!("{:06}", n % 1_000_000)
}

/// web/dist, built into the standalone (build.rs); empty in any other build.
pub static BUILT: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/web_files.rs"));

/// The UI's files: a folder (in development), or the ones built into the binary.
pub enum Files {
    Folder(PathBuf),
    /// Published beside the standalone (`published`): that folder's files while it has an index.html, else the built ones.
    /// Looked at on every request, so a publish (its index last) needs no restart.
    Published(PathBuf, &'static [(&'static str, &'static [u8])]),
    Built(&'static [(&'static str, &'static [u8])]),
}

impl Files {
    fn get(&self, path: &str) -> Option<Vec<u8>> {
        match self {
            Files::Folder(folder) => inside(folder, path),
            Files::Published(folder, _) if folder.join("index.html").is_file() => inside(folder, path),
            Files::Published(_, files) | Files::Built(files) => files.iter().find(|(name, _)| *name == path).map(|(_, data)| data.to_vec()),
        }
    }
}

/// `path` in `folder`, never outside it: a link out isn't there.
fn inside(folder: &Path, path: &str) -> Option<Vec<u8>> {
    let root = folder.canonicalize().ok()?;
    let file = root.join(path).canonicalize().ok()?;
    file.starts_with(&root).then(|| std::fs::read(file).ok()).flatten()
}

/// Where a page is published for the standalone (scripts/publish-web.sh): `web` beside its own binary, found from that
/// alone, so nothing a task or a request says points it elsewhere.
pub fn published() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.canonicalize().ok()?.parent()?.join("web"))
}

pub struct Web {
    pub zerod: Zerod,
    pub files: Files,
    pub admit: Admit,
    /// How to get a new code (`again`), for an unpaired page: `GET /pair`.
    pub again: Value,
}

/// How the user gets a new pair code, since one is made only as the standalone starts: the restart on its own `socket`
/// (graceful, however it was started), then where the code is: `code_file`'s, else the standalone's output (`code` null).
/// Never a code, and asking makes none: a code made on a request would be any local process's to have.
pub fn again(socket: &std::path::Path, code_file: Option<&std::path::Path>) -> Value {
    let shown = |path: &std::path::Path| {
        let home = std::env::var("HOME").ok().filter(|h| !h.is_empty()).map(PathBuf::from);
        let plain = |text: &str| text.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b));
        match home.as_ref().and_then(|h| path.strip_prefix(h).ok()).map(|rest| rest.display().to_string()) {
            Some(rest) if plain(&rest) => format!("~/{rest}"),
            _ if plain(&path.display().to_string()) => path.display().to_string(),
            _ => format!("'{}'", path.display().to_string().replace('\'', r"'\''")),
        }
    };
    json!({
        "restart": format!(r#"echo '{{"op":"restart"}}' | nc -U {}"#, shown(socket)),
        "code": code_file.map(|file| format!("cat {}", shown(file))),
    })
}

/// Serves on `listener` (127.0.0.1) until it fails.
pub async fn serve(listener: TcpListener, web: Arc<Web>) -> std::io::Result<()> {
    let address = listener.local_addr()?;
    let (port, sealed) = (address.port(), sealed(&address));
    if sealed {
        web.zerod.integrations.tailscale.listening(port);
    }
    loop {
        let (stream, _) = listener.accept().await?;
        tokio::spawn(request(web.clone(), stream, port, sealed));
    }
}

/// Whether a bridge listening on `address` keeps what a browser types on this machine: loopback only. A bridge bound
/// anywhere else takes no typed value (devices::TYPED).
pub fn sealed(address: &std::net::SocketAddr) -> bool {
    address.ip().is_loopback()
}

/// A browser's public key, as WebCrypto exports it (base64 of the point, SEC1), if it is a P-256 point.
fn browser_key(key: &str) -> Option<p256::ecdsa::VerifyingKey> {
    p256::ecdsa::VerifyingKey::from_sec1_bytes(&crate::images::unbase64(key)?).ok()
}

/// The browser's device key: its public key, as one uncompressed point however it was sent.
fn device_key(key: &p256::ecdsa::VerifyingKey) -> String {
    format!("web-{}", crate::images::base64(key.to_encoded_point(false).as_bytes()))
}

/// What a browser signs to connect: the challenge, bound to this use and to the page's origin, so a signature made
/// for anything else (another site's request, another server's challenge) never proves it here.
pub fn auth_message(origin: &str, challenge: &str) -> String {
    format!("zero web auth v1\n{origin}\n{challenge}")
}

/// The device a socket's first message proves, if its signature over `challenge` is by a paired browser's key.
fn proved(web: &Web, auth: &Value, origin: &str, challenge: &str) -> Option<String> {
    use p256::ecdsa::signature::Verifier;
    let key = browser_key(auth["key"].as_str()?)?;
    let signature = p256::ecdsa::Signature::from_slice(&crate::images::unbase64(auth["signature"].as_str()?)?).ok()?;
    key.verify(auth_message(origin, challenge).as_bytes(), &signature).ok()?;
    let device = device_key(&key);
    web.zerod.integrations.devices.level(&device).is_some().then_some(device)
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
    respond_with(stream, status, kind, "", body).await
}

/// The page at its one name, the path asked kept: a 302, which no browser keeps, so the name can change again.
async fn redirect(stream: &mut TcpStream, port: u16, path: &str) {
    let path = if path.starts_with('/') && path.bytes().all(|b| b.is_ascii_graphic()) { path } else { "/" };
    respond_with(stream, "302 Found", "text/plain", &format!("Location: http://{NAME}:{port}{path}\r\n"), b"").await
}

async fn respond_with(stream: &mut TcpStream, status: &str, kind: &str, extra: &str, body: &[u8]) {
    respond_kept(stream, status, kind, extra, "no-store", body).await
}

/// `cache`: no-store for all but a build's hashed files (`file`), whose name changes with their content.
async fn respond_kept(stream: &mut TcpStream, status: &str, kind: &str, extra: &str, cache: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\n{extra}Content-Type: {kind}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\n\
         X-Frame-Options: DENY\r\nContent-Security-Policy: frame-ancestors 'none'\r\nReferrer-Policy: no-referrer\r\nCache-Control: {cache}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body).await;
}

async fn refuse(stream: &mut TcpStream, status: &str, error: &str) {
    respond(stream, status, "application/json", json!({"error": error}).to_string().as_bytes()).await
}

/// The page's one name. A browser's key is bound to the page's origin (`auth_message`), so one name keeps one key:
/// the server's other names send a page here, and a pairing is made here alone. Browsers resolve `*.localhost` to
/// loopback themselves and treat it as a secure context, as they do 127.0.0.1.
pub const NAME: &str = "zero.localhost";

/// Whether `value` (a Host, or an Origin less its scheme) names this server: its name, 127.0.0.1 or localhost, on its
/// port.
fn ours(value: Option<&str>, port: u16) -> bool {
    value.is_some_and(|v| [NAME, "127.0.0.1", "localhost"].iter().any(|name| v == format!("{name}:{port}")))
}

async fn request(web: Arc<Web>, mut stream: TcpStream, port: u16, sealed: bool) {
    let mut read = BufReader::new(&mut stream);
    let Some(head) = read_head(&mut read).await else { return };
    // What the head's reader read beyond it: a request's body, or a socket's first frame.
    let early = read.buffer().to_vec();
    // Passed on by a proxy (Tailscale sets both, whatever the client sent): never this machine's own page.
    if head.header("x-forwarded-for").is_some() || head.header("x-forwarded-host").is_some() {
        return tailnet(web, stream, head, early).await;
    }
    if !ours(head.header("host"), port) {
        return refuse(&mut stream, "403 Forbidden", "Not this server's name").await;
    }
    let origin = head.header("origin").and_then(|o| o.strip_prefix("http://"));
    let named = |value: Option<&str>| value == Some(format!("{NAME}:{port}").as_str());
    let path = head.path.split('?').next().unwrap_or("/").to_string();
    match (head.method.as_str(), path.as_str()) {
        // A tab still open on an old name keeps its socket (its key is bound there) until it loads again.
        ("POST", "/pair") if !named(origin) => refuse(&mut stream, "403 Forbidden", "Not this page's origin").await,
        ("GET", "/ws") if !ours(origin, port) => refuse(&mut stream, "403 Forbidden", "Not this page's origin").await,
        // The start code, or one Zero for Mac minted; never over Tailscale (`tailnet`).
        ("POST", "/pair") => pair(&web, &mut stream, &head, early, &|typed: &str| web.zerod.browser_codes.admit(typed, &*web.admit)).await,
        ("GET", "/pair") => respond(&mut stream, "200 OK", "application/json", web.again.to_string().as_bytes()).await,
        ("GET", "/ws") => socket(web, stream, &head, early, sealed).await,
        // Zero for Chrome's link build on this Mac, and nothing else: no page, no other extension.
        ("GET", "/link") if head.header("origin") != Some(format!("chrome-extension://{}", crate::browser::LINK_EXTENSION).as_str()) => {
            refuse(&mut stream, "403 Forbidden", "Not Zero for Chrome's origin").await
        }
        ("GET", "/link") => link(web, stream, &head, early, crate::tunnel::Door::Here).await,
        ("GET", _) if !named(head.header("host")) => redirect(&mut stream, port, &head.path).await,
        ("GET", _) => file(&web, &mut stream, &path).await,
        _ => refuse(&mut stream, "405 Method Not Allowed", "No such request").await,
    }
}

/// A request Tailscale passed on (tailscale.rs), from a browser elsewhere on the user's tailnet: served only while
/// Tailscale serves this bridge, by this machine's own MagicDNS name, at https on 443. The page and its socket, a
/// pairing by a code a paired page made (never the startup code, nor Tailscale's word of who it is), and Zero for
/// Chrome's link by a paired key; none of the rest.
async fn tailnet(web: Arc<Web>, mut stream: TcpStream, head: Head, early: Vec<u8>) {
    let tailscale = &web.zerod.integrations.tailscale;
    let Some(name) = tailscale.name().filter(|name| [name.clone(), format!("{name}:443")].iter().any(|n| head.header("host") == Some(n)))
    else {
        return refuse(&mut stream, "403 Forbidden", "Not this server's name").await;
    };
    let origin = head.header("origin") == Some(format!("https://{name}").as_str());
    let path = head.path.split('?').next().unwrap_or("/").to_string();
    match (head.method.as_str(), path.as_str()) {
        ("POST", "/pair") | ("GET", "/ws") if !origin => refuse(&mut stream, "403 Forbidden", "Not this page's origin").await,
        ("POST", "/pair") => {
            // Who Tailscale says it is, for the log only: a tailnet address never admits a browser by itself.
            let who = head.header("tailscale-user-login").unwrap_or("someone");
            eprintln!("zerod: a browser on the tailnet ({who}, by {:?}) tries to pair", head.header("x-forwarded-for").unwrap_or(""));
            pair(&web, &mut stream, &head, early, &|typed: &str| tailscale.admit(typed)).await
        }
        ("GET", "/ws") => socket(web.clone(), stream, &head, early, false).await,
        ("GET", "/pair") => {
            refuse(&mut stream, "404 Not Found", "Make a code in Settings › Devices on a page that's paired, under Tailscale").await
        }
        // Zero for Chrome on another machine, by a paired extension's key alone (tunnel::Door::Tailnet).
        ("GET", "/link") if head.header("origin") != Some(format!("chrome-extension://{}", crate::browser::LINK_EXTENSION).as_str()) => {
            refuse(&mut stream, "403 Forbidden", "Not Zero for Chrome's origin").await
        }
        ("GET", "/link") => link(web, stream, &head, early, crate::tunnel::Door::Tailnet).await,
        ("GET", _) => file(&web, &mut stream, &path).await,
        _ => refuse(&mut stream, "405 Method Not Allowed", "No such request").await,
    }
}

async fn pair(web: &Web, stream: &mut TcpStream, head: &Head, mut body: Vec<u8>, admit: &(dyn Fn(&str) -> Result<(), Refused> + Sync)) {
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
    let body = serde_json::from_slice::<Value>(&body[..length.min(body.len())]).unwrap_or_default();
    // The key first: a malformed one is refused before the code is tried, so it spends no try.
    let Some(key) = body["key"].as_str().and_then(browser_key) else {
        return refuse(stream, "400 Bad Request", "That isn't a P-256 public key.").await;
    };
    match admit(body["code"].as_str().unwrap_or_default()) {
        Err(Refused::Wrong) => refuse(stream, "403 Forbidden", "That code isn't right.").await,
        Err(Refused::Gone) => refuse(stream, "410 Gone", "That code was used or has expired. Start zerod serve again for a new one.").await,
        Ok(()) => {
            let device = crate::devices::Device {
                key: device_key(&key),
                // The page's name for itself (its browser and system), as plain text.
                name: body["name"].as_str().and_then(crate::devices::plain_name).unwrap_or_else(|| "Browser".into()),
                kind: crate::devices::Kind::Browser,
                level: crate::devices::Level::Work,
                added_at: crate::now(),
                relay: None,
                mac: None,
                push: None,
                addresses: vec![],
                trusted: false,
                theirs: None,
                by_key: false,
                read_key: false,
                terminal: None,
                ssh: None,
                note: None,
            };
            match web.zerod.integrations.save_device(device) {
                Ok(_) => respond(stream, "200 OK", "application/json", json!({"paired": true}).to_string().as_bytes()).await,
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
    // A build's hashed file is never asked for again: a page switch waits for no round trip.
    let cache = if path.starts_with("assets/") { "private, max-age=31536000, immutable" } else { "no-store" };
    respond_kept(stream, "200 OK", content_type(path), "", cache, &data).await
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
    crate::images::base64(&sha1::Sha1::digest(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()))
}

async fn socket(web: Arc<Web>, mut stream: TcpStream, head: &Head, early: Vec<u8>, sealed: bool) {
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
    // The page's origin, as checked: what the browser signs.
    let origin = head.header("origin").unwrap_or_default().to_string();
    let (read, mut write) = stream.into_split();
    let mut read = std::io::Cursor::new(early).chain(read);
    // Its secrets unread (integrations.rs), no browser is known, and a refusal would have the page forget its key: it's
    // told why instead, and closed, its pairing kept for when they're fixed.
    if let Some(why) = web.zerod.integrations.damaged() {
        let damaged = json!({"event": "damaged", "error": why});
        let _ = write.write_all(&server_frame(1, damaged.to_string().as_bytes())).await;
        let _ = write.write_all(&server_frame(8, &[])).await;
        return;
    }
    // A fresh challenge for this connection alone, so no signature is good twice.
    let challenge: String = crate::noise::random::<32>().iter().map(|b| format!("{b:02x}")).collect();
    let challenged = json!({"event": "challenge", "challenge": challenge});
    if write.write_all(&server_frame(1, challenged.to_string().as_bytes())).await.is_err() {
        return;
    }
    // Then the proof, in a frame of no more than 4 KB: nothing larger is read from a connection not yet proved.
    let first = read_frame(&mut read, 4 << 10).await;
    let auth = first.and_then(|(_, _, data)| serde_json::from_slice::<Value>(&data).ok()).filter(|v| v["op"] == "auth");
    let Some(key) = auth.and_then(|auth| proved(&web, &auth, &origin, &challenge)) else {
        let refused = json!({"event": "refused", "error": "This browser isn't paired, or was removed: pair it again."});
        let _ = write.write_all(&server_frame(1, refused.to_string().as_bytes())).await;
        let _ = write.write_all(&server_frame(8, &[])).await;
        return;
    };
    if write.write_all(&server_frame(1, json!({"event": "authed"}).to_string().as_bytes())).await.is_err() {
        return;
    }
    // The device's connection on one end of a pipe; frames to lines on the other.
    let (ours, theirs) = tokio::io::duplex(1 << 20);
    tokio::spawn(crate::server::serve_browser(web.zerod.clone(), theirs, key.clone(), sealed));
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
                // Images both ways: answered here, as the tunnel answers a phone, beside the connection.
                if let Some((request, needs)) = device_op(&line) {
                    let (zerod, key, answers) = (web.zerod.clone(), key.clone(), frames.clone());
                    tokio::spawn(async move {
                        let answer = answer_device_op(&zerod, &key, request, needs).await;
                        let _ = answers.send((1, answer.to_string().into_bytes()));
                    });
                    continue;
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

/// Zero for Chrome's link build (build-dev/web/remote-browser.md): Noise over a WebSocket, each binary message one of
/// the tunnel's frames, answered as a device's straight here (tunnel::answer_link). The origin keeps pages out; the
/// handshake, with the key the extension paired by, is the proof.
async fn link(web: Arc<Web>, mut stream: TcpStream, head: &Head, early: Vec<u8>, door: crate::tunnel::Door) {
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
    // The tunnel's side: frames to it, and its frames back as binary messages. Bounded as the relay's conns are.
    let (to_tunnel, frames) = mpsc::channel::<Vec<u8>>(1024);
    let (from_tunnel, mut outgoing) = mpsc::channel::<Vec<u8>>(1024);
    let tunnel = tokio::spawn(crate::tunnel::answer_link(web.zerod.clone(), from_tunnel, frames, door));
    let (pongs, mut ponged) = mpsc::unbounded_channel::<Vec<u8>>();
    let writer = tokio::spawn(async move {
        loop {
            let frame = tokio::select! {
                frame = outgoing.recv() => match frame { Some(frame) => server_frame(2, &frame), None => break },
                pong = ponged.recv() => match pong { Some(data) => server_frame(10, &data), None => break },
            };
            if write.write_all(&frame).await.is_err() {
                break;
            }
        }
        let _ = write.write_all(&server_frame(8, &[])).await;
    });
    // A Noise message is at most 65535 bytes: none of the tunnel's frames is longer, and nothing longer is read.
    while let Some((last, opcode, data)) = read_frame(&mut read, 65535).await {
        match opcode {
            2 if last => {
                if to_tunnel.send(data).await.is_err() {
                    break;
                }
            }
            9 => {
                let _ = pongs.send(data);
            }
            10 => {}
            _ => break,
        }
    }
    // Closed: the tunnel's side hears its frames end and lets the device go as it does any.
    drop(to_tunnel);
    let _ = tunnel.await;
    writer.abort();
}

/// The tunnel's ops (tunnel.rs DEVICE_OPS) a browser makes too, at the level each needs: an image or a video up, whole
/// or in parts, and one down (device_ops.rs answers them as it answers a phone's); and the push token of the iPhone app's
/// page (tunnel.rs push_token).
pub(crate) const DEVICE_OPS: &[(&str, crate::devices::Level)] = {
    use crate::devices::Level::{Watch, Work};
    &[("image", Watch), ("downloadPart", Watch), ("upload", Work), ("uploadPart", Work), ("uploadDone", Work), ("pushToken", Watch)]
};

/// The request, if `line` is one of DEVICE_OPS, and the level it needs.
fn device_op(line: &[u8]) -> Option<(Value, crate::devices::Level)> {
    let request: Value = serde_json::from_slice(line).ok()?;
    let needs = DEVICE_OPS.iter().find(|(op, _)| request["op"] == *op)?.1;
    Some((request, needs))
}

async fn answer_device_op(zerod: &crate::server::Zerod, key: &str, request: Value, needs: crate::devices::Level) -> Value {
    let (id, op) = (request["id"].clone(), request["op"].as_str().unwrap_or_default().to_string());
    let level = zerod.integrations.devices.level(key);
    let answer = match level {
        Some(level) if level >= needs && level != crate::devices::Level::Never && op == "pushToken" => {
            crate::tunnel::push_token(zerod, key, &request)
        }
        // A file on another machine (`device`): asked there, at this browser's level, as a phone's is.
        Some(level)
            if level >= needs
                && level != crate::devices::Level::Never
                && let Some(device) = crate::federation::target(zerod, &request) =>
        {
            let mut request = request.clone();
            crate::federation::mark_agent(&mut request, false);
            crate::federation::forward(zerod, &device, request, level).await
        }
        // Its uploads kept by its own key: the point's bytes, as a phone's by its key's.
        Some(level) if level >= needs && level != crate::devices::Level::Never => {
            let device = key.strip_prefix("web-").unwrap_or(key);
            crate::device_ops::answer(zerod, device, &op, &request).await.unwrap_or_else(|| Err(format!("No {op} here")))
        }
        _ => Err(format!("{op} isn't open to this device")),
    };
    match answer {
        Ok(result) => json!({"id": id, "ok": true, "result": result}),
        Err(error) => json!({"id": id, "ok": false, "error": error}),
    }
}

/// The most a browser's message may hold, whole or joined from its fragments.
pub const MESSAGE_CAP: u64 = 16 << 20;

/// How long a printed code stays good.
pub const CODE_LIFE: Duration = Duration::from_secs(10 * 60);
