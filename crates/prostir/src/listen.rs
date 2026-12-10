//! The listening socket, and the setup of each connection on a thread of its own: a
//! headset pairing (with a dialog that waits for the person at the PC) or trickling
//! its bytes holds only its own thread, never the PC. A connection set up and trusted
//! goes to the control loop as [`Event::Accepted`].
//!
//! However the listening thread ends, [`EndListen`] tells the control loop
//! ([`Event::ListenEnded`]). One that ended on its own (a panic) is started again once
//! ([`Listening::restart`]): a PC that nobody starts again (one started by hand, or
//! on Windows) can still be reached. Not a second time: a thread that panicked twice
//! may do so with each connection, and the control loop says once in the log that no
//! connection is accepted until Prostir starts again. A session already open goes on.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Result;
use log::{debug, warn};

use crate::events::{Accepted, Event, EventSink};
use crate::pairing;
use crate::platform::sockets::{self, Waker};

/// Connections set up at once, at most: more are closed at once, so a peer opening
/// connection after connection cannot make the PC start threads without end.
const MAX_SETUPS: usize = 16;

/// Connections set up at once from one address, at most, so that one device on the
/// LAN cannot hold every place of [`MAX_SETUPS`] and keep the other headsets out. A
/// headset sets up one connection at a time, and a second while the one it left (a
/// lost Wi-Fi, its app started again) waits out its time; the third is room for a
/// second headset behind the same address (headsets on USB all come from 127.0.0.1
/// through `adb reverse`). Taking every place then needs six addresses.
const MAX_SETUPS_PER_ADDRESS: usize = 3;

/// The connections being set up: shared by the listening thread, which takes the
/// places, and the setup threads, which give theirs back as they end.
#[derive(Default)]
struct Setups(Mutex<Counts>);

/// How many connections are being set up, in all and from each address.
#[derive(Debug, Clone, Default)]
struct Counts {
    all: usize,
    /// Only the addresses with a connection being set up.
    by_address: HashMap<IpAddr, usize>,
}

/// Why a connection got no place.
#[derive(Debug, PartialEq, Eq)]
enum Full {
    /// Every place is taken.
    All,
    /// Its address has all the places one address may have.
    Address,
}

impl Setups {
    /// Takes the lock, a poisoned one too: every section under it leaves whole counts.
    fn lock(&self) -> MutexGuard<'_, Counts> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a connection is being set up now.
    fn busy(&self) -> bool {
        self.lock().all > 0
    }

    #[cfg(test)]
    fn counts(&self) -> Counts {
        self.lock().clone()
    }
}

/// One connection being set up; its place is free again when it is dropped.
struct Setup {
    setups: Arc<Setups>,
    /// The address it counts for. The PC listens on IPv4 only; an IPv4 address mapped
    /// into IPv6 (`::ffff:192.168.1.20`) would still count as itself.
    from: IpAddr,
}

impl Setup {
    /// A place for a connection from `from`, if one is free for it.
    fn take(setups: &Arc<Setups>, from: IpAddr) -> Result<Self, Full> {
        let from = from.to_canonical();
        let mut counts = setups.lock();
        if counts.all >= MAX_SETUPS {
            return Err(Full::All);
        }
        let of_address = counts.by_address.get(&from).copied().unwrap_or(0);
        if of_address >= MAX_SETUPS_PER_ADDRESS {
            return Err(Full::Address);
        }
        counts.all += 1;
        counts.by_address.insert(from, of_address + 1);
        Ok(Self {
            setups: Arc::clone(setups),
            from,
        })
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let mut counts = self.setups.lock();
        counts.all = counts.all.saturating_sub(1);
        let of_address = counts.by_address.get(&self.from).copied().unwrap_or(0);
        if of_address > 1 {
            counts.by_address.insert(self.from, of_address - 1);
        } else {
            counts.by_address.remove(&self.from);
        }
    }
}

/// The listening thread, while it runs: how many connections are being set up, and
/// how to stop it.
pub struct Listening {
    listener: TcpListener,
    setups: Arc<Setups>,
    security: Arc<pairing::Security>,
    /// The one timer for the setups' deadlines.
    deadlines: Arc<pairing::Deadlines>,
    events: EventSink,
    /// Wakes the thread to stop it, which then ends.
    stop: Option<(Waker, std::thread::JoinHandle<()>)>,
    /// The thread ended on its own (it panicked): [`Listening::resume`] does not start
    /// it again, only [`Listening::restart`] does, once.
    broke: bool,
    /// The thread was started again once after it ended on its own.
    restarted: bool,
}

impl Listening {
    /// Whether a connection is being set up now (it comes as `Event::Accepted`, or
    /// fails).
    pub fn busy(&self) -> bool {
        self.setups.busy()
    }

    /// Stops accepting connections, once the thread is done with the one it may be
    /// accepting: the program is about to leave, and a connection that comes from now
    /// on waits in the socket for the next start.
    pub fn stop(&mut self) {
        if let Some((mut stop, thread)) = self.stop.take() {
            stop.wake();
            // An error is the thread's panic: the control loop heard of it already
            // ([`Event::ListenEnded`]).
            if thread.join().is_err() {
                self.broke = true;
            }
        }
    }

    /// Accepts connections again (one came as the program was about to leave), unless
    /// the thread ended on its own before (see the module).
    pub fn resume(&mut self) -> Result<()> {
        if self.stop.is_none() && !self.broke {
            self.stop = Some(start(
                self.listener.try_clone()?,
                Arc::clone(&self.setups),
                self.events.clone(),
                setting_up(&self.security, &self.deadlines, &self.events),
            )?);
        }
        Ok(())
    }

    /// The thread ended on its own ([`Event::ListenEnded`], not asked): started again
    /// the first time, `Ok(true)`; not after that, `Ok(false)` (see the module).
    pub fn restart(&mut self) -> Result<bool> {
        let carry = setting_up(&self.security, &self.deadlines, &self.events);
        self.restart_with(carry)
    }

    /// [`Listening::restart`], each connection going to `carry`.
    fn restart_with(
        &mut self,
        carry: impl FnMut(TcpStream, SocketAddr, Setup) + Send + 'static,
    ) -> Result<bool> {
        if let Some((_, thread)) = self.stop.take() {
            // It is ending, if not gone already: this only lets go of it.
            let _ = thread.join();
        }
        self.broke = true;
        if self.restarted {
            return Ok(false);
        }
        self.restarted = true;
        self.stop = Some(start(
            self.listener.try_clone()?,
            Arc::clone(&self.setups),
            self.events.clone(),
            carry,
        )?);
        self.broke = false;
        Ok(true)
    }
}

/// Accepts connections on `listener` until stopped (see [`Listening`]).
pub fn spawn(
    listener: TcpListener,
    first: Option<TcpStream>,
    security: Arc<pairing::Security>,
    events: EventSink,
) -> Result<Listening> {
    let setups = Arc::new(Setups::default());
    let deadlines = Arc::new(pairing::Deadlines::start(events.clone())?);
    // A connection the light phase accepted already: set up first.
    if let Some(stream) = first {
        let from = stream.peer_addr()?;
        if let Ok(setup) = Setup::take(&setups, from.ip()) {
            set_up(
                stream,
                from,
                setup,
                security.clone(),
                Arc::clone(&deadlines),
                events.clone(),
            );
        }
    }
    let stop = start(
        listener.try_clone()?,
        Arc::clone(&setups),
        events.clone(),
        setting_up(&security, &deadlines, &events),
    )?;
    Ok(Listening {
        listener,
        setups,
        security,
        deadlines,
        events,
        stop: Some(stop),
        broke: false,
        restarted: false,
    })
}

/// What the listening thread does with each connection that got its place: sets it up
/// on a thread of its own.
fn setting_up(
    security: &Arc<pairing::Security>,
    deadlines: &Arc<pairing::Deadlines>,
    events: &EventSink,
) -> impl FnMut(TcpStream, SocketAddr, Setup) + Send + 'static {
    let (security, deadlines, events) =
        (Arc::clone(security), Arc::clone(deadlines), events.clone());
    move |stream, from, setup| {
        set_up(
            stream,
            from,
            setup,
            Arc::clone(&security),
            Arc::clone(&deadlines),
            events.clone(),
        );
    }
}

/// Tells the control loop that the listening thread ended, however it ends: also when
/// it panics, or the PC would accept no connection and nobody would know. It writes
/// nothing to the log: a panic is there already (the panic hook), and the control loop
/// says what it means.
struct EndListen {
    events: EventSink,
    /// It was woken to stop ([`Listening::stop`]); not when the thread unwinds.
    asked: bool,
}

impl Drop for EndListen {
    fn drop(&mut self) {
        // Once the control loop is gone (the program quits), this goes nowhere.
        self.events.send(Event::ListenEnded { asked: self.asked });
    }
}

/// The listening thread, and what wakes it to stop: each connection that gets its
/// place in `setups` goes to `carry`, with the place.
fn start(
    listener: TcpListener,
    setups: Arc<Setups>,
    events: EventSink,
    mut carry: impl FnMut(TcpStream, SocketAddr, Setup) + Send + 'static,
) -> Result<(Waker, std::thread::JoinHandle<()>)> {
    let (stop, stopped) = sockets::waker()?;
    let thread = std::thread::Builder::new()
        .name("listen".into())
        .spawn(move || {
            let mut end = EndListen {
                events,
                asked: false,
            };
            // When the log last said connections were closed for want of a place, of
            // any place and of one for their address.
            let mut said_full: Option<Instant> = None;
            let mut said_address_full: Option<Instant> = None;
            loop {
                // Asleep in the kernel until a connection or the word to stop comes.
                match sockets::connection_or_wake(&listener, &stopped) {
                    Ok(true) => {}
                    Ok(false) => {
                        end.asked = true;
                        return;
                    }
                    Err(e) => {
                        warn!("waiting for connections failed: {e}");
                        std::thread::sleep(Duration::from_millis(500));
                        continue;
                    }
                }
                let (stream, from) = match listener.accept() {
                    Ok(accepted) => accepted,
                    // Pending network errors (ENETDOWN, EHOSTUNREACH…) or running out
                    // of file descriptors: not a reason to stop listening.
                    Err(e) => {
                        warn!("accepting a connection failed: {e}");
                        std::thread::sleep(Duration::from_millis(500));
                        continue;
                    }
                };
                let setup = match Setup::take(&setups, from.ip()) {
                    Ok(setup) => setup,
                    Err(full) => {
                        let said = match full {
                            Full::All => &mut said_full,
                            Full::Address => &mut said_address_full,
                        };
                        if said.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
                            *said = Some(Instant::now());
                            match full {
                                Full::All => warn!(
                                    "{MAX_SETUPS} connections are being set up: closing the \
                                     one from {from} (and others for a minute without saying \
                                     so)"
                                ),
                                Full::Address => warn!(
                                    "{MAX_SETUPS_PER_ADDRESS} connections from {} are being \
                                     set up: closing another one, from {from} (and others \
                                     for a minute without saying so)",
                                    from.ip().to_canonical()
                                ),
                            }
                        }
                        continue;
                    }
                };
                carry(stream, from, setup);
            }
        })?;
    Ok((stop, thread))
}

/// Whether a connection that ended in its setup with `e` is logged at debug only: a
/// headset turned away for its version again, or one that let go before a word (a
/// USB dial meant for another PC, a PC it neither trusts nor pairs with), which a
/// headset searching does every few seconds.
pub(crate) fn quiet(e: &anyhow::Error) -> bool {
    e.is::<pairing::TurnedAwayAgain>()
        || e.is::<pairing::HungUpBeforeHello>()
        || pairing::hung_up_before_key(e)
}

/// Sets the connection `stream` from `from` up on a thread of its own, which holds
/// `setup` until it is done.
fn set_up(
    stream: TcpStream,
    from: SocketAddr,
    setup: Setup,
    security: Arc<pairing::Security>,
    deadlines: Arc<pairing::Deadlines>,
    events: EventSink,
) {
    let spawned = std::thread::Builder::new()
        .name("setup".into())
        .spawn(move || {
            let _setup = setup;
            match pairing::accept(stream, &security, &deadlines, &events) {
                Ok((conn, open)) => {
                    let accepted = Accepted { conn, open, from };
                    events.send(Event::Accepted(Box::new(accepted)));
                }
                Err(e) if quiet(&e) => debug!("rejected connection from {from}: {e:#}"),
                // Closed at once: the control loop said why, once.
                Err(e) if deadlines.ended() => {
                    debug!(
                        "refused connection from {from}, the timer of connection setups \
                         having stopped: {e:#}"
                    );
                }
                Err(e) => warn!("rejected connection from {from}: {e:#}"),
            }
        });
    if let Err(e) = spawned {
        warn!("connection from {from} dropped: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    const ONE: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
    const OTHER: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 21));

    /// The address `n`, one of many on a LAN.
    fn address(n: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, n))
    }

    /// At most `MAX_SETUPS` places, each free again once its connection is done.
    #[test]
    fn connections_set_up_at_once_are_few() {
        let setups = Arc::new(Setups::default());
        let taken: Vec<Setup> = (0..MAX_SETUPS)
            .map(|n| {
                let from = address(u8::try_from(n).unwrap());
                Setup::take(&setups, from).expect("a free place")
            })
            .collect();
        assert_eq!(
            Setup::take(&setups, OTHER).err(),
            Some(Full::All),
            "one too many"
        );
        drop(taken);
        assert!(!setups.busy());
        assert!(Setup::take(&setups, OTHER).is_ok());
    }

    /// One address gets at most `MAX_SETUPS_PER_ADDRESS` places, and closes no other
    /// address out; a place it lets go of is its own again.
    #[test]
    fn one_address_cannot_take_every_place() {
        let setups = Arc::new(Setups::default());
        let mut taken: Vec<Setup> = (0..MAX_SETUPS_PER_ADDRESS)
            .map(|_| Setup::take(&setups, ONE).expect("a free place"))
            .collect();
        for _ in 0..MAX_SETUPS {
            assert_eq!(Setup::take(&setups, ONE).err(), Some(Full::Address));
        }
        let other = Setup::take(&setups, OTHER).expect("a place for another address");
        taken.pop();
        let again = Setup::take(&setups, ONE).expect("the place let go of");
        assert_eq!(Setup::take(&setups, ONE).err(), Some(Full::Address));
        drop((taken, again, other));
        assert!(!setups.busy());
        assert!(setups.counts().by_address.is_empty(), "nothing kept");
    }

    /// An IPv4 address seen through an IPv6 socket would be the same address (the PC
    /// listens on IPv4 only, so this is a guard).
    #[test]
    fn a_mapped_address_counts_as_its_ipv4_one() {
        let setups = Arc::new(Setups::default());
        let IpAddr::V4(v4) = ONE else { unreachable!() };
        let mapped = IpAddr::V6(v4.to_ipv6_mapped());
        let _taken: Vec<Setup> = (0..MAX_SETUPS_PER_ADDRESS)
            .map(|n| Setup::take(&setups, if n % 2 == 0 { ONE } else { mapped }).unwrap())
            .collect();
        assert_eq!(Setup::take(&setups, mapped).err(), Some(Full::Address));
        assert_eq!(Setup::take(&setups, ONE).err(), Some(Full::Address));
        let v6 = IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 20));
        assert!(
            Setup::take(&setups, v6).is_ok(),
            "a real IPv6 address is another"
        );
    }

    /// A setup's thread lets go of its place when the setup ends, whether the peer
    /// hangs up or says nothing until the PC gives up on it.
    #[test]
    fn a_place_is_free_again_when_its_setup_ends_or_times_out() {
        let dir = std::env::temp_dir().join(format!("prostir-listen-{}", std::process::id()));
        let view = crate::store::TrustView::of(&crate::store::Peers::default(), [5; 32]);
        let security = Arc::new(pairing::Security {
            identity: Arc::new(prostir_files::identity(&dir.join("key")).unwrap()),
            trust: Arc::new(crate::store::Trust::new(view)),
        });
        let (events, _told) = crate::events::channel();
        let deadlines = Arc::new(pairing::Deadlines::start(events.clone()).unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let setups = Arc::new(Setups::default());
        let start = |peer: &TcpStream| {
            let (stream, from) = listener.accept().unwrap();
            assert_eq!(from, peer.local_addr().unwrap());
            let setup = Setup::take(&setups, from.ip()).unwrap();
            set_up(
                stream,
                from,
                setup,
                Arc::clone(&security),
                Arc::clone(&deadlines),
                events.clone(),
            );
        };
        let wait_for = |n: usize, within: Duration| {
            let asked = Instant::now();
            while setups.counts().all != n {
                assert!(asked.elapsed() < within, "{:?}", setups.counts());
                std::thread::sleep(Duration::from_millis(20));
            }
        };

        // A peer that says nothing, and one that hangs up at once.
        let silent = TcpStream::connect(addr).unwrap();
        start(&silent);
        let leaving = TcpStream::connect(addr).unwrap();
        start(&leaving);
        assert_eq!(setups.counts().all, 2);
        drop(leaving);
        wait_for(1, Duration::from_secs(3));
        // The silent one is given up on within the setup's time.
        wait_for(0, Duration::from_secs(15));
        assert!(setups.counts().by_address.is_empty(), "nothing kept");
        drop(silent);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A listening thread on a port of its own that hands each connection to `carry`:
    /// its address, what stops it, its thread, and what its owner hears.
    fn listening(
        carry: impl FnMut(TcpStream, SocketAddr, Setup) + Send + 'static,
    ) -> (
        SocketAddr,
        Waker,
        std::thread::JoinHandle<()>,
        std::sync::mpsc::Receiver<Event>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (events, told) = crate::events::channel();
        let (stop, thread) = start(listener, Arc::new(Setups::default()), events, carry).unwrap();
        (addr, stop, thread, told)
    }

    /// What the owner of a listening thread hears within 5 s: whether it was asked to
    /// end. Panics on any other event, or none.
    fn ended(told: &std::sync::mpsc::Receiver<Event>) -> bool {
        match told.recv_timeout(Duration::from_secs(5)) {
            Ok(Event::ListenEnded { asked }) => asked,
            Ok(_) => panic!("another event"),
            Err(e) => panic!("the owner was not told: {e}"),
        }
    }

    /// The thread is gone with its sink: nothing more comes.
    fn nothing_more(told: &std::sync::mpsc::Receiver<Event>) {
        assert_eq!(
            told.recv_timeout(Duration::from_secs(5)).err(),
            Some(std::sync::mpsc::RecvTimeoutError::Disconnected)
        );
    }

    /// A listening thread that panics (here with a connection) tells its owner that it
    /// ended, not as asked, once.
    #[test]
    fn a_listener_that_panics_tells_its_owner() {
        let (addr, _stop, thread, told) = listening(|_, _, _| panic!("a bug with a connection"));
        let _peer = TcpStream::connect(addr).unwrap();
        assert!(!ended(&told), "it panicked");
        assert!(thread.join().is_err());
        nothing_more(&told);
    }

    /// A listening thread stopped tells its owner once that it ended, as asked.
    #[test]
    fn a_listener_stopped_says_so_once() {
        let (_, mut stop, thread, told) = listening(|_, _, _| {});
        stop.wake();
        thread.join().unwrap();
        assert!(ended(&told), "it was stopped");
        nothing_more(&told);
    }

    /// A directory removed when dropped, also when the test fails.
    struct TempDir(std::path::PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// What a listening thread with a bug does with each connection.
    fn panics(_: TcpStream, _: SocketAddr, _: Setup) {
        panic!("a bug with a connection");
    }

    /// A listening thread that panics is started again, once: the second time it
    /// stays down, also when the program, about to leave, stops and resumes it.
    #[test]
    fn a_listener_that_panics_is_started_again_once() {
        let dir = TempDir(
            std::env::temp_dir().join(format!("prostir-listen-restart-{}", std::process::id())),
        );
        let view = crate::store::TrustView::of(&crate::store::Peers::default(), [5; 32]);
        let security = Arc::new(pairing::Security {
            identity: Arc::new(prostir_files::identity(&dir.0.join("key")).unwrap()),
            trust: Arc::new(crate::store::Trust::new(view)),
        });
        let (events, told) = crate::events::channel();
        let deadlines = Arc::new(pairing::Deadlines::start(events.clone()).unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let setups = Arc::new(Setups::default());
        let first = start(
            listener.try_clone().unwrap(),
            Arc::clone(&setups),
            events.clone(),
            panics,
        )
        .unwrap();
        let mut listening = Listening {
            listener,
            setups,
            security,
            deadlines,
            events,
            stop: Some(first),
            broke: false,
            restarted: false,
        };
        let _first = TcpStream::connect(addr).unwrap();
        assert!(!ended(&told), "it panicked");
        assert!(listening.restart_with(panics).unwrap(), "started again");
        // The thread started again takes the next connection, and panics with it too.
        let _second = TcpStream::connect(addr).unwrap();
        assert!(!ended(&told), "it panicked again");
        assert!(
            !listening.restart_with(panics).unwrap(),
            "not a second time"
        );
        assert!(listening.stop.is_none(), "started a second time");
        listening.stop();
        listening.resume().unwrap();
        assert!(listening.stop.is_none(), "resumed");
    }
}
