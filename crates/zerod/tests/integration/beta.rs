//! zero-beta (beta.rs, web.rs, fake_agent.rs): the web bridge's pairing and its refusals, and the fake agent, in every
//! build; the isolation itself only in a beta build (`make beta-test`).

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

#[test]
fn the_handshake_answers_as_rfc_6455_says() {
    assert_eq!(zerod::web::accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
}

/// zerod on a home of its own, its agents the fake, its web bridge on a free port with code 123456 and `ui` as its files.
async fn beta(name: &str) -> (u16, Arc<zerod::daemon::Daemon>, Arc<zerod::inbox::Inbox>) {
    let home = temp_dir(name);
    let cli = home.join("zero.sock");
    let inbox = zerod::inbox::Inbox::open(None, vec![]);
    inbox.configure(Duration::ZERO, 3600);
    let daemon = zerod::daemon::Daemon::open(&home, zerod::fake_agent::runtime(cli.clone(), Duration::from_millis(1))).unwrap();
    daemon.place(&home);
    zerod::bridge::Bridge::start(daemon.clone(), inbox.clone());
    tokio::spawn(zerod::cli::serve(inbox.clone(), cli));
    let commands = || Arc::new(zerod::integrations::Commands::default());
    let integrations = zerod::integrations::Integrations::open(&home, commands());
    let zerod = zerod::server::Zerod {
        daemon: daemon.clone(),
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
        // No app: nothing on the socket is the user.
        peers: Arc::new(|_| false),
        mesh: Default::default(),
    };
    let ui = home.join("ui");
    std::fs::create_dir_all(ui.join("assets")).unwrap();
    std::fs::write(ui.join("index.html"), "<p>Zero</p>").unwrap();
    std::fs::write(ui.join("assets/app.js"), "go()").unwrap();
    std::fs::write(home.join("secret.txt"), "not for the web").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let admit = zerod::web::code("123456", Duration::from_secs(60));
    let web = zerod::web::Web { zerod, files: zerod::web::Files::Folder(ui), admit };
    tokio::spawn(zerod::web::serve(listener, Arc::new(web)));
    (port, daemon, inbox)
}

/// One HTTP request, its status and body.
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

fn host(port: u16) -> String {
    format!("Host: 127.0.0.1:{port}")
}

fn origin(port: u16) -> String {
    format!("Origin: http://127.0.0.1:{port}")
}

async fn pair(port: u16, code: &str) -> (u16, Value) {
    let (status, body) = http(port, "POST", "/pair", &[&host(port), &origin(port)], &json!({"code": code}).to_string()).await;
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
}

/// A WebSocket to /ws with these headers, its first message `auth` with `secret`, and what came back first.
struct Socket {
    send: tokio::sync::mpsc::UnboundedSender<zerod::websocket::Message>,
    receive: tokio::sync::mpsc::UnboundedReceiver<zerod::websocket::Message>,
    next: u64,
}

impl Socket {
    async fn open(port: u16, headers: &[String]) -> Result<Socket, String> {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (send, receive) = zerod::websocket::over(stream, &format!("127.0.0.1:{port}"), "/ws", headers).await?;
        Ok(Socket { send, receive, next: 0 })
    }

    fn say(&self, message: Value) {
        self.send.send(zerod::websocket::Message::Text(message.to_string())).unwrap()
    }

    /// The next message; Null once it's closed.
    async fn next(&mut self) -> Value {
        loop {
            match tokio::time::timeout(Duration::from_secs(5), self.receive.recv()).await.expect("nothing came") {
                Some(zerod::websocket::Message::Text(text)) => return serde_json::from_str(&text).unwrap(),
                Some(_) => continue,
                None => return Value::Null,
            }
        }
    }

    async fn authed(port: u16, secret: &str) -> Value {
        let mut socket = Socket::open(port, &[origin(port)]).await.unwrap();
        socket.say(json!({"op": "auth", "secret": secret}));
        socket.next().await
    }

    /// A request and its answer, events before it passed by.
    async fn call(&mut self, op: &str, fields: Value) -> Value {
        self.next += 1;
        let mut request = json!({"id": self.next, "op": op});
        request.as_object_mut().unwrap().extend(fields.as_object().cloned().unwrap_or_default());
        self.say(request);
        loop {
            let message = self.next().await;
            if message["id"] == self.next || message.is_null() {
                return message;
            }
        }
    }

    /// Events until one matches.
    async fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            let message = self.next().await;
            assert!(!message.is_null(), "closed before it came");
            if wanted(&message) {
                return message;
            }
        }
    }
}

async fn paired(port: u16) -> Socket {
    let (status, body) = pair(port, "123456").await;
    assert_eq!(status, 200, "{body}");
    let mut socket = Socket::open(port, &[origin(port)]).await.unwrap();
    socket.say(json!({"op": "auth", "secret": body["secret"]}));
    assert_eq!(socket.next().await["event"], "authed");
    socket
}

#[tokio::test]
async fn the_ui_is_served_to_its_own_host_only() {
    let (port, _, _) = beta("web-files").await;
    assert_eq!(http(port, "GET", "/", &[&host(port)], "").await, (200, "<p>Zero</p>".into()));
    assert_eq!(http(port, "GET", "/assets/app.js", &[&format!("Host: localhost:{port}")], "").await.1, "go()");
    assert_eq!(http(port, "GET", "/tasks/abc", &[&host(port)], "").await.1, "<p>Zero</p>", "a client route is the app's page");
    assert_eq!(http(port, "GET", "/../secret.txt", &[&host(port)], "").await.0, 404, "nothing above its folder");
    assert_eq!(http(port, "GET", "/", &["Host: evil.example"], "").await.0, 403, "a rebound name is refused");
    assert_eq!(http(port, "GET", "/", &[], "").await.0, 403, "no Host, nothing");
}

#[tokio::test]
async fn pairing_refuses_a_wrong_code_a_burnt_one_and_a_foreign_page() {
    let (port, _, _) = beta("web-pair").await;
    let foreign = http(port, "POST", "/pair", &[&host(port), "Origin: http://evil.example"], r#"{"code":"123456"}"#).await;
    assert_eq!(foreign.0, 403, "another site's page can't pair");
    let missing = http(port, "POST", "/pair", &[&host(port)], r#"{"code":"123456"}"#).await;
    assert_eq!(missing.0, 403, "nor a request that names no page");
    let rebound = http(port, "POST", "/pair", &["Host: evil.example", &origin(port)], r#"{"code":"123456"}"#).await;
    assert_eq!(rebound.0, 403);
    for _ in 0..zerod::web::TRIES {
        assert_eq!(pair(port, "000000").await.0, 403);
    }
    let (status, body) = pair(port, "123456").await;
    assert_eq!(status, 410, "burnt after five wrong tries: {body}");
    assert!(body.get("secret").is_none());
}

#[tokio::test]
async fn a_socket_refuses_a_missing_or_wrong_secret_and_a_foreign_page() {
    let (port, _, _) = beta("web-secret").await;
    let (_, body) = pair(port, "123456").await;
    let secret = body["secret"].as_str().unwrap().to_string();
    assert_eq!(pair(port, "123456").await.0, 410, "a code pairs one browser");
    assert!(Socket::open(port, &["Origin: http://evil.example".into()]).await.is_err(), "another site's page gets no socket");
    assert!(Socket::open(port, &[]).await.is_err(), "nor one that names no page");
    for wrong in ["", "0".repeat(64).as_str(), &secret[1..]] {
        assert_eq!(Socket::authed(port, wrong).await["event"], "refused", "{wrong:?}");
    }
    let mut unproved = Socket::open(port, &[origin(port)]).await.unwrap();
    unproved.say(json!({"id": 1, "op": "list"}));
    assert_eq!(unproved.next().await["event"], "refused", "nothing is answered before the secret");
    assert_eq!(Socket::authed(port, &secret).await["event"], "authed");
}

#[tokio::test]
async fn a_browser_has_a_phones_grant_and_never_the_apps() {
    let (port, _, _) = beta("web-grant").await;
    let mut socket = paired(port).await;
    assert_eq!(socket.call("list", json!({})).await["ok"], true);
    assert_eq!(socket.call("workspaces", json!({})).await["ok"], true);
    assert_eq!(socket.call("signIns", json!({})).await["ok"], true, "a phone's: its accounts' use");
    // The app's own ops above Work, and what no device makes.
    for op in ["configure", "saveSignIn", "saveWorkspace", "restart", "devices", "saveDevice", "asDevice", "agentAsk", "create", "gitKey"] {
        let answer = socket.call(op, json!({})).await;
        assert_eq!(answer["ok"], false, "{op}: {answer}");
        assert!(answer["error"].as_str().unwrap().contains("isn't open to this device"), "{op}: {answer}");
    }
}

#[tokio::test]
async fn a_browser_starts_a_task_reads_the_reply_and_answers_its_ask() {
    let (port, _, _) = beta("web-task").await;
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
    let (port, _, _) = beta("web-approve").await;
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
    let (port, _, _) = beta("web-interrupt").await;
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
async fn a_huge_frame_before_the_secret_closes_the_socket() {
    let (port, _, _) = beta("web-huge").await;
    let mut stream = raw_socket(port).await;
    // A text frame's header saying 256 MB, masked, and nothing after it.
    let mut header = vec![0x81, 0x80 | 127];
    header.extend((256u64 << 20).to_be_bytes());
    header.extend([1, 2, 3, 4]);
    stream.write_all(&header).await.unwrap();
    assert!(closes(&mut stream).await, "refused at the header, not waiting for 256 MB");
}

#[tokio::test]
async fn fragments_past_the_cap_after_the_secret_close_the_socket() {
    let (port, _, _) = beta("web-fragments").await;
    let (_, body) = pair(port, "123456").await;
    let mut stream = raw_socket(port).await;
    let auth = json!({"op": "auth", "secret": body["secret"]}).to_string();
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

/// The isolation, as a beta build has it.
#[cfg(feature = "beta")]
mod isolated {
    use super::*;
    use std::path::PathBuf;
    use tokio::io::AsyncBufReadExt;

    #[test]
    fn its_folder_is_its_own() {
        assert!(zerod::beta::isolated());
        assert!(zerod::beta::zero_home().ends_with(".zero-beta"));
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
        let home = temp_dir("beta-env");
        zerod::beta::set_sockets(&home.join("zero.sock"), &home.join("zerod.sock"));
        let user = std::env::var("HOME").unwrap();
        let login = [("ZERO_SOCKET".to_string(), format!("{user}/.zero/zero.sock")), ("HOME".into(), user.clone())];
        let env = zerod::process::environment(login.into_iter(), "s1");
        let get = |k: &str| env.iter().filter(|(n, _)| n == k).map(|(_, v)| v.clone()).collect::<Vec<_>>();
        assert_eq!(get("ZERO_SOCKET"), [home.join("zero.sock").to_string_lossy()]);
        assert_eq!(get("ZERO_DAEMON"), [home.join("zerod.sock").to_string_lossy()]);
        assert!(env.iter().all(|(_, v)| !v.contains("/.zero/")), "nothing names the user's Zero: {env:?}");
    }

    /// The built zero-beta, run as `serve` on a home of its own: it opens nothing in ~/.zero and leaves port 47120.
    #[tokio::test]
    async fn the_running_beta_keeps_out_of_the_users_zero() {
        let home = temp_dir("beta-run");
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
            if let Some(rest) = line.split("http://127.0.0.1:").nth(1) {
                port = rest.split_whitespace().next().unwrap().parse().unwrap();
                break;
            }
        }
        // Its own socket answers no one as the user: there's no app.
        let (read, mut write) = tokio::net::UnixStream::connect(home.join("zerod.sock")).await.unwrap().into_split();
        write.write_all(b"{\"id\":1,\"op\":\"choose\",\"ask\":\"x\",\"option\":0}\n").await.unwrap();
        let refused = tokio::io::BufReader::new(read).lines().next_line().await.unwrap().unwrap();
        assert!(refused.contains("only Zero.app does it"), "{refused}");
        // The slice, end to end through the real binary: pair, start, the reply, an ask answered.
        let (status, body) = pair(port, &code).await;
        assert_eq!(status, 200, "{body}");
        let mut socket = Socket::open(port, &[origin(port)]).await.unwrap();
        socket.say(json!({"op": "auth", "secret": body["secret"]}));
        assert_eq!(socket.next().await["event"], "authed");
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
        let open = std::process::Command::new("/usr/sbin/lsof").args(["-n", "-P", "-p", &pid]).output().unwrap();
        let open = String::from_utf8_lossy(&open.stdout);
        let user = PathBuf::from(std::env::var("HOME").unwrap());
        assert!(!open.contains(&format!("{}/", user.join(".zero").display())), "{open}");
        assert!(!open.contains(":47120"), "{open}");
        assert!(open.lines().filter(|l| l.contains("LISTEN")).all(|l| l.contains("127.0.0.1:")), "localhost only: {open}");
        child.kill().await.unwrap();
    }
}
