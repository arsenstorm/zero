//! Add machine (wiring phase 3): this machine's network and another's joined into one (mesh/pair.rs), both users
//! confirming the check code in Zero; and Remove machine. The app's own ops (server.rs's APP_ONLY): an agent can't
//! admit or remove a machine. `machines` says the members and the pairings waiting, public keys and names only; and
//! the machines linked zerod to zerod (`linked`), which `zero spawn --on`, `zero send` and `zero move` reach, mesh or none.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::mesh::Identity;
use crate::mesh::config::machine_key;
use crate::mesh::home::Pairing;
use crate::mesh::links::{NAME, REACH, Reach};
use crate::mesh::node::{Node, PHONE_NAME, PHONE_TUNNEL, phone_key};
use crate::mesh::pair::{self, CODE_LIFE, Paired};
use crate::server::Zerod;
use crate::tunnel::Invite;

type Shared = Arc<Mutex<Node>>;

const ENDED: &str = "That pairing has ended: it was cancelled, or took longer than five minutes";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// An Add machine link: a pair link (tunnel.rs's `Invite`) with this machine's mesh key and `kind=machine`. Never a
/// device's: `pairWith` refuses it, and an older Zero's tunnel pairing pins the mesh key, which no tunnel proves.
pub fn is_machine(link: &str) -> bool {
    link.trim().strip_prefix("zero://pair?").is_some_and(|query| query.split('&').any(|field| field == "kind=machine"))
}

pub async fn op(zerod: &Zerod, op: &str, args: Value) -> Result<Value, String> {
    match op {
        "machines" => {
            let mut said = status(zerod);
            said["linked"] = json!(crate::federation::machines(zerod));
            Ok(said)
        }
        "machineInvite" => invite(zerod),
        "machineTake" => take(zerod, &args).await,
        "machineConfirm" => confirm(zerod, &args).await,
        "machineRemove" => remove(zerod, &args),
        other => Err(format!("Unknown op {other}")),
    }
}

fn linking(zerod: &Zerod) -> Result<Shared, String> {
    zerod.mesh.linking().ok_or_else(|| "This Mac's mesh links are off, or its mesh didn't open: `zero mesh` says why".into())
}

/// This machine's own config ops, its reach among them: what the other dials it by once both have joined.
fn own(node: &Shared) -> Result<(), String> {
    let node = node.lock().unwrap();
    let reach = machine_key(&node.identity().signing, REACH);
    node.config
        .get(&node.log, &reach)
        .map(|_| ())
        .ok_or_else(|| "This Mac doesn't know where it's reached yet: its tunnel needs a relay".into())
}

/// This machine's name as the other machines see it: what it says of itself on the mesh (links.rs say_where), else
/// (no mesh, or not said yet) the name it says there, its Mac's.
pub fn own_name(zerod: &Zerod) -> String {
    let said = zerod.mesh.node().and_then(|node| {
        let node = node.lock().unwrap();
        let me = node.identity();
        node.config.get(&node.log, &machine_key(&me.signing, NAME)).map(|n| String::from_utf8_lossy(&n).to_string())
    });
    said.unwrap_or_else(crate::tunnel::mac_name)
}

fn status(zerod: &Zerod) -> Value {
    let Some(node) = zerod.mesh.node() else { return json!({"members": [], "pairings": []}) };
    let node = node.lock().unwrap();
    let (me, linked) = (node.identity(), node.linked());
    let said = |m: &Identity, name: &str| node.config.get(&node.log, &machine_key(&m.signing, name));
    let members: Vec<Value> = node
        .log
        .members()
        .iter()
        .map(|m| {
            json!({
                "machine": hex(&m.signing),
                "name": said(m, NAME).map(|n| String::from_utf8_lossy(&n).to_string()),
                "me": *m == me,
                "linked": linked.contains(m),
                // Its tunnel Mac id, as a device paired the old way has it: the app's one row for both.
                "mac": said(m, REACH).and_then(|r| serde_json::from_slice::<Reach>(&r).ok()).map(|r| r.mac),
                "kind": "mac",
            })
        })
        .collect();
    // The phones served (none with mesh.phones off): Connected when linked here or to a member this Mac hears from.
    let connected = node.connected_phones();
    let phone = |p: &Identity, name: &str| node.config.get(&node.log, &phone_key(&p.signing, name));
    let served = node.phones().borrow().clone();
    let phones = served.iter().map(|p| {
        json!({
            "machine": hex(&p.signing),
            "name": phone(p, PHONE_NAME).map(|n| String::from_utf8_lossy(&n).to_string()),
            "me": false,
            "linked": connected.contains(p),
            "mac": null,
            "kind": "phone",
            // Its tunnel key, as its old pairing has it: the app's one row for both.
            "device": phone(p, PHONE_TUNNEL).map(|k| crate::images::base64(&k)),
        })
    });
    let members: Vec<Value> = members.into_iter().chain(phones).collect();
    let pairings: Vec<Value> = zerod
        .mesh
        .pairings
        .lock()
        .unwrap()
        .iter()
        .map(|(id, p)| json!({"pairing": id, "check": p.check, "machine": hex(&p.them.signing)}))
        .collect();
    json!({"members": members, "pairings": pairings})
}

fn invite(zerod: &Zerod) -> Result<Value, String> {
    let node = linking(zerod)?;
    own(&node)?;
    let keys = zerod.integrations.tunnel.keys().filter(|k| !k.relay.is_empty()).ok_or("Zero's tunnel has no relay on this Mac")?;
    let code = zerod.mesh.codes.lock().unwrap().offer(pair::Purpose::Mac, crate::now());
    let invite = Invite { relay: keys.relay, mac: keys.mac, key: node.lock().unwrap().identity().noise, code: code.clone() };
    Ok(json!({"link": format!("{}&kind=machine", invite.link()), "code": code, "until": crate::now() + CODE_LIFE}))
}

/// This machine takes another's invite: dialed through its relay, and the pairing left for both users to confirm
/// the check code (machineConfirm). Its id and the check code.
async fn take(zerod: &Zerod, args: &Value) -> Result<Value, String> {
    let link = args["link"].as_str().unwrap_or("");
    let invite = Invite::parse(link)
        .filter(|_| is_machine(link))
        .ok_or("That isn't an Add machine link: copy it from the other Mac's Add machine")?;
    let node = linking(zerod)?;
    own(&node)?;
    let ((machine, log, config), linked) = {
        let node = node.lock().unwrap();
        (node.for_pairing(), node.linked())
    };
    if invite.key == machine.noise.public() {
        return Err("That's this Mac's own invite".into());
    }
    // A member not linked may be one a pairing cut short left out on its side: pairing again mends it (pair.rs).
    if linked.iter().any(|m| m.noise == invite.key) {
        return Err("That machine is in this Mac's network already, and linked".into());
    }
    let frames = crate::tunnel::relay_frames(&invite.relay, &invite.mac).await?;
    let (filed, filing) = oneshot::channel();
    let filed = Arc::new(Mutex::new(Some(filed)));
    let zerod = zerod.clone();
    tokio::spawn(async move {
        let (ending, ended) = oneshot::channel();
        let id = Arc::new(Mutex::new(None));
        let asked = ask(&zerod, &id, ended, Some(filed.clone()));
        let paired = pair::take(&machine, &log, &config, &invite.key, &invite.code, asked, frames).await;
        if let Some(filed) = filed.lock().unwrap().take() {
            let _ = filed.send(Err(paired.as_ref().err().map_or(ENDED, |e| e).to_string()));
        }
        finish(&zerod, &node, &id, paired, ending)
    });
    filing.await.map_err(|_| ENDED)?.map_err(|e| format!("The other Mac didn't pair: {e}"))
}

/// The giver's side: a pairing's first frame, read from a conn on this Mac's socket (tunnel.rs), while a code is on
/// offer. `past` once the code is spent.
pub async fn give(zerod: &Zerod, node: Shared, opening: &[u8], frames: crate::mesh::link::Frames, past: impl FnOnce()) {
    let (machine, log, config) = node.lock().unwrap().for_pairing();
    let (ending, ended) = oneshot::channel();
    let id = Arc::new(Mutex::new(None));
    let spend = |code: &str| {
        past();
        zerod.mesh.codes.lock().unwrap().take(code, crate::now(), pair::Purpose::Mac)
    };
    let paired = pair::give_after(&machine, &log, &config, spend, ask(zerod, &id, ended, None), opening, frames).await;
    finish(zerod, &node, &id, paired, ending)
}

type Filed = Arc<Mutex<Option<oneshot::Sender<Result<Value, String>>>>>;

/// The confirm step (pair.rs): the pairing filed under a new id for the user's word (machineConfirm), told to the
/// app and, for the taker, to its op; then the word, or no in time.
fn ask(
    zerod: &Zerod, id: &Arc<Mutex<Option<String>>>, ended: oneshot::Receiver<Result<(), String>>, filed: Option<Filed>,
) -> impl FnOnce(String, Identity) -> std::pin::Pin<Box<dyn Future<Output = bool> + Send>> {
    let (zerod, id) = (zerod.clone(), id.clone());
    move |check, them| {
        let pairing = hex(&crate::noise::random::<6>());
        let (decide, decided) = oneshot::channel();
        let filing = Pairing { check: check.clone(), them, decide: Some(decide), ended: Some(ended) };
        zerod.mesh.pairings.lock().unwrap().insert(pairing.clone(), filing);
        *id.lock().unwrap() = Some(pairing.clone());
        let _ = zerod.notices.send("machines");
        if let Some(filed) = filed.and_then(|f| f.lock().unwrap().take()) {
            let _ = filed.send(Ok(json!({"pairing": pairing, "check": check, "machine": hex(&them.signing)})));
        }
        Box::pin(async move { decided.await.unwrap_or(false) })
    }
}

/// A pairing's end, either side: what it gave taken in one save (node.rs's `join`), its filing gone, and the end
/// told to whoever gave the word.
fn finish(
    zerod: &Zerod, node: &Shared, id: &Mutex<Option<String>>, paired: Result<Paired, &'static str>,
    ending: oneshot::Sender<Result<(), String>>,
) {
    if let Some(id) = id.lock().unwrap().take() {
        zerod.mesh.pairings.lock().unwrap().remove(&id);
    }
    let ended = paired.map_err(String::from).and_then(|paired| node.lock().unwrap().join(&paired).map_err(|e| format!("{e:?}")));
    let _ = zerod.notices.send("machines");
    let _ = ending.send(ended);
}

/// The user's word on a pairing: yes or no, then its end.
async fn confirm(zerod: &Zerod, args: &Value) -> Result<Value, String> {
    let id = args["pairing"].as_str().unwrap_or("");
    let (decide, ended) = {
        let mut pairings = zerod.mesh.pairings.lock().unwrap();
        let pairing = pairings.get_mut(id).ok_or(ENDED)?;
        (pairing.decide.take().ok_or(ENDED)?, pairing.ended.take().ok_or(ENDED)?)
    };
    decide.send(args["ok"] == true).map_err(|_| ENDED)?;
    ended.await.map_err(|_| ENDED)?.map_err(|e| format!("Not added: {e}"))?;
    Ok(status(zerod))
}

fn remove(zerod: &Zerod, args: &Value) -> Result<Value, String> {
    let node = zerod.mesh.node().ok_or("This Mac's mesh didn't open: `zero mesh` says why")?;
    let machine = args["machine"].as_str().unwrap_or("");
    let whom = {
        let node = node.lock().unwrap();
        let whom = (node.log.members().into_iter().chain(node.log.phones()))
            .find(|m| hex(&m.signing) == machine)
            .ok_or("That machine isn't in this Mac's network")?;
        if whom == node.identity() {
            return Err("This Mac can't remove itself: remove it from another".into());
        }
        whom
    };
    node.lock().unwrap().remove(&whom.signing, crate::now_ms() as u64).map_err(|e| format!("{e:?}"))?;
    let _ = zerod.notices.send("machines");
    Ok(status(zerod))
}
