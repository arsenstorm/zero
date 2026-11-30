//! The envelope store (mesh/store.rs): each secret's newest generation, kept as the envelopes it came in. Each test
//! is what a replay, an older value or two members rotating at once try, and how it ends. Only fake secrets.

use crate::common::temp_dir;
use crate::mesh_log::network;
use zerod::mesh::Machine;
use zerod::mesh::log::Refused;
use zerod::mesh::seal::seal;
use zerod::mesh::store::{LOSES, OLDER, REPLAYED, Store};

const NAME: &str = "slack/T1";

fn value(store: &Store) -> Option<(u64, Vec<u8>)> {
    store.get(NAME).map(|kept| (kept.generation, kept.value.clone()))
}

#[test]
fn the_newest_generation_wins_and_an_older_one_is_refused() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let mut at_b = Store::default();
    let first = seal(&a, &log, &b.public(), NAME, 1, b"fake-1").unwrap();
    let second = seal(&a, &log, &b.public(), NAME, 2, b"fake-2").unwrap();
    at_b.take(&b, &log, &second).unwrap();
    assert_eq!(at_b.take(&b, &log, &first), Err(Refused::Invalid(OLDER)));
    assert_eq!(value(&at_b), Some((2, b"fake-2".to_vec())));
    // In the other order, the newer replaces the older.
    let mut at_b = Store::default();
    at_b.take(&b, &log, &first).unwrap();
    at_b.take(&b, &log, &second).unwrap();
    assert_eq!(value(&at_b), Some((2, b"fake-2".to_vec())));
}

#[test]
fn a_replayed_envelope_is_refused() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let mut at_b = Store::default();
    let envelope = seal(&a, &log, &b.public(), NAME, 1, b"fake-1").unwrap();
    at_b.take(&b, &log, &envelope).unwrap();
    assert_eq!(at_b.take(&b, &log, &envelope), Err(Refused::Invalid(REPLAYED)));
    // The same value sealed again is the same value: taken once.
    let again = seal(&a, &log, &b.public(), NAME, 1, b"fake-1").unwrap();
    assert_eq!(at_b.take(&b, &log, &again), Err(Refused::Invalid(REPLAYED)));
}

/// a and b rotate the secret at once, to one generation: every machine, taking the two in either order (a and b
/// their own as an envelope to themselves), keeps the same one. Eight rotations, so a tie broken by anything that
/// differs between machines can't agree by chance.
#[test]
fn two_members_rotating_at_once_resolve_the_same_on_every_machine() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let log = network(&[&a, &b, &c]);
    for round in 0..8u8 {
        let (from_a, from_b) = ([b"fake-from-a-".as_slice(), &[round]].concat(), [b"fake-from-b-".as_slice(), &[round]].concat());
        let from = |sender: &Machine, value: &[u8], to: &Machine| seal(sender, &log, &to.public(), NAME, 2, value).unwrap();
        let mut kept = vec![];
        for machine in [&a, &b, &c] {
            let (by_a, by_b) = (from(&a, &from_a, machine), from(&b, &from_b, machine));
            for order in [[&by_a, &by_b], [&by_b, &by_a]] {
                let mut store = Store::default();
                let results: Vec<Result<(), Refused>> = order.iter().map(|e| store.take(machine, &log, e)).collect();
                // One goes in; the other loses, or replaces it.
                assert!(results.iter().all(|r| r.is_ok() || *r == Err(Refused::Invalid(LOSES))));
                kept.push(value(&store).unwrap());
            }
        }
        assert!(kept.windows(2).all(|w| w[0] == w[1]), "round {round}: {kept:?}");
    }
}

#[test]
fn the_store_comes_back_from_its_file_holding_no_plaintext() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let file = temp_dir("mesh-store").join("envelopes");
    let mut at_b = Store::open(&file, &b, &log).unwrap();
    at_b.take(&b, &log, &seal(&a, &log, &b.public(), NAME, 3, b"fake-token-3").unwrap()).unwrap();
    let again = Store::open(&file, &b, &log).unwrap();
    assert_eq!(value(&again), Some((3, b"fake-token-3".to_vec())));
    let bytes = std::fs::read(&file).unwrap();
    assert!(!bytes.windows(b"fake-token-3".len()).any(|w| w == b"fake-token-3"));
    // Only b reads it: its envelopes are sealed to b.
    assert!(Store::open(&file, &a, &log).is_err());
}

#[test]
fn a_tampered_or_cut_file_is_refused() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let file = temp_dir("mesh-store-tampered").join("envelopes");
    let mut at_b = Store::open(&file, &b, &log).unwrap();
    at_b.take(&b, &log, &seal(&a, &log, &b.public(), NAME, 1, b"fake-1").unwrap()).unwrap();
    let good = std::fs::read(&file).unwrap();
    for at in [0, 4, good.len() / 2, good.len() - 1] {
        let mut bad = good.clone();
        bad[at] ^= 1;
        std::fs::write(&file, &bad).unwrap();
        assert!(Store::open(&file, &b, &log).is_err(), "byte {at} changed and it opened");
    }
    std::fs::write(&file, &good[..good.len() - 1]).unwrap();
    assert!(Store::open(&file, &b, &log).is_err());
}

/// A value whose sender was removed since is still the value, kept until it's rotated (item 10 marks it): the file
/// still opens, as the envelope's own ops had the sender a member. A new envelope from it is refused.
#[test]
fn a_value_from_a_member_removed_since_still_comes_back() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut log = network(&[&a, &b, &c]);
    let file = temp_dir("mesh-store-removed").join("envelopes");
    let mut at_b = Store::open(&file, &b, &log).unwrap();
    at_b.take(&b, &log, &seal(&c, &log, &b.public(), NAME, 1, b"fake-1").unwrap()).unwrap();
    let later = seal(&c, &log, &b.public(), NAME, 2, b"fake-2").unwrap();
    let removal = log.remove(&a, &log.heads(), &c.public().signing).unwrap();
    log.add(&removal).unwrap();
    let mut again = Store::open(&file, &b, &log).unwrap();
    assert_eq!(value(&again), Some((1, b"fake-1".to_vec())));
    assert!(again.take(&b, &log, &later).is_err());
    assert_eq!(again.stale(&log), vec![NAME.to_string()]);
    // An envelope from a machine that was never a member doesn't come back from a file either.
    let stranger = Machine::random();
    let forged = seal(&stranger, &log, &b.public(), NAME, 9, b"fake-9").unwrap();
    std::fs::write(&file, [(forged.len() as u32).to_be_bytes().to_vec(), forged].concat()).unwrap();
    assert!(Store::open(&file, &b, &log).is_err());
}
