//! Phones as network members (build-dev/mesh/phase8.md): a phone's record says it's a phone (its first byte), so it
//! never counts as a Mac. A phone signs only its record: every op it signs is refused. Only fake secrets.

use zerod::mesh::config::{Config, Write};
use zerod::mesh::log::{Log, NOT_A_MEMBER, PHONE_OP, Refused};
use zerod::mesh::pair::{Codes, Purpose};
use zerod::mesh::{Context, Identity, Machine, MeshId, RECORD, sign};

use crate::mesh_log::{admission, copy, keys, network, of, shake, sync};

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
    assert_eq!(log.removed_phones().iter().map(|p| p.signing).collect::<Vec<_>>(), vec![phone.public().signing]);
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
