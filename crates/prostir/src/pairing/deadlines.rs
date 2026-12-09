//! One timer for the setup deadlines of every connection being set up. Each read has
//! its own timeout (`set_read_timeout`), but a peer that sends a byte now and then,
//! each within it, would hold its connection's setup for hours: the timer closes a
//! connection whose setup is not done in time. One thread for all connections, asleep
//! until the earliest deadline (with none, until one comes).
//!
//! Two kinds of lock, never one inside the other: the timer's list, taken only for a
//! moment, and each connection's closer (its slot), under which the timer closes the
//! connection and the setup says it is done. So a setup is either done before its
//! deadline, and never closed after, or hears that it was closed.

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

/// A connection's closer: taken by the timer as it closes the connection, or by the
/// setup as it is done.
type Slot = Arc<Mutex<Option<Closer>>>;

struct State {
    /// The connections watched, by their number: when each is closed, and its slot.
    due: BTreeMap<u64, (Instant, Slot)>,
    /// The number of the last connection watched.
    last: u64,
    stop: bool,
}

/// Takes a lock, a poisoned one too: every section under these locks assigns whole
/// values.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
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
    /// is done (or dropped) before.
    pub fn watch(&self, closer: Closer, after: Duration) -> Watch {
        let slot = Arc::new(Mutex::new(Some(closer)));
        let mut state = lock(&self.shared.state);
        state.last += 1;
        let number = state.last;
        state
            .due
            .insert(number, (Instant::now() + after, Arc::clone(&slot)));
        drop(state);
        self.shared.ring.notify_all();
        Watch {
            shared: Arc::clone(&self.shared),
            number,
            slot,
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

/// One connection's deadline: gone when this is done or dropped.
pub struct Watch {
    shared: Arc<Shared>,
    number: u64,
    slot: Slot,
}

impl Watch {
    /// The connection is closed `after` from now instead. `false` when its deadline
    /// passed already: it is closed (or being closed).
    pub fn extend(&self, after: Duration) -> bool {
        let mut state = lock(&self.shared.state);
        let watched = match state.due.get_mut(&self.number) {
            Some((at, _)) => {
                *at = Instant::now() + after;
                true
            }
            None => false,
        };
        drop(state);
        self.shared.ring.notify_all();
        watched && lock(&self.slot).is_some()
    }

    /// The setup is done: the connection is never closed for its deadline from now on.
    /// `false` when it was closed already, the deadline having passed.
    pub fn done(self) -> bool {
        lock(&self.slot).take().is_some()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        lock(&self.shared.state).due.remove(&self.number);
        self.shared.ring.notify_all();
        lock(&self.slot).take();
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
            let slots: Vec<Slot> = over
                .iter()
                .filter_map(|number| state.due.remove(number))
                .map(|(_, slot)| slot)
                .collect();
            drop(state);
            for slot in slots {
                // Under its slot's lock: a setup done meanwhile took the closer first,
                // or hears that it was closed.
                let mut slot = lock(&slot);
                if let Some(closer) = slot.take() {
                    warn!("connection setup took too long: closing it");
                    closer.close();
                }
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
        let soon = deadlines.watch(soon, Duration::from_millis(100));
        let later = deadlines.watch(later, Duration::from_millis(100));
        assert!(later.extend(Duration::from_millis(600)));
        let done = deadlines.watch(done, Duration::from_millis(200));
        assert!(done.done(), "done in time");
        assert!(closed_soon(&soon_closed), "the first deadline");
        assert!(start.elapsed() >= Duration::from_millis(100));
        assert!(!soon.extend(Duration::from_secs(60)), "too late to put off");
        assert!(!soon.done(), "it was closed");
        assert!(!later_closed.load(Ordering::SeqCst), "put off");
        assert!(closed_soon(&later_closed), "the deadline put off");
        assert!(start.elapsed() >= Duration::from_millis(600));
        assert!(!done_closed.load(Ordering::SeqCst), "its setup was done");
        drop(later);
        assert_eq!(deadlines.watched(), 0, "closed or let go, none is left");
    }

    /// A setup done at the very moment its deadline passes is either done (and never
    /// closed) or hears that it was closed: never both, never neither.
    #[test]
    fn a_setup_done_as_its_deadline_passes_is_closed_or_not() {
        let deadlines = Deadlines::start().unwrap();
        for round in 0..300u32 {
            let (closer, closed) = closer();
            let watch = deadlines.watch(closer, Duration::from_micros(u64::from(round % 7)));
            // A moment's work, as long as the timer may take to come.
            for _ in 0..(round % 13) * 100 {
                std::hint::spin_loop();
            }
            let done = watch.done();
            // A close that did not happen by now never does.
            std::thread::sleep(Duration::from_millis(1));
            assert_ne!(
                done,
                closed.load(Ordering::SeqCst),
                "round {round}: done {done}"
            );
        }
    }
}
