//! For tests: a link whose records of different lanes overtake each other, as a
//! transport with a stream for each lane (QUIC, say) may deliver them, while the
//! records of one lane keep their order. It wraps any link ([`memory`](super::memory),
//! or a TCP one to a program in another process), after the version handshake: the
//! records before it are no packets and have no lane.
//!
//! Each record waits a while before it goes on: a time of its own, up to
//! [`MAX_DELAY`], but never less than the record before it in its lane. So a record of
//! one lane may be held while records of other lanes sent after it pass, and the
//! order between lanes is whatever the waits make it.
//!
//! The waits come from a generator for each lane, seeded with the seed and the lane:
//! the `n`-th record of a lane always waits the same, whatever the threads do. Which
//! records meet still depends on when they are sent, so a seed repeats the choices,
//! not every run's timing. [`seed`] takes one from `PROSTIR_SHUFFLE_SEED` or makes a
//! new one; [`SeedOnFailure`] says it when a test fails.
//!
//! The sending half ([`sender`]) shuffles what this side sends, for the program at the
//! other end; the receiving half ([`receiver`]) what it receives, for this side.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::{Class, Link, LinkInfo, RecordReceiver, RecordSender};

/// The longest a record waits. Long enough for a lane to fall behind several
/// messages of another (a few frames, a slice of sound, a reply), short enough that
/// pings still come well within a peer's silence limit.
pub const MAX_DELAY: Duration = Duration::from_millis(40);
/// The environment variable that gives the seed (decimal).
pub const SEED_VAR: &str = "PROSTIR_SHUFFLE_SEED";
/// Records waiting in one direction at most: a sender that gets this far ahead waits,
/// as on a full network.
const MAX_WAITING: usize = 4096;

/// The seed in `PROSTIR_SHUFFLE_SEED`, or a new one from the clock.
pub fn seed() -> u64 {
    if let Some(seed) = std::env::var(SEED_VAR)
        .ok()
        .and_then(|s| s.trim().parse().ok())
    {
        return seed;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    // Nanoseconds mixed with the process, so tests started together differ.
    SplitMix(u64::from(now.subsec_nanos()) ^ now.as_secs() ^ (u64::from(std::process::id()) << 32))
        .next()
}

/// Says the seed on the test's output if the thread panics while it lives, so a
/// failure can be run again with the same choices.
pub struct SeedOnFailure(pub u64);

impl Drop for SeedOnFailure {
    fn drop(&mut self) {
        if thread::panicking() {
            eprintln!(
                "lanes were shuffled with seed {0}: {SEED_VAR}={0} makes the same choices",
                self.0
            );
        }
    }
}

/// `link` with both halves shuffled (see the module).
pub fn link(link: Link, seed: u64) -> Link {
    Link {
        sender: sender(link.sender, seed),
        receiver: receiver(link.receiver, seed.rotate_left(32)),
        ..link
    }
}

/// A sender whose records of different lanes reach `inner` in an order of their own.
/// Sending only queues: a thread of its own gives each record to `inner` once its wait
/// is over, and an error there comes back from the next send.
pub fn sender(inner: Box<dyn RecordSender>, seed: u64) -> Box<dyn RecordSender> {
    let delays = Arc::new(Delays::new(seed));
    let inner = Arc::new(Mutex::new(inner));
    let (d, i) = (Arc::clone(&delays), Arc::clone(&inner));
    let spawned = thread::Builder::new()
        .name("shuffle-send".into())
        .spawn(move || forward(&d, &i));
    if let Err(e) = spawned {
        delays.update(|s| s.end = Some((e.kind(), e.to_string())));
    }
    Box::new(ShuffledSender { delays, inner })
}

/// A receiver that hands out the records of `inner` in an order of their own (see
/// the module). A thread of its own reads `inner`, with no idle limit: this receiver
/// keeps the limit, and the thread ends with the connection.
pub fn receiver(mut inner: Box<dyn RecordReceiver>, seed: u64) -> Box<dyn RecordReceiver> {
    let delays = Arc::new(Delays::new(seed));
    let d = Arc::clone(&delays);
    inner.set_idle_limit(None);
    let spawned = thread::Builder::new()
        .name("shuffle-recv".into())
        .spawn(move || {
            loop {
                match inner.recv() {
                    Ok(record) => {
                        // A packet's lane is its second byte; a record too short for
                        // one goes in lane 0, for its reader to refuse.
                        let lane = record.get(1).copied().unwrap_or(0);
                        if !d.push(lane, Class::Reliable, record.to_vec()) {
                            return;
                        }
                    }
                    Err(e) => {
                        d.update(|s| s.end = Some((e.kind(), e.to_string())));
                        return;
                    }
                }
            }
        });
    if let Err(e) = spawned {
        delays.update(|s| s.end = Some((e.kind(), e.to_string())));
    }
    Box::new(ShuffledReceiver {
        delays,
        current: Vec::new(),
        idle: None,
    })
}

/// A small generator (SplitMix64): the same numbers for the same seed everywhere.
struct SplitMix(u64);

impl SplitMix {
    /// The generator of `lane`'s waits.
    fn of_lane(seed: u64, lane: u8) -> Self {
        Self(seed ^ u64::from(lane).wrapping_mul(0xd6e8_feb8_6659_fd93))
    }

    /// How long the next record waits: up to [`MAX_DELAY`].
    fn wait(&mut self) -> Duration {
        let max = MAX_DELAY.as_micros() as u64;
        Duration::from_micros(self.next() % (max + 1))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// A record waiting until `due`.
struct Held {
    due: Instant,
    class: Class,
    record: Vec<u8>,
}

/// The records of one lane waiting, in order, and its generator.
struct Lane {
    held: VecDeque<Held>,
    rng: SplitMix,
    /// When its last record is due: none after it is due earlier.
    last_due: Option<Instant>,
}

#[derive(Default)]
struct State {
    lanes: BTreeMap<u8, Lane>,
    waiting: usize,
    /// A record taken and not yet handed on (the sender's thread is sending it).
    in_hand: bool,
    /// How the far side ended: what is still waiting goes first.
    end: Option<(io::ErrorKind, String)>,
    /// The side that pushes is gone (dropped, or finished): what waits goes at once.
    flush: bool,
    /// The side that takes is gone: pushes fail.
    closed: bool,
}

/// Records waiting, lane by lane, until their time.
struct Delays {
    seed: u64,
    state: Mutex<State>,
    changed: Condvar,
}

impl Delays {
    fn new(seed: u64) -> Self {
        Self {
            seed,
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.lock());
        self.changed.notify_all();
    }

    /// Queues `record` in `lane`; `false` once nobody takes records any more.
    fn push(&self, lane: u8, class: Class, record: Vec<u8>) -> bool {
        let mut s = self.lock();
        while s.waiting >= MAX_WAITING && !s.closed {
            s = self.changed.wait(s).unwrap_or_else(PoisonError::into_inner);
        }
        if s.closed || s.flush {
            return false;
        }
        let seed = self.seed;
        let l = s.lanes.entry(lane).or_insert_with(|| Lane {
            held: VecDeque::new(),
            rng: SplitMix::of_lane(seed, lane),
            last_due: None,
        });
        let now = Instant::now();
        let due = (now + l.rng.wait()).max(l.last_due.unwrap_or(now));
        l.last_due = Some(due);
        l.held.push_back(Held { due, class, record });
        s.waiting += 1;
        drop(s);
        self.changed.notify_all();
        true
    }

    /// The next record due (the earliest of the lanes' first ones), waiting for it;
    /// `Err` with how the far side ended once nothing is left, or with `TimedOut` when
    /// nothing at all came within `idle`.
    fn pop(&self, idle: Option<Duration>) -> Result<(u8, Class, Vec<u8>), io::Error> {
        let until = idle.map(|idle| Instant::now() + idle);
        let mut s = self.lock();
        loop {
            let first = s
                .lanes
                .iter()
                .filter_map(|(&lane, l)| l.held.front().map(|h| (h.due, lane)))
                .min();
            let now = Instant::now();
            match first {
                Some((due, lane)) if due <= now || s.flush || s.end.is_some() => {
                    // What the far side sent before it ended is due at once.
                    if let Some(h) = s.lanes.get_mut(&lane).and_then(|l| l.held.pop_front()) {
                        s.waiting -= 1;
                        s.in_hand = true;
                        drop(s);
                        self.changed.notify_all();
                        return Ok((lane, h.class, h.record));
                    }
                }
                Some((due, _)) => {
                    s = self
                        .changed
                        .wait_timeout(s, due - now)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
                None => {
                    if let Some((kind, text)) = &s.end {
                        return Err(io::Error::new(*kind, text.clone()));
                    }
                    if s.flush {
                        return Err(io::ErrorKind::BrokenPipe.into());
                    }
                    s = match until {
                        None => self.changed.wait(s).unwrap_or_else(PoisonError::into_inner),
                        Some(until) => {
                            let left = until.saturating_duration_since(now);
                            if left.is_zero() {
                                return Err(io::ErrorKind::TimedOut.into());
                            }
                            self.changed
                                .wait_timeout(s, left)
                                .unwrap_or_else(PoisonError::into_inner)
                                .0
                        }
                    };
                }
            }
        }
    }

    /// The record taken last is handed on.
    fn handed(&self) {
        self.update(|s| s.in_hand = false);
    }
}

/// The sender's thread: each record to `inner` once due, until the sender is gone
/// and nothing waits, or `inner` fails.
fn forward(delays: &Delays, inner: &Mutex<Box<dyn RecordSender>>) {
    loop {
        let Ok((lane, class, record)) = delays.pop(None) else {
            delays.handed();
            return;
        };
        let sent =
            inner
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .send(lane, class, &[&record]);
        if let Err(e) = sent {
            delays.update(|s| {
                s.end = Some((e.kind(), e.to_string()));
                s.closed = true;
                s.in_hand = false;
            });
            return;
        }
        delays.handed();
    }
}

struct ShuffledSender {
    delays: Arc<Delays>,
    inner: Arc<Mutex<Box<dyn RecordSender>>>,
}

impl ShuffledSender {
    /// How `inner` failed, if it did.
    fn failed(&self) -> io::Result<()> {
        match &self.delays.lock().end {
            Some((kind, text)) => Err(io::Error::new(*kind, text.clone())),
            None => Ok(()),
        }
    }
}

impl RecordSender for ShuffledSender {
    fn send(&mut self, lane: u8, class: Class, parts: &[&[u8]]) -> io::Result<()> {
        self.failed()?;
        let record = parts.concat();
        if record.len() > super::MAX_RECORD {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "record too large",
            ));
        }
        if !self.delays.push(lane, class, record) {
            self.failed()?;
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(())
    }

    /// Everything queued goes first, then `inner` finishes.
    fn finish(&mut self) -> io::Result<()> {
        let mut s = self.delays.lock();
        s.flush = true;
        self.delays.changed.notify_all();
        while (s.waiting > 0 || s.in_hand) && s.end.is_none() {
            s = self
                .delays
                .changed
                .wait(s)
                .unwrap_or_else(PoisonError::into_inner);
        }
        drop(s);
        self.failed()?;
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .finish()
    }

    fn set_pace(&mut self, bytes_per_sec: u64) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_pace(bytes_per_sec);
    }

    fn link_info(&mut self) -> Option<LinkInfo> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .link_info()
    }
}

impl Drop for ShuffledSender {
    /// What waits still goes, at once; then the thread ends.
    fn drop(&mut self) {
        self.delays.update(|s| s.flush = true);
    }
}

struct ShuffledReceiver {
    delays: Arc<Delays>,
    current: Vec<u8>,
    idle: Option<Duration>,
}

impl RecordReceiver for ShuffledReceiver {
    fn recv(&mut self) -> io::Result<&[u8]> {
        let (_, _, record) = self.delays.pop(self.idle)?;
        self.delays.handed();
        self.current = record;
        Ok(&self.current)
    }

    fn set_idle_limit(&mut self, idle: Option<Duration>) {
        self.idle = idle;
    }
}

impl Drop for ShuffledReceiver {
    /// Nobody takes records any more: the reading thread stops at the next one.
    fn drop(&mut self) {
        self.delays.update(|s| s.closed = true);
    }
}

#[cfg(test)]
mod tests {
    use super::super::memory;
    use super::*;

    /// Sends `n` records in each of `lanes`, taking the lanes in turn: record `i` of
    /// lane `l` is `[l, i]` after a packet's header.
    fn send_in_turn(tx: &mut dyn RecordSender, lanes: &[u8], n: u8) {
        for i in 0..n {
            for &lane in lanes {
                tx.send(lane, Class::Reliable, &[&[3, lane], &[lane, i]])
                    .unwrap();
            }
        }
    }

    /// The lane and number of each record received until the end.
    fn received(rx: &mut dyn RecordReceiver) -> Vec<(u8, u8)> {
        let mut got = Vec::new();
        while let Ok(r) = rx.recv() {
            got.push((r[2], r[3]));
        }
        got
    }

    /// Each lane in order, the lanes mixed up; what was sent before the end all comes.
    #[test]
    fn lanes_keep_their_order_and_overtake_each_other() {
        for wrap in ["sender", "receiver"] {
            let (mut a, mut b) = memory::pair(1024);
            let seed = 7;
            if wrap == "sender" {
                a.sender = sender(a.sender, seed);
            } else {
                b.receiver = receiver(b.receiver, seed);
            }
            send_in_turn(&mut *a.sender, &[0, 1, 2], 50);
            a.sender.finish().unwrap();
            let got = received(&mut *b.receiver);
            assert_eq!(got.len(), 150, "{wrap}: every record came");
            for lane in 0..3 {
                let numbers: Vec<u8> = got.iter().filter(|r| r.0 == lane).map(|r| r.1).collect();
                assert_eq!(
                    numbers,
                    (0..50).collect::<Vec<_>>(),
                    "{wrap}: lane {lane} in order"
                );
            }
            let in_turn: Vec<(u8, u8)> = (0..50).flat_map(|i| [(0, i), (1, i), (2, i)]).collect();
            assert_ne!(got, in_turn, "{wrap}: some records overtook others");
        }
    }

    /// The `n`-th record of a lane waits the same with the same seed, and differently
    /// in another lane or with another seed; never longer than the most.
    #[test]
    fn a_seed_repeats_the_waits() {
        let waits = |seed: u64, lane: u8| {
            let mut rng = SplitMix::of_lane(seed, lane);
            (0..20).map(|_| rng.wait()).collect::<Vec<_>>()
        };
        assert_eq!(waits(11, 5), waits(11, 5));
        assert_ne!(waits(11, 5), waits(11, 6));
        assert_ne!(waits(11, 5), waits(12, 5));
        assert!(waits(11, 5).iter().all(|w| *w <= MAX_DELAY));
    }

    /// The idle limit counts while nothing came; a failure of the far side comes once
    /// what it sent before is read.
    #[test]
    fn silence_times_out_and_the_end_comes_last() {
        let (mut a, b) = memory::pair(16);
        let mut rx = receiver(b.receiver, 3);
        rx.set_idle_limit(Some(Duration::from_millis(30)));
        assert_eq!(rx.recv().unwrap_err().kind(), io::ErrorKind::TimedOut);
        a.sender.send(0, Class::Reliable, &[&[3, 0, 9]]).unwrap();
        a.closer.close();
        assert_eq!(rx.recv().unwrap(), [3, 0, 9]);
        assert_eq!(rx.recv().unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }
}
