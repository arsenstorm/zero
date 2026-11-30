//! The mesh link (docs/mesh.md): a Noise XX session (noise.rs) between two members of one network. Each side checks
//! the other's static key against the members it has before it takes a frame: the dialer after the handshake's
//! second message (it then sends no third), the answerer after the third (it reads nothing the dialer sent after
//! it). A link closes once either end is no longer a member, on either side, at once: a machine that learns it was
//! removed closes its own links, and dials and answers no more. Membership is `Log::members`
//! only, never an op having been added.
//!
//! The answerer's first word is a welcome, or, to a machine removed from its network, the one exception to "nothing
//! to a non-member": the removals of it and the ops before them, so it can check them and close its side too. Then the
//! link closes. From those ops it may learn the public keys of members added since it left; nothing else (no config,
//! no secret, no op after its removal).

use std::collections::BTreeSet;
use std::time::Duration;

use tokio::sync::{mpsc, watch};

use super::Identity;
use super::log::MOST_OP;
use super::pair::MOST_OPS;
use crate::noise::{Cipher, Handshake, Joiner, Key, Transport, pieces};

/// Frames out, frames in: a relay socket's, a direct path's, or a test's.
pub type Frames = (mpsc::Sender<Vec<u8>>, mpsc::Receiver<Vec<u8>>);
/// This machine's members as they are now (`Log::members`), told again each time they change.
pub type Members = watch::Receiver<BTreeSet<Identity>>;

/// Every link handshake's prologue: one made for another protocol (pairing, the tunnel) never completes one. Not the
/// mesh id: two members may each have heads the other hasn't, so their ids differ until they sync. Also the first
/// message's payload, in the clear (and in the handshake's hash): what tells a link from the tunnel on a socket both
/// share (`marked`), whose first message is its 32-byte ephemeral key alone.
pub const PROLOGUE: &[u8] = b"zero mesh link v1";
/// The longest a removal's ops may take to come, all of them.
const TOLD: Duration = Duration::from_secs(60);

const WELCOME: &[u8] = &[0];
const REMOVED: &[u8] = &[1];
/// A handshake message is at most Noise's limit, and comes within this long.
const FIRST: usize = 65535;
const WAIT: Duration = Duration::from_secs(10);

pub const NOT_A_MEMBER: &str = "not a member";
pub const CLOSED: &str = "the link closed";
pub const HANDSHAKE: &str = "the handshake failed";
pub const TOLD_REMOVED: &str = "a removed machine, told so";

#[derive(Debug, PartialEq)]
pub enum NotLinked {
    /// Not a member, or the handshake failed: closed with nothing said.
    Refused(&'static str),
    /// This machine was removed: the ops that say so, and those before them that check it.
    Removed(Vec<Vec<u8>>),
}

use NotLinked::Refused;

pub(crate) async fn first(frames: &mut mpsc::Receiver<Vec<u8>>) -> Result<Vec<u8>, NotLinked> {
    let frame = tokio::time::timeout(WAIT, frames.recv()).await.ok().flatten().ok_or(Refused(CLOSED))?;
    if frame.len() > FIRST {
        return Err(Refused(HANDSHAKE));
    }
    Ok(frame)
}

/// Whether a conn's first frame is a link's: an ephemeral key, then the marker.
pub fn marked(first: &[u8]) -> bool {
    first.get(32..) == Some(PROLOGUE)
}

fn member(members: &Members, noise: &[u8; 32]) -> Option<Identity> {
    members.borrow().iter().find(|m| m.noise == *noise).copied()
}

/// This machine a member itself: one that has learnt it was removed dials and answers no more.
fn in_it(members: &Members, key: &Key) -> Result<(), NotLinked> {
    member(members, &key.public()).map(|_| ()).ok_or(Refused(NOT_A_MEMBER))
}

async fn say(send: &mpsc::Sender<Vec<u8>>, sealing: &mut Cipher, message: &[u8]) -> bool {
    let Ok(frames) = pieces(message, sealing) else { return false };
    for frame in frames {
        if send.send(frame).await.is_err() {
            return false;
        }
    }
    true
}

/// A link up: messages each way, sealed, while both ends are members.
pub struct Link {
    pub remote: Identity,
    /// This machine's X25519 key: the link closes once this machine isn't a member either.
    me: [u8; 32],
    send: Option<mpsc::Sender<Vec<u8>>>,
    frames: mpsc::Receiver<Vec<u8>>,
    sealing: Cipher,
    opening: Cipher,
    joiner: Joiner,
    members: Members,
}

impl Link {
    fn new(remote: Identity, me: [u8; 32], (send, frames): Frames, transport: Transport, members: Members) -> Link {
        Link {
            remote,
            me,
            send: Some(send),
            frames,
            sealing: transport.send,
            opening: transport.receive,
            joiner: Joiner::default(),
            members,
        }
    }

    /// Both ways shut: the other side's frames end, and nothing more is read here.
    fn close(&mut self) {
        self.send = None;
        self.frames.close();
    }

    fn still_member(&mut self) -> bool {
        let still = member(&self.members, &self.remote.noise) == Some(self.remote) && member(&self.members, &self.me).is_some();
        if !still {
            self.close()
        }
        still
    }

    /// Whether it went: false once the link is closed, or its remote isn't a member.
    pub async fn send(&mut self, message: &[u8]) -> bool {
        if !self.still_member() {
            return false;
        }
        let Some(send) = self.send.clone() else { return false };
        let sent = say(&send, &mut self.sealing, message).await;
        if !sent {
            self.close()
        }
        sent
    }

    /// The next message; none once the link has closed, a frame doesn't open, or the remote is removed.
    pub async fn recv(&mut self) -> Option<Vec<u8>> {
        loop {
            if !self.still_member() {
                return None;
            }
            let frame = tokio::select! {
                frame = self.frames.recv() => frame,
                changed = self.members.changed() => match changed {
                    Ok(()) => continue,
                    Err(_) => None,
                },
            };
            let Some(frame) = frame else {
                self.close();
                return None;
            };
            match self.joiner.add(&frame, &mut self.opening) {
                Ok(Some(message)) => return Some(message),
                Ok(None) => {}
                Err(_) => {
                    self.close();
                    return None;
                }
            }
        }
    }
}

async fn within(link: &mut Link) -> Option<Vec<u8>> {
    tokio::time::timeout(WAIT, link.recv()).await.ok().flatten()
}

/// A link to a member, as the side that dials.
pub async fn dial(key: &Key, members: Members, (send, mut frames): Frames) -> Result<Link, NotLinked> {
    in_it(&members, key)?;
    let mut handshake = Handshake::with_prologue(true, key.clone(), PROLOGUE);
    send.send(handshake.write(PROLOGUE).map_err(|_| Refused(HANDSHAKE))?).await.map_err(|_| Refused(CLOSED))?;
    handshake.read(&first(&mut frames).await?).map_err(|_| Refused(HANDSHAKE))?;
    let remote = handshake.remote().and_then(|key| member(&members, &key)).ok_or(Refused(NOT_A_MEMBER))?;
    send.send(handshake.write(&[]).map_err(|_| Refused(HANDSHAKE))?).await.map_err(|_| Refused(CLOSED))?;
    let transport = handshake.split().map_err(|_| Refused(HANDSHAKE))?;
    let mut link = Link::new(remote, key.public(), (send, frames), transport, members);
    // The answerer's first word, and a removal's ops, come within the handshake's time each, or the link is closed.
    match within(&mut link).await.as_deref() {
        Some(WELCOME) => Ok(link),
        Some(REMOVED) => {
            // As many ops as a log may send in pairing, none bigger than an op can be, all within TOLD.
            let mut path = vec![];
            let hearing = async {
                while let Some(op) = within(&mut link).await {
                    if path.len() == MOST_OPS || op.len() > MOST_OP {
                        return false;
                    }
                    path.push(op)
                }
                true
            };
            match tokio::time::timeout(TOLD, hearing).await {
                Ok(true) => Err(NotLinked::Removed(path)),
                _ => Err(Refused(CLOSED)),
            }
        }
        _ => Err(Refused(CLOSED)),
    }
}

/// A link from a member, as the side that answers. `removal` gives what a machine removed from this network is told
/// (`Log::removal`), by its X25519 key.
pub async fn answer(
    key: &Key, members: Members, removal: impl FnOnce(&[u8; 32]) -> Option<Vec<Vec<u8>>>, (send, mut frames): Frames,
) -> Result<Link, NotLinked> {
    let opening = first(&mut frames).await?;
    answer_after(key, members, removal, &opening, (send, frames)).await
}

/// The same, its first frame read already (by a socket that tells a link from the tunnel by it, `marked`).
pub async fn answer_after(
    key: &Key, members: Members, removal: impl FnOnce(&[u8; 32]) -> Option<Vec<Vec<u8>>>, opening: &[u8], (send, mut frames): Frames,
) -> Result<Link, NotLinked> {
    in_it(&members, key)?;
    let mut handshake = Handshake::with_prologue(false, key.clone(), PROLOGUE);
    if opening.len() > FIRST || handshake.read(opening).map_err(|_| Refused(HANDSHAKE))? != PROLOGUE {
        return Err(Refused(HANDSHAKE));
    }
    send.send(handshake.write(&[]).map_err(|_| Refused(HANDSHAKE))?).await.map_err(|_| Refused(CLOSED))?;
    handshake.read(&first(&mut frames).await?).map_err(|_| Refused(HANDSHAKE))?;
    let (remote, transport) = (handshake.remote().ok_or(Refused(HANDSHAKE))?, handshake.split().map_err(|_| Refused(HANDSHAKE))?);
    if let Some(remote) = member(&members, &remote) {
        let mut link = Link::new(remote, key.public(), (send, frames), transport, members);
        return if link.send(WELCOME).await { Ok(link) } else { Err(Refused(CLOSED)) };
    }
    let Some(path) = removal(&remote) else { return Err(Refused(NOT_A_MEMBER)) };
    let mut sealing = transport.send;
    for message in [REMOVED.to_vec()].into_iter().chain(path) {
        if !say(&send, &mut sealing, &message).await {
            break;
        }
    }
    Err(Refused(TOLD_REMOVED))
}
