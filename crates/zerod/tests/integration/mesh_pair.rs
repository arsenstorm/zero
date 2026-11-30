//! Pairing (mesh/pair.rs): two networks become one over one Noise session. Each test is what a middleman, a code
//! thief or a misbehaving side tries, and that it fails.

use std::sync::{Arc, Mutex};

use crate::mesh_link::pipe;
use crate::mesh_log::{copy, keys, network, of, shake, sync};
use zerod::mesh::link::Frames;
use zerod::mesh::log::{BAD_SIGNATURE, Log, NOT_PROVED, Refused};
use zerod::mesh::pair::{
    BAD_JOIN, CANCELLED, CLOSED, CODE_LIFE, Codes, NOT_A_PAIRING, NOT_THE_INVITE, NOT_THEIRS, PROLOGUE, Paired, Purpose, TOO_LONG,
    WRONG_CODE, give, marked, take,
};
use zerod::mesh::{Context, Identity, Machine, sign};
use zerod::noise::{Cipher, Handshake, Joiner, pieces};

const NOW: i64 = 1_000_000;

type Seen = Arc<Mutex<Vec<(bool, Vec<u8>)>>>;

/// The taker's frames and the giver's, through a middle that keeps every frame (true: from the taker) and passes it
/// on as `change` makes it.
fn through(mut change: impl FnMut(bool, usize, Vec<u8>) -> Vec<u8> + Send + 'static) -> (Frames, Frames, Seen) {
    let ((taker, (to_taker, mut from_taker)), ((to_giver, mut from_giver), giver)) = (pipe(), pipe());
    let seen: Seen = Arc::default();
    let kept = seen.clone();
    tokio::spawn(async move {
        let mut counts = [0usize; 2];
        loop {
            let (from_taker, frame) = tokio::select! {
                frame = from_taker.recv() => (true, frame),
                frame = from_giver.recv() => (false, frame),
            };
            let Some(frame) = frame else { break };
            let frame = change(from_taker, counts[usize::from(from_taker)], frame);
            counts[usize::from(from_taker)] += 1;
            kept.lock().unwrap().push((from_taker, frame.clone()));
            let to = if from_taker { &to_giver } else { &to_taker };
            if to.send(frame).await.is_err() {
                break;
            }
        }
    });
    (taker, giver, seen)
}

async fn yes(_: String, _: Identity) -> bool {
    true
}

async fn pair(
    taker: &Machine, at_taker: &Log, giver: &Machine, at_giver: &Log, code: &str, codes: &mut Codes, (t, g): (Frames, Frames),
) -> (Result<Paired, &'static str>, Result<Paired, &'static str>) {
    let pinned = giver.noise.public();
    tokio::join!(
        take(taker, at_taker, &[], &pinned, code, yes, t),
        give(giver, at_giver, &[], |c| codes.take(c, NOW, Purpose::Mac), yes, g)
    )
}

fn joined(log: &mut Log, paired: &Paired) {
    for op in paired.theirs.iter().chain(&paired.join) {
        log.add(op).unwrap();
    }
}

#[tokio::test]
async fn two_networks_pair_and_become_one() {
    let (a1, a2, b1) = (Machine::random(), Machine::random(), Machine::random());
    let (mut at_a, mut at_b) = (network(&[&a1, &a2]), network(&[&b1]));
    let mut codes = Codes::default();
    let code = codes.offer(Purpose::Mac, NOW);
    let checks = Arc::new(Mutex::new(vec![]));
    let (t, g) = (checks.clone(), checks.clone());
    let (dialing, answering) = pipe();
    let pinned = b1.noise.public();
    let (took, gave) = tokio::join!(
        take(
            &a1,
            &at_a,
            &[],
            &pinned,
            &code,
            |check, _| async move {
                t.lock().unwrap().push(check);
                true
            },
            dialing
        ),
        give(
            &b1,
            &at_b,
            &[],
            |c| codes.take(c, NOW, Purpose::Mac),
            |check, _| async move {
                g.lock().unwrap().push(check);
                true
            },
            answering
        )
    );
    joined(&mut at_a, &took.unwrap());
    joined(&mut at_b, &gave.unwrap());
    for log in [&at_a, &at_b] {
        assert_eq!(keys(log), of(&[&a1, &a2, &b1]));
    }
    let checks = checks.lock().unwrap();
    assert_eq!((checks.len(), &checks[0]), (2, &checks[1]));
}

#[test]
fn a_code_is_single_use_and_expires() {
    let mut codes = Codes::default();
    let code = codes.offer(Purpose::Mac, NOW);
    assert!(codes.take(&code, NOW, Purpose::Mac));
    assert!(!codes.take(&code, NOW, Purpose::Mac));
    let code = codes.offer(Purpose::Mac, NOW);
    assert!(!codes.take(&code, NOW + CODE_LIFE, Purpose::Mac));
    // Five wrong tries burn every code on offer.
    let code = codes.offer(Purpose::Mac, NOW);
    for wrong in ["", "x", "0", "1", "2"].into_iter().filter(|w| *w != code) {
        codes.take(wrong, NOW, Purpose::Mac);
    }
    assert!(!codes.take(&code, NOW, Purpose::Mac));
}

#[tokio::test]
async fn a_used_code_pairs_no_one_else() {
    let (a, b, c) = (Machine::random(), Machine::random(), Machine::random());
    let (at_a, at_b, at_c) = (network(&[&a]), network(&[&b]), network(&[&c]));
    let mut codes = Codes::default();
    let code = codes.offer(Purpose::Mac, NOW);
    let (took, gave) = pair(&a, &at_a, &b, &at_b, &code, &mut codes, pipe()).await;
    assert!(took.is_ok() && gave.is_ok());
    let (took, gave) = pair(&c, &at_c, &b, &at_b, &code, &mut codes, pipe()).await;
    assert_eq!((took.err(), gave.err()), (Some(WRONG_CODE), Some(WRONG_CODE)));
}

/// After the handshake's three messages, only the giver's empty word that it took the code (18 bytes: kind, the
/// piece's flag, the tag) and the two confirmations may pass before both users have said yes: one frame of 19 bytes
/// each way (kind and answer, flag, tag), never a log's op.
fn nothing_but_confirmations(seen: &Seen) {
    let seen = seen.lock().unwrap();
    assert_eq!(seen.iter().skip(3).find(|(from_taker, _)| !*from_taker).map(|(_, f)| f.len()), Some(18), "the giver's word first");
    let mut accepted = false;
    let after: Vec<&(bool, Vec<u8>)> = seen
        .iter()
        .skip(3)
        .filter(|(from_taker, frame)| *from_taker || frame.len() != 18 || std::mem::replace(&mut accepted, true))
        .collect();
    assert!(
        after.iter().all(|(_, frame)| frame.len() == 19),
        "a frame other than a confirmation: {:?}",
        after.iter().map(|(_, f)| f.len()).collect::<Vec<_>>()
    );
    assert!(after.iter().filter(|(from_taker, _)| *from_taker).count() <= 1);
    assert!(after.iter().filter(|(from_taker, _)| !*from_taker).count() <= 1);
}

#[tokio::test(start_paused = true)]
async fn no_log_byte_crosses_before_both_sides_confirm() {
    let (a, b) = (Machine::random(), Machine::random());
    let (at_a, at_b) = (network(&[&a]), network(&[&b]));
    // The giver's user says no.
    let mut codes = Codes::default();
    let code = codes.offer(Purpose::Mac, NOW);
    let (t, g, seen) = through(|_, _, frame| frame);
    let pinned = b.noise.public();
    let (took, gave) = tokio::join!(
        take(&a, &at_a, &[], &pinned, &code, yes, t),
        give(&b, &at_b, &[], |c| codes.take(c, NOW, Purpose::Mac), |_, _| async { false }, g)
    );
    assert_eq!((took.err(), gave.err()), (Some(CANCELLED), Some(CANCELLED)));
    nothing_but_confirmations(&seen);
    // The taker's user says yes; the giver's never answers.
    let code = codes.offer(Purpose::Mac, NOW);
    let (t, g, seen) = through(|_, _, frame| frame);
    let (took, gave) = tokio::join!(
        take(&a, &at_a, &[], &pinned, &code, yes, t),
        give(&b, &at_b, &[], |c| codes.take(c, NOW, Purpose::Mac), |_, _| std::future::pending::<bool>(), g)
    );
    assert_eq!((took.err(), gave.err()), (Some(TOO_LONG), Some(TOO_LONG)));
    nothing_but_confirmations(&seen);
}

/// A middleman between the two, in each way it can stand there: it never gets a record of its own bound.
#[tokio::test(start_paused = true)]
async fn a_middleman_cant_get_its_own_record_in() {
    let (a, b, middle) = (Machine::random(), Machine::random(), Machine::random());
    let (at_a, at_b, at_middle) = (network(&[&a]), network(&[&b]), network(&[&middle]));
    let mut codes = Codes::default();

    // It answers the taker as if it were the giver: the taker pinned the giver's key from the invite.
    let code = codes.offer(Purpose::Mac, NOW);
    let (dialing, answering) = pipe();
    let pinned = b.noise.public();
    let (took, gave) = tokio::join!(
        take(&a, &at_a, &[], &pinned, &code, yes, dialing),
        give(&middle, &at_middle, &[], |c| codes.take(c, NOW, Purpose::Mac), yes, answering)
    );
    assert_eq!(took.err(), Some(NOT_THE_INVITE));
    assert!(gave.is_err());

    // It passes the taker's handshake on, changing the third message's payload: the giver can't open it.
    let code = codes.offer(Purpose::Mac, NOW);
    let (t, g, _) = through(|from_taker, at, mut frame| {
        if from_taker && at == 1 {
            *frame.last_mut().unwrap() ^= 1
        }
        frame
    });
    let (took, gave) = pair(&a, &at_a, &b, &at_b, &code, &mut codes, (t, g)).await;
    assert!(took.is_err());
    assert_eq!(gave.err(), Some(CLOSED));

    // It shakes hands with the giver itself, with a stolen code, and hands it the taker's record (whose key isn't
    // the one its handshake proved).
    let code = codes.offer(Purpose::Mac, NOW);
    let ((to_giver, mut from_giver), giving) = pipe();
    let middleman = async {
        let mut handshake = Handshake::with_prologue(true, middle.noise.clone(), PROLOGUE);
        to_giver.send(handshake.write(PROLOGUE).unwrap()).await.unwrap();
        handshake.read(&from_giver.recv().await.unwrap()).unwrap();
        let id = at_a.id(&at_a.heads()).unwrap();
        let payload = [code.as_bytes(), &id, &a.identity(&id)].concat();
        to_giver.send(handshake.write(&payload).unwrap()).await.unwrap();
        from_giver.recv().await
    };
    let (heard, gave) = tokio::join!(middleman, give(&b, &at_b, &[], |c| codes.take(c, NOW, Purpose::Mac), yes, giving));
    assert_eq!(gave.err(), Some(NOT_THEIRS));
    assert_eq!(heard, None);
    assert_eq!(keys(&at_b), of(&[&b]));
}

#[test]
fn a_join_signature_for_the_wrong_handshake_hash_is_refused() {
    let (a, b) = (Machine::random(), Machine::random());
    let (mut at_a, mut at_b) = (network(&[&a]), network(&[&b]));
    let (a_heads, b_heads) = (at_a.heads(), at_b.heads());
    let (a_only, b_only) = (copy(&at_a), copy(&at_b));
    sync(&mut at_a, &b_only);
    sync(&mut at_b, &a_only);
    let ((ours, theirs), (other, _)) = (shake(&a, &b), shake(&a, &b));
    let body = Log::join_body(&a_heads, &b_heads, &a.public().signing, &b.public().signing, &ours).unwrap();
    let wrong = Log::join_body(&a_heads, &b_heads, &a.public().signing, &b.public().signing, &other).unwrap();
    // a won't sign a body over this session that names another, nor one over another session.
    assert_eq!(at_a.sign_join(&a, &wrong, &ours), Err(Refused::Invalid(NOT_PROVED)));
    // A signature a made for the other session's body doesn't complete this session's join.
    let for_other = at_a.sign_join(&a, &wrong, &other).unwrap();
    let giver = at_b.sign_join(&b, &body, &theirs).unwrap();
    assert_eq!(at_b.add(&Log::join(&body, &for_other, &giver)), Err(Refused::Invalid(BAD_SIGNATURE)));
}

async fn say(to: &tokio::sync::mpsc::Sender<Vec<u8>>, sealing: &mut Cipher, kind: u8, body: &[u8]) {
    for frame in pieces(&[&[kind][..], body].concat(), sealing).unwrap() {
        to.send(frame).await.unwrap()
    }
}

/// A taker, driven by hand, that sends a signature for some other body as its join signature: the giver checks the
/// join it would complete, refuses it, and never sends its own signature.
#[tokio::test]
async fn the_giver_keeps_its_signature_when_the_takers_doesnt_check() {
    let (a, b) = (Machine::random(), Machine::random());
    let (at_a, at_b) = (network(&[&a]), network(&[&b]));
    let mut codes = Codes::default();
    let code = codes.offer(Purpose::Mac, NOW);
    let ((to_giver, mut from_giver), giving) = pipe();
    let taker = async {
        let mut handshake = Handshake::with_prologue(true, a.noise.clone(), PROLOGUE);
        to_giver.send(handshake.write(PROLOGUE).unwrap()).await.unwrap();
        handshake.read(&from_giver.recv().await.unwrap()).unwrap();
        let id = at_a.id(&at_a.heads()).unwrap();
        to_giver.send(handshake.write(&[code.as_bytes(), &id, &a.identity(&id)].concat()).unwrap()).await.unwrap();
        let transport = handshake.split().unwrap();
        let (mut sealing, mut opening, mut joiner) = (transport.send, transport.receive, Joiner::default());
        say(&to_giver, &mut sealing, 0, &[1]).await;
        for op in at_a.ops() {
            say(&to_giver, &mut sealing, 1, op).await
        }
        say(&to_giver, &mut sealing, 2, &[]).await;
        let mut heard = vec![];
        let mut sent_signature = false;
        while let Some(frame) = from_giver.recv().await {
            let Some(message) = joiner.add(&frame, &mut opening).unwrap() else { continue };
            let done = message[0] == 2;
            heard.push(message[0]);
            if done && !sent_signature {
                say(&to_giver, &mut sealing, 3, &sign(&a.signing, Context::Op, &id, b"another body")).await;
                sent_signature = true;
            }
        }
        heard
    };
    let (heard, gave) = tokio::join!(taker, give(&b, &at_b, &[], |c| codes.take(c, NOW, Purpose::Mac), yes, giving));
    assert_eq!(gave.err(), Some(BAD_JOIN));
    assert!(heard.contains(&2) && !heard.contains(&3), "the giver sent: {heard:?}");
}

/// A taker, driven by hand, that sends an op bigger than any op can be: the giver refuses its log.
#[tokio::test(start_paused = true)]
async fn the_giver_takes_no_op_bigger_than_an_op() {
    let (a, b) = (Machine::random(), Machine::random());
    let (at_a, at_b) = (network(&[&a]), network(&[&b]));
    let mut codes = Codes::default();
    let code = codes.offer(Purpose::Mac, NOW);
    let ((to_giver, mut from_giver), giving) = pipe();
    let taker = async {
        let mut handshake = Handshake::with_prologue(true, a.noise.clone(), PROLOGUE);
        to_giver.send(handshake.write(PROLOGUE).unwrap()).await.unwrap();
        handshake.read(&from_giver.recv().await.unwrap()).unwrap();
        let id = at_a.id(&at_a.heads()).unwrap();
        to_giver.send(handshake.write(&[code.as_bytes(), &id, &a.identity(&id)].concat()).unwrap()).await.unwrap();
        let mut sealing = handshake.split().unwrap().send;
        say(&to_giver, &mut sealing, 0, &[1]).await;
        say(&to_giver, &mut sealing, 1, &vec![0; zerod::mesh::log::MOST_OP + 1]).await;
        while from_giver.recv().await.is_some() {}
    };
    let (_, gave) = tokio::join!(taker, give(&b, &at_b, &[], |c| codes.take(c, NOW, Purpose::Mac), yes, giving));
    assert_eq!(gave.err(), Some(zerod::mesh::pair::BAD_LOG));
}

/// The taker's first message says it's a pairing (its prologue as the payload, in the clear and in the handshake's
/// hash): what tells it from a link or the tunnel on a socket all three share.
#[tokio::test]
async fn a_pairings_first_message_carries_its_marker() {
    let (a, b) = (Machine::random(), Machine::random());
    let (at_a, at_b) = (network(&[&a]), network(&[&b]));
    let mut codes = Codes::default();
    let code = codes.offer(Purpose::Mac, NOW);
    let (t, g, seen) = through(|_, _, frame| frame);
    let (took, gave) = pair(&a, &at_a, &b, &at_b, &code, &mut codes, (t, g)).await;
    assert!(took.is_ok() && gave.is_ok());
    let first = seen.lock().unwrap()[0].1.clone();
    assert!(marked(&first) && !zerod::mesh::link::marked(&first));
}

/// A first message with no marker, or another's (a link's), is no pairing: the giver says nothing, not even its record.
/// (A changed prologue under the right marker fails at message 2: the dialer can't open it.)
#[tokio::test]
async fn a_giver_refuses_a_first_message_without_its_marker() {
    let (a, b) = (Machine::random(), Machine::random());
    let at_b = network(&[&b]);
    for payload in [&b""[..], zerod::mesh::link::PROLOGUE] {
        let mut codes = Codes::default();
        codes.offer(Purpose::Mac, NOW);
        let ((to_giver, mut from_giver), giving) = pipe();
        let mut handshake = Handshake::with_prologue(true, a.noise.clone(), PROLOGUE);
        to_giver.send(handshake.write(payload).unwrap()).await.unwrap();
        let (heard, gave) = tokio::join!(from_giver.recv(), give(&b, &at_b, &[], |c| codes.take(c, NOW, Purpose::Mac), yes, giving));
        assert_eq!((gave.err(), heard), (Some(NOT_A_PAIRING), None));
    }
}

/// Each side's own config ops (where it's reached) cross with its log: the other's are in what the pairing gives.
#[tokio::test]
async fn each_side_gets_the_others_own_config_ops() {
    let (a, b) = (Machine::random(), Machine::random());
    let (at_a, at_b) = (network(&[&a]), network(&[&b]));
    let mut codes = Codes::default();
    let code = codes.offer(Purpose::Mac, NOW);
    let (a_says, b_says) = (vec![b"fake a reach".to_vec()], vec![b"fake b reach".to_vec(), b"fake b name".to_vec()]);
    let pinned = b.noise.public();
    let (dialing, answering) = pipe();
    let (took, gave) = tokio::join!(
        take(&a, &at_a, &a_says, &pinned, &code, yes, dialing),
        give(&b, &at_b, &b_says, |c| codes.take(c, NOW, Purpose::Mac), yes, answering)
    );
    let (took, gave) = (took.unwrap(), gave.unwrap());
    assert_eq!((took.config, gave.config), (b_says, a_says));
    assert_eq!((took.them, gave.them), (b.public(), a.public()));
}

/// The giver's signature, its last frame, lost on the way: the giver has joined and the taker hasn't. Pairing again
/// mends it: the two are one network on one side already, so no new join is made, and each takes the other's ops.
#[tokio::test]
async fn a_pairing_cut_at_its_last_frame_is_mended_by_pairing_again() {
    let (a, b) = (Machine::random(), Machine::random());
    let (mut at_a, mut at_b) = (network(&[&a]), network(&[&b]));
    let mut codes = Codes::default();
    // How many frames the giver says in a whole pairing of these two.
    let code = codes.offer(Purpose::Mac, NOW);
    let (t, g, seen) = through(|_, _, frame| frame);
    let (took, gave) = pair(&a, &at_a, &b, &at_b, &code, &mut codes, (t, g)).await;
    assert!(took.is_ok() && gave.is_ok());
    let said = seen.lock().unwrap().iter().filter(|(from_taker, _)| !*from_taker).count();
    let code = codes.offer(Purpose::Mac, NOW);
    let (t, g, _) = through(move |from_taker, at, frame| if !from_taker && at == said - 1 { vec![] } else { frame });
    let (took, gave) = pair(&a, &at_a, &b, &at_b, &code, &mut codes, (t, g)).await;
    assert!(took.is_err(), "the taker joined with no giver's signature");
    joined(&mut at_b, &gave.unwrap());
    assert_eq!((keys(&at_a), keys(&at_b)), (of(&[&a]), of(&[&a, &b])));
    let code = codes.offer(Purpose::Mac, NOW);
    let (took, gave) = pair(&a, &at_a, &b, &at_b, &code, &mut codes, pipe()).await;
    let (took, gave) = (took.unwrap(), gave.unwrap());
    assert_eq!((took.join.is_none(), gave.join.is_none()), (true, true), "a second join over the first");
    joined(&mut at_a, &took);
    joined(&mut at_b, &gave);
    assert_eq!((keys(&at_a), keys(&at_b)), (of(&[&a, &b]), of(&[&a, &b])));
}

/// A taker that says its first message and then nothing: the giver lets go within WAIT, not the pairing's five
/// minutes (it holds a handshake slot on the direct port till then).
#[tokio::test(start_paused = true)]
async fn a_giver_waits_on_a_silent_taker_seconds_not_minutes() {
    let (a, b) = (Machine::random(), Machine::random());
    let at_b = network(&[&b]);
    let mut codes = Codes::default();
    codes.offer(Purpose::Mac, NOW);
    let ((to_giver, _from_giver), giving) = pipe();
    to_giver.send(Handshake::with_prologue(true, a.noise.clone(), PROLOGUE).write(PROLOGUE).unwrap()).await.unwrap();
    let started = tokio::time::Instant::now();
    let gave = give(&b, &at_b, &[], |c| codes.take(c, NOW, Purpose::Mac), yes, giving).await;
    assert_eq!(gave.err(), Some(CLOSED));
    assert!(started.elapsed() <= std::time::Duration::from_secs(15), "{:?}", started.elapsed());
}
