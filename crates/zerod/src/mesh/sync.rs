//! Sync (docs/mesh.md, Sync): two members linked send each other their ops (the log's, config's), which may come in
//! any order, more than once, or before the log ops they name. An op whose log ops haven't come is held until they
//! do; one refused is dropped. Duplicates change nothing (`Log::add`, `Config::add`).

use super::log::Refused;

/// Ops held at most, and their bytes: far over a user's log, so only a member misbehaving (or one carrying a removed
/// machine's ops it hasn't heard are late) reaches either; the oldest go first, and the sender sends them again.
const MOST_HELD: usize = 100_000;
pub const MOST_HELD_BYTES: usize = 64 << 20;

/// The ops waiting for their parents.
#[derive(Default)]
pub struct Pending {
    held: Vec<Vec<u8>>,
}

impl Pending {
    /// Adds `op` by `add` (to the log, or config), then every held op it lets in, until none more goes.
    // ponytail: rescans every held op after each one that goes in, O(held²); index by missing parent if logs grow.
    pub fn add(&mut self, op: Vec<u8>, mut add: impl FnMut(&[u8]) -> Result<(), Refused>) {
        self.held.push(op);
        loop {
            let mut went = false;
            self.held.retain(|op| match add(op) {
                Ok(_) => {
                    went = true;
                    false
                }
                Err(Refused::ParentsMissing) => true,
                Err(Refused::Invalid(_)) => false,
            });
            if !went {
                break;
            }
        }
        let over = self.held.len().saturating_sub(MOST_HELD);
        self.held.drain(..over);
        let mut bytes: usize = self.held.iter().map(Vec::len).sum();
        while bytes > MOST_HELD_BYTES {
            bytes -= self.held.remove(0).len();
        }
    }
}
