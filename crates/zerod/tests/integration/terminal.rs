//! A terminal on this Mac from a browser elsewhere (terminal.rs): a real shell, opened only through the relay, only
//! with that device's passkey (Face ID / Touch ID) on every open, never from the page on this Mac or a socket agents
//! reach; a passkey allowed only once a second party approves it; and nothing typed or shown in it is kept anywhere.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zerod::images::{base64, unbase64};

use crate::common::temp_dir;
use crate::standalone::isolated::on_relay;
use crate::standalone::{Socket, paired, served_with};
use crate::tunnel::{Phone, Relay};

const ORIGIN: &str = "https://console.withzero.dev";
/// User present and user verified (Face ID / Touch ID), as the authenticator's flags say.
const VERIFIED: u8 = 0x05;
const PRESENT_ONLY: u8 = 0x01;
/// A P-256 public key's SubjectPublicKeyInfo, as `getPublicKey()` gives it, before its 65-byte point.
const SPKI: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01,
    0x07, 0x03, 0x42, 0x00,
];

/// A device's passkey, as the browser's platform authenticator makes and uses one.
struct Passkey {
    key: SigningKey,
    id: String,
    rp: [u8; 32],
}

impl Passkey {
    fn new() -> Passkey {
        loop {
            if let Ok(key) = SigningKey::from_slice(&zerod::noise::random::<32>()) {
                let rp = Sha256::digest(b"console.withzero.dev").into();
                return Passkey { key, id: url64(&zerod::noise::random::<16>()), rp };
            }
        }
    }

    fn data(&self, flags: u8) -> Vec<u8> {
        [&self.rp[..], &[flags], &[0, 0, 0, 0]].concat()
    }

    fn client(kind: &str, challenge: &str, origin: &str) -> Vec<u8> {
        json!({"type": kind, "challenge": challenge, "origin": origin, "crossOrigin": false}).to_string().into_bytes()
    }

    /// `navigator.credentials.create`'s answer, as the page sends it.
    fn register(&self, challenge: &str, flags: u8) -> Value {
        self.register_on(challenge, flags, ORIGIN, "console.withzero.dev")
    }

    /// The same, made on `origin` for the rpId `rp`.
    fn register_on(&self, challenge: &str, flags: u8, origin: &str, rp: &str) -> Value {
        let point = self.key.verifying_key().to_encoded_point(false);
        let data = [&Sha256::digest(rp.as_bytes())[..], &[flags], &[0, 0, 0, 0]].concat();
        json!({
            "id": self.id,
            "clientData": base64(&Passkey::client("webauthn.create", challenge, origin)),
            "authenticatorData": base64(&data),
            "publicKey": base64(&[&SPKI[..], point.as_bytes()].concat()),
        })
    }

    /// `navigator.credentials.get`'s answer.
    fn assert(&self, challenge: &str, flags: u8, origin: &str) -> Value {
        let (client, data) = (Passkey::client("webauthn.get", challenge, origin), self.data(flags));
        let signed: Signature = self.key.sign(&[&data[..], &Sha256::digest(&client)[..]].concat());
        json!({
            "id": self.id,
            "clientData": base64(&client),
            "authenticatorData": base64(&data),
            "signature": base64(signed.to_der().as_bytes()),
        })
    }
}

fn url64(bytes: &[u8]) -> String {
    base64(bytes).replace('+', "-").replace('/', "_").trim_end_matches('=').to_string()
}

/// A standalone on a relay, its page on this Mac, a shell of the test's own (zsh with a history file its .zshrc
/// sets), and a browser elsewhere, by its key.
struct Setup {
    relay: Relay,
    zerod: zerod::server::Zerod,
    local: Socket,
    mac: String,
    theirs: [u8; 32],
    home: PathBuf,
}

async fn set_up(name: &str) -> Setup {
    let relay = crate::tunnel::relay().await;
    let (port, zerod) = served_with(name, Arc::new(zerod::integrations::Commands::default())).await;
    let (mac, theirs) = on_relay(&zerod, &relay).await;
    let local = paired(port).await;
    let home = temp_dir(&format!("{name}-shell"));
    let rc = "HISTFILE=$HOME/.zsh_history\nSAVEHIST=100\nHISTSIZE=100\nsetopt INC_APPEND_HISTORY\nPROMPT='%% '\n";
    std::fs::write(home.join(".zshrc"), rc).unwrap();
    // The machine's own start files (/etc/zprofile, /etc/zshrc, /etc/zlogin) stay out of the test's shell: Ubuntu's
    // /etc/zsh/zshrc runs compinit, which stops to ask about a folder of functions others may write to (as a CI
    // runner has), and takes the test's typing for the answer. Such a folder here, so every machine has one.
    let functions = home.join("functions");
    std::fs::create_dir_all(&functions).unwrap();
    std::fs::set_permissions(&functions, std::os::unix::fs::PermissionsExt::from_mode(0o777)).unwrap();
    std::fs::write(home.join(".zshenv"), format!("fpath=({} $fpath)\nsetopt NO_GLOBAL_RCS\n", functions.display())).unwrap();
    zerod.terminals.use_shell("/bin/zsh".into(), home.clone());
    Setup { relay, zerod, local, mac, theirs, home }
}

impl Setup {
    /// A browser elsewhere paired now, and its key for coming back.
    async fn elsewhere(&mut self, name: &str) -> (Phone, zerod::noise::Key) {
        let offered = self.local.call("pairBrowser", json!({})).await;
        let code = zerod::tunnel::Invite::parse(offered["result"]["link"].as_str().unwrap()).unwrap().code;
        let key = zerod::noise::Key::random();
        let hello = json!({"name": name, "kind": "browser", "code": code});
        (crate::tunnel::phone(&self.relay, &self.mac, self.theirs, &key, hello).await.unwrap(), key)
    }

    /// The same browser, back after its link dropped.
    async fn back(&self, key: &zerod::noise::Key, name: &str) -> Phone {
        let hello = json!({"name": name, "kind": "browser"});
        crate::tunnel::phone(&self.relay, &self.mac, self.theirs, key, hello).await.unwrap()
    }
}

async fn challenge(phone: &mut Phone) -> String {
    let given = phone.call(json!({"op": "terminalChallenge"})).await.unwrap();
    given["challenge"].as_str().unwrap().to_string()
}

/// This device's own key, as zerod lists it.
async fn key_of(phone: &mut Phone) -> String {
    let devices = phone.call(json!({"op": "devices"})).await.unwrap();
    let you = devices.as_array().unwrap().iter().find(|d| d["you"] == true).unwrap().clone();
    you["key"].as_str().unwrap().to_string()
}

/// Asks to allow `passkey` on this device: it waits for a second party.
async fn ask_allow(phone: &mut Phone, passkey: &Passkey) -> Value {
    let challenge = challenge(phone).await;
    phone.call(json!({"op": "terminalAllow", "credential": passkey.register(&challenge, VERIFIED)})).await.unwrap()
}

/// `passkey` allowed on this device: asked, and approved on the page on this Mac.
async fn allow(local: &mut Socket, phone: &mut Phone, passkey: &Passkey) {
    assert_eq!(ask_allow(phone, passkey).await["waiting"], true);
    let key = key_of(phone).await;
    let approved = local.call("terminalApprove", json!({"key": key})).await;
    assert_eq!(approved["ok"], true, "{approved}");
}

/// Approves another device's waiting Allow from `phone`, with its own passkey.
async fn approve(phone: &mut Phone, passkey: &Passkey, device: &str, flags: u8) -> Result<Value, String> {
    let challenge = challenge(phone).await;
    let assertion = passkey.assert(&challenge, flags, ORIGIN);
    phone.call(json!({"op": "terminalApprove", "key": device, "assertion": assertion})).await
}

/// Terminal's pushes the relay was given so far, in order.
fn terminal_pushes(relay: &Relay) -> Vec<Value> {
    let all = relay.pushes.lock().unwrap().clone();
    all.into_iter().filter(|p| p["collapse"].as_str().is_some_and(|c| c.starts_with("terminal-"))).collect()
}

/// How many of them.
fn pushed(relay: &Relay) -> usize {
    terminal_pushes(relay).len()
}

/// Waits for Terminal's pushes to reach `count` (they go on the side).
async fn pushes_reach(relay: &Relay, count: usize) {
    for _ in 0..500 {
        if pushed(relay) >= count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    panic!("{} of Terminal's pushes, not {count}", pushed(relay))
}

async fn open(phone: &mut Phone, passkey: &Passkey) -> Result<Value, String> {
    let challenge = challenge(phone).await;
    let assertion = passkey.assert(&challenge, VERIFIED, ORIGIN);
    phone.call(json!({"op": "terminalOpen", "size": {"cols": 80, "rows": 24}, "assertion": assertion})).await
}

async fn typed(phone: &mut Phone, text: &str) {
    phone.call(json!({"op": "terminalInput", "data": base64(text.as_bytes())})).await.unwrap();
}

/// What the shell shows until it has shown `wanted`, acked as it comes.
async fn shown(phone: &mut Phone, wanted: &str) -> String {
    let mut seen = String::new();
    while !seen.contains(wanted) {
        let Some(line) = phone.line().await else { panic!("the link closed; shown so far: {seen:?}") };
        if line["event"] == "terminalOutput" {
            let data = unbase64(line["data"].as_str().unwrap()).unwrap();
            seen.push_str(&String::from_utf8_lossy(&data));
            let at = line["at"].as_u64().unwrap() + data.len() as u64;
            phone.call(json!({"op": "terminalAck", "at": at})).await.unwrap();
        }
    }
    seen
}

async fn ended(phone: &mut Phone) -> Value {
    loop {
        let line = phone.line().await.expect("the link closed before the terminal ended");
        if line["event"] == "terminalEnded" {
            return line;
        }
    }
}

/// The shell's process id, as it says.
async fn pid(phone: &mut Phone) -> i32 {
    // The line typed shows too: only the output has the pid's digits before 42.
    typed(phone, "echo shellpid-$$-$((6*7))\n").await;
    let seen = shown(phone, "-42\r\n").await;
    let at = seen.rfind("shellpid-").unwrap();
    seen[at + 9..].split('-').next().unwrap().parse().unwrap()
}

async fn gone(pid: i32) {
    for _ in 0..500 {
        // SAFETY: a signal 0 only asks whether the process is there.
        if unsafe { libc::kill(pid, 0) } != 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    panic!("the shell {pid} is still there")
}

fn notes(zerod: &zerod::server::Zerod) -> Vec<String> {
    zerod.inbox.asks().into_iter().map(|a| a.body).collect()
}

/// Every file under `dir` that holds `text`.
fn holding(dir: &Path, text: &str) -> Vec<PathBuf> {
    let mut found = vec![];
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() && !path.is_symlink() {
            found.extend(holding(&path, text));
        } else if std::fs::read(&path).is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(text)) {
            found.push(path);
        }
    }
    found
}

/// A browser elsewhere allows Terminal with its passkey, then opens a real shell with it: what it types runs, on a
/// tty of its own, at the size it says; no other connection sees a byte; and nothing typed or shown is kept (the shell's
/// history file included), while the inbox notes who opened it and when it ended.
#[tokio::test]
async fn a_browser_elsewhere_types_into_a_real_shell_after_its_passkey() {
    let mut setup = set_up("terminal-shell").await;
    let (mut laptop, _) = setup.elsewhere("Laptop").await;
    let passkey = Passkey::new();
    let refused = open(&mut laptop, &passkey).await.unwrap_err();
    assert!(refused.contains("Allow Terminal"), "before it's allowed: {refused}");
    allow(&mut setup.local, &mut laptop, &passkey).await;
    let devices = laptop.call(json!({"op": "devices"})).await.unwrap();
    let row = devices.as_array().unwrap().iter().find(|d| d["you"] == true).unwrap().clone();
    assert_eq!(row["terminal"], true, "{row}");

    let (mut other, _) = setup.elsewhere("Other").await;
    other.call(json!({"op": "subscribe", "lazy": true})).await.unwrap();
    assert_eq!(open(&mut laptop, &passkey).await.unwrap()["at"], 0);
    typed(&mut laptop, "echo zero-marker-$((40+2)); tty\n").await;
    // A tty of its own: /dev/ttys003 on a Mac, /dev/pts/3 on Linux.
    let seen = shown(&mut laptop, if cfg!(target_os = "macos") { "/dev/ttys" } else { "/dev/pts/" }).await;
    assert!(seen.contains("zero-marker-42"), "{seen:?}");
    laptop.call(json!({"op": "terminalResize", "size": {"cols": 101, "rows": 33}})).await.unwrap();
    typed(&mut laptop, "stty size\n").await;
    shown(&mut laptop, "33 101").await;
    let listed = setup.local.call("terminals", json!({})).await;
    assert_eq!(listed["result"]["open"][0]["name"], "Laptop", "{listed}");

    typed(&mut laptop, "exit\n").await;
    let end = ended(&mut laptop).await;
    assert_eq!((&end["why"], &end["code"]), (&json!("exited"), &json!(0)), "{end}");
    while let Ok(Some(line)) = tokio::time::timeout(Duration::from_millis(300), other.line()).await {
        assert!(!line["event"].as_str().unwrap_or("").starts_with("terminalOutput"), "another connection saw it: {line}");
    }
    let said = notes(&setup.zerod);
    assert!(said.iter().any(|n| n.contains("Laptop") && n.contains("asks to open terminals")), "{said:?}");
    assert!(said.iter().any(|n| n.contains("allowed Laptop to open terminals")), "{said:?}");
    assert!(said.iter().any(|n| n.contains("Laptop") && n.contains("opened a terminal")), "{said:?}");
    assert!(said.iter().any(|n| n.contains("terminal") && n.contains("ended")), "{said:?}");
    assert!(said.iter().all(|n| !n.contains("zero-marker")), "{said:?}");
    let zero = setup.zerod.daemon.home().parent().unwrap().to_path_buf();
    for dir in [&zero, &setup.home] {
        let kept = [holding(dir, "zero-marker"), holding(dir, "$((40+2))")].concat();
        assert!(kept.is_empty(), "kept in {kept:?}");
    }
}

/// Every open asks the passkey again: a challenge used once, user verification (not presence alone), the passkey
/// allowed, the origin it was allowed on. Allowing one asks user verification too.
#[tokio::test]
async fn the_passkey_is_checked_on_every_open() {
    let mut setup = set_up("terminal-passkey").await;
    let (mut laptop, _) = setup.elsewhere("Laptop").await;
    let passkey = Passkey::new();
    let challenge_now = challenge(&mut laptop).await;
    let unverified = passkey.register(&challenge_now, PRESENT_ONLY);
    assert!(laptop.call(json!({"op": "terminalAllow", "credential": unverified})).await.is_err(), "allowed without UV");
    allow(&mut setup.local, &mut laptop, &passkey).await;

    let used = challenge(&mut laptop).await;
    let open_with = |assertion: Value| json!({"op": "terminalOpen", "size": {"cols": 80, "rows": 24}, "assertion": assertion});
    let stranger = Passkey { id: passkey.id.clone(), ..Passkey::new() };
    let cases =
        [("presence alone", passkey.assert(&used, PRESENT_ONLY, ORIGIN)), ("a challenge used", passkey.assert(&used, VERIFIED, ORIGIN))];
    for (why, assertion) in cases {
        assert!(laptop.call(open_with(assertion)).await.is_err(), "opened with {why}");
    }
    for (why, made) in [("another key", &stranger), ("another origin", &passkey)] {
        let fresh = challenge(&mut laptop).await;
        let origin = if why == "another origin" { "https://elsewhere.example" } else { ORIGIN };
        assert!(laptop.call(open_with(made.assert(&fresh, VERIFIED, origin))).await.is_err(), "opened with {why}");
    }
    let never_asked = passkey.assert(&url64(&[7; 32]), VERIFIED, ORIGIN);
    assert!(laptop.call(open_with(never_asked)).await.is_err(), "opened with a challenge zerod never gave");
    assert!(laptop.call(json!({"op": "terminalInput", "data": base64(b"id\n")})).await.is_err(), "typed into none");
    assert!(open(&mut laptop, &passkey).await.is_ok());
    laptop.call(json!({"op": "terminalEnd"})).await.unwrap();
}

/// Neither the page on this Mac nor any socket agents reach opens one: the page lists and ends them, nothing more.
#[tokio::test]
async fn the_page_here_and_agents_never_open_one() {
    let mut setup = set_up("terminal-here").await;
    for op in ["terminalChallenge", "terminalAllow", "terminalOpen", "terminalInput"] {
        let answer = setup.local.call(op, json!({})).await;
        assert!(answer["error"].as_str().unwrap_or("").contains("elsewhere"), "{op} on the page here: {answer}");
    }
    let socket = setup.zerod.daemon.home().join("zerod.sock");
    tokio::spawn(zerod::server::serve(setup.zerod.clone(), socket.clone()));
    for _ in 0..200 {
        if socket.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await
    }
    for op in ["terminalChallenge", "terminalOpen", "terminals", "terminalEnd"] {
        let answer = crate::tunnel::call(&socket, json!({"op": op})).await;
        assert!(answer.as_ref().is_err_and(|e| e.contains("Unknown op")), "{op} on zerod's socket: {answer:?}");
    }
}

/// Output waits for the page's acks: at most WINDOW bytes unacked, then the shell's program blocks; an ack lets more come.
#[tokio::test]
async fn output_waits_for_the_page_to_take_it() {
    let mut setup = set_up("terminal-window").await;
    let (mut laptop, _) = setup.elsewhere("Laptop").await;
    let passkey = Passkey::new();
    allow(&mut setup.local, &mut laptop, &passkey).await;
    open(&mut laptop, &passkey).await.unwrap();
    typed(&mut laptop, "yes zero-window\n").await;
    laptop.quiet = Duration::from_millis(700);
    let mut got = 0u64;
    while let Some(line) = laptop.line().await {
        if line["event"] == "terminalOutput" {
            got = line["at"].as_u64().unwrap() + unbase64(line["data"].as_str().unwrap()).unwrap().len() as u64;
        }
    }
    assert!(got > 0 && got <= zerod::terminal::WINDOW as u64, "{got} bytes sent unacked");
    laptop.quiet = Duration::from_secs(5);
    laptop.call(json!({"op": "terminalAck", "at": got})).await.unwrap();
    let more = loop {
        let line = laptop.line().await.expect("nothing more after the ack");
        if line["event"] == "terminalOutput" && line["at"].as_u64().unwrap() >= got {
            break line;
        }
    };
    assert!(more["data"].as_str().is_some_and(|d| !d.is_empty()));
    laptop.call(json!({"op": "terminalEnd"})).await.unwrap();
}

/// A dropped link leaves the shell running: back, the device opens it again (its passkey again) and is shown what
/// it missed. Left detached past the limit, it ends; idle past the other, it ends too.
#[tokio::test]
async fn a_terminal_waits_detached_then_ends() {
    let mut setup = set_up("terminal-detached").await;
    setup.zerod.terminals.configure(Duration::from_millis(800), Duration::from_secs(3600));
    let (mut laptop, key) = setup.elsewhere("Laptop").await;
    let passkey = Passkey::new();
    allow(&mut setup.local, &mut laptop, &passkey).await;
    open(&mut laptop, &passkey).await.unwrap();
    let shell = pid(&mut laptop).await;
    typed(&mut laptop, "echo kept-$((1+1))\n").await;
    shown(&mut laptop, "kept-2").await;
    drop(laptop);

    let mut back = setup.back(&key, "Laptop").await;
    let reopened = open(&mut back, &passkey).await.unwrap();
    assert_eq!(reopened["at"], 0, "{reopened}");
    shown(&mut back, "kept-2").await;
    assert_eq!(pid(&mut back).await, shell, "the same shell");
    drop(back);
    gone(shell).await;
    assert!(setup.local.call("terminals", json!({})).await["result"]["open"].as_array().unwrap().is_empty());

    setup.zerod.terminals.configure(Duration::from_secs(3600), Duration::from_millis(800));
    let mut idle = setup.back(&key, "Laptop").await;
    open(&mut idle, &passkey).await.unwrap();
    let shell = pid(&mut idle).await;
    assert_eq!(ended(&mut idle).await["why"], "idle");
    gone(shell).await;
}

/// zerod restarting as a new build ends every terminal (its pty closes at the exec): the page is told why, and the
/// inbox notes it, as for any other end. Before, the page lost its connection and was told nothing.
#[tokio::test]
async fn a_restart_ends_a_terminal_and_says_why() {
    let mut setup = set_up("terminal-restart").await;
    let passkey = Passkey::new();
    let (mut laptop, _) = setup.elsewhere("Laptop").await;
    allow(&mut setup.local, &mut laptop, &passkey).await;
    open(&mut laptop, &passkey).await.unwrap();
    let shell = pid(&mut laptop).await;
    zerod::terminal::end_all(&setup.zerod, "restart");
    assert_eq!(ended(&mut laptop).await["why"], "restart");
    gone(shell).await;
    let said = notes(&setup.zerod);
    assert!(said.iter().any(|n| n.contains("Zero restarted as a new build")), "{said:?}");
}

/// The device removed, its access taken back, or End from any browser: its shell ends.
#[tokio::test]
async fn removing_the_device_or_its_access_ends_its_terminal() {
    let mut setup = set_up("terminal-removed").await;
    let passkey = Passkey::new();

    let (mut laptop, _) = setup.elsewhere("Laptop").await;
    allow(&mut setup.local, &mut laptop, &passkey).await;
    open(&mut laptop, &passkey).await.unwrap();
    let shell = pid(&mut laptop).await;
    let key = setup.local.call("terminals", json!({})).await["result"]["open"][0]["key"].as_str().unwrap().to_string();
    let ended_here = setup.local.call("terminalEnd", json!({"key": key})).await;
    assert_eq!(ended_here["ok"], true, "{ended_here}");
    assert_eq!(ended(&mut laptop).await["why"], "ended");
    gone(shell).await;
    let said = notes(&setup.zerod);
    assert!(said.iter().any(|n| n.contains("ended by") && n.contains("Zero's page on this Mac")), "who ended it: {said:?}");

    open(&mut laptop, &passkey).await.unwrap();
    let shell = pid(&mut laptop).await;
    laptop.call(json!({"op": "terminalForbid"})).await.unwrap();
    gone(shell).await;
    assert!(open(&mut laptop, &passkey).await.unwrap_err().contains("Allow Terminal"));

    let (mut phone, _) = setup.elsewhere("Phone").await;
    allow(&mut setup.local, &mut phone, &passkey).await;
    open(&mut phone, &passkey).await.unwrap();
    let shell = pid(&mut phone).await;
    let key = setup.local.call("terminals", json!({})).await["result"]["open"][0]["key"].as_str().unwrap().to_string();
    assert_eq!(setup.local.call("removeDevice", json!({"key": key})).await["ok"], true);
    gone(shell).await;
}

/// A device's own Allow opens nothing: page script holds its connection as well as the user. It waits for a second
/// party: the page on this Mac, or another device that has Terminal (with that device's passkey, user verified). A
/// device never approves itself.
#[tokio::test]
async fn an_allow_waits_for_a_second_party() {
    let mut setup = set_up("terminal-second-party").await;
    let (mut laptop, _) = setup.elsewhere("Laptop").await;
    let passkey = Passkey::new();
    let asked = ask_allow(&mut laptop, &passkey).await;
    assert_eq!((&asked["allowed"], &asked["waiting"]), (&json!(false), &json!(true)), "{asked}");
    assert!(open(&mut laptop, &passkey).await.unwrap_err().contains("Allow Terminal"), "opened on its own Allow");
    let own = key_of(&mut laptop).await;
    assert!(approve(&mut laptop, &passkey, &own, VERIFIED).await.is_err(), "approved itself");
    let listed = setup.local.call("terminals", json!({})).await;
    assert_eq!(listed["result"]["waiting"][0]["name"], "Laptop", "{listed}");
    assert_eq!(setup.local.call("terminalApprove", json!({"key": own})).await["ok"], true);
    assert!(open(&mut laptop, &passkey).await.is_ok());
    laptop.call(json!({"op": "terminalEnd"})).await.unwrap();

    // Another device: approved by the laptop's passkey, never by presence alone, nor by one with no Terminal.
    let (mut phone, _) = setup.elsewhere("Phone").await;
    let (mut tablet, _) = setup.elsewhere("Tablet").await;
    let phone_key = Passkey::new();
    ask_allow(&mut phone, &phone_key).await;
    let phones = key_of(&mut phone).await;
    assert!(approve(&mut laptop, &passkey, &phones, PRESENT_ONLY).await.is_err(), "approved without the user verified");
    assert!(approve(&mut tablet, &Passkey::new(), &phones, VERIFIED).await.is_err(), "approved by a device with no Terminal");
    assert!(open(&mut phone, &phone_key).await.is_err());
    approve(&mut laptop, &passkey, &phones, VERIFIED).await.unwrap();
    assert!(open(&mut phone, &phone_key).await.is_ok());
    phone.call(json!({"op": "terminalEnd"})).await.unwrap();
}

/// A passkey replaced only with the one it replaces: its own Allow over the same challenge, or none at all.
#[tokio::test]
async fn replacing_a_passkey_takes_the_old_one() {
    let mut setup = set_up("terminal-replace").await;
    let (mut laptop, _) = setup.elsewhere("Laptop").await;
    let (old, new) = (Passkey::new(), Passkey::new());
    allow(&mut setup.local, &mut laptop, &old).await;
    let replace = |challenge: &str, assertion: Value| json!({"op": "terminalAllow", "credential": new.register(challenge, VERIFIED), "assertion": assertion});
    let given = challenge(&mut laptop).await;
    let alone = json!({"op": "terminalAllow", "credential": new.register(&given, VERIFIED)});
    assert!(laptop.call(alone).await.is_err(), "replaced with nothing");
    let given = challenge(&mut laptop).await;
    assert!(laptop.call(replace(&given, new.assert(&given, VERIFIED, ORIGIN))).await.is_err(), "replaced by itself");
    let given = challenge(&mut laptop).await;
    assert!(laptop.call(replace(&given, old.assert(&given, PRESENT_ONLY, ORIGIN))).await.is_err(), "replaced without UV");
    assert!(open(&mut laptop, &old).await.is_ok(), "the old one still opens");
    laptop.call(json!({"op": "terminalEnd"})).await.unwrap();

    let given = challenge(&mut laptop).await;
    assert_eq!(laptop.call(replace(&given, old.assert(&given, VERIFIED, ORIGIN))).await.unwrap()["allowed"], true);
    assert!(open(&mut laptop, &old).await.is_err(), "the old one opens no more");
    assert!(open(&mut laptop, &new).await.is_ok());
    laptop.call(json!({"op": "terminalEnd"})).await.unwrap();
}

/// A passkey is made on Zero's console (or this Mac's tailnet page), for that host: any other origin or rpId is
/// refused at Allow.
#[tokio::test]
async fn a_passkey_is_made_on_zeros_own_page() {
    let mut setup = set_up("terminal-origin").await;
    let (mut laptop, _) = setup.elsewhere("Laptop").await;
    let passkey = Passkey::new();
    for (origin, rp) in [
        ("https://elsewhere.example", "elsewhere.example"),
        ("http://console.withzero.dev", "console.withzero.dev"),
        ("https://console.withzero.dev.example", "console.withzero.dev.example"),
        (ORIGIN, "withzero.dev"),
        (ORIGIN, "elsewhere.example"),
    ] {
        let given = challenge(&mut laptop).await;
        let made = json!({"op": "terminalAllow", "credential": passkey.register_on(&given, VERIFIED, origin, rp)});
        assert!(laptop.call(made).await.is_err(), "allowed on {origin} for {rp}");
    }
    assert!(setup.local.call("terminals", json!({})).await["result"]["waiting"].as_array().unwrap().is_empty());
}

/// An Allow, an approval, an open and a refused open each push to the user's devices, not only a note in the inbox. Each
/// push has a collapse id of its own: a refused open never takes the place of "opened a terminal" on the phone. A
/// device's refusals push at most once a minute (each is still noted), so bad answers in a loop don't ring without end.
#[tokio::test]
async fn terminal_pushes_on_allow_open_and_refusal() {
    let mut setup = set_up("terminal-pushes").await;
    let (mut laptop, _) = setup.elsewhere("Laptop").await;
    laptop.call(json!({"op": "pushToken", "token": "apns-terminal"})).await.unwrap();
    let passkey = Passkey::new();
    ask_allow(&mut laptop, &passkey).await;
    pushes_reach(&setup.relay, 1).await;
    let own = key_of(&mut laptop).await;
    setup.local.call("terminalApprove", json!({"key": own})).await;
    pushes_reach(&setup.relay, 2).await;
    open(&mut laptop, &passkey).await.unwrap();
    pushes_reach(&setup.relay, 3).await;
    let bad_open = |given: &str| {
        let assertion = passkey.assert(given, PRESENT_ONLY, ORIGIN);
        json!({"op": "terminalOpen", "size": {"cols": 80, "rows": 24}, "assertion": assertion})
    };
    let given = challenge(&mut laptop).await;
    assert!(laptop.call(bad_open(&given)).await.is_err());
    pushes_reach(&setup.relay, 4).await;

    // The refused open is a push of its own, beside "opened", never in its place.
    let sent = terminal_pushes(&setup.relay);
    let ids: std::collections::HashSet<&str> = sent.iter().map(|p| p["collapse"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), sent.len(), "a collapse id shared: {sent:?}");
    assert!(sent.iter().all(|p| p["token"] == "apns-terminal"), "{sent:?}");

    // More refusals within the minute: noted, not pushed.
    for _ in 0..5 {
        let given = challenge(&mut laptop).await;
        assert!(laptop.call(bad_open(&given)).await.is_err());
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(pushed(&setup.relay), 4, "refusals pushed past one a minute");
    let refusals = notes(&setup.zerod).iter().filter(|n| n.contains("tried to open a terminal")).count();
    assert_eq!(refusals, 6, "every refusal is noted");
    laptop.call(json!({"op": "terminalEnd"})).await.unwrap();
}
