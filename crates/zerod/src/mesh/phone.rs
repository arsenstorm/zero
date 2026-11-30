//! Phones as light members (build-dev/mesh/phase8.md): a phone is admitted to the network by an Admit op, holds no
//! log, signs no op but its record, and gets no secret. It reaches any Mac member through that Mac's relay socket,
//! told apart from the tunnel, a node link and a pairing by its first message's marker (tunnel.rs).
//!
//! The admission: the phone scanned the QR, which pins this Mac's mesh key (`mk`) and carries a phone code (`mc`).
//! Noise XX, the phone the initiator: ADMIT is its first message's payload; the second carries this network's id and
//! this Mac's record; the third the code, the phone's record (a phone's, signed under that id), its tunnel key and its
//! name. The code is spent first. Then the record must be a phone's whose X25519 key the handshake proved: this Mac
//! signs the Admit op, writes the phone's name and tunnel key as its own config ops, and answers with the network.
//!
//! The phone link: LINK as the first payload. Served only to a phone the network has now (`Node::phones`), and only
//! while this Mac is a member itself; the handshake's third message says nothing. Then the network, then the device
//! lines the tunnel serves, at a phone's grant (tunnel.rs). A removed phone is shown its removal, nothing else.

use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

use super::link::{Frames, first};
use super::links::{NAME, REACH, Reach};
use super::node::Node;
use super::{Identity, RECORD, admitting};
use crate::images::base64;
use crate::noise::{Handshake, Transport, pieces};

type Shared = Arc<Mutex<Node>>;

/// The admission's prologue and first payload.
pub const ADMIT: &[u8] = b"zero mesh phone v1";
/// The phone link's.
pub const LINK: &[u8] = b"zero mesh phone link v1";
/// A phone's name, at most: the Mac lists it.
const MOST_NAME: usize = 128;

pub const NOT_A_PHONE: &str = "that isn't a phone's admission";
pub const WRONG_CODE: &str = "the code is wrong, used or expired";
pub const NOT_THEIRS: &str = "the record isn't a phone's with the handshake's own key";
pub const NOT_A_MEMBER: &str = "not a member";
pub const TOLD_REMOVED: &str = "a removed phone, told so";
pub const CLOSED: &str = "the link closed";

/// Whether a conn's first frame is a phone's admission: an ephemeral key, then the marker.
pub fn admitting_phone(first: &[u8]) -> bool {
    first.get(32..) == Some(ADMIT)
}

/// Whether it's a phone's link.
pub fn linking_phone(first: &[u8]) -> bool {
    first.get(32..) == Some(LINK)
}

async fn third(frames: &mut mpsc::Receiver<Vec<u8>>) -> Result<Vec<u8>, &'static str> {
    first(frames).await.map_err(|_| CLOSED)
}

async fn say(send: &mpsc::Sender<Vec<u8>>, transport: &mut Transport, line: &Value) -> Result<(), &'static str> {
    for frame in pieces(line.to_string().as_bytes(), &mut transport.send).map_err(|_| CLOSED)? {
        send.send(frame).await.map_err(|_| CLOSED)?
    }
    Ok(())
}

/// The removals that count, of Macs only or of the phone `of` only, as a phone is shown them: each Remove op as it
/// travels, `[1, 3]`, the parents (a big-endian u16 count, then 32 bytes each), the author's signing key, the
/// target's, the author's Ed25519 signature over `context, id, body` (mesh.rs) under `id`, which comes with it. The
/// phone keeps one only if a Mac its roots reach signed it, and never uses a Mac one names (docs/mesh.md): never a
/// word unsigned.
pub fn removals(log: &super::log::Log) -> Vec<Value> {
    shown(log, |target| log.removed_members().iter().any(|m| m.signing == *target && !m.phone))
}

fn shown(log: &super::log::Log, which: impl Fn(&[u8; 32]) -> bool) -> Vec<Value> {
    (log.removals().into_iter())
        .filter(|(target, _, _)| which(target))
        .map(|(_, op, id)| json!({"op": base64(&op), "id": base64(&id)}))
        .collect()
}

/// What a phone is told on each link (and its admission): the Macs, with their mesh keys and where they're reached;
/// the ops that brought every Mac in (`Log::introductions`), which the phone takes a Mac by, never by the list; and
/// the Macs' removals, signed.
pub fn network(node: &Node) -> Value {
    let said = |m: &Identity, name: &str| node.config.get(&node.log, &super::config::machine_key(&m.signing, name));
    let members: Vec<Value> = (node.log.members().iter())
        .map(|m| {
            let reach = said(m, REACH).and_then(|r| serde_json::from_slice::<Reach>(&r).ok());
            json!({
                "machine": m.signing.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                "key": base64(&m.noise),
                "name": said(m, NAME).map(|n| String::from_utf8_lossy(&n).to_string()),
                "relay": reach.as_ref().map(|r| r.relay.clone()),
                "mac": reach.map(|r| r.mac),
            })
        })
        .collect();
    let ops: Vec<Value> = (node.log.introductions().into_iter()).map(|(op, id)| json!({"op": base64(&op), "id": base64(&id)})).collect();
    json!({"event": "network", "members": members, "ops": ops, "removals": removals(&node.log)})
}

/// A phone's admission, as this Mac: its first frame read already. `take_code` spends the code. The phone admitted.
pub async fn admit(
    node: &Shared, opening: &[u8], (send, mut frames): Frames, take_code: impl FnOnce(&str) -> bool, now: u64,
) -> Result<Identity, &'static str> {
    let (machine, parents, id) = {
        let node = node.lock().unwrap();
        if !node.log.members().contains(&node.identity()) {
            return Err(NOT_A_MEMBER);
        }
        let parents = node.log.heads();
        let id = node.log.id(&parents).map_err(|_| NOT_A_MEMBER)?;
        (node.machine().noise.clone(), parents, id)
    };
    let mut handshake = Handshake::with_prologue(false, machine, ADMIT);
    if opening.len() > 65535 || handshake.read(opening).map_err(|_| NOT_A_PHONE)? != ADMIT {
        return Err(NOT_A_PHONE);
    }
    let record = node.lock().unwrap().machine().identity(&id);
    send.send(handshake.write(&[&id[..], &record].concat()).map_err(|_| CLOSED)?).await.map_err(|_| CLOSED)?;
    let said = handshake.read(&third(&mut frames).await?).map_err(|_| CLOSED)?;
    if said.len() < 6 + RECORD + 32 || said.len() > 6 + RECORD + 32 + MOST_NAME {
        return Err(NOT_A_PHONE);
    }
    let (code, rest) = said.split_at(6);
    if !take_code(std::str::from_utf8(code).unwrap_or("")) {
        return Err(WRONG_CODE);
    }
    let (record, rest) = rest.split_at(RECORD);
    let (tunnel, name) = rest.split_at(32);
    let tunnel: [u8; 32] = tunnel.try_into().expect("32 bytes");
    let name = std::str::from_utf8(name).map_err(|_| NOT_A_PHONE)?;
    match admitting(&id, record, &handshake) {
        Ok((identity, _)) if identity.phone => {}
        _ => return Err(NOT_THEIRS),
    }
    let mut transport = handshake.split().map_err(|_| CLOSED)?;
    let (phone, told) = {
        let mut node = node.lock().unwrap();
        let phone = node.admit_phone(&parents, record, &handshake, name, &tunnel, now).map_err(|_| NOT_THEIRS)?;
        (phone, network(&node))
    };
    say(&send, &mut transport, &told).await?;
    Ok(phone)
}

/// A phone's link, as this Mac: its first frame read already. The phone, its transport and its frames, once the
/// handshake is done and it's a phone the network has now.
pub async fn answer(
    node: &Shared, opening: &[u8], (send, mut frames): Frames,
) -> Result<(Identity, Transport, mpsc::Receiver<Vec<u8>>), &'static str> {
    let machine = {
        let node = node.lock().unwrap();
        if !node.log.members().contains(&node.identity()) {
            return Err(NOT_A_MEMBER);
        }
        node.machine().noise.clone()
    };
    let mut handshake = Handshake::with_prologue(false, machine, LINK);
    if opening.len() > 65535 || handshake.read(opening).map_err(|_| NOT_A_PHONE)? != LINK {
        return Err(NOT_A_PHONE);
    }
    send.send(handshake.write(&[]).map_err(|_| CLOSED)?).await.map_err(|_| CLOSED)?;
    handshake.read(&third(&mut frames).await?).map_err(|_| CLOSED)?;
    let remote = handshake.remote().ok_or(CLOSED)?;
    let mut transport = handshake.split().map_err(|_| CLOSED)?;
    let (served, removed) = {
        let node = node.lock().unwrap();
        let served = node.phones().borrow().iter().find(|p| p.noise == remote).copied();
        let removed = node.log.removed_members().into_iter().find(|m| m.phone && m.noise == remote);
        (served, removed.map(|phone| shown(&node.log, |target| *target == phone.signing)))
    };
    if let Some(phone) = served {
        return Ok((phone, transport, frames));
    }
    // Its removal, signed: the phone drops its keys only for one a Mac it knows signed.
    if let Some(removals) = removed {
        let _ = say(&send, &mut transport, &json!({"event": "removed", "removals": removals})).await;
        return Err(TOLD_REMOVED);
    }
    Err(NOT_A_MEMBER)
}
