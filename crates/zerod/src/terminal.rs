//! A terminal on this Mac for a browser elsewhere (the user, 2026-12-07): a real shell on a PTY zerod opens, its bytes
//! on that device's own connection alone. Only a browser through the relay opens one, and only with its passkey, user
//! verified (Face ID, Touch ID), on every open: agents drive the user's browsers (browser_ and desktop_ tools), so a
//! click in a page proves nothing, and a finger does. The page on this Mac and every socket agents reach never open
//! one (connection.rs). Nothing typed or shown is kept: the last 256 KB shown is held in memory for a page that comes
//! back, and wiped when the terminal ends; the shell keeps no history. The inbox notes who opened one and when it ended.
// On Windows nothing opens one yet (start): what only a shell uses is never called there.
#![cfg_attr(not(unix), allow(dead_code))]

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use p256::ecdsa::signature::Verifier;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;

use crate::images::{base64, unbase64};
use crate::server::Zerod;

/// Bytes sent to a page and not yet acked, at most: past it zerod stops reading the shell's output, and the program
/// writing it waits, as over a slow ssh.
pub const WINDOW: usize = 256 * 1024;
/// What a page that comes back is shown again.
const KEPT: usize = 256 * 1024;
const READ: usize = 16 * 1024;
/// One input at most: a paste. At most QUEUED wait for a shell that doesn't read.
const INPUT: usize = 64 * 1024;
const QUEUED: usize = 64;
/// How long an Allow waits for a second party to approve it (`terminalApprove`).
const APPROVE_WITHIN: Duration = Duration::from_secs(10 * 60);
/// A device's refusals push at most this often (the inbox notes each).
const REFUSED_PUSH_EVERY: Duration = Duration::from_secs(60);
const DETACHED: Duration = Duration::from_secs(10 * 60);
const IDLE: Duration = Duration::from_secs(30 * 60);
const CHALLENGE_FOR: Duration = Duration::from_secs(120);
/// A WebAuthn authenticator's flags: the user present, and verified.
const PRESENT_AND_VERIFIED: u8 = 0x05;
/// A P-256 key's SubjectPublicKeyInfo (`getPublicKey()`), before its 65-byte uncompressed point.
const SPKI: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01,
    0x07, 0x03, 0x42, 0x00,
];
const ELSEWHERE: &str = "A terminal opens only from a device elsewhere, through the relay: on this Mac, use its own terminal app";
/// Zero's console, where a passkey for Terminal is made (the iPhone app's page is it too); see `pages`.
const CONSOLE: &str = "console.withzero.dev";

/// A device's passkey for Terminal (`terminalAllow`), kept on its row: its credential id, public key (SEC1, base64),
/// the page's origin and the authenticator's rpId hash (base64) it was made on. Each open is checked against all four.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Passkey {
    pub id: String,
    pub key: String,
    pub origin: String,
    pub rp: String,
}

/// The open terminals, one per device, by its key.
#[derive(Default)]
pub struct Terminals {
    open: Mutex<HashMap<String, Arc<Terminal>>>,
    /// Allows waiting for a second party (`terminalApprove`), by device: the passkey, since when (and in seconds).
    pending: Mutex<HashMap<String, (Passkey, Instant, i64)>>,
    /// When each device's last refusal was pushed (`refused`).
    refusals: Mutex<HashMap<String, Instant>>,
    /// The shell and its home: the user's own unless a test says (`use_shell`).
    shell: Mutex<Option<(PathBuf, PathBuf)>>,
    /// How long one waits detached, and without input: 10 and 30 minutes unless a test says (`configure`).
    limits: Mutex<Option<(Duration, Duration)>>,
}

struct Terminal {
    device: String,
    name: String,
    since: i64,
    pid: i32,
    /// The shell exited and was reaped: its process group may be gone, its id another's, so no signal goes to it.
    exited: AtomicBool,
    #[cfg(unix)]
    master: Arc<tokio::io::unix::AsyncFd<std::os::fd::OwnedFd>>,
    input: mpsc::Sender<Vec<u8>>,
    state: Mutex<State>,
    /// The reader waits on it while the window is full.
    wake: Notify,
}

struct State {
    kept: VecDeque<u8>,
    /// Bytes shown since it opened: the offset of the next one.
    made: u64,
    attached: Option<Attached>,
    /// Since when no page has it.
    left: Option<Instant>,
    typed: Instant,
    ended: bool,
}

struct Attached {
    connection: u64,
    out: mpsc::UnboundedSender<Value>,
    sent: u64,
    acked: u64,
}

/// A connection's own number, for which one a terminal is attached to; dropped with the connection's task (the
/// relay's links abort theirs), its terminal waits for the page to come back.
pub struct Connection {
    terminals: Arc<Terminals>,
    pub number: u64,
}

impl Connection {
    pub fn new(terminals: &Arc<Terminals>) -> Connection {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Connection { terminals: terminals.clone(), number: NEXT.fetch_add(1, Ordering::Relaxed) }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.terminals.detach(self.number)
    }
}

impl Terminals {
    pub fn use_shell(&self, program: PathBuf, home: PathBuf) {
        *self.shell.lock().unwrap() = Some((program, home));
    }

    pub fn configure(&self, detached: Duration, idle: Duration) {
        *self.limits.lock().unwrap() = Some((detached, idle));
    }

    fn limits(&self) -> (Duration, Duration) {
        self.limits.lock().unwrap().unwrap_or((DETACHED, IDLE))
    }

    fn get(&self, device: &str) -> Option<Arc<Terminal>> {
        self.open.lock().unwrap().get(device).cloned()
    }

    /// The open terminals, and the Allows waiting for approval: whose, and since when (seconds).
    pub fn list(&self, zerod: &Zerod) -> Value {
        let mut rows: Vec<Value> = {
            let open = self.open.lock().unwrap();
            open.values().map(|t| json!({"key": t.device, "name": t.name, "since": t.since})).collect()
        };
        rows.sort_by_key(|row| row["since"].as_i64());
        let mut pending = self.pending.lock().unwrap();
        pending.retain(|_, (_, at, _)| at.elapsed() < APPROVE_WITHIN);
        let mut waiting: Vec<Value> =
            pending.iter().map(|(key, (_, _, since))| json!({"key": key, "name": name_of(zerod, key), "since": since})).collect();
        waiting.sort_by_key(|row| row["since"].as_i64());
        json!({"open": rows, "waiting": waiting})
    }

    /// The connection gone: its terminals wait for the page to come back.
    fn detach(&self, connection: u64) {
        for terminal in self.open.lock().unwrap().values() {
            let mut state = terminal.state.lock().unwrap();
            if state.attached.as_ref().is_some_and(|a| a.connection == connection) {
                state.attached = None;
                state.left = Some(Instant::now());
            }
        }
    }

    fn attached(&self, device: &str, connection: u64) -> Result<Arc<Terminal>, String> {
        let terminal = self.get(device).ok_or("No terminal is open: open one first")?;
        let attached = terminal.state.lock().unwrap().attached.as_ref().is_some_and(|a| a.connection == connection);
        attached.then_some(terminal).ok_or("This terminal is open in another page: open it here again".into())
    }
}

impl Terminal {
    /// Bytes the shell showed: kept for a page that comes back, and sent to the page that has it.
    fn shown(&self, bytes: &[u8]) {
        let mut state = self.state.lock().unwrap();
        let at = state.made;
        state.made += bytes.len() as u64;
        state.kept.extend(bytes);
        let over = state.kept.len().saturating_sub(KEPT);
        state.kept.drain(..over);
        let made = state.made;
        if let Some(attached) = &mut state.attached {
            if attached.out.send(output(at, bytes)).is_ok() {
                attached.sent = made;
            } else {
                state.attached = None;
                state.left = Some(Instant::now());
            }
        }
    }

    /// `connection` has it now, and is shown what it kept: where that starts. Another page that had it is told.
    fn attach(&self, connection: u64, out: mpsc::UnboundedSender<Value>) -> u64 {
        let mut state = self.state.lock().unwrap();
        if let Some(before) = state.attached.take()
            && before.connection != connection
        {
            let _ = before.out.send(json!({"event": "terminalEnded", "why": "elsewhere", "code": null}));
        }
        let start = state.made - state.kept.len() as u64;
        let (front, back) = state.kept.as_slices();
        let mut at = start;
        for piece in front.chunks(READ).chain(back.chunks(READ)) {
            let _ = out.send(output(at, piece));
            at += piece.len() as u64;
        }
        let made = state.made;
        state.attached = Some(Attached { connection, out, sent: made, acked: start });
        state.left = None;
        self.wake.notify_one();
        start
    }

    /// How much the reader may read now: none while the page has a full window unacked, or once it ended.
    fn room(&self) -> Option<usize> {
        let state = self.state.lock().unwrap();
        if state.ended {
            return Some(0);
        }
        match &state.attached {
            Some(a) if a.sent - a.acked >= WINDOW as u64 => None,
            Some(a) => Some(READ.min(WINDOW - (a.sent - a.acked) as usize)),
            None => Some(READ),
        }
    }
}

fn output(at: u64, bytes: &[u8]) -> Value {
    json!({"event": "terminalOutput", "at": at, "data": base64(bytes)})
}

/// Every terminal ended, for `why` ("restart": zerod becoming a new build, whose exec would close their ptys with no
/// word to their pages).
pub fn end_all(zerod: &Zerod, why: &str) {
    let open: Vec<Arc<Terminal>> = zerod.terminals.open.lock().unwrap().values().cloned().collect();
    for terminal in open {
        end(zerod, &terminal, why, None, None)
    }
}

/// A terminal ended, once: its page told, what it kept wiped, its shell and the shell's jobs hung up (killed 5 s
/// later), the inbox noted. `by`: who ended it, when someone did.
fn end(zerod: &Zerod, terminal: &Arc<Terminal>, why: &str, code: Option<i32>, by: Option<&str>) {
    {
        let mut state = terminal.state.lock().unwrap();
        if std::mem::replace(&mut state.ended, true) {
            return;
        }
        if let Some(attached) = state.attached.take() {
            let _ = attached.out.send(json!({"event": "terminalEnded", "why": why, "code": code}));
        }
        state.kept.iter_mut().for_each(|b| *b = 0);
        state.kept.clear();
    }
    zerod.terminals.open.lock().unwrap().retain(|_, t| !Arc::ptr_eq(t, terminal));
    terminal.wake.notify_one();
    // A shell that exited by itself was reaped: the kernel hung up its foreground jobs, and its group's id may be
    // another's now. Any other end hangs up a shell still there, and kills its group 5 s later unless it has exited.
    if !terminal.exited.load(Ordering::SeqCst) && hang_up(terminal.pid, false) {
        let ended = terminal.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if !ended.exited.load(Ordering::SeqCst) {
                hang_up(ended.pid, true);
            }
        });
    }
    let minutes = (crate::now() - terminal.since).max(0) / 60;
    let why = match why {
        "exited" => "its shell exited".to_string(),
        "ended" => format!("ended by {}", by.unwrap_or("the user")),
        "detached" => "no page had it for too long".to_string(),
        "idle" => "nothing was typed for too long".to_string(),
        "restart" => "Zero restarted as a new build".to_string(),
        _ => "the device or its Terminal access was removed".to_string(),
    };
    zerod.inbox.note_security("Your devices", format!("{}'s terminal on this Mac ended: {why}, after {minutes} min.", terminal.name));
    let _ = zerod.notices.send("terminals");
}

/// SIGHUP (or with `kill`, SIGKILL) to the process group a shell leads: whether it was sent. Never for a pid of 1 or
/// less: `kill(-0)` is zerod's own group, every task under it, and -1 every process of the user's.
pub fn hang_up(pid: i32, kill: bool) -> bool {
    if pid <= 1 {
        return false;
    }
    #[cfg(unix)]
    // SAFETY: a signal to the process group `pid` leads (setsid made the shell its leader).
    unsafe {
        libc::kill(-pid, if kill { libc::SIGKILL } else { libc::SIGHUP });
    }
    #[cfg(not(unix))]
    let _ = kill;
    true
}

/// The device's name, as its row says.
fn name_of(zerod: &Zerod, key: &str) -> String {
    zerod.integrations.devices.list().into_iter().find(|d| d.key == key).map_or("A device".into(), |d| d.name)
}

/// How each Terminal push's collapse id starts: no task's, so the alerts' retries know to keep it (Decider::retries).
pub const PUSHED: &str = "terminal-";

/// A notification on the user's phones and pages (tunnel::push), sealed for each: what a terminal did, so one the user
/// didn't open is seen at once, not when they next read the inbox. It goes as the task alerts go (alerts::send): a
/// push the relay refuses is tried again, and one the relay can't send goes to the app's key, where there is one. A
/// Mac with neither (no relay) sends none. Each push has a collapse id of its own, so no later one (a refused open)
/// takes the place of an earlier one (an open) on the phone.
fn push(zerod: &Zerod, event: &str, text: String) {
    static SENT: AtomicU64 = AtomicU64::new(0);
    let collapse = format!("{PUSHED}{event}-{}-{}", crate::now_ms(), SENT.fetch_add(1, Ordering::Relaxed));
    let zerod = zerod.clone();
    tokio::spawn(async move {
        let aps =
            json!({"alert": {"title": "Zero", "body": "Your devices: news from Terminal"}, "mutable-content": 1, "sound": "Blow.aiff"});
        let push = json!({"payload": {"aps": aps}, "note": {"title": "Your devices", "body": text}, "collapse": collapse});
        crate::alerts::send(&zerod, push).await;
    });
}

/// Noted in the inbox and pushed.
fn told(zerod: &Zerod, event: &str, text: String) {
    zerod.inbox.note_security("Your devices", text.clone());
    push(zerod, event, text);
}

/// A refusal: noted every time, pushed at most once a minute for each device, so a page that sends bad answers in a
/// loop can't ring the user's phones without end and bury the push that matters.
fn refused(zerod: &Zerod, device: &str, event: &str, text: String) {
    zerod.inbox.note_security("Your devices", text.clone());
    let due = {
        let mut pushed = zerod.terminals.refusals.lock().unwrap();
        let due = pushed.get(device).is_none_or(|at| at.elapsed() >= REFUSED_PUSH_EVERY);
        if due {
            pushed.insert(device.to_string(), Instant::now());
        }
        due
    };
    if due {
        push(zerod, event, text);
    }
}

/// A terminal op from a device's connection (connection.rs): a browser's alone (devices::TERMINAL). `remote`: it came
/// through the relay or the tailnet, where a terminal is opened (a fact of the connection, never inferred); `sealed`:
/// zerod's page on this Mac, which lists, ends, takes access back and approves an Allow, nothing more. `challenge` is
/// this connection's, used once.
#[allow(clippy::too_many_arguments)]
pub async fn op(
    zerod: &Zerod, op: &str, args: &Value, key: &str, by: &str, remote: bool, sealed: bool, connection: u64,
    out: &mpsc::UnboundedSender<Value>, challenge: &mut Option<(String, Instant)>,
) -> Result<Value, String> {
    if !remote && !matches!(op, "terminals" | "terminalEnd" | "terminalForbid" | "terminalApprove") {
        return Err(ELSEWHERE.into());
    }
    let terminals = &zerod.terminals;
    let note = |text: String| zerod.inbox.note_security("Your devices", text);
    let size = |field: &str, default: u16| args["size"][field].as_u64().map_or(default, |n| n.clamp(2, 1000) as u16);
    let passkey_of = |device: &str| zerod.integrations.devices.list().into_iter().find(|d| d.key == device).and_then(|d| d.terminal);
    match op {
        "terminals" => Ok(terminals.list(zerod)),
        "terminalEnd" => {
            let device = args["key"].as_str().unwrap_or(key);
            let terminal = terminals.get(device).ok_or("No terminal is open there")?;
            end(zerod, &terminal, "ended", None, Some(by));
            Ok(Value::Null)
        }
        "terminalForbid" => {
            zerod.integrations.change_device(key, |d| {
                d.terminal = None;
                Ok(())
            })?;
            terminals.pending.lock().unwrap().remove(key);
            if let Some(terminal) = terminals.get(key) {
                end(zerod, &terminal, "access", None, Some(by));
            }
            note(format!("{by} took back its Terminal access to this Mac."));
            let _ = zerod.notices.send("devices");
            let _ = zerod.notices.send("terminals");
            Ok(Value::Null)
        }
        "terminalChallenge" => {
            let given = url64(&crate::noise::random::<32>());
            *challenge = Some((given.clone(), Instant::now()));
            Ok(json!({"challenge": given}))
        }
        // A passkey made on this device. Replacing one it has takes that one's assertion too (`assertion`, over the
        // same challenge). A first one waits for a second party (`terminalApprove`): this device's connection alone
        // proves nothing, as page script holds it as well as the user does.
        "terminalAllow" => {
            let given = taken(challenge)?;
            let passkey = registered(&args["credential"], &given)?;
            if let Some(before) = passkey_of(key) {
                if let Err(error) = verify(&before, &args["assertion"], &given) {
                    refused(
                        zerod,
                        key,
                        "replace",
                        format!("{by} tried to replace its passkey for Terminal on this Mac, and was refused: {error}"),
                    );
                    return Err(format!(
                        "This device has a passkey for Terminal: replace it with that one ({error}), or take it back first"
                    ));
                }
                zerod.integrations.change_device(key, |d| {
                    d.terminal = Some(passkey);
                    Ok(())
                })?;
                told(zerod, "replaced", format!("{by} replaced its passkey for Terminal on this Mac."));
                let _ = zerod.notices.send("devices");
                return Ok(json!({"allowed": true}));
            }
            terminals.pending.lock().unwrap().insert(key.to_string(), (passkey, Instant::now(), crate::now()));
            told(
                zerod,
                "asked",
                format!(
                    "{by} asks to open terminals on this Mac. Approve it in Settings › Machines on this Mac, or from a device \
                     that has Terminal; it waits 10 minutes."
                ),
            );
            let _ = zerod.notices.send("terminals");
            Ok(json!({"allowed": false, "waiting": true}))
        }
        // A waiting Allow approved by a second party: zerod's page on this Mac, or another device that has Terminal,
        // with its own passkey over this connection's challenge.
        "terminalApprove" => {
            let device = args["key"].as_str().ok_or("Whose Allow?")?;
            if device == key {
                return Err("A device can't approve its own Allow: approve it on this Mac, or from another device that has Terminal".into());
            }
            if !sealed {
                if !remote {
                    return Err(ELSEWHERE.into());
                }
                let mine = passkey_of(key).ok_or("Only this Mac's page, or a device that has Terminal, approves an Allow")?;
                let given = taken(challenge)?;
                if let Err(error) = verify(&mine, &args["assertion"], &given) {
                    let text = format!("{by} tried to approve Terminal for {}, and was refused: {error}", name_of(zerod, device));
                    refused(zerod, key, "approve", text);
                    return Err(error);
                }
            }
            let waiting = terminals.pending.lock().unwrap().remove(device);
            let (passkey, _, _) = waiting.filter(|(_, at, _)| at.elapsed() < APPROVE_WITHIN).ok_or("No Allow waits from that device")?;
            zerod.integrations.change_device(device, |d| {
                d.terminal = Some(passkey);
                Ok(())
            })?;
            told(zerod, "approved", format!("{by} allowed {} to open terminals on this Mac.", name_of(zerod, device)));
            let _ = zerod.notices.send("devices");
            let _ = zerod.notices.send("terminals");
            Ok(Value::Null)
        }
        "terminalOpen" => {
            let passkey = passkey_of(key).ok_or("Allow Terminal on this device first: it takes its passkey, and an approval")?;
            let given = taken(challenge)?;
            if let Err(error) = verify(&passkey, &args["assertion"], &given) {
                refused(zerod, key, "open", format!("{by} tried to open a terminal on this Mac, and was refused: {error}"));
                return Err(error);
            }
            let (at, new) = open(zerod, key, &name_of(zerod, key), connection, out.clone(), size("cols", 80), size("rows", 24))?;
            if new {
                told(zerod, "opened", format!("{by} opened a terminal on this Mac."));
                let _ = zerod.notices.send("terminals");
            }
            Ok(json!({"at": at}))
        }
        "terminalInput" => {
            let data = args["data"].as_str().and_then(unbase64).ok_or("What to type, base64")?;
            if data.len() > INPUT {
                return Err("Type or paste at most 64 KB at once".into());
            }
            let terminal = terminals.attached(key, connection)?;
            terminal.state.lock().unwrap().typed = Instant::now();
            terminal.input.try_send(data).map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => "The shell isn't reading what's typed: wait a moment".to_string(),
                mpsc::error::TrySendError::Closed(_) => "The terminal ended".to_string(),
            })?;
            Ok(Value::Null)
        }
        "terminalResize" => {
            let terminal = terminals.attached(key, connection)?;
            resize(&terminal, size("cols", 80), size("rows", 24)).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "terminalAck" => {
            let terminal = terminals.attached(key, connection)?;
            let at = args["at"].as_u64().ok_or("Acked up to where?")?;
            if let Some(attached) = terminal.state.lock().unwrap().attached.as_mut() {
                attached.acked = attached.acked.max(at.min(attached.sent));
            }
            terminal.wake.notify_one();
            Ok(Value::Null)
        }
        other => Err(format!("Unknown op: {other}")),
    }
}

fn taken(challenge: &mut Option<(String, Instant)>) -> Result<String, String> {
    let (given, at) = challenge.take().ok_or("Ask for a challenge first (terminalChallenge)")?;
    if at.elapsed() > CHALLENGE_FOR {
        return Err("That challenge expired: ask for another".into());
    }
    Ok(given)
}

fn url64(bytes: &[u8]) -> String {
    base64(bytes).replace('+', "-").replace('/', "_").trim_end_matches('=').to_string()
}

/// A passkey's answer, unpacked and checked as both ceremonies need: its client data (for `kind`, this challenge, not
/// cross-origin) and its authenticator data (the user present and verified).
fn unpacked(answer: &Value, kind: &str, challenge: &str) -> Result<(Value, Vec<u8>, Vec<u8>), String> {
    let field = |name: &str| answer[name].as_str().and_then(unbase64).ok_or(format!("The passkey's answer has no {name}"));
    let client_bytes = field("clientData")?;
    let client: Value = serde_json::from_slice(&client_bytes).map_err(|_| "The passkey's client data isn't JSON".to_string())?;
    let data = field("authenticatorData")?;
    if client["type"] != kind || client["crossOrigin"] == true {
        return Err("That isn't a passkey answer for this".into());
    }
    if client["challenge"].as_str() != Some(challenge) {
        return Err("That passkey answer isn't for this challenge".into());
    }
    if data.len() < 37 || data[32] & PRESENT_AND_VERIFIED != PRESENT_AND_VERIFIED {
        return Err("Terminal needs the passkey verified: Face ID, Touch ID or the device's code".into());
    }
    Ok((client, client_bytes, data))
}

/// `navigator.credentials.create`'s answer: the passkey this device opens Terminal with. A P-256 key (ES256), made
/// with the user verified.
fn registered(credential: &Value, challenge: &str) -> Result<Passkey, String> {
    let (client, _, data) = unpacked(credential, "webauthn.create", challenge)?;
    let spki = credential["publicKey"].as_str().and_then(unbase64).ok_or("The passkey's answer has no publicKey")?;
    if spki.len() != SPKI.len() + 65 || spki[..SPKI.len()] != SPKI {
        return Err("Terminal takes a P-256 passkey (ES256)".into());
    }
    p256::ecdsa::VerifyingKey::from_sec1_bytes(&spki[SPKI.len()..]).map_err(|_| "That isn't a P-256 public key".to_string())?;
    let id = credential["id"].as_str().filter(|id| !id.is_empty() && id.len() <= 1024).ok_or("The passkey's answer has no id")?;
    let origin = client["origin"].as_str().unwrap_or_default();
    let host = origin.strip_prefix("https://").filter(|host| pages().iter().any(|page| page == host));
    let host = host.ok_or("A passkey for Terminal is made on Zero's console, or this Mac's tailnet page")?;
    if data[..32] != Sha256::digest(host.as_bytes())[..] {
        return Err("That passkey isn't for this page".into());
    }
    Ok(Passkey { id: id.into(), key: base64(&spki[SPKI.len()..]), origin: origin.into(), rp: base64(&data[..32]) })
}

/// The hosts a passkey for Terminal is made on: Zero's console, and this Mac's tailnet name while Tailscale serves it
/// (tailscale.rs). An origin is `https://` one of them, its rpId that host.
fn pages() -> Vec<String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let tailnet = std::fs::read_to_string(crate::own::web_tailnet_file(&crate::own::zero_dir(&home))).unwrap_or_default();
    std::iter::once(CONSOLE.to_string()).chain(Some(tailnet.trim().to_string()).filter(|name| !name.is_empty())).collect()
}

/// `navigator.credentials.get`'s answer, checked against the passkey allowed: its id, origin, rpId and signature.
fn verify(passkey: &Passkey, assertion: &Value, challenge: &str) -> Result<(), String> {
    let (client, client_bytes, data) = unpacked(assertion, "webauthn.get", challenge)?;
    let refused = || "That isn't the passkey allowed for Terminal on this device".to_string();
    if assertion["id"].as_str() != Some(&passkey.id) || client["origin"].as_str() != Some(&passkey.origin) {
        return Err(refused());
    }
    if base64(&data[..32]) != passkey.rp {
        return Err(refused());
    }
    let key = unbase64(&passkey.key).and_then(|k| p256::ecdsa::VerifyingKey::from_sec1_bytes(&k).ok()).ok_or_else(refused)?;
    let signature = assertion["signature"].as_str().and_then(unbase64).ok_or("The passkey's answer has no signature")?;
    let signature = p256::ecdsa::Signature::from_der(&signature).map_err(|_| "The passkey's signature isn't DER".to_string())?;
    let signature = signature.normalize_s().unwrap_or(signature);
    let signed = [&data[..], &Sha256::digest(&client_bytes)[..]].concat();
    key.verify(&signed, &signature).map_err(|_| "The passkey's signature doesn't check".to_string())
}

/// Opens the device's terminal, or attaches to the one it has: where what it's shown starts, and whether it's new.
fn open(
    zerod: &Zerod, device: &str, name: &str, connection: u64, out: mpsc::UnboundedSender<Value>, cols: u16, rows: u16,
) -> Result<(u64, bool), String> {
    if let Some(terminal) = zerod.terminals.get(device) {
        let at = terminal.attach(connection, out);
        resize(&terminal, cols, rows).map_err(|e| e.to_string())?;
        return Ok((at, false));
    }
    let terminal = start(zerod, device, name, cols, rows)?;
    zerod.terminals.open.lock().unwrap().insert(device.to_string(), terminal.clone());
    Ok((terminal.attach(connection, out), true))
}

#[cfg(not(unix))]
fn start(_: &Zerod, _: &str, _: &str, _: u16, _: u16) -> Result<Arc<Terminal>, String> {
    Err("Terminal is on macOS and Linux for now".into())
}

#[cfg(not(unix))]
fn resize(_: &Terminal, _: u16, _: u16) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn start(zerod: &Zerod, device: &str, name: &str, cols: u16, rows: u16) -> Result<Arc<Terminal>, String> {
    let own = users_own();
    let (program, home) =
        zerod.terminals.shell.lock().unwrap().clone().or_else(|| own.clone().map(|(p, h, _)| (p, h))).ok_or("Whose shell?")?;
    let user = own.map(|(_, _, u)| u).unwrap_or_default();
    let zdotdir = zdotdir(zerod.daemon.home()).map_err(|e| format!("The terminal didn't start: {e}"))?;
    let (master, child) = pty::spawn(&program, &home, &environment(&program, &home, &user, &zdotdir), cols, rows)
        .map_err(|e| format!("The terminal didn't start: {e}"))?;
    // No pid: the shell is gone already (and a signal to group 0 would be zerod's own).
    let pid = child.id().map(|p| p as i32).filter(|p| *p > 1).ok_or("The terminal didn't start: its shell ended at once")?;
    // SAFETY: an OwnedFd, open for as long as the AsyncFd owns it.
    let master = unsafe { tokio::io::unix::AsyncFd::register(master) };
    let master = Arc::new(master.map_err(|e| format!("The terminal didn't start: {e}"))?);
    let (input, typed) = mpsc::channel(QUEUED);
    let state = State { kept: VecDeque::new(), made: 0, attached: None, left: None, typed: Instant::now(), ended: false };
    let terminal = Arc::new(Terminal {
        device: device.into(),
        name: name.into(),
        since: crate::now(),
        pid,
        exited: AtomicBool::new(false),
        master: master.clone(),
        input,
        state: Mutex::new(state),
        wake: Notify::new(),
    });
    tokio::spawn(read(terminal.clone()));
    tokio::spawn(write(master, typed));
    tokio::spawn(watch(zerod.clone(), terminal.clone()));
    let (zerod, ended) = (zerod.clone(), terminal.clone());
    tokio::spawn(async move {
        let mut child = child;
        let code = child.wait().await.ok().and_then(|status| status.code());
        ended.exited.store(true, Ordering::SeqCst);
        end(&zerod, &ended, "exited", code, None);
    });
    Ok(terminal)
}

/// The shell's output, read as the page's window allows (WINDOW), until it closes.
#[cfg(unix)]
async fn read(terminal: Arc<Terminal>) {
    use std::os::fd::AsRawFd;
    let mut buffer = vec![0u8; READ];
    loop {
        let room = loop {
            let waiting = terminal.wake.notified();
            match terminal.room() {
                Some(room) => break room,
                None => waiting.await,
            }
        };
        if room == 0 {
            return;
        }
        let Ok(mut ready) = terminal.master.readable().await else { return };
        // SAFETY: reads into `buffer`, at most its length.
        let read = ready.try_io(|fd| match unsafe { libc::read(fd.as_raw_fd(), buffer.as_mut_ptr().cast(), room) } {
            n if n < 0 => Err(std::io::Error::last_os_error()),
            n => Ok(n as usize),
        });
        match read {
            // The shell and every job holding its tty gone (EIO on macOS): its wait ends the terminal.
            Ok(Ok(0)) | Ok(Err(_)) => return,
            Ok(Ok(n)) => {
                terminal.shown(&buffer[..n]);
                buffer[..n].fill(0);
            }
            Err(_would_block) => continue,
        }
    }
}

/// What the page types, written to the shell in order, waiting while it doesn't read.
#[cfg(unix)]
async fn write(master: Arc<tokio::io::unix::AsyncFd<std::os::fd::OwnedFd>>, mut typed: mpsc::Receiver<Vec<u8>>) {
    use std::os::fd::AsRawFd;
    while let Some(mut data) = typed.recv().await {
        let mut at = 0;
        while at < data.len() {
            let Ok(mut ready) = master.writable().await else { return };
            // SAFETY: writes from `data`, within its length.
            let wrote = ready.try_io(|fd| match unsafe { libc::write(fd.as_raw_fd(), data[at..].as_ptr().cast(), data.len() - at) } {
                n if n < 0 => Err(std::io::Error::last_os_error()),
                n => Ok(n as usize),
            });
            match wrote {
                Ok(Ok(n)) => at += n,
                Ok(Err(_)) => return,
                Err(_would_block) => continue,
            }
        }
        data.fill(0);
    }
}

/// Ends the terminal when no page has had it for too long, nothing was typed for too long, or its device or its
/// access is gone.
async fn watch(zerod: Zerod, terminal: Arc<Terminal>) {
    loop {
        let (detached, idle) = zerod.terminals.limits();
        tokio::time::sleep((detached.min(idle) / 4).min(Duration::from_secs(1))).await;
        if terminal.state.lock().unwrap().ended {
            return;
        }
        let devices = &zerod.integrations.devices;
        let allowed =
            devices.level(&terminal.device).is_some() && devices.list().iter().any(|d| d.key == terminal.device && d.terminal.is_some());
        let why = {
            let state = terminal.state.lock().unwrap();
            if !allowed {
                Some("access")
            } else if state.left.is_some_and(|at| at.elapsed() >= detached) {
                Some("detached")
            } else if state.typed.elapsed() >= idle {
                Some("idle")
            } else {
                None
            }
        };
        if let Some(why) = why {
            end(&zerod, &terminal, why, None, None);
            return;
        }
    }
}

#[cfg(unix)]
fn resize(terminal: &Terminal, cols: u16, rows: u16) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    pty::set_size(terminal.master.get_ref().as_raw_fd(), cols, rows)
}

/// The user's own shell, home and name, as the system has them (zerod's environment may not say).
#[cfg(unix)]
fn users_own() -> Option<(PathBuf, PathBuf, String)> {
    use std::ffi::CStr;
    use std::os::unix::ffi::OsStrExt;
    let mut buffer = vec![0 as libc::c_char; 16 * 1024];
    // SAFETY: getpwuid_r fills `record` with pointers into `buffer`, both alive while they're read here.
    unsafe {
        let mut record: libc::passwd = std::mem::zeroed();
        let mut found = std::ptr::null_mut();
        let failed = libc::getpwuid_r(libc::getuid(), &mut record, buffer.as_mut_ptr(), buffer.len(), &mut found);
        if failed != 0 || found.is_null() {
            return None;
        }
        let text = |p: *const libc::c_char| (!p.is_null()).then(|| CStr::from_ptr(p).to_bytes().to_vec());
        let shell = text(record.pw_shell).filter(|s| !s.is_empty()).unwrap_or(b"/bin/zsh".to_vec());
        let home = text(record.pw_dir)?;
        let name = String::from_utf8_lossy(&text(record.pw_name)?).into_owned();
        Some((PathBuf::from(std::ffi::OsStr::from_bytes(&shell)), PathBuf::from(std::ffi::OsStr::from_bytes(&home)), name))
    }
}

/// A login shell's environment: nothing of zerod's or an agent's (no ZERO_*), so `zero` in it is no task's. zsh keeps
/// no history (`zdotdir`); another shell is told none (a profile that sets HISTFILE itself wins).
fn environment(program: &Path, home: &Path, user: &str, zdotdir: &Path) -> Vec<(String, String)> {
    let mut env = vec![
        ("HOME".into(), home.to_string_lossy().into_owned()),
        ("USER".into(), user.into()),
        ("LOGNAME".into(), user.into()),
        ("SHELL".into(), program.to_string_lossy().into_owned()),
        ("PATH".into(), "/usr/bin:/bin:/usr/sbin:/sbin".into()),
        ("TERM".into(), "xterm-256color".into()),
        ("COLORTERM".into(), "truecolor".into()),
        ("LANG".into(), std::env::var("LANG").ok().filter(|l| !l.is_empty()).unwrap_or("en_US.UTF-8".into())),
    ];
    env.extend(std::env::var("TMPDIR").ok().map(|t| ("TMPDIR".to_string(), t)));
    if program.file_name().is_some_and(|n| n == "zsh") {
        env.push(("ZDOTDIR".into(), zdotdir.to_string_lossy().into_owned()));
    } else {
        env.push(("HISTFILE".into(), String::new()));
    }
    env
}

/// zsh's start files for a terminal: each runs the user's own (in their ZDOTDIR), and after their .zshrc the history
/// file is unset, so nothing typed is kept (macOS's /etc/zshrc sets one before it). The user's ZDOTDIR is theirs again
/// once the shell is up.
const ZSH: [(&str, &str); 4] = [
    (
        ".zshenv",
        "__zero_zdotdir=$ZDOTDIR\nZDOTDIR=$HOME\n[[ -f \"$ZDOTDIR/.zshenv\" ]] && source \"$ZDOTDIR/.zshenv\"\n__zero_user_zdotdir=${ZDOTDIR:-$HOME}\nZDOTDIR=$__zero_zdotdir\n",
    ),
    (
        ".zprofile",
        "ZDOTDIR=$__zero_user_zdotdir\n[[ -f \"$ZDOTDIR/.zprofile\" ]] && source \"$ZDOTDIR/.zprofile\"\nZDOTDIR=$__zero_zdotdir\n",
    ),
    (
        ".zshrc",
        "ZDOTDIR=$__zero_user_zdotdir\n[[ -f \"$ZDOTDIR/.zshrc\" ]] && source \"$ZDOTDIR/.zshrc\"\nZDOTDIR=$__zero_zdotdir\nunset HISTFILE\nSAVEHIST=0\n",
    ),
    (
        ".zlogin",
        "ZDOTDIR=$__zero_user_zdotdir\n[[ -f \"$ZDOTDIR/.zlogin\" ]] && source \"$ZDOTDIR/.zlogin\"\nunset __zero_zdotdir __zero_user_zdotdir\nunset HISTFILE\nSAVEHIST=0\n",
    ),
];

/// The folder of ZSH's files, under zerod's home: written when they aren't as they should be.
fn zdotdir(home: &Path) -> std::io::Result<PathBuf> {
    let dir = home.join("terminal");
    std::fs::create_dir_all(&dir)?;
    for (name, text) in ZSH {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).is_ok_and(|kept| kept == text) {
            continue;
        }
        let part = dir.join(format!("{name}.part"));
        std::fs::write(&part, text)?;
        std::fs::rename(&part, &path)?;
    }
    Ok(dir)
}

#[cfg(unix)]
mod pty {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::path::Path;
    use std::sync::Mutex;

    /// ptsname's answer is static: one call at a time.
    static NAMING: Mutex<()> = Mutex::new(());

    fn checked(result: libc::c_int) -> std::io::Result<libc::c_int> {
        if result < 0 { Err(std::io::Error::last_os_error()) } else { Ok(result) }
    }

    pub fn set_size(fd: RawFd, cols: u16, rows: u16) -> std::io::Result<()> {
        let size = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: TIOCSWINSZ reads a winsize.
        checked(unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &size) }).map(drop)
    }

    /// `program` as a login shell on a new PTY, in `home`, with `env` alone: the PTY's master (non-blocking) and the
    /// child. Both ends are close-on-exec from the moment they open, so no other process zerod starts holds either.
    pub fn spawn(
        program: &Path, home: &Path, env: &[(String, String)], cols: u16, rows: u16,
    ) -> std::io::Result<(OwnedFd, tokio::process::Child)> {
        // SAFETY: plain calls on fds this function owns; ptsname under NAMING.
        let (master, slave) = unsafe {
            let master = OwnedFd::from_raw_fd(checked(libc::open(c"/dev/ptmx".as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC))?);
            checked(libc::grantpt(master.as_raw_fd()))?;
            checked(libc::unlockpt(master.as_raw_fd()))?;
            let name = {
                let _one = NAMING.lock().unwrap();
                let name = libc::ptsname(master.as_raw_fd());
                if name.is_null() {
                    return Err(std::io::Error::last_os_error());
                }
                std::ffi::CStr::from_ptr(name).to_owned()
            };
            let slave = OwnedFd::from_raw_fd(checked(libc::open(name.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC))?);
            let flags = checked(libc::fcntl(master.as_raw_fd(), libc::F_GETFL))?;
            checked(libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK))?;
            (master, slave)
        };
        set_size(master.as_raw_fd(), cols, rows)?;
        let login = format!("-{}", program.file_name().map_or("sh".into(), |n| n.to_string_lossy()));
        let mut command = tokio::process::Command::new(program);
        command
            .arg0(login)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k, v)))
            .current_dir(home)
            .stdin(slave.try_clone()?)
            .stdout(slave.try_clone()?)
            .stderr(slave);
        // SAFETY: async-signal-safe calls only, in the child before exec: a session of its own, the PTY its terminal.
        unsafe {
            command.pre_exec(|| {
                checked(libc::setsid())?;
                checked(libc::ioctl(0, libc::TIOCSCTTY as _, 0))?;
                Ok(())
            });
        }
        crate::process::expendable(command.as_std_mut());
        let child = command.spawn()?;
        Ok((master, child))
    }
}
