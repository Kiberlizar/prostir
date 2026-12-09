//! Locks that outlive a panic in another thread. A panic while a lock was held marks it
//! poisoned; every other thread that took it then panicked too, and one failure ended
//! the whole program. The state behind these locks is changed by assigning whole values
//! in short sections, so what a panicked thread left is whole and the others go on.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// `m` locked, also when a thread panicked while holding it.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Waits on `changed` with `guard` until notified, also when the lock was poisoned.
pub(crate) fn wait<'a, T>(changed: &Condvar, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
    changed.wait(guard).unwrap_or_else(PoisonError::into_inner)
}

/// Waits on `changed` with `guard` until notified or `limit` has passed, also when the
/// lock was poisoned.
pub(crate) fn wait_timeout<'a, T>(
    changed: &Condvar,
    guard: MutexGuard<'a, T>,
    limit: Duration,
) -> MutexGuard<'a, T> {
    changed
        .wait_timeout(guard, limit)
        .unwrap_or_else(PoisonError::into_inner)
        .0
}
