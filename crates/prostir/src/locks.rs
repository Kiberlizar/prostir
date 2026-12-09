//! The order in which the data path's locks are taken, and the mutex that keeps it.
//!
//! Frames, sound and the pointer are too many for the control loop's events, so a few
//! structures are shared between threads (ARCHITECTURE.md, section 3). Their locks are
//! taken in one order, by [`Level`], from the top down:
//!
//! 1. [`Level::Router`]: the router's routes and delivery state (`Router::inner`).
//! 2. [`Level::RouterNote`]: the router's small locks, each taken alone and only for a
//!    moment: where a screenshot waits for a keyframe (`Router::snapshot`) and where
//!    the router sends its events (`Router::events`).
//! 3. [`Level::Outbox`]: one session's queues (`Outbox::state`).
//!
//! A thread that holds a lock takes only locks of a lower level (a larger number), and
//! never two of one level: never two outboxes at once, never the router while it holds
//! an outbox. Below all of these come the locks inside an encoder's pause and gate and
//! GStreamer's own, and the event channel: whoever holds them takes none of the above.
//!
//! [`Ordered`] is a mutex that knows its level. Built with debug assertions (the unit
//! tests and `cargo e2e`), each thread keeps the levels it holds, and taking a lock out
//! of order panics at once, naming both, instead of deadlocking one day under load. A
//! release build keeps nothing: the guard is the mutex's own.
//!
//! A poisoned lock is taken all the same (see CONTRIBUTING.md, "Mutex poisoning"):
//! every section under these locks assigns whole values, so a panic in one leaves the
//! data valid, and the panic stays the failure of its own thread.

use std::ops::{Deref, DerefMut};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Where a lock stands in the order: a thread holding one takes only larger ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// The router's routes and delivery state.
    Router = 1,
    /// One of the router's small locks, taken alone and only for a moment.
    RouterNote = 2,
    /// A session's outbox.
    Outbox = 3,
}

/// A mutex taken at its [`Level`] of the order.
#[derive(Debug)]
pub struct Ordered<T> {
    level: Level,
    mutex: Mutex<T>,
}

impl<T> Ordered<T> {
    pub const fn new(level: Level, value: T) -> Self {
        Self {
            level,
            mutex: Mutex::new(value),
        }
    }

    /// Takes the lock (a poisoned one too); out of order, a debug build panics first.
    pub fn lock(&self) -> Locked<'_, T> {
        let held = Held::enter(self.level);
        let guard = self.mutex.lock().unwrap_or_else(PoisonError::into_inner);
        Locked { guard, _held: held }
    }
}

/// An [`Ordered`] mutex, held.
pub struct Locked<'a, T> {
    // Field order matters: the mutex is let go before its level is.
    guard: MutexGuard<'a, T>,
    _held: Held,
}

impl<T> Locked<'_, T> {
    /// Lets go of the lock until `ring` rings or `wait` passes, then holds it again.
    /// The level stays held meanwhile: a thread that waits takes nothing else.
    pub fn wait_timeout(self, ring: &Condvar, wait: Duration) -> Self {
        let Locked { guard, _held: held } = self;
        let guard = ring
            .wait_timeout(guard, wait)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
        Locked { guard, _held: held }
    }
}

impl<T> Deref for Locked<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for Locked<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

/// The note that this thread holds a lock of one level (debug builds only).
struct Held {
    #[cfg(debug_assertions)]
    level: Level,
}

#[cfg(debug_assertions)]
thread_local! {
    /// The levels this thread holds, in the order taken.
    static HELD: std::cell::RefCell<Vec<Level>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Held {
    /// Notes `level` as held by this thread; panics if it holds one at or below it.
    #[cfg(debug_assertions)]
    fn enter(level: Level) -> Self {
        HELD.with(|held| {
            let mut held = held.borrow_mut();
            if let Some(top) = held.iter().max().copied()
                && top >= level
            {
                // Let go first, so the panic's own unwinding finds nothing amiss.
                drop(held);
                panic!(
                    "lock order: {level:?} taken while {top:?} is held (see locks.rs: a \
                     thread takes only lower levels)"
                );
            }
            held.push(level);
        });
        Self { level }
    }

    #[cfg(not(debug_assertions))]
    fn enter(_level: Level) -> Self {
        Self {}
    }
}

#[cfg(debug_assertions)]
impl Drop for Held {
    fn drop(&mut self) {
        // Guards may go in any order: the last note of this level goes.
        HELD.with(|held| {
            let mut held = held.borrow_mut();
            if let Some(i) = held.iter().rposition(|l| *l == self.level) {
                held.remove(i);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Down the order is allowed, and a lock let go can be taken again after one below
    /// it, guards going in any order.
    #[test]
    fn locks_taken_down_the_order_pass() {
        let router = Ordered::new(Level::Router, 1);
        let note = Ordered::new(Level::RouterNote, 2);
        let outbox = Ordered::new(Level::Outbox, 3);
        let r = router.lock();
        let n = note.lock();
        drop(n);
        let o = outbox.lock();
        drop(r);
        drop(o);
        let o = outbox.lock();
        drop(o);
        let r = router.lock();
        assert_eq!(*r + *outbox.lock(), 4);
    }

    /// The router taken while an outbox is held is out of order: a debug build says so
    /// at once.
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "lock order: Router taken while Outbox is held")]
    fn the_router_under_an_outbox_panics() {
        let router = Ordered::new(Level::Router, ());
        let outbox = Ordered::new(Level::Outbox, ());
        let _o = outbox.lock();
        let _r = router.lock();
    }

    /// Two locks of one level at once are out of order too (two outboxes).
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "lock order: Outbox taken while Outbox is held")]
    fn two_outboxes_at_once_panic() {
        let one = Ordered::new(Level::Outbox, ());
        let two = Ordered::new(Level::Outbox, ());
        let _a = one.lock();
        let _b = two.lock();
    }

    /// A thread that panicked holding a lock leaves it usable: the next one takes it,
    /// and the panicking thread's note of it went with it.
    #[test]
    fn a_poisoned_lock_is_taken_all_the_same() {
        let shared = std::sync::Arc::new(Ordered::new(Level::Outbox, 5));
        let other = std::sync::Arc::clone(&shared);
        let panicked = std::thread::spawn(move || {
            let _held = other.lock();
            panic!("on purpose");
        })
        .join();
        assert!(panicked.is_err());
        assert_eq!(*shared.lock(), 5);
    }
}
