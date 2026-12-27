//! The standalone (own.rs, web.rs, fake_agent.rs): the web bridge's pairing and its refusals, and the fake agent, in every
//! build; the isolation itself only in a standalone build (`make standalone-test`).

use std::sync::Arc;
use std::time::Duration;

use crate::common::temp_dir;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use zerod::web::Refused;

#[test]
fn a_code_admits_once() {
    let admit = zerod::web::code("123456", Duration::from_secs(60));
    assert_eq!(admit("654321"), Err(Refused::Wrong));
    assert_eq!(admit("123 456"), Ok(()), "spaces don't count");
    assert_eq!(admit("123456"), Err(Refused::Gone), "used, it's gone");
}

/// The join's known-answer vector (web/PROTOCOL.md "Joining by the Secret Key or a member's approval"), the one
/// web/noise's tests check: a whole 3a handshake from fixed keys, its hashes after messages 2 and 3, P's signed bytes,
/// P, E and the code; the admit key is secret-key.test.ts's (WebCrypto's).
#[test]
fn the_join_vector_is_the_pages() {
    use zerod::account::fields;
    use zerod::images::base64;
    use zerod::mesh::{Context, sign};
    use zerod::noise::{Handshake, Key};
    let mut seed = [0; 32];
    hkdf::Hkdf::<sha2::Sha256>::new(Some(b"zero secret key v1"), b"23456ABCDEFGHJKLMNPQRSTVWX").expand(b"admit", &mut seed).unwrap();
    let admit = ed25519_dalek::SigningKey::from_bytes(&seed);
    let public = base64(admit.verifying_key().as_bytes());
    assert_eq!(public, "otlCGjU9TFhrZbmLBFBnysTLQeK1Vnhw2eorBtSQrcg=");
    let machine = ed25519_dalek::SigningKey::from_bytes(&[6; 32]);
    let network = machine.verifying_key().to_bytes();
    let (browser, mac) = (Key::from_bytes([3; 32]), Key::from_bytes([4; 32]));
    let mut b = Handshake::with_ephemeral(true, browser.clone(), Key::from_bytes([5; 32]));
    let mut m = Handshake::with_ephemeral(false, mac.clone(), Key::from_bytes([7; 32]));
    let first = b.write(b"zero join key v1").unwrap();
    m.read(&first).unwrap();
    let record = sign(&machine, Context::JoinMachine, &network, &fields(&[&base64(&mac.public()), &base64(&first[..32])]));
    let second = format!(r#"{{"network":"{}","machine":"{}"}}"#, base64(&network), base64(&record));
    b.read(&m.write(second.as_bytes()).unwrap()).unwrap();
    let h2 = b.hash();
    let body = fields(&[&base64(&zerod::join::proof_input(h2)), &base64(&browser.public()), "Laptop"]);
    let signed = [&[20u8][..], b"zero secret key join", &network, &body].concat();
    let proof = sign(&admit, Context::SecretKeyJoin, &network, &body);
    let third = format!(r#"{{"name":"Laptop","proof":"{}"}}"#, base64(&proof));
    m.read(&b.write(third.as_bytes()).unwrap()).unwrap();
    assert_eq!(m.hash(), b.hash());
    let endorsement = sign(&admit, Context::SecretKey, &network, &fields(&[&public]));
    let code = zerod::join::code(b.hash()).unwrap();
    let made =
        [base64(&network), base64(&record), base64(&h2), base64(&signed), base64(&proof), base64(&b.hash()), base64(&endorsement), code];
    let vector = [
        "iodf/x6zhFFXes1a/uQFRWVo3XyJ4JCGOgVXvHr0nxc=",
        "Wgcy+UMN6hURcUdqBCnOaR//6QIKrHe80m/1tLKYYzxJpp6z2mY5qxVsjRk7HsNC0R8aTiCSWA+jD0WU40zmBw==",
        "75HvkgJuMwtsK/QxnZ6P+N4TfAiFGFEEyzpcs0CwCeY=",
        "FHplcm8gc2VjcmV0IGtleSBqb2luiodf/x6zhFFXes1a/uQFRWVo3XyJ4JCGOgVXvHr0nxcAAAAsc1RIUTVjRTJOSFBVNVZRdVJsSHNtSWhYR1g1V1JJVHVmdkh1R25tQU92bz0AAAAsWGY3ZE8ydlVmMitpanVGZGxwMWJzT3BUZDAxSWk5cjUzeHh1QVNTejd5ST0AAAAGTGFwdG9w",
        "9i6BumCRMxtoyzGKS2K9Ozo98TMQrcE6AkgNY1QIFPKAxXTPOZwtA8pvrMUlBkXFDIztNJe1ydfrE4OiQ4tOAg==",
        "gghRnHmcL6JOOKwHX9NtG77jRy7XUKrfMWiBFBFn4+E=",
        "I6YfiDpaO8vT7ix3AW6Fe0V4CB167VqMrF+HdpIAKcCoF31PRbM97xeibl7ILq5FjnQSj2XLaSReKNBwtVlaBQ==",
        "477307",
    ];
    assert_eq!(made, vector);
    assert_eq!(zerod::join::code([0; 32]).map(|c| c.len()), Some(6));
}

#[test]
fn a_code_burns_after_five_wrong_tries() {
    let admit = zerod::web::code("123456", Duration::from_secs(60));
    for _ in 0..zerod::web::TRIES {
        assert_eq!(admit("000000"), Err(Refused::Wrong));
    }
    assert_eq!(admit("123456"), Err(Refused::Gone), "burnt: even the right code is refused");
}

#[test]
fn an_expired_code_admits_no_one() {
    let admit = zerod::web::code("123456", Duration::ZERO);
    assert_eq!(admit("123456"), Err(Refused::Gone));
}

/// Zero for Mac's codes (`browserCode`): each admits one browser within a minute, then is gone (410, never a wrong try
/// spent on the start code); a miss is a wrong try on each, and TRIES of them burn it; a code none of them is is the
/// start code's to judge.
#[tokio::test(start_paused = true)]
async fn a_minted_code_admits_once_within_a_minute() {
    use zerod::web::{BrowserCodes, TRIES};
    let codes = BrowserCodes::new(Arc::new(|_| true));
    let start = zerod::web::code("123456", Duration::from_secs(600));
    let used = codes.mint();
    assert_eq!(used.len(), 6, "{used}");
    assert_eq!(codes.admit(&used, &*start), Ok(()));
    assert_eq!(codes.admit(&used, &*start), Err(Refused::Gone), "used, it's gone");
    let late = codes.mint();
    tokio::time::advance(Duration::from_secs(61)).await;
    assert_eq!(codes.admit(&late, &*start), Err(Refused::Gone), "unused past a minute, it's gone");
    let guessed = codes.mint();
    let miss = if guessed == "000000" { "000001" } else { "000000" };
    for _ in 0..TRIES {
        assert_eq!(codes.admit(miss, &|_| Err(Refused::Wrong)), Err(Refused::Wrong));
    }
    assert_eq!(codes.admit(&guessed, &*start), Err(Refused::Gone), "burnt by wrong tries");
    assert_eq!(codes.admit("123 456", &*start), Ok(()), "the start code still admits");
}

/// A zerod signed by no team (this test's, or a standalone installed with no ZERO_SIGN) has no Zero for Mac: the
/// identifier alone is anyone's to sign with, so no peer mints a code.
#[cfg(target_os = "macos")]
#[test]
fn an_unsigned_zerod_knows_no_zero_for_mac() {
    assert_eq!(zerod::peer::mac_app_requirement(), None);
}

/// The local page's pairing takes a code Zero for Mac minted, once, and the start code as ever.
#[tokio::test]
async fn zero_for_macs_code_pairs_its_page_once() {
    let codes = Arc::new(zerod::web::BrowserCodes::new(Arc::new(|_| true)));
    let (port, _) = served_as(temp_dir("web-mac-code"), Arc::new(zerod::integrations::Commands::default()), codes.clone()).await;
    let code = codes.mint();
    assert_eq!(pair(port, &code, &Browser::new()).await.0, 200);
    assert_eq!(pair(port, &code, &Browser::new()).await.0, 410, "used once");
    let burnt = codes.mint();
    let miss = if burnt == "000000" { "000001" } else { "000000" };
    for _ in 0..zerod::web::TRIES {
        assert_eq!(pair(port, miss, &Browser::new()).await.0, 403);
    }
    assert_eq!(pair(port, &burnt, &Browser::new()).await.0, 410, "burnt by wrong tries");
}

/// `browserCode` is Zero for Mac's alone, by its signature on the socket: refused to any other peer (an agent's `zero`,
/// even Zero.app's), to a connection bound to a device (asDevice), and to a paired page's socket, the gate open.
#[tokio::test]
async fn only_zero_for_mac_mints_a_browser_code() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::io::AsyncBufReadExt;
    let mac = Arc::new(AtomicBool::new(false));
    let gate = mac.clone();
    let codes = Arc::new(zerod::web::BrowserCodes::new(Arc::new(move |_| gate.load(Ordering::SeqCst))));
    let home = temp_dir("web-mac-gate");
    let (port, zerod) = served_as(home.clone(), Arc::new(zerod::integrations::Commands::default()), codes).await;
    // The socket as the user's zerod has it, its peer Zero.app.
    let socket = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(zerod::server::Zerod { peers: Arc::new(|_| true), ..zerod.clone() }, socket.clone()));
    for _ in 0..100 {
        if socket.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let ask = |lines: Vec<Value>| {
        let socket = socket.clone();
        async move {
            let (read, mut write) = tokio::net::UnixStream::connect(socket).await.unwrap().into_split();
            let mut read = tokio::io::BufReader::new(read).lines();
            let mut last = Value::Null;
            for line in lines {
                write.write_all(format!("{line}\n").as_bytes()).await.unwrap();
                last = serde_json::from_str(&read.next_line().await.unwrap().unwrap()).unwrap();
            }
            last
        }
    };
    let mint = json!({"id": 9, "op": "browserCode"});
    let refused = ask(vec![mint.clone()]).await;
    assert_eq!(refused["ok"], false, "not Zero for Mac, even as Zero.app: {refused}");
    mac.store(true, Ordering::SeqCst);
    let given = ask(vec![mint.clone()]).await;
    let code = given["result"]["code"].as_str().unwrap_or_default().to_string();
    assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()), "{given}");
    // A page paired by it, then its own socket and its device bound on zerod.sock: refused, the gate open.
    let browser = Browser::new();
    assert_eq!(pair(port, &code, &browser).await.0, 200);
    let mut page = proved(port, &browser).await;
    let refused = page.call("browserCode", json!({})).await;
    assert_eq!(refused["ok"], false, "a page mints none: {refused}");
    let device = zerod.integrations.devices.list().into_iter().next().unwrap().key;
    let refused = ask(vec![json!({"id": 1, "op": "asDevice", "key": device}), mint]).await;
    assert_eq!(refused["ok"], false, "a device mints none: {refused}");
}

#[test]
fn the_handshake_answers_as_rfc_6455_says() {
    assert_eq!(zerod::web::accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
}

/// zerod on a home of its own, its agents the fake, its web bridge on a free port with code 123456 and `ui` as its files.
async fn served(name: &str) -> (u16, Arc<zerod::daemon::Daemon>, Arc<zerod::inbox::Inbox>) {
    let (port, zerod) = served_with(name, Arc::new(zerod::integrations::Commands::default())).await;
    (port, zerod.daemon, zerod.inbox)
}

/// The same, its integrations' calls made by `fetcher`, with all it serves.
pub(crate) async fn served_with(name: &str, fetcher: Arc<dyn zerod::integrations::Fetcher>) -> (u16, zerod::server::Zerod) {
    served_in(temp_dir(name), fetcher).await
}

/// The same on a home made already (what it keeps there before it starts).
async fn served_in(home: std::path::PathBuf, fetcher: Arc<dyn zerod::integrations::Fetcher>) -> (u16, zerod::server::Zerod) {
    served_as(home, fetcher, Default::default()).await
}

/// The same, Zero for Mac's codes (`browserCode`) kept and gated by `browser_codes`.
async fn served_as(
    home: std::path::PathBuf, fetcher: Arc<dyn zerod::integrations::Fetcher>, browser_codes: Arc<zerod::web::BrowserCodes>,
) -> (u16, zerod::server::Zerod) {
    let cli = home.join("zero.sock");
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    inbox.configure(Duration::ZERO, 3600);
    // zerod's home inside a Zero folder of the test's own, as ~/.zero/zerod: uploads go beside it.
    let daemon =
        zerod::daemon::Daemon::open(&home.join("zerod"), zerod::fake_agent::runtime(cli.clone(), Duration::from_millis(1))).unwrap();
    daemon.place(&home);
    daemon.plays_fake();
    // Never the user's own ~/.claude linked into an account's folder.
    daemon.signins.set_claude_dir(home.join("dot-claude"));
    zerod::bridge::Bridge::start(daemon.clone(), inbox.clone());
    tokio::spawn(zerod::cli::serve(inbox.clone(), cli));
    let integrations = zerod::integrations::Integrations::open(&home, fetcher.clone());
    let zerod = zerod::server::Zerod {
        daemon: daemon.clone(),
        inbox: inbox.clone(),
        integrations: integrations.clone(),
        following: zerod::following::Following::open(&home, fetcher, integrations),
        pads: Arc::new(zerod::pads::Pads::open(&home.join("scratchpads"))),
        later: Arc::new(zerod::later::Later::open(&home.join("later"))),
        loops: Arc::new(zerod::loops::Loops::open(&home.join("loops"))),
        browsers: zerod::browser::Browsers::open(&home),
        desktop: Default::default(),
        places: Default::default(),
        notices: tokio::sync::broadcast::channel(64).0,
        // No app: nothing on the socket is the user.
        peers: Arc::new(|_| false),
        browser_codes,
        mesh: Default::default(),
        terminals: Default::default(),
        heavy: Default::default(),
    };
    let port = web_on(&zerod, &home).await;
    (port, zerod)
}

/// zerod's page served for `zerod`, its files in `home`: the port, its code 123456 for a minute.
pub(crate) async fn web_on(zerod: &zerod::server::Zerod, home: &std::path::Path) -> u16 {
    let ui = home.join("ui");
    std::fs::create_dir_all(ui.join("assets")).unwrap();
    std::fs::write(ui.join("index.html"), "<p>Zero</p>").unwrap();
    std::fs::write(ui.join("assets/app.js"), "go()").unwrap();
    std::fs::write(home.join("secret.txt"), "not for the web").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let admit = zerod::web::code("123456", Duration::from_secs(60));
    let again = zerod::web::again(&home.join("zerod.sock"), Some(&home.join("code")));
    let web = zerod::web::Web { zerod: zerod.clone(), files: zerod::web::Files::Folder(ui), admit, again };
    tokio::spawn(zerod::web::serve(listener, Arc::new(web)));
    port
}

/// One HTTP request, its status and body.
/// The answer's head, for its headers.
async fn head_of(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(format!("GET {path} HTTP/1.1\r\n{}\r\n\r\n", host(port)).as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer.split_once("\r\n\r\n").map(|(h, _)| h.to_lowercase()).unwrap_or_default()
}

async fn http(port: u16, method: &str, path: &str, headers: &[&str], body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let headers: String = headers.iter().map(|h| format!("{h}\r\n")).collect();
    let request = format!("{method} {path} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}", body.len());
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    let status = answer.split_whitespace().nth(1).unwrap_or("0").parse().unwrap();
    (status, answer.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default())
}

/// The page's one name (web.rs): its origin is what a browser's key is bound to.
fn page(port: u16) -> String {
    format!("http://zero.localhost:{port}")
}

fn host(port: u16) -> String {
    format!("Host: zero.localhost:{port}")
}

fn origin(port: u16) -> String {
    format!("Origin: {}", page(port))
}

/// A browser's key, as WebCrypto makes it: ECDSA P-256, its private half never leaving it.
struct Browser(p256::ecdsa::SigningKey);

impl Browser {
    fn new() -> Browser {
        loop {
            if let Ok(key) = p256::ecdsa::SigningKey::from_slice(&zerod::noise::random::<32>()) {
                return Browser(key);
            }
        }
    }

    /// Its public key as WebCrypto exports it ("raw": the uncompressed point), base64.
    fn public(&self) -> String {
        zerod::images::base64(self.0.verifying_key().to_encoded_point(false).as_bytes())
    }

    /// Its signature (r and s, as WebCrypto gives them) over what binds a challenge to this use and page.
    fn sign(&self, origin: &str, challenge: &str) -> String {
        use p256::ecdsa::signature::Signer;
        let signature: p256::ecdsa::Signature = self.0.sign(format!("zero web auth v1\n{origin}\n{challenge}").as_bytes());
        zerod::images::base64(&signature.to_bytes())
    }

    fn auth(&self, origin: &str, challenge: &str) -> Value {
        json!({"op": "auth", "key": self.public(), "signature": self.sign(origin, challenge)})
    }
}

async fn pair_with(port: u16, code: &str, key: &str) -> (u16, Value) {
    let (status, body) = http(port, "POST", "/pair", &[&host(port), &origin(port)], &json!({"code": code, "key": key}).to_string()).await;
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
}

async fn pair(port: u16, code: &str, browser: &Browser) -> (u16, Value) {
    pair_with(port, code, &browser.public()).await
}

/// A WebSocket to /ws with these headers.
pub(crate) struct Socket {
    send: tokio::sync::mpsc::UnboundedSender<zerod::websocket::Message>,
    receive: tokio::sync::mpsc::UnboundedReceiver<zerod::websocket::Message>,
    next: u64,
    /// The events a `call` read before its answer, for `until`: zerod sends an op's answer and the events it caused
    /// as each is ready, in no set order (an ask can come before the answer to the `send` that raised it).
    passed: std::collections::VecDeque<Value>,
}

impl Socket {
    async fn open(port: u16, headers: &[String]) -> Result<Socket, String> {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (send, receive) = zerod::websocket::over(stream, &format!("zero.localhost:{port}"), "/ws", headers).await?;
        Ok(Socket { send, receive, next: 0, passed: Default::default() })
    }

    fn say(&self, message: Value) {
        self.send.send(zerod::websocket::Message::Text(message.to_string())).unwrap()
    }

    /// The next message; Null once it's closed. The wait is for the message: the limit only keeps a lost one from
    /// holding the run, and is wide, as an op can take seconds on a busy Mac (`settings` reads the login shell's
    /// PATH once per process, ~2 s alone, over 5 under a wide run).
    async fn next(&mut self) -> Value {
        loop {
            match tokio::time::timeout(Duration::from_secs(30), self.receive.recv()).await.expect("nothing came") {
                Some(zerod::websocket::Message::Text(text)) => return serde_json::from_str(&text).unwrap(),
                Some(_) => continue,
                None => return Value::Null,
            }
        }
    }

    /// A socket from this server's own page, and the challenge it was sent first.
    async fn challenged(port: u16) -> (Socket, String) {
        let mut socket = Socket::open(port, &[origin(port)]).await.unwrap();
        let challenge = socket.next().await;
        assert_eq!(challenge["event"], "challenge", "{challenge}");
        (socket, challenge["challenge"].as_str().unwrap().to_string())
    }

    /// What a socket is answered after it says `auth`, made from its challenge.
    async fn answered(port: u16, auth: impl Fn(&str) -> Value) -> Value {
        let (mut socket, challenge) = Socket::challenged(port).await;
        socket.say(auth(&challenge));
        socket.next().await
    }

    /// A request and its answer; the events before it are kept for `until`.
    pub(crate) async fn call(&mut self, op: &str, fields: Value) -> Value {
        self.next += 1;
        let mut request = json!({"id": self.next, "op": op});
        request.as_object_mut().unwrap().extend(fields.as_object().cloned().unwrap_or_default());
        self.say(request);
        loop {
            let message = self.next().await;
            if message["id"] == self.next || message.is_null() {
                return message;
            }
            self.passed.push_back(message);
        }
    }

    /// Events until one matches, those a `call` passed first.
    pub(crate) async fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        while let Some(message) = self.passed.pop_front() {
            if wanted(&message) {
                return message;
            }
        }
        loop {
            let message = self.next().await;
            assert!(!message.is_null(), "closed before it came");
            if wanted(&message) {
                return message;
            }
        }
    }
}

/// zerod sends an op's answer and the events it caused as each is ready: an event that came first is still there for
/// `until`. The running standalone's ask, raised before `send` was answered, was lost and its wait ran out.
#[tokio::test(start_paused = true)]
async fn an_event_before_its_ops_answer_is_kept_for_until() {
    let (send, _said) = tokio::sync::mpsc::unbounded_channel();
    let (wire, receive) = tokio::sync::mpsc::unbounded_channel();
    let mut socket = Socket { send, receive, next: 0, passed: Default::default() };
    let text = |message: Value| zerod::websocket::Message::Text(message.to_string());
    wire.send(text(json!({"event": "ask"}))).unwrap();
    wire.send(text(json!({"id": 1, "result": {}}))).unwrap();
    assert_eq!(socket.call("send", json!({})).await["id"], 1);
    assert_eq!(socket.until(|m| m["event"] == "ask").await, json!({"event": "ask"}));
}

/// A socket proved by `browser`'s key.
async fn proved(port: u16, browser: &Browser) -> Socket {
    let (mut socket, challenge) = Socket::challenged(port).await;
    socket.say(browser.auth(&page(port), &challenge));
    assert_eq!(socket.next().await["event"], "authed");
    socket
}

pub(crate) async fn paired(port: u16) -> Socket {
    let browser = Browser::new();
    let (status, body) = pair(port, "123456", &browser).await;
    assert_eq!(status, 200, "{body}");
    proved(port, &browser).await
}

#[tokio::test]
async fn the_ui_is_served_to_its_own_host_only() {
    let (port, _, _) = served("web-files").await;
    assert_eq!(http(port, "GET", "/", &[&host(port)], "").await, (200, "<p>Zero</p>".into()));
    assert_eq!(http(port, "GET", "/assets/app.js", &[&host(port)], "").await.1, "go()");
    assert_eq!(http(port, "GET", "/tasks/abc", &[&host(port)], "").await.1, "<p>Zero</p>", "a client route is the app's page");
    assert_eq!(http(port, "GET", "/../secret.txt", &[&host(port)], "").await.0, 404, "nothing above its folder");
    assert_eq!(http(port, "GET", "/", &["Host: evil.example"], "").await.0, 403, "a rebound name is refused");
    assert_eq!(http(port, "GET", "/", &[], "").await.0, 403, "no Host, nothing");
    // A hashed file never changes under its name: kept a year, so a page switch never waits for one. The page itself,
    // and a client route, never kept: the next load names the newest build's files.
    assert!(head_of(port, "/assets/app.js").await.contains("cache-control: private, max-age=31536000, immutable"));
    assert!(head_of(port, "/").await.contains("cache-control: no-store"));
    assert!(head_of(port, "/tasks/abc").await.contains("cache-control: no-store"));
}

/// The page names the task and the pad it makes, so it draws them before zerod answers: its ids come through the
/// bridge to zerod's own checks.
#[tokio::test]
async fn the_page_names_what_it_makes() {
    let (port, daemon, _) = served("page-names").await;
    let mut local = paired(port).await;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    let task = format!("{now:012x}0001");
    let start = json!({"provider": "claude", "prompt": "hello", "workspace": "zero", "newSession": task});
    let started = local.call("start", start.clone()).await;
    assert_eq!(started["result"]["session"], task.as_str(), "{started}");
    assert!(daemon.get(&task).is_some());
    let again = local.call("start", start).await;
    assert_eq!(again["error"], "That id is taken", "{again}");
    let made = local.call("pad", json!({"tool": "create", "args": {"title": "Plan", "id": "pad234"}})).await;
    assert_eq!(made["result"]["id"], "pad234", "{made}");
}

/// A page published beside the standalone (`web::published`) is served while it has an index.html, read afresh each time,
/// with the same headers; else the built one. Nothing outside the folder, through `..` or a link.
#[tokio::test]
async fn a_published_page_is_served_over_the_built_one_while_it_has_an_index() {
    static BUILT: &[(&str, &[u8])] = &[("index.html", b"<p>built</p>"), ("assets/old.js", b"old()")];
    let (_, zerod) = served_with("web-published", Arc::new(zerod::integrations::Commands::default())).await;
    let home = zerod.daemon.home().parent().unwrap().to_path_buf();
    let published = home.join("share/web");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let admit = zerod::web::code("123456", Duration::from_secs(60));
    let again = zerod::web::again(&home.join("zerod.sock"), None);
    let files = zerod::web::Files::Published(published.clone(), BUILT);
    tokio::spawn(zerod::web::serve(listener, Arc::new(zerod::web::Web { zerod, files, admit, again })));
    let get = |path: &'static str| async move { http(port, "GET", path, &[&host(port)], "").await };
    let head = |path: &'static str| async move {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream.write_all(format!("GET {path} HTTP/1.1\r\n{}\r\n\r\n", host(port)).as_bytes()).await.unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        let head = answer.split_once("\r\n\r\n").unwrap().0.to_string();
        head.lines().filter(|l| !l.starts_with("Content-Length")).collect::<Vec<_>>().join("\n")
    };

    assert_eq!(get("/").await, (200, "<p>built</p>".into()), "no folder: the built page");
    let built_head = head("/tasks/abc").await;
    // Assets first: no index.html yet, so still the built page.
    std::fs::create_dir_all(published.join("assets")).unwrap();
    std::fs::write(published.join("assets/new.js"), "new()").unwrap();
    assert_eq!(get("/").await.1, "<p>built</p>", "a folder without its index isn't published");
    std::fs::write(published.join("index.html"), "<p>published</p>").unwrap();
    assert_eq!(get("/").await, (200, "<p>published</p>".into()));
    assert_eq!(get("/tasks/abc").await.1, "<p>published</p>", "a client route is the published page");
    assert_eq!(get("/assets/new.js").await, (200, "new()".into()));
    assert_eq!(get("/assets/old.js").await.0, 404, "never half one build, half the other");
    assert_eq!(head("/tasks/abc").await, built_head, "the same headers, CSP and all");
    std::fs::write(published.join("index.html"), "<p>again</p>").unwrap();
    assert_eq!(get("/").await.1, "<p>again</p>", "read afresh: a publish needs no restart");
    // Nothing outside it: not above it, not through a link out.
    std::fs::write(home.join("secret.txt"), "not for the web").unwrap();
    std::os::unix::fs::symlink(home.join("secret.txt"), published.join("assets/leak.txt")).unwrap();
    std::os::unix::fs::symlink(&home, published.join("up")).unwrap();
    for path in ["/assets/leak.txt", "/up/secret.txt", "/../secret.txt", "/assets/../../secret.txt", "/%2e%2e/secret.txt"] {
        let (status, body) = http(port, "GET", path, &[&host(port)], "").await;
        assert!(status == 404 && !body.contains("not for the web"), "{path}: {status} {body}");
    }
    std::fs::remove_file(published.join("index.html")).unwrap();
    assert_eq!(get("/").await.1, "<p>built</p>", "unpublished: the built page again");
}

/// One name for the page, zero.localhost on its port, as the key a browser proves is bound to the page's origin: the
/// server's other names send a page there (302, never kept by the browser), and a pairing is made there alone. A tab
/// still open on 127.0.0.1 or localhost keeps its socket until it loads again. Any other name is refused: a rebound
/// one, a look-alike, a trailing dot, another port.
#[tokio::test]
async fn the_page_has_one_name_zero_localhost() {
    let (port, _, _) = served("web-name").await;
    async fn answer(port: u16, method: &str, path: &str, headers: Vec<String>) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let headers: String = headers.iter().map(|h| format!("{h}\r\n")).collect();
        let request = format!("{method} {path} HTTP/1.1\r\n{headers}Content-Length: 0\r\n\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        answer
    }
    assert_eq!(http(port, "GET", "/tasks/abc", &[&host(port)], "").await, (200, "<p>Zero</p>".into()));
    for name in ["127.0.0.1", "localhost"] {
        for (path, there) in [("/", "/"), ("/tasks/abc?x=1", "/tasks/abc?x=1"), ("*", "/")] {
            let head = answer(port, "GET", path, vec![format!("Host: {name}:{port}")]).await;
            assert!(head.starts_with("HTTP/1.1 302 "), "{name} {path}: {head}");
            assert!(head.contains(&format!("\r\nLocation: http://zero.localhost:{port}{there}\r\n")), "{name} {path}: {head}");
        }
    }
    for name in [
        format!("evil.localhost:{port}"),
        format!("xzero.localhost:{port}"),
        format!("zero.localhost.:{port}"),
        format!("zero.localhost.evil.example:{port}"),
        format!("ZERO.localhost.evil:{port}"),
        "zero.localhost".to_string(),
        format!("zero.localhost:{}", port + 1),
    ] {
        assert_eq!(http(port, "GET", "/", &[&format!("Host: {name}")], "").await.0, 403, "{name}");
    }

    // A pairing from the page's own name only: a key made elsewhere would be bound to a name no page is served on.
    let browser = Browser::new();
    for old in [format!("Origin: http://127.0.0.1:{port}"), format!("Origin: http://localhost:{port}")] {
        let body = json!({"code": "123456", "key": browser.public()}).to_string();
        let (status, said) = http(port, "POST", "/pair", &[&host(port), &old], &body).await;
        assert_eq!((status, said.as_str()), (403, r#"{"error":"Not this page's origin"}"#), "{old}");
    }
    assert_eq!(pair(port, "123456", &browser).await.0, 200, "the code wasn't spent by the refusals");
    proved(port, &browser).await;
}

/// A pair code is made only when the standalone starts (one use, 10 minutes). An unpaired page reads how to get a new one:
/// the exact restart, on the standalone's own socket, and where the new code is. The answer never holds a code, and asking
/// makes none: a code made on a request would be wider than today, as any process here can send one.
#[tokio::test]
async fn an_unpaired_page_reads_how_to_get_a_new_code_never_a_code() {
    let (port, daemon, _) = served("web-again").await;
    let home = daemon.home().parent().unwrap().to_path_buf();
    let (status, body) = http(port, "GET", "/pair", &[&host(port)], "").await;
    assert_eq!(status, 200, "{body}");
    let said: Value = serde_json::from_str(&body).unwrap();
    let socket = home.join("zerod.sock");
    assert_eq!(said["restart"], format!("echo '{{\"op\":\"restart\"}}' | nc -U {}", socket.display()));
    assert_eq!(said["code"], format!("cat {}", home.join("code").display()));
    assert!(!body.contains("123456"), "no code in the answer: {body}");
    assert_eq!(http(port, "GET", "/pair", &["Host: evil.example"], "").await.0, 403, "a rebound name reads nothing");
    // Asking made no code: the start's own still pairs, once.
    assert_eq!(pair(port, "123456", &Browser::new()).await.0, 200);
    assert_eq!(pair(port, "123456", &Browser::new()).await.0, 410);
    assert_eq!(http(port, "GET", "/pair", &[&host(port)], "").await.1, body, "the same steps once it's spent");

    // With no code file, the code is in the standalone's output; a path a shell would split is quoted.
    let spaced = std::path::Path::new("/tmp/my zero/zerod.sock");
    let said = zerod::web::again(spaced, None);
    assert_eq!(said["restart"], r#"echo '{"op":"restart"}' | nc -U '/tmp/my zero/zerod.sock'"#);
    assert_eq!(said["code"], Value::Null);
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap());
    let said = zerod::web::again(&home.join(".zero/zerod.sock"), Some(&home.join(".zero/code")));
    assert_eq!(
        (&said["restart"], &said["code"]),
        (&json!(r#"echo '{"op":"restart"}' | nc -U ~/.zero/zerod.sock"#), &json!("cat ~/.zero/code"))
    );
}

/// No page may frame the console (a page an agent serves on another port of 127.0.0.1 would be same-site with it,
/// where a check of the tab's address can't see it): every answer forbids it, the old way and the new.
#[tokio::test]
async fn no_page_may_frame_the_console() {
    let (port, _, _) = served("web-frames").await;
    for (method, path, headers, body) in [
        ("GET", "/", vec![host(port)], ""),
        ("GET", "/t/abc", vec![host(port)], ""),
        ("GET", "/", vec!["Host: evil.example".to_string()], ""),
        ("GET", "/", vec![format!("Host: 127.0.0.1:{port}")], ""),
        ("POST", "/pair", vec![host(port), origin(port)], r#"{"code": "000000"}"#),
    ] {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let headers: String = headers.iter().map(|h| format!("{h}\r\n")).collect();
        let request = format!("{method} {path} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}", body.len());
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        let head = answer.split_once("\r\n\r\n").map(|(h, _)| h.to_lowercase()).unwrap_or_default();
        assert!(head.contains("\r\nx-frame-options: deny"), "{method} {path}: {head}");
        assert!(head.contains("\r\ncontent-security-policy: frame-ancestors 'none'"), "{method} {path}: {head}");
    }
}

#[tokio::test]
async fn pairing_refuses_a_wrong_code_a_burnt_one_and_a_foreign_page() {
    let (port, _, _) = served("web-pair").await;
    let foreign = http(port, "POST", "/pair", &[&host(port), "Origin: http://evil.example"], r#"{"code":"123456"}"#).await;
    assert_eq!(foreign.0, 403, "another site's page can't pair");
    let missing = http(port, "POST", "/pair", &[&host(port)], r#"{"code":"123456"}"#).await;
    assert_eq!(missing.0, 403, "nor a request that names no page");
    let rebound = http(port, "POST", "/pair", &["Host: evil.example", &origin(port)], r#"{"code":"123456"}"#).await;
    assert_eq!(rebound.0, 403);
    let browser = Browser::new();
    // A key that isn't a P-256 point, or none, is refused before the code is tried: it spends no try.
    for key in ["", "bm90IGEga2V5", &zerod::images::base64(&[4; 65])] {
        assert_eq!(pair_with(port, "123456", key).await.0, 400, "{key:?}");
    }
    for _ in 0..zerod::web::TRIES {
        assert_eq!(pair(port, "000000", &browser).await.0, 403);
    }
    let (status, body) = pair(port, "123456", &browser).await;
    assert_eq!(status, 410, "burnt after five wrong tries: {body}");
}

#[tokio::test]
async fn a_malformed_key_spends_no_try() {
    let (port, _, _) = served("web-pair-key").await;
    for _ in 0..zerod::web::TRIES + 1 {
        assert_eq!(pair_with(port, "123456", "bm90IGEga2V5").await.0, 400);
    }
    assert_eq!(pair(port, "123456", &Browser::new()).await.0, 200);
}

#[tokio::test]
async fn a_socket_refuses_whatever_doesnt_prove_the_paired_key() {
    let (port, _, _) = served("web-proof").await;
    let (browser, stranger) = (Browser::new(), Browser::new());
    assert_eq!(pair(port, "123456", &browser).await.0, 200);
    assert_eq!(pair(port, "123456", &stranger).await.0, 410, "a code pairs one browser");
    assert!(Socket::open(port, &["Origin: http://evil.example".into()]).await.is_err(), "another site's page gets no socket");
    assert!(Socket::open(port, &[]).await.is_err(), "nor one that names no page");
    let ours = page(port);
    // Each connection is challenged afresh.
    let (_, first) = Socket::challenged(port).await;
    let (_, second) = Socket::challenged(port).await;
    assert!(first != second && first.len() == 64, "{first} {second}");
    let refused = |answer: Value, why: &str| assert_eq!(answer["event"], "refused", "{why}: {answer}");
    refused(Socket::answered(port, |_| json!({"op": "auth", "key": browser.public()})).await, "no signature");
    refused(Socket::answered(port, |_| browser.auth(&ours, &first)).await, "a signature over another challenge (a replay)");
    let localhost = format!("http://127.0.0.1:{port}");
    refused(Socket::answered(port, |c| browser.auth(&localhost, c)).await, "a signature for another origin");
    refused(Socket::answered(port, |c| browser.auth("http://evil.example", c)).await, "a signature for another site");
    refused(Socket::answered(port, |c| stranger.auth(&ours, c)).await, "a key never paired");
    let forged = |c: &str| json!({"op": "auth", "key": browser.public(), "signature": stranger.sign(&ours, c)});
    refused(Socket::answered(port, forged).await, "the paired key, signed by another");
    let malformed = |c: &str| json!({"op": "auth", "key": "bm90IGEga2V5", "signature": browser.sign(&ours, c)});
    refused(Socket::answered(port, malformed).await, "a malformed key");
    let bad = |_: &str| json!({"op": "auth", "key": browser.public(), "signature": "bm90IGEgc2lnbmF0dXJl"});
    refused(Socket::answered(port, bad).await, "a malformed signature");
    refused(Socket::answered(port, |_| json!({"id": 1, "op": "list"})).await, "nothing is answered before the proof");
    proved(port, &browser).await;
    // The same key from a tab still open on 127.0.0.1 (paired before the name): its own origin signed, it connects.
    let mut there = Socket::open(port, &[format!("Origin: {localhost}")]).await.unwrap();
    let challenge = there.next().await["challenge"].as_str().unwrap().to_string();
    there.say(browser.auth(&localhost, &challenge));
    assert_eq!(there.next().await["event"], "authed");
}

/// Its secrets unread, zerod knows no browser, but its page mustn't take that as unpaired (a refusal forgets its key):
/// its socket is told the secrets are damaged and closed, with no challenge, as no key could prove itself.
#[tokio::test]
async fn a_page_is_told_the_secrets_are_damaged_never_refused() {
    let home = temp_dir("web-damaged");
    std::fs::write(home.join("secrets.json"), b"{\"devices\": [").unwrap();
    let (port, _) = served_in(home, Arc::new(zerod::integrations::Commands::default())).await;
    let mut socket = Socket::open(port, &[origin(port)]).await.unwrap();
    let told = socket.next().await;
    assert_eq!(told["event"], "damaged", "{told}");
    assert!(told["error"].as_str().unwrap().contains("secrets"), "{told}");
    assert_eq!(socket.next().await, Value::Null, "then closed");
    let (status, body) = pair(port, "123456", &Browser::new()).await;
    assert_eq!(status, 500, "nothing paired over them: {body}");
}

#[tokio::test]
async fn a_browser_has_a_phones_grant_and_never_the_apps() {
    let (port, _, _) = served("web-grant").await;
    let mut socket = paired(port).await;
    assert_eq!(socket.call("list", json!({})).await["ok"], true);
    assert_eq!(socket.call("workspaces", json!({})).await["ok"], true);
    assert_eq!(socket.call("signIns", json!({})).await["ok"], true, "a phone's: its accounts' use");
    // The app's own ops above Work, and what no device makes. In the standalone the day's own ops are the browser's too
    // (a_browser_in_the_standalone_makes_the_users_own_ops_a_day_needs).
    // Not restart: made, it would restart the test (a_device_restarts_the_standalone_only_as_it_was_started has its grant).
    for op in ["configure", "saveSignIn", "saveWorkspace", "devices", "saveDevice", "asDevice", "agentAsk", "create", "gitKey"] {
        let answer = socket.call(op, json!({})).await;
        let own = (zerod::devices::OWN_OPS.contains(&op) || zerod::devices::TYPED.contains(&op)) && zerod::own::isolated();
        let refused = answer["error"].as_str().unwrap_or_default().contains("isn't open to this device");
        assert_eq!(refused, !own, "{op}: {answer}");
    }
}

#[tokio::test]
async fn a_browser_starts_a_task_reads_the_reply_and_answers_its_ask() {
    let (port, _, _) = served("web-task").await;
    let mut socket = paired(port).await;
    assert_eq!(socket.call("subscribe", json!({"lazy": true})).await["ok"], true);
    assert_eq!(socket.call("inbox", json!({})).await["ok"], true);
    let started = socket.call("start", json!({"provider": "claude", "prompt": "hello there", "workspace": "zero"})).await;
    let session = started["result"]["session"].as_str().expect("a session").to_string();
    let reply = |text: &'static str| {
        let session = session.clone();
        move |m: &Value| {
            m["session"] == session.as_str()
                && m["change"]["type"] == "item"
                && m["change"]["item"]["kind"]["type"] == "agent"
                && m["change"]["item"]["status"] == "done"
                && m["change"]["item"]["kind"]["text"].as_str().is_some_and(|t| t.contains(text))
        }
    };
    // Its first change comes whole (lazy), the rest as changes.
    socket.until(reply("Fake reply to: hello there")).await;
    assert_eq!(socket.call("send", json!({"session": session, "text": "please ask me"})).await["ok"], true);
    let ask = socket.until(|m| m["event"] == "ask" && m["ask"]["state"] == "waiting").await;
    assert_eq!(ask["ask"]["agent"]["name"], format!("zerod-{session}"));
    assert_eq!(socket.call("choose", json!({"ask": ask["ask"]["id"], "option": 0})).await["ok"], true);
    socket.until(reply("You chose Yes.")).await;
}

#[tokio::test]
async fn a_browser_allows_or_denies_what_the_agent_asks_to_run() {
    let (port, _, _) = served("web-approve").await;
    let mut socket = paired(port).await;
    socket.call("subscribe", json!({"lazy": true})).await;
    let started = socket.call("start", json!({"provider": "claude", "prompt": "approve me", "workspace": "zero"})).await;
    let session = started["result"]["session"].as_str().unwrap().to_string();
    for (choice, reply) in [("allow", "You allowed it."), ("deny", "You denied it.")] {
        let asked = socket
            .until(|m| m.to_string().contains("rm -rf build") && (m["change"]["type"] == "approval" || m["event"] == "session"))
            .await;
        let approval = match asked["change"]["approval"].is_object() {
            true => asked["change"]["approval"].clone(),
            false => asked["conversation"]["approvals"][0].clone(),
        };
        let kinds: Vec<&str> = approval["choices"].as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap()).collect();
        assert!(kinds.contains(&"allow") && kinds.contains(&"deny"), "{approval}");
        let decided = socket.call("decide", json!({"session": session, "approval": approval["id"], "choice": choice})).await;
        assert_eq!(decided["ok"], true, "{decided}");
        socket.until(|m| m.to_string().contains(reply)).await;
        socket.until(|m| m["change"]["type"] == "status" && m["change"]["status"] == "idle").await;
        if choice == "allow" {
            assert_eq!(socket.call("send", json!({"session": session, "text": "approve me again"})).await["ok"], true);
        }
    }
}

#[tokio::test]
async fn an_interrupt_stops_a_slow_reply_mid_way() {
    let (port, _, _) = served("web-interrupt").await;
    let mut socket = paired(port).await;
    socket.call("subscribe", json!({"lazy": true})).await;
    let started = socket.call("start", json!({"provider": "claude", "prompt": "be slow", "workspace": "zero"})).await;
    let session = started["result"]["session"].as_str().unwrap().to_string();
    socket.until(|m| m["change"]["type"] == "delta").await;
    let at = std::time::Instant::now();
    assert_eq!(socket.call("interrupt", json!({"session": session})).await["ok"], true);
    socket.until(|m| m["change"]["type"] == "status" && m["change"]["status"] == "idle").await;
    assert!(at.elapsed() < Duration::from_secs(2), "stopped mid-reply, not at its end: {:?}", at.elapsed());
    let recent = socket.call("recent", json!({"session": session})).await;
    let items = recent["result"]["conversation"]["items"].as_array().unwrap().clone();
    let reply = items.iter().find(|i| i["kind"]["type"] == "agent").unwrap_or_else(|| panic!("its reply so far: {items:?}"));
    assert!(!reply["kind"]["text"].as_str().unwrap().contains("the end."), "{reply}");
    assert!(items.iter().any(|i| i["kind"]["text"] == "Interrupted"), "{items:?}");
}

/// A raw WebSocket to /ws, past its handshake, for frames the client library wouldn't send.
/// Images both ways (22% of the user's messages carry one): a browser uploads one, whole or in parts, sends it with a
/// message, and reads a message's image back, through the ops a phone uses on the tunnel (device_ops.rs).
#[tokio::test]
async fn a_browser_sends_an_image_and_reads_it_back() {
    let (port, daemon, _) = served("web-images").await;
    let mut socket = paired(port).await;
    let png = b"\x89PNG\r\n\x1a\nnot really a picture".to_vec();
    let uploaded = socket.call("upload", json!({"name": "shot.png", "data": zerod::images::base64(&png)})).await;
    let path = uploaded["result"].as_str().unwrap_or_else(|| panic!("{uploaded}")).to_string();
    assert!(path.ends_with("-shot.png") && path.contains("/uploads/"), "{path}");
    assert_eq!(std::fs::read(&path).unwrap(), png);

    // In parts, as a large one goes: each under the bridge's cap.
    let upload = "0a1b2c3d-0000-4000-8000-00000000abcd";
    let part = socket.call("uploadPart", json!({"upload": upload, "at": 0, "data": zerod::images::base64(&png)})).await;
    assert_eq!(part["ok"], true, "{part}");
    let done = socket.call("uploadDone", json!({"upload": upload, "size": png.len(), "name": "big.png"})).await;
    assert!(done["result"].as_str().is_some_and(|p| p.ends_with("-big.png")), "{done}");

    let started = socket.call("start", json!({"provider": "claude", "prompt": "look", "workspace": "zero"})).await;
    let session = started["result"]["session"].as_str().expect("a session").to_string();
    let sent = socket.call("send", json!({"session": session, "text": "this one", "images": [path]})).await;
    assert_eq!(sent["ok"], true, "{sent}");
    let with_image = |c: &zerod::model::Conversation| {
        c.items.iter().any(|i| matches!(&i.kind, zerod::model::ItemKind::User { images, .. } if images.contains(&path)))
    };
    for _ in 0..100 {
        if daemon.get(&session).is_some_and(|c| with_image(&c)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(daemon.get(&session).is_some_and(|c| with_image(&c)), "the message carries the image");

    // New task with an image: its first message carries it, as `send`'s does.
    let started = socket.call("start", json!({"provider": "claude", "prompt": "", "workspace": "zero", "images": [path]})).await;
    let first = started["result"]["session"].as_str().unwrap_or_else(|| panic!("{started}")).to_string();
    for _ in 0..100 {
        if daemon.get(&first).is_some_and(|c| with_image(&c)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(daemon.get(&first).is_some_and(|c| with_image(&c)), "the first message carries the image");

    // Read back in parts.
    let down = socket.call("downloadPart", json!({"path": path, "at": 0})).await;
    assert_eq!(down["result"]["size"], png.len(), "{down}");
    assert_eq!(zerod::images::unbase64(down["result"]["data"].as_str().unwrap()).unwrap(), png);
}

/// What a browser may not read or write through them: a file that isn't an image or a video, one outside Zero's
/// folder and the tasks' own, a way out by `..`, a part larger than a part or out of place, an upload by a path.
#[tokio::test]
async fn a_browser_reads_only_images_in_zeros_folder_and_the_tasks() {
    let (port, daemon, _) = served("web-images-refused").await;
    let home = daemon.home().parent().unwrap().to_path_buf();
    let mut socket = paired(port).await;
    let outside = temp_dir("web-images-outside").join("elsewhere.png");
    std::fs::write(&outside, b"png").unwrap();
    std::fs::write(home.join("zerod").join("inside.png"), b"png").unwrap();
    for path in [
        home.join("secret.txt").display().to_string(),
        outside.display().to_string(),
        format!("{}/zerod/../../{}/elsewhere.png", home.display(), outside.parent().unwrap().file_name().unwrap().to_string_lossy()),
        "/etc/passwd".into(),
        "relative.png".into(),
    ] {
        for op in ["downloadPart", "image"] {
            let refused = socket.call(op, json!({"path": path, "at": 0})).await;
            assert_eq!(
                (refused["ok"].as_bool(), refused["error"].as_str()),
                (Some(false), Some("Not a file a device may read")),
                "{op} {path}"
            );
        }
    }
    assert_eq!(socket.call("downloadPart", json!({"path": home.join("zerod/inside.png"), "at": 0})).await["ok"], true, "the control");

    let upload = "0a1b2c3d-0000-4000-8000-00000000abcd";
    let big = zerod::images::base64(&vec![0u8; zerod::device_ops::PART + 1]);
    for (fields, error) in [
        (json!({"upload": upload, "at": 0, "data": big}), "Not a part"),
        (json!({"upload": upload, "at": 7, "data": "AAAA"}), ""),
        (json!({"upload": "../../evil", "at": 0, "data": "AAAA"}), "Not an upload"),
    ] {
        let refused = socket.call("uploadPart", fields).await;
        assert_eq!(refused["ok"], false, "{refused}");
        assert!(refused["error"].as_str().unwrap_or_default().contains(error), "{refused}");
    }
    let named = socket.call("upload", json!({"name": "../../../escape.png", "data": "AAAA"})).await;
    assert!(
        named["result"].as_str().is_some_and(|p| p.contains("/uploads/") && p.ends_with("-escape.png")),
        "a name, never a path: {named}"
    );
    assert!(!home.join("escape.png").exists());
}

/// New task's project folders, kept by zerod so a browser has them with no Mac app: added by their full path (named,
/// else by the folder's own name), listed, renamed by adding again, removed. Only a folder that exists, never the whole
/// disk nor anything in a Zero folder.
#[tokio::test]
async fn a_browser_keeps_new_tasks_project_folders() {
    let (port, daemon, _) = served("web-projects").await;
    let home = daemon.home().parent().unwrap().to_path_buf();
    let mut socket = paired(port).await;
    assert_eq!(socket.call("projectFolders", json!({})).await["result"], json!([]));
    let site = home.join("work").join("site");
    std::fs::create_dir_all(&site).unwrap();
    let site = site.canonicalize().unwrap().display().to_string();
    let added = socket.call("addProjectFolder", json!({"cwd": format!("{}/work/../work/site", home.display())})).await;
    assert_eq!(added["result"], json!([{"path": site, "name": "site"}]), "by the folder's real path: {added}");
    socket.call("addProjectFolder", json!({"cwd": site, "name": "The site"})).await;
    assert_eq!(socket.call("projectFolders", json!({})).await["result"], json!([{"path": site, "name": "The site"}]), "renamed, once");

    std::fs::write(home.join("notes.txt"), "x").unwrap();
    std::fs::create_dir_all(home.join(".zero-beta/zerod")).unwrap();
    for (path, error) in [
        ("work/site".to_string(), "full path"),
        (home.join("missing").display().to_string(), "No folder at"),
        (home.join("notes.txt").display().to_string(), "No folder at"),
        ("/".to_string(), "whole disk"),
        (home.join(".zero-beta/zerod").display().to_string(), "Zero's own folder"),
    ] {
        let refused = socket.call("addProjectFolder", json!({"cwd": path})).await;
        assert!(refused["ok"] == false && refused["error"].as_str().unwrap_or_default().contains(error), "{path}: {refused}");
    }
    assert_eq!(socket.call("projectFolders", json!({})).await["result"].as_array().unwrap().len(), 1, "nothing refused was kept");

    // A task starts in one, as New task starts it.
    let started = socket.call("start", json!({"provider": "claude", "prompt": "hi", "workspace": "zero", "cwd": site})).await;
    let session = started["result"]["session"].as_str().unwrap().to_string();
    assert_eq!(daemon.get(&session).unwrap().cwd, site);

    assert_eq!(socket.call("removeProjectFolder", json!({"cwd": site})).await["result"], json!([]));
    let again = socket.call("removeProjectFolder", json!({"cwd": site})).await;
    assert!(again["ok"] == false && again["error"].as_str().unwrap_or_default().contains("Not a project"), "{again}");
}

/// New task's picker walks the user's folders to add a project: directories only, by name, under the user's home;
/// hidden folders and Zero's own left out. A path outside home, one with `..` in it, a hidden folder, a link out of
/// home and a file are refused.
#[test]
fn the_project_picker_lists_folders_under_home_only() {
    let home = temp_dir("folders-home").canonicalize().unwrap();
    for folder in ["work", "Apps", "zeta", ".ssh", ".zero-beta/zerod", "work/site"] {
        std::fs::create_dir_all(home.join(folder)).unwrap();
    }
    std::fs::write(home.join("notes.txt"), "x").unwrap();
    let outside = temp_dir("folders-outside").canonicalize().unwrap();
    std::os::unix::fs::symlink(&outside, home.join("elsewhere")).unwrap();
    let at = |path: &std::path::Path| path.display().to_string();

    let top = zerod::projects::folders(&home, None).unwrap();
    assert_eq!(top, json!({"path": at(&home), "folders": ["Apps", "work", "zeta"]}), "no files, links, hidden or Zero folders");
    let work = zerod::projects::folders(&home, Some(&at(&home.join("work")))).unwrap();
    assert_eq!(work, json!({"path": at(&home.join("work")), "folders": ["site"]}));

    for (path, error) in [
        (at(&outside), "home"),
        ("/".to_string(), "home"),
        (at(&home.join("elsewhere")), "home"),
        (format!("{}/work/../work", at(&home)), ".."),
        (at(&home.join(".ssh")), "hidden"),
        (at(&home.join(".zero-beta/zerod")), "hidden"),
        (at(&home.join("notes.txt")), "Not a folder"),
        (at(&home.join("missing")), "Not a folder"),
        ("work".to_string(), "full path"),
    ] {
        let refused = zerod::projects::folders(&home, Some(&path)).unwrap_err();
        assert!(refused.contains(error), "{path}: {refused}");
    }
}

/// The browser asks for it at Work: its home's folders by name, nothing outside home.
#[tokio::test]
async fn a_browser_walks_the_users_folders_for_a_project() {
    use zerod::devices::{Kind, Level, grants};
    assert!(grants(Kind::Browser, Level::Work, "browseFolders") && !grants(Kind::Browser, Level::Watch, "browseFolders"));
    let (port, _, _) = served("web-folders").await;
    let mut socket = paired(port).await;
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).canonicalize().unwrap();
    let listed = socket.call("browseFolders", json!({})).await;
    assert_eq!(listed["result"]["path"], home.display().to_string(), "{listed}");
    let names = listed["result"]["folders"].as_array().unwrap();
    assert!(names.iter().all(|n| !n.as_str().unwrap().starts_with('.') && !n.as_str().unwrap().contains('/')), "{listed}");
    let refused = socket.call("browseFolders", json!({"cwd": "/"})).await;
    assert!(refused["ok"] == false && refused["error"].as_str().unwrap_or_default().contains("home"), "{refused}");
}

/// The standalone's agents run on Claude: a worker on Codex or OpenCode with no sign-in in this Zero is refused at once, in
/// words the agent acts on, never started to fail later. With a sign-in it starts. Zero's own build spawns as before.
#[tokio::test]
async fn a_worker_on_an_agent_with_no_sign_in_is_refused_at_once() {
    use zerod::model::Provider;
    let (_, daemon, _) = served("served-spawn-signin").await;
    let cwd = daemon.home().to_string_lossy().into_owned();
    let options = || zerod::daemon::Options { cwd: Some(cwd.clone()), ..Default::default() };
    let lead = daemon.start(Provider::Claude, "lead them", options()).unwrap();
    for (provider, name) in [(Provider::Codex, "Codex"), (Provider::Opencode, "OpenCode")] {
        for own in [false, true] {
            let before = daemon.list().len();
            let spawned = daemon.spawn_as(&lead, provider, "fix it", options(), own);
            if zerod::own::isolated() {
                assert_eq!(spawned, Err(format!("{name} isn't set up in this Zero: start the worker with Claude")));
                assert_eq!(daemon.list().len(), before, "no {name} task made");
            } else {
                assert!(spawned.is_ok(), "Zero's build: {spawned:?}");
            }
        }
    }
    // Claude needs no sign-in of Zero's to be spawned; Codex with one starts.
    daemon.spawn_as(&lead, Provider::Claude, "fix it", options(), false).unwrap();
    daemon.signins.set_secrets(Arc::new(|_, _| Some("a stand-in key".into())));
    let codex = serde_json::from_value(json!({"cli": "codex", "kind": "apiKey", "label": "Codex", "variable": "X"})).unwrap();
    daemon.signins.save(codex).unwrap();
    daemon.spawn_as(&lead, Provider::Codex, "fix it", options(), false).unwrap();
}

/// A task an agent makes (a spawn, a start, an adopt) believes a start repository only as far as its maker does (D1): a
/// folder the agent picked, with a repository it made there, starts with none. One the user makes keeps what's there.
#[tokio::test]
async fn an_agents_task_starts_in_a_repository_only_its_makers() {
    use zerod::model::{GitStart, Provider};
    let (_, daemon, _) = served("served-spawn-git-start").await;
    let root = daemon.home().join("projects-git-start");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::create_dir_all(root.join("app")).unwrap();
    std::fs::create_dir_all(root.join("made/.git")).unwrap();
    let at = |p: &std::path::Path| zerod::daemon::Options { cwd: Some(p.to_string_lossy().into()), ..Default::default() };
    let lead = daemon.start(Provider::Claude, "lead them", at(&root)).unwrap();
    let theirs = daemon.get(&lead).unwrap().git_start;
    assert!(matches!(theirs, Some(GitStart::Repo { .. })), "the user's task: what's there");
    let worker = daemon.spawn_as(&lead, Provider::Claude, "fix it", at(&root.join("app")), false).unwrap();
    assert_eq!(daemon.get(&worker).unwrap().git_start, theirs, "in its lead's repository");
    let planted = daemon.spawn_as(&lead, Provider::Claude, "fix it", at(&root.join("made")), false).unwrap();
    assert_eq!(daemon.get(&planted).unwrap().git_start, Some(GitStart::None), "a repository the lead picked isn't believed");
    let started =
        daemon.start(Provider::Claude, "go", zerod::daemon::Options { maker: Some(lead.clone()), ..at(&root.join("made")) }).unwrap();
    assert_eq!(daemon.get(&started).unwrap().git_start, Some(GitStart::None), "nor one an agent starts a task of its own in");
    let users = daemon.start(Provider::Claude, "go", at(&root.join("made"))).unwrap();
    assert!(matches!(daemon.get(&users).unwrap().git_start, Some(GitStart::Repo { .. })), "the user's pick stands");
}

/// A task moved to another account of its agent between turns, as a usage limit moves it: the next message resumes
/// it as that account. Never to another agent's account, an unknown one, nor mid-turn; at Work, not Watch.
#[tokio::test]
async fn a_browser_moves_a_task_to_another_account() {
    use zerod::devices::{Kind, Level, grants};
    assert!(grants(Kind::Browser, Level::Work, "switchAccount") && !grants(Kind::Browser, Level::Watch, "switchAccount"));
    let (port, daemon, _) = served("web-account").await;
    daemon.signins.set_secrets(Arc::new(|_, _| Some("a stand-in key".into())));
    let account = |cli: &str, label: &str| {
        let signin = serde_json::from_value(json!({"cli": cli, "kind": "apiKey", "label": label, "variable": "X_API_KEY"})).unwrap();
        daemon.signins.save(signin).unwrap().id
    };
    let (first, opencode) = (account("claude", "First"), account("opencode", "Other"));
    let mut socket = paired(port).await;
    assert_eq!(socket.call("subscribe", json!({"lazy": true})).await["ok"], true);
    let started = socket.call("start", json!({"provider": "claude", "prompt": "hi", "workspace": "zero", "signin": first})).await;
    let session = started["result"]["session"].as_str().unwrap_or_else(|| panic!("{started}")).to_string();
    let replied = |text: &'static str| {
        let session = session.clone();
        move |m: &Value| {
            m["session"] == session.as_str()
                && m["change"]["item"]["status"] == "done"
                && m["change"]["item"]["kind"]["text"].as_str().is_some_and(|t| t.contains(text))
        }
    };
    socket.until(replied("Fake reply to: hi")).await;
    assert_eq!(daemon.get(&session).unwrap().signin.as_deref(), Some(first.as_str()));

    // At its account's limit, the main reason to move it, its agent still there: the user's choice holds, not zerod's
    // own pick (heard.rs switch_account), and nothing starts before the user's next message.
    let limit = zerod::model::Failure { kind: zerod::model::FailureKind::Limit, message: "limit".into(), again: None };
    daemon.session(&session).unwrap().change(zerod::model::Change::Failed { failure: Some(limit) });
    tokio::time::sleep(Duration::from_millis(100)).await;
    // Added once the limit was heard, so zerod had no account to move it to itself; the user picks the one it wouldn't.
    let (others, third) = (account("claude", "Second"), account("claude", "Third"));
    let policy = daemon.signins.choose_for(zerod::model::Provider::Claude, zerod::now(), Some(&first), None).unwrap().id;
    let second = if policy == others { third } else { others };
    for (signin, error) in [(opencode.as_str(), "OpenCode"), ("nobody", "No sign-in")] {
        let refused = socket.call("switchAccount", json!({"session": session, "signin": signin})).await;
        assert!(refused["error"].as_str().unwrap_or_default().contains(error), "{signin}: {refused}");
    }
    let moved = socket.call("switchAccount", json!({"session": session, "signin": second})).await;
    assert_eq!(moved["ok"], true, "{moved}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let now = daemon.get(&session).unwrap();
    assert_eq!(now.signin.as_deref(), Some(second.as_str()), "the user's pick, not zerod's");
    assert!(now.failure.is_none(), "its limit was the account's it left");
    assert!(!matches!(now.status, zerod::model::Status::Working | zerod::model::Status::Starting), "{:?}", now.status);
    assert!(!now.items.iter().any(|i| format!("{:?}", i.kind).contains("usage limit")), "not told to carry on");
    assert_eq!(socket.call("send", json!({"session": session, "text": "go on slow"})).await["ok"], true);
    socket.until(|m| m["change"]["type"] == "delta").await;
    let busy = socket.call("switchAccount", json!({"session": session, "signin": first})).await;
    assert!(busy["error"].as_str().unwrap_or_default().contains("stop its turn"), "{busy}");
    assert_eq!(daemon.get(&session).unwrap().signin.as_deref(), Some(second.as_str()), "resumed as the account moved to");
    assert!(!daemon.signins.usage(&second).is_some_and(|u| u.limited), "nor marked limited");
}

/// Codex's and OpenCode's models for the pickers, as the Mac reads them: Codex's catalogue from its cache (listed
/// ones, in its order, with their effort levels), OpenCode's from `opencode models` ("provider/model" a line).
#[test]
fn codex_and_opencode_models_are_read_as_the_mac_reads_them() {
    let cache = json!({"models": [
        {"slug": "gpt-b", "display_name": "GPT-B", "description": "second", "visibility": "list", "priority": 2,
         "supported_reasoning_levels": [{"effort": "low", "description": "fast"}, {"effort": "high"}], "default_reasoning_level": "high"},
        {"slug": "gpt-a", "display_name": "GPT-A", "visibility": "list", "priority": 1},
        {"slug": "hidden", "visibility": "hide", "priority": 0},
    ]});
    assert_eq!(
        zerod::agent_models::codex(&cache),
        json!([
            {"id": "gpt-a", "name": "GPT-A", "levels": []},
            {"id": "gpt-b", "name": "GPT-B", "detail": "second", "levels": [{"id": "low", "name": "Low", "detail": "fast"}, {"id": "high", "name": "High"}], "defaultLevel": "high"},
        ])
    );
    assert_eq!(
        zerod::agent_models::opencode("opencode/big-pickle\nanthropic/claude-sonnet-5-5\n\nnot a model\nbad line/with space\n"),
        json!([{"id": "opencode/big-pickle", "name": "big-pickle", "provider": "opencode"},
               {"id": "anthropic/claude-sonnet-5-5", "name": "claude-sonnet-5-5", "provider": "anthropic"}])
    );
}

/// The browser asks for them by provider; Claude's are `claudeModels`, a provider zerod doesn't run is refused.
#[tokio::test]
async fn a_browser_asks_for_an_agents_models() {
    let (port, _, _) = served("web-models").await;
    let mut socket = paired(port).await;
    let codex = socket.call("agentModels", json!({"provider": "codex"})).await;
    assert_eq!(codex["ok"], true, "open to a browser: {codex}");
    assert!(codex["result"].is_array());
    let claude = socket.call("agentModels", json!({"provider": "claude"})).await;
    assert!(claude["error"].as_str().unwrap_or_default().contains("claudeModels"), "{claude}");
    let nonsense = socket.call("agentModels", json!({"provider": "nonsense"})).await;
    assert_eq!(nonsense["ok"], false, "{nonsense}");
}

/// With the fake agent, Claude's models are a fixed list of Claude Code's shape: no Claude Code is started for them.
#[tokio::test]
async fn the_fake_agents_claude_models_are_a_fixed_list() {
    let (port, _, _) = served("web-claude-models").await;
    let mut socket = paired(port).await;
    let models = socket.call("claudeModels", json!({})).await;
    assert_eq!(models["ok"], true, "{models}");
    let values: Vec<&str> = models["result"].as_array().unwrap().iter().filter_map(|m| m["value"].as_str()).collect();
    assert_eq!(values, ["default", "opus", "sonnet", "haiku"], "{models}");
    assert!(models["result"][1]["supportedEffortLevels"].as_array().unwrap().contains(&json!("high")), "{models}");
}

/// With no sign-in, an isolated build asks a Claude Code of its own, signed out, as a fresh install has it: never the
/// user's own (their ~/.claude, their login in the Keychain). The user's Zero asks the CLI's own; a sign-in, its own.
#[test]
fn with_no_sign_in_an_isolated_build_lists_a_fresh_claude_codes_models() {
    let home = temp_dir("claude-models-fresh");
    let env = zerod::claude_login::models_environment(None, &home);
    let value = |name: &str| env.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
    if zerod::own::isolated() {
        let folder = value("CLAUDE_CONFIG_DIR").expect("a folder of its own");
        assert!(std::path::Path::new(&folder).starts_with(&home), "{folder}");
        assert_eq!(value("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC").as_deref(), Some("1"));
    } else {
        assert!(env.is_empty(), "{env:?}");
    }
    let account = vec![("CLAUDE_CONFIG_DIR".to_string(), "/an/account".to_string())];
    assert_eq!(zerod::claude_login::models_environment(Some(account.clone()), &home), account);
}

/// The ops a day of work needs that are the user's own (DIRECTION.md: in an isolated build the browser's key meets
/// the bar): a paired browser makes them in the standalone, a phone never, and the user's own Zero keeps a browser to a
/// phone's grant. What no device makes stays so.
#[test]
fn a_browser_in_the_standalone_makes_the_users_own_ops_a_day_needs() {
    use zerod::devices::{Kind, Level, grants};
    let day = [
        "configure",
        "saveWorkspace",
        "deleteWorkspace",
        "reorderWorkspaces",
        "arrangeTasks",
        "saveMcpServer",
        "deleteMcpServer",
        "reloadMcpServer",
        "disconnectSlack",
        "refreshSlack",
        "connectLinear",
        "disconnectLinear",
        // The Mac's Settings and Accounts (job 16): none carries a value typed in, nor answers one.
        "readUsage",
        "accountActivity",
        "gitAccount",
        "gitCheck",
        "gitTokenStatus",
        "mcpSignIn",
        "restart",
        // Adding a browser without a restart, and the standalone's browsers and phones (job 16).
        "pairBrowser",
        "devices",
        "removeDevice",
        "renameDevice",
        "deviceSsh",
        // The Zero account's signatures (accounts 1b): a machine's statement and its Secret Key, no sign-in change.
        "accountStatement",
        "accountSecretKey",
        "accountKept",
        "accountKey",
        // Zero's page over Tailscale (tailscale.rs): read, served on the user's click, stopped, and a code for a browser there.
        "tailscale",
        "tailscaleServe",
        "tailscaleStop",
        "tailscaleCode",
    ];
    // A task's files (files.rs) as well: a browser's, and a linked standalone's for its page (job 24); no phone.
    for op in day.into_iter().chain(zerod::devices::FILES) {
        assert_eq!(grants(Kind::Browser, Level::Work, op), zerod::own::isolated(), "{op}");
        assert!(!grants(Kind::Browser, Level::Watch, op), "{op} at watch");
        assert!(!grants(Kind::Phone, Level::Work, op), "{op} for a phone");
        let files = zerod::federation::FORWARD.contains(&op) && zerod::devices::FILES.contains(&op) && zerod::own::isolated();
        assert_eq!(grants(Kind::Mac, Level::Work, op), files, "{op} for a Mac");
        assert!(!grants(Kind::Mac, Level::Watch, op), "{op} for a Mac at watch");
    }
    // Linking a Mac: a browser at Work, wherever its page is open (grants_on); never a lesser device, nor a Mac.
    for op in zerod::devices::MAC_LINK {
        assert_eq!(zerod::devices::grants_on(Kind::Browser, Level::Work, op), zerod::own::isolated(), "{op}");
        assert!(!zerod::devices::grants_on(Kind::Browser, Level::Watch, op), "{op} at watch");
        assert!(!zerod::devices::grants_on(Kind::Phone, Level::Work, op), "{op} for a phone");
        assert!(!zerod::devices::grants_on(Kind::Mac, Level::Owner, op), "{op} for a Mac");
    }
    // Nor, by the grant alone, a value typed in the browser (a key in saveSignIn, a Slack token in connectSlack): only
    // over the loopback bridge (a_browser_types_a_key_and_a_slack_token_over_the_loopback_bridge). Nor Claude's /login.
    for op in [
        "saveDevice",
        "asDevice",
        "mesh",
        "machines",
        "pairCode",
        "setRelay",
        "gitKey",
        "browserCall",
        "claudeSignIn",
        "saveSignIn",
        "connectSlack",
    ] {
        assert!(!grants(Kind::Browser, Level::Work, op), "{op} stays no device's");
    }
}

/// Over the socket: the workspaces and the settings, made by the browser.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn a_browser_changes_workspaces_and_settings_in_the_standalone() {
    let (port, daemon, _) = served("web-owner").await;
    let mut socket = paired(port).await;
    let workspace = json!({"id": "", "name": "Site", "glyph": "globe", "color": "teal"});
    let saved = socket.call("saveWorkspace", json!({"workspace": workspace})).await;
    let id = saved["result"]["id"].as_str().unwrap_or_else(|| panic!("{saved}")).to_string();
    let order: Vec<String> = daemon.workspaces.list().iter().rev().map(|w| w.id.clone()).collect();
    assert_eq!(socket.call("reorderWorkspaces", json!({"order": order})).await["ok"], true);
    assert_eq!(socket.call("deleteWorkspace", json!({"workspace": id})).await["ok"], true);
    assert!(daemon.workspaces.list().iter().all(|w| w.id != id));
    let configured = socket.call("configure", json!({"models": [{"cli": "codex", "id": "gpt-x", "name": "X"}]})).await;
    assert_eq!(configured["ok"], true, "{configured}");
    assert_eq!(socket.call("settings", json!({})).await["result"]["models"][0]["id"], "gpt-x");
}

/// A workspace's tasks in the user's own order (the sidebar's Manual sort), kept by zerod so every browser shows the
/// same: its leads' ids, and each lead's workers', as arranged after a drag, replaced whole. Listed with the workspace
/// (`tasks`; none until it is arranged), told to every page by the `workspaces` event, and kept across a
/// restart. A task gone, one named twice and an id that is no task's are left out; a workspace that isn't one is
/// refused; no agent arranges any.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn a_workspaces_tasks_are_kept_in_the_users_order() {
    use zerod::model::Provider;
    let (port, daemon, _) = served("web-task-order").await;
    let mut socket = paired(port).await;
    assert_eq!(socket.call("subscribe", json!({"lazy": true})).await["ok"], true);
    let mut started = vec![];
    for prompt in ["one", "two", "three"] {
        let answer = socket.call("start", json!({"provider": "claude", "prompt": prompt, "workspace": "zero"})).await;
        started.push(answer["result"]["session"].as_str().unwrap_or_else(|| panic!("{answer}")).to_string());
    }
    let listed = |listed: &Value| listed["result"].as_array().unwrap().iter().find(|w| w["id"] == "zero").unwrap().clone();
    assert!(listed(&socket.call("workspaces", json!({})).await).get("tasks").is_none(), "never arranged: no list");

    let order = [started[2].clone(), started[0].clone(), started[1].clone()];
    let mut sent: Vec<String> = order.to_vec();
    sent.extend([started[0].clone(), "0000000000000000".into(), "../etc".into()]);
    let answer = socket.call("arrangeTasks", json!({"workspace": "zero", "sessions": sent})).await;
    assert_eq!((&answer["ok"], &answer["result"]), (&json!(true), &Value::Null), "{answer}");
    socket.until(|m| m["event"] == "workspaces").await;
    assert_eq!(listed(&socket.call("workspaces", json!({})).await)["tasks"], json!(order), "as arranged, the strays left out");
    // Kept in the workspaces' file: read again by a zerod started on the same home.
    let again = zerod::workspaces::Workspaces::open(daemon.home());
    assert_eq!(again.list().iter().find(|w| w.id == "zero").unwrap().tasks, order);
    // A save of the workspace (its name) keeps the order, whatever the page sends with it.
    let renamed = json!({"workspace": {"id": "zero", "name": "Zero", "glyph": "globe", "color": "", "tasks": ["x"]}});
    assert_eq!(socket.call("saveWorkspace", renamed).await["ok"], true);
    assert_eq!(listed(&socket.call("workspaces", json!({})).await)["tasks"], json!(order), "kept through a save");
    // A lead's workers in the same list, as the user dragged them under it.
    let workers = ["four", "five"].map(|prompt| {
        let options = zerod::daemon::Options { parent: Some(started[0].clone()), workspace: Some("zero".into()), ..Default::default() };
        daemon.start(Provider::Claude, prompt, options).unwrap()
    });
    let mixed = [workers[1].clone(), workers[0].clone(), started[1].clone(), started[0].clone()];
    assert_eq!(socket.call("arrangeTasks", json!({"workspace": "zero", "sessions": mixed})).await["ok"], true);
    assert_eq!(listed(&socket.call("workspaces", json!({})).await)["tasks"], json!(mixed), "workers keep their places");
    // Replaced whole by the next; an empty list is none again.
    assert_eq!(socket.call("arrangeTasks", json!({"workspace": "zero", "sessions": [started[1]]})).await["ok"], true);
    assert_eq!(listed(&socket.call("workspaces", json!({})).await)["tasks"], json!([started[1]]));
    assert_eq!(socket.call("arrangeTasks", json!({"workspace": "zero", "sessions": []})).await["ok"], true);
    assert!(listed(&socket.call("workspaces", json!({})).await).get("tasks").is_none());

    let answer = socket.call("arrangeTasks", json!({"workspace": "no-such", "sessions": []})).await;
    assert!(answer["error"].as_str().is_some_and(|e| e.contains("workspace")), "{answer}");
    let answer = socket.call("arrangeTasks", json!({"workspace": "zero"})).await;
    assert!(answer["error"].is_string(), "no list: {answer}");
    use zerod::devices::{Kind, Level, grants};
    assert!(grants(Kind::Browser, Level::Work, "arrangeTasks") && !grants(Kind::Phone, Level::Work, "arrangeTasks"));
}

/// Slack as a stand-in: who a token is, and one page of channels; a token with "bad" in it is refused as Slack does.
struct Slack;

impl zerod::integrations::Fetcher for Slack {
    fn run(&self, _: Vec<String>, config: Option<String>) -> zerod::inbox::Fut<'_, Result<String, String>> {
        let config = config.unwrap_or_default();
        let answer = if config.contains("bad") {
            json!({"ok": false, "error": "invalid_auth"})
        } else if config.contains("auth.test") {
            json!({"ok": true, "team_id": "T0AB", "team": "Acme", "url": "https://acme.slack.com/", "user_id": "U2"})
        } else {
            json!({"ok": true, "channels": [{"id": "C0D", "name": "docs"}], "response_metadata": {"next_cursor": ""}})
        };
        Box::pin(async move { Ok(answer.to_string()) })
    }
}

/// The direction task's ruling (2026-12-01): "sealed to the machine" is the path a value travels. The standalone's bridge
/// listens on loopback only and checks Host and Origin, so a value typed in its page never leaves this machine: a paired
/// browser types an API key and a Slack token there. Each is kept where its use reads it, in a file only the user
/// reads, and is in no answer, event or error any browser is sent, nor in the sign-ins' own list.
#[cfg(feature = "standalone")]
#[tokio::test]
async fn a_browser_types_a_key_and_a_slack_token_over_the_loopback_bridge() {
    use std::os::unix::fs::PermissionsExt;
    let (port, zerod) = served_with("web-typed", Arc::new(Slack)).await;
    let browser = Browser::new();
    assert_eq!(pair(port, "123456", &browser).await.0, 200);
    let mut typing = proved(port, &browser).await;
    // Another tab, following everything a browser is sent.
    let mut watching = proved(port, &browser).await;
    for op in ["subscribe", "inbox"] {
        assert_eq!(watching.call(op, json!({})).await["ok"], true);
    }
    let key = "sk-ant-api03-TYPED-7f3c";
    let saved = typing.call("saveSignIn", json!({"signin": {"cli": "claude", "kind": "apiKey", "label": "Work key", "value": key}})).await;
    let id = saved["result"]["id"].as_str().unwrap_or_else(|| panic!("{saved}")).to_string();
    let signin = zerod.daemon.signins.get(&id).unwrap();
    assert_eq!(zerod.daemon.signins.environment(&signin).unwrap(), vec![("ANTHROPIC_API_KEY".to_string(), key.to_string())]);
    let token = "xoxp-TYPED-slack-9d1e";
    let connected = typing.call("connectSlack", json!({"token": token})).await;
    assert_eq!(connected["result"]["slack"][0]["team"]["name"], "Acme", "{connected}");

    // A value goes with an API key only, and never over another kind of account (a Claude account's folder goes when
    // its kind changes); Slack refusing a token says so without it.
    let account = serde_json::from_value(json!({"cli": "claude", "kind": "claudeHome", "label": "me@x"})).unwrap();
    let folder = zerod.daemon.signins.save(account).unwrap().id;
    std::fs::create_dir_all(zerod.daemon.home().join("claude-homes").join(&folder)).unwrap();
    let chosen = zerod.daemon.home().parent().unwrap().join("keep-me");
    std::fs::create_dir_all(&chosen).unwrap();
    std::fs::write(chosen.join("file"), "x").unwrap();
    let mut refusals = vec![];
    for signin in [
        json!({"cli": "claude", "kind": "token", "label": "T", "value": key}),
        json!({"cli": "codex", "kind": "apiKey", "label": "C", "value": key}),
        json!({"id": folder, "cli": "claude", "kind": "apiKey", "label": "Mine now", "value": key}),
        // An id of its own choosing: a sign-in's id names its folders, which deleteSignIn removes.
        json!({"id": chosen.display().to_string(), "cli": "claude", "kind": "apiKey", "label": "Path", "value": key}),
        json!({"id": "mcp:server", "cli": "claude", "kind": "apiKey", "label": "Theirs", "value": key}),
    ] {
        let refused = typing.call("saveSignIn", json!({"signin": signin})).await;
        assert_eq!(refused["ok"], false, "{signin}: {refused}");
        refusals.push(refused);
    }
    assert!(zerod.daemon.home().join("claude-homes").join(&folder).exists(), "the account's folder stays");
    assert!(chosen.join("file").exists());
    assert_eq!(zerod.daemon.signins.list().len(), 2, "nothing refused was kept");
    let refused = typing.call("connectSlack", json!({"token": "xoxp-TYPED-bad"})).await;
    assert!(refused["error"].as_str().unwrap_or_default().contains("invalid_auth"), "{refused}");
    refusals.push(refused);

    let listed = typing.call("signIns", json!({})).await;
    let mut sent: Vec<Value> = [saved, connected, listed].into_iter().chain(refusals).collect();
    while let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(500), watching.receive.recv()).await {
        if let zerod::websocket::Message::Text(text) = message {
            sent.push(Value::String(text))
        }
    }
    for message in &sent {
        assert!(!message.to_string().contains("TYPED"), "a typed value was sent to a browser: {message}");
    }
    let values = zerod.daemon.home().join(zerod::signins::VALUES);
    assert!(std::fs::read_to_string(&values).unwrap().contains(key));
    assert_eq!(std::fs::metadata(&values).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(!std::fs::read_to_string(zerod.daemon.home().join("signins.json")).unwrap().contains("TYPED"));
    let slack = zerod.daemon.home().parent().unwrap().join("slack.json");
    assert_eq!(std::fs::metadata(&slack).unwrap().permissions().mode() & 0o777, 0o600);
}

/// Off that bridge a typed value is taken from a browser at Work all the same (the user, 2026-12-04: the hosted
/// console is no different): on a connection bound to the browser some other way (Zero.app's asDevice, as the
/// relay's tunnel binds one). Never from a browser at Watch, nor from another Mac whatever its level.
#[tokio::test]
async fn a_typed_value_is_taken_from_a_browser_at_work_wherever_it_connects() {
    for (address, sealed) in [
        ("127.0.0.1:47300", true),
        ("[::1]:47300", true),
        ("0.0.0.0:47300", false),
        ("[::]:47300", false),
        ("192.168.1.20:47300", false),
        ("[::ffff:127.0.0.1]:47300", false),
    ] {
        assert_eq!(zerod::web::sealed(&address.parse().unwrap()), sealed, "{address}");
    }

    use tokio::io::AsyncBufReadExt;
    let (_, zerod) = served_with("web-typed-off", Arc::new(Slack)).await;
    let key = "web-BOUNDELSEWHERE";
    let browser = zerod::devices::Device {
        key: key.into(),
        name: "Browser".into(),
        kind: zerod::devices::Kind::Browser,
        level: zerod::devices::Level::Work,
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
    zerod.integrations.save_device(browser).unwrap();
    let socket = zerod.daemon.home().parent().unwrap().join("d.sock");
    // Zero.app's connection, binding the browser's key.
    tokio::spawn(zerod::server::serve(zerod::server::Zerod { peers: Arc::new(|_| true), ..zerod.clone() }, socket.clone()));
    let stream = loop {
        match tokio::net::UnixStream::connect(&socket).await {
            Ok(stream) => break stream,
            Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
        }
    };
    let (read, mut write) = stream.into_split();
    let mut lines = tokio::io::BufReader::new(read).lines();
    let mut call = async |request: Value| {
        write.write_all(format!("{request}\n").as_bytes()).await.unwrap();
        loop {
            let line: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            if line["id"] == request["id"] {
                return line;
            }
        }
    };
    assert_eq!(call(json!({"id": 1, "op": "asDevice", "key": key})).await["ok"], true);
    let signin = json!({"cli": "claude", "kind": "apiKey", "label": "K", "value": "sk-ant-api03-OFF"});
    // At Watch: nothing.
    let level = |level| {
        let set = |d: &mut zerod::devices::Device| {
            d.level = level;
            Ok(())
        };
        zerod.integrations.devices.change(key, set, |_| Ok(())).unwrap()
    };
    // At Work, off the loopback bridge: taken, kept, and never said back. (Zero itself, with its app, gives a browser
    // no typed value on any path.)
    level(zerod::devices::Level::Work);
    if !zerod::own::isolated() {
        let refused = call(json!({"id": 3, "op": "saveSignIn", "signin": signin})).await;
        assert_eq!(refused["ok"], false, "{refused}");
        return;
    }
    let saved = call(json!({"id": 3, "op": "saveSignIn", "signin": signin})).await;
    assert_eq!(saved["ok"], true, "{saved}");
    assert!(!saved.to_string().contains("sk-ant-api03-OFF"), "the key is not said back: {saved}");
    let connected = call(json!({"id": 4, "op": "connectSlack", "token": "xoxp-OFF"})).await;
    assert_eq!(connected["ok"], true, "{connected}");
    assert_eq!(zerod.daemon.signins.list().len(), 1);
    assert_ne!(zerod.integrations.slack_state(), json!([]), "Slack connected by a token typed off the bridge");
    // Never from another Mac, at any level: a typed value is a browser's.
    let owner = |d: &mut zerod::devices::Device| Ok((d.kind, d.level) = (zerod::devices::Kind::Mac, zerod::devices::Level::Owner));
    zerod.integrations.devices.change(key, owner, |_| Ok(())).unwrap();
    let again = json!({"cli": "claude", "kind": "apiKey", "label": "From a Mac", "value": "sk-ant-api03-MAC"});
    let refused = call(json!({"id": 5, "op": "saveSignIn", "signin": again})).await;
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(zerod.daemon.signins.list().len(), 1, "nothing saved for a Mac");
}

/// And never to what else reaches the standalone: its zerod socket (where its agents' `zero` goes), nor the asks' socket.
#[tokio::test]
async fn the_users_own_ops_stay_refused_to_the_agents_sockets() {
    use std::path::PathBuf;
    use tokio::io::AsyncBufReadExt;
    let home = temp_dir("web-owner-agents-sockets");
    let socket = home.join("zerod.sock");
    let runtime: zerod::daemon::Runtime = Arc::new(|_, _, _| Err(std::io::Error::other("no runtime here")));
    let daemon = zerod::daemon::Daemon::open(&home.join("zerod"), runtime).unwrap();
    let commands = || Arc::new(zerod::integrations::Commands::default());
    let integrations = zerod::integrations::Integrations::open(&home, commands());
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    tokio::spawn(zerod::server::serve(
        zerod::server::Zerod {
            daemon,
            inbox: inbox.clone(),
            integrations: integrations.clone(),
            following: zerod::following::Following::open(&home, commands(), integrations),
            pads: Arc::new(zerod::pads::Pads::open(&home.join("scratchpads"))),
            later: Arc::new(zerod::later::Later::open(&home.join("later"))),
            loops: Arc::new(zerod::loops::Loops::open(&home.join("loops"))),
            browsers: zerod::browser::Browsers::open(&home),
            desktop: Default::default(),
            places: Default::default(),
            notices: tokio::sync::broadcast::channel(64).0,
            peers: Arc::new(|_| false),
            browser_codes: Default::default(),
            mesh: Default::default(),
            terminals: Default::default(),
            heavy: Default::default(),
        },
        socket.clone(),
    ));
    let cli = home.join("zero.sock");
    tokio::spawn(zerod::cli::serve(inbox, cli.clone()));
    for _ in 0..100 {
        if socket.exists() && cli.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let ask = |path: PathBuf, line: String| async move {
        let (read, mut write) = tokio::net::UnixStream::connect(path).await.unwrap().into_split();
        write.write_all(format!("{line}\n").as_bytes()).await.unwrap();
        tokio::io::BufReader::new(read).lines().next_line().await.unwrap().unwrap_or_default()
    };
    for op in [
        "configure",
        "saveWorkspace",
        "deleteWorkspace",
        "reorderWorkspaces",
        "arrangeTasks",
        "saveMcpServer",
        "connectSlack",
        "saveSignIn",
        "switchAccount",
        "pairBrowser",
        "devices",
        "removeDevice",
        "renameDevice",
        "deviceSsh",
        "accountStatement",
        "accountSecretKey",
        "accountKept",
        "accountKey",
        "renameSignIn",
        "signInAtLimit",
    ] {
        let refused = ask(socket.clone(), json!({"id": 1, "op": op}).to_string()).await;
        assert!(refused.contains("only Zero.app does it"), "{op}: {refused}");
        let refused = ask(cli.clone(), json!({"op": op}).to_string()).await;
        assert!(!refused.contains("\"ok\":true"), "{op} on the asks' socket: {refused}");
    }
}

/// A device restarts the standalone as it was started, never "fresh": that leaves for launchd, which has no standalone, so
/// The standalone would end. The Mac's app still may.
#[test]
fn a_device_restarts_the_standalone_only_as_it_was_started() {
    use zerod::devices::refused_args;
    assert_eq!(refused_args("restart", Some(&json!({}))), None);
    assert_eq!(refused_args("restart", None), None);
    assert_eq!(refused_args("restart", Some(&json!({"fresh": true}))).is_some(), zerod::own::isolated(), "Zero itself as it was");
    assert_eq!(refused_args("list", Some(&json!({"fresh": true}))), None);
}

async fn raw_socket(port: u16) -> TcpStream {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request = format!(
        "GET /ws HTTP/1.1\r\n{}\r\n{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
        host(port),
        origin(port)
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut head = vec![];
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.unwrap());
    }
    assert!(String::from_utf8_lossy(&head).contains(" 101 "));
    stream
}

/// Whether zerod closes the connection within a few seconds (reading what it sends till then).
async fn closes(stream: &mut TcpStream) -> bool {
    let mut sink = vec![];
    tokio::time::timeout(Duration::from_secs(3), stream.read_to_end(&mut sink)).await.is_ok()
}

#[tokio::test]
async fn a_huge_frame_before_the_proof_closes_the_socket() {
    let (port, _, _) = served("web-huge").await;
    let mut stream = raw_socket(port).await;
    // A text frame's header saying 256 MB, masked, and nothing after it.
    let mut header = vec![0x81, 0x80 | 127];
    header.extend((256u64 << 20).to_be_bytes());
    header.extend([1, 2, 3, 4]);
    stream.write_all(&header).await.unwrap();
    assert!(closes(&mut stream).await, "refused at the header, not waiting for 256 MB");
}

#[tokio::test]
async fn fragments_past_the_cap_after_the_proof_close_the_socket() {
    let (port, _, _) = served("web-fragments").await;
    let browser = Browser::new();
    pair(port, "123456", &browser).await;
    let mut stream = raw_socket(port).await;
    let (_, _, challenge) = zerod::websocket::read_frame(&mut stream, 4096).await.unwrap();
    let challenge: Value = serde_json::from_slice(&challenge).unwrap();
    let auth = browser.auth(&page(port), challenge["challenge"].as_str().unwrap()).to_string();
    stream.write_all(&zerod::websocket::frame(1, auth.as_bytes())).await.unwrap();
    let piece = vec![b'x'; 1 << 20];
    let mut closed = false;
    for i in 0..=(zerod::web::MESSAGE_CAP >> 20) {
        // Never final: the first a text frame, the rest continuations.
        let mut frame = zerod::websocket::frame(if i == 0 { 1 } else { 0 }, &piece);
        frame[0] &= 0x7f;
        if stream.write_all(&frame).await.is_err() {
            closed = true;
            break;
        }
    }
    assert!(closed || closes(&mut stream).await, "a message past the cap closes it");
}

/// The isolation, as a standalone build has it.
#[cfg(feature = "standalone")]
pub(crate) mod isolated {
    use super::*;
    use crate::common::{FAKE_TOKEN, stand_ins};
    use std::path::PathBuf;
    use tokio::io::AsyncBufReadExt;

    #[test]
    fn its_folder_is_its_own() {
        assert!(zerod::own::isolated());
        assert!(zerod::own::zero_home().ends_with(".zero"));
    }

    /// Its home is the user's own now (~/.zero/zerod), and still nothing of the retired Zero's is its: its tokens and
    /// mesh keys are files in its home, never the Keychain items; launchd's rules for the app's zerod aren't its.
    #[test]
    fn on_the_users_own_home_it_still_keeps_out_of_the_keychain() {
        let home = zerod::own::zero_home().join("zerod");
        let (tokens, mesh) = zerod::vault::for_home(&home, true);
        assert!(matches!(tokens, zerod::vault::Vault::File(file) if file == home.join("secrets.json")));
        assert!(matches!(mesh, zerod::vault::Vault::File(file) if file == home.join("mesh.json")));
        assert!(!zerod::launchd::is_default_home(&home));
        assert!(zerod::browser::gate_for(true, true).is_some_and(|gate| gate(None).is_err()));
    }

    #[test]
    fn it_never_calls_the_keychain() {
        let refused = zerod::vault::Vault::Keychain(None, zerod::vault::TOKENS).read();
        assert!(refused.is_err(), "{refused:?}");
        assert!(zerod::vault::Vault::Keychain(None, zerod::vault::MESH).write(b"x").is_err());
        assert!(zerod::mcp_servers::keychain_write("Zero sign-ins", "x", Some("y")).is_err());
    }

    #[test]
    fn its_agents_reach_its_own_sockets() {
        let home = temp_dir("served-env");
        zerod::own::set_sockets(&home.join("zero.sock"), &home.join("zerod.sock"));
        let user = std::env::var("HOME").unwrap();
        let login = [("ZERO_SOCKET".to_string(), format!("{user}/.zero/zero.sock")), ("HOME".into(), user.clone())];
        let env = zerod::process::environment(login.into_iter(), "s1");
        let get = |k: &str| env.iter().filter(|(n, _)| n == k).map(|(_, v)| v.clone()).collect::<Vec<_>>();
        assert_eq!(get("ZERO_SOCKET"), [home.join("zero.sock").to_string_lossy()]);
        assert_eq!(get("ZERO_DAEMON"), [home.join("zerod.sock").to_string_lossy()]);
        assert!(env.iter().all(|(_, v)| !v.contains("/.zero/")), "nothing names the user's Zero: {env:?}");
    }

    /// The standalone's Claude agents get its own Zero tools (switch-audit.md 3.2, A1). The plugin `zero@zero` is off: its
    /// MCP server is the user's Zero's. In its place, this binary's `mcp` on this zerod's socket, kept when the user's
    /// servers change mid-session; the plugin's skills come from a folder of the standalone's with no hooks and no server.
    /// In a task and in its terminal alike. Zero's own runs are as before.
    #[test]
    fn its_claude_agents_get_its_own_zero_tools_never_the_plugins() {
        use zerod::model::{Conversation, Provider};
        let home = temp_dir("served-tools");
        let tools = zerod::own::tools_in(&home, std::path::Path::new(env!("CARGO_BIN_EXE_zerod")), &home.join("zerod.sock")).unwrap();
        let server = json!({"command": tools.exe, "args": ["mcp", "--socket", home.join("zerod.sock")]});
        let conversation = Conversation { thread: Some("t".into()), ..Conversation::new("s1", Provider::Claude, "/work/project") };
        let after = |command: &[String], flag: &str| command.iter().position(|a| a == flag).map(|i| command[i + 1].clone());
        let command = zerod::claude::command_with(&conversation, false, None, None, false, Some(&tools));
        let settings: Value = serde_json::from_str(&after(&command, "--settings").unwrap()).unwrap();
        // Dev servers go through Zero (`zero server`): one started by hand is refused before it runs (zero's guard.rs).
        let check = json!({"PreToolUse": [{"matcher": "Bash|Monitor", "hooks": [{"type": "command", "command": "zero server check", "timeout": 10}]}]});
        assert_eq!(settings, json!({"idleCompaction": false, "enabledPlugins": {"zero@zero": false}, "hooks": check}));
        let config: Value = serde_json::from_str(&after(&command, "--mcp-config").unwrap()).unwrap();
        assert_eq!(config["mcpServers"], json!({"zero": server}));
        assert_eq!(after(&command, "--plugin-dir"), Some(tools.plugin.clone()));
        let terminal = zerod::claude::terminal_tools(Some(&tools));
        let config: Value = serde_json::from_str(&after(&terminal, "--mcp-config").unwrap()).unwrap();
        assert_eq!((config["mcpServers"].clone(), after(&terminal, "--plugin-dir")), (json!({"zero": server}), Some(tools.plugin.clone())));
        assert_eq!(zerod::claude::mcp_servers_with(&[], Some(&tools)), json!({"zero": server}), "kept mid-session");
        assert_eq!(serde_json::from_str::<Value>(zerod::claude::settings(Some(&tools))).unwrap(), settings);
        assert!(!command.join(" ").contains("/.zero/") && !command.join(" ").contains("Zero.app"), "{command:?}");

        let plugin = std::path::Path::new(&tools.plugin);
        for skill in ["zero", "merge-risk"] {
            assert!(plugin.join("skills").join(skill).join("SKILL.md").is_file(), "{skill}");
        }
        let manifest: Value = serde_json::from_str(&std::fs::read_to_string(plugin.join(".claude-plugin/plugin.json")).unwrap()).unwrap();
        assert_eq!((&manifest["name"], &manifest["hooks"], &manifest["mcpServers"]), (&json!("zero"), &Value::Null, &Value::Null));
        assert!(!plugin.join(".mcp.json").exists() && !plugin.join("hooks").exists());

        // Its OpenCode agents get the same check as a plugin: a package folder beside it, named in the environment.
        let opencode = std::path::Path::new(&tools.opencode);
        let script = std::fs::read_to_string(opencode.join("index.js")).unwrap();
        assert!(script.contains("\"execute.before\"") && script.contains("\"server\", \"check\""), "{script}");
        let package: Value = serde_json::from_str(&std::fs::read_to_string(opencode.join("package.json")).unwrap()).unwrap();
        assert_eq!((&package["type"], &package["main"]), (&json!("module"), &json!("index.js")));
        let (key, value) = zerod::own::opencode_config(Some(&tools), None).unwrap();
        assert_eq!(
            (key.as_str(), serde_json::from_str::<Value>(&value).unwrap()),
            ("OPENCODE_CONFIG_CONTENT", json!({"plugins": [tools.opencode]}))
        );
        assert_eq!(zerod::own::opencode_config(None, None), None, "Zero's runs as before");
        // A config the user gives there already is kept, the plugin added; one Zero can't read is left as it is.
        let theirs = r#"{"model":"x/y","plugins":["/theirs"]}"#;
        let (_, value) = zerod::own::opencode_config(Some(&tools), Some(theirs)).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&value).unwrap(), json!({"model": "x/y", "plugins": ["/theirs", tools.opencode]}));
        let (_, value) = zerod::own::opencode_config(Some(&tools), Some("{ // theirs\n \"model\": \"x/y\", }")).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&value).unwrap(), json!({"model": "x/y", "plugins": [tools.opencode]}));
        assert_eq!(zerod::own::opencode_config(Some(&tools), Some("[]")), None);
        assert_eq!(zerod::own::opencode_config(Some(&tools), Some(r#"{"plugins":"one"}"#)), None);
        // And its Codex agents, a hook given by -c, which runs once the user trusts it (codex::HOOK).
        assert_eq!(zerod::adapter::codex_hook(Some(&tools)), ["-c", zerod::codex::HOOK]);
        assert!(zerod::adapter::codex_hook(None).is_empty());
        // The hook reaches Codex as one argument, `^`, `$` and quotes intact: the shell takes the args as "$@".
        let mut args = vec!["codex", "app-server"];
        args.extend(zerod::adapter::codex_hook(Some(&tools)));
        let argv = zerod::adapter::codex_in_shell(Some(std::path::Path::new("/x/agent-env.sh")), &args);
        assert!(argv[2].ends_with("exec \"$@\" -c \"shell_environment_policy.set.PATH=$PATH\""), "{argv:?}");
        assert_eq!(argv.last().map(String::as_str), Some(zerod::codex::HOOK));

        let zero = zerod::claude::command_with(&conversation, false, None, None, false, None);
        assert_eq!(after(&zero, "--settings").as_deref(), Some(zerod::claude::NO_IDLE_COMPACTION));
        assert_eq!((after(&zero, "--mcp-config"), after(&zero, "--plugin-dir")), (None, None), "Zero's runs as before");
        assert!(zerod::claude::terminal_tools(None).is_empty());
    }

    /// The built the standalone's own MCP server, as its agents start it (`<the standalone> mcp --socket <its socket>`): a
    /// scratchpad written through it lands in the standalone's home, and serve wrote its agents' plugin folder there.
    #[tokio::test]
    async fn its_own_mcp_server_writes_pads_in_its_home() {
        let home = temp_dir("served-mcp");
        let mut serve = tokio::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
            .args(["serve", "--port", "0", "--fake-agent", "--code-file"])
            .arg(home.join("code"))
            .arg("--home")
            .arg(home.join("zerod"))
            .arg("--socket")
            .arg(home.join("zerod.sock"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        drop(listening(&home.join("zerod.sock")).await);
        assert!(home.join("plugin/skills/zero/SKILL.md").is_file(), "serve wrote its agents' plugin folder");
        let mut mcp = tokio::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
            .arg("mcp")
            .arg("--socket")
            .arg(home.join("zerod.sock"))
            .env("ZERO_SESSION", "a-standalone-task")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut stdin = mcp.stdin.take().unwrap();
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "scratchpad_create", "arguments": {"title": "Its own pad", "content": "# Its own pad"}}});
        stdin.write_all(format!("{call}\n").as_bytes()).await.unwrap();
        let mut lines = tokio::io::BufReader::new(mcp.stdout.take().unwrap()).lines();
        let answer: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert!(answer["result"]["isError"] != true && answer["error"].is_null(), "{answer}");
        let written =
            walk(&home.join("scratchpads")).into_iter().any(|file| std::fs::read_to_string(file).is_ok_and(|t| t.contains("Its own pad")));
        assert!(written, "the pad is in the standalone's home: {answer}");
        drop(stdin);
        serve.kill().await.unwrap();
    }

    fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
        entries.flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
    }

    /// The built the standalone, run as `serve` on a home of its own: it opens nothing in ~/.zero and leaves port 47120.
    #[tokio::test]
    async fn the_running_standalone_keeps_out_of_the_users_zero() {
        let home = temp_dir("served-run");
        let code = home.join("code");
        let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
            .args(["serve", "--port", "0", "--fake-agent", "--code-file"])
            .arg(&code)
            .arg("--home")
            .arg(home.join("zerod"))
            .arg("--socket")
            .arg(home.join("zerod.sock"))
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        for _ in 0..200 {
            if code.exists() && home.join("zerod.sock").exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await
        }
        let code = std::fs::read_to_string(&code).unwrap();
        assert_eq!(code.len(), 6, "its code, for the checks");
        // The port it chose, from what it printed.
        let mut out = tokio::io::BufReader::new(child.stdout.take().unwrap()).lines();
        let mut port = 0;
        while let Ok(Some(line)) = out.next_line().await {
            if let Some(rest) = line.split("http://zero.localhost:").nth(1) {
                port = rest.split_whitespace().next().unwrap().parse().unwrap();
                break;
            }
        }
        // The port, noted in its Zero folder (its zerod home's parent) where the user's Zero reads it, so their
        // browser tools keep off this console.
        assert_eq!(std::fs::read_to_string(zerod::own::web_port_file(&home)).unwrap(), port.to_string());
        // Its own socket answers no one as the user: there's no app.
        let (read, mut write) = listening(&home.join("zerod.sock")).await.into_split();
        write.write_all(b"{\"id\":1,\"op\":\"choose\",\"ask\":\"x\",\"option\":0}\n").await.unwrap();
        let refused = tokio::io::BufReader::new(read).lines().next_line().await.unwrap().unwrap();
        assert!(refused.contains("only Zero.app does it"), "{refused}");
        // The slice, end to end through the real binary: pair, start, the reply, an ask answered.
        let browser = Browser::new();
        let (status, body) = pair(port, &code, &browser).await;
        assert_eq!(status, 200, "{body}");
        let mut socket = proved(port, &browser).await;
        socket.call("subscribe", json!({"lazy": true})).await;
        socket.call("inbox", json!({})).await;
        let started = socket.call("start", json!({"provider": "claude", "prompt": "hello", "workspace": "zero"})).await;
        let session = started["result"]["session"].as_str().expect("a session").to_string();
        let said = |text: &'static str| move |m: &Value| m.to_string().contains(text);
        socket.until(said("Fake reply to: hello")).await;
        socket.call("send", json!({"session": session, "text": "ask me"})).await;
        let ask = socket.until(|m| m["event"] == "ask" && m["ask"]["state"] == "waiting").await;
        socket.call("choose", json!({"ask": ask["ask"]["id"], "option": 0})).await;
        socket.until(said("You chose Yes.")).await;
        let pid = child.id().unwrap().to_string();
        let open = std::process::Command::new(if cfg!(target_os = "macos") { "/usr/sbin/lsof" } else { "lsof" })
            .args(["-n", "-P", "-p", &pid])
            .output()
            .unwrap();
        let open = String::from_utf8_lossy(&open.stdout);
        let user = PathBuf::from(std::env::var("HOME").unwrap());
        assert!(!open.contains(&format!("{}/", user.join(".zero").display())), "{open}");
        assert!(!open.contains(":47120"), "{open}");
        assert!(
            open.lines().filter(|l| l.contains("TCP") && l.contains("LISTEN")).all(|l| l.contains("127.0.0.1:")),
            "localhost only: {open}"
        );
        child.kill().await.unwrap();
    }

    /// Started through a link (an install's ~/.local/bin/zerod), its agents' `zero` is still the one in `bin`
    /// beside its own file, not beside the link: macOS names the program by the path it was started as.
    #[tokio::test]
    async fn through_a_link_its_agents_zero_is_beside_its_own_file() {
        let home = temp_dir("served-link");
        let link = home.join("link").join("zerod");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_zerod"), &link).unwrap();
        let mut child = tokio::process::Command::new(&link)
            .args(["serve", "--port", "0", "--fake-agent", "--code-file"])
            .arg(home.join("code"))
            .arg("--home")
            .arg(home.join("zerod"))
            .arg("--socket")
            .arg(home.join("zerod.sock"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let env = home.join("agent-env.sh");
        for _ in 0..200 {
            if env.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await
        }
        // With no `zero` built there, the one put first refuses, naming that `bin`.
        let script = std::fs::read_to_string(&env).unwrap() + &std::fs::read_to_string(home.join("no-zero/zero")).unwrap_or_default();
        let real = PathBuf::from(env!("CARGO_BIN_EXE_zerod")).canonicalize().unwrap();
        assert!(script.contains(&*real.parent().unwrap().join("bin").to_string_lossy()), "{script}");
        assert!(!script.contains("/link/"), "{script}");
        child.kill().await.unwrap();
    }

    /// A key typed in the page, through the real standalone: kept in signins-secrets.json and in no other file of its
    /// home (logs, transcripts, state), not in what it printed (stdout, stderr: its log as `serve` runs), and in no
    /// frame either browser was sent, a task started as that account included.
    #[tokio::test]
    async fn a_typed_key_is_in_no_log_nor_any_browsers_frame() {
        let home = temp_dir("served-typed-log");
        let (code, printed) = (home.join("code"), home.join("printed.txt"));
        let output = std::fs::File::create(&printed).unwrap();
        let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
            .args(["serve", "--port", "0", "--fake-agent", "--code-file"])
            .arg(&code)
            .arg("--home")
            .arg(home.join("zerod"))
            .arg("--socket")
            .arg(home.join("zerod.sock"))
            .arg("--cli-socket")
            .arg(home.join("zero.sock"))
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut port = 0;
        for _ in 0..400 {
            let said = std::fs::read_to_string(&printed).unwrap_or_default();
            if let Some(rest) = said.split("http://zero.localhost:").nth(1)
                && code.exists()
            {
                port = rest.split_whitespace().next().unwrap().parse().unwrap();
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await
        }
        let browser = Browser::new();
        assert_eq!(pair(port, std::fs::read_to_string(&code).unwrap().trim(), &browser).await.0, 200);
        let (mut typing, mut watching) = (proved(port, &browser).await, proved(port, &browser).await);
        for op in ["subscribe", "inbox"] {
            watching.call(op, json!({})).await;
        }
        let key = "sk-ant-api03-LOGMARKER-51c2";
        let mut sent = vec![];
        let signin = json!({"cli": "claude", "kind": "apiKey", "label": "Typed", "value": key});
        let saved = typing.call("saveSignIn", json!({"signin": signin})).await;
        let id = saved["result"]["id"].as_str().unwrap_or_else(|| panic!("{saved}")).to_string();
        sent.push(saved);
        sent.push(typing.call("saveSignIn", json!({"signin": {"cli": "claude", "kind": "token", "label": "T", "value": key}})).await);
        sent.push(typing.call("signIns", json!({})).await);
        let started = typing.call("start", json!({"provider": "claude", "prompt": "hello", "workspace": "zero", "signin": id})).await;
        assert_eq!(started["ok"], true, "{started}");
        sent.push(watching.until(|m| m.to_string().contains("Fake reply to: hello")).await);
        while let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(500), watching.receive.recv()).await {
            if let zerod::websocket::Message::Text(text) = message {
                sent.push(Value::String(text))
            }
        }
        let _ = tokio::process::Command::new("kill").arg(child.id().unwrap().to_string()).status().await;
        let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
        for message in &sent {
            assert!(!message.to_string().contains("LOGMARKER"), "sent to a browser: {message}");
        }
        let mut kept_in = vec![];
        let mut folders = vec![home.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).unwrap().flatten() {
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    folders.push(path)
                } else if std::fs::read(&path).is_ok_and(|bytes| bytes.windows(9).any(|w| w == b"LOGMARKER")) {
                    kept_in.push(path.file_name().unwrap().to_string_lossy().into_owned())
                }
            }
        }
        assert_eq!(kept_in, [zerod::signins::VALUES], "only the values' file holds it");
        assert!(std::fs::read_to_string(&printed).unwrap().contains("open http://zero.localhost:"), "its output was read");
    }

    /// A call, every message that came before its answer kept in `seen`.
    async fn call_seen(socket: &mut Socket, op: &str, fields: Value, seen: &mut Vec<String>) -> Value {
        socket.next += 1;
        let mut request = json!({"id": socket.next, "op": op});
        request.as_object_mut().unwrap().extend(fields.as_object().cloned().unwrap_or_default());
        socket.say(request);
        loop {
            let message = socket.next().await;
            seen.push(message.to_string());
            if message["id"] == socket.next || message.is_null() {
                return message;
            }
        }
    }

    /// The sign-in `id` as the browser lists it, once it isn't pending (or None after a few seconds).
    /// Sign-in `id` once its plan is known (named by its CLI), or as it is after 5 s.
    async fn named(socket: &mut Socket, id: &str, seen: &mut Vec<String>) -> Value {
        let mut signin = Value::Null;
        for _ in 0..50 {
            let listed = call_seen(socket, "signIns", json!({}), seen).await;
            signin = listed["result"]["signins"].as_array().into_iter().flatten().find(|s| s["id"] == id).cloned().unwrap_or_default();
            if !signin["plan"].is_null() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        signin
    }

    async fn settled(socket: &mut Socket, id: &str, seen: &mut Vec<String>) -> Option<Value> {
        for _ in 0..50 {
            let listed = call_seen(socket, "signIns", json!({}), seen).await;
            let found = listed["result"]["signins"].as_array().into_iter().flatten().find(|s| s["id"] == id).cloned();
            match found {
                Some(signin) if signin["pending"] != true => return Some(signin),
                None if listed["ok"] == true => return None,
                _ => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
        None
    }

    /// The main refusal: a browser makes a Claude token with the CLI's own flow, and the token reaches the sign-ins'
    /// file alone (0600), never a frame the browser is sent.
    #[tokio::test]
    async fn a_browser_makes_a_claude_token_that_never_reaches_it() {
        stand_ins();
        let (port, daemon, _) = served("web-claude-token").await;
        let mut socket = paired(port).await;
        let mut seen = vec![];
        let started = call_seen(&mut socket, "claudeToken", json!({}), &mut seen).await;
        assert_eq!(started["ok"], true, "{started}");
        assert_eq!(started["result"]["page"], "https://claude.example/oauth/authorize?code=true", "its page, plain");
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let typed = call_seen(&mut socket, "signInCode", json!({"signin": {"id": id, "code": "good-code"}}), &mut seen).await;
        assert_eq!(typed["ok"], true, "{typed}");
        let signin = settled(&mut socket, &id, &mut seen).await.expect("signed in");
        assert_eq!(signin["kind"], "token");
        assert!(seen.iter().all(|frame| !frame.contains("FAKEFAKE")), "the token in a frame: {seen:?}");
        let file = daemon.home().join("signins-secrets.json");
        assert!(std::fs::read_to_string(&file).unwrap().contains(FAKE_TOKEN), "kept in the file");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        let kept = daemon.signins.get(&id).unwrap();
        assert_eq!(daemon.signins.environment(&kept).unwrap(), [("CLAUDE_CODE_OAUTH_TOKEN".to_string(), FAKE_TOKEN.to_string())]);
    }

    /// A code goes to a pending sign-in's CLI once, as one line: none for an id that isn't pending, none with a line
    /// break or a control character in it, no second one.
    #[tokio::test]
    async fn a_sign_in_code_goes_once_to_a_pending_sign_in() {
        stand_ins();
        let (port, _, _) = served("web-sign-in-code").await;
        let mut socket = paired(port).await;
        let code = |id: &str, code: &str| json!({"signin": {"id": id, "code": code}});
        assert_eq!(socket.call("signInCode", code("nope", "good-code")).await["ok"], false, "no such sign-in");
        let started = socket.call("claudeToken", json!({})).await;
        let id = started["result"]["id"].as_str().unwrap().to_string();
        for bad in ["good-code\nmore", "good\u{1b}[A", "", &"x".repeat(2049)] {
            assert_eq!(socket.call("signInCode", code(&id, bad)).await["ok"], false, "{bad:?}");
        }
        assert_eq!(socket.call("signInCode", code(&id, "good-code")).await["ok"], true);
        assert_eq!(socket.call("signInCode", code(&id, "good-code")).await["ok"], false, "once");
    }

    /// Codex by device code: the browser is given its page and code, Codex keeps its login in the account's home.
    #[tokio::test]
    async fn a_browser_signs_codex_in_by_device_code() {
        stand_ins();
        let (port, daemon, _) = served("web-codex-device").await;
        let mut socket = paired(port).await;
        let mut seen = vec![];
        let started = call_seen(&mut socket, "codexSignIn", json!({"signin": {"device": true}}), &mut seen).await;
        assert_eq!(started["ok"], true, "{started}");
        assert_eq!(started["result"]["page"], "https://auth.example/codex/device");
        assert_eq!(started["result"]["code"], "WXYZ-12345");
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let signin = settled(&mut socket, &id, &mut seen).await.expect("signed in");
        assert_eq!(signin["kind"], "codexHome");
        // Named by Codex once signed in, as an app-server sign-in is: its email (no name was given) and plan.
        let named = named(&mut socket, &id, &mut seen).await;
        assert_eq!((&named["label"], &named["plan"]), (&json!("device@example.com"), &json!("plus")), "{named}");
        assert!(seen.iter().all(|frame| !frame.contains("FAKEFAKE")), "the login in a frame: {seen:?}");
        assert!(daemon.home().join("codex-homes").join(&id).join("a/auth.json").exists(), "Codex kept it in its Auto home");
    }

    /// A Codex account signed in again (`replaces`, its id): a pending sign-in of its own as any other, in a folder of
    /// its own; once signed in, its login goes into the account's own home and the pending one goes. The account keeps
    /// its id (its tasks, its default, its history hang on it), its name unless one was given, and its plan is read
    /// afresh; `replaced` says which account the pending one became, for the page that started it. One that fails or
    /// is cancelled leaves the account as it was. Never an account that isn't a Codex one, nor one still signing in.
    #[tokio::test]
    async fn a_codex_account_is_signed_in_again_in_place() {
        stand_ins();
        let (port, daemon, _) = served("web-codex-again").await;
        let mut socket = paired(port).await;
        let mut seen = vec![];
        let first = call_seen(&mut socket, "codexSignIn", json!({"signin": {"device": true, "label": "Work"}}), &mut seen).await;
        let old = first["result"]["id"].as_str().unwrap().to_string();
        settled(&mut socket, &old, &mut seen).await.expect("signed in");
        let auth = daemon.home().join("codex-homes").join(&old).join("a/auth.json");
        std::fs::write(&auth, "the old login").unwrap();
        daemon.signins.set_default(zerod::model::Provider::Codex, &old).unwrap();
        daemon.signins.signed_out(&old);
        let mut account = daemon.signins.get(&old).unwrap();
        account.plan = Some("stale".into());
        daemon.signins.save(account).unwrap();

        // Refused for what isn't a Codex account signed in.
        for none in ["no-such", ""] {
            let answer = socket.call("codexSignIn", json!({"signin": {"device": true, "replaces": none}})).await;
            assert_eq!(answer["ok"], false, "{none:?}: {answer}");
        }
        assert_eq!(daemon.signins.list().len(), 1, "no pending sign-in left by a refusal");

        let again = call_seen(&mut socket, "codexSignIn", json!({"signin": {"device": true, "replaces": old}}), &mut seen).await;
        assert_eq!(again["ok"], true, "{again}");
        let pending = again["result"]["id"].as_str().unwrap().to_string();
        assert_ne!(pending, old, "a pending sign-in of its own");
        assert_eq!(again["result"]["code"], "WXYZ-12345");
        assert_eq!(settled(&mut socket, &pending, &mut seen).await, None, "the pending one goes once it is signed in");
        let listed = call_seen(&mut socket, "signIns", json!({}), &mut seen).await;
        assert_eq!(listed["result"]["replaced"][pending.as_str()], old.as_str(), "{listed}");
        assert!(listed["result"]["failed"].get(pending.as_str()).is_none(), "{listed}");
        let rows = listed["result"]["signins"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "one account, the same: {listed}");
        assert_eq!((&rows[0]["id"], &rows[0]["label"]), (&json!(old), &json!("Work")), "its id and its name kept");
        assert_eq!(listed["result"]["defaults"]["codex"], old.as_str(), "still the default");
        let login = std::fs::read_to_string(&auth).unwrap();
        assert!(login != "the old login" && !login.is_empty(), "the new login is in the account's own home");
        assert!(!daemon.home().join("codex-homes").join(&pending).exists(), "the pending one's folder is gone");
        let named = named(&mut socket, &old, &mut seen).await;
        assert_eq!(named["plan"], "plus", "its plan read afresh: {named}");
        let next = daemon.signins.choose(zerod::model::Provider::Codex, zerod::now(), None).map(|s| s.id);
        assert_eq!(next, Some(old.clone()), "signed in again: a task starts as it");
        assert!(seen.iter().all(|frame| !frame.contains("FAKEFAKE")), "the login in a frame: {seen:?}");

        // Cancelled (the page deletes the pending one, as for any sign-in): the account is as it was.
        let third = call_seen(&mut socket, "codexSignIn", json!({"signin": {"replaces": old, "label": "Renamed"}}), &mut seen).await;
        let waiting = third["result"]["id"].as_str().unwrap().to_string();
        assert_eq!(socket.call("deleteSignIn", json!({"signin": waiting})).await["ok"], true);
        let kept = daemon.signins.get(&old).unwrap();
        assert_eq!((kept.label.as_str(), kept.pending), ("Work", false));
        assert_eq!(std::fs::read_to_string(&auth).unwrap(), login, "its login untouched");
        // A sign-in still waiting is no account to sign in again.
        let fourth = call_seen(&mut socket, "codexSignIn", json!({"signin": {"label": "New"}}), &mut seen).await;
        let unfinished = fourth["result"]["id"].as_str().unwrap().to_string();
        let answer = socket.call("codexSignIn", json!({"signin": {"replaces": unfinished}})).await;
        assert_eq!(answer["ok"], false, "{answer}");
    }

    /// Codex's ChatGPT sign-in from a browser on another machine: OpenAI sends it back to localhost:1455, which is this
    /// Mac's and not the browser's, so the user copies that address from the page that didn't load and the browser
    /// gives it to zerod, which hands it to the `codex login` waiting there. Only that: localhost or 127.0.0.1, the port
    /// the waiting sign-in's page names, /auth/callback; never while no sign-in waits.
    #[tokio::test]
    async fn a_browser_elsewhere_signs_codex_in_with_chatgpt() {
        stand_ins();
        let (port, daemon, _) = served("web-codex-chatgpt").await;
        let mut socket = paired(port).await;
        let back = |url: &str| json!({"signin": {"url": url}});
        let early = socket.call("codexSignInCallback", back("http://localhost:1455/auth/callback?code=good-code&state=s")).await;
        assert_eq!(early["ok"], false, "no sign-in waits: {early}");
        let mut seen = vec![];
        let started = call_seen(&mut socket, "codexSignIn", json!({"signin": {"label": "Work"}}), &mut seen).await;
        assert_eq!(started["ok"], true, "{started}");
        let page = started["result"]["page"].as_str().unwrap().to_string();
        let id = started["result"]["id"].as_str().unwrap().to_string();
        let waiting = page.split("127.0.0.1%3A").nth(1).and_then(|rest| rest.split('%').next()).unwrap().to_string();
        let good = format!("http://127.0.0.1:{waiting}/auth/callback?code=good-code&state=s");
        for bad in [
            format!("http://evil.example:{waiting}/auth/callback?code=good-code&state=s"),
            format!("http://localhost:{waiting}/other?code=good-code"),
            format!("https://localhost:{waiting}/auth/callback?code=good-code&state=s"),
            "http://localhost:1/auth/callback?code=good-code&state=s".to_string(),
            format!("http://user@localhost:{waiting}/auth/callback?code=x"),
            format!("http://localhost:{waiting}/auth/callback?code=good-code\r\nHost: x"),
        ] {
            assert_eq!(socket.call("codexSignInCallback", back(&bad)).await["ok"], false, "{bad}");
        }
        let wrong = socket.call("codexSignInCallback", back(&format!("http://127.0.0.1:{waiting}/auth/callback?code=bad&state=s"))).await;
        assert_eq!(wrong["ok"], false, "Codex refused it, and said so: {wrong}");
        let other = json!({"signin": {"id": "nosuch", "url": good}});
        assert_eq!(socket.call("codexSignInCallback", other).await["ok"], false, "named: that sign-in, waiting");
        let given = call_seen(&mut socket, "codexSignInCallback", json!({"signin": {"id": id, "url": good}}), &mut seen).await;
        assert_eq!(given["ok"], true, "{given}");
        let signin = settled(&mut socket, &id, &mut seen).await.expect("signed in");
        assert_eq!(signin["kind"], "codexHome");
        assert!(daemon.home().join("codex-homes").join(&id).join("a/auth.json").exists(), "Codex kept it in its Auto home");
        assert!(seen.iter().all(|frame| !frame.contains("FAKEFAKE")), "the login in a frame: {seen:?}");
        let again = socket.call("codexSignInCallback", back(&good)).await;
        assert_eq!(again["ok"], false, "signed in: no sign-in waits any more: {again}");
    }

    /// A sign-in that fails says why, in the browser's list (`failed`), in zerod's words: never what its CLI showed.
    #[tokio::test]
    async fn a_failed_sign_in_says_why_in_zerods_words() {
        stand_ins();
        let (port, _, _) = served("web-sign-in-failed").await;
        let mut socket = paired(port).await;
        let id = socket.call("claudeToken", json!({})).await["result"]["id"].as_str().unwrap().to_string();
        assert_eq!(socket.call("signInCode", json!({"signin": {"id": id, "code": "wrong-code"}})).await["ok"], true);
        let mut failed = Value::Null;
        for _ in 0..50 {
            failed = socket.call("signIns", json!({})).await["result"]["failed"][&id].clone();
            if !failed.is_null() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(failed["cli"], "claude", "{failed}");
        assert_eq!(failed["reason"], "Claude Code's sign-in ended without a token", "{failed}");
        assert!(failed["at"].is_i64());
        let listed = socket.call("signIns", json!({})).await;
        assert!(listed["result"]["signins"].as_array().unwrap().iter().all(|s| s["id"] != id.as_str()), "gone from the list");
        assert!(!listed.to_string().contains("Invalid code"), "nothing its CLI showed: {listed}");
    }

    /// A pending sign-in removed (the browser's Cancel) stops its CLI at once, and leaves no folder of it.
    #[tokio::test]
    async fn cancelling_a_pending_sign_in_stops_its_cli() {
        stand_ins();
        let (port, daemon, _) = served("web-sign-in-cancel").await;
        let mut socket = paired(port).await;
        let id = socket.call("claudeToken", json!({})).await["result"]["id"].as_str().unwrap().to_string();
        let scratch = daemon.home().join("sign-ins").join(&id);
        let pid = std::fs::read_to_string(scratch.with_extension("pid")).unwrap().trim().to_string();
        let alive = || std::process::Command::new("kill").args(["-0", &pid]).status().unwrap().success();
        assert!(alive(), "its CLI waits for a code");
        assert_eq!(socket.call("deleteSignIn", json!({"signin": id})).await["ok"], true);
        for _ in 0..30 {
            if !alive() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(!alive(), "stopped at once, not after the sign-in's time");
        assert!(!scratch.exists(), "its folder gone");
        let code = socket.call("signInCode", json!({"signin": {"id": id, "code": "good-code"}})).await;
        assert_eq!(code["ok"], false, "nothing waits for a code: {code}");
        let listed = socket.call("signIns", json!({})).await;
        assert!(listed["result"]["failed"][&id].is_null(), "cancelled isn't failed: {listed}");
    }

    /// A Claude token or a Codex device sign-in takes the name the user gives as it starts, so two accounts differ.
    #[tokio::test]
    async fn a_token_or_device_sign_in_takes_its_name_at_start() {
        stand_ins();
        let (port, _, _) = served("web-sign-in-label").await;
        let mut socket = paired(port).await;
        let mut seen = vec![];
        let started = call_seen(&mut socket, "claudeToken", json!({"signin": {"label": "Work Claude"}}), &mut seen).await;
        let id = started["result"]["id"].as_str().unwrap().to_string();
        call_seen(&mut socket, "signInCode", json!({"signin": {"id": id, "code": "good-code"}}), &mut seen).await;
        assert_eq!(settled(&mut socket, &id, &mut seen).await.expect("signed in")["label"], "Work Claude");
        let started = call_seen(&mut socket, "codexSignIn", json!({"signin": {"device": true, "label": "Home Codex"}}), &mut seen).await;
        let id = started["result"]["id"].as_str().unwrap().to_string();
        settled(&mut socket, &id, &mut seen).await.expect("signed in");
        let named = named(&mut socket, &id, &mut seen).await;
        assert_eq!((&named["label"], &named["plan"]), (&json!("Home Codex"), &json!("plus")), "the name given stays: {named}");
    }

    /// A git folder of a test's own, committed once: a.txt, old.txt, lib/b.rs, .gitignore (ignored/). git reads no
    /// global config of the user's (a signing set-up could prompt).
    /// git in a test's repository, with none of the user's settings.
    fn git(dir: &std::path::Path, args: &[&str]) {
        let done = std::process::Command::new("git")
            .args(["-c", "user.email=t@t", "-c", "user.name=T", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .status()
            .unwrap();
        assert!(done.success(), "git {args:?}");
    }

    pub(crate) fn task_repo(name: &str) -> PathBuf {
        let dir = crate::common::temp_dir(name).join("repo");
        std::fs::create_dir_all(dir.join("lib")).unwrap();
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.join("old.txt"), "a file that moves\nwith two lines\n").unwrap();
        std::fs::write(dir.join("lib/b.rs"), "fn b() {}\n").unwrap();
        std::fs::write(dir.join(".gitignore"), "ignored/\n").unwrap();
        for args in [&["init", "-q"][..], &["add", "."], &["commit", "-qm", "start"]] {
            let done = std::process::Command::new("git")
                .args(["-c", "user.email=t@t", "-c", "user.name=T", "-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(&dir)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .status()
                .unwrap();
            assert!(done.success(), "git {args:?}");
        }
        dir
    }

    /// A paired browser reads a task's changes against HEAD and against its last message, a file's diff, its folder
    /// level by level and a file in parts; nothing outside the task's folder.
    #[tokio::test]
    async fn a_browser_reads_a_tasks_changes_folder_and_files() {
        let (port, _, _) = served("web-task-files").await;
        let repo = task_repo("web-task-files");
        // Before the task: an edit, a new file, a move, a binary, something ignored.
        std::fs::write(repo.join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(repo.join("c.txt"), "new\n").unwrap();
        std::fs::rename(repo.join("old.txt"), repo.join("new.txt")).unwrap();
        std::fs::write(repo.join("bin.dat"), [0u8, 1, 2, 0, 3]).unwrap();
        std::fs::create_dir_all(repo.join("ignored")).unwrap();
        std::fs::write(repo.join("ignored/cache"), "x").unwrap();
        let big: String = (0..20_000).map(|n| format!("line {n}\n")).collect();
        std::fs::write(repo.join("big.txt"), &big).unwrap();
        // Over 48 KB each side, with a small change: a patch, not the texts.
        let wide: String = (0..6_000).map(|n| format!("row {n}\n")).collect();
        std::fs::write(repo.join("wide.txt"), &wide).unwrap();
        git(&repo, &["add", "wide.txt"]);
        git(&repo, &["commit", "-qm", "wide"]);
        std::fs::write(repo.join("wide.txt"), wide.replace("row 3000\n", "row 3000 changed\n")).unwrap();
        let mut socket = paired(port).await;
        assert_eq!(socket.call("subscribe", json!({"lazy": true})).await["ok"], true);
        let started = socket.call("start", json!({"provider": "claude", "prompt": "hi", "workspace": "zero", "cwd": repo})).await;
        let session = started["result"]["session"].as_str().unwrap_or_else(|| panic!("{started}")).to_string();
        socket.until(|m| m["session"] == session.as_str() && m["change"]["item"]["kind"]["type"] == "agent").await;
        // The agent's turn: one more file.
        std::fs::write(repo.join("turn.txt"), "made in the turn\n").unwrap();

        let changes = socket.call("taskChanges", json!({"session": session})).await;
        let result = &changes["result"];
        assert_eq!(result["repo"], true, "{changes}");
        let row = |rows: &Value, path: &str| rows.as_array().unwrap().iter().find(|r| r["path"] == path).cloned().unwrap_or_default();
        let files = &result["files"];
        let a = row(files, "a.txt");
        assert_eq!((&a["status"], &a["insertions"], &a["deletions"]), (&json!("modified"), &json!(1), &json!(0)), "{files}");
        assert_eq!(row(files, "c.txt")["status"], "added");
        assert_eq!((&row(files, "new.txt")["status"], &row(files, "new.txt")["from"]), (&json!("renamed"), &json!("old.txt")), "{files}");
        assert_eq!(row(files, "bin.dat")["binary"], true);
        assert!(row(files, "ignored/cache").is_null(), "ignored files aren't changes");
        assert!(result["head"].as_str().is_some_and(|h| h.len() >= 7), "{result}");
        let turn = &result["turn"]["files"];
        assert_eq!(
            turn.as_array().map(|t| t.iter().map(|r| r["path"].clone()).collect::<Vec<_>>()),
            Some(vec![json!("turn.txt")]),
            "{result}"
        );

        // Both sides whole when each is 48 KB at most (Web Files: diffs.com draws them), else a patch, else too large.
        macro_rules! diff {
            ($path:expr, $base:expr) => {
                socket.call("fileDiff", json!({"session": session, "path": $path, "base": $base})).await
            };
        }
        let texts = |d: &Value| (d["result"]["oldText"].clone(), d["result"]["newText"].clone(), d["result"]["patch"].clone());
        let a = diff!("a.txt", "head");
        assert_eq!(texts(&a), (json!("one\n"), json!("one\ntwo\n"), Value::Null), "{a}");
        let added = diff!("c.txt", "head");
        assert_eq!(texts(&added), (json!(""), json!("new\n"), Value::Null), "{added}");
        let turn = diff!("turn.txt", "turn");
        assert_eq!(texts(&turn), (json!(""), json!("made in the turn\n"), Value::Null), "{turn}");
        let moved = diff!("new.txt", "head");
        let both = json!("a file that moves\nwith two lines\n");
        assert_eq!((&moved["result"]["from"], texts(&moved)), (&json!("old.txt"), (both.clone(), both, Value::Null)), "{moved}");
        let wide = diff!("wide.txt", "head");
        assert!(wide["result"]["oldText"].is_null() && wide["result"]["newText"].is_null(), "{}", &wide.to_string()[..200]);
        assert!(wide["result"]["patch"].as_str().is_some_and(|p| p.contains("+row 3000 changed")), "{wide}");
        let large = diff!("big.txt", "head");
        assert_eq!((&large["result"]["tooLarge"], &large["result"]["patch"]), (&json!(true), &Value::Null));
        assert_eq!(diff!("bin.dat", "head")["result"]["binary"], true);

        let top = socket.call("folder", json!({"session": session, "path": ""})).await;
        let names: Vec<_> = top["result"]["entries"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(
            names,
            [".gitignore", "a.txt", "big.txt", "bin.dat", "c.txt", "new.txt", "turn.txt", "wide.txt"].iter().fold(
                vec!["lib".to_string()],
                |mut n, f| {
                    n.push(f.to_string());
                    n
                }
            ),
            "folders first, no .git, nothing ignored: {top}"
        );
        let all = socket.call("folder", json!({"session": session, "path": "", "ignored": true})).await;
        let ignored = all["result"]["entries"].as_array().unwrap().iter().find(|e| e["name"] == "ignored").cloned().unwrap_or_default();
        assert_eq!((&ignored["kind"], &ignored["ignored"]), (&json!("dir"), &json!(true)), "{all}");
        let lib = socket.call("folder", json!({"session": session, "path": "lib"})).await;
        assert_eq!(lib["result"]["entries"][0]["name"], "b.rs", "{lib}");

        let a = socket.call("file", json!({"session": session, "path": "a.txt"})).await;
        assert_eq!((&a["result"]["text"], &a["result"]["size"]), (&json!("one\ntwo\n"), &json!(8)), "{a}");
        let (mut read, mut at) = (String::new(), json!(0));
        while !at.is_null() {
            let part = socket.call("file", json!({"session": session, "path": "big.txt", "at": at})).await;
            let text = part["result"]["text"].as_str().unwrap_or_else(|| panic!("{part}"));
            assert!(text.len() <= 64 * 1024 && (text.ends_with('\n') || part["result"]["more"].is_null()), "whole lines, in parts");
            read.push_str(text);
            at = part["result"]["more"].clone();
        }
        assert_eq!(read, big);
        assert_eq!(socket.call("file", json!({"session": session, "path": "bin.dat"})).await["result"]["binary"], true);

        for path in ["../outside", ".git/config", "/etc/hosts", "lib/../a.txt"] {
            for (op, fields) in
                [("file", json!({"path": path})), ("folder", json!({"path": path})), ("fileDiff", json!({"path": path, "base": "head"}))]
            {
                let mut request = json!({"session": session});
                request.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
                let refused = socket.call(op, request).await;
                assert_eq!(refused["error"], "Not a file a device may read", "{op} {path}: {refused}");
            }
        }
        let refused = socket.call("fileDiff", json!({"session": session, "path": "a.txt", "base": "abc123"})).await;
        assert_eq!(refused["ok"], false, "a base is head or turn, never a commit the device names: {refused}");
    }

    /// A folder that isn't in git says so; its folder and files are still read.
    #[tokio::test]
    async fn a_task_outside_git_has_no_changes_but_its_files() {
        let (port, _, _) = served("web-task-plain").await;
        let plain = crate::common::temp_dir("web-task-plain").join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("notes.md"), "# Notes\n").unwrap();
        let mut socket = paired(port).await;
        let started = socket.call("start", json!({"provider": "claude", "prompt": "hi", "workspace": "zero", "cwd": plain})).await;
        let session = started["result"]["session"].as_str().unwrap().to_string();
        let changes = socket.call("taskChanges", json!({"session": session})).await;
        assert_eq!(changes["result"]["repo"], false, "{changes}");
        let folder = socket.call("folder", json!({"session": session, "path": ""})).await;
        assert_eq!(folder["result"]["entries"][0]["name"], "notes.md", "{folder}");
    }

    /// A task the browser started in a folder of credentials reads none of it: the task's folder is held to the rule.
    #[tokio::test]
    async fn a_task_working_in_a_folder_of_credentials_shows_the_browser_none_of_it() {
        let (port, _, _) = served("web-task-keys").await;
        let keys = crate::common::temp_dir("web-task-keys-folder").join("project/.ssh");
        std::fs::create_dir_all(&keys).unwrap();
        std::fs::write(keys.join("id_ed25519"), "private key").unwrap();
        let mut socket = paired(port).await;
        let started = socket.call("start", json!({"provider": "claude", "prompt": "hi", "workspace": "zero", "cwd": keys})).await;
        let session = started["result"]["session"].as_str().unwrap().to_string();
        for (op, request) in [
            ("file", json!({"session": session, "path": "id_ed25519"})),
            ("folder", json!({"session": session, "path": ""})),
            ("taskChanges", json!({"session": session})),
            ("watchFiles", json!({"session": session})),
        ] {
            let refused = socket.call(op, request).await;
            assert_eq!(refused["error"], "Not a file a device may read", "{op}: {refused}");
        }
    }

    /// The standalone on a relay of this machine's: its id there and its key, once connected.
    pub(crate) async fn on_relay(zerod: &zerod::server::Zerod, relay: &crate::tunnel::Relay) -> (String, [u8; 32]) {
        zerod::tunnel::start_remote(zerod, &relay.url).expect("a relay on this machine");
        for _ in 0..200 {
            let status = zerod::tunnel::op(zerod, "tunnel", json!({})).await.unwrap();
            if status["status"] == "connected" {
                let key = zerod::images::unbase64(status["key"].as_str().unwrap()).unwrap().try_into().unwrap();
                return (status["mac"].as_str().unwrap().to_string(), key);
            }
            tokio::time::sleep(Duration::from_millis(25)).await
        }
        panic!("never connected to the relay")
    }

    /// A browser elsewhere stays linked while the page on this machine pairs (the user at the Mac, giving
    /// an Allow): its quiet link isn't dropped, and a call after is answered on it (report-journey.md, D).
    // Paired in real time, the quiet minutes paused only (as remote.rs's quiet browser: a paused clock ends a slow
    // handshake over the relay's real socket).
    #[tokio::test]
    async fn a_browser_through_the_relay_keeps_its_link_while_the_page_here_pairs() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-relay-stays", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let offered = zerod::tunnel::op(&zerod, "pairCode", json!({"level": "work", "kind": "browser"})).await.unwrap();
        let code = zerod::tunnel::Invite::parse(offered["link"].as_str().unwrap()).unwrap().code;
        let hello = json!({"name": "Elsewhere", "kind": "browser", "code": code});
        let mut elsewhere = crate::tunnel::phone(&relay, &mac, theirs, &zerod::noise::Key::random(), hello).await.unwrap();
        elsewhere.call(json!({"op": "list"})).await.expect("linked");
        let _local = paired(port).await;
        elsewhere.quiet = Duration::from_secs(10 * 60);
        tokio::time::pause();
        let started = tokio::time::Instant::now();
        while let Ok(line) = tokio::time::timeout_at(started + Duration::from_secs(3 * 60), elsewhere.line()).await {
            assert!(line.is_some(), "the Mac closed the link {:?} after the page here paired", started.elapsed());
        }
        tokio::time::resume();
        elsewhere.quiet = Duration::from_secs(5);
        elsewhere.call(json!({"op": "list"})).await.expect("answered after three quiet minutes");
    }

    /// A device is added from the standalone's page, on its own machine or through the relay alike: a browser
    /// elsewhere makes a pair link as the page on the machine does. Every device hears one added or removed: its
    /// name, kind and when, a Mac's too.
    #[tokio::test]
    async fn a_device_is_added_from_the_standalones_page_wherever_it_is_open() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-add-device", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let offered = local.call("pairBrowser", json!({})).await;
        let link = offered["result"]["link"].as_str().unwrap_or_else(|| panic!("{offered}")).to_string();
        assert!(!link.contains("mk=") && !link.contains("mc="), "{link}");
        let code = zerod::tunnel::Invite::parse(&link).unwrap().code;
        let hello = json!({"name": "Elsewhere", "kind": "browser", "code": code});
        let mut elsewhere = crate::tunnel::phone(&relay, &mac, theirs, &zerod::noise::Key::random(), hello).await.unwrap();
        elsewhere.call(json!({"op": "list"})).await.expect("paired with the page's link");
        let added = local.until(|m| m["event"] == "device").await;
        assert_eq!(
            (&added["change"], &added["name"], &added["kind"]),
            (&json!("added"), &json!("Elsewhere"), &json!("browser")),
            "{added}"
        );
        assert!(added["at"].as_i64().is_some_and(|at| (at - zerod::now()).abs() < 60), "{added}");

        // The browser elsewhere makes a link too, and a third browser pairs with it; then it removes that one.
        let again = elsewhere.call(json!({"op": "pairBrowser"})).await.expect("a link, through the relay");
        let code = zerod::tunnel::Invite::parse(again["link"].as_str().unwrap()).unwrap().code;
        let hello = json!({"name": "Third", "kind": "browser", "code": code});
        let mut third = crate::tunnel::phone(&relay, &mac, theirs, &zerod::noise::Key::random(), hello).await.unwrap();
        third.call(json!({"op": "list"})).await.expect("paired with a link made through the relay");
        let devices = elsewhere.call(json!({"op": "devices"})).await.unwrap();
        let named =
            |name: &str| devices.as_array().unwrap().iter().find(|d| d["name"] == name).unwrap()["key"].as_str().unwrap().to_string();
        let mine = named("Elsewhere");
        elsewhere.call(json!({"op": "removeDevice", "key": named("Third")})).await.expect("another device removed through the relay");
        assert!(!zerod.integrations.devices.list().iter().any(|d| d.name == "Third"));
        local.until(|m| m["event"] == "device" && m["change"] == "removed").await;

        // A phone added on the Mac is heard by both.
        let phone = zerod::devices::Device {
            key: "phone-key".into(),
            name: "iPhone".into(),
            kind: zerod::devices::Kind::Phone,
            level: zerod::devices::Level::Work,
            added_at: 1,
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
        // A Mac paired first: every browser at Work hears of it, as `devices` lists it to each.
        let mac = zerod::devices::Device { key: "mac-key".into(), name: "Studio".into(), kind: zerod::devices::Kind::Mac, ..phone.clone() };
        zerod.integrations.save_device(mac).unwrap();
        let heard = local.until(|m| m["event"] == "device").await;
        assert_eq!((&heard["change"], &heard["name"], &heard["kind"]), (&json!("added"), &json!("Studio"), &json!("mac")), "{heard}");
        zerod.integrations.save_device(phone).unwrap();
        let heard = local.until(|m| m["event"] == "device").await;
        assert_eq!((&heard["change"], &heard["name"], &heard["kind"]), (&json!("added"), &json!("iPhone"), &json!("phone")), "{heard}");
        let mut heard = vec![];
        while heard.len() < 2 {
            let line = elsewhere.line().await.expect("the device events over the relay");
            if line["event"] == "device" && line["change"] == "added" && line["name"] != "Third" {
                heard.push(line["kind"].as_str().unwrap_or_default().to_string());
            }
        }
        assert_eq!(heard, ["mac", "phone"], "the Mac and the phone, heard over the relay as on the machine");

        // The page on this machine removes another; the browser elsewhere is let go, and the page hears it.
        assert_eq!(local.call("removeDevice", json!({"key": mine})).await["ok"], true);
        assert_eq!(elsewhere.call(json!({"op": "list"})).await, Err("closed".into()));
        let removed = local.until(|m| m["event"] == "device" && m["change"] == "removed").await;
        assert_eq!((&removed["name"], &removed["kind"]), (&json!("Elsewhere"), &json!("browser")), "{removed}");
    }

    const ACCOUNT_ORIGIN: &str = "https://console.withzero.dev";
    const CHALLENGE: &str = "000000000000000000000000000000000000000000000000000000000000002a";
    const DIGEST: &str = "2a8dbbeddc03b2394ddc2b97601952e89248bdc0fd10a088dd0e1f2c8c780ca3";

    /// A browser paired through the relay with a link the page on this machine made.
    pub(crate) async fn through_relay(
        local: &mut Socket, relay: &crate::tunnel::Relay, mac: &str, theirs: [u8; 32], name: &str,
    ) -> crate::tunnel::Phone {
        let offered = local.call("pairBrowser", json!({})).await;
        let code = zerod::tunnel::Invite::parse(offered["result"]["link"].as_str().unwrap()).unwrap().code;
        let hello = json!({"name": name, "kind": "browser", "code": code});
        crate::tunnel::phone(relay, mac, theirs, &zerod::noise::Key::random(), hello).await.unwrap()
    }

    /// A change of a sign-in method is the website's (DIRECTION.md, "Accounts are Zero cloud's"): this Mac signs none,
    /// on the loopback bridge or through the relay, and asks the user nothing for one.
    #[tokio::test]
    async fn this_mac_signs_no_change_of_a_sign_in_method() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-no-change", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let mut asker = through_relay(&mut local, &relay, &mac, theirs, "Laptop").await;
        let socket = zerod.daemon.home().join("zerod.sock");
        tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
        let change = json!({"origin": ACCOUNT_ORIGIN, "path": "/change-password", "challenge": CHALLENGE, "digest": DIGEST});
        let closed = "signAccountChange isn't open to this device";
        let answer = local.call("signAccountChange", change.clone()).await;
        assert!(answer["error"].as_str().unwrap_or_default().starts_with(closed), "on the loopback bridge: {answer}");
        let mut asked = change.clone();
        asked["op"] = json!("signAccountChange");
        let answer = asker.call(asked.clone()).await;
        assert!(answer.as_ref().is_err_and(|e| e.starts_with(closed)), "through the relay: {answer:?}");
        for _ in 0..200 {
            if socket.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        let answer = crate::tunnel::call(&socket, asked).await;
        assert!(answer.as_ref().is_err_and(|e| e.contains("Unknown op")), "the standalone's socket: {answer:?}");
        let asks = zerod.inbox.asks();
        assert!(!asks.iter().any(|a| a.title == "Your Zero account"), "nothing asked, nothing noted");
    }

    /// The wall (accounts-plan.md 0.11): an account's listing alone admits no device. A stranger who knows all the
    /// account server keeps of this Mac (its statement: signing and noise keys, relay, Mac id, the account's e-mail)
    /// and the Secret Key's public half and endorsement, with no pair code, no Secret Key proof and no approval, is
    /// closed at the relay connection, and nothing is added.
    #[tokio::test]
    async fn an_accounts_listing_alone_admits_no_device() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-wall", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let statement = json!({"origin": ACCOUNT_ORIGIN, "email": "user@example.com", "challenge": CHALLENGE});
        let listed = local.call("accountStatement", statement).await["result"].clone();
        let network = zerod::account::signing(&zerod).unwrap().verifying_key().to_bytes();
        let admit_key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let admit = zerod::images::base64(admit_key.verifying_key().as_bytes());
        let endorsed = zerod::mesh::sign(&admit_key, zerod::mesh::Context::SecretKey, &network, &zerod::account::fields(&[&admit]));
        let endorsement = zerod::images::base64(&endorsed);
        let key = json!({"admit": admit, "endorsement": endorsement, "email": "user@example.com"});
        assert_eq!(local.call("accountSecretKey", key).await["ok"], true);
        let before = zerod.integrations.devices.list().len();

        let mut knows = listed.clone();
        knows.as_object_mut().unwrap().extend(
            json!({"name": "Stranger", "kind": "browser", "email": "user@example.com", "admit": admit, "endorsement": endorsement})
                .as_object()
                .cloned()
                .unwrap(),
        );
        assert_eq!(knows["mac"], mac.as_str(), "the listing names this Mac: {knows}");
        for hello in [knows.clone(), json!({"name": "Stranger", "kind": "browser"})] {
            let mut stranger = crate::tunnel::phone(&relay, &mac, theirs, &zerod::noise::Key::random(), hello.clone()).await.unwrap();
            for op in ["list", "devices", "pairBrowser", "accountStatement"] {
                assert_eq!(stranger.call(json!({"op": op})).await, Err("closed".into()), "{op} with {hello}");
            }
        }
        // Nor by joining with what it knows: a proof made without the Secret Key is closed, and an ask no member
        // answered admits nothing.
        let key = zerod::noise::Key::random();
        let guessed = ed25519_dalek::SigningKey::from_bytes(&[9; 32]);
        let (mut joining, _) = join(&relay, &mac, theirs, network, &key, KEY_WAY, |hash| proof(&guessed, network, hash, &key, "Stranger"))
            .await
            .expect("message 2 is the Mac's");
        assert!(joining.line().await.is_none(), "closed, nothing said");
        let (mut asking, _) = join(&relay, &mac, theirs, network, &zerod::noise::Key::random(), ASK_WAY, |_| json!({"name": "Stranger"}))
            .await
            .expect("message 2 is the Mac's");
        joined_ask(&zerod).await;
        assert!(!asking.closes(Duration::from_millis(300)).await, "it waits for a member");
        assert_eq!(zerod.integrations.devices.list().len(), before, "nothing added");
    }

    const KEY_WAY: &str = "zero join key v1";
    const ASK_WAY: &str = "zero join ask v1";

    /// A browser joining (PROTOCOL.md "Joining by the Secret Key or a member's approval"), through the relay to `mac`:
    /// message 1 says `way`, message 2 is checked as the page checks it against the account's list (`theirs`,
    /// `network`), message 3 is what `third` makes of the handshake hash after message 2. The link, and the hash once
    /// the handshake is done (3b's code). None: closed before message 2.
    async fn join(
        relay: &crate::tunnel::Relay, mac: &str, theirs: [u8; 32], network: [u8; 32], key: &zerod::noise::Key, way: &str,
        third: impl FnOnce([u8; 32]) -> Value,
    ) -> Option<(crate::tunnel::Phone, [u8; 32])> {
        let (send, mut frames) = crate::tunnel::relay_conn(relay, mac).await?;
        let mut handshake = zerod::noise::Handshake::new(true, key.clone());
        let first = handshake.write(way.as_bytes()).unwrap();
        let ephemeral = zerod::images::base64(&first[..32]);
        send.send(first).ok()?;
        let second = tokio::time::timeout(Duration::from_secs(5), frames.recv()).await.ok()??;
        let record: Value = serde_json::from_slice(&handshake.read(&second).unwrap()).expect("message 2 says the Mac's record");
        assert_eq!(handshake.remote(), Some(theirs), "the listed Noise key");
        assert_eq!(record["network"], zerod::images::base64(&network), "the listed signing key");
        let machine: [u8; 64] = zerod::images::unbase64(record["machine"].as_str().unwrap()).unwrap().try_into().unwrap();
        let body = zerod::account::fields(&[&zerod::images::base64(&theirs), &ephemeral]);
        assert!(zerod::mesh::verify(&network, zerod::mesh::Context::JoinMachine, &network, &body, &machine), "the Mac's record checks");
        let payload = third(handshake.hash());
        send.send(handshake.write(payload.to_string().as_bytes()).unwrap()).ok()?;
        let hash = handshake.hash();
        Some((crate::tunnel::Phone::new(send, frames, handshake.split().unwrap()), hash))
    }

    /// Message 3 for 3a: `name` and P, the admit key's signature over the handshake hash after message 2, the
    /// browser's Noise key and `name`.
    fn proof(admit: &ed25519_dalek::SigningKey, network: [u8; 32], hash: [u8; 32], key: &zerod::noise::Key, name: &str) -> Value {
        let body =
            zerod::account::fields(&[&zerod::images::base64(&zerod::join::proof_input(hash)), &zerod::images::base64(&key.public()), name]);
        let signed = zerod::mesh::sign(admit, zerod::mesh::Context::SecretKeyJoin, &network, &body);
        json!({"name": name, "proof": zerod::images::base64(&signed)})
    }

    /// The Secret Key's admit key and its endorsement, kept on this Mac from its page.
    async fn keep_secret_key(local: &mut Socket, network: [u8; 32], admit: &ed25519_dalek::SigningKey) {
        let public = zerod::images::base64(admit.verifying_key().as_bytes());
        let endorsed = zerod::mesh::sign(admit, zerod::mesh::Context::SecretKey, &network, &zerod::account::fields(&[&public]));
        let key = json!({"admit": public, "endorsement": zerod::images::base64(&endorsed), "email": "user@example.com"});
        assert_eq!(local.call("accountSecretKey", key).await["ok"], true);
    }

    /// accountKey (the review, 2026-12-05): the kept Secret Key goes only to the page on this machine or a browser
    /// joined with that key; never to one paired by a code through the relay, nor one joined by approval (it would rejoin
    /// by the key after a removal, or as one that gives Allows). Each read is logged and said in the inbox, naming the
    /// device. Removing a device that could know the key says to set a new one: in its answer and in the inbox.
    #[tokio::test]
    async fn the_secret_key_is_read_only_here_or_by_who_joined_with_it() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-account-key-read", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let network = zerod::account::signing(&zerod).unwrap().verifying_key().to_bytes();
        let symbols = "23456ABCDEFGHJKLMNPQRSTVWX";
        let admit_of = |symbols: &str| {
            let mut seed = [0u8; 32];
            hkdf::Hkdf::<sha2::Sha256>::new(Some(b"zero secret key v1"), symbols.as_bytes()).expand(b"admit", &mut seed).unwrap();
            ed25519_dalek::SigningKey::from_bytes(&seed)
        };
        let pair_of = |symbols: &str| {
            let admit = admit_of(symbols);
            let public = zerod::images::base64(admit.verifying_key().as_bytes());
            let endorsed = zerod::mesh::sign(&admit, zerod::mesh::Context::SecretKey, &network, &zerod::account::fields(&[&public]));
            json!({"admit": public, "endorsement": zerod::images::base64(&endorsed), "email": "user@example.com", "secretKey": symbols})
        };
        let admit = admit_of(symbols);
        assert_eq!(local.call("accountSecretKey", pair_of(symbols)).await["ok"], true);
        let notes = |zerod: &zerod::server::Zerod| {
            zerod.inbox.asks().into_iter().filter(|a| a.kind == zerod::ask::AskKind::Note).map(|a| a.body).collect::<Vec<_>>()
        };
        let read = json!({"op": "accountKey"});

        // Paired by a code, through the relay: read as by any paired browser (one level: the user, 2026-12-05), and
        // said in the inbox by its name.
        let mut by_code = through_relay(&mut local, &relay, &mac, theirs, "Laptop").await;
        assert_eq!(by_code.call(read.clone()).await.unwrap()["secretKey"], symbols);
        assert!(notes(&zerod).iter().any(|n| n.starts_with("Laptop read this Mac's Secret Key")), "{:?}", notes(&zerod));

        // Joined by a member's approval: the same.
        let asker = zerod::noise::Key::random();
        let (mut by_ask, hash) = join(&relay, &mac, theirs, network, &asker, ASK_WAY, |_| json!({"name": "Tablet"})).await.unwrap();
        let ask = joined_ask(&zerod).await;
        let code = zerod::join::code(hash).unwrap();
        assert_eq!(local.call("answerAsk", json!({"ask": ask.id, "option": 0, "text": code})).await["ok"], true);
        assert!(by_ask.line().await.expect("joined")["joined"].is_object());
        assert_eq!(by_ask.call(read.clone()).await.unwrap()["secretKey"], symbols);
        assert!(notes(&zerod).iter().any(|n| n.starts_with("Tablet read this Mac's Secret Key")), "{:?}", notes(&zerod));

        // Joined with the key: answered, and said in the inbox by its name.
        let key = zerod::noise::Key::random();
        let (mut by_key, _) =
            join(&relay, &mac, theirs, network, &key, KEY_WAY, |hash| proof(&admit, network, hash, &key, "Phone")).await.unwrap();
        assert!(by_key.line().await.expect("joined")["joined"].is_object());
        assert_eq!(by_key.call(read.clone()).await.unwrap()["secretKey"], symbols);
        assert!(notes(&zerod).iter().any(|n| n.starts_with("Phone read this Mac's Secret Key")), "{:?}", notes(&zerod));
        // The page on this machine: answered too.
        assert_eq!(local.call("accountKey", json!({})).await["result"]["secretKey"], symbols);

        // Removing one that could know the key (joined with it, or read it): its answer and the inbox say to set a
        // new one.
        let removed = local.call("removeDevice", json!({"key": zerod::images::base64(&key.public())})).await;
        assert_eq!(removed["result"]["knewKey"], true, "{removed}");
        assert!(
            notes(&zerod).iter().any(|n| n.starts_with("Phone (Zero's page) was removed") && n.contains("set a new Secret Key")),
            "{:?}",
            notes(&zerod)
        );
        let device = zerod.integrations.devices.list().into_iter().find(|d| d.name == "Laptop").unwrap();
        let removed = local.call("removeDevice", json!({"key": device.key})).await;
        assert_eq!(removed["result"]["knewKey"], true, "it read the key above: {removed}");
        assert!(notes(&zerod).iter().any(|n| n.starts_with("Laptop (Zero's page) was removed")), "{:?}", notes(&zerod));

        // D: the page reads again: said once for it, the rest logged.
        let reads = |zerod: &zerod::server::Zerod| notes(zerod).iter().filter(|n| n.contains("read this Mac's Secret Key")).count();
        let before = reads(&zerod);
        assert_eq!(local.call("accountKey", json!({})).await["result"]["secretKey"], symbols);
        assert_eq!(reads(&zerod), before, "a device that read it already: no second notice");

        // A: what a device knew is never unlearnt when it is saved again (a rejoin under the same key, a rename).
        let page = zerod.integrations.devices.list().into_iter().find(|d| d.read_key && !d.by_key).expect("the page read it");
        zerod.integrations.save_device(zerod::devices::Device { read_key: false, ..page.clone() }).unwrap();
        assert!(zerod.integrations.devices.list().iter().any(|d| d.key == page.key && d.read_key), "read_key kept");
        let second = zerod::noise::Key::random();
        let (mut second_link, _) =
            join(&relay, &mac, theirs, network, &second, KEY_WAY, |hash| proof(&admit, network, hash, &second, "Second")).await.unwrap();
        assert!(second_link.line().await.expect("joined")["joined"].is_object());
        let second_key = zerod::images::base64(&second.public());
        let joined = zerod.integrations.devices.list().into_iter().find(|d| d.key == second_key).expect("joined by the key");
        assert!(joined.by_key);
        zerod.integrations.save_device(zerod::devices::Device { by_key: false, ..joined }).unwrap();
        let saved = zerod.integrations.devices.list().into_iter().find(|d| d.key == second_key).unwrap();
        assert!(!saved.by_key && saved.read_key, "joined with the key, saved without: it knew it");

        // B: a new pair kept from the page: every other device's marks go (they know only the old key), the setter's
        // say it knows the new one. One that joined with the old key reads nothing more and gives no Allow.
        let third = zerod::noise::Key::random();
        let (mut third_link, _) =
            join(&relay, &mac, theirs, network, &third, KEY_WAY, |hash| proof(&admit, network, hash, &third, "Third")).await.unwrap();
        assert!(third_link.line().await.expect("joined")["joined"].is_object());
        assert_eq!(local.call("accountSecretKey", pair_of("3456ABCDEFGHJKLMNPQRSTVWX2")).await["ok"], true);
        let third_key = zerod::images::base64(&third.public());
        for device in zerod.integrations.devices.list().into_iter().filter(|d| d.kind == zerod::devices::Kind::Browser) {
            if device.key == page.key {
                assert!(device.read_key, "the setter knows the new key");
            } else {
                assert!(!device.by_key && !device.read_key, "{} keeps a mark of the old key", device.name);
            }
        }

        // A device that sends the key itself for the pair kept (one it didn't set: the page did) knows that key, as
        // one that read it: marked, so its removal says to set a new one.
        let knows = |key: &str| zerod.integrations.devices.list().into_iter().find(|d| d.key == key).unwrap().read_key;
        assert!(!knows(&third_key), "not yet: it joined with the old key");
        let mut same = pair_of("3456ABCDEFGHJKLMNPQRSTVWX2");
        same["op"] = json!("accountSecretKey");
        assert_eq!(third_link.call(same).await, Ok(Value::Null), "the pair kept already, with its key");
        assert!(knows(&third_key), "it sent the key itself");
    }

    /// The join ask open in the inbox.
    async fn joined_ask(zerod: &zerod::server::Zerod) -> zerod::ask::Ask {
        for _ in 0..400 {
            let open = zerod
                .inbox
                .open_asks()
                .into_iter()
                .find(|a| a.title == "A browser asks to join" && a.state == zerod::ask::AskState::Waiting);
            if let Some(ask) = open {
                return ask;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        panic!("no join ask")
    }

    /// A join straight to the direct path's port (anyone on the Wi-Fi or the tailnet): never the join's (no record in
    /// message 2, no ask); through the relay the same join asks.
    #[tokio::test]
    async fn a_join_straight_here_raises_no_ask() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-join-direct", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let _local = paired(port).await;
        let network = zerod::account::signing(&zerod).unwrap().verifying_key().to_bytes();
        for way in [ASK_WAY, KEY_WAY] {
            let mut stream = crate::tunnel::connect_from(&zerod, "10.9.2.1");
            let mut handshake = zerod::noise::Handshake::new(true, zerod::noise::Key::random());
            let first = handshake.write(way.as_bytes()).unwrap();
            let mut framed = (first.len() as u16).to_be_bytes().to_vec();
            framed.extend(first);
            stream.write_all(&framed).await.unwrap();
            let mut length = [0; 2];
            stream.read_exact(&mut length).await.expect("the plain handshake's message 2");
            let mut second = vec![0; u16::from_be_bytes(length) as usize];
            stream.read_exact(&mut second).await.unwrap();
            assert_eq!(handshake.read(&second).unwrap(), Vec::<u8>::new(), "{way}: no record of the network's");
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!zerod.inbox.open_asks().iter().any(|a| a.title == "A browser asks to join"), "no ask from straight here");
        let _asking =
            join(&relay, &mac, theirs, network, &zerod::noise::Key::random(), ASK_WAY, |_| json!({"name": "Laptop"})).await.unwrap();
        joined_ask(&zerod).await;
    }

    /// 3a: a browser joins by the Secret Key, and by nothing less. With no Secret Key kept the Mac closes after
    /// message 1; a proof by another key, for another name or browser key, or replayed from another handshake is
    /// closed with nothing said and nothing added. The proof joins it at Work, with E, a notice and the device event,
    /// and it links again as a paired browser. Failed proofs count in the hour's 10: then even the right one is closed.
    #[tokio::test]
    async fn a_browser_joins_by_the_secret_key_and_by_nothing_less() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-join-key", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let network = zerod::account::signing(&zerod).unwrap().verifying_key().to_bytes();
        let admit = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let before = zerod.integrations.devices.list().len();
        let key = zerod::noise::Key::random();

        let unkept =
            join(&relay, &mac, theirs, network, &key, KEY_WAY, Box::new(|hash| proof(&admit, network, hash, &key, "Laptop"))).await;
        assert!(unkept.is_none(), "no Secret Key kept: closed after message 1");
        keep_secret_key(&mut local, network, &admit).await;

        let other = ed25519_dalek::SigningKey::from_bytes(&[8; 32]);
        let other_key = zerod::noise::Key::random();
        let made = std::sync::Arc::new(std::sync::Mutex::new(None));
        let (making, admitting, keyed) = (made.clone(), &admit, &key);
        let refused: [Box<dyn FnOnce([u8; 32]) -> Value + Send + '_>; 4] = [
            Box::new(|hash| proof(&other, network, hash, &key, "Laptop")),
            Box::new(|hash| proof(&admit, network, hash, &other_key, "Laptop")),
            Box::new(|hash| json!({"name": "Laptop", "proof": proof(&admit, network, hash, &key, "Other")["proof"]})),
            Box::new(move |hash| {
                *making.lock().unwrap() = Some(proof(admitting, network, hash, keyed, "Laptop"));
                json!({"name": "Laptop"})
            }),
        ];
        for third in refused {
            let (mut link, _) = join(&relay, &mac, theirs, network, &key, KEY_WAY, third).await.expect("message 2 is the Mac's");
            assert!(link.line().await.is_none(), "closed, nothing said");
        }
        let replayed = made.lock().unwrap().take().unwrap();
        let (mut link, _) =
            join(&relay, &mac, theirs, network, &key, KEY_WAY, Box::new(move |_| replayed)).await.expect("message 2 is the Mac's");
        assert!(link.line().await.is_none(), "a proof from another handshake is closed");
        assert_eq!(zerod.integrations.devices.list().len(), before, "nothing added");

        let (mut link, _) =
            join(&relay, &mac, theirs, network, &key, KEY_WAY, Box::new(|hash| proof(&admit, network, hash, &key, "Laptop")))
                .await
                .unwrap();
        let joined = link.line().await.expect("joined");
        assert_eq!(joined["joined"]["level"], "work", "{joined}");
        let endorsement: [u8; 64] = zerod::images::unbase64(joined["joined"]["endorsement"].as_str().unwrap()).unwrap().try_into().unwrap();
        let public = admit.verifying_key().to_bytes();
        let body = zerod::account::fields(&[&zerod::images::base64(&public)]);
        assert!(zerod::mesh::verify(&public, zerod::mesh::Context::SecretKey, &network, &body, &endorsement), "E checks");
        link.call(json!({"op": "list"})).await.expect("served as a paired browser");
        let device = zerod.integrations.devices.list().into_iter().find(|d| d.key == zerod::images::base64(&key.public())).unwrap();
        assert_eq!(
            (device.kind, device.level, device.name.as_str()),
            (zerod::devices::Kind::Browser, zerod::devices::Level::Work, "Laptop")
        );
        let added = local.until(|m| m["event"] == "device" && m["change"] == "added").await;
        assert_eq!(added["name"], "Laptop", "{added}");
        let notice = zerod.inbox.asks().into_iter().find(|a| a.title == zerod::join::JOINED).expect("a notice");
        assert!(notice.body.contains("Laptop joined this Mac at Work, by the Secret Key"), "{}", notice.body);
        assert!(notice.security, "a device added: its word stays until it is dismissed");
        drop(link);
        let hello = json!({"name": "Laptop", "kind": "browser"});
        let mut again = crate::tunnel::phone(&relay, &mac, theirs, &key, hello).await.unwrap();
        again.call(json!({"op": "list"})).await.expect("links again as a paired browser, no code");

        // Five failed so far; five more, then the right proof is closed after message 1 for the rest of the hour.
        for _ in 0..5 {
            let (mut link, _) =
                join(&relay, &mac, theirs, network, &key, KEY_WAY, Box::new(|hash| proof(&other, network, hash, &key, "Laptop")))
                    .await
                    .unwrap();
            assert!(link.line().await.is_none());
        }
        let fresh = zerod::noise::Key::random();
        let capped =
            join(&relay, &mac, theirs, network, &fresh, KEY_WAY, Box::new(|hash| proof(&admit, network, hash, &fresh, "Late"))).await;
        assert!(capped.is_none(), "the hour's 10 used");
    }

    /// A browser that joined just before zerod stopped (a reboot) isn't swept as zerod starts again: its 10 minutes to
    /// link again count from the start, not from the join, however long zerod was down.
    #[tokio::test]
    async fn a_joined_browser_kept_over_a_stop_has_its_ten_minutes_from_the_start() {
        let home = temp_dir("web-join-reboot");
        let browser = zerod::devices::Device {
            key: "am9pbmVk".into(),
            name: "Laptop".into(),
            kind: zerod::devices::Kind::Browser,
            level: zerod::devices::Level::Work,
            added_at: 1,
            relay: None,
            mac: None,
            push: None,
            addresses: vec![],
            trusted: false,
            theirs: None,
            by_key: true,
            read_key: false,
            terminal: None,
            ssh: None,
            note: None,
        };
        zerod::integrations::Integrations::open(&home, Arc::new(zerod::integrations::Commands::default())).save_device(browser).unwrap();
        // Joined an hour ago, and zerod stopped before it linked again.
        std::fs::write(home.join("joined-waiting.json"), json!({"am9pbmVk": zerod::now() - 3600}).to_string()).unwrap();
        let zerod = crate::tunnel::zerod_in(&home);
        let known = || zerod.integrations.devices.list().iter().any(|d| d.key == "am9pbmVk");
        zerod::join::sweep(&zerod, zerod::now());
        assert!(known(), "kept as zerod starts");
        zerod::join::sweep(&zerod, zerod::now() + 9 * 60);
        assert!(known(), "kept within 10 minutes of the start");
        zerod::join::sweep(&zerod, zerod::now() + 11 * 60);
        assert!(!known(), "never back 10 minutes after the start: dropped");
    }

    /// A joined browser comes back, or goes. Its page, unable to keep the pairing, removes its own device on the join's
    /// own session. One that links again (its page connects at once after the navigation) is kept; one never seen
    /// again after joining is dropped 10 minutes on (`join::sweep`), with a note. Before then it stays.
    #[tokio::test]
    async fn a_joined_browser_never_seen_again_is_dropped() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-join-back", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let network = zerod::account::signing(&zerod).unwrap().verifying_key().to_bytes();
        let admit = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        keep_secret_key(&mut local, network, &admit).await;
        let joins = |name: &'static str| {
            let (relay, mac, admit) = (&relay, mac.clone(), admit.clone());
            async move {
                let key = zerod::noise::Key::random();
                let keyed = key.clone();
                let (mut link, _) =
                    join(relay, &mac, theirs, network, &key, KEY_WAY, move |hash| proof(&admit, network, hash, &keyed, name))
                        .await
                        .unwrap();
                assert!(link.line().await.is_some_and(|l| l["joined"].is_object()), "{name} joined");
                (link, key)
            }
        };
        let known = |key: &zerod::noise::Key| {
            let key = zerod::images::base64(&key.public());
            zerod.integrations.devices.list().into_iter().any(|d| d.key == key)
        };
        let hello = json!({"name": "Laptop", "kind": "browser"});

        // Its page couldn't keep the pairing: it removes its own device on the join's session. Removed, the link
        // closes at once (a device gone is sent nothing more): the page takes the close as done.
        let (mut link, key) = joins("Gone").await;
        let removed = link.call(json!({"op": "removeDevice", "key": zerod::images::base64(&key.public())})).await;
        assert!(removed.as_ref().is_ok_and(Value::is_null) || removed.as_ref().is_err_and(|e| e == "closed"), "{removed:?}");
        assert!(!known(&key), "removed");
        if let Some(mut again) = crate::tunnel::phone(&relay, &mac, theirs, &key, hello.clone()).await {
            assert_eq!(again.call(json!({"op": "list"})).await, Err("closed".into()), "its key links no more");
        }

        // Back at once after the navigation: kept. Never back: dropped, and only after 10 minutes.
        let (link, back) = joins("Back").await;
        drop(link);
        let mut again = crate::tunnel::phone(&relay, &mac, theirs, &back, hello.clone()).await.expect("links again");
        again.call(json!({"op": "list"})).await.expect("served");
        // Lost keeps its join session open: that session isn't a link again.
        let (mut lost_link, lost) = joins("Lost").await;
        let waiting = || std::fs::read_to_string(zerod.daemon.home().join("joined-waiting.json")).unwrap();
        let lost_key = zerod::images::base64(&lost.public());
        assert!(waiting().contains(&lost_key) && !waiting().contains(&zerod::images::base64(&back.public())), "{}", waiting());
        zerod::join::sweep(&zerod, zerod::now() + 9 * 60);
        assert!(known(&lost) && known(&back), "not yet");
        zerod::join::sweep(&zerod, zerod::now() + 11 * 60);
        assert!(!known(&lost), "never seen again: dropped");
        assert!(lost_link.closes(Duration::from_secs(5)).await, "its live link closes");
        assert!(!waiting().contains(&lost_key), "{}", waiting());
        assert!(known(&back), "it came back: kept");
        zerod::join::sweep(&zerod, zerod::now() + 20 * 60);
        let notes: Vec<_> = zerod.inbox.asks().into_iter().filter(|a| a.body.contains("Lost never came back")).collect();
        assert_eq!(notes.len(), 1, "one note");
        assert!(notes[0].body.contains("removed it"), "{}", notes[0].body);

        // Over a restart: a zerod opened afresh on the same home still drops one that joined before it.
        let (link, kept) = joins("Restarted").await;
        drop(link);
        let home = zerod.daemon.home().parent().unwrap().to_path_buf();
        let restarted = zerod::server::Zerod {
            integrations: zerod::integrations::Integrations::open(&home, Arc::new(zerod::integrations::Commands::default())),
            ..zerod.clone()
        };
        let kept = zerod::images::base64(&kept.public());
        let on = |z: &zerod::server::Zerod| z.integrations.devices.list().into_iter().any(|d| d.key == kept);
        assert!(on(&restarted), "the device kept");
        zerod::join::sweep(&restarted, zerod::now() + 9 * 60);
        assert!(on(&restarted), "not yet");
        zerod::join::sweep(&restarted, zerod::now() + 11 * 60);
        assert!(!on(&restarted), "dropped after the restart");
    }

    /// 3b: a browser joins by a member's approval, typed as the code its page shows. The ask shows no code, and
    /// Admit without the code or with another is refused with the ask left open; a paired browser through the relay
    /// answers it too. One request is open at a time, a browser that leaves withdraws its own, and the 11th in an hour
    /// is closed after message 1.
    #[tokio::test]
    async fn a_browser_joins_by_a_members_approval_of_the_code_it_shows() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-join-ask", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let network = zerod::account::signing(&zerod).unwrap().verifying_key().to_bytes();
        let before = zerod.integrations.devices.list().len();
        let asking = |key: zerod::noise::Key, name: &'static str| {
            let (relay, mac) = (&relay, mac.clone());
            async move { join(relay, &mac, theirs, network, &key, ASK_WAY, move |_| json!({"name": name})).await }
        };

        let key = zerod::noise::Key::random();
        let (mut laptop, hash) = asking(key.clone(), "Laptop").await.unwrap();
        let code = zerod::join::code(hash).unwrap();
        let ask = joined_ask(&zerod).await;
        assert!(ask.body.contains("Laptop") && !ask.body.contains(&code), "names the browser, shows no code: {}", ask.body);
        assert!(asking(zerod::noise::Key::random(), "Other").await.is_none(), "one request open at a time");

        let typed = |text: &str| json!({"ask": ask.id, "option": 0, "text": text});
        let wrong = if code == "000000" { "111111" } else { "000000" };
        for (op, fields) in [("choose", json!({"ask": ask.id, "option": 0})), ("answerAsk", typed("")), ("answerAsk", typed(wrong))] {
            let answer = local.call(op, fields.clone()).await;
            assert_eq!(answer["error"], "Type the code the browser's page shows to admit it", "{op} {fields}: {answer}");
        }
        assert_eq!(zerod.inbox.ask(&ask.id).unwrap().state, zerod::ask::AskState::Waiting, "still open");
        let spaced = format!("{} {}", &code[..3], &code[3..]);
        assert_eq!(local.call("answerAsk", typed(&spaced)).await["ok"], true);
        let joined = laptop.line().await.expect("joined");
        assert_eq!(joined["joined"], json!({"level": "work"}), "{joined}");
        laptop.call(json!({"op": "list"})).await.expect("served as a paired browser");
        let device = zerod.integrations.devices.list().into_iter().find(|d| d.key == zerod::images::base64(&key.public())).unwrap();
        assert_eq!(
            (device.kind, device.level, device.name.as_str()),
            (zerod::devices::Kind::Browser, zerod::devices::Level::Work, "Laptop")
        );

        // A paired browser through the relay admits one as the page on the machine does (one level: the user,
        // 2026-12-05): with the code the asking page shows, never without it.
        let (mut tablet, hash) = asking(zerod::noise::Key::random(), "Tablet").await.unwrap();
        let ask = joined_ask(&zerod).await;
        let right = zerod::join::code(hash).unwrap();
        let answer = laptop.call(json!({"op": "choose", "ask": ask.id, "option": 0})).await;
        assert!(answer.as_ref().is_err_and(|e| e.contains("code")), "no code: {answer:?}");
        assert_eq!(zerod.inbox.ask(&ask.id).unwrap().state, zerod::ask::AskState::Waiting, "still open");
        laptop.call(json!({"op": "answerAsk", "ask": ask.id, "option": 0, "text": right})).await.expect("admitted through the relay");
        assert!(tablet.line().await.expect("joined")["joined"].is_object());
        // And refuses the next: the asker is closed.
        let (mut slate, _) = asking(zerod::noise::Key::random(), "Slate").await.unwrap();
        let ask = joined_ask(&zerod).await;
        laptop.call(json!({"op": "choose", "ask": ask.id, "option": 1})).await.expect("answered through the relay");
        assert!(slate.line().await.is_none(), "refused: closed");

        // A browser that leaves withdraws its ask.
        let (leaving, _) = asking(zerod::noise::Key::random(), "Leaving").await.unwrap();
        let ask = joined_ask(&zerod).await;
        drop(leaving);
        for _ in 0..400 {
            if zerod.inbox.ask(&ask.id).unwrap().state.is_final() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        assert_eq!(zerod.inbox.ask(&ask.id).unwrap().status.as_deref(), Some("withdrawn"));

        // Ten in the hour (four so far), then the 11th is closed after message 1.
        for _ in 0..6 {
            let (mut refused, _) = asking(zerod::noise::Key::random(), "Again").await.unwrap();
            let ask = joined_ask(&zerod).await;
            assert_eq!(local.call("choose", json!({"ask": ask.id, "option": 1})).await["ok"], true);
            assert!(refused.line().await.is_none(), "refused: closed");
        }
        assert!(asking(zerod::noise::Key::random(), "Eleventh").await.is_none(), "the 11th in the hour");
        assert_eq!(zerod.integrations.devices.list().len(), before + 2, "only the two admitted");
    }

    /// The Secret Key is set and replaced, and another account's statement signed, through the relay as on the machine
    /// (the user, 2026-12-04): at once, with a note in the inbox for each new key.
    #[tokio::test]
    async fn a_secret_key_and_another_account_are_done_at_once_through_the_relay() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-account-key", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let mut asker = through_relay(&mut local, &relay, &mac, theirs, "Laptop").await;
        let home = zerod.daemon.home().to_path_buf();
        let network = zerod::account::signing(&zerod).unwrap().verifying_key().to_bytes();
        let pair = move |seed: u8| {
            let admit_key = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]);
            let admit = zerod::images::base64(admit_key.verifying_key().as_bytes());
            let signed = zerod::mesh::sign(&admit_key, zerod::mesh::Context::SecretKey, &network, &zerod::account::fields(&[&admit]));
            json!({"op": "accountSecretKey", "admit": admit, "endorsement": zerod::images::base64(&signed), "email": "user@example.com"})
        };
        let kept = |pair: &Value| Some((pair["admit"].as_str().unwrap().to_string(), pair["endorsement"].as_str().unwrap().to_string()));

        asker.call(pair(1)).await.expect("set through the relay, at once");
        assert_eq!(zerod::account::kept_secret_key(&home), kept(&pair(1)));
        assert_eq!(asker.call(pair(2)).await, Ok(Value::Null), "and replaced through it, at once, as the page on the machine does");
        assert_eq!(zerod::account::kept_secret_key(&home), kept(&pair(2)));
        assert_eq!(local.call("accountSecretKey", pair(3)).await["ok"], true, "on the loopback bridge the same");
        assert_eq!(zerod::account::kept_secret_key(&home), kept(&pair(3)));
        let notes = zerod.inbox.asks().into_iter().filter(|a| a.title == "Your Zero account").count();
        assert_eq!(notes, 3, "each new key is noted in the inbox, none rewriting the one before: the user sees one they didn't make");

        // The very pair kept already, asked again (its answer was lost with the link): kept, and no second note.
        let asks = zerod.inbox.asks().len();
        assert_eq!(asker.call(pair(3)).await, Ok(Value::Null), "the same key again: kept already");
        assert_eq!(zerod.inbox.asks().len(), asks, "no ask, no notice");

        let statement = |email: &str| json!({"op": "accountStatement", "origin": ACCOUNT_ORIGIN, "email": email, "challenge": CHALLENGE});
        asker.call(statement("USER@example.com")).await.expect("this Mac's own account");
        let answer = asker.call(statement("other@example.com")).await;
        assert!(answer.is_ok_and(|s| s["signature"].is_string()), "another account's, at once, through the relay");
        assert_eq!(local.call("accountStatement", statement("third@example.com")).await["ok"], true, "on the loopback bridge the same");
        let asked = zerod.inbox.asks().into_iter().filter(|a| a.kind == zerod::ask::AskKind::Approve).count();
        assert_eq!(asked, 0, "no Allow is asked of anyone");
    }

    /// A browser is named at pairing by its page (its browser and system), kept as plain text of up to 64 characters;
    /// renamed by itself or by any other browser at Work, on the machine or through the relay; never a Mac.
    #[tokio::test]
    async fn a_browser_is_named_at_pairing_and_renamed_by_any_browser_at_work() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-names", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let browser = Browser::new();
        let body = json!({"code": "123456", "key": browser.public(), "name": "  Safari\u{7} on\n\u{202e}macOS  "}).to_string();
        assert_eq!(http(port, "POST", "/pair", &[&host(port), &origin(port)], &body).await.0, 200);
        let mut local = proved(port, &browser).await;
        let names = |listed: &Value| -> Vec<(String, bool)> {
            let rows = listed.as_array().unwrap_or_else(|| panic!("{listed}"));
            rows.iter().map(|d| (d["name"].as_str().unwrap().to_string(), d["you"] == true)).collect()
        };
        assert_eq!(names(&local.call("devices", json!({})).await["result"]), [("Safari on macOS".to_string(), true)]);

        let long = format!("Chrome on Windows {}", "x".repeat(100));
        let mut elsewhere = through_relay(&mut local, &relay, &mac, theirs, &long).await;
        let mut unnamed = through_relay(&mut local, &relay, &mac, theirs, " \u{1} ").await;
        let listed = elsewhere.call(json!({"op": "devices"})).await.unwrap();
        let named = names(&listed);
        assert_eq!(named[1].0.chars().count(), 64, "capped: {named:?}");
        assert!(named[1].0.starts_with("Chrome on Windows xxx") && named[1].1, "{named:?}");
        assert_eq!(named[2].0, "Browser", "no name: {named:?}");
        let key = |n: usize| listed[n]["key"].as_str().unwrap().to_string();
        let (page, mine, theirs_key) = (key(0), key(1), key(2));

        // Itself, and another, from anywhere; never a Mac; never a name that is no plain text.
        let rename = |key: &str, name: &str| json!({"op": "renameDevice", "key": key, "name": name});
        assert_eq!(elsewhere.call(rename(&mine, "Work laptop")).await, Ok(Value::Null));
        assert_eq!(elsewhere.call(rename(&page, "Mine now")).await, Ok(Value::Null), "another's, through the relay");
        assert_eq!(unnamed.call(rename(&page, "Safari on macOS")).await, Ok(Value::Null), "and back, by a third");
        let mut told = zerod.notices.subscribe();
        assert_eq!(local.call("renameDevice", json!({"key": theirs_key, "name": "Desk"})).await["ok"], true);
        assert_eq!(told.try_recv().ok(), Some("devices"), "every page reads the devices again");
        let studio = zerod::devices::Device {
            key: "mac-key".into(),
            name: "Studio".into(),
            kind: zerod::devices::Kind::Mac,
            level: zerod::devices::Level::Work,
            added_at: 1,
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
        zerod.integrations.save_device(studio).unwrap();
        let answer = local.call("renameDevice", json!({"key": "mac-key", "name": "Mine"})).await;
        assert_eq!(answer["error"], "Not a browser or phone paired with Zero", "{answer}");
        let answer = local.call("renameDevice", json!({"key": page, "name": " \u{1}\u{200b} "})).await;
        assert_eq!(answer["error"], "A device's name is plain text, up to 64 characters", "{answer}");
        let kept: Vec<_> = zerod.integrations.devices.list().into_iter().map(|d| d.name).collect();
        assert_eq!(kept, ["Safari on macOS", "Work laptop", "Desk", "Studio"]);
    }

    /// Scratchpads, the user's own notes, from a paired browser at Work on either way in (the web's Scratchpads page):
    /// every tool, a write against a stale revision refused, a pad found by id and a folder only inside the pads, the
    /// trash and deleting for good; each change heard as "pads" on both. Lowered to watch, none of it.
    #[tokio::test]
    async fn a_paired_browser_keeps_scratchpads_on_either_way_in() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-pads", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let mut away = through_relay(&mut local, &relay, &mac, theirs, "Laptop").await;
        assert_eq!(local.call("subscribe", json!({})).await["ok"], true);
        away.call(json!({"op": "subscribe"})).await.unwrap();
        let pad = |tool: &str, args: Value| json!({"op": "pad", "tool": tool, "args": args});

        let made = away.call(pad("create", json!({"title": "Plan", "folder": "Work", "content": "## Steps\n\nShip."}))).await.unwrap();
        local.until(|m| m["event"] == "pads").await;
        let id = made["id"].as_str().unwrap().to_string();
        let read = local.call("pad", json!({"tool": "read", "args": {"pad": made["link"]}})).await;
        assert_eq!(read["result"]["content"], "## Steps\n\nShip.", "{read}");
        let stale = read["result"]["revision"].clone();
        away.call(pad("write", json!({"pad": id, "content": "## Steps\n\nShipped.", "revision": stale}))).await.unwrap();
        let conflict = local.call("pad", json!({"tool": "write", "args": {"pad": id, "content": "Mine", "revision": stale}})).await;
        assert!(conflict["error"].as_str().unwrap_or_default().contains("changed since revision"), "{conflict}");
        // With no revision, the page's "Keep mine" after a conflict: written over whatever is there.
        away.call(pad("write", json!({"pad": id, "content": "## Steps\n\nShipped."}))).await.unwrap();
        let section = away.call(pad("read", json!({"pad": id, "section": "steps"}))).await.unwrap();
        assert!(section["content"].as_str().unwrap().contains("Shipped."), "{section}");
        let revision = section["revision"].clone();
        away.call(pad("edit", json!({"pad": id, "section": "steps", "content": "Shipped twice.", "revision": revision}))).await.unwrap();
        away.call(pad("append", json!({"pad": id, "content": "Then rest."}))).await.unwrap();
        assert_eq!(away.call(pad("place", json!({"pad": id, "workspace": "Zero"}))).await.unwrap()["id"], id.as_str());
        loop {
            let line = away.line().await.expect("a page through the relay hears pads");
            if line["event"] == "pads" {
                break;
            }
        }
        // A pad is found by its id among Zero's own, never by a path; for good only from the trash.
        assert_eq!(away.call(pad("read", json!({"pad": "../../etc/passwd"}))).await, Err("No scratchpad ../../etc/passwd".into()));
        let live = away.call(json!({"op": "padPurge", "args": {"pad": id}})).await;
        assert_eq!(live, Err(format!("No scratchpad {id} in the trash")));

        let listed = away.call(pad("list", json!({}))).await.unwrap();
        assert_eq!((listed["pads"][0]["title"].as_str(), &listed["folders"]), (Some("Plan"), &json!(["Work"])), "{listed}");
        assert_eq!(away.call(pad("find", json!({"query": "shipped"}))).await.unwrap()[0]["id"], id.as_str());
        assert_eq!(away.call(pad("rename", json!({"pad": id, "title": "Release"}))).await.unwrap()["title"], "Release");
        away.call(pad("folder", json!({"folder": "Later"}))).await.unwrap();
        assert_eq!(away.call(pad("move", json!({"pad": id, "folder": "Later"}))).await.unwrap()["folder"], "Later");
        let outside = away.call(pad("folder", json!({"folder": "../out"}))).await;
        assert_eq!(outside, Err("A folder is a name inside Zero's scratchpads".into()));

        away.call(pad("delete", json!({"pad": id}))).await.unwrap();
        assert_eq!(away.call(pad("trash", json!({}))).await.unwrap()["pads"][0]["id"], id.as_str());
        away.call(pad("restore", json!({"pad": id}))).await.unwrap();
        away.call(pad("delete", json!({"pad": id}))).await.unwrap();
        assert_eq!(away.call(json!({"op": "padPurge", "args": {"pad": id}})).await, Ok(json!({"purged": true})));
        assert_eq!(away.call(pad("trash", json!({}))).await.unwrap()["pads"], json!([]));

        let mut laptop = zerod.integrations.devices.list().into_iter().find(|d| d.name == "Laptop").unwrap();
        laptop.level = zerod::devices::Level::Watch;
        zerod.integrations.save_device(laptop).unwrap();
        // Saved at Watch: the one level (the user, 2026-12-05), its pads as before.
        for request in [pad("list", json!({})), pad("create", json!({"title": "Mine"}))] {
            away.call(request.clone()).await.unwrap_or_else(|e| panic!("{request}, saved at Watch: {e}"));
        }
    }

    /// What the page turned off through the relay (web: devices, MCP servers, sign-ins, Slack), zerod now answers
    /// through it as on the machine (the user, 2026-12-04): none of it is refused for where the page is.
    #[tokio::test]
    async fn what_the_page_turned_off_through_the_relay_is_answered_there() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-relay-gates", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let mut elsewhere = through_relay(&mut local, &relay, &mac, theirs, "Elsewhere").await;
        let page = zerod.integrations.devices.list()[0].key.clone();
        let server = json!({"id": "", "name": "Docs", "url": "https://mcp.example.com", "enabled": true});
        let key = json!({"op": "saveSignIn", "signin": {"cli": "claude", "kind": "apiKey", "label": "Key", "value": "sk-ant-x"}});
        for request in [
            json!({"op": "pairBrowser"}),
            json!({"op": "renameDevice", "key": page, "name": "Mine"}),
            json!({"op": "saveMcpServer", "server": server}),
            json!({"op": "deleteMcpServer", "server": "docs"}),
            key,
            json!({"op": "tunnel"}),
            json!({"op": "storage"}),
        ] {
            let answer = elsewhere.call(request.clone()).await;
            assert!(answer.is_ok(), "{request}: {answer:?}");
            assert!(!answer.unwrap().to_string().contains("sk-ant-x"), "{request}: a typed value said back");
        }
        // Saved at Watch: the one level (the user, 2026-12-05), none of it closed for a level.
        level_of(&zerod, "Elsewhere", zerod::devices::Level::Watch);
        for op in ["pairBrowser", "saveMcpServer", "saveSignIn", "storageClear", "tunnel"] {
            let answer = elsewhere.call(json!({"op": op})).await;
            assert!(!answer.as_ref().is_err_and(|e| e.contains("isn't open to this device")), "{op}, saved at Watch: {answer:?}");
        }
        elsewhere.call(json!({"op": "removeDevice", "key": page})).await.expect("another device removed through the relay");
        assert_eq!(zerod.integrations.devices.list().len(), 1, "the machine's own page was removed, from afar");
    }

    /// A browser that joined through the account (the Secret Key, 3a), linked: one for asking and one more link of the
    /// same browser.
    async fn joined_by_the_secret_key(
        local: &mut Socket, relay: &crate::tunnel::Relay, mac: &str, theirs: [u8; 32], network: [u8; 32], name: &str,
    ) -> (crate::tunnel::Phone, crate::tunnel::Phone) {
        let admit = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        keep_secret_key(local, network, &admit).await;
        let key = zerod::noise::Key::random();
        let (mut link, _) =
            join(relay, mac, theirs, network, &key, KEY_WAY, |hash| proof(&admit, network, hash, &key, name)).await.unwrap();
        assert_eq!(link.line().await.expect("joined")["joined"]["level"], "work");
        let again = crate::tunnel::phone(relay, mac, theirs, &key, json!({"name": name, "kind": "browser"})).await.unwrap();
        (link, again)
    }

    /// One level (the user, 2026-12-05: "all browsers and devices should have the same permissions level, at least
    /// for now"): a paired browser does what the page on the machine does, whatever level its row was saved with;
    /// only Never, a device removed or blocked, is none. No level is a choice any more: one sent with a request is
    /// passed over, never refused, and a row saved before reads as the one level.
    #[tokio::test]
    async fn a_paired_browser_does_what_the_machines_page_does_whatever_level_was_saved() {
        use zerod::devices::Level;
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-one-level", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let mut laptop = through_relay(&mut local, &relay, &mac, theirs, "Laptop").await;
        laptop.call(json!({"op": "list"})).await.unwrap();
        let server = json!({"id": "", "name": "Docs", "url": "https://mcp.example.com", "enabled": true});
        for saved in [Level::Watch, Level::Work, Level::Owner] {
            level_of(&zerod, "Laptop", saved);
            assert_eq!(
                zerod.integrations.devices.level(&zerod.integrations.devices.list().iter().find(|d| d.name == "Laptop").unwrap().key),
                Some(Level::Work),
                "{saved:?} reads as the one level"
            );
            for asked in [
                json!({"op": "list"}),
                json!({"op": "devices"}),
                json!({"op": "pairBrowser", "level": "owner"}),
                json!({"op": "tunnel"}),
                json!({"op": "storage"}),
                json!({"op": "configure", "ttl": 600}),
                json!({"op": "saveMcpServer", "server": server}),
                json!({"op": "accountKept"}),
                json!({"op": "accountKey"}),
            ] {
                let answer = laptop.call(asked.clone()).await;
                assert!(answer.is_ok(), "{asked}, saved at {saved:?}: {answer:?}");
            }
        }
        // A link's level is passed over: the browser it adds is saved as every other.
        let offered = local.call("pairBrowser", json!({"level": "watch"})).await;
        let code = zerod::tunnel::Invite::parse(offered["result"]["link"].as_str().unwrap()).unwrap().code;
        let hello = json!({"name": "Tablet", "kind": "browser", "code": code});
        let mut tablet = crate::tunnel::phone(&relay, &mac, theirs, &zerod::noise::Key::random(), hello).await.unwrap();
        tablet.call(json!({"op": "pairBrowser"})).await.expect("a browser added by a link that named Watch: the one level");
        // What changed who reaches this Mac, or what it holds, left a note each: who did it (its name, its way in and
        // the start of its key, as a device names itself), never a value; none rewrote the one before; a client's own
        // note can't claim to be one; they stay past the inbox's day; and any paired device dismisses one.
        let key = laptop
            .call(json!({"op": "saveSignIn", "signin": {"cli": "claude", "kind": "apiKey", "label": "Key", "value": "sk-ant-x"}}))
            .await;
        assert!(key.is_ok(), "{key:?}");
        let said = || zerod.inbox.asks().into_iter().filter(|a| a.security).collect::<Vec<_>>();
        let bodies: Vec<String> = said().into_iter().map(|a| a.body).collect();
        let laptops = zerod.integrations.devices.list().into_iter().find(|d| d.name == "Laptop").unwrap().key;
        let by = format!("Laptop (through the relay, key {}…) ", laptops.chars().take(6).collect::<String>());
        for what in ["made a link that adds a browser to this Mac.", "saved the MCP server Docs", "saved a key for Key."] {
            assert!(bodies.iter().any(|b| b.starts_with(&by) && b.contains(what)), "{what}: {bodies:?}");
        }
        assert!(bodies.iter().any(|b| b == "Tablet was added to this Mac as a device, by a pair link."), "{bodies:?}");
        assert!(bodies.iter().any(|b| b.contains("(Zero's page on this Mac, key ") && b.contains("made a link")), "{bodies:?}");
        assert!(!bodies.iter().any(|b| b.contains("sk-ant-x")), "{bodies:?}");
        assert_eq!(bodies.iter().filter(|b| b.contains("saved the MCP server Docs")).count(), 3, "one for each save: {bodies:?}");
        let mut claimed = zerod::ask::Ask::new(zerod::ask::AskKind::Note, "Your devices", Default::default(), 0);
        claimed.security = true;
        assert!(!zerod.inbox.create(claimed, false).security);
        let kept = said().len();
        zerod.inbox.trim(zerod::ask::Time(zerod::now() + 3 * 86400));
        assert_eq!(said().len(), kept, "kept past the day");
        let note = said().pop().unwrap().id;
        let gone = zerod.inbox.ask(&note).unwrap().body;
        tablet.call(json!({"op": "dismiss", "ask": note})).await.expect("dismissed by any paired device");
        assert!(zerod.inbox.ask(&note).is_none());
        // Who dismissed it, and what it said, stays as a line in the inbox.
        let line = zerod.inbox.asks().into_iter().find(|a| a.body.contains("dismissed the note")).expect("a line of who dismissed it");
        assert!(
            line.body.starts_with("Tablet (through the relay, key ") && line.body.contains(&gone.chars().take(40).collect::<String>()),
            "{}",
            line.body
        );
        assert!(!line.security, "a line of its own, dismissed as any note");
        // Removed, it is no device: closed, whatever it asks.
        let key = zerod.integrations.devices.list().into_iter().find(|d| d.name == "Tablet").unwrap().key;
        zerod.integrations.remove_device(&key).unwrap();
        assert!(tablet.call(json!({"op": "list"})).await.is_err(), "removed");
    }

    fn level_of(zerod: &zerod::server::Zerod, name: &str, level: zerod::devices::Level) {
        let mut device = zerod.integrations.devices.list().into_iter().find(|d| d.name == name).unwrap();
        device.level = level;
        zerod.integrations.save_device(device).unwrap();
    }

    /// What waited for an Allow when asked through the relay (this Mac into another account, a new Secret Key) is done
    /// at once there, as the page on the machine does it, by a browser that joined through the account too (the user:
    /// a browser at Work is them in full). No ask is made. Never at Watch, never by a task.
    #[tokio::test]
    async fn another_account_and_a_new_secret_key_are_done_at_once_through_the_relay() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-allow-paired", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let network = zerod::account::signing(&zerod).unwrap().verifying_key().to_bytes();
        let (mut joined, _again) = joined_by_the_secret_key(&mut local, &relay, &mac, theirs, network, "Joined").await;
        let socket = zerod.daemon.home().join("zerod.sock");
        tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
        let statement = json!({"op": "accountStatement", "origin": ACCOUNT_ORIGIN, "email": "other@example.com", "challenge": CHALLENGE});
        let answer = joined.call(statement.clone()).await;
        assert!(answer.is_ok_and(|s| s["signature"].is_string()), "another account's statement, at once");
        let admit_key = ed25519_dalek::SigningKey::from_bytes(&[9; 32]);
        let admit = zerod::images::base64(admit_key.verifying_key().as_bytes());
        let signed = zerod::mesh::sign(&admit_key, zerod::mesh::Context::SecretKey, &network, &zerod::account::fields(&[&admit]));
        let endorsement = zerod::images::base64(&signed);
        let pair = json!({"op": "accountSecretKey", "admit": admit, "endorsement": endorsement, "email": "user@example.com"});
        assert_eq!(joined.call(pair.clone()).await, Ok(Value::Null), "a new Secret Key in place of one, at once");
        assert_eq!(zerod::account::kept_secret_key(zerod.daemon.home()), Some((admit, endorsement)));
        let asked = zerod.inbox.asks().into_iter().filter(|a| a.kind == zerod::ask::AskKind::Approve).count();
        assert_eq!(asked, 0, "no Allow was asked of anyone");
        // Saved at Watch, the same (one level); never a task on zerod's own socket.
        level_of(&zerod, "Joined", zerod::devices::Level::Watch);
        assert!(joined.call(statement.clone()).await.is_ok(), "saved at Watch");
        for _ in 0..200 {
            if socket.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        let answer = crate::tunnel::call(&socket, statement).await;
        assert!(answer.is_err(), "a task on zerod's socket signs nothing: {answer:?}");
    }

    /// An agent's proposed MCP server (`zero mcp add`): the standalone has no Zero.app, so a browser at Work approves it,
    /// on the machine's page or through the relay alike. Never one at Watch, nor an agent on the standalone's socket.
    #[tokio::test]
    async fn a_proposed_mcp_server_is_approved_by_a_browser_at_work_wherever_it_is() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-mcp-approve", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let network = zerod::account::signing(&zerod).unwrap().verifying_key().to_bytes();
        let (_link, mut joined) = joined_by_the_secret_key(&mut local, &relay, &mac, theirs, network, "Joined").await;
        let socket = zerod.daemon.home().join("zerod.sock");
        tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
        // A pairing is before a proposal by the clock's second.
        tokio::time::sleep(Duration::from_millis(1100)).await;
        let propose = || {
            let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
            let mut proposal = zerod::ask::Ask::new(zerod::ask::AskKind::Approve, "Add docs?", agent, 3600);
            proposal.options = vec!["Add".into(), "Don't".into()];
            proposal.mcp = Some(serde_json::from_value(json!({"name": "docs", "command": "/bin/echo"})).unwrap());
            zerod.inbox.create_mcp(proposal).id
        };
        // What an approval does, recorded: the server named (zerod's own adds it to the MCP servers).
        let added = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let adding = added.clone();
        zerod.inbox.on_mcp(Arc::new(move |ask: zerod::ask::Ask| {
            adding.lock().unwrap().push(ask.mcp.map(|s| s.name).unwrap_or_default());
            Box::pin(async { Ok("Added".to_string()) })
        }));
        let id = propose();
        let waiting = |id: &str| zerod.inbox.ask(id).unwrap().state == zerod::ask::AskState::Waiting;
        // Refused first: an agent on the socket.
        for _ in 0..200 {
            if socket.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        for op in ["choose", "answerAsk"] {
            let answer = crate::tunnel::call(&socket, json!({"op": op, "ask": id, "option": 0, "text": ""})).await;
            assert!(answer.as_ref().is_err_and(|e| e.contains("only Zero.app does it")), "an agent's {op}: {answer:?}");
            assert!(waiting(&id), "an agent's {op} left it open");
        }
        // Through the relay, a browser at Work approves one: here the one that joined through the account (the user: a
        // browser at Work is them in full), and one paired after the proposal declines another.
        let relayed = propose();
        joined.call(json!({"op": "choose", "ask": relayed, "option": 0})).await.expect("approved through the relay");
        let declined = propose();
        let mut late = through_relay(&mut local, &relay, &mac, theirs, "Late").await;
        late.call(json!({"op": "answerAsk", "ask": declined, "option": 1, "text": ""})).await.expect("declined through the relay");
        for _ in 0..200 {
            if zerod.inbox.ask(&relayed).unwrap().state == zerod::ask::AskState::Answered {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        assert_eq!(added.lock().unwrap().as_slice(), ["docs"], "added once, by the approval through the relay");
        // The page on this machine, at Work, approves it, and declines another.
        assert_eq!(local.call("choose", json!({"ask": id, "option": 0})).await["ok"], true);
        assert!(!waiting(&id), "approved on this machine");
        let other = propose();
        assert_eq!(local.call("answerAsk", json!({"ask": other, "option": 1, "text": ""})).await["ok"], true);
        for (id, state) in [(&id, zerod::ask::AskState::Answered), (&other, zerod::ask::AskState::Declined)] {
            for _ in 0..200 {
                if zerod.inbox.ask(id).unwrap().state == state {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await
            }
            assert_eq!(zerod.inbox.ask(id).unwrap().state, state);
        }
        assert_eq!(*added.lock().unwrap(), ["docs", "docs"], "the two approved added, nothing refused or declined");
    }

    /// A task's run (`zero run`) is approved by the user from any of their paired devices: a browser through the relay
    /// as the page on this machine, whatever level its row was saved with (one level: the user, 2026-12-05). Stop is
    /// any device's too.
    #[tokio::test]
    async fn a_run_is_approved_through_the_relay_as_on_the_machine() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-run-approve", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let mut elsewhere = through_relay(&mut local, &relay, &mac, theirs, "Elsewhere").await;
        let marker = zerod.daemon.home().join("ran");
        let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
        let mut run = zerod::ask::Ask::new(zerod::ask::AskKind::Run, "Run a command", agent, 3600);
        run.options = vec!["Run".into(), "Reject".into()];
        (run.command, run.cwd) = (Some(format!("touch {}", marker.display())), Some("/tmp".into()));
        let id = zerod.inbox.create(run, false).id;
        // Below Work it answers nothing, by any of the ops that answer.
        let level = |level| {
            let devices = zerod.integrations.devices.list();
            let mut device = devices.iter().find(|d| d.name == "Elsewhere").cloned().unwrap_or_else(|| panic!("{devices:?}"));
            device.level = level;
            zerod.integrations.save_device(device).unwrap();
        };
        for _ in 0..500 {
            if zerod.integrations.devices.list().iter().any(|d| d.name == "Elsewhere") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        // Saved at Watch: the one level (the user, 2026-12-05), it says Run as any paired browser.
        level(zerod::devices::Level::Watch);
        elsewhere.call(json!({"op": "choose", "ask": id, "option": 0})).await.expect("Run, through the relay");
        for _ in 0..2000 {
            if zerod.inbox.ask(&id).unwrap().state == zerod::ask::AskState::Answered {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        assert_eq!(zerod.inbox.ask(&id).unwrap().exit_code, Some(0), "approved through the relay, it ran");
        assert!(marker.exists());
        // Stop is anyone's who may work: a run under way is stopped through the relay too.
        let agent = zerod::ask::AgentIdentity { name: "claude-1".into(), host: "mac".into(), ..Default::default() };
        let mut slow = zerod::ask::Ask::new(zerod::ask::AskKind::Run, "Run a command", agent, 3600);
        slow.options = vec!["Run".into(), "Reject".into()];
        (slow.command, slow.cwd) = (Some("echo started; sleep 20".into()), Some("/tmp".into()));
        let slow = zerod.inbox.create(slow, false).id;
        assert_eq!(local.call("choose", json!({"ask": slow, "option": 0})).await["ok"], true);
        let until = |test: fn(&zerod::ask::Ask) -> bool| {
            let (zerod, slow) = (zerod.clone(), slow.clone());
            async move {
                for _ in 0..2000 {
                    if zerod.inbox.ask(&slow).is_some_and(|a| test(&a)) {
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await
                }
                panic!("it never came: {:?}", zerod.inbox.ask(&slow));
            }
        };
        until(|a| a.state == zerod::ask::AskState::Running && a.run.is_some() && a.output.contains("started")).await;
        elsewhere.call(json!({"op": "cancelRun", "ask": slow})).await.expect("Stop through the relay");
        until(|a| a.state == zerod::ask::AskState::Answered).await;
        assert_eq!(zerod.inbox.ask(&slow).unwrap().status.as_deref(), Some("stopped"));
    }

    /// What a page reads before it sets the Secret Key on a later Mac (accountKept): this Mac's id on the relay, the
    /// account's e-mail and whether a Secret Key is kept, never the key's pair. Nothing secret, so on the loopback
    /// bridge and through the relay alike; never on an agent's socket.
    #[tokio::test]
    async fn a_page_reads_whether_this_mac_keeps_a_secret_key() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-account-kept", Arc::new(zerod::integrations::Commands::default())).await;
        let mut local = paired(port).await;
        // The machine's name too, for the account's Machines row (the page drew 'This machine' for want of it).
        let named = |mut answer: Value| {
            assert!(answer["name"].as_str().is_some_and(|n| !n.is_empty()), "the machine's name: {answer}");
            answer.as_object_mut().unwrap().remove("name");
            answer
        };
        let kept = local.call("accountKept", json!({})).await;
        assert_eq!(
            named(kept["result"].clone()),
            json!({"mac": null, "email": null, "secretKey": false}),
            "no relay, nothing kept: {kept}"
        );
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut away = through_relay(&mut local, &relay, &mac, theirs, "Laptop").await;
        assert_eq!(named(away.call(json!({"op": "accountKept"})).await.unwrap()), json!({"mac": mac, "email": null, "secretKey": false}));
        let network = zerod::account::signing(&zerod).unwrap().verifying_key().to_bytes();
        let admit_key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let admit = zerod::images::base64(admit_key.verifying_key().as_bytes());
        let signed = zerod::mesh::sign(&admit_key, zerod::mesh::Context::SecretKey, &network, &zerod::account::fields(&[&admit]));
        let endorsement = zerod::images::base64(&signed);
        let pair = json!({"op": "accountSecretKey", "admit": admit, "endorsement": endorsement, "email": "user@example.com"});
        away.call(pair).await.expect("set once through the relay");
        let here = local.call("accountKept", json!({})).await["result"].clone();
        let there = away.call(json!({"op": "accountKept"})).await.unwrap();
        for answer in [here, there] {
            assert_eq!(named(answer.clone()), json!({"mac": mac, "email": "user@example.com", "secretKey": true}));
            assert!(!answer.to_string().contains(&admit) && !answer.to_string().contains(&endorsement), "{answer}");
        }
        let socket = zerod.daemon.home().join("zerod.sock");
        tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
        for _ in 0..200 {
            if socket.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        let answer = crate::tunnel::call(&socket, json!({"op": "accountKept"})).await;
        assert!(answer.as_ref().is_err_and(|e| e.contains("only Zero.app does it")), "an agent's: {answer:?}");
    }

    /// An account renamed from a browser (renameSignIn): in the standalone's page on its own machine only, its name alone
    /// changed (kind, variable and the kept value stay), every page told. Never through the relay, never an agent's,
    /// and the value never in the answer.
    #[tokio::test]
    async fn a_browser_at_work_renames_an_account_and_nothing_else() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-rename-signin", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let mut elsewhere = through_relay(&mut local, &relay, &mac, theirs, "Laptop").await;
        let signins = &zerod.daemon.signins;
        signins.set_secrets(Arc::new(|_, _| Some("sk-KEPT-value".into())));
        let kept = json!({"cli": "opencode", "kind": "apiKey", "label": "Old", "variable": "OPENCODE_API_KEY"});
        let id = signins.save(serde_json::from_value(kept).unwrap()).unwrap().id;
        let waiting = json!({"cli": "codex", "kind": "codexHome", "label": "Signing in", "pending": true});
        let pending = signins.save(serde_json::from_value(waiting).unwrap()).unwrap().id;
        let before = signins.get(&id).unwrap();
        let rename = |id: &str, label: &str| json!({"signin": {"id": id, "label": label}});
        // Refusals first: an agent's socket, no name, no such account, one still signing in. Through the relay the
        // op answers as on the machine: here, that a name is missing.
        let mut asked = rename(&id, "Mine");
        asked["op"] = json!("renameSignIn");
        let mut unnamed = rename(&id, "  ");
        unnamed["op"] = json!("renameSignIn");
        assert_eq!(elsewhere.call(unnamed).await, Err("A name, please".into()), "answered by the op, not by where the page is");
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
        for (id, label, refused) in
            [(id.as_str(), "  ", "A name, please"), ("nobody", "Mine", "No such account"), (pending.as_str(), "Mine", "No such account")]
        {
            let answer = local.call("renameSignIn", rename(id, label)).await;
            assert_eq!(answer["error"], refused, "{id} {label:?}: {answer}");
        }
        // Only hidden characters (a right-to-left override, a zero-width space) leave no name.
        let answer = local.call("renameSignIn", rename(&id, "\u{202e}\u{200b}\n")).await;
        assert_eq!(answer["error"], "A name, please", "{answer}");
        assert_eq!(signins.get(&id).unwrap(), before, "nothing refused changed it");
        // A name as other names are taken: no hidden characters, its words joined by one space, 64 characters at most.
        let answer = local.call("renameSignIn", rename(&id, "\u{202e}Work\u{202d}\n\t key")).await;
        assert_eq!(answer["result"]["label"], "Work key", "{answer}");
        let answer = local.call("renameSignIn", rename(&id, &"é".repeat(1 << 20))).await;
        assert_eq!(answer["result"]["label"], "é".repeat(64));
        // The page on this machine renames it: the name trimmed, the rest as it was, every page told.
        let mut told = zerod.notices.subscribe();
        let answer = local.call("renameSignIn", rename(&id, "  Work key  ")).await;
        assert_eq!(answer["result"]["label"], "Work key", "{answer}");
        assert!(!answer.to_string().contains("KEPT"), "the value is never sent: {answer}");
        assert_eq!(told.try_recv().ok(), Some("signins"));
        let after = signins.get(&id).unwrap();
        assert_eq!(after, zerod::signins::SignIn { label: "Work key".into(), ..before });
        assert_eq!(signins.environment(&after).unwrap(), vec![("OPENCODE_API_KEY".to_string(), "sk-KEPT-value".to_string())]);

        // Whether tasks are carried on to it when another account can't go on: listed for each account as it stands
        // (a key isn't, by itself), set by the page, said to every page, and unset again with no `use`.
        let listed = |answer: Value| answer["result"]["atLimit"][id.as_str()].clone();
        assert_eq!(listed(local.call("signIns", json!({})).await), false, "an API key, by itself");
        let set = local.call("signInAtLimit", json!({"signin": {"id": id, "use": true}})).await;
        assert_eq!(set["result"]["atLimit"], true, "{set}");
        assert!(!set.to_string().contains("KEPT"), "the value is never sent: {set}");
        assert_eq!(told.try_recv().ok(), Some("signins"));
        assert_eq!(listed(local.call("signIns", json!({})).await), true);
        assert_eq!(local.call("signInAtLimit", json!({"signin": {"id": id}})).await["ok"], true);
        assert_eq!(listed(local.call("signIns", json!({})).await), false, "unset: as its kind is by itself");
        let none = local.call("signInAtLimit", json!({"signin": {"id": "no-such", "use": true}})).await;
        assert!(none["error"].is_string(), "{none}");
    }

    /// `hello` tells a page from the start whether the standalone is on a relay and whether its connection is the loopback
    /// bridge, so it shows what is off, and why, before it asks.
    #[tokio::test]
    async fn hello_says_whether_the_standalone_has_a_relay_and_this_is_the_loopback_bridge() {
        let (port, zerod) = served_with("web-hello", Arc::new(zerod::integrations::Commands::default())).await;
        let mut local = paired(port).await;
        let said = local.call("hello", json!({})).await["result"].clone();
        assert_eq!((&said["relay"], &said["bridge"], &said["version"]), (&json!(false), &json!(true), &json!(1)), "{said}");
        // This machine's name, as the other machines see it.
        assert!(said["name"].as_str().is_some_and(|name| !name.is_empty()), "{said}");
        let relay = crate::tunnel::relay().await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let said = local.call("hello", json!({})).await["result"].clone();
        assert_eq!((&said["relay"], &said["bridge"]), (&json!(true), &json!(true)), "{said}");
        let mut elsewhere = through_relay(&mut local, &relay, &mac, theirs, "Elsewhere").await;
        let said = elsewhere.call(json!({"op": "hello"})).await.unwrap();
        assert_eq!((&said["relay"], &said["bridge"]), (&json!(true), &json!(false)), "{said}");
    }

    /// Paired browsers and phones stay paired when the standalone restarts (gracefully, by `restart`) and when it's stopped
    /// and started again (as its LaunchAgent does): the real standalone, on a home, socket and port of the test's own.
    #[tokio::test]
    async fn paired_devices_stay_paired_across_a_restart_and_a_stop() {
        let dir = temp_dir("web-stays");
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let path = |name: &str| dir.join(name).to_string_lossy().to_string();
        // Killed when dropped, so an assertion that fails leaves no standalone running.
        struct Serving(std::process::Child);
        impl Drop for Serving {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let start = || {
            let port = port.to_string();
            let args = ["serve", "--home", &path("home"), "--socket", &path("zerod.sock"), "--cli-socket", &path("zero.sock")];
            std::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
                .args(args)
                .args(["--asks", &path("asks.jsonl"), "--port", &port, "--fake-agent", "--code-file", &path("code")])
                .env("HOME", &dir)
                .stdout(std::process::Stdio::null())
                .stderr(std::fs::File::create(dir.join("serve.log")).unwrap())
                .spawn()
                .map(Serving)
                .unwrap()
        };
        // Up when its code is written and its port answers.
        let up = |old: Option<String>| {
            let (code, dir) = (dir.join("code"), dir.clone());
            async move {
                for _ in 0..400 {
                    // Written as truncate then write: read between the two, it is empty, not a code.
                    let written = std::fs::read_to_string(&code).ok().filter(|c| !c.is_empty() && Some(c) != old.as_ref());
                    if let Some(written) = written
                        && TcpStream::connect(("127.0.0.1", port)).await.is_ok()
                    {
                        return written;
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await
                }
                panic!("zerod never came up: {}", std::fs::read_to_string(dir.join("serve.log")).unwrap_or_default())
            }
        };
        // The standalone's devices as it keeps them (main.rs zerod_for), read or written while it's stopped.
        let home = dir.join("home");
        let kept = || {
            let vault = zerod::vault::for_home(&home, false).0;
            zerod::integrations::Integrations::open_in(&home, Arc::new(zerod::integrations::Commands::default()), vault)
        };
        // A phone, kept as a pairing keeps one, before the standalone first starts.
        std::fs::create_dir_all(&home).unwrap();
        let phone = zerod::devices::Device {
            key: "phone-key".into(),
            name: "iPhone".into(),
            kind: zerod::devices::Kind::Phone,
            level: zerod::devices::Level::Work,
            added_at: 1,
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
        kept().save_device(phone).unwrap();
        let mut serving = start();
        let code = up(None).await;
        let browser = Browser::new();
        assert_eq!(pair(port, &code, &browser).await.0, 200);
        let mut socket = proved(port, &browser).await;
        let listed = socket.call("devices", json!({})).await;
        assert_eq!(listed["result"].as_array().map(Vec::len), Some(2), "the phone and this browser: {listed}");

        // Answered, or closed unanswered: with nothing to hand over, the standalone can replace itself before the answer
        // is written (its callers ignore it). The restart itself is what `up` waits on: a new code.
        let restarted = ask_socket(&dir.join("zerod.sock"), json!({"id": 1, "op": "restart"})).await;
        assert!(restarted.is_empty() || restarted.contains("\"restarting\":true"), "{restarted}");
        let code = up(Some(code)).await;
        assert_eq!(proved(port, &browser).await.call("list", json!({})).await["ok"], true, "paired after a restart");

        assert!(std::process::Command::new("kill").arg(serving.0.id().to_string()).status().unwrap().success());
        serving.0.wait().unwrap();
        serving = start();
        up(Some(code)).await;
        let mut socket = proved(port, &browser).await;
        let listed = socket.call("devices", json!({})).await;
        assert_eq!(listed["result"].as_array().map(Vec::len), Some(2), "both, after a stop and start: {listed}");
        drop(serving);
        let kinds: Vec<_> = kept().devices.list().iter().map(|d| d.kind).collect();
        assert_eq!(kinds, [zerod::devices::Kind::Phone, zerod::devices::Kind::Browser]);
    }

    /// Removing, renaming or saving a device, removing a linked Mac and saying which device a connection is: the user's,
    /// from their page alone. The real standalone (no Zero.app, so its socket's peers are never the app's) refuses each
    /// from any process on its socket, an agent's `nc` among them, and the device stays (brief-reboot-signins.md).
    #[tokio::test]
    async fn the_standalones_socket_removes_no_device() {
        let dir = temp_dir("web-socket-keeps");
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let kept = || {
            let vault = zerod::vault::for_home(&home, false).0;
            zerod::integrations::Integrations::open_in(&home, Arc::new(zerod::integrations::Commands::default()), vault)
        };
        let page = zerod::devices::Device {
            key: "cGFnZQ==".into(),
            name: "Chrome".into(),
            kind: zerod::devices::Kind::Browser,
            level: zerod::devices::Level::Work,
            added_at: 1,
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
        kept().save_device(page).unwrap();
        struct Serving(std::process::Child);
        impl Drop for Serving {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port().to_string();
        let path = |name: &str| dir.join(name).to_string_lossy().to_string();
        let serving = Serving(
            std::process::Command::new(env!("CARGO_BIN_EXE_zerod"))
                .args(["serve", "--home", &path("home"), "--socket", &path("zerod.sock"), "--cli-socket", &path("zero.sock")])
                .args(["--asks", &path("asks.jsonl"), "--port", &port, "--fake-agent"])
                .env("HOME", &dir)
                .stdout(std::process::Stdio::null())
                .stderr(std::fs::File::create(dir.join("serve.log")).unwrap())
                .spawn()
                .unwrap(),
        );
        for request in [
            json!({"id": 1, "op": "removeDevice", "key": "cGFnZQ=="}),
            json!({"id": 1, "op": "renameDevice", "key": "cGFnZQ==", "name": "Mine"}),
            json!({"id": 1, "op": "deviceSsh", "key": "cGFnZQ==", "name": "box"}),
            json!({"id": 1, "op": "saveDevice", "device": {"key": "cGFnZQ==", "name": "x", "kind": "browser", "level": "never"}}),
            json!({"id": 1, "op": "machineRemove", "mac": "0123"}),
            json!({"id": 1, "op": "asDevice", "key": "cGFnZQ=="}),
        ] {
            let answer = ask_socket(&dir.join("zerod.sock"), request.clone()).await;
            assert!(answer.contains("only Zero.app"), "{request}: {answer}");
        }
        drop(serving);
        let devices = kept().devices.list();
        assert_eq!((devices.len(), devices[0].name.as_str(), devices[0].level), (1, "Chrome", zerod::devices::Level::Work));
    }

    /// A standalone's socket once it takes connections: its file is there from the bind, a moment before it listens,
    /// and a busy machine's first connect then fails.
    async fn listening(socket: &std::path::Path) -> tokio::net::UnixStream {
        for _ in 0..200 {
            if let Ok(stream) = tokio::net::UnixStream::connect(socket).await {
                return stream;
            }
            tokio::time::sleep(Duration::from_millis(25)).await
        }
        panic!("{} takes no connections within 5 s", socket.display())
    }

    /// One line asked on a Unix socket, its first answer.
    async fn ask_socket(path: &std::path::Path, line: Value) -> String {
        use tokio::io::AsyncWriteExt;
        let (read, mut write) = listening(path).await.into_split();
        write.write_all(format!("{line}\n").as_bytes()).await.unwrap();
        let mut lines = tokio::io::BufReader::new(read).lines();
        loop {
            let answer = lines.next_line().await.unwrap().unwrap_or_default();
            if answer.contains("\"id\":1") || answer.is_empty() {
                return answer;
            }
        }
    }

    /// A browser watching a task's folder hears which files changed, without asking again; until it stops watching.
    #[tokio::test]
    async fn a_browser_hears_a_tasks_files_change() {
        let (port, _, _) = served("web-task-watch").await;
        let repo = task_repo("web-task-watch");
        let mut socket = paired(port).await;
        let started = socket.call("start", json!({"provider": "claude", "prompt": "hi", "workspace": "zero", "cwd": repo})).await;
        let session = started["result"]["session"].as_str().unwrap().to_string();
        assert_eq!(socket.call("watchFiles", json!({"session": session, "every": 250})).await["ok"], true);
        std::fs::write(repo.join("x.txt"), "new\n").unwrap();
        std::fs::write(repo.join("a.txt"), "changed\n").unwrap();
        let mut paths = std::collections::BTreeSet::new();
        while paths.len() < 2 {
            let heard = socket.until(|m| m["event"] == "files").await;
            assert_eq!(heard["session"], session.as_str());
            paths.extend(heard["paths"].as_array().unwrap().iter().map(|p| p.as_str().unwrap().to_string()));
        }
        assert_eq!(paths.into_iter().collect::<Vec<_>>(), ["a.txt", "x.txt"]);
        // HEAD moved with no file changed (a commit of nothing): heard, no paths, so the page asks taskChanges again.
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "nothing"]);
        let heard = socket.until(|m| m["event"] == "files").await;
        assert_eq!(heard["paths"], json!([]), "{heard}");
        // A new message's snapshot: the base "turn" moved.
        assert_eq!(socket.call("send", json!({"session": session, "text": "again"})).await["ok"], true);
        let heard = socket.until(|m| m["event"] == "files").await;
        assert_eq!(heard["paths"], json!([]), "{heard}");
        assert_eq!(socket.call("unwatchFiles", json!({"session": session})).await["ok"], true);
    }

    /// Claude's own /login from the browser on the loopback bridge: a folder of the account's own under the standalone's
    /// home, its page back, the code typed in, the name given at start (else the email), and the login only in the
    /// folder, written by Claude Code: never in a frame.
    #[tokio::test]
    async fn a_browser_signs_claude_in_by_its_own_login() {
        stand_ins();
        let (port, daemon, _) = served("web-claude-login").await;
        // The user's own Claude folder, as signed in on a machine with no Keychain: its login is never the account's.
        let user = daemon.home().parent().unwrap().join("dot-claude");
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(user.join(".credentials.json"), "the user's own login").unwrap();
        std::fs::write(user.join("history.jsonl"), "{}").unwrap();
        let mut socket = paired(port).await;
        assert_eq!(socket.call("subscribe", json!({"lazy": true})).await["ok"], true);
        let mut seen = vec![];
        let started = call_seen(&mut socket, "claudeSignIn", json!({"signin": {"label": "Work"}}), &mut seen).await;
        assert_eq!(started["ok"], true, "{started}");
        assert_eq!(started["result"]["page"], "https://claude.example/oauth/login");
        let id = started["result"]["id"].as_str().unwrap().to_string();
        call_seen(&mut socket, "signInCode", json!({"signin": {"id": id, "code": "good-code"}}), &mut seen).await;
        let signin = settled(&mut socket, &id, &mut seen).await.expect("signed in");
        assert_eq!((&signin["label"], &signin["kind"], &signin["plan"]), (&json!("Work"), &json!("claudeHome"), &json!("max")));
        let folder = daemon.home().join("claude-homes").join(&id);
        let login = folder.join(".credentials.json").symlink_metadata().expect("Claude Code wrote its login");
        assert!(login.is_file(), "its own file, not a link to the user's");
        assert!(std::fs::read_to_string(folder.join(".credentials.json")).unwrap().contains("FAKEFAKE"), "Claude Code's, not the user's");
        assert!(folder.join("history.jsonl").symlink_metadata().unwrap().is_symlink(), "the user's history shared, as on the Mac");
        let started = call_seen(&mut socket, "claudeSignIn", json!({}), &mut seen).await;
        let unnamed = started["result"]["id"].as_str().unwrap().to_string();
        call_seen(&mut socket, "signInCode", json!({"signin": {"id": unnamed, "code": "good-code"}}), &mut seen).await;
        assert_eq!(settled(&mut socket, &unnamed, &mut seen).await.expect("signed in")["label"], "beta@example.com");
        assert!(seen.iter().all(|frame| !frame.contains("FAKEFAKE")), "the login in a frame: {seen:?}");
    }

    /// F2: the page is told which Claude accounts keep their sign-in in the Keychain, which their tasks can still read
    /// (seatbelt.rs), with what to do about it; a token never, and the user's own ~/.claude while it's what tasks use.
    #[tokio::test]
    #[cfg_attr(not(target_os = "macos"), ignore = "the Keychain is macOS's: a Linux task's view has no session bus (bwrap.rs)")]
    async fn the_page_is_told_which_accounts_leave_the_keychain_open() {
        let (port, daemon, _) = served("web-keychain-open").await;
        let mut socket = paired(port).await;
        let open = |listed: &Value| listed["result"]["keychainOpen"].clone();
        let listed = socket.call("signIns", json!({})).await;
        assert!(open(&listed)["fallback"]["cure"].as_str().unwrap_or_default().contains("claude setup-token"), "{listed}");
        let folder =
            daemon.signins.save(serde_json::from_value(json!({"cli": "claude", "kind": "claudeHome", "label": "me@x"})).unwrap()).unwrap();
        let token = daemon.signins.save(serde_json::from_value(json!({"cli": "claude", "kind": "token", "label": "T"})).unwrap()).unwrap();
        let listed = socket.call("signIns", json!({})).await;
        assert!(open(&listed)["signins"][&folder.id]["reason"].as_str().is_some_and(|r| r.contains("Keychain")), "{listed}");
        assert!(open(&listed)["signins"][&token.id].is_null(), "{listed}");
        assert!(open(&listed)["fallback"].is_null(), "tasks use an account now: {listed}");
    }

    /// A /login account removed is signed out by Claude Code first, in its own folder (which takes its login out of the
    /// folder's Keychain item on the Mac): zerod never touches the Keychain. Its sign-out failing still removes it.
    #[tokio::test]
    async fn removing_a_claude_login_signs_claude_code_out_of_its_folder_first() {
        stand_ins();
        let (port, daemon, _) = served("web-claude-logout").await;
        let mut socket = paired(port).await;
        let id = socket.call("claudeSignIn", json!({})).await["result"]["id"].as_str().unwrap().to_string();
        assert_eq!(socket.call("signInCode", json!({"signin": {"id": id, "code": "good-code"}})).await["ok"], true);
        let mut seen = vec![];
        settled(&mut socket, &id, &mut seen).await.expect("signed in");
        let folder = daemon.home().join("claude-homes").join(&id);
        assert_eq!(socket.call("deleteSignIn", json!({"signin": id})).await["ok"], true, "removed though its sign-out failed");
        // Its folder goes once Claude Code has signed out (10 s at most), without the remove waiting for it.
        for _ in 0..50 {
            if !folder.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(!folder.exists(), "its folder gone");
        let signed_out = crate::common::signed_out();
        assert!(signed_out.lines().any(|line| line == folder.to_string_lossy()), "signed out in its folder, before it went: {signed_out}");
        assert!(socket.call("signIns", json!({})).await["result"]["signins"].as_array().unwrap().iter().all(|s| s["id"] != id.as_str()));
    }

    /// A /login that fails says so in zerod's words; one cancelled stops Claude Code at once and leaves no folder.
    #[tokio::test]
    async fn a_claude_login_fails_in_zerods_words_or_is_cancelled_at_once() {
        stand_ins();
        let (port, daemon, _) = served("web-claude-login-ends").await;
        let mut socket = paired(port).await;
        let id = socket.call("claudeSignIn", json!({})).await["result"]["id"].as_str().unwrap().to_string();
        assert_eq!(socket.call("signInCode", json!({"signin": {"id": id, "code": "wrong-code"}})).await["ok"], true);
        let mut failed = Value::Null;
        for _ in 0..50 {
            failed = socket.call("signIns", json!({})).await["result"]["failed"][&id].clone();
            if !failed.is_null() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!((&failed["cli"], &failed["reason"]), (&json!("claude"), &json!("Claude Code didn't sign in")), "{failed}");

        let id = socket.call("claudeSignIn", json!({})).await["result"]["id"].as_str().unwrap().to_string();
        let folder = daemon.home().join("claude-homes").join(&id);
        let pid = std::fs::read_to_string(folder.with_extension("pid")).unwrap().trim().to_string();
        let alive = || std::process::Command::new("kill").args(["-0", &pid]).status().unwrap().success();
        assert!(alive(), "Claude Code waits for a code");
        assert_eq!(socket.call("deleteSignIn", json!({"signin": id})).await["ok"], true);
        for _ in 0..30 {
            if !alive() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(!alive(), "stopped at once");
        assert!(!folder.exists(), "its folder gone");
        let code = socket.call("signInCode", json!({"signin": {"id": id, "code": "good-code"}})).await;
        assert_eq!(code["ok"], false, "nothing waits for a code: {code}");
    }

    /// In a standalone build a browser has the sign-in ops, but gives no value but an API key over the loopback bridge
    /// (a_browser_types_a_key_and_a_slack_token_over_the_loopback_bridge): saveSignIn takes nothing else, codexSignIn
    /// no key. Claude's /login starts a new account only: a token switched to a folder is Zero.app's.
    #[tokio::test]
    async fn a_browser_signs_in_but_gives_no_value() {
        let (port, _, _) = served("web-sign-in-grant").await;
        let mut socket = paired(port).await;
        let answer = socket.call("claudeSignIn", json!({"signin": "a-token-id"})).await;
        assert!(answer["error"].as_str().unwrap_or_default().contains("new account"), "{answer}");
        let answer = socket.call("saveSignIn", json!({"signin": {"cli": "claude", "kind": "token", "label": "T"}})).await;
        assert!(answer["error"].as_str().unwrap_or_default().contains("API key only"), "{answer}");
        let key = socket.call("codexSignIn", json!({"signin": {"apiKey": "sk-proj-typed"}})).await;
        assert_eq!(key["ok"], false, "a key typed in the browser waits for sealing: {key}");
        for op in ["deleteSignIn", "defaultSignIn", "signInCode"] {
            let answer = socket.call(op, json!({})).await;
            assert!(!answer["error"].as_str().unwrap_or_default().contains("isn't open to this device"), "{op}: {answer}");
        }
    }

    /// Linking another Mac is done in the standalone's page on its own machine, as adding a device is: through the relay a
    /// browser makes no Mac pair code, enters none, confirms none, reads no pending pairing (devices::MAC_LINK, refused
    /// at the grant as TYPED is), and lists or removes no Mac. On the
    /// page a code is for a Mac only (pairBrowser makes a browser's), and a Mac linked from it is at Watch or Work,
    /// never Owner. Agents' sockets make none of it (APP_ONLY).
    #[tokio::test]
    async fn a_mac_is_linked_from_the_standalones_page_wherever_it_is_open() {
        let relay = crate::tunnel::relay().await;
        let (port, zerod) = served_with("web-mac-gate", Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, theirs) = on_relay(&zerod, &relay).await;
        let mut local = paired(port).await;
        let mut elsewhere = through_relay(&mut local, &relay, &mac, theirs, "Laptop").await;
        let studio = json!({"key": "mac-key", "name": "Studio", "kind": "mac", "level": "work", "addedAt": 1});
        zerod.integrations.save_device(serde_json::from_value(studio).unwrap()).unwrap();

        // Through the relay as on the machine (the user, 2026-12-04): each op is answered by what it does, never by
        // where the page is; a browser at Watch makes none.
        let closed = "isn't open to this device";
        let asked = [
            ("pairCode", json!({"kind": "mac", "level": "work"})),
            ("pairWith", json!({"link": "zero://pair?r=x", "level": "work"})),
            ("pairConfirm", json!({"pairing": "abc", "ok": true})),
            ("tunnel", json!({})),
        ];
        elsewhere.call(json!({"op": "list"})).await.expect("linked, so the Mac has it among its devices");
        // Saved at Watch: the one level (the user, 2026-12-05).
        level_of(&zerod, "Laptop", zerod::devices::Level::Watch);
        for (op, args) in &asked {
            let answer = elsewhere.call(json!({"op": op, "args": args})).await;
            assert!(!answer.as_ref().is_err_and(|e| e.contains(closed) || e.contains("own machine")), "{op} through the relay: {answer:?}");
        }
        assert_eq!(elsewhere.call(json!({"op": "tunnel"})).await, Ok(json!({"pairings": []})), "the pairings waiting, no key in it");
        let devices = elsewhere.call(json!({"op": "devices"})).await.unwrap();
        assert!(devices.as_array().unwrap().iter().any(|d| d["kind"] == "mac"), "the Mac is listed through the relay: {devices}");

        // A browser's code (pairBrowser, as serve prints) pairs no Mac: a hello saying it's one is closed, nothing waits.
        let offered = local.call("pairBrowser", json!({})).await;
        let code = zerod::tunnel::Invite::parse(offered["result"]["link"].as_str().unwrap()).unwrap().code;
        let hello = json!({"name": "Mac", "kind": "mac", "mac": "m1", "relay": relay.url, "code": code});
        let posing = crate::tunnel::phone(&relay, &mac, theirs, &zerod::noise::Key::random(), hello).await;
        if let Some(mut posing) = posing {
            assert_eq!(posing.call(json!({"op": "list"})).await, Err("closed".into()));
        }
        assert_eq!(local.call("tunnel", json!({})).await["result"], json!({"pairings": []}));

        // The page: a code for a Mac only, at Watch or Work.
        for args in [json!({}), json!({"kind": "browser"}), json!({"kind": "phone"})] {
            let answer = local.call("pairCode", json!({"args": args})).await;
            assert!(answer["error"].as_str().unwrap_or_default().contains("for a Mac"), "{args}: {answer}");
        }
        // A level sent with it is passed over, never refused: one level (the user, 2026-12-05).
        let answer = local.call("pairCode", json!({"args": {"kind": "mac", "level": "owner"}})).await;
        assert!(answer["result"]["link"].is_string(), "{answer}");
        let made = local.call("pairCode", json!({"args": {"kind": "mac", "level": "work"}})).await;
        let made_link = made["result"]["link"].as_str().unwrap_or_else(|| panic!("{made}")).to_string();
        assert!(!made_link.contains("mk=") && !made_link.contains("mc="), "no mesh code: {made_link}");
        let answer = local.call("pairWith", json!({"args": {"link": made_link, "level": "owner"}})).await;
        assert!(!answer["error"].as_str().unwrap_or_default().contains("Owner"), "a level sent is passed over: {answer}");
        // Only the hosted relay is dialled: a link on Zero's own relay, or any other, is refused before anything goes out.
        for relay in ["wss://beta-relay.withzero.dev", "wss://example.com", "ws://10.0.0.2:8080"] {
            let other = zerod::tunnel::Invite { relay: relay.into(), mac: "m".into(), key: [9; 32], code: "123456".into() }.link();
            let answer = local.call("pairWith", json!({"args": {"link": other, "level": "work"}})).await;
            assert!(answer["error"].as_str().unwrap_or_default().contains("zerod reaches only"), "{relay}: {answer}");
        }
        let status = local.call("tunnel", json!({})).await;
        assert_eq!(status["result"], json!({"pairings": []}), "only the pending pairings, nothing of the keys: {status}");
        let devices = local.call("devices", json!({})).await;
        assert!(devices["result"].as_array().unwrap().iter().any(|d| d["kind"] == "mac" && d["name"] == "Studio"), "{devices}");

        // Agents' sockets: none of it.
        let socket = zerod.daemon.home().join("zerod.sock");
        tokio::spawn(zerod::server::serve(zerod.clone(), socket.clone()));
        while tokio::net::UnixStream::connect(&socket).await.is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        for op in ["pairCode", "pairWith", "pairConfirm", "tunnel", "devices", "removeDevice"] {
            let answer = crate::tunnel::call(&socket, json!({"op": op, "args": {"kind": "mac"}, "key": "mac-key"})).await;
            assert!(answer.as_ref().is_err_and(|e| e.contains("only Zero.app")), "{op} on the agents' socket: {answer:?}");
        }
        assert!(zerod.integrations.devices.list().iter().any(|d| d.key == "mac-key"), "the Mac stays");
    }

    /// The standalone of a test's own, on the relay, with its page paired.
    async fn linkable(name: &str, relay: &crate::tunnel::Relay) -> (zerod::server::Zerod, Socket, String) {
        let (port, zerod) = served_with(name, Arc::new(zerod::integrations::Commands::default())).await;
        let (mac, _) = on_relay(&zerod, relay).await;
        (zerod.clone(), paired(port).await, mac)
    }

    /// The pending pairing a page reads, once there.
    async fn pending(page: &mut Socket) -> Value {
        for _ in 0..400 {
            let status = page.call("tunnel", json!({})).await;
            if let Some(pairing) = status["result"]["pairings"].as_array().and_then(|p| p.first()) {
                return pairing.clone();
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        panic!("no pending pairing")
    }

    /// The list on `page` with other Macs' tasks, once `check` holds of it.
    async fn listed(page: &mut Socket, check: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        for _ in 0..500 {
            let list = page.call("list", json!({"macs": true})).await;
            if let Some(list) = list["result"].as_array().filter(|l| check(l)) {
                return list.clone();
            }
            tokio::time::sleep(Duration::from_millis(20)).await
        }
        panic!("never listed as wanted")
    }

    /// Two standalones link as two Macs do, each in its own page: A makes a Mac's code, B enters it, both pages show the
    /// same check code, and each user says Pair. Each keeps the other at Work. A's page then lists B's tasks, reads one's
    /// changes, and steers it at no more than B grants A; an ask only B's page answers stays B's. Removed on A, both
    /// forget each other, and B's tasks leave A.
    #[tokio::test]
    async fn two_standalones_link_in_their_pages_and_list_each_others_tasks() {
        let relay = crate::tunnel::relay().await;
        let (a, mut page_a, _) = linkable("web-mac-a", &relay).await;
        let (b, mut page_b, _) = linkable("web-mac-b", &relay).await;
        let folder = crate::common::temp_dir("web-mac-b-work");
        std::fs::write(folder.join("notes.md"), "# Notes\n").unwrap();
        let started = page_b.call("start", json!({"provider": "claude", "prompt": "hi", "workspace": "zero", "cwd": folder})).await;
        let session = started["result"]["session"].as_str().unwrap_or_else(|| panic!("{started}")).to_string();
        // A key on A: what A's page says before Pair is what the other Mac gets.
        let key = json!({"cli": "claude", "kind": "apiKey", "label": "Console key"});
        a.daemon.signins.save(serde_json::from_value(key).unwrap()).unwrap();

        // A new Mac code withdraws the one before: a link copied at Watch is taken no more once the page makes another.
        let first = page_a.call("pairCode", json!({"args": {"kind": "mac", "level": "watch"}})).await;
        let first = first["result"]["link"].as_str().unwrap_or_else(|| panic!("{first}")).to_string();
        let made = page_a.call("pairCode", json!({"args": {"kind": "mac", "level": "work"}})).await;
        let link = made["result"]["link"].as_str().unwrap_or_else(|| panic!("{made}")).to_string();
        let refused = page_b.call("pairWith", json!({"args": {"link": first, "level": "work"}})).await;
        assert!(refused["error"].as_str().unwrap_or_default().contains("refused the code"), "{refused}");
        let entered = page_b.call("pairWith", json!({"args": {"link": link, "level": "work"}})).await;
        let on_b = entered["result"].clone();
        let on_a = pending(&mut page_a).await;
        assert_eq!(on_a["check"], on_b["check"], "the same check code on both pages: {on_a} {on_b}");
        // What each Mac gives the other once they're linked, said before Pair: A's key; B has none.
        assert_eq!((on_a["shares"].clone(), on_b["shares"].clone()), (json!(["API keys"]), json!([])), "{on_a} {on_b}");
        // Each page's tunnel: its own pairing, by the id it confirms with: id, name, check and what it shares.
        let shown = |pairing: &Value| json!({"pairings": [{"id": pairing["id"], "name": pairing["name"], "check": pairing["check"], "shares": pairing["shares"]}]});
        assert_eq!(page_a.call("tunnel", json!({})).await["result"], shown(&on_a));
        let on_b_shown = json!({"id": on_b["pairing"], "name": on_b["name"], "check": on_b["check"], "shares": on_b["shares"]});
        assert_eq!(page_b.call("tunnel", json!({})).await["result"], shown(&on_b_shown));
        assert!(a.integrations.devices.list().iter().all(|d| d.kind != zerod::devices::Kind::Mac), "nothing saved before both say Pair");
        page_a.say(json!({"id": 900, "op": "pairConfirm", "args": {"pairing": on_a["id"], "ok": true}}));
        let confirmed = page_b.call("pairConfirm", json!({"args": {"pairing": on_b["pairing"], "ok": true}})).await;
        assert_eq!(confirmed["ok"], true, "{confirmed}");
        let confirmed = page_a.until(|m| m["id"] == 900).await;
        assert_eq!(confirmed["ok"], true, "{confirmed}");
        let mac_of = |z: &zerod::server::Zerod| z.integrations.devices.list().into_iter().find(|d| d.kind == zerod::devices::Kind::Mac);
        let (b_on_a, a_on_b) = (mac_of(&a).expect("B kept on A"), mac_of(&b).expect("A kept on B"));
        assert_eq!((b_on_a.level, a_on_b.level), (zerod::devices::Level::Work, zerod::devices::Level::Work));
        let devices = page_a.call("devices", json!({})).await;
        assert!(devices["result"].as_array().unwrap().iter().any(|d| d["kind"] == "mac" && d["key"] == b_on_a.key.as_str()), "{devices}");
        // How A reaches B over SSH, set on A's page (Settings › Devices): a plain host only; none, B's own word again.
        let option = page_a.call("deviceSsh", json!({"key": b_on_a.key, "name": "-oProxyCommand=x"})).await;
        assert!(option["error"].as_str().is_some_and(|e| e.contains("isn't a host")), "{option}");
        let set = page_a.call("deviceSsh", json!({"key": b_on_a.key, "name": "me@box"})).await;
        assert_eq!(set["ok"], true, "{set}");
        let devices = page_a.call("devices", json!({})).await;
        assert!(devices["result"].as_array().unwrap().iter().any(|d| d["key"] == b_on_a.key.as_str() && d["ssh"] == "me@box"), "{devices}");
        page_a.call("deviceSsh", json!({"key": b_on_a.key, "name": ""})).await;
        assert!(mac_of(&a).unwrap().ssh.is_none(), "cleared");

        // A's page: B's task, its changes, a message to it.
        let short: String = zerod::images::unbase64(&b_on_a.key).unwrap()[..4].iter().map(|x| format!("{x:02x}")).collect();
        let theirs = format!("{session}@{short}");
        listed(&mut page_a, |l| l.iter().any(|s| s["id"] == theirs.as_str())).await;
        let changes = page_a.call("taskChanges", json!({"session": theirs})).await;
        assert_eq!(changes["result"]["repo"], false, "read on B: {changes}");
        // What "/" and "@" offer for B's task: read on B, as its skills are there.
        let commands = page_a.call("commands", json!({"session": theirs})).await;
        assert!(commands["result"].as_array().is_some_and(|c| c.iter().any(|c| c["name"] == "compact")), "read on B: {commands}");
        let files = page_a.call("files", json!({"session": theirs})).await;
        assert!(files["result"].is_array(), "read on B: {files}");
        // The task menu's and the page's, made on B for A's page as B's grants for a linked machine allow.
        page_a.call("pause", json!({"session": theirs, "sessions": [theirs]})).await;
        assert!(b.daemon.is_paused(&session), "held on B");
        let resumed = page_a.call("unpause", json!({"sessions": [theirs]})).await;
        assert!(!b.daemon.is_paused(&session), "free on B: {resumed}");
        for (op, args, said) in [
            ("branchNow", json!({}), ""),
            ("following", json!({}), ""),
            ("browsers", json!({}), ""),
            ("release", json!({}), ""),
            ("unfollow", json!({"all": true}), ""),
            ("closeTerminal", json!({}), ""),
            ("setParent", json!({"args": {"parent": null}}), ""),
            ("notify", json!({"text": "Status?", "from": "zero"}), ""),
            ("stopLeft", json!({}), "Nothing like that is left running"),
            ("switchAccount", json!({"signin": "nosuch"}), "No sign-in nosuch"),
            ("browserControl", json!({"action": "stop"}), "No browser is driving"),
            ("introduce", json!({"args": {"other": theirs}}), "can't be introduced to itself"),
        ] {
            let mut asked = args;
            asked["session"] = json!(theirs);
            let answer = page_a.call(op, asked).await;
            match said {
                "" => assert_eq!(answer["ok"], true, "{op} on B: {answer}"),
                said => assert!(answer["error"].as_str().is_some_and(|e| e.contains(said)), "{op} on B: {answer}"),
            }
        }
        // Move, made by B (whatever it says of its task now), never refused as beyond a linked Mac's level.
        let moved = page_a.call("move", json!({"session": theirs, "args": {"to": "nosuch"}})).await;
        assert!(moved["error"].as_str().is_some_and(|e| !e.contains("isn't open") && !e.contains("isn't made on")), "move on B: {moved}");
        // The details' live list of changed files: watched on B, each change heard on A's page by its suffixed id.
        let repo = crate::common::temp_dir("web-mac-b-repo");
        std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap();
        let started = page_b.call("start", json!({"provider": "claude", "prompt": "hi", "workspace": "zero", "cwd": repo})).await;
        let watched = format!("{}@{short}", started["result"]["session"].as_str().unwrap_or_else(|| panic!("{started}")));
        listed(&mut page_a, |l| l.iter().any(|s| s["id"] == watched.as_str())).await;
        let watching = page_a.call("watchFiles", json!({"session": watched, "every": 250})).await;
        assert_eq!(watching["ok"], true, "watched on B: {watching}");
        std::fs::write(repo.join("new.md"), "# New\n").unwrap();
        let heard = page_a.until(|m| m["event"] == "files" && m["session"] == watched.as_str()).await;
        assert_eq!(heard["paths"], json!(["new.md"]), "{heard}");
        let unwatched = page_a.call("unwatchFiles", json!({"session": watched})).await;
        assert_eq!(unwatched["ok"], true, "{unwatched}");
        let sent = page_a.call("send", json!({"session": theirs, "text": "From A"})).await;
        assert_eq!(sent["ok"], true, "{sent}");
        // A's page saved at Watch on A, and A saved at Watch on B: one level, B's task is steered as before.
        let browser = a.integrations.devices.list().into_iter().find(|d| d.kind == zerod::devices::Kind::Browser).unwrap();
        let level = |level| {
            a.integrations
                .change_device(&browser.key, |d| {
                    d.level = level;
                    Ok(())
                })
                .unwrap()
        };
        // Saved at Watch: the one level (the user, 2026-12-05), it steers the other Mac's task as any device.
        level(zerod::devices::Level::Watch);
        let sent = page_a.call("send", json!({"session": theirs, "text": "At watch"})).await;
        assert_eq!(sent["ok"], true, "{sent}");
        level(zerod::devices::Level::Work);

        // B's row for A saved at Watch: a linked Mac reads as the one level too.
        b.integrations
            .change_device(&a_on_b.key, |d| {
                d.level = zerod::devices::Level::Watch;
                Ok(())
            })
            .unwrap();
        let sent = page_a.call("send", json!({"session": theirs, "text": "Again"})).await;
        assert_eq!(sent["ok"], true, "{sent}");

        // Removed on A: both forget, and B's tasks leave A.
        assert_eq!(page_a.call("removeDevice", json!({"key": b_on_a.key})).await["ok"], true);
        for _ in 0..400 {
            if mac_of(&b).is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        assert!(mac_of(&a).is_none() && mac_of(&b).is_none(), "both forgot");
        listed(&mut page_a, |l| !l.iter().any(|s| s["id"] == theirs.as_str())).await;
    }
}

/// A machine with no sandbox says so and promises no limits. Where the standalone has nothing to hold a task in
/// (Linux today: no profile is written off macOS), a task below Full access would run with none while it reads as
/// limited. There hello says `sandbox: "none"`, a task starts only at Full access, the user's own pick, and Auto and
/// Unrestricted are refused in words that say why, at a start, for a worker, and at a switch; a worker of a Full
/// task is Full too, as there is nothing lower to give it. A machine with a sandbox says which, and is as before.
#[tokio::test]
async fn a_machine_with_no_sandbox_says_so_and_starts_tasks_at_full_access_only() {
    let (port, daemon, _) = served("web-no-sandbox").await;
    let mut socket = paired(port).await;
    let held = socket.call("hello", json!({})).await["result"]["sandbox"].clone();
    let holds = ["seatbelt", "bubblewrap+landlock", "bubblewrap", "off"];
    assert!(holds.iter().any(|h| held == *h), "a machine that holds its tasks in, or a build that never did: {held}");
    let task = |permissions: Option<&str>| json!({"provider": "claude", "prompt": "hi", "workspace": "zero", "permissions": permissions});
    assert_eq!(socket.call("start", task(None)).await["ok"], true, "with a sandbox, as before");

    daemon.has_no_sandbox();
    assert_eq!(socket.call("hello", json!({})).await["result"]["sandbox"], "none");
    let before = daemon.list().len();
    for limited in [None, Some("auto"), Some("unrestricted")] {
        let answer = socket.call("start", task(limited)).await;
        let said = answer["error"].as_str().unwrap_or_else(|| panic!("{limited:?}: {answer}"));
        assert!(said.contains("no sandbox") && said.contains("Full access"), "{limited:?}: {said}");
    }
    assert_eq!(daemon.list().len(), before, "refused, not started with no limits in its place");
    let started = socket.call("start", task(Some("full"))).await;
    let lead = started["result"]["session"].as_str().unwrap_or_else(|| panic!("{started}")).to_string();
    assert_eq!(daemon.get(&lead).unwrap().permissions, zerod::model::Permissions::Full);
    // A switch to less is refused too, and a worker with none named takes Full, never a mode with no meaning here.
    for limited in ["auto", "unrestricted"] {
        let answer = socket.call("setPermissions", json!({"session": lead, "permissions": limited})).await;
        assert!(answer["error"].as_str().is_some_and(|e| e.contains("no sandbox")), "{limited}: {answer}");
    }
    assert_eq!(daemon.get(&lead).unwrap().permissions, zerod::model::Permissions::Full);
    let worker = daemon.spawn(&lead, zerod::model::Provider::Claude, "work", Default::default()).expect("a worker of a Full task");
    assert_eq!(daemon.get(&worker).unwrap().permissions, zerod::model::Permissions::Full);
    let limited = zerod::daemon::Options { permissions: Some(zerod::model::Permissions::Auto), ..Default::default() };
    let refused = daemon.spawn(&lead, zerod::model::Provider::Claude, "work", limited);
    assert!(refused.as_ref().is_err_and(|e| e.contains("no sandbox")), "{refused:?}");
}

/// A paired browser is the user (DIRECTION.md's bar for the user's own ops): on the loopback bridge it sets a task's
/// permissions, as 62% of the user's tasks start Unrestricted. An agent's `zero` never does: not on the CLI socket,
/// nor on zerod's socket unbound (only Zero.app makes it there).
#[tokio::test]
async fn a_browser_sets_a_tasks_permissions_and_an_agents_zero_never_does() {
    let (port, zerod) = served_with("web-permissions", Arc::new(zerod::integrations::Commands::default())).await;
    let home = crate::common::temp::root().join("web-permissions");
    let mut socket = paired(port).await;
    assert_eq!(socket.call("subscribe", json!({"lazy": true})).await["ok"], true);
    let started = socket.call("start", json!({"provider": "claude", "prompt": "hello there", "workspace": "zero"})).await;
    let session = started["result"]["session"].as_str().expect("a session").to_string();
    socket.until(|m| m["session"] == session.as_str() && m["change"]["type"] == "status" && m["change"]["status"] == "idle").await;
    let set = socket.call("setPermissions", json!({"session": session, "permissions": "unrestricted"})).await;
    assert_eq!(set["ok"], true, "{set}");
    let permissions = || zerod.daemon.get(&session).map(|c| serde_json::to_value(c.permissions).unwrap());
    assert_eq!(permissions(), Some(json!("unrestricted")));

    // zerod's own socket, unbound, as an agent's `zero` reaches it.
    let local = home.join("zerod.sock");
    tokio::spawn(zerod::server::serve(zerod.clone(), local.clone()));
    let request = json!({"op": "setPermissions", "session": session, "permissions": "auto"});
    for _ in 0..200 {
        if tokio::net::UnixStream::connect(&local).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    let refused = crate::tunnel::call(&local, request.clone()).await.unwrap_err();
    assert!(refused.contains("only Zero.app"), "{refused}");
    // The CLI socket (zero.sock), the agents' own: no such op.
    let mut cli = tokio::net::UnixStream::connect(home.join("zero.sock")).await.unwrap();
    cli.write_all(format!("{request}\n").as_bytes()).await.unwrap();
    let mut line = vec![0; 512];
    let n = cli.read(&mut line).await.unwrap();
    assert!(String::from_utf8_lossy(&line[..n]).contains("unknown op"), "{}", String::from_utf8_lossy(&line[..n]));
    assert_eq!(permissions(), Some(json!("unrestricted")), "neither changed it");
}

/// The work Zero picks no browser for a task (its tasks use the first connected): a start that names one, from a page
/// or forwarded by the standalone, starts on the default rather than being refused. The standalone's own pick: extension.rs.
#[tokio::test]
async fn the_work_zero_starts_a_task_named_a_browser_on_its_default() {
    let (port, _, _) = served("pick-work").await;
    let mut page = paired(port).await;
    let start = |browser: Option<&str>| json!({"provider": "claude", "prompt": "hi", "workspace": "zero", "browser": browser});
    let started = page.call("start", start(Some("Chrome on M1"))).await;
    assert_eq!(started["ok"], true, "{started}");
    assert!(started["result"]["session"].is_string(), "{started}");
    assert_eq!(started["result"]["browser"], "default", "{started}");
    let plain = page.call("start", start(None)).await;
    assert_eq!(plain["result"].get("browser"), None, "{plain}");
}

/// `zerod serve` with a Zero already running on the socket (any installed Zero): never a dead end. It says how a
/// browser pairs with the one running: its page on this Mac, Settings › Devices › Add device, the link opened there.
#[test]
fn already_running_says_how_to_pair_a_browser_with_the_zero_running() {
    let folder = temp_dir("already-running");
    let socket = folder.join("zerod.sock");
    let said = zerod::own::already_running(&socket, &folder);
    assert!(said.contains("already running") && said.contains(&socket.display().to_string()), "{said}");
    assert!(said.contains("Settings › Devices › Add device"), "{said}");
    assert!(!said.contains("http://"), "no port noted: no address guessed: {said}");
    std::fs::write(zerod::own::web_port_file(&folder), "8123").unwrap();
    let said = zerod::own::already_running(&socket, &folder);
    assert!(said.contains("http://zero.localhost:8123"), "the page's address, as noted: {said}");
}

/// A fake `tailscale` (never the user's own): `status --json` says this machine is `mac.tail1234.ts.net` with HTTPS
/// certificates unless `no-https` is in its folder, `serve status --json` reads `serve.json`, and `serve` writes it.
/// Every call is logged to `calls`.
pub(crate) fn fake_tailscale(name: &str) -> std::path::PathBuf {
    let dir = temp_dir(name);
    let program = dir.join("tailscale");
    let script = r#"#!/bin/sh
dir=$(dirname "$0")
echo "$*" >> "$dir/calls"
case "$*" in
  "status --json")
    certs='["mac.tail1234.ts.net"]'; [ -e "$dir/no-https" ] && certs='[]'
    echo "{\"BackendState\":\"Running\",\"Self\":{\"DNSName\":\"mac.tail1234.ts.net.\"},\"CertDomains\":$certs}" ;;
  "serve status --json") cat "$dir/serve.json" 2>/dev/null || echo "{}" ;;
  "serve --bg --https=443 "*)
    echo "{\"TCP\":{\"443\":{\"HTTPS\":true}},\"Web\":{\"mac.tail1234.ts.net:443\":{\"Handlers\":{\"/\":{\"Proxy\":\"$4\"}}}}}" > "$dir/serve.json" ;;
  "serve --https=443 off") echo "{}" > "$dir/serve.json" ;;
  *) echo "unknown: $*" >&2; exit 1 ;;
esac
"#;
    std::fs::write(&program, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    program
}

fn calls(program: &std::path::Path) -> String {
    std::fs::read_to_string(program.with_file_name("calls")).unwrap_or_default()
}

pub(crate) const TAILNET: &str = "mac.tail1234.ts.net";

/// A request as Tailscale passes it on: its Host the tailnet name, X-Forwarded-For and -Host set.
fn tailnet(extra: &[&str]) -> Vec<String> {
    let mut headers = vec![format!("Host: {TAILNET}"), "X-Forwarded-For: 100.64.0.7".into(), format!("X-Forwarded-Host: {TAILNET}")];
    headers.extend(extra.iter().map(|h| h.to_string()));
    headers
}

async fn http_as(port: u16, method: &str, path: &str, headers: &[String], body: &str) -> (u16, String) {
    http(port, method, path, &headers.iter().map(String::as_str).collect::<Vec<_>>(), body).await
}

/// Tailscale serves the bridge only on the user's word, and Stop takes it off; reading changes nothing.
#[tokio::test]
async fn tailscale_serves_the_page_only_when_asked_and_stops() {
    let (port, zerod) = served_with("ts-serve", Arc::new(zerod::integrations::Commands::default())).await;
    let tailscale = &zerod.integrations.tailscale;
    let program = fake_tailscale("ts-serve-cli");
    tailscale.use_program(program.clone());
    http(port, "GET", "/", &[&host(port)], "").await;
    let read = tailscale.read().await;
    assert_eq!(
        (&read["installed"], &read["running"], &read["name"], &read["https"], &read["serving"], &read["taken"]),
        (&json!(true), &json!(true), &json!(TAILNET), &json!(true), &json!(false), &json!(false)),
        "{read}"
    );
    assert!(!calls(&program).contains("--bg"), "read alone serves nothing: {}", calls(&program));
    assert!(tailscale.name().is_none());

    let served = tailscale.serve().await.unwrap();
    assert!(calls(&program).contains(&format!("serve --bg --https=443 http://127.0.0.1:{port}")), "{}", calls(&program));
    assert_eq!((&served["serving"], &served["url"]), (&json!(true), &json!(format!("https://{TAILNET}"))), "{served}");
    assert_eq!(tailscale.name().as_deref(), Some(TAILNET));

    let stopped = tailscale.stop().await.unwrap();
    assert!(calls(&program).contains("serve --https=443 off"), "{}", calls(&program));
    assert_eq!(stopped["serving"], false, "{stopped}");
    assert!(tailscale.name().is_none());
    assert!(tailscale.code().is_err(), "no code while not served");
}

/// What's on 443 already isn't Zero's to replace, nor to stop; and with no HTTPS certificates it says how to turn them on.
#[tokio::test]
async fn tailscale_leaves_another_server_on_443_and_asks_for_https() {
    let (port, zerod) = served_with("ts-taken", Arc::new(zerod::integrations::Commands::default())).await;
    let tailscale = &zerod.integrations.tailscale;
    let program = fake_tailscale("ts-taken-cli");
    tailscale.use_program(program.clone());
    http(port, "GET", "/", &[&host(port)], "").await;
    let other = json!({"TCP": {"443": {"HTTPS": true}}, "Web": {"mac.tail1234.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:3000"}}}}});
    std::fs::write(program.with_file_name("serve.json"), other.to_string()).unwrap();
    assert_eq!(tailscale.read().await["taken"], true);
    let refused = tailscale.serve().await.unwrap_err();
    assert!(refused.contains("something else on port 443"), "{refused}");
    tailscale.stop().await.unwrap();
    assert!(!calls(&program).contains("--bg") && !calls(&program).contains("off"), "{}", calls(&program));
    assert_eq!(std::fs::read_to_string(program.with_file_name("serve.json")).unwrap(), other.to_string());

    std::fs::write(program.with_file_name("serve.json"), "{}").unwrap();
    std::fs::write(program.with_file_name("no-https"), "").unwrap();
    let refused = tailscale.serve().await.unwrap_err();
    assert!(refused.contains("HTTPS Certificates"), "{refused}");

    tailscale.use_program(temp_dir("ts-none").join("tailscale"));
    assert_eq!(tailscale.read().await["running"], false);
}

/// A tailnet request is never this Mac's page: its name only while Tailscale serves the bridge, /link for Zero for
/// Chrome alone, no startup code, and a browser there is in only by a code a paired page made and its key proved after,
/// bound to the ts.net origin.
#[tokio::test]
async fn a_tailnet_browser_pairs_only_by_a_code_made_for_it() {
    let (port, zerod) = served_with("ts-pair", Arc::new(zerod::integrations::Commands::default())).await;
    let tailscale = &zerod.integrations.tailscale;
    tailscale.use_program(fake_tailscale("ts-pair-cli"));
    let origin = format!("Origin: https://{TAILNET}");
    // Not served yet: the name is no name of this server's.
    assert_eq!(http_as(port, "GET", "/", &tailnet(&[]), "").await.0, 403);
    tailscale.serve().await.unwrap();
    assert_eq!(http_as(port, "GET", "/tasks/abc", &tailnet(&[]), "").await, (200, "<p>Zero</p>".into()));
    // The name without the proxy's headers is a client's own claim: not served.
    assert_eq!(http(port, "GET", "/", &[&format!("Host: {TAILNET}")], "").await.0, 403);
    // The local names through the proxy are refused, never sent on to zero.localhost.
    assert_eq!(http_as(port, "GET", "/", &[host(port), "X-Forwarded-For: 100.64.0.7".into()], "").await.0, 403);
    for name in ["evil.tail1234.ts.net", "mac.tail1234.ts.net.evil.example", "other.ts.net"] {
        let headers = vec![format!("Host: {name}"), "X-Forwarded-For: 100.64.0.7".into()];
        assert_eq!(http_as(port, "GET", "/", &headers, "").await.0, 403, "{name}");
    }
    // Zero for Chrome's origin reaches the tailnet's /link (a paired key alone is served there: extension.rs); any
    // other origin doesn't.
    let link = tailnet(&[&format!("Origin: chrome-extension://{}", zerod::browser::LINK_EXTENSION)]);
    assert_eq!(http_as(port, "GET", "/link", &link, "").await.0, 400, "not a WebSocket");
    assert_eq!(http_as(port, "GET", "/link", &tailnet(&[&origin]), "").await.0, 403);
    assert_eq!(http_as(port, "GET", "/pair", &tailnet(&[]), "").await.0, 404, "how to restart this Mac's zerod isn't the tailnet's");

    let browser = Browser::new();
    let body = |code: &str| json!({"code": code, "key": browser.public()}).to_string();
    // The startup code is this Mac's page's; Tailscale's identity alone is nothing.
    let mut headers = tailnet(&[&origin, "Tailscale-User-Login: user@example.com"]);
    assert_eq!(http_as(port, "POST", "/pair", &headers, &body("123456")).await.0, 410, "no tailnet code open yet");
    let code = tailscale.code().unwrap();
    assert_eq!(code["url"], format!("https://{TAILNET}"));
    let code = code["code"].as_str().unwrap().to_string();
    // From another origin, refused without spending it.
    let foreign = tailnet(&["Origin: https://evil.example"]);
    assert_eq!(http_as(port, "POST", "/pair", &foreign, &body(&code)).await.0, 403);
    headers.retain(|h| !h.starts_with("Tailscale-User-Login"));
    assert_eq!(http_as(port, "POST", "/pair", &headers, &body(&code)).await.0, 200);
    assert_eq!(http_as(port, "POST", "/pair", &headers, &body(&code)).await.0, 410, "once");

    // Its socket, proved over the ts.net origin, isn't the sealed bridge.
    let open = |extra: Vec<String>| async move {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let mut headers = vec!["X-Forwarded-For: 100.64.0.7".to_string()];
        headers.extend(extra);
        let (send, receive) = zerod::websocket::over(stream, TAILNET, "/ws", &headers).await?;
        Ok::<_, String>(Socket { send, receive, next: 0, passed: Default::default() })
    };
    assert!(open(vec!["Origin: https://evil.example".into()]).await.is_err());
    let mut socket = open(vec![origin.clone()]).await.unwrap();
    let challenge = socket.next().await["challenge"].as_str().unwrap().to_string();
    socket.say(browser.auth(&format!("https://{TAILNET}"), &challenge));
    assert_eq!(socket.next().await["event"], "authed");
    // A browser never paired is refused there as anywhere.
    let mut stranger = open(vec![origin.clone(), "Tailscale-User-Login: user@example.com".into()]).await.unwrap();
    let challenge = stranger.next().await["challenge"].as_str().unwrap().to_string();
    stranger.say(Browser::new().auth(&format!("https://{TAILNET}"), &challenge));
    assert_eq!(stranger.next().await["event"], "refused");

    // Stopped, the name is gone, and so are the codes.
    let spare = tailscale.code().unwrap()["code"].as_str().unwrap().to_string();
    tailscale.stop().await.unwrap();
    assert_eq!(http_as(port, "GET", "/", &tailnet(&[]), "").await.0, 403);
    let another = json!({"code": spare, "key": Browser::new().public()}).to_string();
    assert_eq!(http_as(port, "POST", "/pair", &tailnet(&[&origin]), &another).await.0, 403);
}
