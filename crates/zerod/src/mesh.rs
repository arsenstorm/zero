//! The mesh's machine identities (docs/mesh.md): each machine keeps its X25519 key (noise.rs, the key phones pin) and
//! an Ed25519 signing key beside it. The signing key signs the machine's record (both public keys). The X25519 key
//! signs nothing: a member proves it holds it by a Noise handshake, and only an admitter that has just finished one
//! on that key may admit the record (`admitting`). Standalone: nothing in zerod calls it yet, and it changes nothing
//! the tunnel or pairing send.
//!
//! Every signature is over `context, mesh id, body`: the exact bytes that travel, checked before they're read.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

use crate::noise;

pub mod config;
pub mod home;
pub mod link;
pub mod links;
pub mod log;
pub mod node;
pub mod pair;
pub mod phone;
pub mod projection;
pub mod seal;
pub mod store;
pub mod sync;
pub mod transport;

/// Which mesh a signature belongs to: one made for another mesh never checks here.
pub type MeshId = [u8; 32];

/// What a signature is for, so one made for one thing is never taken for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// A machine's identity record, signed by its own signing key.
    Identity,
    /// An op of the membership log, signed by the member that made it.
    Op,
    /// A sealed envelope (seal.rs), signed by the member that sent it.
    Envelope,
    /// A config op (config.rs), signed by the member that wrote it.
    Config,
    /// The Zero account's (account.rs): this Mac's statement that attaches it to an account, and the Secret Key's
    /// endorsement of its admit key. Their mesh id is the account server's origin, hashed
    /// (the endorsement's, this Mac's signing key).
    AccountDevice,
    // Retired: "zero account change" (this Mac's signature on a sign-in method's change, gone with the website owning
    // its account). Never reuse it, so an old signature can't verify under a new meaning.
    SecretKey,
    /// A browser joining a Mac (join.rs): the Mac's record, its signing key's over its Noise key and the browser's
    /// ephemeral one; and P, the admit key's over the handshake and the browser's record. Their mesh id is the network's.
    JoinMachine,
    SecretKeyJoin,
    /// A machine's ask of the lease witness (lease.rs): its mesh id is the account server's origin, hashed.
    Lease,
    /// A machine's register of its `zero login` code (tunnel.rs `link_signed`): its mesh id is the account server's
    /// origin, hashed.
    Link,
}

impl Context {
    fn name(self) -> &'static [u8] {
        match self {
            Context::Identity => b"zero mesh identity",
            Context::Op => b"zero mesh op",
            Context::Envelope => b"zero mesh envelope",
            Context::Config => b"zero mesh config",
            Context::AccountDevice => b"zero account device",
            Context::SecretKey => b"zero secret key",
            Context::JoinMachine => b"zero join machine",
            Context::SecretKeyJoin => b"zero secret key join",
            Context::Lease => b"zero lease v1",
            Context::Link => b"zero link v1",
        }
    }
}

/// What is signed: the context's length and name, the mesh id, the body. The length keeps one context from being
/// another's prefix.
fn message(context: Context, mesh: &MeshId, body: &[u8]) -> Vec<u8> {
    let name = context.name();
    [&[name.len() as u8][..], name, mesh, body].concat()
}

pub fn sign(key: &SigningKey, context: Context, mesh: &MeshId, body: &[u8]) -> [u8; 64] {
    key.sign(&message(context, mesh, body)).to_bytes()
}

/// Ed25519's strict check: a weak (small order) key or a non-canonical signature fails too.
pub fn verify(key: &[u8; 32], context: Context, mesh: &MeshId, body: &[u8], signature: &[u8; 64]) -> bool {
    let Ok(key) = VerifyingKey::from_bytes(key) else { return false };
    key.verify_strict(&message(context, mesh, body), &Signature::from_bytes(signature)).is_ok()
}

/// A machine's own keys: never sent, never replicated.
pub struct Machine {
    pub signing: SigningKey,
    pub noise: noise::Key,
}

/// The identity record's version, its first byte: a Mac's.
const VERSION: u8 = 1;
/// A phone's record (build-dev/mesh/phase8.md): its kind in the bytes it signs, so it arrives with its admission and
/// can't be absent. A build before phase 8 refuses it, so a phone is never a Mac there either.
const PHONE_RECORD: u8 = 2;
/// version, signing key, X25519 key: what the signature is over.
const BODY: usize = 1 + 32 + 32;
/// The body, then the signing key's signature.
pub const RECORD: usize = BODY + 64;

impl Machine {
    pub fn random() -> Machine {
        Machine::from_bytes(noise::random(), noise::random())
    }

    pub fn from_bytes(signing: [u8; 32], noise: [u8; 32]) -> Machine {
        Machine { signing: SigningKey::from_bytes(&signing), noise: noise::Key::from_bytes(noise) }
    }

    pub fn public(&self) -> Identity {
        Identity { signing: self.signing.verifying_key().to_bytes(), noise: self.noise.public(), phone: false }
    }

    /// The machine's public identity record in `mesh`, as it travels.
    pub fn identity(&self, mesh: &MeshId) -> Vec<u8> {
        let body = self.public().body();
        [&body[..], &sign(&self.signing, Context::Identity, mesh, &body)].concat()
    }
}

/// A machine as the others know it: its two public keys, and whether it's a phone (a light member: it holds no log,
/// signs no op, gets no secret).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Identity {
    pub signing: [u8; 32],
    pub noise: [u8; 32],
    pub phone: bool,
}

impl Identity {
    pub fn body(&self) -> [u8; BODY] {
        let mut body = [0u8; BODY];
        body[0] = if self.phone { PHONE_RECORD } else { VERSION };
        body[1..33].copy_from_slice(&self.signing);
        body[33..].copy_from_slice(&self.noise);
        body
    }

    /// A Mac's record in `mesh`, its keys taken only once its signing key has signed it. That proves the signing key
    /// only: anyone can sign a record naming another machine's X25519 key, so a record alone admits no one
    /// (`admitting`). A phone's is refused: everything that takes a Mac (a genesis, a pairing) reads this.
    pub fn open(mesh: &MeshId, record: &[u8]) -> Result<Identity, String> {
        Self::opened(mesh, record).filter(|i| !i.phone).ok_or_else(|| "An identity record that doesn't check".into())
    }

    /// A Mac's record or a phone's: what an admission may admit.
    pub fn open_member(mesh: &MeshId, record: &[u8]) -> Result<Identity, String> {
        Self::opened(mesh, record).ok_or_else(|| "An identity record that doesn't check".into())
    }

    fn opened(mesh: &MeshId, record: &[u8]) -> Option<Identity> {
        let record: &[u8; RECORD] = record.try_into().ok()?;
        let (body, signature) = record.split_at(BODY);
        let signing: [u8; 32] = body[1..33].try_into().expect("32 bytes");
        let phone = match body[0] {
            VERSION => false,
            PHONE_RECORD => true,
            _ => return None,
        };
        if !verify(&signing, Context::Identity, mesh, body, signature.try_into().expect("64 bytes")) {
            return None;
        }
        let noise: [u8; 32] = body[33..].try_into().expect("32 bytes");
        // A key of small order: one no one need hold.
        (!low_order(&noise)).then_some(Identity { signing, noise, phone })
    }
}

/// Whether an X25519 key is of small order (all-zero included, in any encoding): one no one need hold, as every DH
/// with it is all zeros, so a handshake on it proves nothing. A clamped scalar is a multiple of the cofactor, so its
/// product with a point is the identity, all zeros out, just when the point is of small order (RFC 7748, section 6.1).
fn low_order(key: &[u8; 32]) -> bool {
    x25519_dalek::x25519([9; 32], *key) == [0; 32]
}

/// What an admitter may admit: a record whose X25519 key is the remote static key of a Noise handshake it has just
/// finished, so the machine admitted holds it. Gives the identity and the handshake's hash, which the admission op
/// carries under the admitter's signature.
pub fn admitting(mesh: &MeshId, record: &[u8], handshake: &noise::Handshake) -> Result<(Identity, [u8; 32]), String> {
    let identity = Identity::open_member(mesh, record)?;
    if !handshake.done() {
        return Err("The handshake isn't finished".into());
    }
    if handshake.remote() != Some(identity.noise) {
        return Err("The record's X25519 key isn't the one the handshake proved".into());
    }
    Ok((identity, handshake.hash()))
}

/// `bytes` written beside `file`, synced, moved over it, and the folder synced: a crash or a power loss leaves the old
/// file or the new, never one moved before its bytes are down. Mode 0600.
pub(crate) fn write_file(file: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    stage_file(file, bytes)?;
    put_file(file)
}

/// `bytes` written beside `file` and synced, not yet moved over it (`put_file`): several files staged, then put, so
/// one that can't be written leaves every one as it was.
pub(crate) fn stage_file(file: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let next = file.with_extension("next");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut written = options.open(&next)?;
    written.write_all(bytes)?;
    written.sync_all()
}

/// The file `stage_file` wrote moved over `file`, and the folder synced.
pub(crate) fn put_file(file: &std::path::Path) -> std::io::Result<()> {
    std::fs::rename(file.with_extension("next"), file)?;
    std::fs::File::open(file.parent().unwrap_or(std::path::Path::new(".")))?.sync_all()
}
