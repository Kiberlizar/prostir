//! Which PCs the headset trusts and which connection has each of them, in one place.
//!
//! The rule is one: a PC is either trusted, with at most one connection, or it is not.
//! Four things happen to it, each in one step under one lock, whatever the order of the
//! threads that ask:
//!
//! - A connection takes its PC and learns whether it is trusted ([`claim`]).
//! - A connection that paired with its PC makes it trusted ([`paired`]), unless the PC
//!   was forgotten since the connection took it.
//! - Forgetting a PC makes it untrusted, marks the connection that has it as forgotten
//!   and returns it, to be left ([`forget`]).
//! - A connection that ends gives its PC back ([`release`]).
//!
//! So a connection that was told "trusted" is found by the Forget that comes after, one
//! that claims after the Forget is told "not trusted", and a pairing that ends after a
//! Forget of its connection keeps nothing: the connection's entry is the ticket the
//! Forget revokes. Every method changes the registry whole, so a panic in the middle of
//! one cannot leave it half done, and none of them calls into a connection: the caller
//! leaves the connection a method returns once the lock is let go.
//!
//! [`claim`]: Registry::claim
//! [`paired`]: Registry::paired
//! [`forget`]: Registry::forget
//! [`release`]: Registry::release

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::Current;
use crate::ids::PcId;

/// The trusted PCs' keys, and the connection each PC has.
#[derive(Default)]
pub(super) struct Registry {
    /// The PCs trusted, by key: those of the network thread's file, and those just
    /// paired with whose news it has not handled yet.
    trusted: BTreeSet<[u8; 32]>,
    /// The connection each PC has, never a second one to the same PC (the PC would
    /// take it for the headset coming back, and drop the first). Kept from the moment
    /// a dial took its PC, so also a connection the network thread has not heard of
    /// yet (its `Inbox::Opened` still queued behind the command being done).
    linked: BTreeMap<PcId, Linked>,
}

/// A connection that has a PC.
struct Linked {
    current: Arc<Current>,
    /// The PC was forgotten while this connection had it: nothing it pairs with is
    /// kept.
    forgotten: bool,
}

impl Registry {
    /// The PCs trusted at the start are those of `keys`, the network thread's file.
    pub(super) fn load(&mut self, keys: impl IntoIterator<Item = [u8; 32]>) {
        self.trusted = keys.into_iter().collect();
    }

    /// Takes the PC of `key` for the connection `current` and says whether the PC is
    /// trusted at this moment. `None`: another connection has the PC, and nothing
    /// changed.
    pub(super) fn claim(&mut self, key: &[u8; 32], current: &Arc<Current>) -> Option<bool> {
        match self.linked.entry(PcId::of(key)) {
            Entry::Occupied(_) => None,
            Entry::Vacant(v) => {
                v.insert(Linked {
                    current: Arc::clone(current),
                    forgotten: false,
                });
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
        self.linked.get(&pc).map(|l| Arc::clone(&l.current))
    }

    /// The connection `current`, which has the PC of `key`, paired with it: the PC is
    /// trusted from now on. `false` (and nothing changes) when the PC was forgotten
    /// while the connection had it.
    pub(super) fn paired(&mut self, key: &[u8; 32], current: &Arc<Current>) -> bool {
        match self.linked.get(&PcId::of(key)) {
            Some(l) if !l.forgotten && Arc::ptr_eq(&l.current, current) => {
                self.trusted.insert(*key);
                true
            }
            _ => false,
        }
    }

    /// Whether the PC of `key` is trusted now.
    pub(super) fn trusts(&self, key: &[u8; 32]) -> bool {
        self.trusted.contains(key)
    }

    /// The PC of `key` is not trusted: its file could not be written.
    pub(super) fn distrust(&mut self, key: &[u8; 32]) {
        self.trusted.remove(key);
    }

    /// PC `pc` is forgotten: no key of it is trusted, and the connection that has it,
    /// if any, is marked so that it keeps nothing and returned, to be left.
    pub(super) fn forget(&mut self, pc: PcId) -> Option<Arc<Current>> {
        self.trusted.retain(|k| PcId::of(k) != pc);
        let linked = self.linked.get_mut(&pc)?;
        linked.forgotten = true;
        Some(Arc::clone(&linked.current))
    }
}

#[cfg(test)]
mod tests;
