//! The one channel into the control loop (`main.rs`): every thread with something for
//! it (the listening socket, a connection being set up, a session's reader, the tray,
//! the local API, the signals) sends an [`Event`], and the control loop alone acts on
//! them. It waits for the next event or its next deadline, whichever comes first, and
//! without a session it has no deadline: it sleeps until something happens.
//!
//! The channel itself has no bound: the PC's own threads send few events, and what is
//! big (frames, sound, the microphone's slices) never comes here. What a headset sends
//! does, and a headset could send it as fast as the network carries it, so each
//! session's reader has a [`Quota`] of events waiting for the control loop: over it,
//! the reader waits before it reads more, TCP holds the rest back, and the headset
//! sees the congestion itself. The PC's memory for a session's waiting messages stays
//! within [`IN_FLIGHT`] of them, however fast the headset sends (see there for what
//! that leaves).

use std::net::SocketAddr;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Condvar};
use std::time::{Duration, Instant};

use prostir_proto::ClientMsg;
use prostir_proto::state::Part;

use crate::api::{Reply, Request};
use crate::locks::{Level, Ordered};
use crate::pairing;
use crate::platform::TrayCommand;
use crate::platform::sound::SoundEvent;

/// A session's number, new for every connection: a message of a session that ended
/// (or was replaced) is never taken for one of the next.
pub type SessionId = u64;

/// What happened, for the control loop.
pub enum Event {
    /// A connection is set up and trusted, and its headset asked to open a session.
    Accepted(Box<Accepted>),
    /// A message from the headset of a session, with when it came, holding one of the
    /// session's places in the queue until it is taken (`Ping`, `Pong`, `FrameShown`,
    /// the microphone and the input are taken in the session's reader and never come
    /// here).
    Headset(SessionId, Instant, ClientMsg, InFlight),
    /// The headset of a session tried to use the mouse without the input right (said
    /// once for each snapshot of its input route, see `input::route`).
    InputWish(SessionId),
    /// The headset of a session sent a message where only the newest counts (`Gaze`,
    /// `Battery`): the newest of each waits in the session (`session::Latest`), taking
    /// no place in the queue, and this is sent when none waited before.
    Latest(SessionId),
    /// The sound system changed: the headset's device moved, or a program began or
    /// stopped recording from the headset microphone.
    Sound(SoundEvent),
    /// The thread following the sound system (`sound-events`) of the displays
    /// `generation` (`Displays::generation`) ended: as asked (its watcher dropped), or
    /// not (it panicked). One that ended on its own is started again once
    /// (`Displays::sound_watch_ended`).
    SoundWatchEnded { generation: u64, asked: bool },
    /// A session's connection ended: its end (`UnexpectedEof`), silence (`TimedOut`),
    /// or an error. Nothing more comes from it.
    SessionEnded(SessionId, std::io::Error),
    /// An item of the tray.
    Tray(TrayCommand),
    /// A request of the local API (`prostir ctl`, the settings window, D-Bus), and
    /// where its reply goes.
    Ctl(Request, Reply),
    /// A connection being set up asks for its turn to pair (see `pairing::PairingDesk`):
    /// the answer goes to `reply`, which has room for it.
    PairTurn {
        ask: pairing::Ask,
        reply: SyncSender<pairing::Turn>,
    },
    /// The pairing attempt of ticket `ticket` ended so (`Outcome::Paired`: the headset
    /// is trusted from now on, and the pairing window closes).
    PairEnded {
        ticket: u64,
        outcome: pairing::Outcome,
    },
    /// A headset of version `app` was turned away for its version: whether the person
    /// at the PC is to be told goes to `reply`, which has room for it.
    TurnedAway {
        app: String,
        reply: SyncSender<bool>,
    },
    /// A headset that is not one of this PC's asked for it (`crate::find`).
    Asked(crate::find::Asker),
    /// The notice of a new headset nearby: its button was pressed (`true`), or it is
    /// gone.
    Notice(bool),
    /// The notice asking whether the headset with this key may use the mouse and
    /// keyboard: allowed (`Some(true)`), not now (`Some(false)`), or gone without an
    /// answer (the tray and the settings window still ask).
    InputAnswer([u8; 32], Option<bool>),
    /// The settings window came onto the session bus (`true`) or left it: while it is
    /// there, the program stays.
    Window(bool),
    /// The desktop's worker did something (see `worker`): which worker, and what.
    Desk(u64, crate::worker::Done),
    /// The sound thread made or let go of the sound or the microphone (see
    /// `worker/sound.rs`): whose (the desktop worker's number), and what.
    SoundDevices(u64, crate::worker::sound::SoundDone),
    /// What the person is to hear of the input from the headset (`crate::input`): told
    /// the headsets with the right to it.
    Input(crate::input::News),
    /// A keyframe was asked of stream `id` while its screen is still: its source is to
    /// send a picture now (see `StreamTx::frame`).
    StillPicture(crate::screen::ScreenId),
    /// The headset of a session began to wait for a keyframe of stream `id` at the
    /// time given (its queue dropped frames, it was put on again, the stream got a new
    /// size), as the router found on an encoder's thread: said once until a frame goes
    /// to it again. When to ask for the keyframe is the control loop's to decide (see
    /// `crate::keyframes`).
    KeyframeWait(SessionId, crate::screen::ScreenId, Instant),
    /// The encoder of stream `id` said its size (on the encoder's thread): the control
    /// loop looks whether every headset with a session finds it too big, and its
    /// display is to stand failed then (see `Displays::too_big`).
    StreamSized(crate::screen::ScreenId),
    /// The timer of the setups' deadlines (`pairing::Deadlines`) ended: as asked, its
    /// owner gone, or not (it panicked). The connections it watched are closed, and
    /// from now on one being set up is closed at once.
    DeadlinesEnded { asked: bool },
    /// The thread that accepts connections (`listen::Listening`) ended: as asked
    /// (`Listening::stop`), or not (it panicked). One that ended on its own is started
    /// again once (`Listening::restart`); after that, no connection is accepted until
    /// Prostir starts again.
    ListenEnded { asked: bool },
    /// A signal asked the program to quit.
    Quit,
}

impl Event {
    /// Whether an event of this kind can change what the control loop's pass publishes
    /// (the state for the headsets, the desktop, the tray and the local API). The pass
    /// builds and compares all of it, so it runs only after an event for which this is
    /// true, or when a deadline falls due.
    ///
    /// Decided by the kind alone, here: a kind that is not named is taken to change
    /// something, so a new event never goes unpublished by accident. Only these do not:
    ///
    /// - `MouseTo`, which the headset sends up to once a frame, and `FrameShown`, the
    ///   headset's note of a frame it showed: the session's reader takes them (for the
    ///   input thread, see `input::route`, and for the router) and they never reach the
    ///   loop, so they only cost a pass if a future path sends them here. Where the
    ///   pointer is, is read from the desktop on the control loop's own clock.
    /// - `InputWish`: it changes what is published only when the person at the PC is
    ///   asked now, the first time, which the loop sees from `Brain::ask_input` (see
    ///   `Brain::handle`).
    /// - `TurnedAway`, which an old headset that is not paired may cause every few
    ///   hundred milliseconds for minutes: only its answer changes.
    ///
    /// Everything else keeps its pass, also a button, the wheel and a touch should one
    /// come here.
    pub fn may_change_published_state(&self) -> bool {
        !matches!(
            self,
            Event::Headset(
                _,
                _,
                ClientMsg::MouseTo { .. } | ClientMsg::FrameShown { .. },
                _
            ) | Event::InputWish(_)
                | Event::TurnedAway { .. }
        )
    }
}

/// A connection ready for its session.
pub struct Accepted {
    pub conn: pairing::Connection,
    /// The parts of the headset's state its `Open` carried.
    pub open: Vec<Part>,
    pub from: SocketAddr,
}

/// Where a thread sends what happened. Every thread has its own (it is cloned).
#[derive(Clone)]
pub struct EventSink(Sender<Event>);

impl EventSink {
    /// Sends `event`; `false` once the control loop is gone (the program quits).
    pub fn send(&self, event: Event) -> bool {
        self.0.send(event).is_ok()
    }

    /// Sends an item of the tray.
    pub fn tray(&self, command: TrayCommand) -> bool {
        self.send(Event::Tray(command))
    }
}

/// Events of one session's reader that may wait for the control loop at once. Each
/// message is at most 1 MiB (`ClientMsg::limits`), almost every one a few bytes; the
/// loop takes what waits every pass, and the messages a headset sends on its own
/// several times a second (`Gaze`, `Battery`) take no place (see `session::Latest`),
/// so only requests, answers, the arrangement and the changes of the headset's state
/// count. A headset that is not flooding the PC never gets near it.
///
/// What is left: while every place is taken, the reader reads nothing at all, so the
/// pointer, the microphone and the answers to pings wait too. That takes 32 such
/// messages waiting for a control loop that does not take them, which a loop that
/// never waits on anything (see ARCHITECTURE.md, section 7) should not leave for long;
/// a headset sending them faster than the loop takes them waits on itself.
pub const IN_FLIGHT: usize = 32;

/// A session's places in a queue: its reader takes one for each event it sends
/// ([`Quota::take`], waiting while all are taken), and the event gives it back when it
/// is dropped, whoever drops it. The control loop's queue: the loop as it takes the
/// event, or the channel as it goes, so its reader never waits for anything but the
/// loop taking events, which it does whatever the reader does. The input thread's
/// (`input::INPUT_IN_FLIGHT`): the thread as it acts on the event.
pub struct Quota {
    places: Ordered<Places>,
    /// Rung when a place is freed or the quota closes.
    ring: Condvar,
}

/// How many places there are, how many are taken, and whether the session ended.
struct Places {
    most: usize,
    taken: usize,
    closed: bool,
}

/// A place in a queue, taken by one event: given back when dropped.
pub struct InFlight(Arc<Quota>);

/// What came of waiting for a place for a while (see [`Quota::take_within`]).
pub enum Took {
    Place(InFlight),
    /// The session ended.
    Closed,
    /// No place came free in time.
    Late,
}

impl Quota {
    /// [`IN_FLIGHT`] places in the control loop's queue.
    pub fn new() -> Arc<Self> {
        Self::with(IN_FLIGHT)
    }

    /// `most` places.
    pub fn with(most: usize) -> Arc<Self> {
        Arc::new(Self {
            places: Ordered::new(
                Level::Quota,
                Places {
                    most,
                    taken: 0,
                    closed: false,
                },
            ),
            ring: Condvar::new(),
        })
    }

    /// A place for one more event, waiting while every place is taken; none once the
    /// session ended ([`Quota::close`]): its reader then drops what it reads.
    pub fn take(self: &Arc<Self>) -> Option<InFlight> {
        let mut places = self.places.lock();
        loop {
            if places.closed {
                return None;
            }
            if places.taken < places.most {
                places.taken += 1;
                return Some(InFlight(Arc::clone(self)));
            }
            places = places.wait(&self.ring);
        }
    }

    /// As [`Quota::take`], waiting at most `wait`.
    pub fn take_within(self: &Arc<Self>, wait: Duration) -> Took {
        let until = Instant::now() + wait;
        let mut places = self.places.lock();
        loop {
            if places.closed {
                return Took::Closed;
            }
            if places.taken < places.most {
                places.taken += 1;
                return Took::Place(InFlight(Arc::clone(self)));
            }
            let Some(left) = until.checked_duration_since(Instant::now()) else {
                return Took::Late;
            };
            places = places.wait_timeout(&self.ring, left);
        }
    }

    /// The session ended: a reader waiting for a place stops waiting, and none waits
    /// again.
    pub fn close(&self) {
        self.places.lock().closed = true;
        self.ring.notify_all();
    }

    /// The places taken now.
    #[cfg(test)]
    pub fn taken(&self) -> usize {
        self.places.lock().taken
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        let mut places = self.0.places.lock();
        places.taken = places.taken.saturating_sub(1);
        drop(places);
        self.0.ring.notify_all();
    }
}

#[cfg(test)]
impl InFlight {
    /// A place of a quota of its own, for an event a test makes.
    pub fn untracked() -> Self {
        Quota::new().take().expect("a new quota has room")
    }
}

/// The channel: the sinks for the threads, and the control loop's end.
pub fn channel() -> (EventSink, Receiver<Event>) {
    let (tx, rx) = mpsc::channel();
    (EventSink(tx), rx)
}

#[cfg(test)]
mod tests {
    use prostir_proto::input::{Button, TouchPhase};
    use prostir_proto::state::{DisplayId, Gen};

    use super::*;

    fn of_headset(msg: ClientMsg) -> Event {
        Event::Headset(1, Instant::now(), msg, InFlight::untracked())
    }

    /// The pass is skipped for the pointer's positions and the notes of shown frames
    /// and for nothing else: not for the input that looks the same (a click, the
    /// wheel, a finger), not for the rest of a headset's messages, not for any other
    /// kind of event.
    #[test]
    fn only_pointer_positions_and_shown_frames_skip_the_pass() {
        let id = DisplayId(1);
        for msg in [
            ClientMsg::MouseTo { id, u: 1, v: 2 },
            ClientMsg::FrameShown {
                id,
                generation: Gen(3),
                seq: 7,
            },
        ] {
            assert!(!of_headset(msg).may_change_published_state());
        }
        for msg in [
            ClientMsg::MouseButton {
                id,
                u: 1,
                v: 2,
                button: Button::Left,
                down: true,
            },
            ClientMsg::MouseScroll { id, dx: 0, dy: 120 },
            ClientMsg::Touch {
                id,
                slot: 0,
                u: 1,
                v: 2,
                phase: TouchPhase::Down,
            },
            ClientMsg::Gaze {
                display: Some(id),
                u: 1,
                v: 2,
            },
            ClientMsg::RequestKeyframe {
                id,
                generation: Gen(3),
            },
            ClientMsg::Asleep,
            ClientMsg::Goodbye { reason: 0 },
        ] {
            let name = format!("{msg:?}");
            assert!(of_headset(msg).may_change_published_state(), "{name}");
        }
        assert!(!Event::InputWish(1).may_change_published_state());
        let (reply, _) = mpsc::sync_channel(1);
        assert!(
            !Event::TurnedAway {
                app: "0.1.1".into(),
                reply,
            }
            .may_change_published_state()
        );
        for event in [
            Event::Window(true),
            Event::PairEnded {
                ticket: 1,
                outcome: pairing::Outcome::WrongCode,
            },
            Event::Notice(true),
            Event::Quit,
        ] {
            assert!(event.may_change_published_state());
        }
    }

    /// The reader takes up to `IN_FLIGHT` places and then waits; an event dropped
    /// gives its place back and wakes it; closed, it waits no more and takes none.
    #[test]
    fn the_quota_holds_and_lets_go() {
        let quota = Quota::new();
        let mut taken: Vec<InFlight> = (0..IN_FLIGHT).map(|_| quota.take().unwrap()).collect();
        assert_eq!(quota.taken(), IN_FLIGHT);

        let waiter = {
            let quota = Arc::clone(&quota);
            std::thread::spawn(move || quota.take().map(drop).is_some())
        };
        std::thread::sleep(Duration::from_millis(100));
        assert!(!waiter.is_finished(), "it waits while every place is taken");
        drop(taken.pop());
        assert!(waiter.join().unwrap(), "a place given back is taken");
        assert_eq!(quota.taken(), IN_FLIGHT - 1);

        let _one_more = quota.take().unwrap();
        let waiter = {
            let quota = Arc::clone(&quota);
            std::thread::spawn(move || quota.take().is_none())
        };
        std::thread::sleep(Duration::from_millis(100));
        assert!(!waiter.is_finished());
        quota.close();
        assert!(
            waiter.join().unwrap(),
            "closed: no place, and no more waiting"
        );
        drop(taken);
        assert!(quota.take().is_none(), "closed for good");
    }

    /// Waiting for a place for a while ends in time without one, with one as soon as
    /// it is free, and at once once closed.
    #[test]
    fn a_place_waited_for_a_while() {
        let quota = Quota::with(1);
        let one = quota.take().unwrap();
        let started = Instant::now();
        assert!(matches!(
            quota.take_within(Duration::from_millis(50)),
            Took::Late
        ));
        assert!(started.elapsed() >= Duration::from_millis(50));
        drop(one);
        let Took::Place(one) = quota.take_within(Duration::ZERO) else {
            panic!("a free place");
        };
        drop(one);
        quota.close();
        assert!(matches!(
            quota.take_within(Duration::from_secs(10)),
            Took::Closed
        ));
    }
}
