//! Locks that outlive a panic in another thread. A panic while a lock was held marks it
//! poisoned, and every thread that took it afterwards used to panic too: one failure in
//! the bus's thread or a job's thread ended the whole window. What these locks guard is
//! changed by assigning whole values in short sections (a queue, a flag, a handle), so
//! what a panicked thread left is whole and the others go on.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// `m` locked, also when a thread panicked while holding it.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Waits on `changed` with `guard` until notified, also when the lock was poisoned.
pub(crate) fn wait<'a, T>(changed: &Condvar, guard: MutexGuard<'a, T>) -> MutexGuard<'a, T> {
    changed.wait(guard).unwrap_or_else(PoisonError::into_inner)
}
