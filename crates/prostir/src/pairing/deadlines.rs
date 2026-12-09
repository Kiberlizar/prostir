//! One timer for the setup deadlines of every connection being set up. Each read has
//! its own timeout (`set_read_timeout`), but a peer that sends a byte now and then,
//! each within it, would hold its connection's setup for hours: the timer closes a
//! connection whose setup is not done in time. One thread for all connections, asleep
//! until the earliest deadline (with none, until one comes).
//!
//! Its lock is taken alone and only for a moment: a connection is closed after it is
//! let go.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use log::warn;
use prostir_proto::link::Closer;

/// The timer; its thread ends once this is dropped.
pub struct Deadlines {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    /// Rung when a deadline comes, moves or goes, and to stop.
    ring: Condvar,
}

struct State {
    /// The connections watched, by their number: when each is closed, and how.
    due: BTreeMap<u64, (Instant, Closer)>,
    /// The number of the last connection watched.
    last: u64,
    stop: bool,
}

/// Takes the lock, a poisoned one too: every section under it assigns whole values.
fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Deadlines {
    /// The timer, its thread started.
    pub fn start() -> io::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                due: BTreeMap::new(),
                last: 0,
                stop: false,
            }),
            ring: Condvar::new(),
        });
        let timer = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("deadlines".into())
            .spawn(move || run(&timer))?;
        Ok(Self { shared })
    }

    /// Closes the connection with `closer` once `after` passed, unless the [`Watch`]
    /// is dropped before.
    pub fn watch(&self, closer: Closer, after: Duration) -> Watch {
        let mut state = lock(&self.shared.state);
        state.last += 1;
        let number = state.last;
        state.due.insert(number, (Instant::now() + after, closer));
        drop(state);
        self.shared.ring.notify_all();
        Watch {
            shared: Arc::clone(&self.shared),
            number,
        }
    }

    /// The connections watched now.
    #[cfg(test)]
    fn watched(&self) -> usize {
        lock(&self.shared.state).due.len()
    }
}

impl Drop for Deadlines {
    fn drop(&mut self) {
        lock(&self.shared.state).stop = true;
        self.shared.ring.notify_all();
    }
}

/// One connection's deadline: gone when this is dropped.
pub struct Watch {
    shared: Arc<Shared>,
    number: u64,
}

impl Watch {
    /// The connection is closed `after` from now instead.
    pub fn extend(&self, after: Duration) {
        let mut state = lock(&self.shared.state);
        if let Some((at, _)) = state.due.get_mut(&self.number) {
            *at = Instant::now() + after;
        }
        drop(state);
        self.shared.ring.notify_all();
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        lock(&self.shared.state).due.remove(&self.number);
        self.shared.ring.notify_all();
    }
}

/// The timer's thread: closes each connection at its deadline, until stopped.
fn run(shared: &Shared) {
    let mut state = lock(&shared.state);
    loop {
        if state.stop {
            return;
        }
        let now = Instant::now();
        let over: Vec<u64> = state
            .due
            .iter()
            .filter(|(_, (at, _))| *at <= now)
            .map(|(number, _)| *number)
            .collect();
        if !over.is_empty() {
            let closers: Vec<Closer> = over
                .iter()
                .filter_map(|number| state.due.remove(number))
                .map(|(_, closer)| closer)
                .collect();
            drop(state);
            for closer in closers {
                warn!("connection setup took too long: closing it");
                closer.close();
            }
            state = lock(&shared.state);
            continue;
        }
        let next = state.due.values().map(|(at, _)| *at).min();
        state = match next {
            None => shared
                .ring
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner),
            Some(at) => {
                shared
                    .ring
                    .wait_timeout(state, at.saturating_duration_since(now))
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A closer that notes it was called.
    fn closer() -> (Closer, Arc<AtomicBool>) {
        let closed = Arc::new(AtomicBool::new(false));
        let noted = Arc::clone(&closed);
        (
            Closer::new(move || noted.store(true, Ordering::SeqCst)),
            closed,
        )
    }

    /// Waits up to 5 s for `closed` to be set; whether it was.
    fn closed_soon(closed: &AtomicBool) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if closed.load(Ordering::SeqCst) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    /// One timer for several connections: each is closed at its own deadline, one put
    /// off is closed later, and one whose watch is dropped (its setup done) never.
    #[test]
    fn one_timer_closes_each_connection_at_its_deadline() {
        let deadlines = Deadlines::start().unwrap();
        let (soon, soon_closed) = closer();
        let (later, later_closed) = closer();
        let (done, done_closed) = closer();
        let start = Instant::now();
        let _soon = deadlines.watch(soon, Duration::from_millis(100));
        let later = deadlines.watch(later, Duration::from_millis(100));
        later.extend(Duration::from_millis(600));
        let done = deadlines.watch(done, Duration::from_millis(200));
        drop(done);
        assert!(closed_soon(&soon_closed), "the first deadline");
        assert!(start.elapsed() >= Duration::from_millis(100));
        assert!(!later_closed.load(Ordering::SeqCst), "put off");
        assert!(closed_soon(&later_closed), "the deadline put off");
        assert!(start.elapsed() >= Duration::from_millis(600));
        assert!(!done_closed.load(Ordering::SeqCst), "its setup was done");
        drop(later);
        assert_eq!(deadlines.watched(), 0, "closed or let go, none is left");
    }
}
