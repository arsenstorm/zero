//! The envelope store (docs/mesh.md, Security): each secret's value as this machine has it, by name. The newest
//! generation wins. Of two at one generation (two members rotating at once), the one whose value hashes lower wins,
//! so every machine keeps the same whatever order they came in. The envelope's own hash can't break the tie: each
//! recipient's envelope is sealed apart, so each would choose differently.
//!
//! What's kept is the envelopes themselves, sealed to this machine, so its file holds no plaintext. Reading the file
//! back checks each again, its sender a member as the envelope's own ops have it (`seal::open_kept`): a value from a
//! member removed since stays until it's rotated.
//!
//! A removed machine held every secret (no levels), so a removal leaves each value kept before it stale: still the
//! value, flagged, until a rotation seals a new one to the members left. Two rotating at once resolve as any tie.
//!
//! So a value sealed after more removals is the newer, before any generation: a rotation after a removal replaces
//! every value from before it, the one with the highest generation a removed machine could choose too.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::log::{Hash, Log, Refused};
use super::seal::{NOT_SEALED, Opened, open, open_kept, seal, seal_to_members};
use super::{Identity, Machine};

use Refused::Invalid;

pub const OLDER: &str = "an older generation than the one kept";
pub const REPLAYED: &str = "the value already kept";
pub const LOSES: &str = "a value at the kept generation that loses the tie";
pub const NOT_SAVED: &str = "the store's file couldn't be written";
pub const LAST_GENERATION: &str = "no generation past the kept one";

struct Entry {
    opened: Opened,
    rank: Hash,
    envelope: Vec<u8>,
}

/// A value's place in a tie: the same on every machine that opens it.
fn rank(opened: &Opened) -> Hash {
    let name = opened.name.as_bytes();
    Sha256::new()
        .chain_update(b"zero mesh value")
        .chain_update([name.len() as u8])
        .chain_update(name)
        .chain_update(opened.generation.to_be_bytes())
        .chain_update(&opened.value)
        .finalize()
        .into()
}

/// In memory alone (`default`), or kept in a file (`open`).
#[derive(Default)]
pub struct Store {
    kept: BTreeMap<String, Entry>,
    file: Option<PathBuf>,
}

impl Store {
    /// The store kept in `file`, none there yet if it doesn't exist, saved there after each change. Every envelope in
    /// it must check and open for `me`, or none is taken: a file changed, cut or someone else's is refused.
    pub fn open(file: &Path, me: &Machine, log: &Log) -> Result<Store, String> {
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e.to_string()),
        };
        let mut store = Store::read(&bytes, me, log)?;
        store.file = Some(file.to_path_buf());
        Ok(store)
    }

    /// A store from what `bytes` (as `bytes` gives) holds, checked as `open` does, kept by its caller (node.rs).
    pub fn read(bytes: &[u8], me: &Machine, log: &Log) -> Result<Store, String> {
        let mut store = Store::default();
        let mut rest = bytes;
        while !rest.is_empty() {
            let (length, after) = rest.split_first_chunk::<4>().ok_or("the store's file is cut short")?;
            let length = u32::from_be_bytes(*length) as usize;
            let envelope = after.get(..length).ok_or("the store's file is cut short")?;
            let opened = open_kept(me, log, envelope).map_err(|e| format!("an envelope in the store's file doesn't check: {e:?}"))?;
            store.keep(log, opened, envelope).map_err(|e| format!("the store's file holds a value twice: {e:?}"))?;
            rest = &after[length..];
        }
        Ok(store)
    }

    /// What `read` reads back: each envelope kept, length first.
    pub fn bytes(&self) -> Vec<u8> {
        self.kept.values().flat_map(|e| [(e.envelope.len() as u32).to_be_bytes().to_vec(), e.envelope.clone()]).flatten().collect()
    }

    /// An envelope for this machine, from a member now: kept if it's the newest value of its secret.
    pub fn take(&mut self, me: &Machine, log: &Log, envelope: &[u8]) -> Result<(), Refused> {
        let opened = open(me, log, envelope)?;
        let name = opened.name.clone();
        let previous = self.keep(log, opened, envelope)?;
        if self.save().is_err() {
            match previous {
                Some(entry) => self.kept.insert(name, entry),
                None => self.kept.remove(&name),
            };
            return Err(Invalid(NOT_SAVED));
        }
        Ok(())
    }

    /// The value of the secret `name`, as kept.
    pub fn get(&self, name: &str) -> Option<&Opened> {
        self.kept.get(name).map(|entry| &entry.opened)
    }

    /// The names whose value was kept from before a removal this log holds: each to rotate. A value whose ops this
    /// log doesn't hold is stale too.
    pub fn stale(&self, log: &Log) -> Vec<String> {
        self.kept.iter().filter(|(_, e)| log.removed_since(&e.opened.parents).unwrap_or(true)).map(|(name, _)| name.clone()).collect()
    }

    /// A new value of `name` after this log's heads, one generation past the kept one (or 1, past the last, after a
    /// removal it's from before: the removal makes it newer): this machine's own envelope taken here, every other member's given back to send. Nothing is kept
    /// unless every member's was sealed.
    pub fn rotate(&mut self, me: &Machine, log: &Log, name: &str, value: &[u8]) -> Result<Vec<(Identity, Vec<u8>)>, Refused> {
        let generation = match self.kept.get(name) {
            None => 1,
            Some(e) => match e.opened.generation.checked_add(1) {
                Some(next) => next,
                None if log.removed_since(&e.opened.parents)? => 1,
                None => return Err(Invalid(LAST_GENERATION)),
            },
        };
        let others = seal_to_members(me, log, name, generation, value)?;
        self.take(me, log, &seal(me, log, &me.public(), name, generation, value).ok_or(Invalid(NOT_SEALED))?)?;
        Ok(others)
    }

    /// The names kept.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.kept.keys().map(String::as_str)
    }

    /// Keeps `opened` if it wins over what's kept, giving back what it replaced: the one after more removals, then
    /// the newer generation, then the tie.
    fn keep(&mut self, log: &Log, opened: Opened, envelope: &[u8]) -> Result<Option<Entry>, Refused> {
        let rank = rank(&opened);
        if let Some(kept) = self.kept.get(&opened.name) {
            // As the log has them now: a removal its ops follow can count for nothing since (a removed machine's).
            let (removals, kept_removals) = (log.removals_before(&opened.parents)?, log.removals_before(&kept.opened.parents)?);
            let newer = (removals, opened.generation).cmp(&(kept_removals, kept.opened.generation));
            match (newer, rank.cmp(&kept.rank)) {
                (Ordering::Less, _) => return Err(Invalid(OLDER)),
                (Ordering::Equal, Ordering::Equal) => return Err(Invalid(REPLAYED)),
                (Ordering::Equal, Ordering::Greater) => return Err(Invalid(LOSES)),
                _ => {}
            }
        }
        Ok(self.kept.insert(opened.name.clone(), Entry { opened, rank, envelope: envelope.to_vec() }))
    }

    /// The whole store written anew (`write_file`): a crash leaves the old one or the new.
    fn save(&self) -> std::io::Result<()> {
        match &self.file {
            Some(file) => super::write_file(file, &self.bytes()),
            None => Ok(()),
        }
    }
}
