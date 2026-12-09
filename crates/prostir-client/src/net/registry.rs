//! Which PCs the headset trusts and which connection has each of them, in one place.
//!
//! The rule is one: a PC is either trusted, with at most one connection, or it is not.
//! A connection takes its PC and learns whether it is trusted in one step ([`claim`]),
//! and forgetting a PC makes it untrusted and finds the connection that has it in one
//! step too ([`forget`]). Whatever the order of the threads, a connection that was told
//! "trusted" is found by the Forget that comes after, and one that comes after the
//! Forget is told "not trusted". Every method changes the registry whole, so a panic
//! in the middle of one cannot leave it half done, and none of them calls into a
//! connection: the caller leaves the connection a method returns once the lock is
//! let go.
//!
//! [`claim`]: Registry::claim
//! [`forget`]: Registry::forget

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::Current;
use crate::ids::PcId;

/// The trusted PCs' keys, the connection each PC has, and how many times each was
/// forgotten.
#[derive(Default)]
pub(super) struct Registry {
    /// As the network thread's file has them, kept in step by it.
    trusted: BTreeSet<[u8; 32]>,
    /// The connection each PC has, never a second one to the same PC (the PC would
    /// take it for the headset coming back, and drop the first). Kept from the moment
    /// a dial took its PC, so also a connection the network thread has not heard of
    /// yet (its `Inbox::Opened` still queued behind the command being done).
    linked: BTreeMap<PcId, Arc<Current>>,
    /// How many times each PC was forgotten. A pairing takes its PC's count when it
    /// begins and carries it in its news (`Inbox::Trusted`): one that ends in the same
    /// moment as a Forget, with its news queued behind it, must not bring the PC back.
    forgets: BTreeMap<PcId, u32>,
}

impl Registry {
    /// The trusted PCs are those of `keys` from now on.
    pub(super) fn set_trusted(&mut self, keys: impl IntoIterator<Item = [u8; 32]>) {
        self.trusted = keys.into_iter().collect();
    }

    /// Takes the PC of `key` for the connection `current` and says whether the PC is
    /// trusted at this moment. `None`: another connection has the PC, and nothing
    /// changed.
    pub(super) fn claim(&mut self, key: &[u8; 32], current: &Arc<Current>) -> Option<bool> {
        match self.linked.entry(PcId::of(key)) {
            Entry::Occupied(_) => None,
            Entry::Vacant(v) => {
                v.insert(Arc::clone(current));
                Some(self.trusted.contains(key))
            }
        }
    }

    /// The connection of PC `pc` is over.
    pub(super) fn release(&mut self, pc: PcId) {
        self.linked.remove(&pc);
    }

    /// The connection that has PC `pc` now.
    pub(super) fn holder(&self, pc: PcId) -> Option<Arc<Current>> {
        self.linked.get(&pc).map(Arc::clone)
    }

    /// How many times PC `pc` was forgotten so far.
    pub(super) fn forgets(&self, pc: PcId) -> u32 {
        self.forgets.get(&pc).copied().unwrap_or(0)
    }

    /// PC `pc` is forgotten: the trusted PCs are those of `keys` (the file after the
    /// Forget) from now on, what pairing with it began before this is stale, and the
    /// connection that has the PC, if any, is returned to be left.
    pub(super) fn forget(
        &mut self,
        pc: PcId,
        keys: impl IntoIterator<Item = [u8; 32]>,
    ) -> Option<Arc<Current>> {
        let n = self.forgets.entry(pc).or_insert(0);
        *n = n.wrapping_add(1);
        self.set_trusted(keys);
        self.holder(pc)
    }
}

#[cfg(test)]
mod tests;
