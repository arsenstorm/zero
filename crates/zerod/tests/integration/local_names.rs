//! zero.test (local_names.rs): every dev server on this machine by name, over HTTPS with this machine's own CA, and
//! the names answered by zerod's DNS. Each test listens on ports of its own (port 0), never Zero's.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::client::danger::ServerCertVerifier;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{self, ClientConfig, RootCertStore};
use zerod::local_names;

use crate::federation::{Mac, mac};

struct Named {
    m: Mac,
    dns: SocketAddr,
    tls: SocketAddr,
    /// api's own name: api.<this machine>.zero.test.
    api: String,
    upstream: u16,
}

/// A world serving names on ports of its own, with `api` (an echo server, exposed by the user) under its own name,
/// app.example.test and *.preview.test.
async fn named(name: &str) -> Named {
    let m = mac(name).await;
    let (dns, tls) = listen(&m).await;
    let upstream = echo();
    let task = m.task().await;
    let hosts = vec!["app.example.test".into(), "*.preview.test".into()];
    m.zerod.daemon.expose_server(&task, "api", upstream, hosts, false).unwrap();
    let api = format!("api.{}.zero.test", local_names::machine());
    Named { m, dns, tls, api, upstream }
}

/// `m`'s DNS and HTTPS for names, on ports of their own.
pub(crate) async fn listen(m: &Mac) -> (SocketAddr, SocketAddr) {
    let dns = local_names::dns(&m.zerod, "127.0.0.1:0".parse().unwrap()).await.unwrap();
    let tls = local_names::https(&m.zerod, "127.0.0.1:0".parse().unwrap()).await.unwrap();
    (dns, tls)
}

/// An upstream that answers each request with what it was sent (its head, then its body read as the head says), on
/// one connection as long as the client keeps it; after an Upgrade, it says 101 and echoes bytes.
pub(crate) fn echo() -> u16 {
    echo_on("127.0.0.1:0")
}

/// The same, on `address` alone (`[::1]:0`: a server, vite's, that listens on IPv6's loopback only).
fn echo_on(address: &str) -> u16 {
    serve(address, None)
}

/// An echo upstream that refuses every Host but `localhost` as vite 8 does, and counts its refusals: a chunked 403
/// "Blocked request. This host", and for an upgrade the `ws` library's 400, which says nothing of the Host.
fn refusing() -> (u16, Arc<AtomicUsize>) {
    let refused = Arc::new(AtomicUsize::new(0));
    (serve("127.0.0.1:0", Some(refused.clone())), refused)
}

fn serve(address: &str, refused: Option<Arc<AtomicUsize>>) -> u16 {
    let listener = TcpListener::bind(address).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let refused = refused.clone();
            std::thread::spawn(move || echo_one(stream, refused));
        }
    });
    port
}

fn echo_one(stream: std::net::TcpStream, refused: Option<Arc<AtomicUsize>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut out = stream;
    let line = |reader: &mut BufReader<std::net::TcpStream>| {
        let mut line = String::new();
        (reader.read_line(&mut line).unwrap_or(0) > 0).then_some(line)
    };
    loop {
        let mut head = String::new();
        loop {
            let Some(next) = line(&mut reader) else { return };
            head.push_str(&next);
            if next == "\r\n" {
                break;
            }
        }
        let lower = head.to_ascii_lowercase();
        let host = lower.split("\r\nhost: ").nth(1).and_then(|rest| rest.split("\r\n").next()).unwrap_or("").to_string();
        let refuse = refused.as_ref().filter(|_| host.split(':').next() != Some("localhost"));
        if lower.contains("\r\nupgrade: websocket") && refuse.is_some() {
            let _ = out.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 11\r\n\r\nBad Request");
            return;
        }
        if lower.contains("\r\nupgrade: websocket") {
            let _ = out.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n");
            let _ = std::io::copy(&mut reader, &mut out);
            return;
        }
        let mut body = vec![];
        if let Some(length) = lower.split("\r\ncontent-length: ").nth(1) {
            body.resize(length.split("\r\n").next().unwrap().trim().parse().unwrap(), 0);
            reader.read_exact(&mut body).unwrap();
        } else if lower.contains("\r\ntransfer-encoding: chunked") {
            loop {
                let size = usize::from_str_radix(line(&mut reader).unwrap().trim(), 16).unwrap();
                let mut chunk = vec![0; size + 2];
                reader.read_exact(&mut chunk).unwrap();
                if size == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..size]);
            }
        }
        if let Some(refused) = refuse {
            refused.fetch_add(1, Ordering::SeqCst);
            let why = format!(
                "Blocked request. This host (\"{host}\") is not allowed.\nTo allow this host, add \"{host}\" to `server.allowedHosts`."
            );
            let _ = write!(out, "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n");
            if !head.starts_with("HEAD ") {
                let _ = write!(out, "{:x}\r\n{why}\r\n0\r\n\r\n", why.len());
            }
            continue;
        }
        if head.starts_with("GET /redirect ") {
            let _ = write!(out, "HTTP/1.1 302 Found\r\nLocation: http://{host}/landed\r\nContent-Length: 0\r\n\r\n");
            continue;
        }
        let answer = format!("{head}{}", String::from_utf8_lossy(&body));
        let _ = write!(out, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{answer}", answer.len());
    }
}

/// A TLS connection to the proxy that trusts this machine's CA alone, for `sni`.
async fn connect(n: &Named, sni: &str) -> std::io::Result<TlsStream<TcpStream>> {
    connect_to(&n.m, n.tls, sni).await
}

pub(crate) async fn connect_to(m: &Mac, tls: SocketAddr, sni: &str) -> std::io::Result<TlsStream<TcpStream>> {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(m.zerod.daemon.names.ca().unwrap().der().to_vec())).unwrap();
    let config = ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let tcp = TcpStream::connect(tls).await?;
    connector.connect(ServerName::try_from(sni.to_string()).unwrap(), tcp).await
}

/// One response on `stream`: its status line and its body (Content-Length's worth).
pub(crate) async fn response(stream: &mut TlsStream<TcpStream>) -> (String, String) {
    let mut got = vec![];
    let mut byte = [0u8; 1];
    while !got.ends_with(b"\r\n\r\n") {
        assert_eq!(stream.read(&mut byte).await.unwrap(), 1, "the connection ended mid-head: {}", String::from_utf8_lossy(&got));
        got.push(byte[0]);
    }
    let head = String::from_utf8(got).unwrap();
    let length: usize = (head.to_ascii_lowercase().split("content-length: ").nth(1))
        .map(|rest| rest.split("\r\n").next().unwrap().trim().parse().unwrap())
        .unwrap_or(0);
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await.unwrap();
    (head.lines().next().unwrap().to_string(), String::from_utf8(body).unwrap())
}

/// One answer's head on `stream`, its body left unread.
async fn head_of(stream: &mut TlsStream<TcpStream>) -> String {
    let mut head = vec![];
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.unwrap();
        head.push(byte[0]);
    }
    String::from_utf8(head).unwrap()
}

/// The DNS answer for `name` of `kind` (1 A, 28 AAAA): its rcode and its addresses.
fn ask(dns: SocketAddr, name: &str, kind: u16) -> (u8, Vec<[u8; 4]>) {
    let mut query = vec![0x12, 0x34, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in name.split('.') {
        query.push(label.len() as u8);
        query.extend_from_slice(label.as_bytes());
    }
    query.extend([0, (kind >> 8) as u8, kind as u8, 0, 1]);
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    socket.send_to(&query, dns).unwrap();
    let mut reply = [0u8; 512];
    let n = socket.recv(&mut reply).unwrap();
    let reply = &reply[..n];
    assert_eq!(&reply[..2], &[0x12, 0x34], "the query's id");
    assert!(reply[2] & 0x80 != 0, "an answer");
    let answers = u16::from_be_bytes([reply[6], reply[7]]) as usize;
    // Each answer here: a pointer to the question's name, then type, class, TTL, length 4, the address.
    let first = query.len();
    let addresses = (0..answers).map(|i| reply[first + i * 16 + 12..first + i * 16 + 16].try_into().unwrap()).collect();
    (reply[3] & 0x0f, addresses)
}

#[tokio::test]
async fn a_servers_names_resolve_here_and_no_other_does() {
    let n = named("names-dns").await;
    let dns = n.dns;
    let api = n.api.clone();
    let answers = tokio::task::spawn_blocking(move || {
        [
            ask(dns, &api, 1),
            ask(dns, "app.example.test", 1),
            ask(dns, "pr-12.preview.test", 1),
            ask(dns, &api, 28),
            ask(dns, "nothing.zero.test", 1),
            ask(dns, "other.test", 1),
        ]
    })
    .await
    .unwrap();
    let here = (0, vec![[127, 0, 0, 1]]);
    assert_eq!(answers[0], here, "its own name");
    assert_eq!(answers[1], here, "a --host name");
    assert_eq!(answers[2], here, "under a --host wildcard");
    assert_eq!(answers[3], (0, vec![]), "no AAAA: ::1's 443 isn't Zero's");
    assert_eq!(answers[4].0, 3, "no such server: NXDOMAIN");
    assert_eq!(answers[5].0, 3, "a .test name no server has");
}

#[tokio::test]
async fn https_by_name_reaches_the_server_with_forwarded_headers_request_after_request() {
    let n = named("names-https").await;
    let mut tls = connect(&n, &n.api).await.unwrap();
    let get = format!("GET /a HTTP/1.1\r\nHost: {}\r\nX-Forwarded-For: 6.6.6.6\r\nForwarded: for=6.6.6.6\r\n\r\n", n.api);
    tls.write_all(get.as_bytes()).await.unwrap();
    let (status, echoed) = response(&mut tls).await;
    assert_eq!(status, "HTTP/1.1 200 OK");
    assert!(echoed.starts_with("GET /a HTTP/1.1\r\n"), "{echoed}");
    assert!(echoed.contains(&format!("\r\nHost: {}\r\n", n.api)), "a server that takes its name sees it: {echoed}");
    assert!(echoed.contains("X-Forwarded-Proto: https\r\n"), "{echoed}");
    assert!(echoed.contains(&format!("X-Forwarded-Host: {}\r\n", n.api)), "{echoed}");
    assert!(echoed.contains("X-Forwarded-For: 127.0.0.1\r\n") && !echoed.contains("6.6.6.6"), "the client's own are dropped: {echoed}");

    // A chunked body, then another request on the same connection: each is still read and forwarded as one.
    let post = format!(
        "POST /b HTTP/1.1\r\nHost: {}\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\nGET /c HTTP/1.1\r\nHost: {0}\r\n\r\n",
        n.api
    );
    tls.write_all(post.as_bytes()).await.unwrap();
    let (_, posted) = response(&mut tls).await;
    assert!(posted.starts_with("POST /b") && posted.ends_with("hello world"), "{posted}");
    let (_, next) = response(&mut tls).await;
    assert!(next.starts_with("GET /c") && next.contains("X-Forwarded-Proto: https\r\n"), "{next}");

    let mut defense = connect(&n, "app.example.test").await.unwrap();
    defense.write_all(b"GET / HTTP/1.1\r\nHost: app.example.test:443\r\n\r\n").await.unwrap();
    let (status, echoed) = response(&mut defense).await;
    assert!(status.ends_with("200 OK") && echoed.contains("X-Forwarded-Host: app.example.test"), "{echoed}");
    assert!(echoed.contains("\r\nHost: app.example.test:443\r\n"), "a --host name is the app's to see: {echoed}");
}

/// vite listens on [::1] alone: its name reaches it, here and from a linked machine, and it counts as ready.
#[tokio::test]
async fn a_server_on_ipv6_loopback_alone_is_reached_by_its_name() {
    let n = named("names-v6").await;
    let upstream = echo_on("[::1]:0");
    let task = n.m.task().await;
    n.m.zerod.daemon.expose_server(&task, "vsix", upstream, vec![], false).unwrap();
    assert!(zerod::servers::ready(upstream, None).await, "ready on [::1]");
    let name = format!("vsix.{}.zero.test", local_names::machine());
    let mut tls = connect(&n, &name).await.unwrap();
    tls.write_all(format!("GET /v6 HTTP/1.1\r\nHost: {name}\r\n\r\n").as_bytes()).await.unwrap();
    let (status, echoed) = response(&mut tls).await;
    assert_eq!(status, "HTTP/1.1 200 OK", "{echoed}");

    let (a, b, _links) = crate::cross_machine::linked_pair("names-v6-linked").await;
    let (_, there) = listen(&a).await;
    let task = b.task().await;
    let upstream = echo_on("[::1]:0");
    b.zerod.daemon.expose_server(&task, "vsixthere", upstream, vec![], false).unwrap();
    local_names::refresh(&a.zerod).await;
    let name = format!("vsixthere.{}.zero.test", local_names::machine());
    let mut stream = connect_to(&a, there, &name).await.unwrap();
    stream.write_all(format!("GET /v6 HTTP/1.1\r\nHost: {name}\r\n\r\n").as_bytes()).await.unwrap();
    let (status, echoed) = response(&mut stream).await;
    assert_eq!(status, "HTTP/1.1 200 OK", "{echoed}");
}

#[tokio::test]
async fn an_unknown_name_gets_no_certificate_and_a_request_for_another_name_is_refused() {
    let n = named("names-refused").await;
    assert!(connect(&n, "nothing.zero.test").await.is_err(), "no server, no certificate");
    assert!(connect(&n, "example.com").await.is_err(), "nor for a name outside .test");

    let mut other = connect(&n, &n.api).await.unwrap();
    other.write_all(b"GET / HTTP/1.1\r\nHost: app.example.test\r\n\r\n").await.unwrap();
    assert!(response(&mut other).await.0.contains(" 421 "), "a Host isn't its connection's name");

    let mut both = connect(&n, &n.api).await.unwrap();
    let smuggled = format!("POST / HTTP/1.1\r\nHost: {}\r\nContent-Length: 4\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n", n.api);
    both.write_all(smuggled.as_bytes()).await.unwrap();
    assert!(response(&mut both).await.0.contains(" 400 "), "Content-Length and chunked at once");

    for (what, request) in [
        ("two Hosts", format!("GET / HTTP/1.1\r\nHost: {0}\r\nHost: app.example.test\r\n\r\n", n.api)),
        ("a bare line feed", format!("GET / HTTP/1.1\r\nHost: {0}\r\nX-A: 1\nHost: app.example.test\r\n\r\n", n.api)),
    ] {
        let mut odd = connect(&n, &n.api).await.unwrap();
        odd.write_all(request.as_bytes()).await.unwrap();
        assert!(response(&mut odd).await.0.contains(" 400 "), "{what}");
    }
}

#[tokio::test]
async fn a_websocket_passes_both_ways() {
    let n = named("names-websocket").await;
    let mut tls = connect(&n, &n.api).await.unwrap();
    let upgrade = format!("GET /hmr HTTP/1.1\r\nHost: {}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n", n.api);
    tls.write_all(upgrade.as_bytes()).await.unwrap();
    let mut head = vec![];
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        tls.read_exact(&mut byte).await.unwrap();
        head.push(byte[0]);
    }
    assert!(head.starts_with(b"HTTP/1.1 101"), "{}", String::from_utf8_lossy(&head));
    tls.write_all(b"ping").await.unwrap();
    let mut pong = [0u8; 4];
    tls.read_exact(&mut pong).await.unwrap();
    assert_eq!(&pong, b"ping");
}

#[tokio::test]
async fn the_ca_signs_for_test_names_alone_and_is_kept() {
    let n = named("names-ca").await;
    let ca = n.m.zerod.daemon.names.ca().unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(ca.der().to_vec())).unwrap();
    let verifier = rustls::client::WebPkiServerVerifier::builder(Arc::new(roots)).build().unwrap();
    let verify = |name: &str| {
        let leaf = ca.leaf(name).unwrap();
        verifier.verify_server_cert(&leaf.cert[0], &[], &ServerName::try_from(name.to_string()).unwrap(), &[], UnixTime::now())
    };
    assert!(verify(&n.api).is_ok(), "{:?}", verify(&n.api));
    assert!(verify("localhost").is_ok(), "{:?}", verify("localhost"));
    assert!(verify("example.com").is_err(), "the CA's own constraint refuses a name outside .test, whoever asks");

    let again = zerod::local_names::Names::open(&n.m.home);
    assert_eq!(again.ca().unwrap().der(), ca.der(), "one CA per machine, kept");
    let _ = n.upstream;
}

#[tokio::test]
async fn hosts_are_test_names_and_no_two_servers_share_one() {
    let n = named("names-hosts").await;
    let task = n.m.task().await;
    for bad in ["example.com", "evil.zero.test", "zero.test", "*.zero.test", "*.test", "UPPER.test", "a..test"] {
        let refused = n.m.zerod.daemon.expose_server(&task, "other", n.upstream, vec![bad.into()], false);
        assert!(refused.is_err(), "{bad} taken");
    }
    let taken = n.m.zerod.daemon.expose_server(&task, "other", n.upstream, vec!["app.example.test".into()], false);
    assert!(taken.is_err_and(|e| e.contains("api")), "another server's name");
    let under = n.m.zerod.daemon.expose_server(&task, "other", n.upstream, vec!["pr-1.preview.test".into()], false);
    assert!(under.is_err_and(|e| e.contains("api")), "a name under another server's wildcard");
    let over = n.m.zerod.daemon.expose_server(&task, "other", n.upstream, vec!["*.example.test".into()], false);
    assert!(over.is_err_and(|e| e.contains("api")), "a wildcard over another server's name");
}

#[tokio::test]
async fn a_servers_link_is_its_name_once_names_resolve() {
    let n = named("names-link").await;
    let link = |d: &zerod::daemon::Daemon| d.servers(None)[0].link.clone();
    assert_eq!(link(&n.m.zerod.daemon), format!("http://localhost:{}", n.upstream), "until the user's setup, the port");
    n.m.zerod.daemon.names.noted(true, false);
    assert_eq!(link(&n.m.zerod.daemon), format!("https://{}:{}", n.api, local_names::TLS_PORT));
    n.m.zerod.daemon.names.noted(true, true);
    assert_eq!(link(&n.m.zerod.daemon), format!("https://{}", n.api), "plain names: 127.0.0.2:443 is Zero's");
    let (_, answers) = tokio::task::spawn_blocking({
        let (dns, api) = (n.dns, n.api.clone());
        move || ask(dns, &api, 1)
    })
    .await
    .unwrap();
    assert_eq!(answers, [[127, 0, 0, 2]], "and its names answer there");
}

/// A linked machine's server by its name here: this machine's DNS answers it, its proxy ends TLS with this machine's
/// CA and carries the bytes over the link, both ways, a megabyte at once and a WebSocket too. The other machine opens
/// only a server it has, never a port of Zero's.
#[tokio::test]
async fn a_linked_machines_server_is_reached_by_its_name_here() {
    let (a, b, _links) = crate::cross_machine::linked_pair("names-linked").await;
    let (dns, tls) = listen(&a).await;
    let task = b.task().await;
    let upstream = echo();
    b.zerod.daemon.expose_server(&task, "remote", upstream, vec!["app.example.test".into()], false).unwrap();
    local_names::refresh(&a.zerod).await;
    // Both test machines run on this one, so share its label: the name is the other's, as no server here has it.
    let name = format!("remote.{}.zero.test", local_names::machine());
    let asked = name.clone();
    let answers = tokio::task::spawn_blocking(move || (ask(dns, &asked, 1), ask(dns, "app.example.test", 1))).await.unwrap();
    assert_eq!(answers, ((0, vec![[127, 0, 0, 1]]), (0, vec![[127, 0, 0, 1]])), "the other machine's names answer here");

    let mut stream = connect_to(&a, tls, &name).await.unwrap();
    let big = "z".repeat(1 << 20);
    let post = format!("POST /big HTTP/1.1\r\nHost: {name}\r\nContent-Length: {}\r\n\r\n{big}", big.len());
    stream.write_all(post.as_bytes()).await.unwrap();
    let (status, echoed) = response(&mut stream).await;
    assert_eq!(status, "HTTP/1.1 200 OK", "{echoed}");
    assert!(echoed.contains("X-Forwarded-Proto: https\r\n") && echoed.ends_with(&big), "{} bytes back", echoed.len());
    stream.write_all(format!("GET /again HTTP/1.1\r\nHost: {name}\r\n\r\n").as_bytes()).await.unwrap();
    assert!(response(&mut stream).await.1.starts_with("GET /again"), "the same connection, a second request");

    let mut ws = connect_to(&a, tls, &name).await.unwrap();
    let upgrade = format!("GET /hmr HTTP/1.1\r\nHost: {name}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n");
    ws.write_all(upgrade.as_bytes()).await.unwrap();
    let mut head = vec![];
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        ws.read_exact(&mut byte).await.unwrap();
        head.push(byte[0]);
    }
    assert!(head.starts_with(b"HTTP/1.1 101"), "{}", String::from_utf8_lossy(&head));
    ws.write_all(b"ping").await.unwrap();
    let mut pong = [0u8; 4];
    ws.read_exact(&mut pong).await.unwrap();
    assert_eq!(&pong, b"ping");

    let unknown = local_names::open_there(&a.zerod, &b.device(), "nothing").await;
    assert!(unknown.is_err(), "only a server the other machine has");
    let zeros = b.zerod.daemon.expose_server(&task, "console", zerod::own::WEB_PORT, vec![], false);
    assert!(zeros.is_err(), "Zero's own ports are never a server's");

    // A server asleep there wakes for a request from here, and the request waits for it.
    b.zerod.daemon.start_server(&task, crate::servers::spec("wake-there"), false).unwrap();
    let asleep = crate::servers::until_state(&b.zerod.daemon, &task, "wake-there", zerod::servers::State::Running).await;
    b.zerod.daemon.sleep_server(&asleep.id).await;
    local_names::refresh(&a.zerod).await;
    let name = format!("wake-there.{}.zero.test", local_names::machine());
    let mut stream = connect_to(&a, tls, &name).await.unwrap();
    stream.write_all(format!("GET / HTTP/1.1\r\nHost: {name}\r\n\r\n").as_bytes()).await.unwrap();
    assert_eq!(response(&mut stream).await, ("HTTP/1.1 200 OK".to_string(), "hello from wake-there".to_string()));
}

/// One request on a new connection to `name`: its status and body.
async fn get(m: &Mac, tls: SocketAddr, name: &str, request: &str) -> (String, String) {
    let mut stream = connect_to(m, tls, name).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    response(&mut stream).await
}

/// A server that refuses its zero.test name for its Host (vite's allowedHosts) is sent the request again with a
/// loopback Host, its name kept in X-Forwarded-Host; zerod remembers, so the next request goes so from the start. A
/// refused request with a body isn't sent again: its refusal is answered. A --host name is never rewritten.
#[tokio::test]
async fn a_server_that_refuses_its_name_is_reached_with_a_loopback_host() {
    let n = named("names-refusing").await;
    let (upstream, refused) = refusing();
    let task = n.m.task().await;
    n.m.zerod.daemon.expose_server(&task, "picky", upstream, vec!["picky.example.test".into()], false).unwrap();
    let name = format!("picky.{}.zero.test", local_names::machine());

    let (status, echoed) = get(&n.m, n.tls, &name, &format!("GET /a HTTP/1.1\r\nHost: {name}\r\n\r\n")).await;
    assert_eq!(status, "HTTP/1.1 200 OK", "{echoed}");
    assert!(echoed.contains(&format!("\r\nHost: localhost:{upstream}\r\n")), "{echoed}");
    assert!(echoed.contains(&format!("X-Forwarded-Host: {name}\r\n")), "{echoed}");
    assert_eq!(refused.load(Ordering::SeqCst), 1, "refused once");

    let mut stream = connect_to(&n.m, n.tls, &name).await.unwrap();
    let two = format!("GET /b HTTP/1.1\r\nHost: {name}\r\n\r\nGET /redirect HTTP/1.1\r\nHost: {name}\r\n\r\n");
    stream.write_all(two.as_bytes()).await.unwrap();
    let (status, echoed) = response(&mut stream).await;
    assert!(status.ends_with("200 OK") && echoed.contains(&format!("Host: localhost:{upstream}\r\n")), "{echoed}");
    assert_eq!(refused.load(Ordering::SeqCst), 1, "the next request goes with the loopback Host from the start");
    let head = head_of(&mut stream).await;
    assert!(head.contains(&format!("\r\nLocation: https://{name}/landed\r\n")), "a redirect to localhost goes back to the name: {head}");

    let mut stream = connect_to(&n.m, n.tls, "picky.example.test").await.unwrap();
    stream.write_all(b"GET / HTTP/1.1\r\nHost: picky.example.test\r\n\r\n").await.unwrap();
    assert!(head_of(&mut stream).await.starts_with("HTTP/1.1 403 Forbidden"), "a --host name is the app's to allow");

    // A HEAD's 403 has no body to look in: passed on, never waited on.
    let (other, _) = refusing();
    n.m.zerod.daemon.expose_server(&task, "heady", other, vec![], false).unwrap();
    let name = format!("heady.{}.zero.test", local_names::machine());
    let mut stream = connect_to(&n.m, n.tls, &name).await.unwrap();
    stream.write_all(format!("HEAD / HTTP/1.1\r\nHost: {name}\r\n\r\n").as_bytes()).await.unwrap();
    let head = tokio::time::timeout(std::time::Duration::from_secs(5), head_of(&mut stream)).await.expect("a HEAD's answer");
    assert!(head.starts_with("HTTP/1.1 403 Forbidden"), "{head}");

    // A first request with a body that's refused: answered, never buffered to send again; the next goes on loopback.
    let (other, refused) = refusing();
    n.m.zerod.daemon.expose_server(&task, "posty", other, vec![], false).unwrap();
    let name = format!("posty.{}.zero.test", local_names::machine());
    let post = format!("POST /p HTTP/1.1\r\nHost: {name}\r\nContent-Length: 5\r\n\r\nhello");
    let mut stream = connect_to(&n.m, n.tls, &name).await.unwrap();
    stream.write_all(post.as_bytes()).await.unwrap();
    let mut refusal = String::new();
    stream.read_to_string(&mut refusal).await.unwrap();
    assert!(refusal.starts_with("HTTP/1.1 403 Forbidden") && refusal.contains("Blocked request"), "answered whole: {refusal}");
    let (status, echoed) = get(&n.m, n.tls, &name, &post).await;
    assert!(status.ends_with("200 OK") && echoed.ends_with("hello"), "{echoed}");
    assert_eq!(refused.load(Ordering::SeqCst), 1);
}

/// `name`'s WebSocket upgrade through `tls` passes both ways.
async fn upgrades(m: &Mac, tls: SocketAddr, name: &str) {
    let mut ws = connect_to(m, tls, name).await.unwrap();
    let upgrade = format!("GET /hmr HTTP/1.1\r\nHost: {name}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n");
    ws.write_all(upgrade.as_bytes()).await.unwrap();
    let head = head_of(&mut ws).await;
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
    ws.write_all(b"ping").await.unwrap();
    let mut pong = [0u8; 4];
    ws.read_exact(&mut pong).await.unwrap();
    assert_eq!(&pong, b"ping");
}

/// vite's HMR: its upgrade, refused with a 400 that says nothing of the Host, passes once the page's GET has put the
/// server in loopback mode.
#[tokio::test]
async fn a_refused_websocket_upgrade_passes_with_a_loopback_host() {
    let n = named("names-refusing-ws").await;
    let (upstream, refused) = refusing();
    let task = n.m.task().await;
    n.m.zerod.daemon.expose_server(&task, "hmr", upstream, vec![], false).unwrap();
    let name = format!("hmr.{}.zero.test", local_names::machine());
    assert_eq!(get(&n.m, n.tls, &name, &format!("GET / HTTP/1.1\r\nHost: {name}\r\n\r\n")).await.0, "HTTP/1.1 200 OK");
    upgrades(&n.m, n.tls, &name).await;
    assert_eq!(refused.load(Ordering::SeqCst), 1);
}

/// The user's case: a server on a linked machine that refuses its name, reached by it from here.
#[tokio::test]
async fn a_linked_machines_server_that_refuses_its_name_is_reached_with_a_loopback_host() {
    let (a, b, _links) = crate::cross_machine::linked_pair("names-refusing-linked").await;
    let (_, tls) = listen(&a).await;
    let task = b.task().await;
    let (upstream, refused) = refusing();
    b.zerod.daemon.expose_server(&task, "pickythere", upstream, vec![], false).unwrap();
    local_names::refresh(&a.zerod).await;
    let name = format!("pickythere.{}.zero.test", local_names::machine());
    for path in ["/a", "/b"] {
        let (status, echoed) = get(&a, tls, &name, &format!("GET {path} HTTP/1.1\r\nHost: {name}\r\n\r\n")).await;
        assert_eq!(status, "HTTP/1.1 200 OK", "{echoed}");
        assert!(echoed.contains(&format!("\r\nHost: localhost:{upstream}\r\n")), "{echoed}");
        assert!(echoed.contains(&format!("X-Forwarded-Host: {name}\r\n")), "{echoed}");
    }
    upgrades(&a, tls, &name).await;
    assert_eq!(refused.load(Ordering::SeqCst), 1);
}
