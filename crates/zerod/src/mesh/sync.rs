//! Membership sync (docs/mesh.md, Sync): two members linked send each other their logs' ops, which may come in any
//! order, more than once, or before their parents. An op whose parents haven't come is held until they do; one the
//! log refuses is dropped. Duplicates change nothing (`Log::add`).

use super::log::{Log, Refused};

/// Ops held at most: far over a user's log, so only a member misbehaving reaches it; the oldest go first.
const MOST_HELD: usize = 100_000;

/// The ops waiting for their parents.
#[derive(Default)]
pub struct Pending {
    held: Vec<Vec<u8>>,
}

impl Pending {
    /// Adds `op`, then every held op it lets in, until none more goes: whether the log took anything new.
    // ponytail: rescans every held op after each one that goes in, O(held²); index by missing parent if logs grow.
    pub fn add(&mut self, log: &mut Log, op: Vec<u8>) -> bool {
        let before = log.ops().count();
        self.held.push(op);
        loop {
            let mut went = false;
            self.held.retain(|op| match log.add(op) {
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
        log.ops().count() != before
    }
}
