//! A machine's whole mesh state (docs/mesh.md): its membership log, its config and its secrets' envelopes, kept in
//! one folder and opened again after a restart, and the sync that carries them over links (link.rs, over
//! transport.rs's paths). zerod opens its own at start (home.rs) and keeps its links (links.rs). The machine's keys
//! aren't in the folder: whoever opens a node holds them (zerod's vault, home.rs).
//!
//! The folder: `log` and `config`, their ops; `envelopes`, the store's (store.rs); `outbox`, the envelopes this
//! machine sealed for the others, until a newer value replaces them. Each is length-prefixed records, written anew
//! beside itself, synced and moved over it, mode 0600, in that order: a file names only what those before it hold, so
//! a crash between two leaves a folder that opens. Envelopes only: no secret is in clear. Opening a folder checks
//! every op and envelope again as if it came from a link, so a restarted node refuses what it refused before.
//!
//! What a local attacker who can write the folder could still do is put back files from before (with a removed
//! machine a member again, or an old value it knows) or another network's: each checks. So the caller keeps a record
//! out of the folder (`Record`: the Keychain, in zerod), written with each save: the network's genesis and each
//! file's digest. A folder opens only if it's that network's and each file is the one saved last.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::sync::watch;

use super::config::{Config, Write, is_config};
use super::link::{self, Frames, Link, NotLinked};
use super::log::{Hash, Log, Refused};
use super::pair::Paired;
use super::seal;
use super::store::Store;
use super::sync::Pending;
use super::{Identity, Machine};

/// How often a link sends everything it has, unless the other side says it took that already (`run`): duplicates
/// change nothing, so a side that missed one catches up.
// ponytail: a send is every op; send only what the other side's heads lack if logs grow.
pub const ROUND: Duration = Duration::from_secs(5);
/// A link that hears nothing this long has ended (a member asleep, a socket half open): each side says at least its
/// echo each round. ponytail: a full send past what the relay's pace passes in SILENT (about 3,600 frames) would end
/// a live link; send by parts if a log ever grows that far.
pub const SILENT: Duration = Duration::from_secs(60);

const LOG: &str = "log";
const CONFIG: &str = "config";
const ENVELOPES: &str = "envelopes";
const OUTBOX: &str = "outbox";
/// In the order they're saved.
const FILES: [&str; 4] = [LOG, CONFIG, ENVELOPES, OUTBOX];

/// What binds a node's folder to the state it saved last, kept by whoever opens the node, out of the folder (the
/// Keychain in zerod, beside the machine's keys; a fake in tests): written twice each save, first with each file's
/// digest before and after (a crash between files leaves each one or the other), then after alone.
pub trait Record: Send {
    fn read(&self) -> Option<Vec<u8>>;
    fn write(&mut self, record: &[u8]) -> std::io::Result<()>;
}

/// Each file's digest, as the record has them.
type Digests = [Hash; 4];

fn digest(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

/// A phone's keys in config (`phone/<its signing key in hex>/<name>`), written by the Mac that admitted it: its name,
/// and its tunnel key (its old pairing, which its removal revokes on every Mac).
pub fn phone_key(signing: &[u8; 32], name: &str) -> String {
    format!("phone/{}/{name}", signing.iter().map(|b| format!("{b:02x}")).collect::<String>())
}
pub const PHONE_NAME: &str = "name";
pub const PHONE_TUNNEL: &str = "tunnel";

/// A link message's first byte.
const LOG_OP: u8 = 0;
const CONFIG_OP: u8 = 1;
const ENVELOPE: u8 = 2;
/// Every this many rounds a link sends in full, whatever the other's echo says: what the other took and then lost (an
/// op dropped past a budget, config.rs and sync.rs, before what it waited for came) comes again.
pub const REFRESH: u32 = 60;
/// The end of a full send, and its digest.
const DONE: u8 = 3;
/// The digest of the last full send this side took from the other, every message in it saved.
const ECHO: u8 = 4;
/// The beacon (phase8.md): the signing keys of the phones linked to the sender now, each round, outside the full send
/// and its digest. Never kept: gone with the link.
const PHONES: u8 = 5;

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
    record: Box<dyn Record>,
    /// Each file's digest as it is on disk.
    saved: Digests,
    /// Saves nothing more (`stop`).
    stopped: bool,
    /// The links up now, by member (`run`): what `zero machines` says.
    linked: BTreeMap<Identity, usize>,
    /// `mesh.phones`: off, no phone is admitted or served, whatever the log holds.
    phones_switch: bool,
    /// The phones served now (`served_phones`), told again each time they change: what a phone's grant reads.
    phones: watch::Sender<BTreeSet<Identity>>,
    /// The phone links up here now, and each linked member's beacon: which phones are linked to it.
    phones_linked: BTreeMap<Identity, usize>,
    heard: BTreeMap<Identity, BTreeSet<[u8; 32]>>,
}

/// A phone link up (`Node::phone_up`): counted while it lives.
pub struct PhoneUp(Arc<Mutex<Node>>, Identity);

impl Drop for PhoneUp {
    fn drop(&mut self) {
        let mut node = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = node.phones_linked.get_mut(&self.1) {
            *count -= 1;
            if *count == 0 {
                node.phones_linked.remove(&self.1);
            }
        }
    }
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

fn framed<'a>(records: impl Iterator<Item = &'a [u8]>) -> Vec<u8> {
    records.flat_map(|r| [&(r.len() as u32).to_be_bytes()[..], r].concat()).collect()
}

impl Node {
    /// A new node in `folder` with `log` (a genesis, or a network it was admitted to), bound to it by `record`. Never
    /// over one there already.
    pub fn create(folder: &Path, machine: Machine, log: Log, record: Box<dyn Record>) -> Result<Node, String> {
        if folder.join(LOG).exists() {
            return Err(format!("{} holds a node already", folder.display()));
        }
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let mut node = Node::with(folder, machine, log, Config::default(), Store::default(), BTreeMap::new(), record);
        node.saved = FILES.map(|file| digest(&read(&folder.join(file)).unwrap_or_default()));
        node.save().map_err(|e| e.to_string())?;
        Ok(node)
    }

    /// This machine's node as a start finds it: the one `record` binds, or a new network of one when the record says
    /// none was made yet (none at all, or a create cut short before its first file: its record names an empty log, as
    /// none saved ever does). A folder there with no record, or a record with no folder, is refused: never a new
    /// network over what doesn't open.
    pub fn start(folder: &Path, machine: Machine, record: Box<dyn Record>) -> Result<Node, String> {
        let unmade = |kept: &[u8]| {
            kept.get(32..).is_some_and(|sets| sets.chunks(32 * FILES.len()).any(|set| set.get(..32) == Some(&digest(&[])[..])))
        };
        match (record.read(), folder.join(LOG).exists()) {
            (Some(kept), false) if !unmade(&kept) => Err("a record of a mesh folder that isn't there".into()),
            (_, false) => {
                let log = Log::new(&Log::genesis(&machine)).map_err(|e| format!("{e:?}"))?;
                Node::create(folder, machine, log, record)
            }
            (_, true) => Node::open(folder, machine, record),
        }
    }

    /// The node kept in `folder`, if `record` binds it: of the network it names, each file the one saved last. Every
    /// op and envelope is checked again: an op or envelope that doesn't check is refused, and so is a file cut short.
    pub fn open(folder: &Path, machine: Machine, mut record: Box<dyn Record>) -> Result<Node, String> {
        let kept = record.read().ok_or("no record of this machine's folder")?;
        let (root, digests) = kept.split_first_chunk::<32>().ok_or("a record cut short")?;
        let sets: Vec<&[u8]> = digests.chunks(32 * FILES.len()).collect();
        if !matches!(sets.len(), 1 | 2) || sets.iter().any(|set| set.len() != 32 * FILES.len()) {
            return Err("a record cut short".into());
        }
        let files = FILES.map(|file| read(&folder.join(file)));
        let mut saved = [[0; 32]; 4];
        for (at, file) in files.iter().enumerate() {
            saved[at] = digest(file.as_ref().map_err(String::clone)?);
            if !sets.iter().any(|set| set[32 * at..32 * (at + 1)] == saved[at]) {
                return Err(format!("{} isn't the one this machine saved last", FILES[at]));
            }
        }
        let [log_bytes, config_bytes, envelopes, outbox_bytes] = files.map(|file| file.unwrap_or_default());
        let ops = records(&log_bytes)?;
        let (first, rest) = ops.split_first().ok_or("no log in the folder")?;
        let mut log = Log::new(first).map_err(|e| format!("the log doesn't check: {e:?}"))?;
        if log.root() != *root {
            return Err("the folder holds another network's log".into());
        }
        for op in rest {
            log.add(op).map_err(|e| format!("an op in the log doesn't check: {e:?}"))?;
        }
        let mut config = Config::default();
        for op in records(&config_bytes)? {
            config.keep(&log, op).map_err(|e| format!("a config op doesn't check: {e:?}"))?;
        }
        // Once all are in, as an adoption may come after the op it keeps: a folder from before compaction compacts.
        config.compact();
        let store = Store::read(&envelopes, &machine, &log)?;
        let mut outbox = BTreeMap::new();
        for envelope in records(&outbox_bytes)? {
            let (to, name) = seal::sent(&machine, &log, envelope).map_err(|e| format!("an outbox envelope doesn't check: {e:?}"))?;
            outbox.insert((to, name), envelope.to_vec());
        }
        // A save cut short leaves the record with two digests a file; only the one on disk from now on.
        record.write(&[&root[..], &saved.concat()].concat()).map_err(|e| e.to_string())?;
        let mut node = Node::with(folder, machine, log, config, store, outbox, record);
        node.saved = saved;
        Ok(node)
    }

    fn with(
        folder: &Path, machine: Machine, log: Log, config: Config, store: Store, outbox: BTreeMap<([u8; 32], String), Vec<u8>>,
        record: Box<dyn Record>,
    ) -> Node {
        let members = watch::channel(log.members()).0;
        let (folder, pending, saved) = (folder.to_path_buf(), Pending::default(), [[0; 32]; 4]);
        Node {
            machine,
            folder,
            log,
            config,
            store,
            outbox,
            pending,
            members,
            record,
            saved,
            stopped: false,
            linked: BTreeMap::new(),
            phones_switch: false,
            phones: watch::channel(BTreeSet::new()).0,
            phones_linked: BTreeMap::new(),
            heard: BTreeMap::new(),
        }
    }

    /// Nothing saved from now on, as a zerod leaves for the next (a graceful restart): the next opens the folder as
    /// this one left it, and its record stays the one written last. Whatever comes after is refused as unsaved.
    pub fn stop(&mut self) {
        self.stopped = true
    }

    /// This machine's identity.
    pub fn identity(&self) -> Identity {
        self.machine.public()
    }

    /// The members linked to now.
    pub fn linked(&self) -> BTreeSet<Identity> {
        self.linked.keys().copied().collect()
    }

    /// What a pairing takes (pair.rs), so the node isn't held while the users confirm: this machine's keys, a copy
    /// of its log (the ops it sends), and its own config ops.
    pub fn for_pairing(&self) -> (Machine, Log, Vec<Vec<u8>>) {
        let machine = Machine { signing: self.machine.signing.clone(), noise: self.machine.noise.clone() };
        let mut ops = self.log.ops();
        let mut log = Log::new(ops.next().expect("a log has its genesis")).expect("its own genesis");
        for op in ops {
            log.add(op).expect("its own ops");
        }
        let own = self.config.own(&self.log, &self.machine.public().signing);
        (machine, log, own)
    }

    /// This machine's members, told again each time they change: what its links check (link.rs).
    pub fn members(&self) -> link::Members {
        self.members.subscribe()
    }

    /// This machine's keys, for a phone's admission and link (phone.rs).
    pub(super) fn machine(&self) -> &Machine {
        &self.machine
    }

    /// `mesh.phones`, on or off.
    pub fn set_phones(&mut self, on: bool) {
        self.phones_switch = on;
        self.phones.send_replace(self.served_phones());
        // Told as a change is, so the phones' live connections check their grant again (links.rs).
        self.members.send_replace(self.log.members());
    }

    /// Whether phones are admitted and served: the switch on, and every Mac saying it runs a build that knows a
    /// phone's record. One before it refuses a phone's admission and every op after it (phase8.md), so it falls
    /// behind its network for good: until it's updated, none. Why not, if not.
    pub fn phones_on(&self) -> Result<(), String> {
        if !self.phones_switch {
            return Err("mesh.phones is off in this Mac's settings".into());
        }
        let older: Vec<String> = (self.log.members().iter())
            .filter(|m| self.config.get(&self.log, &super::config::machine_key(&m.signing, super::links::PHONES)).is_none())
            .map(|m| match self.config.get(&self.log, &super::config::machine_key(&m.signing, super::links::NAME)) {
                Some(name) => String::from_utf8_lossy(&name).to_string(),
                None => format!("Mac {}", m.signing[..3].iter().map(|b| format!("{b:02x}")).collect::<String>()),
            })
            .collect();
        if older.is_empty() { Ok(()) } else { Err(format!("{} runs an older Zero: update it first", older.join(", "))) }
    }

    fn served_phones(&self) -> BTreeSet<Identity> {
        if self.phones_on().is_ok() { self.log.phones() } else { BTreeSet::new() }
    }

    /// The phones served now, told again each time they change.
    pub fn phones(&self) -> watch::Receiver<BTreeSet<Identity>> {
        self.phones.subscribe()
    }

    /// The phones served that are linked to this Mac, or to a member linked to it (its beacon).
    pub fn connected_phones(&self) -> BTreeSet<Identity> {
        let heard: BTreeSet<&[u8; 32]> = self.heard.values().flatten().collect();
        let served = self.phones.borrow();
        served.iter().filter(|p| self.phones_linked.contains_key(p) || heard.contains(&p.signing)).copied().collect()
    }

    /// A phone link up here, until the guard goes.
    pub fn phone_up(node: &Arc<Mutex<Node>>, phone: Identity) -> PhoneUp {
        *node.lock().unwrap().phones_linked.entry(phone).or_default() += 1;
        PhoneUp(node.clone(), phone)
    }

    /// The beacon a link sends each round: the phones linked here.
    fn beacon(&self) -> Vec<u8> {
        [&[PHONES][..], &self.phones_linked.keys().flat_map(|p| p.signing).collect::<Vec<u8>>()].concat()
    }

    /// A member's beacon, its last only, and only of phones this Mac's own log has.
    fn heard_beacon(&mut self, from: Identity, keys: &[u8]) {
        let phones: BTreeSet<[u8; 32]> = self.log.phones().iter().map(|p| p.signing).collect();
        let said = keys.as_chunks::<32>().0.iter().filter(|k| phones.contains(*k)).copied().collect();
        self.heard.insert(from, said);
    }

    /// A phone admitted by this machine (phone.rs): its record, signed under the id of `parents`, over the finished
    /// handshake that proved its key; then its name and tunnel key, as this machine's own config ops: all in one
    /// save, or none.
    pub fn admit_phone(
        &mut self, parents: &[Hash], record: &[u8], handshake: &crate::noise::Handshake, name: &str, tunnel: &[u8; 32], now: u64,
    ) -> Result<Identity, Refused> {
        let id = self.log.id(parents)?;
        let phone = Identity::open_member(&id, record).ok().filter(|p| p.phone).ok_or(Refused::Invalid(super::log::BAD_RECORD))?;
        let (count, config) = (self.log.count(), self.config.clone());
        let mut take = || {
            let op = self.log.admit(&self.machine, parents, record, handshake)?;
            self.log.add(&op)?;
            for (key, value) in
                [(phone_key(&phone.signing, PHONE_NAME), name.as_bytes()), (phone_key(&phone.signing, PHONE_TUNNEL), &tunnel[..])]
            {
                self.config.write(&self.machine, &self.log, Write::Set, &key, value, now)?;
            }
            self.changed()
        };
        take().inspect_err(|_| {
            self.log.truncate(count);
            self.config = config;
        })?;
        Ok(phone)
    }

    /// Each file that changed, in FILES' order, between the record with each file's digest before and after and the
    /// record with after alone.
    fn save(&mut self) -> std::io::Result<()> {
        if self.stopped {
            return Err(std::io::Error::other("the node is stopped"));
        }
        let files =
            [framed(self.log.all()), framed(self.config.ops()), self.store.bytes(), framed(self.outbox.values().map(Vec::as_slice))];
        let next = files.each_ref().map(|file| digest(file));
        if next == self.saved {
            return Ok(());
        }
        let root = self.log.root();
        self.record.write(&[&root[..], &self.saved.concat(), &next.concat()].concat())?;
        // Every changed file staged before any is put: one that can't be written leaves the folder as it was, and
        // memory is undone to match (audit 4, A4-2). ponytail: a put that fails midway leaves some put; rename
        // fails only on what an attacker can also do to the files themselves.
        let changed: Vec<usize> = (0..FILES.len()).filter(|at| next[*at] != self.saved[*at]).collect();
        for at in &changed {
            crate::mesh::stage_file(&self.folder.join(FILES[*at]), &files[*at])?;
        }
        for at in changed {
            crate::mesh::put_file(&self.folder.join(FILES[at]))?;
            self.saved[at] = next[at];
        }
        self.record.write(&[&root[..], &next.concat()].concat())
    }

    /// Kept, then the members told again; the outbox keeps only what's for members. Nothing is told unless it's
    /// saved (audit 4, A4-2): on a failed save the outbox is as it was, and the caller undoes the rest.
    fn changed(&mut self) -> Result<(), Refused> {
        let members = self.log.members();
        let outbox = self.outbox.clone();
        self.outbox.retain(|(to, _), _| members.iter().any(|m| m.noise == *to));
        if self.save().is_err() {
            self.outbox = outbox;
            return Err(Refused::Invalid(super::store::NOT_SAVED));
        }
        self.members.send_replace(members);
        let phones = self.served_phones();
        self.phones.send_if_modified(|served| std::mem::replace(served, phones.clone()) != phones);
        Ok(())
    }

    /// A log or config op, from a link or this machine: held until its log ops come (sync.rs). What a failed save
    /// leaves out is undone, so the op is taken again when it comes again.
    // ponytail: clones the config each op to undo it; an undo log if configs grow past hundreds of ops.
    pub fn take_op(&mut self, op: Vec<u8>) -> Result<(), Refused> {
        let (before, config_before) = ((self.log.count(), self.config.edits()), self.config.clone());
        let (log, config) = (&mut self.log, &mut self.config);
        self.pending.add(op, |op| if is_config(op) { config.add(log, op).map(|_| ()) } else { log.add(op).map(|_| ()) });
        if (self.log.count(), self.config.edits()) == before {
            return Ok(());
        }
        self.changed().inspect_err(|_| {
            self.log.truncate(before.0);
            self.config = config_before;
        })
    }

    /// An envelope for this machine (store.rs).
    pub fn take_envelope(&mut self, envelope: &[u8]) -> Result<(), Refused> {
        self.store.take(&self.machine, &self.log, envelope)?;
        self.changed()
    }

    /// A config write by this machine.
    pub fn write(&mut self, write: Write, key: &str, value: &[u8], now: u64) -> Result<(), Refused> {
        self.config.write(&self.machine, &self.log, write, key, value, now)?;
        self.changed()
    }

    /// This machine removes `whom` (its signing key), adopting what it set (config.rs): the adoptions saved first,
    /// then the removal, so a crash between leaves adoptions that change nothing yet, never a removal without them.
    pub fn remove(&mut self, whom: &[u8; 32], now: u64) -> Result<(), Refused> {
        let op = self.log.remove(&self.machine, &self.log.heads(), whom)?;
        self.config.adopt(&self.machine, &self.log, whom, now)?;
        self.changed()?;
        let count = self.log.count();
        self.log.add(&op)?;
        self.changed().inspect_err(|_| self.log.truncate(count))
    }

    /// What a pairing gave (pair.rs): the other network's ops, the join, then the other machine's own config ops,
    /// in one save, all or none; refused unless the other machine is a member then.
    pub fn join(&mut self, paired: &Paired) -> Result<(), Refused> {
        let (count, config) = (self.log.count(), self.config.clone());
        let mut take = || {
            for op in paired.theirs.iter().chain(&paired.join) {
                self.log.add(op)?;
            }
            for op in &paired.config {
                self.config.add(&self.log, op)?;
            }
            if !self.log.members().contains(&paired.them) {
                return Err(Refused::Invalid(super::log::NOT_A_MEMBER));
            }
            self.changed()
        };
        take().inspect_err(|_| {
            self.log.truncate(count);
            self.config = config;
        })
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

    /// A link message: an op or an envelope. Anything else, or one refused, changes nothing. False when it couldn't be
    /// saved: it's to come again.
    pub fn hear(&mut self, message: &[u8]) -> bool {
        let taken = match message.split_first() {
            Some((&LOG_OP | &CONFIG_OP, op)) => self.take_op(op.to_vec()),
            Some((&ENVELOPE, envelope)) => self.take_envelope(envelope),
            _ => Ok(()),
        };
        taken != Err(Refused::Invalid(super::store::NOT_SAVED))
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
pub async fn answer(node: Arc<Mutex<Node>>, (send, mut frames): Frames) -> Result<(), NotLinked> {
    let opening = link::first(&mut frames).await?;
    let link = answering(&node, &opening, (send, frames)).await?;
    run(node, link).await;
    Ok(())
}

/// A link from a member, its first frame read already: the handshake alone, so whoever answers knows when it's done
/// (tunnel.rs counts handshakes under way). A removed machine is told so.
pub async fn answering(node: &Arc<Mutex<Node>>, opening: &[u8], frames: Frames) -> Result<Link, NotLinked> {
    let (key, members) = {
        let node = node.lock().unwrap();
        (node.machine.noise.clone(), node.members())
    };
    let removal = |remote: &[u8; 32]| node.lock().unwrap().log.removal(remote);
    link::answer_after(&key, members, removal, opening, frames).await
}

/// Each ROUND, everything this machine has goes to the other, ended by its digest, unless the other's echo says it
/// took that send already; then this side's echo. What comes is taken. The two may keep different sets (a late op
/// one holds and doesn't send, a config op one keeps waiting): each echoes what the other sent, so both go quiet. A new
/// link echoes nothing yet, which asks for one full send. Ends once the link closes.
pub async fn run(node: Arc<Mutex<Node>>, mut link: Link) {
    let remote = link.remote;
    *node.lock().unwrap().linked.entry(remote).or_default() += 1;
    struct Up(Arc<Mutex<Node>>, Identity);
    impl Drop for Up {
        fn drop(&mut self) {
            let mut node = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(count) = node.linked.get_mut(&self.1) {
                *count -= 1;
                if *count == 0 {
                    node.linked.remove(&self.1);
                }
            }
        }
    }
    let _up = Up(node.clone(), remote);
    struct Heard(Arc<Mutex<Node>>, Identity);
    impl Drop for Heard {
        fn drop(&mut self) {
            self.0.lock().unwrap_or_else(|e| e.into_inner()).heard.remove(&self.1);
        }
    }
    let _heard = Heard(node.clone(), remote);
    let mut each = tokio::time::interval(ROUND);
    // What the other took of this side's, the other's last full send this side took, and whether all of the one
    // coming now was saved.
    let (mut echoed, mut heard, mut saved): (Option<Hash>, Option<Hash>, bool) = (None, None, true);
    let (mut rounds, mut last_heard) = (0u32, tokio::time::Instant::now());
    loop {
        tokio::select! {
            _ = each.tick() => {
                if last_heard.elapsed() > SILENT {
                    return;
                }
                rounds += 1;
                if rounds.is_multiple_of(REFRESH) {
                    echoed = None
                }
                let (mut round, beacon) = {
                    let node = node.lock().unwrap();
                    (node.round(&remote), node.beacon())
                };
                let sending = digest(&framed(round.iter().map(Vec::as_slice)));
                if echoed == Some(sending) {
                    round.clear()
                } else {
                    round.push([&[DONE][..], &sending].concat())
                }
                round.push(beacon);
                // Said even before a full send was taken (empty: none), so a silent link is one that ended.
                round.push([&[ECHO][..], heard.as_ref().map_or(&[][..], |heard| &heard[..])].concat());
                let sending = async {
                    for message in round {
                        if !link.send(&message).await {
                            return false;
                        }
                    }
                    true
                };
                if tokio::time::timeout(SILENT, sending).await != Ok(true) {
                    return;
                }
            }
            message = link.recv() => {
                let Some(message) = message else { return };
                last_heard = tokio::time::Instant::now();
                match message.split_first() {
                    Some((&ECHO, took)) => echoed = took.try_into().ok(),
                    Some((&PHONES, keys)) => node.lock().unwrap().heard_beacon(remote, keys),
                    Some((&DONE, sent)) => {
                        if saved {
                            heard = sent.try_into().ok()
                        }
                        saved = true
                    }
                    _ => saved &= node.lock().unwrap().hear(&message),
                }
            }
        }
    }
}
