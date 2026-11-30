//! A machine's whole mesh state (docs/mesh.md): its membership log, its config and its secrets' envelopes, kept in
//! one folder and opened again after a restart, and the sync that carries them over links (link.rs, over
//! transport.rs's paths). Standalone: nothing calls it yet. The machine's keys aren't in the folder: whoever opens a
//! node holds them (the Keychain, in time).
//!
//! The folder: `log` and `config`, their ops; `envelopes`, the store's (store.rs); `outbox`, the envelopes this
//! machine sealed for the others, until a newer value replaces them. Each is length-prefixed records, written anew
//! beside itself and moved over it, mode 0600. Envelopes only: no secret is in clear. Opening a folder checks every
//! op and envelope again as if it came from a link, so a restarted node refuses what it refused before.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;

use super::config::{Config, Write, is_config};
use super::link::{self, Frames, Link, NotLinked};
use super::log::{Hash, Log, Refused};
use super::seal;
use super::store::Store;
use super::sync::Pending;
use super::{Identity, Machine};

/// How often a link sends everything it has: duplicates change nothing, so a side that missed one catches up.
// ponytail: each round sends every op; send only what the other side's heads lack if logs grow.
pub const ROUND: Duration = Duration::from_secs(5);

const LOG: &str = "log";
const CONFIG: &str = "config";
const ENVELOPES: &str = "envelopes";
const OUTBOX: &str = "outbox";

/// A link message's first byte.
const LOG_OP: u8 = 0;
const CONFIG_OP: u8 = 1;
const ENVELOPE: u8 = 2;

pub struct Node {
    machine: Machine,
    folder: PathBuf,
    pub log: Log,
    pub config: Config,
    pub store: Store,
    /// By recipient's X25519 key and the secret's name.
    outbox: BTreeMap<([u8; 32], String), Vec<u8>>,
    pending: Pending,
    members: watch::Sender<BTreeSet<Identity>>,
}

fn records(bytes: &[u8]) -> Result<Vec<&[u8]>, String> {
    let mut rest = bytes;
    let mut all = vec![];
    while !rest.is_empty() {
        let (length, after) = rest.split_first_chunk::<4>().ok_or("a file cut short")?;
        let length = u32::from_be_bytes(*length) as usize;
        all.push(after.get(..length).ok_or("a file cut short")?);
        rest = &after[length..];
    }
    Ok(all)
}

fn read(file: &Path) -> Result<Vec<u8>, String> {
    match std::fs::read(file) {
        Ok(bytes) => Ok(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

/// The records written beside `file`, then moved over it: a crash leaves the old one or the new.
fn write<'a>(file: &Path, records: impl Iterator<Item = &'a [u8]>) -> std::io::Result<()> {
    let bytes: Vec<u8> = records.flat_map(|r| [&(r.len() as u32).to_be_bytes()[..], r].concat()).collect();
    let next = file.with_extension("next");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&next)?.write_all(&bytes)?;
    std::fs::rename(&next, file)
}

impl Node {
    /// A new node in `folder` with `log` (a genesis, or a network it was admitted to). Never over one there already.
    pub fn create(folder: &Path, machine: Machine, log: Log) -> Result<Node, String> {
        if folder.join(LOG).exists() {
            return Err(format!("{} holds a node already", folder.display()));
        }
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let store = Store::open(&folder.join(ENVELOPES), &machine, &log)?;
        let node = Node::with(folder, machine, log, Config::default(), store, BTreeMap::new());
        node.save().map_err(|e| e.to_string())?;
        Ok(node)
    }

    /// The node kept in `folder`, every op and envelope checked again: a file changed, cut or someone else's is
    /// refused, and so is an op that doesn't check.
    pub fn open(folder: &Path, machine: Machine) -> Result<Node, String> {
        let bytes = read(&folder.join(LOG))?;
        let ops = records(&bytes)?;
        let (first, rest) = ops.split_first().ok_or("no log in the folder")?;
        let mut log = Log::new(first).map_err(|e| format!("the log doesn't check: {e:?}"))?;
        for op in rest {
            log.keep(op).map_err(|e| format!("an op in the log doesn't check: {e:?}"))?;
        }
        let mut config = Config::default();
        for op in records(&read(&folder.join(CONFIG))?)? {
            config.keep(&log, op).map_err(|e| format!("a config op doesn't check: {e:?}"))?;
        }
        let store = Store::open(&folder.join(ENVELOPES), &machine, &log)?;
        let mut outbox = BTreeMap::new();
        for record in records(&read(&folder.join(OUTBOX))?)? {
            let (to, rest) = record.split_first_chunk::<32>().ok_or("an outbox record cut short")?;
            let (length, rest) = rest.split_first().ok_or("an outbox record cut short")?;
            let (name, envelope) = rest.split_at_checked(*length as usize).ok_or("an outbox record cut short")?;
            let name = std::str::from_utf8(name).map_err(|e| e.to_string())?;
            outbox.insert((*to, name.to_string()), envelope.to_vec());
        }
        Ok(Node::with(folder, machine, log, config, store, outbox))
    }

    fn with(
        folder: &Path, machine: Machine, log: Log, config: Config, store: Store, outbox: BTreeMap<([u8; 32], String), Vec<u8>>,
    ) -> Node {
        let members = watch::channel(log.members()).0;
        Node { machine, folder: folder.to_path_buf(), log, config, store, outbox, pending: Pending::default(), members }
    }

    /// This machine's identity.
    pub fn identity(&self) -> Identity {
        self.machine.public()
    }

    /// This machine's members, told again each time they change: what its links check (link.rs).
    pub fn members(&self) -> link::Members {
        self.members.subscribe()
    }

    fn save(&self) -> std::io::Result<()> {
        write(&self.folder.join(LOG), self.log.all())?;
        write(&self.folder.join(CONFIG), self.config.ops())?;
        let outbox: Vec<Vec<u8>> =
            self.outbox.iter().map(|((to, name), envelope)| [&to[..], &[name.len() as u8], name.as_bytes(), envelope].concat()).collect();
        write(&self.folder.join(OUTBOX), outbox.iter().map(Vec::as_slice))
    }

    /// Kept, and the members told again; the outbox keeps only what's for members.
    fn changed(&mut self) -> Result<(), Refused> {
        let members = self.log.members();
        self.outbox.retain(|(to, _), _| members.iter().any(|m| m.noise == *to));
        self.members.send_replace(members);
        self.save().map_err(|_| Refused::Invalid(super::store::NOT_SAVED))
    }

    /// `take` with the log ops a member's config op or envelope names in from waiting (log.rs), put back if it's
    /// refused: not for a removed machine's, so it can't bring in its own.
    fn naming<T>(log: &mut Log, named: Option<([u8; 32], Vec<Hash>)>, take: impl FnOnce(&Log) -> Result<T, Refused>) -> Result<T, Refused> {
        match named {
            Some((by, parents)) if log.members().iter().any(|m| m.signing == by) => log.with_named(&parents, take),
            _ => take(log),
        }
    }

    /// A log or config op, from a link or this machine: held until its log ops come (sync.rs).
    pub fn take_op(&mut self, op: Vec<u8>) -> Result<(), Refused> {
        let before = (self.log.count(), self.config.ops().count());
        let (log, config) = (&mut self.log, &mut self.config);
        self.pending.add(op, |op| {
            if is_config(op) {
                Self::naming(log, Config::named(op), |log| config.add(log, op).map(|_| ()))
            } else {
                log.add(op).map(|_| ())
            }
        });
        if (self.log.count(), self.config.ops().count()) != before { self.changed() } else { Ok(()) }
    }

    /// An envelope for this machine (store.rs).
    pub fn take_envelope(&mut self, envelope: &[u8]) -> Result<(), Refused> {
        let held = self.log.count();
        let (machine, store) = (&self.machine, &mut self.store);
        let taken = Self::naming(&mut self.log, seal::named(envelope), |log| store.take(machine, log, envelope));
        if self.log.count() != held {
            self.changed()?;
        }
        taken
    }

    /// A config write by this machine.
    pub fn write(&mut self, write: Write, key: &str, value: &[u8], now: u64) -> Result<(), Refused> {
        self.config.write(&self.machine, &self.log, write, key, value, now)?;
        self.changed()
    }

    /// This machine removes `whom` (its signing key), adopting what it set (config.rs).
    pub fn remove(&mut self, whom: &[u8; 32], now: u64) -> Result<(), Refused> {
        let op = self.log.remove(&self.machine, &self.log.heads(), whom)?;
        self.log.add(&op)?;
        self.config.adopt(&self.machine, &self.log, whom, now)?;
        self.changed()
    }

    /// A new value of the secret `name`, sealed to every member (store.rs): sent to each as its link comes up.
    pub fn rotate(&mut self, name: &str, value: &[u8]) -> Result<(), Refused> {
        for (to, envelope) in self.store.rotate(&self.machine, &self.log, name, value)? {
            self.outbox.insert((to.noise, name.to_string()), envelope);
        }
        self.changed()
    }

    /// The envelope of `name` waiting for `to`.
    pub fn outbox_for(&self, to: &Identity, name: &str) -> Option<Vec<u8>> {
        self.outbox.get(&(to.noise, name.to_string())).cloned()
    }

    /// Everything a link to `remote` sends each round.
    pub fn round(&self, remote: &Identity) -> Vec<Vec<u8>> {
        let envelopes: Vec<&[u8]> = self.outbox.iter().filter(|((to, _), _)| *to == remote.noise).map(|(_, e)| e.as_slice()).collect();
        let named: Vec<Hash> = (self.config.ops().filter_map(Config::named))
            .chain(envelopes.iter().filter_map(|e| seal::named(e)))
            .flat_map(|(_, parents)| parents)
            .collect();
        let ops = self.log.ops_naming(&named).map(|op| (LOG_OP, op)).chain(self.config.ops().map(|op| (CONFIG_OP, op)));
        let envelopes = envelopes.into_iter().map(|e| (ENVELOPE, e));
        ops.chain(envelopes).map(|(kind, bytes)| [&[kind][..], bytes].concat()).collect()
    }

    /// A link message: an op or an envelope. Anything else, or one refused, changes nothing.
    pub fn hear(&mut self, message: &[u8]) {
        let _ = match message.split_first() {
            Some((&LOG_OP | &CONFIG_OP, op)) => self.take_op(op.to_vec()),
            Some((&ENVELOPE, envelope)) => self.take_envelope(envelope),
            _ => Ok(()),
        };
    }
}

/// A link to a member, dialed, synced until it closes. A machine told it was removed takes the ops that say so.
pub async fn dial(node: Arc<Mutex<Node>>, frames: Frames) -> Result<(), NotLinked> {
    let (key, members) = {
        let node = node.lock().unwrap();
        (node.machine.noise.clone(), node.members())
    };
    match link::dial(&key, members, frames).await {
        Ok(link) => {
            run(node, link).await;
            Ok(())
        }
        Err(NotLinked::Removed(path)) => {
            let mut node = node.lock().unwrap();
            for op in &path {
                let _ = node.take_op(op.clone());
            }
            Err(NotLinked::Removed(path))
        }
        Err(refused) => Err(refused),
    }
}

/// A link from a member, answered, synced until it closes. A removed machine is told so.
pub async fn answer(node: Arc<Mutex<Node>>, frames: Frames) -> Result<(), NotLinked> {
    let (key, members) = {
        let node = node.lock().unwrap();
        (node.machine.noise.clone(), node.members())
    };
    let removal = |remote: &[u8; 32]| node.lock().unwrap().log.removal(remote);
    let link = link::answer(&key, members, removal, frames).await?;
    run(node, link).await;
    Ok(())
}

/// Each ROUND, everything this machine has goes to the other; what comes is taken. Ends once the link closes.
async fn run(node: Arc<Mutex<Node>>, mut link: Link) {
    let remote = link.remote;
    let mut each = tokio::time::interval(ROUND);
    loop {
        tokio::select! {
            _ = each.tick() => {
                let round = node.lock().unwrap().round(&remote);
                for message in round {
                    if !link.send(&message).await {
                        return;
                    }
                }
            }
            message = link.recv() => match message {
                Some(message) => node.lock().unwrap().hear(&message),
                None => return,
            },
        }
    }
}
