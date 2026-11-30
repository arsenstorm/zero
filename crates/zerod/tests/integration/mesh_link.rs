//! The mesh link (mesh/link.rs): a Noise session between members only, checked on both sides before a frame is
//! taken, closed once a side is removed. Each test is what an outsider or a removed machine tries.

use std::collections::BTreeSet;
use std::time::Duration;

use tokio::sync::{mpsc, watch};

use crate::mesh_log::{admit, copy, keys, network, of};
use zerod::mesh::link::{CLOSED, Frames, HANDSHAKE, Link, Members, NOT_A_MEMBER, NotLinked, PROLOGUE, TOLD_REMOVED, answer, dial, marked};
use zerod::mesh::log::Log;
use zerod::mesh::{Identity, Machine};
use zerod::noise::Handshake;

pub(crate) fn pipe() -> (Frames, Frames) {
    let (to_answerer, answerer_frames) = mpsc::channel(64);
    let (to_dialer, dialer_frames) = mpsc::channel(64);
    ((to_answerer, dialer_frames), (to_dialer, answerer_frames))
}

fn watching(log: &Log) -> (watch::Sender<BTreeSet<Identity>>, Members) {
    watch::channel(log.members())
}

/// `dialer` dials `answerer`, each with the members it has; the answerer tells removed machines what `at_answerer`
/// says.
async fn connect(
    dialer: &Machine, dialer_members: Members, answerer: &Machine, answerer_members: Members, at_answerer: &Log,
) -> (Result<Link, NotLinked>, Result<Link, NotLinked>) {
    let (dialing, answering) = pipe();
    tokio::join!(
        dial(&dialer.noise, dialer_members, dialing),
        answer(&answerer.noise, answerer_members, |key| at_answerer.removal(key), answering)
    )
}

#[tokio::test]
async fn two_members_link_and_talk() {
    let (a, b) = (Machine::random(), Machine::random());
    let at_a = network(&[&a, &b]);
    let at_b = copy(&at_a);
    let ((_a_members, a_watch), (_b_members, b_watch)) = (watching(&at_a), watching(&at_b));
    let (from_b, from_a) = connect(&b, b_watch, &a, a_watch, &at_a).await;
    let (mut from_b, mut from_a) = (from_b.unwrap(), from_a.unwrap());
    assert_eq!((from_b.remote, from_a.remote), (a.public(), b.public()));
    assert!(from_b.send(b"from b").await);
    assert_eq!(from_a.recv().await.as_deref(), Some(&b"from b"[..]));
    assert!(from_a.send(b"from a").await);
    assert_eq!(from_b.recv().await.as_deref(), Some(&b"from a"[..]));
}

/// A stranger completes a valid handshake: the answerer closes without a frame.
#[tokio::test]
async fn a_non_member_with_a_valid_handshake_is_refused() {
    let (a, stranger) = (Machine::random(), Machine::random());
    let at_a = network(&[&a]);
    let (_a_members, a_watch) = watching(&at_a);
    // The stranger takes a for a member: only a's check stands between them.
    let (_its, its_watch) = watch::channel(BTreeSet::from([a.public(), stranger.public()]));
    let (dialed, answered) = connect(&stranger, its_watch, &a, a_watch, &at_a).await;
    assert_eq!(dialed.err(), Some(NotLinked::Refused(CLOSED)));
    assert_eq!(answered.err(), Some(NotLinked::Refused(NOT_A_MEMBER)));
}

/// The dialer checks too: it sends no third message to an answerer that isn't a member.
#[tokio::test]
async fn a_dialer_refuses_an_answerer_that_isnt_a_member() {
    let (a, stranger) = (Machine::random(), Machine::random());
    let at_a = network(&[&a]);
    let (_a_members, a_watch) = watching(&at_a);
    let (_its, its_watch) = watch::channel(BTreeSet::from([a.public(), stranger.public()]));
    let (dialed, answered) = connect(&a, a_watch, &stranger, its_watch, &network(&[&stranger])).await;
    assert_eq!(dialed.err(), Some(NotLinked::Refused(NOT_A_MEMBER)));
    assert_eq!(answered.err(), Some(NotLinked::Refused(CLOSED)));
}

#[tokio::test]
async fn a_removed_members_link_closes_on_both_sides_and_its_reconnect_fails() {
    let (a, b) = (Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b]);
    let at_b = copy(&at_a);
    let ((a_members, a_watch), (_b_members, b_watch)) = (watching(&at_a), watching(&at_b));
    let (from_b, from_a) = connect(&b, b_watch.clone(), &a, a_watch.clone(), &at_a).await;
    let (mut from_b, mut from_a) = (from_b.unwrap(), from_a.unwrap());
    at_a.add(&at_a.remove(&a, &at_a.heads(), &b.public().signing).unwrap()).unwrap();
    a_members.send(at_a.members()).unwrap();
    assert_eq!(from_a.recv().await, None);
    assert!(!from_a.send(b"after").await);
    // b still has a as a member: its side closes as the frames end.
    assert_eq!(from_b.recv().await, None);
    let (dialed, answered) = connect(&b, b_watch, &a, a_watch, &at_a).await;
    assert!(matches!(dialed, Err(NotLinked::Removed(_))));
    assert_eq!(answered.err(), Some(NotLinked::Refused(TOLD_REMOVED)));
}

/// A machine removed while it was away hears its removal and the ops before it, then the link closes: no op after
/// its removal, and none of what a member is sent once linked.
#[tokio::test]
async fn a_removed_machine_is_told_its_removal_and_nothing_else() {
    let (a, b, c, d, e) = (Machine::random(), Machine::random(), Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let mut at_b = copy(&at_a);
    // While b is away: d joins, b is removed, then e joins.
    admit(&mut at_a, &a, &d);
    let removal = at_a.remove(&a, &at_a.heads(), &b.public().signing).unwrap();
    at_a.add(&removal).unwrap();
    let after = admit(&mut at_a, &a, &e);
    let ((_a_members, a_watch), (_b_members, b_watch)) = (watching(&at_a), watching(&at_b));
    let (dialed, answered) = connect(&b, b_watch, &a, a_watch, &at_a).await;
    // What a member would be sent once linked: never reached.
    if let Ok(mut linked) = answered {
        linked.send(b"config op").await;
        linked.send(b"secret").await;
        panic!("a removed machine was linked");
    }
    let Err(NotLinked::Removed(told)) = dialed else { panic!("not told it was removed") };
    let before: Vec<Vec<u8>> = at_a.ops().map(<[u8]>::to_vec).filter(|op| *op != after).collect();
    assert_eq!(told, before);
    assert!(told.contains(&removal) && !told.contains(&after));
    // It checks them, and sees itself removed (and d, admitted since it left: its public keys).
    for op in &told {
        at_b.add(op).unwrap();
    }
    assert_eq!(keys(&at_b), of(&[&a, &c, &d]));
}

/// A machine that learns it was removed closes its own side: its link to a member that hasn't heard yet ends, and it
/// dials no more, sending nothing.
#[tokio::test(start_paused = true)]
async fn a_machine_that_learns_its_removal_closes_its_own_links() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let mut at_a = network(&[&a, &b, &c]);
    let (mut at_b, at_c) = (copy(&at_a), copy(&at_a));
    let ((b_members, b_watch), (_c_members, c_watch)) = (watching(&at_b), watching(&at_c));
    let (from_c, from_b) = connect(&b, b_watch.clone(), &c, c_watch.clone(), &at_c).await;
    let (mut at_b_side, mut at_c_side) = (from_c.unwrap(), from_b.unwrap());
    let removal = at_a.remove(&a, &at_a.heads(), &b.public().signing).unwrap();
    at_a.add(&removal).unwrap();
    at_b.add(&removal).unwrap();
    b_members.send(at_b.members()).unwrap();
    // c says nothing more: only b's own check ends the wait.
    assert_eq!(tokio::time::timeout(Duration::from_secs(60), at_b_side.recv()).await, Ok(None));
    assert!(!at_b_side.send(b"after").await);
    // c still has b as a member: its side closes as the frames end.
    assert_eq!(at_c_side.recv().await, None);
    let (to_c, mut c_hears) = mpsc::channel(8);
    assert_eq!(dial(&b.noise, b_watch, (to_c, mpsc::channel(1).1)).await.err(), Some(NotLinked::Refused(NOT_A_MEMBER)));
    assert!(c_hears.try_recv().is_err());
}

/// An answerer that finishes the handshake and then says nothing: the dialer gives up rather than wait for ever.
#[tokio::test(start_paused = true)]
async fn a_dialer_gives_up_on_a_silent_answerer() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let (_a_members, a_watch) = watching(&log);
    let (dialing, (to_dialer, mut from_dialer)) = pipe();
    tokio::spawn(async move {
        let mut handshake = Handshake::with_prologue(false, b.noise.clone(), PROLOGUE);
        handshake.read(&from_dialer.recv().await.unwrap()).unwrap();
        to_dialer.send(handshake.write(&[]).unwrap()).await.unwrap();
        handshake.read(&from_dialer.recv().await.unwrap()).unwrap();
        // The link stays open: this task keeps both ends and never answers.
        std::future::pending::<()>().await
    });
    let dialed = tokio::time::timeout(Duration::from_secs(60), dial(&a.noise, a_watch, dialing)).await;
    assert_eq!(dialed.expect("still waiting").err(), Some(NotLinked::Refused(CLOSED)));
}

/// A handshake made for another protocol (the tunnel's, with no prologue; pairing's) never completes a link: the
/// dialer can't read the answerer's second message.
#[tokio::test(start_paused = true)]
async fn a_handshake_for_another_protocol_doesnt_link() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    for other in [None, Some(zerod::mesh::pair::PROLOGUE)] {
        let (_b_members, b_watch) = watching(&log);
        let ((to_answerer, mut from_answerer), answering) = pipe();
        let answered = tokio::spawn({
            let key = b.noise.clone();
            async move { answer(&key, b_watch, |_| None, answering).await.err() }
        });
        let mut handshake = match other {
            None => Handshake::new(true, a.noise.clone()),
            Some(prologue) => Handshake::with_prologue(true, a.noise.clone(), prologue),
        };
        to_answerer.send(handshake.write(&[]).unwrap()).await.unwrap();
        // Refused at its first message now (no marker), or its second doesn't read.
        if let Some(second) = from_answerer.recv().await {
            assert!(handshake.read(&second).is_err());
        }
        drop(to_answerer);
        assert!(answered.await.unwrap().is_some());
    }
}

/// An answerer that tells a dialer it was removed, then sends more ops than a log may: the dialer stops and keeps none.
#[tokio::test]
async fn a_dialer_keeps_no_removal_longer_than_a_log() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let (_a_members, a_watch) = watching(&log);
    let (dialing, (to_dialer, mut from_dialer)) = pipe();
    tokio::spawn(async move {
        let mut handshake = Handshake::with_prologue(false, b.noise.clone(), PROLOGUE);
        handshake.read(&from_dialer.recv().await.unwrap()).unwrap();
        to_dialer.send(handshake.write(&[]).unwrap()).await.unwrap();
        handshake.read(&from_dialer.recv().await.unwrap()).unwrap();
        let mut sealing = handshake.split().unwrap().send;
        for message in [vec![1u8]].into_iter().chain(std::iter::repeat_n(vec![0u8; 8], zerod::mesh::pair::MOST_OPS + 1)) {
            for frame in zerod::noise::pieces(&message, &mut sealing).unwrap() {
                if to_dialer.send(frame).await.is_err() {
                    return;
                }
            }
        }
    });
    assert_eq!(dial(&a.noise, a_watch, dialing).await.err(), Some(NotLinked::Refused(CLOSED)));
}

/// A link's first message says what it is (its prologue, in the clear, and in the handshake's hash): what lets a
/// socket shared with the tunnel tell the two apart. The tunnel's first message is 32 bytes and nothing else.
#[tokio::test]
async fn a_links_first_message_carries_its_marker() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let (_a_members, a_watch) = watching(&log);
    let (dialing, (_to_dialer, mut from_dialer)) = pipe();
    tokio::spawn(async move { dial(&a.noise, a_watch, dialing).await.err() });
    let first = from_dialer.recv().await.unwrap();
    assert_eq!(&first[32..], PROLOGUE);
    assert!(marked(&first));
    assert!(!marked(&Handshake::new(true, b.noise.clone()).write(&[]).unwrap()), "the tunnel's");
    assert!(!marked(&[&first[..32], b"zero mesh link v2"].concat()));
}

/// A first message without the marker, or with another, is refused before the answerer says anything.
#[tokio::test]
async fn an_answerer_refuses_a_first_message_without_its_marker() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    for payload in [&b""[..], b"zero mesh link v2"] {
        let (_b_members, b_watch) = watching(&log);
        let ((to_answerer, mut from_answerer), answering) = pipe();
        let answered = tokio::spawn({
            let key = b.noise.clone();
            async move { answer(&key, b_watch, |_| None, answering).await.err() }
        });
        let mut handshake = Handshake::with_prologue(true, a.noise.clone(), PROLOGUE);
        to_answerer.send(handshake.write(payload).unwrap()).await.unwrap();
        assert_eq!(answered.await.unwrap(), Some(NotLinked::Refused(HANDSHAKE)));
        assert!(from_answerer.recv().await.is_none(), "nothing said");
    }
}

/// An older zerod reads a marked first message as the tunnel's (it drops the payload) and answers it: the dialer
/// can't read that answer, and gives up at once, so the older zerod's slot goes as the conn closes.
#[tokio::test(start_paused = true)]
async fn a_dial_to_an_older_zerod_fails_at_its_answer() {
    let (a, b) = (Machine::random(), Machine::random());
    let log = network(&[&a, &b]);
    let (_a_members, a_watch) = watching(&log);
    let (dialing, (to_dialer, mut from_dialer)) = pipe();
    let older = tokio::spawn(async move {
        let mut tunnel = Handshake::new(false, b.noise.clone());
        tunnel.read(&from_dialer.recv().await.unwrap()).unwrap();
        to_dialer.send(tunnel.write(&[]).unwrap()).await.unwrap();
        // Closed by the dialer: no third message.
        from_dialer.recv().await
    });
    let dialed = tokio::time::timeout(Duration::from_secs(1), dial(&a.noise, a_watch, dialing)).await;
    assert_eq!(dialed.expect("gave up at once").err(), Some(NotLinked::Refused(HANDSHAKE)));
    assert_eq!(older.await.unwrap(), None, "the conn closed");
}
