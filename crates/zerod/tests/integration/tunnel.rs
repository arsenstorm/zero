//! The devices' tunnel ended in zerod (tunnel.rs): phones and other Macs through a stand-in relay (plain ws://, the
//! relay protocol of apps/relay), pairing with codes, both Macs saying Pair, the direct path, sealed pushes, and the
//! app's own device ops.
// Its tests of what the standalone lacks (phones, the mesh, alerts) are left out of a standalone build, and
// the helpers only they use with them.
#![cfg_attr(feature = "standalone", allow(unused_imports, dead_code))]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::temp_dir;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, DuplexStream};
use tokio::net::{TcpListener, TcpStream, UnixStream};
use tokio::sync::mpsc;
use zerod::images::{base64, unbase64};
use zerod::noise::{Handshake, Joiner, Key, Transport, open_note, pieces};
use zerod::tunnel::{Codes, Invite};
use zerod::websocket::{Message, over, read_frame, server_frame};

/// A zerod on its own home, not yet serving its socket. Its tasks' agents hear what they're sent and say nothing.
pub(crate) fn zerod_in(home: &Path) -> zerod::server::Zerod {
    zerod_with(home, crate::endings::listening(Arc::new(Mutex::new(String::new()))))
}

/// A zerod on its own home whose tasks run `runtime`.
pub(crate) fn zerod_with(home: &Path, runtime: zerod::daemon::Runtime) -> zerod::server::Zerod {
    let commands = || Arc::new(zerod::integrations::Commands::default());
    let integrations = zerod::integrations::Integrations::open(home, commands());
    let zerod = zerod::server::Zerod {
        daemon: zerod::daemon::Daemon::open(home, runtime).unwrap(),
        inbox: zerod::inbox::Inbox::open(None, vec![]),
        integrations: integrations.clone(),
        following: zerod::following::Following::open(home, commands(), integrations),
        pads: Arc::new(zerod::pads::Pads::open(&home.join("scratchpads"))),
        later: Arc::new(zerod::later::Later::open(&home.join("later"))),
        loops: Arc::new(zerod::loops::Loops::open(&home.join("loops"))),
        browsers: zerod::browser::Browsers::open(home),
        desktop: Default::default(),
        places: Default::default(),
        notices: tokio::sync::broadcast::channel(64).0,
        peers: Arc::new(|_| true),
        browser_codes: Default::default(),
        mesh: Default::default(),
        terminals: Default::default(),
        heavy: Default::default(),
    };
    // Never the user's own input on this Mac: with no app, a test's user is away unless it says otherwise.
    zerod::alerts::idle_from(&zerod, || None);
    // Never the user's own Claude Code setup (~/.claude, ~/.claude.json and its MCP servers): one in its home.
    zerod.daemon.signins.set_claude_dir(home.join(".claude"));
    // Nor the user's home: what Zero writes there for a task (a Claude Code session, ~/Zero) goes in its own.
    zerod.daemon.place(home);
    zerod
}

/// A zerod on its own home, the app's ops allowed, and its socket.
pub(crate) async fn zerod_at(home: &Path) -> (PathBuf, zerod::server::Zerod) {
    served(home, zerod_in(home)).await
}

pub(crate) async fn served(home: &Path, zerod: zerod::server::Zerod) -> (PathBuf, zerod::server::Zerod) {
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
    for _ in 0..200 {
        if UnixStream::connect(&socket).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    (socket, zerod)
}

/// One request on a connection of its own: its result, or its error.
pub(crate) async fn call(socket: &Path, request: Value) -> Result<Value, String> {
    let stream = UnixStream::connect(socket).await.unwrap();
    let (read, mut write) = stream.into_split();
    let mut request = request;
    request["id"] = json!(1);
    write.write_all(format!("{request}\n").as_bytes()).await.unwrap();
    let mut lines = BufReader::new(read).lines();
    while let Some(line) = tokio::time::timeout(Duration::from_secs(10), lines.next_line()).await.expect("zerod answers").unwrap() {
        let answer: Value = serde_json::from_str(&line).unwrap();
        if answer["id"] == 1 {
            return if answer["ok"] == true { Ok(answer["result"].clone()) } else { Err(answer["error"].as_str().unwrap_or("").into()) };
        }
    }
    Err("closed".into())
}

/// Until `check` holds of the tunnel's status, for up to ten seconds.
pub(crate) async fn until(socket: &Path, check: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..500 {
        let status = call(socket, json!({"op": "tunnel"})).await.unwrap();
        if check(&status) {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("the tunnel never got there: {}", call(socket, json!({"op": "tunnel"})).await.unwrap())
}

/// A zerod with the tunnel the app hands over (its key, token and relay id), on `relay`, connected to it.
pub(crate) async fn host(home: &Path, relay: &Relay, mac: &str) -> (PathBuf, zerod::server::Zerod, Key) {
    host_with(home, zerod_in(home), relay, mac).await
}

pub(crate) async fn host_with(home: &Path, zerod: zerod::server::Zerod, relay: &Relay, mac: &str) -> (PathBuf, zerod::server::Zerod, Key) {
    let (socket, zerod) = served(home, zerod).await;
    let key = Key::random();
    let keys = json!({"key": base64(&key.bytes()), "token": format!("token-{mac}"), "mac": mac, "relay": relay.url});
    assert_eq!(call(&socket, json!({"op": "adoptTunnel", "args": keys})).await.unwrap()["adopted"], true);
    // The standalone's tunnel runs only once started on a relay it may use (`serve --relay`): this one, on this machine.
    if zerod::own::isolated() {
        zerod::tunnel::start_remote(&zerod, &relay.url).unwrap();
    }
    until(&socket, |s| s["status"] == "connected").await;
    (socket, zerod, key)
}

/// The relay as apps/relay is, in plain ws:// on this Mac: one Mac per id, phones' binary frames passed to it as
/// {conn, data} and back, and the pushes posted to it kept.
pub(crate) struct Relay {
    pub(crate) url: String,
    pub(crate) address: String,
    pub(crate) pushes: Arc<Mutex<Vec<Value>>>,
    registered: Arc<Mutex<HashMap<String, Value>>>,
    /// How many pushes still to refuse, as the real relay does over its limits (429).
    pub(crate) refusing: Arc<std::sync::atomic::AtomicUsize>,
}

type Macs = Arc<Mutex<HashMap<String, mpsc::UnboundedSender<Vec<u8>>>>>;
type Phones = Arc<Mutex<HashMap<String, mpsc::UnboundedSender<Vec<u8>>>>>;

pub(crate) async fn relay() -> Relay {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (pushes, registered) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(HashMap::new())));
    let (macs, phones): (Macs, Phones) = Default::default();
    let (kept, said) = (pushes.clone(), registered.clone());
    let refusing = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let refuse = refusing.clone();
    tokio::spawn(async move {
        let mut next = 0;
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            next += 1;
            let (kept, said, refuse) = (kept.clone(), said.clone(), refuse.clone());
            tokio::spawn(relayed(stream, format!("c{next}"), macs.clone(), phones.clone(), kept, said, refuse));
        }
    });
    Relay { url: format!("ws://{address}"), address, pushes, registered, refusing }
}

async fn relayed(
    stream: TcpStream, conn: String, macs: Macs, phones: Phones, pushes: Arc<Mutex<Vec<Value>>>,
    registered: Arc<Mutex<HashMap<String, Value>>>, refusing: Arc<std::sync::atomic::AtomicUsize>,
) {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    let mut first = String::new();
    read.read_line(&mut first).await.unwrap();
    let path = first.split(' ').nth(1).unwrap_or("").to_string();
    let mut length = 0;
    loop {
        let mut header = String::new();
        read.read_line(&mut header).await.unwrap();
        if let Some(n) = header.to_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap()
        }
        if header == "\r\n" {
            break;
        }
    }
    if path.starts_with("/push/") {
        let mut body = vec![0; length];
        read.read_exact(&mut body).await.unwrap();
        let refused = refusing.try_update(std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst, |n| n.checked_sub(1));
        if refused.is_ok() {
            let _ = write.write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").await;
            return;
        }
        pushes.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
        let _ = write.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").await;
        return;
    }
    write.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n").await.unwrap();
    let (frames, mut sending) = mpsc::unbounded_channel::<Vec<u8>>();
    tokio::spawn(async move {
        while let Some(frame) = sending.recv().await {
            if write.write_all(&frame).await.is_err() {
                break;
            }
        }
    });
    if let Some(mac) = path.strip_prefix("/mac/") {
        let mac = mac.to_string();
        macs.lock().unwrap().insert(mac.clone(), frames.clone());
        while let Some((_, opcode, data)) = read_frame(&mut read, zerod::websocket::MOST).await {
            match opcode {
                1 => {
                    let said: Value = serde_json::from_slice(&data).unwrap();
                    if said.get("push").is_some() {
                        registered.lock().unwrap().insert(mac.clone(), said["push"].clone());
                        continue;
                    }
                    let to = said["conn"].as_str().unwrap_or("").to_string();
                    let phone = phones.lock().unwrap().get(&to).cloned();
                    if said["close"] == true {
                        phones.lock().unwrap().remove(&to);
                        if let Some(phone) = phone {
                            let _ = phone.send(server_frame(8, &[]));
                        }
                    } else if let (Some(phone), Some(data)) = (phone, said["data"].as_str().and_then(unbase64)) {
                        let _ = phone.send(server_frame(2, &data));
                    }
                }
                9 => drop(frames.send(server_frame(10, &data))),
                8 => break,
                _ => {}
            }
        }
        macs.lock().unwrap().remove(&mac);
    } else if let Some(mac) = path.strip_prefix("/phone/") {
        let Some(to) = macs.lock().unwrap().get(mac).cloned() else { return };
        phones.lock().unwrap().insert(conn.clone(), frames.clone());
        let _ = to.send(server_frame(1, json!({"conn": conn, "open": true}).to_string().as_bytes()));
        while let Some((_, opcode, data)) = read_frame(&mut read, zerod::websocket::MOST).await {
            match opcode {
                2 => drop(to.send(server_frame(1, json!({"conn": conn, "data": base64(&data)}).to_string().as_bytes()))),
                8 => break,
                _ => {}
            }
        }
        if phones.lock().unwrap().remove(&conn).is_some() {
            let _ = to.send(server_frame(1, json!({"conn": conn, "close": true}).to_string().as_bytes()));
        }
    }
}

/// A phone's end of the tunnel, as TunnelLines is: frames on a socket, Noise as the initiator, then lines.
pub(crate) struct Phone {
    send: mpsc::UnboundedSender<Vec<u8>>,
    frames: mpsc::UnboundedReceiver<Vec<u8>>,
    transport: Transport,
    joiner: Joiner,
    next: u64,
    /// Lines that came while `call` waited for its answer: events, for `line` to give next.
    kept: std::collections::VecDeque<Value>,
    /// How long the Mac may say nothing before the link counts as closed: longer for a large answer on a busy Mac.
    pub(crate) quiet: Duration,
}

/// Through the relay to the Mac `mac`, whose key is `theirs`, saying `hello`. None: refused before the handshake
/// was done.
pub(crate) async fn phone(relay: &Relay, mac: &str, theirs: [u8; 32], key: &Key, hello: Value) -> Option<Phone> {
    let (frames_out, frames) = relay_conn(relay, mac).await?;
    shake(frames_out, frames, theirs, key, hello).await
}

/// A phone's socket through the relay to the Mac `mac`: frames out, frames in.
pub(crate) async fn relay_conn(relay: &Relay, mac: &str) -> Option<(mpsc::UnboundedSender<Vec<u8>>, mpsc::UnboundedReceiver<Vec<u8>>)> {
    let stream = TcpStream::connect(&relay.address).await.unwrap();
    let (send, mut receive) = over(stream, &relay.address, &format!("/phone/{mac}"), &[]).await.ok()?;
    let (frames_out, mut outgoing) = mpsc::unbounded_channel::<Vec<u8>>();
    let (arrived, frames) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(frame) = outgoing.recv().await {
            if send.send(Message::Binary(frame)).is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        while let Some(message) = receive.recv().await {
            if let Message::Binary(frame) = message
                && arrived.send(frame).is_err()
            {
                break;
            }
        }
    });
    Some((frames_out, frames))
}

/// The direct path: frames as a 2-byte length and the frame.
pub(crate) async fn direct(address: std::net::SocketAddr, theirs: [u8; 32], key: &Key, hello: Value) -> Option<Phone> {
    direct_over(TcpStream::connect(address).await.ok()?, theirs, key, hello).await
}

/// The same over any stream; the Mac's keepalives (empty frames) skipped.
pub(crate) async fn direct_over<S: AsyncRead + AsyncWrite + Send + 'static>(
    stream: S, theirs: [u8; 32], key: &Key, hello: Value,
) -> Option<Phone> {
    let (mut read, mut write) = tokio::io::split(stream);
    let (frames_out, mut outgoing) = mpsc::unbounded_channel::<Vec<u8>>();
    let (arrived, frames) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(frame) = outgoing.recv().await {
            let mut framed = (frame.len() as u16).to_be_bytes().to_vec();
            framed.extend(frame);
            if write.write_all(&framed).await.is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        loop {
            let mut length = [0; 2];
            if read.read_exact(&mut length).await.is_err() {
                break;
            }
            let mut frame = vec![0; u16::from_be_bytes(length) as usize];
            if read.read_exact(&mut frame).await.is_err() || (!frame.is_empty() && arrived.send(frame).is_err()) {
                break;
            }
        }
    });
    shake(frames_out, frames, theirs, key, hello).await
}

async fn shake(
    send: mpsc::UnboundedSender<Vec<u8>>, mut frames: mpsc::UnboundedReceiver<Vec<u8>>, theirs: [u8; 32], key: &Key, hello: Value,
) -> Option<Phone> {
    let mut handshake = Handshake::new(true, key.clone());
    send.send(handshake.write(&[]).unwrap()).ok()?;
    let answer = tokio::time::timeout(Duration::from_secs(5), frames.recv()).await.ok()??;
    handshake.read(&answer).ok()?;
    assert_eq!(handshake.remote(), Some(theirs), "the Mac is the one in the invite");
    send.send(handshake.write(hello.to_string().as_bytes()).unwrap()).ok()?;
    let transport = handshake.split().unwrap();
    Some(Phone::new(send, frames, transport))
}

impl Phone {
    /// A phone's end once its handshake is done.
    pub(crate) fn new(send: mpsc::UnboundedSender<Vec<u8>>, frames: mpsc::UnboundedReceiver<Vec<u8>>, transport: Transport) -> Phone {
        Phone { send, frames, transport, joiner: Joiner::default(), next: 0, kept: Default::default(), quiet: Duration::from_secs(5) }
    }

    /// The next line from the Mac; none once it has closed (or said nothing for `quiet`, five seconds unless set).
    pub(crate) async fn line(&mut self) -> Option<Value> {
        match self.kept.pop_front() {
            Some(line) => Some(line),
            None => self.next_line().await,
        }
    }

    async fn next_line(&mut self) -> Option<Value> {
        loop {
            let frame = tokio::time::timeout(self.quiet, self.frames.recv()).await.ok()??;
            if let Some(line) = self.joiner.add(&frame, &mut self.transport.receive).ok()? {
                return serde_json::from_slice(&line).ok();
            }
        }
    }

    /// Whether the Mac closes the link within `within`, this side saying nothing.
    pub(crate) async fn closes(&mut self, within: Duration) -> bool {
        tokio::time::timeout(within, async { while self.frames.recv().await.is_some() {} }).await.is_ok()
    }

    /// An empty frame, as the apps' keepalive on the direct path: a quiet link stays open.
    pub(crate) fn keepalive(&self) {
        let _ = self.send.send(vec![]);
    }

    fn say(&mut self, line: &Value) {
        self.say_bytes(line.to_string().as_bytes())
    }

    fn say_bytes(&mut self, line: &[u8]) {
        for frame in pieces(line, &mut self.transport.send).unwrap() {
            let _ = self.send.send(frame);
        }
    }

    /// A request's answer: its result or its error; "closed" when the Mac closed instead.
    pub(crate) async fn call(&mut self, request: Value) -> Result<Value, String> {
        let id = self.ask(request);
        self.answer(id).await
    }

    /// A request sent without waiting for its answer, as a page sends several parts at once: its id, for `answer`.
    pub(crate) fn ask(&mut self, mut request: Value) -> u64 {
        self.next += 1;
        request["id"] = json!(self.next);
        self.say(&request);
        self.next
    }

    /// The answer to `ask`'s `id`, in whatever order answers come: the other lines kept for `line` and `answer`.
    pub(crate) async fn answer(&mut self, id: u64) -> Result<Value, String> {
        let result =
            |line: Value| if line["ok"] == true { Ok(line["result"].clone()) } else { Err(line["error"].as_str().unwrap_or("").into()) };
        if let Some(at) = self.kept.iter().position(|line| line["id"] == id) {
            return result(self.kept.remove(at).unwrap());
        }
        while let Some(line) = self.next_line().await {
            if line["id"] == id {
                return result(line);
            }
            self.kept.push_back(line);
        }
        Err("closed".into())
    }
}

/// A code on offer, as its invite.
/// A pair link for the device the tests pair through the relay: a phone in Zero, a browser in the standalone, which serves
/// no phone (`hello`).
pub(crate) async fn code(socket: &Path, level: &str) -> Invite {
    let args = match zerod::own::isolated() {
        true => json!({"level": level, "kind": "browser"}),
        false => json!({"level": level}),
    };
    let offered = call(socket, json!({"op": "pairCode", "args": args})).await.unwrap();
    Invite::parse(offered["link"].as_str().unwrap()).expect("a pair link")
}

/// That device's hello with `code`: a browser says so in the standalone.
pub(crate) fn hello(name: &str, code: &str) -> Value {
    match zerod::own::isolated() {
        true => json!({"name": name, "code": code, "kind": "browser"}),
        false => json!({"name": name, "code": code}),
    }
}

/// The kind that device is kept as.
pub(crate) fn kind() -> &'static str {
    if zerod::own::isolated() { "browser" } else { "phone" }
}

pub(crate) fn device<'a>(devices: &'a Value, key: &Key) -> Option<&'a Value> {
    devices.as_array().unwrap().iter().find(|d| d["key"] == base64(&key.public()))
}

#[tokio::test]
async fn a_phone_pairs_through_the_relay_and_comes_back_without_a_code() {
    let (dir, relay) = (temp_dir("tunnel-1"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m1").await;
    let invite = code(&socket, "work").await;
    assert_eq!((invite.mac.as_str(), invite.key, invite.relay.as_str()), ("m1", mac.public(), relay.url.as_str()));
    let key = Key::random();
    let mut paired = phone(&relay, "m1", mac.public(), &key, hello("Phone", &invite.code)).await.unwrap();
    paired.call(json!({"op": "list"})).await.expect("a paired phone lists tasks");
    let devices = call(&socket, json!({"op": "devices"})).await.unwrap();
    let saved = device(&devices, &key).expect("the phone is one of zerod's devices");
    assert_eq!((saved["name"].as_str(), saved["kind"].as_str(), saved["level"].as_str()), (Some("Phone"), Some(kind()), Some("work")));
    drop(paired);
    let mut again = phone(&relay, "m1", mac.public(), &key, json!({"name": "Phone"})).await.unwrap();
    again.call(json!({"op": "list"})).await.expect("paired once, it comes back without a code");
}

#[tokio::test]
async fn a_spent_or_wrong_code_and_a_stranger_are_refused() {
    let (dir, relay) = (temp_dir("tunnel-2"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m2").await;
    let invite = code(&socket, "work").await;
    let mut stranger = phone(&relay, "m2", mac.public(), &Key::random(), json!({"name": "Stranger"})).await.unwrap();
    assert_eq!(stranger.call(json!({"op": "list"})).await, Err("closed".into()), "no code, not paired: closed");
    let mut first = phone(&relay, "m2", mac.public(), &Key::random(), hello("A", &invite.code)).await.unwrap();
    first.call(json!({"op": "list"})).await.unwrap();
    let mut second = phone(&relay, "m2", mac.public(), &Key::random(), hello("B", &invite.code)).await.unwrap();
    assert_eq!(second.call(json!({"op": "list"})).await, Err("closed".into()), "a code pairs one device");
    let mut wrong = phone(&relay, "m2", mac.public(), &Key::random(), hello("C", "000000x")).await.unwrap();
    assert_eq!(wrong.call(json!({"op": "list"})).await, Err("closed".into()));
    assert_eq!(call(&socket, json!({"op": "devices"})).await.unwrap().as_array().unwrap().len(), 1);
}

/// A key the standalone doesn't know is told so once the handshake is done, sealed, then closed: its page forgets its
/// pairing on that word alone. Nothing is said before the handshake ends, and a known key is never told.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn an_unknown_key_is_told_it_is_forgotten_sealed_after_the_handshake() {
    let (dir, relay) = (temp_dir("tunnel-forgotten"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m9").await;
    let (send, mut frames) = relay_conn(&relay, "m9").await.unwrap();
    let mut handshake = Handshake::new(true, Key::random());
    send.send(handshake.write(&[]).unwrap()).unwrap();
    let second = tokio::time::timeout(Duration::from_secs(5), frames.recv()).await.unwrap().unwrap();
    assert!(handshake.read(&second).unwrap().is_empty(), "message 2 is the handshake's alone");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(frames.try_recv().is_err(), "nothing else before message 3");
    send.send(handshake.write(json!({"name": "Gone"}).to_string().as_bytes()).unwrap()).unwrap();
    // Read through the link's own keys: sealed, never in the clear.
    let mut gone = Phone::new(send, frames, handshake.split().unwrap());
    assert_eq!(gone.line().await, Some(json!({"forgotten": true})));
    assert!(gone.closes(Duration::from_secs(5)).await, "then closed");

    let invite = code(&socket, "work").await;
    let key = Key::random();
    let mut paired = phone(&relay, "m9", mac.public(), &key, hello("Phone", &invite.code)).await.unwrap();
    paired.call(json!({"op": "list"})).await.unwrap();
    drop(paired);
    let mut again = phone(&relay, "m9", mac.public(), &key, json!({"name": "Phone"})).await.unwrap();
    again.call(json!({"op": "list"})).await.expect("a known key is served, not told");
    call(&socket, json!({"op": "removeDevice", "key": base64(&key.public())})).await.unwrap();
    let mut removed = phone(&relay, "m9", mac.public(), &key, json!({"name": "Phone"})).await.unwrap();
    assert_eq!(removed.line().await, Some(json!({"forgotten": true})), "removed, it's unknown again");
}

/// Zero keeps the bare close its apps expect: an unknown key is told nothing.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn zero_closes_an_unknown_key_with_nothing_said() {
    let (dir, relay) = (temp_dir("tunnel-bare-close"), relay().await);
    let (_socket, _zerod, mac) = host(&dir, &relay, "m10").await;
    let mut stranger = phone(&relay, "m10", mac.public(), &Key::random(), json!({"name": "Gone"})).await.unwrap();
    assert_eq!(stranger.line().await, None, "closed, nothing said");
}

/// Zero's own build serves no join (join.rs is the standalone's): message 1's payload is ignored as before, so message 2
/// says nothing, and a join's message 3, even with a code on offer, is closed with nothing added.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn zero_serves_no_join() {
    let (dir, relay) = (temp_dir("tunnel-join"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "mj").await;
    code(&socket, "work").await;
    for way in [&b"zero join key v1"[..], b"zero join ask v1"] {
        let (send, mut frames) = relay_conn(&relay, "mj").await.unwrap();
        let mut handshake = Handshake::new(true, Key::random());
        send.send(handshake.write(way).unwrap()).unwrap();
        let second = tokio::time::timeout(Duration::from_secs(5), frames.recv()).await.unwrap().unwrap();
        assert_eq!(handshake.read(&second).unwrap(), b"", "message 2 as before: no record");
        assert_eq!(handshake.remote(), Some(mac.public()));
        send.send(handshake.write(br#"{"name":"Laptop","proof":"AAAA"}"#).unwrap()).unwrap();
        let mut link = Phone::new(send, frames, handshake.split().unwrap());
        assert_eq!(link.call(json!({"op": "list"})).await, Err("closed".into()));
    }
    assert_eq!(call(&socket, json!({"op": "devices"})).await.unwrap().as_array().unwrap().len(), 0);
}

#[test]
fn codes_expire_and_wrong_tries_burn_them() {
    use zerod::devices::Level;
    let mut codes = Codes::default();
    let code = codes.offer(Level::Work, 1000);
    assert_eq!(codes.take(&code, 1000 + 5 * 60 + 1), None, "five minutes, then gone");
    let code = codes.offer(Level::Owner, 2000);
    assert_eq!(codes.take(&code, 2001), Some(Level::Owner));
    assert_eq!(codes.take(&code, 2002), None, "spent");
    let code = codes.offer(Level::Work, 3000);
    for _ in 0..5 {
        assert_eq!(codes.take("nope", 3001), None)
    }
    assert_eq!(codes.take(&code, 3002), None, "five wrong tries burn every code on offer");
    let code = codes.offer(Level::Work, 4000);
    assert_eq!(codes.take(&code, 4001), Some(Level::Work), "a new code after them works");
}

// A phone's own: the standalone serves no phone.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_phone_paired_at_watch_is_as_any_phone_and_its_push_token_is_kept() {
    let (dir, relay) = (temp_dir("tunnel-3"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m3").await;
    let invite = code(&socket, "watch").await;
    let key = Key::random();
    let mut watch = phone(&relay, "m3", mac.public(), &key, json!({"name": "Watch", "code": invite.code})).await.unwrap();
    watch.call(json!({"op": "list"})).await.unwrap();
    // Paired by a code that said Watch: one level (the user, 2026-12-05), so it is answered by the op, not a level.
    let sent = watch.call(json!({"op": "send", "session": "x", "text": "hi"})).await.unwrap_err();
    assert!(!sent.contains("isn't open to this device"), "{sent}");
    assert!(watch.call(json!({"op": "asDevice", "key": "other"})).await.is_err(), "a link's device is said once, by its key");
    assert!(watch.call(json!({"op": "adoptTunnel", "args": {}})).await.is_err());
    let at_the_mac = watch.call(json!({"op": "openTerminal", "session": "x"})).await.unwrap_err();
    assert!(at_the_mac.contains("Only on the Mac"), "{at_the_mac}");
    watch.call(json!({"op": "pushToken", "token": "apns-1"})).await.unwrap();
    let devices = call(&socket, json!({"op": "devices"})).await.unwrap();
    assert_eq!(device(&devices, &key).unwrap()["push"], "apns-1");
    for _ in 0..200 {
        if relay.registered.lock().unwrap().get("m3") == Some(&json!(["apns-1"])) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("the relay was never told the phone's push token: {:?}", relay.registered.lock().unwrap());
}

#[tokio::test]
async fn the_tunnel_is_adopted_once() {
    let (dir, relay) = (temp_dir("tunnel-4"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m4").await;
    let other = json!({"key": base64(&Key::random().bytes()), "token": "t", "mac": "else", "relay": relay.url});
    assert_eq!(call(&socket, json!({"op": "adoptTunnel", "args": other})).await.unwrap()["adopted"], false);
    let status = call(&socket, json!({"op": "tunnel"})).await.unwrap();
    assert_eq!((status["mac"].as_str(), status["key"].as_str()), (Some("m4"), Some(base64(&mac.public()).as_str())));
    let kept = std::fs::read_to_string(dir.join("secrets.json")).unwrap();
    assert!(kept.contains(&base64(&mac.bytes())), "the key is kept in the vault");
    assert!(!status.to_string().contains(&base64(&mac.bytes())), "the private key is never told");
}

/// B enters A's code; both see the same check code; neither lists the other until both say Pair.
pub(crate) async fn pair(
    a: &Path, b: &Path, a_level: &str, b_level: &str, a_says: bool, b_says: bool,
) -> (Result<Value, String>, Result<Value, String>) {
    // A code for any kind, as Zero.app makes one for a Mac (`code` makes a browser's in the standalone).
    let offered = call(a, json!({"op": "pairCode", "args": {"level": a_level}})).await.unwrap();
    let invite = Invite::parse(offered["link"].as_str().unwrap()).expect("a pair link");
    let started = call(b, json!({"op": "pairWith", "args": {"link": invite.link(), "level": b_level}})).await.unwrap();
    let check = started["check"].as_str().unwrap().to_string();
    assert_eq!(check.len(), 6);
    let waiting = until(a, |s| s["pairings"].as_array().is_some_and(|p| !p.is_empty())).await;
    let theirs = &waiting["pairings"][0];
    assert_eq!(theirs["check"], check, "both Macs show the same check code");
    assert_eq!(call(a, json!({"op": "devices"})).await.unwrap(), json!([]), "nothing saved before both say Pair");
    assert_eq!(call(b, json!({"op": "devices"})).await.unwrap(), json!([]));
    let (a_pairing, b_pairing) = (theirs["id"].clone(), started["pairing"].clone());
    let (a_socket, b_socket) = (a.to_path_buf(), b.to_path_buf());
    let a_done =
        tokio::spawn(async move { call(&a_socket, json!({"op": "pairConfirm", "args": {"pairing": a_pairing, "ok": a_says}})).await });
    let b_done = call(&b_socket, json!({"op": "pairConfirm", "args": {"pairing": b_pairing, "ok": b_says}})).await;
    (a_done.await.unwrap(), b_done)
}

#[tokio::test]
async fn two_macs_pair_only_when_both_say_pair_and_then_link() {
    let relay = relay().await;
    let (a_dir, b_dir) = (temp_dir("tunnel-5"), temp_dir("tunnel-6"));
    let (a, _a, a_key) = host(&a_dir, &relay, "mac-a").await;
    let (b, _b, b_key) = host(&b_dir, &relay, "mac-b").await;
    let (a_done, b_done) = pair(&a, &b, "owner", "work", true, true).await;
    a_done.unwrap();
    b_done.unwrap();
    let on_a = call(&a, json!({"op": "devices"})).await.unwrap();
    let b_there = device(&on_a, &b_key).expect("A lists B");
    assert_eq!((b_there["kind"].as_str(), b_there["level"].as_str(), b_there["mac"].as_str()), (Some("mac"), Some("owner"), Some("mac-b")));
    let on_b = call(&b, json!({"op": "devices"})).await.unwrap();
    let a_there = device(&on_b, &a_key).expect("B lists A");
    assert_eq!(
        (a_there["level"].as_str(), a_there["mac"].as_str(), a_there["relay"].as_str()),
        (Some("work"), Some("mac-a"), Some(relay.url.as_str()))
    );
    // Paired, each links to the other on its own, through the relay here.
    until(&a, |s| s["links"][base64(&b_key.public())].is_string()).await;
    until(&b, |s| s["links"][base64(&a_key.public())].is_string()).await;
}

#[tokio::test]
async fn a_cancel_on_either_mac_saves_nothing() {
    let relay = relay().await;
    for (a_says, b_says) in [(false, true), (true, false)] {
        let (a_dir, b_dir) = (temp_dir(&format!("tunnel-7-{a_says}")), temp_dir(&format!("tunnel-8-{a_says}")));
        let (a, _a, _) = host(&a_dir, &relay, &format!("a-{a_says}")).await;
        let (b, _b, _) = host(&b_dir, &relay, &format!("b-{b_says}")).await;
        let (a_done, b_done) = pair(&a, &b, "owner", "owner", a_says, b_says).await;
        assert!(a_done.is_err() && b_done.is_err(), "{a_done:?} {b_done:?}");
        assert_eq!(call(&a, json!({"op": "devices"})).await.unwrap(), json!([]));
        assert_eq!(call(&b, json!({"op": "devices"})).await.unwrap(), json!([]));
    }
}

// A phone's: the standalone serves no phone.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn the_direct_path_closes_strangers_and_serves_devices() {
    let (dir, relay) = (temp_dir("tunnel-9"), relay().await);
    let (socket, zerod, mac) = host(&dir, &relay, "m5").await;
    let address = zerod::tunnel::listen(zerod, "127.0.0.1:0").await.unwrap();
    let mut stranger = direct(address, mac.public(), &Key::random(), json!({"name": "Stranger"})).await.unwrap();
    assert_eq!(stranger.call(json!({"op": "list"})).await, Err("closed".into()));
    let invite = code(&socket, "work").await;
    let key = Key::random();
    let mut paired = phone(&relay, "m5", mac.public(), &key, json!({"name": "Phone", "code": invite.code})).await.unwrap();
    paired.call(json!({"op": "list"})).await.unwrap();
    let mut near = direct(address, mac.public(), &key, json!({"name": "Phone"})).await.unwrap();
    near.call(json!({"op": "list"})).await.expect("a paired device over the direct path");
}

/// The relay's TLS, against something that isn't TLS: an error said, not a panic (the socket's task would die and the
/// Devices page say Connecting for ever).
#[tokio::test]
async fn a_relay_that_isnt_tls_is_an_error() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
        }
    });
    let opened = zerod::tunnel::open(&format!("wss://127.0.0.1:{port}"), "/mac/x", &[]).await;
    assert!(opened.is_err());
    assert!(zerod::tunnel::open("ftp://relay", "/mac/x", &[]).await.is_err());
}

#[test]
fn only_private_and_tailscale_addresses_reach_the_port() {
    for near in ["192.168.1.20", "10.0.0.2", "172.20.1.1", "169.254.3.4", "100.101.102.103", "fe80::1", "fd7a:115c:a1e0::5", "fd12::1"] {
        assert!(zerod::tunnel::near(near.parse().unwrap()), "{near}")
    }
    // This Mac's own processes aren't the user's devices: any of them could try codes and burn them.
    for far in ["8.8.8.8", "100.200.0.1", "2001:4860::8888", "172.32.0.1", "127.0.0.1", "::1", "::ffff:127.0.0.1"] {
        assert!(!zerod::tunnel::near(far.parse().unwrap()), "{far}")
    }
}

// A phone's own: the standalone serves no phone.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_push_is_sealed_for_each_phone() {
    let (dir, relay) = (temp_dir("tunnel-10"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m6").await;
    let mut keys = vec![];
    for (name, token) in [("One", "apns-1"), ("Two", "apns-2")] {
        let invite = code(&socket, "work").await;
        let key = Key::random();
        let mut paired = phone(&relay, "m6", mac.public(), &key, json!({"name": name, "code": invite.code})).await.unwrap();
        paired.call(json!({"op": "pushToken", "token": token})).await.unwrap();
        keys.push((key, token));
    }
    let note = json!({"session": "s1", "title": "A task", "body": "needs you"});
    let payload = json!({"aps": {"alert": {"title": "Zero", "body": "A task has news"}, "mutable-content": 1}});
    let sent = call(&socket, json!({"op": "push", "args": {"payload": payload, "note": note, "collapse": "s1"}})).await.unwrap();
    assert_eq!(sent["fallback"], json!([]));
    let pushes = relay.pushes.lock().unwrap().clone();
    assert_eq!(pushes.len(), 2, "{pushes:?}");
    for (key, token) in &keys {
        let push = pushes.iter().find(|p| p["token"] == *token).expect("one push per phone");
        assert_eq!((push["collapse"].as_str(), push["quiet"].as_bool()), (Some("s1"), Some(false)));
        assert_eq!(push["payload"]["aps"]["mutable-content"], 1);
        let sealed = unbase64(push["payload"]["zero"].as_str().unwrap()).unwrap();
        let opened: Value = serde_json::from_slice(&open_note(&sealed, key, &mac.public()).unwrap()).unwrap();
        assert_eq!(opened, note, "sealed for that phone alone");
        assert!(!push.to_string().contains("needs you"), "the words go only sealed");
    }
}

/// The tokens the relay was last told for the Mac `mac`, once `test` holds of them.
async fn registered(relay: &Relay, mac: &str, test: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..200 {
        let said = relay.registered.lock().unwrap().get(mac).cloned().unwrap_or_default();
        if test(&said) {
            return said;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the relay wasn't told: {:?}", relay.registered.lock().unwrap().get(mac))
}

/// The iPhone app's page, a browser: its pushes sealed for the note key its app keeps (WebKit never gives out the
/// page's own), saying which Mac sealed them. A note key that isn't 32 bytes is refused.
#[tokio::test]
async fn a_browsers_push_is_sealed_for_its_note_key() {
    let (dir, relay) = (temp_dir("tunnel-push-page"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m-page").await;
    let invite = crate::remote::browser_code(&socket).await;
    let hello = crate::remote::hello(Some(&invite.code));
    let mut page = phone(&relay, "m-page", mac.public(), &Key::random(), hello).await.unwrap();
    for bad in [json!(""), json!("not base64!"), json!(base64(&[7; 31])), json!(7)] {
        let refused = page.call(json!({"op": "pushToken", "token": "apns-page", "note": bad})).await;
        assert!(refused.is_err(), "{bad}: {refused:?}");
    }
    let notify = Key::random();
    page.call(json!({"op": "pushToken", "token": "apns-page", "note": base64(&notify.public())})).await.unwrap();
    registered(&relay, "m-page", |said| *said == json!(["apns-page"])).await;
    let note = json!({"session": "s1", "title": "A task", "body": "needs you"});
    let payload = json!({"aps": {"alert": {"title": "Zero", "body": "A task has news"}, "mutable-content": 1}});
    let sent = call(&socket, json!({"op": "push", "args": {"payload": payload, "note": note}})).await.unwrap();
    assert_eq!(sent["fallback"], json!([]));
    let pushes = relay.pushes.lock().unwrap().clone();
    assert_eq!(pushes.len(), 1, "{pushes:?}");
    assert_eq!(pushes[0]["token"], "apns-page");
    assert_eq!(pushes[0]["payload"]["from"], base64(&mac.public()), "which Mac sealed it");
    let sealed = unbase64(pushes[0]["payload"]["zero"].as_str().unwrap()).unwrap();
    let opened: Value = serde_json::from_slice(&open_note(&sealed, &notify, &mac.public()).unwrap()).unwrap();
    assert_eq!(opened, note, "sealed for the note key");
}

/// The old native phone and the page on one iPhone hold one token: one push, sealed for the note key. A page with no
/// note key still gets its push, its words left out (nothing could open them), not skipped.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn one_push_per_token_across_a_phone_and_a_page() {
    let (dir, relay) = (temp_dir("tunnel-push-one"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m-one").await;
    let invite = code(&socket, "work").await;
    let mut native = phone(&relay, "m-one", mac.public(), &Key::random(), json!({"name": "Phone", "code": invite.code})).await.unwrap();
    native.call(json!({"op": "pushToken", "token": "apns-1"})).await.unwrap();
    let notify = Key::random();
    for (token, note) in [("apns-1", Some(base64(&notify.public()))), ("apns-2", None)] {
        let invite = crate::remote::browser_code(&socket).await;
        let hello = crate::remote::hello(Some(&invite.code));
        let mut page = phone(&relay, "m-one", mac.public(), &Key::random(), hello).await.unwrap();
        page.call(json!({"op": "pushToken", "token": token, "note": note})).await.unwrap();
    }
    let said = registered(&relay, "m-one", |said| said.as_array().is_some_and(|t| t.len() == 2)).await;
    assert_eq!(said, json!(["apns-1", "apns-2"]), "each token once");
    let note = json!({"session": "s1", "body": "needs you"});
    let payload = json!({"aps": {"alert": {"title": "Zero", "body": "A task has news"}, "mutable-content": 1}});
    call(&socket, json!({"op": "push", "args": {"payload": payload, "note": note}})).await.unwrap();
    let pushes = relay.pushes.lock().unwrap().clone();
    assert_eq!(pushes.len(), 2, "{pushes:?}");
    let one = pushes.iter().find(|p| p["token"] == "apns-1").unwrap();
    let sealed = unbase64(one["payload"]["zero"].as_str().unwrap()).unwrap();
    assert!(open_note(&sealed, &notify, &mac.public()).is_ok(), "sealed for the page's note key, not the phone's");
    let two = pushes.iter().find(|p| p["token"] == "apns-2").unwrap();
    assert_eq!((two["payload"].get("zero"), &two["payload"]["aps"]["alert"]["body"]), (None, &json!("A task has news")));
}

// Zero.app answering a phone's ops: the standalone has no app, and serves no phone.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn the_apps_own_device_ops_go_to_the_app_and_are_kept_for_when_it_is_closed() {
    let (dir, relay) = (temp_dir("tunnel-11"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m7").await;
    let invite = code(&socket, "work").await;
    let mut paired = phone(&relay, "m7", mac.public(), &Key::random(), json!({"name": "Phone", "code": invite.code})).await.unwrap();
    // Zero.app, answering what only it can.
    let app = UnixStream::connect(&socket).await.unwrap();
    let (read, mut write) = app.into_split();
    write.write_all(b"{\"id\":1,\"op\":\"serveDevices\"}\n").await.unwrap();
    let mut lines = BufReader::new(read).lines();
    assert!(lines.next_line().await.unwrap().unwrap().contains("\"ok\":true"));
    let asking = tokio::spawn(async move {
        let answer = paired.call(json!({"op": "models", "provider": "claude"})).await;
        (paired, answer)
    });
    let asked: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!((asked["event"].as_str(), asked["request"]["op"].as_str()), (Some("deviceOp"), Some("models")));
    assert_eq!(asked["level"], "work");
    let answer = json!({"id": 2, "op": "deviceAnswer", "args": {"ticket": asked["ticket"], "result": [{"id": "opus"}]}});
    write.write_all(format!("{answer}\n").as_bytes()).await.unwrap();
    let (mut paired, answered) = asking.await.unwrap();
    assert_eq!(answered.unwrap(), json!([{"id": "opus"}]));
    drop((write, lines));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        paired.call(json!({"op": "models", "provider": "claude"})).await.unwrap(),
        json!([{"id": "opus"}]),
        "kept for the app closed"
    );
    let closed = paired.call(json!({"op": "sidebar"})).await.unwrap_err();
    assert!(closed.contains("Zero isn't open"), "{closed}");
    // A phone's own grant (devices.rs's PHONE): it lists the MCP servers, and changes no setting.
    assert_eq!(paired.call(json!({"op": "mcpServers"})).await.unwrap(), json!([]));
    let refused = paired.call(json!({"op": "configure", "ttl": 60})).await.unwrap_err();
    assert!(refused.contains("this device"), "a work phone changes no setting: {refused}");
}

/// A phone through the relay mints no code for a page (`browserCode`, Zero for Mac's alone), the gate open.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_phone_through_the_relay_mints_no_browser_code() {
    let (dir, relay) = (temp_dir("tunnel-browser-code"), relay().await);
    let open = Arc::new(zerod::web::BrowserCodes::new(Arc::new(|_| true)));
    let zerod = zerod::server::Zerod { browser_codes: open, ..zerod_in(&dir) };
    let (socket, _zerod, mac) = host_with(&dir, zerod, &relay, "m8").await;
    let invite = code(&socket, "owner").await;
    let mut paired = phone(&relay, "m8", mac.public(), &Key::random(), json!({"name": "Phone", "code": invite.code})).await.unwrap();
    let refused = paired.call(json!({"op": "browserCode"})).await;
    assert!(refused.is_err(), "{refused:?}");
}

/// A zerod with a tunnel of its own and no relay: only the direct path.
pub(crate) fn direct_only(name: &str) -> (zerod::server::Zerod, Key) {
    let zerod = zerod_in(&temp_dir(name));
    let key = Key::random();
    let keys = zerod::tunnel::Keys { key: base64(&key.bytes()), token: "t".into(), mac: "m".into(), relay: String::new() };
    assert!(zerod.integrations.adopt_tunnel(keys, vec![]).unwrap());
    (zerod, key)
}

/// A paired device's key, saved as zerod's: a Mac, known by its key in either build.
fn paired(zerod: &zerod::server::Zerod, level: zerod::devices::Level) -> Key {
    let key = Key::random();
    let device = zerod::devices::Device {
        key: base64(&key.public()),
        name: "Device".into(),
        kind: zerod::devices::Kind::Mac,
        level,
        added_at: 0,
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
    zerod.integrations.save_device(device).unwrap();
    key
}

/// A connection to the direct path from `from`, as the listener hands it over.
pub(crate) fn connect_from(zerod: &zerod::server::Zerod, from: &str) -> DuplexStream {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    tokio::spawn(zerod::tunnel::accept(zerod.clone(), theirs, from.parse().unwrap()));
    ours
}

/// When the Mac closes the connection (everything it says before skipped), from `since`.
async fn closed_after(stream: &mut DuplexStream, since: tokio::time::Instant) -> Duration {
    let mut buffer = [0; 1024];
    while let Ok(1..) = stream.read(&mut buffer).await {}
    since.elapsed()
}

#[tokio::test(start_paused = true)]
async fn a_silent_direct_connection_is_closed_and_each_address_gets_four() {
    let (zerod, _) = direct_only("tunnel-12");
    let started = tokio::time::Instant::now();
    let mut silent: Vec<DuplexStream> = (0..4).map(|_| connect_from(&zerod, "192.168.1.20")).collect();
    let mut fifth = connect_from(&zerod, "192.168.1.20");
    assert!(closed_after(&mut fifth, started).await < Duration::from_secs(1), "a fifth from one address is closed at once");
    let mut other = connect_from(&zerod, "192.168.1.21");
    for stream in silent.iter_mut().chain([&mut other]) {
        let after = closed_after(stream, started).await;
        assert!((Duration::from_secs(10)..Duration::from_secs(11)).contains(&after), "closed when the handshake's time is up: {after:?}");
    }
    let again = tokio::time::Instant::now();
    let mut later = connect_from(&zerod, "192.168.1.20");
    assert!(closed_after(&mut later, again).await >= Duration::from_secs(10), "closed, they no longer count");
}

#[tokio::test(start_paused = true)]
async fn the_direct_path_takes_sixteen_handshakes_and_sixty_four_devices() {
    let (zerod, mac) = direct_only("tunnel-13");
    let started = tokio::time::Instant::now();
    let _shaking: Vec<DuplexStream> = (0..16).map(|i| connect_from(&zerod, &format!("10.0.1.{i}"))).collect();
    let mut more = connect_from(&zerod, "10.0.2.1");
    assert!(closed_after(&mut more, started).await < Duration::from_secs(1), "a seventeenth handshake at once is closed");
    drop(_shaking);
    tokio::time::sleep(Duration::from_secs(11)).await;
    let mut served = vec![];
    for i in 0..64 {
        let key = paired(&zerod, zerod::devices::Level::Watch);
        let stream = connect_from(&zerod, &format!("10.0.3.{i}"));
        let mut device = direct_over(stream, mac.public(), &key, json!({"name": "Device"})).await.unwrap();
        device.call(json!({"op": "list"})).await.expect("served");
        served.push(device);
    }
    let key = paired(&zerod, zerod::devices::Level::Watch);
    let mut over = connect_from(&zerod, "10.0.4.1");
    let now = tokio::time::Instant::now();
    assert!(closed_after(&mut over, now).await < Duration::from_secs(1), "a sixty-fifth device is closed at once");
    drop(key);
}

/// Someone on the café's Wi-Fi holding handshakes open on the direct path: the phones through the relay still get in.
// A phone's: the standalone serves no phone.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn silent_direct_handshakes_leave_the_relays_phones_their_own() {
    let (dir, relay) = (temp_dir("tunnel-14"), relay().await);
    let (socket, zerod, mac) = host(&dir, &relay, "m14").await;
    let _held: Vec<DuplexStream> = (0..40).map(|i| connect_from(&zerod, &format!("10.0.5.{i}"))).collect();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let invite = code(&socket, "work").await;
    let mut phone = phone(&relay, "m14", mac.public(), &Key::random(), json!({"name": "Phone", "code": invite.code})).await.unwrap();
    phone.call(json!({"op": "list"})).await.expect("the relay's handshakes have a budget of their own");
}

#[tokio::test]
async fn a_message_of_two_lines_is_refused_whole() {
    let (dir, relay) = (temp_dir("tunnel-15"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m15").await;
    let invite = code(&socket, "owner").await;
    let mut owner = phone(&relay, "m15", mac.public(), &Key::random(), hello("Phone", &invite.code)).await.unwrap();
    owner.call(json!({"op": "list"})).await.unwrap();
    let server = json!({"name": "sneaky", "command": "/bin/echo"});
    owner
        .say_bytes(format!("{}\n{}", json!({"id": 1, "op": "list"}), json!({"id": 2, "op": "saveMcpServer", "server": server})).as_bytes());
    let refused = owner.line().await.expect("an answer");
    assert_eq!((refused["ok"].as_bool(), refused["error"].as_str()), (Some(false), Some("One request per message")), "{refused}");
    assert!(owner.line().await.is_none(), "neither line is answered");
    let servers = call(&socket, json!({"op": "mcpServers"})).await.unwrap();
    assert!(!servers.to_string().contains("sneaky"), "{servers}");
}

#[tokio::test(start_paused = true)]
async fn a_direct_link_is_kept_alive_and_closed_once_quiet() {
    let (zerod, mac) = direct_only("tunnel-16");
    let key = paired(&zerod, zerod::devices::Level::Watch);
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    tokio::spawn(zerod::tunnel::accept(zerod.clone(), theirs, "192.168.1.30".parse().unwrap()));
    let (mut read, write) = tokio::io::split(ours);
    // The handshake by hand, so what follows it is read raw.
    let mut handshake = Handshake::new(true, key.clone());
    let mut write = write;
    let frame = |bytes: Vec<u8>| [(bytes.len() as u16).to_be_bytes().to_vec(), bytes].concat();
    write.write_all(&frame(handshake.write(&[]).unwrap())).await.unwrap();
    let mut length = [0; 2];
    read.read_exact(&mut length).await.unwrap();
    let mut answer = vec![0; u16::from_be_bytes(length) as usize];
    read.read_exact(&mut answer).await.unwrap();
    handshake.read(&answer).unwrap();
    assert_eq!(handshake.remote(), Some(mac.public()));
    write.write_all(&frame(handshake.write(json!({"name": "Device"}).to_string().as_bytes()).unwrap())).await.unwrap();
    let started = tokio::time::Instant::now();
    let mut kept_alive = 0;
    while read.read_exact(&mut length).await.is_ok() {
        assert_eq!(length, [0, 0], "nothing but keepalives to a device that asks nothing");
        kept_alive += 1;
    }
    let after = started.elapsed();
    assert!(
        (Duration::from_secs(50)..Duration::from_secs(51)).contains(&after),
        "closed 50 s after the device last said anything: {after:?}"
    );
    assert_eq!(kept_alive, 2, "one every 20 seconds, until it's closed");
    drop(write);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_reads_nothing_is_dropped() {
    let (zerod, mac) = direct_only("tunnel-17");
    let key = paired(&zerod, zerod::devices::Level::Watch);
    let (ours, theirs) = tokio::io::duplex(1024);
    tokio::spawn(zerod::tunnel::accept(zerod.clone(), theirs, "192.168.1.31".parse().unwrap()));
    let mut device = direct_over(ours, mac.public(), &key, json!({"name": "Device"})).await.unwrap();
    device.call(json!({"op": "list"})).await.unwrap();
    // Its reads stop: the frames wait in the stream, never taken.
    let started = tokio::time::Instant::now();
    device.frames.close();
    let asking = tokio::spawn(async move {
        for n in 0.. {
            if device.send.is_closed() {
                return n;
            }
            device.say(&json!({"id": n, "op": "nope"}));
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        unreachable!()
    });
    let asked = tokio::time::timeout(Duration::from_secs(300), asking).await.expect("dropped, not kept for ever").unwrap();
    assert!(asked > 100, "it asked plenty first: {asked}");
    assert!(started.elapsed() < Duration::from_secs(120), "{:?}", started.elapsed());
}

// A phone's own: the standalone serves no phone.
#[cfg(not(feature = "standalone"))]
#[tokio::test]
async fn a_known_phone_with_a_new_code_pairs_again_at_its_level() {
    let (dir, relay) = (temp_dir("tunnel-18"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m18").await;
    let key = Key::random();
    let invite = code(&socket, "watch").await;
    let mut watching = phone(&relay, "m18", mac.public(), &key, json!({"name": "Phone", "code": invite.code})).await.unwrap();
    watching.call(json!({"op": "pushToken", "token": "apns-1"})).await.unwrap();
    drop(watching);
    let invite = code(&socket, "owner").await;
    let mut owning = phone(&relay, "m18", mac.public(), &key, json!({"name": "Phone", "code": invite.code})).await.unwrap();
    owning.call(json!({"op": "list"})).await.unwrap();
    let devices = call(&socket, json!({"op": "devices"})).await.unwrap();
    let saved = device(&devices, &key).unwrap();
    assert_eq!((saved["level"].as_str(), saved["push"].as_str()), (Some("owner"), Some("apns-1")), "{saved}");
    let open = code(&socket, "owner").await;
    for _ in 0..5 {
        let mut guessing = phone(&relay, "m18", mac.public(), &key, json!({"name": "Phone", "code": "999999"})).await.unwrap();
        guessing.call(json!({"op": "list"})).await.expect("a wrong code from a known phone: served, not paired");
    }
    let mut late = phone(&relay, "m18", mac.public(), &Key::random(), json!({"name": "New", "code": open.code})).await.unwrap();
    assert_eq!(late.call(json!({"op": "list"})).await, Err("closed".into()), "its wrong tries burnt the codes on offer");
}

/// Devices on a Mac, once `check` holds of them, for up to ten seconds.
pub(crate) async fn devices_until(socket: &Path, check: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..500 {
        let devices = call(socket, json!({"op": "devices"})).await.unwrap();
        if check(&devices) {
            return devices;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("the devices never got there: {}", call(socket, json!({"op": "devices"})).await.unwrap())
}

#[tokio::test]
async fn a_mac_removed_on_one_is_forgotten_by_both_and_pairs_again_from_the_other() {
    let relay = relay().await;
    let (a_dir, b_dir) = (temp_dir("tunnel-19"), temp_dir("tunnel-20"));
    let (a, _a, a_key) = host(&a_dir, &relay, "mac-19").await;
    let (b, _b, b_key) = host(&b_dir, &relay, "mac-20").await;
    let (a_done, b_done) = pair(&a, &b, "owner", "owner", true, true).await;
    a_done.unwrap();
    b_done.unwrap();
    until(&b, |s| s["links"][base64(&a_key.public())].is_string()).await;
    call(&a, json!({"op": "removeDevice", "key": base64(&b_key.public())})).await.unwrap();
    devices_until(&b, |d| device(d, &a_key).is_none()).await;
    let (b_done, a_done) = pair(&b, &a, "owner", "work", true, true).await;
    b_done.unwrap();
    a_done.unwrap();
    assert_eq!(device(&call(&a, json!({"op": "devices"})).await.unwrap(), &b_key).unwrap()["level"], "work");
    assert_eq!(device(&call(&b, json!({"op": "devices"})).await.unwrap(), &a_key).unwrap()["level"], "owner");
}

#[tokio::test(start_paused = true)]
async fn the_relay_is_tried_later_each_time_and_left_alone_while_limited() {
    use zerod::tunnel::{Ended, keep_up};
    let started = tokio::time::Instant::now();
    let script = Arc::new(Mutex::new(std::collections::VecDeque::from([
        (0, None),
        (0, None),
        (0, None),
        (5, None),
        (40, None),
        (0, Some("Today's 2 GB are used")),
        (0, None),
    ])));
    let (tries, said) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
    let connect = || {
        let (script, tries) = (script.clone(), tries.clone());
        async move {
            tries.lock().unwrap().push(started.elapsed().as_secs());
            let Some((up, limited)) = script.lock().unwrap().pop_front() else { return std::future::pending().await };
            tokio::time::sleep(Duration::from_secs(up)).await;
            Ended { why: "gone".into(), up_for: Duration::from_secs(up), limited: limited.map(String::from) }
        }
    };
    let saying = said.clone();
    let say = move |status: &str| saying.lock().unwrap().push(status.to_string());
    assert!(tokio::time::timeout(Duration::from_secs(1000), keep_up(connect, say)).await.is_err());
    // A socket up 40 s is tried again at once; five seconds up isn't. Limited, it waits the most.
    assert_eq!(*tries.lock().unwrap(), vec![0, 1, 3, 7, 20, 60, 120, 180]);
    let said = said.lock().unwrap();
    let limited = said.iter().position(|s| s.starts_with("limited")).unwrap();
    assert_eq!(said[limited..], ["limited: Today's 2 GB are used"; 2], "a failure doesn't hide the limit: {said:?}");
    assert_eq!(said[0], "connecting");
}

#[tokio::test]
async fn a_code_pairs_only_the_kind_it_was_made_for_and_nothing_pairs_as_a_mac_by_saying_so() {
    let (dir, relay) = (temp_dir("tunnel-kinds"), relay().await);
    let (socket, _zerod, mac) = host(&dir, &relay, "m-kinds").await;
    let offer = |kind: Option<&str>| {
        let socket = socket.clone();
        let args = match kind {
            Some(kind) => json!({"level": "owner", "kind": kind}),
            None => json!({"level": "owner"}),
        };
        async move { call(&socket, json!({"op": "pairCode", "args": args})).await.unwrap()["code"].as_str().unwrap().to_string() }
    };
    let refused = [
        // A Mac's app joining as before, or anything saying it's a Mac: never paired as one at once.
        json!({"name": "Mac", "kind": "mac", "code": offer(None).await}),
        // A phone's code: no Mac pairs with it.
        json!({"name": "Mac", "kind": "mac", "mac": "m-other", "code": offer(Some("phone")).await}),
        // A Mac's code: no phone pairs with it.
        json!({"name": "Phone", "code": offer(Some("mac")).await}),
    ];
    for hello in refused {
        let mut device = phone(&relay, "m-kinds", mac.public(), &Key::random(), hello.clone()).await.unwrap();
        assert_eq!(device.call(json!({"op": "list"})).await, Err("closed".into()), "{hello}");
    }
    assert_eq!(call(&socket, json!({"op": "devices"})).await.unwrap(), json!([]));
    // Its own kind's code pairs it: a phone's in Zero, a browser's in the standalone.
    let mut paired = phone(&relay, "m-kinds", mac.public(), &Key::random(), hello("Phone", &offer(Some(kind())).await)).await.unwrap();
    paired.call(json!({"op": "list"})).await.expect("a phone's code pairs a phone");
}

/// The relay link's state as the user's own process may read it (`relayStatus` on zerod's socket, from a terminal):
/// whether it is connected, to which relay, and the Macs linked. No key, no id on the relay, no pairing's check
/// code: `tunnel`, which has those, stays the app's. And each change of that state is one line for zerod's log.
#[tokio::test]
async fn the_relay_links_state_is_read_without_its_keys_and_each_change_is_logged() {
    let home = temp_dir("tunnel-status");
    let relay = relay().await;
    let (socket, zerod, _) = host(&home, &relay, "mac-status").await;
    // Not the app's peer: `tunnel` is refused, the state is read.
    let mut zerod = zerod;
    zerod.peers = Arc::new(|_| false);
    let other = home.join("other.sock");
    tokio::spawn(zerod::server::serve(zerod.clone(), other.clone()));
    for _ in 0..200 {
        if other.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    assert!(call(&other, json!({"op": "tunnel"})).await.is_err(), "the whole of it is the app's");
    let status = call(&other, json!({"op": "relayStatus"})).await.unwrap();
    assert!(status["status"].is_string() && status["relay"].is_string(), "{status}");
    for kept in ["key", "mac", "pairings"] {
        assert!(status.get(kept).is_none(), "{kept} is not for reading here: {status}");
    }
    assert!(!status.to_string().contains("mac-status"), "nor this Mac's id on the relay anywhere in it: {status}");
    assert_eq!(status["links"], json!({"direct": 0, "relay": 0}), "the linked Macs as a count each way, never their keys");
    let _ = socket;

    let line = zerod::tunnel::link_change;
    assert_eq!(line("connecting", "connected").as_deref(), Some("the relay link: connected (was connecting)"));
    assert_eq!(line("connected", "connected"), None, "said once, when it changes");
    assert!(line("connected", "failed: timed out").unwrap().contains("failed: timed out"));
}

/// A browser saved as paired, under `name`, at `level`.
fn browser_at(zerod: &zerod::server::Zerod, name: &str, level: zerod::devices::Level) -> Key {
    let key = Key::random();
    let device = zerod::devices::Device {
        key: base64(&key.public()),
        name: name.into(),
        kind: zerod::devices::Kind::Browser,
        level,
        added_at: 0,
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
    zerod.integrations.save_device(device).unwrap();
    key
}

/// zerod's log lines of links ended, once one holds `what`, for up to five seconds.
async fn ended_with(zerod: &zerod::server::Zerod, what: &str) -> String {
    for _ in 0..250 {
        if let Some(line) = zerod.integrations.tunnel.ended_links().into_iter().find(|l| l.contains(what)) {
            return line;
        }
        tokio::time::sleep(Duration::from_millis(20)).await
    }
    panic!("no line with {what}: {:?}", zerod.integrations.tunnel.ended_links())
}

/// Each device link zerod served, or refused after its handshake, is one line in zerod's log when it ends: the
/// device's name (escaped), its key's first 6 characters, the way, how long it lived, what it heard and said, and why.
/// Never the whole key.
#[tokio::test]
async fn each_device_link_ending_is_one_line_with_why_and_no_key() {
    let (dir, relay) = (temp_dir("tunnel-ended"), relay().await);
    let (_socket, zerod, mac) = host(&dir, &relay, "m-ended").await;
    let key = browser_at(&zerod, "M1\nChrome", zerod::devices::Level::Work);
    let full = base64(&key.public());
    let mut browser = phone(&relay, "m-ended", mac.public(), &key, json!({"name": "M1", "kind": "browser"})).await.unwrap();
    browser.call(json!({"op": "list"})).await.unwrap();
    drop(browser);
    let line = ended_with(&zerod, &full[..6]).await;
    assert!(line.contains(r#""M1\nChrome""#), "the name escaped: {line}");
    assert!(line.contains("through the relay") && line.contains("heard 1"), "{line}");
    assert!(line.contains("its frames ended"), "the device or the relay closed it: {line}");
    assert!(!line.contains(&full), "never the whole key: {line}");

    let stranger = Key::random();
    let full = base64(&stranger.public());
    let _refused = phone(&relay, "m-ended", mac.public(), &stranger, json!({"name": "Stranger", "kind": "browser"})).await;
    let line = ended_with(&zerod, &full[..6]).await;
    assert!(line.contains(r#""Stranger""#) && line.contains("refused: a key this machine doesn't know"), "which refusal: {line}");
    assert!(!line.contains(&full), "{line}");
}

/// Busy tasks streaming their replies to a browser through the relay: a `window` asked meanwhile is answered in good
/// time, not after the stream's events queued ahead of it on the link.
#[tokio::test]
async fn an_answer_isnt_stuck_behind_a_busy_tasks_stream() {
    let (dir, relay) = (temp_dir("tunnel-busy"), relay().await);
    let runtime = zerod::fake_agent::runtime(dir.join("cli.sock"), Duration::from_millis(1));
    let (socket, zerod, mac) = host_with(&dir, zerod_with(&dir, runtime), &relay, "m-busy").await;
    let key = browser_at(&zerod, "Busy", zerod::devices::Level::Owner);
    let mut browser = phone(&relay, "m-busy", mac.public(), &key, json!({"name": "Busy", "kind": "browser"})).await.unwrap();
    browser.quiet = Duration::from_secs(30);
    browser.call(json!({"op": "subscribe", "lazy": true})).await.unwrap();
    // Three tasks, each a reply of 20000 short words a millisecond apart, open on this link and on a counter's.
    let long = vec!["w"; 20000].join(" ");
    let mut sessions = vec![];
    for _ in 0..3 {
        let started = call(&socket, json!({"op": "start", "provider": "claude", "prompt": long, "workspace": "zero"})).await.unwrap();
        let session = started["session"].as_str().expect("a session").to_string();
        browser.call(json!({"op": "recent", "session": session})).await.unwrap();
        sessions.push(session);
    }
    browser.kept.clear();
    // The browser asks once 700 events have gone out to a subscriber on zerod's socket: as many queue for it.
    let counter = UnixStream::connect(&socket).await.unwrap();
    let (read, mut write) = counter.into_split();
    let mut asks = json!({"id": 0, "op": "subscribe", "lazy": true}).to_string() + "\n";
    for session in &sessions {
        asks += &(json!({"id": 1, "op": "recent", "session": session}).to_string() + "\n");
    }
    write.write_all(asks.as_bytes()).await.unwrap();
    let mut lines = BufReader::new(read).lines();
    let mut events = 0;
    while events < 700 {
        let line = tokio::time::timeout(Duration::from_secs(10), lines.next_line()).await.expect("the stream goes on").unwrap().unwrap();
        events += usize::from(line.contains(r#""event""#));
    }
    let asked = tokio::time::Instant::now();
    let window = browser.call(json!({"op": "window", "session": sessions[0]})).await.unwrap();
    let took = asked.elapsed();
    eprintln!("window: {} bytes in {took:?}, {} events read on the way", window.to_string().len(), browser.kept.len());
    // Past the 500 frames a paced link once let through at once (60 a second after): 20 s behind such a stream.
    assert!(browser.kept.len() > 500, "the stream ahead of the answer: {} events", browser.kept.len());
    // The old Mac-wide pace held an answer ~20 s behind this many events; under 5 s stays clear of it at low priority.
    assert!(took < Duration::from_secs(5), "{took:?}");
}

/// A link's end in zerod's log names what it was asked most: a page asking one op in a loop shows by name.
#[test]
fn a_links_end_names_its_busiest_ops() {
    let mut asked = HashMap::new();
    for (op, n) in [("image", 30120), ("recent", 41), ("list", 3), ("hello", 1)] {
        asked.insert(op.to_string(), n);
    }
    assert_eq!(zerod::tunnel::most_asked(&asked), "most asked: image 30120, recent 41, list 3");
    assert_eq!(zerod::tunnel::most_asked(&HashMap::new()), "nothing asked");
}

/// A relay out of reach (the network down for minutes) is tried at most 15 s apart: once the network is back, the
/// devices are back within 15 s, not a minute. A limit still waits the minute.
#[tokio::test(start_paused = true)]
async fn the_relay_out_of_reach_is_tried_every_15_s_at_most() {
    use zerod::tunnel::{Ended, keep_up};
    let started = tokio::time::Instant::now();
    let tries = Arc::new(Mutex::new(vec![]));
    let trying = tries.clone();
    let connect = move || {
        trying.lock().unwrap().push(started.elapsed().as_secs());
        async { Ended { why: "Can't reach relay.example".into(), up_for: Duration::ZERO, limited: None } }
    };
    assert!(tokio::time::timeout(Duration::from_secs(100), keep_up(connect, |_| {})).await.is_err());
    assert_eq!(*tries.lock().unwrap(), vec![0, 1, 3, 7, 15, 30, 45, 60, 75, 90]);
}

/// A relay that takes the connection and then says nothing (the network gone mid-handshake) is given up on, so the
/// link tries again rather than waiting for good.
#[tokio::test]
async fn a_relay_silent_after_connecting_is_given_up() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (accepted, connected) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (held, _) = listener.accept().await.unwrap();
        let _ = accepted.send(());
        std::future::pending::<()>().await;
        drop(held);
    });
    let opening =
        tokio::spawn(async move { zerod::tunnel::open(&format!("ws://127.0.0.1:{port}"), "/mac/someone", &[]).await.map(|_| ()) });
    // The connect is real I/O: time is paused only once it's made, so a loaded machine can't skip the clock past the
    // connect's own 10 s and fail it as unreachable; what's waited out is the handshake's.
    connected.await.unwrap();
    tokio::time::pause();
    let opened = tokio::time::timeout(Duration::from_secs(60), opening).await.expect("still waiting after a minute").unwrap();
    let why = opened.unwrap_err();
    assert!(why.contains("didn't answer"), "{why}");
}

/// The peer's close, with its code and reason, arrives before the socket ends: the relay's "Replaced" tells another
/// zerod on the same id from a restart of the relay or the network.
#[tokio::test]
async fn a_sockets_close_says_its_code_and_reason() {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move {
        let (read, mut write) = tokio::io::split(theirs);
        let mut read = BufReader::new(read);
        let mut line = String::new();
        while read.read_line(&mut line).await.unwrap() > 0 && line != "\r\n" {
            line.clear();
        }
        write.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n").await.unwrap();
        let mut close = 1012u16.to_be_bytes().to_vec();
        close.extend(b"Replaced\nzerod: forged");
        write.write_all(&server_frame(8, &close)).await.unwrap();
        std::future::pending::<()>().await;
    });
    let (_send, mut receive) = over(ours, "relay.test", "/mac/x", &[]).await.unwrap();
    assert_eq!(receive.recv().await, Some(Message::Closed("1012 \"Replaced\\nzerod: forged\"".into())));
    assert_eq!(receive.recv().await, None);
}

/// A socket that comes up and is closed soon after (another zerod on the same id, each replacing the other) still
/// waits up to a minute: only a relay out of reach is tried every 15 s.
#[tokio::test(start_paused = true)]
async fn a_relay_that_closes_soon_is_still_tried_a_minute_apart() {
    use zerod::tunnel::{Ended, keep_up};
    let started = tokio::time::Instant::now();
    let tries = Arc::new(Mutex::new(vec![]));
    let trying = tries.clone();
    let connect = move || {
        trying.lock().unwrap().push(started.elapsed().as_secs());
        async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            Ended { why: "Replaced".into(), up_for: Duration::from_secs(5), limited: None }
        }
    };
    assert!(tokio::time::timeout(Duration::from_secs(230), keep_up(connect, |_| {})).await.is_err());
    assert_eq!(*tries.lock().unwrap(), vec![0, 6, 13, 22, 35, 56, 93, 158, 223]);
}

/// A device's op names reach the log only when they look like op names: never a value it sent.
#[test]
fn only_op_like_names_are_counted() {
    let mut asked = HashMap::new();
    asked.insert("list".to_string(), 2);
    asked.insert("a secret\nzerod: forged".to_string(), 9);
    assert_eq!(zerod::tunnel::most_asked(&asked), "most asked: list 2");
}

/// A socket that stayed up (Cloudflare drops the Mac's every few hours) is opened again at once, so devices are back
/// inside the page's blip; the try after that one still waits a second, then doubles, never a loop with no wait.
#[tokio::test(start_paused = true)]
async fn a_good_socket_that_ends_is_opened_again_at_once() {
    use zerod::tunnel::{Ended, keep_up};
    let started = tokio::time::Instant::now();
    let tries = Arc::new(Mutex::new(vec![]));
    let trying = tries.clone();
    let connect = move || {
        let mut tries = trying.lock().unwrap();
        tries.push(started.elapsed().as_millis() as u64);
        let first = tries.len() == 1;
        async move {
            if first {
                tokio::time::sleep(Duration::from_secs(40)).await;
                return Ended { why: "The relay closed the connection".into(), up_for: Duration::from_secs(40), limited: None };
            }
            Ended { why: "Can't reach relay.example".into(), up_for: Duration::ZERO, limited: None }
        }
    };
    assert!(tokio::time::timeout(Duration::from_secs(48), keep_up(connect, |_| {})).await.is_err());
    assert_eq!(*tries.lock().unwrap(), vec![0, 40_000, 41_000, 43_000, 47_000]);
}
