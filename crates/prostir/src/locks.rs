//! The order in which the data path's locks are taken, and the mutex that keeps it.
//!
//! Frames, sound and the pointer are too many for the control loop's events, so a few
//! structures are shared between threads (ARCHITECTURE.md, section 3). Their locks are
//! taken in one order, by [`Level`], from the top down:
//!
//! 1. [`Level::Router`]: the router's list of the streams and the route table it hands
//!    them (`Router::inner`). No encoder takes it.
//! 2. [`Level::Stream`]: one stream's sender (`StreamTx::slot`) or the sound's
//!    (`SoundTx`): what its frames need, its copy of the route table. Its encoder takes
//!    it for each frame; the control loop and the desktop's worker through the router.
//!    Never two at once, so two encoders never wait for each other but at one outbox.
//! 3. [`Level::Cursor`]: the mouse pointer's sender (`cursor::CursorTx`): the pointer,
//!    what each headset was told of it, where each stream's picture is, its copy of the
//!    route table. Taken alone by the desktop's pointer thread and the input thread
//!    for each move or touch, by the desktop's worker and the control loop (through the
//!    router too), and by an encoder under its stream's lock as it says a new size.
//! 4. [`Level::Outbox`]: one session's queues and what its headset has of each stream
//!    and of the sound (`Outbox::state`).
//! 5. [`Level::Route`]: one session's input route (`input::route::Route`), taken alone
//!    by the session's reader, which hands an event to the input thread's channel while
//!    it holds it, and by the control loop to replace the snapshot.
//! 6. [`Level::Quota`]: a session's places in a queue (`events::Quota`): the control
//!    loop's, and the input thread's. Taken by the session's reader as it waits for a
//!    place, and by whoever drops what holds one (the control loop, the input thread,
//!    the reader as its input route refuses an event under [`Level::Route`]).
//! 7. [`Level::Latest`]: one session's newest messages where only the newest counts
//!    (`session::Latest`), taken alone by its reader and by the control loop.
//!
//! A thread that holds a lock takes only locks of a lower level (a larger number), and
//! never two of one level: never two outboxes or two streams at once, never the router
//! while it holds a stream, the pointer or an outbox, never a stream while it holds the
//! pointer or an outbox, never the pointer while it holds an outbox.
//!
//! Above them all come GStreamer's locks and an encoder's own: the appsink's callback
//! holds its sink pad's stream lock, and for a new size `last_size` (see `encoder.rs`),
//! while it hands a frame or a size to its stream's sender, which takes its own lock
//! (and for a size the pointer's). So a thread holding any lock of these levels never
//! calls into GStreamer and never takes an encoder's own locks (`last_size`, `tuning`,
//! `probe`): the router asks an encoder for a keyframe (`Keyframer::ask`) or a faster
//! preset (`Keyframer::slow_down`) only after letting go of the stream's lock. Below
//! them all come an encoder's pause and gate (`encoder::Pause`, `Gate`, which the
//! router sets while it holds a stream's lock, and
//! the capture's wake-up they call) and the event channel: whoever holds those takes
//! nothing of the above.
//!
//! [`Ordered`] is a mutex that knows its level. Built with debug assertions (the unit
//! tests and `cargo e2e`), each thread keeps the levels it holds, and taking a lock out
//! of order is said at once, naming both levels and the thread, on stderr and in the
//! log, and ends the program (`abort`) instead of deadlocking one day under load. Not a
//! panic: on an encoder's thread the appsink's callback runs under `catch_unwind`
//! (gstreamer-app), which makes a panic an element error, so it would look like an
//! encoder that broke and restarts. A release build keeps nothing: the guard is the
//! mutex's own.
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
    /// The router: its list of the streams, the route table.
    Router = 1,
    /// One stream's sender (or the sound's): what its frames need.
    Stream = 2,
    /// The mouse pointer's sender.
    Cursor = 3,
    /// A session's outbox.
    Outbox = 4,
    /// A session's input route.
    Route = 5,
    /// A session's places in a queue.
    Quota = 6,
    /// A session's newest messages where only the newest counts.
    Latest = 7,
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

    /// Lets go of the lock until `ring` rings, then holds it again (see
    /// [`Locked::wait_timeout`]).
    pub fn wait(self, ring: &Condvar) -> Self {
        let Locked { guard, _held: held } = self;
        let guard = ring.wait(guard).unwrap_or_else(PoisonError::into_inner);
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
    /// Notes `level` as held by this thread; ends the program if it holds one at or
    /// below it (see the module's comment).
    #[cfg(debug_assertions)]
    fn enter(level: Level) -> Self {
        let top = HELD.with(|held| {
            let mut held = held.borrow_mut();
            let top = held.iter().max().copied().filter(|top| *top >= level);
            if top.is_none() {
                held.push(level);
            }
            top
        });
        if let Some(top) = top {
            out_of_order(level, top);
        }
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
        // Guards may go in any order: the last note of this level goes. A guard let go
        // while the thread's own storage is torn down has nothing left to note in.
        let _ = HELD.try_with(|held| {
            if let Ok(mut held) = held.try_borrow_mut()
                && let Some(i) = held.iter().rposition(|l| *l == self.level)
            {
                held.remove(i);
            }
        });
    }
}

/// The words of a lock taken out of order: `level` while `top` is held, on `thread`.
#[cfg(debug_assertions)]
fn out_of_order_text(level: Level, top: Level, thread: &str) -> String {
    format!(
        "lock order: {level:?} taken while {top:?} is held, on thread {thread} (see \
         locks.rs: a thread takes only lower levels)"
    )
}

/// Says that `level` was taken while `top` is held, on stderr and in the log, and ends
/// the program at once: whatever thread this is, nothing can catch it.
#[cfg(debug_assertions)]
fn out_of_order(level: Level, top: Level) -> ! {
    let current = std::thread::current();
    let text = out_of_order_text(level, top, current.name().unwrap_or("unnamed"));
    log::error!("{text}");
    eprintln!("{text}");
    std::process::abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Down the order is allowed, and a lock let go can be taken again after one below
    /// it, guards going in any order.
    #[test]
    fn locks_taken_down_the_order_pass() {
        let router = Ordered::new(Level::Router, 1);
        let stream = Ordered::new(Level::Stream, 2);
        let outbox = Ordered::new(Level::Outbox, 3);
        let r = router.lock();
        let n = stream.lock();
        drop(n);
        let o = outbox.lock();
        drop(r);
        drop(o);
        let o = outbox.lock();
        drop(o);
        let r = router.lock();
        assert_eq!(*r + *outbox.lock(), 4);
    }

    /// The pointer's sender goes between a stream's and an outbox: an encoder that
    /// says a new size takes it under its stream's, and the pointer reaches each
    /// headset's outbox under it.
    #[test]
    fn the_pointer_goes_between_a_stream_and_an_outbox() {
        let stream = Ordered::new(Level::Stream, 1);
        let cursor = Ordered::new(Level::Cursor, 2);
        let outbox = Ordered::new(Level::Outbox, 3);
        let s = stream.lock();
        let c = cursor.lock();
        let o = outbox.lock();
        assert_eq!(*s + *c + *o, 6);
    }

    /// Which violation [`violation_child`] commits, in a process of its own.
    #[cfg(debug_assertions)]
    const CHILD: &str = "PROSTIR_LOCKS_CHILD";

    /// Run as a process of its own by the tests below (else it does nothing): takes
    /// locks out of order as `CHILD` says. A debug build ends the process there; were
    /// the violation swallowed, the process would end well, which those tests refuse.
    #[cfg(debug_assertions)]
    #[test]
    fn violation_child() {
        let Ok(which) = std::env::var(CHILD) else {
            return;
        };
        let router = Ordered::new(Level::Router, ());
        let stream = Ordered::new(Level::Stream, ());
        let cursor = Ordered::new(Level::Cursor, ());
        let outbox = Ordered::new(Level::Outbox, ());
        match which.as_str() {
            "router-under-outbox" => {
                let _o = outbox.lock();
                let _r = router.lock();
            }
            "stream-under-outbox" => {
                let _o = outbox.lock();
                let _s = stream.lock();
            }
            "cursor-under-outbox" => {
                let _o = outbox.lock();
                let _c = cursor.lock();
            }
            "stream-under-cursor" => {
                let _c = cursor.lock();
                let _s = stream.lock();
            }
            "two-streams" => {
                let other = Ordered::new(Level::Stream, ());
                let _a = stream.lock();
                let _b = other.lock();
            }
            "two-outboxes" => {
                let other = Ordered::new(Level::Outbox, ());
                let _a = outbox.lock();
                let _b = other.lock();
            }
            // As on an encoder's thread: gstreamer-app runs the appsink's callback
            // under `catch_unwind` and makes a panic an element error.
            "in-callback" => {
                let caught = std::thread::Builder::new()
                    .name("appsink-callback".into())
                    .spawn(move || {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let _o = outbox.lock();
                            let _r = router.lock();
                        }))
                        .is_err()
                    })
                    .unwrap()
                    .join()
                    .unwrap();
                eprintln!("the violation was swallowed (caught: {caught})");
            }
            other => panic!("no such violation: {other}"),
        }
    }

    /// Runs [`violation_child`] committing `which` in a process of its own: what it
    /// wrote on stderr, once it ended, and how.
    #[cfg(debug_assertions)]
    fn violation(which: &str) -> (std::process::ExitStatus, String) {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "locks::tests::violation_child",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, which)
            .output()
            .unwrap();
        (
            out.status,
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// Asserts that the process ended at once (aborted, not a test that passed or
    /// failed), having said `text`.
    #[cfg(debug_assertions)]
    fn assert_aborted(status: std::process::ExitStatus, stderr: &str, text: &str) {
        assert!(!status.success(), "{stderr}");
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(status.signal(), Some(6), "aborted: {status:?}, {stderr}");
        }
        assert!(stderr.contains(text), "{stderr}");
        assert!(!stderr.contains("swallowed"), "{stderr}");
    }

    /// The router taken while an outbox is held is out of order: a debug build says so,
    /// with both levels and the thread, and ends the program.
    #[cfg(debug_assertions)]
    #[test]
    fn the_router_under_an_outbox_aborts() {
        let (status, stderr) = violation("router-under-outbox");
        assert_aborted(
            status,
            &stderr,
            "lock order: Router taken while Outbox is held, on thread locks::tests::violation_child",
        );
    }

    /// Two locks of one level at once are out of order too (two outboxes).
    #[cfg(debug_assertions)]
    #[test]
    fn two_outboxes_at_once_abort() {
        let (status, stderr) = violation("two-outboxes");
        assert_aborted(
            status,
            &stderr,
            "lock order: Outbox taken while Outbox is held",
        );
    }

    /// A stream's sender taken while an outbox is held is out of order: an outbox is
    /// taken under a stream, never the other way.
    #[cfg(debug_assertions)]
    #[test]
    fn a_stream_under_an_outbox_aborts() {
        let (status, stderr) = violation("stream-under-outbox");
        assert_aborted(
            status,
            &stderr,
            "lock order: Stream taken while Outbox is held",
        );
    }

    /// The pointer's sender taken while an outbox is held is out of order: the pointer
    /// reaches an outbox under its own lock, never the other way.
    #[cfg(debug_assertions)]
    #[test]
    fn the_pointer_under_an_outbox_aborts() {
        let (status, stderr) = violation("cursor-under-outbox");
        assert_aborted(
            status,
            &stderr,
            "lock order: Cursor taken while Outbox is held",
        );
    }

    /// A stream's sender taken while the pointer's is held is out of order: an encoder
    /// takes the pointer's under its stream's, so the other way could deadlock with it.
    #[cfg(debug_assertions)]
    #[test]
    fn a_stream_under_the_pointer_aborts() {
        let (status, stderr) = violation("stream-under-cursor");
        assert_aborted(
            status,
            &stderr,
            "lock order: Stream taken while Cursor is held",
        );
    }

    /// Two streams' senders at once are out of order: no thread holds two encoders'
    /// state, so two encoders never wait for each other there.
    #[cfg(debug_assertions)]
    #[test]
    fn two_streams_at_once_abort() {
        let (status, stderr) = violation("two-streams");
        assert_aborted(
            status,
            &stderr,
            "lock order: Stream taken while Stream is held",
        );
    }

    /// A violation on a thread whose work runs under `catch_unwind` (an encoder's
    /// appsink callback) is not swallowed: the program still ends, saying so.
    #[cfg(debug_assertions)]
    #[test]
    fn a_violation_under_catch_unwind_is_not_swallowed() {
        let (status, stderr) = violation("in-callback");
        assert_aborted(
            status,
            &stderr,
            "lock order: Router taken while Outbox is held, on thread appsink-callback",
        );
    }

    /// What a violation says names both levels and the thread.
    #[cfg(debug_assertions)]
    #[test]
    fn a_violation_names_both_levels_and_the_thread() {
        assert!(
            out_of_order_text(Level::Router, Level::Outbox, "encoder-7")
                .starts_with("lock order: Router taken while Outbox is held, on thread encoder-7")
        );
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
