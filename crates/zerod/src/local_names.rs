//! zero.test: every dev server on this machine by name, over HTTPS. A server is `<name>.<machine>.zero.test`, and its
//! `--host` names (.test only) too. zerod answers DNS for them (`dns`) and ends TLS for them (`https`) with this
//! machine's own CA, which is limited to .test and localhost by its own name constraints, so its key can't sign for a
//! real site. The proxy reaches a server by name only: never a host or port a request names.
//!
//! The user's setup (`zero server setup`, root once) points .test at the DNS port, trusts the CA, and on macOS gives
//! 127.0.0.2 to loopback with a pf rule from its 443 to TLS_PORT, so links have no port. Until then a link is the port.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    NameConstraints,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpStream, UdpSocket};
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::server::{ClientHello, ResolvesServerCert};
use tokio_rustls::rustls::sign::CertifiedKey;
use tokio_rustls::rustls::{self, ServerConfig};

use serde_json::{Value, json};

use crate::server::Zerod;

/// Where zerod answers DNS for .test, and ends TLS for its names.
pub const DNS_PORT: u16 = 5354;
pub const TLS_PORT: u16 = 47443;
/// The address names answer to once the user's setup is done: its 443 is TLS_PORT's.
pub const PLAIN: [u8; 4] = [127, 0, 0, 2];
/// The name a TLS probe asks for (`probe_plain`): Zero's own, whatever servers there are.
const PROBE: &str = "zero.test";
/// A request head's most: a bigger one is refused, not read on.
const HEAD_MAX: usize = 64 * 1024;

/// This machine's names: its CA, made once, whether the user's setup is done, the linked machines' servers' names
/// (`refresh`), the streams other machines have open to servers here (`peer_stream`), and the servers' own names (and
/// ports) that a server refused for its Host (`proxy`), kept while zerod runs.
pub struct Names {
    file: PathBuf,
    ca: Mutex<Option<Arc<Ca>>>,
    resolves: AtomicBool,
    plain: AtomicBool,
    remote: Mutex<Vec<Remote>>,
    streams: Mutex<HashMap<String, Arc<Stream>>>,
    loopback: Mutex<HashSet<(String, u16)>>,
}

/// A linked machine's server: its names (its own there and its hosts), the machine's key, its name and port there.
#[derive(Clone)]
struct Remote {
    names: Vec<String>,
    key: String,
    server: String,
    port: u16,
}

/// Where a name's connection goes: a server's port here, or a server on a linked machine (its port there).
enum Target {
    Here(u16),
    There { key: String, server: String, port: u16 },
}

/// A stream a linked machine has open to a server here: whose it is, and the connection's halves. Held, it keeps
/// its server awake (daemon/servers.rs).
struct Stream {
    key: String,
    _in_use: crate::daemon::InUse,
    read: tokio::sync::Mutex<tokio::net::tcp::OwnedReadHalf>,
    write: tokio::sync::Mutex<tokio::net::tcp::OwnedWriteHalf>,
}

impl Names {
    pub fn open(home: &Path) -> Names {
        let file = home.join("names-ca.json");
        let (resolves, plain) = (AtomicBool::new(false), AtomicBool::new(false));
        Names {
            file,
            ca: Mutex::new(None),
            resolves,
            plain,
            remote: Mutex::new(vec![]),
            streams: Mutex::new(HashMap::new()),
            loopback: Mutex::default(),
        }
    }

    /// This machine's CA: read from its file in zerod's folder, or made and kept there the first time.
    pub fn ca(&self) -> Result<Arc<Ca>, String> {
        let mut ca = self.ca.lock().unwrap();
        if let Some(ca) = &*ca {
            return Ok(ca.clone());
        }
        let made = Arc::new(Ca::open(&self.file)?);
        *ca = Some(made.clone());
        Ok(made)
    }

    /// What the user's setup has done: .test resolves here, and 127.0.0.2:443 is Zero's.
    pub fn noted(&self, resolves: bool, plain: bool) {
        self.resolves.store(resolves, Ordering::Relaxed);
        self.plain.store(plain, Ordering::Relaxed);
    }

    /// A server's link: its name once names resolve, else its port here.
    pub fn link(&self, name: &str, port: u16) -> String {
        match (self.resolves.load(Ordering::Relaxed), self.plain.load(Ordering::Relaxed)) {
            (false, _) => format!("http://localhost:{port}"),
            (true, false) => format!("https://{name}:{TLS_PORT}"),
            (true, true) => format!("https://{name}"),
        }
    }

    /// Whether .test resolves here: a linked machine's server has a link here only then.
    pub fn resolving(&self) -> bool {
        self.resolves.load(Ordering::Relaxed)
    }

    fn address(&self) -> [u8; 4] {
        if self.plain.load(Ordering::Relaxed) { PLAIN } else { [127, 0, 0, 1] }
    }
}

/// This machine's name as a DNS label: its Zero name, lower case, with dashes for the rest.
pub fn machine() -> String {
    let name = crate::tunnel::mac_name().to_ascii_lowercase();
    let label: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let label = label.split('-').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-");
    let label: String = label.chars().take(40).collect();
    if label.is_empty() { "machine".into() } else { label.trim_end_matches('-').into() }
}

/// Whether `name` is one of `pattern`'s: the same, or under a `*.` pattern's rest.
pub fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_prefix("*.") {
        Some(rest) => name.strip_suffix(rest).is_some_and(|head| head.len() > 1 && head.ends_with('.')),
        None => pattern == name,
    }
}

/// A CA of this machine's: ECDSA P-256, "Zero Local CA (<machine>)", for .test and localhost alone.
pub struct Ca {
    issuer: Issuer<'static, KeyPair>,
    der: Vec<u8>,
    pem: String,
    leaves: Mutex<HashMap<String, Arc<CertifiedKey>>>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    name: String,
    cert: String,
    key: String,
}

impl Ca {
    fn open(file: &Path) -> Result<Ca, String> {
        let kept: Kept = match std::fs::read(file) {
            Ok(data) => serde_json::from_slice(&data).map_err(|e| format!("{}: {e}", file.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let name = format!("Zero Local CA ({})", machine());
                let key = KeyPair::generate().map_err(|e| e.to_string())?;
                let cert = ca_params(&name).self_signed(&key).map_err(|e| e.to_string())?;
                let kept = Kept { name, cert: cert.pem(), key: key.serialize_pem() };
                crate::integrations::write_private(file, &serde_json::to_vec(&kept).unwrap())?;
                kept
            }
            Err(e) => return Err(format!("{}: {e}", file.display())),
        };
        let der = pem_der(&kept.cert)?;
        let key = KeyPair::from_pem(&kept.key).map_err(|e| e.to_string())?;
        // The issuer is its name, key usages and key: the same parameters, so the same as when it was made.
        let issuer = Issuer::new(ca_params(&kept.name), key);
        Ok(Ca { issuer, der, pem: kept.cert, leaves: Mutex::new(HashMap::new()) })
    }

    pub fn der(&self) -> &[u8] {
        &self.der
    }

    pub fn pem(&self) -> &str {
        &self.pem
    }

    /// A certificate for `name`, made the first time it's asked for: a year's, its key new each zerod.
    pub fn leaf(&self, name: &str) -> Result<Arc<CertifiedKey>, String> {
        if let Some(leaf) = self.leaves.lock().unwrap().get(name) {
            return Ok(leaf.clone());
        }
        let mut params = CertificateParams::new(vec![name.to_string()]).map_err(|e| e.to_string())?;
        params.distinguished_name.push(DnType::CommonName, name);
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        let today = days_now();
        let (from, to) = (ymd(today - 1), ymd(today + 365));
        (params.not_before, params.not_after) = (rcgen::date_time_ymd(from.0, from.1, from.2), rcgen::date_time_ymd(to.0, to.1, to.2));
        let key = KeyPair::generate().map_err(|e| e.to_string())?;
        let cert = params.signed_by(&key, &self.issuer).map_err(|e| e.to_string())?;
        let private = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let signing = rustls::crypto::ring::sign::any_ecdsa_type(&private).map_err(|e| e.to_string())?;
        let chain = vec![cert.der().clone(), CertificateDer::from(self.der.clone())];
        let leaf = Arc::new(CertifiedKey::new(chain, signing));
        self.leaves.lock().unwrap().insert(name.to_string(), leaf.clone());
        Ok(leaf)
    }
}

fn ca_params(name: &str) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, name);
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.name_constraints = Some(NameConstraints {
        permitted_subtrees: vec![GeneralSubtree::DnsName("test".into()), GeneralSubtree::DnsName("localhost".into())],
        excluded_subtrees: vec![],
    });
    let today = days_now();
    let (from, to) = (ymd(today - 1), ymd(today + 3650));
    (params.not_before, params.not_after) = (rcgen::date_time_ymd(from.0, from.1, from.2), rcgen::date_time_ymd(to.0, to.1, to.2));
    params
}

fn pem_der(pem: &str) -> Result<Vec<u8>, String> {
    let body: String = pem.lines().filter(|line| !line.starts_with("-----")).collect();
    crate::images::unbase64(&body).ok_or_else(|| "The CA's certificate is damaged".to_string())
}

fn days_now() -> i64 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    (secs / 86_400) as i64
}

/// The calendar day `days` after 1970-01-01 (Howard Hinnant's civil_from_days), as year, month and day.
fn ymd(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let y = (yoe + era * 400 + i64::from(m <= 2)) as i32;
    (y, m, d)
}

/// Answers DNS on `at` (UDP): the A record of each name a server has here; no AAAA (::1's 443 is the user's own, not
/// Zero's); NXDOMAIN for any other name. Where it listens.
pub async fn dns(zerod: &Zerod, at: SocketAddr) -> std::io::Result<SocketAddr> {
    let socket = UdpSocket::bind(at).await?;
    let at = socket.local_addr()?;
    let zerod = zerod.clone();
    tokio::spawn(async move {
        let mut query = [0u8; 512];
        loop {
            let Ok((n, from)) = socket.recv_from(&mut query).await else { continue };
            let known = |name: &str| target(&zerod, name).is_some();
            if let Some(reply) = dns_reply(&query[..n], known, zerod.daemon.names.address()) {
                let _ = socket.send_to(&reply, from).await;
            }
        }
    });
    Ok(at)
}

/// The answer to one DNS query, or None for what isn't a single question.
pub fn dns_reply(query: &[u8], known: impl Fn(&str) -> bool, address: [u8; 4]) -> Option<Vec<u8>> {
    if query.len() < 12 || query[2] & 0x80 != 0 || query[4..6] != [0, 1] {
        return None;
    }
    let (mut at, mut labels) = (12, vec![]);
    loop {
        let length = *query.get(at)? as usize;
        at += 1;
        if length == 0 {
            break;
        }
        if length > 63 {
            return None;
        }
        labels.push(std::str::from_utf8(query.get(at..at + length)?).ok()?.to_ascii_lowercase());
        at += length;
    }
    let kind = u16::from_be_bytes([*query.get(at)?, *query.get(at + 1)?]);
    let end = at + 4;
    let mut reply = query.get(..end)?.to_vec();
    let found = known(&labels.join("."));
    // QR and AA, the opcode and RD as asked; then NOERROR or NXDOMAIN, and no counts but the question's.
    reply[2] = 0x84 | (query[2] & 0x79);
    reply[3] = if found { 0 } else { 3 };
    reply[6..12].fill(0);
    if found && kind == 1 {
        reply[7] = 1;
        reply.extend([0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 0, 5, 0, 4]);
        reply.extend(address);
    }
    Some(reply)
}

/// Ends TLS on `at` for each server's names, with a certificate of this machine's CA picked by the name asked for
/// (none for a name no server has), and passes each connection's requests to its server. Where it listens.
pub async fn https(zerod: &Zerod, at: SocketAddr) -> std::io::Result<SocketAddr> {
    let listener = crate::ipc::tcp(&at.to_string()).await?;
    let at = listener.local_addr()?;
    let resolver = ByName(zerod.clone());
    let mut config = ServerConfig::builder().with_no_client_auth().with_cert_resolver(Arc::new(resolver));
    // HTTP/1.1 alone: a connection is one name, never several coalesced as HTTP/2 does.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let zerod = zerod.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, peer)) = listener.accept().await else { continue };
            let (acceptor, zerod) = (acceptor.clone(), zerod.clone());
            tokio::spawn(async move {
                if let Ok(stream) = acceptor.accept(stream).await {
                    let name = stream.get_ref().1.server_name().unwrap_or_default().to_ascii_lowercase();
                    let _ = proxy(&zerod, stream, &name, peer).await;
                }
            });
        }
    });
    Ok(at)
}

struct ByName(Zerod);

impl std::fmt::Debug for ByName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ByName")
    }
}

impl ResolvesServerCert for ByName {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let name = hello.server_name()?.to_ascii_lowercase();
        let named = name == PROBE || target(&self.0, &name).is_some();
        named.then(|| self.0.daemon.names.ca().ok()?.leaf(&name).ok()).flatten()
    }
}

/// Whether 127.0.0.2:443 is this zerod's: it shows a certificate of this machine's CA there.
pub async fn probe_plain(names: &Names) -> bool {
    let Ok(ca) = names.ca() else { return false };
    let mut roots = rustls::RootCertStore::empty();
    if roots.add(CertificateDer::from(ca.der().to_vec())).is_err() {
        return false;
    }
    let config = rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let attempt = async {
        let tcp = TcpStream::connect((std::net::Ipv4Addr::from(PLAIN), 443)).await.ok()?;
        connector.connect(PROBE.try_into().ok()?, tcp).await.ok()
    };
    tokio::time::timeout(std::time::Duration::from_secs(3), attempt).await.ok().flatten().is_some()
}

/// Whether .test resolves through zerod here: the user's setup wrote its resolver file.
pub fn resolves() -> bool {
    // Another tool's /etc/resolver/test (setup leaves it be) sends .test elsewhere: only Zero's, on its port, resolves.
    let file = if cfg!(target_os = "macos") { "/etc/resolver/test" } else { "/etc/systemd/resolved.conf.d/zero-names.conf" };
    std::fs::read_to_string(file).is_ok_and(|text| text.contains(&DNS_PORT.to_string()))
}

/// One request head, as it goes on to the server, and the Host the client sent.
struct Head {
    text: String,
    body: Body,
    upgrade: bool,
    host: String,
    /// A HEAD: its answer has no body.
    head_only: bool,
    /// The client waits for a 100 Continue before it sends the body.
    expect: bool,
}

enum Body {
    None,
    Length(u64),
    Chunked,
}

/// The request head `raw` for the connection named `name`, with its X-Forwarded-* Zero's own, and Host `loopback` if
/// given; or what's wrong.
fn head(raw: &str, name: &str, peer: SocketAddr, loopback: Option<&str>) -> Result<Head, (u16, &'static str)> {
    // A line ends CR LF and only so: a bare one would carry a header past the checks here to the server.
    if raw.replace("\r\n", "").contains(['\r', '\n']) {
        return Err((400, "A line that doesn't end CR LF"));
    }
    let mut lines = raw.split("\r\n");
    let start = lines.next().filter(|line| line.split(' ').count() == 3).ok_or((400, "Not an HTTP request"))?;
    let mut text = format!("{start}\r\n");
    let (mut host, mut length, mut chunked, mut upgrade, mut connection_upgrade) = (None, None, false, false, false);
    let (mut sent_host, mut expect) = (String::new(), false);
    for line in lines.filter(|line| !line.is_empty()) {
        let (key, value) = line.split_once(':').ok_or((400, "A header without a colon"))?;
        let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
        match key.as_str() {
            "host" if host.is_some() => return Err((400, "Two Hosts")),
            "host" => {
                host = Some(value.rsplit_once(':').map_or(value, |(h, _)| h).to_ascii_lowercase());
                sent_host = value.to_string();
                if let Some(loopback) = loopback {
                    text.push_str(&format!("Host: {loopback}\r\n"));
                    continue;
                }
            }
            "expect" => expect = true,
            "content-length" if length.is_some() => return Err((400, "Two Content-Lengths")),
            "content-length" => length = Some(value.parse::<u64>().map_err(|_| (400, "A Content-Length that isn't a number"))?),
            "transfer-encoding" if value.eq_ignore_ascii_case("chunked") && !chunked => chunked = true,
            "transfer-encoding" => return Err((400, "A Transfer-Encoding Zero doesn't pass")),
            "upgrade" => upgrade = true,
            "connection" => connection_upgrade = value.to_ascii_lowercase().split(',').any(|v| v.trim() == "upgrade"),
            _ => {}
        }
        if key.starts_with("x-forwarded-") || key == "forwarded" {
            continue;
        }
        text.push_str(line);
        text.push_str("\r\n");
    }
    if host.as_deref() != Some(name) {
        return Err((421, "This connection is for another name"));
    }
    let body = match (length, chunked) {
        (Some(_), true) => return Err((400, "Content-Length and chunked at once")),
        (Some(n), false) => Body::Length(n),
        (None, true) => Body::Chunked,
        (None, false) => Body::None,
    };
    text.push_str(&format!("X-Forwarded-Proto: https\r\nX-Forwarded-Host: {name}\r\nX-Forwarded-For: {}\r\n\r\n", peer.ip()));
    let head_only = start.starts_with("HEAD ");
    Ok(Head { text, body, upgrade: upgrade && connection_upgrade, host: sent_host, head_only, expect })
}

/// A request or answer head off `from`: None at the connection's end; an error for a head too big.
async fn read_head(from: &mut (impl AsyncBufReadExt + Unpin)) -> std::io::Result<Option<Vec<u8>>> {
    let mut raw = vec![];
    loop {
        let before = raw.len();
        if from.read_until(b'\n', &mut raw).await? == 0 {
            return Ok(None);
        }
        if raw.len() > HEAD_MAX {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "a head too big"));
        }
        if &raw[before..] == b"\r\n" && before > 0 {
            return Ok(Some(raw));
        }
        if &raw[before..] == b"\r\n" {
            raw.clear(); // a blank line before a request, as RFC 9112 lets a client send
        }
    }
}

/// A chunked body from `from` to `to`, as it came: chunk by chunk, then its trailers.
async fn copy_chunked(from: &mut (impl AsyncBufReadExt + Unpin), to: &mut (impl AsyncWrite + Unpin)) -> std::io::Result<()> {
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "a chunk's size");
    loop {
        let mut line = vec![];
        from.read_until(b'\n', &mut line).await?;
        let size = std::str::from_utf8(&line).map_err(|_| bad())?.split(';').next().unwrap_or("").trim();
        let size = u64::from_str_radix(size, 16).map_err(|_| bad())?;
        to.write_all(&line).await?;
        if size == 0 {
            loop {
                let mut trailer = vec![];
                if from.read_until(b'\n', &mut trailer).await? == 0 {
                    return Ok(());
                }
                to.write_all(&trailer).await?;
                if trailer == b"\r\n" {
                    return Ok(());
                }
            }
        }
        tokio::io::copy(&mut from.take(size + 2), to).await?;
    }
}

async fn answer(to: &mut (impl AsyncWrite + Unpin), code: u16, why: &str) -> std::io::Result<()> {
    let reason = match code {
        400 => "Bad Request",
        421 => "Misdirected Request",
        _ => "Bad Gateway",
    };
    let text =
        format!("HTTP/1.1 {code} {reason}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{why}", why.len());
    to.write_all(text.as_bytes()).await?;
    to.shutdown().await
}

/// A connection for `name`'s server, here or on a linked machine (none has it: 421): one connection to the server for it,
/// never pooled, each request head read and passed with Zero's X-Forwarded-*, its body as its head says; the answers
/// back as they come. After an Upgrade (WebSockets, vite's HMR), bytes both ways.
///
/// A server that refuses its own zero.test name for its Host (vite's allowedHosts) is sent `localhost:<port>`
/// instead, its name still in X-Forwarded-Host: found on a connection's first answer, the request sent again if it
/// has no body (a refused body is answered, never kept to send again), and remembered for the name. Never for a
/// server's --host names: those are there for the app to see.
async fn proxy<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    zerod: &Zerod, stream: S, name: &str, peer: SocketAddr,
) -> std::io::Result<()> {
    let (read, mut write) = tokio::io::split(stream);
    let mut read = BufReader::new(read);
    let Some(to) = target(zerod, name) else { return answer(&mut write, 421, "No server has this name").await };
    let Ok(Some(raw)) = read_head(&mut read).await else { return Ok(()) };
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let names = &zerod.daemon.names;
    let (Target::Here(port) | Target::There { port, .. }) = &to;
    let loopback = format!("localhost:{port}");
    let own = name.ends_with(".zero.test");
    let key = (name.to_string(), *port);
    let mut rewrite = own && names.loopback.lock().unwrap().contains(&key);
    let mut first = match head(&raw, name, peer, rewrite.then_some(&loopback[..])) {
        Ok(first) => first,
        Err((code, why)) => return answer(&mut write, code, why).await,
    };
    // Counted while it's open, its server started first if it slept (daemon/servers.rs).
    let _in_use = match &to {
        Target::Here(port) => Some(zerod.daemon.reach_server(*port).await),
        Target::There { .. } => None,
    };
    let mut upstream = match connect(zerod, &to).await {
        Ok(upstream) => upstream,
        Err(why) => return answer(&mut write, 502, &why).await,
    };
    let mut sent = false;
    if own && !rewrite && !first.expect {
        send(&first, &mut read, &mut upstream).await?;
        let (got, refused) = first_answer(&mut upstream, first.head_only).await?;
        if refused {
            names.loopback.lock().unwrap().insert(key);
        }
        if refused && matches!(first.body, Body::None) {
            (first, rewrite) = (head(&raw, name, peer, Some(&loopback)).expect("read once already"), true);
            upstream = match connect(zerod, &to).await {
                Ok(upstream) => upstream,
                Err(why) => return answer(&mut write, 502, &why).await,
            };
        } else {
            write.write_all(&got).await?;
            if refused {
                return write.shutdown().await;
            }
            sent = true;
        }
    }
    let (up_read, mut up_write) = tokio::io::split(upstream);
    // Whether each request sent is a HEAD, for the answers read one at a time in loopback mode.
    let (heads, heads_read) = tokio::sync::mpsc::unbounded_channel();
    if rewrite {
        tokio::spawn(answers(BufReader::new(up_read), write, heads_read, loopback.clone(), format!("https://{}", first.host)));
    } else {
        drop(heads_read);
        let mut up_read = up_read;
        tokio::spawn(async move {
            let _ = tokio::io::copy(&mut up_read, &mut write).await;
            let _ = write.shutdown().await;
        });
    }
    let mut next = Some(first);
    while let Some(request) = next.take() {
        if !std::mem::take(&mut sent) {
            let _ = heads.send(request.head_only);
            send(&request, &mut read, &mut up_write).await?;
        }
        if request.upgrade {
            tokio::io::copy(&mut read, &mut up_write).await?;
            break;
        }
        // A later request that's wrong ends the connection: the answers going back are the server's to write.
        next = match read_head(&mut read).await {
            Ok(Some(raw)) => head(&String::from_utf8_lossy(&raw), name, peer, rewrite.then_some(&loopback[..])).ok(),
            _ => None,
        };
    }
    up_write.shutdown().await
}

/// A connection to `to`'s server, its answers read through a buffer.
async fn connect(zerod: &Zerod, to: &Target) -> Result<BufReader<Box<dyn Io>>, String> {
    let upstream: Box<dyn Io> = match to {
        Target::Here(port) => match TcpStream::connect(&crate::servers::loopback(*port)[..]).await {
            Ok(tcp) => Box::new(tcp),
            Err(_) => return Err("The server isn't answering".into()),
        },
        Target::There { key, server, .. } => Box::new(stream_there(zerod, key, server).await?),
    };
    Ok(BufReader::new(upstream))
}

/// A request to the server: its head, then its body from the client as the head says.
async fn send(request: &Head, from: &mut (impl AsyncBufReadExt + Unpin), to: &mut (impl AsyncWrite + Unpin)) -> std::io::Result<()> {
    to.write_all(request.text.as_bytes()).await?;
    match request.body {
        Body::Length(n) => drop(tokio::io::copy(&mut from.take(n), to).await?),
        Body::Chunked => copy_chunked(from, to).await?,
        Body::None => {}
    }
    Ok(())
}

/// What a server answers when it refuses a request for its Host: vite's (a chunked 403).
const REFUSALS: [&[u8]; 1] = [b"Blocked request. This host"];
/// How much of a 403's body is read to look for one.
const REFUSAL_MAX: usize = 4096;

/// A connection's first answer: its head, and for a 403 its body up to REFUSAL_MAX (none for a HEAD); the bytes
/// read, and whether it refused the request for its Host. The rest of the answer, if any, is left to read.
async fn first_answer(from: &mut (impl AsyncBufReadExt + Unpin), head_only: bool) -> std::io::Result<(Vec<u8>, bool)> {
    let Some(mut got) = read_head(from).await? else { return Ok((vec![], false)) };
    let text = String::from_utf8_lossy(&got).to_ascii_lowercase();
    if head_only || text.split(' ').nth(1) != Some("403") {
        return Ok((got, false));
    }
    let length = header(&text, "content-length").and_then(|v| v.parse::<usize>().ok());
    let start = got.len();
    let refused = |body: &[u8]| REFUSALS.iter().any(|r| body.windows(r.len()).any(|w| w == *r));
    let mut chunk = [0u8; 1024];
    // Until the body ends (its length, a last chunk, the connection's end) or enough is read.
    while got.len() - start < REFUSAL_MAX && length.is_none_or(|n| got.len() - start < n) && !got.ends_with(b"0\r\n\r\n") {
        let n = from.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        got.extend_from_slice(&chunk[..n]);
    }
    let refused = refused(&got[start..]);
    Ok((got, refused))
}

/// The value of the header `key` in the lowercase head `text`.
fn header<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.split("\r\n").find_map(|line| line.split_once(':').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim()))
}

/// A server's answers in loopback mode, one at a time, each Location to `loopback` back on the name the client asked
/// for (`back`), as nginx's proxy_redirect. `heads` says, for each request sent, whether it was a HEAD. After a 101,
/// bytes as they come. The client's side is shut at the end, whatever ended it.
async fn answers(
    mut from: impl AsyncBufReadExt + Unpin, mut to: impl AsyncWrite + Unpin, mut heads: tokio::sync::mpsc::UnboundedReceiver<bool>,
    loopback: String, back: String,
) {
    let _ = relay(&mut from, &mut to, &mut heads, &loopback, &back).await;
    let _ = to.shutdown().await;
}

async fn relay(
    from: &mut (impl AsyncBufReadExt + Unpin), to: &mut (impl AsyncWrite + Unpin), heads: &mut tokio::sync::mpsc::UnboundedReceiver<bool>,
    loopback: &str, back: &str,
) -> std::io::Result<()> {
    while let Some(raw) = read_head(from).await? {
        let text = String::from_utf8_lossy(&raw);
        let fixed = text.split("\r\n").map(|line| match line.split_once(':') {
            Some((key, value)) if key.trim().eq_ignore_ascii_case("location") => match redirected(value.trim(), loopback, back) {
                Some(location) => format!("{key}: {location}"),
                None => line.to_string(),
            },
            _ => line.to_string(),
        });
        let fixed = fixed.collect::<Vec<_>>().join("\r\n");
        to.write_all(if fixed == text { &raw } else { fixed.as_bytes() }).await?;
        let lower = text.to_ascii_lowercase();
        let status: u16 = lower.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        if status == 101 {
            tokio::io::copy(from, to).await?;
            break;
        }
        if status < 200 {
            continue;
        }
        if heads.recv().await.unwrap_or(false) || status == 204 || status == 304 {
            continue;
        }
        if let Some(n) = header(&lower, "content-length").and_then(|v| v.parse::<u64>().ok()) {
            tokio::io::copy(&mut (&mut *from).take(n), to).await?;
        } else if header(&lower, "transfer-encoding").is_some_and(|v| v.contains("chunked")) {
            copy_chunked(from, to).await?;
        } else {
            tokio::io::copy(from, to).await?;
            break;
        }
    }
    Ok(())
}

/// `location` back on `back` if it's on `loopback` (`http://localhost:5173/x`: `https://<name>/x`).
fn redirected(location: &str, loopback: &str, back: &str) -> Option<String> {
    let rest = location.strip_prefix("http://").or_else(|| location.strip_prefix("https://"))?.strip_prefix(loopback)?;
    (rest.is_empty() || rest.starts_with(['/', '?', '#'])).then(|| format!("{back}{rest}"))
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// Where a connection for `name` goes: a server here first, else a linked machine's (`refresh`).
fn target(zerod: &Zerod, name: &str) -> Option<Target> {
    if let Some(port) = zerod.daemon.server_at(name) {
        return Some(Target::Here(port));
    }
    let remote = zerod.daemon.names.remote.lock().unwrap();
    let found = remote.iter().find(|r| r.names.iter().any(|pattern| matches(pattern, name)))?;
    Some(Target::There { key: found.key.clone(), server: found.server.clone(), port: found.port })
}

/// The linked machines' servers' names, as they are now: each online machine asked for its own.
pub async fn refresh(zerod: &Zerod) {
    let mut remote = vec![];
    for (device, key) in crate::federation::online(zerod) {
        let ask = json!({"op": "servers", "server": {"here": true}});
        let Ok(rows) = crate::federation::ask_within(zerod, &device, ask, std::time::Duration::from_secs(5)).await else { continue };
        for row in rows.as_array().into_iter().flatten() {
            let (Some(server), Some(label)) = (row["name"].as_str(), row["label"].as_str()) else { continue };
            // The other machine's hosts are its own to check, and checked here again: never a name Zero doesn't serve.
            let hosts = row["hosts"].as_array().into_iter().flatten().filter_map(|h| h.as_str());
            let hosts = hosts.filter(|h| crate::servers::checked_host(h).is_ok()).map(String::from);
            let names = std::iter::once(format!("{server}.{label}.zero.test")).chain(hosts).collect();
            let port = row["port"].as_u64().unwrap_or(0) as u16;
            remote.push(Remote { names, key: key.clone(), server: server.to_string(), port });
        }
    }
    *zerod.daemon.names.remote.lock().unwrap() = remote;
}

/// How much one write or read over the link carries.
const CHUNK: usize = 48 * 1024;
/// How long a read there waits for the server's next bytes before it answers none (the next read waits again).
const READ_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// A stream to `server` on the linked machine `key`: its id there.
pub async fn open_there(zerod: &Zerod, key: &str, server: &str) -> Result<String, String> {
    // Waits for a server there that was asleep to start and listen.
    let within = crate::servers::READY_WITHIN + std::time::Duration::from_secs(10);
    let opened = crate::federation::ask_peer(zerod, key, "peerStream", json!({"open": server}), within).await?;
    opened["id"].as_str().map(String::from).ok_or_else(|| "The other machine opened no stream".into())
}

async fn ask(zerod: &Zerod, key: &str, args: Value) -> Result<Value, String> {
    crate::federation::ask_peer(zerod, key, "peerStream", args, READ_WAIT + std::time::Duration::from_secs(10)).await
}

/// A connection to `server` on the linked machine `key`, as a local stream: what's written to it goes there a chunk
/// at a time, each written there before the next, and the server's bytes come back a read at a time. A slow reader
/// here slows the server there, and a big download never fills the link.
async fn stream_there(zerod: &Zerod, key: &str, server: &str) -> Result<tokio::io::DuplexStream, String> {
    let id = open_there(zerod, key, server).await?;
    let (ours, theirs) = tokio::io::duplex(CHUNK * 2);
    let (mut from, mut to) = tokio::io::split(theirs);
    let (out_zerod, out_key, out_id) = (zerod.clone(), key.to_string(), id.clone());
    tokio::spawn(async move {
        let mut chunk = vec![0; CHUNK];
        loop {
            let n = from.read(&mut chunk).await.unwrap_or(0);
            let args = match n {
                0 => json!({"id": out_id, "shutdown": true}),
                n => json!({"id": out_id, "write": crate::images::base64(&chunk[..n])}),
            };
            if ask(&out_zerod, &out_key, args).await.is_err() || n == 0 {
                break;
            }
        }
    });
    let (zerod, key) = (zerod.clone(), key.to_string());
    tokio::spawn(async move {
        while let Ok(read) = ask(&zerod, &key, json!({"id": id, "read": true})).await {
            if read["end"] == true {
                break;
            }
            let data = crate::images::unbase64(read["data"].as_str().unwrap_or("")).unwrap_or_default();
            if to.write_all(&data).await.is_err() {
                break;
            }
        }
        let _ = to.shutdown().await;
        let _ = ask(&zerod, &key, json!({"id": id, "close": true})).await;
    });
    Ok(ours)
}

/// Zero's own ports: never a server's, so no link reaches them through one.
pub fn zeros(port: u16) -> bool {
    [crate::own::WEB_PORT, crate::tunnel::PORT, DNS_PORT, TLS_PORT].contains(&port)
}

/// `peerStream`, from the linked Mac `key` (a phone's or a browser's key never): open a stream to a server here by its name (never
/// a host or port it names), write to it, read from it, shut its writing, close it. ponytail: a stream whose machine
/// went away stays until its server ends the connection; add an idle limit if they pile up.
pub async fn peer_stream(zerod: &Zerod, key: &str, args: &Value) -> Result<Value, String> {
    let devices = &zerod.integrations.devices;
    if devices.level(key).is_none() || devices.kind(key) != Some(crate::devices::Kind::Mac) {
        return Err("Only a linked machine of the user's own reaches its servers".into());
    }
    let names = &zerod.daemon.names;
    if let Some(server) = args["open"].as_str() {
        let found = zerod.daemon.servers.named(server).ok_or_else(|| format!("No server {server} here"))?;
        if zeros(found.port) {
            return Err(format!("Port {} is Zero's own", found.port));
        }
        let in_use = zerod.daemon.reach_server(found.port).await;
        let tcp =
            TcpStream::connect(&crate::servers::loopback(found.port)[..]).await.map_err(|e| format!("{server} isn't answering: {e}"))?;
        let (read, write) = tcp.into_split();
        let id = crate::ask::new_id();
        let stream = Stream { key: key.to_string(), _in_use: in_use, read: read.into(), write: write.into() };
        names.streams.lock().unwrap().insert(id.clone(), Arc::new(stream));
        return Ok(json!({"id": id}));
    }
    let id = args["id"].as_str().unwrap_or_default().to_string();
    let stream = names.streams.lock().unwrap().get(&id).filter(|s| s.key == key).cloned().ok_or("No such stream")?;
    let forget = || names.streams.lock().unwrap().remove(&id);
    if let Some(data) = args["write"].as_str() {
        let data = crate::images::unbase64(data).ok_or("Not base64")?;
        stream.write.lock().await.write_all(&data).await.map_err(|e| e.to_string())?;
        return Ok(Value::Null);
    }
    if args["shutdown"] == true {
        let _ = stream.write.lock().await.shutdown().await;
        return Ok(Value::Null);
    }
    if args["read"] == true {
        let mut chunk = vec![0; CHUNK];
        let read = tokio::time::timeout(READ_WAIT, async { stream.read.lock().await.read(&mut chunk).await }).await;
        return Ok(match read {
            Err(_) => json!({"data": ""}),
            Ok(Ok(n)) if n > 0 => json!({"data": crate::images::base64(&chunk[..n])}),
            Ok(_) => {
                forget();
                json!({"end": true})
            }
        });
    }
    if args["close"] == true {
        forget();
    }
    Ok(Value::Null)
}
