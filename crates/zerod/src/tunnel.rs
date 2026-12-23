//! The devices' tunnel, ended in zerod rather than Zero.app, so a phone and the user's other Macs reach this one with
//! the app closed. This Mac holds the relay's `/mac/<id>` socket and answers each device that connects through it
//! (`{conn, open | data | close}`), or straight to its port on the LAN or Tailscale; Noise (noise.rs) runs end to end
//! either way. A device paired already is served the socket's own connection loop, bound to it, so stage 1's levels
//! hold. A phone pairs with a code at once, as it did with the app; two Macs pair only once both users say Pair, after
//! a check code both screens show, and then each keeps a link to the other.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot, watch};

use crate::devices::{Device, Kind, Level};
use crate::images::{base64, unbase64};
use crate::noise::{Cipher, Handshake, Joiner, Key, pieces, seal_note};
use crate::server::Zerod;
use crate::websocket::Message;

/// The port the direct path listens on, beside the relay.
pub const PORT: u16 = 47120;
/// How long a pairing code is good for, and how long two Macs have to both say Pair.
pub const CODE_LIFE: i64 = 5 * 60;
/// Wrong codes tried before every code on offer is burnt: six digits for five minutes are otherwise guessable.
const WRONG_TRIES: u32 = 5;
/// Handshakes under way at once straight here, from devices not yet known: more are dropped. The relay's are the
/// mesh's relay side's (mesh/transport.rs: past its budget the oldest is closed), so someone on the same Wi-Fi can't
/// keep the phones out, nor a flood through the relay.
const SHAKING_DIRECT: usize = 16;
/// The tailnet's `/link` handshakes under way at once (Door::Tailnet), counted apart: any node on the tailnet can open
/// them, and they never hold up this machine's `/link` nor the direct port's.
const SHAKING_TAILNET: usize = 4;
/// Connections to the direct path at once, from one address and in all.
const PER_ADDRESS: usize = 4;
const DIRECT: usize = 64;
/// Frames waiting either way on a link: past it, a device that doesn't keep up is dropped rather than kept in memory.
/// Over the relay's burst (1000), so a burst from a device never fills it.
const QUEUE: usize = 1024;
/// A link through the relay is ended for a linked Mac's new addresses at most this often (run_link).
const REDIAL: Duration = Duration::from_secs(5 * 60);
/// How long a link may not take what it's sent before it's dropped.
const STUCK: Duration = Duration::from_secs(30);
/// On the direct path: an empty frame after this long with nothing said, and the link closed after QUIET with nothing
/// heard (a device asleep without closing).
const KEEPALIVE: Duration = Duration::from_secs(20);
const QUIET: Duration = Duration::from_secs(50);
/// The largest frame before the handshake is done: Noise's own limit.
const FIRST_FRAME: usize = 65535;

/// What the app handed over once (adoptTunnel), kept in the vault: this Mac's key (who it is to its devices: the
/// phones pin it), its token and id on the relay, and the relay. `tunnel` tells the public key, never this.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Keys {
    pub key: String,
    pub token: String,
    pub mac: String,
    #[serde(default)]
    pub relay: String,
}

impl Keys {
    pub(crate) fn key(&self) -> Option<Key> {
        Some(Key::from_bytes(unbase64(&self.key)?.try_into().ok()?))
    }
}

/// The codes on offer, each good once until its time, giving the device that pairs with it its level, and what it
/// may pair: a phone, a Mac, or either (none said).
#[derive(Default)]
pub struct Codes {
    offers: HashMap<String, (i64, Level, Option<Kind>)>,
    /// Codes a task's `zero login` made on a machine with something to take (login): what pairs with one waits for
    /// the user's Allow, which names that task.
    asked: HashMap<String, String>,
    wrong: u32,
}

impl Codes {
    pub fn offer(&mut self, level: Level, now: i64) -> String {
        self.offer_for(level, None, now)
    }

    pub fn offer_for(&mut self, level: Level, kind: Option<Kind>, now: i64) -> String {
        self.offers.retain(|_, (until, _, _)| *until > now);
        self.asked.retain(|code, _| self.offers.contains_key(code));
        let code = loop {
            let code = format!("{:06}", u32::from_le_bytes(crate::noise::random()) % 1_000_000);
            if !self.offers.contains_key(&code) {
                break code;
            }
        };
        self.offers.insert(code.clone(), (now + CODE_LIFE, level, kind));
        code
    }

    /// `zero login`'s code on offer (login_code): 8 symbols of the Secret Key's alphabet, as `gh auth login`'s, which the
    /// page takes typed and pairs with.
    pub fn offer_link(&mut self, now: i64) -> String {
        self.offers.retain(|_, (until, _, _)| *until > now);
        self.asked.retain(|code, _| self.offers.contains_key(code));
        let code = loop {
            // 248 = 8 × 31: the bytes above it are dropped, so each symbol is as likely.
            let code: String = crate::noise::random::<32>()
                .iter()
                .filter(|b| **b < 248)
                .take(8)
                .map(|b| LINK_ALPHABET[*b as usize % LINK_ALPHABET.len()] as char)
                .collect();
            if code.len() == 8 && !self.offers.contains_key(&code) {
                break code;
            }
        };
        self.offers.insert(code.clone(), (now + CODE_LIFE, Level::Work, Some(Kind::Browser)));
        code
    }

    /// A code taken back: it pairs nothing from now on.
    pub fn withdraw_code(&mut self, code: &str) {
        self.offers.remove(code);
        self.asked.remove(code);
    }

    /// The codes on offer for `kind` taken back: none of them pairs from now on.
    pub fn withdraw(&mut self, kind: Kind) {
        self.offers.retain(|_, (_, _, meant)| *meant != Some(kind));
    }

    /// The code's level, spending it; none for one expired, spent or never offered.
    pub fn take(&mut self, code: &str, now: i64) -> Option<Level> {
        self.take_for(code, now).map(|(level, _)| level)
    }

    /// The code on offer pairs only after the user's Allow, which names `by`.
    pub fn ask_first(&mut self, code: &str, by: String) {
        if self.offers.contains_key(code) {
            self.asked.insert(code.into(), by);
        }
    }

    /// Who made the code, when what pairs with it waits for the user's Allow (ask_first), spending that.
    pub fn take_asked(&mut self, code: &str) -> Option<String> {
        self.asked.remove(code)
    }

    /// The code's level and what it may pair, spending it.
    pub fn take_for(&mut self, code: &str, now: i64) -> Option<(Level, Option<Kind>)> {
        match self.offers.remove(code) {
            Some((until, level, kind)) => (until > now).then_some((level, kind)),
            None => {
                self.wrong += 1;
                if self.wrong >= WRONG_TRIES {
                    self.offers.clear();
                    self.wrong = 0
                }
                None
            }
        }
    }
}

/// A pair link, as the QR code and Copy give it: zero://pair?relay=…&mac=…&key=…&code=… (Tunnel.Invite).
#[derive(Debug, Clone, PartialEq)]
pub struct Invite {
    pub relay: String,
    pub mac: String,
    pub key: [u8; 32],
    pub code: String,
}

impl Invite {
    pub fn link(&self) -> String {
        let key = base64(&self.key);
        format!("zero://pair?relay={}&mac={}&key={}&code={}", escape(&self.relay), escape(&self.mac), escape(&key), escape(&self.code))
    }

    pub fn parse(link: &str) -> Option<Invite> {
        let query = link.trim().strip_prefix("zero://pair?")?;
        let mut fields = HashMap::new();
        for pair in query.split('&') {
            let (name, value) = pair.split_once('=')?;
            fields.insert(name, unescape(value)?);
        }
        let key = unbase64(fields.get("key")?)?.try_into().ok()?;
        Some(Invite { relay: fields.remove("relay")?, mac: fields.remove("mac")?, key, code: fields.remove("code")? })
    }
}

fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A query value back, `+` kept as itself: URLComponents leaves a base64 key's `+` unescaped.
fn unescape(text: &str) -> Option<String> {
    let (bytes, mut out, mut i) = (text.as_bytes(), vec![], 0);
    while i < bytes.len() {
        if bytes[i] == b'%' {
            out.push(u8::from_str_radix(text.get(i + 1..i + 3)?, 16).ok()?);
            i += 3
        } else {
            out.push(bytes[i]);
            i += 1
        }
    }
    String::from_utf8(out).ok()
}

/// What a device says in the handshake's last message (Tunnel.Hello): its name, the code when pairing, what it is
/// (none: a phone). A Mac's zerod pairing also says where it's reached, so the other can link back.
#[derive(Serialize, Deserialize, Default)]
struct Hello {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<Kind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    relay: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mac: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    addresses: Vec<String>,
}

/// Two Macs pairing, waiting for this one's user: who, and the code both screens show.
struct Pairing {
    name: String,
    check: String,
    /// What this Mac gives the other once they're linked (signins.rs `shares`): said before the user says Pair.
    shares: Vec<&'static str>,
    decide: Option<oneshot::Sender<Decision>>,
}

/// This Mac's user's word (Pair or Cancel), and where the pairing's outcome goes: the device saved, or why not.
type Decision = (bool, oneshot::Sender<Result<Device, String>>);

/// Zero.app's connection answering what only it can for a device (DeviceOps): the device's request goes down it as a
/// `deviceOp` event, its answer comes back as `deviceAnswer`.
#[derive(Default)]
struct App {
    out: Option<(u64, mpsc::UnboundedSender<Value>)>,
    waiting: HashMap<u64, oneshot::Sender<Result<Value, String>>>,
    next: u64,
}

/// The requests the app answered for a device (ZeroCore's DeviceOps, the same levels): where its pushes go, files up
/// and down and the Mac's name and folders are zerod's now (device_ops.rs); the rest still need the app's own APIs
/// (images, the selector's models, the sidebar's order).
const DEVICE_OPS: &[(&str, Level)] = &[
    ("name", Level::Watch),
    ("projects", Level::Watch),
    ("sidebar", Level::Watch),
    ("models", Level::Watch),
    ("image", Level::Watch),
    ("downloadPart", Level::Watch),
    ("home", Level::Watch),
    ("looked", Level::Watch),
    ("pushToken", Level::Watch),
    ("upload", Level::Work),
    ("uploadPart", Level::Work),
    ("uploadDone", Level::Work),
    // How a linked machine reaches this one over SSH (device_ops): its user and host name.
    ("sshAddress", Level::Work),
    ("mcpServers", Level::Owner),
];

pub struct Tunnel {
    keys: Mutex<Option<Keys>>,
    codes: Mutex<Codes>,
    pairings: Mutex<HashMap<String, Pairing>>,
    /// The relay socket's state: off, connecting, connected, failed: …, limited: ….
    status: Mutex<String>,
    /// The paired Macs this one is linked to, by key, and how (direct or relay).
    pub(crate) links: Mutex<HashMap<String, &'static str>>,
    /// Every device link's lines, for what the app tells them all (tellDevices).
    told: Mutex<Vec<mpsc::Sender<Vec<u8>>>>,
    /// `zero login`'s codes waited on (login_wait), by code.
    logins: Mutex<HashMap<String, Login>>,
    app: Mutex<App>,
    /// What only the app knows (appState), as it last said it: read from zerod's home once (device_ops.rs).
    pub(crate) app_state: Mutex<Option<Value>>,
    /// The phones' notifications, decided here (alerts.rs), and where the app says the user is.
    pub(crate) alerting: Mutex<crate::alerts::Alerting>,
    /// Where the direct path listens, once it does: its port told to Macs pairing and linked, so they come straight here.
    listening: Mutex<Option<SocketAddr>>,
    shaking_direct: AtomicUsize,
    shaking_tailnet: AtomicUsize,
    /// The direct path's connections, by the address they're from.
    direct: Mutex<HashMap<IpAddr, usize>>,
    /// When a phone last said something, in ms: the user is at the phone, not the Mac (the app's notifications).
    heard: AtomicI64,
    /// Told when the keys or the relay change: the relay socket starts again.
    changed: watch::Sender<()>,
    /// Each device's links up, and when it was last seen (device_state.rs).
    pub(crate) states: crate::device_state::States,
    /// The paired Macs' tasks, mirrored (federation.rs).
    pub(crate) federation: crate::federation::Federation,
    /// Browsers asking to join (join.rs): the one open, and when each was asked.
    pub(crate) joins: Mutex<crate::join::Asks>,
    /// The last device links ended or refused, as zerod's log said them (link_ended).
    ended: Mutex<std::collections::VecDeque<String>>,
}

impl Tunnel {
    pub fn new(keys: Option<Keys>) -> Tunnel {
        Tunnel {
            keys: Mutex::new(keys),
            codes: Mutex::default(),
            pairings: Mutex::default(),
            status: Mutex::new("off".into()),
            links: Mutex::default(),
            told: Mutex::default(),
            logins: Mutex::default(),
            app: Mutex::default(),
            app_state: Mutex::default(),
            alerting: Mutex::default(),
            listening: Mutex::new(None),
            shaking_direct: AtomicUsize::new(0),
            shaking_tailnet: AtomicUsize::new(0),
            direct: Mutex::default(),
            heard: AtomicI64::new(0),
            changed: watch::channel(()).0,
            states: Default::default(),
            federation: Default::default(),
            joins: Mutex::default(),
            ended: Mutex::default(),
        }
    }

    pub fn keys(&self) -> Option<Keys> {
        self.keys.lock().unwrap().clone()
    }

    /// Set by Integrations, which keeps them in the vault first.
    pub fn set_keys(&self, keys: Option<Keys>) {
        *self.keys.lock().unwrap() = keys;
        self.changed.send_modify(|_| {});
    }

    pub fn key(&self) -> Option<Key> {
        self.keys()?.key()
    }

    fn say(&self, status: &str) {
        let was = std::mem::replace(&mut *self.status.lock().unwrap(), status.into());
        // Each change, in zerod's log: when the link went and came back is what a "Zero was unreachable" needs.
        if let Some(line) = link_change(&was, status) {
            eprintln!("zerod: {line}")
        }
    }

    /// A device link ended or refused, one line in zerod's log: its name, its key's first 6 characters (enough to
    /// match devices-seen.json), how it went and `what` happened. Never the key, nor a value it carried.
    pub(crate) fn link_ended(&self, name: &str, key: &str, via: &str, what: &str) {
        let line = link_line(name, key, via, what);
        eprintln!("zerod: {line}");
        let mut ended = self.ended.lock().unwrap();
        if ended.len() >= 20 {
            ended.pop_front();
        }
        ended.push_back(line);
    }

    /// A device link up, one line in zerod's log, as link_ended's: with its end, how long a device was without one.
    pub(crate) fn link_up(&self, name: &str, key: &str, via: &str) {
        eprintln!("zerod: {}", link_line(name, key, via, "is up"));
    }

    fn port(&self) -> Option<u16> {
        self.listening.lock().unwrap().map(|a| a.port())
    }

    /// Whether a Mac's link is dialled straight to `address`: direct's, on the direct path's PORT alone (a linked Mac
    /// never picks a port to probe), and loopback while the direct path listens on loopback alone (a test's, as
    /// `listen` lets one in).
    pub fn dials(&self, address: SocketAddr) -> bool {
        let on_loopback = self.listening.lock().unwrap().is_some_and(|a| a.ip().is_loopback());
        (direct(address.ip()) && address.port() == PORT) || (address.ip().is_loopback() && on_loopback)
    }

    /// The last 20 lines link_ended said.
    pub fn ended_links(&self) -> Vec<String> {
        self.ended.lock().unwrap().iter().cloned().collect()
    }

    /// The relay link's state for the user's own reading (`relayStatus`): none of the keys, this Mac's id on the
    /// relay or a pairing's check code, which `status` has for the app. The linked Macs as how many are reached
    /// each way, never who: a device that isn't the machine's own page is shown no Mac.
    pub fn link_status(&self) -> Value {
        let links = self.links.lock().unwrap();
        let reached = |how: &str| links.values().filter(|way| **way == how).count();
        json!({
            "adopted": self.keys().is_some(),
            "relay": self.keys().map(|k| k.relay),
            "status": *self.status.lock().unwrap(),
            "links": {"direct": reached("direct"), "relay": reached("relay")},
            "port": self.port(),
        })
    }

    fn status(&self) -> Value {
        let keys = self.keys();
        let pairings: Vec<Value> = self
            .pairings
            .lock()
            .unwrap()
            .iter()
            .map(|(id, p)| json!({"id": id, "name": p.name, "check": p.check, "shares": p.shares}))
            .collect();
        json!({
            "adopted": keys.is_some(),
            "relay": keys.as_ref().map(|k| k.relay.clone()),
            "mac": keys.as_ref().map(|k| k.mac.clone()),
            "key": keys.as_ref().and_then(Keys::key).map(|k| base64(&k.public())),
            "status": *self.status.lock().unwrap(),
            "pairings": pairings,
            "links": *self.links.lock().unwrap(),
            "port": self.port(),
            "phoneHeard": self.heard.load(Ordering::SeqCst),
        })
    }

    /// Zero.app's connection, answering device ops from now on; the one before it is let go.
    pub fn attach_app(&self, out: mpsc::UnboundedSender<Value>) -> u64 {
        let mut app = self.app.lock().unwrap();
        app.next += 1;
        let id = app.next;
        app.out = Some((id, out));
        // Until it says where the user is, it's an app that pushes for itself (alerts.rs).
        self.alerting.lock().unwrap().presence = None;
        id
    }

    pub(crate) fn app_open(&self) -> bool {
        self.app.lock().unwrap().out.is_some()
    }

    /// An event for the app, answered by nothing: whether it's there to hear it.
    pub(crate) fn tell_app(&self, event: Value) -> bool {
        self.app.lock().unwrap().out.as_ref().is_some_and(|(_, out)| out.send(event).is_ok())
    }

    /// When a phone was last heard from, in ms.
    pub(crate) fn phone_heard(&self) -> i64 {
        self.heard.load(Ordering::SeqCst)
    }

    /// Its connection closed: what it was asked fails now, rather than at the timeout.
    pub fn detach_app(&self, id: u64) {
        let mut app = self.app.lock().unwrap();
        if app.out.as_ref().is_some_and(|(at, _)| *at == id) {
            app.out = None;
            app.waiting.clear();
            self.alerting.lock().unwrap().presence = None
        }
    }

    pub fn app_answered(&self, answer: &Value) {
        let Some(ticket) = answer["ticket"].as_u64() else { return };
        if let Some(waiting) = self.app.lock().unwrap().waiting.remove(&ticket) {
            let _ = waiting.send(match answer["error"].as_str() {
                Some(error) => Err(error.to_string()),
                None => Ok(answer["result"].clone()),
            });
        }
    }

    async fn ask_app(&self, mut event: Value) -> Result<Value, String> {
        let (answer, answered) = oneshot::channel();
        let ticket = {
            let mut app = self.app.lock().unwrap();
            let Some((_, out)) = app.out.clone() else { return Err(String::new()) };
            app.next += 1;
            let ticket = app.next;
            app.waiting.insert(ticket, answer);
            event["ticket"] = json!(ticket);
            if out.send(event).is_err() {
                return Err(String::new());
            }
            ticket
        };
        match tokio::time::timeout(Duration::from_secs(60), answered).await {
            Ok(Ok(answer)) => answer,
            _ => {
                self.app.lock().unwrap().waiting.remove(&ticket);
                Err(String::new())
            }
        }
    }

    /// Lines to every device linked now: an event the app says (a notification taken off). Not kept for one whose
    /// queue is full: it's being dropped.
    pub(crate) fn tell(&self, line: &Value) {
        let line = line.to_string().into_bytes();
        self.told.lock().unwrap().retain(|link| !matches!(link.try_send(line.clone()), Err(mpsc::error::TrySendError::Closed(_))))
    }
}

/// The relay's socket for this Mac, kept up while the tunnel has keys and a relay (keep_up), and started again at once
/// when the relay changes. Also keeps the links to paired Macs.
pub async fn run(zerod: Zerod) {
    let tunnel = &zerod.integrations.tunnel;
    let mut changed = tunnel.changed.subscribe();
    // The standalone's tunnel serves browsers and the standalones linked in its page (job 24); never the mesh (remote.md).
    tokio::spawn(peers(zerod.clone()));
    tokio::spawn(crate::agent_files::every_minute(zerod.clone()));
    if !crate::own::isolated() {
        tokio::spawn(crate::mesh::links::keep(zerod.clone()));
    }
    loop {
        changed.borrow_and_update();
        // The standalone's, only a relay allowed_relay allows, however it was set.
        let allowed = |k: &Keys| !k.relay.is_empty() && (!crate::own::isolated() || allowed_relay(&k.relay).is_ok());
        let Some(keys) = tunnel.keys().filter(allowed) else {
            tunnel.say("off");
            if changed.changed().await.is_err() {
                return;
            }
            continue;
        };
        tokio::select! {
            _ = keep_up(|| host(&zerod, &keys), |status| tunnel.say(status)) => {}
            changed = changed.changed() => if changed.is_err() { return },
        }
    }
}

/// The relay the standalone may use besides one on this machine: Zero's hosted one, by its one name (remote.md).
pub const HOSTED_RELAY: &str = "relay.withzero.dev";

/// The hosted console's link to a pairing, for an invite on HOSTED_RELAY: the pair link's query as the page's fragment
/// (never sent to a server). None for any other relay: the console's CSP reaches HOSTED_RELAY alone.
pub fn console_link(link: &str) -> Option<String> {
    let query = link.trim().strip_prefix("zero://pair?")?;
    (Invite::parse(link)?.relay == format!("wss://{HOSTED_RELAY}")).then(|| format!("https://console.withzero.dev/#{query}"))
}

/// `zero login`'s link (connection.rs): pairBrowser's, with a short code in its fragment against phishing, which
/// `zero login` prints and the console's Add screen shows ("ABC-234": letters and digits not taken for one another).
/// `task`: the task the caller runs inside. On a machine with something to take (in an account, or with sign-ins), a
/// browser that pairs with a task's link waits for the user's Allow (add-machine PLAN.md 4.3: a link in an agent's
/// transcript reads the Secret Key); `allow` says so. The user's own terminal never asks.
pub fn login(zerod: &Zerod, task: Option<String>) -> Result<Value, String> {
    // A tunnel with no relay (one pairExtension made) makes a link that reaches nothing.
    if zerod.integrations.tunnel.keys().is_none_or(|keys| keys.relay.is_empty()) {
        return Err("Zero isn't on a relay: start zerod with --relay to pair a browser elsewhere".into());
    }
    let mut given = browsers_pairing(zerod, "", "pairBrowser", None, None)?;
    const PLAIN: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut check: String = crate::noise::random::<6>().iter().map(|b| PLAIN[*b as usize % PLAIN.len()] as char).collect();
    check.insert(3, '-');
    let link = format!("{}&check={check}", given["link"].as_str().unwrap_or(""));
    given["console"] = json!(console_link(&link));
    given["link"] = json!(link);
    given["check"] = json!(check);
    if let Some(named) = asks_first(zerod, task) {
        tunnel_codes(zerod).ask_first(given["code"].as_str().unwrap_or(""), named);
        given["allow"] = json!(true);
    }
    Ok(given)
}

/// Who made a code a browser pairs with only after the user's Allow: a task, on a machine with something to take (in
/// an account, or with sign-ins). The user's own terminal never asks (add-machine PLAN.md 4.3).
fn asks_first(zerod: &Zerod, task: Option<String>) -> Option<String> {
    let something = crate::account::kept_account(zerod.daemon.home()).is_some() || !zerod.daemon.signins.list().is_empty();
    let task = task.filter(|_| something)?;
    Some(zerod.daemon.get(&task).and_then(|t| t.label.or(t.title)).map_or(task.clone(), |name| format!("{name} ({task})")))
}

/// `zero login`'s code's symbols: the Secret Key's alphabet (no 0, 1, I, O or U), as the account server and the page
/// take them.
pub const LINK_ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTVWXYZ";
/// After a browser paired by a code, how long its page has to run Add and reload (its link ending) before the wait
/// says what came anyway.
pub const LOGIN_ADDING: Duration = Duration::from_secs(2 * 60);
/// Then what came (links, sign-ins) is settled once it's unchanged this long, or after `LOGIN_SETTLE` at most.
pub const LOGIN_QUIET: Duration = Duration::from_secs(2);
pub const LOGIN_SETTLE: Duration = Duration::from_secs(30);

/// The machine's row the account server keeps for a code (apps/account `/zero/link/register`).
pub struct LinkRow<'a> {
    pub relay: &'a str,
    pub mac: &'a str,
    pub noise: &'a str,
    pub name: &'a str,
    pub kind: &'a str,
}

/// The register's body, signed by `key` at `at` (ms): the one place its format lives. Over the account server's
/// message (sig.ts): "zero link v1", SHA-256 of the origin, then [hex SHA-256 of the code, relay, mac, noise, signing,
/// name, kind, at]. The code itself never leaves this machine but to the caller.
pub fn link_signed(key: &ed25519_dalek::SigningKey, origin: &str, code: &str, row: &LinkRow, at: i64) -> Value {
    let signing = base64(key.verifying_key().as_bytes());
    let hash: String = crate::integrations::sha256(code.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let at_text = at.to_string();
    let body = crate::account::fields(&[&hash, row.relay, row.mac, row.noise, &signing, row.name, row.kind, &at_text]);
    let signature = base64(&crate::mesh::sign(key, crate::mesh::Context::Link, &crate::account::scope(origin), &body));
    json!({"code": hash, "relay": row.relay, "mac": row.mac, "noise": row.noise, "signing": signing, "name": row.name,
           "kind": row.kind, "at": at, "signature": signature})
}

/// A `zero login` code's way, for its wait: what this machine had when it was made, then the browser that came.
struct Login {
    had: Had,
    until: tokio::time::Instant,
    state: LoginState,
}

#[derive(Clone, PartialEq, Eq)]
enum LoginState {
    Waiting,
    /// A browser's handshake took it: the user's Allow may be open.
    Pairing,
    /// Its name and key.
    Paired(String, String),
    /// Paired, and its page has left since (it reloads once Add is done, or Cancel removed it).
    Left(String, String),
    Refused,
}

/// What the wait reports: the Macs this one is linked to, its sign-ins, its account.
#[derive(Clone, PartialEq, Eq)]
struct Had {
    linked: std::collections::BTreeSet<String>,
    signins: std::collections::BTreeSet<String>,
    account: Option<String>,
}

fn had(zerod: &Zerod) -> Had {
    let devices = zerod.integrations.devices.list();
    let linked = devices.into_iter().filter(|d| d.kind == Kind::Mac && d.level != Level::Never).map(|d| d.name).collect();
    let cli = |p: crate::model::Provider| match p {
        crate::model::Provider::Claude => "Claude Code",
        crate::model::Provider::Codex => "Codex",
        crate::model::Provider::Opencode => "OpenCode",
    };
    let signins = zerod.daemon.signins.list().into_iter().filter(|s| !s.pending).map(|s| format!("{}: {}", cli(s.cli), s.label)).collect();
    Had { linked, signins, account: crate::account::kept_account(zerod.daemon.home()) }
}

/// A code a handshake took: refused for its wait on every way out before it paired.
struct Spent<'a>(&'a Tunnel, Option<&'a str>);

impl Drop for Spent<'_> {
    fn drop(&mut self) {
        if let Some(code) = self.1
            && let Some(login) = self.0.logins.lock().unwrap().get_mut(code)
            && login.state == LoginState::Pairing
        {
            login.state = LoginState::Refused
        }
    }
}

/// The handshake's word on a code, when it's one a `zero login` waits on.
fn login_now(tunnel: &Tunnel, code: Option<&str>, state: LoginState) {
    if let Some(code) = code
        && let Some(login) = tunnel.logins.lock().unwrap().get_mut(code)
    {
        login.state = state;
    }
}

/// `zero login`'s code (connection.rs `loginCode`): offered as a pair code here, its hash registered with the account
/// server with this machine's row, signed by its key, so the page that redeems it dials this machine and pairs with the
/// code. A task's code waits for the user's Allow as `login`'s link does (`allow`). Answers the code (8 symbols), the
/// page and its end; the code goes to the caller alone, never to a log.
pub async fn login_code(zerod: &Zerod, task: Option<String>) -> Result<Value, String> {
    let tunnel = &zerod.integrations.tunnel;
    let keys = tunnel
        .keys()
        .filter(|keys| !keys.relay.is_empty())
        .ok_or("Zero isn't on a relay: start zerod with --relay to pair a browser elsewhere")?;
    // The console dials Zero's relay (or, in development, one on this machine), as `console_link` has it.
    let local = ["ws://127.0.0.1", "ws://localhost", "ws://[::1]"].iter().any(|start| keys.relay.starts_with(start));
    if keys.relay != format!("wss://{HOSTED_RELAY}") && !local {
        return Err(format!("This machine's relay isn't Zero's own, so {} can't reach it", crate::lease::ORIGIN));
    }
    let noise = base64(&keys.key().ok_or("This Mac's tunnel has no key")?.public());
    let key = crate::account::signing(zerod)?;
    let name: String = mac_name().chars().filter(|c| !c.is_control()).take(64).collect();
    let name = if name.trim().is_empty() { "Zero".to_string() } else { name };
    let kind = if cfg!(target_os = "macos") {
        "mac"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    };
    let code = tunnel_codes(zerod).offer_link(crate::now());
    // Before the account server has its hash: from then on its operator could pair by the code (accounts-plan 0.12).
    let allow = asks_first(zerod, task).map(|named| tunnel_codes(zerod).ask_first(&code, named)).is_some();
    let row = LinkRow { relay: &keys.relay, mac: &keys.mac, noise: &noise, name: &name, kind };
    let body = link_signed(&key, crate::lease::ORIGIN, &code, &row, crate::now_ms());
    let url = format!("{}/api/auth/zero/link/register", crate::lease::ORIGIN);
    let config = crate::integrations::curl_config(&url, None, &body.to_string(), "application/json")
        + "max-time = 15\nwrite-out = \"\\n%{http_code}\"\n";
    let printed = zerod.integrations.fetch(["curl", "-sS", "-K", "-"].map(String::from).to_vec(), Some(config)).await;
    let refused = |why: String| {
        tunnel_codes(zerod).withdraw_code(&code);
        Err(why)
    };
    let printed = match printed {
        Ok(printed) => printed,
        Err(_) => return refused("Zero couldn't reach the account server".into()),
    };
    let (answer, status) = printed.trim_end_matches('\n').rsplit_once('\n').unwrap_or(("", ""));
    if status.trim() != "200" {
        let said = serde_json::from_str::<Value>(answer).ok().and_then(|a| a["message"].as_str().map(String::from));
        return refused(format!("The account server refused the code: {}", said.unwrap_or_else(|| format!("HTTP {}", status.trim()))));
    }
    let mut given = json!({"code": code, "url": format!("{}/link", crate::lease::ORIGIN), "until": crate::now() + CODE_LIFE});
    if allow {
        given["allow"] = json!(true);
    }
    let now = tokio::time::Instant::now();
    let until = now + Duration::from_secs(CODE_LIFE as u64);
    let mut logins = tunnel.logins.lock().unwrap();
    // A code nobody waited on is dropped within the hour.
    logins.retain(|_, login| login.until + Duration::from_secs(3600) > now);
    logins.insert(code, Login { had: had(zerod), until, state: LoginState::Waiting });
    Ok(given)
}

/// `zero login`'s wait on its code (connection.rs `loginWait`): until a browser paired by it (or was refused, or the
/// code ended), then until its page left (it reloads once Add is done; `LOGIN_ADDING` at most) and what came settled
/// (`LOGIN_QUIET`, `LOGIN_SETTLE` at most). Answers the browser's name, the Macs this one is linked to, the sign-ins
/// that came, and its account.
pub async fn login_wait(zerod: &Zerod, code: &str) -> Result<Value, String> {
    let tunnel = &zerod.integrations.tunnel;
    let tick = Duration::from_millis(250);
    let state = || tunnel.logins.lock().unwrap().get(code).map(|l| (l.state.clone(), l.until));
    let gone = || {
        tunnel.logins.lock().unwrap().remove(code);
    };
    let paired = loop {
        let Some((now, until)) = state() else { return Err("No zero login waits on that code".into()) };
        let until = if now == LoginState::Pairing { until + Duration::from_secs(crate::account::ALLOW_WITHIN as u64) } else { until };
        match now {
            LoginState::Paired(name, key) | LoginState::Left(name, key) => break (name, key),
            LoginState::Refused => {
                gone();
                return Err("The pairing was refused in Zero: run zero login again".into());
            }
            _ if tokio::time::Instant::now() >= until => {
                gone();
                tunnel_codes(zerod).withdraw_code(code);
                return Err("No browser paired in 5 minutes: run zero login again".into());
            }
            _ => tokio::time::sleep(tick).await,
        }
    };
    let adding = tokio::time::Instant::now() + LOGIN_ADDING;
    while !matches!(state(), Some((LoginState::Left(..), _)) | None) && tokio::time::Instant::now() < adding {
        tokio::time::sleep(tick).await
    }
    let settle = tokio::time::Instant::now() + LOGIN_SETTLE;
    let (mut last, mut since) = (had(zerod), tokio::time::Instant::now());
    while since.elapsed() < LOGIN_QUIET && tokio::time::Instant::now() < settle {
        tokio::time::sleep(tick).await;
        let now = had(zerod);
        if now != last {
            (last, since) = (now, tokio::time::Instant::now());
        }
    }
    let before = tunnel.logins.lock().unwrap().remove(code).map(|l| l.had);
    let (paired, key) = paired;
    // The page's Cancel removes the browser it paired.
    if !zerod.integrations.devices.list().iter().any(|d| d.key == key) {
        return Err(format!("{paired} paired, then the page was cancelled: it isn't paired with this machine any more"));
    }
    let came: Vec<&String> = last.signins.iter().filter(|s| before.as_ref().is_none_or(|b| !b.signins.contains(*s))).collect();
    Ok(json!({"paired": paired, "linked": last.linked, "signins": came, "account": last.account}))
}

fn tunnel_codes(zerod: &Zerod) -> std::sync::MutexGuard<'_, Codes> {
    zerod.integrations.tunnel.codes.lock().unwrap()
}

/// The user's Allow for a browser pairing with a task's `zero login` link (Codes::ask_first): open until they answer
/// or it expires (5 minutes).
async fn user_allows(zerod: &Zerod, browser: &str, task: &str) -> bool {
    let agent = crate::ask::AgentIdentity { name: "Zero".into(), ..Default::default() };
    let mut ask =
        crate::ask::Ask::new(crate::ask::AskKind::Approve, "A browser asks to pair with this machine", agent, crate::account::ALLOW_WITHIN);
    ask.body = format!(
        "{browser} asks to pair with this machine at Work, by a link the task {task} made with zero login. It could then \
         use this machine as you do, and read its Secret Key. Allow it only if you opened that link yourself."
    );
    ask.options = vec!["Allow".into(), "Refuse".into()];
    let mut events = zerod.inbox.subscribe();
    let id = zerod.inbox.create(ask, false).id;
    // ponytail: the browser leaving doesn't withdraw the ask (its frames aren't read here, not to lose its first
    // requests): the ask expires, or an Allow saves a browser that pairs again by its key.
    loop {
        if let Some(ask) = zerod.inbox.ask(&id).filter(|a| a.state.is_final()) {
            return ask.state == crate::ask::AskState::Answered && ask.choice == Some(0) && zerod.inbox.answered_here(&id);
        }
        if matches!(events.recv().await, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
            return false;
        }
    }
}

/// A paired browser's own pairing, in the standalone (devices::OWN_OPS): `pairBrowser` a link for another browser (at
/// Work, once, five minutes, as serve prints; no mesh code in it), `devices` the browsers and phones paired (their
/// name, kind, level and state, nothing they told this Mac; `you` the asking one), `removeDevice` one of them.
/// From wherever the browser connects: the page on the machine and the hosted console do the same. The Macs linked
/// (macs_pairing) are listed and removed here too, and renamed nowhere.
pub fn browsers_pairing(zerod: &Zerod, own: &str, op: &str, key: Option<&str>, name: Option<&str>) -> Result<Value, String> {
    match op {
        "pairBrowser" => {
            let tunnel = &zerod.integrations.tunnel;
            let keys = tunnel.keys().ok_or("Zero isn't on a relay: start it with --relay to add a browser elsewhere")?;
            let public = keys.key().ok_or("This Mac's tunnel has no key")?.public();
            // At the one level (devices::reads_as): a level a page still sends with it is passed over.
            let code = tunnel.codes.lock().unwrap().offer_for(Level::Work, Some(Kind::Browser), crate::now());
            let link = Invite { relay: keys.relay, mac: keys.mac, key: public, code: code.clone() }.link();
            Ok(json!({"link": link, "code": code, "until": crate::now() + CODE_LIFE, "console": console_link(&link)}))
        }
        // Zero for Chrome's link build, on this Mac: a link it takes pasted into its own page (never from a web page),
        // at Work, once, five minutes. No relay needed: the standalone's key is made here if it has none, and the page adds
        // its own port (`local`), where the extension finds the standalone's /link.
        "pairExtension" => {
            let tunnel = &zerod.integrations.tunnel;
            if tunnel.keys().is_none() {
                let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
                let keys = Keys {
                    key: base64(&Key::random().bytes()),
                    token: hex(&crate::noise::random::<32>()),
                    mac: hex(&crate::noise::random::<16>()),
                    relay: String::new(),
                };
                zerod.integrations.adopt_tunnel(keys, vec![])?;
            }
            let keys = tunnel.keys().ok_or("This Mac's tunnel has no key")?;
            let public = keys.key().ok_or("This Mac's tunnel has no key")?.public();
            let code = tunnel.codes.lock().unwrap().offer_for(Level::Work, Some(Kind::Extension), crate::now());
            let link = Invite { relay: keys.relay, mac: keys.mac, key: public, code: code.clone() }.link();
            Ok(json!({"link": link, "code": code, "until": crate::now() + CODE_LIFE}))
        }
        "devices" => {
            let devices = zerod.integrations.devices.list();
            let rows = devices.iter().map(|d| {
                let mut row =
                    json!({"key": d.key, "name": d.name, "kind": d.kind, "level": d.level, "addedAt": d.added_at, "you": d.key == own,
                        "terminal": d.terminal.is_some()});
                // A Mac's tunnel id: the account's machines are matched to it.
                if d.kind == Kind::Mac && let Some(mac) = &d.mac {
                    row["mac"] = json!(mac)
                }
                // And its relay: with its key and id, a page paired here reaches it while this machine is away.
                if d.kind == Kind::Mac && let Some(relay) = d.relay.as_ref().filter(|r| !r.is_empty()) {
                    row["relay"] = json!(relay)
                }
                if let Some(ssh) = d.kind.eq(&Kind::Mac).then_some(d.ssh.as_ref()).flatten() {
                    row["ssh"] = json!(ssh)
                }
                for (field, value) in crate::device_state::of(zerod, &d.key).as_object().into_iter().flatten() {
                    row[field] = value.clone()
                }
                row
            });
            Ok(json!(rows.collect::<Vec<_>>()))
        }
        // How this machine reaches a linked Mac over SSH, over what that Mac says (`sshAddress`); none: what it says.
        "deviceSsh" => {
            let key = key.ok_or("Which device?")?;
            let mut device = zerod.integrations.devices.list().into_iter().find(|d| d.key == key && d.kind == Kind::Mac);
            let device = device.as_mut().ok_or("Not a machine linked with this one")?;
            let host = name.map(str::trim).filter(|host| !host.is_empty());
            device.ssh = host.map(|host| crate::open_in::ssh_host(host).map(String::from)).transpose()?;
            zerod.integrations.save_device(device.clone())?;
            let _ = zerod.notices.send("devices");
            Ok(Value::Null)
        }
        "renameDevice" => {
            let key = key.ok_or("Which device?")?;
            let mut device = zerod.integrations.devices.list().into_iter().find(|d| d.key == key && d.kind != Kind::Mac);
            let device = device.as_mut().ok_or("Not a browser or phone paired with Zero")?;
            device.name = name.and_then(crate::devices::plain_name).ok_or("A device's name is plain text, up to 64 characters")?;
            zerod.integrations.save_device(device.clone())?;
            let _ = zerod.notices.send("devices");
            Ok(Value::Null)
        }
        _ => {
            let key = key.ok_or("Which device?")?;
            let gone = zerod.integrations.devices.list().into_iter().find(|d| d.key == key);
            let gone = gone.ok_or("Not a browser or phone paired with Zero")?;
            // Who asked, by its key's first 6 characters: a removal the user didn't mean is traced to a device.
            eprintln!("zerod: {:?} removed by {}…", gone.name, own.chars().take(6).collect::<String>());
            zerod.integrations.remove_device(key)?;
            let _ = zerod.notices.send("devices");
            let knew = crate::account::removed(zerod, &gone);
            // A linked Mac is told, so it forgets this one too, as the app's removeDevice does.
            if gone.kind == Kind::Mac && gone.mac.is_some() {
                tokio::spawn(tell_unpaired(zerod.clone(), gone));
            }
            // Whether it could know the Secret Key: the page offers a new one then.
            Ok(json!({"knewKey": knew}))
        }
    }
}

/// Another standalone linked as a Mac, from the standalone's page wherever it is open (devices::MAC_LINK): as
/// Zero.app pairs two Macs (pairCode for a Mac, pairWith, pairConfirm beside the check code both pages show), each
/// at Watch or Work, never Owner (the old lead, job 24); `tunnel` only the pairings waiting on the user.
pub async fn macs_pairing(zerod: &Zerod, op: &str, args: &Value) -> Result<Value, String> {
    if !crate::own::isolated() {
        return Err("Link a Mac in Zero's page".into());
    }
    // One level (devices::reads_as): a level a page still sends with it is passed over.
    let level = || Ok::<Level, String>(Level::Work);
    match op {
        "pairCode" if args["kind"] != "mac" => Err("Zero's page makes a code for a Mac only: Add a browser makes a browser's".into()),
        // One Mac code at a time: a new one (another level picked) withdraws the link shown before it.
        "pairCode" => {
            let level = level()?;
            zerod.integrations.tunnel.codes.lock().unwrap().withdraw(Kind::Mac);
            self::op(zerod, op, json!({"kind": "mac", "level": level})).await
        }
        "pairWith" => self::op(zerod, op, json!({"link": args["link"], "level": level()?})).await,
        "pairConfirm" => self::op(zerod, op, json!({"pairing": args["pairing"], "ok": args["ok"] == true})).await,
        "tunnel" => Ok(json!({"pairings": zerod.integrations.tunnel.status()["pairings"]})),
        other => Err(format!("Unknown op {other}")),
    }
}

/// Whether the standalone may use `relay`: ws:// to this machine, or wss:// to HOSTED_RELAY, nothing else. An allow-list, as
/// the relay has more than one name (its workers.dev one, and the beta-relay one it replaced): none of those.
pub fn allowed_relay(relay: &str) -> Result<(), String> {
    let refused = || format!("zerod reaches only a relay on this machine (ws://127.0.0.1:port) or wss://{HOSTED_RELAY}");
    let relay = relay.trim().trim_end_matches('/');
    let local = |authority: &str| {
        let host = match authority.strip_prefix('[') {
            Some(rest) => rest.split_once(']').map(|(host, _)| host),
            None => Some(authority.rsplit_once(':').map_or(authority, |(host, _)| host)),
        };
        host.is_some_and(|host| ["127.0.0.1", "localhost", "::1"].contains(&host))
    };
    match relay.split_once("://") {
        Some(("ws", authority)) if !authority.contains('/') && local(authority) => Ok(()),
        Some(("wss", HOSTED_RELAY)) => Ok(()),
        _ => Err(refused()),
    }
}

/// The standalone's tunnel, started by `serve --relay` and only then: browsers reach it through `relay`, pairing with a
/// browser code. Its keys are made here the first time and kept in its home's vault (never the app's, never the
/// Keychain); its relay id and token are its own.
pub fn start_remote(zerod: &Zerod, relay: &str) -> Result<(), String> {
    allowed_relay(relay)?;
    let integrations = &zerod.integrations;
    if integrations.tunnel.keys().is_some() {
        integrations.set_relay(relay)?;
    } else {
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let keys = Keys {
            key: base64(&Key::random().bytes()),
            token: hex(&crate::noise::random::<32>()),
            mac: hex(&crate::noise::random::<16>()),
            relay: relay.into(),
        };
        integrations.adopt_tunnel(keys, vec![])?;
    }
    if crate::own::isolated() {
        tokio::spawn(run(zerod.clone()));
    }
    Ok(())
}

/// How a relay socket ended: why, how long it was up, and the relay's limit if it said one.
pub struct Ended {
    pub why: String,
    pub up_for: Duration,
    pub limited: Option<String>,
}

/// A socket up this long was a good one: it's opened again at once, then the waits start again from a second. Shorter, it's the relay closing it
/// (another process holding the same id, a limit), and coming straight back would load it all day.
const STAYED_UP: Duration = Duration::from_secs(30);
/// A socket that came up and soon ended (the relay closing it), or one limited: tried again this far apart at most.
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// Out of reach (the network down, the Mac asleep): tried this often at most, so it's back soon after the network is.
const UNREACHED_WAIT: Duration = Duration::from_secs(15);

/// A socket opened again each time it ends, twice as long after each up to a minute (UNREACHED_WAIT if it never came up). Limited, it waits the longest
/// and its status stays the limit until a socket is up without one.
pub async fn keep_up<F: std::future::Future<Output = Ended>>(mut connect: impl FnMut() -> F, say: impl Fn(&str)) {
    let (mut wait, mut limited) = (Duration::from_secs(1), None::<String>);
    loop {
        if limited.is_none() {
            say("connecting")
        }
        let ended = connect().await;
        // A good socket gone (Cloudflare drops it every few hours): opened again at once, inside the page's blip.
        if ended.up_for >= STAYED_UP {
            wait = Duration::ZERO
        }
        match ended.limited {
            Some(limit) => limited = Some(limit),
            None if !ended.up_for.is_zero() => limited = None,
            None => {}
        }
        match &limited {
            Some(limit) => {
                say(&format!("limited: {limit}"));
                wait = LONGEST_WAIT
            }
            None => say(&format!("failed: {}", ended.why)),
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).max(Duration::from_secs(1)).min(if ended.up_for.is_zero() { UNREACHED_WAIT } else { LONGEST_WAIT });
    }
}

/// One relay socket, until it ends.
async fn host(zerod: &Zerod, keys: &Keys) -> Ended {
    let headers = [format!("Authorization: Bearer {}", keys.token)];
    let (send, mut receive) = match open(&keys.relay, &format!("/mac/{}", keys.mac), &headers).await {
        Ok(socket) => socket,
        Err(why) => return Ended { why, up_for: Duration::ZERO, limited: None },
    };
    let tunnel = &zerod.integrations.tunnel;
    let mut devices = zerod.integrations.devices.subscribe();
    // The devices' push tokens, told the relay: the only ones it sends this Mac's pushes to. A token two devices hold
    // (the iPhone app's page and its old native pairing) once; the relay keeps 10.
    let register = || {
        let mut tokens: Vec<String> = vec![];
        for token in zerod.integrations.devices.list().into_iter().filter_map(|d| d.push) {
            if !tokens.contains(&token) && tokens.len() < 10 {
                tokens.push(token)
            }
        }
        Message::Text(json!({"push": tokens}).to_string())
    };
    let _ = send.send(register());
    // The relay says nothing until a device connects: its answer to a ping says the socket is up.
    let _ = send.send(Message::Ping);
    // The socket's conns, phones' and members' alike, kept by the mesh's relay side (mesh/transport.rs): its budget of
    // handshakes under way closes the oldest for a new one. It ends once `to_conns` goes, with this.
    let (to_conns, from_relay) = mpsc::channel::<String>(QUEUE);
    let (to_relay, mut from_conns) = mpsc::channel::<String>(QUEUE);
    let (opens, mut opened) = mpsc::channel(QUEUE);
    let lost = crate::mesh::transport::Lost::default();
    tokio::spawn(crate::mesh::transport::relay(from_relay, to_relay, opens, lost.clone()));
    let mut ping = tokio::time::interval(Duration::from_secs(20));
    // By the wall clock: tokio's stops while the Mac sleeps, and a socket dead after it would look heard from.
    let (mut heard, mut up, mut ponged, mut limited) = (std::time::SystemTime::now(), None, false, None);
    let ended = |why: &str, up: Option<tokio::time::Instant>, limited: Option<String>| Ended {
        why: why.into(),
        up_for: up.map(|at: tokio::time::Instant| at.elapsed()).unwrap_or_default(),
        limited,
    };
    loop {
        tokio::select! {
            message = receive.recv() => {
                let Some(message) = message else { return ended("The relay closed the connection", up, limited) };
                heard = std::time::SystemTime::now();
                if up.is_none() {
                    up = Some(tokio::time::Instant::now());
                    tunnel.say("connected")
                }
                ponged |= matches!(message, Message::Pong);
                if let Message::Closed(words) = &message {
                    return ended(&format!("The relay closed the connection ({words})"), up, limited);
                }
                let Message::Text(text) = message else { continue };
                let Ok(said) = serde_json::from_str::<Value>(&text) else { continue };
                if let Some(limit) = said["limit"].as_str() {
                    tunnel.say(&format!("limited: {limit}"));
                    limited = Some(limit.to_string());
                    continue;
                }
                if let Some(conn) = said["conn"].as_str()
                    && let Some(close) = crate::mesh::transport::hand(&to_conns, &lost, conn, text.to_string())
                {
                    let _ = send.send(Message::Text(close));
                }
            }
            Some((sending, frames)) = opened.recv() => drop(tokio::spawn(answer(zerod.clone(), sending, frames, Door::Relay))),
            Some(said) = from_conns.recv() => {
                if send.send(Message::Text(said)).is_err() {
                    return ended("The relay closed the connection", up, limited);
                }
            }
            changed = devices.changed() => if changed.is_ok() { let _ = send.send(register()); },
            _ = ping.tick() => {
                // A socket gone dead (the Mac slept, its network changed) says nothing, and the relay keeps handing it
                // devices it never hears. Only once the relay has answered a ping: one that never does isn't dropped
                // every 50 seconds for it.
                if ponged && heard.elapsed().unwrap_or_default() > Duration::from_secs(50) {
                    return ended("The relay went quiet", up, limited);
                }
                let _ = send.send(Message::Ping);
            }
        }
    }
}

/// A WebSocket to the relay: wss:// (TLS, the relay's own; Noise is inside it) or ws:// (a relay on this network).
pub async fn open(
    relay: &str, path: &str, headers: &[String],
) -> Result<(mpsc::UnboundedSender<Message>, mpsc::UnboundedReceiver<Message>), String> {
    let relay = relay.trim().trim_end_matches('/');
    let (tls, rest) = match relay.split_once("://") {
        Some(("wss" | "https", rest)) => (true, rest),
        Some(("ws" | "http", rest)) => (false, rest),
        _ => return Err("That isn't a relay's address".into()),
    };
    let (authority, base) = rest.split_once('/').map(|(a, p)| (a, format!("/{p}"))).unwrap_or((rest, String::new()));
    let host = authority.rsplit_once(':').filter(|(_, port)| port.parse::<u16>().is_ok()).map(|(h, _)| h);
    let address = if host.is_some() { authority.to_string() } else { format!("{authority}:{}", if tls { 443 } else { 80 }) };
    let host = host.unwrap_or(authority);
    let tcp = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(&address))
        .await
        .map_err(|_| format!("Can't reach {host}"))?
        .map_err(|e| format!("Can't reach {host}: {e}"))?;
    let path = base + path;
    // The handshakes bounded too: a network gone after the connect would leave them waiting for good.
    let opening = async {
        if !tls {
            return crate::websocket::over(tcp, authority, &path, headers).await;
        }
        let mut roots = tokio_rustls::rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let mut config = tokio_rustls::rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
        // HTTP/1.1 only: the upgrade to a WebSocket is one of its.
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let name = tokio_rustls::rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
        let stream = tokio_rustls::TlsConnector::from(std::sync::Arc::new(config))
            .connect(name, tcp)
            .await
            .map_err(|e| format!("Can't reach {host} securely: {e}"))?;
        crate::websocket::over(stream, authority, &path, headers).await
    };
    tokio::time::timeout(Duration::from_secs(20), opening).await.map_err(|_| format!("{host} didn't answer"))?
}

type Frames = (mpsc::Sender<Vec<u8>>, mpsc::Receiver<Vec<u8>>);

/// The relay's `/phone/<mac>` socket, as a device dials a Mac: binary frames each way.
pub async fn relay_frames(relay: &str, mac: &str) -> Result<Frames, String> {
    let (send, mut receive) = open(relay, &format!("/phone/{}", escape(mac)), &[]).await?;
    let (frames_out, mut outgoing) = mpsc::channel::<Vec<u8>>(QUEUE);
    let (arrived, frames) = mpsc::channel(QUEUE);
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
                && arrived.send(frame).await.is_err()
            {
                break;
            }
        }
    });
    Ok((frames_out, frames))
}

/// The direct path's frames: each a 2-byte length, then the frame (Noise's are never longer), an empty one keeping a
/// quiet link alive. Closed once its link lets go, after QUIET with nothing heard, or once it doesn't take what it's
/// sent for STUCK; either half ending ends the other, so the socket closes.
fn framed<S: AsyncRead + AsyncWrite + Send + 'static>(stream: S) -> Frames {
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

/// The direct path: devices on the same network or tailnet connect here without the relay. Anyone else is closed
/// before a byte is read, and a key this Mac doesn't know after the handshake, before any op.
pub async fn listen(zerod: Zerod, address: &str) -> std::io::Result<SocketAddr> {
    let listener = TcpListener::bind(address).await?;
    let local = listener.local_addr()?;
    *zerod.integrations.tunnel.listening.lock().unwrap() = Some(local);
    tokio::spawn(async move {
        loop {
            let Ok((stream, from)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            };
            // A listener on loopback alone is a test's: zerod's own is on every address, and this Mac's other
            // processes aren't the user's devices.
            if near(from.ip()) || (local.ip().is_loopback() && from.ip().is_loopback()) {
                tokio::spawn(accept(zerod.clone(), stream, from.ip()));
            }
        }
    });
    Ok(local)
}

/// One connection to the direct path, from `from`: let in while that address has fewer than PER_ADDRESS and the path
/// fewer than DIRECT, and counted until its link ends.
pub async fn accept<S: AsyncRead + AsyncWrite + Send + 'static>(zerod: Zerod, stream: S, from: IpAddr) {
    let tunnel = &zerod.integrations.tunnel;
    {
        let mut direct = tunnel.direct.lock().unwrap();
        if direct.values().sum::<usize>() >= DIRECT || direct.get(&from).is_some_and(|n| *n >= PER_ADDRESS) {
            return;
        }
        *direct.entry(from).or_default() += 1;
    }
    let (send, frames) = framed(stream);
    answer(zerod.clone(), send, frames, Door::Port).await;
    let mut direct = tunnel.direct.lock().unwrap();
    if let Some(count) = direct.get_mut(&from) {
        *count -= 1;
        if *count == 0 {
            direct.remove(&from);
        }
    }
}

/// Whether a Mac's link is dialled straight to `address`: only one on the user's own networks (a hello's addresses
/// could point anywhere), and never from Zero Dev (own::direct_path).
pub fn direct(address: IpAddr) -> bool {
    crate::own::direct_path() && near(address)
}

/// Whether an address is on a network of the user's own: the LAN (private and link-local) or Tailscale
/// (100.64.0.0/10, fd7a:115c:a1e0::/48 within fc00::/7). Not this Mac: its other processes aren't devices.
pub fn near(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private() || v4.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => near(IpAddr::V4(v4)),
            None => (v6.segments()[0] & 0xffc0) == 0xfe80 || (v6.segments()[0] & 0xfe00) == 0xfc00,
        },
    }
}

/// This Mac's addresses on the user's own networks, with the direct path's port: none while it doesn't listen, and
/// only loopback's while it listens there alone (a test's). Sorted, so the same addresses read the same.
pub(crate) fn addresses(tunnel: &Tunnel) -> Vec<String> {
    let Some(listening) = *tunnel.listening.lock().unwrap() else { return vec![] };
    if listening.ip().is_loopback() {
        return vec![listening.to_string()];
    }
    let mut addresses: Vec<String> = interfaces()
        .into_iter()
        .filter(|ip| near(*ip) && !matches!(ip, IpAddr::V6(v6) if (v6.segments()[0] & 0xffc0) == 0xfe80))
        .map(|ip| SocketAddr::new(ip, listening.port()).to_string())
        .collect();
    addresses.sort();
    addresses.dedup();
    addresses
}

/// This machine's interfaces' addresses, macOS's and Linux's alike (ifconfig isn't on every Linux).
#[cfg(unix)]
fn interfaces() -> Vec<IpAddr> {
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills `list`, freed once below; each entry's address is read as its family says it is.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return vec![];
    }
    let (mut found, mut next) = (vec![], list);
    while let Some(entry) = unsafe { next.as_ref() } {
        if let Some(address) = unsafe { entry.ifa_addr.as_ref() } {
            match i32::from(address.sa_family) {
                libc::AF_INET => {
                    let v4 = unsafe { &*(entry.ifa_addr as *const libc::sockaddr_in) };
                    found.push(IpAddr::from(u32::from_be(v4.sin_addr.s_addr).to_be_bytes()))
                }
                libc::AF_INET6 => {
                    let v6 = unsafe { &*(entry.ifa_addr as *const libc::sockaddr_in6) };
                    found.push(IpAddr::from(v6.sin6_addr.s6_addr))
                }
                _ => {}
            }
        }
        next = entry.ifa_next;
    }
    unsafe { libc::freeifaddrs(list) };
    found
}

#[cfg(not(unix))]
fn interfaces() -> Vec<IpAddr> {
    vec![]
}

/// A device link's line in zerod's log: its name, its key's first 6 characters (enough to match devices-seen.json),
/// which way it went and `what` happened. Never the key, nor a value it carried.
pub fn link_line(name: &str, key: &str, via: &str, what: &str) -> String {
    let way = if via == "relay" { "through the relay" } else { "direct" };
    format!("a link with {name:?} ({}…) {way} {what}", key.chars().take(6).collect::<String>())
}

/// This machine's name: elsewhere than macOS, its host name.
#[cfg(not(target_os = "macos"))]
pub(crate) fn mac_name() -> String {
    crate::bridge::hostname()
}

/// This Mac's name (System Settings › General › Sharing), as the app said it.
#[cfg(target_os = "macos")]
pub(crate) fn mac_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        std::process::Command::new("/usr/sbin/scutil")
            .args(["--get", "ComputerName"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Mac".into())
    })
    .clone()
}

/// The first frames of a link, before anyone is known: a few seconds each, and no bigger than Noise's.
pub(crate) async fn first_frame(frames: &mut mpsc::Receiver<Vec<u8>>) -> Option<Vec<u8>> {
    tokio::time::timeout(Duration::from_secs(10), frames.recv()).await.ok().flatten().filter(|f| f.len() <= FIRST_FRAME)
}

/// A link's two halves once the handshake is done: lines read, lines said.
struct Reader {
    frames: mpsc::Receiver<Vec<u8>>,
    joiner: Joiner,
    opening: Cipher,
}

struct Writer {
    send: mpsc::Sender<Vec<u8>>,
    sealing: Cipher,
}

impl Reader {
    /// The next whole line; none once the link has closed, or a frame doesn't open. Safe to drop while waiting.
    async fn line(&mut self) -> Option<Vec<u8>> {
        self.next().await.ok()
    }

    /// The next whole line, or why there's none.
    async fn next(&mut self) -> Result<Vec<u8>, String> {
        loop {
            let frame = self.frames.recv().await.ok_or("its frames ended (the device or the relay closed it)")?;
            if let Some(line) = self.joiner.add(&frame, &mut self.opening).map_err(|e| format!("a frame didn't open: {e}"))? {
                return Ok(line);
            }
        }
    }
}

impl Writer {
    /// A line sealed and sent; false once the link is gone, or hasn't taken a frame for STUCK.
    async fn say(&mut self, line: &[u8]) -> bool {
        self.send(line).await.is_ok()
    }

    /// A line sealed and sent, or why not.
    async fn send(&mut self, line: &[u8]) -> Result<(), &'static str> {
        let frames = pieces(line, &mut self.sealing).map_err(|_| "a line didn't seal")?;
        for frame in frames {
            self.send.send_timeout(frame, STUCK).await.map_err(|e| match e {
                mpsc::error::SendTimeoutError::Timeout(_) => "the device took nothing for 30 s",
                mpsc::error::SendTimeoutError::Closed(_) => "its frames ended (the device or the relay closed it)",
            })?;
        }
        Ok(())
    }
}

/// The code both Macs show while pairing: six digits of the handshake's hash, the same on both sides only when no one
/// sits between them.
fn check(hash: [u8; 32]) -> String {
    format!("{:06}", u32::from_le_bytes([hash[0], hash[1], hash[2], hash[3]]) % 1_000_000)
}

/// A device connecting, through the relay or straight here (`direct`): the handshake as the Mac, then a phone with a
/// code paired at once, a Mac with a code left for both users to say Pair, a device known served. A known device with
/// a code on offer pairs again (a new level, or the other side removed this one), rather than being served.
async fn answer(zerod: Zerod, send: mpsc::Sender<Vec<u8>>, mut frames: mpsc::Receiver<Vec<u8>>, door: Door) {
    let (direct, here, paired_only) = (door != Door::Relay, door == Door::Here, door == Door::Tailnet);
    let tunnel = &zerod.integrations.tunnel;
    // The direct path's handshakes under way, tunnel's and mesh's alike: past SHAKING_DIRECT a new one is closed (each
    // address has PER_ADDRESS at most). The relay's are counted by its conns' side (`host`), which closes the oldest.
    // The tailnet's are counted apart (SHAKING_TAILNET).
    let (shaking, cap) = match door {
        Door::Tailnet => (&tunnel.shaking_tailnet, SHAKING_TAILNET),
        _ => (&tunnel.shaking_direct, SHAKING_DIRECT),
    };
    if direct && shaking.fetch_add(1, Ordering::SeqCst) >= cap {
        shaking.fetch_sub(1, Ordering::SeqCst);
        return;
    }
    let shaken = || {
        if direct {
            shaking.fetch_sub(1, Ordering::SeqCst);
        }
    };
    let Some(opening) = first_frame(&mut frames).await else { return shaken() };
    // The tailnet's `/link` serves a paired extension's key alone: no member, machine or phone of the mesh there.
    let meshes = |o: &[u8]| {
        crate::mesh::link::marked(o)
            || crate::mesh::pair::marked(o)
            || crate::mesh::phone::admitting_phone(o)
            || crate::mesh::phone::linking_phone(o)
    };
    if paired_only && meshes(&opening) {
        return shaken();
    }
    // A member's link (its first frame marked, mesh/link.rs), this Mac's mesh node answering it.
    if let Some(node) = zerod.mesh.linking().filter(|_| crate::mesh::link::marked(&opening)) {
        let linked = crate::mesh::node::answering(&node, &opening, (send.clone(), frames)).await;
        shaken();
        if let Ok(link) = linked
            && (direct || send.send(vec![]).await.is_ok())
        {
            crate::mesh::node::run(node, link).await
        }
        return;
    }
    // A machine pairing with this one (mesh/pair.rs), while a code is on offer; otherwise closed, nothing said.
    if crate::mesh::pair::marked(&opening) {
        let Some(node) =
            zerod.mesh.linking().filter(|_| zerod.mesh.codes.lock().unwrap().offering(crate::now(), crate::mesh::pair::Purpose::Mac))
        else {
            return shaken();
        };
        // Past its handshake once the code is spent: the direct path's count let go (the relay's conns' side counts
        // the giver's second frame, its word that it took the code), its users' minutes to come.
        let once = std::sync::Once::new();
        crate::server::machines::give(&zerod, node, &opening, (send, frames), || once.call_once(shaken)).await;
        return once.call_once(shaken);
    }
    // A phone joining the network (mesh/phone.rs), while the mesh takes phones and a phone code is on offer.
    if crate::mesh::phone::admitting_phone(&opening) {
        let phones = |node: &std::sync::Arc<std::sync::Mutex<crate::mesh::node::Node>>| node.lock().unwrap().phones_on().is_ok();
        let offering = || zerod.mesh.codes.lock().unwrap().offering(crate::now(), crate::mesh::pair::Purpose::Phone);
        let Some(node) = zerod.mesh.linking().filter(|node| phones(node) && offering()) else { return shaken() };
        let spend = |code: &str| zerod.mesh.codes.lock().unwrap().take(code, crate::now(), crate::mesh::pair::Purpose::Phone);
        let admitted = crate::mesh::phone::admit(&node, &opening, (send, frames), spend, crate::now_ms() as u64).await;
        shaken();
        if admitted.is_ok() {
            let _ = zerod.notices.send("machines");
        }
        return;
    }
    // A phone of the network's (mesh/phone.rs), served as a paired phone is, at a phone's grant.
    if crate::mesh::phone::linking_phone(&opening) {
        let Some(node) = zerod.mesh.linking().filter(|node| node.lock().unwrap().phones_on().is_ok()) else { return shaken() };
        let answered = crate::mesh::phone::answer(&node, &opening, (send.clone(), frames)).await;
        shaken();
        let Ok((phone, transport, frames)) = answered else { return };
        if !direct && send.send(vec![]).await.is_err() {
            return;
        }
        let reader = Reader { frames, joiner: Joiner::default(), opening: transport.receive };
        let mut writer = Writer { send, sealing: transport.send };
        let network = crate::mesh::phone::network(&node.lock().unwrap());
        if !writer.say(network.to_string().as_bytes()).await {
            return;
        }
        let up = crate::mesh::node::Node::phone_up(&node, phone);
        let _ = zerod.notices.send("machines");
        serve(zerod.clone(), reader, writer, base64(&phone.noise), Kind::Phone, via(direct), here).await;
        drop(up);
        let _ = zerod.notices.send("machines");
        return;
    }
    // A browser joining by the Secret Key or a member's approval (join.rs): the standalone's only. Zero's own build ignores
    // message 1's payload, as before.
    if crate::own::isolated()
        && matches!(door, Door::Relay | Door::Here)
        && let Some(way) = crate::join::way(&opening)
    {
        let shook = match tunnel.key() {
            Some(key) => crate::join::shake(&zerod, key, way, &opening, &send, &mut frames).await,
            None => None,
        };
        shaken();
        let Some(joining) = shook else { return };
        if !direct && send.send(vec![]).await.is_err() {
            return;
        }
        let Some((transport, device, line)) = crate::join::admit(&zerod, joining, &mut frames).await else { return };
        let reader = Reader { frames, joiner: Joiner::default(), opening: transport.receive };
        let mut writer = Writer { send, sealing: transport.send };
        if writer.say(line.to_string().as_bytes()).await {
            serve(zerod, reader, writer, device, Kind::Browser, via(direct), here).await
        }
        return;
    }
    let Some(key) = tunnel.key() else { return shaken() };
    let shook = async {
        let mut handshake = Handshake::new(false, key);
        handshake.read(&opening).ok()?;
        send.send(handshake.write(&[]).ok()?).await.ok()?;
        let hello: Hello = serde_json::from_slice(&handshake.read(&first_frame(&mut frames).await?).ok()?).ok()?;
        Some((handshake.split().ok()?, hello, handshake.remote()?, handshake.hash()))
    }
    .await;
    shaken();
    let Some((transport, hello, remote, hash)) = shook else { return };
    // Past its handshake, for the relay's conns' side: an empty frame, never passed on.
    if !direct && send.send(vec![]).await.is_err() {
        return;
    }
    let reader = Reader { frames, joiner: Joiner::default(), opening: transport.receive };
    let mut writer = Writer { send, sealing: transport.send };
    let device = base64(&remote);
    let devices = &zerod.integrations.devices;
    let known = devices.list().into_iter().find(|d| d.key == device && d.level != Level::Never);
    // A known device's wrong code counts as a wrong try too: it's still served, but it can't guess on for ever.
    // Over the tailnet a code is neither taken nor spent: pairing stays on loopback and the relay.
    let (offer, asked) = match hello.code.as_deref().filter(|_| !paired_only) {
        Some(code) => {
            let mut codes = tunnel.codes.lock().unwrap();
            let offer = codes.take_for(code, crate::now());
            (offer, codes.take_asked(code).filter(|_| offer.is_some()))
        }
        None => (None, None),
    };
    // A `zero login` code's wait hears how its pairing goes.
    let login_code = hello.code.as_deref().filter(|_| offer.is_some());
    login_now(tunnel, login_code, LoginState::Pairing);
    // The standalone serves browsers, and Macs linked in its page (macs_pairing); no phone (remote.md).
    // Over the tailnet, Zero for Chrome alone.
    let allowed = |kind: Kind| (!crate::own::isolated() || kind != Kind::Phone) && (!paired_only || kind == Kind::Extension);
    // A link refused after its handshake: one line in zerod's log, by the name kept for it or the one it said.
    let refused = |why: &str| {
        let kept = devices.list().into_iter().find(|d| d.key == device).map(|d| d.name);
        tunnel.link_ended(kept.as_deref().unwrap_or(&hello.name), &device, via(direct), &format!("refused: {why}"))
    };
    let Some((level, meant)) = offer else {
        let kept = devices.list().into_iter().find(|d| d.key == device);
        match (&known, &kept) {
            (Some(known), _) if !allowed(known.kind) && paired_only => refused("only Zero for Chrome links over the tailnet"),
            (Some(known), _) if !allowed(known.kind) => refused("a phone, which this build doesn't serve"),
            (None, Some(_)) => refused("its level is Never"),
            (None, None) => refused("a key this machine doesn't know, and no pair code taken"),
            _ => {}
        }
        if let Some(known) = known.filter(|known| allowed(known.kind)) {
            crate::join::seen(&zerod, &device);
            serve(zerod, reader, writer, device, known.kind, via(direct), here).await
        } else if crate::own::isolated() && zerod.integrations.damaged().is_none() && !devices.list().iter().any(|d| d.key == device) {
            // A key the standalone doesn't know is told so, sealed, after its handshake: its page forgets its pairing on
            // this word alone, never on a bare close. A device kept but refused (Never, a phone) isn't told, and Zero
            // keeps the bare close its apps expect. Nor is any while the secrets couldn't be read: unknown then is unread.
            writer.say(br#"{"forgotten":true}"#).await;
        }
        return;
    };
    let _spent = Spent(tunnel, login_code);
    // Nothing is a Mac by saying so: a Mac pairs zerod to zerod (its relay id in its hello), saved only once both
    // users say Pair beside the check code. A browser is one by its code, made for a browser; anything else is a
    // phone. A code made for one kind pairs only that kind, and a device saying it's another is refused.
    let kind = match (hello.mac.is_some(), meant) {
        (true, _) => Kind::Mac,
        (false, Some(Kind::Browser)) => Kind::Browser,
        (false, Some(Kind::Extension)) => Kind::Extension,
        _ => Kind::Phone,
    };
    let says_mac = hello.kind == Some(Kind::Mac) && kind != Kind::Mac;
    let says_browser = (hello.kind == Some(Kind::Browser)) != (kind == Kind::Browser);
    let says_extension = (hello.kind == Some(Kind::Extension)) != (kind == Kind::Extension);
    if says_mac || says_browser || says_extension || meant.is_some_and(|meant| meant != kind) || !allowed(kind) {
        return refused("its hello's kind isn't its pair code's, or this build doesn't serve it");
    }
    if door == Door::Port && crate::own::isolated() && kind != Kind::Mac {
        return refused("a pair code on the direct path pairs a Mac alone in this build");
    }
    // A browser's name is its page's (its browser and system), an extension's what the user named it: plain text.
    let name = match kind {
        Kind::Browser => crate::devices::plain_name(&hello.name).unwrap_or_else(|| "Browser".into()),
        Kind::Extension => crate::devices::plain_name(&hello.name).unwrap_or_else(|| "Chrome".into()),
        _ => hello.name.clone(),
    };
    let saving = Device {
        key: device.clone(),
        name,
        kind,
        level,
        added_at: 0,
        relay: hello.relay.clone(),
        mac: hello.mac.clone(),
        push: None,
        addresses: hello.addresses.clone(),
        trusted: false,
        theirs: None,
        by_key: false,
        read_key: false,
        terminal: None,
        ssh: None,
        note: None,
    };
    // A Mac's zerod: saved only once both users say Pair. A phone pairs at once.
    if kind == Kind::Mac {
        let mut writer = writer;
        let me = json!({"pairing": {"name": mac_name(), "addresses": addresses(tunnel)}});
        if writer.say(me.to_string().as_bytes()).await {
            let (_, agreeing) = pending(&zerod, reader, writer, hello.name, check(hash), saving);
            let _ = agreeing.await;
        }
        return;
    }
    if let Some(task) = asked
        && !user_allows(&zerod, &saving.name, &task).await
    {
        return refused("the user didn't allow a task's zero login link");
    }
    let Ok(saved) = zerod.integrations.save_device(saving) else {
        return refused("it couldn't be saved");
    };
    login_now(tunnel, login_code, LoginState::Paired(saved.name.clone(), saved.key.clone()));
    let _ = zerod.notices.send("devices");
    // A device added by a pair link: said by its name, apart from the note of who made the link.
    let what = if kind == Kind::Extension { "Zero for Chrome" } else { "a device" };
    zerod.inbox.note_security("Your devices", format!("{} was added to this Mac as {what}, by a pair link.", saved.name));
    let login_code = login_code.map(String::from);
    serve(zerod.clone(), reader, writer, device, kind, via(direct), here).await;
    login_now(&zerod.integrations.tunnel, login_code.as_deref(), LoginState::Left(saved.name, saved.key));
}

/// Where a device's link came in, for `answer`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Door {
    /// Through the relay.
    Relay,
    /// The direct path's port, from anyone on the LAN or the tailnet: there the standalone takes no join and pairs Macs
    /// alone (a page can't open a TCP connection to it).
    Port,
    /// Zero for Chrome's `/link` on this machine's loopback: its links go to the local page.
    Here,
    /// Zero for Chrome's `/link` through Tailscale Serve, from another machine: a paired extension's key alone, served as a
    /// relay link is (remote). No pairing, join or mesh there: the tailnet may hold others' shared devices.
    Tailnet,
}

/// Zero for Chrome's link build (web.rs's `/link`), on this machine (`Here`) or over the tailnet (`Tailnet`).
pub async fn answer_link(zerod: Zerod, send: mpsc::Sender<Vec<u8>>, frames: mpsc::Receiver<Vec<u8>>, door: Door) {
    answer(zerod, send, frames, door).await
}

fn via(direct: bool) -> &'static str {
    if direct { "direct" } else { "relay" }
}

/// A device's link served as the socket's connections are, bound to it: its lines to zerod, zerod's to it, and the ops
/// only the app answers (DeviceOps) taken out on the way.
async fn serve(zerod: Zerod, mut reader: Reader, mut writer: Writer, key: String, kind: Kind, via: &'static str, here: bool) {
    let _live = crate::device_state::up(&zerod, &key, via);
    let (started, mut heard) = (tokio::time::Instant::now(), 0usize);
    // Each op's count, for the end's line: a page asking one in a loop shows by name. At most 64 names (a device's).
    let mut asked = std::collections::HashMap::<String, usize>::new();
    let said = std::sync::Arc::new(AtomicUsize::new(0));
    let name = zerod.integrations.devices.list().into_iter().find(|d| d.key == key).map(|d| d.name).unwrap_or_default();
    zerod.integrations.tunnel.link_up(&name, &key, via);
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let connection = tokio::spawn(crate::server::serve_device(zerod.clone(), theirs, key.clone(), here));
    let (read, mut write) = tokio::io::split(ours);
    let (lines, mut to_device) = mpsc::channel::<Vec<u8>>(QUEUE);
    zerod.integrations.tunnel.told.lock().unwrap().push(lines.clone());
    let saying = said.clone();
    let mut sealing = tokio::spawn(async move {
        while let Some(line) = to_device.recv().await {
            writer.send(&line).await?;
            saying.fetch_add(1, Ordering::Relaxed);
        }
        Err::<(), _>("zerod let it go")
    });
    let from_zerod = lines.clone();
    let mut answers = tokio::spawn(async move {
        let mut read = BufReader::new(read).lines();
        while let Ok(Some(line)) = read.next_line().await {
            if from_zerod.send(line.into_bytes()).await.is_err() {
                break;
            }
        }
    });
    // Why the link ended, for zerod's log: zerod's connection for it ending is its session's end.
    let session = || match zerod.integrations.devices.level(&key) {
        None => "the device was removed".to_string(),
        Some(_) => "zerod's connection for it ended".to_string(),
    };
    let why = loop {
        let line = tokio::select! {
            line = reader.next() => match line { Ok(line) => line, Err(why) => break why },
            _ = &mut answers => break session(),
            sealed = &mut sealing => break sealed.ok().and_then(Result::err).unwrap_or("its writer stopped").to_string(),
        };
        heard += 1;
        let op = serde_json::from_slice::<Value>(&line).ok().and_then(|r| r["op"].as_str().map(String::from));
        if let Some(op) = op.filter(|op| asked.len() < 64 || asked.contains_key(op)) {
            *asked.entry(op).or_default() += 1;
        }
        if kind == Kind::Phone {
            zerod.integrations.tunnel.heard.store(crate::now_ms(), Ordering::SeqCst)
        }
        crate::device_state::heard(&zerod, &key);
        match screen(&line, kind) {
            Screened::Zerod => {}
            Screened::Refused(answer) => {
                if lines.send(answer.to_string().into_bytes()).await.is_err() {
                    break session();
                }
                continue;
            }
            Screened::App(request, needs) => {
                let (zerod, key, lines) = (zerod.clone(), key.clone(), lines.clone());
                tokio::spawn(async move {
                    let _ = lines.send(device_op(&zerod, &key, kind, needs, request).await.to_string().into_bytes()).await;
                });
                continue;
            }
            Screened::Unpaired => {
                // The other Mac removed this one: forgotten here too (its connection closes with it), so either can
                // pair again from either side.
                if zerod.integrations.remove_device(&key).is_ok() {
                    let _ = zerod.notices.send("devices");
                }
                continue;
            }
        }
        let mut line = line;
        line.push(b'\n');
        tokio::select! {
            written = write.write_all(&line) => if written.is_err() { break session() },
            _ = &mut answers => break session(),
            sealed = &mut sealing => break sealed.ok().and_then(Result::err).unwrap_or("its writer stopped").to_string(),
        }
    };
    connection.abort();
    sealing.abort();
    answers.abort();
    let what = format!(
        "ended after {:.1?}, heard {heard}, said {} ({}): {why}",
        started.elapsed(),
        said.load(Ordering::Relaxed),
        most_asked(&asked)
    );
    zerod.integrations.tunnel.link_ended(&name, &key, via, &what);
    zerod.integrations.tunnel.told.lock().unwrap().retain(|told| !told.same_channel(&lines));
}

/// What needs the Mac in front of you, whatever a device's level: setting up Chrome, a provider's own terminal, an
/// MCP server's command (Tunnel.macOnly).
const MAC_ONLY: &[&str] =
    &["browserAttach", "browserAnswer", "browserSetup", "openTerminal", "closeTerminal", "saveMcpServer", "deleteMcpServer"];

enum Screened {
    Zerod,
    Refused(Value),
    /// One of DEVICE_OPS, and the level it needs.
    App(Value, Level),
    /// A paired Mac saying it removed this one.
    Unpaired,
}

/// Where a device's line goes. A Mac reads zerod's own list of MCP servers (their values hidden there), as its app
/// does; a phone the app's short one.
fn screen(line: &[u8], kind: Kind) -> Screened {
    // The connection reads lines: a second one in a message would reach it unscreened. JSON's own never has one.
    if line.contains(&b'\n') {
        return Screened::Refused(json!({"id": null, "ok": false, "error": "One request per message"}));
    }
    let Ok(request) = serde_json::from_slice::<Value>(line) else { return Screened::Zerod };
    let Some(op) = request["op"].as_str() else { return Screened::Zerod };
    if op == "unpaired" && kind == Kind::Mac {
        return Screened::Unpaired;
    }
    // An extension's ops are zerod's, under its grant (devices::EXTENSION): attaching and answering are what it's for.
    if kind == Kind::Extension {
        return Screened::Zerod;
    }
    // Not for the standalone's page: there a browser at Work does through the relay what it does on the machine (the
    // user, 2026-12-04), and its grants say what that is.
    // Bringing a task back from its terminal there is the user's from any machine of theirs: it ends the CLI there.
    let from_anywhere = kind == Kind::Mac && op == "closeTerminal";
    if MAC_ONLY.contains(&op) && !(kind == Kind::Browser && crate::own::isolated()) && !from_anywhere {
        return Screened::Refused(json!({"id": request["id"], "ok": false, "error": format!("Only on the Mac: {op}")}));
    }
    // A browser's are the loopback bridge's (web.rs), answered here; the rest are zerod's, under its grants.
    if kind == Kind::Browser {
        return match crate::web::DEVICE_OPS.iter().find(|(o, _)| *o == op) {
            Some((_, needs)) => Screened::App(request.clone(), *needs),
            None => Screened::Zerod,
        };
    }
    match DEVICE_OPS.iter().find(|(o, _)| *o == op) {
        Some((_, needs)) if op != "mcpServers" || kind == Kind::Phone => Screened::App(request.clone(), *needs),
        _ => Screened::Zerod,
    }
}

async fn device_op(zerod: &Zerod, key: &str, kind: Kind, needs: Level, request: Value) -> Value {
    let (id, op) = (request["id"].clone(), request["op"].as_str().unwrap_or("").to_string());
    let tunnel = &zerod.integrations.tunnel;
    // Forwarded by another Mac: at no more than the level of whoever asked there.
    let cap: Option<Level> = serde_json::from_value(request["cap"].clone()).ok();
    let linked = zerod.integrations.devices.level(key);
    // A phone's own grant: what it makes beyond Work needs Work of it.
    let needs = if kind == Kind::Phone && crate::devices::PHONE.contains(&op.as_str()) { needs.min(Level::Work) } else { needs };
    let answer = match linked.map(|level| cap.map_or(level, |cap| cap.min(level))) {
        Some(level) if level >= needs && op == "pushToken" => push_token(zerod, key, &request),
        // Its push goes from the other phones here; the Mac's own notification, the app's, there too.
        Some(level) if level >= needs && op == "looked" => {
            crate::alerts::looked(zerod, request["session"].as_str().unwrap_or("")).await;
            let event = json!({"event": "deviceOp", "request": request, "device": key, "kind": kind, "level": level});
            let zerod = zerod.clone();
            tokio::spawn(async move { zerod.integrations.tunnel.ask_app(event).await });
            Ok(Value::Null)
        }
        // A phone's or a browser's for a file on another machine (`device`): asked there, at its level. Never a Mac's
        // link: nothing goes on from it.
        Some(level)
            if level >= needs
                && kind != Kind::Mac
                && let Some(device) = crate::federation::target(zerod, &request) =>
        {
            // That an agent asked is zerod's word alone: a phone's line never says it.
            let mut request = request.clone();
            crate::federation::mark_agent(&mut request, false);
            crate::federation::forward(zerod, &device, request, level).await
        }
        Some(level)
            if level >= needs
                && let Some(answer) = crate::device_ops::answer(zerod, key, &op, &request).await =>
        {
            answer
        }
        // The app while it's open, else what it last said (appState, or its answers kept).
        Some(level) if level >= needs => {
            let event = json!({"event": "deviceOp", "request": request, "device": key, "kind": kind, "level": level});
            match tunnel.ask_app(event).await {
                Ok(result) => {
                    crate::device_ops::remember(zerod, &op, &request, &result);
                    Ok(result)
                }
                Err(error) if !error.is_empty() => Err(error),
                Err(_) => crate::device_ops::kept(zerod, &op, &request).ok_or(format!("Zero isn't open on the Mac, and {op} needs it")),
            }
        }
        _ => Err(format!("Your device's level doesn't allow {op}")),
    };
    match answer {
        Ok(result) => json!({"id": id, "ok": true, "result": result}),
        Err(error) => json!({"id": id, "ok": false, "error": error}),
    }
}

/// Where Apple's push reaches a phone or the iPhone app's page, and the key its words are sealed for (`note`, the
/// page's), kept with it (the relay is told by the socket, which hears the devices change).
pub(crate) fn push_token(zerod: &Zerod, key: &str, request: &Value) -> Result<Value, String> {
    let device = zerod.integrations.devices.list().into_iter().find(|d| d.key == key).ok_or("No such device")?;
    let browser = device.kind == Kind::Browser;
    let (token, note) = keep_push(zerod, device, request)?;
    // The page links to one Mac at a time, and each Mac pushes its own tasks: the Macs linked now keep its token too.
    // ponytail: a Mac offline now gets it the next time the page tells one (each time it connects).
    if browser {
        let said = json!({"id": "pushToken", "op": "peerPushToken", "args": {"device": key, "token": token, "note": note}});
        crate::federation::tell_linked(zerod, said.to_string().as_bytes());
    }
    Ok(Value::Null)
}

/// `said`'s token and note key kept with `device`: what it kept.
fn keep_push(zerod: &Zerod, mut device: Device, said: &Value) -> Result<(String, Option<String>), String> {
    let token = said["token"].as_str().filter(|t| !t.is_empty()).ok_or("Which token?")?.to_string();
    let note = match said.get("note").filter(|n| !n.is_null()) {
        None => None,
        Some(note) => Some(note.as_str().filter(|n| note_key(n).is_some()).ok_or("A note key is 32 bytes in base64")?.to_string()),
    };
    if device.push.as_ref() != Some(&token) || device.note != note {
        device.push = Some(token.clone());
        device.note = note.clone();
        zerod.integrations.save_device(device)?;
    }
    Ok((token, note))
}

/// Two Macs pairing, waiting on both users: this one's says Pair or Cancel (pairConfirm), the other's comes down the
/// link as {"pair": "yes" | "no"}. Both yes, each saves the other. Either no, or five minutes, and neither does.
fn pending(
    zerod: &Zerod, mut reader: Reader, mut writer: Writer, name: String, check: String, device: Device,
) -> (String, tokio::task::JoinHandle<()>) {
    let id = crate::noise::random::<6>().iter().map(|b| format!("{b:02x}")).collect::<String>();
    let (decide, mut decided) = oneshot::channel();
    // Read before the lock: what it shares is never read under the pairings' lock.
    let shares = zerod.daemon.signins.shares();
    zerod.integrations.tunnel.pairings.lock().unwrap().insert(id.clone(), Pairing { name, check, shares, decide: Some(decide) });
    let (zerod, pairing) = (zerod.clone(), id.clone());
    let agreeing = tokio::spawn(async move {
        let mut mine: Option<oneshot::Sender<Result<Device, String>>> = None;
        let mut theirs = None;
        let deadline = tokio::time::sleep(Duration::from_secs(CODE_LIFE as u64));
        tokio::pin!(deadline);
        let agreed = loop {
            tokio::select! {
                said = &mut decided, if mine.is_none() => {
                    let Ok((ok, reply)) = said else { break false };
                    writer.say(json!({"pair": if ok { "yes" } else { "no" }}).to_string().as_bytes()).await;
                    if !ok {
                        let _ = reply.send(Err("Cancelled: neither Mac keeps the other".into()));
                        break false;
                    }
                    mine = Some(reply)
                }
                line = reader.line(), if theirs.is_none() => {
                    let yes = line.and_then(|l| serde_json::from_slice::<Value>(&l).ok()).is_some_and(|said| said["pair"] == "yes");
                    if !yes {
                        break false;
                    }
                    theirs = Some(true)
                }
                _ = &mut deadline => break false,
            }
            if mine.is_some() && theirs.is_some() {
                break true;
            }
        };
        zerod.integrations.tunnel.pairings.lock().unwrap().remove(&pairing);
        if let Some(reply) = mine {
            let saved = match agreed {
                true => zerod.integrations.save_device(device),
                false => Err("The other Mac didn't pair: neither keeps the other".into()),
            };
            if saved.is_ok() {
                let _ = zerod.notices.send("devices");
            }
            let _ = reply.send(saved);
        }
    });
    (id, agreeing)
}

/// A link to a Mac as one of its devices: straight to one of its addresses, else through its relay, the handshake
/// checked against its key. How it went (direct, relay) with it.
async fn dial(
    tunnel: &Tunnel, keys: &Keys, relay: &str, mac: &str, theirs: [u8; 32], addresses: &[String], hello: &Hello,
) -> Result<(Reader, Writer, [u8; 32], &'static str), String> {
    let key = keys.key().ok_or("This Mac's tunnel has no key")?;
    let mut tried = String::from("No way through");
    // The standalone dials only a relay allowed_relay allows (remote.md).
    if crate::own::isolated() {
        allowed_relay(relay)?;
    }
    let addresses = addresses.iter().filter_map(|a| a.parse::<SocketAddr>().ok()).filter(|a| tunnel.dials(*a));
    for address in addresses.map(Some).chain([None]) {
        let frames = match address {
            Some(address) => match tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(address)).await {
                Ok(Ok(stream)) => framed(stream),
                _ => continue,
            },
            None => match relay_frames(relay, mac).await {
                Ok(frames) => frames,
                Err(error) => return Err(error),
            },
        };
        let via = if address.is_some() { "direct" } else { "relay" };
        match shake(key.clone(), frames, theirs, hello).await {
            Ok((reader, writer, hash)) => return Ok((reader, writer, hash, via)),
            Err(error) => tried = error,
        }
    }
    Err(tried)
}

async fn shake(key: Key, (send, mut frames): Frames, theirs: [u8; 32], hello: &Hello) -> Result<(Reader, Writer, [u8; 32]), String> {
    let mut handshake = Handshake::new(true, key);
    send.send(handshake.write(&[])?).await.map_err(|_| "Closed")?;
    handshake.read(&first_frame(&mut frames).await.ok_or("The other Mac didn't answer")?)?;
    if handshake.remote() != Some(theirs) {
        return Err("That isn't the Mac in the code".into());
    }
    let hello = serde_json::to_vec(hello).map_err(|e| e.to_string())?;
    send.send(handshake.write(&hello)?).await.map_err(|_| "Closed")?;
    let transport = handshake.split()?;
    Ok((
        Reader { frames, joiner: Joiner::default(), opening: transport.receive },
        Writer { send, sealing: transport.send },
        handshake.hash(),
    ))
}

/// A link to each paired Mac's zerod, as its device, kept up while it's paired: what federation will carry. For now
/// it says the Macs reach each other, and how.
async fn peers(zerod: Zerod) {
    let mut changed = zerod.integrations.devices.subscribe();
    let mut kept: HashMap<String, tokio::task::JoinHandle<()>> = HashMap::new();
    loop {
        let macs: Vec<Device> = zerod
            .integrations
            .devices
            .list()
            .into_iter()
            .filter(|d| d.kind == Kind::Mac && d.mac.is_some() && d.level != Level::Never)
            .collect();
        kept.retain(|key, task| {
            let paired = macs.iter().any(|d| &d.key == key);
            if !paired {
                task.abort();
                zerod.integrations.tunnel.links.lock().unwrap().remove(key);
                crate::federation::forget(&zerod, key);
            }
            paired
        });
        for mac in macs {
            if !kept.contains_key(&mac.key) {
                kept.insert(mac.key.clone(), tokio::spawn(keep_link(zerod.clone(), mac)));
            }
        }
        if changed.changed().await.is_err() {
            return;
        }
    }
}

async fn keep_link(zerod: Zerod, mac: Device) {
    let tunnel = &zerod.integrations.tunnel;
    let Some(theirs) = unbase64(&mac.key).and_then(|k| <[u8; 32]>::try_from(k).ok()) else { return };
    let (mut wait, mut redial_from) = (5, tokio::time::Instant::now());
    loop {
        // Read again each time: its addresses and relay as they are now, not as they were when it paired.
        let Some(mac) = zerod.integrations.devices.list().into_iter().find(|d| d.key == mac.key) else { return };
        if let Some(keys) = tunnel.keys() {
            let hello = Hello { name: mac_name(), kind: Some(Kind::Mac), ..Hello::default() };
            let relay = mac.relay.clone().unwrap_or_else(|| keys.relay.clone());
            if let Ok((reader, writer, _, via)) =
                dial(tunnel, &keys, &relay, mac.mac.as_deref().unwrap_or(""), theirs, &mac.addresses, &hello).await
                && run_link(&zerod, &mac.key, via, (&mac.addresses, redial_from), reader, writer).await
            {
                wait = 5;
                // Ended for addresses it said since (peerHello) that weren't tried: dialled again at once, straight,
                // and not again for that reason before REDIAL.
                if via == "relay" && straighter(&zerod, &mac.key, &mac.addresses) {
                    redial_from = tokio::time::Instant::now() + REDIAL;
                    continue;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(60);
    }
}

/// A link out to a paired Mac. This Mac's view of it is said every half minute and at once when it changes
/// (peerHello): the other then knows whether trust is in effect, and a link gone dead (the other Mac slept) is
/// noticed once it's quiet a minute. Linked once it answers (a Mac that removed this one closes the link after the
/// handshake); from then on its sessions, board and asks are mirrored here (federation.rs). Whether it was linked.
/// A link through the relay ends once the Mac says addresses that weren't `tried` and could be dialled straight, so
/// it's dialled again that way: once for each set it says, never over and over when its port stays closed, and from
/// `redial_from` on (a Mac saying a new set every half minute doesn't keep this one redialling).
async fn run_link(
    zerod: &Zerod, key: &str, via: &'static str, (tried, redial_from): (&[String], tokio::time::Instant), mut reader: Reader,
    mut writer: Writer,
) -> bool {
    let redial = || via == "relay" && tokio::time::Instant::now() >= redial_from && straighter(zerod, key, tried);
    let tunnel = &zerod.integrations.tunnel;
    let (lines, mut to_mac) = mpsc::channel::<Vec<u8>>(QUEUE);
    let mut sealing = tokio::spawn(async move {
        while let Some(line) = to_mac.recv().await {
            if !writer.say(&line).await {
                break;
            }
        }
    });
    let mut changed = zerod.integrations.devices.subscribe();
    let mut notices = zerod.notices.subscribe();
    let mut wanted = zerod.daemon.signins.wanted();
    let mut tokens = zerod.integrations.tokens_changed.subscribe();
    let mut state = zerod.daemon.shared.subscribe();
    // The shared state's seq this link gave the other up to: none before it's up.
    let mut gave = None;
    // The MCP sign-ins this link gave the other last (mcp_once).
    let mut mcp_gave = None;
    let mut tick = tokio::time::interval(Duration::from_secs(30));
    let mut quiet = Box::pin(tokio::time::sleep(Duration::from_secs(60)));
    let mut live = None;
    // The other's sign-ins, its answers to this link's `peerSignIns`, taken one after another (`signins_taker`).
    let mut taking = None;
    loop {
        tokio::select! {
            _ = tick.tick() => {
                // A set said while REDIAL held it back, acted on once it's over.
                if redial() {
                    break;
                }
                crate::federation::tick(zerod, key);
                if live.is_some() {
                    share_signins(zerod, key, &lines, &mut mcp_gave);
                    share_state(zerod, key, &lines, &mut gave);
                }
            }
            // This Mac's sign-ins changed: the other's copies follow at once.
            notice = notices.recv() => if matches!(notice, Ok("signins")) && live.is_some() { share_signins(zerod, key, &lines, &mut mcp_gave) },
            // A copy's token ran out here: the other's answer brings its holder's new one.
            _ = wanted.changed() => if live.is_some() { share_signins(zerod, key, &lines, &mut mcp_gave) },
            // A connection's token or a switch changed here (integrations.rs): the other's follows at once, after the
            // state, so the connection a token is for is there first.
            _ = tokens.changed() => if live.is_some() {
                share_state(zerod, key, &lines, &mut gave);
                share_signins(zerod, key, &lines, &mut mcp_gave)
            },
            // The shared state changed, here or taken from another machine: what changed given on, so it reaches every machine.
            _ = state.changed() => if live.is_some() { share_state(zerod, key, &lines, &mut gave) },
            changed = changed.changed() => {
                if changed.is_err() || redial() {
                    break;
                }
                // A browser or phone paired or removed here: the other knows at once.
                if live.is_some() {
                    share_signins(zerod, key, &lines, &mut mcp_gave)
                }
            },
            _ = &mut quiet => break,
            _ = &mut sealing => break,
            // The one reader: answers and events alike, never waiting on a client here (federation.rs broadcasts).
            line = reader.line() => {
                let Some(line) = line else { break };
                quiet.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(60));
                crate::device_state::heard(zerod, key);
                let said = serde_json::from_slice::<Value>(&line).ok();
                crate::federation::counted(zerod, key, line.len(), via, said.as_ref());
                let Some(said) = said else { continue };
                if said["id"] == "link" {
                    if live.is_none() {
                        let name = zerod.integrations.devices.list().into_iter().find(|d| d.key == key).map(|d| d.name).unwrap_or_default();
                        tunnel.link_up(&name, key, via);
                        tunnel.links.lock().unwrap().insert(key.to_string(), via);
                        live = Some(crate::device_state::up(zerod, key, via));
                        // An older zerod refuses peerHello and ignores `cap`: none of its tasks steered from here.
                        let honours = said["result"]["honours"].as_array().is_some_and(|h| h.iter().any(|h| h == "cap"));
                        match said["ok"] == true && honours {
                            true => crate::federation::linked(zerod, key, lines.clone()),
                            false => crate::federation::older(zerod, key),
                        }
                        // The state first: the connections a token is for are there by the time it comes.
                        crate::shared::ready(zerod);
                        share_state(zerod, key, &lines, &mut gave);
                        share_signins(zerod, key, &lines, &mut mcp_gave);
                    }
                } else if said["id"] == "state" {
                    // Its shared state, all of it once and then what changes, taken where it wins: told the other
                    // links, never back over this one (Shared::batches). An older zerod refuses the op.
                    if said["ok"] == true {
                        crate::shared::take(zerod, &said["result"], key);
                    }
                } else if said["id"] == "signins" {
                    // Its sign-ins, values and all: never logged. An older zerod refuses the op; nothing is taken. Off
                    // this reader, in order (`taking`): keeping one may wait on the Keychain.
                    if said["ok"] == true {
                        let _ = taking.get_or_insert_with(|| signins_taker(zerod, key)).send(said["result"].clone());
                    }
                } else if said["id"] != "mirror" && said["id"] != "pushToken" {
                    crate::federation::heard(zerod, key, said);
                }
                continue;
            }
        }
        let Some(ours) = zerod.integrations.devices.list().into_iter().find(|d| d.key == key) else { break };
        // Where the direct path is reached now, read off the async threads: the other Mac dials it next time.
        let integrations = zerod.integrations.clone();
        let addresses = tokio::task::spawn_blocking(move || addresses(&integrations.tunnel)).await.unwrap_or_default();
        let args = json!({"level": ours.level, "trusted": ours.trusted, "addresses": addresses});
        let said = json!({"id": "link", "op": "peerHello", "args": args});
        if lines.send(said.to_string().into_bytes()).await.is_err() {
            break;
        }
    }
    tunnel.links.lock().unwrap().remove(key);
    if live.is_some() {
        crate::federation::unlinked(zerod, key);
    }
    sealing.abort();
    live.is_some()
}

/// How this Mac reaches the linked Mac `key` now: "direct" or "relay"; none while it isn't linked.
pub(crate) fn link_via(zerod: &Zerod, key: &str) -> Option<&'static str> {
    zerod.integrations.tunnel.links.lock().unwrap().get(key).copied()
}

/// This Mac's sign-ins given to the Mac at the other end of `lines` (`peerSignIns`), which answers with its own: each
/// keeps the other's keys and tokens (signins.rs `take_shared`). Sealed in the link's Noise end to end. A line the
/// link has no room for now goes at the next tick.
/// A linked Mac's tokens taken here (integrations.rs `take_tokens`). A copy of Zero's sign-in to an MCP server reaches
/// the tasks running here, and their Claude Code's mark that the server needs a sign-in goes (given it before the copy
/// came, or after the last one ran out), as on the holder after its refresh (server.rs `mcp_sign_ins`).
fn take_tokens(zerod: &Zerod, given: &Value) {
    let taken = zerod.integrations.take_tokens(given);
    let servers: Vec<&str> = taken.iter().filter_map(|key| key.strip_prefix(crate::integrations::MCP)).collect();
    for server in &servers {
        zerod.daemon.mcp_changed(server);
        zerod.daemon.mcp_auth.arrived(server, "Signed in on a linked machine", true)
    }
    if !servers.is_empty() {
        zerod.daemon.push_mcp_everywhere()
    }
}

/// The MCP servers a linked Mac's Claude Code is signed in to (signins.rs `take_mcp`): a sign-in asked for here stops,
/// and its copy reaches the tasks here as they start.
fn take_claude_mcp(zerod: &Zerod, given: &Value) {
    for name in given.as_object().into_iter().flat_map(|g| g.keys()) {
        let server = name.split('|').next().unwrap_or_default();
        // Zero's own server: tasks get Zero's sign-in in place of the CLI's, so this copy is none of theirs.
        if zerod.daemon.mcp_auth.zero_owns(server) {
            continue;
        }
        zerod.daemon.mcp_auth.arrived(server, "Signed in on a linked machine: tasks have it as they next start", false)
    }
}

/// A linked Mac's sign-ins, its keys and tokens, its browsers and phones and its account, taken here (`peerSignIns`
/// either way). Keeping a value may wait on macOS's security tool: never on an async thread nor a link's loop.
fn take_signins(zerod: &Zerod, key: &str, given: &Value) {
    if zerod.daemon.signins.take_shared(key, given) {
        let _ = zerod.notices.send("signins");
    }
    take_claude_mcp(zerod, &given["mcp"]);
    take_tokens(zerod, &given["integrations"]);
    take_devices(zerod, &given["devices"]);
    take_account(zerod, key, &given["account"]);
}

/// The other Mac's sign-ins as its answers bring them, taken in order on a thread of their own (`take_signins`): a
/// Keychain prompt no one answers holds up only the sign-ins after it, never the link's answers and events.
fn signins_taker(zerod: &Zerod, key: &str) -> mpsc::UnboundedSender<Value> {
    let (taker, mut given) = mpsc::unbounded_channel::<Value>();
    let (zerod, key) = (zerod.clone(), key.to_string());
    tokio::spawn(async move {
        while let Some(signins) = given.recv().await {
            let (zerod, key) = (zerod.clone(), key.clone());
            let _ = tokio::task::spawn_blocking(move || take_signins(&zerod, &key, &signins)).await;
        }
    });
    taker
}

fn share_signins(zerod: &Zerod, key: &str, lines: &mpsc::Sender<Vec<u8>>, mcp_gave: &mut Option<Value>) {
    // Copies from a Mac no longer linked go, so the same Mac linked again under a new key gives them again.
    let linked: Vec<String> = zerod.integrations.devices.list().into_iter().filter(|d| d.kind == Kind::Mac).map(|d| d.key).collect();
    zerod.daemon.signins.drop_copies_not_of(&linked);
    keychain_note(zerod);
    let mut given = signins_and_tokens(zerod);
    mcp_once(&mut given, mcp_gave);
    let said = json!({"id": "signins", "op": "peerSignIns", "args": given});
    if lines.try_send(said.to_string().into_bytes()).is_ok() { gave_signins(zerod, key) } else { *mcp_gave = None }
}

/// `given`'s MCP servers' sign-ins (signins.rs `mcp_to_give`) left out where this link gave them already, unchanged:
/// they'd cross it every half minute, and a link through the relay pays for each byte. The other keeps what it had.
pub(crate) fn mcp_once(given: &mut Value, gave: &mut Option<Value>) {
    let Some(mcp) = given.as_object_mut().and_then(|given| given.remove("mcp")) else { return };
    if gave.as_ref() != Some(&mcp) {
        given["mcp"] = mcp.clone();
        *gave = Some(mcp);
    }
}

/// This machine's shared state given to the machine `key` at the other end of `lines` (`peerState`): all of it the
/// first time (`gave` none), when the other gives its own back the same way (connection.rs), then what changed since.
/// What the link has no room for now goes again with the next change or tick.
fn share_state(zerod: &Zerod, key: &str, lines: &mpsc::Sender<Vec<u8>>, gave: &mut Option<u64>) {
    let Some((parts, now)) = state_parts(zerod, key, gave.unwrap_or(0)) else { return };
    let full = gave.is_none();
    if full && parts.is_empty() {
        let said = json!({"id": "state", "op": "peerState", "args": {"full": true, "entries": {}}});
        if lines.try_send(said.to_string().into_bytes()).is_err() {
            return;
        }
    }
    for (n, entries) in parts.into_iter().enumerate() {
        let said = json!({"id": "state", "op": "peerState", "args": {"full": full && n == 0, "entries": entries}});
        if lines.try_send(said.to_string().into_bytes()).is_err() {
            return;
        }
    }
    *gave = Some(now);
}

/// The shared state changed since `since` as the linked machine `key` is given it (Shared::batches): none for a
/// machine whose level is Never.
pub(crate) fn state_parts(zerod: &Zerod, key: &str, since: u64) -> Option<(Vec<Value>, u64)> {
    if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
        return None;
    }
    Some(zerod.daemon.shared.batches(since, key))
}

/// An agent's commit signed by the linked machine with the agents' key (shared.rs `git/signer`, `peerSign`): never
/// unsigned, so it fails when that machine can't be reached. `{signature}`.
pub(crate) async fn sign_over_link(zerod: &Zerod, args: &Value) -> Result<Value, String> {
    let signer = zerod.daemon.shared.get(crate::shared::SIGNER).ok_or("No linked machine has the agents' signing key")?;
    let (device, name) = (signer["device"].as_str().unwrap_or_default(), signer["name"].as_str().unwrap_or("the machine with it"));
    let data = args["data"].as_str().ok_or("Nothing to sign")?;
    crate::federation::ask_peer(zerod, device, "peerSign", json!({"data": data}), Duration::from_secs(15))
        .await
        .map_err(|why| format!("The agents' signing key is on {name}, which isn't reachable now ({why}): not signed, not committed"))
}

/// This machine's sign-ins and, beside them, its connections' tokens (integrations.rs `shared_tokens`), Linear's refreshed
/// ahead where it's held so the others' copy lasts.
fn signins_and_tokens(zerod: &Zerod) -> Value {
    let integrations = zerod.integrations.clone();
    tokio::spawn(async move { integrations.refresh_linear_ahead().await });
    let mut given = zerod.daemon.signins.shared();
    given["integrations"] = zerod.integrations.shared_tokens();
    let mut devices = zerod.integrations.shared_devices();
    // A browser that joined here and hasn't linked again yet stays here: one that never does is removed (join.rs sweep).
    let waiting = crate::join::waiting_keys(zerod);
    if let Some(have) = devices["have"].as_array_mut() {
        have.retain(|d| !waiting.iter().any(|key| d["key"] == key.as_str()));
    }
    given["devices"] = devices;
    given["account"] = crate::account::given(zerod.daemon.home());
    given
}

/// The account's Secret Key a linked Mac gave (account.rs `take`), kept here: never logged, only whether it failed.
fn take_account(zerod: &Zerod, key: &str, given: &Value) {
    let name = zerod.integrations.devices.list().into_iter().find(|d| d.key == key).map_or("A linked Mac".into(), |d| d.name);
    if let Err(why) = crate::account::take(zerod, &name, given) {
        eprintln!("zerod: a linked Mac's Secret Key not kept: {why}");
    }
}

/// The browsers and phones a linked Mac gave (integrations.rs `take_devices`), taken; a removal closes their links here.
fn take_devices(zerod: &Zerod, given: &Value) {
    match zerod.integrations.take_devices(given) {
        Ok(true) => {
            let _ = zerod.notices.send("devices");
        }
        Ok(false) => {}
        Err(why) => eprintln!("zerod: a linked Mac's browsers and phones not taken: {why}"),
    }
}

/// Before zerod first reads a Claude login from the Keychain to give it (signins.rs `claude_items`): that it does, and
/// what leaves this Mac.
fn keychain_note(zerod: &Zerod) {
    if zerod.daemon.signins.keychain_note_due() {
        let text = "Zero reads your Claude login with macOS's own security tool, as Claude Code does, and shares it with your \
                    linked machines. Every linked machine keeps it whole; only one at a time refreshes it.";
        zerod.inbox.note_security("Your devices", text.into());
    }
}

/// The first time this Mac gives its sign-ins to the Mac `key`: a note in its inbox naming it, so the user sees which
/// machines hold their keys.
fn gave_signins(zerod: &Zerod, key: &str) {
    let shares = zerod.daemon.signins.shares_for(Some(key));
    if shares.is_empty() || !zerod.daemon.signins.first_given(key) {
        return;
    }
    let name = zerod.integrations.devices.list().into_iter().find(|d| d.key == key).map_or("A linked Mac".into(), |d| d.name);
    let what = match shares.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => return,
    };
    let text = format!("{name} now has your {what}: linked Macs share them. Remove it in Devices to stop that.");
    zerod.inbox.note_security("Your devices", text);
}

/// A link out to the paired Mac `key` over `stream`, framed as the direct path is: what a test joins two zerods with.
pub async fn link_over<S: AsyncRead + AsyncWrite + Send + 'static>(zerod: Zerod, key: String, stream: S) {
    link_through(zerod, key, "direct", stream).await
}

/// The same, as if `via` the relay or direct (what a link through the relay costs is counted: federation.rs).
pub async fn link_through<S: AsyncRead + AsyncWrite + Send + 'static>(zerod: Zerod, key: String, via: &'static str, stream: S) {
    let Some(ours) = zerod.integrations.tunnel.keys().and_then(|keys| keys.key()) else { return };
    let Some(theirs) = unbase64(&key).and_then(|k| <[u8; 32]>::try_from(k).ok()) else { return };
    let hello = Hello { name: mac_name(), kind: Some(Kind::Mac), ..Hello::default() };
    if let Ok((reader, writer, _)) = shake(ours, framed(stream), theirs, &hello).await {
        run_link(&zerod, &key, via, (&[], tokio::time::Instant::now()), reader, writer).await;
    }
}

/// What another Mac's zerod asks (devices::PEER_OPS), on its link to this one, bound to its key.
pub async fn peer_op(zerod: &Zerod, key: &str, op: &str, args: &Value) -> Result<Value, String> {
    match op {
        // Its level for this Mac and its switch: kept with it, so trust in effect is known on both sides.
        "peerHello" => {
            let theirs: crate::devices::Peer = serde_json::from_value(args.clone()).map_err(|e| format!("Not a peerHello: {e}"))?;
            let known = zerod.integrations.devices.list().into_iter().find(|d| d.key == key).ok_or("No such device")?;
            // Where its direct path is reached, as it says now (an older zerod says none: what was kept stays).
            let addresses = args.get("addresses").map(said_addresses).unwrap_or_else(|| known.addresses.clone());
            if known.theirs != Some(theirs) || known.addresses != addresses {
                zerod.integrations.change_device(key, |device| {
                    device.theirs = Some(theirs);
                    device.addresses = addresses;
                    Ok(())
                })?;
                let _ = zerod.notices.send("devices");
            }
            // What this zerod honours of what the other one sends: a forwarded request's `cap`.
            Ok(json!({"honours": ["cap"]}))
        }
        // Its sign-ins that are values alone, taken here, and this Mac's given back (share_signins): a linked Mac's
        // alone, at a level above Never, never a phone's, a page's or an agent's (connection.rs PEER_OPS).
        "peerSignIns" => {
            if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
                return Err("No such device".into());
            }
            // On a thread of its own: keeping a value may wait on macOS's security tool (a Keychain prompt).
            let (zerod, key, args) = (zerod.clone(), key.to_string(), args.clone());
            tokio::task::spawn_blocking(move || {
                take_signins(&zerod, &key, &args);
                gave_signins(&zerod, &key);
                keychain_note(&zerod);
                signins_and_tokens(&zerod)
            })
            .await
            .map_err(|e| e.to_string())
        }
        // An agent's commit there signed with this machine's agents' key (git.rs `sign_here`): git's namespace alone, for
        // a linked machine at a level above Never, and only while agents here commit as Zero's (Settings `git`).
        "peerSign" => {
            if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
                return Err("No such device".into());
            }
            let home = zerod.daemon.home().to_path_buf();
            if !crate::server::Settings::load(&home).git.is_some_and(|git| git.enabled) {
                return Err(format!("Agents on {} don't sign commits now", mac_name()));
            }
            let data = args["data"].as_str().and_then(crate::images::unbase64).filter(|d| d.len() <= 16 << 20).ok_or("Nothing to sign")?;
            let signature = tokio::task::spawn_blocking(move || crate::git::sign_here(&home, &data)).await.map_err(|e| e.to_string())??;
            Ok(json!({"signature": signature}))
        }
        // Its shared state (shared.rs), taken where it wins: a linked machine's alone, at a level above Never, as
        // peerSignIns. The first (`full`) has this machine's given back, by the connection it came on (connection.rs).
        "peerState" => {
            if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
                return Err("No such device".into());
            }
            if args["full"] == true {
                crate::shared::ready(zerod);
            }
            crate::shared::take(zerod, &args["entries"], key);
            Ok(Value::Null)
        }
        // One of the user's agent files (agent_files.rs), for a linked machine at a level above Never, as peerState.
        "peerAgentFile" => {
            if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
                return Err("No such device".into());
            }
            crate::agent_files::give(zerod, args)
        }
        // A page's push token, told the linked Mac it's on (push_token): kept for the same page here. A page's alone.
        "peerPushToken" => {
            if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
                return Err("No such device".into());
            }
            let page = zerod.integrations.devices.list().into_iter().find(|d| d.key == args["device"] && d.kind == Kind::Browser);
            keep_push(zerod, page.ok_or("No such page")?, args).map(|_| Value::Null)
        }
        // A task moving here (moving.rs): from a Mac whose trust is in effect alone.
        "peerMoveBegin" => crate::moving::peer(zerod, key, op, args).await,
        "peerMovePart" => crate::moving::peer(zerod, key, op, args).await,
        "peerMoveFinish" => crate::moving::peer(zerod, key, op, args).await,
        // A task there acting toward one here (federation.rs): the agents' ops alone, checked here.
        "peerAgent" => crate::federation::agent_peer(zerod, key, args).await,
        "peerEnded" => crate::federation::ended_peer(zerod, key, args),
        "peerLeadMoved" => crate::federation::lead_moved_peer(zerod, key, args),
        "peerAnswer" => crate::federation::answer_peer(zerod, key, args).await,
        "peerWithdraw" => crate::federation::withdraw_peer(zerod, key, args),
        // A page on the linked Mac attaching this one to the account too: this Mac's statement, or what it keeps. Never
        // its Secret Key (that goes with the sign-ins, account.rs `given`).
        "peerAccount" => {
            if zerod.integrations.devices.level(key).is_none_or(|level| level == Level::Never) {
                return Err("No such device".into());
            }
            let op = args["op"].as_str().filter(|op| matches!(*op, "accountStatement" | "accountKept")).ok_or("Not an account op")?;
            let through = zerod.integrations.devices.list().into_iter().find(|d| d.key == key).map_or("a linked Mac".into(), |d| d.name);
            let by = format!("{} (through {through})", args["by"].as_str().unwrap_or("A browser"));
            crate::account::op(zerod, op, &args["asked"], key, &by).await
        }
        "peerBrowsers" => crate::server::browser_peer(zerod, key, op, args).await,
        "peerBrowser" => crate::server::browser_peer(zerod, key, op, args).await,
        "peerBrowserTold" => crate::server::browser_peer(zerod, key, op, args).await,
        // A stream to a server here (local_names.rs), for zero.test on that machine: a server by its name alone.
        "peerStream" => crate::local_names::peer_stream(zerod, key, args).await,
        other => Err(format!("Unknown peer op {other}")),
    }
}

/// This Mac removed `mac`: told, so it forgets this one too. Tried once: a Mac out of reach keeps this one listed,
/// its link refused, until its own user removes it.
pub(crate) async fn tell_unpaired(zerod: Zerod, mac: Device) {
    let Some(keys) = zerod.integrations.tunnel.keys() else { return };
    let Some(theirs) = unbase64(&mac.key).and_then(|k| <[u8; 32]>::try_from(k).ok()) else { return };
    let hello = Hello { name: mac_name(), kind: Some(Kind::Mac), ..Hello::default() };
    let relay = mac.relay.clone().unwrap_or_else(|| keys.relay.clone());
    let Ok((mut reader, mut writer, _, _)) =
        dial(&zerod.integrations.tunnel, &keys, &relay, mac.mac.as_deref().unwrap_or(""), theirs, &mac.addresses, &hello).await
    else {
        return;
    };
    // Until it has closed the link, having forgotten this Mac, so the frame isn't cut off on the way.
    if writer.say(br#"{"id":"unpaired","op":"unpaired"}"#).await {
        let _ = tokio::time::timeout(Duration::from_secs(10), async { while reader.line().await.is_some() {} }).await;
    }
}

/// A link's three ops asked most, with their counts, for its end's line.
pub fn most_asked(asked: &std::collections::HashMap<String, usize>) -> String {
    // Names a page sends as ops, nothing else: a device's other text never reaches the log.
    let op_like = |op: &str| (1..=40).contains(&op.len()) && op.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let mut ops: Vec<_> = asked.iter().filter(|(op, _)| op_like(op)).collect();
    ops.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    if ops.is_empty() {
        return "nothing asked".into();
    }
    let top: Vec<String> = ops.iter().take(3).map(|(op, n)| format!("{op} {n}")).collect();
    format!("most asked: {}", top.join(", "))
}

/// The line zerod's log gets when the relay link's state changes from `was` to `now`; none when it didn't.
pub fn link_change(was: &str, now: &str) -> Option<String> {
    (was != now).then(|| format!("the relay link: {now} (was {})", if was.is_empty() { "off" } else { was }))
}

/// The tunnel's ops, all Zero.app's own (APP_ONLY).
pub async fn op(zerod: &Zerod, op: &str, args: Value) -> Result<Value, String> {
    let tunnel = &zerod.integrations.tunnel;
    match op {
        // The app's tunnel, handed over once: its key, relay token and id, its relay, and its phones' push tokens.
        "adoptTunnel" => {
            let keys: Keys = serde_json::from_value(args.clone()).map_err(|e| format!("Not the tunnel's keys: {e}"))?;
            keys.key().ok_or("Not a key")?;
            let pushes = args["devices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|d| Some((d["key"].as_str()?.to_string(), d["push"].as_str()?.to_string())))
                .collect();
            let adopted = zerod.integrations.adopt_tunnel(keys, pushes)?;
            Ok(json!({"adopted": adopted}))
        }
        "tunnel" => Ok(tunnel.status()),
        "setRelay" => {
            zerod.integrations.set_relay(args["relay"].as_str().unwrap_or("").trim())?;
            Ok(tunnel.status())
        }
        "pairCode" => {
            let keys = tunnel.keys().ok_or("Zero's tunnel isn't set up on this Mac yet")?;
            let key = keys.key().ok_or("This Mac's tunnel has no key")?;
            let level = serde_json::from_value(args["level"].clone()).unwrap_or(Level::Work);
            if level == Level::Never {
                return Err("A device's level is watch, work or owner".into());
            }
            let kind = serde_json::from_value(args["kind"].clone()).ok();
            let code = tunnel.codes.lock().unwrap().offer_for(level, kind, crate::now());
            let invite = Invite { relay: keys.relay, mac: keys.mac, key: key.public(), code: code.clone() };
            // A phone's QR, while the mesh takes phones: this Mac's mesh key and a phone code too (phase8.md). An
            // older phone app reads the four items before them, and pairs the old way.
            let mut link = invite.link();
            // A member phone is at Work: a QR made for less pairs only the old way.
            let wanted = kind != Some(Kind::Mac) && level >= Level::Work;
            let mesh = zerod.mesh.linking().filter(|node| wanted && node.lock().unwrap().phones_on().is_ok());
            if let Some(node) = mesh {
                let mk = node.lock().unwrap().identity().noise;
                let mc = zerod.mesh.codes.lock().unwrap().offer(crate::mesh::pair::Purpose::Phone, crate::now());
                link = format!("{link}&mk={}&mc={}", escape(&base64(&mk)), escape(&mc));
            }
            Ok(json!({"link": link, "code": code, "until": crate::now() + CODE_LIFE}))
        }
        "pairWith" => pair_with(zerod, &args).await,
        "pairConfirm" => {
            let id = args["pairing"].as_str().unwrap_or("");
            let decide = tunnel.pairings.lock().unwrap().get_mut(id).and_then(|p| p.decide.take());
            let decide = decide.ok_or("That pairing has ended: it was cancelled, or took longer than five minutes")?;
            let (reply, replied) = oneshot::channel();
            decide.send((args["ok"] == true, reply)).map_err(|_| "That pairing has ended")?;
            Ok(json!(replied.await.map_err(|_| "That pairing has ended")??))
        }
        "push" => push(zerod, &args).await,
        "appState" => crate::device_ops::keep_app_state(zerod, args),
        "presence" => crate::alerts::presence(zerod, &args),
        "trustDevice" => {
            let trusted = args["trusted"] == true;
            let device = zerod.integrations.change_device(args["key"].as_str().unwrap_or(""), |device| {
                if device.kind == Kind::Phone {
                    return Err("A phone is never trusted with this Mac's setup: only a Mac at Owner is".into());
                }
                if trusted && device.mac.is_none() {
                    return Err(format!("{} joined before Macs paired zerod to zerod: pair it again to trust it", device.name));
                }
                if trusted && device.level != Level::Owner {
                    return Err(format!("Trusting {} needs it at Owner here: it's at {:?}", device.name, device.level));
                }
                device.trusted = trusted;
                Ok(())
            })?;
            let _ = zerod.notices.send("devices");
            Ok(json!(device))
        }
        "tellDevices" => {
            tunnel.tell(&args);
            Ok(Value::Null)
        }
        other => Err(format!("Unknown op {other}")),
    }
}

/// This Mac enters another's code: linked to it as a device saying where this one is reached, the check code both
/// show, and the pairing left for both users to say Pair (pairConfirm).
async fn pair_with(zerod: &Zerod, args: &Value) -> Result<Value, String> {
    let tunnel = &zerod.integrations.tunnel;
    let link = args["link"].as_str().unwrap_or("");
    if crate::server::machines::is_machine(link) {
        return Err("That's an Add machine link: take it in this Mac's Machines".into());
    }
    let invite = Invite::parse(link).ok_or("That isn't a link from another Mac: copy it from Add device… there")?;
    let level = serde_json::from_value(args["level"].clone()).unwrap_or(Level::Owner);
    if level == Level::Never {
        return Err("A device's level is watch, work or owner".into());
    }
    let keys = tunnel.keys().ok_or("Zero's tunnel isn't set up on this Mac yet")?;
    if keys.key().map(|k| k.public()) == Some(invite.key) {
        return Err("That's this Mac's own code".into());
    }
    let hello = Hello {
        name: mac_name(),
        code: Some(invite.code.clone()),
        kind: Some(Kind::Mac),
        relay: Some(keys.relay.clone()),
        mac: Some(keys.mac.clone()),
        addresses: addresses(tunnel),
    };
    let (mut reader, writer, hash, _) = dial(tunnel, &keys, &invite.relay, &invite.mac, invite.key, &[], &hello).await?;
    let refused = "The other Mac refused the code: it's wrong, used already or expired";
    let first = tokio::time::timeout(Duration::from_secs(10), reader.line()).await.ok().flatten().ok_or(refused)?;
    let said: Value = serde_json::from_slice(&first).map_err(|_| refused)?;
    let name = said["pairing"]["name"].as_str().ok_or(refused)?.to_string();
    let addresses = said["pairing"]["addresses"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect();
    let device = Device {
        key: base64(&invite.key),
        name: name.clone(),
        kind: Kind::Mac,
        level,
        added_at: 0,
        relay: Some(invite.relay),
        mac: Some(invite.mac),
        push: None,
        addresses,
        trusted: false,
        theirs: None,
        by_key: false,
        read_key: false,
        terminal: None,
        ssh: None,
        note: None,
    };
    let check = check(hash);
    let (id, _) = pending(zerod, reader, writer, name.clone(), check.clone(), device);
    Ok(json!({"pairing": id, "check": check, "name": name, "shares": zerod.daemon.signins.shares()}))
}

/// A linked Mac's addresses as its peerHello says them: socket addresses alone, at most 16, sorted.
fn said_addresses(said: &Value) -> Vec<String> {
    let mut addresses: Vec<String> = said
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str()?.parse::<SocketAddr>().ok())
        .take(16)
        .map(|a| a.to_string())
        .collect();
    addresses.sort();
    addresses.dedup();
    addresses
}

/// Whether the Mac `key` says addresses now that weren't `tried` and one of them could be dialled straight.
fn straighter(zerod: &Zerod, key: &str, tried: &[String]) -> bool {
    let Some(mac) = zerod.integrations.devices.list().into_iter().find(|d| d.key == key) else { return false };
    let tunnel = &zerod.integrations.tunnel;
    mac.addresses != tried && mac.addresses.iter().filter_map(|a| a.parse::<SocketAddr>().ok()).any(|a| tunnel.dials(a))
}

/// An X25519 public key in base64.
fn note_key(key: &str) -> Option<[u8; 32]> {
    unbase64(key).and_then(|k| <[u8; 32]>::try_from(k).ok())
}

/// A notification for every phone and browser that takes them (the iPhone app's page): `note` (its words) sealed for
/// each with this Mac's key, so Apple carries only `payload`'s generic line, and `from` saying which Mac sealed it; sent
/// through the relay's /push, once per token. Those the relay can't send (it has no push key: 404, 501), or every one
/// with no relay, come back for the app to send with the Mac's own.
pub(crate) async fn push(zerod: &Zerod, args: &Value) -> Result<Value, String> {
    let keys = zerod.integrations.tunnel.keys().ok_or("Zero's tunnel isn't set up on this Mac yet")?;
    let key = keys.key().ok_or("This Mac's tunnel has no key")?;
    let note = args.get("note").filter(|n| !n.is_null()).map(|n| n.to_string());
    let (mut fallback, mut refused) = (vec![], vec![]);
    let mut takers: Vec<Device> = zerod
        .integrations
        .devices
        .list()
        .into_iter()
        .filter(|d| matches!(d.kind, Kind::Phone | Kind::Browser) && d.level != Level::Never && d.push.is_some())
        .collect();
    // One push per token, to the device that opens it: one with a note key, else a phone (the page and the old native
    // pairing on one iPhone hold one token).
    takers.sort_by_key(|d| (d.note.is_none(), d.kind != Kind::Phone));
    let mut sent = std::collections::HashSet::new();
    takers.retain(|d| sent.insert(d.push.clone()));
    for device in takers {
        let Some(token) = device.push else { continue };
        let mut payload = args["payload"].clone();
        if let Some(note) = &note {
            // A phone's own key opens its notes; a browser's never leaves WebKit, so only its note key does.
            let theirs = match &device.note {
                Some(theirs) => note_key(theirs),
                None => (device.kind == Kind::Phone).then(|| note_key(&device.key)).flatten(),
            };
            match theirs {
                Some(theirs) => {
                    payload["zero"] = json!(base64(&seal_note(note.as_bytes(), &key, &theirs)));
                    payload["from"] = json!(base64(&key.public()));
                }
                None => eprintln!("zerod: a push to {} goes with its generic line alone: no key to seal its words for", device.name),
            }
        }
        if keys.relay.is_empty() {
            fallback.push(json!({"token": token, "payload": payload}));
            continue;
        }
        let body = json!({"token": token, "payload": payload, "collapse": args["collapse"], "quiet": args["quiet"] == true});
        match post(zerod, &keys, &body).await {
            Some(200) => {}
            Some(404 | 501) => fallback.push(json!({"token": token, "payload": payload})),
            _ => refused.push(body),
        }
    }
    Ok(json!({"fallback": fallback, "refused": refused}))
}

/// A push the relay refused before (`push`'s `refused`), posted again: whether it took it.
pub(crate) async fn repush(zerod: &Zerod, body: &Value) -> bool {
    let Some(keys) = zerod.integrations.tunnel.keys() else { return false };
    post(zerod, &keys, body).await == Some(200)
}

/// One push to the relay's /push: its HTTP status, if it answered.
async fn post(zerod: &Zerod, keys: &Keys, body: &Value) -> Option<u16> {
    let url = format!("{}/push/{}", https(&keys.relay), keys.mac);
    let config = crate::integrations::curl_config(&url, Some(&keys.token), &body.to_string(), "application/json")
        + "write-out = \"\\n%{http_code}\"\n";
    let printed = zerod.integrations.fetch(["curl", "-sS", "-K", "-"].map(String::from).to_vec(), Some(config)).await;
    let status = printed.as_deref().unwrap_or("").trim_end().rsplit('\n').next().and_then(|s| s.trim().parse::<u16>().ok());
    if status != Some(200) {
        eprintln!("zerod: the relay didn't take a push: {}", status.map(|s| s.to_string()).unwrap_or_else(|| "no answer".into()))
    }
    status
}

/// The relay's address over HTTP(S), for its /push.
fn https(relay: &str) -> String {
    let relay = relay.trim().trim_end_matches('/');
    match relay.split_once("://") {
        Some(("wss", rest)) => format!("https://{rest}"),
        Some(("ws", rest)) => format!("http://{rest}"),
        _ => relay.to_string(),
    }
}
