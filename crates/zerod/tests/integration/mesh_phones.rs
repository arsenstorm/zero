//! Phones as network members (build-dev/mesh/phase8.md): a phone's record says it's a phone (its first byte), so it
//! never counts as a Mac. A phone signs only its record: every op it signs is refused. Only fake secrets.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use zerod::images::{base64, unbase64};
use zerod::mesh::config::{Config, Write};
use zerod::mesh::home::Mesh;
use zerod::mesh::log::{Log, NOT_A_MEMBER, PHONE_OP, Refused};
use zerod::mesh::pair::{Codes, Purpose};
use zerod::mesh::phone;
use zerod::mesh::{Context, Identity, Machine, MeshId, RECORD, sign};
use zerod::noise::{Handshake, Key};
use zerod::tunnel::Invite;

use crate::common::temp_dir;
use crate::mesh_log::{admission, copy, keys, network, of, shake, sync};
use crate::mesh_machines::{confirm, count, invite, machines, take, until};
use crate::mesh_wired::{Shared, mesh_host_with, nodes, seeds};
use crate::tunnel::{Phone, Relay, call, relay, relay_conn};

/// A phone's record in `mesh`, as the phone app makes it: its two keys, signed by its signing key, the kind byte a
/// phone's.
pub(crate) fn phone_record(phone: &Machine, mesh: &MeshId) -> Vec<u8> {
    let body = Identity { phone: true, ..phone.public() }.body();
    [&body[..], &sign(&phone.signing, Context::Identity, mesh, &body)].concat()
}

/// `phone` admitted by `by` after the log's heads, its record signed under their id, over their handshake.
pub(crate) fn admit_phone(log: &mut Log, by: &Machine, phone: &Machine) -> Vec<u8> {
    let heads = log.heads();
    let record = phone_record(phone, &log.id(&heads).unwrap());
    let (_, admitter) = shake(phone, by);
    let op = log.admit(by, &heads, &record, &admitter).unwrap();
    log.add(&op).unwrap();
    op
}

fn phones(log: &Log) -> std::collections::BTreeSet<[u8; 32]> {
    log.phones().iter().map(|p| p.signing).collect()
}

#[test]
fn a_phone_record_opens_only_as_a_phones() {
    let (phone, mesh) = (Machine::random(), [3; 32]);
    let record = phone_record(&phone, &mesh);
    assert_eq!(record.len(), RECORD);
    let opened = Identity::open_member(&mesh, &record).unwrap();
    assert!(opened.phone);
    assert_eq!((opened.signing, opened.noise), (phone.public().signing, phone.public().noise));
    // The check every build before phase 8 makes, and every Mac's pairing still does: a phone's is refused.
    assert!(Identity::open(&mesh, &record).is_err());
    assert!(!Identity::open_member(&mesh, &phone.identity(&mesh)).unwrap().phone);
    for at in 0..RECORD {
        let mut bad = record.clone();
        bad[at] ^= 1;
        assert!(Identity::open_member(&mesh, &bad).is_err(), "byte {at} changed and it still opened");
    }
    let mut other = record.clone();
    other[0] = 3;
    assert!(Identity::open_member(&mesh, &other).is_err(), "an unknown kind");
}

#[test]
fn a_phone_admitted_is_a_phone_and_never_a_member() {
    let (a, b, phone) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b]);
    admit_phone(&mut log, &a, &phone);
    assert_eq!(keys(&log), of(&[&a, &b]));
    assert_eq!(phones(&log), of(&[&phone]));
    assert!(log.phones().iter().all(|p| p.phone));
    let mut elsewhere = Log::new(log.ops().next().unwrap()).unwrap();
    sync(&mut elsewhere, &log);
    assert_eq!((keys(&elsewhere), phones(&elsewhere)), (of(&[&a, &b]), of(&[&phone])));
    // Nothing it signs is a member's: no config op.
    assert_eq!(log.member_at(&log.heads(), &phone.public().signing), Ok(None));
    assert_eq!(Config::default().write(&phone, &log, Write::Set, "theme", b"phone", 1).err(), Some(Refused::Invalid(NOT_A_MEMBER)));
}

#[test]
fn every_op_a_phone_signs_is_refused() {
    let (a, b, phone, z) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b]);
    admit_phone(&mut log, &a, &phone);
    assert_eq!(log.add(&admission(&log, &phone, &log.heads(), &z)), Err(Refused::Invalid(PHONE_OP)));
    let removal = log.remove(&phone, &log.heads(), &b.public().signing).unwrap();
    assert_eq!(log.add(&removal), Err(Refused::Invalid(PHONE_OP)));
    // A join with a phone as one of its two signers.
    let x = Machine::random();
    let theirs = network(&[&x]);
    let mut both = copy(&log);
    sync(&mut both, &theirs);
    let (at_phone, at_x) = shake(&phone, &x);
    let body = Log::join_body(&log.heads(), &theirs.heads(), &phone.public().signing, &x.public().signing, &at_phone).unwrap();
    let (taker, giver) = (both.sign_join(&phone, &body, &at_phone).unwrap(), both.sign_join(&x, &body, &at_x).unwrap());
    assert_eq!(both.add(&Log::join(&body, &taker, &giver)), Err(Refused::Invalid(PHONE_OP)));
    assert_eq!((keys(&log), phones(&log)), (of(&[&a, &b]), of(&[&phone])));
}

#[test]
fn a_member_removes_a_phone_and_it_is_told_nothing_on_the_node_link() {
    let (a, b, phone) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b]);
    admit_phone(&mut log, &a, &phone);
    let removal = log.remove(&b, &log.heads(), &phone.public().signing).unwrap();
    log.add(&removal).unwrap();
    assert!(phones(&log).is_empty());
    assert_eq!(keys(&log), of(&[&a, &b]));
    assert_eq!(log.removal(&phone.public().noise), None);
    assert_eq!(log.removed_members().iter().map(|p| (p.signing, p.phone)).collect::<Vec<_>>(), vec![(phone.public().signing, true)]);
}

/// The same two keys admitted as a Mac on one branch and as a phone on another: two records with one signing key,
/// so neither is anything.
#[test]
fn one_keys_as_a_mac_and_as_a_phone_are_neither() {
    let (a, b, both) = (Machine::random(), Machine::random(), Machine::random());
    let base = network(&[&a, &b]);
    let mut as_mac = copy(&base);
    as_mac.add(&admission(&base, &a, &base.heads(), &both)).unwrap();
    let mut as_phone = copy(&base);
    admit_phone(&mut as_phone, &b, &both);
    sync(&mut as_mac, &as_phone);
    assert_eq!((keys(&as_mac), phones(&as_mac)), (of(&[&a, &b]), Default::default()));
}

/// A build before phase 8 refuses a phone's admission (its record check is `Identity::open`), and so every op after
/// it, which names it: such a Mac falls behind its network for good. So every Mac takes this build first.
#[test]
fn a_build_before_phones_refuses_the_admission_and_every_op_after_it() {
    let (a, b, phone) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b]);
    let before = copy(&log);
    let admitted = admit_phone(&mut log, &a, &phone);
    let record = phone_record(&phone, &before.id(&before.heads()).unwrap());
    assert!(Identity::open(&before.id(&before.heads()).unwrap(), &record).is_err());
    assert!(admitted.windows(RECORD).any(|w| w == record.as_slice()));
    let after = log.remove(&a, &log.heads(), &b.public().signing).unwrap();
    let mut old = copy(&before);
    assert_eq!(old.add(&after), Err(Refused::ParentsMissing));
}

/// A code pairs only what it was offered for: the Mac link copied from Add device admits no phone (with no check code
/// on either side), and the phone's QR code pairs no Mac. Five wrong tries, of either, burn every code on offer.
#[test]
fn a_code_pairs_only_what_it_was_offered_for() {
    let mut codes = Codes::default();
    let (mac, phone) = (codes.offer(Purpose::Mac, 1000), codes.offer(Purpose::Phone, 1000));
    assert!(codes.offering(1001, Purpose::Mac) && codes.offering(1001, Purpose::Phone));
    assert!(!codes.take(&mac, 1001, Purpose::Phone), "a Mac's code admitted a phone");
    assert!(!codes.take(&phone, 1001, Purpose::Mac), "a phone's code paired a Mac");
    assert!(codes.take(&mac, 1001, Purpose::Mac) && codes.take(&phone, 1001, Purpose::Phone));
    assert!(!codes.offering(1001, Purpose::Phone), "spent");
    let mut codes = Codes::default();
    let (mac, phone) = (codes.offer(Purpose::Mac, 2000), codes.offer(Purpose::Phone, 2000));
    assert!(!codes.offering(1000 + 2000 + 300, Purpose::Mac), "five minutes, then gone");
    for _ in 0..5 {
        assert!(!codes.take("nope", 2001, Purpose::Phone));
    }
    assert!(!codes.take(&mac, 2001, Purpose::Mac) && !codes.take(&phone, 2001, Purpose::Phone));
}

// The phone on the socket: a fake phone app, as phase8.md says the new app does, on a real relay host.

/// A zerod with a network of `of` machines (the first its own: the rest never run, so they never say their build),
/// `mesh.phones` as given, once it has said where it's reached.
async fn phones_host(relay: &Relay, mac: &str, of: usize, phones: bool) -> (PathBuf, Shared) {
    let node = nodes(mac, &seeds(of)).remove(0);
    let (socket, _, shared, _) = mesh_host_with(&temp_dir(mac), relay, mac, Mesh::with(node).phones(phones)).await;
    until(&socket, |s| s["members"].as_array().unwrap().iter().any(|m| m["me"] == true && m["mac"].is_string())).await;
    (socket, shared)
}

/// The QR's link: the tunnel's four items, and the mesh's two (`mk`, `mc`) when the mesh takes phones.
struct Qr {
    mac: String,
    mk: Option<[u8; 32]>,
    mc: Option<String>,
}

fn field(link: &str, name: &str) -> Option<String> {
    link.split(['?', '&'])
        .find_map(|f| f.strip_prefix(&format!("{name}=")))
        .map(|v| v.replace("%2B", "+").replace("%2F", "/").replace("%3D", "="))
}

async fn scan_code(socket: &Path) -> Qr {
    let link = call(socket, json!({"op": "pairCode", "args": {"level": "work"}})).await.unwrap()["link"].as_str().unwrap().to_string();
    assert!(Invite::parse(&link).is_some(), "an older phone app still reads it: {link}");
    Qr {
        mac: field(&link, "mac").unwrap(),
        mk: field(&link, "mk").map(|k| unbase64(&k).unwrap().try_into().unwrap()),
        mc: field(&link, "mc"),
    }
}

/// A phone app: its mesh keys (its own, apart from its tunnel key), every Mac it has heard of (signing key to mesh
/// key), and every removal it was shown that a Mac it knows signed: the rule phase8.md gives the app. It never deletes
/// on one claim: a Mac any claim names is never dialed or used, and with none left it's no longer in the network.
struct FakePhone {
    machine: Machine,
    tunnel: Key,
    known: BTreeMap<[u8; 32], [u8; 32]>,
    claims: BTreeSet<([u8; 32], [u8; 32])>,
}

const NAME: &str = "iPhone 17 Pro";

/// A Remove op, as a phone checks it without the log: `[1, 3]`, the parents (a count, then 32 bytes each), the
/// author's signing key, the target's; the author's signature over all that under `id`. The author and the target,
/// for one by a Mac in `known` that checks; none otherwise.
fn claim(known: &BTreeMap<[u8; 32], [u8; 32]>, op: &[u8], id: &MeshId) -> Option<([u8; 32], [u8; 32])> {
    let (body, signature) = op.split_at(op.len().checked_sub(64)?);
    let count = u16::from_be_bytes(body.get(2..4)?.try_into().ok()?) as usize;
    if body[..2] != [1, 3] || body.len() != 4 + 32 * count + 64 {
        return None;
    }
    let author: [u8; 32] = body[body.len() - 64..body.len() - 32].try_into().ok()?;
    let target: [u8; 32] = body[body.len() - 32..].try_into().ok()?;
    let checks = zerod::mesh::verify(&author, Context::Op, id, body, signature.try_into().ok()?);
    (known.contains_key(&author) && checks).then_some((author, target))
}

impl FakePhone {
    fn new() -> FakePhone {
        FakePhone::with(Machine::random(), Key::random())
    }

    fn with(machine: Machine, tunnel: Key) -> FakePhone {
        FakePhone { machine, tunnel, known: BTreeMap::new(), claims: BTreeSet::new() }
    }

    /// The Macs it would dial: those it knows that no claim names.
    fn usable(&self) -> BTreeSet<[u8; 32]> {
        self.known.iter().filter(|(signing, _)| !self.claims.iter().any(|(_, t)| t == *signing)).map(|(_, noise)| *noise).collect()
    }

    /// Whether it's no longer in the network: a claim names it, or no Mac it knows is left.
    fn out(&self) -> bool {
        self.claims.iter().any(|(_, t)| *t == self.machine.public().signing) || self.usable().is_empty()
    }

    /// A network event, or a removal: the Macs added to those it knows, then each removal shown kept if it checks.
    fn hear(&mut self, said: &Value) {
        for member in said["members"].as_array().into_iter().flatten() {
            let signing = unhex(member["machine"].as_str().unwrap());
            self.known.insert(signing, unbase64(member["key"].as_str().unwrap()).unwrap().try_into().unwrap());
        }
        for removal in said["removals"].as_array().into_iter().flatten() {
            let (op, id) = (unbase64(removal["op"].as_str().unwrap()).unwrap(), unbase64(removal["id"].as_str().unwrap()).unwrap());
            if let Some(claim) = id.try_into().ok().and_then(|id: MeshId| claim(&self.known, &op, &id)) {
                self.claims.insert(claim);
            }
        }
    }

    /// The admission, as the phone: the Mac pinned to `mk`, its record checked against the handshake, then `code`,
    /// the record `record` makes for the network's id, the tunnel key and the name. The Mac's answer (the network)
    /// or None once it closed.
    async fn scan_with(
        &self, relay: &Relay, mac: &str, mk: [u8; 32], code: &str, record: impl FnOnce(&MeshId) -> Vec<u8>,
    ) -> Option<Value> {
        let (send, mut frames) = relay_conn(relay, mac).await?;
        let mut handshake = Handshake::with_prologue(true, self.machine.noise.clone(), phone::ADMIT);
        send.send(handshake.write(phone::ADMIT).unwrap()).ok()?;
        let said = handshake.read(&next(&mut frames).await?).ok()?;
        assert_eq!(handshake.remote(), Some(mk), "the Mac in the QR");
        let id: MeshId = said[..32].try_into().unwrap();
        assert_eq!(Identity::open(&id, &said[32..]).unwrap().noise, mk, "the Mac's record is the handshake's");
        let third = [code.as_bytes(), &record(&id), &self.tunnel.public(), NAME.as_bytes()].concat();
        send.send(handshake.write(&third).unwrap()).ok()?;
        Phone::new(send, frames, handshake.split().unwrap()).line().await
    }

    async fn scan(&mut self, relay: &Relay, qr: &Qr) -> Option<Value> {
        let machine = &self.machine;
        let network = self.scan_with(relay, &qr.mac, qr.mk.unwrap(), qr.mc.as_deref().unwrap(), |id| phone_record(machine, id)).await;
        if let Some(network) = &network {
            self.hear(network)
        }
        network
    }

    /// The phone link to the member `mk` at `mac`: its first line (the network, or this phone's removal), heard, and
    /// the link. Err("refused") for a Mac a claim names: the phone says nothing after its answer. Err("closed") when
    /// the Mac closed first.
    async fn link(&mut self, relay: &Relay, mac: &str, mk: [u8; 32]) -> Result<(Value, Phone), &'static str> {
        let (send, mut frames) = relay_conn(relay, mac).await.ok_or("closed")?;
        let mut handshake = Handshake::with_prologue(true, self.machine.noise.clone(), phone::LINK);
        send.send(handshake.write(phone::LINK).unwrap()).map_err(|_| "closed")?;
        handshake.read(&next(&mut frames).await.ok_or("closed")?).map_err(|_| "closed")?;
        assert_eq!(handshake.remote(), Some(mk));
        if self.known.values().any(|noise| *noise == mk) && !self.usable().contains(&mk) {
            return Err("refused");
        }
        send.send(handshake.write(&[]).unwrap()).map_err(|_| "closed")?;
        let mut link = Phone::new(send, frames, handshake.split().unwrap());
        let first = link.line().await.ok_or("closed")?;
        self.hear(&first);
        Ok((first, link))
    }
}

async fn next(frames: &mut tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>) -> Option<Vec<u8>> {
    tokio::time::timeout(Duration::from_secs(10), frames.recv()).await.ok().flatten()
}

fn phone_rows(status: &Value) -> Vec<Value> {
    status["members"].as_array().unwrap().iter().filter(|m| m["kind"] == "phone").cloned().collect()
}

#[tokio::test]
async fn a_phone_scans_the_qr_and_is_a_member() {
    let relay = relay().await;
    let (a, at_a) = phones_host(&relay, "phones-scan-a", 1, true).await;
    let qr = scan_code(&a).await;
    let me = at_a.lock().unwrap().identity();
    assert_eq!(qr.mk, Some(me.noise));
    let mut phone = FakePhone::new();
    let network = phone.scan(&relay, &qr).await.expect("admitted");
    assert_eq!(network["event"], "network");
    let members = network["members"].as_array().unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!((members[0]["key"].as_str(), members[0]["mac"].as_str()), (Some(base64(&me.noise).as_str()), Some("phones-scan-a")));
    assert_eq!(network["removals"], json!([]));
    let rows = phone_rows(&machines(&a).await);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((rows[0]["name"].as_str(), rows[0]["linked"].as_bool()), (Some(NAME), Some(false)));
    assert_eq!(rows[0]["device"].as_str(), Some(base64(&phone.tunnel.public()).as_str()), "its old pairing's key, for one row");
    assert_eq!(rows[0]["machine"].as_str().unwrap(), hex(&phone.machine.public().signing));
    let node = at_a.lock().unwrap();
    assert_eq!(node.log.phones().len(), 1);
    assert_eq!(node.log.members().len(), 1, "a phone is never a Mac");
}

#[tokio::test]
async fn an_admission_refuses_a_wrong_code_a_macs_code_and_a_record_not_the_phones() {
    let relay = relay().await;
    let (a, at_a) = phones_host(&relay, "phones-refuse-a", 1, true).await;
    let qr = scan_code(&a).await;
    let (mac, mk, mut phone) = (qr.mac.clone(), qr.mk.unwrap(), FakePhone::new());
    let right = qr.mc.clone().unwrap();
    let wrong = if right == "000000" { "111111" } else { "000000" };
    let own = |id: &MeshId| phone_record(&phone.machine, id);
    assert_eq!(phone.scan_with(&relay, &mac, mk, wrong, own).await, None);
    // Add device's Mac link: a code for a Mac, never a phone's.
    let mac_code = field(&invite(&a).await, "code").unwrap();
    assert_eq!(phone.scan_with(&relay, &mac, mk, &mac_code, own).await, None);
    // A Mac's record with the phone's code: it would be a full member with no check code.
    assert_eq!(phone.scan_with(&relay, &mac, mk, &right, |id| phone.machine.identity(id)).await, None);
    // A phone record of other keys than the handshake's.
    let other = Machine::random();
    assert_eq!(phone.scan_with(&relay, &mac, mk, &scan_code(&a).await.mc.unwrap(), |id| phone_record(&other, id)).await, None);
    {
        let node = at_a.lock().unwrap();
        assert_eq!((node.log.members().len(), node.log.phones().len()), (1, 0));
    }
    // Five wrong tries burn every code on offer.
    let fresh = scan_code(&a).await.mc.unwrap();
    for _ in 0..5 {
        assert_eq!(phone.scan_with(&relay, &mac, mk, wrong, own).await, None);
    }
    assert_eq!(phone.scan_with(&relay, &mac, mk, &fresh, own).await, None);
    assert!(phone.scan(&relay, &scan_code(&a).await).await.is_some(), "a new code admits it");
}

#[tokio::test]
async fn a_phone_link_is_served_at_the_phones_grant_and_never_as_a_node() {
    let relay = relay().await;
    let (a, _) = phones_host(&relay, "phones-grant-a", 1, true).await;
    let qr = scan_code(&a).await;
    let mut phone = FakePhone::new();
    phone.scan(&relay, &qr).await.unwrap();
    let (first, mut link) = phone.link(&relay, &qr.mac, qr.mk.unwrap()).await.unwrap();
    assert_eq!(first["event"], "network");
    assert!(link.call(json!({"op": "signIns"})).await.is_ok(), "the phone's grant");
    let refused = link.call(json!({"op": "configure", "args": {}})).await.unwrap_err();
    assert!(refused.contains("isn't open"), "{refused}");
    until(&a, |s| phone_rows(s).first().is_some_and(|p| p["linked"] == true)).await;
    drop(link);
    until(&a, |s| phone_rows(s).first().is_some_and(|p| p["linked"] == false)).await;
    // The node link's marker, from the phone's key: closed, nothing said.
    let (send, mut frames) = relay_conn(&relay, &qr.mac).await.unwrap();
    let mut handshake = Handshake::with_prologue(true, phone.machine.noise.clone(), zerod::mesh::link::PROLOGUE);
    send.send(handshake.write(zerod::mesh::link::PROLOGUE).unwrap()).unwrap();
    handshake.read(&next(&mut frames).await.unwrap()).unwrap();
    send.send(handshake.write(&[]).unwrap()).unwrap();
    assert_eq!(next(&mut frames).await, None);
}

#[tokio::test]
async fn with_the_switch_off_or_a_mac_on_an_older_build_no_phone_is_admitted_or_served() {
    let relay = relay().await;
    let (off, _) = phones_host(&relay, "phones-off-a", 1, false).await;
    let (on, _) = phones_host(&relay, "phones-on-a", 1, true).await;
    let admitted = scan_code(&on).await;
    let mut phone = FakePhone::new();
    phone.scan(&relay, &admitted).await.unwrap();
    let qr_off = scan_code(&off).await;
    assert!(qr_off.mk.is_none() && qr_off.mc.is_none(), "the old four items");
    let mesh = call(&off, json!({"op": "mesh"})).await.unwrap();
    assert_eq!(mesh["phones"]["on"], false);
    // Both markers closed, nothing said: the admission (with a code that's real elsewhere) and the link.
    let mk = call(&off, json!({"op": "mesh"})).await.unwrap()["identity"]["noise"].as_str().map(unhex).unwrap();
    assert_eq!(phone.scan_with(&relay, &qr_off.mac, mk, "123456", |id| phone_record(&phone.machine, id)).await, None);
    assert!(phone.link(&relay, &qr_off.mac, mk).await.is_err());
    // A member that never said it runs this build: the switch stays off, and says why.
    let (older, _) = phones_host(&relay, "phones-older-a", 2, true).await;
    let mesh = call(&older, json!({"op": "mesh"})).await.unwrap();
    assert_eq!(mesh["phones"]["on"], false, "{mesh}");
    assert!(mesh["phones"]["why"].as_str().unwrap().contains("older"), "{mesh}");
    assert!(scan_code(&older).await.mk.is_none());
}

fn unhex(text: &str) -> [u8; 32] {
    (0..32).map(|at| u8::from_str_radix(&text[2 * at..2 * at + 2], 16).unwrap()).collect::<Vec<_>>().try_into().unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Two Macs, one network, each with phones on: a, b, and their nodes.
async fn two(relay: &Relay, test: &str) -> ((PathBuf, Shared), (PathBuf, Shared)) {
    let (a, at_a) = phones_host(relay, &format!("{test}-a"), 1, true).await;
    let (b, at_b) = phones_host(relay, &format!("{test}-b"), 1, true).await;
    let (at_a_side, at_b_side) = take(&a, &b, &invite(&b).await).await;
    let (took, gave) = tokio::join!(confirm(&a, &at_a_side, true), confirm(&b, &at_b_side, true));
    assert!(took.is_ok() && gave.is_ok(), "{took:?} {gave:?}");
    for socket in [&a, &b] {
        until(socket, |s| count(s) == 2 && s["members"].as_array().unwrap().iter().all(|m| m["me"] == true || m["linked"] == true)).await;
    }
    ((a, at_a), (b, at_b))
}

/// Admitted on a: once their logs sync, b serves it too, and lists it; a beacon from a says it's linked there.
#[tokio::test]
async fn a_phone_admitted_on_one_mac_is_served_and_listed_on_the_other() {
    let relay = relay().await;
    let ((a, _), (b, at_b)) = two(&relay, "phones-two").await;
    let qr = scan_code(&a).await;
    let mut phone = FakePhone::new();
    let network = phone.scan(&relay, &qr).await.unwrap();
    assert_eq!(network["members"].as_array().unwrap().len(), 2, "both Macs, to dial either");
    let b_key = at_b.lock().unwrap().identity().noise;
    until(&b, |s| phone_rows(s).len() == 1).await;
    let (_, mut at_b_link) = phone.link(&relay, "phones-two-b", b_key).await.unwrap();
    assert!(at_b_link.call(json!({"op": "signIns"})).await.is_ok());
    drop(at_b_link);
    until(&b, |s| phone_rows(s)[0]["linked"] == false).await;
    // Linked to a only: b hears of it in a's rounds, and lists it Connected.
    let (_, at_a_link) = phone.link(&relay, &qr.mac, qr.mk.unwrap()).await.unwrap();
    until(&b, |s| phone_rows(s)[0]["linked"] == true).await;
    drop(at_a_link);
    until(&b, |s| phone_rows(s)[0]["linked"] == false).await;
}

/// Removed on b: a's live link to it ends once a counts the removal, a's old tunnel pairing with it goes, and a
/// new link is told it was removed.
#[tokio::test]
async fn a_phone_removed_on_one_mac_loses_every_mac() {
    let relay = relay().await;
    let ((a, at_a), (b, _)) = two(&relay, "phones-rm").await;
    let qr = scan_code(&a).await;
    let mut phone = FakePhone::new();
    phone.scan(&relay, &qr).await.unwrap();
    // Its tunnel pairing too, the old way, with its tunnel key: the new app's fallback.
    let invite = crate::tunnel::code(&a, "work").await;
    let mut old =
        crate::tunnel::phone(&relay, &invite.mac, invite.key, &phone.tunnel, json!({"code": invite.code, "name": NAME})).await.unwrap();
    assert!(old.call(json!({"op": "signIns"})).await.is_ok());
    assert_eq!(call(&a, json!({"op": "devices"})).await.unwrap().as_array().unwrap().len(), 1);
    let (_, mut live) = phone.link(&relay, &qr.mac, qr.mk.unwrap()).await.unwrap();
    until(&b, |s| phone_rows(s).len() == 1).await;
    let machine = phone_rows(&machines(&b).await)[0]["machine"].clone();
    call(&b, json!({"op": "machineRemove", "args": {"machine": machine}})).await.unwrap();
    until(&a, |s| phone_rows(s).is_empty()).await;
    assert_eq!(live.call(json!({"op": "signIns"})).await, Err("closed".into()), "its live link ended");
    crate::tunnel::devices_until(&a, |d| d.as_array().unwrap().is_empty()).await;
    assert_eq!(old.call(json!({"op": "signIns"})).await, Err("closed".into()), "its old pairing ended");
    let (told, _) = phone.link(&relay, &qr.mac, qr.mk.unwrap()).await.unwrap();
    assert_eq!(told["event"], "removed");
    assert!(phone.out(), "its removal, signed by a Mac it knows");
    let _ = at_a;
}

/// A Mac removed, which the phone still lists: another member shows the phone the signed removal, and the phone then
/// refuses that Mac's answer. The removed Mac hasn't heard (it has the higher key, so it only answers, and no member
/// dials it again): it still serves a phone not shown the removal, so the phone's own rule is what stops it. That
/// rule's test is ZeroCore's too, where the app keeps it.
#[tokio::test]
async fn a_phone_shown_a_macs_removal_refuses_its_answer() {
    let relay = relay().await;
    let ((a, at_a), (b, at_b)) = two(&relay, "phones-told").await;
    let (a_is, b_is) = (at_a.lock().unwrap().identity(), at_b.lock().unwrap().identity());
    let ((stays, _), (gone, gone_is, gone_mac)) =
        if a_is.signing < b_is.signing { ((a, a_is), (b, b_is, "phones-told-b")) } else { ((b, b_is), (a, a_is, "phones-told-a")) };
    let qr = scan_code(&stays).await;
    let mut phone = FakePhone::new();
    phone.scan(&relay, &qr).await.unwrap();
    until(&gone, |s| phone_rows(s).len() == 1).await;
    call(&stays, json!({"op": "machineRemove", "args": {"machine": hex(&gone_is.signing)}})).await.unwrap();
    let mut untold = FakePhone::with(Machine::from_bytes(phone.machine.signing.to_bytes(), phone.machine.noise.bytes()), Key::random());
    let (served, _) = untold.link(&relay, gone_mac, gone_is.noise).await.expect("the removed Mac, not told, still serves it");
    assert_eq!(served["event"], "network");
    let (network, _) = phone.link(&relay, &qr.mac, qr.mk.unwrap()).await.unwrap();
    assert_eq!(network["removals"].as_array().unwrap().len(), 1);
    assert_eq!(network["members"].as_array().unwrap().len(), 1);
    assert!(!phone.usable().contains(&gone_is.noise) && phone.usable().contains(&qr.mk.unwrap()));
    assert_eq!(phone.link(&relay, gone_mac, gone_is.noise).await.err(), Some("refused"));
    assert!(!phone.out());
}

/// What a phone keeps of the removals it's shown, by the rule: only one a Mac it knows signed, under the id given.
#[test]
fn a_phone_keeps_only_removals_a_mac_it_knows_signed() {
    let (a, b, c, stranger) = (Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let mut phone = FakePhone::new();
    phone.known = [&a, &b, &c].iter().map(|m| (m.public().signing, m.public().noise)).collect();
    let id = log.id(&log.heads()).unwrap();
    let said = |op: &[u8], id: &MeshId| json!({"removals": [{"op": base64(op), "id": base64(id)}]});
    // A stranger's, a's with a bit changed, a's under another id: none kept.
    phone.hear(&said(&log.remove(&stranger, &log.heads(), &c.public().signing).unwrap(), &id));
    let mut flipped = log.remove(&a, &log.heads(), &c.public().signing).unwrap();
    *flipped.last_mut().unwrap() ^= 1;
    phone.hear(&said(&flipped, &id));
    phone.hear(&said(&log.remove(&a, &log.heads(), &c.public().signing).unwrap(), &[9; 32]));
    phone.hear(&json!({"removed": [base64(&c.public().noise)]}));
    assert!(phone.claims.is_empty() && phone.usable().contains(&c.public().noise));
    // As zerod shows them: a's removal of c, kept.
    log.add(&log.remove(&a, &log.heads(), &c.public().signing).unwrap()).unwrap();
    phone.hear(&json!({"removals": phone::removals(&log)}));
    assert_eq!(phone.usable(), [a.public().noise, b.public().noise].into());
}

/// a removes m, and m (removed, or about to be) removes a: the log counts both (m's is concurrent with its own
/// removal, which a removed Mac can always make it), and the phone uses neither. m can deny the phone a Mac, never
/// capture it: a's claim stops m too. With no Mac left, the phone says it needs adding again.
#[test]
fn mutual_removals_leave_the_phone_neither_mac() {
    let (a, m) = (Machine::random(), Machine::random());
    let mut log = network(&[&a, &m]);
    let (by_a, by_m) =
        (log.remove(&a, &log.heads(), &m.public().signing).unwrap(), log.remove(&m, &log.heads(), &a.public().signing).unwrap());
    log.add(&by_a).unwrap();
    log.add(&by_m).unwrap();
    assert!(keys(&log).is_empty(), "the log counts both");
    let mut phone = FakePhone::new();
    phone.known = [&a, &m].iter().map(|x| (x.public().signing, x.public().noise)).collect();
    phone.hear(&json!({"removals": phone::removals(&log)}));
    assert!(phone.usable().is_empty());
    assert!(phone.out(), "it needs adding again");
    // With a third Mac no claim names, that one stays.
    let c = Machine::random();
    phone.known.insert(c.public().signing, c.public().noise);
    assert_eq!(phone.usable(), [c.public().noise].into());
    assert!(!phone.out());
}

/// A live phone link has said its handshake: a flood of silent conns on the socket doesn't close it.
#[tokio::test]
async fn a_live_phone_link_outlives_a_flood() {
    let relay = relay().await;
    let (a, _) = phones_host(&relay, "phones-flood-a", 1, true).await;
    let qr = scan_code(&a).await;
    let mut phone = FakePhone::new();
    phone.scan(&relay, &qr).await.unwrap();
    let (_, mut link) = phone.link(&relay, &qr.mac, qr.mk.unwrap()).await.unwrap();
    let mut flood = vec![];
    for _ in 0..zerod::mesh::transport::MOST_SHAKING + 8 {
        flood.push(zerod::tunnel::relay_frames(&relay.url, &qr.mac).await.unwrap());
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(link.call(json!({"op": "signIns"})).await.is_ok());
}

/// A phone with no old pairing, removed on the Mac its link is to: that link ends at once.
#[tokio::test]
async fn a_live_phone_link_ends_at_its_removal() {
    let relay = relay().await;
    let (a, _) = phones_host(&relay, "phones-end-a", 1, true).await;
    let qr = scan_code(&a).await;
    let mut phone = FakePhone::new();
    phone.scan(&relay, &qr).await.unwrap();
    let (_, mut live) = phone.link(&relay, &qr.mac, qr.mk.unwrap()).await.unwrap();
    assert!(live.call(json!({"op": "signIns"})).await.is_ok());
    let machine = phone_rows(&machines(&a).await)[0]["machine"].clone();
    call(&a, json!({"op": "machineRemove", "args": {"machine": machine}})).await.unwrap();
    assert!(live.closes(Duration::from_secs(5)).await, "closed by this Mac, not at the phone's next request");
}

/// The rollback: `mesh.phones` off on a Mac that admitted a phone. Its live link ends, a new one is closed without
/// the word that it was removed (the phone would drop its keys), and it's no row. On again, it's served again.
#[tokio::test]
async fn the_switch_off_after_an_admission_serves_and_lists_no_phone_and_tells_it_nothing() {
    let relay = relay().await;
    let (a, at_a) = phones_host(&relay, "phones-back-a", 1, true).await;
    let qr = scan_code(&a).await;
    let mut phone = FakePhone::new();
    phone.scan(&relay, &qr).await.unwrap();
    let (_, mut live) = phone.link(&relay, &qr.mac, qr.mk.unwrap()).await.unwrap();
    at_a.lock().unwrap().set_phones(false);
    assert!(live.closes(Duration::from_secs(5)).await, "its live link ended");
    assert_eq!(phone.link(&relay, &qr.mac, qr.mk.unwrap()).await.err(), Some("closed"));
    assert!(phone_rows(&machines(&a).await).is_empty());
    assert!(scan_code(&a).await.mk.is_none());
    at_a.lock().unwrap().set_phones(true);
    let (first, mut link) = phone.link(&relay, &qr.mac, qr.mk.unwrap()).await.unwrap();
    assert_eq!(first["event"], "network");
    assert!(link.call(json!({"op": "signIns"})).await.is_ok());
}

/// A removed phone's old pairing goes by its tunnel key, unless a phone the network has now holds that key: the same
/// phone added again with new mesh keys keeps the pairing it made again.
#[tokio::test]
async fn a_tunnel_key_a_phone_holds_now_is_never_revoked() {
    let relay = relay().await;
    let (a, at_a) = phones_host(&relay, "phones-again-a", 1, true).await;
    let mut first = FakePhone::new();
    first.scan(&relay, &scan_code(&a).await).await.unwrap();
    let pair_old_way = |tunnel: Key| {
        let a = a.clone();
        let relay = &relay;
        async move {
            let invite = crate::tunnel::code(&a, "work").await;
            crate::tunnel::phone(relay, &invite.mac, invite.key, &tunnel, json!({"code": invite.code, "name": NAME})).await.unwrap()
        }
    };
    drop(pair_old_way(first.tunnel.clone()).await);
    crate::tunnel::devices_until(&a, |d| d.as_array().unwrap().len() == 1).await;
    let machine = phone_rows(&machines(&a).await)[0]["machine"].clone();
    call(&a, json!({"op": "machineRemove", "args": {"machine": machine}})).await.unwrap();
    crate::tunnel::devices_until(&a, |d| d.as_array().unwrap().is_empty()).await;
    let mut again = FakePhone::with(Machine::random(), first.tunnel.clone());
    drop(pair_old_way(again.tunnel.clone()).await);
    crate::tunnel::devices_until(&a, |d| d.as_array().unwrap().len() == 1).await;
    again.scan(&relay, &scan_code(&a).await).await.unwrap();
    at_a.lock().unwrap().write(Write::Set, "theme", b"later", 1_800_000_000_000).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(call(&a, json!({"op": "devices"})).await.unwrap().as_array().unwrap().len(), 1, "its pairing made again stays");
}

/// A QR made for a phone at Watch adds no network member: a member phone is always at Work.
#[tokio::test]
async fn a_watch_qr_has_no_network_items() {
    let relay = relay().await;
    let (a, _) = phones_host(&relay, "phones-watch-a", 1, true).await;
    let link = call(&a, json!({"op": "pairCode", "args": {"level": "watch"}})).await.unwrap()["link"].as_str().unwrap().to_string();
    assert!(field(&link, "mk").is_none() && field(&link, "mc").is_none(), "{link}");
}
