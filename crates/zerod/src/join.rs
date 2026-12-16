//! A browser joining this Mac, the standalone's only (accounts-plan.md 3c; web/PROTOCOL.md "Joining by the Secret Key or a
//! member's approval"): by the Secret Key (3a), its proof checked under the admit key kept here, or by a member's
//! approval (3b), the code the browser's page shows typed into this Mac's ask. Either way it is a Browser at Work.
//! Every refusal is the link closed, nothing said.

use std::collections::{BTreeMap, VecDeque};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;

use crate::account::{ALLOW_WITHIN, fields, kept_secret_key, signing};
use crate::ask::{AgentIdentity, Ask, AskKind, AskState};
use crate::devices::{Device, Kind, Level};
use crate::images::{base64, unbase64};
use crate::mesh::{Context, sign, verify};
use crate::noise::{Handshake, Key, Transport};
use crate::server::Zerod;

const TITLE: &str = "A browser asks to join";
/// Asks a Mac takes in an hour: anyone with its relay address may ask.
const ASKS_AN_HOUR: usize = 10;
/// The notice in this Mac's inbox once a browser joined.
pub const JOINED: &str = "A browser joined this Mac";
const NO_CODE: &str = "Type the code the browser's page shows to admit it";
/// A joined browser's page links again at once after the join; one that never does within this is removed.
const BACK_WITHIN: i64 = 10 * 60;
/// Joined browsers not linked again since, by key, with when they joined: kept in zerod's home over restarts.
const WAITING: &str = "joined-waiting.json";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    Key,
    Ask,
}

/// The way message 1 says, its payload (plain in Noise XX's first message) after the 32-byte ephemeral key.
pub fn way(first: &[u8]) -> Option<Way> {
    match first.get(32..)? {
        b"zero join key v1" => Some(Way::Key),
        b"zero join ask v1" => Some(Way::Ask),
        _ => None,
    }
}

/// P's input: the handshake hash after message 2 under a label of its own, never the code's (the page's wasm never
/// gives it out).
pub fn proof_input(hash: [u8; 32]) -> [u8; 32] {
    Sha256::new().chain_update(b"zero join proof v1").chain_update(hash).finalize().into()
}

/// 3b's code: six digits of the handshake hash after message 3 under a label of its own. The first big-endian u32
/// below 4,294,000,000 (4,294 millions, so every code is as likely), mod a million. None when all eight are above
/// (about 1 in 10^29): the join fails, on both sides.
pub fn code(hash: [u8; 32]) -> Option<String> {
    let digest: [u8; 32] = Sha256::new().chain_update(b"zero join code v1").chain_update(hash).finalize().into();
    let n = digest.as_chunks::<4>().0.iter().map(|chunk| u32::from_be_bytes(*chunk)).find(|n| *n < 4_294_000_000)?;
    Some(format!("{:06}", n % 1_000_000))
}

/// Joins on this Mac: 3b's ask open (its id and code), when each ask or failed proof was, both under one cap, and the
/// joined browsers not linked again since.
#[derive(Default)]
pub struct Asks {
    open: Option<(String, String)>,
    asked: VecDeque<i64>,
    waiting: Option<BTreeMap<String, i64>>,
}

impl Asks {
    fn may_try(&mut self, now: i64) -> bool {
        self.asked.retain(|at| now - at < 3600);
        self.asked.len() < ASKS_AN_HOUR
    }

    fn may_ask(&mut self, now: i64) -> bool {
        self.may_try(now) && self.open.is_none()
    }

    /// The joined browsers waiting to link again, read from `home` the first time (the boot sweep's, main.rs). Each
    /// read is counted from then: a browser that joined just before zerod stopped (a reboot) has its 10 minutes with
    /// zerod up to come back, never swept at once.
    fn waiting(&mut self, home: &std::path::Path) -> &mut BTreeMap<String, i64> {
        self.waiting.get_or_insert_with(|| {
            let kept: BTreeMap<String, i64> =
                std::fs::read(home.join(WAITING)).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
            let now = crate::now();
            kept.into_iter().map(|(key, at)| (key, at.max(now))).collect()
        })
    }

    fn keep(&mut self, home: &std::path::Path) {
        let data = serde_json::to_vec(self.waiting(home)).unwrap_or_default();
        if let Err(error) = crate::integrations::write_private(&home.join(WAITING), &data) {
            eprintln!("zerod: couldn't keep the joined browsers waiting: {error}");
        }
    }
}

/// A known device linked again: a joined browser among them is no longer waiting.
pub fn seen(zerod: &Zerod, key: &str) {
    if !crate::own::isolated() {
        return;
    }
    let home = zerod.daemon.home();
    let mut joins = zerod.integrations.tunnel.joins.lock().unwrap();
    if joins.waiting(home).remove(key).is_some() {
        eprintln!("zerod: a joined browser linked again: {}…", key.chars().take(6).collect::<String>());
        joins.keep(home);
    }
}

/// The joined browsers not linked again yet, by key.
pub fn waiting_keys(zerod: &Zerod) -> Vec<String> {
    let mut joins = zerod.integrations.tunnel.joins.lock().unwrap();
    joins.waiting(zerod.daemon.home()).keys().cloned().collect()
}

/// Removes the joined browsers that never linked again within BACK_WITHIN of `now`, each with a note in the inbox.
/// Under the joins lock, as `seen` is: a browser linked again before its drop is kept, whatever the timing.
pub fn sweep(zerod: &Zerod, now: i64) {
    let home = zerod.daemon.home();
    let mut joins = zerod.integrations.tunnel.joins.lock().unwrap();
    let waiting = joins.waiting(home);
    let gone: Vec<String> = waiting.iter().filter(|(_, at)| now - **at >= BACK_WITHIN).map(|(key, _)| key.clone()).collect();
    if gone.is_empty() {
        return;
    }
    gone.iter().for_each(|key| _ = waiting.remove(key));
    eprintln!("zerod: {} joined browser(s) never linked again within {BACK_WITHIN} s: removing", gone.len());
    joins.keep(home);
    for key in gone {
        let Some(device) = zerod.integrations.devices.list().into_iter().find(|d| d.key == key) else { continue };
        // Removed, its live links close (devices' change).
        if zerod.integrations.remove_device(&key).is_err() {
            continue;
        }
        crate::account::removed(zerod, &device);
        let _ = zerod.notices.send("devices");
        let text = format!("{} never came back after joining this Mac, so Zero removed it.", device.name);
        zerod.inbox.note_security("A joined browser never came back", text);
    }
}

/// A browser past its handshake: its key and name, and what admits it (the Secret Key's endorsement, or 3b's code).
pub struct Joining {
    transport: Transport,
    device: String,
    name: String,
    by: By,
}

enum By {
    Key { endorsement: String },
    Ask { code: String },
}

/// The handshake as this Mac for a browser joining `way`. 3a: none without a Secret Key kept, or a proof that doesn't
/// check (counted in the hour's). 3b: none while an ask is open. Either: none once the hour's are used.
pub async fn shake(
    zerod: &Zerod, key: Key, way: Way, opening: &[u8], send: &mpsc::Sender<Vec<u8>>, frames: &mut mpsc::Receiver<Vec<u8>>,
) -> Option<Joining> {
    let joins = &zerod.integrations.tunnel.joins;
    let kept = match way {
        Way::Key if joins.lock().unwrap().may_try(crate::now()) => Some(kept_secret_key(zerod.daemon.home())?),
        Way::Key => return None,
        Way::Ask => joins.lock().unwrap().may_ask(crate::now()).then_some(None)?,
    };
    let machine = signing(zerod).ok()?;
    let network = machine.verifying_key().to_bytes();
    let noise = base64(&key.public());
    let mut handshake = Handshake::new(false, key);
    handshake.read(opening).ok()?;
    let record = sign(&machine, Context::JoinMachine, &network, &fields(&[&noise, &base64(opening.get(..32)?)]));
    let record = json!({"network": base64(&network), "machine": base64(&record)});
    send.send(handshake.write(record.to_string().as_bytes()).ok()?).await.ok()?;
    let after_second = handshake.hash();
    let third: Value = serde_json::from_slice(&handshake.read(&crate::tunnel::first_frame(frames).await?).ok()?).ok()?;
    let device = base64(&handshake.remote()?);
    let name = third["name"].as_str()?.to_string();
    let by = match kept {
        Some((admit, endorsement)) => {
            let body = fields(&[&base64(&proof_input(after_second)), &device, &name]);
            let proven = || {
                let admit: [u8; 32] = unbase64(&admit)?.try_into().ok()?;
                let proof: [u8; 64] = unbase64(third["proof"].as_str()?)?.try_into().ok()?;
                verify(&admit, Context::SecretKeyJoin, &network, &body, &proof).then_some(())
            };
            if proven().is_none() {
                joins.lock().unwrap().asked.push_back(crate::now());
                return None;
            }
            By::Key { endorsement }
        }
        None => By::Ask { code: code(handshake.hash())? },
    };
    Some(Joining { transport: handshake.split().ok()?, device, name, by })
}

/// A browser past its handshake admitted: saved at Work, with the first line to say. 3b waits for a member's answer
/// (5 minutes); the browser leaving withdraws its ask.
pub async fn admit(zerod: &Zerod, joining: Joining, frames: &mut mpsc::Receiver<Vec<u8>>) -> Option<(Transport, String, Value)> {
    let Joining { transport, device, name, by } = joining;
    let by_key = matches!(by, By::Key { .. });
    let name = crate::devices::plain_name(&name).unwrap_or_else(|| "Browser".into());
    let (line, how) = match by {
        By::Key { endorsement } => (json!({"joined": {"level": "work", "endorsement": endorsement}}), "by the Secret Key"),
        By::Ask { code } => {
            asked(zerod, &name, &code, frames).await?;
            (json!({"joined": {"level": "work"}}), "by a member's approval")
        }
    };
    let saving = Device {
        key: device.clone(),
        name,
        kind: Kind::Browser,
        level: Level::Work,
        added_at: 0,
        relay: None,
        mac: None,
        push: None,
        addresses: vec![],
        trusted: false,
        theirs: None,
        by_key,
        read_key: false,
        terminal: None,
        ssh: None,
        note: None,
    };
    let saved = zerod.integrations.save_device(saving).ok()?;
    eprintln!("zerod: a browser joined {how}: {}…", device.chars().take(6).collect::<String>());
    {
        let home = zerod.daemon.home();
        let mut joins = zerod.integrations.tunnel.joins.lock().unwrap();
        joins.waiting(home).insert(device.clone(), crate::now());
        joins.keep(home);
    }
    let _ = zerod.notices.send("devices");
    // A device added: its word stays in the inbox until someone dismisses it (Ask::security).
    let text = format!("{} joined this Mac at Work, {how}. Remove it in Devices if it wasn't you.", saved.name);
    zerod.inbox.note_security(JOINED, text);
    Some((transport, device, line))
}

/// 3b's ask, open until a member answers, it expires or the browser leaves: Some once admitted with `code`.
async fn asked(zerod: &Zerod, name: &str, code: &str, frames: &mut mpsc::Receiver<Vec<u8>>) -> Option<()> {
    let joins = &zerod.integrations.tunnel.joins;
    let agent = AgentIdentity { name: "Zero".into(), ..Default::default() };
    let mut ask = Ask::new(AskKind::Approve, TITLE, agent, ALLOW_WITHIN);
    ask.body = format!(
        "{name}, through the relay, asks to join this Mac at Work: it could then use this Mac as you do. Admit it only if \
         you are joining it yourself, by typing the code its page shows."
    );
    ask.options = vec!["Admit…".into(), "Refuse".into()];
    let mut events = zerod.inbox.subscribe();
    let id = {
        let mut joins = joins.lock().unwrap();
        let now = crate::now();
        if !joins.may_ask(now) {
            return None;
        }
        joins.asked.push_back(now);
        let id = zerod.inbox.create(ask, false).id;
        joins.open = Some((id.clone(), code.into()));
        id
    };
    let admitted = loop {
        if let Some(ask) = zerod.inbox.ask(&id).filter(|a| a.state.is_final()) {
            let typed = ask.answer.as_deref().unwrap_or_default().chars().filter(char::is_ascii_digit).collect::<String>();
            break ask.state == AskState::Answered && ask.choice == Some(0) && zerod.inbox.answered_here(&id) && typed == code;
        }
        tokio::select! {
            event = events.recv() => {
                if matches!(event, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
                    break false;
                }
            }
            frame = frames.recv() => {
                if frame.is_none() {
                    zerod.inbox.withdraw(&id, Some("The browser left"));
                    break false;
                }
            }
        }
    };
    joins.lock().unwrap().open = None;
    admitted.then_some(())
}

/// A member's Admit on a join ask without the code the browser's page shows: refused, the ask left open.
pub fn admits(zerod: &Zerod, ask: &str, option: usize, text: &str) -> Result<(), String> {
    let joins = zerod.integrations.tunnel.joins.lock().unwrap();
    let typed = text.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    match &joins.open {
        Some((open, code)) if open == ask && option == 0 && typed != *code => Err(NO_CODE.into()),
        _ => Ok(()),
    }
}
